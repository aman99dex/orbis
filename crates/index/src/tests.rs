use std::sync::mpsc;

use super::*;

struct T {
    ix: Arc<Index>,
    _dir: tempfile::TempDir,
}

impl std::ops::Deref for T {
    type Target = Index;
    fn deref(&self) -> &Index {
        &self.ix
    }
}

#[test]
fn links_are_worked_out_after_a_sync_that_was_cut_short() {
    let t = setup();
    t.raw("a.md", "to [[b]]\n");
    t.raw("b.md", "b\n");
    let files: Vec<_> = ["a.md", "b.md"].map(|p| (p.to_string(), t.ix.stamp(p, &fs::metadata(t.v.root.join(p)).unwrap(), false))).into();
    t.ix.load_all(&files, |docs| t.ix.save(docs)).unwrap(); // killed here
    assert_eq!(t.ix.sync().unwrap(), 0, "nothing is read again");
    assert_eq!(t.ix.backlinks("b.md").unwrap(), ["a.md"]);
}

fn setup() -> T {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    T { ix: Arc::new(Index::open(v).unwrap()), _dir: dir }
}

impl T {
    fn add(&self, c: Card, body: &str) {
        self.v.write(c, body.as_bytes()).unwrap();
    }
    fn raw(&self, rel: &str, body: &str) {
        fs::write(self.v.root.join(rel), body).unwrap();
    }
    fn find(&self, text: &str) -> Vec<String> {
        paths(&self.search(&query(text)).unwrap())
    }
}

fn c(path: &str) -> Card {
    Card { path: path.into(), ..Default::default() }
}

fn query(text: &str) -> Query {
    Query { text: text.into(), ..Default::default() }
}

fn paths(cs: &[Card]) -> Vec<String> {
    cs.iter().map(|c| c.path.clone()).collect()
}

#[test]
fn sync_search_and_filters() {
    let t = setup();
    let gw = Card { title: "Gateway rollout".into(), summary: "COL-131 order of work".into(), tags: vec!["gateway".into()], project: "col".into(), ..c("notes/gw.md") };
    t.add(gw, "body mentions kafka");
    t.add(Card { summary: "Kafka topics map".into(), tags: vec!["infra".into()], ..c("pages/kafka.html") }, "<h1>Kafka</h1>");
    t.add(Card { title: "Lunch".into(), ..c("notes/misc.md") }, "nothing relevant");
    assert_eq!(t.sync().unwrap(), 3);
    assert_eq!(t.sync().unwrap(), 0, "second sync reindexed");

    assert_eq!(t.find("kafka"), ["pages/kafka.html", "notes/gw.md"], "summary hit outranks body hit");
    assert_eq!(t.find("COL-131 gatew"), ["notes/gw.md"], "hyphen + prefix");
    let by = |q: Query| paths(&t.search(&q).unwrap());
    assert_eq!(by(Query { kind: "note".into(), ..query("kafka") }), ["notes/gw.md"]);
    assert_eq!(by(Query { tag: "#INFRA".into(), ..query("kafka") }), ["pages/kafka.html"]);
    assert_eq!(by(Query { project: "COL".into(), ..query("kafka") }), ["notes/gw.md"]);
    assert_eq!(t.find("kafka lunch").len(), 3, "OR fallback");
    assert_eq!(t.find("").len(), 3, "empty text lists");
    assert_eq!(t.all().unwrap().len(), 3);
    assert_eq!(t.card("notes/gw.md").unwrap().tags, ["gateway"]);
}

#[test]
fn any_text_is_a_safe_query() {
    let t = setup();
    t.add(c("notes/a.md"), "hello");
    t.sync().unwrap();
    let nasty = ["\"); DROP TABLE nodes; --", "\"", "*", "a\0b", "AND", "OR NOT NEAR(", "_", "__ hello", "title:x", "^-+", "(((", "\u{301}\u{345}", "हिन्दी 🚀 \u{e000}"];
    for q in nasty {
        t.search(&query(q)).unwrap_or_else(|e| panic!("{q:?}: {e}"));
    }
    for n in (0..0x3_0000u32).step_by(64) {
        let q: String = (n..n + 64).filter_map(char::from_u32).flat_map(|ch| [ch, ' ']).collect();
        t.search(&query(&q)).unwrap_or_else(|e| panic!("block {n:x}: {e}"));
    }
    assert_eq!(t.all().unwrap().len(), 1);
}

#[test]
fn sync_picks_up_edits_deletes_and_sidecars() {
    let t = setup();
    t.add(Card { summary: "first".into(), ..c("notes/a.md") }, "x");
    t.add(Card { summary: "old card".into(), ..c("pdfs/s.pdf") }, "%PDF");
    t.sync().unwrap();

    t.add(Card { summary: "new card".into(), ..c("pdfs/s.pdf") }, "%PDF"); // same size; sidecar newer
    let later = std::time::SystemTime::now() + Duration::from_secs(2);
    fs::File::options().write(true).open(t.v.sidecar_path("pdfs/s.pdf").unwrap()).unwrap().set_modified(later).unwrap();
    fs::remove_file(t.v.root.join("notes/a.md")).unwrap();
    t.sync().unwrap();

    assert!(t.card("notes/a.md").is_err(), "deleted file still indexed");
    assert_eq!(t.card("pdfs/s.pdf").unwrap().summary, "new card");
}

#[test]
fn neighbors_links_wikilinks_hubs_and_backlinks() {
    let t = setup();
    t.add(Card { session: "s1".into(), ..c("notes/a.md") }, "see [[b]] and [c](../pages/c.html)");
    t.add(c("notes/b.md"), "back to nothing");
    t.add(Card { tags: vec!["x".into()], ..c("pages/c.html") }, "<p>c</p>");
    t.add(Card { tags: vec!["x".into()], ..c("notes/d.md") }, "shares tag with c");
    t.add(Card { session: "s1".into(), ..c("artifacts/e.html") }, "same session as a");
    t.add(c("notes/far.md"), "links [[d]]");
    t.sync().unwrap();

    let (cs, edges) = t.neighbors("notes/a.md", 1).unwrap();
    let mut got = paths(&cs);
    assert_eq!(got[0], "notes/a.md", "start card first");
    got[1..].sort();
    assert_eq!(got, ["notes/a.md", "artifacts/e.html", "notes/b.md", "pages/c.html"], "edges {edges:?}");
    let two = paths(&t.neighbors("notes/a.md", 2).unwrap().0);
    assert!(two.contains(&"notes/d.md".to_string()) && !two.contains(&"notes/far.md".to_string()), "{two:?}");
    assert!(paths(&t.neighbors("notes/a.md", 3).unwrap().0).contains(&"notes/far.md".to_string()));

    assert_eq!(t.backlinks("notes/b.md").unwrap(), ["notes/a.md"]);
    assert_eq!(t.backlinks("pages/c.html").unwrap(), ["notes/a.md"]);
    let (nodes, edges) = t.graph().unwrap();
    assert!(nodes.iter().any(|n| n.id == "tag:x" && n.label == "x" && n.kind == "tag"));
    assert!(edges.iter().any(|e| e.from == "notes/a.md" && e.to == "notes/b.md" && e.kind == "link"));
}

#[test]
fn big_hub_is_skipped() {
    let t = setup();
    for i in 0..=MAX_HUB {
        t.add(Card { tags: vec!["common".into()], ..c(&format!("notes/n{i}.md")) }, "x");
    }
    t.sync().unwrap();
    assert_eq!(t.neighbors("notes/n0.md", 1).unwrap().0.len(), 1);
}

/// What a rename from a.md to b.md leaves on disk when Orbis is killed right after the move.
#[test]
fn a_rename_that_was_cut_short_is_finished_before_the_first_sync() {
    let t = setup();
    t.raw("b.md", "zebra");
    t.raw("n.md", "[[a]]\n");
    let notes = HashMap::from([("n.md", orbis_vault::revision_of(b"[[a]]\n"))]);
    let record = serde_json::json!({"from": "a.md", "to": "b.md", "first": "", "stamp": null, "notes": notes});
    t.raw(".orbis/rename.json", &record.to_string());
    t.catch_up(|| {}).unwrap();
    assert_eq!(t.backlinks("b.md").unwrap(), ["n.md"]);
    assert!(!t.v.root.join(".orbis/rename.json").exists());
}

#[test]
fn wikilink_survives_delete_and_rename_of_target() {
    let t = setup();
    t.add(c("notes/a.md"), "see [[Über Plan]]");
    t.sync().unwrap();
    assert!(t.graph().unwrap().1.is_empty(), "unresolved link shown");

    t.raw("notes/über plan.md", "x");
    t.sync().unwrap();
    assert_eq!(t.backlinks("notes/über plan.md").unwrap(), ["notes/a.md"]);

    // Renamed away, then a new target elsewhere: a.md is never reindexed.
    fs::rename(t.v.root.join("notes/über plan.md"), t.v.root.join("notes/other.md")).unwrap();
    t.sync().unwrap();
    assert!(t.graph().unwrap().1.is_empty());
    t.raw("pages/Über Plan.html", "y");
    t.put("pages/Über Plan.html").unwrap();
    assert_eq!(t.backlinks("pages/Über Plan.html").unwrap(), ["notes/a.md"]);
    t.remove("pages/Über Plan.html").unwrap();
    assert!(t.graph().unwrap().1.is_empty());
}

#[test]
fn unreadable_file_is_skipped_and_keeps_its_row() {
    let t = setup();
    t.raw("notes/a.md", "old words");
    t.sync().unwrap();
    t.raw("notes/a.md", "brand new words");
    t.raw("notes/b.md", "fine");
    let lock = lock_file(&t.v.root.join("notes/a.md"));
    assert_eq!(t.sync().unwrap(), 1);
    assert_eq!(t.find("old"), ["notes/a.md"]);
    drop(lock);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(t.v.root.join("notes/a.md"), fs::Permissions::from_mode(0o644)).unwrap();
    }
    assert_eq!(t.sync().unwrap(), 1);
    assert_eq!(t.find("brand"), ["notes/a.md"]);
}

/// Makes a file fail to open while the returned value lives.
#[cfg(windows)]
fn lock_file(p: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    fs::File::options().read(true).share_mode(0).open(p).unwrap()
}

// Does nothing when the tests run as root.
#[cfg(unix)]
fn lock_file(p: &Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(0o000)).unwrap();
    p.to_path_buf()
}

#[test]
fn old_or_corrupt_db_is_rebuilt_even_when_opened_twice_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    let db = v.root.join(".orbis/index.db");
    fs::write(v.root.join("notes/a.md"), "hello").unwrap();
    let old = |_| {
        let c = Connection::open(&db).unwrap();
        c.execute_batch("CREATE TABLE nodes(id INTEGER); CREATE TABLE edges(src, kind, dst); CREATE VIRTUAL TABLE fts USING fts5(title)").unwrap();
    };
    let garbage = |_| fs::write(&db, "not a database ".repeat(500)).unwrap();
    for (i, prepare) in [&old as &dyn Fn(i32), &garbage].iter().cycle().take(10).enumerate() {
        for suffix in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(format!("{}{suffix}", db.display()));
        }
        prepare(0);
        std::thread::scope(|s| {
            let both: Vec<_> = (0..2)
                .map(|_| {
                    s.spawn(|| {
                        let ix = Index::open(v.clone()).unwrap();
                        ix.sync().unwrap();
                        assert_eq!(ix.all().unwrap().len(), 1);
                    })
                })
                .collect();
            both.into_iter().for_each(|h| h.join().unwrap_or_else(|_| panic!("round {i}")));
        });
    }
}

#[test]
fn watch_follows_outside_edits() {
    let t = setup();
    t.sync().unwrap();
    let (tx, rx) = mpsc::channel();
    let guard = t.ix.watch(move |p| drop(tx.send(p))).unwrap();
    std::thread::sleep(Duration::from_millis(200));

    let until = |what: &str, ok: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ok() {
            assert!(Instant::now() < deadline, "watcher: {what}");
            let _ = rx.recv_timeout(Duration::from_millis(50));
        }
    };
    let root = &t.v.root;
    fs::create_dir_all(root.join("notes/sub")).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    t.raw("notes/sub/x.md", "---\nsummary: zebra facts\n---\nhi");
    until("new file in new folder", &|| t.find("zebra") == ["notes/sub/x.md"]);

    fs::rename(root.join("notes/sub"), root.join("notes/moved")).unwrap();
    until("renamed folder", &|| t.find("zebra") == ["notes/moved/x.md"]);

    fs::rename(root.join("notes/moved/x.md"), root.join("notes/moved/X.md")).unwrap();
    until("case-only rename", &|| t.find("zebra") == ["notes/moved/X.md"]);

    // A folder moved in from outside brings files that raise no events of their own.
    let outside = tempfile::tempdir().unwrap();
    fs::create_dir(outside.path().join("in")).unwrap();
    fs::write(outside.path().join("in/y.md"), "walrus").unwrap();
    if fs::rename(outside.path().join("in"), root.join("notes/in")).is_ok() {
        until("folder moved in", &|| t.find("walrus") == ["notes/in/y.md"]);
    }

    fs::remove_dir_all(root.join("notes/moved")).unwrap();
    until("deleted folder", &|| t.find("zebra").is_empty());

    t.raw("pdfs/s.pdf", "%PDF");
    until("binary", &|| t.card("pdfs/s.pdf").is_ok());
    fs::create_dir_all(t.v.sidecar_path("pdfs/s.pdf").unwrap().parent().unwrap()).unwrap();
    fs::write(t.v.sidecar_path("pdfs/s.pdf").unwrap(), r#"{"summary":"giraffe"}"#).unwrap();
    until("sidecar", &|| t.find("giraffe") == ["pdfs/s.pdf"]);

    // Our own cache and history writes must not echo back.
    std::thread::sleep(Duration::from_millis(600));
    while rx.try_recv().is_ok() {}
    t.put("pdfs/s.pdf").unwrap();
    t.v.snapshot("pdfs/s.pdf").unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_millis(800)), Err(mpsc::RecvTimeoutError::Timeout), "loop");

    drop(guard);
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Err(mpsc::RecvTimeoutError::Disconnected), "thread still running");
}

#[test]
#[ignore = "scale: run with --release -- --ignored"]
fn scale_10k() {
    let t = setup();
    for i in 0..10_000 {
        let body = format!("---\ntitle: Note {i}\nsummary: about topic{} and shared words\ntags: [t{}]\n---\nbody text {i} lorem ipsum dolor [[f{:05}]]", i % 97, i % 13, (i + 1) % 10_000);
        t.raw(&format!("notes/f{i:05}.md"), &body);
    }
    let start = Instant::now();
    assert_eq!(t.sync().unwrap(), 10_000);
    let first = start.elapsed();
    let mut lat: Vec<Duration> = (0..200)
        .map(|i| {
            let s = Instant::now();
            assert!(!t.search(&query(&format!("topic{} shared", i % 97))).unwrap().is_empty());
            s.elapsed()
        })
        .collect();
    lat.sort();
    let p95 = lat[lat.len() * 95 / 100];
    let time = |f: &dyn Fn()| {
        let s = Instant::now();
        f();
        s.elapsed()
    };
    println!("sync 10k: {first:?}, search p95: {p95:?}");
    println!("no-op sync: {:?}", time(&|| assert_eq!(t.sync().unwrap(), 0)));
    println!("put: {:?}", time(&|| t.put("notes/f00001.md").unwrap()));
    println!("open: {:?}", time(&|| drop(Index::open(t.v.clone()).unwrap())));
    println!("neighbors: {:?}", time(&|| drop(t.neighbors("notes/f00001.md", 3).unwrap())));
    println!("graph: {:?}", time(&|| drop(t.graph().unwrap())));
    assert!(first <= Duration::from_secs(10) && p95 <= Duration::from_millis(50), "over budget");
}

#[test]
fn aliases_and_inline_tags() {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    let note = "---\naliases: [Gateway plan, GP]\n---\nDoing #work/infra and #Q3, not `#code`, #12 or [x](#anchor).\n```\n#fenced\n```\n";
    std::fs::write(v.root.join("notes/a.md"), note).unwrap();
    std::fs::write(v.root.join("notes/b.md"), "see [[gp]] and [[a^block1]]").unwrap();
    let ix = Index::open(v).unwrap();
    ix.sync().unwrap();
    let q = |text: &str, tag: &str| {
        ix.search(&Query { text: text.into(), tag: tag.into(), ..Default::default() }).unwrap().into_iter().map(|c| c.path).collect::<Vec<_>>()
    };
    assert_eq!(q("gateway", ""), ["notes/a.md"]);
    assert_eq!(q("", "work"), ["notes/a.md"]);
    assert_eq!(q("", "#work/infra"), ["notes/a.md"]);
    assert_eq!(q("", "q3"), ["notes/a.md"]);
    for none in ["code", "fenced", "anchor", "12", "wor"] {
        assert!(q("", none).is_empty(), "{none}");
    }
    assert_eq!(ix.card("notes/a.md").unwrap().aliases, ["Gateway plan", "GP"]);
    assert!(ix.card("notes/a.md").unwrap().tags.is_empty(), "text tags stay out of the card");
    assert_eq!(ix.backlinks("notes/a.md").unwrap(), ["notes/b.md"]);
    // The alias going away unlinks it; coming back links it again.
    std::fs::write(ix.v.root.join("notes/a.md"), "plain").unwrap();
    ix.put("notes/a.md").unwrap();
    assert_eq!(ix.backlinks("notes/a.md").unwrap(), ["notes/b.md"], "[[a^block1]] names the file");
    std::fs::write(ix.v.root.join("notes/b.md"), "see [[gp]]").unwrap();
    ix.put("notes/b.md").unwrap();
    assert!(ix.backlinks("notes/a.md").unwrap().is_empty());
    std::fs::write(ix.v.root.join("notes/a.md"), note).unwrap();
    ix.put("notes/a.md").unwrap();
    assert_eq!(ix.backlinks("notes/a.md").unwrap(), ["notes/b.md"]);
}

#[test]
fn a_big_folder_is_listed_before_it_is_read() {
    let ix = setup();
    fs::create_dir(ix.v.root.join("code")).unwrap();
    for i in 0..=500 {
        ix.raw(&format!("code/f{i}.py"), "needle = 1\n");
    }
    let mut seen = 0;
    ix.sync_listed(|| {
        seen = ix.all().unwrap().len();
        assert_eq!(ix.card("code/f7.py").unwrap().title, "f7.py");
        assert!(ix.find("needle").is_empty());
    })
    .unwrap();
    assert!(seen > 500);
    assert_eq!(ix.search(&Query { text: "needle".into(), limit: 100, ..Default::default() }).unwrap().len(), 100);
    // Cut short after the list: the next sync reads what is left.
    ix.write(|db| { db.execute("UPDATE nodes SET mtime = -1 WHERE path = 'code/f7.py'", [])?; Ok(()) }).unwrap();
    assert_eq!(ix.sync().unwrap(), 1);
    ix.sync_listed(|| panic!("nothing is new")).unwrap();
}

/// All the tables say, in the order of the files.
fn contents(ix: &Index) -> Vec<String> {
    let db = ix.db();
    db.execute_batch(
        "INSERT INTO fts(fts, rank) VALUES('integrity-check', 1);
         CREATE VIRTUAL TABLE IF NOT EXISTS temp.words USING fts5vocab(main, fts, instance);",
    )
    .unwrap();
    let mut out = Vec::new();
    for sql in [
        "SELECT json_array(path, stem, type, title, summary, tags, project, created_by, session, updated, mtime, size, props) FROM nodes ORDER BY path",
        "SELECT json_array(n.path, f.title, f.summary, f.tags, f.body) FROM fts f LEFT JOIN nodes n ON n.id = f.rowid ORDER BY n.path",
        "SELECT json_array(n.path, w.term, w.col, w.offset) FROM temp.words w LEFT JOIN nodes n ON n.id = w.doc ORDER BY 1",
        "SELECT json_array(src, kind, raw, dst, name) FROM edges ORDER BY src, kind, raw",
        "SELECT json_array(path, name, alias) FROM aliases ORDER BY path, name, alias",
    ] {
        let mut st = db.prepare(sql).unwrap();
        out.extend(st.query_map([], |r| r.get::<_, String>(0)).unwrap().map(|r| r.unwrap()));
    }
    out
}

#[test]
fn reading_a_big_folder_gives_what_reading_each_file_gives() {
    let t = setup();
    let mut all = Vec::new();
    for i in 0..620 {
        let (ext, text) = match i % 6 {
            0 | 1 => ("md", format!("---\ntitle: Note {i}\ntags: [t{}, Big]\naliases: [Alias {i}, shared]\nproject: P{}\ndue: 2027-01-01\n---\n#in/{} [[f{}]] [[alias {}|x]] [[shared]] [[none]] [p](f{}.html)", i % 7, i % 3, i % 5, i + 1, i + 6, i + 2)),
            2 => ("html", format!("<title>Page {i}</title><a href='f{}.md'>words {i}</a>", i - 2)),
            3 => ("ts", format!("export const v{i} = 'word{i}'\n")),
            4 => ("png", "\u{1}".into()),
            _ => ("txt", String::new()),
        };
        let rel = format!("d{}/s{}/f{i}.{ext}", i % 4, i % 3);
        fs::create_dir_all(t.v.root.join(&rel).parent().unwrap()).unwrap();
        t.raw(&rel, &text);
        if i % 12 == 4 {
            t.v.save_card(Card { summary: format!("card {i}"), tags: vec!["pics".into()], links: vec!["d0/s0/f0.md".into()], ..c(&rel) }).unwrap();
        }
        all.push(rel);
    }
    assert_eq!(t.sync().unwrap(), all.len());
    let big = contents(&t);
    assert!(big.iter().any(|l| l.contains("card 604")), "cards are read");
    let log: i64 = t.ix.db().query_row("PRAGMA wal_autocheckpoint", [], |r| r.get(0)).unwrap();
    assert_eq!(log, 1000, "it empties its log itself again");

    let one = Connection::open_in_memory().unwrap();
    one.execute_batch(SCHEMA).unwrap();
    let one = Index { v: t.v.clone(), db: Mutex::new(one), tidied: AtomicBool::new(true) };
    all.iter().for_each(|rel| one.put(rel).unwrap());
    assert!(contents(&one) == big);

    // Read again over what is there: the same, and in the same places, which is what makes it fast.
    let ids = |ix: &Index| ix.db().prepare("SELECT path FROM nodes ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect::<Vec<String>>();
    let before = ids(&t);
    t.write(|db| Ok(db.execute("UPDATE nodes SET mtime = -1 WHERE id % 3 = 0", []).map(|_| ())?)).unwrap();
    assert_eq!(t.sync().unwrap(), all.len() / 3);
    assert_eq!(ids(&t), before);
    assert!(contents(&t) == big);
}

#[test]
fn a_sync_that_cannot_save_stops() {
    let t = setup();
    let files: Vec<_> = (0..400).map(|i| (format!("notes/{i}.md"), Stamp { mtime: 0, size: 0 })).collect();
    files.iter().for_each(|(rel, _)| t.raw(rel, "x"));
    let mut calls = 0;
    let done = t.load_all(&files, |_| {
        calls += 1;
        anyhow::bail!("disk full")
    });
    assert!(done.is_err() && calls == 1);
}

#[test]
fn finding_opens_only_code_that_can_match() {
    let dir = tempfile::tempdir().unwrap();
    let ix = Index::open(Vault::open(dir.path()).unwrap()).unwrap();
    let files = [
        ("a.ts", "let  Total =\n  1".to_string()),
        ("b.ts", "nothing".to_string()),
        ("page.html", "<b class=\"total\">x</b>".to_string()),
        ("long.js", format!("{}\ntotal", "x ".repeat(150_000))),
        ("n.md", "total".to_string()),
    ];
    for (p, t) in &files {
        ix.v.write_raw(p, t.as_bytes()).unwrap();
    }
    ix.sync().unwrap();
    let find = |text: &str, regex| {
        let found = ix.find(&Find { text: text.into(), regex, ..Default::default() }, "").unwrap();
        found.files.into_iter().map(|f| f.path).collect::<Vec<_>>()
    };
    assert_eq!(ix.without(&Find { text: "total".into(), ..Default::default() }).unwrap(), HashSet::from(["b.ts".to_string()]));
    assert_eq!(find("total", false), ["n.md", "a.ts", "long.js", "page.html"]);
    assert_eq!(find("let  total", false), ["a.ts"]); // the spaces count, though the cache has them run together
    assert_eq!(find("let total", false), Vec::<String>::new());
    assert_eq!(find("^noth", true), ["b.ts"]);
    assert_eq!(ix.cut().unwrap(), ["long.js"]);

    // Not UTF-8: whether it matches can't be told, so it is named even when the cache shows no match.
    ix.v.write_raw("latin.ts", b"caf\xe9").unwrap();
    ix.sync().unwrap();
    let found = ix.find(&Find { text: "caf\u{e9}".into(), ..Default::default() }, "").unwrap();
    assert_eq!(found.unread[0].paths, ["latin.ts"]);
}

/// BIG=folder cargo test -p orbis-index --release how_long -- --ignored --nocapture
#[test]
#[ignore]
fn how_long() {
    let root = std::path::PathBuf::from(std::env::var("BIG").unwrap());
    for name in ["index.db", "index.db-wal", "index.db-shm"] {
        let _ = fs::remove_file(root.join(META_DIR).join(name));
    }
    let ix = Index::open(Vault::open(&root).unwrap()).unwrap();
    let t = Instant::now();
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut worst = Duration::ZERO;
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                let one = Instant::now();
                let _ = ix.card("project-1/src/part-1/file-1.ts");
                worst = worst.max(one.elapsed());
                std::thread::sleep(Duration::from_millis(5));
            }
            println!("longest wait of the window: {worst:?}");
        });
        s.spawn(|| {
            let other = Index::open(ix.v.clone()).unwrap();
            let mut worst = Duration::ZERO;
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                let one = Instant::now();
                other.write(|db| Ok(db.execute("DELETE FROM aliases WHERE path = 'none'", []).map(|_| ())?)).unwrap();
                worst = worst.max(one.elapsed());
                std::thread::sleep(Duration::from_millis(50));
            }
            println!("longest wait of another process to write: {worst:?}");
        });
        ix.sync_listed(|| println!("listed after {:?}", t.elapsed())).unwrap();
        println!("read after {:?}", t.elapsed());
        done.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let t = Instant::now();
    println!("cards: {} in {:?}", ix.all().unwrap().len(), t.elapsed());
    let t = Instant::now();
    ix.sync().unwrap();
    println!("opened again: {:?}", t.elapsed());
    for text in ["return", "nothing has this"] {
        let t = Instant::now();
        let found = ix.find(&Find { text: text.into(), ..Default::default() }, "").unwrap();
        println!("find {text}: {:?}, {} files, cut short: {}", t.elapsed(), found.files.len(), found.capped);
    }
}

/// Linux can't be told when a file was made.
#[test]
#[cfg(windows)] // elsewhere the day a file was last changed can't be set
fn opening_clears_away_what_a_killed_orbis_left() {
    use std::os::windows::fs::FileTimesExt;
    let t = setup();
    t.raw("notes/a.md", "a");
    let [old, fresh] = ["notes/.orbis-tmp-aB3xY9", "notes/.orbis-tmp-Zz81Qp"].map(|p| t.v.root.join(p));
    for p in [&old, &fresh] {
        fs::write(p, "typed").unwrap();
    }
    let then = SystemTime::now() - Duration::from_secs(8 * 24 * 60 * 60);
    fs::File::options().write(true).open(&old).unwrap().set_times(fs::FileTimes::new().set_modified(then).set_created(then)).unwrap();
    assert_eq!(t.sync().unwrap(), 1);
    assert!(!old.exists() && fresh.exists());
}
