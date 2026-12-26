use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::restore::put_back;
use super::*;

struct App(PathBuf);

impl App {
    fn new(tag: &str) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ssx-backup-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        App(dir)
    }

    fn of_0_4(tag: &str) -> Self {
        let app = App::new(tag);
        app.write("Profiles/profiles.toml", LIST);
        app.write("Profiles/00000000000000a1/ssxvprofile", "save 1");
        app.write("Profiles/00000000000000a1/ssxvghosts", "ghosts 1");
        app.write("Profiles/00000000000000a1/ssxvprofile.mods.toml", "format = 1\n");
        app.write("Saves/ssxvprofile", "the save of 0.4.2");
        app.write("settings.json", r#"{"fxaa": false}"#);
        app.write("mods.toml", "format = 1\n");
        app.write("Mods/a/manifest.toml", "not copied");
        app.write("identity.key", "not copied");
        app
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn files(&self) -> BTreeMap<String, String> {
        below(&self.0)
    }

    fn start(&self, build: &Build, day: u64) -> Result<Before, Stopped> {
        before(&self.0, build, on(day))
    }

    fn made(&self, build: &Build, day: u64) -> Backup {
        match self.start(build, day) {
            Ok(Before::Made(b)) => b,
            other => panic!("{other:?}"),
        }
    }

    fn names(&self) -> Vec<String> {
        list(&self.0).into_iter().map(|b| b.name).collect()
    }

    fn leftovers(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for dir in [self.0.clone(), self.0.join(BACKUPS_DIR)] {
            let Ok(entries) = std::fs::read_dir(dir) else { continue };
            out.extend(entries.map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.starts_with('.')));
        }
        out
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const LIST: &str =
    "format = 1\nactive = \"00000000000000a1\"\n\n[[profiles]]\nid = \"00000000000000a1\"\nname = \"Ann\"\n";

fn below(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for item in ITEMS {
        if !dir.join(item).exists() {
            continue;
        }
        for (rel, kind, _) in walk(&dir.join(item)).unwrap() {
            if kind == Kind::File && !passing(&rel) {
                let name = rel.to_str().unwrap().replace('\\', "/");
                out.insert(name, std::fs::read_to_string(dir.join(&rel)).unwrap());
            }
        }
    }
    out
}

fn on(day: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_797_508_800 + day * 86_400)
}

fn build(version: &str, number: impl Into<Option<u16>>) -> Build {
    Build { version: version.to_owned(), number: number.into() }
}

#[test]
fn the_first_start_after_0_4_copies_the_saves_the_settings_and_the_mods_list() {
    let app = App::of_0_4("first");
    app.write("Profiles/00000000000000a1/in-use.lock", "");
    app.write("Profiles/00000000000000a1/ssxvprofile.partial-1", "a crash's");
    app.write("Profiles/00000000000000a1/ssxvprofile.achievements.toml", "format = 1\n\n[unlocked]\n7 = 1\n");
    let before = app.files();
    assert!(before.contains_key("Profiles/00000000000000a1/ssxvprofile.achievements.toml"), "{before:?}");
    let dev = build("0.5.0-dev", 216);
    let made = app.made(&dev, 0);
    assert_eq!(made.name, "2026-12-17-0.4.x");
    assert_eq!((made.of.clone(), made.version().as_str()), (None, "0.4.x"));
    assert_eq!(made.time(), "2026-12-17 12:00 UTC");
    let dir = app.0.join(BACKUPS_DIR).join(&made.name);
    assert_eq!(below(&dir), before);
    let mut top: Vec<_> =
        std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    top.sort();
    assert_eq!(top, ["Profiles", "Saves", "backup.json", "mods.toml", "settings.json"]);
    assert!(!dir.join("Profiles/00000000000000a1/in-use.lock").exists());
    assert!(!dir.join("Profiles/00000000000000a1/ssxvprofile.partial-1").exists());
    assert_eq!(app.files(), before);
    assert_eq!(written_by(&app.0), Some(dev.clone()));
    assert_eq!(app.start(&dev, 1), Ok(Before::SameBuild));
    assert_eq!(list(&app.0), [made]);
    assert!(app.leftovers().is_empty());
}

#[test]
fn a_new_folder_is_signed_and_not_copied() {
    let app = App::new("new");
    app.write("GameData/setup.json", "{}");
    let this = build("0.5.0", 217);
    assert_eq!(app.start(&this, 0), Ok(Before::NoData));
    assert_eq!(written_by(&app.0), Some(this.clone()));
    app.write("settings.json", "{}");
    assert_eq!(app.start(&this, 0), Ok(Before::SameBuild));
    assert!(!app.0.join(BACKUPS_DIR).exists());
    assert!(!app.0.join(crate::profiles::LOCK_FILE).exists());
}

#[test]
fn every_other_version_or_build_gets_one_named_after_the_one_before() {
    let app = App::of_0_4("names");
    let local = build("0.5.0-dev", None);
    let starts =
        [build("0.5.0-dev", 216), build("0.5.0-dev", 217), local.clone(), build("0.5.0", 218), build("0.5.0-dev", 216)];
    let names: Vec<String> = starts.iter().map(|b| app.made(b, 0).name).collect();
    assert_eq!(
        names,
        [
            "2026-12-17-0.4.x",
            "2026-12-17-0.5.0-dev.216",
            "2026-12-17-0.5.0-dev.217",
            "2026-12-17-0.5.0-dev-local",
            "2026-12-17-0.5.0.218"
        ]
    );
    assert_eq!(app.made(&local, 0).name, "2026-12-17-0.5.0-dev.216-2");
    app.write(WRITTEN_BY, &format!(r#"{{"version": "../../x y{}", "build": 5}}"#, "9".repeat(80)));
    assert_eq!(app.made(&local, 1).name, format!("2026-12-18-.._.._x_y{}.5", "9".repeat(23)));
    for text in ["", "[]", r#"{"version": 5}"#, r#"{"version": "0.5.0-dev", "build": 70000}"#, r#"{"version": ""}"#] {
        app.write(WRITTEN_BY, text);
        assert!(app.made(&local, 2).name.starts_with("2026-12-19-0.4.x"), "{text}");
    }
}

#[test]
fn the_newest_five_stay_and_what_is_no_backup_is_left_alone() {
    let app = App::of_0_4("five");
    app.write("Backups/my own/ssxvprofile", "the player's");
    app.write("Backups/2026-01-01-9.9.9/backup.json", r#"{"format": 2, "made": 1}"#);
    app.write("Backups/2026-01-02-torn/backup.json", r#"{"format": 1, "#);
    for day in 0..8 {
        app.made(&build("0.5.0", day as u16), day);
    }
    let want = [6, 5, 4, 3, 2].map(|n| format!("2026-12-{}-0.5.0.{n}", 18 + n));
    assert_eq!(app.names(), want);
    for kept in ["my own/ssxvprofile", "2026-01-01-9.9.9/backup.json", "2026-01-02-torn/backup.json"] {
        assert!(app.0.join(BACKUPS_DIR).join(kept).is_file(), "{kept}");
    }
    assert!(app.leftovers().is_empty());
}

#[test]
fn a_half_copy_does_not_count_and_goes() {
    let app = App::of_0_4("half");
    app.write("Backups/.making/Profiles/profiles.toml", "half");
    app.write("Backups/.making/backup.json", r#"{"format": 1}"#);
    app.write("Backups/.going-2026-01-01-0.4.x/settings.json", "half deleted");
    assert!(list(&app.0).is_empty());
    let made = app.made(&build("0.5.0", 1), 0);
    assert_eq!(app.names(), [made.name]);
    assert!(app.leftovers().is_empty());
}

#[test]
fn a_copy_that_fails_leaves_nothing_and_the_start_asks() {
    let this = build("0.5.0", 1);
    let app = App::of_0_4("blocked");
    app.write(BACKUPS_DIR, "a file");
    let before = app.files();
    let stopped = app.start(&this, 0).unwrap_err();
    assert!(stopped.may_go_on && stopped.why.contains(BACKUPS_DIR), "{stopped}");
    assert_eq!((written_by(&app.0), app.files()), (None, before));
    sign(&app.0, &this).map_err(String::from).unwrap();
    assert_eq!(app.start(&this, 0), Ok(Before::SameBuild));

    #[cfg(unix)]
    {
        let app = App::of_0_4("link");
        std::os::unix::fs::symlink("/etc/hostname", app.0.join("Profiles/00000000000000a1/note")).unwrap();
        let stopped = app.start(&this, 0).unwrap_err();
        assert!(stopped.why.contains("is a link or a special file"), "{stopped}");
        assert!(app.names().is_empty() && app.leftovers().is_empty());
        assert_eq!(written_by(&app.0), None);
    }
    let full = said(Cut::of(ErrorKind::StorageFull, String::new()), &app.0, Some(12_340_000));
    assert!(
        full.starts_with("the disk is full: the backup needs 12.3 MB in ") && full.ends_with("try again"),
        "{full}"
    );
}

#[test]
fn a_game_that_plays_a_profile_is_waited_for() {
    let app = App::of_0_4("plays");
    let store = Store::new(&app.0);
    let (lease, _) = store.lease(None).unwrap();
    let this = build("0.5.0", 1);
    let stopped = app.start(&this, 0).unwrap_err();
    assert!(stopped.may_go_on && stopped.why.contains("a game plays one of the profiles"), "{stopped}");
    assert!(app.names().is_empty());
    drop(lease);
    app.made(&this, 0);
}

#[test]
fn a_backup_put_back_is_exact_and_the_state_it_replaces_is_kept() {
    let app = App::of_0_4("restore");
    std::fs::remove_dir_all(app.0.join("Saves")).unwrap();
    std::fs::remove_file(app.0.join("mods.toml")).unwrap();
    let older = app.files();
    let this = build("0.5.0", 1);
    let made = app.made(&this, 0);
    app.write("Profiles/00000000000000a1/ssxvprofile", "save 2");
    app.write("Profiles/00000000000000a2/ssxvprofile", "another's");
    app.write("mods.toml", "format = 1\n# newer\n");
    let newer = app.files();
    let done = put_back(&app.0, &made.name, &this, on(1)).unwrap();
    assert_eq!(app.files(), older);
    assert!(!app.0.join("mods.toml").exists());
    let before = done.before.unwrap();
    assert_eq!((before.reason, before.of.as_ref()), (Reason::Restore, Some(&this)));
    assert_eq!(below(&app.0.join(BACKUPS_DIR).join(&before.name)), newer);
    assert_eq!(app.names(), [before.name.clone(), made.name]);
    assert!(app.leftovers().is_empty());
    assert_eq!(app.start(&this, 1), Ok(Before::SameBuild));
    put_back(&app.0, &before.name, &this, on(2)).unwrap();
    assert_eq!(app.files(), newer);
}

#[test]
fn the_oldest_backup_can_be_put_back() {
    let app = App::of_0_4("oldest");
    for n in 0..5 {
        app.write("settings.json", &format!(r#"{{"n": {n}}}"#));
        app.made(&build("0.5.0", n), u64::from(n));
    }
    let oldest = app.names().pop().unwrap();
    put_back(&app.0, &oldest, &build("0.5.0", 4), on(9)).unwrap();
    assert_eq!(app.files()["settings.json"], r#"{"n": 0}"#);
    assert_eq!(app.names().len(), 6);
    app.made(&build("0.5.0", 9), 10);
    assert_eq!(app.names().len(), KEPT);
}

#[test]
fn a_backup_that_is_not_whole_is_not_put_back() {
    let app = App::of_0_4("damaged");
    let this = build("0.5.0", 1);
    let made = app.made(&this, 0);
    let before = app.files();
    app.write(&format!("Backups/{}/Profiles/00000000000000a1/ssxvprofile", made.name), "cut");
    let why = put_back(&app.0, &made.name, &this, on(1)).unwrap_err();
    assert!(why.contains("is damaged"), "{why}");
    for name in ["", "..", "2026-12-17-none", "../Backups"] {
        assert!(put_back(&app.0, name, &this, on(1)).unwrap_err().contains("no whole backup"), "{name}");
    }
    assert_eq!((app.files(), app.names()), (before, vec![made.name]));
}

#[test]
fn a_cut_restore_is_finished_at_every_step() {
    let this = build("0.5.0", 1);
    for cut in 0..=6 {
        let app = App::of_0_4("cut");
        std::fs::remove_file(app.0.join("mods.toml")).unwrap();
        let older = app.files();
        app.made(&this, 0);
        app.write("settings.json", r#"{"newer": true}"#);
        app.write("mods.toml", "format = 1\n");
        let ready = app.0.join(".restore.ready");
        for (name, text) in &older {
            app.write(&format!(".restore.ready/new/{name}"), text);
        }
        std::fs::create_dir(ready.join("old")).unwrap();
        app.write(".restore.ready/absent.json", r#"{"absent": ["mods.toml"]}"#);
        let steps = ["Profiles", "Saves", "settings.json"]
            .into_iter()
            .flat_map(|i| [(app.0.join(i), ready.join("old").join(i)), (ready.join("new").join(i), app.0.join(i))])
            .take(cut);
        steps.for_each(|(from, to)| std::fs::rename(from, to).unwrap());
        assert_eq!(app.start(&this, 1), Ok(Before::SameBuild), "cut after {cut}");
        assert_eq!(app.files(), older, "cut after {cut}");
        assert!(app.leftovers().is_empty(), "cut after {cut}: {:?}", app.leftovers());
    }
    let app = App::of_0_4("staging");
    app.made(&this, 0);
    let before = app.files();
    app.write(".restore/new/settings.json", "half");
    app.write(".restore.done/old/settings.json", "replaced");
    assert_eq!(app.start(&this, 1), Ok(Before::SameBuild));
    assert_eq!(app.files(), before);
    assert!(app.leftovers().is_empty());
}

#[test]
fn what_was_made_during_a_cut_restore_is_kept() {
    let app = App::of_0_4("between");
    let this = build("0.5.0", 1);
    app.made(&this, 0);
    app.write(".restore.ready/new/settings.json", "{}");
    app.write(".restore.ready/old/settings.json", r#"{"replaced": true}"#);
    app.write(".restore.ready/absent.json", r#"{"absent": ["mods.toml"]}"#);
    app.write("settings.json", r#"{"between": true}"#);
    app.start(&this, 1).unwrap();
    assert_eq!(app.files()["settings.json"], "{}");
    let kept = std::fs::read_to_string(app.0.join(".restore.kept-1-settings.json")).unwrap();
    assert_eq!(kept, r#"{"between": true}"#);
    app.write(".restore.ready/new/settings.json", "{}");
    let stopped = app.start(&this, 1).unwrap_err();
    assert!(!stopped.may_go_on && stopped.why.contains("absent"), "{stopped}");
}

#[test]
fn an_update_copies_first_and_the_new_build_does_not_copy_again() {
    let (old, new) = (build("0.5.0", 217), build("0.5.1", 221));
    let app = App::of_0_4("update");
    app.made(&old, 1);
    let before = app.files();
    let made = update(&app.0, &new, true, &old, on(2)).unwrap().expect("a backup");
    assert_eq!((made.of.clone(), made.reason), (Some(old.clone()), Reason::NewBuild));
    assert_eq!(app.start(&new, 2), Ok(Before::SameBuild), "one is enough");
    assert_eq!(app.made(&old, 3).of, Some(new.clone()));
    update(&app.0, &build("0.6.0-dev", 230), false, &old, on(4)).unwrap().expect("a backup");
    assert_eq!(app.start(&old, 4), Ok(Before::SameBuild));
    assert_eq!(app.files().len(), before.len());
    let empty = App::new("update-empty");
    assert_eq!(update(&empty.0, &new, true, &old, on(1)), Ok(None));
    assert_eq!(below(&empty.0), BTreeMap::new());
    let store = Store::new(&app.0);
    let _plays = store.lease(None).unwrap();
    assert!(update(&app.0, &new, true, &old, on(5)).unwrap_err().contains("close it first"));
}
