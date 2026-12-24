//! Code help: language servers already on this computer, spoken to over pipes. The page is the
//! client (lib/lsp.ts); here a server is only found, started, passed messages and ended.
//!
//! A server runs code from the folder it looks at (build scripts, plugins), so it needs a trusted
//! folder and a click, never just an opened file. The page names a language from `LANGS`; it has
//! no way to give a program or an argument. The folder's own files still have a say in what runs:
//! rustup's rust-analyzer is the one its rust-toolchain.toml names, which can be a program in the
//! folder. Projects need that, and the trust question is about just that.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Serialize;
use tauri::State;
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::gui::{App, Cmd, text};
use crate::programs::{self, Tree};

/// Largest message taken from a server, and the most that may come before one.
const MAX_MESSAGE: usize = 64 << 20;
const MAX_HEADER: u64 = 8 << 10;

struct Lang {
    id: &'static str,
    name: &'static str,
    /// The first one installed is used.
    servers: &'static [(&'static str, &'static [&'static str])],
    /// What to install when there is none.
    install: &'static str,
}

const LANGS: &[Lang] = &[
    Lang { id: "rust", name: "Rust", servers: &[("rust-analyzer", &[])], install: "rust-analyzer" },
    Lang {
        id: "typescript",
        name: "JavaScript and TypeScript",
        servers: &[("typescript-language-server", &["--stdio"])],
        install: "typescript-language-server",
    },
    Lang {
        id: "python",
        name: "Python",
        servers: &[("pyright-langserver", &["--stdio"]), ("basedpyright-langserver", &["--stdio"]), ("pylsp", &[])],
        install: "pyright, basedpyright or pylsp",
    },
    Lang { id: "go", name: "Go", servers: &[("gopls", &[])], install: "gopls" },
    Lang { id: "c", name: "C and C++", servers: &[("clangd", &[])], install: "clangd" },
];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug)]
pub enum Out {
    Message(Vec<u8>),
    /// The server ended by itself; why, as far as it said. Nothing follows.
    Exit(String),
}

struct Server {
    lang: &'static str,
    tree: Tree,
    say: Sender<Vec<String>>,
}

#[derive(Default, Clone)]
pub struct Servers {
    open: Arc<Mutex<HashMap<u32, Server>>>,
    last: Arc<AtomicU32>,
}

impl Servers {
    fn start(&self, lang: &'static str, mut cmd: Command, out: impl Fn(Out) + Send + Sync + 'static) -> Result<u32> {
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let (mut child, tree) = Tree::start(&mut cmd)?; // on Windows one from npm is a batch file with node under it
        let mut stdin = child.stdin.take().context("no way to talk to it")?;
        let stdout = child.stdout.take().context("no way to hear it")?;
        let mut stderr = child.stderr.take().context("no way to hear it")?;
        let (say, said) = channel::<Vec<String>>();
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        lock(&self.open).insert(id, Server { lang, tree, say });

        // A server that isn't reading blocks its writer, so each has its own.
        std::thread::spawn(move || {
            for m in said.into_iter().flatten() {
                if stdin.write_all(&framed(&m)).and_then(|_| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        // Its log has to be read or it stops; the end of it says why a server gave up.
        let (logged, log) = channel::<Vec<u8>>();
        std::thread::spawn(move || {
            let (mut tail, mut buf) = (Vec::new(), [0; 4096]);
            while let Ok(n @ 1..) = stderr.read(&mut buf) {
                tail.extend_from_slice(&buf[..n]);
                tail.drain(..tail.len().saturating_sub(buf.len()));
            }
            let _ = logged.send(tail);
        });
        let out = Arc::new(out);
        let (ended, all_read) = channel::<Option<String>>();
        let (data, all) = (out.clone(), self.clone());
        std::thread::spawn(move || {
            let mut r = BufReader::new(stdout);
            let why = loop {
                match read_message(&mut r) {
                    Ok(Some(m)) => data(Out::Message(m)),
                    Ok(None) => break None,
                    Err(e) => break Some(format!("{e:#}")),
                }
            };
            let _ = ended.send(why);
            // Nothing more can come from it, so it must not stay behind.
            if let Some(s) = lock(&all.open).get(&id) {
                s.tree.kill();
            }
        });
        let all = self.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            // Something it started can hold the pipes open for long, so don't wait for that.
            let soon = Duration::from_millis(500);
            let why = all_read.recv_timeout(soon).ok().flatten();
            let log = log.recv_timeout(soon).unwrap_or_default();
            let gone = lock(&all.open).remove(&id);
            if let Some(s) = gone {
                s.tree.kill(); // what it started may still go on
                out(Out::Exit(last_words(&log).or(why).unwrap_or_default()));
            }
        });
        Ok(id)
    }

    fn close_if(&self, which: impl Fn(u32, &Server) -> bool) {
        lock(&self.open).retain(|id, s| {
            let close = which(*id, s);
            if close {
                s.tree.kill();
            }
            !close
        });
    }

    pub fn close_all(&self) {
        self.close_if(|_, _| true);
    }
}

fn framed(message: &str) -> Vec<u8> {
    format!("Content-Length: {}\r\n\r\n{message}", message.len()).into_bytes()
}

/// The next message, or None if the server ended after a whole one.
fn read_message(r: &mut impl BufRead) -> Result<Option<Vec<u8>>> {
    let (mut size, mut left) = (None, MAX_HEADER);
    loop {
        let mut line = Vec::new();
        let n = r.by_ref().take(left).read_until(b'\n', &mut line)?;
        if n == 0 && left == MAX_HEADER {
            return Ok(None);
        }
        left -= n as u64;
        let line = line.strip_suffix(b"\n").context("it sent something that isn't a message")?;
        let line = std::str::from_utf8(line)?.trim_end();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').context("it sent something that isn't a message")?;
        if name.eq_ignore_ascii_case("content-length") {
            size = Some(value.trim().parse::<usize>().context("it sent a message without a length")?);
        }
    }
    let size = size.context("it sent a message without a length")?;
    if size > MAX_MESSAGE {
        bail!("it sent a message that is too big");
    }
    let mut body = Vec::new(); // grows with what arrives, not with what was promised
    r.by_ref().take(size as u64).read_to_end(&mut body)?;
    if body.len() < size {
        bail!("it ended in the middle of a message");
    }
    Ok(Some(body))
}

/// The part of a log worth showing: from the first line with an error, else the last line.
fn last_words(log: &[u8]) -> Option<String> {
    let log = String::from_utf8_lossy(log);
    let lines: Vec<&str> = log.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let from = lines.iter().position(|l| l.to_lowercase().contains("error")).or(lines.len().checked_sub(1))?;
    Some(lines[from..].iter().take(2).copied().collect::<Vec<_>>().join(" ").chars().take(300).collect())
}

#[derive(Serialize)]
pub struct Started {
    id: u32,
    name: &'static str,
}

/// Starts the server for a language in the open folder. Its messages come as bytes, and its end as
/// `{"exit": why}`. Bytes, because Tauri runs JSON sent this way as script, and this isn't ours.
#[tauri::command(async)]
pub fn lsp_start(app: State<App>, servers: State<Servers>, lang: String, out: Channel<InvokeResponseBody>) -> Cmd<Started> {
    let f = app.folder();
    let root = &f.ix.v.root;
    let lang = LANGS.iter().find(|l| l.id == lang).ok_or("there is no code help for that language")?;
    let Some(&(name, args)) = lang.servers.iter().find(|(n, _)| programs::find(n, root).is_some()) else {
        return Err(format!("Code help for {} needs a language server. Install {}, then try again.", lang.name, lang.install));
    };
    text(app.trusted())?; // looking for one above runs nothing
    servers.close_if(|_, s| s.lang == lang.id); // one left by an earlier load of the page
    let cmd = text(programs::piped(name, args, root))?;
    let send = move |o| {
        let _ = out.send(match o {
            Out::Message(bytes) => InvokeResponseBody::Raw(bytes),
            Out::Exit(why) => InvokeResponseBody::Json(serde_json::json!({ "exit": why }).to_string()),
        });
    };
    let id = text(servers.start(lang.id, cmd, send).with_context(|| format!("couldn't start {name}")))?;
    if !Arc::ptr_eq(&f, &app.folder()) {
        servers.close_if(|i, _| i == id);
        return Err("another folder was opened".into());
    }
    Ok(Started { id, name })
}

/// The page sends one of these at a time, so messages stay in order.
#[tauri::command(async)]
pub fn lsp_send(servers: State<Servers>, id: u32, messages: Vec<String>) {
    if let Some(s) = lock(&servers.open).get(&id) {
        let _ = s.say.send(messages);
    }
}

#[tauri::command(async)]
pub fn lsp_stop(servers: State<Servers>, id: u32) {
    servers.close_if(|i, _| i == id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};

    /// Every message in `bytes`, arriving `step` bytes at a time, and how it ended.
    fn read(bytes: &[u8], step: usize) -> (Vec<String>, Result<()>) {
        let mut r = BufReader::with_capacity(step, bytes);
        let mut all = Vec::new();
        loop {
            match read_message(&mut r) {
                Ok(Some(m)) => all.push(String::from_utf8(m).unwrap()),
                Ok(None) => return (all, Ok(())),
                Err(e) => return (all, Err(e)),
            }
        }
    }

    #[test]
    fn messages_come_out_whole_however_they_arrive() {
        let mut bytes = framed(r#"{"a":"नोट é"}"#);
        bytes.extend(framed(""));
        bytes.extend(b"content-type: x; charset=utf-8\r\ncontent-length:2\r\n\r\n{}");
        for step in [1, 2, 7, 4096] {
            let (all, end) = read(&bytes, step);
            assert_eq!(all, [r#"{"a":"नोट é"}"#, "", "{}"], "{step}");
            end.unwrap();
        }
    }

    #[test]
    fn anything_else_ends_it() {
        let long = "x".repeat(MAX_HEADER as usize + 1);
        let big = format!("Content-Length: {}\r\n\r\n", MAX_MESSAGE + 1);
        for (bad, why) in [
            ("hello\n", "isn't a message"),
            ("hello", "isn't a message"),
            (long.as_str(), "isn't a message"),
            ("\r\n", "without a length"),
            ("Content-Length: -1\r\n\r\n", "without a length"),
            ("Content-Length: 99999999999999999999999\r\n\r\n", "without a length"),
            (big.as_str(), "too big"),
            ("Content-Length: 5\r\n\r\n{}", "in the middle"),
        ] {
            let mut bytes = framed("{}");
            bytes.extend(bad.as_bytes());
            let (all, end) = read(&bytes, 64);
            assert_eq!(all, ["{}"], "{why}");
            assert!(end.unwrap_err().to_string().contains(why), "{why}");
        }
    }

    #[test]
    fn the_reason_is_picked_from_the_log() {
        let rustup = b"info: x\nerror: 'rust-analyzer.exe' is not installed\n\nTo install, run `rustup`\nmore\n";
        assert_eq!(last_words(rustup).unwrap(), "error: 'rust-analyzer.exe' is not installed To install, run `rustup`");
        assert_eq!(last_words(b"one\ntwo\n").unwrap(), "two");
        assert_eq!(last_words(b" \n"), None);
    }

    // git stands in for a server: `cat-file --batch-check` answers each line until it is ended.
    fn git(args: &[&str], dir: &Path) -> (Servers, u32, Receiver<Out>) {
        assert!(programs::piped("git", &["init", "-q"], dir).unwrap().status().unwrap().success());
        let all = Servers::default();
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let cmd = programs::piped("git", args, dir).unwrap();
        let id = all.start("git", cmd, move |o| drop(lock(&tx).send(o))).unwrap();
        (all, id, rx)
    }
    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn its_end_is_told_once_with_the_reason() {
        let dir = tempfile::tempdir().unwrap();
        let (all, _, rx) = git(&["cat-file", "--no-such-option"], dir.path());
        assert!(matches!(rx.recv_timeout(LONG).unwrap(), Out::Exit(why) if why.contains("no-such-option")));
        assert_eq!(rx.recv_timeout(LONG).unwrap_err(), RecvTimeoutError::Disconnected);
        assert!(lock(&all.open).is_empty());
    }

    #[test]
    fn one_that_talks_nonsense_is_ended() {
        let dir = tempfile::tempdir().unwrap();
        let (all, id, rx) = git(&["cat-file", "--batch-check"], dir.path());
        lock(&all.open)[&id].say.send(vec!["{}".into()]).unwrap();
        assert!(matches!(rx.recv_timeout(LONG).unwrap(), Out::Exit(why) if !why.is_empty()));
        assert!(lock(&all.open).is_empty());
    }

    #[test]
    fn closing_ends_it_without_a_word() {
        let dir = tempfile::tempdir().unwrap();
        let (all, _, rx) = git(&["cat-file", "--batch-check"], dir.path());
        assert_eq!(rx.recv_timeout(Duration::from_millis(300)).unwrap_err(), RecvTimeoutError::Timeout);
        all.close_all();
        // Its threads let go of the channel only once the program is gone.
        assert_eq!(rx.recv_timeout(LONG).unwrap_err(), RecvTimeoutError::Disconnected);
        assert!(lock(&all.open).is_empty());
    }
}
