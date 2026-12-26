use std::collections::BTreeMap;
use std::path::PathBuf;

use super::super::super::setup::ARCHIVES;
use super::*;
use crate::folder::tests::{Setup, Temp, folder as set_up};

const FILES: usize = ARCHIVES.len() + 3;

fn member(n: usize) -> String {
    format!("big/{0}/data/m_{0}.bin", ARCHIVES[n])
}

fn picture(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(at) = dirs.pop() {
        for entry in fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if fs::symlink_metadata(&path).unwrap().is_dir() {
                dirs.push(path);
            } else {
                found.insert(path.strip_prefix(dir).unwrap().to_path_buf(), fs::read(&path).unwrap_or_default());
            }
        }
    }
    found
}

fn source(temp: &Temp) -> (PathBuf, PathBuf) {
    let (from, to) = (temp.0.join("old/GameData"), temp.0.join("new/GameData"));
    fs::create_dir_all(&from).unwrap();
    set_up(&from, Setup::Now);
    for path in ["old/mine.txt", "old/GameData/mine.txt", "old/GameData/big/cache1/mine.bin", "new/mine.txt"] {
        let path = temp.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "the player's").unwrap();
    }
    (from, to)
}

fn quiet(_: &Progress) {}

#[test]
fn the_copy_is_whole_and_the_old_folder_untouched() {
    let temp = Temp::new("copy");
    let (from, to) = source(&temp);
    let before = picture(&temp.0.join("old"));
    let copied = copy(&from, &to, &AtomicBool::new(false), &mut quiet).unwrap();
    assert_eq!((copied.files, copied.kept), (FILES, 0));
    let mut after = picture(&temp.0.join("old"));
    assert_eq!(after.remove(Path::new("GameData/setup.lock")), Some(Vec::new()));
    assert_eq!(after, before);
    assert!(matches!(folder::state(&to), State::Complete { marked: true, files: FILES }));
    let mut wanted = before;
    wanted.retain(|path, _| path.starts_with("GameData") && !path.ends_with("mine.txt") && !path.ends_with("mine.bin"));
    wanted.insert(PathBuf::from("GameData/setup.lock"), Vec::new());
    let now: BTreeMap<_, _> =
        picture(&temp.0.join("new")).into_iter().filter(|(path, _)| path.starts_with("GameData")).collect();
    assert_eq!(now.keys().collect::<Vec<_>>(), wanted.keys().collect::<Vec<_>>());
    assert_eq!(fs::read(to.join(INDEX_FILE)).unwrap(), fs::read(from.join(INDEX_FILE)).unwrap());
    assert_eq!(fs::read(temp.0.join("new/mine.txt")).unwrap(), b"the player's");
    let again = copy(&from, &to, &AtomicBool::new(false), &mut quiet).unwrap();
    assert_eq!(again.kept, FILES, "a second call finds it done");
}

#[test]
fn a_stopped_copy_goes_on() {
    for stop in 1..3 * FILES + 2 {
        let temp = Temp::new("copy stop");
        let (from, to) = source(&temp);
        let cancel = AtomicBool::new(false);
        let mut calls = 0;
        let stopped = copy(&from, &to, &cancel, &mut |_| {
            calls += 1;
            if calls == stop {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        if stopped.is_ok() {
            assert!(stop >= 3 * FILES, "{stop}: the last call comes after the last check");
            continue;
        }
        assert!(stopped.unwrap_err().is::<Cancelled>());
        assert_eq!(folder::state(&to), State::Unfinished, "{stop}");
        let copied = copy(&from, &to, &AtomicBool::new(false), &mut quiet).unwrap();
        assert!(copied.kept <= (stop / 2).min(FILES), "{stop}: {copied:?}");
        assert!(folder::state(&to).is_complete());
        assert!(!to.join(rows::ROWS_FILE).exists());
    }
}

#[test]
fn a_damaged_source_is_not_moved() {
    let temp = Temp::new("copy damaged");
    let (from, to) = source(&temp);
    let damaged = fs::read(from.join(member(0))).unwrap().to_ascii_uppercase();
    fs::write(from.join(member(0)), damaged).unwrap();
    let why = copy(&from, &to, &AtomicBool::new(false), &mut quiet).unwrap_err().to_string();
    assert!(why.contains("not the file its index lists"), "{why}");
    assert_eq!(folder::state(&to), State::Unfinished);
    fs::remove_file(from.join(member(1))).unwrap();
    let why = copy(&from, &to, &AtomicBool::new(false), &mut quiet).unwrap_err().to_string();
    assert!(why.contains("not whole"), "{why}");
}

#[test]
fn only_into_an_empty_folder_or_its_own_copy() {
    let temp = Temp::new("copy target");
    let (from, to) = source(&temp);
    fs::create_dir_all(&to).unwrap();
    fs::write(to.join("theirs.txt"), "the player's").unwrap();
    assert!(copy(&from, &to, &AtomicBool::new(false), &mut quiet).unwrap_err().to_string().contains("not empty"));
    assert_eq!(picture(&to).keys().collect::<Vec<_>>(), [Path::new("setup.lock"), Path::new("theirs.txt")]);
    let other = temp.0.join("other");
    fs::create_dir_all(&other).unwrap();
    set_up(&other, Setup::Now);
    fs::write(other.join(member(0)), b"x").unwrap();
    let before = picture(&other);
    assert!(copy(&from, &other, &AtomicBool::new(false), &mut quiet).is_err());
    assert_eq!(
        picture(&other).into_keys().filter(|p| p != Path::new("setup.lock")).collect::<Vec<_>>(),
        before.into_keys().collect::<Vec<_>>()
    );
}

#[cfg(unix)]
#[test]
fn never_through_a_link() {
    let temp = Temp::new("copy link");
    let (from, to) = source(&temp);
    fs::create_dir_all(temp.0.join("outside")).unwrap();
    fs::write(temp.0.join("outside/m.bin"), b"the player's").unwrap();
    let file = from.join(member(0));
    let bytes = fs::read(&file).unwrap();
    fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(temp.0.join("outside/m.bin"), &file).unwrap();
    assert!(copy(&from, &to, &AtomicBool::new(false), &mut quiet).is_err(), "a link in the old folder");
    fs::remove_file(&file).unwrap();
    fs::write(&file, bytes).unwrap();
    let cancel = AtomicBool::new(true);
    assert!(copy(&from, &to, &cancel, &mut quiet).unwrap_err().is::<Cancelled>());
    fs::create_dir_all(to.join("big")).unwrap();
    std::os::unix::fs::symlink(temp.0.join("outside"), to.join("big").join(ARCHIVES[0])).unwrap();
    let why = copy(&from, &to, &AtomicBool::new(false), &mut quiet).unwrap_err().to_string();
    assert!(why.contains("a link or a file where a folder"), "{why}");
    assert_eq!(picture(&temp.0.join("outside")).into_values().collect::<Vec<_>>(), [b"the player's".to_vec()]);
}
