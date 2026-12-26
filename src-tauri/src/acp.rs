//! The agent panel: Claude Code, spoken to over pipes in the Agent Client Protocol through its
//! adapter, `claude-agent-acp`. Design and the checks behind it: tasks/agent-panel.md.
//!
//! Claude Code writes the files itself, so what keeps a change waiting for the person's yes is how it
//! is started (`locked`) and what is answered here. The page is shown a change and gives back an id
//! and yes or no. The change it shows is worked out here from the file on disk and the words Claude
//! wants to put in it, never from what the adapter shows. Whatever isn't understood is a no, and
//! anything done without asking ends the agent.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use orbis_vault::Vault;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, State};

use crate::agents;
use crate::folders::{self, Folder};
use crate::gui::{self, App, Cmd, text};
use crate::programs::{self, Tree};

/// The adapter that was tested. How Claude is locked down isn't part of the protocol, so another
/// version could ignore it without a word. `acp.svelte.ts` installs this one.
const HELPER: &str = "claude-agent-acp";
const VERSION: &str = "0.119.2";
const PACKAGE: &str = "@agentclientprotocol/claude-agent-acp";

const WRITES: [&str; 2] = ["Edit", "Write"];
/// Tools of Claude's own that change nothing. They get a yes for what is in the folder, and only that.
const READS: [&str; 3] = ["Read", "Glob", "Grep"];
/// Orbis's own, from this program run as its MCP server.
const ORBIS_READS: [&str; 4] = ["mcp__orbis__orbis_search", "mcp__orbis__orbis_read", "mcp__orbis__orbis_list", "mcp__orbis__orbis_neighbors"];
/// These would write at once, with nothing shown first; recall reads what isn't in the folder.
const ORBIS_OTHERS: [&str; 9] = [
    "mcp__orbis__orbis_write", "mcp__orbis__orbis_edit", "mcp__orbis__orbis_append", "mcp__orbis__orbis_update_card", "mcp__orbis__orbis_import",
    "mcp__orbis__orbis_move", "mcp__orbis__orbis_delete", "mcp__orbis__orbis_history", "mcp__orbis__orbis_recall",
];

/// Largest message taken from the adapter.
const MAX_MESSAGE: u64 = 32 << 20;
/// Largest file that can be shown as a change.
const MAX_FILE: usize = 1 << 20;
/// How long each step of starting may take.
const START: Duration = Duration::from_secs(90);
/// How long after Stop the agent is ended.
const STOP: Duration = Duration::from_millis(if cfg!(test) { 700 } else { 10_000 });
/// The protocol's code for "sign in first".
const SIGN_IN: i64 = -32000;

/// The last question's id. One count for all chats: the page still has the questions of ended ones.
static LAST_ASK: AtomicU32 = AtomicU32::new(0);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub enum Out {
    /// For the page.
    Say(Value),
    /// This file was written.
    Changed(String),
}

/// What one Edit or Write would do.
#[derive(Clone, Debug, PartialEq)]
struct Change {
    path: String,
    /// None if there is no such file yet.
    before: Option<Vec<u8>>,
    /// The whole file afterwards, with LF line ends.
    after: String,
    /// The file's line ends change as well, which `before` and `after` don't show.
    ends: bool,
}

/// A question the person hasn't answered.
#[derive(Clone)]
struct Ask {
    /// The adapter's id for the question, and for the tool that waits on it.
    rpc: Value,
    call: String,
    tool: String,
    input: Value,
    options: Value,
    change: Change,
    /// "Always accept in this folder" was on when it was asked.
    auto: bool,
}

/// A tool Claude is using.
#[derive(Default)]
struct Call {
    tool: String,
    /// The file it names, and what was in it.
    file: Option<(String, Option<Vec<u8>>)>,
    /// The question that got a yes.
    allowed: Option<(u32, Change, bool)>,
    done: bool,
}

#[derive(Default)]
struct Talk {
    /// None once it is over.
    say: Option<Sender<Value>>,
    last: u64,
    waiting: HashMap<u64, Sender<Result<Value>>>,
    session: String,
    mode_call: Option<u64>,
    /// It has agreed to ask before every change. Nothing is prompted before that.
    locked: bool,
    /// The prompt being worked on.
    turn: Option<u64>,
    stopping: bool,
    asks: BTreeMap<u32, Ask>,
    calls: HashMap<String, Call>,
    /// Why Orbis ended it; empty if the person did.
    ended: Option<String>,
}

struct Chat {
    folder: Arc<Folder>,
    /// The folders where changes are accepted without asking.
    always: PathBuf,
    tree: Tree,
    out: Box<dyn Fn(Out) + Send + Sync>,
    talk: Mutex<Talk>,
}

/// An error the adapter answered with.
#[derive(Debug)]
struct Refused {
    code: i64,
    text: String,
}
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}
impl std::error::Error for Refused {}

fn refused(e: &Value) -> Refused {
    Refused { code: e["code"].as_i64().unwrap_or_default(), text: short(e["message"].as_str().unwrap_or("it gave no reason")) }
}

fn short(s: &str) -> String {
    s.chars().take(300).collect()
}

impl Chat {
    fn start(mut cmd: Command, folder: Arc<Folder>, always: PathBuf, out: impl Fn(Out) + Send + Sync + 'static) -> Result<Arc<Self>> {
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let (mut child, tree) = Tree::start(&mut cmd)?;
        let mut stdin = child.stdin.take().context("no way to talk to it")?;
        let stdout = child.stdout.take().context("no way to hear it")?;
        let mut stderr = child.stderr.take().context("no way to hear it")?;
        let (say, said) = channel::<Value>();
        let talk = Mutex::new(Talk { say: Some(say), ..Default::default() });
        let chat = Arc::new(Self { folder, always, tree, out: Box::new(out), talk });

        // One that isn't reading blocks its writer, so that has a thread of its own.
        std::thread::spawn(move || {
            for m in said {
                if stdin.write_all(format!("{m}\n").as_bytes()).and_then(|_| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        // Its log has to be read or it stops; the end of it says why it gave up.
        let (logged, log) = channel::<Vec<u8>>();
        std::thread::spawn(move || {
            let (mut tail, mut buf) = (Vec::new(), [0; 4096]);
            while let Ok(n @ 1..) = stderr.read(&mut buf) {
                tail.extend_from_slice(&buf[..n]);
                tail.drain(..tail.len().saturating_sub(buf.len()));
            }
            let _ = logged.send(tail);
        });
        let (ended, all_read) = channel::<()>();
        let me = chat.clone();
        std::thread::spawn(move || {
            let mut r = BufReader::new(stdout);
            loop {
                match read_message(&mut r).and_then(|m| m.map(|m| me.hear(&m)).transpose()) {
                    Ok(Some(())) => {}
                    Ok(None) => break,
                    Err(e) => {
                        me.end(&format!("{e:#}"));
                        break;
                    }
                }
            }
            let _ = ended.send(());
            me.kill(); // nothing more can come from it, so it must not stay behind
        });
        let me = chat.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            // Something it started can hold the pipes open for long, so don't wait for that.
            let soon = Duration::from_millis(500);
            let _ = all_read.recv_timeout(soon);
            me.over(&log.recv_timeout(soon).unwrap_or_default());
            drop(child); // not before `over`: until then its number can't have gone to another program
        });
        Ok(chat)
    }

    /// Agrees on how to talk, starts a session that must ask before every change, and makes sure of it.
    fn open(&self, exe: &Path) -> Result<()> {
        let root = &self.folder.ix.v.root;
        let hello = self.call("initialize", json!({
            "protocolVersion": 1,
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false, "auth": { "terminal": false } },
            "clientInfo": { "name": "orbis", "version": env!("CARGO_PKG_VERSION") },
        }))?;
        let version = hello["agentInfo"]["version"].as_str().unwrap_or_default();
        if version != VERSION || hello["agentInfo"]["name"] != PACKAGE || hello["protocolVersion"] != 1 {
            return Err(Need::Helper.into());
        }
        let mut session = json!({
            "cwd": utf8(root)?,
            "mcpServers": [{ "name": "orbis", "command": utf8(exe)?, "args": ["mcp", "-root", utf8(root)?], "env": [] }],
            "_meta": { "claudeCode": { "options": locked() } },
        });
        // The folder's own settings are left out, and its CLAUDE.md goes with them.
        if !hello["agentCapabilities"]["sessionCapabilities"]["systemPrompt"].is_null() {
            let line = "You are in a panel beside the person's notes in Orbis. If this folder has a CLAUDE.md, read it first. You can't run commands here.";
            session["systemPrompt"] = json!({ "mode": "append", "content": [{ "type": "text", "text": line }] });
        }
        let new = self.call("session/new", session)?;
        let id = new["sessionId"].as_str().context("Claude’s helper started no session")?;
        let modes = new["modes"]["availableModes"].as_array();
        if !modes.is_some_and(|all| all.iter().any(|m| m["id"] == "default")) {
            bail!("Claude Code can’t be told to ask before each change here, so Orbis didn’t start it");
        }
        self.call("session/set_mode", json!({ "sessionId": id, "modeId": "default" }))?;
        lock(&self.talk).session = id.into();
        Ok(())
    }

    /// Sends a request; the answer comes through what it gives back.
    fn request(&self, method: &str, params: Value) -> Result<Receiver<Result<Value>>> {
        let mut t = lock(&self.talk);
        t.last += 1;
        let id = t.last;
        let (tx, rx) = channel();
        // Noted before it is sent, so `hear` knows the answer whenever it comes.
        match method {
            "session/set_mode" => t.mode_call = Some(id),
            "session/prompt" => t.turn = Some(id),
            _ => {}
        }
        t.waiting.insert(id, tx);
        if !t.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })) {
            drop(t);
            bail!("{}", self.why());
        }
        Ok(rx)
    }

    fn call(&self, method: &str, params: Value) -> Result<Value> {
        match self.request(method, params)?.recv_timeout(START) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) => bail!("Claude’s helper didn’t answer"),
            Err(RecvTimeoutError::Disconnected) => bail!("{}", self.why()),
        }
    }

    fn why(&self) -> String {
        lock(&self.talk).ended.clone().filter(|w| !w.is_empty()).unwrap_or_else(|| "Claude was stopped".into())
    }

    fn prompt(&self, words: &str) -> Result<()> {
        let session = {
            let mut t = lock(&self.talk);
            if !t.locked || t.session.is_empty() {
                bail!("Claude isn’t ready");
            }
            if t.turn.is_some() {
                bail!("Claude is still working");
            }
            t.stopping = false;
            t.session.clone()
        };
        self.request("session/prompt", json!({ "sessionId": session, "prompt": [{ "type": "text", "text": words }] })).map(drop)
    }

    /// One message from the adapter. An error is a reason to end it.
    fn hear(&self, m: &Value) -> Result<()> {
        let (id, params) = (&m["id"], &m["params"]);
        match m["method"].as_str() {
            Some("session/request_permission") if !id.is_null() => self.asked(id, params),
            Some("session/update") => return self.update(&params["update"]),
            Some("$/cancel_request") => self.withdraw(|a| a.rpc == params["requestId"]),
            Some(_) if !id.is_null() => {
                lock(&self.talk).send(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "not supported" } }));
            }
            Some(_) => {}
            None => self.answered(id.as_u64(), m),
        }
        Ok(())
    }

    /// The answer to a request of ours.
    fn answered(&self, id: Option<u64>, m: &Value) {
        let Some(id) = id else { return };
        let answer = match m.get("error") {
            Some(e) => Err(refused(e)),
            None => Ok(m["result"].clone()),
        };
        let mut t = lock(&self.talk);
        if t.mode_call == Some(id) && answer.is_ok() {
            t.locked = true;
        }
        let Some(tx) = t.waiting.remove(&id) else { return };
        if t.turn == Some(id) {
            t.turn = None;
            drop(t);
            self.withdraw(|_| true);
            self.settle_all();
            let (why, signin) = match &answer {
                Err(e) if e.code == SIGN_IN => (String::new(), true),
                Err(e) => (format!("Claude couldn’t answer: {e}"), false),
                Ok(r) => (turn_end(r["stopReason"].as_str().unwrap_or_default()).into(), false),
            };
            self.say(json!({ "kind": "turn", "why": why, "signin": signin }));
            if signin {
                self.end(""); // signing in happens elsewhere, and this one wouldn't notice
            }
            return;
        }
        let _ = tx.send(answer.map_err(Into::into));
    }

    fn say(&self, m: Value) {
        (self.out)(Out::Say(m));
    }

    fn update(&self, u: &Value) -> Result<()> {
        match u["sessionUpdate"].as_str().unwrap_or_default() {
            "agent_message_chunk" => {
                if let Some(words) = u["content"]["text"].as_str().filter(|w| !w.is_empty()) {
                    self.say(json!({ "kind": "text", "text": words }));
                }
            }
            "current_mode_update" if u["currentModeId"] != "default" && lock(&self.talk).locked => {
                bail!("Claude Code stopped asking before each change, so Orbis ended it");
            }
            "tool_call" | "tool_call_update" => return self.tool(u),
            _ => {}
        }
        Ok(())
    }

    fn tool(&self, u: &Value) -> Result<()> {
        let id = u["toolCallId"].as_str().unwrap_or_default();
        let v = &self.folder.ix.v;
        let named = u["rawInput"]["file_path"].as_str();
        let (tool, unseen) = {
            let mut t = lock(&self.talk);
            let c = t.calls.entry(id.into()).or_default();
            if let (true, Some(name)) = (c.tool.is_empty(), u["name"].as_str()) {
                c.tool = name.into();
            }
            (c.tool.clone(), c.file.is_none() && !c.done)
        };
        if let Some(path) = named.filter(|_| unseen && WRITES.contains(&&*tool)).and_then(|p| place(v, p).ok()) {
            // Kept now, so that there is something to go back to even if it never asks.
            let keep = || -> Result<_> {
                let _guard = (gui::lock(&self.folder.saves), v.lock()?);
                v.snapshot(&path)?;
                content(v, &path)
            };
            let kept = keep(); // before the talk is locked
            if let (Ok(before), Some(c)) = (kept, lock(&self.talk).calls.get_mut(id)) {
                c.file = Some((path, before));
            }
        }
        match u["status"].as_str() {
            Some("completed") => self.finished(id, &tool, true),
            Some("failed") => self.finished(id, &tool, false),
            _ => {
                self.say(json!({ "kind": "doing", "text": doing(&tool, named.and_then(|p| place(v, p).ok())) }));
                Ok(())
            }
        }
    }

    /// A tool has ended. A change that got a yes is compared with what was shown; one that never asked ends the agent.
    fn finished(&self, id: &str, tool: &str, completed: bool) -> Result<()> {
        let (allowed, file) = {
            let mut t = lock(&self.talk);
            let Some(c) = t.calls.get_mut(id).filter(|c| !c.done) else { return Ok(()) };
            c.done = true;
            (c.allowed.take(), c.file.take())
        };
        if let Some((ask, change, auto)) = allowed {
            self.settle(ask, &change, auto);
            return Ok(());
        }
        if !completed || READS.contains(&tool) || ORBIS_READS.contains(&tool) {
            return Ok(());
        }
        let Some((path, before)) = file else {
            bail!("Claude used {} without asking, so Orbis ended it", if tool.is_empty() { "something" } else { tool });
        };
        self.mark(&path, &before);
        self.wrote(&path);
        bail!("Claude changed {path} without asking, so Orbis ended it. Look at the file: you can keep the change or undo it");
    }

    /// Compares the file with the change that got a yes, and tells the page how it went.
    fn settle(&self, ask: u32, change: &Change, auto: bool) {
        let now = content(&self.folder.ix.v, &change.path);
        let same = matches!(&now, Ok(Some(now)) if plain(now) == plain(change.after.as_bytes()));
        let how = if same {
            "written"
        } else if now.is_ok_and(|now| now == change.before) {
            "failed"
        } else {
            "differs"
        };
        // The bar with Keep and Undo, for what the person hasn't seen as it is.
        let undo = how != "failed" && (auto || how == "differs") && self.mark(&change.path, &change.before);
        self.wrote(&change.path);
        self.say(json!({ "kind": "settled", "id": ask, "how": how, "undo": undo }));
    }

    /// For what got a yes and never said how it went.
    fn settle_all(&self) {
        let left: Vec<_> = lock(&self.talk).calls.values_mut().filter_map(|c| c.allowed.take().inspect(|_| c.done = true)).collect();
        for (ask, change, auto) in left {
            self.settle(ask, &change, auto);
        }
    }

    /// Marks an agent's change, to keep or undo. False if what was there before is no longer the newest version.
    fn mark(&self, path: &str, before: &Option<Vec<u8>>) -> bool {
        let v = &self.folder.ix.v;
        let mark = || -> Result<bool> {
            let _guard = (gui::lock(&self.folder.saves), v.lock()?);
            if let Some(before) = before {
                let newest = v.history(path)?.into_iter().next().context("no version was kept")?;
                if v.version(path, &newest)? != *before {
                    return Ok(false);
                }
            }
            v.mark_agent(path, "claude-code", before.is_none())?;
            Ok(true)
        };
        mark().unwrap_or(false)
    }

    fn wrote(&self, path: &str) {
        gui::reindex(&self.folder, path);
        (self.out)(Out::Changed(path.into()));
    }

    /// Claude asks whether it may use a tool.
    fn asked(&self, rpc: &Value, p: &Value) {
        let (call, options) = (&p["toolCall"], &p["options"]);
        let tool = call["name"].as_str().unwrap_or_default();
        if READS.contains(&tool) && let Err(e) = readable(&self.folder.ix.v, tool, &call["rawInput"]) {
            return self.refuse(rpc, options, tool, &e);
        }
        if READS.contains(&tool) || ORBIS_READS.contains(&tool) {
            let t = lock(&self.talk);
            let yes = if t.turn.is_some() && !t.stopping { "allow_once" } else { "reject_once" };
            return t.reply(rpc, options, yes);
        }
        let change = if WRITES.contains(&tool) {
            change(&self.folder.ix.v, tool, &call["rawInput"])
        } else {
            Err(anyhow::anyhow!("only a change to a file in this folder can be allowed here"))
        };
        let once = options.as_array().is_some_and(|all| all.iter().any(|o| o["kind"] == "allow_once" && o["optionId"].is_string()));
        let change = change.and_then(|c| if once { Ok(c) } else { bail!("it can’t be allowed just once") });
        match change {
            Ok(change) => self.ask(None, Ask {
                rpc: rpc.clone(),
                call: call["toolCallId"].as_str().unwrap_or_default().into(),
                tool: tool.into(),
                input: call["rawInput"].clone(),
                options: options.clone(),
                change,
                auto: folders::is_trusted(&self.always, &self.folder.ix.v.root),
            }),
            Err(e) => self.refuse(rpc, options, tool, &e),
        }
    }

    fn refuse(&self, rpc: &Value, options: &Value, tool: &str, why: &anyhow::Error) {
        // Before the answer: Claude may end the turn at once, and the page hears of that from another thread.
        self.say(json!({ "kind": "note", "text": short(&format!("Orbis said no to {}: {why:#}.", if tool.is_empty() { "a tool" } else { tool })) }));
        lock(&self.talk).reply(rpc, options, "reject_once");
    }

    /// Puts a change to the person, in place of `old` if that one is out of date.
    fn ask(&self, old: Option<u32>, ask: Ask) {
        let mut t = lock(&self.talk);
        if old.is_some_and(|old| t.asks.remove(&old).is_none()) {
            return; // withdrawn meanwhile
        }
        if t.turn.is_none() || t.stopping {
            return t.reply(&ask.rpc, &ask.options, "cancelled");
        }
        let id = LAST_ASK.fetch_add(1, Ordering::Relaxed) + 1;
        let before = ask.change.before.as_deref().map(plain);
        let shown = json!({ "kind": "ask", "id": id, "old": old, "path": ask.change.path, "before": before, "after": ask.change.after, "ends": ask.change.ends, "auto": ask.auto });
        t.asks.insert(id, ask);
        drop(t);
        self.say(shown);
    }

    /// The person's answer to a question. One about a file that has changed since is asked again.
    fn answer(&self, id: u32, yes: bool) -> Result<()> {
        let Some(ask) = lock(&self.talk).asks.get(&id).cloned() else { return Ok(()) }; // withdrawn meanwhile
        let v = &self.folder.ix.v;
        if yes {
            let now = {
                let _guard = (gui::lock(&self.folder.saves), v.lock()?);
                let now = change(v, &ask.tool, &ask.input);
                if now.as_ref().is_ok_and(|now| *now == ask.change) {
                    v.snapshot(&ask.change.path).context("Couldn’t keep the old version, so nothing was accepted")?;
                }
                now
            };
            match now {
                Ok(now) if now == ask.change => {}
                Ok(now) => {
                    let auto = folders::is_trusted(&self.always, &v.root);
                    self.ask(Some(id), Ask { change: now, auto, ..ask });
                    return Ok(());
                }
                Err(e) => {
                    if lock(&self.talk).asks.remove(&id).is_some() {
                        self.say(json!({ "kind": "settled", "id": id, "how": "stale" }));
                        self.refuse(&ask.rpc, &ask.options, &ask.tool, &e);
                    }
                    return Ok(());
                }
            }
        }
        let mut t = lock(&self.talk);
        // Stop may have come in between, and has answered it then.
        let Some(ask) = t.asks.remove(&id) else { return Ok(()) };
        if yes {
            let c = t.calls.entry(ask.call).or_default();
            c.tool = ask.tool;
            c.allowed = Some((id, ask.change, ask.auto));
            t.reply(&ask.rpc, &ask.options, "allow_once");
        } else {
            drop(t);
            self.say(json!({ "kind": "settled", "id": id, "how": "rejected" })); // first, as in `refuse`
            lock(&self.talk).reply(&ask.rpc, &ask.options, "reject_once");
        }
        Ok(())
    }

    /// Answers these questions as cancelled.
    fn withdraw(&self, which: impl Fn(&Ask) -> bool) {
        let mut t = lock(&self.talk);
        let ids: Vec<u32> = t.asks.iter().filter(|(_, a)| which(a)).map(|(id, _)| *id).collect();
        let gone: Vec<_> = ids.into_iter().filter_map(|id| Some((id, t.asks.remove(&id)?))).collect();
        drop(t);
        for (id, a) in gone {
            self.say(json!({ "kind": "settled", "id": id, "how": "withdrawn" }));
            lock(&self.talk).reply(&a.rpc, &a.options, "cancelled");
        }
    }

    /// Ends the turn; if that takes too long, the agent.
    fn stop(self: &Arc<Self>) {
        let turn = {
            let mut t = lock(&self.talk);
            t.stopping = true;
            t.turn
        };
        let Some(turn) = turn else { return };
        self.withdraw(|_| true);
        let t = lock(&self.talk);
        let session = t.session.clone();
        t.send(json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": session } }));
        drop(t);
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(STOP);
            let stuck = lock(&me.talk).turn == Some(turn);
            if stuck {
                me.end("Claude didn’t stop, so Orbis ended it");
            }
        });
    }

    /// Ends the agent and all it started. The first reason stands.
    fn end(&self, why: &str) {
        lock(&self.talk).ended.get_or_insert_with(|| why.into());
        self.kill();
    }

    fn kill(&self) {
        let mut t = lock(&self.talk);
        if t.say.is_some() {
            self.tree.kill(); // before its input closes: it would leave by itself, and Claude Code stay
            t.say = None;
        }
    }

    /// The process has ended.
    fn over(&self, log: &[u8]) {
        self.kill(); // what it started may still go on
        let why = {
            let mut t = lock(&self.talk);
            t.say = None;
            t.turn = None;
            let why = t.ended.get_or_insert_with(|| format!("Claude’s helper stopped by itself. {}", last_words(log)).trim_end().into()).clone();
            t.waiting.clear(); // after the reason, which those waiting then read
            why
        };
        self.withdraw(|_| true);
        self.settle_all();
        self.say(json!({ "kind": "end", "why": why }));
    }
}

impl Talk {
    fn send(&self, m: Value) -> bool {
        self.say.as_ref().is_some_and(|s| s.send(m).is_ok())
    }

    /// Answers a question with the option of this kind. Without one it is a no, never another yes:
    /// `allow_always` would leave the remembering to Claude.
    fn reply(&self, rpc: &Value, options: &Value, kind: &str) {
        let option = options.as_array().and_then(|all| all.iter().find(|o| o["kind"] == kind && o["optionId"].is_string()));
        let outcome = match option {
            Some(o) => json!({ "outcome": "selected", "optionId": o["optionId"] }),
            None => json!({ "outcome": "cancelled" }),
        };
        self.send(json!({ "jsonrpc": "2.0", "id": rpc, "result": { "outcome": outcome } }));
    }
}

/// How Claude Code is started: these tools and no others, a question before each use whatever the
/// person's own settings allow (they can allow reading anywhere), and nothing from the folder's settings, hooks or servers.
fn locked() -> Value {
    json!({
        "tools": READS.iter().chain(&WRITES).collect::<Vec<_>>(),
        "disallowedTools": ORBIS_OTHERS,
        "settingSources": ["user"],
        "strictMcpConfig": true,
        "allowDangerouslySkipPermissions": false,
        "settings": {
            // What the person removed is still in .orbis, as old versions. Grep and Glob leave out what Read is denied.
            "permissions": { "ask": READS.iter().chain(&WRITES).collect::<Vec<_>>(), "deny": ["Read(.orbis/**)"] },
            "disableAllHooks": true,
            "disableSkillShellExecution": true,
        },
    })
}

/// The file an agent names, as this folder has it: links followed and letters as on disk, so that it
/// is the file the person sees. Anything outside the folder, or hidden in it, is an error.
fn place(v: &Vault, named: &str) -> Result<String> {
    let named = Path::new(named);
    if !named.is_absolute() {
        bail!("{} isn’t a whole path", named.display());
    }
    let root = std::fs::canonicalize(&v.root)?;
    // Claude names files by where the folder really is, which may not be how it was opened.
    let rel = v.rel(named).or_else(|_| Ok::<_, anyhow::Error>(named.strip_prefix(unprefixed(&root))?.to_string_lossy().into_owned()));
    let Ok(rel) = rel else { bail!("{} is outside this folder", named.display()) };
    let abs = v.resolve(&rel)?;
    let there = abs.ancestors().find(|p| p.symlink_metadata().is_ok()).context("the folder is gone")?;
    let mut real = std::fs::canonicalize(there)?;
    real.extend(abs.strip_prefix(there)?);
    let rel = real.strip_prefix(&root)?.to_string_lossy().replace('\\', "/");
    v.resolve(&rel)?;
    Ok(rel)
}

/// Whether all that this use of Read, Glob or Grep looks at is in the folder. Glob and Grep follow no links.
fn readable(v: &Vault, tool: &str, input: &Value) -> Result<()> {
    if tool == "Glob" {
        let pattern = input["pattern"].as_str().context("it didn’t say pattern")?;
        // `{a,/b}` is two patterns.
        let mut parts = pattern.split(['{', ',', '(', '|', '!']).map(str::trim_start);
        if pattern.contains("..") || pattern.contains(':') || parts.any(|p| p.starts_with(['/', '\\', '~'])) {
            bail!("{pattern} can lead outside this folder");
        }
    }
    let named = &input[if tool == "Read" { "file_path" } else { "path" }];
    if named.is_null() && tool != "Read" {
        return Ok(()); // the folder itself
    }
    let named = named.as_str().context("it didn’t say where")?;
    // Claude takes `~` as the home folder, also after a space.
    if named.trim() != named || named.starts_with('~') {
        bail!("{named} isn’t a plain path");
    }
    let whole = v.root.join(named);
    if tool != "Read" && std::fs::canonicalize(&whole).is_ok_and(|p| std::fs::canonicalize(&v.root).is_ok_and(|root| p == root)) {
        return Ok(());
    }
    place(v, utf8(&whole)?).map(drop)
}

/// Windows writes a resolved path as `\\?\C:\x`, which no program names a file by.
fn unprefixed(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.into(),
        _ => p.into(),
    }
}

/// None if there is no such file.
fn content(v: &Vault, path: &str) -> Result<Option<Vec<u8>>> {
    match v.read_raw(path) {
        Ok(raw) => Ok(Some(raw)),
        Err(e) if e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) => Ok(None),
        Err(e) => Err(e),
    }
}

/// What this use of Edit or Write would make of the file.
fn change(v: &Vault, tool: &str, input: &Value) -> Result<Change> {
    let text = |k: &str| input[k].as_str().map(|s| s.replace("\r\n", "\n")).with_context(|| format!("it didn’t say {k}"));
    let path = place(v, &text("file_path")?)?;
    let before = content(v, &path)?;
    if before.as_ref().is_some_and(|b| b.len() > MAX_FILE) {
        bail!("{path} is too large to show the change");
    }
    if before.as_ref().is_some_and(|b| !orbis_vault::is_textual(&path, b)) {
        bail!("{path} isn’t text");
    }
    let was = before.as_deref().map(|b| line_ends(&String::from_utf8_lossy(b))).unwrap_or_default();
    let raw = |k: &str| line_ends(input[k].as_str().unwrap_or_default());
    // Write leaves the ends it was given. Edit gives a mixed file one kind, and keeps those of the new text in an LF file.
    let ends = match tool {
        "Write" => was != raw("content") && was != (false, false) && raw("content") != (false, false),
        _ => was == (true, true) || was == (false, true) && raw("new_string").0,
    };
    let after = match tool {
        "Write" => text("content")?,
        "Edit" => {
            let all = input["replace_all"].as_bool().unwrap_or(false);
            edited(&before.as_deref().map(plain).unwrap_or_default(), &text("old_string")?, &text("new_string")?, all).with_context(|| path.clone())?
        }
        _ => bail!("{tool} isn’t a change to a file"),
    };
    if after.len() > MAX_FILE {
        bail!("{path} would be too large to show the change");
    }
    if !orbis_vault::is_textual(&path, after.as_bytes()) {
        bail!("{path} wouldn’t be text");
    }
    Ok(Change { path, before, after, ends })
}

/// Whether it has lines that end in CRLF, and in LF alone.
fn line_ends(s: &str) -> (bool, bool) {
    let crlf = s.matches("\r\n").count();
    (crlf > 0, s.matches('\n').count() > crlf)
}

/// What Claude Code's Edit does, as it was seen to do it.
fn edited(old: &str, from: &str, to: &str, all: bool) -> Result<String> {
    if from.is_empty() {
        if !old.trim().is_empty() {
            bail!("it didn’t say what to replace");
        }
        return Ok(to.into());
    }
    let found = as_written(old, from).context("the text to replace isn’t in the file")?;
    let to = &if found == from { to.to_string() } else { curled(&found, to) };
    let from = found.as_str();
    match old.matches(from).count() {
        1 => {}
        _ if all => {}
        n => bail!("the text to replace is there {n} times"),
    }
    // Taking out the text of a line takes its line end too.
    let line = format!("{from}\n");
    let from = if to.is_empty() && !from.ends_with('\n') && old.contains(&line) { line.as_str() } else { from };
    Ok(if all { old.replace(from, to) } else { old.replacen(from, to, 1) })
}

/// The text as the file has it: Claude writes straight quotes for curly ones.
fn as_written(old: &str, from: &str) -> Option<String> {
    if old.contains(from) {
        return Some(from.into());
    }
    let straight = |s: &str| s.replace(['“', '”'], "\"").replace(['‘', '’'], "'");
    let all = straight(old);
    let before = &all[..all.find(&straight(from))?];
    Some(old.chars().skip(before.chars().count()).take(from.chars().count()).collect())
}

/// New text with its quotes curled, for each kind that is curly in the text it replaces.
fn curled(found: &str, to: &str) -> String {
    let (double, single) = (found.contains(['“', '”']), found.contains(['‘', '’']));
    let all: Vec<char> = to.chars().collect();
    let curl = |(i, &c): (usize, &char)| {
        let before = i.checked_sub(1).map(|i| all[i]);
        let opens = before.is_none_or(|b| " \t\n\r([{—–".contains(b));
        let inside = before.is_some_and(char::is_alphabetic) && all.get(i + 1).is_some_and(|c| c.is_alphabetic());
        match c {
            '"' if double => if opens { '“' } else { '”' },
            '\'' if single => if opens && !inside { '‘' } else { '’' },
            c => c,
        }
    };
    all.iter().enumerate().map(curl).collect()
}

/// Text to compare or show: which line ends a file has, and its byte order mark, are not a change.
fn plain(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    s.strip_prefix('\u{FEFF}').unwrap_or(&s).replace("\r\n", "\n")
}

fn doing(tool: &str, path: Option<String>) -> String {
    match (tool, path) {
        ("Read", Some(p)) => format!("Reading {p}"),
        ("Edit" | "Write", Some(p)) => format!("Preparing a change to {p}"),
        ("Edit" | "Write", None) => "Preparing a change".into(),
        _ => "Looking through the folder".into(),
    }
}

/// What to tell the person about a turn that ended in this way; nothing when it just finished.
fn turn_end(reason: &str) -> &'static str {
    match reason {
        "cancelled" => "Stopped.",
        "max_tokens" | "max_turn_requests" => "Claude reached its limit for one answer. Ask it to go on.",
        "refusal" => "Claude declined to answer that.",
        _ => "",
    }
}

/// The next message, one per line, or None at the end.
fn read_message(r: &mut impl BufRead) -> Result<Option<Value>> {
    loop {
        let mut line = Vec::new();
        r.by_ref().take(MAX_MESSAGE + 1).read_until(b'\n', &mut line)?;
        if line.is_empty() {
            return Ok(None);
        }
        if line.len() as u64 > MAX_MESSAGE {
            bail!("Claude’s helper sent a message that is too big, so Orbis ended it");
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        let m: Value = serde_json::from_slice(&line).ok().filter(Value::is_object).context("Claude’s helper said something that isn’t a message, so Orbis ended it")?;
        return Ok(Some(m));
    }
}

/// The part of a log worth showing: from the last line with an error, else nothing.
fn last_words(log: &[u8]) -> String {
    let log = String::from_utf8_lossy(log);
    let line = log.lines().rev().map(str::trim).find(|l| l.to_lowercase().contains("error"));
    short(line.unwrap_or_default())
}

fn utf8(p: &Path) -> Result<&str> {
    p.to_str().with_context(|| format!("Claude can’t be given this path: {}", p.display()))
}

/// The one chat there is, and how often it was closed.
#[derive(Default)]
pub struct Agent(Mutex<(u32, Option<Arc<Chat>>)>);

impl Agent {
    fn chat(&self) -> Option<Arc<Chat>> {
        lock(&self.0).1.clone()
    }

    /// Takes a chat that was started after the close with this number. If Stop closed it again
    /// meanwhile, the chat is ended instead.
    fn put(&self, closed: u32, chat: &Arc<Chat>) -> bool {
        let mut now = lock(&self.0);
        let wanted = now.0 == closed;
        if wanted {
            now.1 = Some(chat.clone());
        }
        drop(now);
        if !wanted {
            chat.end("");
        }
        wanted
    }

    /// Ends the chat. Gives back the number of this close.
    pub fn close(&self) -> u32 {
        let (closed, old) = {
            let mut now = lock(&self.0);
            now.0 += 1;
            (now.0, now.1.take())
        };
        if let Some(old) = old {
            old.end("");
        }
        closed
    }
}

/// What the person has to do first.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Need {
    Claude,
    Helper,
    Signin,
}
impl std::fmt::Display for Need {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{self:?} is needed first")
    }
}
impl std::error::Error for Need {}

/// What is missing. Starts nothing, so it reads the helper's version from the files npm put beside
/// it. Where those can't be found, `Chat::open` asks the helper itself.
fn need(root: &Path) -> Option<Need> {
    if programs::find("claude", root).is_none() {
        return Some(Need::Claude);
    }
    let Some(helper) = programs::find(HELPER, root) else { return Some(Need::Helper) };
    installed(&helper).is_some_and(|v| v != VERSION).then_some(Need::Helper)
}

fn installed(helper: &Path) -> Option<String> {
    // On Windows npm's program is a batch file beside node_modules, or in its .bin; elsewhere a link into the package.
    let dir = helper.parent()?;
    let real = std::fs::canonicalize(helper).ok();
    let beside = [dir.join("node_modules").join(PACKAGE), dir.join("..").join(PACKAGE)];
    beside.into_iter().chain(real.iter().flat_map(|r| r.ancestors().skip(1).map(PathBuf::from))).find_map(|d| {
        let package: Value = serde_json::from_slice(&std::fs::read(d.join("package.json")).ok()?).ok()?;
        if package["name"] != PACKAGE {
            return None;
        }
        package["version"].as_str().map(String::from)
    })
}

#[tauri::command(async)]
pub fn acp_need(app: State<App>) -> Option<Need> {
    need(&app.folder().ix.v.root)
}

/// Starts Claude Code in the open folder, in place of any before. Says what is needed first, if
/// something is. What it does comes through `out`, as bytes: Tauri runs JSON sent this way as
/// script, and this isn't ours.
#[tauri::command(async)]
pub fn acp_start(handle: AppHandle, app: State<App>, agent: State<Agent>, out: Channel<InvokeResponseBody>) -> Cmd<Option<Need>> {
    let f = text(app.trusted())?;
    let root = &f.ix.v.root;
    let closed = agent.close();
    if let Some(need) = need(root) {
        return Ok(Some(need));
    }
    let Some(claude) = programs::find("claude", root) else { return Ok(Some(Need::Claude)) };
    let mut cmd = text(programs::piped(HELPER, &[], root))?;
    cmd.env("CLAUDE_CODE_EXECUTABLE", claude).env("CLAUDE_AGENT_ACP_PROTOCOL", "v1");
    let send = move |o| match o {
        Out::Say(m) => drop(out.send(InvokeResponseBody::Raw(m.to_string().into_bytes()))),
        Out::Changed(path) => gui::changed(&handle, vec![path]),
    };
    let chat = text(Chat::start(cmd, f.clone(), always_file(&app), send).context("couldn’t start Claude’s helper"))?;
    if !agent.put(closed, &chat) {
        return Err("Claude was stopped".into());
    }
    if !Arc::ptr_eq(&f, &app.folder()) {
        agent.close();
        return Err("another folder was opened".into());
    }
    let Err(e) = chat.open(&agents::own_exe()) else { return Ok(None) };
    chat.end("");
    if let Some(need) = e.downcast_ref::<Need>() {
        return Ok(Some(*need));
    }
    if e.downcast_ref::<Refused>().is_some_and(|e| e.code == SIGN_IN) {
        return Ok(Some(Need::Signin));
    }
    Err(format!("{e:#}"))
}

#[tauri::command(async)]
pub fn acp_prompt(agent: State<Agent>, text: String) -> Cmd<()> {
    let chat = agent.chat().ok_or("Claude isn’t running")?;
    gui::text(chat.prompt(&text))
}

/// The person's yes or no to the change they were shown under this id.
#[tauri::command(async)]
pub fn acp_answer(agent: State<Agent>, id: u32, yes: bool) -> Cmd<()> {
    agent.chat().map_or(Ok(()), |chat| text(chat.answer(id, yes)))
}

/// Ends the turn, or with `end` the chat.
#[tauri::command(async)]
pub fn acp_stop(agent: State<Agent>, end: bool) {
    if end {
        agent.close();
    } else if let Some(chat) = agent.chat() {
        chat.stop();
    }
}

/// Whether changes in this folder are accepted without asking; with `on`, sets it.
#[tauri::command(async)]
pub fn acp_always(app: State<App>, on: Option<bool>) -> Cmd<bool> {
    let file = always_file(&app);
    match on {
        Some(true) => text(app.trusted().and_then(|f| folders::trust(&file, &f.ix.v.root)))?,
        Some(false) => text(forget(&file, &app.folder().ix.v.root))?,
        None => {}
    }
    Ok(folders::is_trusted(&file, &app.folder().ix.v.root))
}

/// With the app's settings, like the list of trusted folders: a folder can't say it for itself.
fn always_file(app: &App) -> PathBuf {
    app.trust_file().with_file_name("agent-always.json")
}

fn forget(file: &Path, dir: &Path) -> Result<()> {
    let (mut all, dir) = (folders::load(file), std::fs::canonicalize(dir)?);
    all.retain(|d| *d != dir);
    if file.exists() {
        std::fs::write(file, serde_json::to_vec_pretty(&all)?).with_context(|| format!("save {}", file.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// scripts/fake-acp.mjs in a folder of its own, which does what a prompt says. It offers
    /// `allow_always` first, and writes down all that it hears.
    struct Try {
        tmp: tempfile::TempDir,
        folder: Arc<Folder>,
        chat: Arc<Chat>,
        said: Receiver<Value>,
    }

    impl Try {
        /// None (and a word about it) on a computer without node. `how` is what is odd about it.
        fn start(how: &str) -> Option<Self> {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("My notes é");
            std::fs::create_dir_all(root.join("notes")).unwrap();
            std::fs::write(root.join("notes/a.md"), "one\r\ntwo\r\nthree\r\n").unwrap();
            let folder = Arc::new(Folder::open(&root, |_| {}).unwrap());
            let fake = concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fake-acp.mjs");
            let log = tmp.path().join("log");
            let Ok(cmd) = programs::piped("node", &[fake, log.to_str().unwrap(), how], &root) else {
                eprintln!("SKIPPED: node isn't installed, so the agent panel wasn't tested");
                return None;
            };
            let (tx, said) = channel();
            let out = move |o| {
                if let Out::Say(m) = o {
                    let _ = tx.send(m);
                }
            };
            let chat = Chat::start(cmd, folder.clone(), tmp.path().join("always.json"), out).unwrap();
            Some(Self { tmp, folder, chat, said })
        }
        fn open(how: &str) -> Option<Self> {
            let t = Self::start(how)?;
            t.chat.open(Path::new("orbis")).unwrap();
            Some(t)
        }
        /// The next message of this kind, skipping others.
        fn next(&self, kind: &str) -> Value {
            loop {
                let m = self.said.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| panic!("no {kind} came; it heard {}", self.log()));
                if m["kind"] == kind {
                    return m;
                }
                assert!(m["kind"] != "end", "ended before {kind}: {m}");
            }
        }
        fn path(&self, p: &str) -> String {
            self.folder.ix.v.root.join(p).to_string_lossy().into_owned()
        }
        fn read(&self) -> String {
            std::fs::read_to_string(self.path("notes/a.md")).unwrap()
        }
        fn log(&self) -> String {
            std::fs::read_to_string(self.tmp.path().join("log")).unwrap_or_default()
        }
        fn prompt(&self, steps: Value) {
            self.chat.prompt(&steps.to_string()).unwrap();
        }
        fn edit(&self, step: &str, to: &str) -> Value {
            json!([step, "Edit", { "file_path": self.path("notes/a.md"), "old_string": "two", "new_string": to }])
        }
        fn id(ask: &Value) -> u32 {
            ask["id"].as_u64().unwrap() as u32
        }
    }
    impl Drop for Try {
        fn drop(&mut self) {
            assert!(!self.log().contains("allow_always chosen"));
            self.chat.end("");
        }
    }

    #[test]
    fn a_change_waits_for_a_yes_and_keeps_the_old_version() {
        let Some(t) = Try::open("") else { return };
        let heard = t.log();
        let at = |what: &str| heard.find(what).unwrap_or_else(|| panic!("never sent {what}"));
        assert!(at("session/new") < at(r#""modeId":"default""#));
        let new = heard.lines().find(|l| l.contains("session/new")).map(|l| serde_json::from_str::<Value>(l).unwrap()).unwrap();
        assert_eq!(new["params"]["_meta"]["claudeCode"]["options"], locked());
        assert_eq!(locked()["settings"]["permissions"]["ask"], json!(["Read", "Glob", "Grep", "Edit", "Write"]));
        assert_eq!(locked()["settings"]["permissions"]["deny"], json!(["Read(.orbis/**)"]));

        t.prompt(json!([["text", "hi"], t.edit("ask", "TWO"), t.edit("ask", "2")]));
        assert_eq!(t.next("text")["text"], "hi");
        let ask = t.next("ask");
        assert_eq!((&ask["path"], &ask["before"], &ask["after"]), (&json!("notes/a.md"), &json!("one\ntwo\nthree\n"), &json!("one\nTWO\nthree\n")));
        assert!(t.chat.prompt("[]").is_err(), "one prompt at a time");
        t.chat.answer(Try::id(&ask), false).unwrap();
        assert_eq!(t.next("settled")["how"], "rejected");
        let ask = t.next("ask");
        assert_eq!(t.read(), "one\r\ntwo\r\nthree\r\n", "nothing is written before a yes");
        t.chat.answer(Try::id(&ask), true).unwrap();
        assert_eq!(t.next("settled"), json!({ "kind": "settled", "id": ask["id"], "how": "written", "undo": false }));
        assert_eq!(t.read(), "one\r\n2\r\nthree\r\n");
        let v = &t.folder.ix.v;
        assert_eq!(v.version("notes/a.md", &v.history("notes/a.md").unwrap()[0]).unwrap(), b"one\r\ntwo\r\nthree\r\n");
        assert!(v.agent_changes().is_empty(), "the person has seen it");
        assert_eq!(t.next("turn"), json!({ "kind": "turn", "why": "", "signin": false }));
        t.chat.answer(Try::id(&ask), true).unwrap(); // an old answer is nothing
    }

    #[test]
    fn a_file_changed_since_is_asked_about_again() {
        let Some(t) = Try::open("") else { return };
        t.prompt(json!([t.edit("ask", "2")]));
        let first = t.next("ask");
        std::fs::write(t.path("notes/a.md"), "mine\ntwo\n").unwrap();
        t.chat.answer(Try::id(&first), true).unwrap();
        let again = t.next("ask");
        assert_eq!((&again["old"], &again["after"]), (&first["id"], &json!("mine\n2\n")));
        t.chat.answer(Try::id(&first), true).unwrap();
        assert_eq!(t.read(), "mine\ntwo\n", "a yes to the first is not one to the second");
        t.chat.answer(Try::id(&again), true).unwrap();
        assert_eq!((&t.next("settled")["how"], t.read()), (&json!("written"), "mine\n2\n".into()));
        t.next("turn");

        t.prompt(json!([["ask", "Edit", { "file_path": t.path("notes/a.md"), "old_string": "mine", "new_string": "x" }]]));
        let ask = t.next("ask");
        std::fs::write(t.path("notes/a.md"), "all new\n").unwrap();
        t.chat.answer(Try::id(&ask), true).unwrap();
        assert_eq!(t.next("settled")["how"], "stale");
        t.next("turn");
        assert_eq!(t.read(), "all new\n");
    }

    #[test]
    fn only_changes_in_the_folder_can_be_asked_for() {
        let Some(t) = Try::open("") else { return };
        let outside = t.tmp.path().join("out.md").to_string_lossy().into_owned();
        let write = |p: String| json!(["ask", "Write", { "file_path": p, "content": "x" }]);
        t.prompt(json!([
            write(outside.clone()), write(t.path(".orbis/x.md")), write(t.path("../x.md")), write("notes/x.md".into()),
            ["ask", "Bash", { "command": "echo" }], ["ask", "Read", { "file_path": outside }], ["ask", "mcp__orbis__orbis_write", {}], ["ask", "", {}],
            ["ask", "Edit", { "file_path": t.path("notes/a.md") }],
        ]));
        for _ in 0..9 {
            assert!(t.next("note")["text"].as_str().unwrap().starts_with("Orbis said no to "));
        }
        t.next("turn");
        assert_eq!(t.log().matches("reject_once chosen").count(), 9, "{}", t.log());
        t.prompt(json!([["ask", "mcp__orbis__orbis_search", { "query": "x" }]]));
        t.next("turn");
        assert_eq!(t.log().matches("allow_once chosen").count(), 1);
        // One that can only be allowed for good isn't.
        t.prompt(json!([["only-always"], t.edit("ask", "2")]));
        assert!(t.next("note")["text"].as_str().unwrap().contains("just once"));
        t.next("turn");
        assert!(t.log().contains("cancelled chosen"));
    }

    #[test]
    fn reads_only_what_is_in_the_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let v = Vault::open(tmp.path().join("v")).unwrap();
        std::fs::write(tmp.path().join("out.md"), "x").unwrap();
        std::fs::write(v.root.join("notes/a.md"), "x").unwrap();
        let at = |p: &str| v.root.join(p).to_string_lossy().into_owned();
        let out = tmp.path().to_string_lossy().into_owned();
        #[cfg(unix)]
        std::os::unix::fs::symlink(tmp.path(), v.root.join("link")).unwrap();
        #[cfg(windows)] // a junction, which needs no rights
        assert!(Command::new("cmd").args(["/C", "mklink", "/J", &at("link"), &out]).output().unwrap().status.success());
        let ok = |tool: &str, input: Value| readable(&v, tool, &input).is_ok();
        for (tool, input) in [
            ("Read", json!({ "file_path": at("notes/a.md") })), ("Glob", json!({ "pattern": "**/*.{md,txt}" })),
            ("Glob", json!({ "pattern": "*.md", "path": at("") })), ("Grep", json!({ "pattern": "/x|../y" })),
            ("Grep", json!({ "pattern": "x", "path": "." })), ("Grep", json!({ "pattern": "x", "path": "notes" })), ("Grep", json!({ "pattern": "x", "path": at("notes/a.md") })),
        ] {
            assert!(ok(tool, input.clone()), "{tool} {input}");
        }
        for path in [out.clone(), format!("{out}/out.md"), at("../out.md"), at("link/out.md"), at("link"), at(".orbis"), "..".into(), "link".into(), "~".into(), "~/x".into(), " ~/x".into(), "/".into(), "".into()] {
            assert!(!ok("Read", json!({ "file_path": path })), "Read {path}");
            if !path.is_empty() {
                assert!(!ok("Grep", json!({ "pattern": "x", "path": path })) && !ok("Glob", json!({ "pattern": "*", "path": path })), "{path}");
            }
        }
        assert!(!ok("Read", json!({})) && !ok("Grep", json!({ "path": 1 })) && !ok("Glob", json!({})));
        for pattern in ["../*", "a/../../*", "/etc/*", r"\\server\x\*", "C:/x/*", "~/*", "{a,/etc}/*", "{a, ~/b}", "{..,x}/*"] {
            assert!(!ok("Glob", json!({ "pattern": pattern })), "{pattern}");
        }

        let Some(t) = Try::open("") else { return };
        t.prompt(json!([["ask", "Read", { "file_path": t.path("notes/a.md") }], ["ask", "Grep", { "pattern": "x" }], ["ask", "Glob", { "pattern": "../*" }]]));
        assert!(t.next("note")["text"].as_str().unwrap().starts_with("Orbis said no to Glob: ../* can lead outside"));
        t.next("turn");
        assert_eq!((t.log().matches("allow_once chosen").count(), t.log().matches("reject_once chosen").count()), (2, 1));
    }

    #[test]
    fn a_second_chat_asks_under_other_numbers() {
        let (Some(a), Some(b)) = (Try::open(""), Try::open("")) else { return };
        let ids = [a, b].map(|t| {
            t.prompt(json!([t.edit("ask", "2")]));
            Try::id(&t.next("ask"))
        });
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn stopped_while_it_starts_it_does_not_stay() {
        let Some(t) = Try::start("") else { return };
        let agent = Agent::default();
        let closed = agent.close();
        agent.close(); // Stop
        assert!(!agent.put(closed, &t.chat) && agent.chat().is_none());
        assert_eq!(t.next("end")["why"], "");
        assert!(t.chat.open(Path::new("orbis")).is_err());
        let Some(t) = Try::start("") else { return };
        assert!(agent.put(agent.close(), &t.chat) && agent.chat().is_some());
        agent.close();
        t.next("end");
    }

    #[test]
    fn a_change_that_never_asked_ends_it_and_can_be_undone() {
        let Some(t) = Try::open("") else { return };
        t.prompt(json!([t.edit("sneak", "2"), ["hang"]]));
        let why = t.next("end")["why"].as_str().unwrap().to_string();
        assert!(why.contains("notes/a.md without asking"), "{why}");
        let v = &t.folder.ix.v;
        assert_eq!(t.read(), "one\r\n2\r\nthree\r\n");
        assert!(v.undo_change("notes/a.md").unwrap());
        assert_eq!(t.read(), "one\r\ntwo\r\nthree\r\n");
        assert!(t.chat.prompt("[]").is_err());

        let Some(t) = Try::open("") else { return };
        t.prompt(json!([["sneak", "Bash", { "command": "x" }], ["hang"]]));
        assert!(t.next("end")["why"].as_str().unwrap().contains("Bash without asking"));
    }

    #[test]
    fn a_result_other_than_the_one_shown_is_told() {
        let Some(t) = Try::open("") else { return };
        t.prompt(json!([t.edit("ask-but-write-more", "2")]));
        t.chat.answer(Try::id(&t.next("ask")), true).unwrap();
        let s = t.next("settled");
        assert_eq!((&s["how"], &s["undo"]), (&json!("differs"), &json!(true)));
        assert_eq!(t.folder.ix.v.agent_changes().len(), 1);
        t.next("turn");
        std::fs::write(t.path("notes/a.md"), "two").unwrap();
        t.prompt(json!([t.edit("ask-but-fail", "2")]));
        t.chat.answer(Try::id(&t.next("ask")), true).unwrap();
        assert_eq!(t.next("settled")["how"], "failed");
    }

    #[test]
    fn always_is_ours_and_can_be_turned_off() {
        let Some(t) = Try::open("") else { return };
        let (file, root) = (t.tmp.path().join("always.json"), t.folder.ix.v.root.clone());
        folders::trust(&file, &root).unwrap();
        t.prompt(json!([t.edit("ask", "2")]));
        let ask = t.next("ask");
        assert_eq!(ask["auto"], true);
        t.chat.answer(Try::id(&ask), true).unwrap();
        assert_eq!(t.next("settled")["undo"], true);
        assert_eq!(t.folder.ix.v.agent_changes()[0].by, "claude-code");
        t.next("turn");
        forget(&file, &root).unwrap();
        forget(&t.tmp.path().join("none.json"), &root).unwrap();
        t.prompt(json!([["ask", "Write", { "file_path": t.path("notes/new.md"), "content": "x" }]]));
        let ask = t.next("ask");
        assert_eq!((&ask["auto"], &ask["before"]), (&json!(false), &Value::Null));
    }

    #[test]
    fn stop_answers_what_is_open_and_ends_what_hangs() {
        let Some(t) = Try::open("") else { return };
        t.prompt(json!([t.edit("ask", "2")]));
        let ask = t.next("ask");
        t.chat.stop();
        assert_eq!(t.next("settled")["how"], "withdrawn");
        assert_eq!(t.next("turn")["why"], "Stopped.");
        t.chat.answer(Try::id(&ask), true).unwrap();
        assert!(t.log().contains("cancelled chosen") && !t.log().contains("allow_once chosen"));
        assert!(t.read().contains("two"));
        t.prompt(json!([["text", "still here"]]));
        t.next("turn");
        t.prompt(json!([["text", "x"], ["hang"]]));
        t.next("text");
        t.chat.stop();
        assert!(t.next("end")["why"].as_str().unwrap().contains("didn’t stop"));
    }

    #[test]
    fn whatever_goes_wrong_ends_it_with_a_reason() {
        for (step, why) in [("crash", "stopped by itself. Error: the fake crashed"), ("garbage", "isn’t a message"), ("mode", "stopped asking")] {
            let Some(t) = Try::open("") else { return };
            t.prompt(json!([["later", step], t.edit("ask", "2")]));
            let ask = t.next("ask");
            assert_eq!(t.next("settled")["how"], "withdrawn", "{step}");
            let end = t.next("end");
            assert!(end["why"].as_str().unwrap().contains(why), "{step}: {end}");
            t.chat.answer(Try::id(&ask), true).unwrap();
            assert!(t.read().contains("two"));
        }
    }

    #[test]
    fn starts_nothing_it_does_not_know() {
        let need = |how: &str| {
            let t = Try::start(how)?;
            let e = t.chat.open(Path::new("orbis")).unwrap_err();
            assert!(t.chat.prompt("[]").is_err() && !t.log().contains("session/prompt"), "{how}");
            Some(e)
        };
        let Some(e) = need("version=0.119.3") else { return };
        assert_eq!(e.downcast_ref(), Some(&Need::Helper));
        let e = need("signed-out").unwrap();
        assert_eq!(e.downcast_ref::<Refused>().unwrap().code, SIGN_IN);
        assert!(need("no-default").unwrap().to_string().contains("ask before"));
        assert!(need("no-set-mode").unwrap().to_string().contains("no such mode"));
        let t = Try::open("signed-out-later").unwrap();
        t.prompt(json!([]));
        assert_eq!(t.next("turn")["signin"], true);
        t.next("end");
    }

    #[test]
    fn paths_that_lead_out_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let v = Vault::open(tmp.path().join("v")).unwrap();
        std::fs::write(tmp.path().join("out.md"), "x").unwrap();
        std::fs::write(v.root.join("notes/a.md"), "x").unwrap();
        let at = |p: &str| v.root.join(p).to_string_lossy().into_owned();
        assert_eq!(place(&v, &at("notes/a.md")).unwrap(), "notes/a.md");
        assert_eq!(place(&v, &at("new/b.md")).unwrap(), "new/b.md");
        let real = unprefixed(&std::fs::canonicalize(&v.root).unwrap());
        assert_eq!(place(&v, real.join("notes/a.md").to_str().unwrap()).unwrap(), "notes/a.md");
        #[cfg(windows)]
        assert_eq!(place(&v, &at("NOTES/A.md")).unwrap(), "notes/a.md", "as the folder has it");
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(tmp.path(), v.root.join("link")).is_ok();
        #[cfg(windows)] // only with developer mode on
        let linked = std::os::windows::fs::symlink_dir(tmp.path(), v.root.join("link")).is_ok();
        let mut bad = vec![
            at("../out.md"), at(".orbis/x"), at(".git/hooks/x"), at("notes/.x"), at(""), at("notes/a.md "), "notes/a.md".into(), "~/x".into(), "".into(),
            tmp.path().join("out.md").to_string_lossy().into_owned(), "/etc/x".into(), r"Q:\x".into(), r"\\server\share\x".into(),
        ];
        if linked {
            bad.push(at("link/out.md"));
        }
        #[cfg(windows)]
        bad.extend([at("notes/a.md:stream"), at("ORBIS~1/x"), at("notes/a.md.")]);
        for p in bad {
            assert!(place(&v, &p).is_err(), "{p}");
            assert!(change(&v, "Write", &json!({ "file_path": p, "content": "x" })).is_err(), "{p}");
        }
        std::fs::write(v.root.join("notes/b.md"), b"a\0b").unwrap();
        assert!(change(&v, "Write", &json!({ "file_path": at("notes/b.md"), "content": "x" })).is_err());
        assert!(change(&v, "Write", &json!({ "file_path": at("x.png"), "content": "x" })).is_err());
        assert!(change(&v, "Write", &json!({ "file_path": at("x.md"), "content": "x".repeat(MAX_FILE + 1) })).is_err());
    }

    #[test]
    fn edits_as_claude_does() {
        for (old, from, to, all, new) in [
            ("a b", "b", "c", false, Some("a c")),
            ("a a", "a", "b", false, None),
            ("a a", "a", "b", true, Some("b b")),
            ("a", "x", "b", false, None),
            ("one\ntwo\nthree\n", "two", "", false, Some("one\nthree\n")),
            ("one two", "two", "", false, Some("one ")),
            ("", "", "new", false, Some("new")),
            ("a", "", "new", false, None),
            // Curly quotes, each as Claude Code 2.1.330 wrote it.
            ("He said “hello” to us\n", "said \"hello\" to", "told \"hi\" to \"x\",(\"y\") a\"b —\"z\" [\"w\"]", false, Some("He told “hi” to “x”,(“y”) a”b —“z” [“w”] us\n")),
            ("It’s here\n", "It's here", "It's 'gone' don't ('a') 5'6 'tis rock 'n' roll", false, Some("It’s ‘gone’ don’t (‘a’) 5’6 ‘tis rock ‘n’ roll\n")),
            ("“a” b\n", "\"a\" b", "\"it's\" 'q'", false, Some("“it's” 'q'\n")),
            ("‘a’ b\n", "'a' b", "\"x\" 'y'", false, Some("\"x\" ‘y’\n")),
            ("“a” plain\n", "plain", "\"new\" plain", false, Some("“a” \"new\" plain\n")),
            ("\"a\" and “a”\n", "\"a\"", "\"b\"", false, Some("\"b\" and “a”\n")),
            ("“a” x “a”\n", "\"a\"", "\"b\"", false, None),
            ("“a” x “a”\n", "\"a\"", "\"b\"", true, Some("“b” x “b”\n")),
            ("one\n“a”\ntwo\n", "\"a\"", "", false, Some("one\ntwo\n")),
            ("“a” b\n", "\"a\" b", "x\n\"d\"\n\t\"e\" /\"f\" {\"g\"} -\"h\" –\"i\"", false, Some("x\n“d”\n\t“e” /”f” {“g”} -”h” –“i”\n")),
            ("\"a\" b\n", "“a” b", "“c” \"d\"", false, Some("“c” \"d\"\n")),
        ] {
            assert_eq!(edited(old, from, to, all).ok().as_deref(), new, "{old:?} {from:?}");
        }
        assert_eq!(plain("\u{FEFF}a\r\nb".as_bytes()), "a\nb");
    }

    #[test]
    fn says_when_the_line_ends_change_too() {
        let tmp = tempfile::tempdir().unwrap();
        let v = Vault::open(tmp.path().join("v")).unwrap();
        let file = v.root.join("notes/a.md");
        let ends = |tool: &str, old: &str, new: &str| {
            std::fs::write(&file, old).unwrap();
            change(&v, tool, &json!({ "file_path": file, "content": new, "old_string": "b", "new_string": new })).unwrap().ends
        };
        for (old, new, says) in [("a\r\nb\r\n", "x\ny\n", true), ("a\nb\n", "x\r\n", true), ("a\r\nb\r\n", "x\r\ny\n", true), ("a\r\n", "x\r\ny\r\n", false), ("a\n", "x\n", false), ("a\r\n", "x", false), ("a", "x\r\n", false)] {
            assert_eq!(ends("Write", old, new), says, "Write {old:?} {new:?}");
        }
        for (old, new, says) in [("a\r\nb\nc\r\n", "B", true), ("a\nb\n", "B\r\nC", true), ("a\r\nb\r\n", "B\nC", false), ("a\nb\n", "B\nC", false)] {
            assert_eq!(ends("Edit", old, new), says, "Edit {old:?} {new:?}");
        }
    }

    #[test]
    fn messages_are_whole_lines_of_a_sane_size() {
        let all = |mut b: &[u8]| read_message(&mut b);
        assert_eq!(all(b"\n{\"a\":1}\n").unwrap().unwrap()["a"], 1);
        assert!(all(b"").unwrap().is_none());
        assert!(all(b"[1]\n").is_err() && all(b"{\"a\":\n").is_err() && all(b"hello").is_err());
        let mut endless = BufReader::new(std::io::repeat(b'x'));
        assert!(read_message(&mut endless).unwrap_err().to_string().contains("too big"));
    }

    #[test]
    fn reads_the_version_npm_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let put = |at: &str, name: &str, version: &str| {
            let dir = tmp.path().join(at);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("package.json"), json!({ "name": name, "version": version }).to_string()).unwrap();
        };
        let bin = tmp.path().join("claude-agent-acp.cmd");
        std::fs::write(&bin, "").unwrap();
        put("", "something-else", "9.9.9");
        assert_eq!(installed(&bin), None);
        put(&format!("node_modules/{PACKAGE}"), PACKAGE, "0.1.0");
        assert_eq!(installed(&bin).as_deref(), Some("0.1.0"));
        std::fs::create_dir_all(tmp.path().join("node_modules/.bin")).unwrap();
        assert_eq!(installed(&tmp.path().join("node_modules/.bin/claude-agent-acp.cmd")).as_deref(), Some("0.1.0"));
        // As a link leads to it: from inside the package.
        assert_eq!(installed(&tmp.path().join(format!("node_modules/{PACKAGE}/package.json"))).as_deref(), Some("0.1.0"));
    }

    #[test]
    fn the_install_button_gets_the_tested_version() {
        assert!(include_str!("../../frontend/src/lib/acp.svelte.ts").contains(&format!("@agentclientprotocol/claude-agent-acp@{VERSION}'")));
    }
}
