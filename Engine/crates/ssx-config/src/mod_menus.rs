use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Map, Value as Json};

use crate::settings_file;

// PORT(choice): the menus' keys and recent colours are kept in `settings.json` (the file the launcher and the game
// share, written one writer at a time) as `mod_keys` (at most 1 024 packages, key ids of 1 to 32 bytes of
// `[a-z0-9_:]`) and `mod_colours` (at most 8 colours); the console had no mods.
pub const KEYS: &str = "mod_keys";
pub const COLOURS: &str = "mod_colours";
pub const MAX_PACKAGES: usize = 1024;
pub const MAX_NAME: usize = 128;
pub const MAX_KEY_ID: usize = 32;
pub const MAX_COLOURS: usize = 8;

pub fn key_id(s: &str) -> bool {
    (1..=MAX_KEY_ID).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_:".contains(&b))
}

fn package_name(s: &str) -> bool {
    s.len() <= MAX_NAME && ssx_content::id::valid_namespace(s)
}

pub fn keys_of(settings: &Map<String, Json>) -> Result<BTreeMap<String, String>, String> {
    let Some(member) = settings.get(KEYS) else { return Ok(BTreeMap::new()) };
    let Json::Object(m) = member else { return Err(format!("{KEYS} is not an object")) };
    if m.len() > MAX_PACKAGES {
        return Err(format!("{KEYS} holds {} packages (at most {MAX_PACKAGES})", m.len()));
    }
    let mut out = BTreeMap::new();
    for (name, key) in m {
        match key {
            Json::String(k) if package_name(name) && key_id(k) => _ = out.insert(name.clone(), k.clone()),
            _ => return Err(format!("{KEYS}: a package name or a key id of no known form")),
        }
    }
    Ok(out)
}

pub fn colours_of(settings: &Map<String, Json>) -> Result<Vec<u32>, String> {
    let Some(member) = settings.get(COLOURS) else { return Ok(Vec::new()) };
    let Json::Array(a) = member else { return Err(format!("{COLOURS} is not an array")) };
    if a.len() > MAX_COLOURS {
        return Err(format!("{COLOURS} holds {} colours (at most {MAX_COLOURS})", a.len()));
    }
    a.iter()
        .map(|c| match c.as_u64() {
            Some(c) if c <= 0xFF_FFFF => Ok(c as u32),
            _ => Err(format!("{COLOURS}: a colour is not a number 0 … 0xFFFFFF")),
        })
        .collect()
}

pub type Keys = Result<BTreeMap<String, String>, String>;
pub type Colours = Result<Vec<u32>, String>;

pub fn read(path: &Path) -> Result<(Keys, Colours), String> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Ok(BTreeMap::new()), Ok(Vec::new()))),
        _ => {}
    }
    let settings = settings_file::read_object(path).map_err(|e| format!("{e:#}"))?;
    Ok((keys_of(&settings), colours_of(&settings)))
}

pub fn write_key(path: &Path, package: &str, key: Option<&str>) -> Result<(), String> {
    if !package_name(package) || key.is_some_and(|k| !key_id(k)) {
        return Err(format!("{package:?}: no package name or key id of a known form"));
    }
    settings_file::update_object(path, |m| {
        let mut keys = keys_of(m).unwrap_or_default();
        match key {
            Some(k) => {
                if keys.len() >= MAX_PACKAGES && !keys.contains_key(package) {
                    return Err(format!("{KEYS} holds {MAX_PACKAGES} packages already"));
                }
                keys.insert(package.to_string(), k.to_string());
            }
            None => _ = keys.remove(package),
        }
        let member = keys.into_iter().map(|(k, v)| (k, Json::String(v))).collect();
        m.insert(KEYS.into(), Json::Object(member));
        Ok(())
    })
    .map(|_| ())
    .map_err(|e| e.to_string())
}

pub fn write_colours(path: &Path, colours: &[u32]) -> Result<(), String> {
    if colours.len() > MAX_COLOURS || colours.iter().any(|&c| c > 0xFF_FFFF) {
        return Err(format!("{COLOURS}: at most {MAX_COLOURS} colours 0 … 0xFFFFFF"));
    }
    settings_file::update_object(path, |m| {
        m.insert(COLOURS.into(), Json::Array(colours.iter().map(|&c| Json::from(c)).collect()));
        Ok(())
    })
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ssx-mod-menus-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("settings.json")
    }

    #[test]
    fn keys_and_colours_are_kept_beside_the_other_members() {
        let path = temp("keep");
        std::fs::write(&path, r#"{"vsync": true, "mods_told": {"a": "api2:none"}}"#).unwrap();
        write_key(&path, "cheatmenu", Some("f6")).unwrap();
        write_key(&path, "musicplayer", Some("pad:left_thumb")).unwrap();
        write_colours(&path, &[0xFF0000, 0x00FF00]).unwrap();
        let (keys, colours) = read(&path).unwrap();
        let keys = keys.unwrap();
        assert_eq!(keys.get("cheatmenu").map(String::as_str), Some("f6"));
        assert_eq!(keys.len(), 2);
        assert_eq!(colours.unwrap(), [0xFF0000, 0x00FF00]);
        write_key(&path, "cheatmenu", None).unwrap();
        assert_eq!(read(&path).unwrap().0.unwrap().len(), 1);
        let all: Json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(all["vsync"], Json::Bool(true));
        assert_eq!(all["mods_told"]["a"], Json::from("api2:none"));
        assert!(write_key(&path, "../up", Some("f6")).is_err());
        assert!(write_key(&path, "pkg", Some("F6")).is_err());
        assert!(write_colours(&path, &[0x100_0000]).is_err());
        assert!(write_colours(&path, &[0; MAX_COLOURS + 1]).is_err());
    }

    #[test]
    fn a_member_of_another_shape_is_refused_whole() {
        for bad in [
            r#"{"mod_keys": []}"#,
            r#"{"mod_keys": {"a": 1}}"#,
            r#"{"mod_keys": {"../x": "f6"}}"#,
            r#"{"mod_keys": {"a": "F 6"}}"#,
        ] {
            let path = temp("bad");
            std::fs::write(&path, bad).unwrap();
            assert!(read(&path).unwrap().0.is_err(), "{bad}");
            write_key(&path, "pkg", Some("f6")).unwrap();
            assert_eq!(read(&path).unwrap().0.unwrap().len(), 1);
        }
        for bad in [
            r#"{"mod_colours": {}}"#,
            r#"{"mod_colours": [-1]}"#,
            r#"{"mod_colours": [16777216]}"#,
            "{\"mod_colours\": [1.5]}",
        ] {
            let path = temp("bad-colours");
            std::fs::write(&path, bad).unwrap();
            assert!(read(&path).unwrap().1.is_err(), "{bad}");
        }
        let path = temp("many");
        let many: Vec<Json> = (0..=MAX_COLOURS).map(|_| Json::from(1)).collect();
        std::fs::write(&path, serde_json::to_vec(&serde_json::json!({ "mod_colours": many })).unwrap()).unwrap();
        assert!(read(&path).unwrap().1.is_err());
        assert_eq!(read(&temp("missing")).unwrap().0.unwrap().len(), 0);
    }
}
