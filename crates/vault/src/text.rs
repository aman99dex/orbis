//! Text helpers: frontmatter, titles, summaries, links, slugs.

use std::sync::LazyLock;

use regex::Regex;

use crate::{ext_of, is_md, parse_front, split_ext, type_for_ext};

macro_rules! re {
    ($name:ident, $pat:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}

re!(HTML_TAG, r"(?is)<(script|style)[^>]*>.*?</(script|style)>|<[^>]+>");
re!(HTML_TITLE, r"(?is)<title[^>]*>(.*?)</title>");
re!(MD_HEADING, r"(?m)^#[ \t]+(.+)$");
re!(MD_MARKS, r"(?m)\[\[(?:[^\]|]*\|)?([^\]]+)\]\]|!?\[([^\]]*)\]\([^)]*\)|^#{1,6}[ \t]+|^[ \t]*[-*+][ \t]+(?:\[[ xX]\][ \t]+)?|^>[ \t]?|^[-*_]{3,}[ \t]*$|\*\*|__|`+");
re!(WIKI_LINK, r"\[\[([^\]|#^\\]+)\\?(?:[#|^][^\]]*)?\]\]"); // "\|" is how a table writes the alias bar
re!(YAML_KEY, r"^[\w][\w .-]*:(\s|$)");
re!(MD_LINK, r"\]\(([^)\s]+)");
re!(HREF_LINK, r#"(?i)(?:href|src)\s*=\s*["']([^"']+)["']"#);

/// (frontmatter without its fences, body). Without frontmatter: ("", whole text). A block that
/// isn't a set of YAML keys is the person's text (a note may open with a rule), so it stays in the body.
pub fn split_frontmatter(s: &str) -> (&str, &str) {
    let s = s.strip_prefix('\u{FEFF}').unwrap_or(s);
    let (fm, body) = fenced(s);
    // A heading between two rules reads as a YAML comment, so no keys means no frontmatter.
    let ours = fm.trim().is_empty() || parse_front(fm).is_ok_and(|m| !m.is_empty());
    if ours { (fm, body) } else { ("", s) }
}

/// True if the text opens with something meant as frontmatter that isn't valid YAML.
pub(crate) fn broken_frontmatter(s: &str) -> bool {
    let (fm, _) = fenced(s);
    parse_front(fm).is_err() && fm.lines().find(|l| !l.trim().is_empty() && !l.starts_with('#')).is_some_and(|l| YAML_KEY.is_match(l))
}

fn fenced(s: &str) -> (&str, &str) {
    let s = s.strip_prefix('\u{FEFF}').unwrap_or(s);
    let Some((_, rest)) = s.split_once('\n').filter(|(first, _)| first.trim_end() == "---") else { return ("", s) };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return (&rest[..at], &rest[at + line.len()..]);
        }
        at += line.len();
    }
    ("", s)
}

/// Strips markup and collapses whitespace, for indexing and summaries.
pub fn plain_text(rel: &str, body: &str) -> String {
    let e = ext_of(rel);
    if e == ".excalidraw" {
        return drawing_text(body);
    }
    let stripped = if matches!(e.as_str(), ".html" | ".htm" | ".svg") {
        HTML_TAG.replace_all(body, " ")
    } else {
        body.into()
    };
    stripped.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words written in an Excalidraw drawing; its JSON would only pollute search.
fn drawing_text(body: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    fn words<'a>(e: &'a serde_json::Value) -> Option<&'a str> {
        // "originalText" is the text before wrapping split its words; "label" is the short form agents write.
        e["originalText"].as_str().or(e["text"].as_str()).or(e["label"]["text"].as_str()).or(e["name"].as_str())
    }
    let texts = v["elements"].as_array().into_iter().flatten().filter(|e| e["isDeleted"] != true).filter_map(words);
    texts.flat_map(str::split_whitespace).collect::<Vec<_>>().join(" ")
}

fn base(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

pub(crate) fn default_title(rel: &str, body: &str) -> String {
    let found = if is_md(rel) {
        MD_HEADING.captures(body)
    } else if matches!(ext_of(rel).as_str(), ".html" | ".htm") {
        HTML_TITLE.captures(body)
    } else {
        None
    };
    match found.map(|m| m[1].trim().to_string()) {
        // A template's heading is a placeholder until a note is made from it.
        Some(t) if !t.is_empty() && !t.contains("{{") => t,
        _ if base(rel).len() > 10 && rel.to_ascii_lowercase().ends_with(".view.json") => base(rel)[..base(rel).len() - 10].to_string(),
        // Code and data files keep their extension: "style.css", not "style".
        _ if type_for_ext(split_ext(rel).1) == "file" => base(rel).to_string(),
        _ => split_ext(base(rel)).0.to_string(),
    }
}

pub(crate) fn fallback_summary(rel: &str, body: &str) -> String {
    let t = if is_md(rel) {
        // The title is shown next to it, and markup is noise in one line of text.
        plain_text(rel, &MD_MARKS.replace_all(&MD_HEADING.replace(body, ""), "$1$2"))
    } else {
        plain_text(rel, body)
    };
    if t.is_empty() {
        return base(rel).to_string();
    }
    match t.char_indices().nth(200) {
        Some((i, _)) => format!("{}…", &t[..i]),
        None => t,
    }
}

/// Link targets in the body. Relative links are resolved against the file's
/// folder; wikilinks come back as "[[name]]" for the index to resolve.
pub fn extract_links(rel: &str, body: &str) -> Vec<String> {
    let mut out: Vec<String> = WIKI_LINK.captures_iter(body).map(|m| format!("[[{}]]", m[1].trim())).collect();
    for m in MD_LINK.captures_iter(body).chain(HREF_LINK.captures_iter(body)) {
        let raw = m.get(1).unwrap().as_str();
        if raw.contains("://") || ["#", "mailto:", "data:", "javascript:"].iter().any(|p| raw.starts_with(p)) {
            continue;
        }
        let raw = raw.split(['#', '?']).next().unwrap_or("");
        if raw.is_empty() {
            continue;
        }
        if let Some(p) = join(rel, &percent_decode(raw)) {
            out.push(p);
        }
    }
    out
}

/// Resolves `link` found in `from`; None if it leaves the vault.
pub(crate) fn join(from: &str, link: &str) -> Option<String> {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    if link.starts_with('/') {
        parts.clear();
    }
    for seg in link.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// "my%20plan.md" → "my plan.md"; anything that isn't valid stays as written.
pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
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

/// Turns a title into a filename stem.
pub fn slug(title: &str) -> String {
    let lower = title.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let s: String = words.join("-").chars().take(80).collect();
    let s = s.trim_end_matches('-');
    if s.is_empty() { "untitled".into() } else { s.into() }
}
