//! Pure text work: which files are text, stored cards, exact edits, appending.

use std::fs;

use anyhow::{Result, bail};
use orbis_vault::{Card, Vault, is_md, split_ext, split_frontmatter, type_for_ext};
use rmcp::schemars::JsonSchema;
use serde::Deserialize;
use serde_yaml_ng::Value;

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct Edit {
    /// exact text to replace
    pub old_text: String,
    pub new_text: String,
    /// replace every match instead of requiring exactly one
    pub replace_all: Option<bool>,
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

pub fn is_textual(rel: &str, raw: &[u8]) -> bool {
    !is_binary_ext(split_ext(rel).1) && !raw.contains(&0) && std::str::from_utf8(raw).is_ok()
}

/// The card as saved on disk, without the titles, summaries and body links that
/// `Vault::read` derives (writing those back would freeze them). For Markdown,
/// `content` overrides the file.
pub fn stored_card(v: &Vault, rel: &str, content: Option<&str>) -> Card {
    if !is_md(rel) {
        let raw = fs::read(v.sidecar_path(rel)).unwrap_or_default();
        return serde_json::from_slice(&raw).unwrap_or_default();
    }
    let file;
    let text = match content {
        Some(c) => c,
        None => {
            file = String::from_utf8_lossy(&v.read_raw(rel).unwrap_or_default()).into_owned();
            &file
        }
    };
    let m: Value = serde_yaml_ng::from_str(split_frontmatter(text).0).unwrap_or(Value::Null);
    fn one(v: &Value) -> String {
        match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => String::new(),
        }
    }
    let s = |k: &str| m.get(k).map(one).unwrap_or_default();
    // Lenient like the vault: `tags: a, b` appears in real notes.
    let list = |k: &str| -> Vec<String> {
        let all = match m.get(k) {
            Some(Value::Sequence(v)) => v.iter().map(one).collect(),
            Some(v) => one(v).split(',').map(|s| s.trim().to_string()).collect(),
            None => vec![],
        };
        all.into_iter().filter(|s| !s.is_empty()).collect()
    };
    Card {
        title: s("title"),
        summary: s("summary"),
        tags: list("tags"),
        project: s("project"),
        links: list("links"),
        created_by: s("created_by"),
        session: s("session"),
        ..Card::default()
    }
}

fn with_eol(s: &str, crlf: bool) -> String {
    let lf = s.replace("\r\n", "\n");
    if crlf { lf.replace('\n', "\r\n") } else { lf }
}

/// Applies the edits in order. On error `text` may be half-edited: discard it.
pub fn apply_edits(text: &mut String, edits: &[Edit]) -> Result<()> {
    if edits.is_empty() {
        bail!("edits is empty");
    }
    for (i, e) in edits.iter().enumerate() {
        let at = format!("edit {} of {}", i + 1, edits.len());
        if e.old_text.is_empty() {
            bail!("{at}: old_text is empty; use orbis_append to add text");
        }
        let file_crlf = text.contains("\r\n");
        // As given first, then with the other line ending.
        let needle = [e.old_text.clone(), with_eol(&e.old_text, file_crlf), with_eol(&e.old_text, !file_crlf)]
            .into_iter()
            .find(|n| text.contains(n.as_str()));
        let Some(needle) = needle else {
            bail!("{at}: old_text matched 0 times; read the file again and copy the text exactly");
        };
        let count = text.matches(&needle).count();
        let all = e.replace_all.unwrap_or(false);
        if count > 1 && !all {
            bail!("{at}: old_text matched {count} times; add surrounding text to make it unique, or set replace_all");
        }
        let crlf = if needle.contains('\n') { needle.contains("\r\n") } else { file_crlf };
        *text = text.replace(&needle, &with_eol(&e.new_text, crlf));
    }
    Ok(())
}

/// ("Title", level) if the line is a `#` heading.
fn heading_of(line: &str) -> Option<(&str, usize)> {
    let line = line.trim_end();
    let t = line.trim_start_matches(' ');
    let level = t.len() - t.trim_start_matches('#').len();
    let rest = &t[level..];
    if line.len() - t.len() > 3 || !(1..=6).contains(&level) || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    Some((rest.trim().trim_end_matches('#').trim(), level))
}

/// Byte offset where new text goes: after the last non-blank line of the section.
fn section_end(text: &str, heading: &str) -> Result<usize> {
    let want = heading.trim();
    let want_level = want.len() - want.trim_start_matches('#').len();
    let want = want.trim_start_matches('#').trim();
    let mut at = text.len() - split_frontmatter(text).1.len();
    let mut fence: Option<(char, usize)> = None;
    let mut inside = None;
    let mut end = 0;
    let mut seen = Vec::new();
    for line in text[at..].split_inclusive('\n') {
        let t = line.trim_start();
        let mark = t.chars().next().filter(|c| matches!(c, '`' | '~'));
        let run = mark.map_or(0, |m| t.len() - t.trim_start_matches(m).len());
        match fence {
            Some((c, n)) => {
                if mark == Some(c) && run >= n && t[run..].trim().is_empty() {
                    fence = None;
                }
            }
            None if run >= 3 => fence = mark.map(|c| (c, run)),
            None => {
                if let Some((title, level)) = heading_of(line) {
                    match inside {
                        Some(l) if level <= l => return Ok(end),
                        None if title == want && (want_level == 0 || level == want_level) => inside = Some(level),
                        _ => {}
                    }
                    seen.push(line.trim());
                }
            }
        }
        at += line.len();
        if !line.trim().is_empty() {
            end = at;
        }
    }
    if inside.is_none() {
        let have: Vec<_> = seen.into_iter().take(20).collect();
        bail!("no heading {heading:?}; headings in this file: {have:?}");
    }
    Ok(end)
}

pub fn append(text: &mut String, content: &str, heading: Option<&str>) -> Result<()> {
    let crlf = text.contains("\r\n");
    let at = match heading {
        Some(h) => section_end(text, h)?,
        None => text.len(),
    };
    let mut add = with_eol(content, crlf);
    if !add.ends_with('\n') {
        add.push_str(if crlf { "\r\n" } else { "\n" });
    }
    if at > 0 && !text[..at].ends_with('\n') {
        add.insert_str(0, if crlf { "\r\n" } else { "\n" });
    }
    text.insert_str(at, &add);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn appended(text: &str, content: &str, heading: Option<&str>) -> String {
        let mut t = text.to_string();
        append(&mut t, content, heading).unwrap();
        t
    }

    #[test]
    fn append_into_sections() {
        let doc = "---\ntitle: x\n# Log\n---\n# Plan\n## Log\na\n```sh\n# not a heading\n```\n### sub\nb\n\n## Next\nc";
        assert_eq!(appended(doc, "new", Some("Log")), doc.replace("b\n\n## Next", "b\nnew\n\n## Next"));
        assert_eq!(appended(doc, "new", Some("## Next")), format!("{doc}\nnew\n"));
        assert_eq!(appended(doc, "new", Some("Plan")), format!("{doc}\nnew\n"));
        assert_eq!(appended("# A\r\n# B\r\n", "x\ny", Some("A")), "# A\r\nx\r\ny\r\n# B\r\n");
        assert_eq!(appended("", "x", None), "x\n");
        let err = append(&mut doc.to_string(), "x", Some("# Log")).unwrap_err().to_string();
        assert!(err.contains("## Next"), "{err}");
    }
}
