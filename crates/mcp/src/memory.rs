//! Optional bridge to Agentic Memory: its CLI, or its HTTP server.

use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail};
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct Memory {
    mode: Mode,
}

#[derive(Debug, Clone, PartialEq)]
enum Mode {
    Server { url: String, key: String, user: String },
    /// argv prefix, e.g. ["agentic-memory"]
    Local(Vec<String>),
}

/// The first run may download an embedding model, hence the long timeout.
const CLI_TIMEOUT: Duration = Duration::from_secs(120);

impl Memory {
    /// None when Agentic Memory isn't set up.
    ///
    /// `MEMORY_URL` (+ `MEMORY_API_KEY`/`API_KEY`, `MEMORY_USER_ID`) → server mode;
    /// `ORBIS_MEMORY_CMD` or `agentic-memory` on PATH → local mode.
    pub fn from_env() -> Option<Self> {
        Self::from_vars(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
    }

    fn from_vars(var: impl Fn(&str) -> Option<String>) -> Option<Self> {
        if let Some(url) = var("MEMORY_URL") {
            let key = var("MEMORY_API_KEY").or_else(|| var("API_KEY")).unwrap_or_default();
            // Same variable and default as Agentic Memory itself, so both name the same user.
            let user = var("MEMORY_USER_ID").or_else(|| var("MEMORY_USER")).unwrap_or_else(|| "me".into());
            return Some(Self { mode: Mode::Server { url: url.trim_end_matches('/').into(), key, user } });
        }
        let argv = var("ORBIS_MEMORY_CMD").map(|c| split_command(&c)).unwrap_or_default();
        if !argv.is_empty() {
            return Some(Self { mode: Mode::Local(argv) });
        }
        look_path("agentic-memory").map(|p| Self { mode: Mode::Local(vec![p]) })
    }

    /// "local" or "server"
    pub fn mode(&self) -> &'static str {
        match self.mode {
            Mode::Server { .. } => "server",
            Mode::Local(_) => "local",
        }
    }

    /// Searches memories. `project` is a folder in local mode or a namespace in
    /// server mode; empty searches every project. `fast` skips the memory service's
    /// LLM query rewrite: ~2 s quicker, but past-session summaries are not searched.
    /// `budget` (server mode) 0 → 1500 tokens.
    pub fn recall(&self, query: &str, project: &str, budget: u32, fast: bool) -> Result<String> {
        match &self.mode {
            Mode::Local(cmd) => {
                let mut args = vec!["recall", query, "--project", project];
                if fast {
                    args.push("--no-rewrite");
                }
                run(cmd, &args)
            }
            Mode::Server { user, .. } => {
                let budget = if budget == 0 { 1500 } else { budget };
                self.post("/memories:search", json!({"user_id": user, "query": query, "budget": budget, "rewrite": !fast}), project)
            }
        }
    }

    /// What a new session would be told: profile, project brief, recent sessions.
    pub fn context(&self, project: &str) -> Result<String> {
        match &self.mode {
            Mode::Local(cmd) => run(cmd, &["context", "--project", project]),
            Mode::Server { user, .. } => self.post("/memories:context", json!({"user_id": user, "budget": 1200}), project),
        }
    }

    fn post(&self, route: &str, mut body: Value, project: &str) -> Result<String> {
        let Mode::Server { url, key, .. } = &self.mode else { bail!("not in server mode") };
        if !project.is_empty() {
            body["namespace"] = project.into();
        }
        let agent: ureq::Agent =
            ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).http_status_as_error(false).build().into();
        let mut resp = agent
            .post(format!("{url}{route}"))
            .header("X-API-Key", key)
            .send_json(&body)
            .map_err(|e| anyhow!("memory service unreachable at {url}: {e}"))?;
        let status = resp.status();
        let text = resp.body_mut().with_config().limit(1 << 20).read_to_string().context("reading the memory service's reply")?;
        if status != 200 {
            bail!("memory service returned {status}: {}", text.trim());
        }
        let out: Value = serde_json::from_str(&text).context("memory service sent unexpected JSON")?;
        Ok(or_nothing(out["text"].as_str().unwrap_or_default()))
    }
}

/// Runs the local CLI.
fn run(argv: &[String], args: &[&str]) -> Result<String> {
    let what = format!("agentic-memory {}", args[0]);
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .args(args)
        // Python on Windows writes pipes in the ANSI code page unless told otherwise.
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        // stdin is the MCP channel; the child must not read from it.
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: the GUI must not flash a console
    }
    let mut child = cmd.spawn().with_context(|| format!("{what} failed to start"))?;
    let stdout = drain(child.stdout.take().unwrap());
    let stderr = drain(child.stderr.take().unwrap());
    let deadline = Instant::now() + CLI_TIMEOUT;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{what} timed out after {} s", CLI_TIMEOUT.as_secs());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    // A grandchild can keep the pipes open after the CLI exits; don't hang on it.
    let take = |r: mpsc::Receiver<Vec<u8>>| String::from_utf8_lossy(&r.recv_timeout(Duration::from_secs(5)).unwrap_or_default()).into_owned();
    if !status.success() {
        let err = take(stderr);
        let chars: Vec<char> = err.trim().chars().collect();
        let tail: String = chars[chars.len().saturating_sub(600)..].iter().collect();
        bail!("{what} failed: {status}: {}{tail}", if chars.len() > 600 { "…" } else { "" });
    }
    // Older agentic-memory builds wrote CRLF on Windows, which doubled every line.
    Ok(or_nothing(take(stdout).replace("\r\n", "\n").trim()))
}

fn drain(mut pipe: impl std::io::Read + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = pipe.read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    rx
}

fn look_path(name: &str) -> Option<String> {
    let exts: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat"] } else { &[""] };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|d| d.is_absolute()) // "." would be the open folder
        .flat_map(|d| exts.iter().map(move |e| d.join(format!("{name}{e}"))))
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

fn or_nothing(s: &str) -> String {
    match s.trim() {
        "" | "Nothing found." | "Nothing remembered yet." => "Nothing remembered for that yet.".into(),
        _ => s.into(),
    }
}

/// Splits a command line on spaces, keeping "double quoted" parts together.
fn split_command(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut have) = (Vec::new(), String::new(), false, false);
    for c in s.chars() {
        match c {
            '"' => (quoted, have) = (!quoted, true),
            ' ' | '\t' if !quoted => {
                if have {
                    out.push(std::mem::take(&mut cur));
                    have = false;
                }
            }
            _ => {
                cur.push(c);
                have = true;
            }
        }
    }
    if have {
        out.push(cur);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};

    use super::*;

    pub(crate) fn server(url: &str, key: &str) -> Memory {
        Memory { mode: Mode::Server { url: url.into(), key: key.into(), user: "aman".into() } }
    }

    /// Answers `n` requests; returns the URL and the request bodies.
    pub(crate) fn fake_service(n: usize) -> (String, mpsc::Receiver<(String, Value)>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for s in l.incoming().take(n) {
                let mut r = BufReader::new(s.unwrap());
                let (mut head, mut len) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                    head += &line;
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let ok = head.to_ascii_lowercase().contains("x-api-key: k\r\n");
                let (status, out) = if ok {
                    ("200 OK", r#"{"text":"Aman prefers Rust."}"#)
                } else {
                    ("401 Unauthorized", "bad or missing X-API-Key")
                };
                tx.send((head.lines().next().unwrap().into(), serde_json::from_slice(&body).unwrap())).unwrap();
                write!(r.get_mut(), "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len()).unwrap();
            }
        });
        (url, rx)
    }

    #[test]
    fn server_mode() {
        let (url, got) = fake_service(3);
        let mem = server(&url, "k");
        assert_eq!(mem.recall("lang", "orbis", 0, false).unwrap(), "Aman prefers Rust.");
        let (line, body) = got.recv().unwrap();
        assert!(line.starts_with("POST /memories:search "), "{line}");
        assert_eq!(body, json!({"user_id": "aman", "query": "lang", "budget": 1500, "rewrite": true, "namespace": "orbis"}));
        mem.context("").unwrap();
        assert_eq!(got.recv().unwrap().1, json!({"user_id": "aman", "budget": 1200}));
        let err = server(&url, "wrong").recall("x", "", 0, true).unwrap_err().to_string();
        assert!(err.contains("401") && err.contains("X-API-Key"), "{err}");
    }

    #[test]
    fn local_mode() {
        let argv = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (echo, fail) = if cfg!(windows) {
            (argv(&["cmd", "/c", "echo"]), argv(&["cmd", "/c", "echo boom 1>&2 & exit 3 &"]))
        } else {
            (argv(&["echo"]), argv(&["sh", "-c", "echo boom >&2; exit 3"]))
        };
        let mem = Memory { mode: Mode::Local(echo) };
        assert_eq!(mem.mode(), "local");
        assert_eq!(mem.recall("q", "p", 0, true).unwrap(), "recall q --project p --no-rewrite");
        let err = Memory { mode: Mode::Local(fail) }.context("").unwrap_err().to_string();
        assert!(err.contains("boom") && err.contains("agentic-memory context failed"), "{err}");
    }

    #[test]
    fn from_vars() {
        let env = |pairs: &'static [(&str, &str)]| move |k: &str| pairs.iter().find(|p| p.0 == k).map(|p| p.1.to_string());
        let m = Memory::from_vars(env(&[("ORBIS_MEMORY_CMD", r#"uv run --directory "C:\My Projects\AM" agentic-memory"#)])).unwrap();
        assert_eq!(m.mode, Mode::Local(["uv", "run", "--directory", r"C:\My Projects\AM", "agentic-memory"].map(String::from).to_vec()));
        let m = Memory::from_vars(env(&[("MEMORY_URL", "http://127.0.0.1:8000/"), ("API_KEY", "a")])).unwrap();
        assert_eq!(m.mode, Mode::Server { url: "http://127.0.0.1:8000".into(), key: "a".into(), user: "me".into() });
    }
}
