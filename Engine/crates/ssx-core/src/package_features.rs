//! A port addition for mods: the parts of the menus a package asks the game to switch on, by name, in its manifest
//! (`[permissions] request = ["feature.riderShowcase"]`). They're needed from the first frame (the front end and its
//! pictures are read before any script runs), so no script call could do it. What a feature shows (its pictures, its
//! tables) is the package's own: read from its folder, not built into the game. No package is known by name.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// The riders in 3-D in the character select and equipment menus, the shop there.
pub const RIDER_SHOWCASE: &str = "feature.riderShowcase";
/// The equipment's icons made from the 3-D models.
pub const MODEL_ICONS: &str = "feature.modelIcons";
/// The developers' Test Peak and its drops in the Rockies.
pub const TEST_PEAK: &str = "feature.testPeak";

pub const ALL: [&str; 3] = [RIDER_SHOWCASE, MODEL_ICONS, TEST_PEAK];

/// The packages mounted, in their order: each one's folder and what it asks for (the features only).
static ASKED: RwLock<Vec<(PathBuf, Vec<String>)>> = RwLock::new(Vec::new());

/// The packages mounted and what their manifests request (set once, before the menus are made).
pub fn set_packages(packages: impl IntoIterator<Item = (PathBuf, Vec<String>)>) {
    if let Ok(mut a) = ASKED.write() {
        *a = packages
            .into_iter()
            .map(|(dir, mut asked)| {
                asked.retain(|f| ALL.contains(&f.as_str()));
                (dir, asked)
            })
            .filter(|(_, asked)| !asked.is_empty())
            .collect();
    }
}

/// Whether a package asks for `feature`.
pub fn asked(feature: &str) -> bool {
    ASKED.read().is_ok_and(|a| a.iter().any(|(_, f)| f.iter().any(|f| f == feature)))
}

/// `file` (a path in the package) of the first package that asks for `feature` and has it.
pub fn path(feature: &str, file: &str) -> Option<PathBuf> {
    let inside = Path::new(file).components().all(|c| matches!(c, std::path::Component::Normal(_)));
    let a = ASKED.read().ok()?;
    a.iter()
        .filter(|(_, f)| f.iter().any(|f| f == feature))
        .map(|(dir, _)| dir.join(file))
        .find(|p| inside && p.is_file())
}

pub fn read(feature: &str, file: &str) -> Option<Vec<u8>> {
    std::fs::read(path(feature, file)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_go_by_what_a_package_asks_and_its_files_stay_its_own() {
        let dir = std::env::temp_dir().join(format!("ssx-features-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("a/icons")).unwrap();
        std::fs::write(dir.join("a/icons/x.png"), b"x").unwrap();
        std::fs::write(dir.join("outside"), b"o").unwrap();
        let ask = |f: &[&str]| f.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        set_packages([(dir.join("b"), ask(&["function.x"])), (dir.join("a"), ask(&[MODEL_ICONS, "function.y"]))]);
        assert!(asked(MODEL_ICONS) && !asked(TEST_PEAK) && !asked("function.y"));
        assert_eq!(read(MODEL_ICONS, "icons/x.png").as_deref(), Some(b"x".as_slice()));
        assert!(read(TEST_PEAK, "icons/x.png").is_none() && read(MODEL_ICONS, "../outside").is_none());
        set_packages([]);
        assert!(!asked(MODEL_ICONS));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
