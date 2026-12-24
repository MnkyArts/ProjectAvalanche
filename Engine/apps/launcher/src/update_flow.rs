use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui;
use ssx_assets::launcher_start::{self, Once};

use crate::app::Launcher;
use crate::update::{Release, Update};
use crate::updater::{Ended, Kind, Work};

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Offer { next: String, bytes: u64, kind: Kind, line: Option<String> },
    Getting { next: String, fraction: f32, received: u64, total: u64 },
    Paused { next: String, bytes: u64 },
    Ready { next: String },
    Installing { next: String, restarts: bool },
    Failed { next: Option<String>, bytes: Option<u64>, text: String, detail: Option<String> },
}

#[derive(Default)]
pub struct Flow {
    pub rate: Rate,
    tried: Option<String>,
    old_release: Option<Release>,
    old_installing: bool,
    pub stopping_server: bool,
    pub updated_from: Option<(String, bool)>,
    pub asked: bool,
}

impl Flow {
    pub fn ask_again(&mut self) {
        self.tried = None;
    }
}

#[derive(Default)]
pub struct Rate {
    samples: VecDeque<(Instant, u64)>,
}

// PORT(choice): the rate is what came in over the last 5 s (at least 1 s of samples before it is said), so a stall shows
// within seconds and a burst does not swing the time left; the times left are rounded up to 5 s under a minute, to whole
// minutes under 90 minutes, to hours above. The approved mockup shows "2.1 MB/s · about 40 s left" (app.js `STATES`).
// The console had no launcher.
const RATE_WINDOW: Duration = Duration::from_secs(5);
const RATE_FIRST: Duration = Duration::from_secs(1);

impl Rate {
    pub fn sample(&mut self, now: Instant, received: u64) {
        if self.samples.back().is_some_and(|(_, before)| received < *before) {
            self.samples.clear();
        }
        self.samples.push_back((now, received));
        while self.samples.len() > 2
            && self.samples.front().is_some_and(|(at, _)| now.duration_since(*at) > RATE_WINDOW)
        {
            self.samples.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn per_second(&self) -> Option<f64> {
        let ((t0, b0), (t1, b1)) = (self.samples.front()?, self.samples.back()?);
        let seconds = t1.duration_since(*t0);
        (seconds >= RATE_FIRST).then(|| b1.saturating_sub(*b0) as f64 / seconds.as_secs_f64())
    }
}

pub fn rate_line(per_second: Option<f64>, received: u64, total: u64) -> String {
    if total > 0 && received >= total {
        return "Checking and unpacking the files\u{2026}".to_owned();
    }
    match per_second {
        None => "Starting the download\u{2026}".to_owned(),
        Some(rate) if rate < 1.0 => "Waiting for data\u{2026}".to_owned(),
        Some(rate) => {
            let left = (total.saturating_sub(received) as f64 / rate).ceil();
            format!("{} \u{b7} about {} left", speed(rate), time_left(left))
        }
    }
}

fn speed(bytes_per_second: f64) -> String {
    match bytes_per_second >= 1e6 {
        true => format!("{:.1} MB/s", bytes_per_second / 1e6),
        false => format!("{:.0} kB/s", (bytes_per_second / 1e3).max(1.0)),
    }
}

fn time_left(seconds: f64) -> String {
    if seconds < 60.0 {
        format!("{:.0} s", ((seconds / 5.0).ceil() * 5.0).max(5.0))
    } else if seconds < 90.0 * 60.0 {
        format!("{:.0} min", (seconds / 60.0).ceil())
    } else {
        format!("{:.0} h", (seconds / 3600.0).ceil())
    }
}

fn v(version: impl std::fmt::Display) -> String {
    format!("v{version}")
}

fn b(id: &ssx_update::types::BuildId) -> String {
    format!("v{}", crate::ui::play_state::build_label(&id.version.to_string(), Some(id.build)))
}

impl Launcher {
    pub fn update_phase(&self) -> Option<Phase> {
        match &self.updates {
            Some(updates) => {
                if let (Work::Installing(_), Some(i)) = (&updates.work, &updates.installing) {
                    return Some(Phase::Installing { next: b(&i.id), restarts: i.restarts });
                }
                if let (Work::Preparing { step, .. }, Some(reached)) = (&updates.work, updates.reached()) {
                    let total = reached.download;
                    let received = reached.received.min(total);
                    return Some(Phase::Getting { next: b(&step.id()), fraction: reached.fraction, received, total });
                }
                if let Some(change) = &updates.ready {
                    return Some(Phase::Ready { next: b(&change.after.id) });
                }
                let step = updates.looked.as_ref().and_then(|l| l.step.clone());
                match &updates.ended {
                    Some(Ended::Failed(told)) => {
                        return Some(Phase::Failed {
                            next: step.as_ref().map(|s| b(&s.id())),
                            bytes: step.as_ref().map(|s| s.download),
                            text: told.text.clone(),
                            detail: told.detail.clone(),
                        });
                    }
                    Some(Ended::Paused) => {
                        if let Some(step) = &step {
                            return Some(Phase::Paused { next: b(&step.id()), bytes: step.download });
                        }
                    }
                    None => {}
                }
                let step = step.filter(|s| s.offered())?;
                let line = (step.kind != Kind::Update).then(|| crate::updater::words::step(&step));
                Some(Phase::Offer { next: b(&step.id()), bytes: step.download, kind: step.kind, line })
            }
            None => match &self.update {
                Update::Available(r) if r.reinstall.is_empty() && !crate::update::managed_by_recomplauncher() => {
                    Some(Phase::Offer { next: v(&r.version), bytes: r.asset.size, kind: Kind::Update, line: None })
                }
                Update::Downloading { release, progress, .. } => {
                    let p = progress.lock().map(|p| p.clone()).unwrap_or_default();
                    let total = release.asset.size;
                    let received = (f64::from(p.fraction.clamp(0.0, 1.0)) * total as f64) as u64;
                    Some(Phase::Getting { next: v(&release.version), fraction: p.fraction, received, total })
                }
                Update::Ready(staged) if self.flow.old_installing => {
                    Some(Phase::Installing { next: v(&staged.release.version), restarts: true })
                }
                Update::Ready(staged) => Some(Phase::Ready { next: v(&staged.release.version) }),
                Update::Failed(e) => self.flow.old_release.as_ref().map(|r| Phase::Failed {
                    next: Some(v(&r.version)),
                    bytes: Some(r.asset.size),
                    text: e.clone(),
                    detail: None,
                }),
                _ => None,
            },
        }
    }

    pub fn update_flow(&mut self, ctx: &egui::Context) {
        match self.update_phase() {
            Some(Phase::Getting { received, .. }) => self.flow.rate.sample(Instant::now(), received),
            _ => self.flow.rate.clear(),
        }
        if matches!(self.update, Update::Idle | Update::UpToDate | Update::Checking(_)) {
            self.flow.old_release = None;
        }
        if self.redesign.forced.is_some() {
            return;
        }
        if self.flow.stopping_server && !self.host.server_running() && !self.host.busy() {
            self.flow.stopping_server = false;
        }
        self.asked_update(ctx);
        let waits = self.restart_blocker().is_some();
        if let Some(updates) = &mut self.updates {
            #[cfg(ssx_update_test_server)]
            if crate::updater::test_run::waits() {
                return;
            }
            let Some(change) = &updates.ready else { return };
            let id = change.after.id.to_string();
            if waits || !matches!(updates.work, Work::Rest) || self.flow.tried.as_deref() == Some(id.as_str()) {
                return;
            }
            self.flow.tried = Some(id);
            self.settings_save.flush(&mut self.settings, &mut self.saved);
            updates.install(ctx);
            return;
        }
        let Update::Ready(staged) = &self.update else {
            self.flow.old_installing = false;
            return;
        };
        let version = staged.release.version.to_string();
        if waits || self.flow.tried.as_deref() == Some(version.as_str()) {
            self.flow.old_installing = false;
            return;
        }
        if !self.flow.old_installing {
            self.flow.old_installing = true;
            ctx.request_repaint();
            return;
        }
        self.flow.tried = Some(version);
        self.flow.old_installing = false;
        self.settings_save.flush(&mut self.settings, &mut self.saved);
        self.show_after_the_update();
        if let Err(e) = self.update.apply() {
            self.update = Update::Failed(e);
        }
    }

    fn asked_update(&mut self, ctx: &egui::Context) {
        let working = match &self.updates {
            Some(updates) => !matches!(updates.work, Work::Rest),
            None => matches!(self.update, Update::Checking(_)),
        };
        if !self.flow.asked || working {
            return;
        }
        self.flow.asked = false;
        match self.update_phase() {
            Some(Phase::Offer { .. }) => self.begin_update(ctx),
            Some(Phase::Getting { .. } | Phase::Ready { .. } | Phase::Installing { .. }) => {}
            _ => self.show_update(),
        }
    }

    pub fn back_from_the_game(&mut self, ctx: &egui::Context, once: Once) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.go(crate::ui::Page::Play);
        if once == Once::Update {
            self.flow.asked = true;
            self.flow.ask_again();
            match &mut self.updates {
                Some(updates) => {
                    updates.ended = None;
                    updates.look(ctx, crate::updater::Goal::News(None));
                }
                None => self.update = Update::start_check(ctx),
            }
        }
    }

    pub fn show_after_the_update(&self) {
        if self.settings.skip_launcher
            && let Err(e) = launcher_start::leave(&self.app_dir, Once::Show)
        {
            ssx_core::eprintln!("update: the launcher skips its window after it: {e}");
        }
    }

    pub fn begin_update(&mut self, ctx: &egui::Context) {
        if let Some(updates) = &mut self.updates {
            let step = updates.looked.as_ref().and_then(|l| l.step.clone());
            let paused = updates.ended == Some(Ended::Paused);
            match step {
                Some(step) if !paused && !crate::updater::words::warnings(&step).is_empty() => {
                    updates.confirm = Some(step);
                }
                Some(_) => updates.prepare(ctx),
                None => {}
            }
            return;
        }
        if let Update::Available(release) = &self.update {
            self.flow.old_release = Some(release.clone());
            if let Err(e) = self.update.download(ctx) {
                self.update = Update::Failed(e);
            }
        }
    }

    pub fn retry_update(&mut self, ctx: &egui::Context) {
        self.flow.ask_again();
        if let Some(updates) = &mut self.updates {
            updates.ended = None;
            let step = updates.looked.as_ref().is_some_and(|l| l.step.is_some());
            if updates.ready.is_some() {
            } else if step {
                updates.prepare(ctx);
            } else {
                updates.look(ctx, crate::updater::Goal::News(None));
            }
            return;
        }
        match self.flow.old_release.clone() {
            Some(release) => {
                self.update = Update::Available(release);
                self.begin_update(ctx);
            }
            None => self.update = Update::start_check(ctx),
        }
    }

    pub fn stop_server_for_update(&mut self) {
        if let Some(server) = &mut self.host.server {
            server.stop();
        }
        self.flow.stopping_server = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::LauncherBuild;

    #[test]
    fn the_rate_is_what_came_in_over_the_last_seconds() {
        let t0 = Instant::now();
        let mut rate = Rate::default();
        rate.sample(t0, 0);
        rate.sample(t0 + Duration::from_millis(500), 1_000_000);
        assert_eq!(rate.per_second(), None);
        rate.sample(t0 + Duration::from_secs(2), 4_000_000);
        assert_eq!(rate.per_second(), Some(2_000_000.0));
        for s in 3..=9 {
            rate.sample(t0 + Duration::from_secs(s), 4_000_000);
        }
        assert_eq!(rate.per_second(), Some(0.0));
        rate.sample(t0 + Duration::from_secs(10), 10);
        assert_eq!(rate.per_second(), None);
    }

    #[test]
    fn the_line_under_downloading_says_the_rate_and_the_time_left() {
        assert_eq!(rate_line(Some(2.1e6), 70_000_000, 154_000_000), "2.1 MB/s \u{b7} about 40 s left");
        assert_eq!(rate_line(Some(640e3), 0, 115_200_000), "640 kB/s \u{b7} about 3 min left");
        assert_eq!(rate_line(Some(1e6), 0, 9_000_000_000), "1.0 MB/s \u{b7} about 3 h left");
        assert_eq!(rate_line(Some(1e9), 0, 1), "1000.0 MB/s \u{b7} about 5 s left");
        assert_eq!(rate_line(None, 0, 100), "Starting the download\u{2026}");
        assert_eq!(rate_line(Some(0.0), 10, 100), "Waiting for data\u{2026}");
        assert_eq!(rate_line(Some(1e6), 100, 100), "Checking and unpacking the files\u{2026}");
        assert_eq!(rate_line(Some(1e6), 200, 100), "Checking and unpacking the files\u{2026}");
        assert_eq!(rate_line(Some(1e6), 0, 0), "1.0 MB/s \u{b7} about 5 s left");
    }

    #[test]
    fn a_later_build_is_an_update_an_earlier_one_a_way_back() {
        let b = |version: &str, build| LauncherBuild { version: version.into(), build };
        assert_eq!(b("0.4.5", None).later_than(&b("0.4.4", None)), Some(true));
        assert_eq!(b("0.4.4", None).later_than(&b("0.4.5", None)), Some(false));
        assert_eq!(b("0.5.0-dev", Some(216)).later_than(&b("0.5.0-dev", Some(215))), Some(true));
        assert_eq!(b("0.5.0", Some(1)).later_than(&b("0.5.0-rc.2", Some(9))), Some(true));
        assert_eq!(b("0.5.0", None).later_than(&b("not a version", None)), None);
    }
}
