mod account;
mod data;
mod data_words;
mod display;
mod frame_limit;
mod game;
mod help;
mod install;
mod launcher;
mod player;
mod questions;
mod started;

use eframe::egui;

use crate::app::Launcher;
use crate::ui::SettingsTab;
use crate::ui::frame::Frame;
use crate::ui::settings::table::{Control, Input, Key, Slide, Table, Tables};
use crate::ui::settings::{self, View};

// PORT(choice): a choice among up to 6 options of at most 16 characters is shown as segments, any other as a dropdown
// (the round's brief: "up to 6 short options → segments; more, or long → dropdown"; the approved mockup's longest
// segment is 15 characters, "First time only"). The console had no launcher.
const SEGMENTS_MAX: usize = 6;
const SHORT_CHARS: usize = 16;

pub fn choice(options: Vec<String>, on: Option<usize>) -> Control {
    if options.len() <= SEGMENTS_MAX && options.iter().all(|o| o.chars().count() <= SHORT_CHARS) {
        Control::Segments { options: options.into_iter().map(|o| (o, true)).collect(), on }
    } else {
        select(options, on)
    }
}

pub fn select(options: Vec<String>, on: Option<usize>) -> Control {
    let shown = on.and_then(|i| options.get(i)).cloned().unwrap_or_else(|| "\u{2013}".to_owned());
    Control::Select { shown, options, on }
}

pub fn choice_of<T: PartialEq>(all: &[T], now: &T, label: impl Fn(&T) -> String) -> Control {
    choice(all.iter().map(&label).collect(), all.iter().position(|v| v == now))
}

pub fn picked<T: Clone>(input: &Input, all: &[T]) -> Option<T> {
    match input {
        Input::Pick(i) => all.get(*i).cloned(),
        _ => None,
    }
}

pub fn switched(input: &Input) -> Option<bool> {
    match input {
        Input::Switch(on) => Some(*on),
        _ => None,
    }
}

pub fn volume(value: f32, input: &Input) -> Option<f32> {
    let next = match input {
        Input::Slide(Slide::Step(steps)) => ((value * 20.0).round() + *steps as f32) / 20.0,
        Input::Slide(Slide::To(fraction)) => (fraction * 20.0).round() / 20.0,
        _ => return None,
    };
    Some(next.clamp(0.0, 1.0))
}

pub fn percent(value: f32) -> String {
    format!("{:.0} %", value.clamp(0.0, 1.0) * 100.0)
}

impl Launcher {
    pub fn settings_tables(&mut self, ctx: &egui::Context) -> Tables {
        let tabs: Vec<SettingsTab> = SettingsTab::GROUPS.iter().flat_map(|(_, tabs)| tabs.iter().copied()).collect();
        let file = self.settings_file_lines();
        tabs.into_iter()
            .map(|tab| {
                let mut table = self.settings_table(ctx, tab);
                let saved = !matches!(
                    tab,
                    SettingsTab::Controls
                        | SettingsTab::Profiles
                        | SettingsTab::Account
                        | SettingsTab::Storage
                        | SettingsTab::Troubleshooting
                        | SettingsTab::About
                );
                if let Some(file) = file.as_ref().filter(|_| saved) {
                    table.notice = Some(match table.notice.take() {
                        Some(notice) => format!("{file} {notice}"),
                        None => file.clone(),
                    });
                }
                (tab, table)
            })
            .collect()
    }

    fn settings_table(&mut self, ctx: &egui::Context, tab: SettingsTab) -> Table {
        match tab {
            SettingsTab::Display => self.display_table(ctx),
            SettingsTab::Graphics => self.graphics_table(),
            SettingsTab::Audio => self.audio_table(),
            SettingsTab::Controls => self.controls_table(),
            SettingsTab::Gameplay => self.gameplay_table(),
            SettingsTab::Profiles => self.profiles_table(),
            SettingsTab::Account => self.account_table(),
            SettingsTab::Privacy => self.privacy_table(),
            SettingsTab::Updates => self.updates_table(),
            SettingsTab::Launcher => self.launcher_table(),
            SettingsTab::GameData => self.game_data_table(ctx),
            SettingsTab::Storage => self.storage_table(),
            SettingsTab::Troubleshooting => self.troubleshooting_table(),
            SettingsTab::DeveloperTools => self.developer_table(),
            SettingsTab::About => self.about_table(),
        }
    }

    pub fn settings_page(&mut self, ui: &mut egui::Ui, f: &Frame) {
        let ctx = ui.ctx().clone();
        let tables = self.settings_tables(&ctx);
        let view = View { tables: &tables, tab: self.settings_tab, reduce_motion: self.settings.reduce_motion };
        let mut state = std::mem::take(&mut self.redesign.settings);
        let asked = settings::page(ui, f, &view, &mut state);
        if let Some(tab) = asked.tab
            && tab != self.settings_tab
        {
            self.settings_tab = tab;
            state.list = None;
            state.flash = state.flash.filter(|(t, _, _)| *t == tab);
        }
        self.redesign.settings = state;
        if let Some((key, input)) = asked.input {
            self.apply_setting(&ctx, key, input);
        }
        if asked.reset {
            self.reset_section(self.settings_tab);
        }
        if self.tuner_confirm(ui) {
            self.refresh_tuner(&ctx);
        }
        self.profiles_confirm(ui);
        self.backups_confirm(ui);
    }

    fn apply_setting(&mut self, ctx: &egui::Context, key: Key, input: Input) {
        let done = self.apply_display(ctx, key, &input)
            || self.apply_game(key, &input)
            || self.apply_player(ctx, key, &input)
            || self.apply_account(ctx, key, &input)
            || self.apply_launcher(ctx, key, &input)
            || self.apply_data(ctx, key, &input)
            || self.apply_help(ctx, key, &input);
        if !done {
            ssx_core::eprintln!("launcher: the settings row {key:?} took no {input:?}");
        }
    }

    fn reset_section(&mut self, tab: SettingsTab) {
        let d = crate::settings::Settings::default();
        let s = &mut self.settings;
        match tab {
            SettingsTab::Display => {
                s.display = d.display;
                (s.vsync, s.frame_limit, s.perf_overlay) = (d.vsync, d.frame_limit, d.perf_overlay);
            }
            SettingsTab::Graphics => {
                (s.resolution_scale, s.anti_aliasing, s.anisotropic_filtering) =
                    (d.resolution_scale, d.anti_aliasing, d.anisotropic_filtering);
                (s.view_distance, s.shadow_quality, s.bloom) = (d.view_distance, d.shadow_quality, d.bloom);
                (s.particles, s.snow_tracks, s.local_lights) = (d.particles, d.snow_tracks, d.local_lights);
                (s.game_post, s.game_sky, s.ui_anti_aliasing) = (d.game_post, d.game_sky, d.ui_anti_aliasing);
            }
            SettingsTab::Audio => {
                (s.music, s.music_volume, s.sfx, s.sfx_volume) = (d.music, d.music_volume, d.sfx, d.sfx_volume);
            }
            SettingsTab::Gameplay => {
                (s.language, s.range_movies, s.boot_movie, s.menu_focus, s.button_icons) =
                    (d.language, d.range_movies, d.boot_movie, d.menu_focus, d.button_icons);
                (s.camera_cycle_forward, s.smooth_close_camera, s.keep_camera) =
                    (d.camera_cycle_forward, d.smooth_close_camera, d.keep_camera);
                (s.globe_memory, s.gear_by_perk) = (d.globe_memory, d.gear_by_perk);
            }
            _ => {}
        }
    }
}
