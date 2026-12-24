//! The person's own programs (python, git, claude…): where they are, how they are started, and
//! whether the open folder may have any started for it.
//!
//! Nothing here runs because a file was opened. Every command that starts a program for a folder
//! asks `App::trusted` first, and the answer is kept with the app's settings, never in the folder.

use std::ffi::{OsStr, OsString};
#[cfg(windows)]
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::OnceLock;

use anyhow::{Context, Result, bail};
use tauri::State;

use crate::gui::{App, Cmd, text};

/// Where programs are looked for. An app started from the Dock or a menu doesn't get the PATH a
/// terminal has, so on Mac and Linux the person's shell is asked once.
pub fn search_path() -> &'static OsStr {
    static PATH: OnceLock<OsString> = OnceLock::new();
    PATH.get_or_init(|| {
        #[cfg(unix)]
        if let Some(p) = shell_path() {
            return p;
        }
        let own = std::env::var_os("PATH").unwrap_or_default();
        scrubbed().into_iter().find(|(k, _)| k == "PATH").map_or(own, |(_, v)| v.unwrap_or_default())
    })
}

#[cfg(unix)]
fn shell_path() -> Option<OsString> {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::CommandExt;
    let shell = std::env::var_os("SHELL").filter(|s| Path::new(s).is_absolute())?;
    let mut cmd = Command::new(shell);
    cmd.args(["-l", "-i", "-c", r#"printf '\nORBIS_PATH=%s\n' "$PATH""#]);
    for (k, v) in scrubbed() {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    // Not where Orbis was started: that may be the open folder, and these files of the person's may read what lies there.
    cmd.current_dir(std::env::home_dir().unwrap_or_else(|| "/".into()));
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    // SAFETY: only setsid, which is allowed there. An interactive shell would stop itself over our terminal.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        })
    };
    let mut child = cmd.spawn().ok()?;
    let mut out = BufReader::new(child.stdout.take()?);
    let (tx, rx) = std::sync::mpsc::channel();
    // Line by line: something the shell's own files leave running can hold the pipe open for good.
    std::thread::spawn(move || {
        let mut line = Vec::new();
        while out.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            if let Some(p) = line.strip_prefix(b"ORBIS_PATH=") {
                let _ = tx.send(String::from_utf8_lossy(p).trim_end().to_string());
                return;
            }
            line.clear();
        }
    });
    let said = rx.recv_timeout(std::time::Duration::from_secs(10));
    // SAFETY: only signals the group setsid made, whose leader isn't waited for yet.
    unsafe { libc::killpg(child.id() as i32, libc::SIGKILL) };
    let _ = child.wait();
    said.ok().filter(|p| !p.is_empty()).map(Into::into)
}

/// The program called `name`, by its whole path. `folder` is the open one: a program lying in it
/// never stands in for the person's own.
pub fn find(name: &str, folder: &Path) -> Option<PathBuf> {
    // On Windows, Git's own bash comes before whatever else is called that.
    #[cfg(windows)]
    if name == "bash" {
        let beside = find_in(search_path(), "git", folder).and_then(|git| Some(git.parent()?.parent()?.join(r"bin\bash.exe")));
        if let Some(bash) = in_git(r"bin\bash.exe").chain(beside).find(|p| runnable(p)) {
            return Some(bash);
        }
    }
    find_in(search_path(), name, folder)
}

/// `exe` inside Git for Windows, in the places its installer uses.
#[cfg(windows)]
pub fn in_git(exe: &str) -> impl Iterator<Item = PathBuf> + '_ {
    [("ProgramFiles", "Git"), ("LOCALAPPDATA", r"Programs\Git")]
        .into_iter()
        .filter_map(move |(var, git)| Some(PathBuf::from(std::env::var_os(var)?).join(git).join(exe)))
}

fn find_in(path: &OsStr, name: &str, folder: &Path) -> Option<PathBuf> {
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
        return None;
    }
    let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat"] } else { &[""] };
    outside(path, folder)
        .into_iter()
        .flat_map(|d| endings.iter().map(move |e| d.join(format!("{name}{e}"))))
        .find(|p| runnable(p))
}

/// The places in `path` the open folder has no say in.
fn outside(path: &OsStr, folder: &Path) -> Vec<PathBuf> {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let folder = real(folder);
    std::env::split_paths(path).filter(|d| d.is_absolute() && !real(d).starts_with(&folder)).collect()
}

#[cfg(windows)]
fn runnable(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| !m.is_dir()) && !is_placeholder(p) // programs from the Store are links `is_file` can't follow
}

/// Without Python, Windows has a python.exe that only offers the Store. A real one from there has its folder beside it.
#[cfg(windows)]
fn is_placeholder(p: &Path) -> bool {
    // Windows' own bash.exe only starts Linux (WSL), which can't read a Windows path.
    let lower = p.to_string_lossy().to_lowercase();
    if lower.ends_with(r"\system32\bash.exe") || lower.ends_with(r"\windowsapps\bash.exe") {
        return true;
    }
    let starts = |n: &OsStr, with: &str| n.to_string_lossy().to_lowercase().starts_with(with);
    let Some(dir) = p.parent().filter(|d| d.ends_with(r"Microsoft\WindowsApps")) else { return false };
    p.file_name().is_some_and(|n| starts(n, "python"))
        && !std::fs::read_dir(dir).is_ok_and(|mut all| all.any(|e| e.is_ok_and(|e| starts(&e.file_name(), "pythonsoftwarefoundation."))))
}

#[cfg(unix)]
fn runnable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Whether Windows runs this through its command prompt, as it does what npm installs.
pub fn is_batch(exe: &Path) -> bool {
    exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

/// The command prompt reads these as its own even between quotes. They are refused, not escaped:
/// no escaping there is reliable.
pub fn check_args<'a>(exe: &Path, args: impl IntoIterator<Item = &'a str>) -> Result<()> {
    let batch = is_batch(exe);
    for a in args {
        let bad = |c: char| c == '\0' || batch && (c.is_control() || "\"%".contains(c));
        if let Some(c) = a.chars().find(|c| bad(*c)) {
            bail!("{} can't be given {a:?}: it contains {c:?}", exe.file_stem().unwrap_or_default().to_string_lossy());
        }
    }
    Ok(())
}

/// The command prompt can't be in a network folder: it would go to C:\Windows and run there.
pub fn check_folder(exe: &Path, folder: &Path) -> Result<()> {
    if is_batch(exe) && folder.to_string_lossy().starts_with(r"\\") {
        bail!("{} can't run in a network folder. Give the folder a drive letter first", exe.file_stem().unwrap_or_default().to_string_lossy());
    }
    Ok(())
}

/// What a program Orbis starts needs changed in its environment; None removes the variable.
pub fn env(folder: &Path) -> Vec<(OsString, Option<OsString>)> {
    let mut out = scrubbed();
    // Programs start others by name, so they get the same places to look in.
    out.push(("PATH".into(), std::env::join_paths(outside(search_path(), folder)).ok()));
    // The command prompt would try the open folder before the PATH.
    out.push(("NoDefaultCurrentDirectoryInExePath".into(), Some("1".into())));
    out
}

/// An AppImage puts its own libraries in some variables, which would break the person's programs.
pub fn scrubbed() -> Vec<(OsString, Option<OsString>)> {
    let Some(mount) = std::env::var_os("APPDIR").filter(|d| cfg!(target_os = "linux") && !d.is_empty()) else { return Vec::new() };
    let named = |v: &OsStr| v.to_string_lossy().contains(&*mount.to_string_lossy());
    std::env::vars_os().filter(|(_, v)| named(v)).map(|(k, v)| (k, without(&v, Path::new(&mount)))).collect()
}

fn without(value: &OsStr, mount: &Path) -> Option<OsString> {
    let kept: Vec<PathBuf> = std::env::split_paths(value).filter(|p| !p.starts_with(mount)).collect();
    std::env::join_paths(kept).ok().filter(|v| !v.is_empty())
}

/// A program to talk to over pipes (git, a language server), started in the open folder with no window.
pub fn piped(name: &str, args: &[&str], folder: &Path) -> Result<Command> {
    let exe = find(name, folder).with_context(|| format!("{name} isn't installed on this computer. If you just installed it, restart Orbis"))?;
    check_args(&exe, args.iter().copied())?;
    check_folder(&exe, folder)?;
    let mut cmd = Command::new(exe);
    cmd.args(args).current_dir(folder);
    for (k, v) in env(folder) {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // CREATE_NO_WINDOW
    Ok(cmd)
}

/// A program and all it starts, to end it all at once. Dropping this ends nothing.
#[cfg(windows)]
pub struct Tree {
    /// Following parents (`taskkill /T`) misses what outlives the shell that started it; a job doesn't.
    job: Option<OwnedHandle>,
    /// For when it can't be put in one: then it ends alone.
    itself: OwnedHandle,
}
#[cfg(unix)]
pub struct Tree(i32);

impl Tree {
    #[cfg(windows)]
    pub fn start(cmd: &mut Command) -> std::io::Result<(Child, Self)> {
        use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle};
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        let child = cmd.spawn()?;
        let itself = child.as_handle().try_clone_to_owned()?;
        // SAFETY: plain calls with handles that are open; a new job's is ours alone.
        let job = unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            (!job.is_null()).then(|| {
                AssignProcessToJobObject(job, child.as_raw_handle());
                OwnedHandle::from_raw_handle(job)
            })
        };
        Ok((child, Self { job, itself }))
    }

    #[cfg(unix)]
    pub fn start(cmd: &mut Command) -> std::io::Result<(Child, Self)> {
        std::os::unix::process::CommandExt::process_group(cmd, 0);
        let child = cmd.spawn()?;
        let group = child.id() as i32;
        Ok((child, Self(group)))
    }

    /// At once and without a word. The `Child` still has to be waited for.
    pub fn kill(&self) {
        #[cfg(windows)]
        // SAFETY: our own handles, open until drop.
        unsafe {
            use std::os::windows::io::AsRawHandle;
            if let Some(job) = &self.job {
                windows_sys::Win32::System::JobObjects::TerminateJobObject(job.as_raw_handle(), 1);
            }
            windows_sys::Win32::System::Threading::TerminateProcess(self.itself.as_raw_handle(), 1);
        }
        #[cfg(unix)]
        // SAFETY: a signal to a process group; the worst outcome is "no such group".
        unsafe {
            libc::killpg(self.0, libc::SIGKILL)
        };
    }
}

/// Which of these programs are installed.
#[tauri::command(async)]
pub fn programs(app: State<App>, names: Vec<String>) -> Vec<String> {
    let f = app.folder();
    names.into_iter().filter(|n| find(n, &f.ix.v.root).is_some()).collect()
}

/// Whether the person has said programs may run for this folder.
#[tauri::command(async)]
pub fn trusted(app: State<App>) -> bool {
    app.trusted().is_ok()
}

/// The person's yes to the folder they were shown. Only the app's own question calls this.
#[tauri::command(async)]
pub fn trust_folder(app: State<App>, root: PathBuf) -> Cmd<()> {
    if app.folder().ix.v.root != root {
        return Err("another folder was opened".into());
    }
    text(crate::folders::trust(&app.trust_file(), &root))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(dir: &Path, name: &str) -> PathBuf {
        let p = dir.join(if cfg!(windows) { format!("{name}.exe") } else { name.into() });
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&p, "x").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        p
    }

    #[cfg(windows)]
    #[test]
    fn wsls_bash_is_not_bash() {
        let tmp = tempfile::tempdir().unwrap();
        for stand_in in ["System32", r"Microsoft\WindowsApps"] {
            let wsl = program(&tmp.path().join(stand_in), "bash");
            assert!(!runnable(&wsl), "{wsl:?}");
        }
        assert!(runnable(&program(&tmp.path().join("bin"), "bash")));
    }

    #[test]
    fn a_folder_cannot_supply_the_program() {
        let tmp = tempfile::tempdir().unwrap();
        let (vault, bin) = (tmp.path().join("vault"), tmp.path().join("bin"));
        program(&vault.join("tools"), "git");
        let own = program(&bin, "git");
        let path = std::env::join_paths([PathBuf::from("."), vault.join("tools"), vault.clone(), bin]).unwrap();
        assert_eq!(find_in(&path, "git", &vault), Some(own));
        for bad in ["", "none", "./git", "tools/git", "..", r"C:\x", "c:git"] {
            assert_eq!(find_in(&path, bad, &vault), None, "{bad}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn the_stores_python_placeholder_is_not_python() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(r"Microsoft\WindowsApps");
        let exe = program(&dir, "python3");
        let other = program(&dir, "winget");
        let find = |n: &str| find_in(dir.as_os_str(), n, Path::new(r"C:\none"));
        assert_eq!((find("python3"), find("winget")), (None, Some(other)));
        std::fs::create_dir(dir.join("PythonSoftwareFoundation.Python.3.14_x")).unwrap();
        assert_eq!(find("python3"), Some(exe));
    }

    #[test]
    fn batch_files_stay_out_of_network_folders() {
        let fine = |exe: &str, dir: &str| check_folder(Path::new(exe), Path::new(dir)).is_ok();
        assert!(fine("a.cmd", r"C:\x") && fine("a.exe", r"\\server\x"));
        assert!(!fine("a.cmd", r"\\server\x") && !fine("a.CMD", r"\\?\C:\x"));
    }

    #[test]
    fn batch_files_get_no_command_characters() {
        let cmd = Path::new("npm.cmd");
        for bad in ["%PATH%", "a\"b", "x\ny", "a & b\" c"] {
            assert!(check_args(cmd, [bad]).is_err(), "{bad}");
        }
        for ok in ["run", "a b & c", "a&b", "(x)", r"C:\Program Files (x86)\x.json", "--flag=a,b", "नोट é"] {
            assert!(check_args(cmd, [ok]).is_ok(), "{ok}");
        }
        assert!(check_args(Path::new("python.exe"), ["a&b%\""]).is_ok());
    }

    #[test]
    fn finds_what_is_installed() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(find("git", tmp.path()).is_some_and(|p| p.is_absolute()));
        let out = piped("git", &["--version"], tmp.path()).unwrap().output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("git version"));
    }

    #[test]
    #[cfg(unix)]
    fn appimage_paths_are_left_out() {
        let keep = |v: &str| without(OsStr::new(v), Path::new("/tmp/.mount_x")).map(|v| v.into_string().unwrap());
        assert_eq!(keep("/tmp/.mount_x/usr/bin:/usr/bin").as_deref(), Some("/usr/bin"));
        assert_eq!(keep("/tmp/.mount_x/usr/lib"), None);
    }
}
