use std::path::{Path, PathBuf};

use super::{backup, copy_in, dev};

const MADE: [&str; 11] = [
    "game.log",
    "asset-viewer.log",
    "viewer.log",
    "benchmark.log",
    "Benchmarks",
    "LauncherCache",
    "ResourceCache",
    "Blocklists",
    crate::launcher_start::FILE,
    ssx_config::handover::FILE,
    ssx_config::handover::LOCK_FILE,
];

const PLAYERS_OWN: [&str; 2] = ["LauncherArt", ssx_content::user::FOLDER];

// PORT(choice): the copy-in's names of the player's files without LauncherArt and ModFiles (saves, settings, identity,
// mods and their list, DLC lists …), the port's own records and what the programs make again; Screenshots, LauncherArt
// and ModFiles stay, and so does any other name. The console kept saves in its own storage and deleted them from its
// dashboard.
pub fn deletable(app: &Path, also: &[&str]) -> Vec<PathBuf> {
    let mut found = in_folder(app, also);
    let copy = app.join(dev::FOLDER);
    if dev::is_copy(&copy) && std::fs::symlink_metadata(&copy).is_ok_and(|meta| meta.is_dir()) {
        found.extend(in_folder(&copy, also));
        found.push(copy.join(dev::MARK));
    }
    found
}

fn in_folder(app: &Path, also: &[&str]) -> Vec<PathBuf> {
    let player = copy_in::ITEMS.iter().map(|item| item.name).filter(|name| !PLAYERS_OWN.contains(name));
    let own = [
        copy_in::SETTINGS,
        copy_in::STAGING,
        copy_in::READY,
        copy_in::KEPT,
        dev::FILL_STAGING,
        backup::BACKUPS_DIR,
        backup::WRITTEN_BY,
        crate::profiles::LOCK_FILE,
        crate::profiles::STAGING,
    ];
    let names: Vec<&str> = player.chain(own).chain(MADE).chain(also.iter().copied()).collect();
    let mut found: Vec<PathBuf> = std::fs::read_dir(app)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name())
        .filter(|name| name.to_str().is_some_and(|name| names.iter().any(|own| is_of(name, own))))
        .map(|name| app.join(name))
        .collect();
    found.sort();
    found
}

fn is_of(name: &str, own: &str) -> bool {
    let kept = name.strip_prefix(own).and_then(|rest| rest.strip_prefix(".broken-"));
    name == own
        || ssx_files::partial_target(name) == Some(own)
        || kept.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::folder::tests::Temp;

    fn put(app: &Path, names: &[&str]) {
        for name in names {
            let path = app.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, name).unwrap();
        }
    }

    #[test]
    fn the_names_are_the_programs_own_and_no_others() {
        let temp = Temp::new("deletable");
        let app = &temp.0;
        let ours = [
            "Profiles/profiles.toml",
            "Profiles.lock",
            "Saves/ssxvprofile",
            "Mods/snow/mod.toml",
            "mods.toml",
            "mods-origins.toml",
            "succession.toml",
            "settings.json",
            "settings.json.partial",
            "settings.json.broken-2",
            "identity.key",
            "Backups/1/backup.json",
            "last-build.json",
            "game.log",
            "ResourceCache/a",
            "launcher-once.txt",
            "installed-at.json",
        ];
        let theirs = [
            "Screenshots/1.png",
            "LauncherArt/hero.png",
            "ModFiles/snow/picture/me.png",
            "GameData/setup.json",
            "Mods of mine/a",
            "settings.json.broken-",
            "settings.json.broken-x",
            "settings.json.old",
            "notes.txt",
            "Dev/notes.txt",
        ];
        put(app, &ours);
        put(app, &theirs);
        let names = |found: Vec<PathBuf>| -> Vec<String> {
            let name = |path: &PathBuf| path.strip_prefix(app).unwrap().to_str().unwrap().replace('\\', "/");
            found.iter().map(name).collect()
        };
        let mut wanted: Vec<_> = ours.iter().map(|path| path.split('/').next().unwrap().to_owned()).collect();
        wanted.sort();
        assert_eq!(names(deletable(app, &["installed-at.json"])), wanted, "a folder Dev of the player's is his");
        put(app, &["Dev/dev-copy.json", "Dev/Mods/a", "Dev/settings.json", "Dev/Screenshots/2.png"]);
        wanted.extend(["Dev/Mods", "Dev/settings.json", "Dev/dev-copy.json"].map(str::to_owned));
        assert_eq!(names(deletable(app, &["installed-at.json"])), wanted);
        assert!(deletable(&app.join("nothing"), &[]).is_empty());
    }
}
