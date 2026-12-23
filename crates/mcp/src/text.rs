//! Pure text work: which files are text, stored cards, exact edits, appending.

use std::fs;

use anyhow::{Result, bail};
use orbis_vault::{Card, Vault, is_md, split_ext, split_frontmatter, type_for_ext};
use rmcp::schemars::JsonSchema;
use serde::Deserialize;
use serde_yaml_ng::Value;

/// One change: old_text, heading or task, never a mix.
#[derive(Default, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct Edit {
    /// exact text to replace (must match once)
    pub old_text: Option<String>,
    pub new_text: Option<String>,
    pub replace_all: Option<bool>,
    /// Markdown section: "Title", "## Title" or "Parent > Title"
    pub heading: Option<String>,
    /// with heading: replace (default; subsections go too, heading line stays unless new_text starts with a heading) | before | after
    pub position: Option<String>,
    /// text of one task to tick or untick
    pub task: Option<String>,
    pub done: Option<bool>,
    /// line of that task, if its text repeats
    pub line: Option<usize>,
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

/// Where line 1 of the body starts, as orbis_read numbers lines.
pub fn body_start(text: &str) -> usize {
    text.len() - split_frontmatter(text).1.trim_start_matches(['\r', '\n']).len()
}

/// (byte offset, line number, line with its ending) for each body line outside fenced code.
pub fn prose_lines(text: &str) -> Vec<(usize, usize, &str)> {
    let mut at = body_start(text);
    let mut fence: Option<(char, usize)> = None;
    let mut out = Vec::new();
    for (i, line) in text[at..].split_inclusive('\n').enumerate() {
        let t = line.trim_start();
        let mark = t.chars().next().filter(|c| matches!(c, '`' | '~'));
        let run = mark.map_or(0, |m| t.len() - t.trim_start_matches(m).len());
        match fence {
            Some((c, n)) => {
                if mark == Some(c) && run >= n && t[run..].trim().is_empty() {
                    fence = None;
                }
            }
            // Backticks later on the line make it inline code: ```x``` opens nothing.
            None if run >= 3 && !(mark == Some('`') && t[run..].contains('`')) => fence = mark.map(|c| (c, run)),
            None => out.push((at, i + 1, line)),
        }
        at += line.len();
    }
    out
}

pub struct Section<'a> {
    pub title: &'a str,
    pub level: usize,
    /// "Parent > Title"
    pub path: String,
    pub line: usize,
    /// Byte offsets: the heading line, the text under it, and after the last non-blank line (subsections included).
    pub start: usize,
    pub body: usize,
    pub end: usize,
}

pub fn sections(text: &str) -> Vec<Section<'_>> {
    let mut out: Vec<Section> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    // End of the text before byte `at`, without trailing blank lines.
    let end_before = |at: usize| {
        let kept = text[..at].trim_end().len();
        text[kept..at].find('\n').map_or(at, |i| kept + i + 1)
    };
    for (at, line_no, line) in prose_lines(text) {
        let Some((title, level)) = heading_of(line) else { continue };
        while let Some(&i) = open.last() {
            if out[i].level < level {
                break;
            }
            out[i].end = end_before(at);
            open.pop();
        }
        let path = open.last().map_or_else(|| title.to_string(), |&i| format!("{} > {title}", out[i].path));
        open.push(out.len());
        out.push(Section { title, level, path, line: line_no, start: at, body: at + line.len(), end: text.len() });
    }
    let last = end_before(text.len());
    for i in open {
        out[i].end = last;
    }
    out
}

/// The one section named `heading`; an error listing the choices otherwise.
pub fn find_section<'a>(text: &'a str, heading: &str) -> Result<Section<'a>> {
    let want = heading.trim();
    let level = want.len() - want.trim_start_matches('#').len();
    let name = want.trim_start_matches('#').trim();
    let all = sections(text);
    let level_ok = |s: &Section| level == 0 || s.level == level;
    let mut hits: Vec<usize> = (0..all.len()).filter(|&i| level_ok(&all[i]) && all[i].title == name).collect();
    if hits.is_empty() {
        // "A > B": B somewhere under A.
        let tail = format!(" > {name}");
        hits = (0..all.len()).filter(|&i| level_ok(&all[i]) && (all[i].path == name || all[i].path.ends_with(&tail))).collect();
    }
    if hits.len() > 1 {
        let at: Vec<_> = hits.iter().map(|&i| format!("{:?} (line {})", all[i].path, all[i].line)).collect();
        bail!("{} headings match {heading:?}: {}; name it as \"Parent > Title\", or edit with old_text", at.len(), at.join(", "));
    }
    let Some(&i) = hits.first() else {
        let have: Vec<_> = all.iter().take(20).map(|s| format!("{} {}", "#".repeat(s.level), s.title)).collect();
        bail!("no heading {heading:?}; headings in this file: {have:?}");
    };
    Ok(all.into_iter().nth(i).unwrap())
}

/// (done, task text, byte offset of the box's mark) for a `- [ ] ...` line.
pub fn task_of(line: &str) -> Option<(bool, &str, usize)> {
    let t = line.trim_start_matches([' ', '\t', '>']);
    let rest = t.strip_prefix(['-', '*', '+']).or_else(|| {
        let digits = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        t[digits..].strip_prefix(['.', ')']).filter(|_| digits > 0)
    })?;
    let item = rest.strip_prefix(' ')?.trim_start_matches(' ');
    let mut chars = item.strip_prefix('[')?.chars();
    let done = match chars.next()? {
        ' ' => false,
        'x' | 'X' => true,
        _ => return None,
    };
    let after = chars.as_str().strip_prefix(']')?;
    if !(after.is_empty() || after.starts_with(char::is_whitespace)) {
        return None;
    }
    Some((done, after.trim(), line.len() - item.len() + 1))
}

fn set_task(text: &mut String, want: &str, done: bool, line: Option<usize>) -> Result<()> {
    let want = want.trim();
    let tasks: Vec<_> = prose_lines(text)
        .into_iter()
        .filter(|(_, n, _)| line.is_none_or(|l| l == *n))
        .filter_map(|(at, n, l)| task_of(l).map(|(_, t, mark)| (at + mark, n, t)))
        .collect();
    let mut hits: Vec<_> = tasks.iter().filter(|t| t.2 == want).collect();
    if hits.is_empty() && !want.is_empty() {
        hits = tasks.iter().filter(|t| t.2.contains(want)).collect();
    }
    match hits[..] {
        [&(at, ..)] => {
            let now = matches!(text.as_bytes()[at], b'x' | b'X');
            if now != done {
                text.replace_range(at..at + 1, if done { "x" } else { " " });
            }
            Ok(())
        }
        [] => bail!("no task {want:?}; list them with orbis_list show: \"tasks\" or read the file"),
        _ => {
            let lines: Vec<_> = hits.iter().map(|t| t.1).collect();
            bail!("task {want:?} matches lines {lines:?}; also pass line")
        }
    }
}

fn edit_section(text: &mut String, heading: &str, new: &str, position: Option<&str>) -> Result<()> {
    let crlf = text.contains("\r\n");
    let eol = if crlf { "\r\n" } else { "\n" };
    let s = find_section(text, heading)?;
    let mut add = with_eol(new, crlf);
    if !add.is_empty() && !add.ends_with('\n') {
        add.push_str(eol);
    }
    let (from, to) = match position.unwrap_or("replace") {
        "before" => (s.start, s.start),
        "after" => (s.end, s.end),
        "replace" => {
            let heads = add.lines().find(|l| !l.trim().is_empty()).and_then(heading_of);
            if heads.is_some_and(|(_, level)| level <= s.level) {
                (s.start, s.end)
            } else {
                // Blank lines under the heading stay unless the new text brings its own.
                let under = &text[s.body..s.end];
                let blank: usize = under.split_inclusive('\n').take_while(|l| l.trim().is_empty()).map(str::len).sum();
                let keep = !(add.starts_with('\n') || add.starts_with("\r\n"));
                (if keep && blank < under.len() { s.body + blank } else { s.body }, s.end)
            }
        }
        p => bail!("position {p:?}: use replace, before or after"),
    };
    if from > 0 && !text[..from].ends_with('\n') && !add.is_empty() {
        add.insert_str(0, eol);
    }
    text.replace_range(from..to, &add);
    Ok(())
}

/// Applies the edits in order. On error `text` may be half-edited: discard it.
pub fn apply_edits(text: &mut String, edits: &[Edit], markdown: bool) -> Result<()> {
    if edits.is_empty() {
        bail!("edits is empty");
    }
    for (i, e) in edits.iter().enumerate() {
        apply_one(text, e, markdown).map_err(|err| anyhow::anyhow!("edit {} of {}: {err}", i + 1, edits.len()))?;
    }
    Ok(())
}

fn apply_one(text: &mut String, e: &Edit, markdown: bool) -> Result<()> {
    let kinds = [e.old_text.is_some(), e.heading.is_some(), e.task.is_some()];
    let [by_text, by_heading, by_task] = kinds;
    if kinds.iter().filter(|k| **k).count() != 1 {
        bail!("give exactly one of old_text, heading or task");
    }
    let stray = (e.replace_all.is_some() && !by_text)
        || (e.position.is_some() && !by_heading)
        || ((e.done.is_some() || e.line.is_some()) && !by_task)
        || (e.new_text.is_some() && by_task);
    if stray {
        bail!("replace_all goes with old_text, position with heading, done and line with task, new_text with old_text or heading");
    }
    if !by_text && !markdown {
        bail!("heading and task only work in Markdown files; use old_text");
    }
    if let Some(task) = &e.task {
        return set_task(text, task, e.done.ok_or_else(|| anyhow::anyhow!("task needs done: true or false"))?, e.line);
    }
    let Some(new_text) = &e.new_text else { bail!("new_text is missing") };
    if let Some(h) = &e.heading {
        return edit_section(text, h, new_text, e.position.as_deref());
    }
    let old = e.old_text.as_deref().unwrap_or_default();
    if old.is_empty() {
        bail!("old_text is empty; use orbis_append to add text");
    }
    let file_crlf = text.contains("\r\n");
    // As given first, then with the other line ending.
    let needle = [old.to_string(), with_eol(old, file_crlf), with_eol(old, !file_crlf)].into_iter().find(|n| text.contains(n.as_str()));
    let Some(needle) = needle else {
        bail!("old_text matched 0 times; read the file again and copy the text exactly");
    };
    let count = text.matches(&needle).count();
    if count > 1 && !e.replace_all.unwrap_or(false) {
        bail!("old_text matched {count} times; add surrounding text to make it unique, or set replace_all");
    }
    let crlf = if needle.contains('\n') { needle.contains("\r\n") } else { file_crlf };
    *text = text.replace(&needle, &with_eol(new_text, crlf));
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

pub fn append(text: &mut String, content: &str, heading: Option<&str>) -> Result<()> {
    let crlf = text.contains("\r\n");
    let at = match heading {
        Some(h) => find_section(text, h)?.end,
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
        let mut inline = "# Setup\n```npm i``` installs it.\n\n# Journal\nyears\n".to_string();
        apply_edits(&mut inline, &[Edit { heading: Some("Setup".into()), new_text: Some("Use pnpm.".into()), ..Default::default() }], true).unwrap();
        assert!(inline.contains("# Journal\nyears"), "{inline}");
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
