use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{Map, Value as Json};
use ssx_config::display::{DisplaySettings, WindowMode};
use ssx_config::port_options::{
    AnisotropicFiltering, AntiAliasing, ButtonIcons, Fps, FrameLimit, GraphicsLevers, GraphicsPreset, GraphicsSupport,
    MenuFocus, PerfOverlay, Qol, RETIRED_MEMBERS, RangeMovies, ResolutionScale, ShadowQuality, UiAntiAliasing,
    UiLevels, ViewDistance,
};

use super::chat_settings::{ChatSettings, Choice};
use crate::game::loc::Localization;

pub const MAX_FILE: u64 = ssx_config::settings_file::MAX_FILE;

// PORT(choice): "Player", the port's offline gamertag (`USER_gamertag`); the player sets a name in Options, Player
// Name; the console's gamertag comes from Xbox Live.
pub const DEFAULT_PLAYER_NAME: &str = "Player";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Music {
    #[default]
    Auto,
    DeadlyDescent,
    Licensed,
    Off,
}

const RANGE_MOVIES: [(RangeMovies, &str); 2] = [
    (RangeMovies::EveryTime, "TXT_AVA_OPT_RANGE_MOVIES_EVERY_TIME"),
    (RangeMovies::FirstTimeOnly, "TXT_AVA_OPT_RANGE_MOVIES_FIRST_TIME_ONLY"),
];
const PERF_OVERLAYS: [(PerfOverlay, &str); 4] = [
    (PerfOverlay::Off, "TXT_OFF"),
    (PerfOverlay::Fps, "TXT_AVA_OPT_PERF_OVERLAY_FPS"),
    (PerfOverlay::FrameTime, "TXT_AVA_OPT_PERF_OVERLAY_FRAME_TIME"),
    (PerfOverlay::Detailed, "TXT_AVA_OPT_PERF_OVERLAY_DETAILED"),
];

const MENU_FOCUS: [(MenuFocus, &str); 2] = [
    (MenuFocus::FirstItem, "TXT_AVA_OPT_MENU_FOCUS_FIRST_ITEM"),
    (MenuFocus::LastItem, "TXT_AVA_OPT_MENU_FOCUS_LAST_ITEM"),
];
const BUTTON_ICONS: [(ButtonIcons, &str); 2] = [
    (ButtonIcons::Xbox360, "TXT_AVA_OPT_BUTTON_ICONS_XBOX360"),
    (ButtonIcons::PlayStation3, "TXT_AVA_OPT_BUTTON_ICONS_PLAYSTATION3"),
];
const PRESETS: [(GraphicsPreset, &str); 4] = [
    (GraphicsPreset::Original, "TXT_AVA_OPT_PRESET_ORIGINAL"),
    (GraphicsPreset::High, "TXT_AVA_OPT_PRESET_HIGH"),
    (GraphicsPreset::Medium, "TXT_AVA_OPT_PRESET_MEDIUM"),
    (GraphicsPreset::Low, "TXT_AVA_OPT_PRESET_LOW"),
];
const SCALES: [(ResolutionScale, &str); 7] = [
    (ResolutionScale::Supersampling200, "TXT_AVA_OPT_SCALE_SS200"),
    (ResolutionScale::Supersampling133, "TXT_AVA_OPT_SCALE_SS133"),
    (ResolutionScale::Native, "TXT_AVA_OPT_SCALE_NATIVE"),
    (ResolutionScale::UltraQuality, "TXT_AVA_OPT_SCALE_ULTRA_QUALITY"),
    (ResolutionScale::Quality, "TXT_AVA_OPT_SCALE_QUALITY"),
    (ResolutionScale::Balanced, "TXT_AVA_OPT_SCALE_BALANCED"),
    (ResolutionScale::Performance, "TXT_AVA_OPT_SCALE_PERFORMANCE"),
];
const SHADOWS: [(ShadowQuality, &str); 3] = [
    (ShadowQuality::Original, "TXT_AVA_OPT_SHADOWS_ORIGINAL"),
    (ShadowQuality::Medium, "TXT_AVA_OPT_SHADOWS_MEDIUM"),
    (ShadowQuality::Low, "TXT_AVA_OPT_SHADOWS_LOW"),
];
const ANTI_ALIASINGS: [(AntiAliasing, &str); 6] = [
    (AntiAliasing::Off, "TXT_OFF"),
    (AntiAliasing::Fxaa, "TXT_AVA_OPT_AA_FXAA"),
    (AntiAliasing::SmaaLow, "TXT_AVA_OPT_AA_SMAA_LOW"),
    (AntiAliasing::SmaaMedium, "TXT_AVA_OPT_AA_SMAA_MEDIUM"),
    (AntiAliasing::SmaaHigh, "TXT_AVA_OPT_AA_SMAA_HIGH"),
    (AntiAliasing::SmaaUltra, "TXT_AVA_OPT_AA_SMAA_ULTRA"),
];
const MUSICS: [(Music, &str, &str); 4] = [
    (Music::Auto, "Auto", "TXT_AVA_OPT_MUSIC_AUTO"),
    (Music::DeadlyDescent, "DeadlyDescent", "TXT_AVA_OPT_MUSIC_DEADLY_DESCENT"),
    (Music::Licensed, "Licensed", "TXT_AVA_OPT_MUSIC_LICENSED"),
    (Music::Off, "Off", "TXT_OFF"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct PortSettings {
    pub subdivide: u32,
    pub view_distance: ViewDistance,
    pub skip_launcher: bool,
    pub check_at_start: bool,
    pub vsync: bool,
    pub frame_limit: FrameLimit,
    pub frame_limit_custom: Option<Fps>,
    pub refresh_mhz: Option<u32>,
    pub perf_overlay: PerfOverlay,
    pub resolution_scale: ResolutionScale,
    pub shadow_quality: ShadowQuality,
    pub bloom: bool,
    pub anti_aliasing: AntiAliasing,
    pub anisotropic_filtering: AnisotropicFiltering,
    pub ui_anti_aliasing: UiAntiAliasing,
    pub graphics_support: GraphicsSupport,
    pub particles: bool,
    pub snow_tracks: bool,
    pub local_lights: bool,
    pub game_post: bool,
    pub game_sky: bool,
    pub music: Music,
    pub music_volume: f32,
    pub sfx: bool,
    pub sfx_volume: f32,
    pub range_movies: RangeMovies,
    pub menu_focus: MenuFocus,
    pub button_icons: ButtonIcons,
    pub hud_layout: crate::game::hud::layout::HudLayout,
    pub achievement_notices: bool,
    // PORT(choice): on by default: a room holds only players of the same event, every line can be reported, and the
    // staff can mute; the console had no text chat here.
    pub ridernet_chat: bool,
    pub chat: ChatSettings,
    // PORT(choice): on by default, as the online status friends see has no switch either; off, the service tells
    // friends neither the event nor the ride's session. The console showed friends an Xbox Live status, whose privacy
    // was the console's own setting.
    pub show_my_event: bool,
    pub qol: Qol,
    #[cfg(feature = "net")]
    pub player_name: Option<String>,
    #[cfg(feature = "net")]
    pub resources: super::resource_settings::ResourceSettings,
    pub window: Option<WindowChoice>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowChoice {
    pub settings: DisplaySettings,
    pub exclusive: bool,
    pub borderless: bool,
}

impl Default for PortSettings {
    fn default() -> Self {
        PortSettings {
            subdivide: ssx_assets::subdiv::GAME_LEVELS as u32,
            view_distance: ViewDistance::ORIGINAL,
            skip_launcher: false,
            check_at_start: true,
            vsync: true,
            frame_limit: FrameLimit::Off,
            frame_limit_custom: None,
            refresh_mhz: None,
            perf_overlay: PerfOverlay::Off,
            resolution_scale: ResolutionScale::Native,
            shadow_quality: ShadowQuality::Original,
            bloom: true,
            anti_aliasing: AntiAliasing::Fxaa,
            anisotropic_filtering: AnisotropicFiltering::Off,
            ui_anti_aliasing: UiAntiAliasing::Off,
            graphics_support: GraphicsSupport::default(),
            particles: true,
            snow_tracks: true,
            local_lights: true,
            game_post: true,
            game_sky: true,
            music: Music::Auto,
            music_volume: 1.0,
            sfx: true,
            sfx_volume: 1.0,
            range_movies: RangeMovies::EveryTime,
            menu_focus: MenuFocus::FirstItem,
            button_icons: ButtonIcons::Xbox360,
            hud_layout: Default::default(),
            achievement_notices: true,
            ridernet_chat: true,
            chat: ChatSettings::default(),
            show_my_event: true,
            qol: Qol::default(),
            #[cfg(feature = "net")]
            player_name: None,
            #[cfg(feature = "net")]
            resources: Default::default(),
            window: None,
        }
    }
}

fn read_choice<C: Choice>(m: &Map<String, Json>, to: &mut C, bad: &mut impl FnMut(&str)) {
    if let Some(x) = m.get(C::MEMBER) {
        match x.as_str().and_then(C::from_name) {
            Some(v) => *to = v,
            None => bad(C::MEMBER),
        }
    }
}

fn write_choice<C: Choice>(m: &mut Map<String, Json>, value: C) {
    m.insert(C::MEMBER.into(), Json::String(value.name().into()));
}

pub const SUBDIVIDE_MAX: u32 = 3;

impl PortSettings {
    pub fn levers(&self) -> GraphicsLevers {
        GraphicsLevers {
            resolution_scale: self.resolution_scale,
            shadow_quality: self.shadow_quality,
            bloom: self.bloom,
            anti_aliasing: self.anti_aliasing,
            view_distance: self.view_distance,
            anisotropic_filtering: self.anisotropic_filtering,
            ui_anti_aliasing: self.ui_anti_aliasing,
        }
    }

    pub fn set_levers(&mut self, l: GraphicsLevers) {
        self.resolution_scale = l.resolution_scale;
        self.shadow_quality = l.shadow_quality;
        self.bloom = l.bloom;
        self.anti_aliasing = l.anti_aliasing;
        self.view_distance = l.view_distance;
        self.anisotropic_filtering = l.anisotropic_filtering;
        self.ui_anti_aliasing = l.ui_anti_aliasing;
    }

    pub fn from_json(v: &Json) -> (PortSettings, Vec<String>) {
        let mut s = PortSettings::default();
        let mut problems = Vec::new();
        let Some(m) = v.as_object() else {
            return (s, vec!["settings.json is not an object".into()]);
        };
        let mut bad = |k: &str| problems.push(format!("settings.json: `{k}` has a value the launcher cannot read"));
        if let Some(x) = m.get("subdivide") {
            match x.as_u64().filter(|&n| n <= u64::from(u32::MAX)) {
                Some(n) => s.subdivide = n as u32,
                None => bad("subdivide"),
            }
        }
        if let Some(x) = m.get(ViewDistance::MEMBER) {
            match x.as_f64().and_then(ViewDistance::nearest) {
                Some(v) => s.view_distance = v,
                None => bad(ViewDistance::MEMBER),
            }
        }
        if let Some(x) = m.get(FrameLimit::MEMBER) {
            match FrameLimit::from_json(x) {
                Some(v) => s.frame_limit = v,
                None => bad(FrameLimit::MEMBER),
            }
        }
        if let Some(x) = m.get(FrameLimit::CUSTOM_MEMBER) {
            match Fps::from_json(x) {
                Some(v) => s.frame_limit_custom = Some(v),
                None => bad(FrameLimit::CUSTOM_MEMBER),
            }
        }
        if let Some(x) = m.get(ResolutionScale::MEMBER) {
            match x.as_str().and_then(ResolutionScale::from_name) {
                Some(v) => s.resolution_scale = v,
                None => bad(ResolutionScale::MEMBER),
            }
        }
        if let Some(x) = m.get(ShadowQuality::MEMBER) {
            match x.as_str().and_then(ShadowQuality::from_name) {
                Some(v) => s.shadow_quality = v,
                None => bad(ShadowQuality::MEMBER),
            }
        }
        if let Some(x) = m.get(AnisotropicFiltering::MEMBER) {
            match x.as_str().and_then(AnisotropicFiltering::from_name) {
                Some(v) => s.anisotropic_filtering = v,
                None => bad(AnisotropicFiltering::MEMBER),
            }
        }
        if let Some(x) = m.get(UiAntiAliasing::MEMBER) {
            match x.as_str().and_then(UiAntiAliasing::from_name) {
                Some(v) => s.ui_anti_aliasing = v,
                None => bad(UiAntiAliasing::MEMBER),
            }
        }
        let (anti_aliasing, unread) =
            AntiAliasing::from_members(m.get(AntiAliasing::MEMBER), m.get(AntiAliasing::OLD_MEMBER));
        s.anti_aliasing = anti_aliasing;
        unread.into_iter().for_each(&mut bad);
        if let Some(x) = m.get("music") {
            match MUSICS.iter().find(|(_, n, _)| x.as_str() == Some(n)) {
                Some(&(v, _, _)) => s.music = v,
                None => bad("music"),
            }
        }
        if let Some(x) = m.get(RangeMovies::MEMBER) {
            match x.as_str().and_then(RangeMovies::from_name) {
                Some(v) => s.range_movies = v,
                None => bad(RangeMovies::MEMBER),
            }
        }
        if let Some(x) = m.get(PerfOverlay::MEMBER) {
            match x.as_str().and_then(PerfOverlay::from_name) {
                Some(v) => s.perf_overlay = v,
                None => bad(PerfOverlay::MEMBER),
            }
        }
        if let Some(x) = m.get(MenuFocus::MEMBER) {
            match x.as_str().and_then(MenuFocus::from_name) {
                Some(v) => s.menu_focus = v,
                None => bad(MenuFocus::MEMBER),
            }
        }
        if let Some(x) = m.get(ButtonIcons::MEMBER) {
            match x.as_str().and_then(ButtonIcons::from_name) {
                Some(v) => s.button_icons = v,
                None => bad(ButtonIcons::MEMBER),
            }
        }
        read_choice(m, &mut s.chat.typing, &mut bad);
        read_choice(m, &mut s.chat.background, &mut bad);
        read_choice(m, &mut s.chat.text_size, &mut bad);
        read_choice(m, &mut s.chat.line_time, &mut bad);
        read_choice(m, &mut s.chat.ride_lines, &mut bad);
        read_choice(m, &mut s.chat.whispers, &mut bad);
        for (k, field) in [
            (ssx_assets::launcher_start::SKIP, &mut s.skip_launcher),
            ("check_at_start", &mut s.check_at_start),
            ("vsync", &mut s.vsync),
            ("bloom", &mut s.bloom),
            ("particles", &mut s.particles),
            ("snow_tracks", &mut s.snow_tracks),
            ("local_lights", &mut s.local_lights),
            ("game_post", &mut s.game_post),
            ("game_sky", &mut s.game_sky),
            ("sfx", &mut s.sfx),
            ("achievement_notices", &mut s.achievement_notices),
            ("ridernet_chat", &mut s.ridernet_chat),
            ("chat_global", &mut s.chat.global),
            ("chat_shared_events", &mut s.chat.shared_events),
            ("chat_joins", &mut s.chat.joins),
            ("chat_times", &mut s.chat.times),
            ("chat_word_filter", &mut s.chat.word_filter),
            ("show_my_event", &mut s.show_my_event),
        ] {
            if let Some(x) = m.get(k) {
                match x.as_bool() {
                    Some(b) => *field = b,
                    None => bad(k),
                }
            }
        }
        for (k, field) in Qol::MEMBERS.into_iter().zip(s.qol.flags_mut()) {
            if let Some(x) = m.get(k) {
                match x.as_bool() {
                    Some(b) => *field = b,
                    None => bad(k),
                }
            }
        }
        for (k, field) in [("music_volume", &mut s.music_volume), ("sfx_volume", &mut s.sfx_volume)] {
            if let Some(x) = m.get(k) {
                match x.as_f64().filter(|f| f.is_finite()) {
                    Some(f) => *field = f as f32,
                    None => bad(k),
                }
            }
        }
        #[cfg(feature = "net")]
        if let Some(x) = m.get("player_name") {
            match x.as_str().map(ssx_net_proto::name::player_name) {
                Some(Ok(name)) if Some(name.as_str()) == x.as_str() => s.player_name = Some(name),
                _ => problems.push("settings.json: `player_name` is not a name the servers accept".into()),
            }
        }
        #[cfg(feature = "net")]
        {
            s.resources = super::resource_settings::ResourceSettings::from_json(m.get("resources"), &mut problems);
        }
        let layout = m.get(crate::game::hud::layout::MEMBER);
        s.hud_layout = crate::game::hud::layout::HudLayout::from_json(layout, &mut problems);
        (s, problems)
    }

    pub fn write_json(&self, m: &mut Map<String, Json>) {
        let music = MUSICS.iter().find(|x| x.0 == self.music).map_or("Auto", |x| x.1);
        m.insert("subdivide".into(), Json::from(self.subdivide));
        m.insert(ViewDistance::MEMBER.into(), Json::from(self.view_distance.meters()));
        m.insert("music".into(), Json::String(music.into()));
        m.insert(RangeMovies::MEMBER.into(), Json::String(self.range_movies.name().into()));
        m.insert(MenuFocus::MEMBER.into(), Json::String(self.menu_focus.name().into()));
        if self.button_icons == ButtonIcons::default() {
            m.remove(ButtonIcons::MEMBER);
        } else {
            m.insert(ButtonIcons::MEMBER.into(), Json::String(self.button_icons.name().into()));
        }
        if !self.hud_layout.is_default() {
            m.insert(crate::game::hud::layout::MEMBER.into(), self.hud_layout.to_json());
        }
        write_choice(m, self.chat.typing);
        write_choice(m, self.chat.background);
        write_choice(m, self.chat.text_size);
        write_choice(m, self.chat.line_time);
        write_choice(m, self.chat.ride_lines);
        write_choice(m, self.chat.whispers);
        m.insert(PerfOverlay::MEMBER.into(), Json::String(self.perf_overlay.name().into()));
        m.insert(FrameLimit::MEMBER.into(), self.frame_limit.to_json());
        if let Some(c) = self.frame_limit_custom {
            m.insert(FrameLimit::CUSTOM_MEMBER.into(), Json::from(c.get()));
        }
        m.insert(ResolutionScale::MEMBER.into(), Json::String(self.resolution_scale.name().into()));
        m.insert(ShadowQuality::MEMBER.into(), Json::String(self.shadow_quality.name().into()));
        m.insert(AnisotropicFiltering::MEMBER.into(), Json::String(self.anisotropic_filtering.name().into()));
        m.insert(UiAntiAliasing::MEMBER.into(), Json::String(self.ui_anti_aliasing.name().into()));
        m.insert(AntiAliasing::MEMBER.into(), Json::String(self.anti_aliasing.name().into()));
        m.insert(AntiAliasing::OLD_MEMBER.into(), Json::Bool(self.anti_aliasing.old_switch()));
        for (k, b) in [
            (ssx_assets::launcher_start::SKIP, self.skip_launcher),
            ("check_at_start", self.check_at_start),
            ("vsync", self.vsync),
            ("bloom", self.bloom),
            ("particles", self.particles),
            ("snow_tracks", self.snow_tracks),
            ("local_lights", self.local_lights),
            ("game_post", self.game_post),
            ("game_sky", self.game_sky),
            ("sfx", self.sfx),
            ("achievement_notices", self.achievement_notices),
            ("ridernet_chat", self.ridernet_chat),
            ("chat_global", self.chat.global),
            ("chat_shared_events", self.chat.shared_events),
            ("chat_joins", self.chat.joins),
            ("chat_times", self.chat.times),
            ("chat_word_filter", self.chat.word_filter),
            ("show_my_event", self.show_my_event),
        ] {
            m.insert(k.into(), Json::Bool(b));
        }
        for (k, b) in Qol::MEMBERS.into_iter().zip(self.qol.flags()) {
            m.insert(k.into(), Json::Bool(b));
        }
        for (k, f) in [("music_volume", self.music_volume), ("sfx_volume", self.sfx_volume)] {
            let v = f.to_string().parse::<f64>().unwrap_or(f64::from(f));
            m.insert(k.into(), Json::from(v));
        }
        #[cfg(feature = "net")]
        if let Some(name) = &self.player_name {
            m.insert("player_name".into(), Json::String(name.clone()));
        }
        #[cfg(feature = "net")]
        m.insert("resources".into(), self.resources.to_json());
    }
}

#[cfg(feature = "net")]
pub fn old_masters_line(m: &Map<String, Json>) -> Option<String> {
    m.contains_key("masters").then(|| {
        format!(
            "settings.json: `masters` is not read any more: the master server is fixed ({})",
            ssx_core::OFFICIAL_MASTER
        )
    })
}

#[derive(Debug)]
pub enum SaveError {
    Unreadable(String),
    Newer(ssx_files::newer::Newer),
    Io(anyhow::Error),
}

pub fn read_file(path: &Path) -> Result<Map<String, Json>> {
    ssx_config::settings_file::read_object(path)
}

pub fn save_file(path: &Path, kept: &PortSettings, s: &PortSettings) -> Result<(), SaveError> {
    use ssx_config::settings_file::{UpdateError, merge_changes, update_object};
    let (mut base, mut ours) = (Map::new(), Map::new());
    kept.write_json(&mut base);
    s.write_json(&mut ours);
    match update_object(path, |m| {
        merge_changes(m, &base, &ours, 2);
        for member in RETIRED_MEMBERS {
            m.remove(member);
        }
        Ok(())
    }) {
        Ok(_) => Ok(()),
        Err(UpdateError::Unreadable(why)) => Err(SaveError::Unreadable(why)),
        Err(UpdateError::Newer(newer)) => Err(SaveError::Newer(newer)),
        Err(UpdateError::Failed(e)) => Err(SaveError::Io(e.context(format!("writing {}", path.display())))),
    }
}

pub fn replace_unreadable(path: &Path, s: &PortSettings) -> Result<std::path::PathBuf> {
    let format = ssx_config::settings_file::FORMAT;
    ssx_files::newer::Syntax::Json.check_file(path, format).with_context(|| path.display().to_string())?;
    let aside = super::files::move_aside(path).with_context(|| format!("moving {} aside", path.display()))?;
    let mut m = Map::new();
    s.write_json(&mut m);
    ssx_config::settings_file::update_object(path, |file| {
        file.extend(m);
        Ok(())
    })
    .map_err(|e| anyhow::anyhow!("writing {}: {e}", path.display()))?;
    Ok(aside)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    WindowMode,
    RenderResolution,
    Subdivide,
    ViewDistance,
    Vsync,
    FrameLimit,
    PerfOverlay,
    Preset,
    ResolutionScale,
    ShadowQuality,
    Bloom,
    AntiAliasing,
    AnisotropicFiltering,
    UiAntiAliasing,
    Particles,
    SnowTracks,
    LocalLights,
    Post,
    Sky,
    Music,
    MusicVolume,
    Sfx,
    SfxVolume,
    RangeMovies,
    MenuFocus,
    CameraCycle,
    SmoothCloseCamera,
    KeepCamera,
    GlobeMemory,
    GearByPerk,
    ButtonIcons,
    AchievementNotices,
    #[cfg(feature = "net")]
    RiderNetChat,
    #[cfg(feature = "net")]
    ChatTyping,
    #[cfg(feature = "net")]
    ChatWordFilter,
    #[cfg(feature = "net")]
    ChatBackground,
    #[cfg(feature = "net")]
    ChatTextSize,
    #[cfg(feature = "net")]
    ChatLineTime,
    #[cfg(feature = "net")]
    ChatTimes,
    #[cfg(feature = "net")]
    ChatGlobal,
    #[cfg(feature = "net")]
    ChatSharedEvents,
    #[cfg(feature = "net")]
    ChatJoins,
    #[cfg(feature = "net")]
    ChatRideLines,
    #[cfg(feature = "net")]
    ChatWhispers,
    ShowMyEvent,
    #[cfg(feature = "net")]
    DownloadLimit,
    #[cfg(feature = "net")]
    ResourceCache,
    #[cfg(feature = "net")]
    ServerScripts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Display,
    Terrain,
    Graphics,
    Effects,
    Sound,
    Movies,
    Menus,
    Camera,
    #[cfg(feature = "net")]
    Multiplayer,
    #[cfg(feature = "net")]
    Chat,
    #[cfg(feature = "net")]
    ChatChannels,
}

impl Page {
    pub fn items(self) -> &'static [Item] {
        match self {
            Page::Display => {
                &[Item::WindowMode, Item::RenderResolution, Item::Vsync, Item::FrameLimit, Item::PerfOverlay]
            }
            Page::Terrain => &[Item::Subdivide],
            Page::Graphics => &[
                Item::Preset,
                Item::ResolutionScale,
                Item::ViewDistance,
                Item::ShadowQuality,
                Item::AnisotropicFiltering,
                Item::Bloom,
                Item::AntiAliasing,
                Item::UiAntiAliasing,
            ],
            Page::Effects => &[Item::Particles, Item::SnowTracks, Item::LocalLights, Item::Post, Item::Sky],
            Page::Sound => &[Item::Music, Item::MusicVolume, Item::Sfx, Item::SfxVolume],
            Page::Movies => &[Item::RangeMovies],
            Page::Menus => &[
                Item::MenuFocus,
                Item::GlobeMemory,
                Item::GearByPerk,
                Item::ButtonIcons,
                Item::AchievementNotices,
                Item::ShowMyEvent,
            ],
            Page::Camera => &[Item::CameraCycle, Item::SmoothCloseCamera, Item::KeepCamera],
            #[cfg(feature = "net")]
            Page::Multiplayer => &[Item::DownloadLimit, Item::ResourceCache, Item::ServerScripts],
            #[cfg(feature = "net")]
            Page::Chat => &[
                Item::RiderNetChat,
                Item::ChatWordFilter,
                Item::ChatTyping,
                Item::ChatTextSize,
                Item::ChatBackground,
                Item::ChatLineTime,
                Item::ChatTimes,
            ],
            #[cfg(feature = "net")]
            Page::ChatChannels => {
                &[Item::ChatGlobal, Item::ChatSharedEvents, Item::ChatJoins, Item::ChatRideLines, Item::ChatWhispers]
            }
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Page::Display => "TXT_AVA_OPTIONS_DISPLAY_NOTE",
            Page::Graphics => "TXT_AVA_OPTIONS_GRAPHICS_NOTE",
            Page::Movies => "TXT_AVA_OPTIONS_MOVIES_NOTE",
            Page::Menus => "TXT_AVA_OPTIONS_MENUS_NOTE",
            Page::Camera => "TXT_AVA_OPTIONS_CAMERA_NOTE",
            #[cfg(feature = "net")]
            Page::Multiplayer => "TXT_AVA_OPTIONS_NEXT_JOIN",
            #[cfg(feature = "net")]
            Page::Chat => "TXT_AVA_OPTIONS_CHAT_NOTE",
            #[cfg(feature = "net")]
            Page::ChatChannels => "TXT_AVA_OPTIONS_CHANNELS_NOTE",
            Page::Terrain | Page::Effects | Page::Sound => "TXT_AVA_OPTIONS_NEXT_START",
        }
    }
}

#[cfg(feature = "net")]
const NET_ITEMS: [Item; 15] = [
    Item::RiderNetChat,
    Item::ChatWordFilter,
    Item::ChatTyping,
    Item::ChatTextSize,
    Item::ChatBackground,
    Item::ChatLineTime,
    Item::ChatTimes,
    Item::ChatGlobal,
    Item::ChatSharedEvents,
    Item::ChatJoins,
    Item::ChatRideLines,
    Item::ChatWhispers,
    Item::DownloadLimit,
    Item::ResourceCache,
    Item::ServerScripts,
];
#[cfg(not(feature = "net"))]
const NET_ITEMS: [Item; 0] = [];

const ALL: [Item; 33] = [
    Item::WindowMode,
    Item::RenderResolution,
    Item::Subdivide,
    Item::ViewDistance,
    Item::Vsync,
    Item::FrameLimit,
    Item::PerfOverlay,
    Item::Preset,
    Item::ResolutionScale,
    Item::ShadowQuality,
    Item::Bloom,
    Item::AntiAliasing,
    Item::AnisotropicFiltering,
    Item::UiAntiAliasing,
    Item::Particles,
    Item::SnowTracks,
    Item::LocalLights,
    Item::Post,
    Item::Sky,
    Item::Music,
    Item::MusicVolume,
    Item::Sfx,
    Item::SfxVolume,
    Item::RangeMovies,
    Item::MenuFocus,
    Item::CameraCycle,
    Item::SmoothCloseCamera,
    Item::KeepCamera,
    Item::GlobeMemory,
    Item::GearByPerk,
    Item::ButtonIcons,
    Item::AchievementNotices,
    Item::ShowMyEvent,
];

// PORT(choice): the game's Options step the view distance through these stops (the launcher's slider through every
// 100 m); the console has no such setting.
const VIEW_DISTANCE_STOPS: [u32; 12] = [200, 300, 400, 500, 600, 800, 1000, 1500, 2000, 3000, 5000, 8000];

const RENDER_HEIGHTS: [Option<u32>; 7] = [None, Some(2160), Some(1440), Some(1080), Some(900), Some(720), Some(540)];

// PORT(choice): the launcher's volumes (0 … 1 in hundredths on its slider) are shown and stepped in tenths, as the
// game's own speech and effect volumes step 0 … 10 (`AUDIOSETTING_*`); a step from 0.37 goes to 0.3 or 0.4; the port's
// own setting, not the game's.
const VOLUME_STEPS: f32 = 10.0;

impl Item {
    pub fn name(self) -> &'static str {
        match self {
            Item::WindowMode => "ava_opt_window",
            Item::RenderResolution => "ava_opt_render_resolution",
            Item::Subdivide => "ava_opt_subdivide",
            Item::ViewDistance => "ava_opt_view_distance",
            Item::Vsync => "ava_opt_vsync",
            Item::FrameLimit => "ava_opt_frame_limit",
            Item::PerfOverlay => "ava_opt_perf_overlay",
            Item::Preset => "ava_opt_preset",
            Item::ResolutionScale => "ava_opt_resolution_scale",
            Item::ShadowQuality => "ava_opt_shadow_quality",
            Item::Bloom => "ava_opt_bloom",
            Item::AntiAliasing => "ava_opt_anti_aliasing",
            Item::AnisotropicFiltering => "ava_opt_anisotropic_filtering",
            Item::UiAntiAliasing => "ava_opt_ui_anti_aliasing",
            Item::Particles => "ava_opt_particles",
            Item::SnowTracks => "ava_opt_snow_tracks",
            Item::LocalLights => "ava_opt_local_lights",
            Item::Post => "ava_opt_post",
            Item::Sky => "ava_opt_sky",
            Item::Music => "ava_opt_music",
            Item::MusicVolume => "ava_opt_music_volume",
            Item::Sfx => "ava_opt_sfx",
            Item::SfxVolume => "ava_opt_sfx_volume",
            Item::RangeMovies => "ava_opt_range_movies",
            Item::MenuFocus => "ava_opt_menu_focus",
            Item::CameraCycle => "ava_opt_camera_cycle",
            Item::SmoothCloseCamera => "ava_opt_smooth_close_camera",
            Item::KeepCamera => "ava_opt_keep_camera",
            Item::GlobeMemory => "ava_opt_globe_memory",
            Item::GearByPerk => "ava_opt_gear_by_perk",
            Item::ButtonIcons => "ava_opt_button_icons",
            Item::AchievementNotices => "ava_opt_achievement_notices",
            Item::ShowMyEvent => "ava_opt_show_my_event",
            #[cfg(feature = "net")]
            Item::RiderNetChat => "ava_opt_ridernet_chat",
            #[cfg(feature = "net")]
            Item::ChatTyping => "ava_opt_chat_typing",
            #[cfg(feature = "net")]
            Item::ChatWordFilter => "ava_opt_chat_word_filter",
            #[cfg(feature = "net")]
            Item::ChatBackground => "ava_opt_chat_background",
            #[cfg(feature = "net")]
            Item::ChatTextSize => "ava_opt_chat_text_size",
            #[cfg(feature = "net")]
            Item::ChatLineTime => "ava_opt_chat_line_time",
            #[cfg(feature = "net")]
            Item::ChatTimes => "ava_opt_chat_times",
            #[cfg(feature = "net")]
            Item::ChatGlobal => "ava_opt_chat_global",
            #[cfg(feature = "net")]
            Item::ChatSharedEvents => "ava_opt_chat_shared_events",
            #[cfg(feature = "net")]
            Item::ChatJoins => "ava_opt_chat_joins",
            #[cfg(feature = "net")]
            Item::ChatRideLines => "ava_opt_chat_ride_lines",
            #[cfg(feature = "net")]
            Item::ChatWhispers => "ava_opt_chat_whispers",
            #[cfg(feature = "net")]
            Item::DownloadLimit => "ava_opt_download_limit",
            #[cfg(feature = "net")]
            Item::ResourceCache => "ava_opt_resource_cache",
            #[cfg(feature = "net")]
            Item::ServerScripts => "ava_opt_server_scripts",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Item::WindowMode => "TXT_AVA_OPT_WINDOW",
            Item::RenderResolution => "TXT_AVA_OPT_RENDER_RESOLUTION",
            Item::Subdivide => "TXT_AVA_OPT_SUBDIVIDE",
            Item::ViewDistance => "TXT_AVA_OPT_VIEW_DISTANCE",
            Item::Vsync => "TXT_AVA_OPT_VSYNC",
            Item::FrameLimit => "TXT_AVA_OPT_FRAME_LIMIT",
            Item::PerfOverlay => "TXT_AVA_OPT_PERF_OVERLAY",
            Item::Preset => "TXT_AVA_OPT_PRESET",
            Item::ResolutionScale => "TXT_AVA_OPT_RESOLUTION_SCALE",
            Item::ShadowQuality => "TXT_AVA_OPT_SHADOW_QUALITY",
            Item::Bloom => "TXT_AVA_OPT_BLOOM",
            Item::AntiAliasing => "TXT_AVA_OPT_ANTI_ALIASING",
            Item::AnisotropicFiltering => "TXT_AVA_OPT_ANISOTROPIC_FILTERING",
            Item::UiAntiAliasing => "TXT_AVA_OPT_UI_AA",
            Item::Particles => "TXT_AVA_OPT_PARTICLES",
            Item::SnowTracks => "TXT_AVA_OPT_SNOW_TRACKS",
            Item::LocalLights => "TXT_AVA_OPT_LOCAL_LIGHTS",
            Item::Post => "TXT_AVA_OPT_POST",
            Item::Sky => "TXT_AVA_OPT_SKY",
            Item::Music => "TXT_AVA_OPT_MUSIC",
            Item::MusicVolume => "TXT_AVA_OPT_MUSIC_VOLUME",
            Item::Sfx => "TXT_AVA_OPT_SFX",
            Item::SfxVolume => "TXT_AVA_OPT_SFX_VOLUME",
            Item::RangeMovies => "TXT_AVA_OPT_RANGE_MOVIES",
            Item::MenuFocus => "TXT_AVA_OPT_MENU_FOCUS",
            Item::CameraCycle => "TXT_AVA_OPT_CAMERA_CYCLE",
            Item::SmoothCloseCamera => "TXT_AVA_OPT_SMOOTH_CLOSE_CAMERA",
            Item::KeepCamera => "TXT_AVA_OPT_KEEP_CAMERA",
            Item::GlobeMemory => "TXT_AVA_OPT_GLOBE_MEMORY",
            Item::GearByPerk => "TXT_AVA_OPT_GEAR_BY_PERK",
            Item::ButtonIcons => "TXT_AVA_OPT_BUTTON_ICONS",
            Item::AchievementNotices => "TXT_AVA_OPT_ACHIEVEMENT_NOTICES",
            Item::ShowMyEvent => "TXT_AVA_OPT_SHOW_MY_EVENT",
            #[cfg(feature = "net")]
            Item::RiderNetChat => "TXT_AVA_OPT_RIDERNET_CHAT",
            #[cfg(feature = "net")]
            Item::ChatTyping => "TXT_AVA_OPT_CHAT_TYPING",
            #[cfg(feature = "net")]
            Item::ChatWordFilter => "TXT_AVA_OPT_CHAT_WORD_FILTER",
            #[cfg(feature = "net")]
            Item::ChatBackground => "TXT_AVA_OPT_CHAT_BACKGROUND",
            #[cfg(feature = "net")]
            Item::ChatTextSize => "TXT_AVA_OPT_CHAT_TEXT_SIZE",
            #[cfg(feature = "net")]
            Item::ChatLineTime => "TXT_AVA_OPT_CHAT_LINE_TIME",
            #[cfg(feature = "net")]
            Item::ChatTimes => "TXT_AVA_OPT_CHAT_TIMES",
            #[cfg(feature = "net")]
            Item::ChatGlobal => "TXT_AVA_OPT_CHAT_GLOBAL",
            #[cfg(feature = "net")]
            Item::ChatSharedEvents => "TXT_AVA_OPT_CHAT_SHARED_EVENTS",
            #[cfg(feature = "net")]
            Item::ChatJoins => "TXT_AVA_OPT_CHAT_JOINS",
            #[cfg(feature = "net")]
            Item::ChatRideLines => "TXT_AVA_OPT_CHAT_RIDE",
            #[cfg(feature = "net")]
            Item::ChatWhispers => "TXT_AVA_OPT_CHAT_WHISPERS",
            #[cfg(feature = "net")]
            Item::DownloadLimit => "TXT_AVA_OPT_DOWNLOAD_LIMIT",
            #[cfg(feature = "net")]
            Item::ResourceCache => "TXT_AVA_OPT_RESOURCE_CACHE",
            #[cfg(feature = "net")]
            Item::ServerScripts => "TXT_AVA_OPT_SERVER_SCRIPTS",
        }
    }

    pub fn of_dp(dp: &str) -> Option<Item> {
        ALL.into_iter().chain(NET_ITEMS).find(|i| dp.strip_prefix("dp_") == Some(i.name()))
    }

    #[cfg(test)]
    fn qol_member(self) -> Option<&'static str> {
        let mut s = PortSettings::default();
        let before = s.qol;
        *self.flag(&mut s)? = true;
        (s.qol != before).then(|| s.qol.on().first().copied()).flatten()
    }

    fn flag(self, s: &mut PortSettings) -> Option<&mut bool> {
        Some(match self {
            Item::Vsync => &mut s.vsync,
            Item::Bloom => &mut s.bloom,
            Item::Particles => &mut s.particles,
            Item::SnowTracks => &mut s.snow_tracks,
            Item::LocalLights => &mut s.local_lights,
            Item::Post => &mut s.game_post,
            Item::Sky => &mut s.game_sky,
            Item::Sfx => &mut s.sfx,
            Item::CameraCycle => &mut s.qol.camera_cycle_forward,
            Item::SmoothCloseCamera => &mut s.qol.smooth_close_camera,
            Item::KeepCamera => &mut s.qol.keep_camera,
            Item::GlobeMemory => &mut s.qol.globe_memory,
            Item::GearByPerk => &mut s.qol.gear_by_perk,
            Item::AchievementNotices => &mut s.achievement_notices,
            #[cfg(feature = "net")]
            Item::RiderNetChat => &mut s.ridernet_chat,
            #[cfg(feature = "net")]
            Item::ChatGlobal => &mut s.chat.global,
            #[cfg(feature = "net")]
            Item::ChatSharedEvents => &mut s.chat.shared_events,
            #[cfg(feature = "net")]
            Item::ChatJoins => &mut s.chat.joins,
            #[cfg(feature = "net")]
            Item::ChatTimes => &mut s.chat.times,
            #[cfg(feature = "net")]
            Item::ChatWordFilter => &mut s.chat.word_filter,
            Item::ShowMyEvent => &mut s.show_my_event,
            #[cfg(feature = "net")]
            Item::ServerScripts => &mut s.resources.server_scripts,
            _ => return None,
        })
    }

    pub fn reset(self, s: &mut PortSettings, defaults: &PortSettings) {
        match self {
            Item::WindowMode => {
                if let Some(w) = s.window.as_mut() {
                    w.settings = w.settings.with_mode(DisplaySettings::default().mode);
                }
            }
            Item::RenderResolution => {
                if let Some(w) = s.window.as_mut() {
                    w.settings.render_height = DisplaySettings::default().render_height;
                }
            }
            Item::Subdivide => s.subdivide = defaults.subdivide,
            Item::ViewDistance => s.view_distance = defaults.view_distance,
            Item::FrameLimit => s.frame_limit = defaults.frame_limit,
            Item::PerfOverlay => s.perf_overlay = defaults.perf_overlay,
            Item::Preset => s.set_levers(defaults.levers()),
            Item::ResolutionScale => s.resolution_scale = defaults.resolution_scale,
            Item::ShadowQuality => s.shadow_quality = defaults.shadow_quality,
            Item::AnisotropicFiltering => s.anisotropic_filtering = defaults.anisotropic_filtering,
            Item::UiAntiAliasing => s.ui_anti_aliasing = defaults.ui_anti_aliasing,
            Item::AntiAliasing => s.anti_aliasing = defaults.anti_aliasing,
            Item::Music => s.music = defaults.music,
            Item::MusicVolume => s.music_volume = defaults.music_volume,
            Item::SfxVolume => s.sfx_volume = defaults.sfx_volume,
            Item::RangeMovies => s.range_movies = defaults.range_movies,
            Item::MenuFocus => s.menu_focus = defaults.menu_focus,
            Item::ButtonIcons => s.button_icons = defaults.button_icons,
            #[cfg(feature = "net")]
            Item::ChatTyping => s.chat.typing = defaults.chat.typing,
            #[cfg(feature = "net")]
            Item::ChatBackground => s.chat.background = defaults.chat.background,
            #[cfg(feature = "net")]
            Item::ChatTextSize => s.chat.text_size = defaults.chat.text_size,
            #[cfg(feature = "net")]
            Item::ChatLineTime => s.chat.line_time = defaults.chat.line_time,
            #[cfg(feature = "net")]
            Item::ChatRideLines => s.chat.ride_lines = defaults.chat.ride_lines,
            #[cfg(feature = "net")]
            Item::ChatWhispers => s.chat.whispers = defaults.chat.whispers,
            #[cfg(feature = "net")]
            Item::DownloadLimit => s.resources.download_limit_mib = defaults.resources.download_limit_mib,
            #[cfg(feature = "net")]
            Item::ResourceCache => s.resources.cache_mib = defaults.resources.cache_mib,
            i => {
                let mut d = defaults.clone();
                if let (Some(to), Some(from)) = (i.flag(s), i.flag(&mut d)) {
                    *to = *from;
                }
            }
        }
    }

    pub fn enabled(self, s: &PortSettings) -> bool {
        match self {
            Item::WindowMode | Item::RenderResolution => s.window.is_some(),
            Item::MusicVolume => s.music != Music::Off,
            Item::SfxVolume => s.sfx,
            Item::AnisotropicFiltering => s.graphics_support.anisotropic_filtering,
            Item::UiAntiAliasing => s.graphics_support.ui_anti_aliasing != UiLevels::NONE,
            _ => true,
        }
    }

    pub fn label(self, s: &PortSettings, loc: &mut Localization) -> String {
        let mut on_off = |b: bool| loc.text(if b { "TXT_ON" } else { "TXT_OFF" });
        let mut s = s.clone();
        match self {
            Item::WindowMode => loc.text(match s.window.as_ref().map(|w| w.settings.mode) {
                None => "TXT_AVA_OPT_WINDOW_NONE",
                Some(WindowMode::Windowed) => "TXT_AVA_OPT_WINDOW_WINDOWED",
                Some(WindowMode::Borderless) => "TXT_AVA_OPT_WINDOW_BORDERLESS",
                Some(WindowMode::Exclusive) => "TXT_AVA_OPT_WINDOW_EXCLUSIVE",
            }),
            Item::RenderResolution => match s.window.as_ref().and_then(|w| w.settings.render_height) {
                None => loc.text("TXT_AVA_OPT_RENDER_NATIVE"),
                Some(h) => format!("{h}p"),
            },
            Item::Subdivide => s.subdivide.to_string(),
            Item::ViewDistance if s.view_distance.is_original() => loc.text("TXT_AVA_OPT_VIEW_DISTANCE_ORIGINAL"),
            Item::ViewDistance => format!("{} m", s.view_distance.meters()),
            Item::FrameLimit => frame_limit_label(s.frame_limit, s.refresh_mhz, loc),
            Item::PerfOverlay => loc.text(PERF_OVERLAYS.iter().find(|x| x.0 == s.perf_overlay).map_or("", |x| x.1)),
            Item::Preset => match GraphicsPreset::of(&s.levers()) {
                Some(p) => loc.text(PRESETS.iter().find(|x| x.0 == p).map_or("", |x| x.1)),
                None => loc.text("TXT_AVA_OPT_PRESET_CUSTOM"),
            },
            Item::ResolutionScale => {
                let name = loc.text(SCALES.iter().find(|x| x.0 == s.resolution_scale).map_or("", |x| x.1));
                match s.graphics_support.holds(s.resolution_scale) {
                    true => name,
                    false => loc.format("TXT_AVA_OPT_SCALE_UNFIT", &[&name]),
                }
            }
            Item::ShadowQuality => loc.text(SHADOWS.iter().find(|x| x.0 == s.shadow_quality).map_or("", |x| x.1)),
            Item::AnisotropicFiltering if !s.graphics_support.anisotropic_filtering => {
                loc.text("TXT_AVA_OPT_NOT_SUPPORTED")
            }
            Item::AnisotropicFiltering => match s.anisotropic_filtering {
                AnisotropicFiltering::Off => loc.text("TXT_OFF"),
                a => a.name().into(),
            },
            Item::UiAntiAliasing => {
                let (offered, asked) = (s.graphics_support.ui_anti_aliasing, s.ui_anti_aliasing);
                match offered.drawn(asked) {
                    _ if offered == UiLevels::NONE => loc.text("TXT_AVA_OPT_NOT_SUPPORTED"),
                    UiAntiAliasing::Off => loc.text("TXT_OFF"),
                    drawn if drawn == asked => asked.name().into(),
                    drawn => loc.format("TXT_AVA_OPT_UI_AA_DRAWN", &[asked.name(), drawn.name()]),
                }
            }
            Item::AntiAliasing => loc.text(ANTI_ALIASINGS.iter().find(|x| x.0 == s.anti_aliasing).map_or("", |x| x.1)),
            Item::Music => loc.text(MUSICS.iter().find(|x| x.0 == s.music).map_or("", |x| x.2)),
            Item::MusicVolume => volume_step(s.music_volume).to_string(),
            Item::SfxVolume => volume_step(s.sfx_volume).to_string(),
            Item::RangeMovies => loc.text(RANGE_MOVIES.iter().find(|x| x.0 == s.range_movies).map_or("", |x| x.1)),
            Item::MenuFocus => loc.text(MENU_FOCUS.iter().find(|x| x.0 == s.menu_focus).map_or("", |x| x.1)),
            Item::ButtonIcons => loc.text(BUTTON_ICONS.iter().find(|x| x.0 == s.button_icons).map_or("", |x| x.1)),
            #[cfg(feature = "net")]
            Item::ChatTyping => loc.text(s.chat.typing.text_key()),
            #[cfg(feature = "net")]
            Item::ChatBackground => loc.text(s.chat.background.text_key()),
            #[cfg(feature = "net")]
            Item::ChatTextSize => loc.text(s.chat.text_size.text_key()),
            #[cfg(feature = "net")]
            Item::ChatLineTime => loc.text(s.chat.line_time.text_key()),
            #[cfg(feature = "net")]
            Item::ChatRideLines => loc.text(s.chat.ride_lines.text_key()),
            #[cfg(feature = "net")]
            Item::ChatWhispers => loc.text(s.chat.whispers.text_key()),
            #[cfg(feature = "net")]
            Item::DownloadLimit => super::resource_settings::size_label(s.resources.download_limit_mib, loc),
            #[cfg(feature = "net")]
            Item::ResourceCache => super::resource_settings::size_label(s.resources.cache_mib, loc),
            i => on_off(i.flag(&mut s).is_some_and(|b| *b)),
        }
    }

    pub fn step(self, s: &mut PortSettings, next: bool) -> bool {
        fn wrap<T: Copy + PartialEq>(list: &[T], cur: T, next: bool) -> T {
            let i = list.iter().position(|x| *x == cur).unwrap_or(0);
            let n = list.len();
            list[if next { (i + 1) % n } else { (i + n - 1) % n }]
        }
        match self {
            Item::WindowMode => {
                let Some(w) = s.window.as_mut() else { return false };
                let offered: Vec<WindowMode> = WindowMode::ALL
                    .into_iter()
                    .filter(|&m| m != WindowMode::Exclusive || w.exclusive)
                    .filter(|&m| m != WindowMode::Borderless || w.borderless)
                    .collect();
                let to = wrap(&offered, w.settings.mode, next);
                let moved = to != w.settings.mode;
                w.settings = w.settings.with_mode(to);
                moved
            }
            Item::RenderResolution => {
                let Some(w) = s.window.as_mut() else { return false };
                let to = wrap(&RENDER_HEIGHTS, w.settings.render_height, next);
                let moved = to != w.settings.render_height;
                w.settings.render_height = to;
                moved
            }
            Item::Subdivide => {
                let v = s.subdivide.min(SUBDIVIDE_MAX);
                let to = if next { (v + 1).min(SUBDIVIDE_MAX) } else { v.saturating_sub(1) };
                let moved = to != s.subdivide;
                s.subdivide = to;
                moved
            }
            Item::ViewDistance => {
                let to = view_distance_step(s.view_distance, next);
                let moved = to != s.view_distance;
                s.view_distance = to;
                moved
            }
            Item::FrameLimit => {
                let to = wrap(&frame_limit_choices(s), s.frame_limit, next);
                let moved = to != s.frame_limit;
                s.frame_limit = to;
                moved
            }
            Item::Preset => {
                let to = match GraphicsPreset::of(&s.levers()) {
                    Some(p) => wrap(&GraphicsPreset::ALL, p, next),
                    None if next => GraphicsPreset::Original,
                    None => GraphicsPreset::Low,
                };
                let moved = to.levers() != s.levers();
                s.set_levers(to.levers());
                moved
            }
            Item::ResolutionScale => {
                s.resolution_scale = wrap(&ResolutionScale::ALL, s.resolution_scale, next);
                true
            }
            Item::ShadowQuality => {
                s.shadow_quality = wrap(&ShadowQuality::ALL, s.shadow_quality, next);
                true
            }
            Item::AnisotropicFiltering => {
                s.anisotropic_filtering = wrap(&AnisotropicFiltering::ALL, s.anisotropic_filtering, next);
                true
            }
            Item::UiAntiAliasing => {
                let has = s.graphics_support.ui_anti_aliasing;
                let offered: Vec<_> = UiAntiAliasing::ALL.into_iter().filter(|&l| has.offers(l)).collect();
                s.ui_anti_aliasing = wrap(&offered, has.drawn(s.ui_anti_aliasing), next);
                true
            }
            Item::AntiAliasing => {
                s.anti_aliasing = wrap(&AntiAliasing::ALL, s.anti_aliasing, next);
                true
            }
            Item::Music => {
                s.music = wrap(&MUSICS.map(|x| x.0), s.music, next);
                true
            }
            Item::MusicVolume => step_volume(&mut s.music_volume, next),
            Item::SfxVolume => step_volume(&mut s.sfx_volume, next),
            Item::RangeMovies => {
                s.range_movies = wrap(&RangeMovies::ALL, s.range_movies, next);
                true
            }
            Item::MenuFocus => {
                s.menu_focus = wrap(&MenuFocus::ALL, s.menu_focus, next);
                true
            }
            Item::ButtonIcons => {
                s.button_icons = wrap(&ButtonIcons::ALL, s.button_icons, next);
                true
            }
            #[cfg(feature = "net")]
            Item::ChatTyping => {
                s.chat.typing = s.chat.typing.step(next);
                true
            }
            #[cfg(feature = "net")]
            Item::ChatBackground => {
                s.chat.background = s.chat.background.step(next);
                true
            }
            #[cfg(feature = "net")]
            Item::ChatTextSize => {
                s.chat.text_size = s.chat.text_size.step(next);
                true
            }
            #[cfg(feature = "net")]
            Item::ChatLineTime => {
                s.chat.line_time = s.chat.line_time.step(next);
                true
            }
            #[cfg(feature = "net")]
            Item::ChatRideLines => {
                s.chat.ride_lines = s.chat.ride_lines.step(next);
                true
            }
            #[cfg(feature = "net")]
            Item::ChatWhispers => {
                s.chat.whispers = s.chat.whispers.step(next);
                true
            }
            Item::PerfOverlay => {
                s.perf_overlay = wrap(&PerfOverlay::ALL, s.perf_overlay, next);
                true
            }
            #[cfg(feature = "net")]
            Item::DownloadLimit => super::resource_settings::step(
                &mut s.resources.download_limit_mib,
                &super::resource_settings::DOWNLOAD_STEPS_MIB,
                next,
            ),
            #[cfg(feature = "net")]
            Item::ResourceCache => super::resource_settings::step(
                &mut s.resources.cache_mib,
                &super::resource_settings::CACHE_STEPS_MIB,
                next,
            ),
            i => match i.flag(s) {
                Some(b) => {
                    *b = !*b;
                    true
                }
                None => false,
            },
        }
    }
}

// PORT(choice): the in-game Options offer the launcher's typed cap among the fixed ones (a number cannot be typed with
// a pad); the console had no frame limit.
pub fn frame_limit_choices(s: &PortSettings) -> Vec<FrameLimit> {
    let mut caps: Vec<Fps> = FrameLimit::standard().filter_map(FrameLimit::cap).collect();
    caps.extend(s.frame_limit_custom);
    caps.extend(s.frame_limit.cap());
    caps.sort_unstable();
    caps.dedup();
    [FrameLimit::Off, FrameLimit::RefreshRate].into_iter().chain(caps.into_iter().map(FrameLimit::Fps)).collect()
}

pub fn frame_limit_label(l: FrameLimit, refresh_mhz: Option<u32>, loc: &mut Localization) -> String {
    match l {
        FrameLimit::Off => loc.text("TXT_OFF"),
        FrameLimit::RefreshRate => {
            match refresh_mhz.filter(|r| ssx_config::port_options::REFRESH_CAP_MHZ.contains(r)) {
                Some(mhz) => loc.format("TXT_AVA_OPT_FRAME_LIMIT_REFRESH", &[&hz_number(mhz, loc)]),
                None => loc.text("TXT_AVA_OPT_FRAME_LIMIT_REFRESH_NONE"),
            }
        }
        FrameLimit::Fps(f) => loc.text("TXT_AVA_OPT_FRAME_LIMIT_FPS").replace("%d", &f.get().to_string()),
    }
}

pub fn hz_number(mhz: u32, loc: &Localization) -> String {
    let frac = mhz % 1000;
    let decimals = match frac {
        0 => 0,
        f if f % 100 == 0 => 1,
        f if f % 10 == 0 => 2,
        _ => 3,
    };
    loc.number(f64::from(mhz) / 1000.0, decimals)
}

fn view_distance_step(v: ViewDistance, next: bool) -> ViewDistance {
    let m = v.meters();
    let to = if next {
        VIEW_DISTANCE_STOPS.iter().copied().find(|&s| s > m)
    } else {
        VIEW_DISTANCE_STOPS.iter().rev().copied().find(|&s| s < m)
    };
    to.and_then(|s| ViewDistance::nearest(f64::from(s))).unwrap_or(v)
}

fn volume_step(v: f32) -> i32 {
    (v.clamp(0.0, 1.0) * VOLUME_STEPS).round() as i32
}

fn step_volume(v: &mut f32, next: bool) -> bool {
    let cur = volume_step(*v);
    let to = if next { (cur + 1).min(VOLUME_STEPS as i32) } else { (cur - 1).max(0) };
    let new = to as f32 / VOLUME_STEPS;
    let moved = new != *v;
    *v = new;
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launchers_file_is_read_member_by_member_and_written_back_whole() {
        let (s, problems) = PortSettings::from_json(&serde_json::json!({
            "iso": "/x.iso", "subdivide": 1, "shading": "Height", "vsync": false, "music": "Off",
            "music_volume": 0.37, "sfx": "yes", "sfx_volume": 2.5, "particles": false, "unknown": [1],
            "range_movies": "FirstTimeOnly", "menu_focus": "LastItem"
        }));
        assert_eq!(
            (s.subdivide, s.vsync, s.music, s.particles, s.range_movies),
            (1, false, Music::Off, false, RangeMovies::FirstTimeOnly)
        );
        assert_eq!(s.menu_focus, MenuFocus::LastItem);
        assert!(s.sfx && problems.len() == 1 && problems[0].contains("`sfx`"));
        assert_eq!((volume_step(s.music_volume), volume_step(s.sfx_volume)), (4, 10));
        let (d, p) = PortSettings::from_json(&serde_json::json!({}));
        assert!(p.is_empty() && d == PortSettings::default());
        assert!(!PortSettings::from_json(&serde_json::json!([1])).1.is_empty());
        for bad in [
            serde_json::json!({"subdivide": -1}),
            serde_json::json!({"subdivide": 1e300}),
            serde_json::json!({"music_volume": "1"}),
            serde_json::json!({"range_movies": "first-time-only"}),
            serde_json::json!({"range_movies": true}),
            serde_json::json!({"menu_focus": "last-item"}),
            serde_json::json!({"menu_focus": 1}),
        ] {
            let (s, p) = PortSettings::from_json(&bad);
            assert!(s == PortSettings::default() && p.len() == 1, "{bad}");
        }
    }

    #[test]
    fn the_quality_of_life_switches_are_off_unless_the_file_holds_true() {
        assert!(PortSettings::default().qol.is_original());
        let rows: Vec<Item> = ALL.into_iter().filter(|i| i.qol_member().is_some()).collect();
        assert_eq!(rows.len(), Qol::MEMBERS.len(), "a row each");
        for (k, member) in Qol::MEMBERS.into_iter().enumerate() {
            let (s, p) = PortSettings::from_json(&serde_json::json!({ member: true }));
            assert!(p.is_empty() && s.qol.flags()[k] && s.qol.on() == vec![member], "{member}");
            let mut m = Map::new();
            s.write_json(&mut m);
            assert_eq!(m.get(member), Some(&Json::Bool(true)));
            for bad in [serde_json::json!("true"), serde_json::json!(1), Json::Null, serde_json::json!([true])] {
                let (s, p) = PortSettings::from_json(&serde_json::json!({ member: bad, "vsync": false }));
                assert!(s.qol.is_original() && !s.vsync, "{member} {bad}: off, the rest read");
                assert!(p.len() == 1 && p[0].contains(member), "{member} {bad}: {p:?}");
            }
            let row = rows.iter().copied().find(|i| i.qol_member() == Some(member)).expect("its row");
            let mut loc = Localization::empty(crate::game::loc::Language::English);
            let mut s = PortSettings::default();
            let off = row.label(&s, &mut loc);
            assert!(row.step(&mut s, true) && s.qol.on() == vec![member] && row.label(&s, &mut loc) != off);
            row.reset(&mut s, &PortSettings::default());
            assert!(s.qol.is_original(), "{member}: reset to off");
        }
    }

    #[test]
    fn the_button_icons_are_the_xbox_360s_unless_the_file_names_the_playstation_3s() {
        let mut loc = Localization::empty(crate::game::loc::Language::English);
        for file in [serde_json::json!({}), serde_json::json!({ "button_icons": "Xbox360" })] {
            let (s, p) = PortSettings::from_json(&file);
            assert!(p.is_empty() && s.button_icons == ButtonIcons::Xbox360, "{file}");
            let mut m = Map::new();
            m.insert(ButtonIcons::MEMBER.into(), Json::String("PlayStation3".into()));
            s.write_json(&mut m);
            assert_eq!(m.get(ButtonIcons::MEMBER), None, "{file}: not written for the default");
        }
        for bad in [
            serde_json::json!("PS3"),
            serde_json::json!("playstation3"),
            serde_json::json!("PlayStation 3"),
            serde_json::json!(1),
            Json::Null,
            serde_json::json!(["PlayStation3"]),
        ] {
            let (s, p) = PortSettings::from_json(&serde_json::json!({ "button_icons": bad, "vsync": false }));
            assert!(s.button_icons == ButtonIcons::Xbox360 && !s.vsync, "{bad}: the Xbox 360's, the rest read");
            assert!(p.len() == 1 && p[0].contains("button_icons"), "{bad}: {p:?}");
        }
        let (s, p) = PortSettings::from_json(&serde_json::json!({ "button_icons": "PlayStation3" }));
        assert!(p.is_empty() && s.button_icons == ButtonIcons::PlayStation3);
        let mut m = Map::new();
        s.write_json(&mut m);
        assert_eq!(m.get(ButtonIcons::MEMBER), Some(&Json::String("PlayStation3".into())));
        assert!(Page::Menus.items().contains(&Item::ButtonIcons) && ALL.contains(&Item::ButtonIcons));
        assert_eq!(
            (Item::ButtonIcons.name(), Item::ButtonIcons.title()),
            ("ava_opt_button_icons", "TXT_AVA_OPT_BUTTON_ICONS")
        );
        let mut s = PortSettings::default();
        let xbox = Item::ButtonIcons.label(&s, &mut loc);
        assert!(Item::ButtonIcons.step(&mut s, true) && s.button_icons == ButtonIcons::PlayStation3);
        assert_ne!(Item::ButtonIcons.label(&s, &mut loc), xbox);
        assert!(Item::ButtonIcons.step(&mut s, true) && s.button_icons == ButtonIcons::Xbox360);
        assert!(Item::ButtonIcons.step(&mut s, false) && s.button_icons == ButtonIcons::PlayStation3);
        Item::ButtonIcons.reset(&mut s, &PortSettings::default());
        assert_eq!(s.button_icons, ButtonIcons::Xbox360);
    }

    #[test]
    fn an_old_objects_member_is_not_read_and_not_written() {
        for old in [serde_json::json!(false), serde_json::json!(true), serde_json::json!("off")] {
            let (s, p) = PortSettings::from_json(&serde_json::json!({ "objects": old }));
            assert!(s == PortSettings::default() && p.is_empty(), "{old}: {p:?}");
        }
        let mut m = Map::new();
        PortSettings::default().write_json(&mut m);
        assert!(!m.contains_key("objects"), "{m:?}");
        assert_eq!(Item::of_dp("dp_ava_opt_objects"), None);
    }

    #[test]
    fn an_old_smooth_trails_switch_reads_without_a_note_and_is_dropped_at_the_save() {
        let old = [serde_json::json!(true), serde_json::json!(false), serde_json::json!("on"), Json::Null];
        for value in old.into_iter().chain([serde_json::json!([1]), serde_json::json!({ "on": true })]) {
            let (s, p) = PortSettings::from_json(&serde_json::json!({ "smooth_trails": value, "vsync": false }));
            assert!(s == PortSettings { vsync: false, ..PortSettings::default() } && p.is_empty(), "{value}: {p:?}");
        }
        let mut m = Map::new();
        PortSettings::default().write_json(&mut m);
        assert!(RETIRED_MEMBERS.iter().all(|r| !m.contains_key(*r)), "{m:?}");
        assert_eq!(Item::of_dp("dp_ava_opt_smooth_trails"), None);

        let dir = std::env::temp_dir().join(format!("ava-options-retired-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{"smooth_trails": true, "future": 1, "vsync": true, "player_name": "Elise"}"#)
            .unwrap();
        let kept = PortSettings::from_json(&Json::Object(read_file(&path).unwrap())).0;
        let s = PortSettings { music_volume: 0.5, ..kept.clone() };
        save_file(&path, &kept, &s).unwrap();
        let m = read_file(&path).unwrap();
        assert!(!m.contains_key("smooth_trails"), "{m:?}");
        assert_eq!(
            (&m["future"], &m["vsync"], &m["player_name"]),
            (&Json::from(1), &Json::Bool(true), &Json::from("Elise"))
        );
        assert_eq!(m["music_volume"], 0.5);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_old_boot_movie_member_reads_without_a_note_and_is_dropped_at_the_save() {
        for value in ["EveryStart", "Skip", "skip", ""].map(Json::from).into_iter().chain([
            serde_json::json!(true),
            serde_json::json!(1),
            Json::Null,
            serde_json::json!({ "x": [1] }),
        ]) {
            let (s, p) = PortSettings::from_json(&serde_json::json!({ "boot_movie": value, "vsync": false }));
            assert!(s == PortSettings { vsync: false, ..PortSettings::default() } && p.is_empty(), "{value}: {p:?}");
        }
        let mut m = Map::new();
        PortSettings::default().write_json(&mut m);
        assert!(!m.contains_key("boot_movie"), "{m:?}");
        assert_eq!(Item::of_dp("dp_ava_opt_boot_movie"), None);

        let dir = std::env::temp_dir().join(format!("ava-options-boot-movie-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{"boot_movie": "Skip", "future": 1, "vsync": true, "player_name": "Elise"}"#).unwrap();
        let kept = PortSettings::from_json(&Json::Object(read_file(&path).unwrap())).0;
        let s = PortSettings { music_volume: 0.5, ..kept.clone() };
        save_file(&path, &kept, &s).unwrap();
        let m = read_file(&path).unwrap();
        assert!(!m.contains_key("boot_movie"), "{m:?}");
        assert_eq!(
            (&m["future"], &m["vsync"], &m["player_name"]),
            (&Json::from(1), &Json::Bool(true), &Json::from("Elise"))
        );
        assert_eq!(m["music_volume"], 0.5);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_viewers_debug_views_are_neither_read_nor_offered() {
        for (shading, wireframe) in [
            (serde_json::json!("Height"), serde_json::json!(true)),
            (serde_json::json!("Material"), serde_json::json!(false)),
            (serde_json::json!("Auto"), serde_json::json!(true)),
            (serde_json::json!("textured"), serde_json::json!(1)),
        ] {
            let file = serde_json::json!({ "shading": shading, "wireframe": wireframe });
            let (s, p) = PortSettings::from_json(&file);
            assert!(s == PortSettings::default() && p.is_empty(), "{file}: {p:?}");
            let mut m = file.as_object().cloned().expect("an object");
            s.write_json(&mut m);
            assert_eq!((m.get("shading"), m.get("wireframe")), (file.get("shading"), file.get("wireframe")));
        }
        let mut m = Map::new();
        PortSettings::default().write_json(&mut m);
        assert!(!m.contains_key("shading") && !m.contains_key("wireframe"), "{m:?}");
        assert_eq!((Item::of_dp("dp_ava_opt_shading"), Item::of_dp("dp_ava_opt_wireframe")), (None, None));
        assert_eq!(Page::Terrain.items(), &[Item::Subdivide]);
    }

    #[test]
    fn the_view_distance_is_read_clamped_and_stepped_through_its_stops() {
        let read = |v: serde_json::Value| PortSettings::from_json(&serde_json::json!({ "view_distance": v }));
        let (s, p) = read(serde_json::json!(1000));
        assert_eq!((s.view_distance.meters(), p.len()), (1000, 0));
        for (v, m) in [(serde_json::json!(649.9), 600), (serde_json::json!(1e300), 8000), (serde_json::json!(-5), 200)]
        {
            let (s, p) = read(v.clone());
            assert_eq!((s.view_distance.meters(), p.len()), (m, 0), "{v}");
        }
        for bad in
            [serde_json::json!("600"), serde_json::json!(null), serde_json::json!([600]), serde_json::json!(true)]
        {
            let (s, p) = read(bad.clone());
            assert!(s == PortSettings::default() && p.len() == 1 && p[0].contains("view_distance"), "{bad}");
        }
        let mut m = Map::new();
        s.write_json(&mut m);
        assert_eq!(m.get("view_distance"), Some(&serde_json::json!(1000)));
        assert!(VIEW_DISTANCE_STOPS.iter().all(|&m| (ViewDistance::MIN..=ViewDistance::MAX).contains(&m)));
        assert!(VIEW_DISTANCE_STOPS.contains(&ViewDistance::ORIGINAL.meters()));
        let mut s = PortSettings::default();
        assert!(Item::ViewDistance.step(&mut s, true) && s.view_distance.meters() == 800);
        assert!(Item::ViewDistance.step(&mut s, false) && s.view_distance.is_original());
        s.view_distance = ViewDistance::nearest(700.0).unwrap();
        assert!(Item::ViewDistance.step(&mut s, false) && s.view_distance.is_original());
        s.view_distance = ViewDistance::nearest(8000.0).unwrap();
        assert!(!Item::ViewDistance.step(&mut s, true) && s.view_distance.meters() == 8000);
        s.view_distance = ViewDistance::nearest(200.0).unwrap();
        assert!(!Item::ViewDistance.step(&mut s, false) && s.view_distance.meters() == 200);
    }

    #[test]
    fn steps_wrap_choices_and_stop_numbers_at_their_ends() {
        let mut s = PortSettings::default();
        assert!(Item::Subdivide.step(&mut s, true) && s.subdivide == 3);
        assert!(!Item::Subdivide.step(&mut s, true) && s.subdivide == 3);
        assert!(Item::Music.step(&mut s, false) && s.music == Music::Off && !Item::MusicVolume.enabled(&s));
        assert!(!Item::SfxVolume.step(&mut s, true) && s.sfx_volume == 1.0);
        s.sfx_volume = 0.37;
        assert!(Item::SfxVolume.step(&mut s, false) && s.sfx_volume == 0.3);
        assert!(Item::Vsync.step(&mut s, true) && !s.vsync);
        let pages = [
            Page::Display,
            Page::Terrain,
            Page::Graphics,
            Page::Effects,
            Page::Sound,
            Page::Movies,
            Page::Menus,
            Page::Camera,
        ];
        for p in pages {
            for i in p.items() {
                assert_eq!(Item::of_dp(&format!("dp_{}", i.name())), Some(*i));
            }
        }
        assert_eq!(ALL.len(), pages.iter().map(|p| p.items().len()).sum::<usize>());
        assert!(Item::RangeMovies.step(&mut s, true) && s.range_movies == RangeMovies::FirstTimeOnly);
        assert!(Item::RangeMovies.step(&mut s, true) && s.range_movies == RangeMovies::EveryTime);
        assert!(Item::RangeMovies.step(&mut s, false) && s.range_movies == RangeMovies::FirstTimeOnly);
        Item::RangeMovies.reset(&mut s, &PortSettings::default());
        assert_eq!(s.range_movies, RangeMovies::EveryTime);
        assert!(Item::MenuFocus.step(&mut s, true) && s.menu_focus == MenuFocus::LastItem);
        assert!(Item::MenuFocus.step(&mut s, false) && s.menu_focus == MenuFocus::FirstItem);
        assert!(Item::MenuFocus.step(&mut s, false) && s.menu_focus == MenuFocus::LastItem);
        Item::MenuFocus.reset(&mut s, &PortSettings::default());
        assert_eq!(s.menu_focus, MenuFocus::FirstItem);
        #[cfg(feature = "net")]
        {
            assert_eq!(
                NET_ITEMS.to_vec(),
                [Page::Chat.items(), Page::ChatChannels.items(), Page::Multiplayer.items()].concat()
            );
            for i in NET_ITEMS.iter() {
                assert_eq!(Item::of_dp(&format!("dp_{}", i.name())), Some(*i));
            }
            assert!(Item::DownloadLimit.step(&mut s, false) && s.resources.download_limit_mib == 1024);
            assert!(Item::ServerScripts.step(&mut s, true) && !s.resources.server_scripts);
            assert!(PortSettings::from_json(&Json::Object(Map::new())).0.chat.word_filter, "the filter is on");
            assert!(s.ridernet_chat && Item::RiderNetChat.step(&mut s, true) && !s.ridernet_chat);
            assert_eq!(s.chat, ChatSettings::default());
            let chat = [
                Item::ChatWordFilter,
                Item::ChatTyping,
                Item::ChatBackground,
                Item::ChatTextSize,
                Item::ChatLineTime,
                Item::ChatTimes,
                Item::ChatGlobal,
                Item::ChatSharedEvents,
                Item::ChatJoins,
                Item::ChatRideLines,
                Item::ChatWhispers,
            ];
            let mut loc = Localization::empty(crate::game::loc::Language::English);
            for (k, t) in crate::game::port::builtin_strings().expect("the strings") {
                loc.add_port_string(&k, &t).expect("once");
            }
            for i in chat {
                let before = i.label(&s, &mut loc);
                assert!(i.step(&mut s, true));
                assert_ne!(i.label(&s, &mut loc), before);
            }
            let mut m = Map::new();
            s.write_json(&mut m);
            let (read, problems) = PortSettings::from_json(&Json::Object(m));
            assert!(problems.is_empty() && read.chat == s.chat && !read.ridernet_chat, "{problems:?}");
            for i in chat {
                assert!(i.step(&mut s, false));
            }
            assert_eq!(s.chat, ChatSettings::default(), "a step back undoes one forth, round the ends");
            for i in chat {
                assert!(i.step(&mut s, false));
                i.reset(&mut s, &PortSettings::default());
            }
            assert_eq!(s.chat, ChatSettings::default());
            for bad in [serde_json::json!("pc"), serde_json::json!(1), serde_json::json!(null)] {
                let (read, problems) = PortSettings::from_json(&serde_json::json!({ "chat_typing": bad }));
                assert!(problems.len() == 1 && read.chat == ChatSettings::default(), "{problems:?}");
            }
        }
    }

    #[test]
    fn the_graphics_settings_are_read_stepped_and_the_preset_follows_them() {
        let (s, p) = PortSettings::from_json(&serde_json::json!({
            "frame_limit": 144, "resolution_scale": "Balanced", "shadow_quality": "Medium", "bloom": false,
            "anti_aliasing": "SmaaHigh"
        }));
        assert!(p.is_empty(), "{p:?}");
        assert_eq!(
            (s.frame_limit, s.resolution_scale, s.shadow_quality, s.bloom, s.anti_aliasing),
            (
                FrameLimit::at(144).unwrap(),
                ResolutionScale::Balanced,
                ShadowQuality::Medium,
                false,
                AntiAliasing::SmaaHigh
            )
        );
        let mut m = Map::new();
        s.write_json(&mut m);
        assert_eq!(PortSettings::from_json(&Json::Object(m.clone())).0, s);
        assert_eq!(
            (m["frame_limit"].clone(), m["resolution_scale"].clone()),
            (Json::from(144), Json::from("Balanced"))
        );
        for (member, bad) in [
            ("frame_limit", serde_json::json!(5)),
            ("frame_limit", serde_json::json!(-30)),
            ("frame_limit", serde_json::json!("60")),
            ("frame_limit", serde_json::json!(1e99)),
            ("frame_limit", serde_json::json!("refresh")),
            ("frame_limit", serde_json::json!(null)),
            ("frame_limit_custom", serde_json::json!(0)),
            ("frame_limit_custom", serde_json::json!(-165)),
            ("frame_limit_custom", serde_json::json!(4000)),
            ("frame_limit_custom", serde_json::json!("165")),
            ("frame_limit_custom", serde_json::json!(165.5)),
            ("frame_limit_custom", serde_json::json!("RefreshRate")),
            ("frame_limit_custom", serde_json::json!([165])),
            ("resolution_scale", serde_json::json!("quality")),
            ("shadow_quality", serde_json::json!(2)),
            ("anisotropic_filtering", serde_json::json!("16X")),
            ("anisotropic_filtering", serde_json::json!(16)),
            ("ui_anti_aliasing", serde_json::json!("16x")),
            ("ui_anti_aliasing", serde_json::json!(true)),
            ("bloom", serde_json::json!("off")),
            ("anti_aliasing", serde_json::json!("smaa-high")),
            ("anti_aliasing", serde_json::json!(true)),
            ("fxaa", serde_json::json!("off")),
        ] {
            let (s, p) = PortSettings::from_json(&serde_json::json!({ member: bad }));
            assert!(s == PortSettings::default() && p.len() == 1 && p[0].contains(member), "{member} {bad}: {p:?}");
        }
        let mut s = PortSettings::default();
        assert_eq!(GraphicsPreset::of(&s.levers()), Some(GraphicsPreset::Original));
        assert!(Item::Preset.step(&mut s, true) && GraphicsPreset::of(&s.levers()) == Some(GraphicsPreset::High));
        assert_eq!(s.resolution_scale, GraphicsPreset::High.levers().resolution_scale);
        assert!(Item::Preset.step(&mut s, false) && s.levers() == GraphicsPreset::Original.levers());
        assert!(Item::Preset.step(&mut s, false) && s.levers() == GraphicsPreset::Low.levers());
        assert!(Item::AntiAliasing.step(&mut s, true) && GraphicsPreset::of(&s.levers()).is_none());
        assert_eq!(s.anti_aliasing, AntiAliasing::SmaaLow);
        assert!(Item::Preset.step(&mut s, true) && s.levers() == GraphicsPreset::Original.levers());
        assert!(Item::ViewDistance.step(&mut s, true) && GraphicsPreset::of(&s.levers()).is_none());
        Item::Preset.reset(&mut s, &PortSettings::default());
        assert_eq!(s.levers(), GraphicsPreset::Original.levers());
        assert!(Item::FrameLimit.step(&mut s, false) && s.frame_limit == FrameLimit::at(144).unwrap());
        assert!(Item::FrameLimit.step(&mut s, true) && s.frame_limit == FrameLimit::Off);
        assert!(Item::FrameLimit.step(&mut s, true) && s.frame_limit == FrameLimit::RefreshRate);
        assert!(Item::ResolutionScale.step(&mut s, true) && s.resolution_scale == ResolutionScale::UltraQuality);
        assert!(Item::ShadowQuality.step(&mut s, false) && s.shadow_quality == ShadowQuality::Low);
        assert!(Item::Bloom.step(&mut s, true) && !s.bloom);
        for i in Page::Graphics.items() {
            Item::reset(*i, &mut s, &PortSettings::default());
        }
        assert_eq!(s.levers(), PortSettings::default().levers());
    }

    #[test]
    fn the_anti_aliasing_reads_a_file_of_before_and_writes_both_members() {
        for (file, aa) in [
            (serde_json::json!({}), AntiAliasing::Fxaa),
            (serde_json::json!({"fxaa": true}), AntiAliasing::Fxaa),
            (serde_json::json!({"fxaa": false}), AntiAliasing::Off),
            (serde_json::json!({"fxaa": true, "anti_aliasing": "SmaaUltra"}), AntiAliasing::SmaaUltra),
            (serde_json::json!({"fxaa": false, "anti_aliasing": "Off"}), AntiAliasing::Off),
            (serde_json::json!({"fxaa": false, "anti_aliasing": "SmaaUltra"}), AntiAliasing::SmaaUltra),
        ] {
            let (s, p) = PortSettings::from_json(&file);
            assert!(p.is_empty() && s.anti_aliasing == aa, "{file}: {p:?}");
        }
        let (s, p) = PortSettings::from_json(&serde_json::json!({"fxaa": false, "anti_aliasing": "Smaa"}));
        assert!(s.anti_aliasing == AntiAliasing::Fxaa && p.len() == 1 && p[0].contains("anti_aliasing"), "{p:?}");
        for (aa, switch) in [(AntiAliasing::SmaaMedium, true), (AntiAliasing::Off, false), (AntiAliasing::Fxaa, true)] {
            let mut m = Map::new();
            PortSettings { anti_aliasing: aa, ..Default::default() }.write_json(&mut m);
            assert!(m["anti_aliasing"] == aa.name() && m["fxaa"] == switch, "{m:?}");
            assert_eq!(PortSettings::from_json(&Json::Object(m)).0.anti_aliasing, aa);
        }
        let mut loc = Localization::empty(crate::game::loc::Language::English);
        for (k, v) in [
            ("TXT_OFF", "Off"),
            ("TXT_AVA_OPT_AA_FXAA", "FXAA (Original)"),
            ("TXT_AVA_OPT_AA_SMAA_ULTRA", "SMAA Ultra"),
        ] {
            loc.add_port_string(k, v).unwrap();
        }
        let (i, mut s) = (Item::AntiAliasing, PortSettings::default());
        assert!(i.enabled(&s) && i.label(&s, &mut loc) == "FXAA (Original)");
        assert!(i.step(&mut s, false) && s.anti_aliasing == AntiAliasing::Off && i.label(&s, &mut loc) == "Off");
        assert!(i.step(&mut s, false) && s.anti_aliasing == AntiAliasing::SmaaUltra);
        assert_eq!(i.label(&s, &mut loc), "SMAA Ultra");
        assert!(i.step(&mut s, true) && s.anti_aliasing == AntiAliasing::Off);
        i.reset(&mut s, &PortSettings::default());
        assert_eq!(s.anti_aliasing, AntiAliasing::Fxaa);
        assert_eq!((i.name(), i.title()), ("ava_opt_anti_aliasing", "TXT_AVA_OPT_ANTI_ALIASING"));
    }

    #[test]
    fn the_anisotropic_filtering_steps_where_the_card_has_it() {
        let (mut s, p) = PortSettings::from_json(&serde_json::json!({ "anisotropic_filtering": "8x" }));
        assert!(p.is_empty() && s.anisotropic_filtering == AnisotropicFiltering::X8, "{p:?}");
        let mut m = Map::new();
        s.write_json(&mut m);
        assert_eq!(m["anisotropic_filtering"], "8x");
        let mut loc = Localization::empty(crate::game::loc::Language::English);
        for (k, v) in [("TXT_OFF", "Off"), ("TXT_AVA_OPT_NOT_SUPPORTED", "Not Supported")] {
            loc.add_port_string(k, v).unwrap();
        }
        let i = Item::AnisotropicFiltering;
        assert!(i.enabled(&s) && i.label(&s, &mut loc) == "8x");
        assert!(GraphicsPreset::of(&s.levers()).is_none(), "not the original's picture");
        assert!(i.step(&mut s, true) && i.label(&s, &mut loc) == "16x");
        assert!(i.step(&mut s, true) && i.label(&s, &mut loc) == "Off");
        assert!(i.step(&mut s, false) && s.anisotropic_filtering == AnisotropicFiltering::X16);
        s.graphics_support.anisotropic_filtering = false;
        assert!(!i.enabled(&s) && i.label(&s, &mut loc) == "Not Supported");
        let mut m = Map::new();
        s.write_json(&mut m);
        assert_eq!(m["anisotropic_filtering"], "16x");
        i.reset(&mut s, &PortSettings::default());
        assert_eq!(GraphicsPreset::of(&s.levers()), Some(GraphicsPreset::Original));
    }

    #[test]
    fn every_pages_description_ends_above_the_prompts() {
        let strings: std::collections::BTreeMap<String, String> =
            serde_json::from_str(include_str!("../../../../../../assets/fe/strings/eng_us.json")).expect("strings");
        let pages = [
            Page::Display,
            Page::Terrain,
            Page::Graphics,
            Page::Effects,
            Page::Sound,
            Page::Movies,
            Page::Menus,
            Page::Camera,
            #[cfg(feature = "net")]
            Page::Multiplayer,
            #[cfg(feature = "net")]
            Page::Chat,
            #[cfg(feature = "net")]
            Page::ChatChannels,
        ];
        let wrapped = |text: &str, width: usize| {
            let (mut lines, mut line) = (1, 0);
            for word in text.split(' ').map(|w| w.chars().count()) {
                if line > 0 && line + 1 + word > width {
                    (lines, line) = (lines + 1, 0);
                }
                line += word + usize::from(line > 0);
            }
            lines
        };
        for page in pages {
            let lines = wrapped(&strings[page.note()], 60);
            let bottom = 599.0 - 38.0 * (8.0 - page.items().len() as f32) + 18.0 + 22.3 * lines as f32;
            assert!(bottom < 647.0, "{page:?}: {lines} lines end at {bottom}");
            let shown = wrapped(&strings[page.note()], 64);
            assert!(shown <= 3, "{page:?}: {shown} lines of 64 characters, the description shows three");
        }
        #[cfg(feature = "net")]
        for (language, page) in
            crate::game::loc::Language::ALL.into_iter().flat_map(|l| [(l, Page::Chat), (l, Page::ChatChannels)])
        {
            let strings = crate::game::port::builtin_strings_in(language).expect("strings");
            let note = strings.iter().find(|(k, _)| k == page.note()).map(|(_, t)| t.as_str()).expect("the note");
            let wide = |c: &char| !c.is_ascii() && *c as u32 > 0x2FFF;
            let lines = match note.chars().filter(wide).count() {
                0 => wrapped(note, 64),
                n => (note.chars().count() + n).div_ceil(50),
            };
            assert!(lines <= 3, "{language:?} {page:?}: {lines} lines");
        }
    }

    #[test]
    fn the_scale_row_steps_to_supersampling_and_says_when_a_step_does_not_fit() {
        let mut loc = Localization::empty(crate::game::loc::Language::English);
        for (k, v) in [
            ("TXT_AVA_OPT_SCALE_SS200", "Supersampling 200 %"),
            ("TXT_AVA_OPT_SCALE_SS133", "Supersampling 133 %"),
            ("TXT_AVA_OPT_SCALE_NATIVE", "Native (Original)"),
            ("TXT_AVA_OPT_SCALE_UNFIT", "%1s (Too Large: Native)"),
        ] {
            loc.add_port_string(k, v).unwrap();
        }
        let i = Item::ResolutionScale;
        let mut s = PortSettings::default();
        s.graphics_support.supersampling = [false, true];
        let mut labels = vec![i.label(&s, &mut loc)];
        for _ in 0..2 {
            assert!(i.step(&mut s, false));
            labels.push(i.label(&s, &mut loc));
        }
        assert_eq!(labels, ["Native (Original)", "Supersampling 133 %", "Supersampling 200 % (Too Large: Native)"]);
        let mut m = Map::new();
        s.write_json(&mut m);
        assert_eq!(m["resolution_scale"], "Supersampling200");
        let (back, problems) = PortSettings::from_json(&serde_json::Value::Object(m));
        assert!(problems.is_empty() && back.resolution_scale == ResolutionScale::Supersampling200, "{problems:?}");
        assert_eq!(GraphicsPreset::of(&s.levers()), None, "no preset supersamples");
    }

    #[test]
    fn the_ui_anti_aliasing_steps_through_the_levels_the_card_has() {
        let mut loc = Localization::empty(crate::game::loc::Language::English);
        for (k, v) in [
            ("TXT_OFF", "Off"),
            ("TXT_AVA_OPT_NOT_SUPPORTED", "Not Supported"),
            ("TXT_AVA_OPT_UI_AA_DRAWN", "%1s (This Card: %2s)"),
        ] {
            loc.add_port_string(k, v).unwrap();
        }
        let i = Item::UiAntiAliasing;
        let mut walk = |levels: UiLevels, steps: usize| -> Vec<String> {
            let (mut s, p) = PortSettings::from_json(&serde_json::json!({ "ui_anti_aliasing": "8x" }));
            assert!(p.is_empty() && GraphicsPreset::of(&s.levers()).is_none(), "{p:?}");
            s.graphics_support.ui_anti_aliasing = levels;
            let mut m = Map::new();
            s.write_json(&mut m);
            assert_eq!(m["ui_anti_aliasing"], "8x");
            let mut labels = vec![i.label(&s, &mut loc)];
            for _ in 0..steps {
                assert!(i.enabled(&s) && i.step(&mut s, true));
                labels.push(i.label(&s, &mut loc));
            }
            i.reset(&mut s, &PortSettings::default());
            assert_eq!(GraphicsPreset::of(&s.levers()), Some(GraphicsPreset::Original));
            labels
        };
        assert_eq!(walk(UiLevels::ALL, 4), ["8x", "Off", "2x", "4x", "8x"]);
        let only_4 = UiLevels { x4: true, ..UiLevels::NONE };
        assert_eq!(walk(only_4, 3), ["8x (This Card: 4x)", "Off", "4x", "Off"]);
        assert_eq!(walk(UiLevels::NONE, 0), ["Not Supported"]);
        let mut s = PortSettings::default();
        s.graphics_support.ui_anti_aliasing = UiLevels::NONE;
        assert!(!i.enabled(&s));
    }

    #[test]
    fn the_frame_limits_choices_and_labels() {
        let fps = |n| FrameLimit::at(n).unwrap();
        let (s, p) =
            PortSettings::from_json(&serde_json::json!({"frame_limit": "RefreshRate", "frame_limit_custom": 165}));
        assert!(p.is_empty(), "{p:?}");
        assert_eq!((s.frame_limit, s.frame_limit_custom), (FrameLimit::RefreshRate, Fps::new(165)));
        let mut m = Map::new();
        s.write_json(&mut m);
        assert_eq!(
            (m["frame_limit"].clone(), m["frame_limit_custom"].clone()),
            (Json::from("RefreshRate"), Json::from(165))
        );
        assert_eq!(PortSettings::from_json(&Json::Object(m)).0, s);
        let mut m = Map::new();
        PortSettings::default().write_json(&mut m);
        assert!(m["frame_limit"] == 0 && !m.contains_key("frame_limit_custom"));
        let mut s = PortSettings { frame_limit_custom: Fps::new(165), frame_limit: fps(90), ..PortSettings::default() };
        let list = frame_limit_choices(&s);
        let args: Vec<String> = list.iter().map(|l| l.arg()).collect();
        assert_eq!(args, ["off", "refresh", "30", "60", "90", "120", "144", "165"]);
        s.frame_limit = fps(144);
        assert!(Item::FrameLimit.step(&mut s, true) && s.frame_limit == fps(165));
        assert!(Item::FrameLimit.step(&mut s, true) && s.frame_limit == FrameLimit::Off);
        assert_eq!(frame_limit_choices(&s).len(), 7);
        s.frame_limit_custom = Fps::new(60);
        assert_eq!(frame_limit_choices(&s).len(), 6);
        let mut loc = Localization::empty(crate::game::loc::Language::English);
        for (k, v) in [
            ("TXT_OFF", "Off"),
            ("TXT_AVA_OPT_FRAME_LIMIT_FPS", "%d fps"),
            ("TXT_AVA_OPT_FRAME_LIMIT_REFRESH", "Refresh Rate (%1s Hz)"),
            ("TXT_AVA_OPT_FRAME_LIMIT_REFRESH_NONE", "Refresh Rate (Not Reported)"),
        ] {
            loc.add_port_string(k, v).unwrap();
        }
        let label = |l, r, loc: &mut Localization| frame_limit_label(l, r, loc);
        assert_eq!(label(FrameLimit::RefreshRate, Some(59_940), &mut loc), "Refresh Rate (59.94 Hz)");
        assert_eq!(label(FrameLimit::RefreshRate, Some(180_000), &mut loc), "Refresh Rate (180 Hz)");
        assert_eq!(label(FrameLimit::RefreshRate, Some(143_856), &mut loc), "Refresh Rate (143.856 Hz)");
        assert_eq!(label(FrameLimit::RefreshRate, Some(74_500), &mut loc), "Refresh Rate (74.5 Hz)");
        assert_eq!(label(FrameLimit::RefreshRate, None, &mut loc), "Refresh Rate (Not Reported)");
        assert_eq!(label(FrameLimit::RefreshRate, Some(5_000), &mut loc), "Refresh Rate (Not Reported)");
        assert_eq!(label(fps(165), Some(60_000), &mut loc), "165 fps");
        assert_eq!(label(FrameLimit::Off, Some(60_000), &mut loc), "Off");
        let german = Localization::empty(crate::game::loc::Language::German);
        assert_eq!((hz_number(59_940, &german), hz_number(1_000_000, &german)), ("59,94".into(), "1.000".into()));
        s.refresh_mhz = Some(180_000);
        s.frame_limit = FrameLimit::RefreshRate;
        assert_eq!(Item::FrameLimit.label(&s, &mut loc), "Refresh Rate (180 Hz)");
    }

    #[test]
    fn saving_keeps_the_launchers_other_members() {
        let dir = std::env::temp_dir().join(format!("ava-options-{}", std::process::id()));
        let path = dir.join("settings.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, r#"{"iso": "/games/ssx.iso", "track": "alps0101", "vsync": true}"#).unwrap();
        let kept = PortSettings::from_json(&Json::Object(read_file(&path).unwrap())).0;
        let s = PortSettings { vsync: false, music_volume: 0.4, ..kept.clone() };
        save_file(&path, &kept, &s).unwrap();
        let m = read_file(&path).unwrap();
        assert_eq!(m["iso"], "/games/ssx.iso");
        assert_eq!(m["track"], "alps0101");
        assert_eq!(m["vsync"], false);
        assert_eq!(m["music_volume"], 0.4);
        assert!(!m.contains_key("subdivide") && !m.contains_key("particles"));
        assert_eq!(PortSettings::from_json(&Json::Object(m)).0, s);
        assert!(!path.with_extension("json.partial").exists());
        assert!(read_file(&dir.join("missing.json")).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_save_keeps_what_the_launcher_changed_meanwhile() {
        let dir = std::env::temp_dir().join(format!("ava-options-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{"vsync": true, "music_volume": 1.0, "resources": {"cache_mib": 1024}}"#).unwrap();
        let kept = PortSettings::from_json(&Json::Object(read_file(&path).unwrap())).0;
        std::fs::write(
            &path,
            r#"{"vsync": false, "music_volume": 1.0, "future": 7, "resources": {"cache_mib": 1024}}"#,
        )
        .unwrap();
        let s = PortSettings { music_volume: 0.5, ..kept.clone() };
        save_file(&path, &kept, &s).unwrap();
        let m = read_file(&path).unwrap();
        assert_eq!(
            (&m["vsync"], &m["music_volume"], &m["future"]),
            (&Json::Bool(false), &Json::from(0.5), &Json::from(7))
        );
        let w = PortSettings {
            window: Some(WindowChoice { settings: Default::default(), exclusive: true, borderless: true }),
            ..s.clone()
        };
        save_file(&path, &s, &w).unwrap();
        assert_eq!(read_file(&path).unwrap(), m);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_window_mode_steps_through_what_is_offered() {
        let mut s = PortSettings::default();
        assert!(!Item::WindowMode.enabled(&s) && !Item::WindowMode.step(&mut s, true));
        s.window = Some(WindowChoice { settings: Default::default(), exclusive: false, borderless: true });
        let mode = |s: &PortSettings| s.window.as_ref().map(|w| (w.settings.mode, w.settings.fullscreen));
        assert!(Item::WindowMode.step(&mut s, true));
        assert_eq!(mode(&s), Some((WindowMode::Borderless, WindowMode::Borderless)));
        assert!(Item::WindowMode.step(&mut s, true));
        assert_eq!(mode(&s), Some((WindowMode::Windowed, WindowMode::Borderless)));
        if let Some(w) = s.window.as_mut() {
            w.exclusive = true;
        }
        assert!(Item::WindowMode.step(&mut s, false));
        assert_eq!(mode(&s), Some((WindowMode::Exclusive, WindowMode::Exclusive)));
        Item::WindowMode.reset(&mut s, &PortSettings::default());
        assert_eq!(mode(&s), Some((WindowMode::Windowed, WindowMode::Exclusive)));
        if let Some(w) = s.window.as_mut() {
            (w.exclusive, w.borderless) = (false, false);
        }
        assert!(!Item::WindowMode.step(&mut s, true));
        assert_eq!(mode(&s), Some((WindowMode::Windowed, WindowMode::Exclusive)));
    }

    #[test]
    fn the_render_resolution_steps_through_the_presets() {
        let mut s = PortSettings::default();
        assert!(!Item::RenderResolution.enabled(&s) && !Item::RenderResolution.step(&mut s, true));
        s.window = Some(WindowChoice { settings: Default::default(), exclusive: false, borderless: true });
        let height = |s: &PortSettings| s.window.as_ref().and_then(|w| w.settings.render_height);
        assert_eq!(height(&s), None);
        assert!(Item::RenderResolution.step(&mut s, false));
        assert_eq!(height(&s), Some(540));
        assert!(Item::RenderResolution.step(&mut s, true));
        assert_eq!(height(&s), None);
        assert!(Item::RenderResolution.step(&mut s, true));
        assert_eq!(height(&s), Some(2160));
        if let Some(w) = s.window.as_mut() {
            w.settings.render_height = Some(1080);
        }
        Item::RenderResolution.reset(&mut s, &PortSettings::default());
        assert_eq!(height(&s), None);
    }

    #[test]
    fn an_unreadable_file_is_never_written_over_unasked() {
        let dir = std::env::temp_dir().join(format!("ava-options-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let s = PortSettings { vsync: false, ..Default::default() };
        for broken in [&b"[1, 2"[..], b"{\"iso\": \"/games/ssx.iso\",", b"[]", &vec![b' '; MAX_FILE as usize + 1]] {
            std::fs::write(&path, broken).unwrap();
            assert!(matches!(save_file(&path, &PortSettings::default(), &s), Err(SaveError::Unreadable(_))));
            assert_eq!(std::fs::read(&path).unwrap(), broken, "left as it was");
        }
        let aside = replace_unreadable(&path, &s).unwrap();
        assert_eq!(std::fs::read(&aside).unwrap().len(), MAX_FILE as usize + 1, "kept aside whole");
        let (back, problems) = PortSettings::from_json(&Json::Object(read_file(&path).unwrap()));
        assert!(problems.is_empty() && back == s);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(feature = "net")]
    #[test]
    fn the_player_name_is_read_by_the_rule_and_written_back() {
        let s = PortSettings { player_name: Some("Elise".into()), ..Default::default() };
        let mut m = Map::new();
        s.write_json(&mut m);
        let (back, problems) = PortSettings::from_json(&Json::Object(m));
        assert!(problems.is_empty() && back == s);
        let (n, p) = PortSettings::from_json(&serde_json::json!({"player_name": " Elise "}));
        assert!(n.player_name.is_none() && p.len() == 1);
    }

    #[cfg(not(feature = "net"))]
    #[test]
    fn without_the_network_the_player_name_is_kept_untouched() {
        let mut m = Map::new();
        m.insert("player_name".into(), Json::String(" not checked here ".into()));
        let (s, problems) = PortSettings::from_json(&Json::Object(m.clone()));
        assert!(problems.is_empty());
        s.write_json(&mut m);
        assert_eq!(m["player_name"], " not checked here ");
    }

    #[test]
    fn the_achievement_notices_are_on_by_default_and_kept() {
        let mut s = PortSettings::default();
        assert!(s.achievement_notices);
        assert!(Page::Menus.items().contains(&Item::AchievementNotices) && ALL.contains(&Item::AchievementNotices));
        assert_eq!(
            (Item::AchievementNotices.name(), Item::AchievementNotices.title()),
            ("ava_opt_achievement_notices", "TXT_AVA_OPT_ACHIEVEMENT_NOTICES")
        );
        assert!(Item::AchievementNotices.step(&mut s, true) && !s.achievement_notices);
        let mut m = Map::new();
        s.write_json(&mut m);
        assert_eq!(m["achievement_notices"], Json::Bool(false));
        let (back, problems) = PortSettings::from_json(&Json::Object(m));
        assert!(problems.is_empty() && !back.achievement_notices);
        Item::AchievementNotices.reset(&mut s, &PortSettings::default());
        assert!(s.achievement_notices);
        let (bad, p) = PortSettings::from_json(&serde_json::json!({ "achievement_notices": "off" }));
        assert!(bad.achievement_notices && p.len() == 1 && p[0].contains("achievement_notices"), "{p:?}");
    }

    #[test]
    fn every_option_is_defined_for_its_view() {
        let defined = include_str!("../../../../../../assets/fe/viewmodels/datadefinitions/avaoptions.dd");
        let defined: String = defined.split_whitespace().collect();
        for item in ALL.iter().chain(&NET_ITEMS) {
            let name = item.name();
            let entry = format!(
                r#"{{"viewname":"{name}","type":"object","dpname":"dp_{name}","actions":[{{"viewname":"prev","actionname":"A_TogglePreviousItem"}},{{"viewname":"next","actionname":"A_ToggleNextItem"}}]}}"#
            );
            assert_eq!(defined.matches(&entry).count(), 1, "{name}");
        }
    }

    #[test]
    fn showing_friends_the_event_is_on_by_default_and_kept() {
        let mut s = PortSettings::default();
        assert!(s.show_my_event);
        assert!(Page::Menus.items().contains(&Item::ShowMyEvent) && ALL.contains(&Item::ShowMyEvent));
        assert!(Item::ShowMyEvent.step(&mut s, true) && !s.show_my_event);
        let mut m = Map::new();
        s.write_json(&mut m);
        assert_eq!(m["show_my_event"], Json::Bool(false));
        let (back, problems) = PortSettings::from_json(&Json::Object(m));
        assert!(problems.is_empty() && !back.show_my_event);
        Item::ShowMyEvent.reset(&mut s, &PortSettings::default());
        assert!(s.show_my_event);
        let (bad, p) = PortSettings::from_json(&serde_json::json!({ "show_my_event": 1 }));
        assert!(bad.show_my_event && p.len() == 1 && p[0].contains("show_my_event"), "{p:?}");
    }
}
