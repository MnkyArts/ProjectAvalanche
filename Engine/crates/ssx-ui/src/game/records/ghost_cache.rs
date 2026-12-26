use std::ffi::OsStr;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use ssx_ridernet_proto::ghost::{LOAD_BUFFER_BYTES, check_file};
use ssx_ridernet_proto::locker::ContentId;

use super::ghost_fetch::{cache_name, category};

// PORT(choice): the cache files are kept in `<app dir>/Cache/Ghosts`, beside the rendered textures' `Cache/Renders`,
// shared by the app folder's profiles; an app folder that is no absolute path keeps none (nothing is written relative
// to the working folder). The console kept them on the title's utility drive `cache:`, which all its profiles shared:
// the fetch and the write name the file `%s\%s` (0x8204147C, 0x82041474) after the root 0x8314CF18 returns, the string
// `cache:` (0x8222DC24, copied by 0x835D4878 once `XMountUtilityDriveEx` 0x833C88B0 mounted the drive with 0x2000-byte
// clusters); with no drive mounted the root is 0 and both end at once with result 1.
pub const FOLDER: &str = "Cache/Ghosts";

// PORT(choice): 256 files, each at most `ghost::LOAD_BUFFER_BYTES` (290 000 bytes: a write takes only a ghost file),
// 74 240 000 bytes in all; after each write the least recently used go first (the modified time, which a hit sets).
// The game asks again only for the Locker ghost of a drop's picked row (UI 0x85 holds one request, 0x82480D70), and the
// boards' cache keeps at most 0x100 drops (FUN_82414AB8: `lwz r11,0x488(r31)`, `cmplwi cr6,r11,0x100` at 0x82414B00),
// so 256 files keep a ghost for every drop it can pick one on. The console bounded nothing: its ghost code
// (0x82538000–0x82542000) opens, sizes, reads, writes and closes these files and makes their folder (0x82FB0030), and
// never deletes or lists one; they went only with the whole drive, which 0x835D4708 formats (0x835D4688 →
// `XMountUtilityDriveEx(1, …)`) when it holds another build's version file (`%s/%d.ver` 0x8222DC84, `*.ver`
// 0x8222DC90) and the system's mount 0x833C8420 formats when another title takes its slot, and a write past the
// drive's room failed (0x82541650 sets result 1, 0x8253E958 ignores it).
pub const MAX_FILES: usize = 256;

pub type Accept = fn(&[u8]) -> Result<(), String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    Info(&'a str),
    Warning(&'a str),
}

pub type Log = fn(Line<'_>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    Hit(Vec<u8>),
    Miss,
    Refused(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pruned {
    pub removed: usize,
    pub kept: usize,
}

#[derive(Clone, Debug)]
pub struct GhostCache {
    dir: PathBuf,
    log: Option<Log>,
}

impl PartialEq for GhostCache {
    fn eq(&self, other: &Self) -> bool {
        self.dir == other.dir
    }
}

impl Eq for GhostCache {}

#[derive(Debug, Default)]
pub(super) struct ReadTurn {
    left: AtomicBool,
    changing: Mutex<()>,
}

impl ReadTurn {
    pub(super) fn leave(&self) {
        self.left.store(true, Ordering::SeqCst);
    }

    pub(super) fn is_left(&self) -> bool {
        self.left.load(Ordering::SeqCst)
    }

    fn change<T>(&self, change: impl FnOnce() -> T) -> Option<T> {
        let _held = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        (!self.is_left()).then(change)
    }

    pub(super) fn settle(&self) {
        drop(self.changing.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

pub fn parse_name(name: &str) -> Option<(i32, ContentId)> {
    let rest = name.strip_prefix("ghostcache_locker_")?.strip_suffix(".bin")?;
    let (kind, id) = rest.split_once('_')?;
    let kind: i32 = kind.parse().ok()?;
    category(kind)?;
    let content = ContentId::new(id.parse().ok()?)?;
    (cache_name(kind, content) == name).then_some((kind, content))
}

fn ours(name: &str) -> bool {
    parse_name(name).is_some() || ssx_files::partial_target(name).is_some_and(|t| parse_name(t).is_some())
}

impl GhostCache {
    pub fn in_app_dir(app_dir: &Path) -> Option<Self> {
        app_dir.is_absolute().then(|| Self { dir: app_dir.join(FOLDER), log: None })
    }

    pub fn with_log(self, log: Log) -> Self {
        Self { log: Some(log), ..self }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub(super) fn say(&self, line: Line<'_>) {
        if let Some(log) = self.log {
            log(line);
        }
    }

    pub fn path(&self, kind: i32, content: ContentId) -> Option<PathBuf> {
        category(kind)?;
        Some(self.dir.join(cache_name(kind, content)))
    }

    // PORT(choice): a file that is there but does not read, is no ghost file or does not load as the ride loads it
    // counts as a miss and is deleted, so the service is asked and the download replaces it; a removal that fails is
    // said in the refusal and leaves the file to the download's write; a link or a folder in its place is not read
    // through. The console asked the Locker only when the file did not open or read whole (0x82541858, 0x82541730:
    // result 1 → 0x8253F9C0's `getContentInfo`); a file that read whole went to `GhostManager_LoadGhostFile`
    // (0x8253F9C0 with 0) and, when it did not load, no ghost was shown, nothing asked and the file kept.
    pub fn read(&self, kind: i32, content: ContentId, accept: Accept) -> Lookup {
        self.read_in_turn(kind, content, accept, &ReadTurn::default())
    }

    pub(super) fn read_in_turn(&self, kind: i32, content: ContentId, accept: Accept, turn: &ReadTurn) -> Lookup {
        let Some(path) = self.path(kind, content) else { return Lookup::Miss };
        let file = match ssx_files::open_plain(&path) {
            Ok(Some(f)) => f,
            Ok(None) => return Lookup::Miss,
            Err(e) if e.kind() == ErrorKind::NotFound => return Lookup::Miss,
            Err(e) => return refuse(&path, &e.to_string(), turn),
        };
        let mut bytes = Vec::new();
        let limit = u64::try_from(LOAD_BUFFER_BYTES).unwrap_or(u64::MAX).saturating_add(1);
        let read = file.take(limit).read_to_end(&mut bytes);
        if let Err(e) = read {
            return refuse(&path, &e.to_string(), turn);
        }
        if let Err(e) = check_file(&bytes) {
            return refuse(&path, &e.to_string(), turn);
        }
        if let Err(why) = accept(&bytes) {
            return refuse(&path, &why, turn);
        }
        let _ = turn.change(|| ssx_files::set_modified_plain(&path, SystemTime::now()));
        Lookup::Hit(bytes)
    }

    // PORT(choice): a crash or a full disk leaves the old file or the new one, never part of one. The console's task
    // opened the file with the flags 7 (0x82541BB8 → 0x82FAD750) and wrote the buffer into it (0x825417D8 →
    // 0x82FAD668); a short write set result 1 (0x82541650) and left what it had written.
    pub fn write(&self, kind: i32, content: ContentId, bytes: &[u8]) -> Result<Pruned, String> {
        let path = self.path(kind, content).ok_or_else(|| format!("type {kind} is no Locker ghost"))?;
        check_file(bytes).map_err(|e| format!("not kept: {e}"))?;
        ssx_files::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        ssx_files::replace(&path, bytes, &ssx_files::Options::new()).map_err(|e| e.to_string())?;
        Ok(self.prune(path.file_name().and_then(OsStr::to_str)))
    }

    pub fn prune(&self, keep: Option<&str>) -> Pruned {
        let Ok(dir) = std::fs::read_dir(&self.dir) else { return Pruned::default() };
        let mut files: Vec<(SystemTime, String)> = Vec::new();
        for entry in dir.flatten() {
            let Ok(name) = entry.file_name().into_string() else { continue };
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() || !ours(&name) {
                continue;
            }
            files.push((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), name));
        }
        files.sort();
        let mut out = Pruned { removed: 0, kept: files.len() };
        for (_, name) in files {
            if out.kept <= MAX_FILES {
                break;
            }
            if Some(name.as_str()) == keep {
                continue;
            }
            match std::fs::remove_file(self.dir.join(&name)) {
                Ok(()) => out.removed += 1,
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(_) => continue,
            }
            out.kept -= 1;
        }
        out
    }
}

fn refuse(path: &Path, why: &str, turn: &ReadTurn) -> Lookup {
    let removed = match turn.change(|| std::fs::remove_file(path)) {
        Some(Ok(())) => "deleted".to_owned(),
        Some(Err(e)) if e.kind() == ErrorKind::NotFound => "already gone".to_owned(),
        Some(Err(e)) => format!("not deleted: {e}"),
        None => "not deleted: its fetch no longer waits for this read".to_owned(),
    };
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    Lookup::Refused(format!("{name}: {}; {removed}", ssx_core::text::message(why)))
}
