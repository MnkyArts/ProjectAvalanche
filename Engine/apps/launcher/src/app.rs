use std::path::PathBuf;

use eframe::egui;
use ssx_assets::setup::DiscCheck;

use crate::art::{self, Gallery};
use crate::catalog::{self, DropCache, Rider};
use crate::command::{self, Invocation};
use crate::dlc_list::DlcPage;
use crate::jobs::{self, Background, Program, SetupJob, Viewer};
use crate::mod_list::ModsPage;
use crate::settings::Settings;
use crate::tu_list::TuPage;
use crate::tuner_page::TunerPage;
use crate::ui::{self, ContentTab, MenuItem, ModsView, Page, Section, SettingsTab, nav};
use crate::update::Update;
use crate::updater::Updates;

pub struct ScreenshotPlan {
    pub path: PathBuf,
    pub requested: bool,
}

pub struct Launcher {
    pub settings: Settings,
    pub saved: Settings,
    pub data_state: ssx_assets::folder::State,
    pub data_ready: bool,
    pub data_disc: Option<String>,
    pub languages: Vec<(&'static str, &'static str)>,
    pub page: Page,
    pub cursor: MenuItem,
    pub content_tab: ContentTab,
    pub settings_tab: SettingsTab,
    pub mods_view: ModsView,
    pub device: nav::Device,
    pub enter_page: bool,
    pub nav: crate::input::NavState,
    pub mods: ModsPage,
    pub browse: crate::mods_browse::Browse,
    pub icons: crate::content_screen::Icons,
    pub mod_link: Option<String>,
    pub dlc: DlcPage,
    pub tuner: TunerPage,
    pub tu: TuPage,
    pub app_dir: PathBuf,
    pub save_path: Option<PathBuf>,
    pub save_exists: bool,
    pub profiles: crate::profile_list::ProfilesPage,
    pub backups: crate::backup::Page,
    pub account: crate::account::AccountPage,
    pub files_frame: Option<u64>,
    pub save_synced: bool,
    pub dlc_root: PathBuf,
    pub tuner_root: PathBuf,
    pub tu_root: PathBuf,
    pub host: crate::host::HostPage,
    pub last_page: Page,

    pub last_settings_tab: SettingsTab,
    pub data_place: crate::data_place::DataPlace,
    pub setup_offer: crate::setup_offer::SetupOffer,
    pub install_offer: crate::install_offer::Offer,
    pub removal: crate::install_offer::Removal,
    pub update: Update,
    pub flow: crate::update_flow::Flow,
    pub updates: Option<Updates>,
    pub program_missing: Vec<&'static str>,
    pub gallery: Gallery,
    pub check: Option<Result<DiscCheck, String>>,
    pub checking: Option<Background<Result<DiscCheck, String>>>,
    pub job: Option<SetupJob>,
    pub setup_message: Option<(bool, String)>,
    pub tracks: Vec<String>,
    pub riders: Result<Vec<Rider>, String>,
    pub drops: DropCache,
    pub viewer: Option<Viewer>,
    pub started: Program,
    pub benchmark: crate::jobs::BenchmarkRun,
    pub displays: crate::display::Displays,
    pub settings_save: crate::settings_flow::SettingsSave,
    pub start_after_save: Option<(Invocation, Program)>,
    pub launch_error: Option<String>,
    pub show_command: bool,
    pub screenshot: Option<ScreenshotPlan>,
    pub auto_extract: bool,
    pub shot_after_setup: bool,
    pub shot_during_install: bool,
    pub auto_launch: bool,
    pub auto_launch_pending: bool,
    pub auto_play_pending: bool,
    pub link: Option<String>,
    pub link_note: Option<String>,
    pub link_status: Option<crate::link_handler::Status>,
    pub forced_hover: Option<String>,
    pub nav_dump: Option<PathBuf>,
    pub redesign: ui::shell::Redesign,
    pub layout_dump: Option<PathBuf>,
    pub frame_log: Option<crate::frame_log::FrameLog>,
    pub fit_window: bool,
    pub remember_window: bool,
    pub window_seen: Option<crate::settings::LauncherWindow>,
    pub scripted_keys: std::collections::VecDeque<crate::args::KeyStep>,
    pub scripted_pad: std::collections::VecDeque<crate::pads::PadButton>,
    pub pads: crate::pads::Pads,
    pub scripted_clicks: std::collections::VecDeque<ui::titlebar::Click>,
    pub pointer_frames: std::collections::VecDeque<Vec<egui::Event>>,
    pub layout: Option<ui::frame::Frame>,
    pub scroll: f32,
    pub window_pixels: Option<[f32; 2]>,
    pub frame: u64,
    pub timing: Option<std::time::Instant>,
}

fn program_missing() -> Vec<&'static str> {
    if crate::updater::IN_USE || !crate::update::install::release_build() || crate::update::managed_by_recomplauncher()
    {
        return Vec::new();
    }
    crate::update::install::layout().map(crate::update::install::missing).unwrap_or_default()
}

pub fn art_request(settings: &Settings, ready: bool) -> art::Request {
    art::Request { app_dir: crate::settings::app_dir(), game_data: ready.then(|| settings.game_data()) }
}

impl Launcher {
    pub fn new(
        ctx: &egui::Context,
        settings: Settings,
        screenshot: Option<PathBuf>,
        gallery: Gallery,
        auto_update: bool,
        data_state: ssx_assets::folder::State,
    ) -> Self {
        gallery.attach(ctx);
        let app_dir = crate::settings::app_dir();
        let (setup_offer, came_by_0_4) =
            crate::setup_offer::SetupOffer::at_start(settings.setup_offer_left, settings.setup_offer_folder.as_deref());
        let mut app = Self {
            saved: settings.clone(),
            data_state: ssx_assets::folder::State::Missing,
            data_ready: false,
            data_disc: None,
            languages: Vec::new(),
            settings,
            page: Page::Play,
            cursor: MenuItem::Page(Page::Play),
            content_tab: ContentTab::default(),
            settings_tab: SettingsTab::default(),
            mods_view: ModsView::default(),
            device: nav::Device::default(),
            enter_page: false,
            nav: crate::input::NavState::default(),
            mods: ModsPage::default(),
            browse: crate::mods_browse::Browse::default(),
            icons: crate::content_screen::Icons::default(),
            mod_link: None,
            dlc: DlcPage::default(),
            tuner: TunerPage::default(),
            tu: TuPage::default(),
            save_exists: false,
            save_path: None,
            profiles: Default::default(),
            backups: Default::default(),
            account: Default::default(),
            files_frame: None,
            save_synced: true,
            dlc_root: DlcPage::root(&app_dir),
            tuner_root: TunerPage::root(&app_dir),
            tu_root: TuPage::root(&app_dir),
            app_dir,
            host: crate::host::HostPage::default(),
            last_page: Page::Play,
            last_settings_tab: SettingsTab::default(),
            update: Update::Idle,
            flow: Default::default(),
            data_place: Default::default(),
            setup_offer,
            install_offer: Default::default(),
            removal: Default::default(),
            updates: None,
            program_missing: program_missing(),
            gallery,
            check: None,
            checking: None,
            job: None,
            setup_message: None,
            tracks: Vec::new(),
            riders: Ok(Vec::new()),
            drops: DropCache::default(),
            viewer: None,
            started: Program::default(),
            benchmark: Default::default(),
            displays: Default::default(),
            settings_save: Default::default(),
            start_after_save: None,
            launch_error: None,
            show_command: false,
            screenshot: screenshot.map(|path| ScreenshotPlan { path, requested: false }),
            auto_extract: false,
            shot_after_setup: false,
            shot_during_install: false,
            auto_launch: false,
            auto_launch_pending: false,
            auto_play_pending: false,
            link: None,
            link_note: None,
            link_status: None,
            forced_hover: None,
            nav_dump: None,
            redesign: ui::shell::Redesign::default(),
            layout_dump: None,
            frame_log: None,
            fit_window: false,
            remember_window: false,
            window_seen: None,
            scripted_keys: Default::default(),
            scripted_pad: Default::default(),
            pads: crate::pads::Pads::start(ctx),
            scripted_clicks: Default::default(),
            pointer_frames: Default::default(),
            layout: None,
            scroll: 0.0,
            window_pixels: None,
            frame: 0,
            timing: None,
        };
        let this = crate::settings::LauncherBuild::this();
        if let Some(before) = app.settings.launcher_build.as_ref().filter(|before| **before != this)
            && let Some(later) = this.later_than(before)
        {
            let shown = ssx_core::build::shown_as(&before.version, before.build);
            app.flow.updated_from = Some((shown, later));
        }
        app.settings.launcher_build = Some(this);
        if came_by_0_4.is_some() {
            app.settings.setup_offer_folder = came_by_0_4;
        }
        app.set_data_state(data_state);
        app.take_up_move(ctx);
        app.profiles.refresh(ctx, &app.app_dir);
        app.refresh_mods(ctx);
        app.refresh_dlc(ctx);
        app.refresh_tuner(ctx);
        app.refresh_tu(ctx);
        if app.data_ready {
            app.refresh_catalog();
        } else if let Some(iso) = app.settings.iso.clone().filter(|p| p.is_file()) {
            app.checking = Some(jobs::inspect(ctx, iso));
        }
        if crate::updater::IN_USE && !crate::update::managed_by_recomplauncher() {
            app.updates = Some(Updates::new(ctx, auto_update));
        } else if auto_update {
            app.update = Update::start_check(ctx);
        }
        app
    }

    pub fn profiles_read(&mut self) {
        self.save_path = self.profiles.active_save(&self.app_dir);
        self.save_exists = self.save_path.as_ref().is_some_and(|p| p.is_file());
    }

    pub fn go(&mut self, page: Page) {
        (self.page, self.cursor) = (page, MenuItem::Page(page));
    }

    pub fn browse_shown(&self) -> bool {
        self.page == Page::Content && self.content_tab == ContentTab::Browse
    }

    pub fn browse_crumbs(&self) -> Vec<String> {
        let mut out = vec!["Browse mods".to_string()];
        if let Some(p) = self.browse.current_project() {
            out.push(crate::mods_entries::type_info(p.kind).1.to_owned());
            out.push(ssx_core::text::shown_max(&p.title, 48).to_string());
        }
        out
    }

    pub fn browse_up_to(&mut self, level: usize) {
        let kind = self.browse.current_project().map(|p| p.kind);
        self.browse.close_project();
        if level == 1
            && let Some(kind) = kind
        {
            self.browse.list.set_kind(Some(kind));
        }
    }

    pub fn browse_back(&mut self) -> bool {
        if self.browse.close_project() {
            return true;
        }
        self.content_tab = ContentTab::Installed;
        true
    }

    pub fn go_to_setup(&mut self) {
        match self.data_ready {
            true => {
                self.go(Page::Settings);
                self.settings_tab = SettingsTab::GameData;
            }
            false => self.go(Page::Play),
        }
    }

    pub fn open_tab(&mut self, name: &str) {
        match self.page {
            Page::Play | Page::Hosting => {}
            Page::Content if name.eq_ignore_ascii_case(ui::TAB_MOUNT) => {
                (self.content_tab, self.mods_view) = (ContentTab::Installed, ModsView::Mount);
            }
            Page::Content => self.content_tab = ContentTab::parse(name).unwrap_or(self.content_tab),
            Page::Settings => self.settings_tab = SettingsTab::parse(name).unwrap_or(self.settings_tab),
        }
    }

    pub fn turn_page(&mut self, step: isize) {
        self.go(Page::turned(self.page, step));
    }

    pub fn refresh_catalog(&mut self) {
        let big = self.settings.big_root();
        self.tracks = catalog::tracks(&big);
        self.riders = catalog::riders(&big).map_err(|e| format!("{e:#}"));
        self.drops.clear();
        if !self.tracks.contains(&self.settings.track)
            && let Some(first) = self.tracks.first()
        {
            self.settings.track = first.clone();
        }
    }

    pub fn data_changed(&mut self) {
        self.read_data_state();
        if self.data_ready {
            self.refresh_catalog();
            self.gallery.restart(art_request(&self.settings, self.data_ready));
        }
    }

    pub fn read_data_state(&mut self) {
        self.set_data_state(self.settings.data_state());
    }

    fn set_data_state(&mut self, state: ssx_assets::folder::State) {
        let data = self.settings.game_data();
        self.data_ready = state.playable();
        if self.data_ready && self.settings.game_data_seen.as_ref() != Some(&data) {
            self.settings.game_data_seen = Some(data.clone());
        }
        self.data_state = state;
        self.data_disc =
            ssx_assets::setup::read_marker(&data).and_then(|m| m["fingerprint"].as_str().map(str::to_owned));
        self.languages = crate::language::available(&self.settings.big_root());
    }

    pub fn running(&self) -> bool {
        self.viewer.as_ref().is_some_and(|v| v.status().is_none())
    }

    pub fn start(&mut self, ctx: &egui::Context, inv: &Invocation, program: Program) {
        self.launch_error = None;
        if self.data_place.moving.is_some() {
            self.launch_error = Some("not started: the game data are being moved".into());
            return;
        }
        if self.updates.as_ref().is_some_and(Updates::changing) || crate::updater::start::half_done() {
            self.launch_error = Some("not started: an update is being put in place. Start the launcher again".into());
            return;
        }
        if !inv.program.is_file() {
            let path = inv.program.display();
            self.launch_error = Some(if program.is_game() {
                format!("the game is missing: {path} (it ships next to the launcher)")
            } else {
                format!("the asset viewer is missing: {path} (a development tool, built from the source)")
            });
            return;
        }
        if self.start_after_saving(ctx, inv, program) {
            return;
        }
        match Viewer::spawn(ctx, inv, program.log()) {
            Ok(v) => {
                (self.viewer, self.started) = (Some(v), program);
                self.displays.synced = !program.is_game();
                self.save_synced = false;
            }
            Err(e) => self.launch_error = Some(format!("could not start {}: {e}", inv.program.display())),
        }
    }

    pub fn play_profile(&self) -> Result<ssx_assets::profiles::ProfileId, String> {
        if let Some((id, _)) = self.profiles.active() {
            return Ok(id.clone());
        }
        match self.profiles.snapshot.as_ref().map(|s| &s.list) {
            Some(Err(e)) => Err(format!("the profiles cannot be used: see Settings, Profiles ({e})")),
            _ => Err("the profiles are still being read; try again".to_owned()),
        }
    }

    pub fn start_game(
        &mut self,
        ctx: &egui::Context,
        with: impl FnOnce(&Settings, &ssx_assets::profiles::ProfileId) -> Invocation,
    ) {
        match self.play_profile() {
            Ok(id) => {
                let game = with(&self.settings, &id);
                self.start(ctx, &game, Program::Game);
            }
            Err(why) => self.launch_error = Some(format!("not started: {why}")),
        }
    }

    pub fn play(&mut self, ctx: &egui::Context) {
        let big = self.settings.big_root();
        self.start_game(ctx, |s, id| command::game(s, &big, Some(id)));
    }
}
