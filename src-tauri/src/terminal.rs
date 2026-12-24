//! Terminals: real shells, each in a pseudo-terminal of its own, drawn by the page.
//!
//! A shell can do whatever the person can, so nothing but the app's own window may reach these
//! commands: they are named in the `main` capability only, `gui::trusted` refuses vault pages,
//! and the MCP server (a separate process) has nothing like them. Nothing here starts by itself.
//! A tab holds a shell, or one program (`terminal_run`), which needs a trusted folder.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use tauri::State;
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::gui::{App, Cmd, text};
use crate::programs;

/// Output the page hasn't drawn yet; past this the program waits, so Ctrl+C still gets through a flood.
const MAX_BEHIND: usize = 1 << 20;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub enum Out {
    Data(Vec<u8>),
    /// The shell ended, with this code. Nothing follows.
    Exit(u32),
}

/// How far the page is behind the program.
#[derive(Default)]
struct Flow {
    behind: Mutex<(usize, bool)>, // bytes not drawn yet, and whether the terminal is closing
    moved: Condvar,
    over: AtomicBool, // nobody is watching any more
}

impl Flow {
    fn sent(&self, n: usize) {
        let mut b = lock(&self.behind);
        b.0 += n;
        while b.0 > MAX_BEHIND && !b.1 {
            b = self.moved.wait(b).unwrap_or_else(|e| e.into_inner());
        }
    }
    fn drawn(&self, n: usize) {
        let mut b = lock(&self.behind);
        b.0 = b.0.saturating_sub(n);
        self.moved.notify_all();
    }
    fn close(&self) {
        lock(&self.behind).1 = true;
        self.moved.notify_all();
    }
}

struct Term {
    master: Box<dyn MasterPty + Send>,
    keys: Sender<Vec<u8>>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    flow: Arc<Flow>,
    pid: Option<u32>,
    /// The program it was opened for, when that isn't a shell.
    runs: Option<String>,
}

#[derive(Default, Clone)]
pub struct Terminals {
    open: Arc<Mutex<HashMap<u32, Term>>>,
    last: Arc<AtomicU32>,
}

impl Terminals {
    fn start(&self, mut cmd: CommandBuilder, runs: Option<String>, dir: &Path, cols: u16, rows: u16, out: impl Fn(Out) + Send + Sync + 'static) -> Result<u32> {
        let size = PtySize { rows: rows.max(1), cols: cols.max(2), pixel_width: 0, pixel_height: 0 };
        let pty = native_pty_system().openpty(size)?;
        cmd.cwd(dir);
        // Orbis may have been started by something that ignores Ctrl+C; its shells must not inherit that.
        #[cfg(windows)]
        // SAFETY: only resets that setting for this process.
        unsafe { windows_sys::Win32::System::Console::SetConsoleCtrlHandler(None, 0) };
        let mut child = pty.slave.spawn_command(cmd)?;
        drop(pty.slave); // ours; the shell has its own
        let mut reader = pty.master.try_clone_reader()?;
        let mut writer = writer(&*pty.master)?;
        let (keys, typed) = channel::<Vec<u8>>();
        let flow = Arc::new(Flow::default());
        let last = flow.clone();
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let term = Term { master: pty.master, keys, killer: child.clone_killer(), flow: flow.clone(), pid: child.process_id(), runs };
        lock(&self.open).insert(id, term);

        // A program that isn't reading blocks its writer, so each terminal has its own.
        std::thread::spawn(move || {
            for bytes in typed {
                if writer.write_all(&bytes).and_then(|_| writer.flush()).is_err() {
                    break;
                }
            }
        });
        let out = Arc::new(out);
        let (ended, all_read) = channel::<()>();
        let data = out.clone();
        std::thread::spawn(move || {
            let mut buf = vec![0; 64 << 10];
            while let Ok(n @ 1..) = reader.read(&mut buf) {
                if !flow.over.load(Ordering::Relaxed) {
                    data(Out::Data(buf[..n].to_vec()));
                    flow.sent(n);
                } else if cfg!(unix) {
                    break; // hangs up on what was left in the background; Windows wants it all read
                }
            }
            let _ = ended.send(());
        });
        let all = self.clone();
        std::thread::spawn(move || {
            let code = child.wait().map_or(1, |s| s.exit_code());
            all.take(id);
            // The last output is still on its way. Something left in the background can hold the
            // terminal open for good, though, so don't wait for it.
            let _ = all_read.recv_timeout(Duration::from_millis(500));
            last.over.store(true, Ordering::Relaxed);
            out(Out::Exit(code));
        });
        Ok(id)
    }

    /// Lets go of a terminal whose shell has ended. On Windows that ends what still runs in it.
    fn take(&self, id: u32) {
        let term = lock(&self.open).remove(&id);
        if let Some(t) = term {
            t.flow.close(); // Windows waits here until the rest of the output has been read
        }
    }

    fn close(&self, id: u32) {
        let Some(mut t) = lock(&self.open).remove(&id) else { return };
        t.flow.over.store(true, Ordering::Relaxed);
        t.flow.close();
        // What is in the foreground is told first; the shell then passes it on to its other jobs.
        #[cfg(unix)]
        if let Some(group) = t.master.process_group_leader() {
            // SAFETY: a signal to a process group; the worst outcome is "no such group".
            unsafe { libc::killpg(group, libc::SIGHUP) };
        }
        #[cfg(windows)]
        drop((t.master, t.keys)); // every program in it gets a close event, as when a console window is closed
        let _ = t.killer.kill();
    }

    pub fn close_all(&self) {
        let ids: Vec<u32> = lock(&self.open).keys().copied().collect();
        for id in ids {
            self.close(id);
        }
    }

    /// What runs in the terminals besides the shells themselves.
    fn busy(&self) -> Vec<Busy> {
        let open = lock(&self.open);
        let mut found: Vec<Busy> = open.iter().filter_map(|(id, t)| Some(Busy { id: *id, name: t.runs.clone()? })).collect();
        let shells: Vec<(u32, u32, Option<i32>)> = open
            .iter()
            .filter(|(_, t)| t.runs.is_none())
            .filter_map(|(id, t)| {
                #[cfg(unix)]
                let front = t.master.process_group_leader();
                #[cfg(windows)]
                let front = None;
                Some((*id, t.pid?, front))
            })
            .collect();
        drop(open);
        found.extend(running(&shells));
        found
    }
}

#[cfg(windows)]
fn writer(master: &dyn MasterPty) -> Result<impl Write + Send + use<>> {
    master.take_writer()
}

/// The library's own writer types Enter and Ctrl+D when it is dropped, which could submit a half-typed line.
#[cfg(unix)]
fn writer(master: &dyn MasterPty) -> Result<impl Write + Send + use<>> {
    let fd = master.as_raw_fd().context("no terminal device")?;
    // SAFETY: the master owns this descriptor and outlives the borrow; the copy is ours.
    let own = unsafe { std::os::fd::BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()?;
    Ok(std::fs::File::from(own))
}

#[derive(Serialize, Debug)]
pub struct Busy {
    id: u32,
    name: String,
}

#[cfg(windows)]
fn running(shells: &[(u32, u32, Option<i32>)]) -> Vec<Busy> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let mut found = Vec::new();
    if shells.is_empty() {
        return found;
    }
    // SAFETY: the documented way to list processes; the entry's size is set before the first call.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e);
        while more != 0 {
            if let Some((id, ..)) = shells.iter().find(|(_, pid, _)| *pid == e.th32ParentProcessID) {
                let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                let name = String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase();
                if name != "conhost.exe" {
                    found.push(Busy { id: *id, name: name.trim_end_matches(".exe").into() });
                }
            }
            more = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    found
}

#[cfg(unix)]
fn running(shells: &[(u32, u32, Option<i32>)]) -> Vec<Busy> {
    let front = shells.iter().filter_map(|(id, pid, front)| Some((*id, front.filter(|f| *f as u32 != *pid)?)));
    front
        .map(|(id, group)| {
            let ps = std::process::Command::new("ps").args(["-o", "comm=", "-p", &group.to_string()]).output();
            let name = ps.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
            let name = name.rsplit('/').next().unwrap_or_default().to_string();
            Busy { id, name: if name.is_empty() { "a program".into() } else { name } }
        })
        .collect()
}

#[derive(Clone, Serialize)]
pub struct Shell {
    name: String,
    #[serde(skip)]
    exe: PathBuf,
    #[serde(skip)]
    args: &'static [&'static str],
}

/// The shells on this computer, the usual one first.
fn shells() -> Vec<Shell> {
    let mut found: Vec<Shell> = Vec::new();
    let mut add = |name: &str, exe: PathBuf, args| {
        if exe.is_file() && !found.iter().any(|s| s.name == name) {
            found.push(Shell { name: name.into(), exe, args });
        }
    };
    #[cfg(windows)]
    {
        let var = |k: &str| std::env::var_os(k).map(PathBuf::from).unwrap_or_default();
        for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).filter(|d| d.is_absolute()) {
            add("PowerShell 7", dir.join("pwsh.exe"), &["-NoLogo"]);
        }
        add("PowerShell 7", var("ProgramFiles").join(r"PowerShell\7\pwsh.exe"), &["-NoLogo"]);
        let system = var("SystemRoot").join("System32");
        add("PowerShell", system.join(r"WindowsPowerShell\v1.0\powershell.exe"), &["-NoLogo"]);
        add("Command Prompt", system.join("cmd.exe"), &[]);
        for base in [var("ProgramFiles"), var("LOCALAPPDATA").join("Programs")] {
            add("Git Bash", base.join(r"Git\usr\bin\bash.exe"), &["--login", "-i"]);
        }
    }
    #[cfg(unix)]
    {
        // Apps started from the Dock don't get the PATH a login shell sets up.
        let args: &[&str] = if cfg!(target_os = "macos") { &["-l"] } else { &[] };
        let own = std::env::var("SHELL").unwrap_or_default();
        for exe in [own.as_str(), "/bin/zsh", "/usr/bin/zsh", "/bin/bash", "/usr/bin/bash", "/usr/bin/fish", "/bin/sh"] {
            add(exe.rsplit('/').next().unwrap_or_default(), exe.into(), args);
        }
    }
    found
}

fn prepare(cmd: &mut CommandBuilder, env: Vec<(OsString, Option<OsString>)>) {
    for (k, v) in env {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        }
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "Orbis");
    if cfg!(target_os = "macos") && std::env::var_os("LANG").is_none() {
        cmd.env("LANG", "en_US.UTF-8");
    }
}

/// A program of the person's own, given its words as they are: no shell reads them, so a file's
/// name can't turn into a command.
fn program(words: &[String], env: HashMap<String, String>, dir: &Path) -> Result<CommandBuilder> {
    let (name, args) = words.split_first().context("nothing to run")?;
    let exe = programs::find(name, dir).with_context(|| format!("{name} isn't installed on this computer. If you just installed it, restart Orbis"))?;
    programs::check_args(&exe, args.iter().map(String::as_str))?;
    programs::check_folder(&exe, dir)?;
    started(&exe, args, env, dir)
}

fn started(exe: &Path, args: &[String], env: HashMap<String, String>, dir: &Path) -> Result<CommandBuilder> {
    // First, so it can't replace what is set for safety after it.
    let asked = |cmd: &mut CommandBuilder| env.iter().for_each(|(k, v)| cmd.env(k, v));
    let mut cmd = if programs::is_batch(exe) {
        // Given a batch file, Windows starts its command prompt, which would take a & in an argument for
        // the end of the command. A variable is put in before the line is read, so the quotes hold.
        let words = std::iter::once(exe.to_string_lossy().into_owned()).chain(args.iter().cloned());
        let line: Vec<String> = words.map(|w| format!("\"{w}{}\"", "\\".repeat(w.len() - w.trim_end_matches('\\').len()))).collect();
        let line = line.join(" ");
        if line.encode_utf16().count() > 7800 {
            bail!("that is more than Windows can hand to {}", exe.display()); // it would do nothing and call that a success
        }
        let prompt = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join(r"System32\cmd.exe");
        let mut cmd = CommandBuilder::new(prompt);
        cmd.args(["/d", "/v:off", "/c", "%ORBIS_LINE%"]);
        asked(&mut cmd);
        cmd.env("ORBIS_LINE", line);
        cmd
    } else {
        let mut cmd = CommandBuilder::new(exe);
        cmd.args(args);
        asked(&mut cmd);
        cmd
    };
    prepare(&mut cmd, programs::env(dir));
    Ok(cmd)
}

fn command(shell: &Shell) -> CommandBuilder {
    let mut cmd = CommandBuilder::new(&shell.exe);
    cmd.args(shell.args);
    prepare(&mut cmd, programs::scrubbed());
    if shell.name == "Git Bash" {
        cmd.env("MSYSTEM", "MINGW64");
        cmd.env("CHERE_INVOKING", "1"); // stay in this folder
    }
    cmd
}

/// The Windows build, which decides who re-wraps lines when the size changes: Windows or the page.
fn windows_build() -> u32 {
    #[cfg(windows)]
    // SAFETY: fills in a struct whose size is set, and cannot fail.
    unsafe {
        let mut v: windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW = std::mem::zeroed();
        v.dwOSVersionInfoSize = size_of_val(&v) as u32;
        windows_sys::Wdk::System::SystemServices::RtlGetVersion(&mut v);
        v.dwBuildNumber
    }
    #[cfg(not(windows))]
    0
}

#[derive(Serialize)]
pub struct Setup {
    shells: Vec<Shell>,
    windows: u32,
}

/// Also ends what an earlier load of the page left behind.
#[tauri::command(async)]
pub fn terminal_setup(terms: State<Terminals>) -> Setup {
    terms.close_all();
    Setup { shells: shells(), windows: windows_build() }
}

/// Starts a shell in the open folder. Its output comes as bytes, and its end as `{"exit": code}`.
#[tauri::command(async)]
pub fn terminal_open(app: State<App>, terms: State<Terminals>, shell: String, cols: u16, rows: u16, out: Channel<InvokeResponseBody>) -> Cmd<u32> {
    let shell = shells().into_iter().find(|s| s.name == shell).ok_or("that shell isn't on this computer")?;
    let dir = app.folder().ix.v.root.clone();
    text(terms.start(command(&shell), None, &dir, cols, rows, sender(out)).with_context(|| format!("couldn't start {}", shell.name)))
}

/// Starts one program in the open folder, in a terminal of its own that ends with it. The folder
/// has to be trusted: Run, agents and project tasks all go through this.
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
pub fn terminal_run(app: State<App>, terms: State<Terminals>, words: Vec<String>, env: HashMap<String, String>, cols: u16, rows: u16, out: Channel<InvokeResponseBody>) -> Cmd<u32> {
    let folder = text(app.trusted())?;
    let dir = &folder.ix.v.root;
    let cmd = text(program(&words, env, dir))?;
    let id = text(terms.start(cmd, Some(words[0].clone()), dir, cols, rows, sender(out)).with_context(|| format!("couldn't start {}", words[0])))?;
    // Another folder was opened meanwhile, and its page knows nothing of this one.
    if !Arc::ptr_eq(&folder, &app.folder()) {
        terms.close(id);
        return Err("another folder was opened".into());
    }
    Ok(id)
}

fn sender(out: Channel<InvokeResponseBody>) -> impl Fn(Out) + Send + Sync + 'static {
    move |o| {
        let _ = out.send(match o {
            Out::Data(bytes) => InvokeResponseBody::Raw(bytes),
            Out::Exit(code) => InvokeResponseBody::Json(format!(r#"{{"exit":{code}}}"#)),
        });
    }
}

/// The page sends one of these at a time, so what is typed stays in order.
#[tauri::command(async)]
pub fn terminal_write(terms: State<Terminals>, id: u32, data: String) {
    if let Some(t) = lock(&terms.open).get(&id) {
        let _ = t.keys.send(data.into_bytes());
    }
}

/// `n` more bytes are on screen.
#[tauri::command(async)]
pub fn terminal_drawn(terms: State<Terminals>, id: u32, n: usize) {
    let flow = lock(&terms.open).get(&id).map(|t| t.flow.clone());
    if let Some(f) = flow {
        f.drawn(n);
    }
}

#[tauri::command(async)]
pub fn terminal_resize(terms: State<Terminals>, id: u32, cols: u16, rows: u16) {
    if let Some(t) = lock(&terms.open).get(&id) {
        let _ = t.master.resize(PtySize { rows: rows.max(1), cols: cols.max(2), pixel_width: 0, pixel_height: 0 });
    }
}

#[tauri::command(async)]
pub fn terminal_close(terms: State<Terminals>, id: u32) {
    terms.close(id);
}

#[tauri::command(async)]
pub fn terminal_busy(terms: State<Terminals>) -> Vec<Busy> {
    terms.busy()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;
    use std::time::Instant;

    struct Run {
        all: Terminals,
        id: u32,
        out: Receiver<Out>,
        seen: String,
    }

    impl Run {
        fn new(dir: &Path) -> Run {
            let shell = shells().into_iter().find(|s| s.name == if cfg!(windows) { "Command Prompt" } else { "sh" }).expect("a shell");
            Self::of(command(&shell), None, dir)
        }
        fn of(cmd: CommandBuilder, runs: Option<String>, dir: &Path) -> Run {
            let all = Terminals::default();
            let (tx, out) = channel();
            let tx = Mutex::new(tx);
            let id = all.start(cmd, runs, dir, 100, 30, move |o| drop(lock(&tx).send(o))).unwrap();
            let run = Run { all, id, out, seen: String::new() };
            if cfg!(windows) {
                run.key("\x1b[1;1R"); // it asks where the cursor is before it says anything
            }
            run
        }
        fn key(&self, s: &str) {
            if let Some(t) = lock(&self.all.open).get(&self.id) {
                t.keys.send(s.as_bytes().to_vec()).unwrap();
            }
        }
        /// Reads until `want` was printed, or the shell ended (then its code).
        fn until(&mut self, want: &str) -> Option<u32> {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                if !want.is_empty() && self.seen.contains(want) {
                    return None;
                }
                match self.out.recv_timeout(end.saturating_duration_since(Instant::now())) {
                    Ok(Out::Data(d)) => {
                        if let Some(t) = lock(&self.all.open).get(&self.id) {
                            t.flow.drawn(d.len());
                        }
                        self.seen.push_str(&String::from_utf8_lossy(&d));
                    }
                    Ok(Out::Exit(code)) => return Some(code),
                    Err(e) => panic!("{e}: no {want:?} in {:?}", self.seen),
                }
            }
        }
    }

    #[test]
    fn runs_in_the_folder_and_reports_its_end() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("here.txt"), "from-the-file").unwrap();
        let mut r = Run::new(dir.path());
        r.key(if cfg!(windows) { "type here.txt\r" } else { "cat here.txt\r" });
        assert_eq!(r.until("from-the-file"), None);
        r.key("exit 7\r");
        assert_eq!(r.until(""), Some(7), "{:?}", r.seen);
        assert!(lock(&r.all.open).is_empty());
    }

    #[test]
    fn closing_ends_what_runs_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = Run::new(dir.path());
        r.key("echo rea^dy\r".replace('^', if cfg!(windows) { "^" } else { "\\" }).as_str());
        r.until("ready");
        assert!(r.all.busy().is_empty(), "{:?}", r.all.busy());
        r.key(if cfg!(windows) { "ping -n 60 127.0.0.1\r" } else { "sleep 60\r" });
        let name = if cfg!(windows) { "ping" } else { "sleep" };
        let end = Instant::now() + Duration::from_secs(10);
        while !r.all.busy().iter().any(|b| b.name == name) {
            assert!(Instant::now() < end, "{:?}", r.all.busy());
            std::thread::sleep(Duration::from_millis(50));
        }
        let at = Instant::now();
        r.all.close(r.id);
        r.until("");
        assert!(at.elapsed() < Duration::from_secs(10), "{:?}", at.elapsed());
    }

    #[test]
    fn runs_a_program_with_its_words_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let words = ["git", "-c", "alias.say=!f() { echo \"[$1]\"; exit 3; }; f", "say", "a & b; $(x) 'q'"].map(String::from);
        let cmd = program(&words, HashMap::new(), dir.path()).unwrap();
        let mut r = Run::of(cmd, Some("git".into()), dir.path());
        assert_eq!(r.all.busy().first().map(|b| b.name.as_str()), Some("git"));
        assert_eq!(r.until(""), Some(3), "{:?}", r.seen);
        assert!(r.seen.contains("[a & b; $(x) 'q']"), "{:?}", r.seen);
        assert!(program(&["no-such-program".into()], HashMap::new(), dir.path()).unwrap_err().to_string().contains("isn't installed"));
    }

    /// npm, and agents installed with it, are batch files.
    #[test]
    #[cfg(windows)]
    fn runs_a_batch_file() {
        let dir = tempfile::tempdir().unwrap();
        let bat = dir.path().join("a tool & more.cmd");
        // As in what npm installs: the words go on through `%*`.
        std::fs::write(&bat, "@git -c alias.say=\"!f() { printf '<%%s>' \\\"$@\\\"; }; f\" say %*\r\n@exit /b 4\r\n").unwrap();
        let args = ["x y & z", "a&echo.>pwned", r"C:\dir\"].map(String::from);
        assert!(started(&bat, &["x".repeat(8000)], HashMap::new(), dir.path()).is_err(), "too long to arrive");
        let theirs = HashMap::from([("orbis_line".to_string(), "exit 3".to_string())]);
        let mut r = Run::of(started(&bat, &args, theirs, dir.path()).unwrap(), Some("tool".into()), dir.path());
        assert_eq!(r.until(""), Some(4), "{:?}", r.seen);
        assert!(r.seen.contains(r"<x y & z><a&echo.>pwned><C:\dir\>"), "{:?}", r.seen);
        assert!(!dir.path().join("pwned").exists());
    }

    #[test]
    fn a_flood_waits_for_the_page() {
        let f = Arc::new(Flow::default());
        f.sent(MAX_BEHIND);
        let (tx, rx) = channel();
        let g = f.clone();
        std::thread::spawn(move || {
            g.sent(1);
            tx.send(()).unwrap();
            g.sent(MAX_BEHIND * 2);
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        f.drawn(10);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        f.close();
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
    }
}
