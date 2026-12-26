//! A rename goes on in many files after the file itself has moved. What is being renamed is
//! written down before that, so one cut short (a crash, a power cut) is finished later.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::links::Names;
use crate::{Lock, META_DIR, Renamed, Vault, swap, write_atomic};

/// No rename of ours writes down more than this.
const MAX: u64 = 64 << 20;

/// The rename that is going on. A folder made by someone else can hold one too, so it says only
/// which links to look at: never what to write, and every path in it is checked like any other.
#[derive(Serialize, Deserialize)]
struct Moving {
    from: String,
    to: String,
    /// The first file that moves, as what follows `from` in its path: "" for a file.
    first: String,
    /// The length and time of that file, which it keeps when it moves.
    stamp: Option<(u64, u64)>,
    /// See `linking`.
    notes: BTreeMap<String, String>,
}

impl Vault {
    fn moving_path(&self) -> Result<PathBuf> {
        self.own(self.root.join(META_DIR).join("rename.json"))
    }

    fn file_stamp(&self, rel: &str) -> Option<(u64, u64)> {
        let m = fs::metadata(self.resolve(rel).ok()?).ok()?;
        Some((m.len(), m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos() as u64))
    }

    /// Moves `a` to `b`, then what Orbis keeps about each file in `moves` and the links to them.
    pub(crate) fn move_linked(&self, before: Vec<String>, moves: &HashMap<String, String>, (from, a): (String, PathBuf), (to, b): (String, PathBuf)) -> Result<Renamed> {
        let after = before.iter().map(|p| moves.get(p).unwrap_or(p).clone()).collect();
        let (old, new) = (Names::new(before), Names::new(after));
        let notes = self.linking(moves, &old, &new);
        let first = moves.keys().min().and_then(|p| p.strip_prefix(&from)).unwrap_or_default().to_string();
        let m = Moving { stamp: self.file_stamp(&format!("{from}{first}")), from, to, first, notes };
        // Where nothing can be written there, renaming still works.
        if let Err(e) = self.moving_path().and_then(|p| write_atomic(&p, &serde_json::to_vec(&m)?)) {
            eprintln!("orbis: this rename can't be finished later if it is cut short: {e:#}");
        }
        step();
        if let Err(e) = b.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| swap::rename_new(&a, &b)) {
            self.moving_done();
            return Err(e.into());
        }
        step();
        let left = self.carry_all(moves.iter(), false);
        let out = Renamed { path: m.to, left, ..self.fix_links(&m.notes, moves, &old, &new) };
        self.moving_done();
        Ok(out)
    }

    fn moving_done(&self) {
        match self.moving_path().map(fs::remove_file) {
            Ok(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => eprintln!("orbis: couldn't remove the record of a rename that is done: {e}"),
            _ => {}
        }
    }

    /// `carry` for each file; returns the new paths of those it failed for. The files have moved:
    /// stopping there would leave the links to them as they were.
    fn carry_all<'a>(&self, moves: impl Iterator<Item = (&'a String, &'a String)>, again: bool) -> Vec<String> {
        let mut left = Vec::new();
        for (was, now) in moves {
            if let Err(e) = self.carry(was, now, again) {
                eprintln!("orbis: the card or versions of {was} stayed behind: {e:#}");
                left.push(now.clone());
            }
        }
        left.sort();
        left
    }

    /// Finishes a rename that was cut short, if there is one. For whoever opens the folder, before
    /// the index reads it and not while a window waits. Takes the folder lock.
    pub fn finish_rename(&self) {
        let Some(path) = self.moving_path().ok().filter(|p| p.exists()) else { return };
        match self.lock() {
            // Without locks (some network drives) it may be going on right now, in another Orbis.
            Ok(Lock(None)) if !fs::metadata(&path).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d > Duration::from_secs(600))) => {}
            Ok(_held) => self.finish_held(),
            Err(e) => eprintln!("orbis: a rename that was cut short waits for the next start: {e:#}"),
        }
    }

    /// `finish_rename` for someone who holds the folder lock: whoever wrote it down is gone.
    pub(crate) fn finish_held(&self) {
        let Some(path) = self.moving_path().ok().filter(|p| p.is_file()) else { return };
        let read = || -> Result<Vec<u8>> {
            if fs::metadata(&path)?.len() > MAX {
                return Ok(vec![]); // not ours
            }
            Ok(fs::read(&path)?)
        };
        let raw = match read() {
            Ok(raw) => raw,
            Err(e) => return eprintln!("orbis: a rename that was cut short can't be read: {e:#}"),
        };
        match serde_json::from_slice(&raw).map_err(Into::into).and_then(|m| self.finish(&m)) {
            Ok(r) => eprintln!("orbis: finished a rename that was cut short: {} notes updated, {} not", r.updated.len(), r.failed.len()),
            Err(e) => eprintln!("orbis: a rename that was cut short can't be finished: {e:#}"),
        }
        self.moving_done();
    }

    fn finish(&self, m: &Moving) -> Result<Renamed> {
        let ((from, _), (to, there)) = (self.at(&m.from)?, self.at(&m.to)?);
        if from == to {
            bail!("{from} is both names");
        }
        let now = self.names()?;
        // Each file at the new name or inside it, spelled as on disk, and where it was.
        let depth = to.matches('/').count();
        let split = |p: &'_ str| p.match_indices('/').nth(depth).map_or(p.len(), |(i, _)| i);
        let recase = from.to_lowercase() == to.to_lowercase();
        let exact = recase || now.iter().any(|p| p[..split(p)] == to);
        let is_to = |head: &str| head == to || (!exact && there.exists() && head.to_lowercase() == to.to_lowercase());
        let back: HashMap<&str, String> = now
            .iter()
            .filter(|p| is_to(&p[..split(p)]) && (split(p) == p.len()) == m.first.is_empty())
            .map(|p| (p.as_str(), format!("{from}{}", &p[split(p)..])))
            .collect();
        // With files at both names, the one that moved is known by its stamp.
        let first = format!("{from}{}", m.first);
        let still = (!recase || now.contains(&first)).then(|| self.file_stamp(&first)).flatten();
        if back.is_empty() || (still.is_some() && (still == m.stamp || self.file_stamp(&format!("{to}{}", m.first)) != m.stamp)) {
            return Ok(Renamed::default()); // it never moved
        }
        let moves: HashMap<String, String> = back.iter().map(|(now, was)| (was.clone(), now.to_string())).collect();
        let before = now.iter().map(|p| back.get(p.as_str()).unwrap_or(p).clone()).collect();
        let (old, new) = (Names::new(before), Names::new(now.clone()));
        // What is kept under a name another file has by now may be that file's.
        let free = moves.iter().filter(|(was, now)| new.get(was).is_none_or(|p| p == now.as_str()));
        let left = self.carry_all(free, true);
        Ok(Renamed { path: to, left, ..self.fix_links(&m.notes, &moves, &old, &new) })
    }
}

/// A place where a rename can be cut short; tests do it at each of them.
#[cfg(not(test))]
pub(crate) fn step() {}

#[cfg(test)]
pub(crate) use tests::step;

#[cfg(test)]
#[path = "moving_tests.rs"]
mod tests;
