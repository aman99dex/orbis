//! `#tags` written in a note's text, as Obsidian reads them: `#a`, `#a/b`, never in code.

pub(crate) fn inline(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut fenced = false;
    for line in body.lines() {
        let start = line.trim_start();
        if start.starts_with("```") || start.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        // Odd pieces between backticks are inline code.
        for word in line.split('`').step_by(2).flat_map(str::split_whitespace) {
            let Some(rest) = word.strip_prefix('#') else { continue };
            let tag: String = rest.chars().take_while(|&c| c.is_alphanumeric() || "_-/".contains(c)).collect();
            let tag = tag.trim_end_matches('/');
            // "#1" is a number, not a tag.
            if tag.chars().any(|c| !c.is_ascii_digit() && c != '/') && !out.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
                out.push(tag.to_string());
            }
        }
    }
    out
}
