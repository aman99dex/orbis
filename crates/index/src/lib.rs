//! Disposable SQLite cache over the vault: cards, full-text search, and the
//! edge list behind neighbors/graph. Delete index.db and `sync` rebuilds it.

mod pdf;
mod tags;
mod watch;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result};
use orbis_vault::{Card, Find, Found, MAX_BODY, META_DIR, Properties, Reference, Vault, default_title, is_md, is_text, plain_text, split_ext, type_of};
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension as _, Row, TransactionBehavior, params, params_from_iter};
use serde::{Deserialize, Serialize};

pub use pdf::{print_pdf_text, set_pdf_helper};
pub use watch::WatchGuard;

/// Bump on any schema change: the cache is dropped and rebuilt.
const SCHEMA_VERSION: i64 = 3;

// edges.raw is what the file says; edges.dst is where it points today. They
// differ only for wikilinks, which are re-resolved whenever files change.
// kind: link (dst = path, or "[[name]]" while unresolved) | tag | project | session (dst = hub key)
const SCHEMA: &str = "
CREATE TABLE nodes(
  id INTEGER PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,
  stem TEXT NOT NULL,
  type TEXT NOT NULL,
  title TEXT NOT NULL,
  summary TEXT NOT NULL,
  tags TEXT NOT NULL,
  project TEXT NOT NULL,
  created_by TEXT NOT NULL,
  session TEXT NOT NULL,
  updated INTEGER NOT NULL,
  mtime INTEGER NOT NULL,
  size INTEGER NOT NULL,
  props TEXT NOT NULL
);
CREATE INDEX nodes_stem ON nodes(stem);
CREATE INDEX nodes_updated ON nodes(updated);
CREATE VIRTUAL TABLE fts USING fts5(title, summary, tags, body, tokenize='porter unicode61');
CREATE TABLE edges(src TEXT NOT NULL, kind TEXT NOT NULL, raw TEXT NOT NULL, dst TEXT NOT NULL, name TEXT NOT NULL, PRIMARY KEY(src, kind, raw));
CREATE INDEX edges_dst ON edges(kind, dst);
CREATE INDEX edges_name ON edges(name);
CREATE TABLE aliases(path TEXT NOT NULL, name TEXT NOT NULL, alias TEXT NOT NULL);
CREATE INDEX aliases_name ON aliases(name);
CREATE INDEX aliases_path ON aliases(path);
";

const CARD_COLS: &str = "n.path, n.type, n.title, n.summary, n.tags, n.project, n.created_by, n.session, n.updated, \
    (SELECT json_group_array(a.alias) FROM aliases a WHERE a.path = n.path)";

/// Hubs bigger than this are skipped when walking neighbors, so a tag on
/// hundreds of files doesn't make everything a neighbor of everything.
const MAX_HUB: i64 = 50;

/// Files saved per write transaction, so the window and the other process never wait long.
const BATCH: usize = 100;

pub struct Index {
    pub v: Vault,
    // ponytail: one connection per process; WAL + busy_timeout handle the GUI/MCP pair
    db: Mutex<Connection>,
    /// Whether this process has cleared away what a killed one left in the folder.
    tidied: AtomicBool,
}

/// From `Index::bulk`; back to normal when it is dropped.
struct Bulk<'a> {
    ix: &'a Index,
    stop: Option<SyncSender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Bulk<'_> {
    fn drop(&mut self) {
        self.stop.take();
        let _ = self.thread.take().map(|t| t.join());
        let _ = self.ix.empties_log(true);
    }
}

/// Filters for search/list. Empty means "any".
#[derive(Debug, Clone, Default)]
pub struct Query {
    pub text: String,
    pub kind: String,
    pub tag: String,
    pub project: String,
    /// 0 or > 100 → 10
    pub limit: usize,
}

/// Connects a file to another file (link) or to a hub (tag/project/session).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub kind: String,
}

/// A file or a hub in the graph view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GNode {
    pub id: String,
    pub label: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agent: bool,
}

/// A note as a line of a table or a card on a board.
#[derive(Debug, Clone, Serialize)]
pub struct PropRow {
    pub path: String,
    pub title: String,
    pub updated: i64,
    pub props: Properties,
}

/// What `sync` compares to decide whether a file changed.
#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    mtime: i64,
    size: i64,
}

/// A file read and ready to be written to the cache.
struct Doc {
    card: Card,
    text: String,
    props: Properties,
    /// `#tags` written in the text; indexed like the card's, never written back.
    inline: Vec<String>,
    stamp: Stamp,
}

impl Index {
    /// Opens (or creates) the cache at <vault>/.orbis/index.db.
    pub fn open(v: Vault) -> Result<Self> {
        let db = open_db(&v.root.join(META_DIR).join("index.db"))?;
        Ok(Self { v, db: Mutex::new(db), tidied: AtomicBool::new(false) })
    }

    /// `Vault::find`, which opens only the code whose words here can match.
    pub fn find(&self, find: &Find, with: &str) -> Result<Found> {
        self.v.find(find, with, &self.without(find)?)
    }

    /// Code that surely has no match, as last read. The text kept here has its spaces run together,
    /// is cut off in long files and lacks the tags of a page; a pattern is not tried on it at all.
    fn without(&self, find: &Find) -> Result<HashSet<String>> {
        let text = find.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if find.regex || text.is_empty() {
            return Ok(HashSet::new());
        }
        let re = orbis_vault::pattern(&Find { text, case: find.case, ..Default::default() })?;
        // Its own connection, so the window's other questions don't wait for this one.
        let db = Connection::open_with_flags(self.v.root.join(META_DIR).join("index.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(Duration::from_secs(5))?;
        let mut st = db.prepare(
            "SELECT n.path, f.body FROM nodes n JOIN fts f ON f.rowid = n.id
             WHERE n.mtime <> -1 AND n.size <= 262144 AND n.path NOT LIKE '%.htm%' AND n.path NOT LIKE '%.svg'",
        )?;
        let mut rows = st.query([])?;
        let mut out = HashSet::new();
        while let Some(r) = rows.next()? {
            // Text that isn't UTF-8 was changed on its way here; `Vault::find` says that it can't search it.
            let body = r.get_ref(1)?.as_str()?;
            if !re.is_match(body) && !body.contains('\u{FFFD}') {
                out.insert(r.get(0)?);
            }
        }
        Ok(out)
    }

    /// Indexes new/changed files, drops deleted ones; returns how many were (re)indexed.
    pub fn sync(&self) -> Result<usize> {
        self.sync_listed(|| {})
    }

    /// The first `sync_listed` after opening. It also finishes a rename that was cut short, so
    /// the notes that changes are read as they are after it.
    pub fn catch_up(&self, listed: impl FnOnce()) -> Result<usize> {
        self.v.finish_rename();
        self.sync_listed(listed)
    }

    /// `sync`, for a window that waits: when much is new, `listed` runs once every file is there by
    /// name, before the slow part of reading them all.
    pub fn sync_listed(&self, listed: impl FnOnce()) -> Result<usize> {
        let mut known: HashMap<String, Stamp> = {
            let db = self.db();
            let mut st = db.prepare("SELECT path, mtime, size FROM nodes")?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, Stamp { mtime: r.get(1)?, size: r.get(2)? })))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let (mut changed, mut names) = (Vec::new(), Vec::new());
        // Asked once for each folder, not for every file: looking for links on the way is slow.
        let mut has_cards: HashMap<String, bool> = HashMap::new();
        let temps = self.v.walk_past(|rel, meta| {
            let folder = folder_of(&rel);
            let cards = has_cards.get(folder).copied().unwrap_or_else(|| {
                let found = self.v.has_sidecars(folder);
                has_cards.insert(folder.into(), found);
                found
            });
            let stamp = self.stamp(&rel, &meta, cards);
            let old = known.remove(&rel);
            if old.is_none() {
                names.push(name_only(&rel, &meta));
            }
            if old != Some(stamp) {
                changed.push((rel, stamp));
            }
            Ok(())
        })?;
        let bulk = if changed.len() > 500 { self.bulk().ok() } else { None }; // without it, it is only slower
        if names.len() > 500 {
            // Another process may have read some of them by now: what it has is more than a name.
            let there = |db: &Connection, d: &Doc| db.prepare_cached("SELECT 1 FROM nodes WHERE path=?")?.exists([&d.card.path]);
            for some in names.chunks(1000) {
                self.write(|db| some.iter().try_for_each(|d| if there(db, d)? { Ok(()) } else { insert(db, d) }))?;
            }
            listed();
        }
        drop(names);

        let mut n = 0;
        self.load_all(&changed, |docs| {
            n += docs.len();
            self.save(docs)
        })?;
        drop(bulk);
        let unlinked: i64 = self.db().query_row("PRAGMA application_id", [], |r| r.get(0))?;
        if !changed.is_empty() || !known.is_empty() || unlinked != 0 {
            self.write(|db| {
                known.keys().try_for_each(|gone| delete(db, gone).map(drop))?;
                resolve_wikilinks(db)?;
                Ok(db.pragma_update(None, "application_id", 0)?)
            })?;
        }
        // Last, so nobody waits for it.
        if !self.tidied.swap(true, Ordering::Relaxed) {
            self.v.tidy(temps, SystemTime::now());
        }
        Ok(n)
    }

    /// While a lot is saved, the slow part of it, writing the log into the database and waiting for
    /// the disk, is done by a connection of its own. Nobody waits for that one.
    fn bulk(&self) -> Result<Bulk<'_>> {
        let log = Connection::open(self.v.root.join(META_DIR).join("index.db"))?;
        self.empties_log(false)?;
        let (stop, stopped) = sync_channel::<()>(0);
        let thread = std::thread::spawn(move || {
            loop {
                let last = stopped.recv_timeout(Duration::from_millis(250)) == Err(RecvTimeoutError::Disconnected);
                let _ = log.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |_| Ok(()));
                if last {
                    return;
                }
            }
        });
        Ok(Bulk { ix: self, stop: Some(stop), thread: Some(thread) })
    }

    /// Whether this connection writes the log into the database itself, as SQLite does unless told not to.
    fn empties_log(&self, yes: bool) -> Result<()> {
        Ok(self.db().pragma_update_and_check(None, "wal_autocheckpoint", if yes { 1000 } else { 0 }, |_| Ok(()))?)
    }

    /// Saves one batch of a sync. Marked in the file (`application_id`) until `[[links]]` are worked
    /// out at the end: a sync that never got there is known by it.
    fn save(&self, docs: &[(usize, Doc)]) -> Result<()> {
        let start = Instant::now();
        self.write(|db| {
            docs.iter().try_for_each(|(_, d)| insert(db, d))?;
            Ok(db.pragma_update(None, "application_id", 1)?)
        })?;
        // Whoever waits to read or write only looks now and then, and would find it taken again
        // each time. Reading files goes on meanwhile.
        std::thread::sleep(start.elapsed() / 8);
        Ok(())
    }

    /// (Re)indexes one file now.
    pub fn put(&self, rel: &str) -> Result<()> {
        let abs = self.v.resolve(rel)?;
        let rel = self.v.rel(&abs)?;
        let meta = fs::metadata(&abs).with_context(|| format!("open {rel}"))?;
        let doc = self.load(&rel, self.stamp(&rel, &meta, self.v.has_sidecars(folder_of(&rel))))?;
        self.write(|db| {
            insert(db, &doc)?;
            resolve_wikilinks_for(db, &doc.card.path)
        })
    }

    pub fn remove(&self, rel: &str) -> Result<()> {
        self.write(|db| {
            delete(db, rel)?;
            resolve_wikilinks_for(db, rel)
        })
    }

    /// Drops `rel` and, if it was a folder, everything under it.
    fn remove_tree(&self, rel: &str) -> Result<Vec<String>> {
        let mut gone: Vec<String> = Vec::new();
        self.write(|db| {
            // '0' is the character after '/'.
            let mut st = db.prepare_cached("SELECT path FROM nodes WHERE path = ?1 OR (path >= ?1 || '/' AND path < ?1 || '0')")?;
            gone = st.query_map([rel], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            gone.iter().try_for_each(|p| delete(db, p).map(drop))?;
            gone.iter().try_for_each(|p| resolve_wikilinks_for(db, p))
        })?;
        Ok(gone)
    }

    /// Ranks cards by full-text relevance (title > summary > tags > body).
    /// Empty text falls back to `list` (most recent first).
    pub fn search(&self, q: &Query) -> Result<Vec<Card>> {
        let toks = tokens(&q.text);
        if toks.is_empty() {
            return self.list(q);
        }
        let (filter, args) = filters(q);
        let sql = format!(
            "SELECT {CARD_COLS} FROM fts JOIN nodes n ON n.id = fts.rowid
             WHERE fts MATCH ?{filter} ORDER BY bm25(fts, 10.0, 5.0, 3.0, 1.0) LIMIT {}",
            limit(q)
        );
        let db = self.db();
        let run = |m: String| cards(&db, &sql, std::iter::once(&m).chain(&args));
        let out = run(toks.join(" "))?;
        if !out.is_empty() || toks.len() == 1 {
            return Ok(out);
        }
        run(toks.join(" OR ")) // nothing matched every word: rank by any
    }

    /// Cards, most recently updated first.
    pub fn list(&self, q: &Query) -> Result<Vec<Card>> {
        let (filter, args) = filters(q);
        let sql = format!("SELECT {CARD_COLS} FROM nodes n WHERE 1=1{filter} ORDER BY n.updated DESC, n.path LIMIT {}", limit(q));
        cards(&self.db(), &sql, &args)
    }

    /// Every card, newest first (the sidebar).
    pub fn all(&self) -> Result<Vec<Card>> {
        cards(&self.db(), &format!("SELECT {CARD_COLS} FROM nodes n ORDER BY n.updated DESC, n.path"), &[])
    }

    pub fn card(&self, rel: &str) -> Result<Card> {
        card(&self.db(), rel)
    }

    /// Every tag (lowercase) with the number of files that have it, most used first.
    pub fn tags(&self) -> Result<Vec<(String, i64)>> {
        let db = self.db();
        let mut st = db.prepare("SELECT dst, count(DISTINCT src) AS n FROM edges WHERE kind = 'tag' GROUP BY dst ORDER BY n DESC, dst")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Text files only the start of which is kept here: searching doesn't reach the rest.
    pub fn cut(&self) -> Result<Vec<String>> {
        let db = self.db();
        let mut st = db.prepare("SELECT path FROM nodes WHERE size > ?1 ORDER BY path")?;
        let rows = st.query_map([MAX_BODY as i64], |r| r.get(0))?;
        // Drawings are read whole.
        Ok(rows.filter(|p| p.as_ref().map_or(true, |p: &String| is_text(p) && !p.to_ascii_lowercase().ends_with(".excalidraw"))).collect::<rusqlite::Result<_>>()?)
    }

    /// Paths of files that link to `rel`.
    pub fn backlinks(&self, rel: &str) -> Result<Vec<String>> {
        let db = self.db();
        let mut st = db.prepare("SELECT DISTINCT src FROM edges WHERE kind = 'link' AND dst = ?1 AND src != ?1 ORDER BY src")?;
        let rows = st.query_map([rel], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The notes under `folder` ("" is the whole vault, templates left out).
    pub fn rows(&self, folder: &str) -> Result<Vec<PropRow>> {
        let db = self.db();
        // '0' is the character after '/'.
        let mut st = db.prepare_cached(
            "SELECT path, title, updated, props FROM nodes
             WHERE (?1 = '' AND path NOT LIKE 'templates/%') OR (path >= ?1 || '/' AND path < ?1 || '0')
             ORDER BY path",
        )?;
        let rows = st.query_map([folder], |r| {
            Ok(PropRow { path: r.get(0)?, title: r.get(1)?, updated: r.get(2)?, props: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default() })
        })?;
        Ok(rows.filter(|r| r.as_ref().map_or(true, |r| is_md(&r.path))).collect::<rusqlite::Result<_>>()?)
    }

    /// (notes linking to `rel`, notes mentioning its title), each with the line.
    pub fn references(&self, rel: &str) -> Result<(Vec<Reference>, Vec<Reference>)> {
        let linked = self.backlinks(rel)?;
        let title = self.card(rel)?.title;
        let words = tokens(&title).join(" ");
        let mut others: Vec<String> = Vec::new();
        if !words.is_empty() {
            let db = self.db();
            let mut st = db.prepare_cached("SELECT n.path FROM fts JOIN nodes n ON n.id = fts.rowid WHERE fts MATCH ?1 ORDER BY n.updated DESC LIMIT 100")?;
            // The words in this order, as one phrase.
            let phrase = format!("body : \"{}\"", words.replace(['"', '*'], ""));
            others = st.query_map([phrase], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        }
        self.v.references(rel, &title, &linked, &others)
    }

    /// Every file, every hub and every edge whose ends exist.
    pub fn graph(&self) -> Result<(Vec<GNode>, Vec<Edge>)> {
        let db = self.db();
        let mut st = db.prepare("SELECT path, title, type, created_by FROM nodes ORDER BY path")?;
        let rows = st.query_map([], |r| {
            let by: String = r.get(3)?;
            Ok(GNode { id: r.get(0)?, label: r.get(1)?, kind: r.get(2)?, agent: !by.is_empty() && by != "human" })
        })?;
        let mut nodes = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut st = db.prepare(
            "SELECT DISTINCT src, CASE kind WHEN 'link' THEN dst ELSE kind || ':' || dst END, kind FROM edges
             WHERE kind != 'link' OR dst IN (SELECT path FROM nodes)",
        )?;
        let edges = st.query_map([], edge)?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut hubs = HashSet::new();
        for e in &edges {
            if e.kind != "link" && hubs.insert(e.to.as_str()) {
                let label = e.to.split_once(':').map_or("", |(_, l)| l);
                nodes.push(GNode { id: e.to.clone(), label: label.into(), kind: e.kind.clone(), agent: false });
            }
        }
        Ok((nodes, edges))
    }

    /// Walks up to `depth` (1-3) hops from `rel`. A link is one hop in either
    /// direction, and so is file → shared tag/project/session → file. The
    /// start card comes first.
    pub fn neighbors(&self, rel: &str, depth: usize) -> Result<(Vec<Card>, Vec<Edge>)> {
        let db = self.db();
        let mut out = vec![card(&db, rel)?];
        let mut seen = HashSet::from([rel.to_string()]);
        let mut frontier = vec![rel.to_string()];
        let (mut edges, mut edge_seen) = (Vec::new(), HashSet::new());
        for _ in 0..depth.clamp(1, 3) {
            let mut next = Vec::new();
            for f in &frontier {
                for e in adjacent(&db, f)? {
                    // Hub edges read member → hub, so the other file is `from`.
                    let other = if e.kind == "link" && e.to != *f { &e.to } else { &e.from };
                    if seen.insert(other.clone()) {
                        next.push(other.clone());
                    }
                    if edge_seen.insert(e.clone()) {
                        edges.push(e);
                    }
                }
            }
            out.extend(next.iter().filter_map(|p| card(&db, p).ok()));
            frontier = next;
        }
        Ok((out, edges))
    }

    /// Keeps the cache fresh in the background; `on_change` gets each debounced
    /// batch of paths, or an empty one when a folder changed.
    pub fn watch(self: &Arc<Self>, on_change: impl Fn(Vec<String>) + Send + 'static) -> Result<WatchGuard> {
        watch::start(self.clone(), on_change)
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        // A panic elsewhere rolls its transaction back, so the connection is still good.
        self.db.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Runs `f` in a write transaction.
    fn write(&self, f: impl FnOnce(&Connection) -> Result<()>) -> Result<()> {
        let mut db = self.db();
        // IMMEDIATE: a deferred transaction that upgrades later fails instead of waiting.
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        f(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// mtime is the newer of the file and its sidecar card, so editing only the
    /// card of a PDF still counts as a change. `cards` is what `has_sidecars` said of its folder.
    fn stamp(&self, rel: &str, meta: &fs::Metadata, cards: bool) -> Stamp {
        let nanos = |m: &fs::Metadata| m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as i64);
        let mut mtime = nanos(meta);
        // Markdown cards live in frontmatter, never a sidecar.
        if cards
            && !is_md(rel)
            && let Some(side) = self.v.sidecar_meta(rel)
        {
            mtime = mtime.max(nanos(&side));
        }
        Stamp { mtime, size: meta.len() as i64 }
    }

    /// Reads files on many threads (first-time opens are slow under antivirus) and hands them to
    /// `save` a batch at a time, with their places in `files`. Reading goes on while a batch is
    /// saved, and one slow file holds up no other. A file that fails is skipped, so it can't stop a sync.
    fn load_all(&self, files: &[(String, Stamp)], mut save: impl FnMut(&[(usize, Doc)]) -> Result<()>) -> Result<()> {
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(files.len());
        let next = AtomicUsize::new(0);
        std::thread::scope(|s| {
            // Holds little, so files read but not saved yet never fill the memory.
            let (tx, rx) = sync_channel(threads);
            for _ in 0..threads {
                let (tx, next) = (tx.clone(), &next);
                s.spawn(move || {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((rel, stamp)) = files.get(i) else { return };
                        match self.load(rel, *stamp) {
                            Ok(doc) => {
                                if tx.send((i, doc)).is_err() {
                                    return; // nobody takes it any more: saving failed
                                }
                            }
                            Err(e) => eprintln!("orbis: skipped {rel}: {e:#}"),
                        }
                    }
                });
            }
            drop(tx);
            loop {
                let mut docs: Vec<_> = rx.iter().take(BATCH).collect();
                if docs.is_empty() {
                    return Ok(());
                }
                docs.sort_unstable_by_key(|(i, _)| *i);
                save(&docs)?;
            }
        })
    }

    fn load(&self, rel: &str, stamp: Stamp) -> Result<Doc> {
        let (mut card, body, props) = self.v.read_all(rel)?;
        card.path = rel.to_string();
        // The stamp keeps this from running again until the file changes.
        let text = if card.kind == "pdf" || rel.to_ascii_lowercase().ends_with(".pdf") { pdf::text(&self.v.resolve(rel)?) } else { plain_text(rel, &body) };
        let inline = if is_md(rel) { tags::inline(&body) } else { Vec::new() };
        Ok(Doc { card, text, props, inline, stamp })
    }
}

fn open_db(path: &Path) -> Result<Connection> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let err = match try_open(path) {
            Ok(db) => return Ok(db),
            Err(e) => e,
        };
        match err.sqlite_error_code() {
            // Switching to WAL can report busy without waiting when two processes start at once.
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => std::thread::sleep(Duration::from_millis(25)),
            // It's only a cache: throw a broken one away. A file the other
            // process holds open can't be removed on Windows; just try again.
            _ => {
                for suffix in ["", "-wal", "-shm"] {
                    let mut p = path.as_os_str().to_owned();
                    p.push(suffix);
                    let _ = fs::remove_file(p);
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        if Instant::now() > deadline {
            return Err(err).with_context(|| format!("open index {}", path.display()));
        }
    }
}

fn try_open(path: &Path) -> rusqlite::Result<Connection> {
    let mut db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(10))?;
    db.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(()))?;
    db.pragma_update(None, "synchronous", "NORMAL")?;
    let version = |db: &Connection| db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0));
    if version(&db)? != SCHEMA_VERSION {
        // Checked again under the write lock: the other process may have just rebuilt it.
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if version(&tx)? != SCHEMA_VERSION {
            tx.execute_batch("DROP TABLE IF EXISTS fts; DROP TABLE IF EXISTS nodes; DROP TABLE IF EXISTS edges; DROP TABLE IF EXISTS aliases;")?;
            tx.execute_batch(SCHEMA)?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        tx.commit()?;
    }
    let ok: String = db.query_row("PRAGMA quick_check(nodes)", [], |r| r.get(0))?;
    if ok != "ok" {
        return Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT), Some(ok)));
    }
    Ok(db)
}

fn folder_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// A file not read yet. No real file has this stamp, so a sync that is cut short reads it next time.
fn name_only(rel: &str, meta: &fs::Metadata) -> Doc {
    let card = Card {
        path: rel.into(),
        kind: type_of(rel).into(),
        title: default_title(rel, ""),
        updated: meta.modified().unwrap_or(UNIX_EPOCH).into(),
        ..Card::default()
    };
    Doc { card, text: String::new(), props: Properties::new(), inline: Vec::new(), stamp: Stamp { mtime: -1, size: -1 } }
}

/// Replaces whatever the cache holds for this file. It keeps its id: the full-text table writes out
/// all it has gathered each time an id is lower than the last, which made a first read very slow.
fn insert(db: &Connection, d: &Doc) -> Result<()> {
    let c = &d.card;
    let rel = c.path.as_str();
    let old = delete(db, rel)?;
    let name = rel.rsplit('/').next().unwrap_or(rel);
    db.prepare_cached(
        "INSERT INTO nodes(id,path,stem,type,title,summary,tags,project,created_by,session,updated,mtime,size,props)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
    )?
    .execute(params![
        old,
        rel,
        split_ext(name).0.to_lowercase(),
        c.kind,
        c.title,
        c.summary,
        serde_json::to_string(&c.tags)?,
        c.project,
        c.created_by,
        c.session,
        c.updated.timestamp(),
        d.stamp.mtime,
        d.stamp.size,
        serde_json::to_string(&d.props)?
    ])?;
    let id = db.last_insert_rowid();
    db.prepare_cached("INSERT INTO fts(rowid,title,summary,tags,body) VALUES(?,?,?,?,?)")?.execute(params![
        id,
        format!("{} {}", c.title, c.aliases.join(" ")),
        c.summary,
        format!("{} {} {}", c.tags.join(" "), c.project, d.inline.join(" ")),
        d.text
    ])?;
    for a in &c.aliases {
        db.prepare_cached("INSERT INTO aliases(path,name,alias) VALUES(?,?,?)")?.execute(params![rel, a.to_lowercase(), a])?;
    }
    let mut st = db.prepare_cached("INSERT OR IGNORE INTO edges(src,kind,raw,dst,name) VALUES(?1,?2,?3,?3,?4)")?;
    let mut add = |kind: &str, dst: &str| -> rusqlite::Result<()> {
        if dst.is_empty() || (kind == "link" && dst == rel) {
            return Ok(());
        }
        let wiki = if kind == "link" { dst.strip_prefix("[[").and_then(|s| s.strip_suffix("]]")) } else { None };
        st.execute(params![rel, kind, dst, wiki.unwrap_or_default().to_lowercase()])?;
        Ok(())
    };
    for l in &c.links {
        add("link", l)?;
    }
    for t in c.tags.iter().chain(&d.inline) {
        add("tag", &t.strip_prefix('#').unwrap_or(t).to_lowercase())?;
    }
    add("project", &c.project.to_lowercase())?;
    add("session", &c.session)?;
    Ok(())
}

/// Returns the id the file had.
fn delete(db: &Connection, rel: &str) -> Result<Option<i64>> {
    let id = db.prepare_cached("SELECT id FROM nodes WHERE path=?")?.query_row([rel], |r| r.get(0)).optional()?;
    if let Some(id) = id {
        db.prepare_cached("DELETE FROM fts WHERE rowid=?")?.execute([id])?;
        db.prepare_cached("DELETE FROM nodes WHERE id=?")?.execute([id])?;
    }
    db.prepare_cached("DELETE FROM edges WHERE src=?")?.execute([rel])?;
    db.prepare_cached("DELETE FROM aliases WHERE path=?")?.execute([rel])?;
    Ok(id)
}

/// Points "[[name]]" links matching `filter` at the file with that stem (or
/// exact path), or back at themselves when there is none.
fn resolve(db: &Connection, filter: &str, args: impl rusqlite::Params) -> Result<()> {
    const TARGET: &str = "coalesce((SELECT n.path FROM nodes n
        WHERE n.stem = edges.name OR n.path IN (substr(edges.raw, 3, length(edges.raw) - 4), substr(edges.raw, 3, length(edges.raw) - 4) || '.md')
        ORDER BY (n.type = 'note') DESC, length(n.path), n.path LIMIT 1),
        (SELECT a.path FROM aliases a WHERE a.name = edges.name ORDER BY length(a.path), a.path LIMIT 1), raw)";
    db.prepare_cached(&format!("UPDATE edges SET dst = {TARGET} WHERE {filter} AND name != '' AND dst != {TARGET}"))?.execute(args)?;
    Ok(())
}

fn resolve_wikilinks(db: &Connection) -> Result<()> {
    resolve(db, "1", [])
}

/// Only the links that adding or removing `rel` can affect: its own, and
/// those naming it.
fn resolve_wikilinks_for(db: &Connection, rel: &str) -> Result<()> {
    let stem = split_ext(rel.rsplit('/').next().unwrap_or(rel)).0.to_lowercase();
    resolve(db, "(src = ?1 OR dst = ?1 OR name IN (?2, ?3, ?4) OR name IN (SELECT name FROM aliases WHERE path = ?1))", params![rel, stem, rel.to_lowercase(), split_ext(rel).0.to_lowercase()])
}

/// SQL conditions and their arguments, in order.
fn filters(q: &Query) -> (String, Vec<String>) {
    let mut sql = String::new();
    let mut args = Vec::new();
    let mut add = |cond: &str, arg: String| {
        sql.push_str(cond);
        args.push(arg);
    };
    let hub = |kind: &str| format!(" AND EXISTS(SELECT 1 FROM edges e WHERE e.src = n.path AND e.kind = '{kind}' AND e.dst = ?)");
    if !q.kind.is_empty() {
        add(" AND n.type = ?", q.kind.clone());
    }
    if !q.project.is_empty() {
        add(&hub("project"), q.project.to_lowercase());
    }
    if !q.tag.is_empty() {
        // A tag takes in the ones nested under it: "a" finds "a/b" ('0' follows '/').
        let tag = q.tag.strip_prefix('#').unwrap_or(&q.tag).to_lowercase();
        sql.push_str(" AND EXISTS(SELECT 1 FROM edges e WHERE e.src = n.path AND e.kind = 'tag' AND (e.dst = ? OR (e.dst >= ? AND e.dst < ?)))");
        args.extend([tag.clone(), format!("{tag}/"), format!("{tag}0")]);
    }
    (sql, args)
}

fn limit(q: &Query) -> usize {
    if q.limit == 0 || q.limit > 100 { 10 } else { q.limit }
}

/// Free text as safe FTS5 terms: each word quoted, the last one a prefix.
fn tokens(s: &str) -> Vec<String> {
    let mut out: Vec<String> = s
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .take(12)
        .map(|w| format!("\"{w}\""))
        .collect();
    if let Some(last) = out.last_mut() {
        last.push('*');
    }
    out
}

fn cards<'a>(db: &Connection, sql: &str, args: impl IntoIterator<Item = &'a String>) -> Result<Vec<Card>> {
    let mut st = db.prepare_cached(sql)?;
    let rows = st.query_map(params_from_iter(args), to_card)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn card(db: &Connection, rel: &str) -> Result<Card> {
    let mut st = db.prepare_cached(&format!("SELECT {CARD_COLS} FROM nodes n WHERE n.path = ?"))?;
    let mut rows = st.query_map([rel], to_card)?;
    Ok(rows.next().with_context(|| format!("{rel}: not found"))??)
}

fn to_card(r: &Row) -> rusqlite::Result<Card> {
    Ok(Card {
        path: r.get(0)?,
        kind: r.get(1)?,
        title: r.get(2)?,
        summary: r.get(3)?,
        tags: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
        project: r.get(5)?,
        created_by: r.get(6)?,
        session: r.get(7)?,
        updated: chrono::DateTime::from_timestamp(r.get(8)?, 0).unwrap_or_default(),
        links: vec![],
        aliases: serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default(),
    })
}

fn edge(r: &Row) -> rusqlite::Result<Edge> {
    Ok(Edge { from: r.get(0)?, to: r.get(1)?, kind: r.get(2)? })
}

fn adjacent(db: &Connection, f: &str) -> Result<Vec<Edge>> {
    let mut st = db.prepare_cached(
        "SELECT e.src, e.dst, 'link' FROM edges e JOIN nodes n ON n.path = e.dst WHERE e.kind = 'link' AND e.src = ?1
         UNION
         SELECT src, dst, 'link' FROM edges WHERE kind = 'link' AND dst = ?1
         UNION
         SELECT src, kind || ':' || dst, kind FROM edges WHERE src = ?1 AND kind IN ('tag','project','session')
         UNION
         SELECT m.src, m.kind || ':' || m.dst, m.kind FROM edges h
           JOIN edges m ON m.kind = h.kind AND m.dst = h.dst AND m.src != h.src
           WHERE h.src = ?1 AND h.kind IN ('tag','project','session')
             AND (SELECT count(*) FROM (SELECT 1 FROM edges c WHERE c.kind = h.kind AND c.dst = h.dst LIMIT ?2 + 1)) <= ?2",
    )?;
    let rows = st.query_map(params![f, MAX_HUB], edge)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests;
