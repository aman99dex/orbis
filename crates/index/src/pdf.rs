//! The text layer of PDFs (no OCR), so search can find them. A broken or hostile PDF can
//! overflow the stack or never finish, which no `catch_unwind` survives, so the reading
//! happens in a child process (`orbis pdf-text FILE`) that is killed when it takes too long.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Bigger PDFs are listed but their text isn't searched.
const MAX_PDF: u64 = 20 << 20;
const MAX_TEXT: usize = 256 << 10;
const TIMEOUT: Duration = Duration::from_secs(10);

static HELPER: OnceLock<PathBuf> = OnceLock::new();

/// The program that answers `pdf-text FILE`. Without one (tests), PDF text isn't indexed.
pub fn set_pdf_helper(exe: PathBuf) {
    let _ = HELPER.set(exe);
}

/// The child's side: writes the words of the PDF to stdout.
pub fn print_pdf_text(path: &Path) -> anyhow::Result<()> {
    std::io::stdout().write_all(words(&std::fs::read(path)?)?.as_bytes())?;
    Ok(())
}

fn words(pdf: &[u8]) -> anyhow::Result<String> {
    let text = pdf_extract::extract_text_from_mem(pdf)?;
    let mut out = String::new();
    for w in text.split_whitespace() {
        if out.len() + w.len() >= MAX_TEXT {
            break;
        }
        out.push_str(w);
        out.push(' ');
    }
    Ok(out)
}

/// The text of the PDF at `abs`; empty if it has none or can't be read safely.
pub(crate) fn text(abs: &Path) -> String {
    let Some(exe) = HELPER.get() else { return String::new() };
    if !std::fs::metadata(abs).is_ok_and(|m| m.len() <= MAX_PDF) {
        return String::new();
    }
    let mut cmd = Command::new(exe);
    cmd.arg("pdf-text").arg(abs);
    run(cmd, TIMEOUT).unwrap_or_default()
}

/// What the program printed, if it succeeded in time.
fn run(mut cmd: Command, timeout: Duration) -> Option<String> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let out = child.stdout.take()?;
    // Read while waiting, or a full pipe would stall the child.
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.take(MAX_TEXT as u64).read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let text = reader.join().ok()?;
    status?.success().then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_text_layer_and_refuses_junk() {
        let stream = "BT /F1 12 Tf 72 720 Td (Hello zebra) Tj ET";
        let objs = [
            "<</Type/Catalog/Pages 2 0 R>>".to_string(),
            "<</Type/Pages/Kids[3 0 R]/Count 1>>".to_string(),
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>".to_string(),
            format!("<</Length {}>>stream\n{stream}\nendstream", stream.len()),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_string(),
        ];
        let mut pdf = "%PDF-1.4\n".to_string();
        let mut table = String::from("xref\n0 6\n0000000000 65535 f \n");
        for (i, o) in objs.iter().enumerate() {
            table += &format!("{:010} 00000 n \n", pdf.len());
            pdf += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let at = pdf.len();
        pdf += &format!("{table}trailer<</Size 6/Root 1 0 R>>\nstartxref\n{at}\n%%EOF\n");
        assert_eq!(words(pdf.as_bytes()).unwrap().trim(), "Hello zebra");
        assert!(words(b"%PDF-1.4 junk").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_child_that_hangs_or_fails_gives_nothing() {
        let sh = |script: &str| {
            let mut c = Command::new("sh");
            c.args(["-c", script]);
            run(c, Duration::from_millis(500))
        };
        assert_eq!(sh("echo words").as_deref(), Some("words\n"));
        assert_eq!(sh("exec sleep 30"), None);
        assert_eq!(sh("echo half; exit 1"), None);
    }
}
