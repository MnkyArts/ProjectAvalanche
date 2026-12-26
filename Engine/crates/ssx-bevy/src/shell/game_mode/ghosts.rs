use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use bevy::prelude::{error, info, warn};
use ssx_assets::career::save::SaveSchema;
use ssx_assets::career::save::ghosts::OwnGhosts;
use ssx_assets::career::save::ghosts::added::{self as added_file, AddedGhosts};
use ssx_assets::ghosts::GhostReplay;
use ssx_content::ContentId;
use ssx_files::newer::Syntax;
use ssx_files::writer::{Asked, Writer};
use ssx_formats::ghost::GhostFile;
use ssx_formats::save::ghosts as group;
use ssx_ui::game::fe::saveload::GhostsRead;

// PORT(choice): the ghosts are the file `ssxvghosts` beside a profile file named `ssxvprofile` (a profile's
// `Profiles/<id>/ssxvprofile`), else `<profile file name>.ghosts` beside it, so two profiles in one folder never share
// one; the console keeps the group `ssxvghosts` (vtable 0x8203699C, `SaveLoadManager` 0x8244DCC8) as a content package
// of the signed-in profile, beside its `ssxvprofile`.
pub(super) fn ghosts_path(save: &Path) -> PathBuf {
    let name = save.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    if name == "ssxvprofile" {
        return save.with_file_name("ssxvghosts");
    }
    let mut name = name;
    name.push(".ghosts");
    save.with_file_name(name)
}

fn added_path(ghosts: &Path) -> PathBuf {
    let name = ghosts.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let save = match name {
        "ssxvghosts" => ghosts.with_file_name("ssxvprofile"),
        _ => match name.strip_suffix(".ghosts") {
            Some(stem) if !stem.is_empty() => ghosts.with_file_name(stem),
            _ => ghosts.to_path_buf(),
        },
    };
    added_file::ghosts_path(&save)
}

pub struct GhostSave {
    path: PathBuf,
    bytes: Option<Arc<Vec<u8>>>,
    own: OwnGhosts,
    fresh: OwnGhosts,
    unread: Option<String>,
    aside: Arc<Mutex<Option<String>>>,
    // PORT(choice): the file is written on a thread of its own, the ghosts writer (the newest file asked for, each
    // after the one before), and the frames never wait for it: a kept run, the sign-in's new group and a launch's
    // slot load go on from the bytes in memory, which are the file once the writer is done; a "Retry" reads the disk
    // only while the writer is idle. Before (main 407047ec) each of them joined the write in flight on the frame's
    // thread (its sync waited 10–20 s under another program's 3 GB write, btrfs). The console's save task writes the
    // group's regions through the save library over frames (0x82541188 → 0x825574F0), the "Saving" icon up meanwhile;
    // the port's save library asks for the write the same way (`write_pending`) and waits for its end.
    writer: Writer<WriteJob>,
    pending: Option<(Arc<Vec<u8>>, &'static str)>,
    tickets: u64,
    finished: Arc<Mutex<(u64, bool)>>,
    asked: u64,
    added: AddedSave,
}

struct AddedSave {
    path: PathBuf,
    bytes: Option<Arc<Vec<u8>>>,
    own: AddedGhosts,
    unread: Option<String>,
    aside: Arc<Mutex<Option<String>>>,
    writer: Writer<WriteJob>,
    pending: Option<(Arc<Vec<u8>>, &'static str)>,
    asked: u64,
    finished: Arc<Mutex<(u64, bool)>>,
}

struct WriteJob {
    why: &'static str,
    path: PathBuf,
    bytes: Arc<Vec<u8>>,
    asked: Instant,
    ticket: u64,
}

pub(super) enum SlotLoad {
    Loaded(GhostReplay),
    Missing,
    Damaged(String),
    Refused(String),
}

fn read(path: &Path, schema: &SaveSchema) -> Result<Option<(Vec<u8>, OwnGhosts)>> {
    let file = match ssx_files::open_plain(path) {
        Ok(Some(f)) => f,
        Ok(None) => bail!("{} is not a plain file", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let len = file.metadata().with_context(|| format!("reading {}", path.display()))?.len();
    if len > group::MAX_FILE_LEN as u64 {
        bail!("{len} bytes, longer than the group's {}", group::MAX_FILE_LEN);
    }
    let mut bytes = Vec::new();
    file.take(group::MAX_FILE_LEN as u64 + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("reading {}", path.display()))?;
    if bytes.len() > group::MAX_FILE_LEN {
        bail!("longer than the group's {} bytes", group::MAX_FILE_LEN);
    }
    Ok(Some(parse(bytes, schema)?))
}

fn parse(bytes: Vec<u8>, schema: &SaveSchema) -> Result<(Vec<u8>, OwnGhosts)> {
    group::check_header(&bytes)?;
    group::check_len(bytes.len())?;
    let at = group::common_offset();
    let chunk = group::CommonChunk::from_region(&bytes[at..at + group::COMMON_REGION_SIZE])?;
    let own = OwnGhosts::from_chunk(&chunk, schema)?;
    Ok((bytes, own))
}

fn read_added(path: &Path) -> Result<Option<(Vec<u8>, AddedGhosts)>> {
    let file = match ssx_files::open_plain(path) {
        Ok(Some(f)) => f,
        Ok(None) => bail!("{} is not a plain file", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let cap = added_file::MAX_FILE_LEN as u64;
    let len = file.metadata().with_context(|| format!("reading {}", path.display()))?.len();
    if len > cap {
        bail!("{len} bytes, longer than the {cap} of a full table");
    }
    let mut bytes = Vec::new();
    file.take(cap + 1).read_to_end(&mut bytes).with_context(|| format!("reading {}", path.display()))?;
    let own = AddedGhosts::parse(&bytes)?;
    Ok(Some((bytes, own)))
}

impl AddedSave {
    fn load(path: PathBuf) -> Result<(Self, Option<String>)> {
        let aside = Arc::new(Mutex::new(None));
        let shared = Arc::clone(&aside);
        let finished = Arc::new(Mutex::new((0, true)));
        let ended = Arc::clone(&finished);
        let writer = Writer::start("mod-ghosts-save", move |job: WriteJob| {
            let ticket = job.ticket;
            let ok = write_job(job, &shared);
            *ended.lock().unwrap_or_else(PoisonError::into_inner) = (ticket, ok);
        })
        .context("the added events' ghosts writer (a thread) could not start")?;
        let (bytes, own, unread, note) = match read_added(&path) {
            Ok(None) => (None, AddedGhosts::default(), None, None),
            Ok(Some((bytes, own))) => {
                let refused: Vec<&str> = own.refused().collect();
                let mut note = format!(
                    "ghosts: loaded {} ({} bytes, own ghosts of {} added events)",
                    path.display(),
                    bytes.len(),
                    own.len()
                );
                if let Some(first) = refused.first() {
                    note.push_str(&format!("; {} rows refused and kept as read (first: {first})", refused.len()));
                }
                (Some(Arc::new(bytes)), own, None, Some(note))
            }
            Err(e) => {
                let why = format!("{e:#}");
                let note = format!(
                    "ghosts: ERROR {} is not an added events' ghosts file the game can read ({why}): no added event's \
                     ghost is shown, and the file is kept aside before the next write",
                    path.display()
                );
                (None, AddedGhosts::default(), Some(why), Some(note))
            }
        };
        let save = AddedSave { path, bytes, own, unread, aside, writer, pending: None, asked: 0, finished };
        Ok((save, note))
    }

    fn load_slot(&mut self, id: &ContentId, slot: usize) -> SlotLoad {
        if let Some(why) = &self.unread {
            return SlotLoad::Refused(format!("{}: {why}", self.path.display()));
        }
        let Some(bytes) = self.bytes.clone() else { return SlotLoad::Missing };
        match AddedGhosts::parse(&bytes) {
            Ok(own) => self.own = own,
            Err(e) => return SlotLoad::Refused(format!("{}: {e:#}", self.path.display())),
        }
        let Some(container) = self.own.container(id, slot) else {
            return SlotLoad::Refused(format!("{id}: slot {slot} of {} holds no ghost of it", self.path.display()));
        };
        match ssx_formats::ghost::read_any(container)
            .map_err(anyhow::Error::from)
            .and_then(|f| GhostReplay::from_file(slot as u32, &f))
        {
            Ok(replay) => SlotLoad::Loaded(replay),
            Err(e) => SlotLoad::Refused(format!("{id}: slot {slot}: {e:#}")),
        }
    }

    fn keep(&mut self, id: &ContentId, score: u32, file: &GhostFile) -> Result<Option<usize>> {
        let container = ssx_formats::ghost::compress(&file.write()?)?;
        let mut own = self.own.clone();
        let slot = own.keep(id, score, container)?;
        let bytes = Arc::new(own.write());
        self.pending = Some((Arc::clone(&bytes), "an added event's kept run"));
        self.bytes = Some(bytes);
        self.own = own;
        Ok(slot)
    }

    fn write_pending(&mut self, ticket: u64) -> bool {
        let Some((bytes, why)) = self.pending.take() else { return false };
        if let Some(unread) = self.unread.take() {
            *self.aside.lock().unwrap_or_else(PoisonError::into_inner) = Some(unread);
        }
        let job = WriteJob { why, path: self.path.clone(), bytes, asked: Instant::now(), ticket };
        match self.writer.ask(job) {
            Asked::Queued => {}
            Asked::Replaced(old) => {
                info!("ghosts ({}): not written, the newer file ({why}) holds every ghost", old.why)
            }
            Asked::Ended(_) => error!("ghosts ({why}): not written: the added events' ghosts writer has stopped"),
        }
        self.asked = ticket;
        true
    }
}

fn ended(asked: u64, finished: &Mutex<(u64, bool)>, ticket: u64) -> Option<bool> {
    if asked < ticket {
        return Some(true);
    }
    let (done, ok) = *finished.lock().unwrap_or_else(PoisonError::into_inner);
    (done >= ticket).then_some(ok)
}

impl GhostSave {
    pub(super) fn load(path: PathBuf, schema: &SaveSchema) -> Result<(Self, String)> {
        Self::load_with(path, schema, write_job)
    }

    fn load_with(
        path: PathBuf,
        schema: &SaveSchema,
        mut write: impl FnMut(WriteJob, &Mutex<Option<String>>) -> bool + Send + 'static,
    ) -> Result<(Self, String)> {
        let fresh = OwnGhosts::fresh(schema)?;
        let aside = Arc::new(Mutex::new(None));
        let shared = Arc::clone(&aside);
        let finished = Arc::new(Mutex::new((0, true)));
        let ended = Arc::clone(&finished);
        let writer = Writer::start("ghosts-save", move |job: WriteJob| {
            let ticket = job.ticket;
            let ok = write(job, &shared);
            *ended.lock().unwrap_or_else(PoisonError::into_inner) = (ticket, ok);
        })
        .context("the ghosts' writer (a thread) could not start")?;
        let (added, added_note) = AddedSave::load(added_path(&path))?;
        let save = |bytes: Option<Vec<u8>>, own, unread| GhostSave {
            path: path.clone(),
            bytes: bytes.map(Arc::new),
            own,
            fresh: fresh.clone(),
            unread,
            aside,
            writer,
            pending: None,
            tickets: 0,
            finished,
            asked: 0,
            added,
        };
        let (save, note) = match read(&path, schema) {
            Ok(None) => {
                let note = format!("ghosts: {} does not exist: no own ghost kept yet", path.display());
                (save(None, fresh.clone(), None), note)
            }
            Ok(Some((bytes, own))) => {
                let slots = group::check_len(bytes.len())?;
                let drops = own.slots().iter().filter(|&&k| k != 0).collect::<std::collections::BTreeSet<_>>().len();
                let note = format!(
                    "ghosts: loaded {} ({} bytes, {slots} slot regions, own ghosts of {drops} drops)",
                    path.display(),
                    bytes.len()
                );
                (save(Some(bytes), own, None), note)
            }
            Err(e) => {
                let why = format!("{e:#}");
                let note = format!(
                    "ghosts: ERROR {} is not a ghosts file the game can read ({why}): the sign-in's load shows dialog \
                     0xB",
                    path.display()
                );
                (save(None, fresh.clone(), Some(why)), note)
            }
        };
        let note = match added_note {
            Some(a) => format!("{note}\n{a}"),
            None => note,
        };
        Ok((save, note))
    }

    pub(super) fn read_state(&self) -> GhostsRead {
        match (&self.unread, &self.bytes) {
            (Some(_), _) => GhostsRead::Corrupt,
            (None, None) => GhostsRead::Missing,
            (None, Some(_)) => GhostsRead::Loaded,
        }
    }

    pub(super) fn reread(&mut self, schema: &SaveSchema, sign_in: bool) -> GhostsRead {
        let found = match (self.writer.writing(), &self.bytes) {
            (true, Some(b)) => parse(b.as_ref().clone(), schema).map(Some),
            _ => read(&self.path, schema),
        };
        match found {
            Ok(None) => (self.bytes, self.unread) = (None, None),
            Ok(Some((bytes, own))) => {
                (self.bytes, self.unread) = (Some(Arc::new(bytes)), None);
                if sign_in {
                    self.own = own;
                }
            }
            Err(e) => {
                warn!("ghosts: {} still fails the group's checks: {e:#}", self.path.display());
                (self.bytes, self.unread) = (None, Some(format!("{e:#}")));
            }
        }
        self.read_state()
    }

    pub(super) fn not_loaded(&mut self) {
        self.own = self.fresh.clone();
    }

    pub(super) fn writing(&self) -> bool {
        self.writer.writing() || self.added.writer.writing()
    }

    pub(super) fn settle(&self) {
        self.writer.settle();
        self.added.writer.settle();
    }

    pub(super) fn own_slot(&self, drop: u32, profile_best: u32, added: Option<&ContentId>) -> Option<usize> {
        match added {
            Some(id) => self.added.own.own_slot(id, profile_best),
            None => self.own.own_slot(drop, profile_best),
        }
    }

    pub(super) fn load_slot(&mut self, slot: usize, schema: &SaveSchema, added: Option<&ContentId>) -> SlotLoad {
        if let Some(id) = added {
            return self.added.load_slot(id, slot);
        }
        if let Some(why) = &self.unread {
            return SlotLoad::Damaged(why.clone());
        }
        let Some(bytes) = self.bytes.clone() else { return SlotLoad::Missing };
        let c = group::common_offset();
        let common = bytes
            .get(c..c + group::COMMON_REGION_SIZE)
            .context("the common region is past the file's end")
            .and_then(|r| Ok(group::CommonChunk::from_region(r)?))
            .and_then(|chunk| OwnGhosts::from_chunk(&chunk, schema));
        match common {
            Ok(own) => self.own = own,
            Err(e) => return SlotLoad::Damaged(format!("{e:#}")),
        }
        let at = group::slot_offset(slot);
        let Some(region) = bytes.get(at..at + group::SLOT_REGION_SIZE) else {
            return SlotLoad::Damaged(format!("slot {slot}'s region is past the file's end"));
        };
        let container = match group::slot_container(region) {
            Ok(c) => c,
            Err(e) => return SlotLoad::Damaged(format!("slot {slot}: {e:#}")),
        };
        // PORT(choice): a slot's region that passes the group's check is still read as hostile input: its `GCMP` is
        // inflated within the replay buffer, the image parsed whole and its values checked as every replay's
        // (`GhostReplay::from_file`: finite times from 0, finite positions and trajectories within 2^18 m), and a ghost
        // that fails is not drawn (logged); the console's ghost cache takes the container as it is (0x8253FB78 →
        // `GhostManager_AddGhostReplay`).
        match ssx_formats::ghost::read_any(container)
            .map_err(anyhow::Error::from)
            .and_then(|f| GhostReplay::from_file(slot as u32, &f))
        {
            Ok(replay) => SlotLoad::Loaded(replay),
            Err(e) => SlotLoad::Refused(format!("slot {slot}: {e:#}")),
        }
    }

    pub(super) fn keep(
        &mut self,
        drop: u32,
        score: u32,
        file: &GhostFile,
        added: Option<&ContentId>,
        new_slot: bool,
    ) -> Result<Option<usize>> {
        if let Some(id) = added {
            // PORT(choice): an added event's repost keeps its ghost as a first keep does (the row's slot, else a free
            // one): the added events' file has no slot table of its own, a row's slot is free once no row names it, so
            // the console's leaked slot (0x824BFD68 marks a new one, the old keeps the drop's key) cannot exist there.
            // The console's events are the disc's alone.
            return self.added.keep(id, score, file);
        }
        let mut own = self.own.clone();
        let slot = if new_slot { own.keep_again(drop, score)? } else { own.keep(drop, score)? };
        let region = match slot {
            Some(_) => Some(group::slot_region(&ssx_formats::ghost::compress(&file.write()?)?)?),
            None => None,
        };
        let common = own.to_chunk().region()?;
        let mut bytes = match &self.bytes {
            Some(b) => b.as_ref().clone(),
            None => {
                let mut b = group::header_bytes().to_vec();
                b.resize(group::slot_offset(0), 0);
                b
            }
        };
        if let (Some(slot), Some(region)) = (slot, region) {
            let at = group::slot_offset(slot);
            if bytes.len() < at + group::SLOT_REGION_SIZE {
                bytes.resize(at + group::SLOT_REGION_SIZE, 0);
            }
            bytes[at..at + group::SLOT_REGION_SIZE].copy_from_slice(&region);
        }
        let c = group::common_offset();
        bytes[c..c + group::COMMON_REGION_SIZE].copy_from_slice(&common);
        self.write(bytes, "a kept run");
        self.own = own;
        Ok(slot)
    }

    pub(super) fn keep_in_memory(
        &mut self,
        drop: u32,
        score: u32,
        added: Option<&ContentId>,
        new_slot: bool,
    ) -> Result<Option<usize>> {
        if let Some(id) = added {
            return self.added.own.keep_in_memory(id, score);
        }
        let mut own = self.own.clone();
        let slot = if new_slot { own.keep_again(drop, score)? } else { own.keep(drop, score)? };
        self.own = own;
        Ok(slot)
    }

    pub(super) fn write_new(&mut self) -> Result<()> {
        let mut bytes = group::header_bytes().to_vec();
        bytes.extend_from_slice(&self.own.to_chunk().region()?);
        self.write(bytes, "the sign-in's new group");
        Ok(())
    }

    fn write(&mut self, bytes: Vec<u8>, why: &'static str) {
        let bytes = Arc::new(bytes);
        self.pending = Some((Arc::clone(&bytes), why));
        self.bytes = Some(bytes);
    }

    pub(super) fn write_pending(&mut self) -> Option<u64> {
        if self.pending.is_none() && self.added.pending.is_none() {
            return None;
        }
        self.tickets += 1;
        if let Some((bytes, why)) = self.pending.take() {
            if let Some(unread) = self.unread.take() {
                *self.aside.lock().unwrap_or_else(PoisonError::into_inner) = Some(unread);
            }
            let job = WriteJob { why, path: self.path.clone(), bytes, asked: Instant::now(), ticket: self.tickets };
            match self.writer.ask(job) {
                Asked::Queued => {}
                Asked::Replaced(old) => {
                    info!("ghosts ({}): not written, the newer file ({why}) holds every ghost", old.why)
                }
                Asked::Ended(_) => error!("ghosts ({why}): not written: the ghosts' writer has stopped"),
            }
            self.asked = self.tickets;
        }
        self.added.write_pending(self.tickets);
        Some(self.tickets)
    }

    pub(super) fn outcome(&self, ticket: u64) -> Option<bool> {
        let console = ended(self.asked, &self.finished, ticket)?;
        Some(ended(self.added.asked, &self.added.finished, ticket)? && console)
    }
}

impl Drop for GhostSave {
    fn drop(&mut self) {
        if !self.writer.finish() {
            error!("ghosts: the ghosts' writer stopped with a panic");
        }
        if !self.added.writer.finish() {
            error!("ghosts: the added events' ghosts writer stopped with a panic");
        }
    }
}

fn write_job(job: WriteJob, aside: &Mutex<Option<String>>) -> bool {
    let started = Instant::now();
    let r = write_file(&job, aside);
    match &r {
        Ok(()) => info!(
            "ghosts: wrote {} ({} bytes, {}) in {} ms on the ghosts' writer ({} ms after it was asked for)",
            job.path.display(),
            job.bytes.len(),
            job.why,
            started.elapsed().as_millis(),
            job.asked.elapsed().as_millis(),
        ),
        Err(e) => error!("ghosts ({}): writing {} failed — {e:#}", job.why, job.path.display()),
    }
    r.is_ok()
}

fn write_file(job: &WriteJob, aside: &Mutex<Option<String>>) -> Result<()> {
    Syntax::Binary(added_file::MAGIC)
        .check_file(&job.path, i64::from(added_file::VERSION))
        .with_context(|| job.path.display().to_string())?;
    let unread = aside.lock().unwrap_or_else(PoisonError::into_inner).take();
    // PORT(choice): a file that failed the group's checks is kept as `<file>.unread<n>` (never written over) before
    // the new one is written; the console's save writes the group's file again in its place (the failed load's
    // 0x8316D968 left the group's record without a file name and +0xAA = 1).
    if let Some(why) = unread
        && job.path.exists()
    {
        let names = (1..100).map(|n| {
            let mut name = job.path.as_os_str().to_os_string();
            name.push(format!(".unread{n}"));
            PathBuf::from(name)
        });
        let moved = ssx_files::move_aside(&job.path, names).map_err(anyhow::Error::from).and_then(|a| {
            a.with_context(|| format!("{}: a hundred unread ghosts files are kept already", job.path.display()))
        });
        match moved {
            Ok(a) => warn!("ghosts: {} ({why}) is kept as {}", job.path.display(), a.display()),
            Err(e) => {
                *aside.lock().unwrap_or_else(PoisonError::into_inner) = Some(why);
                return Err(e);
            }
        }
    }
    // PORT(choice): the whole file is written anew (`ssx_files::replace`: a temporary file synced, then renamed over
    // it), so an interrupted write leaves the last file whole; the console's save task (0x82541188 → 0x825574F0) has
    // the save library write the slot's region and the common region into the group's content package.
    if let Some(dir) = job.path.parent().filter(|d| !d.as_os_str().is_empty()) {
        ssx_files::create_dir_all(dir)?;
    }
    ssx_files::replace(&job.path, &job.bytes, &ssx_files::Options::new())?;
    Ok(())
}

#[cfg(test)]
mod tests;
