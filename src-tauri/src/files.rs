//! The `vault` scheme: serves vault files to the webview. Everything here is untrusted
//! content, so whatever can run script is sandboxed into an opaque origin.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};

use orbis_vault::Vault;
use tauri::http::{Method, Request, Response, StatusCode, header};

/// A range reply is cut to this; players and viewers ask for the rest.
const MAX_CHUNK: u64 = 8 << 20;

const SANDBOX: &str = "sandbox allow-scripts allow-popups allow-forms allow-modals";

/// Added when the person blocks external loads: nothing from outside the folder.
const LOCAL_ONLY: &str = "; default-src vault: http://vault.localhost data: blob: 'unsafe-inline' 'unsafe-eval'; form-action vault: http://vault.localhost";

static BLOCK_EXTERNAL: AtomicBool = AtomicBool::new(false);

pub fn block_external(on: bool) {
    BLOCK_EXTERNAL.store(on, Ordering::Relaxed);
}

fn csp() -> String {
    format!("{SANDBOX}{}", if BLOCK_EXTERNAL.load(Ordering::Relaxed) { LOCAL_ONLY } else { "" })
}

pub fn mime(path: &str) -> &'static str {
    let ext = path.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase());
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "svg" => "image/svg+xml",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "excalidraw" => "application/json",
        "csv" => "text/csv; charset=utf-8",
        // XML is deliberately plain text: XHTML inside it would run script.
        "md" | "markdown" | "txt" | "log" | "xml" | "yaml" | "yml" | "toml" | "tsv" | "ts" | "tsx" | "jsx" | "py"
        | "go" | "rs" | "sql" => "text/plain; charset=utf-8",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => "application/octet-stream",
    }
}

/// Percent-decodes a URL path; None if it is malformed or not UTF-8.
fn decode(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let mut hex = || char::from(bytes.next()?).to_digit(16);
        out.push((hex()? * 16 + hex()?) as u8);
    }
    String::from_utf8(out).ok()
}

#[derive(Debug, PartialEq)]
enum Span {
    /// No usable Range header: send the whole file.
    Full,
    /// Inclusive byte positions.
    Part(u64, u64),
    Unsatisfiable,
}

/// One `bytes=` range. Malformed or multiple ranges are ignored, as HTTP allows.
fn range(header: Option<&str>, len: u64) -> Span {
    let Some((a, b)) = header.and_then(|h| h.strip_prefix("bytes=")).and_then(|r| r.split_once('-')) else {
        return Span::Full;
    };
    let num = |s: &str| s.trim().parse::<u64>().ok();
    let (start, end) = match (a.trim().is_empty(), num(a), num(b)) {
        // "-n": the last n bytes.
        (true, _, Some(n)) if n > 0 && len > 0 => (len.saturating_sub(n), len - 1),
        (true, _, Some(_)) => return Span::Unsatisfiable,
        (false, Some(s), e) if e.is_some() || b.trim().is_empty() => {
            if e.is_some_and(|e| e < s) {
                return Span::Full;
            }
            if s >= len {
                return Span::Unsatisfiable;
            }
            (s, e.unwrap_or(len - 1).min(len - 1))
        }
        _ => return Span::Full,
    };
    Span::Part(start, end.min(start + MAX_CHUNK - 1))
}

fn status(code: StatusCode) -> Response<Vec<u8>> {
    let mut r = Response::new(code.canonical_reason().unwrap_or_default().as_bytes().to_vec());
    *r.status_mut() = code;
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, header::HeaderValue::from_static("text/plain"));
    h.insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, header::HeaderValue::from_static("nosniff"));
    r
}

/// `app_origin` is the only origin allowed to read responses with fetch.
pub fn serve(v: &Vault, req: &Request<Vec<u8>>, app_origin: &str) -> Response<Vec<u8>> {
    let from_app = req.headers().get(header::ORIGIN).is_some_and(|o| o == app_origin);
    let mut res = respond(v, req, from_app);
    // Errors too, so the app's own fetch sees a 404 and not a network failure.
    if from_app && let Ok(origin) = app_origin.parse() {
        let h = res.headers_mut();
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        let expose = header::HeaderValue::from_static("accept-ranges, content-length, content-range");
        h.insert(header::ACCESS_CONTROL_EXPOSE_HEADERS, expose);
    }
    res
}

fn respond(v: &Vault, req: &Request<Vec<u8>>, from_app: bool) -> Response<Vec<u8>> {
    // PDF.js asks before sending a Range header cross-origin.
    if req.method() == Method::OPTIONS && from_app {
        let mut r = status(StatusCode::NO_CONTENT);
        r.body_mut().clear();
        let h = r.headers_mut();
        h.insert(header::ACCESS_CONTROL_ALLOW_METHODS, header::HeaderValue::from_static("GET, HEAD"));
        h.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, header::HeaderValue::from_static("range"));
        return r;
    }
    if req.method() != Method::GET && req.method() != Method::HEAD {
        return status(StatusCode::METHOD_NOT_ALLOWED);
    }
    let path = req.uri().path();
    let Some(rel) = decode(path.strip_prefix('/').unwrap_or(path)) else { return status(StatusCode::BAD_REQUEST) };
    let Ok(abs) = v.resolve(&rel) else { return status(StatusCode::BAD_REQUEST) };
    let Ok(mut file) = File::open(&abs) else { return status(StatusCode::NOT_FOUND) };
    let Some(len) = file.metadata().ok().filter(|m| m.is_file()).map(|m| m.len()) else {
        return status(StatusCode::NOT_FOUND);
    };
    let kind = mime(&rel);
    let mut res = Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    // Everything but PDF (the built-in viewer won't run sandboxed): no file may
    // become a document with the vault's own origin, which Tauri treats as local.
    if kind != "application/pdf" {
        res = res.header(header::CONTENT_SECURITY_POLICY, csp());
    }
    let asked = req.headers().get(header::RANGE).and_then(|h| h.to_str().ok());
    let (start, count) = match range(asked, len) {
        Span::Full => (0, len),
        Span::Part(a, b) => {
            res = res.status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, format!("bytes {a}-{b}/{len}"));
            (a, b - a + 1)
        }
        Span::Unsatisfiable => {
            let mut r = status(StatusCode::RANGE_NOT_SATISFIABLE);
            if let Ok(value) = format!("bytes */{len}").parse() {
                r.headers_mut().insert(header::CONTENT_RANGE, value);
            }
            return r;
        }
    };
    res = res.header(header::CONTENT_LENGTH, count);
    let mut body = Vec::new();
    if req.method() == Method::GET
        && (file.seek(SeekFrom::Start(start)).is_err() || file.take(count).read_to_end(&mut body).is_err())
    {
        return status(StatusCode::INTERNAL_SERVER_ERROR);
    }
    res.body(body).unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_types() {
        assert_eq!(mime("a/B.HTML"), "text/html; charset=utf-8");
        assert_eq!(mime("x.excalidraw"), "application/json");
        assert_eq!(mime("x.pdf"), "application/pdf");
        assert_eq!(mime("x.xml"), "text/plain; charset=utf-8");
        assert_eq!(mime("x.xhtml"), "application/octet-stream");
        assert_eq!(mime("noext"), "application/octet-stream");
    }

    #[test]
    fn decoding() {
        assert_eq!(decode("notes%2Fa%20b%C3%A9.md").as_deref(), Some("notes/a bé.md"));
        assert_eq!(decode("100%25.txt").as_deref(), Some("100%.txt"));
        for bad in ["%", "%2", "%zz", "%+1", "%ff"] {
            assert_eq!(decode(bad), None, "{bad}");
        }
    }

    #[test]
    fn ranges() {
        assert_eq!(range(None, 10), Span::Full);
        assert_eq!(range(Some("bytes=2-4"), 10), Span::Part(2, 4));
        assert_eq!(range(Some("bytes=2-"), 10), Span::Part(2, 9));
        assert_eq!(range(Some("bytes=2-99"), 10), Span::Part(2, 9));
        assert_eq!(range(Some("bytes=-3"), 10), Span::Part(7, 9));
        assert_eq!(range(Some("bytes=-30"), 10), Span::Part(0, 9));
        assert_eq!(range(Some("bytes=10-"), 10), Span::Unsatisfiable);
        assert_eq!(range(Some("bytes=-0"), 10), Span::Unsatisfiable);
        assert_eq!(range(Some("bytes=0-"), 0), Span::Unsatisfiable);
        assert_eq!(range(Some("bytes=0-"), 3 * MAX_CHUNK), Span::Part(0, MAX_CHUNK - 1));
        for ignored in ["bytes=4-2", "bytes=a-b", "bytes=0-1,3-4", "items=0-1", "bytes=3-x"] {
            assert_eq!(range(Some(ignored), 10), Span::Full, "{ignored}");
        }
    }

    #[test]
    fn serves() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        std::fs::write(v.root.join("pages/a.html"), "0123456789").unwrap();
        let get = |uri: &str, extra: &[(header::HeaderName, &str)]| {
            let mut b = Request::builder().uri(uri);
            for (k, val) in extra {
                b = b.header(k, *val);
            }
            serve(&v, &b.body(Vec::new()).unwrap(), "http://tauri.localhost")
        };
        let ok = get("vault://localhost/pages%2Fa.html", &[(header::ORIGIN, "null")]);
        assert_eq!((ok.status().as_u16(), ok.body().as_slice()), (200, &b"0123456789"[..]));
        assert_eq!(ok.headers()[header::CONTENT_SECURITY_POLICY], SANDBOX);
        assert!(!ok.headers().contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
        let part = get("vault://localhost/pages%2Fa.html", &[(header::RANGE, "bytes=1-3")]);
        assert_eq!((part.status().as_u16(), part.body().as_slice()), (206, &b"123"[..]));
        assert_eq!(part.headers()[header::CONTENT_RANGE], "bytes 1-3/10");
        assert_eq!(get("vault://localhost/pages%2Fa.html", &[(header::RANGE, "bytes=10-")]).status(), 416);
        assert_eq!(get("vault://localhost/pages%2Fnope.html", &[]).status(), 404);
        // The frontend encodes each segment; a relative link lands on the same shape.
        std::fs::write(v.root.join("pages/my plan.html"), "plan").unwrap();
        let linked = get("vault://localhost/pages/my%20plan.html", &[]);
        assert_eq!((linked.status().as_u16(), linked.body().as_slice()), (200, &b"plan"[..]));
        assert_eq!(linked.headers()[header::CONTENT_SECURITY_POLICY], SANDBOX);
        let app = get("vault://localhost/pages/a.html", &[(header::ORIGIN, "http://tauri.localhost")]);
        assert_eq!(app.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "http://tauri.localhost");
        let missing = get("vault://localhost/no.md", &[(header::ORIGIN, "http://tauri.localhost")]);
        assert!(missing.headers().contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
        let foreign = get("vault://localhost/no.md", &[(header::ORIGIN, "null")]);
        assert!(!foreign.headers().contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
        assert_eq!(get("vault://localhost/pages", &[]).status(), 404);
        block_external(true);
        let shut = get("vault://localhost/pages/a.html", &[]);
        assert!(shut.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap().starts_with(&format!("{SANDBOX}; default-src vault:")));
        block_external(false);
        for bad in ["..%2Fsecret", ".orbis%2Findex.db", "%2Fetc%2Fpasswd", "%zz"] {
            assert_eq!(get(&format!("vault://localhost/{bad}"), &[]).status(), 400, "{bad}");
        }
    }
}
