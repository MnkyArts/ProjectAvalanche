use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use anyhow::Result;
use bevy::prelude::{error, info, warn};
use ssx_assets::career::save::achievements::{self, Unlocked};
use ssx_files::writer::Asked;

const MAX_REASONS_SHOWN: usize = 1024;

pub(super) struct Job {
    path: PathBuf,
    record: Unlocked,
}

// PORT(choice): the record is written on a thread of its own beside the profile's save writer, so a waiting save and a
// waiting record never take each other's place, and the frames never wait for the disk. The console's unlocks were
// XAM's (`XMsgStartIORequest`, app 0xFB, message 0xB0008, 0x8287CAE0), kept in the signed-in profile by the system.
pub(super) struct Record {
    writer: ssx_files::writer::Writer<Job>,
    loaded: Option<Unlocked>,
}

impl Record {
    pub(super) fn load(save: &Path, known: impl Fn(u16) -> bool) -> Result<(Self, String)> {
        let unread = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&unread);
        let writer = ssx_files::writer::Writer::start("achievements-save", move |job| write(job, &flag))?;
        let (loaded, note) = match Unlocked::read_file(save, known) {
            Ok(Some(r)) => {
                let note = format!("; achievements: {} unlocked (their record beside the save)", r.len());
                (r, note)
            }
            Ok(None) => (Unlocked::default(), String::new()),
            Err(e) => {
                unread.store(true, Ordering::Release);
                let shown = ssx_core::text::shown_max(&format!("{e:#}"), MAX_REASONS_SHOWN).to_string();
                let note = format!("; ERROR: the achievements are not read ({shown}); kept aside at the next write");
                (Unlocked::default(), note)
            }
        };
        Ok((Record { writer, loaded: Some(loaded) }, note))
    }

    pub(super) fn take_loaded(&mut self) -> Option<Unlocked> {
        self.loaded.take()
    }

    pub(super) fn write(&self, save: &Path, record: &Unlocked) {
        let job = Job { path: save.to_path_buf(), record: record.clone() };
        match self.writer.ask(job) {
            Asked::Queued | Asked::Replaced(_) => {}
            Asked::Ended(_) => error!("achievements: the record not written: its writer has stopped"),
        }
    }

    pub(super) fn writing(&self) -> bool {
        self.writer.writing()
    }

    pub(super) fn settle(&self) {
        self.writer.settle();
    }

    pub(super) fn finish(&mut self) -> bool {
        self.writer.finish()
    }
}

fn write(job: Job, unread: &AtomicBool) {
    let started = Instant::now();
    let r = (|| -> Result<Option<PathBuf>> {
        ssx_assets::profiles::newer::check(&job.path)?;
        if let Some(dir) = job.path.parent().filter(|d| !d.as_os_str().is_empty()) {
            ssx_files::create_dir_all(dir)?;
        }
        achievements::write_record(&job.path, &job.record, unread.load(Ordering::Acquire))
    })();
    let path = achievements::record_path(&job.path);
    match r {
        Ok(aside) => {
            unread.store(false, Ordering::Release);
            if let Some(aside) = aside {
                warn!("achievements: the unreadable record is kept as {}", aside.display());
            }
            info!(
                "achievements: {} ({} unlocked) written in {} ms",
                path.display(),
                job.record.len(),
                started.elapsed().as_millis()
            );
        }
        Err(e) => error!("achievements: {} not written — {e:#}", path.display()),
    }
}
