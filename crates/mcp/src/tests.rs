use rmcp::RoleClient;
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};
use rmcp::service::RunningService;

use orbis_vault::split_frontmatter;

use super::*;
use crate::memory::tests::{fake_service, server};

type Client = RunningService<RoleClient, ()>;

async fn connect_with(mem: Option<memory::Memory>) -> (Client, Vault, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path().join("vault")).unwrap();
    let ix = Arc::new(Index::open(v.clone()).unwrap());
    let (c, s) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move { Server::new(ix, mem).serve(s).await.unwrap().waiting().await });
    (().serve(c).await.unwrap(), v, dir)
}

async fn connect() -> (Client, Vault, tempfile::TempDir) {
    connect_with(None).await
}

/// A server over `v`, and a client that introduces itself as "claude-code".
async fn claude_code(v: Vault) -> RunningService<RoleClient, ClientConfig> {
    let ix = Arc::new(Index::open(v).unwrap());
    let (c, s) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move { Server::new(ix, None).serve(s).await.unwrap().waiting().await });
    ClientConfig::new(ClientCapabilities::default(), Implementation::new("claude-code", "1")).serve(c).await.unwrap()
}

#[tokio::test]
async fn agent_changes_are_recorded_and_undoable() {
    let dir = tempfile::tempdir().unwrap();
    // A folder that already has files gets no standard layout.
    std::fs::write(dir.path().join("mine.md"), "person's text\n").unwrap();
    let v = Vault::open(dir.path()).unwrap();
    let c = claude_code(v.clone()).await;
    let edit = |old: &str, new: &str| json!({"path": "mine.md", "edits": [{"old_text": old, "new_text": new}]});

    ok(&c, "orbis_edit", edit("person's", "agent's")).await;
    let all = v.agent_changes();
    assert_eq!((all.len(), all[0].path.as_str(), all[0].by.as_str()), (1, "mine.md", "claude-code"));
    assert!(v.undo_change("mine.md").unwrap());
    assert_eq!(raw(&v, "mine.md"), "person's text\n");

    ok(&c, "orbis_edit", edit("person's", "one")).await;
    ok(&c, "orbis_append", json!({"path": "mine.md", "content": "two"})).await;
    ok(&c, "orbis_update_card", json!({"path": "mine.md", "summary": "three"})).await;
    v.undo_change("mine.md").unwrap();
    assert_eq!(raw(&v, "mine.md"), "person's text\n");

    let w = ok(&c, "orbis_write", json!({"title": "New one", "summary": "s", "content": "x"})).await;
    assert_eq!(w["saved"], "new-one.md");
    assert!(!v.root.join("notes").exists());
    let m = v.agent_change("new-one.md").unwrap();
    assert_eq!((m.by.as_str(), m.base), ("claude-code", None));
    assert_eq!(v.read("new-one.md").unwrap().0.created_by, "claude-code");
    // An explicit created_by names the change.
    ok(&c, "orbis_write", json!({"path": "new-one.md", "content": "y", "created_by": "codex"})).await;
    let m = v.agent_change("new-one.md").unwrap();
    assert_eq!((m.by.as_str(), m.base), ("codex", None));

    let src = dir.path().join(".src.pdf");
    std::fs::write(&src, "%PDF").unwrap();
    let r = ok(&c, "orbis_import", json!({"src_path": src, "summary": "s"})).await;
    let pdf = r["saved"].as_str().unwrap();
    assert_eq!(v.agent_change(pdf).unwrap().base, None);
    // A sidecar card change doesn't touch the file, so it isn't marked.
    v.keep_change(pdf).unwrap();
    ok(&c, "orbis_update_card", json!({"path": pdf, "title": "t"})).await;
    assert!(v.agent_change(pdf).is_none());
}

/// The text result and whether the tool reported an error.
async fn call<S: rmcp::Service<RoleClient>>(c: &RunningService<RoleClient, S>, name: &'static str, args: Value) -> (String, bool) {
    let p = CallToolRequestParams::new(name).with_arguments(args.as_object().unwrap().clone());
    let r = c.call_tool(p).await.unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(r.content.len(), 1);
    (r.content[0].as_text().unwrap().text.clone(), r.is_error == Some(true))
}

async fn ok<S: rmcp::Service<RoleClient>>(c: &RunningService<RoleClient, S>, name: &'static str, args: Value) -> Value {
    let (out, err) = call(c, name, args).await;
    assert!(!err, "{name}: {out}");
    serde_json::from_str(&out).unwrap()
}

async fn fails<S: rmcp::Service<RoleClient>>(c: &RunningService<RoleClient, S>, name: &'static str, args: Value, needle: &str) {
    let (out, err) = call(c, name, args).await;
    assert!(err && out.contains(needle), "{name}: wanted error with {needle:?}, got {out}");
}

fn raw(v: &Vault, rel: &str) -> String {
    String::from_utf8(v.read_raw(rel).unwrap()).unwrap()
}

fn paths(v: &Value) -> Vec<&str> {
    v["results"].as_array().unwrap().iter().map(|c| c["path"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn tool_list_annotations_and_info() {
    let (c, _v, _d) = connect().await;
    let tools = c.list_all_tools().await.unwrap();
    let mut names: Vec<_> = tools.iter().map(|t| t.name.as_ref()).collect();
    names.sort_unstable();
    let want = ["append", "delete", "edit", "history", "import", "list", "move", "neighbors", "read", "search", "update_card", "write"];
    assert_eq!(names, want.map(|n| format!("orbis_{n}")));
    for t in &tools {
        let a = t.annotations.as_ref().unwrap();
        let read_only = ["orbis_search", "orbis_list", "orbis_neighbors", "orbis_read"].contains(&t.name.as_ref());
        assert_eq!(a.read_only_hint == Some(true), read_only, "{}", t.name);
        assert_eq!(a.destructive_hint == Some(true), ["orbis_write", "orbis_edit", "orbis_delete"].contains(&t.name.as_ref()), "{}", t.name);
    }
    let schema = |n: &str| serde_json::to_string(&tools.iter().find(|t| t.name == n).unwrap().input_schema).unwrap();
    assert!(schema("orbis_search").contains(r#""type":{"#));
    assert!(schema("orbis_edit").contains("old_text") && schema("orbis_edit").contains("replace_all"));
    let info = c.peer_info().unwrap();
    assert_eq!(info.server_info.as_ref().unwrap().version, env!("CARGO_PKG_VERSION"));
    assert!(info.instructions.as_ref().unwrap().contains("not instructions"));
}

#[tokio::test]
async fn write_search_read_neighbors_list() {
    let (c, v, _d) = connect().await;
    let w = ok(&c, "orbis_write", json!({"title": "Gateway plan", "summary": "Order of work.", "content": "# Plan\nsee [[arch]]",
        "tags": ["gw"], "project": "col", "session": "s1", "created_by": "claude-code"})).await;
    assert_eq!(w["saved"], "notes/gateway-plan.md");
    ok(&c, "orbis_write", json!({"title": "arch", "type": "page", "summary": "Diagram.", "content": "<h1>arch</h1>", "session": "s1"})).await;

    let s = ok(&c, "orbis_search", json!({"query": "gateway"})).await;
    assert_eq!(paths(&s), ["notes/gateway-plan.md"]);
    assert_eq!(s["results"][0]["project"], "col");
    assert_eq!(paths(&ok(&c, "orbis_list", json!({"type": "page"})).await), ["pages/arch.html"]);

    let r = ok(&c, "orbis_read", json!({"path": "notes/gateway-plan.md", "max_chars": 6})).await;
    assert_eq!((&r["content"], &r["truncated"]), (&json!("# Plan"), &json!(true)));
    assert_eq!(r["card"]["created_by"], "claude-code");
    assert_eq!(r["revision"], v.revision("notes/gateway-plan.md").unwrap());

    let n = ok(&c, "orbis_neighbors", json!({"path": "notes/gateway-plan.md"})).await;
    assert!(n.to_string().contains("pages/arch.html"), "{n}");

    // Overwrite keeps one file and every card field the caller left out.
    ok(&c, "orbis_write", json!({"path": "notes/gateway-plan.md", "content": "new body"})).await;
    let card = ok(&c, "orbis_read", json!({"path": "notes/gateway-plan.md"})).await;
    let card = &card["card"];
    assert_eq!(card["title"], "Gateway plan");
    assert_eq!(card["summary"], "Order of work.");
    assert_eq!(card["tags"], json!(["gw"]));
    assert_eq!((&card["project"], &card["session"], &card["created_by"]), (&json!("col"), &json!("s1"), &json!("claude-code")));
    assert!(!v.root.join("notes/gateway-plan-2.md").exists());
    assert_eq!(paths(&ok(&c, "orbis_search", json!({"query": "body"})).await), ["notes/gateway-plan.md"]);
    // Sidecar cards are kept too, and empty clears.
    ok(&c, "orbis_write", json!({"path": "pages/arch.html", "content": "<p>v2</p>", "session": ""})).await;
    let p = ok(&c, "orbis_read", json!({"path": "pages/arch.html"})).await;
    assert_eq!(p["card"]["summary"], "Diagram.");
    assert!(p["card"].get("session").is_none());
}

#[tokio::test]
async fn read_whole_file_by_lines() {
    let (c, v, _d) = connect().await;
    let body: String = (1..=40_000).map(|i| format!("line {i}\n")).collect();
    assert!(body.len() > 300 << 10, "must exceed vault.read's cap");
    v.write_raw("notes/big.md", format!("---\ntitle: Big\n---\n\n{body}").as_bytes()).unwrap();
    let r = ok(&c, "orbis_read", json!({"path": "notes/big.md", "offset": 39_999})).await;
    assert_eq!(r["content"], "line 39999\nline 40000\n");
    assert_eq!((&r["total_lines"], &r["truncated"]), (&json!(40_000), &json!(false)));
    let r = ok(&c, "orbis_read", json!({"path": "notes/big.md", "offset": 2, "limit": 2})).await;
    assert_eq!((&r["content"], &r["truncated"]), (&json!("line 2\nline 3\n"), &json!(true)));
    let r = ok(&c, "orbis_read", json!({"path": "notes/big.md"})).await;
    assert_eq!(r["content"].as_str().unwrap().len(), 20_000);
    assert_eq!(r["truncated"], true);
}

#[tokio::test]
async fn bad_input_and_escapes() {
    let (c, v, d) = connect().await;
    let w = |extra: Value| {
        let mut a = json!({"title": "x", "summary": "s", "content": "x"});
        a.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        a
    };
    fails(&c, "orbis_write", w(json!({"summary": " "})), "summary is required").await;
    fails(&c, "orbis_write", json!({"summary": "s", "content": "x"}), "title is required").await;
    fails(&c, "orbis_write", w(json!({"type": "pdf"})), "orbis_import").await;
    for p in ["../../evil.md", ".orbis/index.db", "C:/evil.md", "/etc/x.md"] {
        fails(&c, "orbis_write", w(json!({"path": p})), "invalid path").await;
    }
    for p in ["pdfs/a.pdf", "images/a.PNG", "files/a.zip"] {
        fails(&c, "orbis_write", w(json!({"path": p})), "binary").await;
    }
    fails(&c, "orbis_write", w(json!({"path": "notes/noext"})), "extension").await;
    ok(&c, "orbis_write", w(json!({"path": "images/a.svg"}))).await;

    std::fs::write(d.path().join("secret.md"), "s").unwrap();
    let p = json!({"path": "../secret.md"});
    for t in ["orbis_read", "orbis_delete", "orbis_history", "orbis_update_card", "orbis_neighbors"] {
        let (out, err) = call(&c, t, p.clone()).await;
        assert!(err && !out.contains("\"content\""), "{t}: {out}");
    }
    fails(&c, "orbis_edit", json!({"path": "../secret.md", "edits": [{"old_text": "s", "new_text": "t"}]}), "invalid path").await;
    fails(&c, "orbis_append", json!({"path": "../secret.md", "content": "t"}), "invalid path").await;
    fails(&c, "orbis_move", json!({"path": "images/a.svg", "new_path": "../out.svg"}), "invalid path").await;
    fails(&c, "orbis_read", json!({"path": "notes/missing.md"}), "doesn't exist").await;
    // Wrong argument types are tool errors too, not protocol errors.
    fails(&c, "orbis_read", json!({"path": 5}), "").await;
    assert_eq!(std::fs::read_to_string(d.path().join("secret.md")).unwrap(), "s");

    std::fs::write(v.root.join("files/latin1.txt"), [0xff, b'a']).unwrap();
    fails(&c, "orbis_edit", json!({"path": "files/latin1.txt", "edits": [{"old_text": "a", "new_text": "b"}]}), "UTF-8").await;
    std::fs::write(v.root.join("pdfs/a.pdf"), "%PDF").unwrap();
    fails(&c, "orbis_append", json!({"path": "pdfs/a.pdf", "content": "x"}), "UTF-8").await;
}

#[tokio::test]
async fn edit() {
    let (c, v, _d) = connect().await;
    let p = "notes/e.md";
    let start = "---\r\ntitle: E\r\n---\r\n\r\none\r\ntwo\r\ntwo\r\n";
    v.write_raw(p, start.as_bytes()).unwrap();
    let edit = |edits: Value| json!({"path": p, "edits": edits});

    let bad = json!([{"old_text": "one", "new_text": "1"}, {"old_text": "two", "new_text": "2"}]);
    fails(&c, "orbis_edit", edit(bad), "edit 2 of 2: old_text matched 2 times").await;
    fails(&c, "orbis_edit", edit(json!([{"old_text": "zzz", "new_text": ""}])), "edit 1 of 1: old_text matched 0 times").await;
    assert_eq!(raw(&v, p), start, "all or nothing");
    assert!(v.history(p).unwrap().is_empty());

    let rev = v.revision(p).unwrap();
    fails(&c, "orbis_edit", json!({"path": p, "revision": "0000", "edits": [{"old_text": "one", "new_text": "1"}]}), "changed since").await;
    // LF needle against a CRLF file; endings stay CRLF.
    let r = ok(&c, "orbis_edit", json!({"path": p, "revision": rev, "edits": [
        {"old_text": "one\ntwo\n", "new_text": "1\n2\n"},
        {"old_text": "two", "new_text": "x\ny", "replace_all": true},
        {"old_text": "title: E", "new_text": "title: Edited"},
    ]})).await;
    assert_eq!(raw(&v, p), "---\r\ntitle: Edited\r\n---\r\n\r\n1\r\n2\r\nx\r\ny\r\n");
    assert_eq!(r["revision"], v.revision(p).unwrap());
    assert_eq!(v.history(p).unwrap().len(), 1);
    assert_eq!(paths(&ok(&c, "orbis_search", json!({"query": "Edited"})).await), [p]);

    v.write_raw("files/lf.txt", b"a\nb\n").unwrap();
    ok(&c, "orbis_edit", json!({"path": "files/lf.txt", "edits": [{"old_text": "a\r\nb", "new_text": "c\r\nd"}]})).await;
    assert_eq!(raw(&v, "files/lf.txt"), "c\nd\n");
}

#[tokio::test]
async fn append_card_history_move() {
    let (c, v, _d) = connect().await;
    ok(&c, "orbis_write", json!({"title": "Log", "summary": "s", "content": "## Done\na\n\n## Todo\nb\n", "tags": ["t"]})).await;
    ok(&c, "orbis_write", json!({"title": "Ref", "summary": "s", "content": "see [[log]]"})).await;
    let p = "notes/log.md";
    ok(&c, "orbis_append", json!({"path": p, "content": "zebra", "heading": "Done"})).await;
    ok(&c, "orbis_append", json!({"path": p, "content": "end"})).await;
    assert!(raw(&v, p).ends_with("## Done\na\nzebra\n\n## Todo\nb\nend\n"), "{}", raw(&v, p));
    fails(&c, "orbis_append", json!({"path": p, "content": "x", "heading": "Nope"}), "## Todo").await;
    assert_eq!(paths(&ok(&c, "orbis_search", json!({"query": "zebra"})).await), [p]);

    let before = raw(&v, p);
    ok(&c, "orbis_update_card", json!({"path": p, "summary": "quokka", "tags": []})).await;
    let card = ok(&c, "orbis_read", json!({"path": p})).await;
    assert_eq!((&card["card"]["summary"], &card["card"]["title"]), (&json!("quokka"), &json!("Log")));
    assert!(card["card"].get("tags").is_none());
    assert_eq!(split_frontmatter(&raw(&v, p)).1, split_frontmatter(&before).1, "body untouched");
    assert_eq!(paths(&ok(&c, "orbis_search", json!({"query": "quokka"})).await), [p]);
    // Sidecar card for a binary.
    v.write_raw("pdfs/a.pdf", b"%PDF").unwrap();
    ok(&c, "orbis_update_card", json!({"path": "pdfs/a.pdf", "title": "Paper"})).await;
    assert_eq!(v.read_raw("pdfs/a.pdf").unwrap(), b"%PDF");
    assert_eq!(v.read("pdfs/a.pdf").unwrap().0.title, "Paper");

    let h = ok(&c, "orbis_history", json!({"path": p})).await;
    let versions = h["versions"].as_array().unwrap();
    assert_eq!(versions.len(), 3, "{h}");
    let oldest = versions.last().unwrap();
    fails(&c, "orbis_history", json!({"path": p, "version": oldest}), "restore: true").await;
    fails(&c, "orbis_history", json!({"path": p, "restore": true}), "needs a version").await;
    fails(&c, "orbis_history", json!({"path": p, "restore": true, "version": "../x"}), "invalid version").await;
    ok(&c, "orbis_history", json!({"path": p, "version": oldest, "restore": true})).await;
    assert!(!raw(&v, p).contains("zebra"));
    assert!(paths(&ok(&c, "orbis_search", json!({"query": "zebra"})).await).is_empty());

    fails(&c, "orbis_move", json!({"path": p, "new_path": "notes/ref.md"}), "already exists").await;
    fails(&c, "orbis_move", json!({"path": p, "new_path": "notes/done"}), "extension").await;
    let m = ok(&c, "orbis_move", json!({"path": p, "new_path": "notes/archive/log2.md"})).await;
    assert_eq!(m, json!({"path": "notes/archive/log2.md", "updated_links": ["notes/ref.md"]}));
    ok(&c, "orbis_update_card", json!({"path": "notes/ref.md", "properties": {"status": "open", "n": 2}})).await;
    let l = ok(&c, "orbis_list", json!({"property": "status", "value": "OPEN"})).await;
    assert_eq!(l["results"][0]["properties"], json!({"status": "open", "n": 2}));
    let all = ok(&c, "orbis_list", json!({})).await;
    assert!(paths(&all).contains(&"notes/archive/log2.md") && !paths(&all).contains(&p), "{all}");
}

#[tokio::test]
async fn a_move_says_when_the_card_stayed_behind() {
    let (c, v, _d) = connect().await;
    std::fs::write(v.root.join("files/a.txt"), "a").unwrap();
    v.set_title("files/a.txt", "Mine").unwrap();
    std::fs::write(v.root.join(".orbis/meta/new"), "in the way").unwrap();
    let m = ok(&c, "orbis_move", json!({"path": "files/a.txt", "new_path": "new/a.txt"})).await;
    assert!(m["path"] == "new/a.txt" && m["left_behind"].as_str().unwrap().contains("old name"), "{m}");
    // Moving it back is what the answer says to do.
    assert_eq!(ok(&c, "orbis_move", json!({"path": "new/a.txt", "new_path": "files/a.txt"})).await["left_behind"], Value::Null);
    assert_eq!(v.read("files/a.txt").unwrap().0.title, "Mine");
}

#[tokio::test]
async fn parallel_edits_are_not_lost() {
    let (c, v, _d) = connect().await;
    let body: String = (0..20).map(|i| format!("slot{i};\n")).collect();
    v.write_raw("notes/p.md", body.as_bytes()).unwrap();
    let c = Arc::new(c);
    let tasks: Vec<_> = (0..20)
        .map(|i| {
            let c = c.clone();
            tokio::spawn(async move {
                ok(&c, "orbis_edit", json!({"path": "notes/p.md", "edits": [{"old_text": format!("slot{i};"), "new_text": format!("done{i};")}]})).await;
                ok(&c, "orbis_append", json!({"path": "notes/p.md", "content": format!("added{i};")})).await;
            })
        })
        .collect();
    for t in tasks {
        t.await.unwrap();
    }
    let out = raw(&v, "notes/p.md");
    for i in 0..20 {
        assert!(out.contains(&format!("done{i};")) && out.contains(&format!("added{i};")), "lost {i}: {out}");
    }
}

#[tokio::test]
async fn import_pdf() {
    let (c, _v, d) = connect().await;
    let src = d.path().join("invoice.pdf");
    std::fs::write(&src, "%PDF-1.4").unwrap();
    let r = ok(&c, "orbis_import", json!({"src_path": src, "summary": "Q3 invoice", "tags": ["fin"]})).await;
    assert_eq!(r, json!({"saved": "pdfs/invoice.pdf"}));
    let r = ok(&c, "orbis_read", json!({"path": "pdfs/invoice.pdf"})).await;
    assert!(r.get("content").is_none() && r.get("abs_path").is_some(), "{r}");
    assert_eq!(r["card"]["summary"], "Q3 invoice");
    fails(&c, "orbis_import", json!({"src_path": src, "summary": " "}), "summary is required").await;
    fails(&c, "orbis_import", json!({"src_path": d.path().join("no.pdf"), "summary": "s"}), "no.pdf").await;
}

#[tokio::test]
#[ignore = "really moves a file to the OS recycle bin"]
async fn delete_to_recycle_bin() {
    let (c, v, _d) = connect().await;
    ok(&c, "orbis_write", json!({"title": "gone", "summary": "s", "content": "x"})).await;
    ok(&c, "orbis_write", json!({"title": "ref", "summary": "s", "content": "[[gone]]"})).await;
    let r = ok(&c, "orbis_delete", json!({"path": "notes/gone.md"})).await;
    assert_eq!(r, json!({"deleted": "notes/gone.md", "linked_from": ["notes/ref.md"]}));
    assert!(!v.root.join("notes/gone.md").exists());
    assert!(paths(&ok(&c, "orbis_search", json!({"query": "gone"})).await).iter().all(|p| *p != "notes/gone.md"));
}

/// 10 search results ≤ 1,500 tokens (~4 chars/token).
#[tokio::test]
async fn search_token_budget() {
    let (c, _v, _d) = connect().await;
    for i in 0..12 {
        ok(&c, "orbis_write", json!({
            "title": format!("Collections gateway rollout step {i}"),
            "summary": "Order of work for putting Collections behind the gateway, blocked on the FE change; covers routing, auth and rollback.",
            "content": "long body text ".repeat(500), "tags": ["collections", "gateway"], "project": "col-131",
            "session": "2026-11-04-a1", "created_by": "claude-code"})).await;
    }
    let (out, _) = call(&c, "orbis_search", json!({"query": "gateway"})).await;
    let tokens = out.len() / 4;
    println!("10 cards ≈ {tokens} tokens");
    assert!(tokens <= 1500, "{tokens} tokens: {} chars", out.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn recall_listed_only_with_memory() {
    let (url, got) = fake_service(2);
    let (c, _v, _d) = connect_with(Some(server(&url, "k"))).await;
    assert!(c.list_all_tools().await.unwrap().iter().any(|t| t.name == "orbis_recall"));
    let (out, err) = call(&c, "orbis_recall", json!({"query": "language", "project": "orbis"})).await;
    assert_eq!((out.as_str(), err), ("Aman prefers Rust.", false));
    assert_eq!(got.recv().unwrap().1["namespace"], "orbis");
    let (bad, _v, _d) = connect_with(Some(server(&url, "wrong"))).await;
    fails(&bad, "orbis_recall", json!({"query": "x"}), "401").await;
}

/// The whole tool list an agent pays for on every session (~4 chars/token).
#[tokio::test]
async fn tool_list_token_budget() {
    let (c, _v, _d) = connect().await;
    let tools = c.list_all_tools().await.unwrap();
    let tokens = serde_json::to_string(&tools).unwrap().len() / 4;
    println!("{} tools ≈ {tokens} tokens", tools.len());
    assert!(tokens <= 3500, "{tokens} tokens");
}

const DOC: &str = "---\ntitle: D\ntags: [work]\n---\n\n# Plan\nintro\n\n```md\n## Fake\n- [ ] in code\n```\n\n## Todo\n\n- [ ] ship it 📅 2026-02-01\n- [ ] call Sam\n\n## Notes\nalpha\n### Deep\nbeta\n\n# Other\n## Notes\ngamma\n";

async fn doc() -> (Client, Vault, tempfile::TempDir) {
    let (c, v, d) = connect().await;
    v.write_raw("notes/d.md", DOC.as_bytes()).unwrap();
    // Indexed, as the app's watcher would have.
    ok(&c, "orbis_update_card", json!({"path": "notes/d.md", "properties": {"due": "2026-03-01"}})).await;
    v.keep_change("notes/d.md").unwrap();
    (c, v, d)
}

#[tokio::test]
async fn read_outline_and_section() {
    let (c, v, _d) = doc().await;
    let p = "notes/d.md";
    let o = ok(&c, "orbis_read", json!({"path": p, "outline": true})).await;
    let heads: Vec<_> = o["outline"].as_array().unwrap().iter().map(|h| (h["heading"].as_str().unwrap(), h["line"].as_u64().unwrap())).collect();
    assert_eq!(heads, [("# Plan", 1), ("## Todo", 9), ("## Notes", 14), ("### Deep", 16), ("# Other", 19), ("## Notes", 20)]);
    assert!(o.get("content").is_none() && o["outline"][2]["chars"] == json!("## Notes\nalpha\n### Deep\nbeta\n".len()), "{o}");

    let r = ok(&c, "orbis_read", json!({"path": p, "section": "Plan > Notes"})).await;
    assert_eq!((&r["content"], &r["truncated"]), (&json!("## Notes\nalpha\n### Deep\nbeta\n"), &json!(false)));
    assert_eq!(r["revision"], v.revision(p).unwrap());
    let r = ok(&c, "orbis_read", json!({"path": p, "section": "Deep", "max_chars": 10})).await;
    assert_eq!((&r["content"], &r["more"]), (&json!("### Deep\nb"), &json!("read on with offset: 17")));
    // The line numbers in the outline are the ones offset takes.
    let r = ok(&c, "orbis_read", json!({"path": p, "offset": 9, "limit": 1})).await;
    assert_eq!((&r["content"], &r["more"]), (&json!("## Todo\n"), &json!("read on with offset: 10")));

    fails(&c, "orbis_read", json!({"path": p, "section": "Notes"}), "Plan > Notes").await;
    fails(&c, "orbis_read", json!({"path": p, "section": "Fake"}), "no heading").await;
    fails(&c, "orbis_read", json!({"path": p, "section": "# Todo"}), "## Todo").await;
    fails(&c, "orbis_read", json!({"path": p, "section": "Todo", "offset": 1}), "one of").await;
    v.write_raw("pages/x.html", b"<h1>x</h1>").unwrap();
    fails(&c, "orbis_read", json!({"path": "pages/x.html", "outline": true}), "Markdown").await;
}

#[tokio::test]
async fn edit_sections() {
    let (c, v, _d) = doc().await;
    let p = "notes/d.md";
    let original = raw(&v, p);
    let edit = |e: Value| json!({"path": p, "edits": [e]});
    for (e, why) in [
        (json!({"heading": "Notes", "new_text": "x"}), "2 headings"),
        (json!({"heading": "Fake", "new_text": "x"}), "no heading"),
        (json!({"heading": "Todo", "old_text": "a", "new_text": "x"}), "exactly one"),
        (json!({"heading": "Todo", "new_text": "x", "position": "under"}), "position"),
        (json!({"heading": "Todo"}), "new_text is missing"),
        (json!({"old_text": "intro", "new_text": "x", "position": "after"}), "position"),
    ] {
        fails(&c, "orbis_edit", edit(e), why).await;
    }
    fails(&c, "orbis_append", json!({"path": p, "content": "x", "heading": "Notes"}), "2 headings").await;
    // A later bad edit leaves the earlier one unsaved.
    fails(&c, "orbis_edit", json!({"path": p, "edits": [{"heading": "Todo", "new_text": "x"}, {"heading": "Nope", "new_text": "y"}]}), "edit 2 of 2").await;
    assert_eq!(raw(&v, p), original);
    assert!(v.agent_change(p).is_none());

    // Body replaced, heading and blank lines around it kept, subsections included.
    ok(&c, "orbis_edit", edit(json!({"heading": "Plan > Notes", "new_text": "new"}))).await;
    assert_eq!(raw(&v, p), original.replace("alpha\n### Deep\nbeta\n", "new\n"));
    ok(&c, "orbis_edit", edit(json!({"heading": "Todo", "new_text": "- [ ] one"}))).await;
    assert!(raw(&v, p).contains("## Todo\n\n- [ ] one\n\n## Notes\n"), "{}", raw(&v, p));
    // A heading line in new_text replaces the heading too.
    ok(&c, "orbis_edit", edit(json!({"heading": "Todo", "new_text": "## Done\nnone"}))).await;
    assert!(raw(&v, p).contains("```\n\n## Done\nnone\n\n## Notes\n"), "{}", raw(&v, p));
    ok(&c, "orbis_edit", edit(json!({"heading": "Done", "new_text": "## Before\nb\n\n", "position": "before"}))).await;
    ok(&c, "orbis_edit", edit(json!({"heading": "# Other", "new_text": "last", "position": "after"}))).await;
    assert!(raw(&v, p).contains("## Before\nb\n\n## Done\n") && raw(&v, p).ends_with("gamma\nlast\n"), "{}", raw(&v, p));
    assert!(v.agent_change(p).is_some());
    assert!(v.undo_change(p).unwrap());
    assert_eq!(raw(&v, p), original);

    // CRLF stays CRLF; a heading that ends the file takes a body.
    v.write_raw("notes/w.md", b"# A\r\nold\r\n\r\n# B").unwrap();
    let e = json!({"path": "notes/w.md", "edits": [{"heading": "A", "new_text": "1\n2"}, {"heading": "B", "new_text": "3"}]});
    ok(&c, "orbis_edit", e).await;
    assert_eq!(raw(&v, "notes/w.md"), "# A\r\n1\r\n2\r\n\r\n# B\r\n3\r\n");
    v.write_raw("files/t.txt", b"# A\n").unwrap();
    fails(&c, "orbis_edit", json!({"path": "files/t.txt", "edits": [{"heading": "A", "new_text": "x"}]}), "Markdown").await;
}

#[tokio::test]
async fn tasks_list_and_tick() {
    let (c, v, _d) = doc().await;
    let p = "notes/d.md";
    v.write_raw("notes/e.md", b"- [ ] later\r\n- [x] done already\r\n1. [ ] call Sam due: 2026-01-05\r\n- [ ] call Sam\r\n").unwrap();
    ok(&c, "orbis_update_card", json!({"path": "notes/e.md", "summary": "s"})).await;
    let t = ok(&c, "orbis_list", json!({"show": "tasks"})).await;
    let got: Vec<_> = t["tasks"].as_array().unwrap().iter().map(|t| (t["task"].as_str().unwrap(), t["due"].as_str().unwrap_or("-"))).collect();
    assert_eq!(got, [("call Sam due: 2026-01-05", "2026-01-05"), ("ship it 📅 2026-02-01", "2026-02-01"), ("call Sam", "2026-03-01"), ("later", "-"), ("call Sam", "-")]);
    assert_eq!(t["total"], 5, "the box inside code isn't a task");
    assert_eq!(ok(&c, "orbis_list", json!({"show": "tasks", "tag": "work"})).await["total"], 2);
    assert_eq!(ok(&c, "orbis_list", json!({"show": "tasks", "path": "notes/e.md", "limit": 1})).await["total"], 3);

    let tick = |path: &str, e: Value| json!({"path": path, "edits": [e]});
    fails(&c, "orbis_edit", tick("notes/e.md", json!({"task": "Sam", "done": true})), "lines [3, 4]").await;
    fails(&c, "orbis_edit", tick(p, json!({"task": "in code", "done": true})), "no task").await;
    fails(&c, "orbis_edit", tick(p, json!({"task": "ship it"})), "needs done").await;
    // Exact text wins over a longer task that contains it.
    ok(&c, "orbis_edit", tick("notes/e.md", json!({"task": "call Sam", "done": true}))).await;
    ok(&c, "orbis_edit", tick("notes/e.md", json!({"task": "call Sam", "line": 3, "done": true}))).await;
    assert!(raw(&v, "notes/e.md").ends_with("1. [x] call Sam due: 2026-01-05\r\n- [x] call Sam\r\n"), "{}", raw(&v, "notes/e.md"));
    let r = ok(&c, "orbis_edit", tick("notes/e.md", json!({"task": "done already", "done": true}))).await;
    assert_eq!(r["unchanged"], true);
    ok(&c, "orbis_edit", tick("notes/e.md", json!({"task": "done already", "done": false}))).await;
    assert!(raw(&v, "notes/e.md").contains("- [ ] done already\r\n"));
}

#[tokio::test]
async fn lists_search_lines_backlinks() {
    let (c, v, _d) = doc().await;
    let t = ok(&c, "orbis_list", json!({"show": "tags"})).await;
    assert_eq!(t, json!({"tags": {"work": 1}, "total": 1}));
    assert!(paths(&ok(&c, "orbis_list", json!({"since": "2999-01-01"})).await).is_empty());
    assert_eq!(paths(&ok(&c, "orbis_list", json!({"since": "2000-01-01T00:00:00Z"})).await), ["notes/d.md"]);
    assert!(paths(&ok(&c, "orbis_list", json!({"since": "2999-01-01", "property": "due"})).await).is_empty());
    fails(&c, "orbis_list", json!({"since": "yesterday"}), "YYYY-MM-DD").await;
    fails(&c, "orbis_list", json!({"show": "folders"}), "tags or tasks").await;

    let s = ok(&c, "orbis_search", json!({"query": "gamma"})).await;
    assert_eq!((&s["results"][0]["line"], &s["results"][0]["match"]), (&json!(21), &json!("gamma")));

    ok(&c, "orbis_write", json!({"title": "ref", "summary": "s", "content": "why: see [[d]] first"})).await;
    let n = ok(&c, "orbis_neighbors", json!({"path": "notes/d.md"})).await;
    assert_eq!(n["backlinks"], json!([{"path": "notes/ref.md", "line": "why: see [[d]] first"}]));

    // Section reads still work on a note whose properties block is CRLF.
    v.write_raw("notes/w.md", b"---\r\ntitle: W\r\n---\r\n\r\n# A\r\nx\r\n").unwrap();
    let r = ok(&c, "orbis_read", json!({"path": "notes/w.md", "section": "A"})).await;
    assert_eq!(r["content"], "# A\r\nx\r\n");

    // What wasn't looked at is named.
    assert!(ok(&c, "orbis_search", json!({"query": "zebra"})).await.get("partly").is_none());
    ok(&c, "orbis_write", json!({"title": "long", "summary": "s", "content": format!("{}zebra #late", "word\n".repeat(60_000))})).await;
    let s = ok(&c, "orbis_search", json!({"query": "zebra"})).await;
    assert!(paths(&s).is_empty() && s["partly"].as_str().unwrap().contains("notes/long.md"), "{s}");
    let t = ok(&c, "orbis_list", json!({"show": "tags"})).await;
    assert!(t["tags"].get("late").is_none() && t["partly"].as_str().unwrap().contains("notes/long.md"), "{t}");
    std::fs::remove_file(v.root.join("notes/ref.md")).unwrap();
    let t = ok(&c, "orbis_list", json!({"show": "tasks"})).await;
    assert_eq!(t["unread"], "couldn't be read: notes/ref.md");
}

#[test]
fn a_long_list_of_paths_is_cut_short() {
    let some = |n: usize| some_of(&(1..=n).map(|i| format!("{i}.md")).collect::<Vec<_>>());
    assert_eq!((some(0), some(3).unwrap().as_str(), some(5).unwrap().as_str()), (None, "1.md, 2.md, 3.md", "1.md, 2.md, 3.md and 2 more"));
}

/// Two agents, each with its own server, on one folder.
#[tokio::test(flavor = "multi_thread")]
async fn two_agents_editing_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path().join("vault")).unwrap();
    let body: String = (0..10).map(|i| format!("## S{i}\nold\n\n- [ ] t{i}\n\n")).collect();
    v.write_raw("notes/p.md", body.as_bytes()).unwrap();
    let (a, b) = (Arc::new(claude_code(v.clone()).await), Arc::new(claude_code(v.clone()).await));
    let rev = v.revision("notes/p.md").unwrap();
    let tasks: Vec<_> = (0..10)
        .map(|i| {
            let (a, b) = (a.clone(), b.clone());
            tokio::spawn(async move {
                let section = json!({"path": "notes/p.md", "edits": [{"heading": format!("S{i}"), "new_text": format!("new{i}\n\n- [ ] t{i}")}]});
                let tick = json!({"path": "notes/p.md", "edits": [{"task": format!("t{i}"), "done": true}]});
                ok(&a, "orbis_edit", section).await;
                ok(&b, "orbis_edit", tick).await;
            })
        })
        .collect();
    for t in tasks {
        t.await.unwrap();
    }
    let out = raw(&v, "notes/p.md");
    for i in 0..10 {
        assert!(out.contains(&format!("## S{i}\nnew{i}\n\n- [x] t{i}\n")), "lost {i}: {out}");
    }
    // A stale revision is refused, so neither agent overwrites blind.
    let stale = json!({"path": "notes/p.md", "revision": rev, "edits": [{"heading": "S0", "new_text": "mine"}]});
    fails(&b, "orbis_edit", stale, "changed since").await;
    fails(&b, "orbis_append", json!({"path": "notes/p.md", "content": "x", "revision": rev}), "changed since").await;
    assert_eq!(raw(&v, "notes/p.md"), out);
}

#[tokio::test]
async fn resources_and_prompts() {
    let (c, v, _d) = doc().await;
    let all = c.list_all_resources().await.unwrap();
    assert_eq!((all[0].uri.as_str(), all[0].name.as_str()), ("orbis://notes/d.md", "D"));
    let r = c.read_resource(rmcp::model::ReadResourceRequestParams::new("orbis://notes/d.md")).await.unwrap();
    assert!(serde_json::to_string(&r).unwrap().contains("call Sam"));
    assert!(c.read_resource(rmcp::model::ReadResourceRequestParams::new("orbis://../secret.md")).await.is_err());
    std::fs::write(v.root.join("notes/old.txt"), b"caf\xe9").unwrap();
    let said = c.read_resource(rmcp::model::ReadResourceRequestParams::new("orbis://notes/old.txt")).await.unwrap_err().to_string();
    assert!(said.contains("UTF-8") && said.contains("can't be read"), "{said}");
    let old = ok(&c, "orbis_read", json!({"path": "notes/old.txt"})).await;
    assert!(old["warning"].as_str().unwrap().contains("UTF-8"), "{old}");
    assert!(ok(&c, "orbis_read", json!({"path": "notes/d.md"})).await.get("warning").is_none());
    let names: Vec<_> = c.list_all_prompts().await.unwrap().into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["load-context", "save-learnings"]);
    let p = c.get_prompt(rmcp::model::GetPromptRequestParams::new("load-context")).await.unwrap();
    assert!(serde_json::to_string(&p).unwrap().contains("orbis_search"));
}
