use super::*;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn open() -> (tempfile::TempDir, Vault) {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    (d, v)
}

fn put(v: &Vault, rel: &str) -> PathBuf {
    let p = v.root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, "text").unwrap();
    p
}

/// As the index does it, `days` from now.
fn tidy(v: &Vault, days: u32) {
    v.tidy(v.walk_past(|_, _| Ok(())).unwrap(), SystemTime::now() + DAY * days);
}

#[test]
fn what_tempfile_makes_is_known_by_its_name() {
    let d = tempfile::tempdir().unwrap();
    let made = (0..50).filter(|_| is_temp(tempfile::Builder::new().prefix(TEMP).tempfile_in(&d).unwrap().path().file_name().unwrap()));
    assert!(made.count() > 40); // about 1 in 200 is all small letters
}

#[test]
fn old_leftovers_go_and_fresh_ones_stay() {
    let (_d, v) = open();
    let files = ["notes/.orbis-tmp-aB3xY9", ".orbis-tmp-aB3xY9", ".orbis/meta/files/.orbis-tmp-aB3xY9", ".orbis/agent/.orbis-tmp-aB3xY9", ".orbis/.orbis-tmp-aB3xY9"].map(|p| put(&v, p));
    let folder = put(&v, ".orbis-tmp-Zz81Qp/Home/a.md");
    tidy(&v, 6);
    assert!(files.iter().chain([&folder]).all(|p| p.exists()));
    tidy(&v, 8);
    for p in &files {
        assert!(!p.exists(), "{p:?}");
    }
    assert!(!v.root.join(".orbis-tmp-Zz81Qp").exists());
}

/// An import dates its temp files like the ones in the zip.
#[test]
fn a_temp_file_with_an_old_date_is_still_in_use() {
    let (_d, v) = open();
    let p = put(&v, "notes/.orbis-tmp-aB3xY9");
    fs::File::options().write(true).open(&p).unwrap().set_modified(SystemTime::now() - DAY * 900).unwrap();
    if fs::metadata(&p).unwrap().created().is_err() {
        return; // this disk doesn't say
    }
    tidy(&v, 0);
    assert!(p.exists());
}

#[test]
fn what_somebody_else_made_stays() {
    let (_d, v) = open();
    let theirs = [
        ".orbis-tmp-backup", ".orbis-tmp-aB3xY9.md", ".orbis-tmp-aB3xY", ".orbis-tmp-aB3xY99", ".orbis-tmp-aB-xY9", "orbis-tmp-aB3xY9",
        ".Orbis-tmp-aB3xY9", ".orbis-tmp-", "notes/.orbis-tmp-aB3xY9/a.md", ".git/.orbis-tmp-aB3xY9",
    ]
    .map(|p| put(&v, p));
    tidy(&v, 1000);
    for p in &theirs {
        assert!(p.exists(), "{p:?}");
    }
}

#[test]
fn a_link_is_neither_followed_nor_removed() {
    let (d, v) = open();
    let out = tempfile::tempdir().unwrap();
    let precious = out.path().join(".orbis-tmp-aB3xY9");
    fs::write(&precious, "precious").unwrap();
    let link = d.path().join(".orbis-tmp-Zz81Qp");
    crate::tests::link_dir(&link, out.path());
    crate::tests::link_dir(&d.path().join("linked"), out.path());
    fs::create_dir_all(v.root.join(META_DIR).join("meta")).unwrap();
    crate::tests::link_dir(&v.root.join(META_DIR).join("meta").join("sub"), out.path());
    tidy(&v, 8);
    // Even when a folder on the way became a link after the walk.
    v.tidy(vec![v.root.join("linked/.orbis-tmp-aB3xY9")], SystemTime::now() + DAY * 8);
    assert_eq!(fs::read_to_string(&precious).unwrap(), "precious");
    assert!(link.is_symlink());
}

#[test]
fn nothing_is_cleared_while_the_folder_is_in_use() {
    let (_d, v) = open();
    let p = put(&v, "notes/.orbis-tmp-aB3xY9");
    let held = v.lock().unwrap();
    tidy(&v, 8);
    assert!(p.exists());
    drop(held);
    tidy(&v, 8);
    assert!(!p.exists());
}

/// Another program has one open; the others still go.
#[test]
#[cfg(windows)]
fn a_leftover_that_is_in_use_does_no_harm() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_d, v) = open();
    let (a, b) = (put(&v, "notes/.orbis-tmp-aB3xY9"), put(&v, "pages/.orbis-tmp-aB3xY9"));
    let held = fs::File::options().read(true).share_mode(0).open(&a).unwrap();
    tidy(&v, 8);
    assert!(a.exists() && !b.exists());
    drop(held);
    assert_eq!(fs::read_to_string(&a).unwrap(), "text");
}

#[test]
fn exports_are_tidied_only_right_where_they_went() {
    let d = tempfile::tempdir().unwrap();
    let [old, theirs, deeper] = [".orbis-tmp-aB3xY9", "orbis.zip", "Other/.orbis-tmp-aB3xY9"].map(|n| d.path().join(n));
    let folder = d.path().join(".orbis-tmp-Zz81Qp");
    fs::create_dir_all(d.path().join("Other")).unwrap();
    fs::create_dir_all(&folder).unwrap();
    for p in [&old, &theirs, &deeper] {
        fs::write(p, "zip").unwrap();
    }
    tidy_exports(d.path(), SystemTime::now() + DAY * 6);
    assert!(old.exists());
    tidy_exports(d.path(), SystemTime::now() + DAY * 8);
    assert!(!old.exists() && theirs.exists() && deeper.exists() && folder.exists());
}
