use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value as Json;
use ssx_config::display::DisplaySettings;

#[cfg(feature = "net")]
use super::keyboard::{self, Outcome, Requester, TextRequest};
use super::port_settings::{Item, Page, PortSettings, WindowChoice, read_file};
use super::settings_writer::{Ask, Done, Popups, SettingsWriter};
use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::fe::{ActionParam, FeEnv, FrontEnd, settings};
use crate::game::loc::Localization;

pub const DP_MENU: &str = "dp_ava_options_menu";
pub const DP_MENU_INDEX: &str = "dp_ava_options_menu_index";
pub const DP_INIT: &str = "dp_ava_options_init";
pub const DP_COMMIT: &str = "dp_ava_options_commit";
pub const OPEN: &str = "go_to_ava_options";
#[cfg(feature = "net")]
pub const PROVIDER: &str = "avaoptions";
pub const POPUPS: Popups = Popups { broken: "ava_settings_broken", newer: "ava_settings_newer" };
const NEWER_BODY: &str = "TXT_AVA_SETTINGS_NEWER_BODY";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Game(i32),
    Port(Page),
    Launcher,
    #[cfg(feature = "net")]
    PlayerName,
    #[cfg(feature = "net")]
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphicsRequest {
    pub frame_limit: ssx_config::port_options::FrameLimit,
    pub resolution_scale: ssx_config::port_options::ResolutionScale,
    pub shadow_quality: ssx_config::port_options::ShadowQuality,
    pub bloom: bool,
    pub anti_aliasing: ssx_config::port_options::AntiAliasing,
    pub anisotropic_filtering: ssx_config::port_options::AnisotropicFiltering,
    pub ui_anti_aliasing: ssx_config::port_options::UiAntiAliasing,
}

impl GraphicsRequest {
    fn of(s: &PortSettings) -> GraphicsRequest {
        GraphicsRequest {
            frame_limit: s.frame_limit,
            resolution_scale: s.resolution_scale,
            shadow_quality: s.shadow_quality,
            bloom: s.bloom,
            anti_aliasing: s.anti_aliasing,
            anisotropic_filtering: s.anisotropic_filtering,
            ui_anti_aliasing: s.ui_anti_aliasing,
        }
    }
}

const BASE_CATEGORIES: [(Category, &str); 11] = [
    (Category::Game(1), "TXT_GAMEPLAY_SETTINGS"),
    (Category::Game(2), "TXT_AUDIO_SETTINGS"),
    (Category::Game(3), "TXT_VIDEO_CALIBRATION"),
    (Category::Port(Page::Display), "TXT_AVA_OPTIONS_DISPLAY"),
    (Category::Port(Page::Terrain), "TXT_AVA_OPTIONS_TERRAIN"),
    (Category::Port(Page::Graphics), "TXT_AVA_OPTIONS_GRAPHICS"),
    (Category::Port(Page::Effects), "TXT_AVA_OPTIONS_EFFECTS"),
    (Category::Port(Page::Sound), "TXT_AVA_OPTIONS_SOUND"),
    (Category::Port(Page::Movies), "TXT_AVA_OPTIONS_MOVIES"),
    (Category::Port(Page::Menus), "TXT_AVA_OPTIONS_MENUS"),
    (Category::Port(Page::Camera), "TXT_AVA_OPTIONS_CAMERA"),
];

const LAUNCHER: (Category, &str) = (Category::Launcher, "TXT_AVA_OPTIONS_LAUNCHER");

#[cfg(not(feature = "net"))]
pub const CATEGORIES: &[(Category, &str)] = &{
    let mut all = [LAUNCHER; BASE_CATEGORIES.len() + 1];
    let mut k = 0;
    while k < BASE_CATEGORIES.len() {
        all[k] = BASE_CATEGORIES[k];
        k += 1;
    }
    all
};
#[cfg(feature = "net")]
pub const CATEGORIES: &[(Category, &str)] = &{
    let mut all = [(Category::PlayerName, "TXT_AVA_OPTIONS_PLAYER_NAME"); BASE_CATEGORIES.len() + 6];
    let mut k = 0;
    while k < BASE_CATEGORIES.len() {
        all[k] = BASE_CATEGORIES[k];
        k += 1;
    }
    all[BASE_CATEGORIES.len() + 1] = (Category::Port(Page::Multiplayer), "TXT_AVA_OPTIONS_MULTIPLAYER");
    all[BASE_CATEGORIES.len() + 2] = (Category::Port(Page::Chat), "TXT_AVA_OPTIONS_CHAT");
    all[BASE_CATEGORIES.len() + 3] = (Category::Port(Page::ChatChannels), "TXT_AVA_OPTIONS_CHANNELS");
    all[BASE_CATEGORIES.len() + 4] = (Category::Blocked, "TXT_AVA_OPTIONS_BLOCKED");
    all[BASE_CATEGORIES.len() + 5] = LAUNCHER;
    all
};

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub file: Option<PathBuf>,
    pub settings: PortSettings,
    pub kept: PortSettings,
    pub asked: Option<PortSettings>,
    pub reads: u64,
    pub writer: Option<Arc<SettingsWriter>>,
    pub host_window: Option<WindowChoice>,
    pub host_refresh_mhz: Option<u32>,
    pub window_request: Option<DisplaySettings>,
    pub view_distance_request: Option<ssx_config::port_options::ViewDistance>,
    pub graphics_request: Option<GraphicsRequest>,
    pub perf_overlay_request: Option<ssx_config::port_options::PerfOverlay>,
    pub host_perf_overlay: ssx_config::port_options::PerfOverlay,
    pub host_graphics: ssx_config::port_options::GraphicsSupport,
    pub refused: Option<(String, &'static str, String)>,
    pub originals: PortSettings,
    pub page: Option<Page>,
    pub changed: bool,
    pub last: Option<usize>,
}

pub fn open(fe: &mut FrontEnd, env: &mut FeEnv) {
    reload(fe);
    env.nav_events.push(OPEN.into());
}

pub fn reload(fe: &mut FrontEnd) {
    if fe.ava.options.writer.as_ref().is_some_and(|w| w.writing())
        && let Some(asked) = fe.ava.options.asked.clone()
    {
        fe.note("options: the settings being written are shown");
        fe.ava.options.settings = asked;
        take_host(fe);
        return;
    }
    fe.ava.options.reads += 1;
    let Some(path) = fe.ava.options.file.clone() else {
        fe.note("options: no settings file named; the launcher's defaults shown");
        fe.ava.options.settings = PortSettings::default();
        fe.ava.options.kept = PortSettings::default();
        take_host(fe);
        return;
    };
    match read_file(&path) {
        Ok(m) => {
            let (s, problems) = PortSettings::from_json(&Json::Object(m));
            for p in problems {
                fe.note(format!("options: {p}"));
            }
            fe.ava.options.kept = s.clone();
            fe.ava.options.settings = s;
        }
        Err(e) => {
            fe.note(format!("options: ERROR {e:#}; the launcher's defaults shown"));
            fe.ava.options.settings = PortSettings::default();
            fe.ava.options.kept = PortSettings::default();
        }
    }
    take_host(fe);
}

fn take_host(fe: &mut FrontEnd) {
    let o = &mut fe.ava.options;
    o.settings.window = o.host_window.clone();
    o.kept.window = o.host_window.clone();
    (o.settings.refresh_mhz, o.kept.refresh_mhz) = (o.host_refresh_mhz, o.host_refresh_mhz);
    (o.settings.perf_overlay, o.kept.perf_overlay) = (o.host_perf_overlay, o.host_perf_overlay);
    (o.settings.graphics_support, o.kept.graphics_support) = (o.host_graphics, o.host_graphics);
}

pub fn tell_refresh(fe: &mut FrontEnd, mhz: Option<u32>) {
    let o = &mut fe.ava.options;
    if o.host_refresh_mhz == mhz {
        return;
    }
    o.host_refresh_mhz = mhz;
    for s in [&mut o.settings, &mut o.kept, &mut o.originals] {
        s.refresh_mhz = mhz;
    }
    if o.page.is_some_and(|p| p.items().contains(&Item::FrameLimit)) {
        fe.publish.push(format!("dp_{}", Item::FrameLimit.name()));
    }
}

pub fn tell_perf_overlay(fe: &mut FrontEnd, level: ssx_config::port_options::PerfOverlay) {
    let o = &mut fe.ava.options;
    if o.host_perf_overlay == level {
        return;
    }
    o.host_perf_overlay = level;
    for s in [&mut o.settings, &mut o.kept, &mut o.originals] {
        s.perf_overlay = level;
    }
    if o.page.is_some_and(|p| p.items().contains(&Item::PerfOverlay)) {
        fe.publish.push(format!("dp_{}", Item::PerfOverlay.name()));
    }
}

pub fn tell_graphics_support(fe: &mut FrontEnd, support: ssx_config::port_options::GraphicsSupport) {
    let o = &mut fe.ava.options;
    if o.host_graphics == support {
        return;
    }
    o.host_graphics = support;
    for s in [&mut o.settings, &mut o.kept, &mut o.originals] {
        s.graphics_support = support;
    }
    fe.publish.extend(o.page.map_or(&[][..], Page::items).iter().map(|i| format!("dp_{}", i.name())));
}

pub fn activate(fe: &mut FrontEnd, view_model: &str) {
    if view_model == "avaoptionspage" {
        take_host(fe);
        fe.ava.options.originals = fe.ava.options.settings.clone();
        fe.ava.options.changed = false;
        fe.publish.extend([DP_INIT.into(), DP_COMMIT.into()]);
        let page = fe.ava.options.page.map_or(&[][..], Page::items);
        fe.publish.extend(page.iter().map(|i| format!("dp_{}", i.name())));
    } else {
        fe.ava.options.page = None;
        fe.publish.extend([DP_MENU.into(), DP_MENU_INDEX.into()]);
    }
}

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str, param: &ActionParam) {
    match action {
        "A_AvaOptionsCategory" => {
            let k = param.number;
            if k == CATEGORIES.len() as f64 && fe.ava.mods.listed() {
                fe.ava.options.last = Some(CATEGORIES.len());
                super::mods::open(fe, env, super::mods::Origin::Options);
                return;
            }
            let Some(&(cat, _)) = (k.is_finite() && k >= 0.0).then(|| CATEGORIES.get(k as usize)).flatten() else {
                fe.note(format!("options: no category {k}"));
                return;
            };
            fe.ava.options.last = Some(k as usize);
            match cat {
                Category::Game(c) => {
                    env.values.set_int(settings::CATEGORY, c);
                    env.values.set_bool(settings::IN_PAUSE_MENU, false);
                    let event = if c == 3 { "go_to_ava_options_calibration" } else { "go_to_ava_options_game" };
                    env.nav_events.push(event.into());
                }
                Category::Port(p) => {
                    fe.ava.options.page = Some(p);
                    env.nav_events.push("go_to_ava_options_page".into());
                }
                Category::Launcher => env.nav_events.push(super::launcher::OPEN.into()),
                #[cfg(feature = "net")]
                Category::Blocked => super::session::chat::people::open_blocked(fe, env),
                #[cfg(feature = "net")]
                Category::PlayerName => {
                    let saving = fe.ava.profile.saving().map(str::to_owned);
                    let initial = saving.or_else(|| super::profile::stored_name(fe)).unwrap_or_default();
                    let req = TextRequest {
                        requester: Requester::Provider(PROVIDER),
                        title: "TXT_AVA_PLAYER_NAME_TITLE".into(),
                        max_len: ssx_net_proto::name::MAX_PLAYER_NAME_CHARS,
                        password: false,
                        initial,
                        page: keyboard::Page::Letters,
                        line: false,
                    };
                    if let Err(e) = keyboard::request(fe, env, req) {
                        fe.note(format!("options: the keyboard: {e}"));
                    }
                }
            }
        }
        "A_AvaOptionsBack" => env.nav_events.push("ava_options_close".into()),
        _ => {}
    }
}

pub fn data_action(fe: &mut FrontEnd, env: &mut FeEnv, dp: &str, action: &str, _param: &ActionParam) {
    if dp == DP_COMMIT {
        match action {
            "A_GameAdvanceScreen" => {
                if fe.ava.options.changed {
                    save(fe, POPUPS);
                }
                env.nav_events.push("ava_options_menu".into());
            }
            "A_GamePreviousScreen" if fe.ava.options.changed => {
                env.nav_events.push("go_to_exit_settings_without_save_popup".into());
            }
            "A_GamePreviousScreen" => env.nav_events.push("ava_options_menu".into()),
            "A_SettingsResetToDefault" => env.nav_events.push("ava_options_reset".into()),
            _ => {}
        }
        return;
    }
    let next = match action {
        "A_TogglePreviousItem" => false,
        "A_ToggleNextItem" => true,
        _ => return,
    };
    let page = fe.ava.options.page.map_or(&[][..], Page::items);
    let Some(item) = Item::of_dp(dp).filter(|i| page.contains(i)) else { return };
    if !item.enabled(&fe.ava.options.settings) {
        fe.play_sound(8);
        return;
    }
    if item.step(&mut fe.ava.options.settings, next) {
        fe.ava.options.changed = true;
        fe.note(format!("options: {} = {}", item.name(), item.label(&fe.ava.options.settings, env.loc)));
        fe.play_sound(7);
    } else {
        fe.play_sound(8);
    }
    fe.publish.extend(page.iter().map(|i| format!("dp_{}", i.name())));
}

pub fn nav_action(fe: &mut FrontEnd, env: &mut FeEnv, name: &str) -> bool {
    let page = fe.ava.options.page.map_or(&[][..], Page::items);
    match name {
        "do_ava_options_discard" => {
            fe.ava.options.settings = fe.ava.options.originals.clone();
            fe.ava.options.changed = false;
            env.nav_events.push("ava_options_menu".into());
        }
        "do_ava_settings_replace" => match fe.ava.options.file.clone() {
            Some(path) => {
                let o = &fe.ava.options;
                let ask = Ask::Replace { base: o.kept.clone(), settings: o.settings.clone(), read: o.reads };
                ask_writer(fe, &path, ask);
            }
            None => fe.note("options: ERROR no settings file named"),
        },
        "do_ava_settings_keep" => {
            fe.note("options: the unreadable file is left as it is; the changes are not saved");
            super::launcher::not_saved(fe, None);
        }
        "do_ava_options_reset" => {
            let defaults = PortSettings::default();
            let mut s = fe.ava.options.settings.clone();
            for &i in page {
                i.reset(&mut s, &defaults);
            }
            if s != fe.ava.options.settings {
                fe.ava.options.settings = s;
                fe.ava.options.changed = true;
            }
            fe.publish.extend(page.iter().map(|i| format!("dp_{}", i.name())));
        }
        _ => return false,
    }
    true
}

pub(super) fn save(fe: &mut FrontEnd, popups: Popups) {
    if fe.ava.options.settings.range_movies != fe.ava.options.kept.range_movies {
        fe.range_movies = fe.ava.options.settings.range_movies;
        fe.note(format!("options: range movies {} from now on", fe.range_movies));
    }
    if fe.ava.options.settings.menu_focus != fe.ava.options.kept.menu_focus {
        fe.menu_focus = fe.ava.options.settings.menu_focus;
        fe.note(format!("options: menu focus {} from now on", fe.menu_focus));
    }
    if fe.ava.options.settings.qol != fe.ava.options.kept.qol {
        fe.qol = fe.ava.options.settings.qol;
        fe.note(format!("options: quality-of-life switches on {:?} from now on", fe.qol.on()));
    }
    if fe.ava.options.settings.button_icons != fe.ava.options.kept.button_icons {
        fe.button_icons = fe.ava.options.settings.button_icons;
        fe.note(format!("options: button icons {} from now on", fe.button_icons.name()));
    }
    let (now, kept) = (GraphicsRequest::of(&fe.ava.options.settings), GraphicsRequest::of(&fe.ava.options.kept));
    if now != kept {
        fe.ava.options.graphics_request = Some(now);
        fe.note(format!(
            "options: frame limit {}, resolution scale {}, shadows {}, bloom {}, anti-aliasing {}, anisotropic \
             filtering {}, menu and HUD anti-aliasing {} from now on",
            now.frame_limit,
            now.resolution_scale,
            now.shadow_quality,
            now.bloom,
            now.anti_aliasing,
            now.anisotropic_filtering,
            now.ui_anti_aliasing
        ));
    }
    if fe.ava.options.settings.perf_overlay != fe.ava.options.kept.perf_overlay {
        let p = fe.ava.options.settings.perf_overlay;
        fe.ava.options.perf_overlay_request = Some(p);
        fe.note(format!("options: performance overlay {p} from now on"));
    }
    if fe.ava.options.settings.view_distance != fe.ava.options.kept.view_distance {
        let v = fe.ava.options.settings.view_distance;
        fe.ava.options.view_distance_request = Some(v);
        fe.note(format!("options: view distance {} m from now on", v.meters()));
    }
    let o = &mut fe.ava.options;
    if o.settings.window != o.kept.window
        && let Some(w) = o.settings.window.clone()
    {
        o.window_request = Some(w.settings);
        o.kept.window = o.settings.window.clone();
        let line = format!(
            "options: the window's mode {} asked of the host",
            o.kept.window.as_ref().map_or("", |w| w.settings.mode.name())
        );
        fe.note(line);
    }
    let Some(path) = fe.ava.options.file.clone() else {
        fe.note("options: ERROR no settings file named: the changes are not saved");
        return;
    };
    let o = &fe.ava.options;
    let ask = Ask::Save { base: o.kept.clone(), settings: o.settings.clone(), read: o.reads, popups };
    ask_writer(fe, &path, ask);
}

// PORT(choice): `settings.json` (the launcher's file, the port's own settings) is written on a thread of its own
// (`settings_writer`) and the frame goes on; the console has no such file — its settings are the profile's, saved by
// the save library over frames with the "Saving" icon up.
fn ask_writer(fe: &mut FrontEnd, path: &Path, ask: Ask) {
    if fe.ava.options.writer.is_none() {
        match SettingsWriter::start(path.to_path_buf()) {
            Ok(w) => fe.ava.options.writer = Some(Arc::new(w)),
            Err(e) => {
                fe.note(format!("options: ERROR the settings' writer (a thread) did not start ({e}): not saved"));
                return;
            }
        }
    }
    let settings = match &ask {
        Ask::Save { settings, .. } | Ask::Replace { settings, .. } => settings.clone(),
    };
    if fe.ava.options.writer.as_ref().is_some_and(|w| w.ask(ask)) {
        fe.ava.options.asked = Some(settings);
        fe.note(format!("options: saving to {}", path.display()));
    } else {
        fe.note("options: ERROR the settings' writer has ended: the changes are not saved");
    }
}

pub fn saved(fe: &mut FrontEnd, env: &mut FeEnv) {
    let Some(w) = fe.ava.options.writer.clone() else { return };
    for done in w.take_done() {
        match done {
            Done::Saved { path, settings, read } => {
                if read == fe.ava.options.reads {
                    fe.ava.options.kept = settings;
                }
                fe.note(format!("options: saved to {}", path.display()));
            }
            Done::Replaced { path, aside, settings, read } => {
                if read == fe.ava.options.reads {
                    fe.ava.options.kept = settings;
                }
                fe.note(format!("options: the old file kept as {}; saved to {}", aside.display(), path.display()));
            }
            Done::Unreadable { path, why, popup } => {
                fe.note(format!("options: {} could not be read ({why}): asking before it is replaced", path.display()));
                let body = env.loc.format("TXT_AVA_SETTINGS_BROKEN_BODY", &[&path.display().to_string(), &why]);
                let glyphs = fe.ava.glyphs.clone();
                env.values.set_str(crate::game::fe::popup::POPUP_BODY, super::shown(&body, glyphs.as_ref()));
                env.nav_events.push(popup.into());
            }
            Done::Newer { path, newer, popup } => {
                fe.note(format!("options: {}: {newer}; the changes are not saved", path.display()));
                let (found, reads) = (newer.found.to_string(), newer.reads.to_string());
                let body = env.loc.format(NEWER_BODY, &[&path.display().to_string(), &found, &reads]);
                let glyphs = fe.ava.glyphs.clone();
                env.values.set_str(crate::game::fe::popup::POPUP_BODY, super::shown(&body, glyphs.as_ref()));
                env.nav_events.push(popup.into());
                super::launcher::not_saved(fe, None);
            }
            Done::Failed(e) => {
                fe.note(format!("options: ERROR {e}"));
                super::launcher::not_saved(fe, Some(e));
            }
        }
    }
    if !w.writing() {
        fe.ava.options.asked = None;
    }
}

#[cfg(feature = "net")]
pub fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    let Some(Outcome::Done(text)) = keyboard::take_result(fe, PROVIDER) else { return };
    match ssx_net_proto::name::player_name(&text) {
        Ok(name) => match super::profile::save_name(fe, &name, super::profile::Asker::Options) {
            Ok(super::profile::Saved::Asked) => {
                fe.note(format!("options: player name {name:?}: saving to the profile list"));
                fe.ava.options.refused = None;
                fe.publish.push(DP_MENU.into());
            }
            Ok(saved) => {
                fe.note(format!("options: player name {name:?} ({saved:?})"));
                let settings = saved == super::profile::Saved::Settings;
                super::name_prompt::confirm(fe, name, &saved);
                if settings {
                    save(fe, POPUPS);
                }
                fe.publish.push(DP_MENU.into());
            }
            Err(e) => {
                let (key, why) = super::profile::refusal(&e);
                refuse(fe, env, &name, key, &why);
            }
        },
        Err(e) => refuse(fe, env, &text, "TXT_AVA_PLAYER_NAME_REFUSED", &e.to_string()),
    }
}

#[cfg(feature = "net")]
pub fn renamed(fe: &mut FrontEnd, answer: super::profile::Answer) {
    match answer.result {
        Ok(name) => {
            fe.note(format!("options: player name {name:?} saved to the profile list"));
            fe.ava.options.refused = None;
            let saved = super::profile::Saved::Profile(name.clone());
            super::name_prompt::confirm(fe, name, &saved);
        }
        Err((key, why)) => fe.ava.options.refused = Some((answer.asked, key, why)),
    }
    fe.publish.push(DP_MENU.into());
}

#[cfg(feature = "net")]
pub fn show_refused(fe: &mut FrontEnd, env: &mut FeEnv) {
    if let Some((text, key, why)) = fe.ava.options.refused.take() {
        refuse(fe, env, &text, key, &why);
    }
}

#[cfg(feature = "net")]
fn refuse(fe: &mut FrontEnd, env: &mut FeEnv, text: &str, key: &str, why: &str) {
    fe.note(format!("options: player name {text:?} refused ({key}): {why}"));
    let body = env.loc.format(key, &[why]);
    let glyphs = fe.ava.glyphs.clone();
    env.values.set_str(crate::game::fe::popup::POPUP_BODY, super::shown(&body, glyphs.as_ref()));
    env.nav_events.push("ava_options_message".into());
}

pub fn build(fe: &FrontEnd, cx: &mut Ctx, loc: &mut Localization, dp: &str) -> Option<Value> {
    let o = &fe.ava.options;
    match dp {
        DP_MENU => {
            let mut out = Vec::new();
            for (k, (cat, key)) in CATEGORIES.iter().enumerate() {
                let it = Value::Object(cx.new_object());
                let text = match cat {
                    // PORT(choice): the row names the setting only ("Player Name"; a rename under way: "Player Name
                    // (saving)"); the name itself is the header's (`USER_gamertag`, UI 0x22B, which the sign-in and a
                    // saved rename write) and the keyboard's first text: in the cell's 394-px title field
                    // (`ListMenuCellLarge`, DIN Mittelschrift 30) "Player Name: " and 20 characters
                    // (`MAX_PLAYER_NAME_CHARS`) measured up to about 560 px and were cut; the game has no such row.
                    #[cfg(feature = "net")]
                    Category::PlayerName => {
                        let label = loc.text(key);
                        match fe.ava.profile.saving() {
                            Some(_) => loc.format("TXT_AVA_PLAYER_NAME_SAVING", &[&label]),
                            None => label,
                        }
                    }
                    Category::Launcher if fe.ava.launcher.news() => loc.text("TXT_AVA_OPTIONS_LAUNCHER_NEW"),
                    _ => loc.text(key),
                };
                let _ = cx.set_member(&it, "strItem", Value::str(&text));
                let _ = cx.set_member(&it, "bEnabled", Value::Bool(true));
                let _ = cx.set_member(&it, "bFocusable", Value::Bool(true));
                let _ = cx.set_member(&it, "eventAdvance", Value::str("A_AvaOptionsCategory"));
                let _ = cx.set_member(&it, "eventAdvanceParam", Value::Number(k as f64));
                let _ = cx.set_member(&it, "eventBack", Value::str("A_AvaOptionsBack"));
                out.push(it);
            }
            // PORT(choice): while a package has a menu (modding API level 2) the Options list a last row, Mods, that
            // opens the packages' menus (`mods`); the game's settings menu has its three categories only.
            if fe.ava.mods.listed() {
                let it = Value::Object(cx.new_object());
                let _ = cx.set_member(&it, "strItem", Value::str(&loc.text("TXT_AVA_OPTIONS_MODS")));
                let _ = cx.set_member(&it, "bEnabled", Value::Bool(true));
                let _ = cx.set_member(&it, "bFocusable", Value::Bool(true));
                let _ = cx.set_member(&it, "eventAdvance", Value::str("A_AvaOptionsCategory"));
                let _ = cx.set_member(&it, "eventAdvanceParam", Value::Number(CATEGORIES.len() as f64));
                let _ = cx.set_member(&it, "eventBack", Value::str("A_AvaOptionsBack"));
                out.push(it);
            }
            Some(Value::Object(cx.new_array(out)))
        }
        // PORT(choice): the port's menu follows the game's menus' option "Menus" (the first row, or the row last
        // picked); the original has no such menu.
        DP_MENU_INDEX => {
            let row = match fe.menu_focus {
                ssx_config::port_options::MenuFocus::FirstItem => None,
                ssx_config::port_options::MenuFocus::LastItem => {
                    o.last.filter(|&k| k < CATEGORIES.len() + usize::from(fe.ava.mods.listed()))
                }
            };
            Some(Value::Number(row.unwrap_or(0) as f64))
        }
        DP_INIT => {
            let v = Value::Object(cx.new_object());
            let _ = cx.set_member(&v, "doneButtonLabel", Value::str(&loc.text("TXT_SETTINGS_SAVE")));
            let _ = cx.set_member(&v, "isFromPauseMenu", Value::Bool(false));
            let names: Vec<Value> = o.page.map_or(&[][..], Page::items).iter().map(|i| Value::str(i.name())).collect();
            let names = Value::Object(cx.new_array(names));
            let _ = cx.set_member(&v, "settingsItems", names);
            let _ = cx.set_member(&v, "showDescription", Value::Bool(true));
            let note = o.page.map_or("TXT_AVA_OPTIONS_NEXT_START", Page::note);
            let _ = cx.set_member(&v, "descriptionText", Value::str(&loc.text(note)));
            Some(v)
        }
        DP_COMMIT => Some(Value::Object(cx.new_object())),
        _ => {
            let item = Item::of_dp(dp)?;
            let v = Value::Object(cx.new_object());
            let _ = cx.set_member(&v, "label", Value::str(&item.label(&o.settings, loc)));
            let _ = cx.set_member(&v, "bEnabled", Value::Bool(item.enabled(&o.settings)));
            let _ = cx.set_member(&v, "title", Value::str(&loc.text(item.title())));
            Some(v)
        }
    }
}
