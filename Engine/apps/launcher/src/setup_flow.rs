use eframe::egui;

use crate::app::Launcher;
use crate::jobs::{self, Background, SetupEnd, SetupJob};
use crate::ui::Page;

pub fn gb(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / 1e9)
}

pub struct SetupProgress {
    pub fraction: f32,
    pub line: String,
}

impl Launcher {
    fn end_for_the_update(&mut self, ends: crate::updater::Ends) {
        use crate::updater::{Ends, start, words};
        self.settings_save.flush(&mut self.settings, &mut self.saved);
        self.show_after_the_update();
        let why = match ends {
            Ends::Exit => std::process::exit(0),
            Ends::Restart => start::restart(),
        };
        if let Some(updates) = &mut self.updates {
            updates.told = Some(words::not_restarted(why));
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        self.update.poll(ctx);
        if let Ok(layout) = ssx_core::layout::Layout::this()
            && self.setup_offer.poll(layout.root())
        {
            self.settings_save.flush(&mut self.settings, &mut self.saved);
            std::process::exit(0);
        }
        if self.setup_offer.progress().is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        #[cfg(ssx_update_test_server)]
        if self.host.script.is_empty()
            && self.host.scripted_done()
            && let Some(updates) = &mut self.updates
        {
            crate::updater::test_run::step(updates, ctx);
        }
        if let Some(ends) = self.updates.as_mut().and_then(|updates| updates.poll(ctx)) {
            self.end_for_the_update(ends);
        }
        if let Some(result) = self.checking.as_ref().and_then(Background::take) {
            self.checking = None;
            if result.is_ok()
                && self.auto_extract
                && self.job.is_none()
                && let Some(iso) = self.settings.iso.clone()
            {
                self.job = Some(SetupJob::start(ctx, iso, self.settings.game_data()));
            }
            self.check = Some(result);
        }
        if let Some(end) = self.job.as_ref().and_then(SetupJob::end) {
            self.job = None;
            self.setup_message = Some(match end {
                SetupEnd::Done(s) => {
                    self.data_changed();
                    self.go(Page::Play);
                    let failed = if s.failures.is_empty() {
                        String::new()
                    } else {
                        format!(", {} member(s) skipped (truncated on the disc itself)", s.failures.len())
                    };
                    (
                        true,
                        format!(
                            "Setup finished: {} archives read, {} files written, {} kept, {} repaired, {} movies \
                             copied{failed}.",
                            s.extracted.len(),
                            s.members_written,
                            s.members_kept + s.movies_kept,
                            s.members_replaced + s.movies_replaced,
                            s.movies_written
                        ),
                    )
                }
                SetupEnd::Cancelled => (false, "Setup cancelled. Start it again to resume where it stopped.".into()),
                SetupEnd::Failed(e) => (false, format!("Setup failed: {e}")),
            });
        }
        self.displays.poll();
        self.poll_data_place();
        if self.job.is_some() || self.checking.is_some() || crate::data_place::wants_frames(&self.data_place) {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    pub fn pick_iso(&mut self, ctx: &egui::Context) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Select the SSX (2012) Xbox 360 disc image")
            .add_filter("Disc image", &["iso", "ISO"])
            .add_filter("All files", &["*"]);
        if let Some(dir) = self.settings.iso.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.settings.iso = Some(path.clone());
            self.check = None;
            self.checking = Some(jobs::inspect(ctx, path));
        }
    }

    pub fn check_remembered_image(&mut self, ctx: &egui::Context) {
        if self.check.is_none()
            && self.checking.is_none()
            && self.job.is_none()
            && let Some(iso) = self.settings.iso.clone().filter(|p| p.is_file())
        {
            self.checking = Some(jobs::inspect(ctx, iso));
        }
    }

    pub fn start_setup(&mut self, ctx: &egui::Context) {
        if let Some(iso) = self.settings.iso.clone() {
            self.setup_message = None;
            self.job = Some(SetupJob::start(ctx, iso, self.settings.game_data()));
        }
    }

    pub fn setup_progress(&self) -> Option<SetupProgress> {
        let job = self.job.as_ref()?;
        let p = job.progress();
        let fraction = if p.bytes_total == 0 { 0.0 } else { p.bytes_done as f32 / p.bytes_total as f32 };
        let secs = job.started.elapsed().as_secs_f32().max(0.1);
        let rate = p.bytes_done as f32 / secs;
        let left = if rate > 0.0 { (p.bytes_total - p.bytes_done) as f32 / rate } else { 0.0 };
        let line = format!(
            "{} ({}/{})  ·  {} / {} files  ·  {} / {}  ·  {:.0} MB/s  ·  about {:.0} s left",
            p.archive,
            (p.archive_index + 1).min(p.archive_count.max(1)),
            p.archive_count,
            p.files_done,
            p.files_total,
            gb(p.bytes_done),
            gb(p.bytes_total),
            rate / 1e6,
            left
        );
        Some(SetupProgress { fraction, line })
    }
}
