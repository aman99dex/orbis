//! Orbis: a local-first context store for humans and coding agents.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod acp;
mod agents;
mod capture;
mod files;
mod folders;
mod git;
mod gui;
mod lsp;
mod programs;
mod run;
mod project;
mod terminal;
mod update;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Result, anyhow};
use orbis_index::Index;
use orbis_vault::Vault;

const USAGE: &str = "usage:
  orbis [-root DIR]                  desktop app
  orbis mcp [-root DIR]              MCP server on stdio for coding agents
  orbis export FILE.zip [-root DIR]  pack this Orbis into one zip
  orbis import FILE.zip [-root DIR]  merge a zip in, or a Notion export (never overwrites)
  orbis pdf-text FILE.pdf            print a PDF's text (used to index it)
  orbis version";

#[derive(Debug, PartialEq)]
enum Cmd {
    Gui,
    Mcp,
    Export(PathBuf),
    Import(PathBuf),
    PdfText(PathBuf),
    Version,
    Help,
}

/// The command and the `-root` given with it, if any.
fn parse(args: impl IntoIterator<Item = OsString>) -> Result<(Cmd, Option<PathBuf>)> {
    let mut args = args.into_iter();
    let (mut words, mut root) = (Vec::new(), None);
    while let Some(a) = args.next() {
        let s = a.to_string_lossy();
        if s == "-root" || s == "--root" {
            root = Some(args.next().ok_or_else(|| anyhow!("{s} needs a folder"))?.into());
        } else if let Some(v) = s.strip_prefix("-root=").or_else(|| s.strip_prefix("--root=")) {
            root = Some(v.into());
        } else if matches!(&*s, "-h" | "-help" | "--help") {
            words.push("help".into());
        } else if s.starts_with("-psn_") {
            // Finder passes a process serial number to some launches.
        } else if s.starts_with('-') {
            return Err(anyhow!("unknown option {s}"));
        } else {
            words.push(a);
        }
    }
    let mut words = words.into_iter();
    let first = words.next().map(|w| w.to_string_lossy().into_owned());
    let cmd = match first.as_deref() {
        None => Cmd::Gui,
        Some("mcp") => Cmd::Mcp,
        Some("version") => Cmd::Version,
        Some("pdf-text") => Cmd::PdfText(words.next().ok_or_else(|| anyhow!("pdf-text needs a file"))?.into()),
        Some(c @ ("export" | "import")) => {
            let file = words.next().ok_or_else(|| anyhow!("{c} needs a zip file"))?.into();
            if c == "export" { Cmd::Export(file) } else { Cmd::Import(file) }
        }
        _ => Cmd::Help,
    };
    if cmd != Cmd::Help && words.next().is_some() {
        return Err(anyhow!("too many arguments"));
    }
    Ok((cmd, root))
}

/// $ORBIS_ROOT, else ~/Orbis.
fn default_root() -> PathBuf {
    if let Some(r) = std::env::var_os("ORBIS_ROOT").filter(|r| !r.is_empty()) {
        return r.into();
    }
    std::env::home_dir().map_or_else(|| "Orbis".into(), |h| h.join("Orbis"))
}

fn open(root: &std::path::Path) -> Result<Index> {
    Index::open(Vault::open(root)?)
}

/// The release exe has no console of its own; borrow the terminal's so CLI output shows.
/// Redirected or piped output already has a handle and is left alone.
fn attach_console() {
    #[cfg(windows)]
    // SAFETY: plain Win32 calls without pointers.
    unsafe {
        use windows_sys::Win32::System::Console::*;
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        if out.is_null() || out as isize == -1 {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// WebKitGTK's DMA-BUF renderer shows a blank window on many NVIDIA setups.
fn linux_workarounds() {
    #[cfg(target_os = "linux")]
    if std::path::Path::new("/proc/driver/nvidia/version").exists()
        && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
    {
        // SAFETY: called first thing in main, before any other thread exists.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
}

fn main() {
    linux_workarounds();
    let parsed = parse(std::env::args_os().skip(1));
    if !matches!(parsed, Ok((Cmd::Gui, _))) {
        attach_console();
    }
    let (cmd, root) = match parsed {
        Ok(p) => p,
        Err(e) => {
            eprintln!("orbis: {e}\n{USAGE}");
            std::process::exit(2);
        }
    };
    if let Ok(exe) = std::env::current_exe() {
        orbis_index::set_pdf_helper(exe);
    }
    let done = match cmd {
        // The window picks its own start folder: it also remembers the last one.
        Cmd::Gui => gui::run(root).map_err(Into::into),
        cmd => run(cmd, root.unwrap_or_else(default_root)),
    };
    if let Err(e) = done {
        eprintln!("orbis: {e:#}");
        std::process::exit(1);
    }
}

fn run(cmd: Cmd, root: PathBuf) -> Result<()> {
    match cmd {
        Cmd::Gui => unreachable!("handled in main"),
        Cmd::Mcp => {
            let ix = Arc::new(open(&root)?);
            // The first index of a big folder can outlast a client's patience, so after a few
            // seconds the server answers while indexing carries on.
            let (done, wait) = std::sync::mpsc::channel();
            let behind = ix.clone();
            std::thread::spawn(move || {
                if let Err(e) = behind.catch_up(|| {}) {
                    eprintln!("orbis: initial sync: {e:#}"); // keep serving; the watcher heals it
                }
                let _ = done.send(());
            });
            let _ = wait.recv_timeout(std::time::Duration::from_secs(5));
            // Picks up edits made by humans or other agents.
            let _watch = ix.watch(|_| {}).inspect_err(|e| eprintln!("orbis: watch: {e:#}"));
            orbis_mcp::serve_stdio(ix, orbis_mcp::memory::Memory::from_env())?;
        }
        Cmd::Export(file) => {
            let n = orbis_portable::export(&Vault::open(&root)?, &file)?;
            println!("exported {n} files to {}", file.display());
        }
        Cmd::Import(file) if orbis_portable::is_notion(&file)? => {
            let ix = open(&root)?;
            let res = {
                let _files = ix.v.lock()?;
                orbis_portable::bring(&ix.v, &orbis_portable::Source::Notion(file))?
            };
            ix.sync()?;
            println!("Notion export: {} pages, {} databases, {} other files in {}", res.pages, res.databases, res.files, res.folder);
            for s in res.skipped {
                println!("skipped {}: {}", s.name, s.reason);
            }
        }
        Cmd::Import(file) => {
            let ix = open(&root)?;
            let res = {
                let _files = ix.v.lock()?;
                orbis_portable::import(&ix.v, &file)?
            };
            ix.sync()?;
            println!("added {}, unchanged {}, kept both copies of {}", res.added, res.unchanged, res.renamed.len());
            for r in res.renamed {
                println!("  {r}");
            }
            for s in res.skipped {
                println!("skipped, not a usable name here: {s}");
            }
        }
        Cmd::PdfText(file) => orbis_index::print_pdf_text(&file)?,
        Cmd::Version => println!("{}", env!("CARGO_PKG_VERSION")),
        Cmd::Help => println!("{USAGE}\ndefault root: {}", default_root().display()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Result<(Cmd, Option<PathBuf>)> {
        parse(a.iter().map(OsString::from))
    }

    #[test]
    fn args() {
        assert_eq!(p(&[]).unwrap(), (Cmd::Gui, None));
        for form in [&["-root", "d"][..], &["--root", "d"], &["-root=d"], &["--root=d"]] {
            assert_eq!(p(form).unwrap(), (Cmd::Gui, Some("d".into())));
        }
        assert_eq!(p(&["mcp", "-root", "d"]).unwrap(), (Cmd::Mcp, Some("d".into())));
        assert_eq!(p(&["export", "a.zip", "--root=d"]).unwrap(), (Cmd::Export("a.zip".into()), Some("d".into())));
        assert_eq!(p(&["-root", "d", "import", "a.zip"]).unwrap(), (Cmd::Import("a.zip".into()), Some("d".into())));
        assert_eq!(p(&["version"]).unwrap().0, Cmd::Version);
        assert_eq!(p(&["--help"]).unwrap().0, Cmd::Help);
        assert_eq!(p(&["nonsense"]).unwrap().0, Cmd::Help);
        for bad in [&["export"][..], &["-root"], &["--bogus"], &["version", "x"]] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }
}
