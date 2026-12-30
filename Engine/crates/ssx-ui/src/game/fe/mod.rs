pub mod ava;
pub mod busy;
pub mod data;
pub mod explore;
pub mod fade;
pub mod flow;
pub mod frame_state;
pub mod globe;
pub mod host;
pub mod hud_provider;
pub mod level_lost;
mod loadout;
mod menus;
pub mod pads;
pub mod playtime;
pub mod progression;
pub mod quit_back;
pub mod raceresults;
pub mod recommend;
pub mod revived;
pub mod ridernet;
pub mod savemgr;
pub mod screen;
pub mod screens;
pub mod scripts;
pub mod wallmenu;

mod dispatch;
mod meta;
mod movies;
mod objects;

pub use globe::{clouds as globe_clouds, levels as globe_levels, look as globe_look, scene as globe_scene};
pub use loadout::{equipment, inventory, loading, setup};
pub use menus::{
    awards, boot, errorscreen, hint, menu, pause, popup, postrace, quicktrack, saveload, settings, tutorial_pause,
    unlocks,
};
pub use ridernet::{badges, credits, music, notify, onlinepass, user};

use std::path::Path;

use anyhow::Result;
use ssx_assets::career::{CareerDb, Profile, Rules};

use super::loc::Localization;
use super::values::UiValues;
use crate::avm1::Ctx;
use crate::avm1::value::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeMessage {
    HintShown(i32),
    HintClosed,
    PopupState(i32),
    PauseMenuAudio { opened: bool, leaving: bool, closed: bool },
    BootFlowLoaded,
    LoadoutRefresh,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionParam {
    pub number: f64,
    pub fields: std::collections::BTreeMap<String, f64>,
    pub texts: std::collections::BTreeMap<String, String>,
}

impl ActionParam {
    pub fn of(cx: &mut Ctx, v: Option<&Value>) -> Self {
        let Some(v) = v else { return ActionParam::default() };
        let mut p = ActionParam { number: cx.to_number(v), ..Default::default() };
        if let Value::Object(_) = v {
            for k in cx.enumerate(v) {
                let k = k.to_string();
                if let Ok(f) = cx.get_member(v, &k) {
                    if let Value::String(text) = &f {
                        p.texts.insert(k.clone(), text.to_string());
                    }
                    let n = cx.to_number(&f);
                    p.fields.insert(k, n);
                }
            }
        }
        p
    }

    pub fn number(n: f64) -> Self {
        ActionParam { number: n, ..Default::default() }
    }

    pub fn field(&self, name: &str) -> f64 {
        self.fields.get(name).copied().unwrap_or(f64::NAN)
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.texts.get(name).map(String::as_str)
    }
}

pub struct FeEnv<'a> {
    pub values: &'a mut UiValues,
    pub loc: &'a mut Localization,
    pub nav_events: &'a mut Vec<String>,
    pub nav_idle: bool,
    pub ridernet: &'a mut dyn super::ridernet::RiderNet,
    pub live_events: (&'a mut crate::game::liveevents::cache::EventCache, u32),
    pub geocache: &'a crate::game::geocache::GeoCache,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovieRequest {
    pub name: String,
    pub by: &'static str,
    pub can_stop: bool,
}

impl MovieRequest {
    pub fn new(name: impl Into<String>, by: &'static str) -> Self {
        MovieRequest { name: name.into(), by, can_stop: true }
    }
}

pub const MOVIE_SKIP_FROM_FRAME: i32 = 0x3D;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Launch {
    pub drop: u32,
    pub event: String,
    pub track: String,
    pub track_drop: usize,
    pub event_type: i64,
    pub game_mode: i64,
    pub free_ride: bool,
    pub rider: String,
    pub setup: setup::GameSetup,
    pub direct: bool,
    pub map: Option<MapLaunch>,
    pub quick_select: Option<ssx_assets::career::quick_select::QuickSelectDrop>,
    pub generated: Option<ssx_assets::career::generated::GeneratedDrop>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapLaunch {
    pub id: String,
    pub title: String,
    pub track: String,
    pub mode: String,
}

pub struct FrontEnd {
    pub career: CareerDb,
    pub rules: Rules,
    pub profile: Profile,
    pub screen: u32,
    pub fe_mode: i32,
    pub game_mode: i64,
    pub menu_selection: i32,
    pub boot: boot::BootFlow,
    pub menu: menu::MainMenu,
    pub globe: globe::Globe,
    pub globe_scene: Option<globe::scene::GlobeScene>,
    pub scene_made: bool,
    pub drop_db_post_due: bool,
    pub drop_db: crate::game::drop_db::DropDb,
    pub equipment: equipment::Equipment,
    pub loading: loading::Loading,
    pub user: user::UserData,
    pub dimmer: user::Dimmer,
    pub online_pass: onlinepass::OnlinePass,
    pub new_game: flow::NewGameHost,
    pub movie: Option<MovieRequest>,
    pub movie_queue: std::collections::VecDeque<MovieRequest>,
    pub movie_skip: i32,
    pub render: movies::RenderLoop,
    pub movie_stop: bool,
    movie_seen: bool,
    movie_end: bool,
    pub movie_serial: u32,
    pub movie_finished_latch: bool,
    pub progression: progression::Progression,
    pub campaign_start: ssx_assets::career::globe::focus::CampaignGlobe,
    pub launch: Option<Launch>,
    pub free_ride_drop: Option<u32>,
    pub session_rider: Option<u32>,
    pub in_drop: bool,
    pub last_success: Option<bool>,
    pub current_drop: u32,
    pub last_result_drop: u32,
    pub hints: hint::Hints,
    pub popups: popup::Popups,
    pub saveload: saveload::SaveLoad,
    pub savemgr: savemgr::SaveManager,
    pub executable: ssx_physics::executable::Executable,
    pub frame_state_due: bool,
    pub frame_state: frame_state::FrameState,
    frame_state_request: Option<frame_state::FrameState>,
    switching: bool,
    pub front_end_pads: frame_state::FrontEndPads,
    pub startup_pads: frame_state::PadRecords,
    pub level_pads: frame_state::PadRecords,
    pub be_loading: bool,
    pub reader_on: bool,
    pub reader_lock: i32,
    pub movie_frame: i32,
    pub pause: pause::Pause,
    pub game_pause: pause::PauseManager,
    pub simulation: bool,
    pub pads: pads::Pads,
    pub load_latches: flow::LoadLatches,
    pub playtime: playtime::Playtime,
    pub geocache_calls: Vec<crate::game::geocache::Call>,
    pub geotag_prices: Option<ssx_assets::career::store::GeotagPrices>,
    pub change_gear: bool,
    pub quit_to_main_menu: bool,
    pub hud_ready_seen: bool,
    pub camera_type: Option<i32>,
    pub camera_restore: Option<i32>,
    pub level_start: flow::LevelStart,
    pub fader: fade::Fader,
    pub fader_by_ride: bool,
    pub network_session: bool,
    pub withheld_popups: Vec<String>,
    pub range_movies: ssx_config::port_options::RangeMovies,
    pub menu_focus: ssx_config::port_options::MenuFocus,
    pub qol: ssx_config::port_options::Qol,
    pub button_icons: ssx_config::port_options::ButtonIcons,
    pub hidden: std::collections::BTreeMap<&'static str, std::collections::BTreeSet<&'static str>>,
    pub pending_strings: Vec<(String, String)>,
    pub loop_fade_in: bool,
    pub busy: busy::BusyIcon,
    pub post_race: postrace::PostRaceMenu,
    pub explore_list: explore::ExploreList,
    pub quick_track: quicktrack::QuickTrack,
    pub ui_drops: crate::game::liveevents::drops::UiDropClass,
    pub awards: awards::Awards,
    pub snowboards: Vec<(u32, String)>,
    pub revived: Vec<revived::Opened>,
    pub recommend: recommend::Recommend,
    pub level_lost: level_lost::LevelLost,
    pub quit_back: quit_back::QuitBack,
    pub settings: settings::Settings,
    pub unlocks: Vec<unlocks::UnlockItem>,
    pub results_hint_wait: bool,
    pub unlocks_hint_wait: bool,
    pub requests: Vec<pause::GameRequest>,
    pub ui_sounds: Vec<i32>,
    pub messages: Vec<FeMessage>,
    pub audio_defaults: [(u16, i32); 9],
    pub audio_store: [(u16, i32); 9],
    pub publish: Vec<String>,
    pub game_actions: Vec<(String, ActionParam)>,
    pub notifications: notify::Notifications,
    pub tutorial_pause: tutorial_pause::TutorialPause,
    pub tutorial_ui: bool,
    pub badges: badges::Badges,
    pub friends: crate::game::friends::Friends,
    pub friend_screen: ridernet::friends::FriendScreen,
    pub wall_menu: wallmenu::WallMenu,
    pub counters: crate::game::activity::Counters,
    pub server_activity: Option<crate::game::activity::push::ServerActivity>,
    pub signin: crate::game::signin::glue::SignIn,
    pub feed: crate::game::activity::wall::Wall,
    pub boards: crate::game::records::board::Boards,
    pub results_run: Option<crate::game::records::results::ResultsRun>,
    pub raceresults: raceresults::RaceResults,
    pub explore_reposts: u32,
    pub locker: Vec<crate::game::records::upload::OwnerGroup>,
    pub record_posts: Vec<crate::game::records::posts::RecordPost>,
    pub level_messages: Vec<i32>,
    pub race_interface: Option<crate::game::liveevents::ride_end::RideEnd>,
    pub restart_reports: crate::game::records::restart::RestartReports,
    pub hub_status: i32,
    pub hub_logged_in_once: bool,
    pub live_event_saves: u32,
    pub live_ride: Vec<crate::game::liveevents::Message>,
    pub live_calls: Vec<crate::game::liveevents::front::Call>,
    pub live_posts: Vec<crate::game::liveevents::front::Post>,
    pub globe_selection: crate::game::liveevents::screen::Selection,
    pub live_request: i32,
    pub drop_start_done: bool,
    pub welcome: crate::game::activity::welcome::Provider,
    pub exit_save: bool,
    pub badge_progress: std::collections::BTreeMap<u32, f32>,
    pub badge_awards: i32,
    pub achievements: crate::game::achievements::AchievementManager,
    pub achievement_notices: crate::game::achievements::notice::Notices,
    pub friend_events: crate::game::friend_events::FriendsIn,
    pub event_riders: crate::game::event_riders::glue::InEvent,
    pub event_join: ridernet::event_join::Joining,
    pub event_entry: ridernet::event_entry::front::EventEntry,
    pub event_share: ridernet::event_share::Sharing,
    pub achievement_mirror: crate::game::achievements::mirror::Mirror,
    achievements_changed: bool,
    pub ride_stats: Option<crate::game::stats::StatsLink>,
    pub scripts: Option<scripts::FeScripts>,
    pub credits_text: Option<Vec<u8>>,
    pub economy: crate::game::economy::Economy,
    pub music: music::Music,
    pub ava: ava::Ava,
    pub input_lock: i32,
    pub time: f64,
    pub updates: u64,
    pub log: Vec<String>,
    pub flow: crate::game::port::flow::FlowState,
}

pub fn screen_sound(from: u32, to: u32) -> Option<i32> {
    match (from, to) {
        (_, screens::id::EQUIPMENT) => Some(2),
        (
            screens::id::EXPLORE_RANGE | screens::id::CAMPAIGN_RANGE | screens::id::GLOBAL_RANGE,
            screens::id::MAIN_MENU,
        ) => Some(4),
        _ => None,
    }
}

#[derive(Default)]
struct DiscData {
    career: CareerDb,
    rules: Rules,
    tips: loading::Tips,
    hint_records: hint::Records,
    globe: Option<ssx_assets::career::globe::GlobeData>,
    audio_defaults: [(u16, i32); 9],
    popups: popup::Popups,
    scripts: Option<scripts::FeScripts>,
    credits_text: Option<Vec<u8>>,
    songs: Vec<music::LicensedSong>,
    dime: crate::game::economy::dime::Dime,
}

// PORT(choice): DIME's packages are the mounted DLC folders in the game's mount order, head first; a mod takes no part
// (it has no `dimecontentinfo.xml`; it can replace the loader's `dimecfg.xml` as any file). On the console they were
// the content packages the enumeration 0x8290A788 found (XContentCreateEnumerator), in the order the system's
// enumeration gave them, which no game data sets.
fn dime_of(files: &dyn crate::fs::FileSource) -> crate::game::economy::dime::Dime {
    use crate::game::economy::catalogue::{self, Document};
    use crate::game::economy::dime::{Dime, Package};
    use crate::game::economy::installed;
    let file = files.read(catalogue::PATH).map(|b| Document::parse(&b));
    let packages: Vec<Package> = ssx_assets::content::dlc::active_roots()
        .iter()
        .filter_map(|root| {
            let name = root.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let info = read_bounded(&root.join(installed::FILE), catalogue::MAX_BYTES)?;
            let config = read_bounded(&root.join(catalogue::PACKAGE_FILE), catalogue::MAX_BYTES);
            Some(Package::new(name, info, config.as_deref()))
        })
        .collect();
    let descriptions = crate::game::economy::descriptions::LOCALES
        .map(|locale| files.read(&crate::game::economy::descriptions::path(locale)));
    Dime::from_file(file, packages).with_descriptions(descriptions)
}

fn read_bounded(path: &std::path::Path, max: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let limit = u64::try_from(max).ok()?.saturating_add(1);
    std::fs::File::open(path).ok()?.take(limit).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

impl FrontEnd {
    pub fn shown(&self, menu: &str, entry: &str) -> bool {
        !self.hidden.get(menu).is_some_and(|h| h.contains(entry))
    }

    pub fn files_writing(&self) -> bool {
        #[cfg(feature = "net")]
        let servers = self.ava.browser.saver.as_ref().is_some_and(|w| w.writing());
        #[cfg(not(feature = "net"))]
        let servers = false;
        servers || self.ava.options.writer.as_ref().is_some_and(|w| w.writing()) || self.ava.profile.writing()
    }

    pub fn settle_files(&self) {
        #[cfg(feature = "net")]
        if let Some(w) = &self.ava.browser.saver {
            w.settle();
        }
        if let Some(w) = &self.ava.options.writer {
            w.settle();
        }
        self.ava.profile.settle();
    }

    pub fn reload_riders(&mut self, big_root: &Path) -> Result<()> {
        let career = CareerDb::load(big_root)?;
        let mut rules = career.rules();
        rules.load_badge_texts(big_root)?;
        self.pending_strings.extend(ssx_assets::content::characters::career::port_strings(&career));
        (self.career, self.rules) = (career, rules);
        Ok(())
    }

    pub fn new(big_root: &Path, profile: Profile) -> Result<Self> {
        Self::with_files(&crate::sources::Disc::new(big_root)?, big_root, profile)
    }

    pub fn with_files(files: &dyn crate::fs::FileSource, big_root: &Path, profile: Profile) -> Result<Self> {
        let career = CareerDb::load(big_root)?;
        let mut rules = career.rules();
        rules.load_badge_texts(big_root)?;
        let attribdb = loading::AttribDb::from_files(files)?;
        let data = DiscData {
            rules,
            tips: loading::Tips::from_db(&attribdb)?,
            hint_records: hint::Records::from_db(&attribdb)?,
            globe: ssx_assets::career::globe::GlobeData::load(big_root).ok(),
            audio_defaults: settings::audio_values(&ssx_assets::sfx::settings::AudioSettings::defaults(
                &ssx_assets::sfx::settings::FeRanges::load(big_root)?,
            )),
            popups: popup::Popups::load(files),
            scripts: Some(scripts::FeScripts::load(big_root, &[])),
            credits_text: credits::read(files),
            dime: dime_of(files),
            songs: music::menu_songs(big_root),
            career,
        };
        let mut fe = Self::of(data, profile);
        fe.ui_drops = crate::game::liveevents::drops::UiDropClass::load(big_root, &fe.career)?;
        Ok(fe)
    }

    fn of(data: DiscData, mut profile: Profile) -> Self {
        let DiscData { career, rules, tips, hint_records, globe: globe_data, .. } = data;
        let audio_defaults = data.audio_defaults;
        let pending_strings = ssx_assets::content::characters::career::port_strings(&career).into_iter().collect();
        let campaign_start = globe_data.as_ref().map_or_else(Default::default, |g| {
            let peaks = career.peaks.iter().map(|p| p.key).collect();
            ssx_assets::career::globe::focus::CampaignGlobe::start(&g.ui_drop_order, &peaks, &rules)
        });
        profile.campaign_globe.merge_start(&campaign_start);
        profile.own_campaign_riders(&rules);
        let snowboards = globe_data.as_ref().map(|g| g.snowboards.clone()).unwrap_or_default();
        let globe_scene = globe_data.map(globe::scene::GlobeScene::new);
        let drop_db = crate::game::drop_db::DropDb::of(&career);
        FrontEnd {
            career,
            rules,
            profile,
            screen: 0,
            fe_mode: 0,
            game_mode: -1,
            menu_selection: 0,
            boot: boot::BootFlow::new(),
            menu: menu::MainMenu::default(),
            globe: globe::Globe::default(),
            globe_scene,
            drop_db,
            scene_made: false,
            drop_db_post_due: false,
            equipment: equipment::Equipment::default(),
            loading: loading::Loading { tips, ..Default::default() },
            user: user::UserData::default(),
            dimmer: user::Dimmer::default(),
            online_pass: onlinepass::OnlinePass::default(),
            new_game: flow::NewGameHost::default(),
            movie: None,
            movie_queue: Default::default(),
            movie_skip: -1,
            render: movies::RenderLoop::default(),
            movie_stop: false,
            movie_seen: false,
            movie_end: false,
            movie_serial: 0,
            movie_finished_latch: false,
            progression: Default::default(),
            campaign_start,
            launch: None,
            free_ride_drop: None,
            session_rider: None,
            in_drop: false,
            last_success: None,
            current_drop: 0,
            last_result_drop: 0,
            hints: hint::Hints { records: hint_records },
            popups: data.popups,
            saveload: saveload::SaveLoad::default(),
            savemgr: savemgr::SaveManager::default(),
            executable: ssx_physics::executable::Executable::DISC,
            frame_state_due: false,
            frame_state: frame_state::FrameState::default(),
            frame_state_request: None,
            switching: false,
            front_end_pads: frame_state::FrontEndPads::default(),
            startup_pads: frame_state::PadRecords::default(),
            level_pads: frame_state::PadRecords::default(),
            be_loading: false,
            reader_on: true,
            reader_lock: 0,
            movie_frame: 0,
            pause: pause::Pause::default(),
            game_pause: pause::PauseManager::default(),
            simulation: false,
            pads: pads::Pads::default(),
            load_latches: flow::LoadLatches::default(),
            playtime: playtime::Playtime::default(),
            geocache_calls: Vec::new(),
            geotag_prices: None,
            change_gear: false,
            quit_to_main_menu: false,
            hud_ready_seen: false,
            camera_type: None,
            camera_restore: None,
            level_start: flow::LevelStart::default(),
            fader: fade::Fader::default(),
            fader_by_ride: false,
            network_session: false,
            range_movies: Default::default(),
            menu_focus: Default::default(),
            qol: Default::default(),
            button_icons: Default::default(),
            hidden: Default::default(),
            pending_strings,
            withheld_popups: Vec::new(),
            loop_fade_in: false,
            busy: busy::BusyIcon::default(),
            post_race: postrace::PostRaceMenu::default(),
            explore_list: explore::ExploreList::default(),
            quick_track: quicktrack::QuickTrack::default(),
            ui_drops: crate::game::liveevents::drops::UiDropClass::default(),
            awards: awards::Awards::default(),
            snowboards,
            revived: Vec::new(),
            recommend: recommend::Recommend::default(),
            level_lost: level_lost::LevelLost::default(),
            quit_back: quit_back::QuitBack::default(),
            settings: settings::Settings::default(),
            unlocks: Vec::new(),
            results_hint_wait: false,
            unlocks_hint_wait: false,
            requests: Vec::new(),
            ui_sounds: Vec::new(),
            messages: Vec::new(),
            audio_defaults,
            audio_store: audio_defaults,
            publish: Vec::new(),
            game_actions: Vec::new(),
            notifications: Default::default(),
            tutorial_pause: Default::default(),
            tutorial_ui: false,
            badges: Default::default(),
            friends: Default::default(),
            friend_screen: Default::default(),
            wall_menu: Default::default(),
            counters: Default::default(),
            server_activity: None,
            signin: Default::default(),
            results_run: None,
            level_messages: Vec::new(),
            race_interface: None,
            restart_reports: Default::default(),
            hub_status: 0,
            hub_logged_in_once: false,
            locker: Vec::new(),
            record_posts: Vec::new(),
            feed: Default::default(),
            boards: Default::default(),
            live_event_saves: 0,
            live_ride: Vec::new(),
            live_calls: Vec::new(),
            raceresults: raceresults::RaceResults::default(),
            explore_reposts: 0,
            live_posts: Vec::new(),
            globe_selection: crate::game::liveevents::screen::Selection::Other(0),
            live_request: 0,
            drop_start_done: false,
            welcome: Default::default(),
            exit_save: false,
            badge_progress: Default::default(),
            badge_awards: 0,
            achievements: Default::default(),
            achievement_notices: Default::default(),
            friend_events: Default::default(),
            event_riders: Default::default(),
            event_join: Default::default(),
            event_entry: Default::default(),
            event_share: Default::default(),
            achievement_mirror: Default::default(),
            achievements_changed: false,
            ride_stats: None,
            scripts: data.scripts,
            credits_text: data.credits_text,
            economy: crate::game::economy::Economy::new(data.dime),
            music: music::Music::with_songs(data.songs),
            ava: ava::Ava::default(),
            input_lock: 0,
            time: 0.0,
            updates: 0,
            log: Vec::new(),
            flow: Default::default(),
        }
    }

    #[cfg(any(test, feature = "testkit"))]
    pub fn without_data(career: CareerDb) -> Self {
        Self::of(DiscData { rules: career.rules(), career, ..Default::default() }, Profile::new())
    }

    pub fn note(&mut self, what: impl AsRef<str>) {
        self.log.push(format!("[{:7.2}] {}", self.time, ssx_core::text::Text::new(what.as_ref())));
    }

    pub fn mode_meta_update(&mut self) {
        if !self.load_latches.commit_due && self.game_mode == 3 {
            self.live_calls.push(crate::game::liveevents::front::Call::MetaUpdate);
        }
    }

    pub fn set_game_mode(&mut self, env: &mut FeEnv, mode: i64) {
        if mode == self.game_mode {
            return;
        }
        if self.game_mode == 3 {
            self.note(format!("FEModeChangedMessage {{3, {mode}}} → 0x82383A40: slot +0x54 (0x82425900)"));
            let notifications = env.ridernet.notifications().clone();
            env.live_events.0.leave(env.ridernet.online(), &notifications);
        }
        self.game_mode = mode;
    }

    pub fn pause_step(&mut self) -> Option<bool> {
        let edge = self.game_pause.update();
        if let Some(paused) = edge {
            let reasons: Vec<usize> = (0..pause::reason::COUNT).filter(|&r| self.game_pause.active[r]).collect();
            self.note(format!("pause manager: {} (reasons {reasons:x?})", if paused { "paused" } else { "running" }));
        }
        edge
    }

    pub fn popup_message(&mut self, kind: i32) {
        self.messages.push(FeMessage::HintShown(kind));
        let number = |n: i32| ActionParam { number: f64::from(n), ..Default::default() };
        let action = match kind {
            1 => ("HintTutorial", number(1)),
            0 | 2 => ("PopupTutorial", number(kind)),
            5 => ("PopupObjective", ActionParam::default()),
            7 => ("PopupNone", ActionParam::default()),
            _ => return,
        };
        self.game_actions.push((action.0.to_string(), action.1));
    }

    pub fn wall_refresh_message(&mut self) {
        self.game_actions.push((wallmenu::REFRESH.to_string(), ActionParam::default()));
    }

    pub fn play_sound(&mut self, id: i32) {
        match ava::intro::sound(self, id) {
            ava::intro::Sound::Play => {}
            ava::intro::Sound::Hide => {
                self.note(format!(
                    "FE manager play-sound {id}: the start screen's prompt, under the intro: not played"
                ));
                return;
            }
            ava::intro::Sound::Hold => {
                ava::intro::hold_sound(self, id);
                self.note(format!("FE manager play-sound {id}: under the intro, held for its hand-over"));
                return;
            }
        }
        self.note(format!("FE manager play-sound {id} (message 0xA80A89B7)"));
        self.ui_sounds.push(id);
    }

    pub fn go_to_screen(&mut self, env: &mut FeEnv, screen: u32) {
        let Some(event) = screens::nav_event(screen) else {
            self.note(format!("GoToScreen({screen:#x}): no nav event"));
            return;
        };
        self.go_to_screen_by(env, screen, event);
    }

    pub fn go_to_screen_by(&mut self, env: &mut FeEnv, screen: u32, event: &str) {
        if screens::writes_breadcrumb(screen) {
            let key = screens::SCREENS[screen as usize].2;
            let text = env.loc.text(key);
            env.values.set_str(0x33, text);
        }
        if let Some(id) = screen_sound(self.screen, screen) {
            self.play_sound(id);
        }
        self.set_screen(screen);
        globe::scene_screen(self, env);
        env.nav_events.push(event.to_string());
        self.note(format!("GoToScreen({screen:#x}) → {event}"));
    }

    pub(crate) fn set_screen(&mut self, screen: u32) {
        self.equipment.screen_changes(self.screen, screen);
        self.quit_back.screen_changes(screen);
        self.screen = screen;
    }

    pub fn construct(&mut self, values: &UiValues, provider: &str) {
        match provider {
            "globe" => globe::construct(self),
            "onlinepass" => onlinepass::construct(self),
            "gameactions" => crate::game::economy::moneypack::construct(self),
            "customevent" => globe::custom_event::construct(self, values),
            raceresults::PROVIDER => raceresults::construct(self),
            "notification" => {
                let n = &mut self.notifications;
                (n.request, n.current, n.live) = (0, None, true);
            }
            _ => {}
        }
    }

    fn achievements_port_update(&mut self, env: &mut FeEnv, dt: f32) {
        let notices_on = self.ava.options.kept.achievement_notices;
        for id in self.achievements.take_new() {
            self.achievements_changed = true;
            self.achievement_mirror.unlocked();
            if notices_on {
                self.achievement_notices.push(id);
            }
            self.note(format!("achievement {id:#04x} unlocked (recorded beside the profile)"));
        }
        self.achievement_notices.update(dt, notices_on);
        let me = env.ridernet.me().map(|u| u.id);
        let synced = self.achievement_mirror.update(dt, env.ridernet.online(), me, &mut self.achievements.unlocked);
        match synced {
            crate::game::achievements::mirror::Synced::Nothing => {}
            crate::game::achievements::mirror::Synced::Merged { added, changed } => {
                self.achievements_changed |= changed;
                self.note(format!("achievements: the account's set merged ({} new here)", added.len()));
            }
            crate::game::achievements::mirror::Synced::Failed(why) => {
                self.note(format!("achievements: the account's sync failed ({why}); sent again later"))
            }
        }
    }

    pub fn take_achievements_changed(&mut self) -> bool {
        std::mem::take(&mut self.achievements_changed)
    }

    pub fn update(&mut self, env: &mut FeEnv, dt: f64) {
        let head = self.update_head(env, dt);
        let head = self.update_head_ops(env, dt, head);
        let head = self.update_head_rest(env, dt, head);
        self.ride_frame_input(env);
        self.update_providers(env, dt, head);
    }

    pub fn update_head(&mut self, env: &mut FeEnv, dt: f64) -> UpdateHead {
        self.time += dt;
        self.updates += 1;
        if self.level_loading() {
            self.level_loading_first(env, dt);
            return UpdateHead { held: self.movie.is_some() };
        }
        self.globe.advance_free = !self.globe_scene.as_ref().is_some_and(|s| s.entity_busy());
        scripts::update(self, env, dt as f32);
        let held = self.movie.is_some();
        self.meta_update_first(env, dt);
        UpdateHead { held }
    }

    pub fn update_head_ops(&mut self, env: &mut FeEnv, dt: f64, head: UpdateHead) -> UpdateHead {
        if self.level_loading() {
            self.level_loading_ops(env);
        } else {
            self.meta_update_ops(env, dt);
        }
        head
    }

    pub fn update_head_rest(&mut self, env: &mut FeEnv, dt: f64, head: UpdateHead) -> UpdateHead {
        if !self.level_loading() {
            self.meta_update_second(env, dt);
        }
        self.reader_lock = self.input_lock;
        head
    }

    pub fn ride_frame_input(&mut self, env: &mut FeEnv) {
        use frame_state::FrameState;
        let start = match self.frame_state {
            FrameState::Startup => self.startup_pads.start_pressed(),
            FrameState::FrontEnd => self.front_end_pads.records.start_pressed(),
            FrameState::Level if !self.be_loading => {
                tutorial_pause::manager_update(self);
                // PORT(choice): while a network session's chat entry or quick chat is open (the port's own chat,
                // `ava::session::chat`) START is the entry's and does not reach 0x82380D30's pause; the console had no
                // chat in a level.
                self.level_pads.start_pressed() && !self.chat_holds_start()
            }
            FrameState::Level | FrameState::Loading => return,
        };
        pause::game_input(self, env, start);
    }

    pub(crate) fn chat_holds_start(&self) -> bool {
        #[cfg(feature = "net")]
        return ava::session::chat::held(self);
        #[cfg(not(feature = "net"))]
        false
    }

    pub fn update_providers(&mut self, env: &mut FeEnv, dt: f64, head: UpdateHead) {
        let fe = !self.movie_queued();
        if fe {
            boot::update(self, env, dt);
            menu::update(self, env);
            user::update(self, env);
            user::feed_update(self, env);
            onlinepass::update(self, env);
            crate::game::economy::moneypack::update(self, env);
            raceresults::update(self, env, dt);
            unlocks::update(self, env);
            loading::update(self, env, dt);
            equipment::update(self, env);
            pause::update(self, env);
            tutorial_pause::update(self, env);
            notify::update(self, env);
            music::update(self, env);
            wallmenu::update(self, env);
        }
        #[cfg(feature = "net")]
        if self.ava.hub.on {
            ava::browser::update(self, env);
            ava::options::update(self, env);
            ava::session::chat::update(self, env);
            ava::session::players::update(self);
        }
        ava::options::saved(self, env);
        ava::launcher::update(self);
        if self.ava.hub.on {
            ava::ridernet::update(self, env);
            ridernet::event_join::frame(self, env, dt as f32);
            ridernet::event_share::frame(self, env, dt as f32);
            ridernet::event_entry::front::frame(self, env, dt as f32);
            ava::events::update(self, env, dt);
        }
        ava::maps::update(self, env);
        ava::mods::update(self, env);
        quit_back::update(self, env);
        self.achievements_port_update(env, dt as f32);
        if head.held && self.movie.is_some() {
            self.movie_seen = true;
            if std::mem::take(&mut self.movie_end) {
                self.movie_finished(env);
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct UpdateHead {
    held: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_changes_play_their_sounds() {
        assert_eq!(screen_sound(screens::id::MAIN_MENU, screens::id::EQUIPMENT), Some(2));
        for from in [screens::id::EXPLORE_RANGE, screens::id::CAMPAIGN_RANGE, screens::id::GLOBAL_RANGE] {
            assert_eq!(screen_sound(from, screens::id::MAIN_MENU), Some(4));
        }
        assert_eq!(screen_sound(0x10, screens::id::MAIN_MENU), None);
        assert_eq!(screen_sound(screens::id::MAIN_MENU, screens::id::EXPLORE_RANGE), None);
    }
}
