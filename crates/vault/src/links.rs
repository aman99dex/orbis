//! Links between files: finding them with their positions, keeping them working across a
//! rename (editing only the link's own text), and the lines that refer to a note.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use anyhow::{Context as _, Result, bail};
use regex::Regex;
use serde::Serialize;

use crate::text::{join, percent_decode, split_frontmatter};
use crate::{AgentChange, Vault, is_md, key_lines, moving::step, parse_front, revision_of, split_ext, write_atomic};

/// `[[name]]`, `](<path>)`, `](path)`, `[id]: path`, `href="path"`, `src='path'`
static LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"\[\[(?P<wiki>[^\[\]\n|#\\]+)(?:\\?[|#][^\[\]\n]*)?\]\]",
        r"|\]\([ \t]*<(?P<angle>[^<>\n]+)>",
        r"|\]\([ \t]*(?P<md>(?:[^()\s<]|\([^()\s]*\))+)",
        r"|(?m:^ {0,3}\[[^\]\n]+\]:[ \t]+<?(?P<def>[^\s<>]+))",
        r#"|(?i:\b(?:href|src)[ \t]*=[ \t]*)(?:"(?P<dq>[^"\n]+)"|'(?P<sq>[^'\n]+)')"#,
    ))
    .unwrap()
});

struct Found {
    start: usize,
    end: usize,
    wiki: bool,
    angle: bool,
}

#[derive(Debug, Default)]
pub struct Renamed {
    pub path: String,
    /// Other files (and the moved one) whose links were rewritten.
    pub updated: Vec<String>,
    /// Files that hold such a link but couldn't be written.
    pub failed: Vec<String>,
    /// Moved files whose card, versions or agent mark are still kept under the old name.
    pub left: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Reference {
    pub path: String,
    pub line: String,
}

/// Marks every byte that is inside code, where nothing is a link.
pub(crate) fn code_mask(text: &str) -> Vec<bool> {
    let mut mask = vec![false; text.len()];
    let body = text.len() - split_frontmatter(text).1.len();
    let (mut at, mut fence, mut blank, mut indented, mut list) = (body, None::<(char, usize)>, true, false, false);
    for line in text[body..].split_inclusive('\n') {
        let next = at + line.len();
        // Quoted blocks can hold fences too.
        let bare = line.trim_start_matches([' ', '\t', '>']);
        let deep = line.starts_with("    ") || line.starts_with('\t');
        let ticks = bare.chars().next().filter(|c| matches!(c, '`' | '~')).map(|c| (c, bare.chars().take_while(|x| *x == c).count()));
        if let Some((c, n)) = fence {
            mask[at..next].fill(true);
            if ticks.is_some_and(|(x, m)| x == c && m >= n && bare[m..].trim().is_empty()) {
                fence = None;
            }
        } else if let Some(open) = ticks.filter(|(c, n)| *n >= 3 && !(*c == '`' && bare[*n..].contains('`'))) {
            mask[at..next].fill(true);
            fence = Some(open);
        } else if deep && !list && (blank || indented) && !line.trim().is_empty() {
            mask[at..next].fill(true);
            indented = true;
        } else if !line.trim().is_empty() {
            indented = false;
            let item = bare.starts_with(['-', '*', '+']) || bare.split_once(['.', ')']).is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
            list = item || (list && line.starts_with([' ', '\t']));
        }
        blank = line.trim().is_empty();
        at = next;
    }
    // Inline code: a run of backticks up to the next run of the same length in the paragraph.
    let b = text.as_bytes();
    let run = |i: usize| b[i..].iter().take_while(|c| **c == b'`').count();
    let mut i = body;
    while i < b.len() {
        if mask[i] || b[i] != b'`' {
            i += if b[i] == b'\\' { 2 } else { 1 };
            continue;
        }
        let n = run(i);
        let mut j = i + n;
        let mut end = None;
        while j < b.len() && !mask[j] {
            if b[j] == b'`' {
                let m = run(j);
                if m == n {
                    end = Some(j + m);
                    break;
                }
                j += m;
            } else if b[j] == b'\n' && text[j + 1..].split('\n').next().is_some_and(|l| l.trim().is_empty()) {
                break;
            } else {
                j += 1;
            }
        }
        match end {
            Some(end) => {
                mask[i..end].fill(true);
                i = end;
            }
            None => i += n,
        }
    }
    mask
}

/// Where links sit, so a `#` inside one isn't taken for a tag.
pub(crate) fn link_spans(text: &str) -> Vec<std::ops::Range<usize>> {
    LINK.find_iter(text).map(|m| m.range()).collect()
}

/// Every link outside code, in order. The range is the name or path alone.
fn find_links(text: &str) -> Vec<Found> {
    let mask = code_mask(text);
    let mut out = Vec::new();
    for c in LINK.captures_iter(text) {
        if mask[c.get(0).unwrap().start()] {
            continue;
        }
        let Some((kind, m)) = ["wiki", "angle", "md", "def", "dq", "sq"].iter().find_map(|k| c.name(k).map(|m| (*k, m))) else { continue };
        let wiki = kind == "wiki";
        let mut raw = m.as_str();
        if !wiki {
            raw = &raw[..raw.find(['#', '?']).unwrap_or(raw.len())];
            // A colon means a scheme: http:, mailto:, data:.
            if raw.is_empty() || raw.contains(':') {
                continue;
            }
        }
        let start = m.start() + (raw.len() - raw.trim_start().len());
        out.push(Found { start, end: m.start() + raw.trim_end().len(), wiki, angle: kind == "angle" });
    }
    out
}

/// The extensions a wikilink may leave out.
fn bare(p: &str) -> &str {
    let (stem, ext) = split_ext(p);
    if matches!(ext.to_ascii_lowercase().as_str(), ".md" | ".markdown" | ".html" | ".htm" | ".txt") { stem } else { p }
}

fn file_name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

/// The files of the folder, for working out what a link points at.
pub(crate) struct Names {
    all: Vec<String>,
    lower: Vec<String>,
    by_path: HashMap<String, usize>,
    by_name: HashMap<String, Vec<usize>>,
}

impl Names {
    pub(crate) fn new(all: Vec<String>) -> Self {
        let lower: Vec<String> = all.iter().map(|p| p.to_lowercase()).collect();
        let mut by_path = HashMap::new();
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, p) in lower.iter().enumerate() {
            by_path.insert(p.clone(), i);
            let name = file_name(p);
            by_name.entry(name.to_string()).or_default().push(i);
            if bare(name) != name {
                by_name.entry(bare(name).to_string()).or_default().push(i);
            }
        }
        Self { all, lower, by_path, by_name }
    }

    /// The file with this path, whatever the letter case.
    pub(crate) fn get(&self, p: &str) -> Option<&str> {
        self.by_path.get(&p.to_lowercase()).map(|i| self.all[*i].as_str())
    }

    /// Where a relative Markdown or HTML link from `src` leads.
    fn path(&self, src: &str, link: &str) -> Option<&str> {
        self.get(&join(src, link)?)
    }

    /// What `[[name]]` in `src` opens: beside the file first, then from the top, then anywhere.
    fn wiki(&self, src: &str, name: &str) -> Option<&str> {
        let n = name.trim().replace('\\', "/").to_lowercase();
        let near = join(&src.to_lowercase(), &n).unwrap_or_default();
        let found = self.by_name.get(file_name(&n))?;
        let tail = format!("/{n}");
        let tiers: [&dyn Fn(&str) -> bool; 6] = [
            &|p| p == near,
            &|p| bare(p) == near,
            &|p| p == n,
            &|p| bare(p) == n,
            &|p| p.ends_with(&tail),
            &|p| bare(p).ends_with(&tail),
        ];
        tiers.iter().find_map(|test| {
            let hits = found.iter().copied().filter(|i| test(&self.lower[*i]));
            let best = hits.min_by_key(|i| (!is_md(&self.lower[*i]), self.lower[*i].len(), &self.lower[*i]))?;
            Some(self.all[best].as_str())
        })
    }
}

/// `to` as written from the folder of `src`.
fn relative(src: &str, to: &str) -> String {
    let mut from: Vec<&str> = src.split('/').collect();
    from.pop();
    let to: Vec<&str> = to.split('/').collect();
    let same = from.iter().zip(&to[..to.len() - 1]).take_while(|(a, b)| a == b).count();
    let mut out = vec![".."; from.len() - same];
    out.extend(&to[same..]);
    out.join("/")
}

fn encode(p: &str) -> String {
    p.replace('%', "%25").replace(' ', "%20").replace('(', "%28").replace(')', "%29").replace('#', "%23").replace('?', "%3F")
}

/// `text` (of the file now at `src`, before at `was`) with links adjusted for files that moved.
/// `edited` text was written since: what a link in it leads to now is what it means.
fn relink(text: &str, was: &str, src: &str, moves: &HashMap<String, String>, old: &Names, new: &Names, edited: bool) -> Result<Option<String>> {
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let body = text.len() - split_frontmatter(text).1.len();
    for f in find_links(text) {
        let raw = &text[f.start..f.end];
        let decoded = if f.wiki { String::new() } else { percent_decode(raw) };
        let target = if f.wiki { old.wiki(was, raw) } else { old.path(was, &decoded) };
        let Some(target) = target else { continue };
        let want = moves.get(target).map_or(target, String::as_str);
        let now = if f.wiki { new.wiki(src, raw) } else { new.path(src, &decoded) };
        if now == Some(want) || (edited && now.is_some()) {
            continue;
        }
        let written = if f.wiki {
            let had_ext = raw.to_lowercase().ends_with(&split_ext(target).1.to_lowercase());
            let form = |p: &str| if had_ext { p.to_string() } else { bare(p).to_string() };
            let short = form(file_name(want));
            if !raw.contains('/') && new.wiki(src, &short) == Some(want) { short } else { form(want) }
        } else {
            let mut p = if raw.starts_with('/') { format!("/{want}") } else { relative(src, want) };
            if raw.starts_with("./") && !p.starts_with("..") {
                p.insert_str(0, "./");
            }
            if f.angle { p } else { encode(&p) }
        };
        if f.wiki && written.contains(['#', '^', '[', ']', '|']) {
            bail!("a [[link]] can't point at {written}");
        }
        edits.push((f.start, f.end, written));
    }
    // The card's `links:` list holds plain vault paths.
    let (fm, _) = split_frontmatter(text);
    if let Some(span) = key_lines(fm, "links") {
        let at = text.len() - text.trim_start_matches('\u{FEFF}').len() + text.trim_start_matches('\u{FEFF}').find(fm).unwrap_or(0);
        let list = &fm[span.clone()];
        let hits = moves.iter().filter(|(from, to)| from != to && !(edited && new.get(from).is_some())).flat_map(|(from, to)| list.match_indices(from.as_str()).map(move |(i, _)| (i, from, to)));
        for (i, from, to) in hits {
            let i = at + span.start + i;
            let before = text[..i].chars().next_back();
            let after = text[i + from.len()..].chars().next();
            // Wikilinks were dealt with above; editing one twice would mangle it.
            let done = text[..i].ends_with("[[") || edits.iter().any(|e| e.0 < i + from.len() && i < e.1);
            // After a space it may be the end of a longer name ("Old Work/a.md"), unless the entry starts there.
            let lead = text[..i].trim_end_matches(' ');
            let starts = before != Some(' ')
                || lead.ends_with([',', '[', ':'])
                || lead.strip_suffix('-').is_some_and(|l| l.rsplit('\n').next().unwrap_or(l).trim().is_empty());
            if !done && starts && matches!(before, Some(' ' | '[' | '"' | '\'' | ',')) && matches!(after, None | Some(',' | ']' | '"' | '\'' | '\r' | '\n')) {
                let plain = !to.contains(['#', ',', '[', ']', '{', '}', ':', '"', '\'', '\\']);
                edits.push((i, i + from.len(), match before {
                    Some('"') => to.replace('\\', "\\\\").replace('"', "\\\""),
                    Some('\'') => to.replace('\'', "''"),
                    _ if plain => to.to_string(),
                    _ => serde_json::to_string(to)?,
                }));
            }
        }
    }
    if edits.is_empty() {
        return Ok(None);
    }
    edits.sort_by_key(|e| e.0);
    let mut out = text.to_string();
    for (a, b, s) in edits.iter().rev() {
        out.replace_range(*a..*b, s);
    }
    // The properties must still say the same thing, apart from where the links lead.
    if edits.iter().any(|e| e.0 < body) {
        let (was, now) = (parse_front(fm)?, parse_front(split_frontmatter(&out).0)?);
        let count = |m: &serde_yaml_ng::Mapping| m.get("links").and_then(|l| l.as_sequence()).map(Vec::len);
        if !was.keys().eq(now.keys()) || count(&was) != count(&now) {
            bail!("the new name doesn't fit in the note's properties");
        }
    }
    Ok(Some(out))
}

/// The line around byte `at`, short enough to show in a list.
fn line_at(text: &str, at: usize) -> String {
    let a = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let b = text[at..].find('\n').map_or(text.len(), |i| at + i);
    let (line, at) = (text[a..b].trim_end(), at - a);
    let mut from = line[..at].char_indices().rev().nth(59).map_or(0, |(i, _)| i);
    if from > 0 {
        from += line[from..at].find(char::is_whitespace).unwrap_or(0);
    }
    let mut to = line[from..].char_indices().nth(160).map_or(line.len(), |(i, _)| from + i);
    if to < line.len() {
        to = line[at..to].rfind(char::is_whitespace).map_or(to, |i| at + i);
    }
    let (before, after) = (if from > 0 { "…" } else { "" }, if to < line.len() { "…" } else { "" });
    format!("{before}{}{after}", line[from..to].trim())
}

impl Vault {
    pub(crate) fn names(&self) -> Result<Vec<String>> {
        let mut all = Vec::new();
        self.walk(|rel, _| {
            all.push(rel);
            Ok(())
        })?;
        Ok(all)
    }

    /// `rename`, then every link that would now lead elsewhere (or nowhere) is rewritten,
    /// with a snapshot of each file first. Hold the folder lock.
    pub fn rename_linked(&self, from: &str, to: &str) -> Result<Renamed> {
        self.finish_held(); // it may be about the same files
        let from = self.rel(&self.resolve(from)?)?;
        let before = self.names()?;
        // The name as it is on disk, which may differ in case from what was asked.
        let same = |p: &&String| p.to_lowercase() == from.to_lowercase();
        let from = before.iter().find(|p| **p == from).or_else(|| before.iter().find(same)).cloned().unwrap_or(from.clone());
        let (a, b) = self.may_rename(&from, to)?;
        let moves = HashMap::from([(a.0.clone(), b.0.clone())]);
        self.move_linked(before, &moves, a, b)
    }

    /// Renames or moves a folder with everything in it, and keeps the links to its files
    /// working. Hold the folder lock. Also returns where each file was and is now.
    pub fn rename_folder(&self, from: &str, to: &str) -> Result<(Renamed, HashMap<String, String>)> {
        self.finish_held();
        let ((from, a), (to, b)) = (self.at(from)?, self.at(to)?);
        if !a.is_dir() || a.is_symlink() {
            bail!("{from} is not a folder");
        }
        if to.to_lowercase().starts_with(&format!("{}/", from.to_lowercase())) {
            bail!("can't move a folder into itself");
        }
        let recase = from.to_lowercase() == to.to_lowercase() && same_file::is_same_file(&a, &b).unwrap_or(false);
        if b.exists() && !recase {
            bail!("{to} already exists");
        }
        if let Some(c) = to.chars().find(|c| "#^[]|".contains(*c) && !from.contains(*c)) {
            bail!("a folder's name can't contain {c} because links into it wouldn't work");
        }
        let before = self.names()?;
        let inside = format!("{from}/");
        let moves: HashMap<String, String> =
            before.iter().filter_map(|p| Some((p.clone(), format!("{to}/{}", p.strip_prefix(&inside)?)))).collect();
        let why = format!("move {from} (is a file in it open in another program?)");
        Ok((self.move_linked(before, &moves, (from, a), (to, b)).context(why)?, moves))
    }

    /// The notes with links that `moves` (old path to new) would leave leading elsewhere, by
    /// their old path, with the revision each has before the move.
    pub(crate) fn linking(&self, moves: &HashMap<String, String>, old: &Names, new: &Names) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for was in old.all.iter().filter(|p| is_md(p)) {
            let Ok(raw) = self.read_raw(was) else { continue };
            let Ok(text) = std::str::from_utf8(&raw) else { continue };
            // One that can't be changed is in too, and said to have failed later.
            if !matches!(relink(text, was, moves.get(was).unwrap_or(was), moves, old, new, false), Ok(None)) {
                out.insert(was.clone(), revision_of(&raw));
            }
        }
        out
    }

    /// Rewrites the links in `notes` (from `linking`). In one that has changed since, only the
    /// links that lead nowhere.
    pub(crate) fn fix_links(&self, notes: &BTreeMap<String, String>, moves: &HashMap<String, String>, old: &Names, new: &Names) -> Renamed {
        let mut out = Renamed::default();
        for (was, revision) in notes {
            let src = moves.get(was).unwrap_or(was);
            if !is_md(src) || new.get(src).is_none() {
                continue;
            }
            let Ok(raw) = self.read_raw(src) else {
                out.failed.push(src.clone());
                continue;
            };
            let Ok(text) = String::from_utf8(raw) else { continue };
            let found = revision_of(text.as_bytes());
            let next = match relink(&text, was, src, moves, old, new, found != *revision) {
                Ok(Some(next)) => next,
                Ok(None) => continue,
                Err(e) => {
                    eprintln!("orbis: links in {src} left as they are: {e:#}");
                    out.failed.push(src.clone());
                    continue;
                }
            };
            // An agent's unreviewed change stays unreviewed. Its mark is written first: cut short
            // in between, the note is still as it was, and both are done again.
            let fixed = revision_of(next.as_bytes());
            let mark = self.read_mark(src).ok().filter(|m| m.revision == found || m.revision == fixed);
            let save_mark = |revision: &str| match &mark {
                Some(m) => write_atomic(&self.mark_path(src)?, &serde_json::to_vec(&AgentChange { revision: revision.into(), ..m.clone() })?),
                None => Ok(()),
            };
            let done = self.snapshot(src).and_then(|()| {
                step();
                save_mark(&fixed)?;
                step();
                self.replace_raw(src, text.as_bytes(), next.as_bytes())
            });
            if let Err(e) = done {
                eprintln!("orbis: couldn't update the links in {src}: {e:#}");
                let _ = save_mark(&found);
                out.failed.push(src.clone());
                continue;
            }
            step();
            out.updated.push(src.clone());
        }
        out.updated.sort();
        out
    }

    /// The line of each file in `linked` that links to `rel`, and the lines of `others`
    /// that mention `title` without linking.
    pub fn references(&self, rel: &str, title: &str, linked: &[String], others: &[String]) -> Result<(Vec<Reference>, Vec<Reference>)> {
        let names = Names::new(self.names()?);
        let read = |p: &str| self.read_raw(p).ok().and_then(|raw| String::from_utf8(raw).ok()).unwrap_or_default();
        let links = linked
            .iter()
            .map(|src| {
                let text = read(src);
                let hit = find_links(&text).into_iter().find(|f| {
                    let raw = &text[f.start..f.end];
                    let to = if f.wiki { names.wiki(src, raw) } else { names.path(src, &percent_decode(raw)) };
                    to == Some(rel)
                });
                Reference { path: src.clone(), line: hit.map(|f| line_at(&text, f.start)).unwrap_or_default() }
            })
            .collect();
        let mut mentions = Vec::new();
        if title.chars().count() >= 3 {
            let title = Regex::new(&format!("(?i){}", regex::escape(title)))?;
            for src in others.iter().filter(|p| *p != rel && is_md(p) && !linked.contains(p)) {
                let text = read(src);
                let mask = code_mask(&text);
                let spans: Vec<_> = LINK.find_iter(&text).map(|m| m.range()).collect();
                let body = text.len() - split_frontmatter(&text).1.len();
                let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                let hit = title.find_iter(&text).find(|m| {
                    m.start() >= body
                        && !mask[m.start()]
                        && !spans.iter().any(|s| s.contains(&m.start()))
                        && !word(text[..m.start()].chars().next_back())
                        && !word(text[m.end()..].chars().next())
                });
                if let Some(m) = hit {
                    mentions.push(Reference { path: src.clone(), line: line_at(&text, m.start()) });
                }
            }
        }
        Ok((links, mentions))
    }
}
