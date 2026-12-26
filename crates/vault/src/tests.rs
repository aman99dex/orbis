use super::*;

fn open() -> (tempfile::TempDir, Vault) {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    (d, v)
}

fn card(path: &str) -> Card {
    Card { path: path.into(), ..Default::default() }
}

#[test]
fn resolve_rejects_escapes_and_private_files() {
    let (_d, v) = open();
    for bad in [
        "", ".", "/", "../x", "notes/../../x", r"..\x", "/etc/passwd", ".orbis", ".orbis/index.db",
        ".ORBIS/index.db", ".orbis./x", "notes/../.orbis/meta/a", "ORBIS~1/index.db", "notes/a.md.", "notes/a.md ",
        "notes/a\0.md", r"\\server\share",
    ] {
        assert!(v.resolve(bad).is_err(), "{bad:?} should be rejected");
    }
    // A colon is an ordinary character except on Windows.
    assert_eq!(v.resolve("notes/10:30.md").is_err(), cfg!(windows));
    assert!(v.resolve(r"C:\x").is_err());
    assert_eq!(v.resolve("notes/a/b.md").unwrap(), v.root.join("notes/a/b.md"));
    assert_eq!(v.read("notes/none.md").unwrap_err().to_string(), "open notes/none.md");
}

#[test]
fn markdown_card_round_trip() {
    let (_d, v) = open();
    let c = Card {
        title: "Gateway".into(),
        summary: "Order of work".into(),
        tags: vec!["col-131".into()],
        project: "col".into(),
        session: "s1".into(),
        ..card("notes/gw.md")
    };
    let body = "---\ntitle: stale\n---\n# Gateway\nSee [[arch]] and [plan](../pages/my%20plan.html) and https://x.com.\n";
    v.write(c, body.as_bytes()).unwrap();
    let (c, text) = v.read("notes/gw.md").unwrap();
    assert_eq!((c.title.as_str(), c.summary.as_str(), c.kind.as_str()), ("Gateway", "Order of work", "note"));
    assert!(text.starts_with("# Gateway") && !text.contains("stale"));
    assert_eq!(c.links, ["[[arch]]", "pages/my plan.html"]);
    // Links that are already in the body don't get copied into frontmatter.
    v.save_card(c).unwrap();
    assert!(!String::from_utf8(v.read_raw("notes/gw.md").unwrap()).unwrap().contains("links:"));
}

#[test]
fn unknown_frontmatter_survives_card_and_agent_writes() {
    let (_d, v) = open();
    v.write_raw("notes/o.md", b"---\naliases: [x, y]\ntags: a, b\ndue: 2026-01-02\n---\nbody\n").unwrap();
    let (mut c, _) = v.read("notes/o.md").unwrap();
    assert_eq!(c.tags, ["a", "b"]);
    c.title = "New".into();
    v.save_card(c.clone()).unwrap();
    v.write(c, b"new body").unwrap();
    let raw = String::from_utf8(v.read_raw("notes/o.md").unwrap()).unwrap();
    assert!(raw.contains("aliases:") && raw.contains("due: 2026-01-02") && raw.contains("title: New"), "{raw}");
    assert!(raw.ends_with("new body"));
}

#[test]
fn broken_frontmatter_is_never_overwritten_by_a_card_save() {
    let (_d, v) = open();
    let raw = b"---\ntitle: [oops\n---\nbody";
    v.write_raw("notes/b.md", raw).unwrap();
    assert!(v.read("notes/b.md").is_ok());
    assert!(v.save_card(Card { title: "x".into(), ..card("notes/b.md") }).is_err());
    assert_eq!(v.read_raw("notes/b.md").unwrap(), raw);
}

#[test]
fn sidecar_for_other_files() {
    let (_d, v) = open();
    let html = br#"<html><title>Report</title><body><a href="/notes/gw.md">gw</a></body></html>"#;
    v.write(Card { summary: "Q3".into(), ..card("pages/r.html") }, html).unwrap();
    let (c, _) = v.read("pages/r.html").unwrap();
    assert_eq!((c.title.as_str(), c.summary.as_str(), c.kind.as_str()), ("Report", "Q3", "page"));
    assert_eq!(c.links, ["notes/gw.md"]);
    assert_eq!(v.read_raw("pages/r.html").unwrap(), html);
    assert_eq!(v.rename("pages/r.html", "pages/sub/s.html").unwrap(), "pages/sub/s.html");
    assert_eq!(v.read("pages/sub/s.html").unwrap().0.summary, "Q3");
}

#[test]
fn history_restores_and_is_capped() {
    let (_d, v) = open();
    for i in 0..25 {
        v.write(card("notes/h.md"), format!("v{i}").as_bytes()).unwrap();
    }
    let ids = v.history("notes/h.md").unwrap();
    assert_eq!(ids.len(), MAX_HISTORY);
    v.restore("notes/h.md", &ids[0]).unwrap();
    assert_eq!(v.read("notes/h.md").unwrap().1, "v23");
    assert!(v.restore("notes/h.md", "../../x").is_err());
    v.rename("notes/h.md", "notes/moved/i.md").unwrap();
    assert_eq!(v.history("notes/moved/i.md").unwrap().len(), MAX_HISTORY);
    assert!(v.history("notes/h.md").unwrap().is_empty());
}

#[test]
fn stale_revision_is_refused() {
    let (_d, v) = open();
    v.write_raw("notes/r.md", b"one").unwrap();
    let r = v.revision("notes/r.md").unwrap();
    v.check_revision("notes/r.md", &r).unwrap();
    v.write_raw("notes/r.md", b"two").unwrap();
    assert!(v.check_revision("notes/r.md", &r).is_err());
}

#[test]
fn rename_never_overwrites() {
    let (_d, v) = open();
    v.write_raw("notes/a.md", b"a").unwrap();
    v.write_raw("notes/b.md", b"b").unwrap();
    assert!(v.rename("notes/a.md", "notes/b.md").is_err());
    assert!(v.rename("notes/a.md", "../a.md").is_err());
    assert_eq!(v.read_raw("notes/b.md").unwrap(), b"b");
}

#[test]
fn import_picks_folder_and_free_name() {
    let (_d, v) = open();
    let out = tempfile::tempdir().unwrap();
    let pdf = out.path().join("Scan.PDF");
    fs::write(&pdf, b"%PDF-1.4").unwrap();
    let a = v.import(&pdf, Card { summary: "scan".into(), ..Default::default() }).unwrap();
    let b = v.import(&pdf, Card::default()).unwrap();
    assert_eq!((a.path.as_str(), b.path.as_str()), ("pdfs/Scan.PDF", "pdfs/Scan-2.PDF"));
    assert_eq!((a.kind.as_str(), a.summary.as_str(), a.title.as_str()), ("pdf", "scan", "Scan"));
    let md = out.path().join("n.md");
    fs::write(&md, "---\ntitle: Mine\n---\nhi").unwrap();
    assert_eq!(v.import(&md, Card::default()).unwrap().title, "Mine");
}

#[test]
fn walk_skips_hidden() {
    let (_d, v) = open();
    v.write_raw("notes/a.md", b"a").unwrap();
    fs::write(v.root.join("notes/.hidden"), "x").unwrap();
    fs::create_dir_all(v.root.join("web/node_modules/x")).unwrap();
    fs::write(v.root.join("web/node_modules/x/a.js"), "x").unwrap();
    v.write_raw("crab/target/debug/a.txt", b"x").unwrap();
    v.write_raw("crab/Cargo.toml", b"").unwrap();
    v.write_raw("plans/target/b.md", b"x").unwrap();
    let mut seen = vec![];
    v.walk(|r, _| {
        seen.push(r);
        Ok(())
    })
    .unwrap();
    assert_eq!(seen, ["crab/Cargo.toml", "notes/a.md", "plans/target/b.md"]);
    assert!(!v.folders().unwrap().contains(&"crab/target".to_string()));
}

#[test]
fn text_helpers() {
    assert_eq!(slug("COL-131: Gateway Plan!"), "col-131-gateway-plan");
    assert_eq!(slug("  "), "untitled");
    assert!(!slug("हिन्दी नोट").is_empty());
    assert_eq!(split_frontmatter("---\nno end"), ("", "---\nno end"));
    assert_eq!(split_frontmatter("---\r\na: 1\r\n---\r\nb"), ("a: 1\r\n", "b"));
    assert_eq!(plain_text("a.html", "<style>x{}</style><b>hi</b>\n there"), "hi there");
    let d = r#"{"elements":[{"text":"Load balancer"},{"text":"gone","isDeleted":true},{"type":"arrow"}]}"#;
    assert_eq!(plain_text("files/a.excalidraw", d), "Load balancer");
    let short = r#"{"elements":[{"type":"rectangle","label":{"text":"Gateway"}},{"type":"text","text":"Ca\nche","originalText":"Cache"}]}"#;
    assert_eq!(plain_text("files/a.excalidraw", short), "Gateway Cache");
    assert_eq!(crate::type_of("artifacts/a.excalidraw"), "drawing");
}

#[test]
fn existing_folder_is_left_as_it_is() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir(d.path().join("Daily")).unwrap();
    fs::write(d.path().join("Home.md"), "# Home").unwrap();
    let v = Vault::open(d.path()).unwrap();
    assert_eq!(v.folders().unwrap(), ["Daily"]);
    assert_eq!(v.read("Home.md").unwrap().0.kind, "note");
    assert_eq!(v.new_path("note", None, "Home.md"), "Home-2.md");
    assert_eq!(v.new_path("note", Some("Daily"), "x.md"), "Daily/x.md");
    v.create_folder("Daily/2027").unwrap();
    assert!(v.create_folder("Daily").is_err() && v.create_folder("../x").is_err());
    let (_d, v) = open();
    assert_eq!(v.new_path("note", None, "x.md"), "notes/x.md");
}

#[test]
fn agent_changes_keep_undo_and_expire() {
    let (_d, v) = open();
    let edit = |text: &str| {
        v.snapshot("notes/a.md").unwrap();
        v.write_raw("notes/a.md", text.as_bytes()).unwrap();
        v.mark_agent("notes/a.md", "claude-code", false).unwrap();
    };
    let text = |p: &str| String::from_utf8(v.read_raw(p).unwrap()).unwrap();
    v.write_raw("notes/a.md", b"mine").unwrap();
    // Two edits in a row, then more than the history cap: undo goes back to the person's text.
    for i in 0..30 {
        edit(&format!("agent {i}"));
    }
    assert_eq!(v.agent_changes().len(), 1);
    v.rename("notes/a.md", "notes/b.md").unwrap();
    assert_eq!(v.agent_changes()[0].path, "notes/b.md");
    v.rename("notes/b.md", "notes/a.md").unwrap();
    assert!(v.undo_change("notes/a.md").unwrap());
    assert_eq!(text("notes/a.md"), "mine");
    assert!(v.agent_changes().is_empty());
    // Editing after the agent accepts its change, and the next one starts from there.
    edit("agent");
    v.write_raw("notes/a.md", b"mine 2").unwrap();
    assert!(v.agent_changes().is_empty() && v.undo_change("notes/a.md").is_err());
    edit("agent again");
    v.undo_change("notes/a.md").unwrap();
    assert_eq!(text("notes/a.md"), "mine 2");
    edit("fine");
    v.keep_change("notes/a.md").unwrap();
    assert!(v.agent_change("notes/a.md").is_none());
    v.write_raw("notes/new.md", b"x").unwrap();
    v.mark_agent("notes/new.md", "cursor", true).unwrap();
    assert_eq!(v.agent_change("notes/new.md").unwrap().base, None);
}

#[test]
fn saving_waits_for_a_reader() {
    let (_d, v) = open();
    v.write_raw("notes/a.md", b"old").unwrap();
    let reader = fs::File::open(v.root.join("notes/a.md")).unwrap();
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        drop(reader);
    });
    v.write_raw("notes/a.md", b"new").unwrap();
    t.join().unwrap();
    assert_eq!(v.read_raw("notes/a.md").unwrap(), b"new");
}

#[test]
fn titles_and_summaries_from_the_text() {
    assert_eq!(text::default_title("work/Plan.view.json", "{}"), "Plan");
    assert_eq!(text::default_title("templates/meeting.md", "# {{title}}\n"), "meeting");
    let (_d, v) = open();
    let card = |p: &str, s: &str| {
        v.write_raw(p, s.as_bytes()).unwrap();
        v.read(p).unwrap().0
    };
    let c = card("notes/a.md", "# Plan\n\nSee [[Long|the long one]] and [page](x.html).\n\n---\n\n## Next\n- [ ] **first** `task`\n");
    assert_eq!((c.title.as_str(), c.summary.as_str()), ("Plan", "See the long one and page. Next first task"));
    assert_eq!(card("notes/untitled.md", "# ").title, "untitled");
    assert_eq!(card("files/style.css", "a{}").title, "style.css");
}

#[test]
fn a_leading_rule_or_broken_yaml_is_never_dropped() {
    let (_d, v) = open();
    let save = |p: &str, s: &[u8]| {
        v.write(Card { path: p.into(), created_by: "agent".into(), ..Default::default() }, s).unwrap();
        v.read_raw(p).unwrap()
    };
    let rule = "---\n\nIntro that matters.\n\n---\n\nSecond part.\n";
    let out = String::from_utf8(save("notes/a.md", rule.as_bytes())).unwrap();
    assert!(out.starts_with("---\ncreated_by: agent\n---\n") && out.ends_with(rule), "{out}");
    assert!(v.read("notes/a.md").unwrap().1.contains("Intro that matters."));
    // Meant as frontmatter, but not YAML: kept byte for byte, and card saves refuse.
    let broken = "---\ntitle: Plan: phase 2\nstatus: active\n---\nx\n";
    assert_eq!(save("notes/b.md", broken.as_bytes()), broken.as_bytes());
    assert!(v.set_title("notes/b.md", "New").unwrap_err().to_string().contains("YAML"));
    // Not UTF-8.
    assert_eq!(save("notes/c.md", b"Caf\xe9"), b"Caf\xe9");
}

#[test]
fn card_changes_touch_only_their_own_lines() {
    let (_d, v) = open();
    let note = "---\r\n# mine\r\nversion: 1.10\r\ntags:\r\n  - a\r\n  - b\r\nlinks:\r\n- notes/x.md\r\naliases: [q]\r\n---\r\n\r\nText [y](y.md)\r\n";
    v.write_raw("notes/a.md", note.as_bytes()).unwrap();
    let text = || String::from_utf8(v.read_raw("notes/a.md").unwrap()).unwrap();
    v.save_card(v.read("notes/a.md").unwrap().0).unwrap();
    assert_eq!(text(), note, "nothing changed, nothing written");
    v.set_title("notes/a.md", "Yes: a title").unwrap();
    assert_eq!(text(), note.replace("aliases: [q]\r\n", "aliases: [q]\r\ntitle: 'Yes: a title'\r\n"));
    assert_eq!(v.history("notes/a.md").unwrap().len(), 1);
    let c = v.read("notes/a.md").unwrap().0;
    v.save_card(Card { tags: vec!["z".into()], title: String::new(), ..c }).unwrap();
    assert_eq!(text(), note.replace("tags:\r\n  - a\r\n  - b\r\n", "tags:\r\n- z\r\n"));
    let retitle = |s: &str| {
        v.write_raw("notes/f.md", s.as_bytes()).unwrap();
        let res = v.set_title("notes/f.md", "New").map(|()| String::from_utf8(v.read_raw("notes/f.md").unwrap()).unwrap());
        res.inspect_err(|_| assert_eq!(v.read_raw("notes/f.md").unwrap(), s.as_bytes()))
    };
    for (from, to) in [
        ("---\n# c\nversion: 1.10\n\"title\": Old\nid: 007\n---\nb\n", "---\n# c\nversion: 1.10\ntitle: New\nid: 007\n---\n\nb\n"),
        ("---\ntitle : Old\n  # keep me\nt: 1\n---\nb", "---\ntitle: New\n  # keep me\nt: 1\n---\n\nb"),
        ("---\ntitle: |\n  Old\n\n  more\ntitled: 1.0\n---\n", "---\ntitle: New\ntitled: 1.0\n---\n"),
        ("---\ntitle: Old\n--- \nbody\n", "---\ntitle: New\n---\n\nbody\n"),
        ("\u{FEFF}---\njust text\n---\n# H", "\u{FEFF}---\ntitle: New\n---\n\n---\njust text\n---\n# H"),
        ("---\n# Day one\n\n---\nrest\n", "---\ntitle: New\n---\n\n---\n# Day one\n\n---\nrest\n"),
    ] {
        assert_eq!(retitle(from).unwrap(), to);
    }
    // What line edits can't do safely is refused, not rewritten.
    for odd in ["---\n{title: Old, v: 1.10} # c\n---\nb\n", "---\ntitle: &t Old\nalias: *t\n---\nb\n", "---\n# c\ntitle: a: b\n---\n"] {
        assert!(retitle(odd).is_err(), "{odd}");
    }
    // Replacing a note keeps the properties it left out, as they were written.
    v.write_raw("notes/g.md", b"---\nrating: 1.50 # good\n---\nold\n").unwrap();
    v.write(Card { path: "notes/g.md".into(), ..Default::default() }, b"new\n").unwrap();
    assert_eq!(v.read_raw("notes/g.md").unwrap(), b"---\nrating: 1.50 # good\n---\n\nnew\n");
}

#[test]
fn renaming_only_the_case_never_overwrites() {
    let (_d, v) = open();
    v.write_raw("notes/Todo.md", b"one").unwrap();
    let one_file = v.root.join("notes/todo.md").exists();
    if !one_file {
        v.write_raw("notes/todo.md", b"two").unwrap();
        assert!(v.rename("notes/Todo.md", "notes/todo.md").is_err());
        assert_eq!(v.read_raw("notes/todo.md").unwrap(), b"two");
    } else {
        v.rename("notes/Todo.md", "notes/todo.md").unwrap();
        assert_eq!(fs::read_dir(v.root.join("notes")).unwrap().next().unwrap().unwrap().file_name(), "todo.md");
    }
}

#[test]
#[cfg(unix)]
fn renaming_a_link_onto_its_target_is_refused() {
    let (_d, v) = open();
    v.write_raw("notes/todo.md", b"precious").unwrap();
    for name in ["notes/link.md", "notes/TODO.md"] {
        if std::os::unix::fs::symlink("todo.md", v.root.join(name)).is_ok() {
            assert!(v.rename(name, "notes/todo.md").is_err());
        }
    }
    assert_eq!(v.read_raw("notes/todo.md").unwrap(), b"precious");
}

#[test]
fn links_cannot_lead_outside_or_into_hidden_folders() {
    let (_d, v) = open();
    let out = tempfile::tempdir().unwrap();
    fs::write(out.path().join("secret.md"), "s").unwrap();
    fs::create_dir(v.root.join(".git")).unwrap();
    let link = |to: &std::path::Path, name: &str| {
        let at = name.split('/').fold(v.root.clone(), |p, n| p.join(n)); // mklink takes "/" for an option
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, at).unwrap();
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at).arg(to).output().unwrap().status.success());
    };
    link(out.path(), "notes/out");
    link(&v.root.join(".git"), "notes/git");
    for bad in ["notes/out/secret.md", "notes/out/new.md", "notes/out/a/b.md", "notes/git/config"] {
        assert!(v.read_raw(bad).is_err() && v.write_raw(bad, b"x").is_err(), "{bad}");
        assert!(v.read(bad).is_err() && v.write(Card { path: bad.into(), ..Default::default() }, b"x").is_err(), "{bad}");
    }
    assert!(!out.path().join("new.md").exists());
}

#[test]
fn the_lock_serialises_separate_openers() {
    let (_d, v) = open();
    v.write_raw("notes/a.md", b"").unwrap();
    let ts: Vec<_> = (0..4)
        .map(|_| {
            let v = Vault::open(&v.root).unwrap(); // its own file handle, as another process has
            std::thread::spawn(move || {
                for _ in 0..15 {
                    let _l = v.lock().unwrap();
                    let mut t = v.read_raw("notes/a.md").unwrap();
                    t.push(b'x');
                    v.write_raw("notes/a.md", &t).unwrap();
                }
            })
        })
        .collect();
    ts.into_iter().for_each(|t| t.join().unwrap());
    assert_eq!(v.read_raw("notes/a.md").unwrap().len(), 60);
}

#[test]
fn a_property_change_touches_only_its_own_lines() {
    let (_d, v) = open();
    let raw = |v: &Vault| String::from_utf8(v.read_raw("notes/p.md").unwrap()).unwrap();
    let start = "---\r\n# keep me\r\nversion: 1.10\r\nstatus: todo\r\ndue: 2026-01-02\r\n---\r\n\r\nbody\r\n";
    v.write_raw("notes/p.md", start.as_bytes()).unwrap();
    assert!(v.set_property("notes/p.md", "status", Some(&"done".into())).unwrap());
    assert_eq!(raw(&v), start.replace("status: todo", "status: done"));
    assert!(!v.set_property("notes/p.md", "status", Some(&"done".into())).unwrap());
    assert_eq!(v.history("notes/p.md").unwrap().len(), 1);
    v.set_property("notes/p.md", "rating", Some(&5.into())).unwrap();
    v.set_property("notes/p.md", "who", Some(&serde_json::json!(["a", "b"]))).unwrap();
    v.set_property("notes/p.md", "due", None).unwrap();
    let (_, _, p) = v.read_all("notes/p.md").unwrap();
    assert_eq!(serde_json::Value::Object(p), serde_json::json!({"version": 1.1, "status": "done", "rating": 5, "who": ["a", "b"]}));
    assert!(raw(&v).contains("# keep me\r\nversion: 1.10\r\n") && !raw(&v).replace("\r\n", "").contains('\n'));

    v.write_raw("notes/p.md", b"# Plain\n").unwrap();
    v.set_property("notes/p.md", "done", Some(&true.into())).unwrap();
    assert_eq!(raw(&v), "---\ndone: true\n---\n\n# Plain\n");
    v.set_property("notes/p.md", "done", None).unwrap();
    assert_eq!(raw(&v), "# Plain\n");

    assert!(v.set_property("notes/p.md", "title", Some(&"x".into())).is_err());
    assert!(v.set_property("notes/p.md", "a\nb", Some(&"x".into())).is_err());
    for bad in ["---\n{a: 1}\n---\n", "---\na: [\n---\n"] {
        v.write_raw("notes/p.md", bad.as_bytes()).unwrap();
        assert!(v.set_property("notes/p.md", "a", Some(&"2".into())).is_err(), "{bad:?}");
        assert_eq!(raw(&v), bad);
    }
}

#[test]
fn rename_keeps_links_working() {
    let (_d, v) = open();
    let put = |p: &str, s: &str| {
        std::fs::create_dir_all(v.root.join(p).parent().unwrap()).unwrap();
        v.write_raw(p, s.as_bytes()).unwrap();
    };
    let raw = |p: &str| String::from_utf8(v.read_raw(p).unwrap()).unwrap();
    put("notes/plan.md", "# Plan\n[me](plan.md) [other](other.md) [[other]]\n");
    put("notes/other.md", "other");
    put("work/plan.md", "a second plan");
    let code = "`[[plan]]` and ``[x](plan.md)``\n\n```\n[[plan]]\n```\n\n    [[plan]]\n";
    let links = "[[plan]] [[Plan#A b|alias]] | [[plan\\|t]] ![[plan.md]]\r\n[a](plan.md#x) [b](./plan.md) [c](<plan.md>) [w](https://plan.md)\r\n- item\r\n\r\n    [[notes/plan]]\r\n[r]: plan.md\r\n";
    put("notes/hub.md", &format!("---\nlinks:\n- notes/plan.md\nup: '[[plan]]'\n---\n{links}{code}"));
    put("work/w.md", "[[plan]] [[notes/plan]] [up](../notes/plan.md)\n");
    v.write_raw("notes/latin.md", b"[[plan]] \xff").unwrap();

    let r = v.rename_linked("notes/plan.md", "notes/archive/big plan.md").unwrap();
    assert_eq!(r.path, "notes/archive/big plan.md");
    let want = "[[big plan]] [[big plan#A b|alias]] | [[big plan\\|t]] ![[big plan.md]]\r\n[a](archive/big%20plan.md#x) [b](./archive/big%20plan.md) [c](<archive/big plan.md>) [w](https://plan.md)\r\n- item\r\n\r\n    [[notes/archive/big plan]]\r\n[r]: archive/big%20plan.md\r\n";
    assert_eq!(raw("notes/hub.md"), format!("---\nlinks:\n- notes/archive/big plan.md\nup: '[[big plan]]'\n---\n{want}{code}"));
    // [[plan]] beside work/plan.md meant that one, and still does.
    assert_eq!(raw("work/w.md"), "[[plan]] [[notes/archive/big plan]] [up](../notes/archive/big%20plan.md)\n");
    // The moved note's own links follow it.
    assert_eq!(raw("notes/archive/big plan.md"), "# Plan\n[me](big%20plan.md) [other](../other.md) [[other]]\n");
    assert_eq!(v.read_raw("notes/latin.md").unwrap(), b"[[plan]] \xff");
    assert_eq!(r.updated, ["notes/archive/big plan.md", "notes/hub.md", "work/w.md"]);
    assert_eq!(v.history("notes/hub.md").unwrap().len(), 1);

    put("fm.md", "---\nlinks: ['[[todo.txt]]', todo.txt]\n---\n");
    put("todo.txt", "");
    v.rename_linked("todo.txt", "done.txt").unwrap();
    assert_eq!(raw("fm.md"), "---\nlinks: ['[[done.txt]]', done.txt]\n---\n");

    // A rename must not steal another file's bare link.
    put("x/a/todo.md", "");
    put("y.md", "");
    put("z.md", "[[todo]]");
    v.rename_linked("y.md", "todo.md").unwrap();
    assert_eq!(raw("z.md"), "[[x/a/todo]]");

    let (linked, mentions) = v.references("notes/other.md", "other", &["notes/archive/big plan.md".into()], &["notes/hub.md".into()]).unwrap();
    assert!(linked[0].line.contains("[other](../other.md)") && mentions.is_empty());
    put("work/w.md", "`other` another\nthe Other thing\n");
    let (_, m) = v.references("notes/other.md", "other", &[], &["work/w.md".into()]).unwrap();
    assert_eq!(m[0].line, "the Other thing");

    // A long line is cut between words, unless it has none to cut between.
    let line = |s: &str| { put("work/w.md", s); v.references("notes/other.md", "other", &[], &["work/w.md".into()]).unwrap().1[0].line.clone() };
    let long = line(&format!("Clay to the north, sand by the wall{}. Used in other, {}", " of the shed".repeat(3), "and more words ".repeat(20)));
    assert!(long.starts_with("…by the wall of the shed") && long.ends_with(" words and…"), "{long}");
    let none = line(&format!("{}“other” {}", "é".repeat(90), "字".repeat(300)));
    assert!(none.starts_with("…é") && none.contains("other") && none.chars().count() <= 162, "{none}");
}

#[test]
fn renames_never_break_what_links_there() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    let raw = |p: &str| String::from_utf8(v.read_raw(p).unwrap()).unwrap();
    v.write_raw("notes/b.md", b"b\n").unwrap();
    let a = "---\ntitle: A\nlinks: [notes/b.md]\n---\nsee [[b]]\n";
    v.write_raw("notes/a.md", a.as_bytes()).unwrap();
    // A link can't name these, so the rename is refused before anything changes.
    for bad in ["notes/Issue #4.md", "notes/Plan [v2].md"] {
        assert!(v.rename_linked("notes/b.md", bad).is_err(), "{bad}");
    }
    assert_eq!(raw("notes/a.md"), a);
    v.rename_linked("notes/b.md", "notes/Plan, it's v2.md").unwrap();
    assert_eq!(raw("notes/a.md"), "---\ntitle: A\nlinks: [\"notes/Plan, it's v2.md\"]\n---\nsee [[Plan, it's v2]]\n");
    assert_eq!(v.read("notes/a.md").unwrap().0.links[0], "notes/Plan, it's v2.md");
    v.set_title("notes/a.md", "New").unwrap();
    // The card's own list survives a card save, though the text has the link too.
    assert!(raw("notes/a.md").contains("links: [\"notes/Plan, it's v2.md\"]"), "{}", raw("notes/a.md"));

    // An agent's rewrite, then a rename that touches the same note: Undo still leads back.
    v.write_raw("notes/c.md", b"mine [[d]]\n").unwrap();
    v.write_raw("notes/d.md", b"d\n").unwrap();
    v.snapshot("notes/c.md").unwrap();
    v.write_raw("notes/c.md", b"rewritten [[d]]\n").unwrap();
    v.mark_agent("notes/c.md", "agent", false).unwrap();
    v.rename_linked("notes/d.md", "notes/e.md").unwrap();
    v.undo_change("notes/c.md").unwrap();
    assert_eq!(raw("notes/c.md"), "mine [[d]]\n");
}

#[test]
fn versions_from_a_clock_ahead_do_not_win() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    v.write_raw("notes/a.md", b"cat today\n").unwrap();
    let h = v.root.join(".orbis/history/notes/a.md.versions");
    std::fs::create_dir_all(&h).unwrap();
    std::fs::write(h.join("20990101T000000000000Z"), "last month\n").unwrap();
    let find = Find { text: "cat".into(), ..Default::default() };
    let revision = v.revision("notes/a.md").unwrap();
    let out = v.replace(&find, "dog", &[Pick { path: "notes/a.md".into(), revision, lines: vec![0] }]).unwrap();
    assert_eq!(v.read_raw("notes/a.md").unwrap(), b"dog today\n");
    v.undo_rewrite(&out.changed);
    assert_eq!(v.read_raw("notes/a.md").unwrap(), b"cat today\n");
}

#[test]
fn read_only_files_stay() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    v.write_raw("notes/a.md", b"keep\n").unwrap();
    let p = v.root.join("notes/a.md");
    let mut perm = std::fs::metadata(&p).unwrap().permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&p, perm).unwrap();
    assert!(v.write_raw("notes/a.md", b"lost\n").unwrap_err().to_string().contains("read-only"));
    assert_eq!(v.read_raw("notes/a.md").unwrap(), b"keep\n");
    #[cfg(windows)] // or the temporary folder can't be removed
    {
        let mut perm = std::fs::metadata(&p).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        std::fs::set_permissions(&p, perm).unwrap();
    }
}

#[cfg(target_os = "linux")]
#[test]
fn renames_the_right_one_of_two_cases() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    v.write_raw("notes/Ideas.md", b"upper").unwrap();
    v.write_raw("notes/ideas.md", b"lower").unwrap();
    v.rename_linked("notes/ideas.md", "notes/moved.md").unwrap();
    assert_eq!(v.read_raw("notes/moved.md").unwrap(), b"lower");
    assert_eq!(v.read_raw("notes/Ideas.md").unwrap(), b"upper");
}

#[test]
fn folders_move_with_everything_in_them() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    let raw = |p: &str| String::from_utf8(v.read_raw(p).unwrap()).unwrap();
    v.write_raw("Work/a.md", b"see [b](deep/b.md), [[c]] and [out](../notes/out.md)\n").unwrap();
    v.write_raw("Work/deep/b.md", b"back to [a](../a.md)\n").unwrap();
    v.write_raw("notes/c.md", b"---\nlinks: [Work/a.md, Work/deep/b.md]\n---\nto [[Work/a]] and [b](../Work/deep/b.md)\n").unwrap();
    v.write_raw("notes/out.md", b"x\n").unwrap();
    v.write_raw("Work/pic.txt", b"t").unwrap();
    v.set_title("Work/pic.txt", "Picture").unwrap();
    v.snapshot("Work/a.md").unwrap();

    assert!(v.rename_folder("Work", "Work/deep/x").is_err() && v.rename_folder("Work", "notes").is_err());
    assert!(v.rename_folder("Work", "../out").is_err() && v.rename_folder("Work", ".git").is_err() && v.rename_folder("Work", "a#b").is_err());
    let (done, moves) = v.rename_folder("Work", "Archive/Old work").unwrap();
    assert_eq!((done.path.as_str(), moves.len(), done.failed.len()), ("Archive/Old work", 3, 0));
    assert!(!v.root.join("Work").exists());
    assert_eq!(raw("Archive/Old work/a.md"), "see [b](deep/b.md), [[c]] and [out](../../notes/out.md)\n");
    assert_eq!(raw("Archive/Old work/deep/b.md"), "back to [a](../a.md)\n");
    assert_eq!(raw("notes/c.md"), "---\nlinks: [Archive/Old work/a.md, Archive/Old work/deep/b.md]\n---\nto [[Archive/Old work/a]] and [b](../Archive/Old%20work/deep/b.md)\n");
    assert_eq!(v.read("Archive/Old work/pic.txt").unwrap().0.title, "Picture");
    assert!(!v.history("Archive/Old work/a.md").unwrap().is_empty());
    // Only the letter case.
    v.rename_folder("Archive", "archive").unwrap();
    assert!(v.read_raw("archive/Old work/a.md").is_ok());
    assert!(v.trash_folder("notes/c.md").is_err() && v.trash_folder("../x").is_err());
}

/// Another program is half way through writing the file when Orbis wants to replace it.
#[test]
fn a_save_never_replaces_what_another_program_is_writing() {
    use std::io::Write as _;
    let (_d, v) = open();
    type Save = fn(&Vault) -> Result<()>;
    let saves: [(&str, Save); 6] = [
        ("raw/a.md", |v| v.replace_raw("raw/a.md", b"old [[raw]] #tag\n", b"ours")),
        ("property/a.md", |v| v.set_property("property/a.md", "a", Some(&1.into())).map(drop)),
        ("title/a.md", |v| v.set_title("title/a.md", "Mine")),
        ("agent/a.md", |v| v.write(card("agent/a.md"), b"agent").map(drop)),
        ("tag/a.md", |v| v.retag("tag", Some("other")).and_then(|o| if o.skipped.iter().any(|s| s.path == "tag/a.md") { bail!("{:?}", o.skipped) } else { Ok(()) })),
        ("version/a.md", |v| v.restore("version/a.md", &v.history("version/a.md")?[0])),
    ];
    for (path, save) in saves {
        v.write_raw(path, b"first").unwrap();
        v.snapshot(path).unwrap();
        v.write_raw(path, b"old [[raw]] #tag\n").unwrap();
        let mut theirs = fs::File::options().append(true).open(v.root.join(path)).unwrap();
        let (dir, done) = (v.root.join(path).parent().unwrap().to_path_buf(), std::sync::atomic::AtomicBool::new(false));
        let said = std::thread::scope(|s| {
            s.spawn(|| {
                // Its new text is there, so Orbis has read the file: from here on it can only be told by looking again.
                let saving = || fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(".orbis-tmp-"));
                while !saving() && !done.load(std::sync::atomic::Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
                theirs.write_all(b"THEIR WORK").unwrap();
                drop(theirs);
            });
            let said = save(&v);
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            said
        });
        let now = String::from_utf8(v.read_raw(path).unwrap()).unwrap();
        // Elsewhere than on Windows an open file can be replaced, and the other program writes to the old one.
        if cfg!(windows) {
            assert!(now.contains("THEIR WORK"), "{path}: {now:?}, and Orbis said {said:?}");
            assert!(said.as_ref().is_err_and(|e| format!("{e:#}").contains("CONFLICT")), "{path}: Orbis said {said:?}");
        }
    }
}

/// Another program writes and closes the file just as Orbis tries again: about 1 in 15 of these
/// was lost when the file was only looked at before replacing it.
#[test]
#[cfg(windows)]
fn nothing_is_written_between_the_look_and_the_replacing() {
    use std::{io::Write as _, time::Duration};
    let (_d, v) = open();
    std::thread::scope(|s| {
        for n in 0..12 {
            let abs = v.root.join(format!("notes/{n}.md"));
            s.spawn(move || {
                for i in 0..30 {
                    fs::write(&abs, b"old").unwrap();
                    let mut theirs = fs::File::options().append(true).open(&abs).unwrap();
                    // Around the second try, 50 ms after the first.
                    let wait = Duration::from_micros(50_000 + (i * 7919 + n * 104_729) % 9_000);
                    let t = std::thread::spawn(move || {
                        std::thread::sleep(wait);
                        theirs.write_all(b" THEIR WORK").unwrap();
                    });
                    let said = write_over(&abs, Some(b"old"), b"ours", false);
                    t.join().unwrap();
                    assert_eq!(fs::read_to_string(&abs).unwrap(), "old THEIR WORK", "Orbis said {said:?}");
                }
            });
        }
    });
}

/// Another program puts a new file in place, as many editors do, right between Orbis's last look and its own rename.
#[test]
fn a_file_put_in_place_at_the_same_moment_is_never_lost() {
    let (_d, v) = open();
    let folder = v.root.join("notes");
    let abs = folder.join("a.md");
    let theirs = |text: &'static str| {
        let (new, abs) = (folder.join(format!("{text}.txt")), abs.clone());
        fs::write(&new, text).unwrap();
        Box::new(move || if !text.is_empty() { drop(fs::rename(new, abs)) }) as Box<dyn FnOnce()>
    };
    // One other save; a second one just as the first is put back; one a little later than the first.
    for saves in [vec!["one"], vec!["two", "three"], vec!["", "four"]] {
        v.write_raw("notes/a.md", b"old").unwrap();
        swap::MEANWHILE.set(saves.iter().map(|&t| theirs(t)).collect());
        let said = v.replace_raw("notes/a.md", b"old", b"ours");
        swap::MEANWHILE.set(vec![]);
        let texts: Vec<String> = fs::read_dir(&folder).unwrap().map(|e| fs::read_to_string(e.unwrap().path()).unwrap()).collect();
        assert!(saves.iter().all(|t| texts.iter().any(|x| x == t)), "{saves:?}: {texts:?}, and Orbis said {said:?}");
        // Where Orbis says it saved, their rename failed or came later, so they know.
        let now = fs::read_to_string(&abs).unwrap();
        assert_eq!(said.is_ok(), now == "ours", "{saves:?}: {now:?}, and Orbis said {said:?}");
        assert_eq!(said.is_ok(), saves[0].is_empty());
        assert!(said.is_ok() || said.unwrap_err().to_string().starts_with("CONFLICT"));
        assert!(cfg!(windows) || saves[0].is_empty() || now == *saves.last().unwrap(), "{now:?}");
    }
    v.replace_raw("notes/a.md", &fs::read(&abs).unwrap(), b"next").unwrap();
    assert_eq!(fs::read(&abs).unwrap(), b"next");
    assert!(fs::read_dir(&folder).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(".orbis-tmp-")));
}

/// Two programs make the same new file at the same moment: the later one hears of it.
#[test]
fn a_new_file_never_replaces_one_made_just_now() {
    let (_d, v) = open();
    v.write_new("notes/a.md", b"theirs").unwrap();
    let said = v.write_new("notes/a.md", b"ours").unwrap_err().to_string();
    assert!(said.starts_with("CONFLICT: a.md"), "{said}");
    assert_eq!(v.read_raw("notes/a.md").unwrap(), b"theirs");
    assert_eq!(fs::read_dir(v.root.join("notes")).unwrap().count(), 1, "no temp file is left");
}

/// A program that keeps the folder open for writing doesn't stop saves.
#[test]
#[cfg(windows)]
fn a_folder_held_open_can_still_be_saved_in() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_d, v) = open();
    v.write_raw("notes/a.md", b"old").unwrap();
    let _held = fs::File::options().access_mode(2).custom_flags(0x0200_0000).open(v.root.join("notes")).unwrap(); // FILE_ADD_FILE
    v.replace_raw("notes/a.md", b"old", b"ours").unwrap();
    assert_eq!(v.read_raw("notes/a.md").unwrap(), b"ours");
}

#[test]
fn a_save_checks_the_file_is_the_one_it_read() {
    let (_d, v) = open();
    v.write_raw("notes/a.md", b"theirs").unwrap();
    assert!(v.replace_raw("notes/a.md", b"what we read", b"ours").unwrap_err().to_string().starts_with("CONFLICT"));
    assert_eq!(v.read_raw("notes/a.md").unwrap(), b"theirs");
    fs::remove_file(v.root.join("notes/a.md")).unwrap();
    assert!(v.replace_raw("notes/a.md", b"theirs", b"ours").unwrap_err().to_string().starts_with("CONFLICT"));
    assert!(!v.root.join("notes/a.md").exists());
}

/// The longest names a disk takes, and paths past Windows' old limit of 260 letters.
#[test]
fn long_names_and_paths_are_saved_like_any_other() {
    let (_d, v) = open();
    let deep = vec!["d".repeat(60); 6].join("/");
    let long = if cfg!(windows) { "न".repeat(252) } else { "n".repeat(252) };
    v.write_raw("notes/start.txt", b"0").unwrap();
    v.set_title("notes/start.txt", "Card").unwrap();
    v.snapshot("notes/start.txt").unwrap();
    v.mark_agent("notes/start.txt", "bot", true).unwrap();
    let mut at = "notes/start.txt".to_string();
    for to in [format!("notes/{}.txt", &long[..long.char_indices().nth(251).unwrap().0]), format!("{deep}/n.txt"), "notes/end.txt".into()] {
        assert_eq!(v.rename_linked(&at, &to).unwrap().path, to);
        assert_eq!(v.read(&to).unwrap().0.title, "Card", "{to}");
        assert_eq!(v.history(&to).unwrap().len(), 1, "{to}");
        assert_eq!(v.agent_changes().into_iter().map(|c| c.path).collect::<Vec<_>>(), std::slice::from_ref(&to));
        at = to;
    }
    for path in [format!("notes/{}.md", &long[..long.char_indices().nth(251).unwrap().0]), format!("{deep}/n.md")] {
        v.write_raw(&path, b"one").unwrap();
        v.snapshot(&path).unwrap();
        v.write_raw(&path, b"two").unwrap();
        v.mark_agent(&path, "bot", false).unwrap();
        assert!(v.agent_changes().iter().any(|c| c.path == path));
        v.undo_change(&path).unwrap();
        assert_eq!(v.read_raw(&path).unwrap(), b"one");
    }
}

#[test]
fn saving_through_a_link_changes_the_file_it_leads_to() {
    let (_d, v) = open();
    v.write_raw("notes/real.md", b"one").unwrap();
    let (real, link) = (v.root.join("notes/real.md"), v.root.join("notes/link.md"));
    #[cfg(unix)]
    std::os::unix::fs::symlink(&real, &link).unwrap();
    #[cfg(windows)]
    if std::os::windows::fs::symlink_file(&real, &link).is_err() {
        return; // Windows lets only some people make them
    }
    v.write_raw("notes/link.md", b"two").unwrap();
    assert_eq!(v.read_raw("notes/real.md").unwrap(), b"two");
    assert!(link.is_symlink());
}

#[test]
fn changing_only_the_case_of_a_name_keeps_the_agent_mark() {
    let (_d, v) = open();
    v.write_raw("notes/plan.md", b"one").unwrap();
    v.mark_agent("notes/plan.md", "bot", true).unwrap();
    v.rename_linked("notes/plan.md", "notes/Plan.md").unwrap();
    assert_eq!(v.agent_changes().into_iter().map(|c| c.path).collect::<Vec<_>>(), ["notes/Plan.md"]);
}

/// A file that can't be read right now has no version of its text kept, so it isn't replaced.
#[test]
#[cfg(windows)]
fn restore_never_replaces_what_it_could_not_read() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_d, v) = open();
    v.write_raw("notes/a.md", b"old").unwrap();
    v.snapshot("notes/a.md").unwrap();
    v.write_raw("notes/a.md", b"newest").unwrap();
    let id = v.history("notes/a.md").unwrap()[0].clone();
    let held = fs::File::options().read(true).share_mode(0).open(v.root.join("notes/a.md")).unwrap();
    let freed = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(held);
    });
    assert!(v.restore("notes/a.md", &id).is_err());
    freed.join().unwrap();
    assert_eq!(v.read_raw("notes/a.md").unwrap(), b"newest");
}

pub(crate) fn link_dir(at: &Path, to: &Path) {
    #[cfg(windows)]
    assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at).arg(to).output().unwrap().status.success());
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).unwrap();
}

/// A folder made by someone else can have links where Orbis keeps its own files.
#[test]
fn nothing_is_kept_through_a_link() {
    for inner in ["", "meta", "history", "agent"] {
        let t = tempfile::tempdir().unwrap();
        let (out, root) = (t.path().join("out"), t.path().join("root"));
        fs::create_dir_all(&out).unwrap();
        fs::create_dir_all(if inner.is_empty() { root.clone() } else { root.join(META_DIR) }).unwrap();
        link_dir(&if inner.is_empty() { root.join(META_DIR) } else { root.join(META_DIR).join(inner) }, &out);
        let e = Vault::open(&root).err().unwrap_or_else(|| panic!("opened with {inner:?} linked"));
        assert!(format!("{e:#}").contains("is a link"), "{e:#}");
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0, "{inner}");
    }
    // Deeper, or put there while the folder is open.
    let (d, v) = open();
    let out = d.path().join("elsewhere");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("package.json"), "precious").unwrap();
    v.write_raw("sub/package", b"x").unwrap();
    for what in ["meta", "history", "agent"] {
        fs::create_dir_all(v.root.join(META_DIR).join(what)).unwrap();
        link_dir(&v.root.join(META_DIR).join(what).join("sub"), &out);
    }
    assert!(!v.has_sidecars("sub") && v.has_sidecars(""));
    assert!(v.set_title("sub/package", "Mine").is_err());
    assert!(v.snapshot("sub/package").is_err());
    assert!(v.mark_agent("sub/package", "x", true).is_err());
    fs::remove_file(v.root.join(META_DIR).join("lock")).unwrap_or_default();
    link_dir(&v.root.join(META_DIR).join("lock"), &out);
    assert!(format!("{:#}", v.lock().err().unwrap()).contains("is a link"));
    // A failed delete deletes nothing.
    assert!(v.trash("sub/package").is_err() && v.trash_folder("sub").is_err());
    assert_eq!(v.read_raw("sub/package").unwrap(), b"x");
    assert_eq!(fs::read_to_string(out.join("package.json")).unwrap(), "precious");
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
    fs::rename(v.root.join(META_DIR).join("meta"), d.path().join("old meta")).unwrap();
    link_dir(&v.root.join(META_DIR).join("meta"), &out);
    assert!(!v.has_sidecars(""));
}

/// The name of the next version can be worked out, so a link can be waiting there.
#[test]
fn a_version_is_never_written_through_a_link() {
    let (d, v) = open();
    let out = d.path().join("precious");
    fs::write(&out, "precious").unwrap();
    v.write_raw("notes/a.md", b"one").unwrap();
    let dir = v.root.join(META_DIR).join("history/notes/a.md.versions");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("29990101T000000000000Z"), "old").unwrap();
    let next = dir.join("29990101T000000000001Z");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&out, &next).unwrap();
    #[cfg(windows)]
    if std::os::windows::fs::symlink_file(&out, &next).is_err() {
        return; // Windows lets only some people make them
    }
    assert!(format!("{:#}", v.snapshot("notes/a.md").unwrap_err()).contains("is a link"));
    assert_eq!(fs::read_to_string(&out).unwrap(), "precious");
}
