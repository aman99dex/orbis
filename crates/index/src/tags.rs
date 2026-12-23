//! `#tags` written in a note's text, as Obsidian reads them: `#a`, `#a/b`, never in code.

pub(crate) fn inline(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut fenced = false;
    for line in body.lines() {
        let start = line.trim_start();
        // ```x``` on one line is inline code, not the start of a block.
        if start.strip_prefix("```").is_some_and(|rest| fenced || !rest.trim_start_matches('`').contains('`')) || start.starts_with("~~~") {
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
