//! Work across every note: find and replace, tags, tasks. Every write is an exact text edit
//! with a snapshot first, and can be undone while the file is as we left it.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value;

use crate::links::{code_mask, link_spans};
use crate::text::{broken_frontmatter, split_frontmatter};
use crate::{Vault, Card, apply_front, ext_of, is_md, is_text, key_lines, parse_front, revision_of, set_keys, write_atomic};

/// Larger files aren't searched, as the editor won't open them either.
const MAX_FILE: u64 = 8 << 20;
/// Code larger than this was made by a program, not written.
const MAX_CODE: u64 = 1 << 20;
/// Matching lines shown at most.
const MAX_HITS: usize = 2000;
const BUDGET: Duration = Duration::from_secs(10);

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Find {
    pub text: String,
    /// Match case.
    pub case: bool,
    /// Whole words only.
    pub word: bool,
    pub regex: bool,
}

/// One match on a line: the text before it (since the last one), what matched, what replaces it.
#[derive(Debug, Serialize)]
pub struct Piece {
    pub pre: String,
    pub hit: String,
    pub new: String,
}

#[derive(Debug, Serialize)]
pub struct Hit {
    /// 0-based, counted from the top of the file.
    pub line: usize,
    pub pieces: Vec<Piece>,
    pub tail: String,
}

#[derive(Debug, Serialize)]
pub struct FileHits {
    pub path: String,
    pub revision: String,
    pub hits: Vec<Hit>,
}

#[derive(Debug, Default, Serialize)]
pub struct Found {
    pub files: Vec<FileHits>,
    /// Not all of the folder was searched, or not every match is listed.
    pub capped: bool,
    /// Files that aren't UTF-8 text, so they were left out.
    pub unreadable: Vec<String>,
}

/// The lines of one file picked for replacing, as they were when previewed.
#[derive(Debug, Deserialize)]
pub struct Pick {
    pub path: String,
    pub revision: String,
    pub lines: Vec<usize>,
}

/// A file that was rewritten: the version from before, and what it became.
#[derive(Debug, Serialize, Deserialize)]
pub struct Changed {
    pub path: String,
    pub id: String,
    pub revision: String,
}

#[derive(Debug, Serialize)]
pub struct Skipped {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Outcome {
    /// Matches replaced (find), tags changed, or files put back (undo).
    pub count: usize,
    pub changed: Vec<Changed>,
    pub skipped: Vec<Skipped>,
}

#[derive(Debug, Serialize)]
pub struct Tag {
    pub tag: String,
    pub paths: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Task {
    pub path: String,
    pub line: usize,
    /// The whole line, to check it is unchanged when ticking.
    pub raw: String,
    pub text: String,
    pub done: bool,
    /// YYYY-MM-DD, or empty.
    pub due: String,
}

pub fn pattern(f: &Find) -> Result<Regex> {
    if f.text.is_empty() {
        bail!("type something to find");
    }
    let source = if f.regex { f.text.clone() } else { regex::escape(&f.text) };
    // The crate matches in linear time; the size limit stops a pattern that compiles huge.
    Ok(RegexBuilder::new(&source).case_insensitive(!f.case).size_limit(1 << 20).build()?)
}

/// (line without its ending, the ending)
fn lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.split_inclusive('\n').map(|l| {
        let bare = l.strip_suffix('\n').map_or(l, |l| l.strip_suffix('\r').unwrap_or(l));
        l.split_at(bare.len())
    })
}

/// Every match on a line as (range, replacement). Empty matches are ignored.
fn matches(re: &Regex, f: &Find, line: &str, with: &str) -> Vec<(usize, usize, String)> {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    re.captures_iter(line)
        .filter_map(|c| {
            let m = c.get(0)?;
            let whole = !f.word || (!word(line[..m.start()].chars().next_back()) && !word(line[m.end()..].chars().next()));
            if m.is_empty() || !whole {
                return None;
            }
            let mut new = String::new();
            if f.regex {
                c.expand(with, &mut new);
            } else {
                new.push_str(with);
            }
            Some((m.start(), m.end(), new))
        })
        .collect()
}

fn first_chars(s: &str, n: usize) -> String {
    s.char_indices().nth(n).map_or_else(|| s.to_string(), |(i, _)| format!("{}…", &s[..i]))
}

fn last_chars(s: &str, n: usize) -> String {
    let skip = s.chars().count().saturating_sub(n);
    if skip == 0 { s.to_string() } else { format!("…{}", s.chars().skip(skip).collect::<String>()) }
}

/// Matches on the picked lines replaced; every other byte stays.
fn replaced(text: &str, re: &Regex, f: &Find, with: &str, picked: &[usize]) -> (String, usize) {
    let bom = if text.starts_with('\u{FEFF}') { "\u{FEFF}" } else { "" };
    let mut out = bom.to_string();
    let mut count = 0;
    for (n, (line, end)) in lines(&text[bom.len()..]).enumerate() {
        let mut at = 0;
        if picked.contains(&n) {
            for (a, b, new) in matches(re, f, line, with) {
                out.push_str(&line[at..a]);
                out.push_str(&new);
                at = b;
                count += 1;
            }
        }
        out.push_str(&line[at..]);
        out.push_str(end);
    }
    (out, count)
}

/// Where `#tags` are written in the text: (start of `#`, end), never in code, links or HTML.
fn inline_tags(text: &str) -> Vec<(usize, usize)> {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)(?:^\u{FEFF}?|\s)(#[\p{Alphabetic}\p{N}_/-]+)").unwrap());
    let body = text.len() - split_frontmatter(text).1.len();
    let mask = code_mask(text);
    let links = link_spans(text);
    TAG.captures_iter(text)
        .filter_map(|c| {
            let m = c.get(1)?;
            let (a, name) = (m.start(), m.as_str()[1..].trim_end_matches('/'));
            let before = &text[text[..a].rfind('\n').map_or(0, |i| i + 1)..a];
            let in_html = before.rfind('<').is_some_and(|i| !before[i..].contains('>') && before[i + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/'));
            let number = name.chars().all(|c| c.is_ascii_digit() || c == '/');
            (a >= body && !mask[a] && !number && !in_html && !links.iter().any(|s| s.contains(&a))).then_some((a, a + 1 + name.len()))
        })
        .collect()
}

/// `tag` after renaming `from` (and what is nested under it) to `to`; None if it isn't touched.
/// An empty result means removed.
fn renamed(tag: &str, from: &str, to: &str) -> Option<String> {
    let (hash, name) = tag.strip_prefix('#').map_or(("", tag), |n| ("#", n));
    let mut parts = name.split('/');
    for want in from.split('/') {
        if parts.next()?.to_lowercase() != want.to_lowercase() {
            return None;
        }
    }
    if to.is_empty() {
        return Some(String::new());
    }
    let rest: String = parts.map(|p| format!("/{p}")).collect();
    Some(format!("{hash}{to}{rest}"))
}

fn front_tags(text: &str) -> Vec<String> {
    let mut c = Card::default();
    if let Ok(m) = parse_front(split_frontmatter(text).0) {
        apply_front(&mut c, &m);
    }
    c.tags
}

/// The note with tag `from` renamed to `to` ("" removes it), and how many places changed.
fn retagged(text: &str, from: &str, to: &str) -> Result<Option<(String, usize)>> {
    let mut out = text.to_string();
    let mut count = 0;
    for (a, b) in inline_tags(text).into_iter().rev() {
        let Some(new) = renamed(&text[a..b], from, to) else { continue };
        if !new.is_empty() {
            out.replace_range(a..b, &new);
        } else {
            // One space goes with it: the one before, else the one after.
            let before = out[..a].ends_with([' ', '\t']);
            let after = out[b..].starts_with(' ');
            out.replace_range(a - before as usize..b + (!before && after) as usize, "");
        }
        count += 1;
    }

    let old = front_tags(&out);
    let mut new: Vec<String> = Vec::new();
    let (mut touched, mut dropped) = (0, false);
    for t in &old {
        let next = renamed(t, from, to);
        touched += next.is_some() as usize;
        let next = next.unwrap_or_else(|| t.clone());
        let bare = |s: &str| s.trim_start_matches('#').to_lowercase();
        if next.is_empty() || new.iter().any(|n| bare(n) == bare(&next)) {
            dropped = true;
        } else {
            new.push(next);
        }
    }
    if touched > 0 {
        if broken_frontmatter(&out) {
            bail!("the properties at the top aren't valid YAML");
        }
        let fm = split_frontmatter(&out).0;
        let mut want = parse_front(fm)?;
        // A plain rename edits the words where they stand, keeping the list's own style.
        let swapped = (!dropped).then(|| key_lines(fm, "tags")).flatten().and_then(|span| {
            static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#?[\p{Alphabetic}\p{N}_/-]+").unwrap());
            let (key, rest) = fm[span.clone()].split_once(':')?;
            // Comments keep their words.
            let rest: String = rest
                .split_inclusive('\n')
                .map(|l| {
                    let comment = if l.trim_start().starts_with('#') { 0 } else { l.find(" #").unwrap_or(l.len()) };
                    let (value, comment) = l.split_at(comment);
                    format!("{}{comment}", WORD.replace_all(value, |c: &regex::Captures| renamed(&c[0], from, to).unwrap_or_else(|| c[0].to_string())))
                })
                .collect();
            let mut fm = fm.to_string();
            fm.replace_range(span, &format!("{key}:{rest}"));
            (front_tags(&format!("---\n{fm}---\n")) == new).then_some(fm)
        });
        out = match swapped {
            Some(next) => {
                let at = out.find(fm).unwrap_or(0);
                let end = at + fm.len();
                format!("{}{next}{}", &out[..at], &out[end..])
            }
            None => {
                let value = (!new.is_empty()).then(|| Value::Sequence(new.iter().cloned().map(Value::String).collect()));
                String::from_utf8(set_keys(&out, fm.to_string(), std::mem::take(&mut want), vec![("tags", value)])?)?
            }
        };
        count += touched;
    }
    Ok((out != text).then_some((out, count)))
}

/// A tag name as it may be written after `#`.
fn valid_tag(t: &str) -> bool {
    t.split('/').all(|p| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')) && t.chars().any(|c| !c.is_ascii_digit() && c != '/')
}

static TASK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[ \t>]*(?:[-*+]|\d{1,9}[.)])[ \t]+\[(?P<mark>[ xX])\](?:[ \t]+(?P<text>.*))?$").unwrap());
static DUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:\bdue::?[ \t]*|(?:^|\s)@|📅\u{FE0F}?[ \t]*)(\d{4}-\d{2}-\d{2})\b").unwrap());

/// The text with the box on `line` ticked or not; None unless that line still reads `expected`.
pub fn toggle_task(text: &str, line: usize, expected: &str, done: bool) -> Option<String> {
    let mut at = 0;
    for (n, (l, end)) in lines(text).enumerate() {
        if n == line {
            let bom = if n == 0 && l.starts_with('\u{FEFF}') { 3 } else { 0 };
            let m = TASK.captures(&l[bom..]).filter(|_| &l[bom..] == expected)?.name("mark")?.range();
            let mut out = text.to_string();
            out.replace_range(at + bom + m.start..at + bom + m.end, if done { "x" } else { " " });
            return Some(out);
        }
        at += l.len() + end.len();
    }
    None
}

impl Vault {
    /// Notes and plain text files, and after them the code `code` wants: (path, text). Returns false if cut short.
    fn each_text(&self, code: impl Fn(&str) -> bool, mut f: impl FnMut(&str, Option<&str>) -> bool) -> Result<bool> {
        let start = Instant::now();
        let (mut paths, mut rest) = (Vec::new(), Vec::new());
        self.walk(|rel, meta| {
            if is_md(&rel) || ext_of(&rel) == ".txt" {
                if meta.len() <= MAX_FILE {
                    paths.push(rel);
                }
            } else if meta.len() <= MAX_CODE && is_text(&rel) && ext_of(&rel) != ".excalidraw" && code(&rel) {
                rest.push(rel);
            }
            Ok(())
        })?;
        paths.append(&mut rest);
        // Opening files is the slow part, so several are read at once, and then looked at in order.
        let at_once = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
        for some in paths.chunks(at_once * 32) {
            if start.elapsed() > BUDGET {
                return Ok(false);
            }
            let read = std::thread::scope(|s| {
                let parts: Vec<_> = some
                    .chunks(32)
                    .map(|part| s.spawn(|| part.iter().map(|p| (p, self.read_raw(p))).collect::<Vec<_>>()))
                    .collect();
                parts.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect::<Vec<_>>()
            });
            for (p, raw) in read {
                let Ok(raw) = raw else { continue };
                if !f(p, String::from_utf8(raw).ok().as_deref()) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Every matching line, grouped by file; `with` fills in what each match would become.
    /// Code in `skip` isn't opened: the caller knows it has no match.
    pub fn find(&self, find: &Find, with: &str, skip: &HashSet<String>) -> Result<Found> {
        let re = pattern(find)?;
        let mut out = Found::default();
        let (mut total, mut more) = (0, false);
        let all = self.each_text(|p| !skip.contains(p), |path, text| {
            let Some(text) = text else {
                out.unreadable.push(path.to_string());
                return true;
            };
            let mut hits = Vec::new();
            for (n, (line, _)) in lines(text.strip_prefix('\u{FEFF}').unwrap_or(text)).enumerate() {
                let found = matches(&re, find, line, with);
                if found.is_empty() {
                    continue;
                }
                if total == MAX_HITS {
                    more = true;
                    break;
                }
                total += 1;
                let mut at = 0;
                let mut pieces = Vec::new();
                for (a, b, new) in found.into_iter().take(20) {
                    let pre = &line[at..a];
                    let pre = if at == 0 { last_chars(pre, 60) } else { first_chars(pre, 60) };
                    pieces.push(Piece { pre, hit: first_chars(&line[a..b], 200), new: first_chars(&new, 200) });
                    at = b;
                }
                hits.push(Hit { line: n, pieces, tail: first_chars(&line[at..], 80) });
            }
            if !hits.is_empty() {
                out.files.push(FileHits { path: path.to_string(), revision: revision_of(text.as_bytes()), hits });
            }
            !more
        })?;
        out.capped = !all;
        Ok(out)
    }

    /// Writes `new` over `old`, keeping a version to go back to. An agent's unreviewed
    /// change stays unreviewed.
    fn rewrite(&self, rel: &str, old: &str, new: &str) -> Result<Changed> {
        let mark = self.read_mark(rel).ok().filter(|m| m.revision == revision_of(old.as_bytes()));
        self.snapshot(rel)?;
        let id = self.history(rel)?.into_iter().next().ok_or_else(|| anyhow::anyhow!("couldn't keep a version of {rel}"))?;
        self.replace_raw(rel, old.as_bytes(), new.as_bytes())?;
        let revision = revision_of(new.as_bytes());
        if let Some(mut m) = mark {
            m.revision = revision.clone();
            write_atomic(&self.mark_path(rel)?, &serde_json::to_vec(&m)?)?;
        }
        Ok(Changed { path: rel.to_string(), id, revision })
    }

    /// Reads a file for rewriting and applies `edit`; what can't be done is named in `out`.
    fn edit(&self, out: &mut Outcome, path: &str, edit: impl FnOnce(&str) -> Result<Option<(String, usize)>>) {
        let done = (|| {
            let Ok(text) = String::from_utf8(self.read_raw(path)?) else { bail!("it isn't UTF-8 text") };
            let Some((new, n)) = edit(&text)? else { return Ok(None) };
            Ok(Some((self.rewrite(path, &text, &new)?, n)))
        })();
        match done {
            Ok(Some((c, n))) => {
                out.count += n;
                out.changed.push(c);
            }
            Ok(None) => {}
            Err(e) => out.skipped.push(Skipped { path: path.to_string(), reason: format!("{e:#}") }),
        }
    }

    /// Replaces on the picked lines of files still as previewed. Hold the folder lock.
    pub fn replace(&self, find: &Find, with: &str, picks: &[Pick]) -> Result<Outcome> {
        let re = pattern(find)?;
        let mut out = Outcome::default();
        for p in picks {
            self.edit(&mut out, &p.path, |text| {
                if revision_of(text.as_bytes()) != p.revision {
                    bail!("it changed since the preview");
                }
                let (new, n) = replaced(text, &re, find, with, &p.lines);
                Ok((new != text).then_some((new, n)))
            });
        }
        Ok(out)
    }

    /// Puts rewritten files back, those still as they were left. Hold the folder lock.
    pub fn undo_rewrite(&self, changed: &[Changed]) -> Outcome {
        let mut out = Outcome::default();
        for c in changed {
            self.edit(&mut out, &c.path, |text| {
                if revision_of(text.as_bytes()) != c.revision {
                    bail!("it was edited afterwards; its versions still hold the old text");
                }
                Ok(Some((String::from_utf8(self.version(&c.path, &c.id)?)?, 1)))
            });
        }
        out
    }

    /// Every tag, from frontmatter and the text, with the notes that carry it.
    pub fn tags(&self) -> Result<Vec<Tag>> {
        let mut tags: BTreeMap<String, Tag> = BTreeMap::new();
        self.each_text(|_| false, |path, text| {
            let Some(text) = text.filter(|_| is_md(path)) else { return true };
            let inline = inline_tags(text).into_iter().map(|(a, b)| text[a + 1..b].to_string());
            for t in front_tags(text).into_iter().chain(inline) {
                let t = t.trim_start_matches('#').trim_end_matches('/');
                if t.is_empty() {
                    continue;
                }
                let e = tags.entry(t.to_lowercase()).or_insert_with(|| Tag { tag: t.to_string(), paths: vec![] });
                if e.paths.last().is_none_or(|p| p != path) {
                    e.paths.push(path.to_string());
                }
            }
            true
        })?;
        Ok(tags.into_values().collect())
    }

    /// Renames (or merges into an existing) tag everywhere; None removes it. Hold the folder lock.
    pub fn retag(&self, from: &str, to: Option<&str>) -> Result<Outcome> {
        let from = from.trim().trim_start_matches('#');
        let to = to.map(|t| t.trim().trim_start_matches('#'));
        if from.is_empty() || to.is_some_and(|t| !valid_tag(t)) {
            bail!("a tag is letters, numbers, - and _, with / to nest, and not only numbers");
        }
        let mut paths = Vec::new();
        self.walk(|rel, meta| {
            if is_md(&rel) && meta.len() <= MAX_FILE {
                paths.push(rel);
            }
            Ok(())
        })?;
        let mut out = Outcome::default();
        for p in paths {
            self.edit(&mut out, &p, |text| retagged(text, from, to.unwrap_or("")));
        }
        Ok(out)
    }

    /// Every `- [ ]` across the notes, in file order.
    pub fn tasks(&self) -> Result<Vec<Task>> {
        let mut out = Vec::new();
        self.each_text(|_| false, |path, text| {
            let Some(text) = text.filter(|_| is_md(path)) else { return true };
            let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
            let mask = code_mask(text);
            let body = text.len() - split_frontmatter(text).1.len();
            let mut at = 0;
            for (n, (line, end)) in lines(text).enumerate() {
                if at >= body && !mask[at] && let Some(c) = TASK.captures(line) {
                    let words = c.name("text").map_or("", |m| m.as_str()).trim();
                    out.push(Task {
                        path: path.to_string(),
                        line: n,
                        raw: line.to_string(),
                        text: words.to_string(),
                        done: &c["mark"] != " ",
                        due: DUE.captures(words).map_or(String::new(), |d| d[1].to_string()),
                    });
                }
                at += line.len() + end.len();
            }
            out.len() < 5000
        })?;
        Ok(out)
    }
}

#[cfg(test)]
#[path = "find_tests.rs"]
mod tests;
