//! What a killed Orbis left behind: the temp files and folders of saves, imports and exports.
//! One can hold the only copy of something: the window keeps typing only in memory, and a save can
//! have set another program's text aside. So a leftover goes to the recycle bin, never for good,
//! and stays where it is if there is none.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::{META_DIR, Vault};

/// How the name of everything Orbis is still writing starts.
pub const TEMP: &str = ".orbis-tmp-";

/// Long past any save or import, a computer asleep in the middle of one, and clocks that disagree.
const LEFT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Whether Orbis made this name: `TEMP` and the six letters and digits `tempfile` adds. Six small
/// letters are more likely somebody's word (`.orbis-tmp-backup`).
pub(crate) fn is_temp(name: &OsStr) -> bool {
    let random = name.to_str().and_then(|n| n.strip_prefix(TEMP)).unwrap_or_default().as_bytes();
    random.len() == 6 && random.iter().all(u8::is_ascii_alphanumeric) && !random.iter().all(u8::is_ascii_lowercase)
}

impl Vault {
    /// Clears away the old ones of `temps` (from `walk_past`) and those among Orbis's own files.
    /// What can't be cleared stays for the next time.
    pub fn tidy(&self, mut temps: Vec<PathBuf>, now: SystemTime) {
        let Some(real) = &self.real else { return };
        for (own, deep) in [("", 1), ("meta", usize::MAX), ("agent", usize::MAX)] {
            let files = walkdir::WalkDir::new(self.root.join(META_DIR).join(own)).max_depth(deep).into_iter().flatten();
            temps.extend(files.filter(|e| is_temp(e.file_name())).map(|e| e.into_path()));
        }
        for p in temps {
            let Ok(rel) = p.strip_prefix(&self.root) else { continue };
            // Not through a link, whichever part of the path it is.
            let here = fs::canonicalize(&p).is_ok_and(|to| to == real.join(rel));
            // Orbis makes a temp folder only at the top.
            if !here || !is_left(&p, now) || (p.is_dir() && p.parent() != Some(&self.root)) {
                continue;
            }
            let Ok(_files) = self.lock_within(1) else { return }; // in use; nothing here is urgent
            bin(&p);
        }
    }
}

/// Clears away what killed exports left in `dir`, which can be anywhere: only files right in it.
pub fn tidy_exports(dir: &Path, now: SystemTime) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if is_temp(&e.file_name()) && e.file_type().is_ok_and(|t| t.is_file()) && is_left(&e.path(), now) {
            bin(&e.path());
        }
    }
}

/// Whether nothing can still be using `p`. An import gives its temp files the old date they had
/// in the zip, so the day a file was made counts too.
fn is_left(p: &Path, now: SystemTime) -> bool {
    let Ok(m) = fs::symlink_metadata(p) else { return false };
    let last = [m.modified(), m.created()].into_iter().flatten().max();
    // Another program's text that a save set aside keeps its old dates, but not this one.
    #[cfg(unix)]
    let last = last.max(Some(SystemTime::UNIX_EPOCH + Duration::from_secs(std::os::unix::fs::MetadataExt::ctime(&m).max(0) as u64)));
    (m.is_file() || m.is_dir()) && last.is_some_and(|t| now.duration_since(t).is_ok_and(|age| age > LEFT))
}

fn bin(p: &Path) {
    #[allow(unused_mut)]
    let mut bin = trash::TrashContext::default();
    // The usual way asks for permission to control the Finder and plays a sound; nobody clicked delete.
    #[cfg(target_os = "macos")]
    trash::macos::TrashContextExtMacos::set_delete_method(&mut bin, trash::macos::DeleteMethod::NsFileManager);
    if let Err(e) = bin.delete(p) {
        eprintln!("orbis: {} is left from an earlier run and stays: {e}", p.display());
    }
}

#[cfg(test)]
#[path = "tidy_tests.rs"]
mod tests;
