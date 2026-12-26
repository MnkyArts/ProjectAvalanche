use std::path::{Path, PathBuf};

use ssx_assets::app_folder::dev;

use super::*;
use crate::mods_record::Record;

fn place(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("launcher-devfill-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the test's folder");
    dir
}

fn package(app: &Path, name: &str, version: &str) {
    use ssx_modtool::content::modtool::{Template, new_package};
    let mods = app.join("Mods");
    std::fs::create_dir_all(&mods).unwrap();
    let dir = new_package(name, Template::Shader, &mods, Path::new("")).expect("the template");
    let manifest = dir.join(ssx_content::manifest::MANIFEST_FILE);
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, text.replace("version = \"0.1.0\"", &format!("version = \"{version}\""))).unwrap();
}

fn record(folder: &str, version: &str, repo_id: u64) -> Record {
    Record {
        folder: folder.into(),
        name: folder.into(),
        repo_id,
        repo: format!("someone/{folder}"),
        version: version.into(),
        sha256: "a".repeat(64),
        channel: "release".into(),
    }
}

fn copy_of(copy: &Path, app: &Path) -> ssx_assets::app_folder::AppFolder {
    ssx_assets::app_folder::AppFolder {
        path: copy.to_path_buf(),
        source: ssx_assets::app_folder::Source::Home,
        program_dir: None,
        recomplauncher: false,
        ignored: Vec::new(),
        dev_copy_of: Some(app.to_path_buf()),
    }
}

const LIST: &str = "format = 1\n\n[[mods]]\nfolder = \"neon-board\"\nenabled = true\n\n[[mods]]\nfolder = \"old-pack\"\nenabled = true\n";

fn as_build_6_made_it(root: &Path) -> (PathBuf, PathBuf) {
    let app = root.join("app");
    let copy = app.join(dev::FOLDER);
    for dir in [&app, &copy] {
        package(dir, "neon-board", "1.2.0");
    }
    package(&app, "old-pack", "1.0.0");
    package(&copy, "old-pack", "1.1.0");
    std::fs::write(app.join("mods.toml"), LIST).unwrap();
    let mut records = Records::default();
    records.insert(record("neon-board", "1.2.0", 11));
    records.insert(record("old-pack", "1.0.0", 12));
    records.write(&app).unwrap();
    std::fs::create_dir_all(app.join("ModFiles/neon-board")).unwrap();
    std::fs::write(app.join("ModFiles/neon-board/colours.txt"), b"cyan").unwrap();
    std::fs::write(copy.join(dev::MARK), br#"{"format": 1, "first": "0.5.0-dev build 6"}"#).unwrap();
    (app, copy)
}

#[test]
fn a_copy_made_by_build_6_is_filled_in_once() {
    let root = place("once");
    let (app, copy) = as_build_6_made_it(&root);
    assert!(!dev::filled(&copy));
    let lines = fill(&app, &copy).expect("filled in");
    assert!(lines[0].contains("mods.toml, ModFiles, 1 record(s) in mods-origins.toml"), "{lines:?}");
    assert_eq!(std::fs::read_to_string(copy.join("mods.toml")).unwrap(), LIST, "the list as the player had it");
    assert_eq!(std::fs::read(copy.join("ModFiles/neon-board/colours.txt")).unwrap(), b"cyan");
    let (records, why) = Records::read(&copy);
    assert_eq!(why, None);
    assert_eq!(records.get("neon-board"), Some(&record("neon-board", "1.2.0", 11)));
    assert_eq!(records.get("old-pack"), None, "the copy's old-pack is 1.1.0 now, not the 1.0.0 recorded");
    assert!(dev::filled(&copy) && !copy.join(dev::FILL_STAGING).exists());
    let mark = std::fs::read_to_string(copy.join(dev::MARK)).unwrap();
    assert!(mark.contains("0.5.0-dev build 6"), "the mark keeps what it said: {mark}");
    std::fs::remove_file(copy.join("mods.toml")).unwrap();
    let folder = copy_of(&copy, &app);
    at_start(&folder);
    assert!(!copy.join("mods.toml").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_copys_own_files_are_never_written_over() {
    let root = place("own");
    let (app, copy) = as_build_6_made_it(&root);
    let own_list = "format = 1\n\n[[mods]]\nfolder = \"neon-board\"\nenabled = false\n";
    std::fs::write(copy.join("mods.toml"), own_list).unwrap();
    let mut own = Records::default();
    own.insert(record("neon-board", "1.2.0", 99));
    own.write(&copy).unwrap();
    fill(&app, &copy).expect("filled in");
    assert_eq!(std::fs::read_to_string(copy.join("mods.toml")).unwrap(), own_list, "the copy's own list stays");
    assert_eq!(Records::read(&copy).0, own, "the copy's own record stays; old-pack's does not match");
    std::fs::write(copy.join(crate::mods_record::FILE), b"format = 1\nbroken = [").unwrap();
    std::fs::write(copy.join(dev::MARK), br#"{"format": 1}"#).unwrap();
    let lines = fill(&app, &copy).expect("filled in");
    assert!(lines.iter().any(|l| l.contains("left as it is")), "{lines:?}");
    assert_eq!(std::fs::read(copy.join(crate::mods_record::FILE)).unwrap(), b"format = 1\nbroken = [");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_list_the_game_refuses_is_not_carried_over() {
    let root = place("refused");
    let (app, copy) = as_build_6_made_it(&root);
    std::fs::write(app.join("mods.toml"), "format = 1\n\n[[mods]]\nfolder = \"../escape\"\nenabled = true\n").unwrap();
    let lines = fill(&app, &copy).expect("filled in");
    assert!(lines.iter().any(|l| l.starts_with("mods.toml is not carried over")), "{lines:?}");
    assert!(!copy.join("mods.toml").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn a_fill_cut_short_is_finished_by_the_next_start() {
    let root = place("cut");
    let (app, copy) = as_build_6_made_it(&root);
    std::fs::create_dir_all(copy.join(dev::FILL_STAGING).join("mods.toml.part")).unwrap();
    std::os::unix::fs::symlink("/etc", app.join("ModFiles/neon-board/elsewhere")).unwrap();
    let folder = copy_of(&copy, &app);
    at_start(&folder);
    assert!(!dev::filled(&copy), "not recorded: the next start tries again");
    assert_eq!(std::fs::read_to_string(copy.join("mods.toml")).unwrap(), LIST, "what landed before the cut is whole");
    assert!(!copy.join("ModFiles").exists(), "an item lands whole or not at all");
    std::fs::remove_file(app.join("ModFiles/neon-board/elsewhere")).unwrap();
    at_start(&folder);
    assert!(dev::filled(&copy) && !copy.join(dev::FILL_STAGING).exists());
    assert_eq!(std::fs::read(copy.join("ModFiles/neon-board/colours.txt")).unwrap(), b"cyan");
    assert!(Records::read(&copy).0.get("neon-board").is_some());
    let _ = std::fs::remove_dir_all(&root);
}
