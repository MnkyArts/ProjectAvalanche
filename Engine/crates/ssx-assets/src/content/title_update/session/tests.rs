use std::path::PathBuf;

use super::*;
use crate::content::title_update::{BuildDate, TuSkip};

fn temp(what: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("ssx-tu-session-{what}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_id_names_the_version_the_delta_and_the_patch() {
    let a = id_of(0x0302, b"xexp", Some(b"patch"));
    assert_eq!(a, id_of(0x0302, b"xexp", Some(b"patch")));
    for other in [
        id_of(0x0102, b"xexp", Some(b"patch")),
        id_of(0x0302, b"xexq", Some(b"patch")),
        id_of(0x0302, b"xexp", Some(b"patci")),
        id_of(0x0302, b"xexp", None),
        id_of(0x0302, b"xexp", Some(b"")),
        id_of(0x0302, b"xexpp", Some(b"atch")),
    ] {
        assert_ne!(a, other);
    }
    assert_ne!(id_of(0x0302, b"", None), id_of(0x0302, b"", Some(b"")));
}

const MEMBERS: [(&str, &[u8]); 3] =
    [("data/common/scripts/a.lua", b"-- a"), ("data/common/scripts/b.lua", b"-- b"), ("data/xenon/loc/x.db", b"loc")];

fn installed(dir: &Path) {
    std::fs::write(dir.join("package"), b"the package").unwrap();
    std::fs::write(dir.join("default.xexp"), b"the delta").unwrap();
    std::fs::write(dir.join("patch0.big"), b"the patch").unwrap();
    for (path, bytes) in MEMBERS {
        let p = dir.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
}

fn check(dir: &Path, patch: bool) -> Result<(), String> {
    let mut files: Vec<(&str, &[u8])> = vec![("default.xexp", b"the delta")];
    let members: BTreeMap<String, Vec<u8>> = if patch {
        files.push(("patch0.big", b"the patch"));
        MEMBERS.iter().map(|(p, b)| (p.to_string(), b.to_vec())).collect()
    } else {
        BTreeMap::new()
    };
    let decode = |m: &Vec<u8>| Ok(m.clone());
    check_folder(dir, &Layout { files: &files, patch, members: &members, decode: &decode })
}

#[test]
fn the_installed_folder_is_exactly_the_packages() {
    let dir = temp("good");
    installed(&dir);
    assert_eq!(check(&dir, true), Ok(()));
    type Edit = fn(&Path);
    let edits: [(&str, Edit); 10] = [
        ("an extra file at the top", |d| std::fs::write(d.join("notes.txt"), b"x").unwrap()),
        ("the decode root a loader reads", |d| {
            std::fs::create_dir_all(d.join("bootcache/data/common/scripts")).unwrap();
            std::fs::write(d.join("bootcache/data/common/scripts/a.lua"), b"-- other").unwrap();
        }),
        ("the delta missing", |d| std::fs::remove_file(d.join("default.xexp")).unwrap()),
        ("the patch changed", |d| std::fs::write(d.join("patch0.big"), b"the patcH").unwrap()),
        ("the patch longer", |d| std::fs::write(d.join("patch0.big"), b"the patch!").unwrap()),
        ("a member changed", |d| std::fs::write(d.join(MEMBERS[0].0), b"-- A").unwrap()),
        ("a member missing", |d| std::fs::remove_file(d.join(MEMBERS[2].0)).unwrap()),
        ("a file no member", |d| std::fs::write(d.join("data/common/scripts/c.lua"), b"-- c").unwrap()),
        ("a member's case", |d| {
            std::fs::rename(d.join(MEMBERS[1].0), d.join("data/common/scripts/B.lua")).unwrap();
        }),
        ("no data folder", |d| std::fs::remove_dir_all(d.join("data")).unwrap()),
    ];
    for (what, edit) in edits {
        let d = temp("edit");
        installed(&d);
        edit(&d);
        assert!(check(&d, true).is_err(), "{what}");
        std::fs::remove_dir_all(&d).unwrap();
    }
    let code = temp("code");
    std::fs::write(code.join("package"), b"p").unwrap();
    std::fs::write(code.join("default.xexp"), b"the delta").unwrap();
    assert_eq!(check(&code, false), Ok(()));
    std::fs::create_dir_all(code.join("data/common")).unwrap();
    assert!(check(&code, false).is_err(), "a data folder beside a code-only update");
    std::fs::remove_dir_all(&code).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn links_and_deep_folders_are_refused() {
    let deep = temp("deep");
    installed(&deep);
    let mut p = deep.join("data");
    for i in 0..MAX_WALK_DEPTH {
        p = p.join(format!("d{i}"));
    }
    std::fs::create_dir_all(&p).unwrap();
    assert!(check(&deep, true).is_err_and(|e| e.contains("deep")));
    std::fs::remove_dir_all(&deep).unwrap();
    #[cfg(unix)]
    {
        let link = temp("link");
        installed(&link);
        let target = link.join(MEMBERS[0].0);
        std::fs::remove_file(&target).unwrap();
        let elsewhere = link.join("../outside.lua");
        std::fs::write(&elsewhere, MEMBERS[0].1).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &target).unwrap();
        assert!(check(&link, true).is_err_and(|e| e.contains("link")));
        std::fs::remove_file(&elsewhere).unwrap();
        std::fs::remove_dir_all(&link).unwrap();
    }
}

fn entry(folder: &str, enabled: bool, ready: bool) -> TuEntry {
    TuEntry {
        folder: folder.into(),
        root: PathBuf::from("/tu").join(folder),
        name: folder.into(),
        enabled,
        target_version: 0x0302,
        id: [3; 32],
        identity: None,
        build_date: BuildDate::NoDiscHeader,
        has_patch: true,
        members: 0,
        bytes: 0,
        ready,
    }
}

#[test]
fn a_servers_title_update_folder_has_no_problems() {
    let skip = |folder: &str, reason: &str| TuSkip { folder: folder.into(), reason: reason.into() };
    let set = TuSet {
        root: PathBuf::from("/tu"),
        entries: vec![entry("three", true, true), entry("one", true, true), entry("off", false, false)],
        skipped: vec![skip("one", "one title update applies: 3.02 is used; 1.02 is not")],
        list_error: None,
        applied: Some(0),
        refused: std::collections::BTreeMap::new(),
    };
    assert!(problems(&set).is_empty(), "{:?}", problems(&set));
    let broken = TuSet {
        entries: vec![entry("three", true, false)],
        skipped: vec![skip(LIST_FILE, "format 2"), skip("gone", "package: not a file")],
        list_error: Some("format 2".into()),
        applied: None,
        ..set
    };
    let p = problems(&broken);
    assert_eq!(p.len(), 3, "{p:?}");
    assert!(p[0].contains("format 2") && p[1].starts_with("gone:") && p[2].starts_with("three:"), "{p:?}");
}

#[test]
fn the_games_state_is_the_mounted_update() {
    assert_eq!(session_state(None, None), Ok(None));
    let set = TuSet { entries: vec![entry("three", true, true)], applied: Some(0), ..TuSet::default() };
    assert!(session_state(Some(&set), None).is_err());
    assert!(session_state(None, Some(Path::new("/tu/three"))).is_err());
    assert!(session_state(Some(&set), Some(Path::new("/tu/other"))).is_err());
    assert!(session_state(Some(&set), Some(&PathBuf::from("/tu").join("three"))).is_err_and(|e| e.contains("package")));
    let none = TuSet::default();
    assert_eq!(session_state(Some(&none), None), Ok(None));
}
