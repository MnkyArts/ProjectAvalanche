use std::path::PathBuf;

use super::*;
use crate::value::{ElementId, NetValue};

const CAPS: StorageCaps = StorageCaps { keys: 8, bytes: 4096, flush_every: Duration::from_secs(1) };

fn root(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ssx-script-storage-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn s(t: &str) -> NetValue {
    NetValue::String(t.as_bytes().to_vec())
}

fn write(store: &Store) {
    let (dir, bytes) = store.snapshot().unwrap();
    write_file(&dir, store.file, &bytes).unwrap();
}

#[test]
fn values_are_written_synced_and_read_back() {
    let r = root("round");
    let mut st = Store::open(&r, "pkg", &CAPS);
    assert!(st.unavailable.is_none());
    st.set("best", Some(&NetValue::Number(12.5)), &CAPS).unwrap();
    st.set("name", Some(&s("elise")), &CAPS).unwrap();
    st.set("gone", Some(&s("x")), &CAPS).unwrap();
    st.set("gone", None, &CAPS).unwrap();
    write(&st);
    assert!(!r.join("pkg/storage.bin.partial").exists(), "the partial file was renamed");
    let back = Store::open(&r, "pkg", &CAPS);
    assert_eq!(
        (back.get("best"), back.get("name"), back.get("gone")),
        (Some(NetValue::Number(12.5)), Some(s("elise")), None)
    );
    assert_eq!((back.keys(), back.bytes()), (st.keys(), st.bytes()));
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn keys_values_and_totals_are_capped() {
    let r = root("caps");
    let mut st = Store::open(&r, "pkg", &CAPS);
    for bad in [&b""[..], b"a/b", b"k\x00", &[b'k'; 65]] {
        assert!(check_key(bad).is_err(), "{bad:?}");
    }
    assert!(st.set("e", Some(&NetValue::Element(ElementId(5))), &CAPS).unwrap_err().contains("element"));
    assert!(st.set("big", Some(&NetValue::String(vec![b'x'; 70_000])), &CAPS).is_err());
    for i in 0..8 {
        st.set(&format!("k{i}"), Some(&NetValue::Bool(true)), &CAPS).unwrap();
    }
    assert!(st.set("k8", Some(&NetValue::Bool(true)), &CAPS).unwrap_err().contains("8 keys"));
    st.set("k0", Some(&NetValue::String(vec![b'x'; 3000])), &CAPS).unwrap();
    assert!(st.set("k1", Some(&NetValue::String(vec![b'x'; 2000])), &CAPS).unwrap_err().contains("at most 4096"));
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn a_file_that_does_not_read_back_is_left_alone() {
    let r = root("corrupt");
    let mut st = Store::open(&r, "pkg", &CAPS);
    st.set("a", Some(&s("b")), &CAPS).unwrap();
    write(&st);
    let file = r.join("pkg/storage.bin");
    let mut bytes = std::fs::read(&file).unwrap();
    bytes[10] ^= 0x40;
    std::fs::write(&file, &bytes).unwrap();
    let mut broken = Store::open(&r, "pkg", &CAPS);
    assert!(broken.unavailable.as_deref().unwrap().contains("does not read back"));
    assert!(broken.set("a", Some(&s("c")), &CAPS).unwrap_err().contains("no storage"));
    assert!(broken.snapshot().is_none(), "nothing would be written over it");
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    let _ = std::fs::remove_dir_all(&r);
}

#[cfg(unix)]
#[test]
fn links_are_never_followed() {
    let r = root("links");
    let elsewhere = root("links-elsewhere");
    std::os::unix::fs::symlink(&elsewhere, r.join("pkg")).unwrap();
    let st = Store::open(&r, "pkg", &CAPS);
    assert!(st.unavailable.as_deref().unwrap().contains("without following links"), "{:?}", st.unavailable);
    std::fs::create_dir_all(r.join("other")).unwrap();
    std::fs::write(elsewhere.join("secret"), b"x").unwrap();
    std::os::unix::fs::symlink(elsewhere.join("secret"), r.join("other/storage.bin")).unwrap();
    let st = Store::open(&r, "other", &CAPS);
    assert!(st.unavailable.as_deref().unwrap().contains("without following links"), "{:?}", st.unavailable);
    let _ = std::fs::remove_dir_all(&r);
    let _ = std::fs::remove_dir_all(&elsewhere);
}

#[test]
fn the_writer_writes_off_the_caller_and_reports_back() {
    let r = root("writer");
    let writer = Writer::new(r.clone()).unwrap();
    let mut st = Store::open(&r, "pkg", &CAPS);
    st.set("a", Some(&NetValue::Number(1.0)), &CAPS).unwrap();
    assert!(st.dirty && writer.queue("pkg", &mut st) && !st.dirty);
    assert!(writer.settled("pkg"), "the write finished within the bound");
    assert_eq!(Store::open(&r, "pkg", &CAPS).get("a"), Some(NetValue::Number(1.0)));
    st.set("a", Some(&NetValue::Number(2.0)), &CAPS).unwrap();
    assert!(writer.queue_final("pkg", &mut st));
    drop(writer);
    assert_eq!(Store::open(&r, "pkg", &CAPS).get("a"), Some(NetValue::Number(2.0)), "written before the writer went");
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn the_players_settings_are_a_file_of_their_own() {
    let r = root("settings");
    let mut st = Store::open(&r, "pkg", &CAPS);
    st.set("best", Some(&NetValue::Number(1.0)), &CAPS).unwrap();
    write(&st);
    let mut set = Store::open_file(&r, "pkg", StoreFile::Settings, &SETTINGS_CAPS);
    assert!(set.unavailable.is_none());
    assert_eq!(set.keys(), 0, "the script's storage is not the player's settings");
    set.set("hud.scale", Some(&NetValue::Number(1.5)), &SETTINGS_CAPS).unwrap();
    write(&set);
    let back = Store::open_file(&r, "pkg", StoreFile::Settings, &SETTINGS_CAPS);
    assert_eq!(back.get("hud.scale"), Some(NetValue::Number(1.5)));
    assert_eq!(Store::open(&r, "pkg", &CAPS).get("hud.scale"), None);
    std::fs::copy(r.join("pkg").join("storage.bin"), r.join("pkg").join("settings.bin")).unwrap();
    let mut wrong = Store::open_file(&r, "pkg", StoreFile::Settings, &SETTINGS_CAPS);
    assert!(wrong.unavailable.as_deref().is_some_and(|w| w.contains("magic")), "{:?}", wrong.unavailable);
    assert!(wrong.set("x", Some(&NetValue::Bool(true)), &SETTINGS_CAPS).is_err());
    assert!(StoreFile::Settings.check_key(&[b'a'; 128]).is_ok());
    assert!(StoreFile::Settings.check_key(b"a b").is_err());
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn merged_packages_carry_their_keys_over_once_with_their_ids_renamed() {
    let r = root("merge");
    let mut music = Store::open(&r, "custom-music", &CAPS);
    music.set("favorites", Some(&s("custom-music:user/audio/a\ncustom-music:user/audio/b")), &CAPS).unwrap();
    music.set("shared", Some(&s("music's")), &CAPS).unwrap();
    write(&music);
    let mut back = Store::open(&r, "custom-menu-background", &CAPS);
    let choice = NetValue::Table(vec![(s("id"), s("custom-menu-background:user/image/x")), (s("kind"), s("image"))]);
    back.set("current", Some(&choice), &CAPS).unwrap();
    back.set("shared", Some(&s("background's")), &CAPS).unwrap();
    write(&back);
    let (n, notes) =
        merge_packages(&r, "enhanced-menus", &["cheat-menu", "custom-music", "custom-menu-background"]).unwrap();
    assert_eq!((n, notes.len()), (3, 0), "the first one's \"shared\" kept: {notes:?}");
    assert!(!r.join("cheat-menu").exists(), "no folder made for a package that stored nothing");
    let em = Store::open(&r, "enhanced-menus", &CAPS);
    assert_eq!(em.get("favorites"), Some(s("enhanced-menus:user/audio/a\nenhanced-menus:user/audio/b")));
    assert_eq!(em.get("shared"), Some(s("music's")));
    let NetValue::Table(t) = em.get("current").unwrap() else { panic!("not a table") };
    assert!(t.contains(&(s("id"), s("enhanced-menus:user/image/x"))));
    assert_eq!(Store::open(&r, "custom-music", &CAPS).get("shared"), Some(s("music's")), "the old one left as it was");
    let (again, _) = merge_packages(&r, "enhanced-menus", &["custom-music"]).unwrap();
    assert_eq!(again, 0, "once: the merged package has a storage file of its own now");
}
