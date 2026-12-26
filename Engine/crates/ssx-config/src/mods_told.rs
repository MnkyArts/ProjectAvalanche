use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Map, Value as Json};

use crate::settings_file;

// PORT(choice): what the player was told is kept in `settings.json` (the file the launcher and the game share, written
// one writer at a time) as `mods_told`, by package name, at most 1 024 packages and 128-byte keys; the console had no
// mods.
pub const MEMBER: &str = "mods_told";
pub const MAX_PACKAGES: usize = 1024;
pub const MAX_KEY: usize = 128;

fn package_name(s: &str) -> bool {
    s.len() <= MAX_KEY && ssx_content::id::valid_namespace(s)
}

fn told_key(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_KEY && s.bytes().all(|b| b.is_ascii_graphic())
}

pub fn of(settings: &Map<String, Json>) -> Result<BTreeMap<String, String>, String> {
    let Some(member) = settings.get(MEMBER) else { return Ok(BTreeMap::new()) };
    let Json::Object(m) = member else { return Err(format!("{MEMBER} is not an object")) };
    if m.len() > MAX_PACKAGES {
        return Err(format!("{MEMBER} holds {} packages (at most {MAX_PACKAGES})", m.len()));
    }
    let mut out = BTreeMap::new();
    for (name, key) in m {
        let Json::String(key) = key else { return Err(format!("{MEMBER}: a package's key is not a string")) };
        if !package_name(name) || !told_key(key) {
            return Err(format!("{MEMBER}: a package name or a key of no known form"));
        }
        out.insert(name.clone(), key.clone());
    }
    Ok(out)
}

pub fn read(path: &Path) -> Result<BTreeMap<String, String>, String> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        _ => {}
    }
    let settings = settings_file::read_object(path).map_err(|e| format!("{e:#}"))?;
    of(&settings)
}

pub fn record(path: &Path, package: &str, key: &str) -> Result<(), String> {
    if !package_name(package) || !told_key(key) {
        return Err(format!("{package:?}: no package name or key of a known form"));
    }
    settings_file::update_object(path, |m| {
        let mut told = of(m).unwrap_or_default();
        if told.len() >= MAX_PACKAGES && !told.contains_key(package) {
            return Err(format!("{MEMBER} holds {MAX_PACKAGES} packages already"));
        }
        told.insert(package.to_string(), key.to_string());
        let member = told.into_iter().map(|(k, v)| (k, Json::String(v))).collect();
        m.insert(MEMBER.into(), Json::Object(member));
        Ok(())
    })
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ssx-mods-told-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("settings.json")
    }

    #[test]
    fn a_told_key_is_kept_beside_the_other_members() {
        let path = temp("keep");
        std::fs::write(&path, r#"{"vsync": true}"#).unwrap();
        assert_eq!(read(&path).unwrap(), BTreeMap::new());
        record(&path, "cheatmenu", "api2:career;rules").unwrap();
        record(&path, "musicplayer", "api2:none").unwrap();
        let told = read(&path).unwrap();
        assert_eq!(told.get("cheatmenu").map(String::as_str), Some("api2:career;rules"));
        assert_eq!(told.len(), 2);
        let all: Json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(all["vsync"], Json::Bool(true));
        assert!(record(&path, "../up", "x").is_err());
    }

    #[test]
    fn a_member_of_another_shape_is_refused_whole() {
        for bad in [r#"{"mods_told": []}"#, r#"{"mods_told": {"a": 1}}"#, r#"{"mods_told": {"../x": "k"}}"#] {
            let path = temp("bad");
            std::fs::write(&path, bad).unwrap();
            assert!(read(&path).is_err(), "{bad}");
            record(&path, "pkg", "api1:none").unwrap();
            assert_eq!(read(&path).unwrap().len(), 1);
        }
        let mut many = Map::new();
        let packages: Map<String, Json> = (0..=MAX_PACKAGES).map(|i| (format!("p{i}"), Json::from("k"))).collect();
        many.insert(MEMBER.into(), Json::Object(packages));
        assert!(of(&many).is_err());
    }
}
