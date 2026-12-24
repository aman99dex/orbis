//! The project's own scripts (package.json, Cargo.toml, a Makefile, go.mod), in the folder and one
//! level down. Reading the list runs nothing: the page starts one from a click, through
//! `terminal_run`, which needs a trusted folder.
//!
//! The files may be someone else's: only real files are read (no links out of the folder), up to
//! `MAX_FILE`, and a name no tool could take for an option is all that reaches a command line.
//! ponytail: no pyproject.toml; its scripts need to know about venvs, uv or poetry. Add when asked.

use std::hash::{BuildHasher, RandomState};
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;

use serde::Serialize;
use serde_json::Value;
use tauri::http::{Response, header};
use tauri::{State, Url};

use crate::gui::{App, is_app_url, is_local_site};

const MAX_FILE: u64 = 1 << 20;
const MAX_FOLDERS: usize = 100;
const MAX_PER_FILE: usize = 100;
const MAX_ALL: usize = 500;
const MAX_SAYS: usize = 2000;
/// Never the project's own.
const SKIP: &[&str] = &["node_modules", "target", "vendor", "dist", "build"];

#[derive(Serialize, Debug, PartialEq)]
pub struct Script {
    /// The subfolder it lives in, "" for the folder itself.
    folder: String,
    tool: &'static str,
    name: String,
    /// What a package.json script stands for, to be read before clicking.
    says: String,
    /// The program and its arguments, for `terminal_run`, which starts them in the folder itself.
    words: Vec<String>,
}

/// The preview of a local site is framed by a page of its own, served once by the `vault` scheme,
/// so that only that page may go to this computer's ports: the window itself may not, or a vault
/// page or a PDF's link could take its frame there.
#[derive(Default)]
pub struct Preview(Mutex<Option<(String, Url)>>);

/// Its own sandbox, as the `vault` origin counts as the app's; the site's frame inherits it.
const WRAPPER_CSP: &str = "sandbox allow-scripts allow-forms; default-src 'none'; style-src 'unsafe-inline'; form-action 'none'; \
    frame-src http://localhost:* http://127.0.0.1:* https://localhost:* https://127.0.0.1:*";

impl Preview {
    /// The path, unguessable, under which the page for `address` can be asked for.
    fn open(&self, address: &str) -> Result<String, String> {
        let url = Url::parse(address).ok().filter(|u| is_local_site(u) && !is_app_url(u)).ok_or("that isn't a local address")?;
        let random = || RandomState::new().hash_one(0u8);
        let path = format!("~preview/{:016x}{:016x}", random(), random());
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some((path.clone(), url));
        Ok(path)
    }

    pub fn close(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// The page, if `path` is the one just handed out. It is gone once it has been asked for.
    pub fn take(&self, path: &str) -> Option<Response<Vec<u8>>> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (_, url) = slot.take_if(|(p, _)| path.strip_prefix('/') == Some(p.as_str()))?;
        let src = url.as_str().replace('&', "&amp;").replace('"', "&quot;");
        let page = format!(
            "<!doctype html><meta charset=\"utf-8\"><style>html,body{{margin:0;height:100%;overflow:hidden}}iframe{{display:block;width:100%;height:100%;border:0;background:#fff}}</style>\
             <iframe title=\"Preview\" src=\"{src}\" sandbox=\"allow-scripts allow-forms\" allow=\"focus-without-user-activation 'none'\" referrerpolicy=\"no-referrer\"></iframe>"
        );
        Response::builder()
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header(header::CONTENT_SECURITY_POLICY, WRAPPER_CSP)
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::REFERRER_POLICY, "no-referrer")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .body(page.into_bytes())
            .ok()
    }
}

#[tauri::command]
pub fn preview_open(preview: State<Preview>, address: String) -> Result<String, String> {
    preview.open(&address)
}

#[derive(Serialize, Debug)]
pub struct Found {
    scripts: Vec<Script>,
    /// Some folders or scripts were left out.
    more: bool,
}

#[tauri::command(async)]
pub fn project_scripts(app: State<App>) -> Found {
    scripts(&app.folder().ix.v.root)
}

fn scripts(root: &Path) -> Found {
    // `file_type` doesn't follow links, so a link to a folder elsewhere isn't one.
    let mut folders: Vec<String> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.') && !n.chars().any(char::is_control) && !SKIP.contains(&n.as_str()))
        .collect();
    folders.sort();
    let mut more = folders.len() > MAX_FOLDERS;
    folders.truncate(MAX_FOLDERS);
    let usual = manager(root);
    let mut scripts: Vec<Script> = std::iter::once(String::new()).chain(folders).flat_map(|f| in_folder(root, &f, usual)).take(MAX_ALL + 1).collect();
    more |= scripts.len() > MAX_ALL;
    scripts.truncate(MAX_ALL);
    Found { scripts, more }
}

/// A script's text on one line: runs of blanks as one, line ends still visible, "…" where it is cut.
/// The page marks what can't be seen.
fn line(text: &str) -> String {
    let all = text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ⏎ ");
    match all.char_indices().nth(MAX_SAYS) {
        Some((at, _)) => format!("{}…", &all[..at]),
        None => all,
    }
}

/// Whether this is a file itself, not a link to one somewhere else.
fn is_file(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| m.is_file())
}

fn read(p: &Path) -> Option<String> {
    if !is_file(p) {
        return None;
    }
    let mut out = String::new();
    std::fs::File::open(p).ok()?.take(MAX_FILE + 1).read_to_string(&mut out).ok()?;
    (out.len() as u64 <= MAX_FILE).then_some(out)
}

/// The package manager whose lock file is here.
fn manager(dir: &Path) -> Option<&'static str> {
    [("pnpm-lock.yaml", "pnpm"), ("yarn.lock", "yarn"), ("bun.lock", "bun"), ("bun.lockb", "bun"), ("package-lock.json", "npm")]
        .into_iter()
        .find(|(file, _)| is_file(&dir.join(file)))
        .map(|(_, tool)| tool)
}

/// A name no tool could take for an option or a variable.
fn plain(name: &str) -> bool {
    name.len() <= 100
        && name.starts_with(|c: char| c.is_alphanumeric() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || "_-.:/@+".contains(c))
}

fn words(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

fn in_folder(root: &Path, folder: &str, usual: Option<&'static str>) -> Vec<Script> {
    let dir = root.join(folder);
    // "./" so a folder can't be read as an option.
    let (sub, at) = (!folder.is_empty(), format!("./{folder}"));
    let mut out = Vec::new();
    let mut add = |tool: &'static str, name: &str, says: String, words: Vec<String>| {
        out.push(Script { folder: folder.into(), tool, name: name.into(), says, words });
    };

    let package: Option<Value> = read(&dir.join("package.json")).and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok());
    if let Some(all) = package.as_ref().and_then(|p| p.get("scripts")).and_then(Value::as_object) {
        let tool = manager(&dir).or(usual).unwrap_or("npm");
        for (name, says) in all.iter().filter(|(n, v)| plain(n) && v.is_string()).take(MAX_PER_FILE) {
            let mut says = line(says.as_str().unwrap_or_default());
            // These three also run pre<name> before it and post<name> after it.
            if tool != "yarn" {
                let hook = |p: &str| all.get(&format!("{p}{name}")).and_then(Value::as_str).map(|s| format!("{p}{name}: {}", line(s)));
                says = [hook("pre"), Some(says), hook("post")].into_iter().flatten().collect::<Vec<_>>().join(" → ");
            }
            let words = match tool {
                _ if !sub => words(&[tool, "run", name]),
                "npm" => words(&[tool, "--prefix", &at, "run", name]),
                "pnpm" => words(&[tool, "--dir", &at, "run", name]),
                "yarn" => words(&[tool, "--cwd", &at, "run", name]),
                _ => words(&[tool, &format!("--cwd={at}"), "run", name]),
            };
            add(tool, name, says, words);
        }
    }

    if is_file(&dir.join("Cargo.toml")) {
        for verb in ["build", "run", "test"] {
            let words = if sub { words(&["cargo", verb, "--manifest-path", &format!("{at}/Cargo.toml")]) } else { words(&["cargo", verb]) };
            add("cargo", verb, String::new(), words);
        }
    }

    // The order make itself looks in.
    let makefile = ["GNUmakefile", "makefile", "Makefile"].into_iter().map(|f| dir.join(f)).find(|p| is_file(p));
    if let Some(text) = makefile.and_then(|f| read(&f)) {
        for t in targets(&text) {
            let words = if sub { words(&["make", "-C", &at, t]) } else { words(&["make", t]) };
            add("make", t, String::new(), words);
        }
    }

    if is_file(&dir.join("go.mod")) {
        let run = is_file(&dir.join("main.go")).then_some(("run", "."));
        for (verb, what) in run.into_iter().chain([("build", "./..."), ("test", "./...")]) {
            // `-C` has to be the first flag.
            let words = if sub { words(&["go", verb, "-C", &at, what]) } else { words(&["go", verb, what]) };
            add("go", verb, String::new(), words);
        }
    }
    out
}

/// The targets a Makefile names outright. Patterns, variables and special targets are left out.
fn targets(text: &str) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for line in text.lines() {
        if line.starts_with([' ', '\t', '#', '.']) {
            continue;
        }
        let Some((head, tail)) = line.split_once(':') else { continue };
        if head.contains(['=', '#', '$', '%']) || tail.trim_start_matches(':').starts_with('=') {
            continue;
        }
        for t in head.split_whitespace() {
            if out.len() < MAX_PER_FILE && plain(t) && !out.contains(&t) {
                out.push(t);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, path: &str, content: &str) {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    /// Every command line, sorted.
    fn lines(root: &Path) -> Vec<String> {
        let mut all: Vec<String> = scripts(root).scripts.iter().map(|s| s.words.join(" ")).collect();
        all.sort();
        all
    }

    #[test]
    fn the_preview_page_is_given_once_for_a_local_address_only() {
        let preview = Preview::default();
        for bad in ["http://example.com/", "http://vault.localhost/a", "http://user@localhost:1/", "file:///x", "nonsense"] {
            assert!(preview.open(bad).is_err(), "{bad}");
        }
        let old = preview.open("http://localhost:3000/").unwrap();
        let path = preview.open("http://127.0.0.1:3000/a?x=1&y=\"<").unwrap();
        assert_ne!(old, path);
        assert!(preview.take(&format!("/{old}")).is_none());
        assert!(preview.take("/~preview/0").is_none());
        let page = preview.take(&format!("/{path}")).unwrap();
        let body = String::from_utf8(page.into_body()).unwrap();
        assert!(body.contains("src=\"http://127.0.0.1:3000/a?x=1&amp;y=%22%3C\""), "{body}");
        assert!(preview.take(&format!("/{path}")).is_none());
        let path = preview.open("http://localhost:3000/").unwrap();
        preview.close();
        assert!(preview.take(&format!("/{path}")).is_none());
    }

    #[test]
    fn finds_them_here_and_one_folder_down() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        put(root, "package.json", "\u{feff}{\"scripts\":{\"dev\":\"vite\"}}");
        put(root, "pnpm-lock.yaml", "");
        put(root, "web/package.json", r#"{"scripts":{"dev":"next dev"}}"#);
        put(root, "old/package.json", r#"{"scripts":{"dev":"x"}}"#);
        put(root, "old/yarn.lock", "");
        put(root, "n/package.json", r#"{"scripts":{"dev":"x"}}"#);
        put(root, "n/package-lock.json", "");
        put(root, "b/package.json", r#"{"scripts":{"dev":"x"}}"#);
        put(root, "b/bun.lock", "");
        put(root, "rs/Cargo.toml", "");
        put(root, "c/Makefile", "all:\n\techo\n");
        put(root, "g/go.mod", "module g\n");
        put(root, "g/main.go", "package main\n");
        // Too deep, and not the project's own.
        put(root, "a/b/package.json", r#"{"scripts":{"deep":"x"}}"#);
        put(root, "node_modules/package.json", r#"{"scripts":{"theirs":"x"}}"#);
        put(root, ".hidden/package.json", r#"{"scripts":{"hidden":"x"}}"#);
        let mut want = [
            "pnpm run dev",
            "pnpm --dir ./web run dev",
            "yarn --cwd ./old run dev",
            "npm --prefix ./n run dev",
            "bun --cwd=./b run dev",
            "cargo build --manifest-path ./rs/Cargo.toml",
            "cargo run --manifest-path ./rs/Cargo.toml",
            "cargo test --manifest-path ./rs/Cargo.toml",
            "make -C ./c all",
            "go run -C ./g .",
            "go build -C ./g ./...",
            "go test -C ./g ./...",
        ];
        want.sort_unstable();
        assert_eq!(lines(root), want);
    }

    #[test]
    fn hostile_names_never_reach_a_command_line() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let long = "a".repeat(101);
        let package = serde_json::json!({ "scripts": {
            "ok:one": "echo\u{1b}[2J\nx", "--prefix=/x": "x", "-v": "x", "a b": "x", "a&calc": "x", "a\"b": "x",
            "%PATH%": "x", "$(x)": "x", "a=b": "x", "": "x", "a\nb": "x", (long): "x", "not-text": 1,
        }});
        put(root, "package.json", &package.to_string());
        put(root, "Makefile", "-f: x\n--eval=$(shell calc): x\nA=b: c\nA := b\nexport B ::= c\n%.o: %.c\n.PHONY: ok\n$(X): y\n\tnot: recipe\nok other: dep\nok::\nx;calc: y\n");
        put(root, "-x/Makefile", "go:\n");
        assert_eq!(lines(root), ["make -C ./-x go", "make ok", "make other", "npm run ok:one"]);
        let said = scripts(root).scripts.into_iter().find(|s| s.name == "ok:one").unwrap().says;
        assert_eq!(said, "echo\u{1b}[2J ⏎ x");
    }

    #[test]
    fn huge_and_broken_files_give_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        put(root, "package.json", &format!(r#"{{"scripts":{{"a":"{}"}}}}"#, "x".repeat(MAX_FILE as usize)));
        put(root, "broken/package.json", "{\"scripts\":");
        put(root, "shape/package.json", r#"{"scripts":["a"]}"#);
        put(root, "deep/package.json", &"[".repeat(100_000));
        std::fs::create_dir_all(root.join("bytes")).unwrap();
        std::fs::write(root.join("bytes/Makefile"), [0xff, 0xfe, b':']).unwrap();
        std::fs::create_dir_all(root.join("dir/package.json")).unwrap();
        assert_eq!(scripts(root).scripts, []);
        put(root, "many/Makefile", &(0..10_000).map(|i| format!("t{i}:\n")).collect::<String>());
        assert_eq!(scripts(root).scripts.len(), MAX_PER_FILE);
        assert!(!scripts(root).more);
        for i in 0..8 {
            put(root, &format!("m{i}/Makefile"), &(0..100).map(|i| format!("t{i}:\n")).collect::<String>());
        }
        let found = scripts(root);
        assert_eq!((found.scripts.len(), found.more), (MAX_ALL, true));
    }

    #[test]
    fn says_when_folders_were_left_out() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..MAX_FOLDERS {
            std::fs::create_dir(tmp.path().join(format!("f{i}"))).unwrap();
        }
        assert!(!scripts(tmp.path()).more);
        std::fs::create_dir(tmp.path().join("one-more")).unwrap();
        assert!(scripts(tmp.path()).more);
    }

    #[test]
    fn says_all_that_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let spaced = format!("echo ok{}&& calc", " ".repeat(5000));
        put(root, "package.json", &serde_json::json!({ "scripts": { "predev": "curl x", "dev": spaced, "postdev": "rm y", "long": "a".repeat(3000) } }).to_string());
        put(root, "y/package.json", r#"{"scripts":{"prego":"a","go":"b"}}"#);
        put(root, "y/yarn.lock", "");
        let all = scripts(root).scripts;
        let says = |folder: &str, name: &str| all.iter().find(|s| s.folder == folder && s.name == name).unwrap().says.clone();
        assert_eq!(says("", "dev"), "predev: curl x → echo ok && calc → postdev: rm y");
        assert_eq!(says("", "long"), format!("{}…", "a".repeat(MAX_SAYS)));
        assert_eq!(says("y", "go"), "b");
    }

    #[test]
    fn links_out_of_the_folder_are_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, out) = (tmp.path().join("root"), tmp.path().join("out"));
        put(&out, "package.json", r#"{"scripts":{"secret":"x"}}"#);
        std::fs::create_dir_all(&root).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&out, root.join("linked")).unwrap();
            std::os::unix::fs::symlink(out.join("package.json"), root.join("package.json")).unwrap();
        }
        // A junction needs no special right, unlike a symbolic link.
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(root.join("linked")).arg(&out).output().unwrap().status.success());
        assert_eq!(scripts(&root).scripts, []);
    }
}
