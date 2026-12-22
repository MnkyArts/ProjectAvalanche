//! The game's own data folder (settings, saves, mods and the mods' files), as ssx-assets' `app_folder` resolved it
//! (PROJECT_AVALANCHE_HOME, RecompLauncher's, portable mode's, else the system's): told here once, so the custom suits,
//! boards and favourites are kept beside the saves whatever chose the folder. None until it's told.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static APP_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn app_dir() -> Option<&'static Path> {
    APP_DIR.get().map(PathBuf::as_path)
}

/// The folder ssx-assets resolved: the first one told stays (it's resolved once a process).
pub fn set_app_dir(dir: &Path) {
    let _ = APP_DIR.set(dir.to_path_buf());
}
