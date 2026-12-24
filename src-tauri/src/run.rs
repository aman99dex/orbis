//! Run code: the commands the person chose for a folder, and the file a note's code block is run
//! from. Starting is `terminal_run`'s job; nothing here runs anything.
//!
//! The commands are kept with the app's settings, never in the folder: a folder must not choose
//! what runs. The block's file is outside the folder too, so running leaves nothing behind in it.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use anyhow::{Context, Result, bail};
use tauri::State;
use tempfile::TempDir;

use crate::gui::{App, Cmd, text};

const MAX_CODE: usize = 1 << 20;
const MAX_COMMAND: usize = 1024;

/// Folder, then file ending, then the command.
type All = BTreeMap<String, BTreeMap<String, String>>;

/// An ending becomes part of a file name, so it is letters and digits only.
fn check_ending(ending: &str) -> Result<()> {
    if ending.is_empty() || ending.len() > 8 || !ending.bytes().all(|b| b.is_ascii_alphanumeric()) {
        bail!("{ending:?} isn't a file ending");
    }
    Ok(())
}

fn load(file: &Path) -> All {
    std::fs::read(file).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default()
}

fn commands(file: &Path, folder: &Path) -> BTreeMap<String, String> {
    load(file).remove(&*folder.to_string_lossy()).unwrap_or_default()
}

/// An empty `command` goes back to the usual one.
fn set(file: &Path, folder: &Path, ending: &str, command: &str) -> Result<()> {
    check_ending(ending)?;
    if command.len() > MAX_COMMAND {
        bail!("that command is too long");
    }
    // Two saves at once must not lose one.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = load(file);
    let key = folder.to_string_lossy().into_owned();
    let mine = all.entry(key.clone()).or_default();
    if command.trim().is_empty() {
        mine.remove(ending);
    } else {
        mine.insert(ending.to_string(), command.trim().to_string());
    }
    if mine.is_empty() {
        all.remove(&key);
    }
    std::fs::create_dir_all(file.parent().context("no config folder")?)?;
    std::fs::write(file, serde_json::to_vec_pretty(&all)?).with_context(|| format!("save {}", file.display()))
}

/// Writes `code` to a file in `dir`. The same code gets the same file, so running it again adds nothing.
fn write_snippet(dir: &Path, ending: &str, code: &str) -> Result<PathBuf> {
    check_ending(ending)?;
    if code.len() > MAX_CODE {
        bail!("that code block is too long to run");
    }
    let mut hash = DefaultHasher::new();
    code.hash(&mut hash);
    let path = dir.join(format!("snippet-{:016x}.{ending}", hash.finish()));
    // Without the mark Windows PowerShell 5.1 reads the script in the old code page (see runPlan.ts).
    let mark = if ending.eq_ignore_ascii_case("ps1") && !code.starts_with('\u{FEFF}') { "\u{FEFF}" } else { "" };
    std::fs::write(&path, format!("{mark}{code}")).with_context(|| format!("write {}", path.display()))?;
    Ok(path)
}

/// This run of the app's own temporary folder, which only the person can read.
fn snippets() -> Result<PathBuf> {
    static DIR: OnceLock<Mutex<Option<TempDir>>> = OnceLock::new();
    let mut dir = DIR.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner());
    // A temp cleaner may have taken it while the app was open.
    if !dir.as_ref().is_some_and(|d| d.path().is_dir()) {
        *dir = Some(tempfile::Builder::new().prefix("orbis-run-").tempdir()?);
    }
    // ponytail: never dropped, so the files stay until the system clears its temporary folder
    Ok(dir.as_ref().context("no temporary folder")?.path().to_path_buf())
}

fn settings(app: &App) -> PathBuf {
    app.trust_file().with_file_name("run.json")
}

/// The commands this folder runs files with instead of the usual ones, by file ending.
#[tauri::command(async)]
pub fn run_commands(app: State<App>) -> BTreeMap<String, String> {
    commands(&settings(&app), &app.folder().ix.v.root)
}

/// Saves what the person typed for this folder. The page splits it into words; no shell reads them.
#[tauri::command(async)]
pub fn set_run_command(app: State<App>, ending: String, command: String) -> Cmd<()> {
    text(set(&settings(&app), &app.folder().ix.v.root, &ending, &command))
}

/// The path of a new file holding a code block, for `terminal_run`, which asks about trust: this
/// only writes, outside the folder.
#[tauri::command(async)]
pub fn run_snippet(ending: String, code: String) -> Cmd<String> {
    let path = text(snippets().and_then(|dir| write_snippet(&dir, &ending, &code)))?;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_per_folder_and_ending() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("config/run.json");
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        assert!(commands(&file, a).is_empty());
        set(&file, a, "py", " uv run {file} ").unwrap();
        set(&file, b, "js", "bun {file}").unwrap();
        assert_eq!(commands(&file, a), BTreeMap::from([("py".into(), "uv run {file}".into())]));
        assert_eq!(commands(&file, b).len(), 1);
        set(&file, a, "py", "  ").unwrap();
        assert!(commands(&file, a).is_empty());
        assert_eq!(commands(&file, b)["js"], "bun {file}");
        for bad in ["", "p y", "../x", "a/b", "abcdefghi"] {
            assert!(set(&file, a, bad, "x").is_err(), "{bad:?}");
        }
        assert!(set(&file, a, "py", &"x".repeat(MAX_COMMAND + 1)).is_err());
        std::fs::write(&file, "broken").unwrap();
        assert!(commands(&file, b).is_empty(), "a damaged file changes no command");
    }

    #[test]
    fn a_block_gets_a_file_of_its_own() {
        let tmp = tempfile::tempdir().unwrap();
        let path = write_snippet(tmp.path(), "py", "print(1)\n").unwrap();
        assert_eq!(path.parent(), Some(tmp.path()));
        assert_eq!(path.extension().unwrap(), "py");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "print(1)\n");
        assert_eq!(write_snippet(tmp.path(), "py", "print(1)\n").unwrap(), path);
        assert_ne!(write_snippet(tmp.path(), "py", "print(2)\n").unwrap(), path);
        for code in ["\"—\"", "\u{FEFF}\"—\""] {
            let ps = write_snippet(tmp.path(), "ps1", code).unwrap();
            assert_eq!(std::fs::read_to_string(ps).unwrap(), "\u{FEFF}\"—\"");
        }
        for bad in ["", "..", "py/../x", r"py\x", "p:y"] {
            assert!(write_snippet(tmp.path(), bad, "").is_err(), "{bad:?}");
        }
        assert!(write_snippet(tmp.path(), "py", &"x".repeat(MAX_CODE + 1)).is_err());
        assert!(snippets().unwrap().is_dir());
    }
}
