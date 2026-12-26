use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use ssx_content::ContentId;
use ssx_content::runtime::OverrideFrom;
use ssx_content::user::tags::{self, Tags};
use ssx_content::user::{FileKind, Listing, UserFile, UserFolder};

use crate::host::events::Callback;
use crate::host::limits::StorageCaps;
use crate::host::storage::{Store, StoreFile};
use crate::host::world::World;

#[derive(Clone, Debug, Default)]
pub struct FilesRoots {
    pub user: Option<PathBuf>,
    pub profile: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct FilesFrame {
    pub picked: Vec<Picked>,
    pub refused: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picked {
    pub request: u64,
    pub package: String,
    pub result: Result<(FileKind, String), String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickOrder {
    pub request: u64,
    pub package: String,
    pub kind: FileKind,
    pub title: String,
}

#[derive(Clone, Debug, Default)]
pub struct FilesOrders {
    pub picks: Vec<PickOrder>,
    pub open_folder: Vec<(String, Option<FileKind>)>,
    pub overrides: BTreeMap<String, BTreeMap<ContentId, OverrideFrom>>,
    pub slot_paused: Vec<(String, bool)>,
    pub slot_graded: Vec<(String, ContentId, bool)>,
}

// PORT(choice): one file dialog open at a time (for every package: two dialogs over the game would leave the player
// guessing which package asked), a pick or a folder opening at most every 2 s per package (a script cannot flood the
// desktop with dialogs or file managers), a user folder listed again at most once a second (the plan's rate; no
// watcher); the console had no player files.
pub const PICK_EVERY: Duration = Duration::from_secs(2);
pub const OPEN_EVERY: Duration = Duration::from_secs(2);
pub const LIST_EVERY: Duration = Duration::from_secs(1);
pub const MAX_TITLE: usize = 128;
// PORT(choice): a listing of a package's songs reads the tags of at most 128 songs not read before (or changed in size
// or time since, or read too soon after their time, TIME_GRAIN), and at most 16 MiB of them, stopping before a song
// that could pass it (a song may need its whole 1 MiB); the others are read at the next listings (a listing is read
// again once a second at the most), their names standing for their titles until then. The reads run on the scripts'
// thread inside the calling script's call (the game never waits on that thread). Measured (round modfiles2, songs
// made by ffmpeg 9.0.2 in the four formats, with and without a 594 KB cover picture): 55 to 445 bytes read a song (the
// pictures passed by seeking), 1 024 songs 161 KiB in 474 ms the first time after they were written and 13 to 14 ms
// again (an NVMe disk); 128 songs a listing keep a first listing near 60 ms there, a folder of damaged or padded files
// that need their 1 MiB each is read 16 songs a listing. The console played no player's files.
pub const TAG_SONGS_PER_LISTING: usize = 128;
pub const TAGS_PER_LISTING: u64 = 16 << 20;
// PORT(choice): 2 s, FAT32's grain (exFAT keeps 10 ms; on Linux 7.3, btrfs and tmpfs, 0 of 2 000 same-size writes right
// after a stat kept the file's time, measured by round rnflake1). A song read sooner after its time is read again at
// the next listings, after the songs not read yet, until a read begins 2 s after its time; one whose time lies after
// its read (a clock set back, a file from another machine) or that has no time (a file system that keeps none) is
// read again at every listing, within the listing's caps. A rewrite that keeps both the size and the time (a tool told
// to keep the time) is not seen. The console played no player's files.
pub const TIME_GRAIN: Duration = Duration::from_secs(2);
const MAX_TAG_NOTES: usize = 64;

struct SongTags {
    size: u64,
    modified: Option<SystemTime>,
    read_at: SystemTime,
    tags: Result<Tags, String>,
}

impl SongTags {
    fn same(&self, f: &UserFile) -> bool {
        self.size == f.size && self.modified == f.modified
    }

    fn settled(&self) -> bool {
        self.modified.is_some_and(|m| self.read_at.duration_since(m).is_ok_and(|age| age >= TIME_GRAIN))
    }
}

#[derive(Default)]
pub(crate) struct FilesState {
    root: Option<Arc<PathBuf>>,
    profile_root: Option<Arc<PathBuf>>,
    servers: BTreeSet<String>,
    folders: BTreeMap<String, UserFolder>,
    listings: BTreeMap<(String, FileKind), (Duration, Listing)>,
    pending: BTreeMap<u64, (String, Callback)>,
    next_request: u64,
    pick_at: BTreeMap<String, Duration>,
    open_at: BTreeMap<String, Duration>,
    pub(crate) overrides: BTreeMap<String, BTreeMap<ContentId, OverrideFrom>>,
    pub(crate) paused: Option<String>,
    pub(crate) as_is: BTreeMap<String, BTreeSet<ContentId>>,
    profiles: BTreeMap<String, Store>,
    tags: BTreeMap<(String, String), SongTags>,
    tag_notes: BTreeMap<String, Vec<String>>,
}

impl FilesState {
    pub(crate) fn is_server(&self, package: &str) -> bool {
        self.servers.contains(package)
    }

    pub(crate) fn folder(&mut self, package: &str) -> Result<&UserFolder, String> {
        if !self.folders.contains_key(package) {
            let root = self.root.as_ref().ok_or("the game keeps no player files here")?;
            let folder = UserFolder::open(root, package)?;
            self.folders.insert(package.to_string(), folder);
        }
        self.folders.get(package).ok_or_else(|| "no user folder".into())
    }

    pub(crate) fn listing(
        &mut self,
        package: &str,
        kind: FileKind,
        now: Duration,
        fresh: bool,
    ) -> Result<&Listing, String> {
        let key = (package.to_string(), kind);
        let stale = fresh || self.listings.get(&key).is_none_or(|(at, _)| now.saturating_sub(*at) >= LIST_EVERY);
        if stale {
            let listing = self.folder(package)?.list(kind)?;
            self.listings.insert(key.clone(), (now, listing));
            if kind == FileKind::Audio {
                self.read_tags(package);
            }
        }
        self.listings.get(&key).map(|(_, l)| l).ok_or_else(|| "no listing".into())
    }

    fn read_tags(&mut self, package: &str) {
        let key = (package.to_string(), FileKind::Audio);
        let (Some(folder), Some((_, listing))) = (self.folders.get(package), self.listings.get(&key)) else { return };
        let listed: BTreeSet<&str> = listing.files.iter().map(|f| f.file.as_str()).collect();
        self.tags.retain(|(p, file), _| p != package || listed.contains(file.as_str()));
        let read = |f: &UserFile| self.tags.get(&(package.to_string(), f.file.clone()));
        let due = listing.files.iter().filter(|f| read(f).is_none_or(|t| !t.same(f)));
        let unsettled = listing.files.iter().filter(|f| read(f).is_some_and(|t| t.same(f) && !t.settled()));
        let order: Vec<&UserFile> = due.chain(unsettled).collect();
        let notes = self.tag_notes.entry(package.to_string()).or_default();
        let (mut left, mut songs) = (TAGS_PER_LISTING, 0);
        for f in order {
            if left < tags::MAX_READ || songs == TAG_SONGS_PER_LISTING {
                break;
            }
            songs += 1;
            let read_at = SystemTime::now();
            let reading = folder.tags(&f.file);
            left = left.saturating_sub(reading.bytes);
            let at = (package.to_string(), f.file.clone());
            let noted = self.tags.get(&at).is_some_and(|t| t.same(f) && t.tags == reading.tags);
            let mut note = |line: String| {
                if notes.len() < MAX_TAG_NOTES {
                    notes.push(line);
                } else if notes.len() == MAX_TAG_NOTES {
                    notes.push(format!("files: more than {MAX_TAG_NOTES} songs' tags refused; the rest is not noted"));
                }
            };
            match &reading.tags {
                _ if noted => {}
                Err(why) => note(format!("files: {}: its tags are not read ({why})", f.file)),
                Ok(t) => {
                    for (field, text) in [("title", &t.title), ("artist", &t.artist)] {
                        if let Some(Err(why)) = text {
                            note(format!("files: {}: its {field} tag is not used ({why})", f.file));
                        }
                    }
                }
            }
            self.tags.insert(at, SongTags { size: f.size, modified: f.modified, read_at, tags: reading.tags });
        }
    }

    pub(crate) fn song(&self, package: &str, file: &str) -> Option<&Tags> {
        self.tags.get(&(package.to_string(), file.to_string())).and_then(|t| t.tags.as_ref().ok())
    }

    pub(crate) fn take_tag_notes(&mut self, package: &str) -> Vec<String> {
        self.tag_notes.remove(package).unwrap_or_default()
    }

    pub(crate) fn forget_listing(&mut self, package: &str, kind: FileKind) {
        self.listings.remove(&(package.to_string(), kind));
    }

    pub(crate) fn has_root(&self) -> bool {
        self.root.is_some()
    }

    pub(crate) fn pick_allowed(&self, package: &str, now: Duration) -> Result<(), String> {
        if !self.pending.is_empty() {
            return Err("a file dialog is open already".into());
        }
        if self.pick_at.get(package).is_some_and(|at| now.saturating_sub(*at) < PICK_EVERY) {
            return Err(format!("one pick every {} s", PICK_EVERY.as_secs()));
        }
        Ok(())
    }

    pub(crate) fn start_pick(&mut self, package: &str, callback: Callback, now: Duration) -> u64 {
        self.next_request += 1;
        self.pending.insert(self.next_request, (package.to_string(), callback));
        self.pick_at.insert(package.to_string(), now);
        self.next_request
    }

    pub(crate) fn open_allowed(&mut self, package: &str, now: Duration) -> bool {
        if self.open_at.get(package).is_some_and(|at| now.saturating_sub(*at) < OPEN_EVERY) {
            return false;
        }
        self.open_at.insert(package.to_string(), now);
        true
    }

    pub(crate) fn profile_store(
        &mut self,
        package: &str,
        writer: Option<&crate::host::storage::Writer>,
        caps: &StorageCaps,
    ) -> Result<&mut Store, String> {
        if self.servers.contains(package) {
            return Err("a server's resource has no store in the player's profile".into());
        }
        let root = self.profile_root.clone().ok_or("no profile is loaded")?;
        if !self.profiles.contains_key(package) {
            let store = match writer {
                None => Store::unavailable("this game keeps no script storage"),
                Some(w) if !w.settled(package) => {
                    Store::unavailable("the last instance's final write has not finished")
                }
                Some(_) => match ssx_files::create_dir_all(root.as_path()) {
                    Ok(()) => Store::open_file(&root, package, StoreFile::Profile, caps),
                    Err(e) => Store::unavailable(format!("the profile's folder cannot be made: {}", e.io())),
                },
            };
            self.profiles.insert(package.to_string(), store);
        }
        self.profiles.get_mut(package).ok_or_else(|| "no store".into())
    }
}

pub(crate) fn package_stopped(w: &mut World, name: &str) {
    let f = &mut w.game.files;
    f.servers.remove(name);
    f.folders.remove(name);
    f.listings.retain(|(p, _), _| p != name);
    f.tags.retain(|(p, _), _| p != name);
    f.tag_notes.remove(name);
    f.pending.retain(|_, (p, _)| p != name);
    f.pick_at.remove(name);
    f.open_at.remove(name);
    if f.overrides.remove(name).is_some_and(|o| !o.is_empty()) {
        w.game.orders.files.overrides.insert(name.to_string(), BTreeMap::new());
    }
    if w.game.files.paused.as_deref() == Some(name) {
        w.game.files.paused = None;
        w.game.orders.files.slot_paused.push((name.to_string(), false));
    }
    for id in w.game.files.as_is.remove(name).unwrap_or_default() {
        w.game.orders.files.slot_graded.push((name.to_string(), id, true));
    }
    w.game.orders.files.picks.retain(|p| p.package != name);
    w.game.orders.files.open_folder.retain(|(p, _)| p != name);
    if let Some(mut store) = w.game.files.profiles.remove(name)
        && store.dirty
        && let Some(writer) = &w.writer
        && !writer.queue_final(name, &mut store)
        && let Some(p) = w.packages.get(name)
    {
        p.vm.note("storage: the profile's last write could not be queued; the newest values are lost".into());
    }
}

impl crate::host::ScriptHost {
    pub fn set_files(&self, roots: FilesRoots) {
        let mut w = self.shared.lock();
        w.game.files.root = roots.user.map(Arc::new);
        w.game.files.profile_root = roots.profile.map(Arc::new);
    }

    pub fn start_server_resource(
        &self,
        pkg: crate::host::package::PackageScripts,
        storage_root: &std::path::Path,
    ) -> Result<(), String> {
        let name = pkg.name.clone();
        self.shared.lock().game.files.servers.insert(name.clone());
        let r = self.start_with_storage(pkg, storage_root);
        if r.is_err() {
            self.shared.lock().game.files.servers.remove(&name);
        }
        r
    }

    pub(crate) fn files_tick(&self, now: Duration) {
        use crate::host::call::{Errors, call_function, enter};
        use crate::value::NetValue;
        if self.shared.side != crate::host::Side::Client {
            return;
        }
        let (picked, refused) = {
            let mut w = self.shared.lock();
            let frame = &mut w.game.frame.files;
            (std::mem::take(&mut frame.picked), std::mem::take(&mut frame.refused))
        };
        for p in picked {
            let callback = {
                let mut w = self.shared.lock();
                if let Ok((kind, _)) = &p.result {
                    w.game.files.forget_listing(&p.package, *kind);
                }
                let files = &mut w.game.files;
                match files.pending.get(&p.request) {
                    Some((package, _)) if *package == p.package => files.pending.remove(&p.request),
                    _ => None,
                }
            };
            let Some((package, cb)) = callback else { continue };
            let id = p.result.and_then(|(kind, name)| ssx_content::user::UserId::new(&package, kind, &name));
            let args = match id {
                Ok(id) => [super::text(&id.to_string()), NetValue::Nil],
                Err(why) => [NetValue::Nil, super::text(&why)],
            };
            let during = format!("the pick's function ({})", cb.at);
            let _ = enter(&self.shared, &package, &during, Errors::Note, |vm| call_function(vm, &cb.key, None, &args));
            self.settle();
        }
        let every = self.shared.limits.storage.flush_every;
        let mut w = self.shared.lock();
        for (package, why) in refused {
            if let Some(p) = w.packages.get(&package) {
                p.vm.note(format!("content.override: not applied: {why}"));
            }
        }
        let World { game, writer, .. } = &mut *w;
        let Some(writer) = writer else { return };
        for (name, store) in game.files.profiles.iter_mut() {
            if store.dirty && now.saturating_sub(store.last_flush) >= every && writer.queue(name, store) {
                store.last_flush = now;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::{SongTags, TIME_GRAIN};

    fn read(modified: Option<SystemTime>, read_at: SystemTime) -> SongTags {
        SongTags { size: 1, modified, read_at, tags: Err("not read".into()) }
    }

    #[test]
    fn a_read_stands_a_grain_after_the_files_time() {
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        assert!(read(Some(t), t + TIME_GRAIN).settled());
        assert!(read(Some(t), t + Duration::from_secs(3600)).settled());
        assert!(!read(Some(t), t + TIME_GRAIN - Duration::from_millis(1)).settled());
        assert!(!read(Some(t), t).settled());
        assert!(!read(Some(t + Duration::from_secs(1)), t).settled());
        assert!(!read(None, t + Duration::from_secs(3600)).settled());
    }
}
