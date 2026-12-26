//! The Orbis folder: layout, path safety, node cards, history.
//! Files on disk are the source of truth; everything else is a cache.

mod find;
mod links;
mod moving;
mod swap;
mod text;
mod tidy;

use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_yaml_ng::{Mapping, Value};
use sha2::{Digest, Sha256};

pub use find::{Changed, Find, Found, Listed, Outcome, Pick, Tag, Task, Unread, pattern, toggle_task};
pub use links::{Reference, Renamed};
pub use text::{default_title, extract_links, plain_text, slug, split_frontmatter};
pub use tidy::{TEMP, tidy_exports};

/// Frontmatter keys that make up the card; every other key is a property.
pub const CARD_KEYS: [&str; 7] = ["title", "summary", "tags", "project", "links", "created_by", "session"];

pub type Properties = serde_json::Map<String, serde_json::Value>;

/// (node type, top-level folder)
pub const TYPE_DIRS: [(&str, &str); 6] = [
    ("note", "notes"),
    ("page", "pages"),
    ("artifact", "artifacts"),
    ("pdf", "pdfs"),
    ("image", "images"),
    ("file", "files"),
];

/// Holds sidecar cards, history and the index cache.
pub const META_DIR: &str = ".orbis";

/// Caps how much text is read for indexing and summaries.
pub const MAX_BODY: u64 = 256 << 10;

/// Old versions kept per file.
const MAX_HISTORY: usize = 20;

/// The cheap summary of a file that agents read before the file itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Other names a Markdown note answers to (`aliases:`); read only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub project: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub created_by: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub session: String,
    pub updated: DateTime<Utc>,
}

/// An agent's change the person hasn't accepted yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentChange {
    pub path: String,
    pub by: String,
    pub at: DateTime<Utc>,
    /// Version from before the first unreviewed change; None if the agent created the file.
    pub base: Option<String>,
    /// The file as the agent left it. Any later edit by someone else counts as accepting.
    pub revision: String,
}

#[derive(Debug, Clone)]
pub struct Vault {
    pub root: PathBuf,
    /// The root with links resolved; None where the OS can't tell.
    real: Option<PathBuf>,
}

/// Held while changing files, so the app and any number of agents take turns.
pub struct Lock(#[allow(dead_code)] Option<fs::File>);

impl Vault {
    /// Opens any folder. A new or empty one gets the standard layout; one that
    /// already has files (an Obsidian vault, a project) only gets `.orbis`.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = std::path::absolute(root.as_ref())?;
        let empty = fs::read_dir(&root).map_or(true, |mut d| d.next().is_none());
        let meta = format!("{META_DIR}/meta");
        let mut v = Self { root, real: None };
        // A folder from somewhere else can hold anything, also in here.
        for e in fs::read_dir(v.own(v.root.join(META_DIR))?).into_iter().flatten() {
            v.own(e?.path())?;
        }
        for d in TYPE_DIRS.iter().map(|(_, d)| *d).filter(|_| empty).chain([meta.as_str()]) {
            fs::create_dir_all(v.root.join(d)).with_context(|| format!("create {d} in {}", v.root.display()))?;
        }
        v.real = fs::canonicalize(&v.root).ok();
        Ok(v)
    }

    /// Takes the folder's write lock, shared by every Orbis process. Hold it from reading a
    /// file to writing it back. Not reentrant: take it once, at the outermost operation.
    pub fn lock(&self) -> Result<Lock> {
        self.lock_within(500)
    }

    fn lock_within(&self, tries: u32) -> Result<Lock> {
        let file = fs::File::options().create(true).truncate(false).write(true).open(self.own(self.root.join(META_DIR).join("lock"))?)?;
        for _ in 0..tries {
            match file.try_lock() {
                Ok(()) => return Ok(Lock(Some(file))),
                Err(fs::TryLockError::WouldBlock) => std::thread::sleep(std::time::Duration::from_millis(20)),
                Err(fs::TryLockError::Error(_)) => return Ok(Lock(None)), // some network drives have no locks
            }
        }
        bail!("another program has been changing this folder for 10 seconds; try again")
    }

    /// A free path for a new file: in `folder` if given, else in the folder for
    /// its type, else (a folder without the standard layout) at the top.
    pub fn new_path(&self, kind: &str, folder: Option<&str>, name: &str) -> String {
        let home = if kind == "drawing" { "artifact" } else { kind };
        let dir = folder.unwrap_or_else(|| dir_for(home).filter(|d| self.root.join(d).is_dir()).unwrap_or(""));
        let dir = dir.trim_matches('/');
        self.free_path(&if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") })
    }

    /// Every visible folder, empty ones included.
    pub fn folders(&self) -> Result<Vec<String>> {
        let dirs = walkdir::WalkDir::new(&self.root).min_depth(1).sort_by_file_name().into_iter().filter_entry(visible).flatten();
        dirs.filter(|e| e.file_type().is_dir()).map(|e| self.rel(e.path())).collect()
    }

    pub fn create_folder(&self, rel: &str) -> Result<()> {
        let abs = self.resolve(rel)?;
        if abs.exists() {
            bail!("{rel} already exists");
        }
        Ok(fs::create_dir_all(abs)?)
    }

    /// Absolute path for a vault-relative path ("notes/a.md"), or an error if it
    /// escapes the vault or names anything hidden (which includes `.orbis`).
    pub fn resolve(&self, rel: &str) -> Result<PathBuf> {
        Ok(self.at(rel)?.1)
    }

    /// (cleaned relative path, absolute path)
    fn at(&self, rel: &str) -> Result<(String, PathBuf)> {
        let rel = clean(rel)?;
        let abs = self.root.join(&rel);
        // The name looks fine, but a link can lead outside, and Windows short names
        // (GIT~1) can alias hidden folders. Ask the OS where it really goes.
        if let Some(real) = &self.real {
            let there = abs.ancestors().find(|p| fs::symlink_metadata(p).is_ok()).context("the folder is gone")?;
            let target = fs::canonicalize(there).with_context(|| format!("open {rel}"))?;
            let inside = target.strip_prefix(real).ok();
            if !inside.is_some_and(|r| r.components().all(|c| !c.as_os_str().to_string_lossy().starts_with('.'))) {
                bail!("invalid path {rel:?}: it leads outside this folder");
            }
        }
        Ok((rel, abs))
    }

    /// Forward-slash vault-relative form of an absolute path inside the vault.
    pub fn rel(&self, abs: &Path) -> Result<String> {
        let r = abs.strip_prefix(&self.root)?;
        Ok(r.to_string_lossy().replace('\\', "/"))
    }

    /// `abs`, a path inside `.orbis`, or an error if a link on the way leads somewhere else.
    fn own(&self, abs: PathBuf) -> Result<PathBuf> {
        if let Some(link) = abs.ancestors().take_while(|p| *p != self.root).find(|p| p.is_symlink()) {
            bail!("{} is a link, and Orbis only keeps its own files in the folder itself; remove the link first", self.rel(link)?);
        }
        Ok(abs)
    }

    /// Where the card for a non-Markdown file lives.
    pub fn sidecar_path(&self, rel: &str) -> Result<PathBuf> {
        self.kept("meta", rel, ".json")
    }

    /// Whether files in this folder can have such cards at all: there is a place for them, not a link.
    pub fn has_sidecars(&self, folder: &str) -> bool {
        let mut dir = self.root.join(META_DIR).join("meta");
        // Joining nothing adds a slash, and a name with one at its end is what the link leads to.
        if !folder.is_empty() {
            dir.push(folder);
        }
        self.own(dir).is_ok_and(|dir| dir.is_dir())
    }

    /// What the disk says of the card for `rel`, if it has one. Only for a folder that `has_sidecars`
    /// has just said yes to: the way there is not checked for links again.
    pub fn sidecar_meta(&self, rel: &str) -> Option<fs::Metadata> {
        fs::symlink_metadata(self.place("meta", rel, ".json")).ok().filter(|m| !m.is_symlink())
    }

    fn kept(&self, what: &str, rel: &str, suffix: &str) -> Result<PathBuf> {
        self.own(self.place(what, rel, suffix))
    }

    /// Where Orbis keeps something about the file `rel`: under its own name with `suffix`, or a
    /// shortened one if the disk doesn't take a name that long.
    fn place(&self, what: &str, rel: &str, suffix: &str) -> PathBuf {
        let dir = self.root.join(META_DIR).join(what);
        let (folder, name) = rel.rsplit_once('/').unwrap_or(("", rel));
        let long = |s: &str| if cfg!(windows) { s.encode_utf16().count() } else { s.len() };
        if long(name) + suffix.len() <= 255 {
            return dir.join(format!("{rel}{suffix}"));
        }
        let start: String = name.chars().take(40).collect();
        dir.join(folder).join(format!("{start}~{}{suffix}", revision_of(name.as_bytes())))
    }

    /// Calls `f` for every content file; hidden files and folders are skipped,
    /// and so are entries the OS won't let us stat.
    pub fn walk(&self, f: impl FnMut(String, fs::Metadata) -> Result<()>) -> Result<()> {
        self.walk_all(f, |_| {}).map(drop)
    }

    /// `walk`; returns the temp files and folders it went past, for `tidy`.
    pub fn walk_past(&self, f: impl FnMut(String, fs::Metadata) -> Result<()>) -> Result<Vec<PathBuf>> {
        self.walk_all(f, |_| {})
    }

    /// `walk_past`, which tells `missed` of folders that couldn't be listed.
    fn walk_all(&self, mut f: impl FnMut(String, fs::Metadata) -> Result<()>, mut missed: impl FnMut(String)) -> Result<Vec<PathBuf>> {
        let mut temps = Vec::new();
        let shown = |e: &walkdir::DirEntry| {
            if tidy::is_temp(e.file_name()) {
                temps.push(e.path().to_path_buf());
            }
            visible(e)
        };
        for e in walkdir::WalkDir::new(&self.root).sort_by_file_name().into_iter().filter_entry(shown) {
            let e = match e {
                Ok(e) => e,
                Err(e) => {
                    // One deleted meanwhile has nothing left to miss.
                    let gone = e.io_error().is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound);
                    if !gone && let Some(p) = e.path() && let Ok(rel) = self.rel(p) {
                        missed(format!("{rel}/"));
                    }
                    continue;
                }
            };
            if e.file_type().is_file()
                && let Ok(meta) = e.metadata()
            {
                f(self.rel(e.path())?, meta)?;
            }
        }
        Ok(temps)
    }

    /// The card and, for text files, the body without frontmatter (capped at 256 KiB).
    pub fn read(&self, rel: &str) -> Result<(Card, String)> {
        let (card, body, _) = self.read_all(rel)?;
        Ok((card, body))
    }

    /// `read`, plus a note's properties.
    pub fn read_all(&self, rel: &str) -> Result<(Card, String, Properties)> {
        let (rel, abs) = self.at(rel)?;
        let rel = &rel;
        let meta = fs::metadata(&abs).with_context(|| format!("open {rel}"))?;
        if !meta.is_file() {
            bail!("{rel} is not a file");
        }
        let mut body = String::new();
        if is_text(rel) {
            let mut raw = Vec::new();
            // A drawing cut short isn't valid JSON, so its words would be lost.
            let cap = if ext_of(rel) == ".excalidraw" { 16 << 20 } else { MAX_BODY };
            fs::File::open(&abs).with_context(|| format!("open {rel}"))?.take(cap).read_to_end(&mut raw)?;
            body = String::from_utf8_lossy(&raw).into_owned();
        }
        let mut c = Card::default();
        let mut props = Properties::new();
        if is_md(rel) {
            let (fm, rest) = split_frontmatter(&body);
            // Bad frontmatter means no card; the file stays usable.
            if let Ok(m) = parse_front(fm) {
                apply_front(&mut c, &m);
                props = properties(&m);
            }
            body = rest.trim_start_matches(['\r', '\n']).to_string();
        } else if let Ok(raw) = self.sidecar_path(rel).and_then(|p| Ok(fs::read(p)?)) {
            c = serde_json::from_slice(&raw).unwrap_or_default();
        }
        c.path = rel.clone();
        c.kind = type_of(rel).into();
        c.updated = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH).into();
        if c.title.is_empty() {
            c.title = text::default_title(rel, &body);
        }
        if c.summary.is_empty() {
            c.summary = text::fallback_summary(rel, &body);
        }
        c.links.extend(extract_links(rel, &body));
        dedupe(&mut c.links);
        Ok((c, body, props))
    }

    /// Sets or (None) removes one property of a note, touching only that key's lines.
    /// Returns whether the file changed.
    pub fn set_property(&self, rel: &str, key: &str, value: Option<&serde_json::Value>) -> Result<bool> {
        let rel = &clean(rel)?;
        if !is_md(rel) {
            bail!("only Markdown notes have properties");
        }
        if key.trim() != key || key.is_empty() || key.contains(['\n', '\r']) {
            bail!("invalid property name {key:?}");
        }
        if CARD_KEYS.contains(&key) {
            bail!("{key} is part of the card; change it there");
        }
        let scalar = |v: &serde_json::Value| !v.is_array() && !v.is_object() && !v.is_null();
        if value.is_some_and(|v| !scalar(v) && !v.as_array().is_some_and(|a| a.iter().all(scalar))) {
            bail!("a property is text, a number, true or false, or a list of those");
        }
        let raw = self.read_raw(rel)?;
        let text = std::str::from_utf8(&raw).ok().with_context(|| format!("{rel} isn't UTF-8 text, so it can't be changed"))?;
        if text::broken_frontmatter(text) {
            bail!("{rel}: the properties at the top aren't valid YAML; fix them first");
        }
        let (fm, body) = split_frontmatter(text);
        let want = parse_front(fm)?;
        let value = value.map(serde_yaml_ng::to_value).transpose()?;
        if want.get(key) == value.as_ref() {
            return Ok(false);
        }
        let last = value.is_none() && want.len() == 1;
        let mut out = set_keys(text, fm.to_string(), want, vec![(key, value)])?;
        // The last property gone: no empty block left behind.
        if last && split_frontmatter(std::str::from_utf8(&out)?).0.trim().is_empty() {
            let bom = if text.starts_with('\u{FEFF}') { "\u{FEFF}" } else { "" };
            out = format!("{bom}{}", body.strip_prefix("\r\n").or_else(|| body.strip_prefix('\n')).unwrap_or(body)).into_bytes();
        }
        self.snapshot(rel)?;
        self.replace_raw(rel, &raw, &out)?;
        Ok(true)
    }

    /// The whole file exactly as stored, frontmatter included.
    pub fn read_raw(&self, rel: &str) -> Result<Vec<u8>> {
        fs::read(self.resolve(rel)?).with_context(|| format!("open {rel}"))
    }

    /// Fingerprint of the file's current bytes. Editors send back the one they
    /// started from, so a stale save is refused instead of losing work.
    pub fn revision(&self, rel: &str) -> Result<String> {
        Ok(revision_of(&self.read_raw(rel)?))
    }

    /// Fails unless the file still has revision `expected`.
    pub fn check_revision(&self, rel: &str, expected: &str) -> Result<()> {
        let now = self.revision(rel)?;
        if now != expected {
            bail!("{rel} changed since you read it (now revision {now}); read it again and redo your change");
        }
        Ok(())
    }

    /// Saves content and its card, keeping the previous version in history.
    /// Markdown cards go into frontmatter (keys Orbis doesn't know are kept),
    /// others into a sidecar JSON.
    /// Markdown that can't hold a card (not UTF-8, or broken frontmatter) is saved as it is.
    pub fn write(&self, mut c: Card, content: &[u8]) -> Result<Card> {
        let (rel, abs) = self.at(&c.path)?;
        c.path = rel;
        let was = match fs::read(&abs) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            read => Some(read.with_context(|| format!("open {}", c.path))?), // unread, it would be replaced unseen
        };
        if is_md(&c.path) {
            let text = std::str::from_utf8(content).ok().filter(|t| !text::broken_frontmatter(t));
            let out = match text {
                Some(text) => {
                    let old = String::from_utf8_lossy(was.as_deref().unwrap_or_default());
                    let (fm, body) = split_frontmatter(text);
                    let mut stored = Card::default();
                    apply_front(&mut stored, &parse_front(fm)?);
                    strip_body_links(&mut c, body, &stored.links);
                    with_card(text, split_frontmatter(&old).0, &c)?
                }
                None => content.to_vec(),
            };
            self.snapshot(&c.path)?;
            write_over(&through(&abs), was.as_deref(), &out, was.is_none())?;
        } else {
            self.snapshot(&c.path)?;
            write_over(&through(&abs), was.as_deref(), content, was.is_none())?;
            strip_body_links(&mut c, &String::from_utf8_lossy(content), &[]);
            self.write_sidecar(&c)?;
        }
        Ok(self.read(&c.path)?.0)
    }

    /// Saves bytes exactly as given (the human editor path). The card is
    /// whatever the frontmatter or existing sidecar says.
    pub fn write_raw(&self, rel: &str, content: &[u8]) -> Result<()> {
        write_atomic(&through(&self.resolve(rel)?), content)
    }

    /// `write_raw`, if there is no such file yet, not even one another program made a moment ago.
    pub fn write_new(&self, rel: &str, content: &[u8]) -> Result<()> {
        write_over(&through(&self.resolve(rel)?), None, content, true)
    }

    /// `write_raw`, if the file still holds `old`. For every change worked out from what was read:
    /// other programs don't take our lock.
    pub fn replace_raw(&self, rel: &str, old: &[u8], content: &[u8]) -> Result<()> {
        write_over(&through(&self.resolve(rel)?), Some(old), content, false)
    }

    /// Changes only the title.
    pub fn set_title(&self, rel: &str, title: &str) -> Result<()> {
        let c = self.read(rel)?.0;
        self.save_card(Card { title: title.into(), ..c })
    }

    /// Updates only the card; the body stays as it is, and so does the rest of the
    /// frontmatter. Fields still as `read` gave them are left alone, so a title or
    /// summary worked out from the text isn't written into the file.
    pub fn save_card(&self, mut c: Card) -> Result<()> {
        c.path = clean(&c.path)?;
        let shown = self.read(&c.path)?.0;
        let raw = self.read_raw(&c.path)?;
        let text = String::from_utf8_lossy(&raw);
        if !is_md(&c.path) {
            let body = if is_text(&c.path) { &*text } else { "" };
            let own: Card = fs::read(self.sidecar_path(&c.path)?).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default();
            let stored = own.links.clone();
            unchanged(&mut c, &shown, own);
            strip_body_links(&mut c, body, &stored);
            return self.write_sidecar(&c);
        }
        if std::str::from_utf8(&raw).is_err() {
            bail!("{} isn't UTF-8 text, so its card can't be saved", c.path);
        }
        if text::broken_frontmatter(&text) {
            bail!("{}: the properties at the top aren't valid YAML; fix them first", c.path);
        }
        let (fm, body) = split_frontmatter(&text);
        let mut own = Card::default();
        apply_front(&mut own, &parse_front(fm)?);
        let stored = own.links.clone();
        unchanged(&mut c, &shown, own);
        strip_body_links(&mut c, body, &stored);
        let out = with_card(&text, "", &c)?;
        if out == raw {
            return Ok(());
        }
        self.snapshot(&c.path)?;
        self.replace_raw(&c.path, &raw, &out)
    }

    /// Copies an outside file into the vault, in the folder for its type.
    pub fn import(&self, src: &Path, mut c: Card) -> Result<Card> {
        let data = fs::read(src).with_context(|| format!("open {}", src.display()))?;
        let name = src.file_name().context("not a file")?.to_string_lossy().into_owned();
        let (stem, ext) = split_ext(&name);
        if c.path.is_empty() {
            let name = name.trim_start_matches('.');
            c.path = self.new_path(type_for_ext(ext), None, name);
        }
        if c.title.is_empty() && !is_md(&c.path) {
            c.title = stem.to_string();
        }
        if is_md(&c.path) {
            // Keep the note's own card; only fill in what the caller gave.
            let body = String::from_utf8_lossy(&data);
            let mut own = Card::default();
            apply_front(&mut own, &parse_front(split_frontmatter(&body).0).unwrap_or_default());
            fill(&mut c, own);
        }
        self.write(c, &data)
    }

    /// Moves a file (and its sidecar) to the OS recycle bin.
    pub fn trash(&self, rel: &str) -> Result<()> {
        let abs = self.resolve(rel)?;
        if !abs.is_file() {
            bail!("{rel} is not a file");
        }
        let side = self.sidecar_path(&clean(rel)?)?;
        self.mark_path(&clean(rel)?)?; // an error is said before anything is deleted
        trash::delete(&abs).with_context(|| format!("move {rel} to the recycle bin"))?;
        if side.exists() {
            trash::delete(&side)?;
        }
        self.keep_change(rel)?;
        Ok(())
    }

    /// Moves a folder and the cards of what is in it to the OS recycle bin; returns the files that were in it.
    pub fn trash_folder(&self, rel: &str) -> Result<Vec<String>> {
        let (rel, abs) = self.at(rel)?;
        if !abs.is_dir() || abs.is_symlink() {
            bail!("{rel} is not a folder");
        }
        let inside = format!("{rel}/");
        let mut files = Vec::new();
        self.walk(|p, _| {
            files.extend(p.starts_with(&inside).then_some(p));
            Ok(())
        })?;
        let cards = self.own(self.root.join(META_DIR).join("meta").join(&rel))?;
        for p in &files {
            self.mark_path(p)?; // an error is said before anything is deleted
        }
        trash::delete(&abs).with_context(|| format!("move {rel} to the recycle bin"))?;
        if cards.exists() {
            trash::delete(&cards)?;
        }
        for p in &files {
            self.keep_change(p)?;
        }
        Ok(files)
    }

    /// Renames a file inside the vault, card included. Never overwrites.
    pub fn rename(&self, from: &str, to: &str) -> Result<String> {
        let ((from, a), (to, b)) = self.may_rename(from, to)?;
        fs::create_dir_all(b.parent().unwrap())?;
        fs::rename(&a, &b)?;
        // The file has moved: an error now would leave the links to it as they were.
        if let Err(e) = self.carry(&from, &to, false) {
            eprintln!("orbis: the card or versions of {from} stayed behind: {e:#}");
        }
        Ok(to)
    }

    /// Both names, cleaned and as absolute paths, if the file `from` can be renamed to `to`.
    fn may_rename(&self, from: &str, to: &str) -> Result<((String, PathBuf), (String, PathBuf))> {
        let ((from, a), (to, b)) = (self.at(from)?, self.at(to)?);
        if !a.is_file() {
            bail!("{from} is not a file");
        }
        if is_md(&from) != is_md(&to) {
            bail!("can't change a file between Markdown and another kind by renaming it");
        }
        // Changing only letter case is the same file on Windows and macOS.
        let recase = !a.is_symlink() && from.to_lowercase() == to.to_lowercase() && same_file::is_same_file(&a, &b).unwrap_or(false);
        if b.exists() && !recase {
            bail!("{to} already exists");
        }
        let name = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
        if let Some(c) = name(&to).chars().find(|c| is_md(&to) && "#^[]|".contains(*c) && !name(&from).contains(*c)) {
            bail!("a note's name can't contain {c} because links to it wouldn't work");
        }
        Ok(((from, a), (to, b)))
    }

    /// Moves what Orbis keeps about a file after the file itself: card, versions, agent mark.
    /// `again` finishes one that was cut short: what the new name has got since stays.
    fn carry(&self, from: &str, to: &str, again: bool) -> Result<()> {
        let goes = |a: &Path, b: &Path| a.exists() && !(again && b.exists() && !same_file::is_same_file(a, b).unwrap_or(false));
        let (sa, sb) = (self.sidecar_path(from)?, self.sidecar_path(to)?);
        if goes(&sa, &sb) {
            fs::create_dir_all(sb.parent().unwrap())?;
            fs::rename(sa, sb)?;
            moving::step();
        }
        // Versions follow the file, joining any left by a deleted file of that name.
        let (ha, hb) = (self.history_dir(from)?, self.history_dir(to)?);
        for id in self.history(from)? {
            fs::create_dir_all(&hb)?;
            fs::rename(ha.join(&id), hb.join(&id))?;
            moving::step();
        }
        let (ma, mb) = (self.mark_path(from)?, self.mark_path(to)?);
        if goes(&ma, &mb) {
            // It holds the path too, which a shortened name is found by.
            let mark = AgentChange { path: to.into(), ..self.read_mark(from)? };
            fs::create_dir_all(mb.parent().unwrap())?;
            write_atomic(&ma, &serde_json::to_vec(&mark)?)?; // before it moves: cut short here, it can still be moved later
            moving::step();
            fs::rename(ma, mb)?;
            moving::step();
        }
        Ok(())
    }

    /// Copies the current version into `.orbis/history/<path>/` so an agent's
    /// change can be undone. No-op for a file that doesn't exist yet.
    pub fn snapshot(&self, rel: &str) -> Result<()> {
        let (rel, abs) = self.at(rel)?;
        if !abs.is_file() {
            return Ok(());
        }
        let dir = self.history_dir(&rel)?;
        let newest = self.history(&rel)?.into_iter().next().map(|id| dir.join(id));
        if newest.is_some_and(|p| same_content(&p, &abs).unwrap_or(false)) {
            return Ok(()); // already kept
        }
        fs::create_dir_all(&dir)?;
        // Always after the newest one, even when that came from a clock running ahead: "the
        // version just kept" is found by order.
        const ID: &str = "%Y%m%dT%H%M%S%6fZ";
        let now = Utc::now().naive_utc();
        let last = self.history(&rel)?.first().and_then(|id| chrono::NaiveDateTime::parse_from_str(id, ID).ok());
        let id = last.map_or(now, |l| now.max(l + chrono::Duration::microseconds(1))).format(ID).to_string();
        // Not fs::copy: on macOS that clones, which reports the original as changed.
        std::io::copy(&mut fs::File::open(&abs)?, &mut fs::File::create_new(self.own(dir.join(id))?)?)?;
        let all = self.history(&rel)?;
        let base = self.read_mark(&rel).ok().and_then(|c| c.base); // undo still needs this one
        for old in all.iter().skip(MAX_HISTORY).filter(|id| Some(*id) != base.as_ref()) {
            let _ = fs::remove_file(dir.join(old));
        }
        Ok(())
    }

    /// Ids of the saved versions of a file, newest first.
    pub fn history(&self, rel: &str) -> Result<Vec<String>> {
        let Ok(rd) = fs::read_dir(self.history_dir(&clean(rel)?)?) else { return Ok(vec![]) };
        let mut ids: Vec<String> = rd
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        Ok(ids)
    }

    /// Puts a saved version back; the version it replaces is kept in history too.
    pub fn restore(&self, rel: &str, id: &str) -> Result<()> {
        let data = self.version(rel, id)?;
        if !self.resolve(rel)?.exists() {
            return self.write_new(rel, &data);
        }
        let now = self.read_raw(rel)?;
        self.snapshot(rel)?;
        self.replace_raw(rel, &now, &data)
    }

    /// The text of a saved version.
    pub fn version(&self, rel: &str, id: &str) -> Result<Vec<u8>> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            bail!("invalid version {id:?}");
        }
        fs::read(self.own(self.history_dir(&clean(rel)?)?.join(id))?).with_context(|| format!("no version {id} of {rel}"))
    }

    /// Records that agent `by` just changed `rel` (after a snapshot, unless it's
    /// new). Several changes in a row keep the first one's starting point.
    pub fn mark_agent(&self, rel: &str, by: &str, created: bool) -> Result<()> {
        let rel = clean(rel)?;
        let mut base = None;
        if !created {
            base = self.history(&rel)?.into_iter().next();
            if let (Some(id), Ok(prev)) = (&base, self.read_mark(&rel))
                && revision_of(&self.version(&rel, id)?) == prev.revision
            {
                base = prev.base;
            }
        }
        let c = AgentChange { revision: self.revision(&rel)?, by: by.into(), at: Utc::now(), base, path: rel };
        write_atomic(&self.mark_path(&c.path)?, &serde_json::to_vec(&c)?)
    }

    /// The unaccepted agent change to `rel`, if its content is still what the agent left.
    pub fn agent_change(&self, rel: &str) -> Option<AgentChange> {
        let rel = clean(rel).ok()?;
        let c = self.read_mark(&rel).ok()?;
        (self.revision(&rel).ok()? == c.revision).then_some(AgentChange { path: rel, ..c })
    }

    /// All unaccepted agent changes, newest first.
    pub fn agent_changes(&self) -> Vec<AgentChange> {
        let dir = self.root.join(META_DIR).join("agent");
        let files = walkdir::WalkDir::new(&dir).into_iter().flatten().filter(|e| e.file_type().is_file());
        let mut out: Vec<_> = files
            .filter_map(|e| {
                let path = e.path().strip_prefix(&dir).ok()?.to_str()?.replace('\\', "/");
                let own = || Some(serde_json::from_slice::<AgentChange>(&fs::read(e.path()).ok()?).ok()?.path);
                self.agent_change(path.strip_suffix(".json")?).or_else(|| self.agent_change(&own().filter(|p| self.mark_path(p).is_ok_and(|m| m == e.path()))?))
            })
            .collect();
        out.sort_by_key(|c| std::cmp::Reverse(c.at));
        out
    }

    /// Accepts the agent's change.
    pub fn keep_change(&self, rel: &str) -> Result<()> {
        match fs::remove_file(self.mark_path(&clean(rel)?)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// Puts back what was there before the agent's change; a file the agent
    /// created goes to the recycle bin. Returns whether the file still exists.
    pub fn undo_change(&self, rel: &str) -> Result<bool> {
        let c = self.agent_change(rel).with_context(|| format!("{rel} was edited after the agent's change; use its versions instead"))?;
        match &c.base {
            Some(id) => self.restore(rel, id)?,
            None => self.trash(rel)?,
        }
        self.keep_change(rel)?;
        Ok(c.base.is_some())
    }

    fn mark_path(&self, rel: &str) -> Result<PathBuf> {
        self.kept("agent", rel, ".json")
    }

    fn read_mark(&self, rel: &str) -> Result<AgentChange> {
        Ok(serde_json::from_slice(&fs::read(self.mark_path(rel)?)?)?)
    }

    /// `rel`, or `rel` with -2, -3 … appended if that name is taken.
    pub fn free_path(&self, rel: &str) -> String {
        let (stem, ext) = split_ext(rel);
        let mut cand = rel.to_string();
        let mut i = 1;
        while self.resolve(&cand).is_ok_and(|p| p.exists()) {
            i += 1;
            cand = format!("{stem}-{i}{ext}");
        }
        cand // an invalid path surfaces as an error on write
    }

    fn history_dir(&self, rel: &str) -> Result<PathBuf> {
        // The suffix keeps "a" (a file) and "a/b" (inside a folder) apart.
        self.kept("history", rel, ".versions")
    }

    fn write_sidecar(&self, c: &Card) -> Result<()> {
        let mut v = serde_json::to_value(c)?;
        let m = v.as_object_mut().unwrap();
        for k in ["path", "type", "updated"] {
            m.remove(k);
        }
        write_atomic(&self.sidecar_path(&c.path)?, &serde_json::to_vec_pretty(&v)?)
    }
}

pub fn revision_of(raw: &[u8]) -> String {
    Sha256::digest(raw).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Validates and normalises a vault-relative path.
fn clean(rel: &str) -> Result<String> {
    // Backslash separates on every OS: a vault zipped on macOS must not carry
    // a "..\x" name that escapes when opened on Windows.
    let slash = rel.replace('\\', "/");
    let parts: Vec<&str> = slash.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    let bad = parts.is_empty()
        || slash.starts_with('/')
        || slash.contains('\0')
        // "C:" is a drive wherever the path came from; other colons only trouble Windows.
        || (parts[0].len() == 2 && parts[0].ends_with(':'))
        || (cfg!(windows) && slash.contains(':'))
        || parts.iter().any(|p| {
            // Hidden names cover ".." and ".orbis"; Windows also treats
            // "x." and "x " as "x", and may alias .orbis as ORBIS~1.
            p.starts_with('.') || p.ends_with(['.', ' ']) || p.to_ascii_lowercase().starts_with("orbis~")
        });
    if bad {
        bail!("invalid path {rel:?}");
    }
    Ok(parts.join("/"))
}

/// Node type from the top-level folder, or from the extension outside the standard ones.
pub fn type_of(rel: &str) -> &'static str {
    if ext_of(rel) == ".excalidraw" {
        return "drawing"; // wherever it lives, it opens on the canvas
    }
    let top = rel.split_once('/').map_or("", |(top, _)| top);
    TYPE_DIRS.iter().find(|(_, d)| *d == top).map_or_else(|| type_for_ext(split_ext(rel).1), |(t, _)| t)
}

pub fn dir_for(kind: &str) -> Option<&'static str> {
    TYPE_DIRS.iter().find(|(t, _)| *t == kind).map(|(_, d)| *d)
}

/// ("notes/a", ".md"); the extension keeps its dot, and is empty if there is none.
pub fn split_ext(rel: &str) -> (&str, &str) {
    let base = rel.rfind('/').map_or(0, |i| i + 1);
    match rel[base..].rfind('.') {
        Some(i) if i > 0 => rel.split_at(base + i),
        _ => (rel, ""),
    }
}

pub(crate) fn ext_of(rel: &str) -> String {
    split_ext(rel).1.to_ascii_lowercase()
}

/// Whether a file's body is indexable text.
pub fn is_text(rel: &str) -> bool {
    matches!(
        ext_of(rel).as_str(),
        ".md" | ".markdown" | ".txt" | ".html" | ".htm" | ".svg" | ".json" | ".csv" | ".tsv" | ".yaml" | ".yml"
            | ".xml" | ".js" | ".ts" | ".jsx" | ".tsx" | ".css" | ".py" | ".go" | ".rs" | ".toml" | ".sql" | ".log"
            | ".excalidraw" | ".mjs" | ".cjs" | ".mts" | ".cts" | ".vue" | ".svelte" | ".astro" | ".scss" | ".sass"
            | ".less" | ".jsonc" | ".json5" | ".java" | ".kt" | ".kts" | ".scala" | ".groovy" | ".gradle" | ".c" | ".h"
            | ".cpp" | ".hpp" | ".cc" | ".cxx" | ".cs" | ".fs" | ".vb" | ".swift" | ".m" | ".mm" | ".dart" | ".rb"
            | ".php" | ".pl" | ".lua" | ".r" | ".jl" | ".ex" | ".exs" | ".erl" | ".hs" | ".ml" | ".clj" | ".lisp"
            | ".zig" | ".nim" | ".sol" | ".asm" | ".s" | ".sh" | ".bash" | ".zsh" | ".fish" | ".ps1" | ".bat" | ".cmd"
            | ".ini" | ".cfg" | ".conf" | ".env" | ".properties" | ".proto" | ".graphql" | ".tf" | ".hcl" | ".nix"
            | ".cmake" | ".mk" | ".tex" | ".diff" | ".patch"
    ) || matches!(rel.rsplit('/').next(), Some("Dockerfile" | "Makefile" | "Jenkinsfile" | "Gemfile" | "Rakefile"))
}

/// Names Orbis never lists: hidden ones, and folders a package manager or interpreter fills.
pub fn is_hidden(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "node_modules" | "__pycache__")
}

/// The folder Rust builds a project into: thousands of files nobody reads.
pub fn is_build(p: &Path) -> bool {
    p.file_name().is_some_and(|n| n == "target") && p.with_file_name("Cargo.toml").is_file()
}

fn visible(e: &walkdir::DirEntry) -> bool {
    e.depth() == 0 || !(is_hidden(&e.file_name().to_string_lossy()) || is_build(e.path()))
}

/// PDFs, images (not SVG) and common binary formats.
pub fn is_binary_ext(ext: &str) -> bool {
    let ext = ext.to_ascii_lowercase();
    (ext != ".svg" && matches!(type_for_ext(&ext), "pdf" | "image"))
        || matches!(
            ext.as_str(),
            ".zip" | ".gz" | ".tar" | ".7z" | ".rar" | ".exe" | ".dll" | ".so" | ".dylib" | ".bin" | ".db" | ".sqlite"
                | ".doc" | ".docx" | ".xls" | ".xlsx" | ".ppt" | ".pptx" | ".odt" | ".ico" | ".tif" | ".tiff" | ".heic"
                | ".mp3" | ".mp4" | ".m4a" | ".wav" | ".ogg" | ".mov" | ".avi" | ".mkv" | ".webm" | ".woff" | ".woff2" | ".ttf"
        )
}

/// Whether these bytes are text a person can edit, whatever the extension.
pub fn is_textual(rel: &str, raw: &[u8]) -> bool {
    !is_binary_ext(split_ext(rel).1) && !raw.contains(&0) && std::str::from_utf8(raw).is_ok()
}

pub fn is_md(rel: &str) -> bool {
    matches!(ext_of(rel).as_str(), ".md" | ".markdown")
}

/// Folder type for a file extension (with its dot).
pub fn type_for_ext(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        ".md" | ".markdown" => "note",
        ".html" | ".htm" => "page",
        ".pdf" => "pdf",
        ".excalidraw" => "drawing",
        ".png" | ".jpg" | ".jpeg" | ".gif" | ".webp" | ".svg" | ".bmp" | ".avif" => "image",
        _ => "file",
    }
}

/// Extension used when a type is written without a path.
pub fn default_ext(kind: &str) -> &'static str {
    match kind {
        "note" => ".md",
        "page" | "artifact" => ".html",
        "drawing" => ".excalidraw",
        _ => ".txt",
    }
}

fn parse_front(fm: &str) -> Result<Mapping> {
    if fm.trim().is_empty() {
        return Ok(Mapping::new());
    }
    match serde_yaml_ng::from_str(fm)? {
        Value::Mapping(m) => Ok(m),
        Value::Null => Ok(Mapping::new()),
        _ => bail!("frontmatter is not a set of keys"),
    }
}

/// Reads known keys leniently: `tags: a, b` and `title: 2024` both appear in real notes.
fn apply_front(c: &mut Card, m: &Mapping) {
    fn one(v: &Value) -> String {
        match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => String::new(),
        }
    }
    let s = |k: &str| m.get(k).map(one).unwrap_or_default();
    let list = |k: &str| -> Vec<String> {
        match m.get(k) {
            Some(Value::Sequence(v)) => v.iter().map(one).filter(|s| !s.is_empty()).collect(),
            Some(v) => one(v).split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            None => vec![],
        }
    };
    c.title = s("title");
    c.summary = s("summary");
    c.tags = list("tags");
    c.aliases = list("aliases");
    dedupe(&mut c.tags);
    dedupe(&mut c.aliases);
    c.project = s("project");
    c.links = list("links");
    c.created_by = s("created_by");
    c.session = s("session");
}

/// `text` with the card in its frontmatter, plus any keys only `old_fm` has. Lines that
/// needn't change stay exactly as written: comments, `version: 1.10`, order, line ends.
fn with_card(text: &str, old_fm: &str, c: &Card) -> Result<Vec<u8>> {
    let fm = split_frontmatter(text).0;
    let mut want = parse_front(fm)?;
    let mut own = Card::default();
    apply_front(&mut own, &want);
    let list = |v: &[String]| Value::Sequence(v.iter().cloned().map(Value::String).collect());
    let one = |v: &str| Value::String(v.into());
    let changes: Vec<(&str, Option<Value>)> = [
        ("title", one(&c.title), c.title.is_empty(), own.title == c.title),
        ("summary", one(&c.summary), c.summary.is_empty(), own.summary == c.summary),
        ("tags", list(&c.tags), c.tags.is_empty(), own.tags == c.tags),
        ("project", one(&c.project), c.project.is_empty(), own.project == c.project),
        ("links", list(&c.links), c.links.is_empty(), own.links == c.links),
        ("created_by", one(&c.created_by), c.created_by.is_empty(), own.created_by == c.created_by),
        ("session", one(&c.session), c.session.is_empty(), own.session == c.session),
    ]
    .into_iter()
    .filter(|(.., same)| !same)
    .map(|(k, v, empty, _)| (k, (!empty).then_some(v)))
    .collect();
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let yaml = |k: &str, v: &Value| -> Result<String> { Ok(serde_yaml_ng::to_string(&Mapping::from_iter([(Value::from(k), v.clone())]))?.replace('\n', eol)) };
    let mut new = fm.to_string();
    for (k, v) in parse_front(old_fm)? {
        if let Some(name) = k.as_str().filter(|k| !CARD_KEYS.contains(k) && !want.contains_key(*k)) {
            // As it was written: 1.10 must not come back as 1.1.
            new += &match key_lines(old_fm, name) {
                Some(r) => old_fm[r].replace("\r\n", "\n").replace('\n', eol),
                None => yaml(name, &v)?,
            };
            want.insert(k, v);
        }
    }
    if changes.is_empty() && new == fm {
        return Ok(text.into());
    }
    set_keys(text, new, want, changes)
}

/// `text` with `changes` made to the frontmatter `new`, which should then read as `want`
/// with the changes; None removes a key. Every other line stays as written.
fn set_keys(text: &str, mut new: String, mut want: Mapping, changes: Vec<(&str, Option<Value>)>) -> Result<Vec<u8>> {
    let body = split_frontmatter(text).1;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let yaml = |k: &str, v: &Value| -> Result<String> { Ok(serde_yaml_ng::to_string(&Mapping::from_iter([(Value::from(k), v.clone())]))?.replace('\n', eol)) };
    for (k, v) in changes {
        let span = key_lines(&new, k);
        let line = v.as_ref().map(|v| yaml(k, v)).transpose()?.unwrap_or_default();
        new.replace_range(span.unwrap_or(new.len()..new.len()), &line);
        match v {
            Some(v) => drop(want.insert(k.into(), v)),
            None => drop(want.shift_remove(k)),
        }
    }
    // Unusual YAML (`{title: x}`, anchors) may not survive line edits, and rewriting
    // it all would lose comments and change values.
    if parse_front(&new).ok().as_ref() != Some(&want) {
        bail!("the properties at the top of this note are written in a way Orbis can't change safely; edit them in the note itself");
    }
    let bom = if text.starts_with('\u{FEFF}') { "\u{FEFF}" } else { "" };
    let gap = if body.starts_with(['\r', '\n']) || body.is_empty() { "" } else { eol };
    Ok(format!("{bom}---{eol}{new}---{eol}{gap}{body}").into_bytes())
}

/// The keys of a note that aren't part of its card.
fn properties(m: &Mapping) -> Properties {
    m.iter()
        .filter_map(|(k, v)| Some((k.as_str().filter(|k| !CARD_KEYS.contains(k))?.to_string(), serde_json::to_value(v).ok()?)))
        .collect()
}

/// Where a top-level key and its value sit in frontmatter.
fn key_lines(fm: &str, key: &str) -> Option<std::ops::Range<usize>> {
    let (mut at, mut found) = (0, None);
    let is_key = |line: &str| {
        let name = line.split_once(':').map_or("", |(k, _)| k.trim_end());
        name == key || [format!("\"{key}\""), format!("'{key}'")].iter().any(|q| q == name)
    };
    for line in fm.split_inclusive('\n') {
        let next = at + line.len();
        let note = line.trim().is_empty() || line.trim_start().starts_with('#');
        match &mut found {
            None if is_key(line) => found = Some(at..next),
            _ if note => {} // stays, unless more of the value follows
            Some(r) if line.starts_with([' ', '\t', '-']) => r.end = next,
            Some(_) => break,
            _ => {}
        }
        at = next;
    }
    found
}

/// Puts back what is stored for every field the caller left as `shown`.
fn unchanged(c: &mut Card, shown: &Card, own: Card) {
    for (a, b, o) in [
        (&mut c.title, &shown.title, own.title),
        (&mut c.summary, &shown.summary, own.summary),
        (&mut c.project, &shown.project, own.project),
        (&mut c.created_by, &shown.created_by, own.created_by),
        (&mut c.session, &shown.session, own.session),
    ] {
        if a == b {
            *a = o;
        }
    }
    if c.tags == shown.tags {
        c.tags = own.tags;
    }
    if c.links == shown.links {
        c.links = own.links;
    }
}

fn same_content(a: &Path, b: &Path) -> Result<bool> {
    // ponytail: reads both whole; compare in chunks if big binaries ever get versions
    Ok(fs::metadata(a)?.len() == fs::metadata(b)?.len() && fs::read(a)? == fs::read(b)?)
}

/// Fills the card's empty fields from `from`.
fn fill(c: &mut Card, from: Card) {
    for (a, b) in [
        (&mut c.title, from.title),
        (&mut c.summary, from.summary),
        (&mut c.project, from.project),
        (&mut c.created_by, from.created_by),
        (&mut c.session, from.session),
    ] {
        if a.is_empty() {
            *a = b;
        }
    }
    if c.tags.is_empty() {
        c.tags = from.tags;
    }
    if c.links.is_empty() {
        c.links = from.links;
    }
}

/// `read` merges links found in the body into the card; don't store those twice.
/// Those the file's own list (`stored`) already has stay in it.
fn strip_body_links(c: &mut Card, body: &str, stored: &[String]) {
    let found = extract_links(&c.path, body);
    c.links.retain(|l| stored.contains(l) || !found.contains(l));
}

fn dedupe(v: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    v.retain(|s| !s.is_empty() && seen.insert(s.clone()));
}

/// The file a link leads to, so a save changes that and not the link.
fn through(abs: &Path) -> PathBuf {
    fs::canonicalize(abs).unwrap_or_else(|_| abs.to_path_buf())
}

/// Temp file + rename, so a crash never leaves half a file.
fn write_atomic(abs: &Path, data: &[u8]) -> Result<()> {
    write_over(abs, None, data, false)
}

/// `write_atomic`; with `old`, only over a file that still holds exactly that; with `new`, only where there is none.
fn write_over(abs: &Path, old: Option<&[u8]>, data: &[u8], new: bool) -> Result<()> {
    let dir = abs.parent().context("no parent folder")?;
    let file = abs.file_name().context("no file name")?;
    fs::create_dir_all(dir)?;
    let name = file.to_string_lossy().into_owned();
    // Windows takes long paths in this form only.
    let abs = &fs::canonicalize(dir).map_or_else(|_| abs.to_path_buf(), |d| d.join(file));
    let dir = abs.parent().context("no parent folder")?;
    // Replacing a file by renaming over it would ignore this on macOS and Linux.
    if fs::metadata(abs).is_ok_and(|m| m.permissions().readonly()) {
        bail!("Can't save {name}: it is read-only");
    }
    let mut b = tempfile::Builder::new();
    b.prefix(TEMP);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(abs).map_or(0o644, |m| m.permissions().mode());
        b.permissions(fs::Permissions::from_mode(mode));
    }
    let mut tmp = b.tempfile_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    let mut tmp = tempfile::TempPath::try_from_path(tmp.keep().map_err(|e| e.error)?.1)?; // an ordinary file from here on
    // Windows refuses to replace a file while another program (an agent, a virus
    // scanner, OneDrive) has it open, usually for milliseconds: try again for a second.
    for left in (0..20).rev() {
        // Looked at each time: what keeps it busy may be writing to it.
        let error = if new {
            match tmp.persist_noclobber(abs) {
                Ok(()) => return Ok(()),
                Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => bail!("CONFLICT: {name} was made by another program just now"),
                // Some disks (exFAT, network folders) can only replace.
                Err(e) if cfg!(not(windows)) && !abs.exists() => return fs::rename(&e.path, abs).with_context(|| format!("Can't save {name}")),
                Err(e) => {
                    tmp = e.path;
                    e.error
                }
            }
        } else {
            match swap::swap(&mut tmp, abs, old, data, left == 0) {
                Ok(None) => return Ok(()),
                Ok(Some(more)) => bail!("CONFLICT: {name} was changed by another program just now{more}"),
                Err(e) if old.is_some() && e.kind() == std::io::ErrorKind::NotFound => bail!("CONFLICT: {name} was moved or deleted just now"),
                Err(e) => e,
            }
        };
        let busy = cfg!(windows) && (error.kind() == std::io::ErrorKind::PermissionDenied || matches!(error.raw_os_error(), Some(32 | 33)));
        if !busy || left == 0 {
            let why = if busy { ": another program is using it, or you don't have permission" } else { "" };
            return Err(error).context(format!("Can't save {name}{why}"));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    unreachable!("the last try returns")
}

/// The file, open, if it holds `old`. `share` is what others may do with it meanwhile (Windows only).
fn look(abs: &Path, old: Option<&[u8]>, share: u32) -> std::io::Result<Option<fs::File>> {
    let mut how = fs::File::options();
    how.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut how, share);
    #[cfg(not(windows))]
    let _ = share;
    let mut file = how.open(abs)?;
    if let Some(old) = old {
        let mut now = vec![];
        file.read_to_end(&mut now)?;
        if now != old {
            return Ok(None);
        }
    }
    Ok(Some(file))
}

#[cfg(test)]
mod tests;
