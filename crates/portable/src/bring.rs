//! Brings notes from elsewhere into a new folder of the vault: a Notion export zip
//! (Markdown & CSV, or HTML) or a folder of Markdown. Nothing existing is touched: all of
//! it is written to a hidden folder that is renamed into place at the end.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use orbis_vault::{Vault, is_md, split_ext};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use zip::ZipArchive;

const MAX_BYTES: u64 = 4 << 30;
const MAX_ENTRIES: usize = 100_000;
/// Longest a name from Notion may be (they are whole page titles), any other name, and the
/// longest path inside the new folder.
const MAX_TITLE: usize = 60;
const MAX_NAME: usize = 200;
const MAX_PATH: usize = 220;
/// Larger pages are copied as they are, without link or property work.
const MAX_PAGE: u64 = 16 << 20;

pub enum Source {
    Notion(PathBuf),
    Folder(PathBuf),
}

/// What an import will do, or did.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Brought {
    /// The new folder in the vault.
    pub folder: String,
    pub pages: usize,
    pub databases: usize,
    /// Attachments and other files.
    pub files: usize,
    pub skipped: Vec<Skipped>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Skipped {
    pub name: String,
    pub reason: String,
}

#[derive(Clone)]
enum Loc {
    Zip(usize, usize),
    Disk(PathBuf),
}

struct Entry {
    parts: Vec<String>,
    size: u64,
    loc: Loc,
}

type Archive = ZipArchive<BufReader<File>>;

#[derive(Default)]
struct Found {
    entries: Vec<Entry>,
    zips: Vec<Archive>,
    /// Unpacked parts of a wrapped export; removed on drop.
    parts: Vec<NamedTempFile>,
    skipped: Vec<Skipped>,
    bytes: u64,
}

impl Found {
    fn skip(&mut self, name: &str, reason: &str) {
        self.skipped.push(Skipped { name: name.into(), reason: reason.into() });
    }

    fn add(&mut self, parts: Vec<String>, size: u64, loc: Loc) -> Result<()> {
        self.bytes = self.bytes.saturating_add(size);
        if self.bytes > MAX_BYTES || self.entries.len() >= MAX_ENTRIES {
            bail!("too large to import: the limit is {} GiB and {MAX_ENTRIES} files", MAX_BYTES >> 30);
        }
        self.entries.push(Entry { parts, size, loc });
        Ok(())
    }
}

fn open_zip(path: &Path) -> Result<Archive> {
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    ZipArchive::new(BufReader::new(file)).context("not a readable zip file")
}

/// (index, name, uncompressed size) of every file in the zip.
fn listing(zip: &mut Archive) -> Result<Vec<(usize, String, u64)>> {
    if zip.len() > MAX_ENTRIES {
        bail!("too many files in the zip (the limit is {MAX_ENTRIES})");
    }
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let e = zip.by_index_raw(i)?;
        if !e.is_dir() {
            out.push((i, e.name()?.into_owned(), e.size()));
        }
    }
    Ok(out)
}

fn junk(name: &str) -> bool {
    name.starts_with("__MACOSX/") || name.ends_with(".DS_Store") || name.ends_with("Thumbs.db")
}

/// The path's segments, or why it can't be used.
fn segments(name: &str) -> std::result::Result<Vec<String>, &'static str> {
    let parts: Vec<&str> = name.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    if name.starts_with('/') || name.contains(['\\', '\0']) || parts.contains(&"..") || parts.first().is_none_or(|p| p.ends_with(':')) {
        return Err("points outside the folder");
    }
    if parts.iter().any(|p| p.starts_with('.')) {
        return Err("hidden file");
    }
    Ok(parts.into_iter().map(String::from).collect())
}

fn read_zip(src: &Path) -> Result<Found> {
    let mut found = Found::default();
    let mut top = open_zip(src)?;
    let list: Vec<_> = listing(&mut top)?.into_iter().filter(|(_, n, _)| !junk(n)).collect();
    // Notion wraps a large export: a zip holding only the zips of its parts.
    let wrapped = !list.is_empty() && list.iter().all(|(_, n, _)| n.to_ascii_lowercase().ends_with(".zip"));
    let mut inner = Vec::new();
    if wrapped {
        let mut left = MAX_BYTES;
        for (i, name, _) in &list {
            let mut tmp = NamedTempFile::new()?;
            let n = io::copy(&mut top.by_index(*i)?.take(left + 1), tmp.as_file_mut()).with_context(|| format!("unpack {name}"))?;
            left = left.checked_sub(n).context("the export is too large to import")?;
            let mut zip = open_zip(tmp.path())?;
            let list = listing(&mut zip)?;
            inner.push((zip, list));
            found.parts.push(tmp);
        }
    } else {
        inner.push((top, list));
    }
    for (z, (zip, list)) in inner.into_iter().enumerate() {
        found.zips.push(zip);
        for (i, name, size) in list {
            if junk(&name) {
                continue;
            }
            match segments(&name) {
                Ok(parts) => found.add(parts, size, Loc::Zip(z, i))?,
                Err(why) => found.skip(&name, why),
            }
        }
    }
    Ok(found)
}

fn read_folder(v: &Vault, src: &Path) -> Result<Found> {
    let (real, root) = (fs::canonicalize(src)?, fs::canonicalize(&v.root)?);
    if real.starts_with(&root) || root.starts_with(&real) {
        bail!("that folder is already part of this one; pick a folder outside it");
    }
    let mut found = Found::default();
    walk(src, &mut Vec::new(), &mut found)?;
    Ok(found)
}

fn walk(dir: &Path, at: &mut Vec<String>, found: &mut Found) -> Result<()> {
    if at.len() > 32 {
        found.skip(&at.join("/"), "folders nested too deeply");
        return Ok(());
    }
    for e in fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))? {
        let e = e?;
        let Ok(name) = e.file_name().into_string() else {
            found.skip(&e.file_name().to_string_lossy(), "the name isn't readable text");
            continue;
        };
        // .obsidian, .git and the like are settings, not notes.
        if name.starts_with('.') || junk(&name) {
            continue;
        }
        let kind = e.file_type()?;
        at.push(name);
        if kind.is_dir() {
            walk(&e.path(), at, found)?;
        } else if kind.is_file() {
            found.add(at.clone(), e.metadata()?.len(), Loc::Disk(e.path()))?;
        } else {
            found.skip(&at.join("/"), "a link, not a file");
        }
        at.pop();
    }
    Ok(())
}

fn is_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// "Plan 0123…ef_all" → ("Plan", true, "_all"). Notion adds the page id to every name.
fn strip_id(stem: &str) -> (&str, bool, &str) {
    let (base, all) = match stem.strip_suffix("_all") {
        Some(b) => (b, "_all"),
        None => (stem, ""),
    };
    match base.rsplit_once(' ') {
        Some((name, id)) if is_id(id) => (name, true, all),
        _ => (stem, false, ""),
    }
}

/// A name every computer can store.
fn safe(name: &str, max: usize) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let s: String = s.trim().trim_start_matches('.').chars().take(max).collect();
    let s = s.trim_end_matches(['.', ' ']).trim_start();
    let first = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let device = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT")) && first.ends_with(|c: char| c.is_ascii_digit()));
    if s.is_empty() {
        "Untitled".into()
    } else if device || s.to_ascii_lowercase().starts_with("orbis~") {
        format!("_{s}")
    } else {
        s.into()
    }
}

/// `want`, or `want 2`, `want 3` … so that no two land on the same file on any OS.
fn unique(used: &mut HashSet<String>, parent: &str, want: &str, ext: &str) -> String {
    let mut name = format!("{want}{ext}");
    let mut n = 1;
    while !used.insert(format!("{parent}/{name}").to_lowercase()) {
        n += 1;
        name = format!("{want} {n}{ext}");
    }
    name
}

fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.into() } else { format!("{parent}/{name}") }
}

struct Plan {
    /// Index into the entries, and the path inside the new folder.
    files: Vec<(usize, String)>,
    /// Original path (file or folder) → new path.
    moved: HashMap<String, String>,
}

/// Decides every new name. A page "X <id>.md", its sub-page folder "X <id>/" and, in some
/// exports, "X/" must all end up with the same one.
fn plan(found: &mut Found, notion: bool) -> Plan {
    let mut order: Vec<usize> = (0..found.entries.len()).collect();
    order.sort_by(|a, b| found.entries[*a].parts.cmp(&found.entries[*b].parts));

    // (parent, plain name) → the id-bearing original that owns it.
    let mut owners: HashMap<(String, String), String> = HashMap::new();
    if notion {
        for &i in &order {
            let parts = &found.entries[i].parts;
            for (d, seg) in parts.iter().enumerate() {
                let stem = if d + 1 == parts.len() { split_ext(seg).0 } else { seg };
                let (name, had, all) = strip_id(stem);
                if had {
                    let base = stem.strip_suffix(all).unwrap_or(stem);
                    owners.entry((parts[..d].join("/"), name.into())).or_insert_with(|| base.into());
                }
            }
        }
    }

    // A folder of Markdown keeps its names, so that links written by name still work.
    let max = if notion { MAX_TITLE } else { MAX_NAME };
    let mut entities: HashMap<(String, String), String> = HashMap::new();
    let (mut taken, mut files_taken) = (HashSet::new(), HashSet::new());
    let mut out = Plan { files: Vec::new(), moved: HashMap::new() };
    for &i in &order {
        let parts = found.entries[i].parts.clone();
        let (mut orig, mut new) = (String::new(), String::new());
        for (d, seg) in parts.iter().enumerate() {
            let last = d + 1 == parts.len();
            let (stem, ext) = if last { split_ext(seg) } else { (seg.as_str(), "") };
            let (name, had, all) = if notion { strip_id(stem) } else { (stem, false, "") };
            let mut entity = |key: &str, plain: &str| {
                entities.entry((orig.clone(), key.into())).or_insert_with(|| unique(&mut taken, &new, &safe(plain, max), "")).clone()
            };
            let ext: String = safe(&format!("x{ext}"), max).chars().skip(1).collect();
            let next = if !last {
                let key = match owners.get(&(orig.clone(), seg.clone())) {
                    Some(o) if !had => o.clone(),
                    _ => seg.clone(),
                };
                let new_seg = entity(&key, name);
                out.moved.insert(join(&orig, seg), join(&new, &new_seg));
                new_seg
            } else {
                let want = if had { entity(stem.strip_suffix(all).unwrap_or(stem), name) + all } else { safe(stem, max) };
                unique(&mut files_taken, &new, &want, &ext)
            };
            orig = join(&orig, seg);
            new = join(&new, &next);
        }
        if new.chars().count() > MAX_PATH {
            found.skip(&orig, "the folder path is too long");
            continue;
        }
        out.moved.insert(orig, new.clone());
        out.files.push((i, new));
    }
    out
}

fn ext_of(path: &str) -> String {
    split_ext(path).1.to_ascii_lowercase()
}

fn is_page(path: &str) -> bool {
    matches!(ext_of(path).as_str(), ".md" | ".markdown" | ".html" | ".htm")
}

fn report(found: Found, plan: &Plan, folder: String) -> Brought {
    let mut r = Brought { folder, skipped: found.skipped, ..Default::default() };
    let mut databases = HashSet::new();
    for (_, new) in &plan.files {
        if is_page(new) {
            r.pages += 1;
        } else if ext_of(new) == ".csv" {
            // "X.csv" and "X_all.csv" are one database.
            databases.insert(split_ext(new).0.trim_end_matches("_all").to_string());
        } else {
            r.files += 1;
        }
    }
    r.databases = databases.len();
    r
}

/// The first of "Name", "Name 2" … that nothing uses.
fn free_folder(v: &Vault, name: &str) -> String {
    let mut out = name.to_string();
    let mut n = 1;
    while fs::symlink_metadata(v.root.join(&out)).is_ok() {
        n += 1;
        out = format!("{name} {n}");
    }
    out
}

fn gather(v: &Vault, src: &Source) -> Result<(Found, bool, String)> {
    Ok(match src {
        Source::Notion(zip) => (read_zip(zip)?, true, "Notion".into()),
        Source::Folder(dir) => {
            let name = dir.file_name().map_or_else(|| "Imported".into(), |n| safe(&n.to_string_lossy(), MAX_TITLE));
            (read_folder(v, dir)?, false, name)
        }
    })
}

/// What `bring` would do; writes nothing into the vault.
pub fn preview(v: &Vault, src: &Source) -> Result<Brought> {
    let (mut found, notion, name) = gather(v, src)?;
    let plan = plan(&mut found, notion);
    Ok(report(found, &plan, free_folder(v, &name)))
}

/// Copies everything into a new folder. Run `Index::sync` afterwards.
pub fn bring(v: &Vault, src: &Source) -> Result<Brought> {
    let (mut found, notion, name) = gather(v, src)?;
    let plan = plan(&mut found, notion);
    if plan.files.is_empty() {
        bail!("there is nothing to import there");
    }
    let tmp = tempfile::Builder::new().prefix(orbis_vault::TEMP).tempdir_in(&v.root)?;
    let columns = if notion { columns(&mut found, &plan) } else { HashMap::new() };

    let mut left = MAX_BYTES;
    let mut written = Vec::new();
    for (i, new) in &plan.files {
        let e = &found.entries[*i];
        let dest = tmp.path().join(new);
        let orig = e.parts.join("/");
        let saved = (|| -> Result<u64> {
            fs::create_dir_all(dest.parent().context("no parent folder")?)?;
            let mut out = File::create_new(&dest)?;
            let dir = e.parts[..e.parts.len() - 1].join("/");
            let (mut reader, time): (Box<dyn Read + '_>, _) = match &e.loc {
                Loc::Zip(z, at) => {
                    let f = found.zips[*z].by_index(*at)?;
                    let time = super::modified(&f);
                    (Box::new(f), time)
                }
                Loc::Disk(p) => (Box::new(File::open(p)?), fs::metadata(p)?.modified().ok()),
            };
            // One byte past the budget shows it was exceeded, whatever the headers claim.
            let n = if notion && is_page(new) && e.size <= MAX_PAGE {
                let mut raw = Vec::new();
                reader.by_ref().take(MAX_PAGE.min(left) + 1).read_to_end(&mut raw)?;
                if raw.len() as u64 > MAX_PAGE {
                    bail!("larger than it claims to be");
                }
                let n = raw.len() as u64;
                match String::from_utf8(raw) {
                    Ok(text) => {
                        let text = rewrite(&text, is_md(new), &dir, new, &plan.moved);
                        let text = match columns.get(&dir) {
                            Some(c) if is_md(new) => front(&text, c).unwrap_or(text),
                            _ => text,
                        };
                        io::Write::write_all(&mut out, text.as_bytes())?;
                    }
                    Err(e) => io::Write::write_all(&mut out, e.as_bytes())?,
                }
                n
            } else {
                io::copy(&mut reader.take(left + 1), &mut out)?
            };
            if let Some(t) = time {
                out.set_modified(t)?;
            }
            Ok(n)
        })();
        match saved {
            Ok(n) => {
                left = left.checked_sub(n).context("the export expands to too much data; nothing was imported")?;
                written.push((*i, new.clone()));
            }
            Err(e) => {
                let _ = fs::remove_file(&dest);
                found.skipped.push(Skipped { name: orig, reason: format!("{e:#}") });
            }
        }
    }

    // A database opens as a table: a view of the folder its pages are in.
    for dir in columns.keys().filter_map(|d| plan.moved.get(d)) {
        let dir = tmp.path().join(dir);
        if dir.is_dir()
            && let Ok(mut f) = File::create_new(dir.join("Table.view.json"))
        {
            io::Write::write_all(&mut f, b"{\"view\": \"table\"}\n")?;
        }
    }

    let folder = free_folder(v, &name);
    fs::rename(tmp.path(), v.root.join(&folder)).with_context(|| format!("save {folder}"))?;
    let plan = Plan { files: written, moved: HashMap::new() };
    Ok(report(found, &plan, folder))
}

/// True for a zip that Notion made: page ids in the names, or only wrapped parts.
pub fn is_notion(path: &Path) -> Result<bool> {
    let list = listing(&mut open_zip(path)?)?;
    let names: Vec<_> = list.iter().map(|e| e.1.as_str()).filter(|n| !junk(n)).collect();
    if names.iter().any(|n| n.starts_with(".orbis/")) {
        return Ok(false);
    }
    let wrapped = !names.is_empty() && names.iter().all(|n| n.to_ascii_lowercase().ends_with(".zip"));
    let has_id = |n: &&str| {
        let file = n.rsplit('/').next().unwrap_or(n);
        matches!(ext_of(file).as_str(), ".md" | ".html" | ".csv") && strip_id(split_ext(file).0).1
    };
    Ok(wrapped || names.iter().any(has_id))
}

/// The header row of each database, keyed by the original folder its pages are in.
fn columns(found: &mut Found, plan: &Plan) -> HashMap<String, HashSet<String>> {
    let csvs: Vec<usize> = plan.files.iter().filter(|(_, n)| ext_of(n) == ".csv").map(|f| f.0).collect();
    let folders: Vec<(&String, &String)> = plan.moved.iter().collect();
    let mut out: HashMap<String, HashSet<String>> = HashMap::new();
    for i in csvs {
        let e = &found.entries[i];
        let Loc::Zip(z, at) = e.loc else { continue };
        let orig = e.parts.join("/");
        let Some(new) = plan.moved.get(&orig) else { continue };
        let own = split_ext(new).0.trim_end_matches("_all");
        let mut head = Vec::new();
        let read = found.zips[z].by_index(at).map(|f| f.take(64 << 10).read_to_end(&mut head));
        if !matches!(read, Ok(Ok(_))) {
            continue;
        }
        let names = header(&String::from_utf8_lossy(&head));
        for (dir, _) in folders.iter().filter(|(_, n)| n.as_str() == own) {
            out.entry((*dir).clone()).or_default().extend(names.iter().cloned());
        }
    }
    out
}

/// The fields of a CSV file's first record.
fn header(csv: &str) -> Vec<String> {
    let (mut out, mut field, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = csv.trim_start_matches('\u{FEFF}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => field.extend(chars.next()),
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut field)),
            '\r' | '\n' if !quoted => break,
            c => field.push(c),
        }
    }
    out.push(field);
    out
}

/// Moves the "Column: value" lines Notion writes under a database page's title into
/// frontmatter. Only when every line names a column; otherwise it is the person's text.
fn front(text: &str, columns: &HashSet<String>) -> Option<String> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    if text.starts_with("---") {
        return None;
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let blank = |i: usize| lines.get(i).is_none_or(|l| l.trim().is_empty());
    if !lines.first()?.starts_with("# ") || !blank(1) {
        return None;
    }
    let (mut at, mut yaml, mut seen) = (2, String::new(), HashSet::new());
    while !blank(at) {
        let (key, value) = lines[at].trim_end().split_once(": ")?;
        if !columns.contains(key) {
            return None;
        }
        let quote = |s: &str| serde_json::to_string(s).unwrap_or_default();
        let key = match key {
            "Tags" | "tags" => "tags".to_string(),
            // Keys Orbis reads as its own card keep a column's text from posing as them.
            "title" | "summary" | "links" | "project" | "created_by" | "session" | "aliases" => format!("{key} (Notion)"),
            k => k.replace(':', " "),
        };
        if !seen.insert(key.clone()) {
            return None;
        }
        let plain = key.chars().next().is_some_and(char::is_alphabetic) && key.chars().all(|c| c.is_alphanumeric() || " _-".contains(c));
        let value = if key == "tags" {
            format!("[{}]", value.split(',').map(|t| quote(t.trim())).collect::<Vec<_>>().join(", "))
        } else {
            quote(value)
        };
        yaml += &format!("{}: {value}\n", if plain { key } else { quote(&key) });
        at += 1;
    }
    if yaml.is_empty() {
        return None;
    }
    let rest: String = lines.get(at + 1..).unwrap_or_default().concat();
    let title = lines[0].trim_end();
    Some(format!("---\n{yaml}---\n{title}\n\n{rest}"))
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn encode(path: &str) -> String {
    let mut out = String::new();
    for c in path.chars() {
        if c.is_control() || " %()<>#?[]\"'&".contains(c) {
            out += &format!("%{:02X}", c as u32);
        } else {
            out.push(c);
        }
    }
    out
}

/// The new form of one link target found in the file now at `new` (originally in `dir`).
fn retarget(target: &str, dir: &str, new: &str, moved: &HashMap<String, String>) -> Option<String> {
    let scheme = target.split_once(':').is_some_and(|(s, _)| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)));
    if target.is_empty() || scheme || target.starts_with(['#', '/']) {
        return None;
    }
    let (path, hash) = target.split_at(target.find('#').unwrap_or(target.len()));
    let path = decode(&path.replace("&amp;", "&"));
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    let mut inside = true;
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => inside &= parts.pop().is_some(),
            s => parts.push(s),
        }
    }
    if let Some(to) = moved.get(&parts.join("/")).filter(|_| inside) {
        let mut from: Vec<&str> = new.split('/').collect();
        from.pop();
        let to: Vec<&str> = to.split('/').collect();
        let same = from.iter().zip(&to[..to.len() - 1]).take_while(|(a, b)| a == b).count();
        let up = std::iter::repeat_n("..", from.len() - same);
        let rel: Vec<&str> = up.chain(to[same..].iter().copied()).collect();
        return Some(encode(&rel.join("/")) + hash);
    }
    // Not part of this export: at least lose the ids, so the name can still be found.
    let mut stripped = false;
    let plain: Vec<String> = path
        .split('/')
        .map(|seg| {
            let (stem, ext) = split_ext(seg);
            let (name, had, all) = strip_id(stem);
            stripped |= had;
            if had { format!("{name}{all}{ext}") } else { seg.to_string() }
        })
        .collect();
    stripped.then(|| encode(&plain.join("/")) + hash)
}

/// Rewrites Markdown `](target)` outside code fences, and HTML `href="…"` / `src="…"`.
fn rewrite(text: &str, md: bool, dir: &str, new: &str, moved: &HashMap<String, String>) -> String {
    let marks: &[(&str, char)] = if md { &[("](", ')')] } else { &[("href=\"", '"'), ("src=\"", '"'), ("href='", '\''), ("src='", '\'')] };
    let mut out = String::with_capacity(text.len());
    let mut fenced = false;
    for line in text.split_inclusive('\n') {
        if md && (line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~")) {
            fenced = !fenced;
        }
        if fenced {
            out += line;
            continue;
        }
        let mut rest = line;
        while let Some((at, mark, close)) =
            marks.iter().filter_map(|(m, c)| rest.find(m).map(|at| (at, *m, *c))).min_by_key(|x| x.0)
        {
            let start = at + mark.len();
            out += &rest[..start];
            rest = &rest[start..];
            // Notion leaves "(1)" and the like unescaped, so brackets have to be counted.
            let mut depth = 0;
            let end = rest.char_indices().find(|&(_, c)| {
                if close == ')' && c == '(' {
                    depth += 1;
                } else if c == close {
                    if depth == 0 {
                        return true;
                    }
                    depth -= 1;
                }
                false
            });
            let Some((end, _)) = end else { break };
            match retarget(&rest[..end], dir, new, moved) {
                Some(t) => out += &t,
                None => out += &rest[..end],
            }
            rest = &rest[end..];
        }
        out += rest;
    }
    out
}

#[cfg(test)]
mod tests;
