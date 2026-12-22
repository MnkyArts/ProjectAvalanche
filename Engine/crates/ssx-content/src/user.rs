use std::io::Read;
use std::path::{Path, PathBuf};

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, OpenOptions};

pub use crate::manifest::permissions::FileKind;

pub mod picture;
pub mod tags;

pub const FOLDER: &str = "ModFiles";
pub const USER: &str = "user";
pub const MAX_NAME: usize = 64;
pub const MAX_FILES: usize = 1024;
pub const MAX_SCANNED: usize = 4096;
pub const TITLES: &str = ".titles.tsv";
pub const MAX_TITLE: usize = 200;
const MAX_TITLES_BYTES: u64 = 512 * 1024;

const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

pub fn extensions(kind: FileKind) -> &'static [&'static str] {
    match kind {
        FileKind::Image => &["png", "jpg", "jpeg"],
        FileKind::Audio => &["ogg", "flac", "wav", "mp3", "m4a"],
        FileKind::Movie => &["webm"],
    }
}

pub fn kind_named(name: &str) -> Option<FileKind> {
    FileKind::ALL.into_iter().find(|k| k.name() == name)
}

// PORT(choice): a user file's name is one segment of `[a-z0-9][a-z0-9_-]{0,63}` (no folders below the kind's, no dot,
// no upper case, no Windows device name): it is the same file on every file system the port runs on (case-insensitive
// NTFS, case-sensitive ext4), cannot climb out of its folder or hide an extension, and fits an id (256 bytes); a file
// the player names otherwise is not listed, but a sound is renamed to such a name in its folder as it is first listed,
// and the name it had is kept as its title (`TITLES`: a `name<tab>title` line a file, beside them), which a song's own
// tags go before. The console had no player files.
pub fn check_name(name: &str) -> Result<(), String> {
    let ok = !name.is_empty()
        && name.len() <= MAX_NAME
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        && name.as_bytes()[0].is_ascii_alphanumeric();
    if !ok {
        return Err(format!(
            "a file's name is 1 to {MAX_NAME} characters of a-z 0-9 _ -, beginning with a letter or a digit"
        ));
    }
    if RESERVED.contains(&name) {
        return Err(format!("{name} is a device's name on Windows"));
    }
    Ok(())
}

pub fn name_from(wanted: &str) -> String {
    let mut out: String = wanted
        .chars()
        .map(|c| {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' { c } else { '_' }
        })
        .collect();
    while out.starts_with(['_', '-']) {
        out.remove(0);
    }
    out.truncate(MAX_NAME - 3);
    while out.ends_with(['_', '-']) {
        out.pop();
    }
    if out.is_empty() || RESERVED.contains(&out.as_str()) {
        out.insert_str(0, "file");
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UserId {
    package: String,
    kind: FileKind,
    name: String,
}

impl UserId {
    pub fn new(package: &str, kind: FileKind, name: &str) -> Result<Self, String> {
        if !crate::id::valid_namespace(package) {
            return Err(format!("{package}: not a package's name"));
        }
        check_name(name)?;
        Ok(UserId { package: package.to_string(), kind, name: name.to_string() })
    }

    pub fn parse(s: &str) -> Option<Self> {
        let (package, rest) = s.split_once(':')?;
        let rest = rest.strip_prefix(USER)?.strip_prefix('/')?;
        let (kind, name) = rest.split_once('/')?;
        UserId::new(package, kind_named(kind)?, name).ok()
    }

    pub fn package(&self) -> &str {
        &self.package
    }

    pub fn kind(&self) -> FileKind {
        self.kind
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

impl std::fmt::Display for UserId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{USER}/{}/{}", self.package, self.kind.name(), self.name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserFile {
    pub name: String,
    pub file: String,
    pub size: u64,
    pub modified: Option<std::time::SystemTime>,
    pub title: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub files: Vec<UserFile>,
    pub passed_over: Vec<String>,
}

impl Listing {
    pub fn find(&self, name: &str) -> Option<&UserFile> {
        self.files.iter().find(|f| f.name == name)
    }
}

fn io(at: &str) -> impl FnOnce(std::io::Error) -> String + '_ {
    move |e| format!("{at}: {e}")
}

pub struct UserFolder {
    path: PathBuf,
    shown: String,
    dir: Dir,
}

impl UserFolder {
    pub fn open(files_root: &Path, package: &str) -> Result<Self, String> {
        if !crate::id::valid_namespace(package) {
            return Err(format!("{package}: not a package's name"));
        }
        ssx_files::create_dir_all(files_root).map_err(|e| format!("{FOLDER}: {}", e.io()))?;
        let top = Dir::open_ambient_dir(files_root, ambient_authority()).map_err(io(FOLDER))?;
        let dir = child_dir(&top, package, true, FOLDER)?.ok_or("the package's user folder cannot be made")?;
        Ok(UserFolder { path: files_root.join(package), shown: format!("{FOLDER}/{package}"), dir })
    }

    pub fn path(&self, kind: Option<FileKind>) -> PathBuf {
        kind.map_or_else(|| self.path.clone(), |k| self.path.join(k.name()))
    }

    pub fn kind_dir(&self, kind: FileKind, make: bool) -> Result<Option<Dir>, String> {
        child_dir(&self.dir, kind.name(), make, &self.shown)
    }

    pub fn list(&self, kind: FileKind) -> Result<Listing, String> {
        let mut out = Listing::default();
        let Some(dir) = self.kind_dir(kind, false)? else { return Ok(out) };
        let mut seen: std::collections::BTreeMap<String, UserFile> = std::collections::BTreeMap::new();
        let mut twice = std::collections::BTreeSet::new();
        let titles = self.adopt_sounds(kind, &dir)?;
        for (n, entry) in dir.entries().map_err(io(kind.name()))?.enumerate() {
            if n >= MAX_SCANNED {
                out.passed_over.push(format!("more than {MAX_SCANNED} entries: the rest is not read"));
                break;
            }
            let entry = entry.map_err(io(kind.name()))?;
            let file = entry.file_name().to_string_lossy().into_owned();
            let Some(name) = file_name_of(kind, &file) else {
                if !file.starts_with('.') && !file.contains(".partial") {
                    out.passed_over.push(format!("{file}: not a name of a-z 0-9 _ - with a {} extension", kind.name()));
                }
                continue;
            };
            let t = entry.file_type().map_err(io(&file))?;
            if !t.is_file() || t.is_symlink() {
                out.passed_over.push(format!("{file}: not a regular file (a link or a folder)"));
                continue;
            }
            let meta = entry.metadata().map_err(io(&file))?;
            let (size, modified) = (meta.len(), meta.modified().ok().map(cap_std::time::SystemTime::into_std));
            let title = titles.get(name).cloned();
            let f = UserFile { name: name.to_string(), file: file.clone(), size, modified, title };
            if seen.insert(name.to_string(), f).is_some() {
                twice.insert(name.to_string());
            }
        }
        for name in twice {
            seen.remove(&name);
            out.passed_over.push(format!("{name}: two files of this name (one is renamed or removed to use it)"));
        }
        if seen.len() > MAX_FILES {
            out.passed_over.push(format!("more than {MAX_FILES} files: the rest is not listed"));
        }
        out.files = seen.into_values().take(MAX_FILES).collect();
        Ok(out)
    }

    // PORT(choice): a sound the player drops in under a name not permitted here is renamed to a permitted one that no
    // file has, and the name it had is kept as its title in `.titles.tsv` beside it; pictures and movies are passed over.
    // The console has no packages and no files of the player's.
    fn adopt_sounds(&self, kind: FileKind, dir: &Dir) -> Result<std::collections::BTreeMap<String, String>, String> {
        let mut titles = read_titles(dir);
        if kind != FileKind::Audio {
            return Ok(titles);
        }
        let mut others = Vec::new();
        for entry in dir.entries().map_err(io(kind.name()))?.take(MAX_SCANNED) {
            let file = entry.map_err(io(kind.name()))?.file_name().to_string_lossy().into_owned();
            if file_name_of(kind, &file).is_none() && !file.starts_with('.') && !file.contains(".partial") {
                others.push(file);
            }
        }
        let before = titles.clone();
        for (name, title) in others.iter().filter_map(|file| self.adopt(kind, dir, file)) {
            titles.extend(title.map(|t| (name, t)));
        }
        if titles != before {
            write_titles(dir, &titles);
        }
        Ok(titles)
    }

    fn adopt(&self, kind: FileKind, dir: &Dir, file: &str) -> Option<(String, Option<String>)> {
        let (stem, ext) = file.rsplit_once('.')?;
        let ext = ext.to_ascii_lowercase();
        if !extensions(kind).contains(&ext.as_str()) || stem.trim().is_empty() {
            return None;
        }
        let meta = dir.symlink_metadata(file).ok()?;
        if !meta.is_file() {
            return None;
        }
        let name = self.free_name(kind, stem).ok()?;
        self.rename(kind, file, &format!("{name}.{ext}")).ok()?;
        Some((name, title_of(stem)))
    }

    pub fn set_title(&self, kind: FileKind, name: &str, title: &str) {
        if kind != FileKind::Audio {
            return;
        }
        let Ok(Some(dir)) = self.kind_dir(kind, false) else { return };
        let mut titles = read_titles(&dir);
        match title_of(title) {
            Some(t) if t != name => {
                titles.insert(name.to_string(), t);
            }
            _ => {
                titles.remove(name);
            }
        }
        write_titles(&dir, &titles);
    }

    fn forget_title(&self, kind: FileKind, file: &str) -> Option<String> {
        let name = file.rsplit_once('.').map_or(file, |(n, _)| n);
        let dir = self.kind_dir(kind, false).ok()??;
        let mut titles = read_titles(&dir);
        let had = titles.remove(name)?;
        write_titles(&dir, &titles);
        Some(had)
    }

    pub fn open_file(&self, kind: FileKind, file: &str, max: u64) -> Result<(std::fs::File, u64), String> {
        let dir = self.kind_dir(kind, false)?.ok_or_else(|| format!("{file}: no such file"))?;
        open_regular(&dir, file, max)
    }

    pub fn read(&self, kind: FileKind, file: &str, max: u64) -> Result<Vec<u8>, String> {
        let (f, len) = self.open_file(kind, file, max)?;
        let mut out = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
        f.take(max.saturating_add(1)).read_to_end(&mut out).map_err(io(file))?;
        if out.len() as u64 > max {
            return Err(format!("{file}: grew past {max} bytes while read"));
        }
        Ok(out)
    }

    pub fn tags(&self, file: &str) -> tags::Reading {
        let extension = file.rsplit_once('.').map_or("", |(_, e)| e);
        match self.open_file(FileKind::Audio, file, crate::audio::Limits::music().max_file_bytes) {
            Ok((mut f, len)) => tags::read(&mut f, len, extension),
            Err(why) => tags::Reading { tags: Err(why), bytes: 0 },
        }
    }

    pub fn remove(&self, kind: FileKind, file: &str) -> Result<(), String> {
        let dir = self.kind_dir(kind, false)?.ok_or_else(|| format!("{file}: no such file"))?;
        dir.remove_file(file).map_err(io(file))?;
        self.forget_title(kind, file);
        Ok(())
    }

    pub fn rename(&self, kind: FileKind, from: &str, to: &str) -> Result<(), String> {
        let dir = self.kind_dir(kind, false)?.ok_or_else(|| format!("{from}: no such file"))?;
        ssx_files::rename_new_in(&dir, from, to).map_err(|e| e.to_string())?;
        if !from.starts_with('.')
            && let Some(title) = self.forget_title(kind, from)
        {
            self.set_title(kind, to.rsplit_once('.').map_or(to, |(n, _)| n), &title);
        }
        Ok(())
    }

    pub fn move_to(&self, kind: FileKind, file: &str, to: &UserFolder) -> Result<(), String> {
        if file_name_of(kind, file).is_none() {
            return Err(format!("{file}: not a file of the kind {}", kind.name()));
        }
        self.kind_dir(kind, false)?.ok_or_else(|| format!("{file}: no such file"))?;
        to.kind_dir(kind, true)?.ok_or("the folder cannot be made")?;
        let (from_path, to_path) = (self.path(Some(kind)).join(file), to.path(Some(kind)).join(file));
        ssx_files::rename_new(&from_path, &to_path).map_err(|e| e.to_string())
    }
}

#[derive(Debug)]
pub struct Staged {
    pub kind: FileKind,
    pub file: String,
}

enum Copy {
    Read(String),
    Write(ssx_files::Error),
}

impl From<ssx_files::Error> for Copy {
    fn from(e: ssx_files::Error) -> Self {
        Copy::Write(e)
    }
}

const STALE_STAGED: std::time::Duration = std::time::Duration::from_secs(6 * 3600);

impl UserFolder {
    pub fn stage(&self, kind: FileKind, from: &mut dyn Read, max: u64) -> Result<Staged, String> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = self.kind_dir(kind, true)?.ok_or("the kind's folder cannot be made")?;
        remove_stale(&dir);
        let file = format!(".staged-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        ssx_files::create_in(&dir, &file, &ssx_files::Options::new(), |out| {
            let n = std::io::copy(&mut from.take(max.saturating_add(1)), out).map_err(|e| Copy::Read(e.to_string()))?;
            if n > max {
                return Err(Copy::Read(format!("larger than the cap of {max} bytes")));
            }
            Ok(())
        })
        .map_err(|e| match e {
            Copy::Read(why) => why,
            Copy::Write(e) => e.to_string(),
        })?;
        Ok(Staged { kind, file })
    }

    pub fn open_staged(&self, staged: &Staged, max: u64) -> Result<(std::fs::File, u64), String> {
        self.open_file(staged.kind, &staged.file, max)
    }

    pub fn take_staged(&self, staged: Staged, name: &str, extension: &str) -> Result<String, String> {
        let kind = staged.kind;
        let extension = extension.to_ascii_lowercase();
        if let Err(e) = check_name(name) {
            self.drop_staged(staged);
            return Err(e);
        }
        if !extensions(kind).contains(&extension.as_str()) {
            self.drop_staged(staged);
            return Err(format!(".{extension} is not a {} file's extension", kind.name()));
        }
        let file = format!("{name}.{extension}");
        match self.rename(kind, &staged.file, &file) {
            Ok(()) => Ok(file),
            Err(e) => {
                self.drop_staged(staged);
                Err(e)
            }
        }
    }

    pub fn drop_staged(&self, staged: Staged) {
        let _ = self.remove(staged.kind, &staged.file);
    }

    pub fn free_name(&self, kind: FileKind, wanted: &str) -> Result<String, String> {
        let base = name_from(wanted);
        let taken = self.stems(kind)?;
        for n in 1..1000 {
            let name = if n == 1 { base.clone() } else { format!("{base}-{n}") };
            if !taken.contains(&name) {
                return Ok(name);
            }
        }
        Err(format!("999 files are named like {base} already"))
    }

    fn stems(&self, kind: FileKind) -> Result<std::collections::BTreeSet<String>, String> {
        let mut out = std::collections::BTreeSet::new();
        let Some(dir) = self.kind_dir(kind, false)? else { return Ok(out) };
        for entry in dir.entries().map_err(io(kind.name()))?.take(MAX_SCANNED) {
            let file = entry.map_err(io(kind.name()))?.file_name().to_string_lossy().to_ascii_lowercase();
            out.insert(file.rsplit_once('.').map_or(file.as_str(), |(s, _)| s).to_string());
        }
        Ok(out)
    }
}

pub fn title_of(s: &str) -> Option<String> {
    let mut t: String = s.chars().filter(|c| !ssx_core::text::is_hidden(*c)).collect::<String>().trim().to_string();
    if t.len() > MAX_TITLE {
        let mut cut = MAX_TITLE;
        while !t.is_char_boundary(cut) {
            cut -= 1;
        }
        t.truncate(cut);
    }
    (!t.is_empty()).then_some(t)
}

fn read_titles(dir: &Dir) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let Ok((f, _)) = open_regular(dir, TITLES, MAX_TITLES_BYTES) else { return out };
    let mut text = String::new();
    if f.take(MAX_TITLES_BYTES).read_to_string(&mut text).is_err() {
        return out;
    }
    for line in text.trim_start_matches('\u{feff}').lines() {
        if let Some((name, title)) = line.split_once('\t')
            && check_name(name).is_ok()
            && let Some(t) = title_of(title)
        {
            out.insert(name.to_string(), t);
        }
    }
    out
}

fn write_titles(dir: &Dir, titles: &std::collections::BTreeMap<String, String>) {
    if titles.is_empty() {
        let _ = dir.remove_file(TITLES);
        return;
    }
    let text: String = titles.iter().map(|(n, t)| format!("{n}\t{t}\n")).collect();
    let _ = ssx_files::replace_in(dir, TITLES, text.as_bytes(), &ssx_files::Options::new());
}

fn remove_stale(dir: &Dir) {
    let Ok(entries) = dir.entries() else { return };
    for entry in entries.take(MAX_SCANNED).flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let old = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.into_std().elapsed().ok())
            .is_some_and(|age| age > STALE_STAGED);
        if file.starts_with(".staged-") && old {
            let _ = dir.remove_file(&file);
        }
    }
}

pub fn file_name_of(kind: FileKind, file: &str) -> Option<&str> {
    let (name, ext) = file.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    (extensions(kind).contains(&ext.as_str()) && check_name(name).is_ok()).then_some(name)
}

fn child_dir(parent: &Dir, name: &str, make: bool, shown: &str) -> Result<Option<Dir>, String> {
    if make {
        match parent.create_dir(name) {
            Ok(()) => sync_dir(parent).map_err(|e| format!("{shown}: {e}"))?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{shown}/{name}: {e}")),
        }
    }
    match parent.open_dir_nofollow(name) {
        Ok(d) => Ok(Some(d)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !make => Ok(None),
        Err(e) => Err(format!("{shown}/{name}: cannot be opened as a folder without following links: {e}")),
    }
}

fn sync_dir(dir: &Dir) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        dir.open_with(".", OpenOptions::new().read(true))?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

pub fn open_regular(dir: &Dir, file: &str, max: u64) -> Result<(std::fs::File, u64), String> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    cap_std::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NONBLOCK);
    let f = dir.open_with(file, &options).map_err(io(file))?.into_std();
    let meta = f.metadata().map_err(io(file))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(format!("{file}: a reparse point, not a file"));
        }
    }
    if !meta.is_file() {
        return Err(format!("{file}: not a regular file"));
    }
    if meta.len() > max {
        return Err(format!("{file}: {} bytes, over the cap of {max}", meta.len()));
    }
    Ok((f, meta.len()))
}

#[cfg(test)]
mod tests;
