//! Follows changes made outside this process (editors, agents, the other Orbis).

use std::collections::{BTreeMap, HashSet};
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use notify::event::ModifyKind;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use orbis_vault::META_DIR;

use crate::Index;

/// A batch ends after this much quiet, or at the latest after `MAX_WAIT`.
const DEBOUNCE: Duration = Duration::from_millis(150);
const MAX_WAIT: Duration = Duration::from_secs(2);

/// Keeps the watcher thread alive; dropping it stops watching.
pub struct WatchGuard {
    watcher: Option<RecommendedWatcher>,
    tx: Sender<Msg>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for WatchGuard {
    fn drop(&mut self) {
        self.watcher.take();
        let _ = self.tx.send(Msg::Stop);
        if let Some(t) = self.thread.take()
            && t.thread().id() != std::thread::current().id()
        {
            let _ = t.join();
        }
    }
}

enum Msg {
    Event(notify::Result<Event>),
    Stop,
}

#[derive(Default)]
struct Batch {
    /// Changed paths; true if the entry was created or renamed, not just modified.
    paths: BTreeMap<String, bool>,
    /// Events were lost, so only a full sync will do.
    rescan: bool,
}

pub(crate) fn start(ix: Arc<Index>, on_change: impl Fn(Vec<String>) + Send + 'static) -> Result<WatchGuard> {
    // macOS reports real paths (/private/var/…) even when asked to watch a
    // symlink (/var/…). Windows' canonical form is \\?\, so leave it alone.
    let root = if cfg!(windows) { ix.v.root.clone() } else { ix.v.root.canonicalize()? };
    let (tx, rx) = channel();
    let events = tx.clone();
    let mut watcher = notify::recommended_watcher(move |e| drop(events.send(Msg::Event(e))))?;
    watcher.watch(&root, RecursiveMode::Recursive).with_context(|| format!("watch {}", root.display()))?;
    let thread = std::thread::Builder::new().name("orbis-watch".into()).spawn(move || run(&ix, &root, &rx, &on_change))?;
    Ok(WatchGuard { watcher: Some(watcher), tx, thread: Some(thread) })
}

fn run(ix: &Index, root: &Path, rx: &Receiver<Msg>, on_change: &impl Fn(Vec<String>)) {
    let mut batch = Batch::default();
    let mut since = None::<Instant>;
    loop {
        let msg = match since {
            None => rx.recv().ok(),
            Some(start) => match rx.recv_timeout(DEBOUNCE.min(MAX_WAIT.saturating_sub(start.elapsed()))) {
                Ok(m) => Some(m),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    since = None;
                    if let Some(changed) = apply(ix, std::mem::take(&mut batch)) {
                        on_change(changed);
                    }
                    continue;
                }
                Err(_) => None,
            },
        };
        match msg {
            Some(Msg::Event(Ok(e))) => collect(&mut batch, &e, root),
            Some(Msg::Event(Err(e))) => {
                eprintln!("orbis: watch: {e}");
                batch.rescan = true;
            }
            Some(Msg::Stop) | None => return,
        }
        if since.is_none() && (batch.rescan || !batch.paths.is_empty()) {
            since = Some(Instant::now());
        }
    }
}

fn collect(batch: &mut Batch, e: &Event, root: &Path) {
    batch.rescan |= e.need_rescan();
    // Reading a file is an event on Linux; reacting to it would loop.
    if matches!(e.kind, EventKind::Access(_)) {
        return;
    }
    let structural = matches!(e.kind, EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_)));
    let built = |p: &Path| p.ancestors().take_while(|a| *a != root).any(orbis_vault::is_build);
    for p in e.paths.iter().filter(|p| !built(p)) {
        if let Some(rel) = p.strip_prefix(root).ok().and_then(content_path) {
            *batch.paths.entry(rel).or_default() |= structural;
        }
    }
}

/// The vault file an event is about: itself, or the owner of a sidecar card.
/// None for hidden names, which covers the index and history.
fn content_path(p: &Path) -> Option<String> {
    let rel = p.to_string_lossy().replace('\\', "/");
    let (rel, sidecar) = match rel.strip_prefix(META_DIR).and_then(|r| r.strip_prefix("/meta/")) {
        Some(r) => (r.strip_suffix(".json").unwrap_or(r), true),
        None => (rel.as_str(), false),
    };
    let hidden = rel.split('/').any(orbis_vault::is_hidden);
    (!rel.is_empty() && !hidden && !(sidecar && rel.ends_with('/'))).then(|| rel.to_string())
}

/// Updates the cache; returns what to tell the listener, if anything.
fn apply(ix: &Index, batch: Batch) -> Option<Vec<String>> {
    let mut full = batch.rescan;
    let mut folders = batch.rescan;
    let mut changed = Vec::new();
    // Two spellings of one name is a case-only rename, which a per-file check
    // can't see on Windows or macOS.
    let mut spellings = HashSet::new();
    full |= !batch.paths.keys().all(|p| spellings.insert(p.to_lowercase()));
    for (rel, structural) in batch.paths {
        let Ok(abs) = ix.v.resolve(&rel) else { continue };
        match std::fs::metadata(&abs) {
            Ok(m) if m.is_file() => match ix.put(&rel) {
                Ok(()) => changed.push(rel),
                Err(e) => eprintln!("orbis: skipped {rel}: {e:#}"),
            },
            // A new or renamed folder brings files that raise no events. A
            // merely "modified" one is just Windows noting a change inside it.
            Ok(_) if structural => (full, folders) = (true, true),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => match ix.remove_tree(&rel) {
                Ok(gone) => {
                    folders |= gone.iter().any(|g| *g != rel);
                    changed.extend(gone);
                }
                Err(e) => eprintln!("orbis: drop {rel}: {e:#}"),
            },
            Err(e) => eprintln!("orbis: skipped {rel}: {e}"),
        }
    }
    if full && let Err(e) = ix.sync() {
        eprintln!("orbis: sync: {e:#}");
    }
    if full || folders {
        Some(Vec::new())
    } else {
        (!changed.is_empty()).then_some(changed)
    }
}
