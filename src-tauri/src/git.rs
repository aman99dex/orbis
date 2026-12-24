//! Git for the open folder, through the git the person has installed: what changed, one file
//! compared with the last commit, committing chosen files, and local branches.
//!
//! A repository can make git run programs through its own settings, even for `git status`. So:
//! - every command that runs git takes the folder from `App::trusted`;
//! - what only looks also goes through `read`, which switches off the file monitor and hooks,
//!   downloads nothing, and never asks for a diff (diff programs and text converters stay out of it).
//!   Clean filters are left on: without them git-crypt or LFS files would all look changed;
//! - a commit or a switch is the person's own click, so their hooks, filters and signing do run.
//!
//! Nothing here forces, discards, pulls or pushes; git itself downloads missing files in a partial clone. Where git refuses, its own words are shown.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use orbis_vault::META_DIR;
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::folders::Folder;
use crate::gui::{App, Cmd, changed, lock, text};
use crate::programs;

/// Changed files shown at most, and the largest file compared.
const MAX_FILES: usize = 2000;
const MAX_TEXT: u64 = 1 << 20;

/// What the pane shows. Everything is empty when git is missing or the folder isn't a repository.
#[derive(Debug, Default, Serialize)]
pub struct Repo {
    installed: bool,
    repo: bool,
    /// The open folder is only a part of the repository. Changes elsewhere in it are not listed.
    part: bool,
    /// None on no branch (a "detached HEAD").
    branch: Option<String>,
    /// The last commit, shortened. None before the first.
    head: Option<String>,
    branches: Vec<String>,
    /// A merge, rebase… begun elsewhere and not finished.
    busy: Option<&'static str>,
    files: Vec<File>,
    /// Changed files left out: over the limit, or named in a way that isn't text.
    more: usize,
    /// Git's own folder for this repository.
    #[serde(skip)]
    dir: PathBuf,
}

#[derive(Debug, Serialize)]
pub struct File {
    /// From the open folder, like every path in the app.
    path: String,
    /// The old name of a renamed file.
    from: Option<String>,
    kind: &'static str, // new, changed, removed, renamed
    staged: &'static str, // no, yes, part
    /// Why it can't be committed from here.
    why: Option<&'static str>,
    /// What changed besides the text: whether it may be run as a program, or is a link.
    mode: Option<&'static str>,
    /// Git doesn't know the file at all yet.
    #[serde(skip)]
    untracked: bool,
    /// Whether it may be run was changed in what is staged.
    #[serde(skip)]
    bit: bool,
}

/// One side of a comparison.
#[derive(Debug, PartialEq, Serialize)]
pub struct Side {
    kind: &'static str, // none, text, odd (text with characters that aren't UTF-8), binary, big
    text: String,
    size: u64,
}

#[derive(Debug, Serialize)]
pub struct Both {
    old: Side,
    new: Side,
}

/// Git in `folder`. File names only ever follow `--` or go in over stdin, as plain names.
fn git(folder: &Path, args: &[&str]) -> Result<Command> {
    let mut all = vec!["--no-pager", "--literal-pathspecs", "-c", "core.fsmonitor=false"];
    all.extend(args);
    let mut cmd = programs::piped("git", &all, folder)?;
    // Set when Orbis was itself started by git; they would point at another repository.
    for k in ["GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR", "GIT_INDEX_FILE", "GIT_PREFIX", "GIT_NAMESPACE", "GIT_OBJECT_DIRECTORY"] {
        cmd.env_remove(k);
    }
    // No one can answer in a console that isn't there, so nothing may ask in one. English, because
    // a few messages are recognised below.
    cmd.env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", ":").env("LANGUAGE", "en");
    if std::env::var_os("SSH_ASKPASS_REQUIRE").is_none() {
        cmd.env("SSH_ASKPASS_REQUIRE", "force"); // signing with an ssh key: a window, never the console
    }
    #[cfg(test)] // not this computer's settings, nor a repository around the temporary folder
    cmd.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CEILING_DIRECTORIES", std::env::temp_dir());
    Ok(cmd)
}

/// Everything a git has started (hooks, filters, a signer), to end it all at once.
#[cfg(windows)]
struct Tree(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Tree {
    /// A job, because following parents misses what a hook starts: the shell in between is gone by then.
    fn of(child: &Child) -> Self {
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        // SAFETY: plain calls; the handle of a child we hold is open. If they fail, `end` ends git alone.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            AssignProcessToJobObject(job, std::os::windows::io::AsRawHandle::as_raw_handle(child));
            Self(job)
        }
    }
    fn end(&self, child: &mut Child) {
        // SAFETY: our own handle, open until drop.
        unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1) };
        let _ = child.kill();
    }
}

#[cfg(windows)]
impl Drop for Tree {
    fn drop(&mut self) {
        // SAFETY: closed once. What is still in the job goes on.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(unix)]
struct Tree;

#[cfg(unix)]
impl Tree {
    fn of(_: &Child) -> Self {
        Self
    }
    fn end(&self, child: &mut Child) {
        // SAFETY: signals to the group `until` made, whose leader isn't waited for yet.
        let tell = |child: &Child, signal| unsafe { libc::killpg(child.id() as i32, signal) };
        tell(child, libc::SIGTERM); // git takes its lock files away on this one
        for _ in 0..100 {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        tell(child, libc::SIGKILL);
    }
}

/// Reads a pipe in the background: what came so far, and a word at each piece.
fn drain(from: Option<impl Read + Send + 'static>) -> (Arc<Mutex<Vec<u8>>>, Receiver<()>) {
    let all = Arc::new(Mutex::new(Vec::new()));
    let (tx, rx) = channel();
    let to = all.clone();
    std::thread::spawn(move || {
        let Some(mut from) = from else { return };
        let mut buf = vec![0; 64 << 10];
        while let Ok(n @ 1..) = from.read(&mut buf) {
            to.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(&buf[..n]);
            let _ = tx.send(());
        }
    });
    (all, rx)
}

fn run(cmd: Command, input: &str) -> Result<Output> {
    until(cmd, input, &AtomicBool::new(false))
}

/// Runs git to its end, or until `stop` is set, which ends all it has started.
fn until(mut cmd: Command, input: &str, stop: &AtomicBool) -> Result<Output> {
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd.spawn().context("git didn't start")?;
    let tree = Tree::of(&child);
    let (to, input) = (child.stdin.take(), input.to_string());
    std::thread::spawn(move || {
        if let Some(mut to) = to {
            let _ = to.write_all(input.as_bytes()); // git may have ended already; its answer says why
        }
    });
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let mut nap = 1;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if stop.load(Relaxed) {
            tree.end(&mut child);
            break child.wait()?;
        }
        std::thread::sleep(Duration::from_millis(nap));
        nap = (nap * 2).min(20);
    };
    // The last of the output is still on its way. A hook can leave something running that holds
    // the pipes open for as long as it likes, though, so only while more keeps coming.
    let ended = Instant::now();
    let all = |(all, more): (Arc<Mutex<Vec<u8>>>, Receiver<()>)| {
        while more.recv_timeout(Duration::from_millis(500)).is_ok() && ended.elapsed() < Duration::from_secs(5) {}
        std::mem::take(&mut *all.lock().unwrap_or_else(|e| e.into_inner()))
    };
    Ok(Output { status, stdout: all(out), stderr: all(err) })
}

/// For what only looks: writes nothing, runs no hook, downloads nothing.
fn read(folder: &Path, args: &[&str]) -> Result<Output> {
    let mut all = vec!["--no-optional-locks", "-c", "core.hooksPath=/dev/null"];
    all.extend(args);
    let mut cmd = git(folder, &all)?;
    cmd.env("GIT_NO_LAZY_FETCH", "1");
    run(cmd, "")
}

/// What git said, wherever it said it.
fn said(out: &Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr);
    let all = if err.trim().is_empty() { String::from_utf8_lossy(&out.stdout) } else { err };
    all.trim().to_string()
}

/// An error in plain words on the first line, then git's own.
fn done(out: Output, plain: &str) -> Result<Output> {
    if !out.status.success() {
        bail!("{plain}\n{}", said(&out));
    }
    Ok(out)
}

fn state(folder: &Path) -> Result<Repo> {
    let mut r = Repo::default();
    if programs::find("git", folder).is_none() {
        return Ok(r);
    }
    r.installed = true;
    let out = read(folder, &["rev-parse", "--show-prefix", "--absolute-git-dir"])?;
    if !out.status.success() {
        let why = said(&out);
        // A repository further up that git won't use, being someone else's, is none of this folder's.
        if why.contains("not a git repository") || why.contains("dubious ownership") && !folder.join(".git").exists() {
            return Ok(r);
        }
        bail!("Git can't use this folder.\n{why}");
    }
    r.repo = true;
    let out = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut lines = out.lines();
    let prefix = lines.next().unwrap_or_default();
    r.dir = PathBuf::from(lines.next().unwrap_or_default());
    r.part = !prefix.is_empty();
    r.busy = [
        ("rebase-merge", "rebase"), ("rebase-apply", "rebase"), ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"), ("REVERT_HEAD", "revert"),
    ].iter().find(|(f, _)| r.dir.join(f).exists()).map(|(_, what)| *what);

    // Submodules are repositories of their own, with settings of their own: git isn't let into them.
    let out = read(folder, &["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all", "--ignore-submodules=dirty", "--", "."])?;
    parse(&done(out, "Git couldn't list the changes.")?.stdout, prefix, folder, &mut r);

    // Where files have no such mark (Windows), it is only in what is staged, and a commit by name leaves it out.
    if r.files.iter().any(|f| f.bit) && read(folder, &["config", "--type=bool", "core.filemode"])?.stdout.starts_with(b"false") {
        for f in r.files.iter_mut().filter(|f| f.bit && f.why.is_none()) {
            f.why = Some("Whether it may be run as a program was changed in Git only. Commit that in a terminal");
        }
    }

    let out = read(folder, &["for-each-ref", "--sort=-committerdate", "--format=%(refname:lstrip=2)", "refs/heads"])?;
    r.branches = String::from_utf8_lossy(&done(out, "Git couldn't list the branches.")?.stdout).lines().map(Into::into).collect();
    Ok(r)
}

/// Reads `git status --porcelain=v2 -z --branch`. Its paths start at the top of the repository;
/// `prefix` is the open folder's place in it ("" or "sub/").
fn parse(raw: &[u8], prefix: &str, folder: &Path, r: &mut Repo) {
    let here = |raw: &[u8]| std::str::from_utf8(raw).ok()?.strip_prefix(prefix).map(str::to_string);
    let mut taken = HashSet::new(); // out of git, by what is staged
    let mut parts = raw.split(|b| *b == 0).filter(|p| !p.is_empty());
    while let Some(line) = parts.next() {
        if let Some(head) = line.strip_prefix(b"# ") {
            let head = String::from_utf8_lossy(head);
            match head.split_once(' ') {
                Some(("branch.oid", id)) if id != "(initial)" => r.head = Some(id.chars().take(7).collect()),
                Some(("branch.head", name)) if name != "(detached)" => r.branch = Some(name.to_string()),
                _ => {}
            }
            continue;
        }
        // How many words come before the path, which may itself hold spaces.
        let words = match line[0] {
            b'1' => 8,
            b'2' => 9,
            b'u' => 10,
            b'?' => 1,
            _ => continue,
        };
        let from = (line[0] == b'2').then(|| parts.next().unwrap_or_default());
        let mut fields = line.splitn(words + 1, |b| *b == b' ');
        let xy = if words > 1 { fields.nth(1).unwrap_or_default() } else { b"??".as_slice() };
        let sub = if words > 1 { fields.next().unwrap_or_default() } else { b"N...".as_slice() };
        let Some(path) = fields.last() else { continue };
        let Some(path) = here(path) else {
            r.more += 1;
            continue;
        };
        // Orbis's own index and history. They change all the time and mean nothing elsewhere.
        if path.split('/').next() == Some(META_DIR) {
            continue;
        }
        // Taken out of git but still on disk is reported twice: as removed, then as untracked.
        if xy == b"??" && taken.contains(&path) {
            continue;
        }
        let &[x, y] = xy else { continue };
        let copied = from.is_some() && line.split(|b| *b == b' ').nth(8).is_some_and(|score| score.starts_with(b"C"));
        let from = from.filter(|_| !copied).and_then(here);
        let kind = match (x, y) {
            _ if from.is_some() => "renamed",
            _ if line[0] == b'u' => "changed",
            (b'?', _) | (b'A', _) | (b'.', b'A') => "new",
            _ if copied => "new",
            (b'D', _) | (_, b'D') => "removed",
            _ => "changed",
        };
        if x == b'D' {
            taken.insert(path.clone());
        }
        let real = |p: &str| std::fs::canonicalize(folder.join(p)).ok();
        let recased = from.as_ref().is_some_and(|f| f.to_lowercase() == path.to_lowercase() && real(f).is_some() && real(f) == real(&path));
        // In the last commit, staged, on disk. The last two are the same where files have no such marks.
        let modes: Vec<&[u8]> = line.split(|b| *b == b' ').skip(3).take(3).collect();
        let (exec, link) = (b"100755".as_slice(), b"120000".as_slice());
        let (mode, bit) = match (line[0], modes.as_slice()) {
            (b'1' | b'2', &[was, staged, now]) => {
                let mode = if was == now || was == b"000000" || now == b"000000" {
                    None
                } else if now == link {
                    Some("It became a link")
                } else if was == link {
                    Some("It was a link and is a file now")
                } else if now == exec {
                    Some("It may be run as a program now")
                } else if was == exec {
                    Some("It may no longer be run as a program")
                } else {
                    None
                };
                (mode, staged == exec && was != exec || was == exec && staged == b"100644")
            }
            _ => (None, false),
        };
        let why = if line[0] == b'u' {
            Some("It has a conflict to settle first")
        } else if sub.starts_with(b"S") || path.ends_with('/') {
            Some("It is a repository of its own")
        } else if recased {
            Some("Only the case of its name changed. Commit that in a terminal")
        } else if x == b'D' && folder.join(&path).symlink_metadata().is_ok() {
            // Committing it by name would put the file back into git.
            Some("It was taken out of Git and kept on disk. Commit that in a terminal")
        } else if x == b'A' && y == b'D' {
            Some("It was added to Git and then deleted")
        } else {
            None
        };
        let staged = match (x, y) {
            (b'.' | b'?', _) => "no",
            (_, b'.') => "yes",
            _ => "part",
        };
        r.files.push(File { path, from, kind, staged, why, mode, untracked: x == b'?', bit });
    }
    r.files.sort_by(|a, b| a.path.cmp(&b.path));
}

/// A path the page sent, on disk. Links are not followed out of the folder.
fn inside(folder: &Path, path: &str) -> Result<PathBuf> {
    let abs = folder.join(path);
    let plain = !path.is_empty() && Path::new(path).components().all(|c| matches!(c, Component::Normal(_)));
    let up = abs.ancestors().skip(1).find(|p| p.exists());
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    if !plain || !up.and_then(real).is_some_and(|p| real(folder).is_some_and(|f| p.starts_with(f))) {
        bail!("{path:?} isn't in this folder");
    }
    Ok(abs)
}

fn side(raw: Vec<u8>) -> Side {
    let size = raw.len() as u64;
    if raw.contains(&0) {
        return Side { kind: "binary", text: String::new(), size };
    }
    match String::from_utf8(raw) {
        Ok(text) => Side { kind: "text", text, size },
        Err(e) => Side { kind: "odd", text: String::from_utf8_lossy(e.as_bytes()).into_owned(), size },
    }
}

/// The file in the last commit (under its old name, if renamed), and the file on disk.
fn compare(folder: &Path, path: &str, from: Option<&str>) -> Result<Both> {
    let none = || Side { kind: "none", text: String::new(), size: 0 };
    let big = |size| Side { kind: "big", text: String::new(), size };
    let abs = inside(folder, path)?;
    let mut old = none();
    let out = read(folder, &["ls-tree", "-z", "--long", "HEAD", "--", from.unwrap_or(path)])?;
    if out.status.success() {
        // "100644 blob <id> <size>\t<path>"; nothing if the commit has no such file
        let line = String::from_utf8_lossy(&out.stdout).into_owned();
        let words: Vec<&str> = line.split('\t').next().unwrap_or_default().split_whitespace().collect();
        if let &[_, "blob", id, size] = words.as_slice() {
            let size = size.parse().unwrap_or(u64::MAX);
            old = if size > MAX_TEXT { big(size) } else { side(done(read(folder, &["cat-file", "blob", id])?, "Git couldn't read the old version.")?.stdout) };
        }
    } else if read(folder, &["rev-parse", "--verify", "--quiet", "HEAD"])?.status.success() {
        bail!("Git couldn't read the old version.\n{}", said(&out));
    } // else there is no commit yet
    let mut new = match abs.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => none(),
        Err(e) => return Err(e).with_context(|| format!("open {path}")),
        // Git keeps where a link points, not what is there.
        Ok(m) if m.is_symlink() => side(std::fs::read_link(&abs)?.to_string_lossy().into_owned().into_bytes()),
        Ok(m) if !m.is_file() => none(),
        Ok(m) if m.len() > MAX_TEXT => big(m.len()),
        Ok(_) => side(std::fs::read(&abs).with_context(|| format!("open {path}"))?),
    };
    // Where git changes line ends itself on the way in (core.autocrlf, .gitattributes), they are no change.
    if old.kind == "text" && new.kind == "text" && new.text.contains("\r\n") && !old.text.contains("\r\n") {
        let as_git = read(folder, &["hash-object", "--", path])?.stdout;
        if as_git != read(folder, &["hash-object", "--no-filters", "--", path])?.stdout {
            new.text = new.text.replace("\r\n", "\n");
        }
    }
    Ok(Both { old, new })
}

const PATHS: [&str; 2] = ["--pathspec-from-file=-", "--pathspec-file-nul"];

/// Commits these files as they are on disk, and only these: the new commit's short id.
///
/// `git commit --only` starts from the last commit, not from what is staged, and takes the named
/// files from disk. Anything staged elsewhere is not in the commit and is still staged after it.
/// A ticked file of which only a part was staged goes in whole, which the pane says beside it.
/// Files git doesn't know yet can't be named to it, so they are first added as "to be added",
/// without their content, and that is taken back if there is no commit after all.
fn commit(folder: &Path, paths: &[String], message: &str, stop: &AtomicBool) -> Result<String> {
    let now = state(folder)?;
    if let Some(what) = now.busy {
        bail!("A {what} is in progress. Finish it in a terminal first.");
    }
    if message.trim().is_empty() || paths.is_empty() {
        bail!("Choose at least one file and write what changed.");
    }
    let (mut names, mut new, mut reused) = (String::new(), String::new(), String::new());
    for p in paths {
        // Only what the list shows: the page can't name anything else.
        let f = now.files.iter().find(|f| f.path == *p && f.why.is_none());
        let f = f.with_context(|| format!("{p} has nothing to commit any more. Look at the list again."))?;
        // The old name goes in as gone. If a file has that name again it is another one, with a row of its own.
        if let Some(n) = &f.from {
            let to = if folder.join(n).symlink_metadata().is_err() { &mut names } else { &mut reused };
            to.push_str(n);
            to.push('\0');
        }
        names.push_str(&f.path);
        names.push('\0');
        if f.untracked {
            new.push_str(&f.path);
            new.push('\0');
        }
    }
    let with = |args: &[&str], input: &str| until(git(folder, &[args, PATHS.as_slice()].concat())?, input, stop);
    // Not `reset`, which would also take back a rename staged from the same name.
    let undo = || if new.is_empty() { Ok(()) } else { run(git(folder, &["update-index", "--force-remove", "-z", "--stdin"])?, &new).map(drop) };
    let held = Held::before(&now);
    if !new.is_empty() {
        let out = with(&["add", "--intent-to-add"], &new)?;
        if !out.status.success() {
            undo()?;
        }
        done(out, "Git couldn't add the new files.")?;
    }
    let out = with(&["commit", "--quiet", "--only", "-m", message], &names);
    let ok = out.as_ref().is_ok_and(|o| o.status.success());
    // Stopped after the commit was made, it is made.
    let made = ok || stop.load(Relaxed) && {
        let tip = read(folder, &["rev-parse", "--verify", "--quiet", "HEAD"])?.stdout;
        now.head.as_ref().map_or(!tip.is_empty(), |h| !tip.starts_with(h.as_bytes()))
    };
    if !made {
        if stop.load(Relaxed) {
            held.release();
        }
        undo()?;
        if stop.load(Relaxed) {
            bail!("Stopped. Nothing was committed.");
        }
    }
    let out = out?;
    if !made {
        let why = said(&out);
        if ["tell me who you are", "empty ident name", "auto-detect email", "no email was given", "no name was given"].iter().any(|s| why.contains(s)) {
            bail!("Git doesn't know who you are yet. Run these two in a terminal, once, with your own name and address. Then commit again.\ngit config --global user.name \"Your Name\"\ngit config --global user.email \"you@example.com\"");
        }
        if why.contains("ssh_askpass") {
            bail!("Git couldn't ask for your key's passphrase. Add the key to ssh-agent, or commit in a terminal.\n{why}");
        }
        // A hook speaks for itself; git adds nothing.
        let own = why.lines().any(|l| l.starts_with("fatal:") || l.starts_with("error:")) || why.contains("nothing to commit") || why.contains("no changes added");
        bail!("{}\n{why}", if own { "Git didn't commit. Your files are as they were." } else { "A check in this repository (a commit hook) refused the commit." });
    }
    if !reused.is_empty() {
        run(git(folder, &["reset", "--quiet", PATHS[0], PATHS[1]])?, &reused)?; // so it is a changed file, not one half taken out
    }
    let id = done(read(folder, &["rev-parse", "--short", "HEAD"])?, "The commit is made, but Git couldn't name it.")?;
    Ok(String::from_utf8_lossy(&id.stdout).trim().to_string())
}

/// The lock git takes before it changes anything. Ended by force, git leaves it behind, and then
/// refuses everything until it is gone.
struct Held(Option<PathBuf>);

impl Held {
    fn before(r: &Repo) -> Self {
        Self(Some(r.dir.join("index.lock")).filter(|p| !p.exists()))
    }
    /// Only for a git that was stopped before it was done: until then the lock can be no one else's.
    fn release(self) {
        if let Some(p) = self.0 {
            let _ = std::fs::remove_file(p); // mostly there is none
        }
    }
}

/// Goes to a branch, or makes one here and goes to it. Changes that aren't committed come along;
/// where they, or files git ignores, would be overwritten, git refuses. Gives back what there is to
/// warn of: commits left behind on no branch, or a hook that failed after the switch.
fn switch(folder: &Path, name: &str, new: bool, stop: &AtomicBool) -> Result<String> {
    let now = state(folder)?;
    if let Some(what) = now.busy {
        bail!("A {what} is in progress. Finish it in a terminal first.");
    }
    // Git's own rules for names. They leave out a leading "-", so a name can't be an option.
    if !read(folder, &["check-ref-format", "--branch", name])?.status.success() {
        bail!("“{name}” can't be the name of a branch. Leave out spaces and signs like ~ ^ : ? * [ and don't start with a dash.");
    }
    if !new && !now.branches.iter().any(|b| b == name) {
        bail!("There is no branch “{name}” any more.");
    }
    let held = Held::before(&now);
    let out = until(git(folder, &["switch", "--no-overwrite-ignore", if new { "--create" } else { "--no-guess" }, name])?, "", stop)?;
    if !out.status.success() {
        // Git takes the answer of a hook that runs after the switch for its own.
        let on = read(folder, &["symbolic-ref", "--quiet", "--short", "HEAD"])?.stdout;
        let there = now.branch.as_deref() != Some(name) && String::from_utf8_lossy(&on).trim() == name;
        if there && stop.load(Relaxed) {
            return Ok("You stopped what was still running after the switch.".into());
        } else if there {
            return Ok(format!("A check that runs after the switch (a hook) reported a problem:\n{}", said(&out)));
        } else if stop.load(Relaxed) {
            held.release();
            let still = now.branch.as_ref().map_or("not on a branch".into(), |b| format!("on {b}"));
            let all = |r: &Repo| r.files.iter().map(|f| (f.path.clone(), f.kind, f.staged)).collect::<Vec<_>>();
            if all(&now) == all(&state(folder)?) {
                bail!("Stopped. You are still {still}, and no file was changed.");
            }
            bail!("Stopped partway. You are still {still}, but some files are already as they are on {name}, or half written. The list shows them as changed.");
        }
    }
    let plain = if said(&out).contains("would be overwritten") {
        "Git didn't switch, because that would overwrite work you haven't committed. Nothing was changed. Commit it first, then switch."
    } else {
        "Git didn't switch."
    };
    let out = done(out, plain)?;
    Ok(if now.branch.is_none() && !new && now.head.is_some() { said(&out) } else { String::new() })
}

fn init(folder: &Path) -> Result<()> {
    if state(folder)?.repo {
        bail!("This folder is already in a Git repository.");
    }
    done(run(git(folder, &["init", "--quiet"])?, "")?, "Git couldn't start a repository here.")?;
    // Keeps Orbis's index and history out of a `git add .` typed elsewhere, without a file among the notes.
    let out = done(read(folder, &["rev-parse", "--git-path", "info/exclude"])?, "Git couldn't find its settings.")?;
    let file = folder.join(String::from_utf8_lossy(&out.stdout).trim());
    std::fs::create_dir_all(file.parent().context("no folder for Git's settings")?)?;
    let mut file = std::fs::File::options().create(true).append(true).open(file)?;
    Ok(writeln!(file, "/{META_DIR}/")?)
}

/// Whether `folder` is in a repository, going up as far as the home folder or the drive: a
/// repository of either isn't about these files.
fn here(folder: &Path, home: &Path) -> bool {
    folder.ancestors().take_while(|d| d.parent().is_some() && !home.starts_with(d)).any(|d| d.join(".git").exists())
}

/// The folder further up whose repository, and so whose settings, git would use for this one.
fn above(folder: &Path) -> Option<&Path> {
    folder.ancestors().find(|d| d.join(".git").exists()).filter(|d| *d != folder)
}

#[derive(Serialize)]
pub struct Place {
    /// Whether the sidebar offers Git.
    here: bool,
    above: Option<String>,
}

/// Looks for a name and runs nothing, so it needs no trust.
#[tauri::command(async)]
pub fn git_here(app: State<App>) -> Place {
    let f = app.folder();
    let root = &f.ix.v.root;
    Place { here: here(root, &std::env::home_dir().unwrap_or_default()), above: above(root).map(|p| p.to_string_lossy().into_owned()) }
}

#[tauri::command(async)]
pub fn git_state(app: State<App>) -> Cmd<Repo> {
    let f = text(app.trusted())?;
    let mut r = text(state(&f.ix.v.root))?;
    r.more += r.files.len().saturating_sub(MAX_FILES);
    r.files.truncate(MAX_FILES);
    Ok(r)
}

#[tauri::command(async)]
pub fn git_compare(app: State<App>, path: String, from: Option<String>) -> Cmd<Both> {
    text(compare(&text(app.trusted())?.ix.v.root, &path, from.as_deref()))
}

/// Git may have changed any file. The answer matters more than the index, which heals itself.
fn refresh(handle: &AppHandle, f: &Folder) {
    if let Err(e) = f.ix.sync() {
        eprintln!("orbis: sync after git: {e:#}");
    }
    changed(handle, Vec::new());
}

/// Set by `git_stop` for the commit or switch that is running. The pane does one at a time.
static STOP: AtomicBool = AtomicBool::new(false);

/// Ends the commit or switch that is running, and what it started. That one then says how things are.
#[tauri::command(async)]
pub fn git_stop(app: State<App>) -> Cmd<()> {
    text(app.trusted())?;
    STOP.store(true, Relaxed);
    Ok(())
}

/// No lock and no time limit: signing may wait for a passphrase in a window of its own, and
/// saving must go on meanwhile.
#[tauri::command(async)]
pub fn git_commit(handle: AppHandle, app: State<App>, paths: Vec<String>, message: String) -> Cmd<String> {
    let f = text(app.trusted())?;
    STOP.store(false, Relaxed);
    let id = commit(&f.ix.v.root, &paths, &message, &STOP);
    refresh(&handle, &f); // a hook may have rewritten files, even one that then refused
    text(id)
}

#[tauri::command(async)]
pub fn git_switch(handle: AppHandle, app: State<App>, name: String, new: bool) -> Cmd<String> {
    let f = text(app.trusted())?;
    STOP.store(false, Relaxed);
    let left = {
        // No one saves into a file while git replaces it. If that takes long, there is Stop.
        let mut written = lock(&f.saves);
        let _files = text(f.ix.v.lock())?;
        written.clear();
        switch(&f.ix.v.root, &name, new, &STOP)
    };
    refresh(&handle, &f);
    text(left)
}

#[tauri::command(async)]
pub fn git_init(app: State<App>) -> Cmd<()> {
    text(init(&text(app.trusted())?.ix.v.root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn commit(d: &Path, paths: &[String], message: &str) -> Result<String> {
        super::commit(d, paths, message, &AtomicBool::new(false))
    }

    fn switch(d: &Path, name: &str, new: bool) -> Result<String> {
        super::switch(d, name, new, &AtomicBool::new(false))
    }

    /// Runs `f` and presses Stop after a while: what it said, which has to come soon after.
    fn stopped<T: Send>(f: impl FnOnce(&AtomicBool) -> T + Send) -> T {
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            let work = s.spawn(|| f(&stop));
            std::thread::sleep(Duration::from_secs(4));
            stop.store(true, Relaxed);
            let at = Instant::now();
            let said = work.join().unwrap();
            assert!(at.elapsed() < Duration::from_secs(15), "{:?}", at.elapsed());
            said
        })
    }

    /// Git as a person would run it, in a repository of its own.
    fn sh(dir: &Path, args: &[&str]) -> String {
        let out = run(git(dir, args).unwrap(), "").unwrap();
        assert!(out.status.success(), "{args:?}: {}", said(&out));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// A repository with a.md and "sub/b c.md" committed on main.
    fn repo() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        sh(d, &["init", "-q"]);
        sh(d, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        for (k, v) in [("user.name", "Test"), ("user.email", "t@example.com"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
            sh(d, &["config", k, v]);
        }
        fs::create_dir(d.join("sub")).unwrap();
        fs::write(d.join("a.md"), "one\n").unwrap();
        fs::write(d.join("sub/b c.md"), "b\n").unwrap();
        sh(d, &["add", "."]);
        sh(d, &["commit", "-qm", "first"]);
        tmp
    }

    fn list(dir: &Path) -> Vec<String> {
        state(dir).unwrap().files.iter().map(|f| format!("{} {} {}{}", f.kind, f.staged, f.path, if f.why.is_some() { " !" } else { "" })).collect()
    }

    fn own(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    fn hook(dir: &Path, name: &str, body: &str) {
        let p = dir.join(".git/hooks").join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_repository_is_started_only_where_there_is_none() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let r = state(d).unwrap();
        assert!(r.installed && !r.repo && r.files.is_empty());
        init(d).unwrap();
        assert!(init(d).is_err());
        fs::create_dir(d.join(META_DIR)).unwrap();
        fs::write(d.join(META_DIR).join("index.db"), "x").unwrap();
        fs::write(d.join("note.md"), "x").unwrap();
        let r = state(d).unwrap();
        assert!(r.repo && !r.part && r.head.is_none() && r.branch.is_some() && r.branches.is_empty());
        assert_eq!(list(d), ["new no note.md"]);
        // Git's own view leaves Orbis's folder out too.
        assert!(!sh(d, &["status", "--porcelain", "-uall"]).contains(META_DIR));
        assert_eq!(compare(d, "note.md", None).unwrap().old.kind, "none");
    }

    #[test]
    fn lists_every_kind_of_change() {
        let tmp = repo();
        let d = tmp.path();
        assert!(list(d).is_empty());
        for n in ["gone.md", "old name.md", "part.md", "kept.md"] {
            fs::write(d.join(n), format!("{n}\nsome lines\nto tell\nthem apart\n")).unwrap();
        }
        sh(d, &["add", "."]);
        sh(d, &["commit", "-qm", "more"]);
        fs::write(d.join("a.md"), "two\n").unwrap();
        fs::remove_file(d.join("gone.md")).unwrap();
        sh(d, &["mv", "old name.md", "नोट é.md"]);
        fs::write(d.join("part.md"), "1").unwrap();
        sh(d, &["add", "part.md"]);
        fs::write(d.join("part.md"), "2").unwrap();
        sh(d, &["rm", "-q", "--cached", "kept.md"]);
        fs::write(d.join("-rf"), "x").unwrap();
        fs::create_dir_all(d.join(META_DIR)).unwrap();
        fs::write(d.join(META_DIR).join("lock"), "").unwrap();
        fs::create_dir(d.join("other")).unwrap();
        sh(&d.join("other"), &["init", "-q"]);
        fs::write(d.join("other/x"), "x").unwrap();
        assert_eq!(list(d), [
            "new no -rf", "changed no a.md", "removed no gone.md", "removed yes kept.md !", "new no other/ !", "changed part part.md", "renamed yes नोट é.md",
        ]);
        let r = state(d).unwrap();
        assert_eq!(r.files[6].from.as_deref(), Some("old name.md"));
        assert_eq!((r.branch.as_deref(), r.busy, r.more), (Some("main"), None, 0));
        assert!(commit(d, &own(&["kept.md"]), "x").is_err());
    }

    #[test]
    fn commits_the_ticked_files_and_nothing_else() {
        let tmp = repo();
        let d = tmp.path();
        fs::write(d.join("a.md"), "two\n").unwrap();
        fs::write(d.join("staged.md"), "staged elsewhere\n").unwrap();
        sh(d, &["add", "staged.md"]);
        sh(d, &["mv", "sub/b c.md", "sub/b d.md"]);
        fs::write(d.join("-rf"), "x\n").unwrap();
        fs::write(d.join("left.md"), "x\n").unwrap();
        let id = commit(d, &own(&["-rf", "a.md", "sub/b d.md"]), "# A heading\n\nand --more").unwrap();
        assert!(sh(d, &["rev-parse", "HEAD"]).starts_with(&id));
        assert_eq!(sh(d, &["log", "-1", "--format=%B"]).trim(), "# A heading\n\nand --more");
        assert_eq!(sh(d, &["show", "--format=", "--name-status", "--no-renames"]), "A\t-rf\nM\ta.md\nD\tsub/b c.md\nA\tsub/b d.md\n");
        assert_eq!(list(d), ["new no left.md", "new yes staged.md"]);
        fs::remove_file(d.join("a.md")).unwrap();
        commit(d, &own(&["a.md"]), "gone").unwrap();
        assert_eq!(list(d), ["new no left.md", "new yes staged.md"]);
        for bad in ["a.md", "nothing.md", "../x", "."] {
            assert!(commit(d, &own(&[bad]), "x").is_err(), "{bad}");
        }
        assert!(commit(d, &own(&["left.md"]), " \n").is_err());
        assert!(commit(d, &[], "x").is_err());
    }

    #[test]
    fn a_refused_commit_leaves_everything_as_it_was() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        init(d).unwrap();
        fs::write(d.join("a.md"), "x\n").unwrap();
        sh(d, &["config", "user.useConfigOnly", "true"]); // or git may guess an address from the computer's name
        let e = commit(d, &own(&["a.md"]), "x").unwrap_err().to_string();
        assert!(e.starts_with("Git doesn't know who you are"), "{e}");
        assert_eq!(list(d), ["new no a.md"]);
        sh(d, &["config", "user.name", "Test"]);
        sh(d, &["config", "user.email", "t@example.com"]);
        sh(d, &["config", "commit.gpgsign", "false"]);
        hook(d, "pre-commit", "echo 'Too many words' >&2; exit 1");
        let e = commit(d, &own(&["a.md"]), "x").unwrap_err().to_string();
        assert!(e.contains("hook") && e.ends_with("\nToo many words"), "{e}");
        assert_eq!(list(d), ["new no a.md"]);
        assert!(state(d).unwrap().files[0].untracked, "it is not left half added");
        fs::remove_file(d.join(".git/hooks/pre-commit")).unwrap();
        commit(d, &own(&["a.md"]), "x").unwrap();
        assert!(list(d).is_empty());
    }

    #[test]
    fn a_part_of_a_repository_shows_only_itself() {
        let tmp = repo();
        let sub = tmp.path().join("sub");
        fs::write(tmp.path().join("a.md"), "two\n").unwrap();
        fs::write(sub.join("b c.md"), "changed\n").unwrap();
        fs::write(sub.join("new.md"), "new\n").unwrap();
        assert!(state(&sub).unwrap().part);
        assert_eq!(list(&sub), ["changed no b c.md", "new no new.md"]);
        assert_eq!(compare(&sub, "b c.md", None).unwrap().old.text, "b\n");
        commit(&sub, &own(&["b c.md", "new.md"]), "sub").unwrap();
        assert!(list(&sub).is_empty());
        assert_eq!(list(tmp.path()), ["changed no a.md"]);
        assert!(here(&sub, Path::new("/nowhere")) && !here(&sub, &sub.join("me")) && !here(&sub, tmp.path()));
        assert_eq!((above(&sub), above(tmp.path())), (Some(tmp.path()), None));
    }

    #[test]
    fn compares_with_the_last_commit() {
        let tmp = repo();
        let d = tmp.path();
        fs::write(d.join("a.md"), "one\r\ntwo\r\n").unwrap();
        let b = compare(d, "a.md", None).unwrap();
        assert_eq!((b.old.text.as_str(), b.new.text.as_str()), ("one\n", "one\r\ntwo\r\n"));
        fs::write(d.join("a.md"), b"caf\xe9\n").unwrap();
        let b = compare(d, "a.md", None).unwrap();
        assert_eq!((b.new.kind, b.new.text.as_str()), ("odd", "caf\u{fffd}\n"));
        fs::write(d.join("a.md"), b"\0\x01").unwrap();
        assert_eq!(compare(d, "a.md", None).unwrap().new.kind, "binary");
        fs::write(d.join("a.md"), vec![b'x'; MAX_TEXT as usize + 1]).unwrap();
        commit(d, &own(&["a.md"]), "big").unwrap();
        fs::remove_file(d.join("a.md")).unwrap();
        let b = compare(d, "a.md", None).unwrap();
        assert_eq!((b.old.kind, b.old.size, b.new.kind), ("big", MAX_TEXT + 1, "none"));
        sh(d, &["mv", "sub/b c.md", "moved.md"]);
        let b = compare(d, "moved.md", Some("sub/b c.md")).unwrap();
        assert_eq!((b.old.text.as_str(), b.new.text.as_str()), ("b\n", "b\n"));
        for bad in ["", "..", "../x", "sub/../../x", "/etc/passwd"] {
            assert!(compare(d, bad, None).is_err(), "{bad}");
        }
        #[cfg(windows)]
        assert!(compare(d, r"C:\Windows\win.ini", None).is_err());
    }

    #[test]
    #[cfg(unix)]
    fn a_link_shows_where_it_points() {
        let tmp = repo();
        let out = tempfile::tempdir().unwrap();
        fs::write(out.path().join("secret"), "secret").unwrap();
        std::os::unix::fs::symlink(out.path().join("secret"), tmp.path().join("link")).unwrap();
        std::os::unix::fs::symlink(out.path(), tmp.path().join("dir")).unwrap();
        assert!(compare(tmp.path(), "link", None).unwrap().new.text.ends_with("/secret"));
        assert!(compare(tmp.path(), "dir/secret", None).is_err());
    }

    #[test]
    fn switches_but_never_over_work() {
        let tmp = repo();
        let d = tmp.path();
        fs::write(d.join("a.md"), "on two\n").unwrap();
        assert_eq!(switch(d, "two", true).unwrap(), "", "changes come along");
        fs::write(d.join("ignored.txt"), "theirs\n").unwrap();
        commit(d, &own(&["a.md", "ignored.txt"]), "two").unwrap();
        switch(d, "main", false).unwrap();
        assert_eq!(fs::read_to_string(d.join("a.md")).unwrap(), "one\n");
        assert_eq!(state(d).unwrap().branches.len(), 2);

        fs::write(d.join("a.md"), "mine\n").unwrap();
        let e = switch(d, "two", false).unwrap_err().to_string();
        assert!(e.contains("overwrite work") && e.contains("a.md"), "{e}");
        assert_eq!(fs::read_to_string(d.join("a.md")).unwrap(), "mine\n");
        sh(d, &["restore", "a.md"]);
        // Git overwrites ignored files unless told not to.
        fs::write(d.join(".git/info/exclude"), "ignored.txt\n").unwrap();
        fs::write(d.join("ignored.txt"), "mine\n").unwrap();
        assert!(switch(d, "two", false).is_err());
        assert_eq!(fs::read_to_string(d.join("ignored.txt")).unwrap(), "mine\n");

        for bad in ["", "-f", "--force", "@{-1}", "a b", "HEAD", "a..b", "x\ny"] {
            assert!(switch(d, bad, true).is_err() && switch(d, bad, false).is_err(), "{bad:?}");
        }
        assert!(switch(d, "main", true).is_err() && switch(d, "none", false).is_err());
        assert_eq!(state(d).unwrap().branch.as_deref(), Some("main"));
    }

    #[test]
    fn on_no_branch_and_in_the_middle_of_a_merge() {
        let tmp = repo();
        let d = tmp.path();
        sh(d, &["switch", "-q", "--detach"]);
        fs::write(d.join("a.md"), "loose\n").unwrap();
        commit(d, &own(&["a.md"]), "loose").unwrap();
        assert!(state(d).unwrap().branch.is_none());
        let left = switch(d, "main", false).unwrap();
        assert!(left.contains("1 commit behind"), "{left}");

        sh(d, &["switch", "-qc", "two"]);
        fs::write(d.join("a.md"), "two\n").unwrap();
        sh(d, &["commit", "-qam", "two"]);
        sh(d, &["switch", "-q", "main"]);
        fs::write(d.join("a.md"), "main\n").unwrap();
        sh(d, &["commit", "-qam", "main"]);
        assert!(!run(git(d, &["merge", "-q", "two"]).unwrap(), "").unwrap().status.success());
        assert_eq!(state(d).unwrap().busy, Some("merge"));
        assert_eq!(list(d), ["changed part a.md !"]);
        assert!(commit(d, &own(&["a.md"]), "x").unwrap_err().to_string().contains("merge is in progress"));
        assert!(switch(d, "two", false).unwrap_err().to_string().contains("merge is in progress"));
    }

    #[test]
    fn a_new_file_at_a_renamed_ones_old_name_waits_for_its_own_tick() {
        let tmp = repo();
        let d = tmp.path();
        sh(d, &["mv", "a.md", "b.md"]);
        fs::write(d.join("a.md"), "not ticked\n").unwrap();
        assert_eq!(list(d), ["new no a.md", "renamed yes b.md"]);
        // Refused, the rename is still staged and the new file still unknown.
        hook(d, "pre-commit", "exit 1");
        assert!(commit(d, &own(&["a.md", "b.md"]), "x").is_err());
        assert_eq!(list(d), ["new no a.md", "renamed yes b.md"]);
        fs::remove_file(d.join(".git/hooks/pre-commit")).unwrap();
        commit(d, &own(&["b.md"]), "x").unwrap();
        assert_eq!(sh(d, &["show", "HEAD:a.md"]), "one\n");
        assert_eq!(sh(d, &["show", "HEAD:b.md"]), "one\n");
        assert_eq!(list(d), ["changed no a.md"]);
    }

    #[test]
    fn what_only_a_terminal_can_commit_is_said() {
        let tmp = repo();
        let d = tmp.path();
        sh(d, &["mv", "a.md", "A.md"]);
        let same = d.join("a.md").exists(); // not on Linux, where it is a rename like any other
        assert_eq!(list(d), [if same { "renamed yes A.md !" } else { "renamed yes A.md" }]);

        let tmp = repo();
        let d = tmp.path();
        sh(d, &["config", "core.filemode", "false"]);
        fs::write(d.join("new.sh"), "x\n").unwrap();
        sh(d, &["add", "--chmod=+x", "new.sh"]);
        sh(d, &["update-index", "--chmod=+x", "a.md"]);
        assert_eq!(list(d), ["changed yes a.md !", "new yes new.sh !"]);
        assert_eq!(state(d).unwrap().files[0].mode, Some("It may be run as a program now"));
        sh(d, &["config", "core.filemode", "true"]);
        assert!(!list(d).iter().any(|f| f.starts_with("new yes") && f.ends_with('!')), "then the files say it themselves");
    }

    #[test]
    fn line_ends_git_changes_itself_are_no_change() {
        let tmp = repo();
        let d = tmp.path();
        fs::write(d.join("a.md"), "one\r\ntwo\r\n").unwrap();
        assert_eq!(compare(d, "a.md", None).unwrap().new.text, "one\r\ntwo\r\n");
        sh(d, &["config", "core.autocrlf", "true"]);
        assert_eq!(compare(d, "a.md", None).unwrap().new.text, "one\ntwo\n");
    }

    #[test]
    fn a_missing_passphrase_window_is_explained() {
        let tmp = repo();
        let d = tmp.path();
        fs::write(d.join("a.md"), "two\n").unwrap();
        hook(d, "pre-commit", "echo 'ssh_askpass: exec(/usr/lib/ssh/ssh-askpass): No such file or directory' >&2; exit 1");
        let e = commit(d, &own(&["a.md"]), "x").unwrap_err().to_string();
        assert!(e.starts_with("Git couldn't ask for your key's passphrase.") && e.contains("No such file"), "{e}");
    }

    #[test]
    fn a_hook_that_fails_after_the_switch_does_not_hide_it() {
        let tmp = repo();
        let d = tmp.path();
        hook(d, "post-checkout", "echo 'git-lfs was not found' >&2; exit 2");
        let left = switch(d, "two", true).unwrap();
        assert!(left.contains("hook") && left.contains("git-lfs was not found"), "{left}");
        assert_eq!(state(d).unwrap().branch.as_deref(), Some("two"));
    }

    #[test]
    fn nothing_waits_for_what_a_hook_leaves_running() {
        let tmp = repo();
        let d = tmp.path();
        for h in ["post-checkout", "post-commit"] {
            hook(d, h, "cd /; sleep 40 &");
        }
        let at = Instant::now();
        switch(d, "two", true).unwrap();
        fs::write(d.join("a.md"), "two\n").unwrap();
        commit(d, &own(&["a.md"]), "x").unwrap();
        assert!(at.elapsed() < Duration::from_secs(30), "{:?}", at.elapsed());
    }

    #[test]
    fn stop_ends_a_slow_one_and_says_how_things_are() {
        let tmp = repo();
        let d = tmp.path();
        fs::write(d.join("new.md"), "x\n").unwrap();
        hook(d, "pre-commit", "sleep 60");
        let e = stopped(|s| super::commit(d, &own(&["new.md"]), "x", s)).unwrap_err().to_string();
        assert_eq!(e, "Stopped. Nothing was committed.");
        assert_eq!(list(d), ["new no new.md"]);
        assert!(state(d).unwrap().files[0].untracked);
        fs::remove_file(d.join(".git/hooks/pre-commit")).unwrap();
        commit(d, &own(&["new.md"]), "x").unwrap(); // no lock is left

        switch(d, "two", true).unwrap();
        fs::write(d.join("a.md"), "two\n").unwrap();
        commit(d, &own(&["a.md"]), "x").unwrap();
        // On the way back a filter is slow: git has not switched yet.
        fs::write(d.join(".git/info/attributes"), "a.md filter=slow\n").unwrap();
        sh(d, &["config", "filter.slow.smudge", "sleep 60; cat"]);
        let e = stopped(|s| super::switch(d, "main", false, s)).unwrap_err().to_string();
        assert!(e.starts_with("Stopped") && e.contains("still on two"), "{e}");
        assert_eq!(state(d).unwrap().branch.as_deref(), Some("two"));
        fs::remove_file(d.join(".git/info/attributes")).unwrap();
        sh(d, &["restore", "a.md"]);
        // This time what comes after is slow: git has switched.
        hook(d, "post-checkout", "sleep 60");
        let left = stopped(|s| super::switch(d, "main", false, s)).unwrap();
        assert!(left.starts_with("You stopped"), "{left}");
        assert_eq!((state(d).unwrap().branch.as_deref(), list(d).len()), (Some("main"), 0));
    }

    #[test]
    fn a_folder_full_of_new_files_is_read_quickly() {
        let raw: String = (0..50_000).map(|i| format!("? a rather long folder name/file {i}.md\0")).collect();
        let (mut r, at) = (Repo::default(), Instant::now());
        parse(raw.as_bytes(), "", Path::new("/none"), &mut r);
        assert_eq!(r.files.len(), 50_000);
        assert!(at.elapsed() < Duration::from_secs(10), "{:?}", at.elapsed());
    }

    /// A repository whose settings start programs. The last lines show that the traps do work.
    #[test]
    fn looking_runs_none_of_the_repositorys_programs() {
        let tmp = repo();
        let d = tmp.path();
        let ran = tempfile::tempdir().unwrap();
        let mark = |n: &str| format!("touch '{}/{n}'", ran.path().to_string_lossy().replace('\\', "/"));
        for (k, n) in [
            ("core.fsmonitor", "monitor"), ("diff.external", "external"), ("diff.x.command", "command"), ("diff.x.textconv", "textconv"),
            ("core.pager", "pager"), ("core.editor", "editor"), ("core.sshCommand", "ssh"), ("gpg.program", "gpg"), ("core.askPass", "ask"),
        ] {
            sh(d, &["config", k, &format!("{}; :", mark(n))]);
        }
        fs::write(d.join(".gitattributes"), "*.md diff=x\n").unwrap();
        for h in ["post-index-change", "post-checkout", "reference-transaction"] {
            hook(d, h, &mark("hook"));
        }
        let programs = || fs::read_dir(ran.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
        fs::write(d.join("a.md"), "two\n").unwrap();
        assert_eq!(list(d), ["new no .gitattributes", "changed no a.md"]);
        assert_eq!(compare(d, "a.md", None).unwrap().old.text, "one\n");
        assert!(switch(d, "a b", true).is_err());
        assert_eq!(programs(), Vec::<String>::new());

        let mut plain = programs::piped("git", &["status"], d).unwrap();
        plain.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
        run(plain, "").unwrap();
        assert!(programs().contains(&"monitor".to_string()));
    }
}
