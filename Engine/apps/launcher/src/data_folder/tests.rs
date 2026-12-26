use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::json;
use ssx_assets::folder::{INDEX_FILE, State, state};
use ssx_content::hash::{ContentHash, ContentIndex};
use ssx_update::disk::Real;

use super::*;

pub(crate) struct Scratch(pub PathBuf);

impl Scratch {
    pub(crate) fn new(name: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ssx-launcher {name} {}-{number}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(ssx_install::place::without_mark(fs::canonicalize(dir).unwrap()))
    }

    pub(crate) fn at(&self, path: &str) -> PathBuf {
        path.split('/').fold(self.0.clone(), |at, part| at.join(part))
    }

    pub(crate) fn put(&self, path: &str, text: &str) {
        let path = self.at(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub(crate) fn picture(&self) -> BTreeMap<String, String> {
        let mut found = BTreeMap::new();
        let mut dirs = vec![self.0.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                let kind = fs::symlink_metadata(&path).unwrap().file_type();
                let what = if kind.is_symlink() {
                    "link".to_owned()
                } else if kind.is_dir() {
                    dirs.push(path.clone());
                    "folder".to_owned()
                } else {
                    String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned()
                };
                found.insert(path.strip_prefix(&self.0).unwrap().to_str().unwrap().replace('\\', "/"), what);
            }
        }
        found
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn link(to: &Path, at: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).unwrap();
    #[cfg(windows)]
    if std::os::windows::fs::symlink_dir(to, at).is_err() {
        let plain = |path: &Path| ssx_install::place::without_mark(path.to_path_buf());
        let made =
            std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(plain(at)).arg(plain(to)).status();
        assert!(made.unwrap().success());
    }
}

pub(crate) const UNPACKED: [&str; 6] = [
    "big/data0/data/xenon/a.bin",
    "big/data0/data/xenon/b.bin",
    "big/cache1/data/xenon/attribdb/ge_attribdb.vlt",
    "big/cache1/c.bin",
    "disc/data/common/fmv/alps.vp6",
    "disc/default.xex",
];

pub(crate) fn unpack(s: &Scratch, at: &str) {
    let mut index = ContentIndex::default();
    for path in UNPACKED {
        s.put(&format!("{at}/{path}"), path);
        index.entries.insert(path.to_owned(), (path.len() as u64, ContentHash::of(path.as_bytes())));
    }
    let text = index.to_tsv();
    let bytes: usize = UNPACKED.iter().map(|path| path.len()).sum();
    let archives: serde_json::Map<_, _> =
        setup::ARCHIVES.iter().map(|name| ((*name).to_owned(), json!({ "members": 1 }))).collect();
    let recorded =
        json!({ "files": UNPACKED.len(), "bytes": bytes, "blake3": ContentHash::of(text.as_bytes()).to_string() });
    let marker = json!({
        "format": 2, "complete": true, "finished": archives, "movies": { "files": 1 }, "executable": { "files": 1 },
        "content_index": recorded
    });
    s.put(&format!("{at}/{INDEX_FILE}"), &text);
    s.put(&format!("{at}/{}", setup::MARKER), &marker.to_string());
    s.put(&format!("{at}/{}", setup::SETUP_LOCK), "");
    assert!(matches!(state(&s.at(at)), State::Complete { marked: true, .. }));
}

pub(crate) fn players(s: &Scratch, at: &str, inside: bool) {
    let above = at.rsplit_once('/').map_or("", |(above, _)| above);
    for path in ["mine.txt", "GameData 2/setup.json", "GameDat/a"] {
        s.put(format!("{above}/{path}").trim_start_matches('/'), "the player's");
    }
    if inside {
        for path in
            ["mine.txt", "big/mine.txt", "big/data0/data/xenon/mine.bin", "disc/data/common/fmv/mine.vp6", "mods/a"]
        {
            s.put(&format!("{at}/{path}"), "the player's");
        }
    }
}

pub(crate) fn without_ours(mut picture: BTreeMap<String, String>, at: &str) -> BTreeMap<String, String> {
    let ours = UNPACKED.into_iter().chain([INDEX_FILE, setup::MARKER, setup::SETUP_LOCK]);
    for path in ours {
        assert!(picture.remove(&format!("{at}/{path}")).is_some(), "{path}");
    }
    let kept: Vec<String> =
        picture.iter().filter(|(_, what)| *what != "folder").map(|(path, _)| path.clone()).collect();
    let empty = |folder: &str| !kept.iter().any(|path| path.starts_with(&format!("{folder}/")));
    picture
        .retain(|path, what| what != "folder" || !(path.starts_with(&format!("{at}/")) || path == at) || !empty(path));
    picture
}

#[test]
fn the_players_files_around_the_game_data_stay() {
    for at in ["GameData", "a/b/Übung 雪/GameData"] {
        for inside in [false, true] {
            let s = Scratch::new("delete");
            unpack(&s, at);
            players(&s, at, inside);
            let wanted = without_ours(s.picture(), at);
            delete(&s.at(at), &Real).unwrap();
            assert_eq!(s.picture(), wanted, "{at} {inside}");
            assert_eq!(s.at(at).exists(), inside);
        }
    }
}

#[test]
fn a_link_in_the_folder_is_not_gone_through() {
    let s = Scratch::new("links");
    unpack(&s, "GameData");
    s.put("outside/data/xenon/a.bin", "the player's");
    fs::remove_dir_all(s.at("GameData/big/data0")).unwrap();
    link(&s.at("outside"), &s.at("GameData/big/data0"));
    link(&s.at("outside"), &s.at("GameData/mine"));
    delete(&s.at("GameData"), &Real).unwrap();
    let left: Vec<_> = s.picture().into_iter().filter(|(_, what)| what != "folder").collect();
    let link = |path: &str| (path.to_owned(), "link".to_owned());
    let outside = ("outside/data/xenon/a.bin".to_owned(), "the player's".to_owned());
    assert_eq!(left, [link("GameData/big/data0"), link("GameData/mine"), outside]);
}

#[test]
fn a_folder_reached_by_a_link() {
    let s = Scratch::new("by link");
    unpack(&s, "other drive/data");
    s.put("other drive/mine.txt", "the player's");
    s.put("app/mine.txt", "the player's");
    link(&s.at("other drive/data"), &s.at("app/GameData"));
    delete(&s.at("app/GameData"), &Real).unwrap();
    let left: Vec<_> = s.picture().into_keys().collect();
    assert_eq!(left, ["app", "app/mine.txt", "other drive", "other drive/mine.txt"]);
}

#[test]
fn what_no_setup_wrote_or_lists_stays() {
    let s = Scratch::new("not ours");
    unpack(&s, "GameData");
    let cases: [(&str, Option<&str>); 4] =
        [(setup::MARKER, None), (setup::MARKER, Some("{}")), (INDEX_FILE, None), (INDEX_FILE, Some("# not a list"))];
    for (file, text) in cases {
        let path = s.at("GameData").join(file);
        let was = fs::read(&path).unwrap();
        match text {
            Some(text) => fs::write(&path, text).unwrap(),
            None => fs::remove_file(&path).unwrap(),
        }
        let before = s.picture();
        assert!(delete(&s.at("GameData"), &Real).is_err(), "{file} {text:?}");
        assert_eq!(s.picture(), before, "{file} {text:?}");
        fs::write(&path, was).unwrap();
    }
    assert!(delete(&s.at("nothing"), &Real).is_err());
    let held = setup::hold_folder(&s.at("GameData")).unwrap();
    let before = s.picture();
    assert!(delete(&s.at("GameData"), &Real).unwrap_err().contains("another setup"), "a setup writes into it");
    assert_eq!(s.picture(), before);
    drop(held);
    delete(&s.at("GameData"), &Real).unwrap();
}

#[test]
fn a_cut_deletion_goes_on() {
    for step in 0..40 {
        let s = Scratch::new("cut");
        unpack(&s, "GameData");
        players(&s, "GameData", true);
        let wanted = without_ours(s.picture(), "GameData");
        let disk = Cut::after(step);
        let done = delete(&s.at("GameData"), &disk);
        let now = s.picture();
        assert!(wanted.iter().all(|(path, what)| now.get(path) == Some(what)), "step {step}");
        if done.is_ok() {
            assert!(step as usize > UNPACKED.len() && now == wanted, "step {step}");
            return;
        }
        delete(&s.at("GameData"), &Real).unwrap();
        assert_eq!(s.picture(), wanted, "step {step}");
    }
    panic!("never whole");
}

pub(crate) struct Cut(std::cell::Cell<u32>);

impl Cut {
    pub(crate) fn after(steps: u32) -> Self {
        Self(std::cell::Cell::new(steps))
    }

    pub(crate) fn left(&self) -> u32 {
        self.0.get()
    }

    fn step(&self) -> io::Result<()> {
        let left = self.0.get().checked_sub(1).ok_or_else(|| io::Error::other("cut"))?;
        self.0.set(left);
        Ok(())
    }
}

impl Files for Cut {
    fn move_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.step().and_then(|()| Real.move_new(from, to))
    }

    fn move_over(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.step().and_then(|()| Real.move_over(from, to))
    }

    fn copy_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.step().and_then(|()| Real.copy_new(from, to))
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.step().and_then(|()| Real.write(path, bytes))
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        self.step().and_then(|()| Real.remove(path))
    }

    fn make_folder(&self, path: &Path) -> io::Result<()> {
        self.step().and_then(|()| Real.make_folder(path))
    }

    fn remove_folder(&self, path: &Path) -> io::Result<bool> {
        self.step().and_then(|()| Real.remove_folder(path))
    }

    fn runs(&self, path: &Path) -> bool {
        Real.runs(path)
    }

    fn held(&self, error: &io::Error) -> bool {
        Real.held(error)
    }
}
