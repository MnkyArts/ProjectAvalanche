use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, OpenOptions};

use super::limits::StorageCaps;
use crate::value::{self, NetValue, ValueLimits};

pub const MAX_KEY: usize = 64;
const MAX_SETTING_NAME: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreFile {
    Storage,
    Settings,
    Profile,
    Actions,
}

impl StoreFile {
    pub fn name(self) -> &'static str {
        match self {
            StoreFile::Storage => "storage.bin",
            StoreFile::Settings => "settings.bin",
            StoreFile::Profile => "profile.bin",
            StoreFile::Actions => "actions.bin",
        }
    }

    fn magic(self) -> &'static [u8; 8] {
        match self {
            StoreFile::Storage => b"AVSTOR\x00\x01",
            StoreFile::Settings => b"AVSETS\x00\x01",
            StoreFile::Profile => b"AVPROF\x00\x01",
            StoreFile::Actions => b"AVACTN\x00\x01",
        }
    }

    fn check_key(self, key: &[u8]) -> Result<String, String> {
        match self {
            StoreFile::Storage | StoreFile::Profile => check_key(key).map(str::to_string),
            StoreFile::Settings => {
                if key.is_empty()
                    || key.len() > MAX_SETTING_NAME
                    || !key.iter().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(b))
                {
                    return Err(format!("a setting name is 1 to {MAX_SETTING_NAME} bytes of A-Z a-z 0-9 _ . -"));
                }
                Ok(String::from_utf8_lossy(key).into_owned())
            }
            StoreFile::Actions => match std::str::from_utf8(key) {
                Ok(id) if ssx_content::manifest::actions::valid_id(id) => Ok(id.to_string()),
                _ => Err(format!(
                    "an action id is 1 to {} bytes of a-z 0-9 _ . - (not starting with _)",
                    ssx_content::manifest::actions::MAX_ID
                )),
            },
        }
    }
}

pub const SETTINGS_CAPS: StorageCaps = StorageCaps {
    keys: ssx_content::manifest::settings_ui::MAX_CONTROLS,
    bytes: 96 << 10,
    flush_every: Duration::ZERO,
};
// PORT(choice): the player's bindings of a package's actions are kept per install, in `actions.bin` beside the
// package's `settings.bin` (`ScriptData/local/<package>/`; a server's resource's under that server's folder), not per
// profile: the packages' menu keys are per install (`settings.json`'s `mod_keys`) and the machine's keyboard and pads
// are one set whichever profile plays; per-profile values do exist for scripts (`storage.getProfile`,
// `<save>.scripts/<package>/profile.bin`) but bindings follow the machine. The console had no rebinding: its two
// schemes are a profile setting (UI 0x1F0).
pub const ACTIONS_CAPS: StorageCaps =
    StorageCaps { keys: ssx_content::manifest::actions::MAX_ACTIONS, bytes: 16 << 10, flush_every: Duration::ZERO };
const QUEUE: usize = 64;
const FINAL_WAIT: Duration = Duration::from_secs(5);

pub fn check_key(key: &[u8]) -> Result<&str, String> {
    if key.is_empty() || key.len() > MAX_KEY {
        return Err(format!("a storage key is 1 to {MAX_KEY} bytes"));
    }
    if !key.iter().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(b)) {
        return Err("a storage key is made of A-Z a-z 0-9 _ . -".into());
    }
    std::str::from_utf8(key).map_err(|_| "a storage key is ASCII".into())
}

fn entry_size(key: &str, value: &[u8]) -> usize {
    1 + key.len() + 4 + value.len()
}

pub struct Store {
    map: BTreeMap<String, Vec<u8>>,
    bytes: usize,
    pub dirty: bool,
    pub last_flush: Duration,
    pub unavailable: Option<String>,
    dir: Option<Dir>,
    file: StoreFile,
}

impl Store {
    pub fn unavailable(why: impl Into<String>) -> Self {
        Store {
            map: BTreeMap::new(),
            bytes: 0,
            dirty: false,
            last_flush: Duration::ZERO,
            unavailable: Some(why.into()),
            dir: None,
            file: StoreFile::Storage,
        }
    }

    pub fn open(root: &Path, package: &str, caps: &StorageCaps) -> Self {
        Self::open_file(root, package, StoreFile::Storage, caps)
    }

    pub fn open_file(root: &Path, package: &str, file: StoreFile, caps: &StorageCaps) -> Self {
        match Self::try_open(root, package, file, caps) {
            Ok(s) => s,
            Err(e) => Store { file, ..Self::unavailable(e) },
        }
    }

    fn try_open(root: &Path, package: &str, file: StoreFile, caps: &StorageCaps) -> Result<Self, String> {
        let name = file.name();
        let top = Dir::open_ambient_dir(root, ambient_authority())
            .map_err(|e| format!("the storage folder cannot be opened: {e}"))?;
        match top.create_dir(package) {
            Ok(()) => ssx_files::sync_folder(root)
                .map_err(|e| format!("the package's storage folder cannot be made: {}", e.io()))?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("the package's storage folder cannot be made: {e}")),
        }
        let dir = top
            .open_dir_nofollow(package)
            .map_err(|e| format!("the package's storage folder cannot be opened without following links: {e}"))?;
        let mut store = Store {
            map: BTreeMap::new(),
            bytes: 0,
            dirty: false,
            last_flush: Duration::ZERO,
            unavailable: None,
            dir: None,
            file,
        };
        let limit = u64::try_from(caps.bytes + 12 + 32).unwrap_or(u64::MAX);
        let mut options = OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No);
        #[cfg(unix)]
        cap_std::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NONBLOCK);
        match dir.open_with(name, &options) {
            Ok(f) => {
                let f = f.into_std();
                let meta = f.metadata().map_err(|e| format!("{name}: {e}"))?;
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if meta.file_attributes() & 0x400 != 0 {
                        return Err(format!("{name} is a reparse point"));
                    }
                }
                if !meta.is_file() || meta.len() > limit {
                    return Err(format!("{name} is not a regular file of at most {limit} bytes"));
                }
                let mut bytes = Vec::new();
                f.take(limit + 1).read_to_end(&mut bytes).map_err(|e| format!("{name}: {e}"))?;
                let map = parse(&bytes, file, caps).map_err(|e| format!("{name} does not read back: {e}"))?;
                store.bytes = map.iter().map(|(k, v)| entry_size(k, v)).sum();
                store.map = map;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{name} cannot be opened without following links: {e}")),
        }
        store.dir = Some(dir);
        Ok(store)
    }

    pub fn get(&self, key: &str) -> Option<NetValue> {
        self.map.get(key).and_then(|b| value::decode(b, &ValueLimits::STORAGE).ok())
    }

    pub fn set(&mut self, key: &str, v: Option<&NetValue>, caps: &StorageCaps) -> Result<(), String> {
        if let Some(why) = &self.unavailable {
            return Err(format!("this package has no storage: {why}"));
        }
        let old = self.map.get(key).map_or(0, |b| entry_size(key, b));
        let Some(v) = v else {
            if self.map.remove(key).is_some() {
                self.bytes -= old;
                self.dirty = true;
            }
            return Ok(());
        };
        let encoded = value::encode(v, &ValueLimits::STORAGE).map_err(|e| e.to_string())?;
        let new = entry_size(key, &encoded);
        if old == 0 && self.map.len() >= caps.keys {
            return Err(format!("the package stores {} keys (at most {})", self.map.len(), caps.keys));
        }
        if self.bytes - old + new > caps.bytes {
            return Err(format!(
                "the package's storage would hold {} bytes (at most {})",
                self.bytes - old + new,
                caps.bytes
            ));
        }
        self.bytes = self.bytes - old + new;
        self.map.insert(key.to_string(), encoded);
        self.dirty = true;
        Ok(())
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn keys(&self) -> usize {
        self.map.len()
    }

    pub fn key_names(&self) -> impl Iterator<Item = &str> {
        self.map.keys().map(String::as_str)
    }

    pub fn snapshot(&self) -> Option<(Dir, Vec<u8>)> {
        let dir = self.dir.as_ref()?.try_clone().ok()?;
        let mut out = Vec::with_capacity(12 + self.bytes + 32);
        out.extend_from_slice(self.file.magic());
        out.extend_from_slice(&u32::try_from(self.map.len()).unwrap_or(u32::MAX).to_le_bytes());
        for (k, v) in &self.map {
            out.push(u8::try_from(k.len()).ok()?);
            out.extend_from_slice(k.as_bytes());
            out.extend_from_slice(&u32::try_from(v.len()).unwrap_or(u32::MAX).to_le_bytes());
            out.extend_from_slice(v);
        }
        let hash = blake3::hash(&out);
        out.extend_from_slice(hash.as_bytes());
        Some((dir, out))
    }
}

fn parse(bytes: &[u8], file: StoreFile, caps: &StorageCaps) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let body_len = bytes.len().checked_sub(32).ok_or("shorter than its checksum")?;
    let (body, hash) = bytes.split_at(body_len);
    if blake3::hash(body).as_bytes() != hash {
        return Err("its checksum does not match".into());
    }
    let rest = body.strip_prefix(file.magic().as_slice()).ok_or("not a file of its kind (magic)")?;
    let (count, mut rest) = rest.split_first_chunk::<4>().ok_or("no count")?;
    let count = usize::try_from(u32::from_le_bytes(*count)).map_err(|_| "a count beyond this system's sizes")?;
    if count > caps.keys {
        return Err(format!("{count} keys (at most {})", caps.keys));
    }
    let mut map = BTreeMap::new();
    for _ in 0..count {
        let (&klen, r) = rest.split_first().ok_or("ends in a key")?;
        let (key, r) = r.split_at_checked(usize::from(klen)).ok_or("ends in a key")?;
        let key = file.check_key(key)?;
        let (vlen, r) = r.split_first_chunk::<4>().ok_or("ends in a value's length")?;
        let vlen = usize::try_from(u32::from_le_bytes(*vlen)).map_err(|_| "a length beyond this system's sizes")?;
        let (v, r) = r.split_at_checked(vlen).ok_or("ends in a value")?;
        value::decode(v, &ValueLimits::STORAGE).map_err(|e| format!("{key}: {e}"))?;
        if map.insert(key.clone(), v.to_vec()).is_some() {
            return Err(format!("{key} twice"));
        }
        rest = r;
    }
    if !rest.is_empty() {
        return Err(format!("{} bytes after the last value", rest.len()));
    }
    Ok(map)
}

pub fn write_file(dir: &Dir, file: StoreFile, bytes: &[u8]) -> std::io::Result<()> {
    ssx_files::replace_in(dir, file.name(), bytes, &ssx_files::Options::new()).map_err(ssx_files::Error::into_io)
}

struct Job {
    package: String,
    dir: Dir,
    file: StoreFile,
    bytes: Vec<u8>,
}

pub struct Writer {
    jobs: Option<SyncSender<Job>>,
    results: Mutex<Receiver<(String, Result<(), String>)>>,
    done: Mutex<Receiver<()>>,
    pending: Arc<(Mutex<HashMap<String, usize>>, Condvar)>,
    pub root: PathBuf,
}

impl Writer {
    pub fn new(root: PathBuf) -> std::io::Result<Self> {
        let (jobs, rx) = sync_channel::<Job>(QUEUE);
        let (tx, results) = sync_channel(QUEUE);
        let (done_tx, done) = sync_channel(1);
        let pending: Arc<(Mutex<HashMap<String, usize>>, Condvar)> = Arc::default();
        let finished = pending.clone();
        std::thread::Builder::new().name("script-storage".into()).spawn(move || {
            for job in rx {
                let r = write_file(&job.dir, job.file, &job.bytes).map_err(|e| format!("{}: {e}", job.file.name()));
                {
                    let mut p = finished.0.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(n) = p.get_mut(&job.package) {
                        *n = n.saturating_sub(1);
                        if *n == 0 {
                            p.remove(&job.package);
                        }
                    }
                }
                finished.1.notify_all();
                let _ = tx.try_send((job.package, r));
            }
            let _ = done_tx.send(());
        })?;
        Ok(Writer { jobs: Some(jobs), results: Mutex::new(results), done: Mutex::new(done), pending, root })
    }

    pub fn settled(&self, package: &str) -> bool {
        let (lock, cv) = &*self.pending;
        let deadline = std::time::Instant::now() + FINAL_WAIT;
        let mut p = lock.lock().unwrap_or_else(|e| e.into_inner());
        while p.contains_key(package) {
            let now = std::time::Instant::now();
            if now >= deadline {
                return false;
            }
            p = cv.wait_timeout(p, deadline - now).unwrap_or_else(|e| e.into_inner()).0;
        }
        true
    }

    pub fn queue(&self, package: &str, store: &mut Store) -> bool {
        let Some((dir, bytes)) = store.snapshot() else { return false };
        let Some(jobs) = &self.jobs else { return false };
        let mut p = self.pending.0.lock().unwrap_or_else(|e| e.into_inner());
        if jobs.try_send(Job { package: package.to_string(), dir, file: store.file, bytes }).is_ok() {
            *p.entry(package.to_string()).or_default() += 1;
            store.dirty = false;
            true
        } else {
            false
        }
    }

    pub fn queue_final(&self, package: &str, store: &mut Store) -> bool {
        let deadline = std::time::Instant::now() + FINAL_WAIT;
        loop {
            if self.queue(package, store) {
                return true;
            }
            if std::time::Instant::now() >= deadline || store.snapshot().is_none() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub fn results(&self) -> Vec<(String, Result<(), String>)> {
        let mut out = Vec::new();
        let results = self.results.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match results.try_recv() {
                Ok(r) => out.push(r),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return out,
            }
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.jobs = None;
        let _ = self.done.get_mut().unwrap_or_else(|e| e.into_inner()).recv_timeout(FINAL_WAIT);
    }
}

pub mod succession;
/// PORT(choice): the Enhanced Menus game update: mods that became one (Cheat Menu, Custom Music Player and Custom Menu
/// Background are now parts of Enhanced Menus) keep what they had stored. While `into` has no storage file of its own,
/// each of `from`'s stored keys (and its bound controls) is copied into it, a key `into` already has staying as it is,
/// with each string's `<old package>:` (its own files' ids, "custom-music:user/audio/...") now `into`'s. The old
/// packages' folders are left as they were. Returns the number of keys copied, and why any were not.
pub fn merge_packages(root: &Path, into: &str, from: &[&str]) -> Result<(usize, Vec<String>), String> {
    let caps = super::limits::StorageCaps::CLIENT;
    let (mut copied, mut notes) = (0, Vec::new());
    for file in [StoreFile::Storage, StoreFile::Actions] {
        if root.join(into).join(file.name()).exists() {
            continue;
        }
        let olds: Vec<&str> = from.iter().copied().filter(|p| root.join(p).join(file.name()).is_file()).collect();
        if olds.is_empty() {
            continue;
        }
        let mut target = Store::open_file(root, into, file, &caps);
        if let Some(why) = &target.unavailable {
            return Err(format!("{into}: {why}"));
        }
        for old in olds {
            let source = Store::open_file(root, old, file, &caps);
            if let Some(why) = &source.unavailable {
                notes.push(format!("{old}: {why}"));
                continue;
            }
            let prefix = format!("{old}:");
            for key in source.key_names() {
                if target.map.contains_key(key) {
                    continue;
                }
                let Some(mut v) = source.get(key) else { continue };
                renamed(&mut v, prefix.as_bytes(), format!("{into}:").as_bytes());
                match target.set(key, Some(&v), &caps) {
                    Ok(()) => copied += 1,
                    Err(why) => notes.push(format!("{old}/{key}: {why}")),
                }
            }
        }
        if target.dirty {
            let (dir, bytes) = target.snapshot().ok_or("the merged storage cannot be written")?;
            write_file(&dir, file, &bytes).map_err(|e| format!("{into}/{}: {e}", file.name()))?;
        }
    }
    Ok((copied, notes))
}

/// Each string in `v` (and in its tables) with `from` in it gets `to` in its place.
fn renamed(v: &mut NetValue, from: &[u8], to: &[u8]) {
    match v {
        NetValue::String(s) => {
            if s.windows(from.len()).any(|w| w == from) {
                let mut out = Vec::with_capacity(s.len());
                let mut i = 0;
                while i < s.len() {
                    if s[i..].starts_with(from) {
                        out.extend_from_slice(to);
                        i += from.len();
                    } else {
                        out.push(s[i]);
                        i += 1;
                    }
                }
                *s = out;
            }
        }
        NetValue::Table(t) => {
            for (k, x) in t {
                renamed(k, from, to);
                renamed(x, from, to);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
