use eframe::egui;

use crate::app::Launcher;
use crate::command;
use crate::jobs::Program;
use crate::ui::backdrop::Backdrop;
use crate::ui::frame::Frame;
use crate::ui::{self, Page, nav};
use crate::updater::Updates;

impl Launcher {
    fn window_frame(&mut self, ctx: &egui::Context) -> Frame {
        let f = Frame::of(ctx);
        let (maximized, outer, ppp) =
            ctx.input(|i| (i.viewport().maximized.unwrap_or(false), i.viewport().outer_rect, i.pixels_per_point));
        let seen = match self.window_seen {
            Some(seen) if !f.border => seen,
            _ => {
                let at = outer.map(|r| [(r.min.x * ppp).round(), (r.min.y * ppp).round()]);
                let at = at.and_then(|[x, y]| Some([whole(x)?, whole(y)?]));
                let size = f.window.size();
                crate::settings::LauncherWindow { width: size.x, height: size.y, maximized, at }
            }
        };
        self.window_seen = Some(crate::settings::LauncherWindow { maximized, ..seen });
        f
    }

    fn fit_to_monitor(&mut self, ctx: &egui::Context) {
        if !self.fit_window {
            return;
        }
        let Some(monitor) = ctx.input(|i| i.viewport().monitor_size) else { return };
        self.fit_window = false;
        let now = ctx.content_rect().size();
        let fitted = fitted_window(now, monitor);
        if fitted != now {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(fitted));
        }
    }

    fn draw_backdrop(&mut self, ctx: &egui::Context, painter: &egui::Painter, f: &Frame, play: bool) {
        let key = Backdrop::key(f, play);
        self.redesign.backdrop.poll(ctx, key);
        self.redesign.backdrop.draw(painter, f, key);
        self.redesign.key = Some(key);
    }

    fn start_pending(&mut self, ctx: &egui::Context) {
        if !self.data_ready || self.tracks.is_empty() {
            return;
        }
        let big = self.settings.big_root();
        let profiles_read = !self.profiles.busy() && self.profiles.snapshot.is_some();
        let tu_read = self.tu.has_3_02().is_some();
        if profiles_read && tu_read && std::mem::take(&mut self.auto_play_pending) {
            let link = self.link.take();
            self.start_game(ctx, |s, id| match &link {
                Some(link) => command::game_with_link(s, &big, id, link),
                None => command::game(s, &big, Some(id)),
            });
        }
        if std::mem::take(&mut self.auto_launch_pending) {
            self.start(ctx, &command::viewer(&self.settings, &big), Program::Viewer);
        }
    }

    fn menu_ring(&self, ctx: &egui::Context) -> bool {
        self.device != nav::Device::Mouse
            && ctx.memory(|m| m.focused().is_none() && m.top_modal_layer().is_none())
            && nav::parked(ctx).is_none()
            && self.redesign.pop.is_none()
            && self.redesign.content_pop.is_none()
            && !self.redesign.drawer
    }

    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some(plan) = &mut self.screenshot else { return };
        let extracting = !self.shot_after_setup && self.job.as_ref().is_some_and(|j| j.progress().files_done > 0);
        let viewer_done = self.viewer.as_ref().is_some_and(|v| v.status().is_some()) || self.launch_error.is_some();
        let browse_quiet = match self.shot_during_install {
            true => self.browse.job.is_some() && !self.browse.loading() && !self.browse.pictures_waiting(),
            false => !self.browse.working() && !self.icons.working(),
        };
        let settled = self.checking.is_none()
            && self.window_pixels.is_none()
            && self.scripted_keys.is_empty()
            && self.scripted_pad.is_empty()
            && self.scripted_clicks.is_empty()
            && self.pointer_frames.is_empty()
            && !self.gallery.loading
            && (!self.auto_extract || extracting || self.setup_message.is_some())
            && (!self.auto_launch || viewer_done)
            && !self.auto_play_pending
            && !self.mods.busy()
            && browse_quiet
            && !self.dlc.busy()
            && !self.tuner.busy()
            && !self.tu.busy()
            && !self.profiles.busy()
            && !self.account.settling()
            && !self.updates.as_ref().is_some_and(Updates::busy)
            && !self.install_offer.busy()
            && !self.removal.busy()
            && self.host.script.is_empty()
            && self.host.scripted_done()
            && (self.page != Page::Hosting || self.host.drops.is_some() == self.data_ready);
        let settled =
            settled && self.redesign.key.is_some_and(|k| self.redesign.backdrop.ready(k)) && !self.redesign.loading();
        if !plan.requested && self.frame >= 40 && settled {
            plan.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let image = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = image {
            if let Err(e) = crate::save_png(&plan.path, &image) {
                ssx_core::eprintln!("error: saving {}: {e}", plan.path.display());
            }
            if let Some(path) = &self.nav_dump
                && let Err(e) = std::fs::write(path, self.nav_report(ctx))
            {
                ssx_core::eprintln!("error: writing {}: {e}", path.display());
            }
            if let Some(path) = &self.layout_dump {
                let origin = self.layout.as_ref().map_or(egui::Pos2::ZERO, |f| f.inner.min);
                let written = serde_json::to_string_pretty(&ui::css::dumped(ctx, origin))
                    .map_err(|e| e.to_string())
                    .and_then(|json| std::fs::write(path, json).map_err(|e| e.to_string()));
                if let Err(e) = written {
                    ssx_core::eprintln!("error: writing {}: {e}", path.display());
                }
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}

impl eframe::App for Launcher {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        ui::style::BG.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        if !self.removal.gone() {
            if self.remember_window
                && let Some(window) = self.window_seen
            {
                self.settings.launcher_window = window.size().map(|_| window);
            }
            self.settings_save.flush(&mut self.settings, &mut self.saved);
        }
        if let Some(server) = &mut self.host.server {
            server.stop_and_wait();
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let due = self.frame >= 12
            && self.frame.is_multiple_of(4)
            && self.window_pixels.is_none()
            && !self.install_offer.busy()
            && !self.removal.busy()
            && !self.updates.as_ref().is_some_and(Updates::busy)
            && self.host.script.is_empty()
            && self.host.scripted_done();
        if self.scroll != 0.0 && self.frame == 14 {
            raw_input.events.push(egui::Event::PointerMoved(egui::Pos2::new(640.0, 500.0)));
            raw_input.events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::Vec2::new(0.0, -self.scroll),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::default(),
            });
            self.scroll = 0.0;
        }
        if due
            && self.scripted_keys.is_empty()
            && let Some(button) = self.scripted_pad.pop_front()
        {
            let style = self.pads.connected().first().map_or(crate::ui::nav::PadStyle::Xbox, |p| p.style);
            self.pads.script(button, style);
        }
        match due.then(|| self.scripted_keys.pop_front()).flatten() {
            Some(crate::args::KeyStep::Key(key, shift)) => {
                for pressed in [true, false] {
                    let modifiers = if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::default() };
                    raw_input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    });
                }
            }
            Some(crate::args::KeyStep::Text(text)) => raw_input.events.push(egui::Event::Text(text)),
            None => {}
        }
        if let Some(events) = self.pointer_frames.pop_front() {
            raw_input.events.extend(events);
        } else if due
            && self.scripted_keys.is_empty()
            && self.scripted_pad.is_empty()
            && let Some(l) = &self.layout
            && let Some(click) = self.scripted_clicks.pop_front()
        {
            self.pointer_frames = click.frames(l).into();
        }
        let scripted = !self.scripted_keys.is_empty() || !self.scripted_pad.is_empty();
        if scripted || !self.scripted_clicks.is_empty() || !self.pointer_frames.is_empty() {
            ctx.request_repaint();
        }
        self.take_input(ctx, raw_input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame += 1;
        if let Some(log) = &mut self.frame_log {
            log.frame(self.frame, frame.info().cpu_usage);
        }
        nav::begin_frame(&ctx);
        if self.removal.gone() {
            let f = self.window_frame(&ctx);
            let painter = ui.painter().clone();
            self.draw_backdrop(&ctx, &painter, &f, false);
            self.removed_page(ui);
            ui::titlebar::show(ui, &f, self.forced_hover.as_deref());
            ui::shell::border(&painter, &f);
            ui::shell::corners(&ctx, &f);
            self.layout = Some(f);
            self.screenshot_step(&ctx);
            return;
        }
        self.poll(&ctx);
        self.update_flow(&ctx);
        self.server_part_flow(&ctx);
        let big = self.data_ready.then(|| self.settings.big_root());
        let opened = self.page == Page::Content && self.last_page != Page::Content;
        if self.mods.poll() || opened || self.mods.base_changed(&big) {
            self.refresh_mods(&ctx);
        }
        if self.dlc.poll() || self.dlc.needs_refresh(&self.dlc_root, &big) {
            self.refresh_dlc(&ctx);
        }
        let tuner_ended = self.tuner.poll();
        if tuner_ended || self.tuner.needs_refresh(&self.tuner_root) {
            self.refresh_tuner(&ctx);
        }
        let closed = !self.save_synced && self.viewer.as_ref().is_some_and(|v| v.status().is_some());
        if tuner_ended || closed {
            self.save_synced |= closed;
            self.save_exists = self.save_path.as_ref().is_some_and(|p| p.is_file());
        }
        if closed && let Some(once) = ssx_assets::launcher_start::take(&self.app_dir) {
            self.back_from_the_game(&ctx, once);
        }
        let profiles_opened = self.page == Page::Settings
            && self.settings_tab == crate::ui::SettingsTab::Profiles
            && (self.last_page != Page::Settings || self.last_settings_tab != crate::ui::SettingsTab::Profiles);
        if closed || profiles_opened {
            self.profiles.refresh(&ctx, &self.app_dir);
        }
        let account_opened = self.page == Page::Settings
            && self.settings_tab == crate::ui::SettingsTab::Account
            && (self.last_page != Page::Settings || self.last_settings_tab != crate::ui::SettingsTab::Account);
        if account_opened {
            self.account.refresh(&ctx, &self.app_dir);
        }
        self.account.poll(&ctx, &self.app_dir);
        self.last_settings_tab = self.settings_tab;
        if self.profiles.poll(&ctx, &self.app_dir) {
            self.profiles_read();
        }
        if self.tu.poll() || self.tu.needs_refresh(&self.tu_root, &big) {
            self.refresh_tu(&ctx);
        }
        if self.tu.download.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.last_page = self.page;
        let loading = self.gallery.loading;
        self.gallery.poll();
        if let Some(started) = self.timing {
            let ms = started.elapsed().as_secs_f64() * 1e3;
            if self.frame == 1 {
                ssx_core::eprintln!("first frame after {ms:.0} ms ({} pictures ready)", self.gallery.ready());
            }
            if loading && !self.gallery.loading {
                ssx_core::eprintln!("pictures complete after {ms:.0} ms (frame {})", self.frame);
            }
        }
        let screen = ctx.content_rect();
        let ppp = ctx.pixels_per_point();
        let pixels = screen.size() * ppp;
        if let Some([w, h]) = self.window_pixels {
            if ((pixels.x - w).abs() <= 1.0 && (pixels.y - h).abs() <= 1.0) || self.frame > 30 {
                self.window_pixels = None;
            } else {
                if self.frame > 2 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h) / ppp));
                }
                ctx.request_repaint();
            }
        }
        self.fit_to_monitor(&ctx);
        let f = self.window_frame(&ctx);
        if let Some(name) = self.mod_link.take() {
            self.go(Page::Content);
            self.content_tab = crate::ui::ContentTab::Browse;
            self.browse.open_link(&ctx, &name);
        }
        self.start_pending(&ctx);

        let painter = ui.painter().clone();
        ui::css::begin_frame(&ctx);
        self.redesign.poll(&f);
        if let Some(loaded) = self.redesign.reader.poll(&ctx, self.settings.news) {
            self.redesign.take_news(loaded);
        }
        if self.redesign.notes.is_none() && self.redesign.forced.is_none() {
            self.redesign.notes = self.release_notes();
        }
        let drawn = self.page;
        self.draw_backdrop(&ctx, &painter, &f, drawn == Page::Play);
        let browse_view =
            (self.browse_shown(), self.browse.loaded.is_some(), self.browse.project().map(|p| p.name.clone()));
        let mut openers = crate::play_screen::Openers::default();
        self.redesign.news_on = self.settings.news;
        ui::style::set_reduce_motion(&ctx, self.settings.reduce_motion);
        let area = match drawn {
            Page::Play => {
                let view = self.shown_view();
                let steps = self.play_steps(&ctx);
                let ring = self.menu_ring(&ctx);
                let out = self.redesign.play_page(ui, &f, &view, &steps, ring);
                (openers.channel, openers.gear) = (Some(out.channel), Some(out.gear));
                for intent in out.intents {
                    self.play_intent(&ctx, intent, &view);
                }
                f.page()
            }
            Page::Settings => {
                self.settings_page(ui, &f);
                f.page()
            }
            Page::Content => {
                self.content_page(ui, &f);
                f.page()
            }
            Page::Hosting => {
                self.hosting_page(ui, &f);
                f.page()
            }
        };
        let profile = self.profiles.active().map(|(_, name)| crate::profile_list::shown_name(name));
        let tab_ring = self.page != Page::Play && self.menu_ring(&ctx);
        let bar = ui::shell::topbar(ui, &f, self.page, profile.as_deref(), self.forced_hover.as_deref(), tab_ring);
        openers.profile = bar.profile_rect;
        if let Some(page) = bar.tab {
            self.go(page);
        }
        if bar.profile {
            self.redesign.pop =
                if self.redesign.pop == Some(ui::shell::Pop::Profile) { None } else { Some(ui::shell::Pop::Profile) };
        }
        if self.page != Page::Play && self.redesign.pop.is_some_and(|p| p != ui::shell::Pop::Profile) {
            self.redesign.pop = None;
        }
        if self.page != Page::Content || self.redesign.pop.is_some() {
            self.redesign.content_pop = None;
        }
        ui::titlebar::show(ui, &f, self.forced_hover.as_deref());
        self.after_page(&ctx, ui.layer_id(), area, drawn, browse_view);
        match ui::footer::show(ui, &f, self.device.shown_with(self.settings.button_icons)) {
            Some(ui::footer::Link::Discord) => ctx.open_url(egui::OpenUrl::new_tab(ui::DISCORD)),
            Some(ui::footer::Link::GitHub) => {
                let url = format!("https://github.com/{}", crate::update::REPO);
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
            None => {}
        }
        self.popovers(ui, openers);
        self.update_overlays(ui, &f);
        self.install_overlays(&ctx);
        if self.device != nav::Device::Mouse {
            nav::ring(&ctx);
        }
        ui::shell::border(&painter, &f);
        ui::shell::corners(&ctx, &f);
        self.layout = Some(f);
        self.settings_question(&ctx);
        self.settings_frame(&ctx);
        self.screenshot_step(&ctx);
    }
}

// PORT(choice): the launcher's window at most 90 % of its monitor's width and height (the approved design says 90 % of
// the work area; egui and winit tell the monitor's size and no work area, and 10 % leaves room for a taskbar or a
// dock), and never under the 960 × 600 minimum. The console had no launcher.
const MONITOR_SHARE: f32 = 0.9;

fn fitted_window(now: egui::Vec2, monitor: egui::Vec2) -> egui::Vec2 {
    let most = monitor * MONITOR_SHARE;
    let [min_w, min_h] = crate::settings::WINDOW_MIN;
    egui::vec2(now.x.min(most.x).max(min_w), now.y.min(most.y).max(min_h))
}

fn whole(v: f32) -> Option<i32> {
    v.is_finite().then_some(v as i64).and_then(|v| i32::try_from(v).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_fits_ninety_percent_of_its_monitor() {
        let deck = egui::vec2(1280.0, 800.0);
        assert_eq!(fitted_window(deck, egui::vec2(1920.0, 1080.0)), deck);
        assert_eq!(fitted_window(deck, egui::vec2(1280.0, 800.0)), egui::vec2(1152.0, 720.0));
        assert_eq!(fitted_window(deck, egui::vec2(1024.0, 600.0)), egui::vec2(960.0, 600.0));
    }
}
