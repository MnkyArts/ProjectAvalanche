use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use bevy::prelude::{error, info, warn};
use ssx_assets::career::save::credits::{self, CreditsRecord, Entry};
use ssx_assets::career::save::packages::{self, PackageRecord};
use ssx_content::profile_state::ModState;
use ssx_files::writer::Asked;

pub(super) struct Job {
    pub(super) why: String,
    pub(super) path: PathBuf,
    pub(super) bytes: Vec<u8>,
    pub(super) state: ModState,
    pub(super) released: std::collections::BTreeSet<ssx_content::hash::ContentHash>,
    pub(super) summary: String,
    pub(super) asked: Instant,
    pub(super) made: Duration,
    pub(super) ticket: u64,
    pub(super) packages: Packages,
    pub(super) credits: Entry,
}

#[derive(Default)]
pub(super) struct Packages {
    pub(super) record: PackageRecord,
    pub(super) wrote: bool,
}

pub(super) struct StateJob {
    pub(super) why: String,
    pub(super) path: PathBuf,
    pub(super) state: ModState,
}

pub(super) enum Work {
    Save(Job),
    State(StateJob),
}

pub(super) type Writer = ssx_files::writer::Writer<Work>;

#[derive(Default)]
pub(super) struct Asides {
    pub(super) state_unread: Mutex<Option<String>>,
    pub(super) damaged: AtomicBool,
    pub(super) finished: Mutex<(u64, bool)>,
    pub(super) record_unread: AtomicBool,
    pub(super) kept: AtomicBool,
    pub(super) credits: Mutex<CreditsState>,
}

#[derive(Default)]
pub(super) struct CreditsState {
    pub(super) on_disk: Option<Entry>,
    pub(super) kept: Option<Entry>,
    pub(super) unread: bool,
}

pub(super) fn start(asides: Arc<Asides>) -> std::io::Result<Writer> {
    Writer::start("profile-save", move |work| match work {
        Work::Save(job) => write_job(job, &asides),
        Work::State(job) => write_state_job(job, &asides),
    })
}

pub(super) fn ask(writer: &Writer, job: Job) {
    let why = job.why.clone();
    match writer.ask(Work::Save(job)) {
        Asked::Queued | Asked::Replaced(Work::State(_)) => {}
        Asked::Replaced(Work::Save(old)) => {
            info!("save ({}): not written, the newer save ({why}) holds the whole profile", old.why)
        }
        Asked::Ended(_) => error!("save ({why}) not written: the save writer has stopped"),
    }
}

pub(super) fn ask_state(writer: &Writer, job: StateJob) {
    let state = job.state.clone();
    match writer.ask(Work::State(job)) {
        Asked::Queued | Asked::Replaced(Work::State(_)) => {}
        Asked::Replaced(Work::Save(mut save)) => {
            save.state = state;
            let why = save.why.clone();
            match writer.ask(Work::Save(save)) {
                Asked::Queued | Asked::Replaced(_) => {}
                Asked::Ended(_) => error!("save ({why}) not written: the save writer has stopped"),
            }
        }
        Asked::Ended(_) => error!("save (the mod state alone) not written: the save writer has stopped"),
    }
}

pub(super) fn write_job(job: Job, asides: &Asides) {
    let started = Instant::now();
    let r = (|| -> Result<()> {
        // PORT(choice): a profile file the reader would refuse (`ssx_formats::save::split`: a buffer longer than the
        // group's 0x57800 bytes, which only a tail kept from a foreign file behind grown chunks makes) is not written,
        // and the file on disk stays as it was, the log saying why. The console cannot make one: its save stream drops
        // a write that would pass the group's end (0x82558550; the stream 0x825584D0, end = start + 0x57800).
        ssx_formats::save::split(&job.bytes).with_context(|| {
            format!("the profile file ({} bytes) would not read back; not written", job.bytes.len())
        })?;
        not_newer(&job.path)?;
        if asides.damaged.load(Ordering::Acquire) {
            keep_damaged_aside(&job.path, &asides.state_unread)?;
            asides.damaged.store(false, Ordering::Release);
            asides.credits.lock().unwrap_or_else(PoisonError::into_inner).on_disk = None;
        }
        if let Some(dir) = job.path.parent().filter(|d| !d.as_os_str().is_empty()) {
            ssx_files::create_dir_all(dir)?;
        }
        if job.packages.wrote && !asides.kept.load(Ordering::Acquire) {
            if let Some(keep) = packages::keep_aside(&job.path)? {
                info!("save: kept as {} before a package's write is saved", keep.display());
                let mut c = asides.credits.lock().unwrap_or_else(PoisonError::into_inner);
                c.kept = c.on_disk;
            }
            asides.kept.store(true, Ordering::Release);
        }
        write_credits(&job, asides)?;
        ssx_files::replace(&job.path, &job.bytes, &ssx_files::Options::new())?;
        asides.credits.lock().unwrap_or_else(PoisonError::into_inner).on_disk = Some(job.credits);
        write_mod_state(&job.path, &job.state, &asides.state_unread)?;
        let folder = ssx_content::item::copies::folder_of(&job.path);
        let removed = ssx_content::item::copies::prune(&folder, &job.released, &job.state);
        if !removed.is_empty() {
            info!(
                "save: {} run-time item texture copies no item names removed from {}",
                removed.len(),
                folder.display()
            );
        }
        let unread = asides.record_unread.load(Ordering::Acquire);
        if let Some(aside) = packages::write_record(&job.path, &job.packages.record, unread)? {
            warn!("save: the unreadable packages' record is kept as {}", aside.display());
        }
        asides.record_unread.store(false, Ordering::Release);
        Ok(())
    })();
    *asides.finished.lock().unwrap_or_else(PoisonError::into_inner) = (job.ticket, r.is_ok());
    match r {
        Ok(()) => info!(
            "save ({}): {} ({} bytes): {}; made in {} ms, written in {} ms on the save writer ({} ms after the save \
             was asked for)",
            job.why,
            job.path.display(),
            job.bytes.len(),
            job.summary,
            job.made.as_millis(),
            started.elapsed().as_millis(),
            job.asked.elapsed().as_millis(),
        ),
        Err(e) => error!("save ({}) failed: {} — {e:#}", job.why, job.path.display()),
    }
}

fn write_credits(job: &Job, asides: &Asides) -> Result<()> {
    let (on_disk, kept, unread) = {
        let c = asides.credits.lock().unwrap_or_else(PoisonError::into_inner);
        (c.on_disk, c.kept, c.unread)
    };
    if !credits::needed(&job.path, &job.credits, on_disk.as_ref(), kept.as_ref()) {
        return Ok(());
    }
    let record = CreditsRecord::for_write(job.credits, on_disk, kept);
    if let Some(aside) = credits::write_record(&job.path, &record, unread)? {
        warn!("save: the unreadable credits record is kept as {}", aside.display());
    }
    asides.credits.lock().unwrap_or_else(PoisonError::into_inner).unread = false;
    Ok(())
}

fn not_newer(save: &Path) -> Result<()> {
    ssx_assets::profiles::newer::check(save).map_err(anyhow::Error::from)
}

pub(super) fn write_state_job(job: StateJob, asides: &Asides) {
    let started = Instant::now();
    if asides.damaged.load(Ordering::Acquire) {
        info!(
            "save ({}): the mod state beside {} waits for the profile's save (the damaged file is kept aside first)",
            job.why,
            job.path.display()
        );
        return;
    }
    let r = (|| -> Result<()> {
        not_newer(&job.path)?;
        if let Some(dir) = job.path.parent().filter(|d| !d.as_os_str().is_empty()) {
            ssx_files::create_dir_all(dir)?;
        }
        write_mod_state(&job.path, &job.state, &asides.state_unread)
    })();
    let n = job.state.entries.len();
    match r {
        Ok(()) => info!(
            "save ({}): the mod state beside {} ({n} entr{}) written in {} ms; the profile's file waits for its next save",
            job.why,
            job.path.display(),
            if n == 1 { "y" } else { "ies" },
            started.elapsed().as_millis()
        ),
        Err(e) => error!("save ({}) failed: the mod state beside {} — {e:#}", job.why, job.path.display()),
    }
}

fn keep_damaged_aside(path: &Path, unread: &Mutex<Option<String>>) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let names = (1..100).map(|n| path.with_extension(format!("damaged{n}")));
    let aside = ssx_files::move_aside(path, names)
        .map_err(|e| anyhow::anyhow!("the damaged {} could not be moved aside: {}", path.display(), e.io()))?
        .with_context(|| format!("a hundred damaged saves are kept already; {} stays", path.display()))?;
    info!("save: the damaged file is kept as {}", aside.display());
    let items = ssx_content::item::copies::folder_of(path);
    if items.is_dir() {
        let to = ssx_content::item::copies::folder_of(&aside);
        match ssx_files::rename_new(&items, &to) {
            Ok(()) => info!("save: the damaged profile's item textures are kept as {}", to.display()),
            Err(e) => error!("save: the damaged profile's item textures {} stay: {}", items.display(), e.io()),
        }
    }
    let state = ssx_content::profile_state::state_path(path);
    if !state.exists() {
        return Ok(());
    }
    let to = ssx_content::profile_state::state_path(&aside);
    let moved = ssx_files::rename_new(&state, &to).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => format!("{} exists", to.display()),
        _ => e.io().to_string(),
    });
    let mut unread = unread.lock().unwrap_or_else(PoisonError::into_inner);
    match moved {
        Ok(()) => {
            info!("save: the damaged profile's mod state is kept as {}", to.display());
            *unread = None;
        }
        Err(e) => {
            error!("save: the damaged profile's mod state {} could not be moved aside: {e}", state.display());
            *unread = Some("the damaged profile's".to_string());
        }
    }
    Ok(())
}

fn write_mod_state(save: &Path, state: &ModState, unread: &Mutex<Option<String>>) -> Result<()> {
    let path = ssx_content::profile_state::state_path(save);
    let why = unread.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(why) = why
        && path.exists()
    {
        let names = (1..100).map(|n| path.with_extension(format!("toml.unread{n}")));
        let moved = ssx_files::move_aside(&path, names).map_err(anyhow::Error::from).and_then(|aside| {
            aside.with_context(|| format!("{}: a hundred unread states are kept already", path.display()))
        });
        match moved {
            Ok(aside) => warn!("save: the mod state {} ({why}) is kept as {}", path.display(), aside.display()),
            Err(e) => {
                *unread.lock().unwrap_or_else(PoisonError::into_inner) = Some(why);
                return Err(e);
            }
        }
    }
    if state.is_empty() && !path.exists() {
        return Ok(());
    }
    state.write_file(&path).map_err(anyhow::Error::msg)
}

#[cfg(test)]
mod tests;
