use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use super::*;
use crate::tests::link_dir;
use crate::{AgentChange, revision_of};

thread_local! {
    /// How many more steps this thread's rename takes before it is cut short.
    static LEFT: Cell<usize> = const { Cell::new(usize::MAX) };
}

pub(crate) fn step() {
    LEFT.with(|n| {
        n.set(n.get() - 1);
        if n.get() == 0 {
            resume_unwind(Box::new("killed")); // no message, unlike panic!
        }
    });
}

/// Runs `f` until its step `n`; whether it got to its end before that.
fn killed_at(n: usize, f: impl FnOnce()) -> bool {
    LEFT.set(n);
    let done = catch_unwind(AssertUnwindSafe(f));
    LEFT.set(usize::MAX);
    match done {
        Ok(()) => true,
        Err(e) if e.is::<&str>() && e.downcast_ref() == Some(&"killed") => false,
        Err(e) => resume_unwind(e),
    }
}

fn open(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    for (p, s) in files {
        v.write_raw(p, s.as_bytes()).unwrap();
    }
    (d, v)
}

fn raw(v: &Vault, p: &str) -> String {
    String::from_utf8(v.read_raw(p).unwrap()).unwrap()
}

fn record(v: &Vault) -> PathBuf {
    v.root.join(META_DIR).join("rename.json")
}

/// Every file with its content, those in `.orbis` too. Versions are numbered instead of dated.
fn state(v: &Vault) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut n = 0;
    for e in walkdir::WalkDir::new(&v.root).sort_by_file_name().into_iter().flatten().filter(|e| e.file_type().is_file()) {
        let (mut path, mut text) = (v.rel(e.path()).unwrap(), fs::read_to_string(e.path()).unwrap_or_default());
        if path == ".orbis/lock" {
            continue;
        }
        if path.starts_with(".orbis/history/") {
            n += 1;
            path = format!("{} {n}", path.rsplit_once('/').unwrap().0);
        }
        if path.starts_with(".orbis/agent/") {
            let m: AgentChange = serde_json::from_str(&text).unwrap();
            let base = m.base.map(|id| String::from_utf8(v.version(&m.path, &id).unwrap()).unwrap());
            text = format!("{} {} {base:?}", m.path, m.revision);
        }
        out.insert(path, text);
    }
    out
}

fn full() -> (tempfile::TempDir, Vault) {
    let (d, v) = open(&[
        ("Work/plan.md", "# Plan\n[me](plan.md) [o](other.md) [[todo]]\n"),
        ("Work/other.md", "to [[plan]]\n"),
        ("Work/pic.txt", "p"),
        ("x/a/todo.md", "t"),
        ("x/big.md", "another big\n"),
        ("notes/hub.md", "---\nlinks:\n- Work/plan.md\n- Work/pic.txt\n---\n[[plan]] [[big]] [p](../Work/plan.md) [t](<../Work/pic.txt>)\n"),
        ("notes/marked.md", "mine [[plan]]\n"),
        ("notes/none.md", "nothing\n"),
    ]);
    v.set_title("Work/pic.txt", "Picture").unwrap();
    for p in ["Work/plan.md", "Work/pic.txt", "notes/marked.md"] {
        v.snapshot(p).unwrap();
        v.write_raw(p, format!("{}[[todo]] and [[Work/plan]]\n", raw(&v, p)).as_bytes()).unwrap();
        v.mark_agent(p, "bot", false).unwrap();
    }
    (d, v)
}

/// Killed at every step there is, then opened again: everything is as if it had not been. The
/// finishing is killed at each of its steps too, and done once more at the end.
#[test]
fn a_rename_killed_anywhere_is_finished() {
    let to_file = |v: &Vault, a: &str, b: &str| drop(v.rename_linked(a, b).unwrap());
    let to_folder = |v: &Vault, a: &str, b: &str| drop(v.rename_folder(a, b).unwrap());
    type Rename<'a> = &'a dyn Fn(&Vault, &str, &str);
    let cases: [(Rename, &str, &str); 7] = [
        (&to_file, "Work/plan.md", "x/new/todo.md"),
        // The new name is a bare link's to another file, which must stay with that file.
        (&to_file, "Work/plan.md", "big.md"),
        (&to_file, "Work/pic.txt", "files/photo.txt"),
        (&to_file, "Work/plan.md", "Work/Plan.md"),
        (&to_folder, "Work", "Archive/Old work"),
        (&to_folder, "Work", "work"),
        // The old name is in the new one, so links that are done must not be done again.
        (&to_folder, "Work", "Old Work"),
    ];
    for (rename, from, to) in cases {
        let (_d, v) = full();
        let before = state(&v);
        rename(&v, from, to);
        let want = state(&v);
        assert!(want != before && !record(&v).exists());
        for n in 1.. {
            let (_d, v) = full();
            if killed_at(n, || rename(&v, from, to)) {
                assert!(n > 6, "{from}: only {n} steps");
                break;
            }
            assert!(record(&v).exists(), "{from} {n}");
            let v = Vault::open(&v.root).unwrap();
            let tries = (1..).find(|m| killed_at(*m, || v.finish_rename())).unwrap();
            assert!(!record(&v).exists());
            // Before the move there is nothing to do.
            assert_eq!(state(&v), if n == 1 { before.clone() } else { want.clone() }, "{from} -> {to}, killed at {n}, finished in {tries}");
            v.finish_rename();
            assert_eq!(state(&v), if n == 1 { before.clone() } else { want.clone() });
        }
    }
}

#[test]
fn a_longer_name_that_ends_the_same_is_another() {
    let (_d, v) = open(&[("Work/a.md", "a"), ("My Work/a.md", "b"), ("n.md", "---\nlinks:\n- My Work/a.md\n- Work/a.md\n---\n"), ("m.md", "---\nlinks: [My Work/a.md, Work/a.md]\n---\n"), ("l.md", "---\nlinks: [\n  Work/a.md,\n  My Work/a.md,\n  Work/a.md\n]\n---\n")]);
    v.rename_folder("Work", "Job").unwrap();
    assert_eq!(raw(&v, "n.md"), "---\nlinks:\n- My Work/a.md\n- Job/a.md\n---\n");
    assert_eq!(raw(&v, "m.md"), "---\nlinks: [My Work/a.md, Job/a.md]\n---\n");
    assert_eq!(raw(&v, "l.md"), "---\nlinks: [\n  Job/a.md,\n  My Work/a.md,\n  Job/a.md\n]\n---\n");
}

#[test]
fn a_file_made_under_the_new_name_meanwhile_stays() {
    let (_d, v) = open(&[("a.md", "ours"), ("b.md", "theirs")]);
    let (a, b) = (v.root.join("a.md"), v.root.join("b.md"));
    assert_eq!(swap::rename_new(&a, &b).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!((raw(&v, "a.md"), raw(&v, "b.md")), ("ours".into(), "theirs".into()));
    swap::rename_new(&a, &v.root.join("c.md")).unwrap();
    assert_eq!(raw(&v, "c.md"), "ours");
    // Longer than Windows takes in one go.
    let deep = v.root.join("d".repeat(120)).join("e".repeat(120));
    fs::create_dir_all(&deep).unwrap();
    swap::rename_new(&v.root.join("c.md"), &deep.join("c.md")).unwrap();
    assert_eq!(swap::rename_new(&b, &deep.join("c.md")).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read_to_string(deep.join("c.md")).unwrap(), "ours");
}

/// The next rename finishes it as well, whichever file it is about.
#[test]
fn the_next_rename_finishes_it_first() {
    let (_d, v) = open(&[("a.md", "a"), ("n.md", "[[a]]\n")]);
    assert!(!killed_at(2, || drop(v.rename_linked("a.md", "b.md"))));
    let r = v.rename_linked("b.md", "c.md").unwrap();
    assert_eq!((raw(&v, "n.md").as_str(), r.updated), ("[[c]]\n", vec!["n.md".to_string()]));
    assert!(!killed_at(2, || drop(v.rename_linked("c.md", "in/d.md"))));
    v.rename_folder("in", "out").unwrap();
    assert_eq!(raw(&v, "n.md"), "[[d]]\n");
    assert!(!record(&v).exists());
}

#[test]
fn what_was_written_since_stays() {
    let files = [("a.md", "a"), ("c.md", "c"), ("x/b.md", "xb"), ("same.md", "[[a]] [[b]]\n"), ("edited.md", "[[a]]\n"), ("gone.md", "[[a]]\n")];
    let (_d, v) = open(&files);
    assert!(!killed_at(2, || drop(v.rename_linked("a.md", "b.md"))));
    v.write_raw("edited.md", b"newer words, [[a]], [[b]] and [[c]]\n").unwrap();
    v.write_raw("b.md", b"newer\n").unwrap();
    fs::remove_file(v.root.join("gone.md")).unwrap();
    v.finish_rename();
    assert_eq!(raw(&v, "same.md"), "[[b]] [[x/b]]\n");
    // Only the link that leads nowhere; [[b]] was typed when it already led to b.md.
    assert_eq!(raw(&v, "edited.md"), "newer words, [[b]], [[b]] and [[c]]\n");
    assert_eq!(v.version("edited.md", &v.history("edited.md").unwrap()[0]).unwrap(), b"newer words, [[a]], [[b]] and [[c]]\n");
    assert_eq!(raw(&v, "b.md"), "newer\n");
    assert!(!v.root.join("gone.md").exists());
}

#[test]
fn another_file_has_the_old_name_by_now() {
    let (_d, v) = open(&[("a.txt", "the first"), ("same.md", "[a](a.txt)\n"), ("edited.md", "[a](a.txt)\n")]);
    v.set_title("a.txt", "First").unwrap();
    assert!(!killed_at(2, || drop(v.rename_linked("a.txt", "b.txt"))));
    v.write_raw("a.txt", b"second").unwrap();
    v.set_title("a.txt", "Second").unwrap();
    v.write_raw("edited.md", b"the second is [a](a.txt)\n").unwrap();
    v.finish_rename();
    assert_eq!((raw(&v, "a.txt").as_str(), raw(&v, "b.txt").as_str()), ("second", "the first"));
    assert_eq!(v.read("a.txt").unwrap().0.title, "Second");
    assert_eq!(raw(&v, "same.md"), "[a](b.txt)\n");
    assert_eq!(raw(&v, "edited.md"), "the second is [a](a.txt)\n");

    // Killed before the move, and the new name taken since: that is not the file that was moved.
    let (_d, v) = open(&[("a.md", "a"), ("n.md", "[[a]]\n")]);
    assert!(!killed_at(1, || drop(v.rename_linked("a.md", "b.md"))));
    v.write_raw("b.md", b"something else").unwrap();
    v.finish_rename();
    assert_eq!((raw(&v, "n.md").as_str(), record(&v).exists()), ("[[a]]\n", false));
}

/// A card made under the new name since is newer than the one left under the old.
#[test]
fn a_newer_card_stays() {
    let (_d, v) = open(&[("a.txt", "a")]);
    v.set_title("a.txt", "Old").unwrap();
    assert!(!killed_at(2, || drop(v.rename_linked("a.txt", "b.txt"))));
    v.set_title("b.txt", "New").unwrap();
    v.finish_rename();
    assert_eq!(v.read("b.txt").unwrap().0.title, "New");
}

/// Another Orbis in the middle of its own rename holds the lock.
#[test]
fn a_rename_going_on_is_left_alone() {
    let (_d, v) = open(&[("a.md", "a"), ("n.md", "[[a]]\n")]);
    let held = v.lock().unwrap();
    assert!(!killed_at(2, || drop(v.rename_linked("a.md", "b.md"))));
    let (other, (tx, rx)) = (v.clone(), std::sync::mpsc::channel());
    let t = std::thread::spawn(move || {
        tx.send(()).unwrap();
        other.finish_rename();
    });
    rx.recv().unwrap();
    assert!(record(&v).exists() && raw(&v, "n.md") == "[[a]]\n");
    drop(held);
    t.join().unwrap();
    assert_eq!((raw(&v, "n.md").as_str(), record(&v).exists()), ("[[b]]\n", false));
}

/// The record can be damaged, or come with a folder made by someone else.
#[test]
fn a_bad_record_does_no_harm() {
    let t = tempfile::tempdir().unwrap();
    let v = Vault::open(t.path().join("v")).unwrap();
    fs::write(t.path().join("secret.md"), "[[a]]\n").unwrap();
    for (p, s) in [("b.md", "b"), ("b.txt", "b"), ("n.md", "[[a]] [[b]]\n"), ("node_modules/n.md", "[[a]]\n")] {
        v.write_raw(p, s.as_bytes()).unwrap();
    }
    v.set_title("b.txt", "Mine").unwrap();
    let before = state(&v);
    let rev = revision_of(b"[[a]]\n");
    let notes = serde_json::json!({"../secret.md": rev, "node_modules/n.md": rev, ".orbis/meta/b.txt.json": rev, "missing.md": rev, "/": ""});
    let make = |from: &str, to: &str, first: &str| serde_json::json!({"from": from, "to": to, "first": first, "stamp": null, "notes": notes}).to_string();
    let mut bad = vec![String::new(), "{".into(), "[]".into(), "\0\0\0".into(), "[".repeat(100_000), "{\"from\": 5}".into()];
    for (from, to) in [("../secret.md", "b.md"), ("a.md", "../secret.md"), ("a.md", ".orbis/index.db"), ("", ""), ("b.md", "b.md"), ("C:/x", "b.md"), ("a.md", "b.md"), ("a.txt", "b.txt"), ("b.txt", "b.md"), ("a", "missing")] {
        bad.extend(["", "/../../secret.md", "/x", "x", "é"].map(|first| make(from, to, first)));
    }
    for text in bad {
        fs::write(record(&v), &text).unwrap();
        let v = Vault::open(&v.root).unwrap();
        v.finish_rename();
        assert_eq!(state(&v), before, "{}", &text[..text.len().min(200)]);
        assert_eq!(fs::read_to_string(t.path().join("secret.md")).unwrap(), "[[a]]\n");
    }
}

/// Where the record can't be written, a rename does what it always did.
#[test]
fn renames_without_a_record() {
    let (_d, v) = open(&[("a.md", "a"), ("n.md", "[[a]]\n")]);
    fs::create_dir(record(&v)).unwrap();
    v.finish_rename();
    v.rename_linked("a.md", "b.md").unwrap();
    assert_eq!(raw(&v, "n.md"), "[[b]]\n");
    // One that fails leaves no record behind.
    fs::remove_dir(record(&v)).unwrap();
    v.write_raw("file", b"").unwrap();
    assert!(v.rename_linked("b.md", "file/b.md").is_err());
    assert!(v.root.join("b.md").exists() && !record(&v).exists());
}

#[test]
fn says_whose_card_stayed_behind() {
    let (d, v) = open(&[("sub/a.txt", "a"), ("n.md", "[a](sub/a.txt)\n")]);
    let out = d.path().join("elsewhere");
    fs::create_dir(&out).unwrap();
    link_dir(&v.root.join(META_DIR).join("meta").join("sub"), &out);
    let r = v.rename_linked("sub/a.txt", "b.txt").unwrap();
    assert_eq!((r.left, r.updated), (vec!["b.txt".to_string()], vec!["n.md".to_string()]));
    v.rename_linked("b.txt", "sub/a.txt").unwrap();
    assert_eq!(v.rename_folder("sub", "sub2").unwrap().0.left, ["sub2/a.txt"]);
}
