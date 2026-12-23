use rmcp::RoleClient;
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};
use rmcp::service::RunningService;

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
