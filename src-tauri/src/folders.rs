//! Which folder is open: the checks before opening one, and the remembered list.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use orbis_index::{Index, WatchGuard};
use orbis_vault::{META_DIR, Vault};

/// The open folder plus this many others.
const RECENTS: usize = 8;

/// One lock for every human write. Per file: when it was last snapshotted and the
/// revision this app last wrote there.
pub type Saves = Mutex<HashMap<String, (Instant, String)>>;

/// Everything that belongs to one open folder. Commands hold an `Arc` of it, so those
/// already running finish on the folder they started with.
pub struct Folder {
    pub ix: Arc<Index>,
    pub saves: Saves,
    watch: Mutex<Option<WatchGuard>>,
}

impl Folder {
    pub fn open(root: &Path, on_change: impl Fn(Vec<String>) + Send + 'static) -> Result<Self> {
        let v = Vault::open(root)?;
        // Opening an existing `.orbis` succeeds even when nothing can be written there.
        tempfile::tempfile_in(v.root.join(META_DIR)).with_context(|| format!("{} can't be written to", v.root.display()))?;
        let ix = Arc::new(Index::open(v)?);
        let watch = ix.watch(on_change).inspect_err(|e| eprintln!("orbis: watch: {e:#}")).ok();
        Ok(Self { ix, saves: Saves::default(), watch: Mutex::new(watch) })
    }

    pub fn stop_watching(&self) {
        let guard = self.watch.lock().unwrap_or_else(|e| e.into_inner()).take();
        drop(guard); // joins the watcher thread, outside the lock
    }
}

/// Refuses folders that would sweep a whole machine or system into the vault.
pub fn check(dir: &Path, home: &Path) -> Result<()> {
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (dir_real, home) = (real(dir), real(home));
    let shown = dir.display();
    if !dir_real.is_dir() {
        bail!("{shown} is not a folder");
    }
    if dir_real.parent().is_none() {
        bail!("{shown} is a whole drive; pick a folder inside it");
    }
    if home.starts_with(&dir_real) {
        bail!("{shown} is your home folder or holds it; pick a folder inside your home folder");
    }
    if system_folders(&home).iter().any(|(p, inside)| {
        let p = real(p);
        if *inside { dir_real.starts_with(p) } else { dir_real == p }
    }) {
        bail!("{shown} is a system folder; pick a folder of your own");
    }
    Ok(())
}

/// (folder, whether everything inside it is off limits too)
fn system_folders(home: &Path) -> Vec<(PathBuf, bool)> {
    let mut out: Vec<(PathBuf, bool)> = vec![(home.join("AppData"), false), (home.join("Library"), false)];
    if cfg!(windows) {
        let env = ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"];
        out.extend(env.iter().filter_map(std::env::var_os).map(|p| (p.into(), true)));
    } else {
        let whole = [
            "/bin", "/boot", "/dev", "/etc", "/lib", "/lib64", "/proc", "/sbin", "/sys", "/usr", "/System",
            "/Library", "/Applications", "/private/etc",
        ];
        out.extend(whole.map(|p| (p.into(), true)));
        // Temporary folders and mounted drives live below these.
        let only = ["/var", "/private", "/private/var", "/run", "/opt", "/tmp", "/mnt", "/media", "/Volumes"];
        out.extend(only.map(|p| (p.into(), false)));
    }
    out
}

/// Remembered folders, newest first; the first is the one last opened.
pub fn load(file: &Path) -> Vec<PathBuf> {
    fs::read(file).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default()
}

pub fn remember(file: &Path, dir: &Path) -> Result<()> {
    let mut all = load(file);
    all.retain(|p| p != dir);
    all.insert(0, dir.to_path_buf());
    all.truncate(RECENTS + 1);
    fs::create_dir_all(file.parent().context("no config folder")?)?;
    fs::write(file, serde_json::to_vec_pretty(&all)?).with_context(|| format!("save {}", file.display()))
}

/// Remembers that programs may run for `dir`. `file` is with the app's settings: a folder can't vouch for itself.
pub fn trust(file: &Path, dir: &Path) -> Result<()> {
    let mut all = load(file);
    let dir = fs::canonicalize(dir)?;
    if !all.contains(&dir) {
        all.push(dir);
    }
    fs::create_dir_all(file.parent().context("no config folder")?)?;
    fs::write(file, serde_json::to_vec_pretty(&all)?).with_context(|| format!("save {}", file.display()))
}

/// By where the folder really is: a link or a drive letter can come to mean another one.
pub fn is_trusted(file: &Path, dir: &Path) -> bool {
    fs::canonicalize(dir).is_ok_and(|d| load(file).contains(&d))
}

/// -root, then ORBIS_ROOT, then the last folder if it is still there, then the default.
pub fn start_root(flag: Option<PathBuf>, env: Option<PathBuf>, last: Option<PathBuf>, default: PathBuf) -> PathBuf {
    flag.or(env).or_else(|| last.filter(|p| p.is_dir())).unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("users/me");
        fs::create_dir_all(home.join("notes")).unwrap();
        fs::write(home.join("file"), "").unwrap();
        check(&home.join("notes"), &home).unwrap();
        check(tmp.path().join("users/me/notes/../notes").as_path(), &home).unwrap();
        let drive = tmp.path().ancestors().last().unwrap().to_path_buf();
        let system = if cfg!(windows) { std::env::var_os("SystemRoot").unwrap().into() } else { PathBuf::from("/etc") };
        for bad in [drive, home.clone(), tmp.path().join("users"), system, home.join("file"), home.join("missing")] {
            assert!(check(&bad, &home).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn recents() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("config/folders.json");
        assert!(load(&file).is_empty());
        for i in 0..12 {
            remember(&file, Path::new(&format!("d{i}"))).unwrap();
        }
        remember(&file, Path::new("d5")).unwrap();
        let all = load(&file);
        assert_eq!(all.len(), RECENTS + 1);
        assert_eq!(all[..3], [PathBuf::from("d5"), "d11".into(), "d10".into()]);
        assert_eq!(all.iter().filter(|p| **p == Path::new("d5")).count(), 1);
    }

    #[test]
    fn trust_is_per_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("config/trusted.json");
        assert!(load(&file).is_empty());
        let [a, b, link] = ["a", "b", "link"].map(|n| tmp.path().join(n));
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        trust(&file, &a).unwrap();
        trust(&file, &a).unwrap();
        assert_eq!(load(&file).len(), 1);
        assert_eq!([&a, &b, &link].map(|d| is_trusted(&file, d)), [true, false, false]);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&a, &link).unwrap();
            assert!(is_trusted(&file, &link));
            fs::remove_file(&link).unwrap();
            std::os::unix::fs::symlink(&b, &link).unwrap();
            assert!(!is_trusted(&file, &link), "the same path, another folder");
        }
        fs::write(&file, "broken").unwrap();
        assert!(!is_trusted(&file, &a), "a damaged list trusts nothing");
    }

    #[test]
    fn start_order() {
        let tmp = tempfile::tempdir().unwrap();
        let last = Some(tmp.path().to_path_buf());
        let (flag, env, default) = (Some(PathBuf::from("flag")), Some(PathBuf::from("env")), PathBuf::from("default"));
        assert_eq!(start_root(flag.clone(), env.clone(), last.clone(), default.clone()), Path::new("flag"));
        assert_eq!(start_root(None, env, last.clone(), default.clone()), Path::new("env"));
        assert_eq!(start_root(None, None, last, default.clone()), tmp.path());
        assert_eq!(start_root(None, None, Some(tmp.path().join("gone")), default.clone()), default);
    }

    #[test]
    fn opens_and_refuses_unwritable() {
        let tmp = tempfile::tempdir().unwrap();
        Folder::open(&tmp.path().join("v"), |_| {}).unwrap().stop_watching();
        fs::write(tmp.path().join("plain"), "").unwrap();
        assert!(Folder::open(&tmp.path().join("plain"), |_| {}).is_err());
    }
}
