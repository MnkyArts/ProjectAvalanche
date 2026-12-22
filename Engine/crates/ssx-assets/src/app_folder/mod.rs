#[cfg(feature = "pipeline")]
pub mod backup;
#[cfg(feature = "pipeline")]
pub mod copy_in;
pub mod dev;
#[cfg(feature = "pipeline")]
pub mod owned;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ssx_core::layout::Layout;

pub const HOME_ENV: &str = "PROJECT_AVALANCHE_HOME";
pub use ssx_core::install::{RECOMPLAUNCHER_ENV, RECOMPLAUNCHER_FOLDER};
pub const RECOMPLAUNCHER_DATA_ENV: &str = "RECOMPLAUNCHER_DATA";
pub const PORTABLE_MARKER: &str = "portable.txt";
pub const PORTABLE_FOLDER: &str = "PortableData";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Home,
    RecompLauncherEnv,
    RecompLauncherFolder,
    Portable,
    System,
}

impl Source {
    pub fn reason(self) -> &'static str {
        match self {
            Source::Home => "the environment variable PROJECT_AVALANCHE_HOME names it",
            Source::RecompLauncherEnv => "RecompLauncher started the program with its data folder",
            Source::RecompLauncherFolder => "the program is a RecompLauncher install (recompdata beside it)",
            Source::Portable => "portable mode: portable.txt is beside the program",
            Source::System => "the system's folder for this user (no portable.txt beside the program)",
        }
    }

    pub fn beside_program(self) -> bool {
        matches!(self, Source::RecompLauncherEnv | Source::RecompLauncherFolder | Source::Portable)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Windows,
    MacOs,
    Unix,
}

impl System {
    pub fn this() -> Self {
        if cfg!(windows) {
            System::Windows
        } else if cfg!(target_os = "macos") {
            System::MacOs
        } else {
            System::Unix
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppFolder {
    pub path: PathBuf,
    pub source: Source,
    pub program_dir: Option<PathBuf>,
    pub recomplauncher: bool,
    pub ignored: Vec<String>,
    pub dev_copy_of: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppFolderError {
    pub source: Source,
    pub path: Option<PathBuf>,
    pub problem: Problem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Relative(String),
    NotUnicode(String),
    NotAFolder,
    Missing,
    MarkerNotAFile,
    NoProgramFolder(String),
    NoSystemFolder(&'static str),
    Unreadable(String),
    Unwritable(String),
    NoDevCopy(String),
}

impl fmt::Display for AppFolderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.source {
            Source::Home => "The folder PROJECT_AVALANCHE_HOME names",
            Source::RecompLauncherEnv => "RecompLauncher's data folder (RECOMPLAUNCHER_DATA)",
            Source::RecompLauncherFolder => "RecompLauncher's data folder beside the program",
            Source::Portable => "The portable folder",
            Source::System => "The system's folder for this user",
        };
        let at = self.path.as_ref().map(|p| shown(p)).map(|p| format!(" ({p})")).unwrap_or_default();
        let fix = match self.source {
            Source::Home => "Set PROJECT_AVALANCHE_HOME to an absolute path of a folder, or unset it.",
            Source::RecompLauncherEnv | Source::RecompLauncherFolder => {
                "Start the game from RecompLauncher again, or repair it there."
            }
            Source::Portable => {
                "Move the program to a folder you can write to (not Program Files), or delete portable.txt beside it \
                 to use the system's folder."
            }
            Source::System => "Set PROJECT_AVALANCHE_HOME to an absolute path of a folder you can write to.",
        };
        match &self.problem {
            Problem::Relative(v) => write!(f, "{what} is not an absolute path: {v}. {fix}"),
            Problem::NotUnicode(v) => write!(f, "{what} is not a path the port can store (not UTF-8): {v}. {fix}"),
            Problem::NotAFolder => write!(f, "{what}{at} is not a folder: a file or something else is there. {fix}"),
            Problem::Missing => write!(f, "{what}{at} does not exist. {fix}"),
            Problem::MarkerNotAFile => write!(
                f,
                "{PORTABLE_MARKER} beside the program{at} is not a file. Make it an empty file to turn portable mode \
                 on, or delete it."
            ),
            Problem::NoProgramFolder(why) => write!(f, "The program's own folder cannot be found: {why}. {fix}"),
            Problem::NoSystemFolder(vars) => write!(f, "{what} cannot be found: {vars}. {fix}"),
            Problem::Unreadable(why) => write!(f, "{what}{at} cannot be looked at: {why}. {fix}"),
            Problem::Unwritable(why) => write!(f, "{what}{at} cannot be written to: {why}. {fix}"),
            Problem::NoDevCopy(why) => write!(
                f,
                "A dev version keeps its own copy of your files{at}, and it could not be made: {why}. Your files are \
                 unchanged."
            ),
        }
    }
}

impl std::error::Error for AppFolderError {}

fn shown(p: &Path) -> String {
    ssx_core::text::shown(&p.to_string_lossy()).to_string()
}

pub struct Inputs<'a> {
    pub env: &'a dyn Fn(&str) -> Option<OsString>,
    pub program_dir: Result<PathBuf, String>,
    pub system: System,
}

impl Inputs<'_> {
    fn var(&self, key: &str) -> Option<OsString> {
        (self.env)(key).filter(|v| !v.is_empty())
    }
}

pub fn program_dir() -> Result<PathBuf, String> {
    Layout::this().as_ref().map(|layout| layout.root().to_path_buf()).map_err(Clone::clone)
}

pub fn current() -> &'static Result<AppFolder, AppFolderError> {
    static RESOLVED: OnceLock<Result<AppFolder, AppFolderError>> = OnceLock::new();
    RESOLVED.get_or_init(|| {
        let env = |k: &str| std::env::var_os(k);
        let folder = resolve(&Inputs { env: &env, program_dir: program_dir(), system: System::this() })?;
        let folder = if dev::on() { dev::resolve(folder)? } else { folder };
        ssx_core::set_app_dir(&folder.path);
        Ok(folder)
    })
}

pub fn path() -> PathBuf {
    match current() {
        Ok(folder) => folder.path.clone(),
        Err(e) => e.path.clone().unwrap_or_default(),
    }
}

pub fn managed_by_recomplauncher() -> bool {
    ssx_core::install::managed_by_recomplauncher()
}

// PORT(choice): the order PROJECT_AVALANCHE_HOME, RecompLauncher (RECOMPLAUNCHER_DATA, then recompdata beside the
// program), portable.txt beside the program (the folder PortableData beside it), the system's per-user folder; the
// first source present names the folder and an unusable one is an error, never the next source. RecompLauncher's guide
// puts its data folder over a game's own portable marker ("wins over portable.txt"); a RECOMPLAUNCHER_DATA folder that
// does not exist is an error (RecompLauncher makes it before every start) rather than made. The console had one
// storage device and no folders of the player's.
pub fn resolve(inputs: &Inputs<'_>) -> Result<AppFolder, AppFolderError> {
    let program = inputs.program_dir.clone();
    let present =
        |name: &str| program.as_ref().ok().map(|d| d.join(name)).filter(|p| std::fs::symlink_metadata(p).is_ok());
    let rl_folder = present(RECOMPLAUNCHER_FOLDER);
    let marker = present(PORTABLE_MARKER);
    let rl_env = inputs.var(RECOMPLAUNCHER_DATA_ENV);
    let rl_lost = rl_env.is_some() || rl_folder.is_some();
    let program_dir = program.as_ref().ok().map(PathBuf::as_path);
    let recomplauncher =
        ssx_core::install::recomplauncher_marks(inputs.var(RECOMPLAUNCHER_ENV).as_deref(), program_dir);
    let made = |path: PathBuf, source: Source| {
        let mut ignored = Vec::new();
        if source == Source::Home && rl_lost {
            ignored.push("RecompLauncher's data folder is not used: PROJECT_AVALANCHE_HOME names another".to_owned());
        }
        if marker.is_some() && source != Source::Portable {
            let winner = match source {
                Source::Home => "PROJECT_AVALANCHE_HOME names the folder",
                _ => "RecompLauncher's data folder wins over portable mode",
            };
            ignored.push(format!("{PORTABLE_MARKER} beside the program is not used: {winner}"));
        }
        AppFolder { path, source, program_dir: program.clone().ok(), recomplauncher, ignored, dev_copy_of: None }
    };
    if let Some(value) = inputs.var(HOME_ENV) {
        let path = absolute(value, Source::Home)?;
        folder_or_missing(&path, Source::Home)?;
        return Ok(made(path, Source::Home));
    }
    if let Some(value) = &rl_env {
        let source = Source::RecompLauncherEnv;
        let path = absolute(value.clone(), source)?;
        if !folder_or_missing(&path, source)? {
            return Err(AppFolderError { source, path: Some(path), problem: Problem::Missing });
        }
        return Ok(made(path, source));
    }
    if let Some(folder) = &rl_folder {
        let source = Source::RecompLauncherFolder;
        let path = absolute(folder.clone().into_os_string(), source)?;
        folder_or_missing(&path, source)?;
        return Ok(made(path, source));
    }
    if let Some(marker) = &marker {
        let source = Source::Portable;
        if !std::fs::metadata(marker).is_ok_and(|m| m.is_file()) {
            return Err(AppFolderError { source, path: Some(marker.clone()), problem: Problem::MarkerNotAFile });
        }
        let folder = marker.with_file_name(PORTABLE_FOLDER);
        let path = absolute(folder.into_os_string(), source)?;
        folder_or_missing(&path, source)?;
        return Ok(made(path, source));
    }
    if let Err(why) = &program {
        let problem = Problem::NoProgramFolder(why.clone());
        return Err(AppFolderError { source: Source::System, path: None, problem });
    }
    let path = system_folder(inputs)?;
    folder_or_missing(&path, Source::System)?;
    Ok(made(path, Source::System))
}

pub fn system_folder(inputs: &Inputs<'_>) -> Result<PathBuf, AppFolderError> {
    let src = Source::System;
    let none = |vars| AppFolderError { source: src, path: None, problem: Problem::NoSystemFolder(vars) };
    match inputs.system {
        System::Windows => {
            if let Some(local) = inputs.var("LOCALAPPDATA") {
                return Ok(absolute(local, src)?.join("Project Avalanche"));
            }
            let profile =
                inputs.var("USERPROFILE").ok_or_else(|| none("neither LOCALAPPDATA nor USERPROFILE is set"))?;
            Ok(absolute(profile, src)?.join("AppData").join("Local").join("Project Avalanche"))
        }
        System::MacOs => {
            let home = inputs.var("HOME").ok_or_else(|| none("HOME is not set"))?;
            Ok(absolute(home, src)?.join("Library").join("Application Support").join("Project Avalanche"))
        }
        System::Unix => {
            // PORT(choice): a relative XDG_DATA_HOME is ignored, as the XDG Base Directory specification asks ("If an
            // implementation encounters a relative path in any of these variables it should consider the path invalid
            // and ignore it"), and ~/.local/share taken; a relative HOME is an error. The console had one storage device.
            let xdg = inputs.var("XDG_DATA_HOME").filter(|v| Path::new(v).is_absolute());
            if let Some(data) = xdg {
                return Ok(absolute(data, src)?.join("project-avalanche"));
            }
            let home = inputs.var("HOME").ok_or_else(|| none("neither XDG_DATA_HOME nor HOME is set"))?;
            Ok(absolute(home, src)?.join(".local").join("share").join("project-avalanche"))
        }
    }
}

// PORT(choice): every app folder is an absolute UTF-8 path. A relative one would move with the working folder (the
// launcher, RecompLauncher and a shortcut each start the programs elsewhere); a name that is not UTF-8 cannot be kept
// in settings.json (JSON text) nor handed on as RecompLauncher hands its folder (a string). The console had one
// storage device and no paths of the player's.
fn absolute(value: OsString, source: Source) -> Result<PathBuf, AppFolderError> {
    let text = match value.into_string() {
        Ok(text) => text,
        Err(raw) => {
            let lossy = ssx_core::text::shown(&raw.to_string_lossy()).to_string();
            let path = Some(PathBuf::from(raw));
            return Err(AppFolderError { source, path, problem: Problem::NotUnicode(lossy) });
        }
    };
    let path = PathBuf::from(&text);
    if !path.is_absolute() {
        let shown = ssx_core::text::shown(&text).to_string();
        return Err(AppFolderError { source, path: Some(path), problem: Problem::Relative(shown) });
    }
    Ok(path)
}

fn folder_or_missing(path: &Path, source: Source) -> Result<bool, AppFolderError> {
    let err = |problem| AppFolderError { source, path: Some(path.to_path_buf()), problem };
    match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => Ok(true),
        Ok(_) => Err(err(Problem::NotAFolder)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match std::fs::symlink_metadata(path) {
            Ok(_) => Err(err(Problem::NotAFolder)),
            Err(_) => Ok(false),
        },
        Err(e) => Err(err(Problem::Unreadable(e.to_string()))),
    }
}

pub fn ensure_writable(folder: &AppFolder) -> Result<(), AppFolderError> {
    let err = |why: String| AppFolderError {
        source: folder.source,
        path: Some(folder.path.clone()),
        problem: Problem::Unwritable(why),
    };
    ssx_files::create_dir_all(&folder.path).map_err(|e| err(e.io().to_string()))?;
    folder_or_missing(&folder.path, folder.source)?;
    let probe = folder.path.join(format!(".write-check-{}", std::process::id()));
    std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).map_err(|e| err(e.to_string()))?;
    std::fs::remove_file(&probe).map_err(|e| err(e.to_string()))
}

pub fn resolved() -> Result<&'static AppFolder, AppFolderError> {
    current().as_ref().map_err(Clone::clone)
}

pub fn checked() -> Result<&'static AppFolder, AppFolderError> {
    let folder = resolved()?;
    ensure_writable(folder)?;
    #[cfg(feature = "pipeline")]
    dev::ensure(folder)?;
    Ok(folder)
}
