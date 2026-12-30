use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use ssx_config::port_options::{
    AnisotropicFiltering, AntiAliasing, ButtonIcons, DiscordPresence, Fps, FrameLimit, MenuFocus, PerfOverlay,
    RangeMovies, ResolutionScale, ShadowQuality, UiAntiAliasing, ViewDistance,
};
use ssx_config::settings_file::{self, UpdateError};
use ssx_files::newer::Syntax;

const MERGE_LEVELS: u32 = 2;
const NAME_CHARS: usize = 64;

pub fn app_dir() -> PathBuf {
    ssx_assets::setup::app_dir()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Viewer,
    Ride,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shading {
    #[default]
    Auto,
    Textured,
    Height,
    Material,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Music {
    #[default]
    Auto,
    DeadlyDescent,
    Licensed,
    Off,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub iso: Option<PathBuf>,
    pub game_data: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_data_seen: Option<PathBuf>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub setup_offer_left: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup_offer_folder: Option<PathBuf>,
    pub mode: Mode,
    pub track: String,
    pub drop: usize,
    pub lighting: Option<String>,
    pub character: String,
    pub subdivide: u32,
    #[serde(deserialize_with = "view_distance_in", serialize_with = "view_distance_out")]
    pub view_distance: ViewDistance,
    pub shading: Shading,
    pub hud: bool,
    pub vsync: bool,
    #[serde(deserialize_with = "frame_limit_in", serialize_with = "frame_limit_out")]
    pub frame_limit: FrameLimit,
    #[serde(
        deserialize_with = "frame_limit_custom_in",
        serialize_with = "frame_limit_custom_out",
        skip_serializing_if = "Option::is_none"
    )]
    pub frame_limit_custom: Option<Fps>,
    #[serde(deserialize_with = "perf_overlay_in", serialize_with = "perf_overlay_out")]
    pub perf_overlay: PerfOverlay,
    #[serde(deserialize_with = "resolution_scale_in", serialize_with = "resolution_scale_out")]
    pub resolution_scale: ResolutionScale,
    #[serde(deserialize_with = "shadow_quality_in", serialize_with = "shadow_quality_out")]
    pub shadow_quality: ShadowQuality,
    pub bloom: bool,
    #[serde(deserialize_with = "anti_aliasing_in", serialize_with = "anti_aliasing_out")]
    pub anti_aliasing: AntiAliasing,
    #[serde(deserialize_with = "anisotropic_filtering_in", serialize_with = "anisotropic_filtering_out")]
    pub anisotropic_filtering: AnisotropicFiltering,
    #[serde(deserialize_with = "ui_anti_aliasing_in", serialize_with = "ui_anti_aliasing_out")]
    pub ui_anti_aliasing: UiAntiAliasing,
    pub wireframe: bool,
    pub music: Music,
    pub music_volume: f32,
    pub sfx: bool,
    pub sfx_volume: f32,
    pub particles: bool,
    pub snow_tracks: bool,
    pub local_lights: bool,
    pub game_post: bool,
    pub game_sky: bool,
    pub boost_meter: f32,
    #[serde(deserialize_with = "range_movies_in", serialize_with = "range_movies_out")]
    pub range_movies: RangeMovies,
    #[serde(deserialize_with = "menu_focus_in", serialize_with = "menu_focus_out")]
    pub menu_focus: MenuFocus,
    #[serde(
        deserialize_with = "button_icons_in",
        serialize_with = "button_icons_out",
        skip_serializing_if = "button_icons_are_default"
    )]
    pub button_icons: ButtonIcons,
    pub camera_cycle_forward: bool,
    pub smooth_close_camera: bool,
    pub keep_camera: bool,
    pub globe_memory: bool,
    pub gear_by_perk: bool,
    #[serde(deserialize_with = "discord_presence_in", serialize_with = "discord_presence_out")]
    pub discord_presence: DiscordPresence,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_links: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discord_starts: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(rename = "masters", deserialize_with = "crate::retired::present", skip_serializing)]
    pub old_masters: bool,
    #[serde(rename = "objects", deserialize_with = "crate::retired::present", skip_serializing)]
    pub old_objects: bool,
    #[serde(deserialize_with = "host_leniently", skip_serializing_if = "host_is_default")]
    pub host: crate::host::HostSettings,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resources: Option<serde_json::Value>,
    #[serde(deserialize_with = "display_leniently", serialize_with = "display_out")]
    pub display: ssx_config::display::DisplaySettings,
    #[serde(skip)]
    pub display_notes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launcher_window: Option<LauncherWindow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launcher_build: Option<LauncherBuild>,
    pub skip_launcher: bool,
    pub check_at_start: bool,
    pub news: bool,
    pub reduce_motion: bool,
    #[serde(skip)]
    pub notes: Vec<String>,
}

fn display_leniently<'de, D: serde::Deserializer<'de>>(d: D) -> Result<ssx_config::display::DisplaySettings, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(ssx_config::display::DisplaySettings::from_json(Some(&value)).0)
}

fn display_out<S: serde::Serializer>(s: &ssx_config::display::DisplaySettings, out: S) -> Result<S::Ok, S::Error> {
    s.to_json().serialize(out)
}

fn view_distance_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<ViewDistance, D::Error> {
    let meters = f64::deserialize(d)?;
    ViewDistance::nearest(meters).ok_or_else(|| serde::de::Error::custom("not a view distance in metres"))
}

fn view_distance_out<S: serde::Serializer>(v: &ViewDistance, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_u32(v.meters())
}

fn frame_limit_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<FrameLimit, D::Error> {
    let v = Json::deserialize(d)?;
    FrameLimit::from_json(&v).ok_or_else(|| {
        serde::de::Error::custom(format!(
            "not a frame limit (0, a whole number from {} to {}, \"{}\")",
            Fps::MIN,
            Fps::MAX,
            FrameLimit::REFRESH_NAME
        ))
    })
}

fn frame_limit_out<S: serde::Serializer>(l: &FrameLimit, out: S) -> Result<S::Ok, S::Error> {
    l.to_json().serialize(out)
}

fn frame_limit_custom_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Fps>, D::Error> {
    let v = Json::deserialize(d)?;
    match Fps::from_json(&v) {
        Some(f) => Ok(Some(f)),
        None => Err(serde::de::Error::custom(format!("not a frame limit from {} to {}", Fps::MIN, Fps::MAX))),
    }
}

fn frame_limit_custom_out<S: serde::Serializer>(c: &Option<Fps>, out: S) -> Result<S::Ok, S::Error> {
    match c {
        Some(f) => out.serialize_u32(f.get()),
        None => out.serialize_none(),
    }
}

fn resolution_scale_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<ResolutionScale, D::Error> {
    let name = String::deserialize(d)?;
    ResolutionScale::from_name(&name).ok_or_else(|| serde::de::Error::custom("not a resolution scale"))
}

fn resolution_scale_out<S: serde::Serializer>(r: &ResolutionScale, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(r.name())
}

fn shadow_quality_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<ShadowQuality, D::Error> {
    let name = String::deserialize(d)?;
    ShadowQuality::from_name(&name).ok_or_else(|| serde::de::Error::custom("not a shadow quality"))
}

fn shadow_quality_out<S: serde::Serializer>(q: &ShadowQuality, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(q.name())
}

fn anisotropic_filtering_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<AnisotropicFiltering, D::Error> {
    let name = String::deserialize(d)?;
    AnisotropicFiltering::from_name(&name).ok_or_else(|| serde::de::Error::custom("not an anisotropic filtering level"))
}

fn anisotropic_filtering_out<S: serde::Serializer>(a: &AnisotropicFiltering, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(a.name())
}

fn anti_aliasing_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<AntiAliasing, D::Error> {
    let name = String::deserialize(d)?;
    AntiAliasing::from_name(&name).ok_or_else(|| serde::de::Error::custom("not an anti-aliasing choice"))
}

fn anti_aliasing_out<S: serde::Serializer>(a: &AntiAliasing, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(a.name())
}

fn ui_anti_aliasing_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<UiAntiAliasing, D::Error> {
    let name = String::deserialize(d)?;
    UiAntiAliasing::from_name(&name).ok_or_else(|| serde::de::Error::custom("not a menu anti-aliasing level"))
}

fn ui_anti_aliasing_out<S: serde::Serializer>(a: &UiAntiAliasing, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(a.name())
}

fn range_movies_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<RangeMovies, D::Error> {
    let name = String::deserialize(d)?;
    RangeMovies::from_name(&name).ok_or_else(|| serde::de::Error::custom("not a range movies choice"))
}

fn range_movies_out<S: serde::Serializer>(r: &RangeMovies, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(r.name())
}

fn perf_overlay_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<PerfOverlay, D::Error> {
    let name = String::deserialize(d)?;
    PerfOverlay::from_name(&name).ok_or_else(|| serde::de::Error::custom("not a performance overlay level"))
}

fn perf_overlay_out<S: serde::Serializer>(p: &PerfOverlay, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(p.name())
}

fn menu_focus_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<MenuFocus, D::Error> {
    let name = String::deserialize(d)?;
    MenuFocus::from_name(&name).ok_or_else(|| serde::de::Error::custom("not a menu focus choice"))
}

fn menu_focus_out<S: serde::Serializer>(m: &MenuFocus, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(m.name())
}

fn button_icons_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<ButtonIcons, D::Error> {
    let name = String::deserialize(d)?;
    ButtonIcons::from_name(&name).ok_or_else(|| serde::de::Error::custom("not a button icons choice"))
}

fn button_icons_out<S: serde::Serializer>(b: &ButtonIcons, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(b.name())
}

fn button_icons_are_default(b: &ButtonIcons) -> bool {
    *b == ButtonIcons::default()
}

fn discord_presence_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<DiscordPresence, D::Error> {
    let name = String::deserialize(d)?;
    DiscordPresence::from_name(&name).ok_or_else(|| serde::de::Error::custom("not a Discord presence choice"))
}

fn discord_presence_out<S: serde::Serializer>(p: &DiscordPresence, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(p.name())
}

fn host_is_default(h: &crate::host::HostSettings) -> bool {
    *h == crate::host::HostSettings::default()
}

fn host_leniently<'de, D: serde::Deserializer<'de>>(d: D) -> Result<crate::host::HostSettings, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

pub const GAME_LINKS: &str = ssx_install::links::MEMBER;
const DISCORD_STARTS: &str = "discord_starts";

impl Default for Settings {
    fn default() -> Self {
        Self {
            iso: None,
            game_data: None,
            game_data_seen: None,
            setup_offer_left: false,
            setup_offer_folder: None,
            mode: Mode::Viewer,
            track: "alps0101".into(),
            drop: 0,
            lighting: None,
            character: ssx_assets::character::DEFAULT_CHARACTER.into(),
            subdivide: ssx_assets::subdiv::GAME_LEVELS as u32,
            view_distance: ViewDistance::ORIGINAL,
            shading: Shading::Auto,
            hud: true,
            vsync: true,
            frame_limit: FrameLimit::Off,
            frame_limit_custom: None,
            perf_overlay: PerfOverlay::Off,
            resolution_scale: ResolutionScale::Native,
            shadow_quality: ShadowQuality::Original,
            bloom: true,
            anti_aliasing: AntiAliasing::Fxaa,
            anisotropic_filtering: AnisotropicFiltering::Off,
            ui_anti_aliasing: UiAntiAliasing::Off,
            wireframe: false,
            music: Music::Auto,
            music_volume: 1.0,
            sfx: true,
            sfx_volume: 1.0,
            particles: true,
            snow_tracks: true,
            local_lights: true,
            game_post: true,
            game_sky: true,
            boost_meter: 0.0,
            range_movies: RangeMovies::EveryTime,
            menu_focus: MenuFocus::FirstItem,
            button_icons: ButtonIcons::Xbox360,
            camera_cycle_forward: false,
            smooth_close_camera: false,
            keep_camera: false,
            globe_memory: false,
            gear_by_perk: false,
            // PORT(choice): Discord Rich Presence is on by default in the launcher (the user's decision, 2026-11-15:
            // on, and the player can turn it off); the game without the launcher's flag shows none. The console had
            // no Discord.
            discord_presence: DiscordPresence::On,
            game_links: None,
            discord_starts: None,
            player_name: None,
            language: None,
            old_masters: false,
            old_objects: false,
            resources: None,
            host: crate::host::HostSettings::default(),
            display: Default::default(),
            display_notes: Vec::new(),
            launcher_window: None,
            launcher_build: None,
            // PORT(choice): off, the launcher as before; on, a plain start goes to the game without its window (issue
            // 13). The console had no launcher.
            skip_launcher: false,
            // PORT(choice): the update check at the start and the news on, the motion as the approved mockup has it
            // (its Settings, Updates and Launcher: "Check at start" on, "News on the Play page" on, "Reduce motion"
            // off). The console had no launcher.
            check_at_start: true,
            news: true,
            reduce_motion: false,
            notes: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LauncherBuild {
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<u16>,
}

impl LauncherBuild {
    pub fn this() -> Self {
        Self { version: ssx_core::build::VERSION.to_owned(), build: ssx_core::build::this().number() }
    }

    pub fn later_than(&self, before: &Self) -> Option<bool> {
        let (a, b) = (semver::Version::parse(&self.version).ok()?, semver::Version::parse(&before.version).ok()?);
        Some((a, self.build) > (b, before.build))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LauncherWindow {
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[i32; 2]>,
}

// PORT(choice): the launcher's window at least 960 × 600 points (the approved mockup's `.small` window) and at most
// 16384 a side (wgpu's largest texture side on the GPUs the launcher runs on): a size out of that range in the file
// is not used. The console had no launcher.
pub const WINDOW_MIN: [f32; 2] = [960.0, 600.0];
pub const WINDOW_MAX: f32 = 16384.0;

impl LauncherWindow {
    pub fn size(&self) -> Option<[f32; 2]> {
        let fits = |v: f32, min: f32| v.is_finite() && (min..=WINDOW_MAX).contains(&v);
        (fits(self.width, WINDOW_MIN[0]) && fits(self.height, WINDOW_MIN[1])).then_some([self.width, self.height])
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        app_dir().join("settings.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &Path) -> Self {
        match settings_file::read_object(path) {
            Ok(m) => Self::from_object(&m),
            Err(e) => {
                let newer = Syntax::Json.check_file(path, settings_file::FORMAT).is_err();
                let what = match newer {
                    true => format!("the launcher's defaults are used and no change is saved. {}", crate::backup::HINT),
                    false => "the launcher's defaults are used; the file is kept until a change is saved".to_owned(),
                };
                Settings { notes: vec![format!("{e:#}: {what}")], ..Settings::default() }
            }
        }
    }

    pub fn from_object(m: &Map<String, Json>) -> Self {
        let mut notes = Vec::new();
        let mut s = match serde_json::from_value::<Settings>(Json::Object(m.clone())) {
            Ok(s) => s,
            Err(_) => {
                let mut good = Map::new();
                for (k, v) in m {
                    let one = Map::from_iter([(k.clone(), v.clone())]);
                    if serde_json::from_value::<Settings>(Json::Object(one)).is_ok() {
                        good.insert(k.clone(), v.clone());
                    } else {
                        let k = ssx_core::text::quoted_max(k, NAME_CHARS);
                        notes
                            .push(format!("settings.json: {k} has a value the launcher cannot read: its default used"));
                    }
                }
                serde_json::from_value(Json::Object(good)).unwrap_or_else(|e| {
                    notes.push(format!("settings.json: {e}: the launcher's defaults used"));
                    Settings::default()
                })
            }
        };
        (s.display, s.display_notes) =
            ssx_config::display::DisplaySettings::from_json(m.get(ssx_config::display::MEMBER));
        // PORT(choice): a Discord presence member the launcher cannot read turns the presence off (it is noted with
        // the others): a switch the player may have turned off is not taken as on. The console had no Discord.
        if m.get(DiscordPresence::MEMBER).is_some_and(|v| v.as_str().and_then(DiscordPresence::from_name).is_none()) {
            s.discord_presence = DiscordPresence::Off;
        }
        // PORT(choice): likewise a links choice the launcher cannot read is an "off": the default (on) must not go over
        // what may have been the player's no. The console had no links.
        for (member, choice) in [(GAME_LINKS, &mut s.game_links), (DISCORD_STARTS, &mut s.discord_starts)] {
            if m.get(member).is_some_and(|v| !v.is_boolean() && !v.is_null()) {
                *choice = Some(false);
            }
        }
        let unread;
        (s.anti_aliasing, unread) =
            AntiAliasing::from_members(m.get(AntiAliasing::MEMBER), m.get(AntiAliasing::OLD_MEMBER));
        if unread.contains(&AntiAliasing::OLD_MEMBER) {
            let k = ssx_core::text::quoted(AntiAliasing::OLD_MEMBER);
            notes.push(format!("settings.json: {k} has a value the launcher cannot read: its default used"));
        }
        s.notes = notes;
        s
    }

    fn object(&self) -> Result<Map<String, Json>, UpdateError> {
        match serde_json::to_value(self) {
            Ok(Json::Object(mut m)) => {
                m.insert(AntiAliasing::OLD_MEMBER.into(), Json::Bool(self.anti_aliasing.old_switch()));
                Ok(m)
            }
            Ok(_) => Err(UpdateError::Failed(anyhow::anyhow!("the settings are not an object"))),
            Err(e) => Err(UpdateError::Failed(e.into())),
        }
    }

    pub fn save_to(&self, path: &Path, base: &Settings) -> Result<Settings, UpdateError> {
        let (ours, base) = (self.object()?, base.object()?);
        let written = settings_file::update_object(path, |m| {
            settings_file::merge_changes(m, &base, &ours, MERGE_LEVELS);
            m.remove("masters");
            m.remove("objects");
            for member in ssx_config::port_options::RETIRED_MEMBERS {
                m.remove(member);
            }
            Ok(())
        })?;
        Ok(Self::from_object(&written))
    }

    pub fn reload(&mut self, base: &mut Settings) -> Result<(), String> {
        self.reload_from(&Self::path(), base)
    }

    pub fn reload_from(&mut self, path: &Path, base: &mut Settings) -> Result<(), String> {
        let theirs = settings_file::read_object(path).map_err(|e| format!("{e:#}"))?;
        let (ours, old) = (self.object().map_err(|e| e.to_string())?, base.object().map_err(|e| e.to_string())?);
        let mut merged = theirs.clone();
        settings_file::merge_changes(&mut merged, &old, &ours, MERGE_LEVELS);
        *self = Self::from_object(&merged);
        *base = Self::from_object(&theirs);
        Ok(())
    }

    pub fn replace_unreadable_at(&self, path: &Path) -> anyhow::Result<(PathBuf, Settings)> {
        let members = self.object().map_err(|e| anyhow::anyhow!("{e}"))?;
        let aside = settings_file::replace_unreadable(path, members)?;
        let written = settings_file::read_object(path)?;
        Ok((aside, Self::from_object(&written)))
    }

    pub fn rebased(&self, written: &Settings, snapshot: &Settings) -> Settings {
        match (written.object(), snapshot.object(), self.object()) {
            (Ok(mut merged), Ok(base), Ok(ours)) => {
                settings_file::merge_changes(&mut merged, &base, &ours, MERGE_LEVELS);
                Self::from_object(&merged)
            }
            _ => self.clone(),
        }
    }

    pub fn data_state(&self) -> ssx_assets::folder::State {
        ssx_assets::folder::state(&self.game_data())
    }

    pub fn data_ready(&self) -> bool {
        self.data_state().playable()
    }

    pub fn game_data(&self) -> PathBuf {
        self.game_data.clone().unwrap_or_else(ssx_assets::setup::default_data_dir)
    }

    pub fn game_data_gone(&self, state: &ssx_assets::folder::State) -> bool {
        *state == ssx_assets::folder::State::Missing && self.game_data_seen.as_ref() == Some(&self.game_data())
    }

    pub fn big_root(&self) -> PathBuf {
        ssx_assets::setup::big_root(&self.game_data())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_games_player_name_survives_the_launchers_save() {
        let s: Settings =
            serde_json::from_str(r#"{"vsync": false, "player_name": "Elise", "unknown_member": "x"}"#).unwrap();
        assert_eq!(s.player_name.as_deref(), Some("Elise"));
        let back = serde_json::to_string(&s).unwrap();
        assert!(back.contains(r#""player_name":"Elise""#), "{back}");
        let none = serde_json::to_string(&Settings::default()).unwrap();
        assert!(!none.contains("player_name"), "no member written when the game set none");
    }

    #[test]
    fn the_windows_place_is_two_whole_numbers_or_none() {
        let read = |text: &str| serde_json::from_str::<LauncherWindow>(text).ok();
        let no_place = read(r#"{"width": 1280, "height": 800, "maximized": false}"#).unwrap();
        assert_eq!(no_place.at, None);
        assert!(!serde_json::to_string(&no_place).unwrap().contains("\"at\""), "no place written when none was told");
        let placed = read(r#"{"width": 1280, "height": 800, "maximized": true, "at": [-1920, 40]}"#).unwrap();
        assert_eq!(placed.at, Some([-1920, 40]));
        for bad in [r#"[1, 2, 3]"#, r#"[1.5, 2]"#, r#"[4294967296, 0]"#, r#""10,20""#, r#"[1]"#] {
            let text = format!(r#"{{"width": 1280, "height": 800, "maximized": false, "at": {bad}}}"#);
            assert_eq!(read(&text), None, "{bad}");
        }
    }

    #[test]
    fn the_language_survives_the_launchers_save() {
        let s: Settings = serde_json::from_str(r#"{"language": "fre_fr"}"#).unwrap();
        assert_eq!(s.language.as_deref(), Some("fre_fr"));
        let back = serde_json::to_string(&s).unwrap();
        assert!(back.contains(r#""language":"fre_fr""#), "{back}");
        assert!(!serde_json::to_string(&Settings::default()).unwrap().contains("language"));
    }

    #[test]
    fn the_range_movies_choice_is_kept_by_its_name() {
        let s: Settings = serde_json::from_str(r#"{"range_movies": "FirstTimeOnly"}"#).unwrap();
        assert_eq!(s.range_movies, RangeMovies::FirstTimeOnly);
        assert!(serde_json::to_string(&s).unwrap().contains(r#""range_movies":"FirstTimeOnly""#));
        assert_eq!(Settings::default().range_movies, RangeMovies::EveryTime, "the game's by default");
        for bad in [r#""first-time-only""#, r#""Once""#, "true", "1", "null", r#"["FirstTimeOnly"]"#] {
            let m: Map<String, Json> = serde_json::from_str(&format!(r#"{{"range_movies": {bad}, "vsync": false}}"#))
                .unwrap_or_else(|e| panic!("{bad}: {e}"));
            let s = Settings::from_object(&m);
            assert_eq!((s.range_movies, s.vsync), (RangeMovies::EveryTime, false), "{bad}: the rest read");
            assert!(s.notes.len() == 1 && s.notes[0].contains("range_movies"), "{bad}: {:?}", s.notes);
        }
    }

    #[test]
    fn the_links_choices_are_none_until_the_player_makes_them() {
        let read = |text: &str| {
            let s = Settings::from_object(&serde_json::from_str(text).unwrap());
            (s.game_links, s.discord_starts, s.notes.len())
        };
        assert_eq!((Settings::default().game_links, Settings::default().discord_starts), (None, None));
        assert_eq!(read(r#"{"vsync": false, "discord_presence": "Off"}"#), (None, None, 0), "a file of before");
        assert_eq!(read(r#"{"game_links": false, "discord_starts": true}"#), (Some(false), Some(true), 0));
        assert_eq!(read(r#"{"game_links": "no", "discord_starts": null}"#), (Some(false), None, 1));
        let written = Settings::default().object().unwrap();
        assert!(!written.contains_key(GAME_LINKS) && !written.contains_key(DISCORD_STARTS), "no choice is written");
        let chosen = Settings { game_links: Some(true), discord_starts: Some(false), ..Settings::default() };
        let written = chosen.object().unwrap();
        assert_eq!((&written[GAME_LINKS], &written[DISCORD_STARTS]), (&Json::Bool(true), &Json::Bool(false)));
    }

    #[test]
    fn the_discord_presence_switch_is_kept_and_an_unreadable_one_is_off() {
        assert_eq!(Settings::default().discord_presence, DiscordPresence::On);
        let none: Map<String, Json> = serde_json::from_str(r#"{"vsync": false}"#).unwrap();
        assert_eq!(Settings::from_object(&none).discord_presence, DiscordPresence::On, "a file of before: on");
        let off: Map<String, Json> = serde_json::from_str(r#"{"discord_presence": "Off"}"#).unwrap();
        let s = Settings::from_object(&off);
        assert_eq!((s.discord_presence, s.notes.len()), (DiscordPresence::Off, 0));
        assert!(serde_json::to_string(&s).unwrap().contains(r#""discord_presence":"Off""#));
        for bad in [r#""off""#, r#""Aus""#, "false", "0", "null", r#"["On"]"#, r#"{"On": true}"#] {
            let m: Map<String, Json> =
                serde_json::from_str(&format!(r#"{{"discord_presence": {bad}, "vsync": false}}"#)).unwrap();
            let s = Settings::from_object(&m);
            assert_eq!((s.discord_presence, s.vsync), (DiscordPresence::Off, false), "{bad}: off, the rest read");
            assert!(s.notes.len() == 1 && s.notes[0].contains("discord_presence"), "{bad}: {:?}", s.notes);
        }
    }

    #[test]
    fn the_view_distance_is_kept_in_metres_and_clamped() {
        let s: Settings = serde_json::from_str(r#"{"view_distance": 1500}"#).unwrap();
        assert_eq!(s.view_distance.meters(), 1500);
        assert!(serde_json::to_string(&s).unwrap().contains(r#""view_distance":1500"#));
        assert!(Settings::default().view_distance.is_original(), "the original's by default");
        for (v, m) in [("1e9", 8000), ("-1", 200), ("649.9", 600), ("650", 700)] {
            let s: Settings = serde_json::from_str(&format!(r#"{{"view_distance": {v}}}"#)).unwrap();
            assert_eq!(s.view_distance.meters(), m, "{v}");
        }
        for bad in [r#""600""#, "true", "null", "[600]", r#"{"m": 600}"#] {
            let m: Map<String, Json> = serde_json::from_str(&format!(r#"{{"view_distance": {bad}, "vsync": false}}"#))
                .unwrap_or_else(|e| panic!("{bad}: {e}"));
            let s = Settings::from_object(&m);
            assert!(s.view_distance.is_original() && !s.vsync, "{bad}: the rest read");
            assert!(s.notes.len() == 1 && s.notes[0].contains("view_distance"), "{bad}: {:?}", s.notes);
        }
    }

    #[test]
    fn the_graphics_settings_read_back_and_a_bad_value_keeps_the_default() {
        let d = Settings::default();
        assert_eq!(
            (d.frame_limit, d.resolution_scale, d.shadow_quality, d.bloom, d.anti_aliasing),
            (FrameLimit::Off, ResolutionScale::Native, ShadowQuality::Original, true, AntiAliasing::Fxaa)
        );
        let text = r#"{"frame_limit": 60, "resolution_scale": "Quality", "shadow_quality": "Low", "bloom": false,
            "anti_aliasing": "SmaaMedium"}"#;
        let s: Settings = serde_json::from_str(text).unwrap();
        assert_eq!(
            (s.frame_limit, s.resolution_scale, s.shadow_quality, s.bloom, s.anti_aliasing),
            (
                FrameLimit::at(60).unwrap(),
                ResolutionScale::Quality,
                ShadowQuality::Low,
                false,
                AntiAliasing::SmaaMedium
            )
        );
        let back = serde_json::to_string(&s).unwrap();
        for part in [r#""frame_limit":60"#, r#""resolution_scale":"Quality""#, r#""shadow_quality":"Low""#] {
            assert!(back.contains(part), "{part}: {back}");
        }
        assert!(serde_json::to_string(&d).unwrap().contains(r#""frame_limit":0"#));
        assert!(!serde_json::to_string(&d).unwrap().contains("frame_limit_custom"));
        let s: Settings = serde_json::from_str(r#"{"frame_limit": "RefreshRate", "frame_limit_custom": 165}"#).unwrap();
        assert_eq!((s.frame_limit, s.frame_limit_custom), (FrameLimit::RefreshRate, Fps::new(165)));
        let back = serde_json::to_string(&s).unwrap();
        assert!(
            back.contains(r#""frame_limit":"RefreshRate""#) && back.contains(r#""frame_limit_custom":165"#),
            "{back}"
        );
        let s: Settings = serde_json::from_str(r#"{"frame_limit": 165}"#).unwrap();
        assert_eq!(s.frame_limit, FrameLimit::at(165).unwrap());
        for (member, bad) in [
            ("frame_limit", "9"),
            ("frame_limit", "1001"),
            ("frame_limit", "-1"),
            ("frame_limit", "60.5"),
            ("frame_limit", "1e99"),
            ("frame_limit", "18446744073709551615"),
            ("frame_limit", r#""60""#),
            ("frame_limit", r#""refresh""#),
            ("frame_limit", r#""NaN""#),
            ("frame_limit", "true"),
            ("frame_limit", "null"),
            ("frame_limit", "[60]"),
            ("frame_limit_custom", "0"),
            ("frame_limit_custom", "-165"),
            ("frame_limit_custom", "4000"),
            ("frame_limit_custom", "165.5"),
            ("frame_limit_custom", r#""165""#),
            ("frame_limit_custom", r#""RefreshRate""#),
            ("frame_limit_custom", "null"),
            ("frame_limit_custom", r#"{"fps": 165}"#),
            ("resolution_scale", r#""quality""#),
            ("resolution_scale", "1.5"),
            ("resolution_scale", r#""Ultra""#),
            ("shadow_quality", r#""low""#),
            ("shadow_quality", "[]"),
            ("bloom", r#""off""#),
            ("fxaa", "0"),
            ("anti_aliasing", r#""smaa-high""#),
            ("anti_aliasing", "false"),
        ] {
            let m: Map<String, Json> = serde_json::from_str(&format!(r#"{{"{member}": {bad}, "vsync": false}}"#))
                .unwrap_or_else(|e| panic!("{bad}: {e}"));
            let s = Settings::from_object(&m);
            assert!(!s.vsync, "{member} {bad}: the rest read");
            assert_eq!(
                (s.frame_limit, s.frame_limit_custom, s.resolution_scale, s.shadow_quality, s.bloom, s.anti_aliasing),
                (d.frame_limit, d.frame_limit_custom, d.resolution_scale, d.shadow_quality, d.bloom, d.anti_aliasing),
                "{member} {bad}: the default kept"
            );
            assert!(s.notes.len() == 1 && s.notes[0].contains(member), "{member} {bad}: {:?}", s.notes);
        }
    }

    #[test]
    fn the_anti_aliasing_reads_a_file_of_before_and_a_save_writes_both_members() {
        for a in AntiAliasing::ALL {
            let m = Settings { anti_aliasing: a, ..Settings::default() }.object().unwrap();
            assert!(m[AntiAliasing::MEMBER] == a.name() && m[AntiAliasing::OLD_MEMBER] == a.old_switch(), "{m:?}");
            let back = Settings::from_object(&m);
            assert!(back.anti_aliasing == a && back.notes.is_empty(), "{a:?}: {:?}", back.notes);
        }
        for (text, aa) in [
            (r#"{"vsync": false}"#, AntiAliasing::Fxaa),
            (r#"{"vsync": false, "fxaa": true}"#, AntiAliasing::Fxaa),
            (r#"{"vsync": false, "fxaa": false}"#, AntiAliasing::Off),
            (r#"{"vsync": false, "fxaa": false, "anti_aliasing": "SmaaLow"}"#, AntiAliasing::SmaaLow),
            (r#"{"vsync": false, "fxaa": true, "anti_aliasing": "Off"}"#, AntiAliasing::Off),
        ] {
            let m: Map<String, Json> = serde_json::from_str(text).unwrap();
            let s = Settings::from_object(&m);
            assert!(s.anti_aliasing == aa && !s.vsync && s.notes.is_empty(), "{text}: {:?}", s.notes);
        }
        let m: Map<String, Json> = serde_json::from_str(r#"{"fxaa": false, "anti_aliasing": "Msaa"}"#).unwrap();
        let s = Settings::from_object(&m);
        assert!(s.anti_aliasing == AntiAliasing::Fxaa && s.notes.len() == 1, "{:?}", s.notes);
        assert!(s.notes[0].contains("anti_aliasing"), "{:?}", s.notes);
        let path = temp("anti-aliasing");
        std::fs::write(&path, r#"{"fxaa": false, "player_name": "x"}"#).unwrap();
        let base = Settings::load_from(&path);
        assert_eq!(base.anti_aliasing, AntiAliasing::Off);
        let written = Settings { vsync: !base.vsync, ..base.clone() }.save_to(&path, &base).unwrap();
        assert_eq!(written.anti_aliasing, AntiAliasing::Off);
        let v = file(&path);
        assert!(v["fxaa"] == false && v.get("anti_aliasing").is_none() && v["player_name"] == "x", "{v}");
        Settings { anti_aliasing: AntiAliasing::SmaaUltra, ..written.clone() }.save_to(&path, &written).unwrap();
        let v = file(&path);
        assert!(v["fxaa"] == true && v["anti_aliasing"] == "SmaaUltra" && v["player_name"] == "x", "{v}");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_anisotropic_filtering_reads_back_and_a_bad_value_is_off() {
        assert_eq!(Settings::default().anisotropic_filtering, AnisotropicFiltering::Off);
        for a in AnisotropicFiltering::ALL {
            let s = Settings { anisotropic_filtering: a, ..Settings::default() };
            let m = s.object().unwrap();
            assert_eq!(m[AnisotropicFiltering::MEMBER], a.name());
            assert_eq!(Settings::from_object(&m).anisotropic_filtering, a);
        }
        for bad in [r#""32x""#, r#""off""#, "16", "true", "null", r#"["16x"]"#] {
            let m: Map<String, Json> =
                serde_json::from_str(&format!(r#"{{"anisotropic_filtering": {bad}, "vsync": false}}"#)).unwrap();
            let s = Settings::from_object(&m);
            assert!(!s.vsync && s.anisotropic_filtering == AnisotropicFiltering::Off, "{bad}");
            assert!(s.notes.len() == 1 && s.notes[0].contains("anisotropic_filtering"), "{bad}: {:?}", s.notes);
        }
    }

    #[test]
    fn the_ui_anti_aliasing_reads_back_and_a_bad_value_is_off() {
        assert_eq!(Settings::default().ui_anti_aliasing, UiAntiAliasing::Off);
        for a in UiAntiAliasing::ALL {
            let s = Settings { ui_anti_aliasing: a, ..Settings::default() };
            let m = s.object().unwrap();
            assert_eq!(m[UiAntiAliasing::MEMBER], a.name());
            assert_eq!(Settings::from_object(&m).ui_anti_aliasing, a);
        }
        for bad in [r#""16x""#, r#""off""#, "4", "true", "null", r#"["4x"]"#] {
            let m: Map<String, Json> =
                serde_json::from_str(&format!(r#"{{"ui_anti_aliasing": {bad}, "vsync": false}}"#)).unwrap();
            let s = Settings::from_object(&m);
            assert!(!s.vsync && s.ui_anti_aliasing == UiAntiAliasing::Off, "{bad}");
            assert!(s.notes.len() == 1 && s.notes[0].contains("ui_anti_aliasing"), "{bad}: {:?}", s.notes);
        }
    }

    fn qol(s: &Settings) -> ssx_config::port_options::Qol {
        ssx_config::port_options::Qol {
            camera_cycle_forward: s.camera_cycle_forward,
            smooth_close_camera: s.smooth_close_camera,
            keep_camera: s.keep_camera,
            globe_memory: s.globe_memory,
            gear_by_perk: s.gear_by_perk,
        }
    }

    #[test]
    fn the_quality_of_life_switches_are_the_games_members_and_off_unless_true() {
        assert!(qol(&Settings::default()).is_original(), "the original game by default");
        let names = Settings::default().object().unwrap();
        for member in ssx_config::port_options::Qol::MEMBERS {
            assert_eq!(names.get(member), Some(&Json::Bool(false)), "{member} is written");
            let on: Map<String, Json> = serde_json::from_str(&format!(r#"{{"{member}": true}}"#)).unwrap();
            let s = Settings::from_object(&on);
            assert!(qol(&s).on() == vec![member] && s.notes.is_empty(), "{member}: {:?}", s.notes);
            for bad in [r#""true""#, "1", "null", "[true]", r#"{"on": true}"#] {
                let m: Map<String, Json> =
                    serde_json::from_str(&format!(r#"{{"{member}": {bad}, "vsync": false}}"#)).unwrap();
                let s = Settings::from_object(&m);
                assert!(qol(&s).is_original() && !s.vsync, "{member} {bad}: off, the rest read");
                assert!(s.notes.len() == 1 && s.notes[0].contains(member), "{member} {bad}: {:?}", s.notes);
            }
        }
    }

    #[test]
    fn the_menu_focus_choice_is_kept_by_its_name() {
        let s: Settings = serde_json::from_str(r#"{"menu_focus": "LastItem"}"#).unwrap();
        assert_eq!(s.menu_focus, MenuFocus::LastItem);
        assert!(serde_json::to_string(&s).unwrap().contains(r#""menu_focus":"LastItem""#));
        assert_eq!(Settings::default().menu_focus, MenuFocus::FirstItem, "the game's by default");
        for bad in [r#""last-item""#, r#""Remember""#, "true", "1", "null", r#"["LastItem"]"#] {
            let m: Map<String, Json> = serde_json::from_str(&format!(r#"{{"menu_focus": {bad}, "vsync": false}}"#))
                .unwrap_or_else(|e| panic!("{bad}: {e}"));
            let s = Settings::from_object(&m);
            assert_eq!((s.menu_focus, s.vsync), (MenuFocus::FirstItem, false), "{bad}: the rest read");
            assert!(s.notes.len() == 1 && s.notes[0].contains("menu_focus"), "{bad}: {:?}", s.notes);
        }
    }

    #[test]
    fn the_button_icons_are_kept_as_the_game_keeps_them() {
        let s: Settings = serde_json::from_str(r#"{"button_icons": "PlayStation3"}"#).unwrap();
        assert_eq!(s.button_icons, ButtonIcons::PlayStation3);
        let back = s.object().unwrap();
        assert_eq!(back.get(ButtonIcons::MEMBER), Some(&Json::String("PlayStation3".into())));
        assert_eq!(Settings::default().button_icons, ButtonIcons::Xbox360, "the disc's own set by default");
        assert!(!Settings::default().object().unwrap().contains_key(ButtonIcons::MEMBER), "left out at the default");
        let xbox: Settings = serde_json::from_str(r#"{"button_icons": "Xbox360"}"#).unwrap();
        assert!(xbox.button_icons == ButtonIcons::Xbox360 && !xbox.object().unwrap().contains_key(ButtonIcons::MEMBER));
        for bad in [r#""PS3""#, r#""playstation3""#, r#""PlayStation 3""#, "1", "null", "true", r#"["PlayStation3"]"#] {
            let m: Map<String, Json> = serde_json::from_str(&format!(r#"{{"button_icons": {bad}, "vsync": false}}"#))
                .unwrap_or_else(|e| panic!("{bad}: {e}"));
            let s = Settings::from_object(&m);
            assert_eq!((s.button_icons, s.vsync), (ButtonIcons::Xbox360, false), "{bad}: the rest read");
            assert!(s.notes.len() == 1 && s.notes[0].contains("button_icons"), "{bad}: {:?}", s.notes);
        }

        let path = temp("button-icons");
        std::fs::write(&path, r#"{"future": {"a": 1}, "player_name": "Elise", "button_icons": "PS3"}"#).unwrap();
        let saved = Settings::load_from(&path);
        assert!(saved.button_icons == ButtonIcons::Xbox360 && saved.notes.len() == 1, "{:?}", saved.notes);
        let written = Settings { sfx: false, ..saved.clone() }.save_to(&path, &saved).unwrap();
        assert_eq!(file(&path)["button_icons"], "PS3", "a value it cannot read stays until a set is picked");
        let ps3 = Settings { button_icons: ButtonIcons::PlayStation3, ..written.clone() };
        let written = ps3.save_to(&path, &written).unwrap();
        let v = file(&path);
        assert!(v["button_icons"] == "PlayStation3" && v["future"]["a"] == 1 && v["player_name"] == "Elise", "{v}");
        assert!(written.button_icons == ButtonIcons::PlayStation3 && written.notes.is_empty());
        let xbox = Settings { button_icons: ButtonIcons::Xbox360, ..written.clone() };
        let written = xbox.save_to(&path, &written).unwrap();
        let v = file(&path);
        assert!(v.get("button_icons").is_none() && v["future"]["a"] == 1 && v["player_name"] == "Elise", "{v}");
        assert_eq!(written.button_icons, ButtonIcons::Xbox360);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_perf_overlay_level_is_kept_by_its_name() {
        assert_eq!(Settings::default().perf_overlay, PerfOverlay::Off, "off by default");
        for p in PerfOverlay::ALL {
            let s: Settings = serde_json::from_str(&format!(r#"{{"perf_overlay": "{}"}}"#, p.name())).unwrap();
            assert_eq!(s.perf_overlay, p);
            let back = serde_json::to_string(&s).unwrap();
            assert!(back.contains(&format!(r#""perf_overlay":"{}""#, p.name())), "{back}");
        }
        for bad in [r#""detailed""#, r#""FPS""#, r#""frame-time""#, r#""""#, "3", "true", "null", r#"["Fps"]"#] {
            let m: Map<String, Json> = serde_json::from_str(&format!(r#"{{"perf_overlay": {bad}, "vsync": false}}"#))
                .unwrap_or_else(|e| panic!("{bad}: {e}"));
            let s = Settings::from_object(&m);
            assert_eq!((s.perf_overlay, s.vsync), (PerfOverlay::Off, false), "{bad}: the rest read");
            assert!(s.notes.len() == 1 && s.notes[0].contains("perf_overlay"), "{bad}: {:?}", s.notes);
        }
    }

    #[test]
    fn the_games_resource_limits_survive_the_launchers_save() {
        let text = r#"{"vsync": false, "resources": {"download_limit_mib": 512, "server_scripts": false}}"#;
        let s: Settings = serde_json::from_str(text).unwrap();
        let back = serde_json::to_string(&s).unwrap();
        assert!(back.contains(r#""resources":{"download_limit_mib":512,"server_scripts":false}"#), "{back}");
        assert!(!serde_json::to_string(&Settings::default()).unwrap().contains("resources"));
    }

    #[test]
    fn an_old_master_list_is_read_noted_and_dropped_at_the_save() {
        for old in [r#"["https://m.example.org"]"#, "[]", r#""https://m.example.org""#, r#"[1, null]"#, "null"] {
            let text = format!(r#"{{"vsync": false, "player_name": "Elise", "masters": {old}}}"#);
            let s: Settings = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{old}: {e}"));
            assert!(s.old_masters && !s.vsync && s.player_name.as_deref() == Some("Elise"), "{old}: the rest kept");
            let back = serde_json::to_string(&s).unwrap();
            assert!(!back.contains("masters") && back.contains(r#""vsync":false"#), "{old}: {back}");
        }
        let fresh: Settings = serde_json::from_str(r#"{"vsync": false}"#).unwrap();
        assert!(!fresh.old_masters);
        assert!(!Settings::default().old_masters);
        assert!(!serde_json::to_string(&Settings::default()).unwrap().contains("masters"));
        assert!(crate::masters::old_member_note(true).is_some_and(|n| n.contains(ssx_core::OFFICIAL_MASTER)));
        assert_eq!(crate::masters::old_member_note(false), None);
    }

    #[test]
    fn an_old_objects_switch_is_read_noted_and_dropped_at_the_save() {
        for old in ["false", "true", r#""off""#, "null", "[1]"] {
            let text = format!(r#"{{"vsync": false, "wireframe": true, "objects": {old}}}"#);
            let s: Settings = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{old}: {e}"));
            assert!(s.old_objects && !s.vsync && s.wireframe, "{old}: the rest kept");
            let back = serde_json::to_string(&s).unwrap();
            assert!(!back.contains("objects") && back.contains(r#""vsync":false"#), "{old}: {back}");
        }
        assert!(!Settings::default().old_objects);
        assert!(!serde_json::to_string(&Settings::default()).unwrap().contains("objects"));
        assert!(crate::retired::objects_note(true).is_some_and(|n| n.contains("`objects`")));
        assert_eq!(crate::retired::objects_note(false), None);

        let path = temp("objects");
        std::fs::write(&path, r#"{"objects": false, "future": 1, "player_name": "Elise"}"#).unwrap();
        let saved = Settings::load_from(&path);
        assert!(saved.old_objects && saved.notes.is_empty(), "{:?}", saved.notes);
        let settings = Settings { sfx: false, ..saved.clone() };
        let written = settings.save_to(&path, &saved).unwrap();
        let v = file(&path);
        assert!(v.get("objects").is_none() && v["future"] == 1 && v["player_name"] == "Elise", "{v}");
        assert!(!written.old_objects && !written.sfx);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_games_retired_members_read_without_a_note_and_are_dropped_at_the_save() {
        let retired = ssx_config::port_options::RETIRED_MEMBERS;
        assert_eq!(retired, ["smooth_trails", "boot_movie"]);
        for member in retired {
            for old in ["true", "false", r#""on""#, r#""Skip""#, r#""EveryStart""#, "null", "[1]", r#"{"on": true}"#] {
                let text = format!(r#"{{"vsync": false, "wireframe": true, "{member}": {old}}}"#);
                let m: Map<String, Json> = serde_json::from_str(&text).unwrap();
                let s = Settings::from_object(&m);
                assert!(s.notes.is_empty() && !s.vsync && s.wireframe, "{member} {old}: {:?}", s.notes);
                let back = s.object().unwrap();
                assert!(retired.iter().all(|r| !back.contains_key(*r)), "{member} {old}: {back:?}");
            }
        }
        assert!(retired.iter().all(|r| !Settings::default().object().unwrap().contains_key(*r)));

        let path = temp("retired");
        let old = r#"{"smooth_trails": true, "boot_movie": "Skip", "future": 1, "player_name": "Elise"}"#;
        std::fs::write(&path, old).unwrap();
        let saved = Settings::load_from(&path);
        assert!(saved.notes.is_empty(), "{:?}", saved.notes);
        let settings = Settings { sfx: false, ..saved.clone() };
        let written = settings.save_to(&path, &saved).unwrap();
        let v = file(&path);
        assert!(retired.iter().all(|r| v.get(r).is_none()), "{v}");
        assert!(v["future"] == 1 && v["player_name"] == "Elise", "{v}");
        assert!(written.notes.is_empty() && !written.sfx);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("launcher-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("settings.json")
    }

    fn file(path: &Path) -> Json {
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn the_games_name_survives_a_launcher_save_from_an_older_copy() {
        let path = temp("name");
        std::fs::write(&path, r#"{"vsync": true, "track": "alps0101", "language": "fr"}"#).unwrap();
        let mut saved = Settings::load_from(&path);
        let mut settings = saved.clone();
        settings_file::update_object(&path, |m| {
            m.insert("player_name".into(), Json::String("Elise".into()));
            Ok(())
        })
        .unwrap();
        let base = ssx_config::display::DisplaySettings::default();
        let sized = ssx_config::display::DisplaySettings { window: Some((1600, 900)), ..base.clone() };
        ssx_config::display::write_member(&path, &base, &sized).unwrap();
        settings.display.mode = ssx_config::display::WindowMode::Borderless;
        let written = settings.save_to(&path, &saved).unwrap();
        (settings, saved) = (written.clone(), written);
        let v = file(&path);
        assert_eq!((v["player_name"].clone(), v["language"].clone()), (Json::from("Elise"), Json::from("fr")));
        assert_eq!(v["display"]["mode"], "Borderless");
        assert_eq!(v["display"]["window"], serde_json::json!({"width": 1600, "height": 900}), "the game's size kept");
        assert_eq!(settings.player_name.as_deref(), Some("Elise"), "the launcher shows the game's name");
        assert_eq!(saved.display.window, Some((1600, 900)));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_launcher_takes_what_the_game_wrote_when_it_closes() {
        let path = temp("reload");
        std::fs::write(&path, r#"{"vsync": true, "sfx_volume": 1.0}"#).unwrap();
        let mut saved = Settings::load_from(&path);
        let mut settings = Settings { vsync: false, ..saved.clone() };
        settings_file::update_object(&path, |m| {
            m.insert("player_name".into(), Json::String("Elise".into()));
            m.insert("sfx_volume".into(), Json::from(0.5));
            Ok(())
        })
        .unwrap();
        settings.reload_from(&path, &mut saved).unwrap();
        assert_eq!((settings.player_name.as_deref(), settings.sfx_volume, settings.vsync), (Some("Elise"), 0.5, false));
        assert_eq!((saved.sfx_volume, saved.vsync), (0.5, true));
        assert_ne!(settings, saved, "the launcher's own change is still to be saved");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn every_option_off_its_default_is_written_and_read_back() {
        use ssx_config::display::{DisplaySettings, VideoMode, WindowMode};
        let path = temp("every-option");
        std::fs::write(&path, b"{}").unwrap();
        let base = Settings::load_from(&path);
        assert_eq!(base, Settings::default());
        let host = crate::host::HostSettings {
            folder: Some(PathBuf::from("/srv/avalanche")),
            name: "Friday night".into(),
            port: 27500,
            max_players: 16,
            password: "pow der".into(),
            drop: "alps_ui_drop".into(),
            listen: crate::host::Listen::Local,
            lan: !crate::host::HostSettings::default().lan,
            public: false,
            port_mapping: true,
            written: Some(0x1234_5678_9abc_def0),
            map: Some(crate::host::HostMap { id: "community.map".into(), mode: "trick".into() }),
        };
        let display = DisplaySettings {
            mode: WindowMode::Exclusive,
            fullscreen: WindowMode::Exclusive,
            monitor: Some("DP-2".into()),
            video_mode: Some(VideoMode { width: 2560, height: 1440, refresh_mhz: 143_912 }),
            window: Some((1280, 720)),
            render_height: Some(1080),
        };
        let every = Settings {
            iso: Some(PathBuf::from("/games/SSX.iso")),
            game_data: Some(PathBuf::from("/games/GameData")),
            game_data_seen: Some(PathBuf::from("/games/GameData")),
            setup_offer_left: true,
            setup_offer_folder: Some(PathBuf::from(r"C:\Spiele\Project Avalanche")),
            mode: Mode::Ride,
            track: "rock0201".into(),
            drop: 3,
            lighting: Some("dawn".into()),
            character: "zoe".into(),
            subdivide: 1,
            view_distance: ViewDistance::nearest(1500.0).unwrap(),
            shading: Shading::Material,
            hud: false,
            vsync: false,
            frame_limit: FrameLimit::at(144).unwrap(),
            frame_limit_custom: Fps::new(165),
            perf_overlay: PerfOverlay::Detailed,
            resolution_scale: ResolutionScale::Performance,
            shadow_quality: ShadowQuality::Low,
            bloom: false,
            anti_aliasing: AntiAliasing::SmaaHigh,
            anisotropic_filtering: AnisotropicFiltering::X8,
            ui_anti_aliasing: UiAntiAliasing::X2,
            wireframe: true,
            music: Music::Licensed,
            music_volume: 0.25,
            sfx: false,
            sfx_volume: 0.5,
            particles: false,
            snow_tracks: false,
            local_lights: false,
            game_post: false,
            game_sky: false,
            boost_meter: 0.75,
            range_movies: RangeMovies::FirstTimeOnly,
            menu_focus: MenuFocus::LastItem,
            button_icons: ButtonIcons::PlayStation3,
            camera_cycle_forward: true,
            smooth_close_camera: true,
            keep_camera: true,
            globe_memory: true,
            gear_by_perk: true,
            discord_presence: DiscordPresence::Off,
            game_links: Some(false),
            discord_starts: Some(false),
            player_name: Some("Elise".into()),
            language: Some("ger_de".into()),
            old_masters: false,
            old_objects: false,
            host,
            resources: Some(serde_json::json!({"download_limit_mb": 64})),
            display,
            display_notes: Vec::new(),
            launcher_window: Some(LauncherWindow {
                width: 1440.0,
                height: 900.0,
                maximized: true,
                at: Some([-1200, 40]),
            }),
            launcher_build: Some(LauncherBuild { version: "0.4.4".into(), build: Some(3) }),
            skip_launcher: true,
            check_at_start: false,
            news: false,
            reduce_motion: true,
            notes: Vec::new(),
        };
        let (ours, theirs) = (every.object().unwrap(), Settings::default().object().unwrap());
        for (member, value) in ours.iter().filter(|(m, _)| *m != AntiAliasing::OLD_MEMBER) {
            assert_ne!(theirs.get(member), Some(value), "{member} is its default");
        }
        assert_eq!(ours.get(AntiAliasing::OLD_MEMBER), Some(&serde_json::Value::Bool(true)));
        let written = every.save_to(&path, &base).unwrap();
        assert_eq!(written, every);
        assert_eq!(Settings::load_from(&path), every, "{}", std::fs::read_to_string(&path).unwrap());
        assert!(file(&path).get("objects").is_none() && file(&path).get("masters").is_none());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_broken_file_is_never_written_over_and_unknown_members_are_kept() {
        let path = temp("broken");
        let settings = Settings { vsync: false, ..Settings::default() };
        std::fs::write(&path, b"{\"vsync\": tru").unwrap();
        let loaded = Settings::load_from(&path);
        assert!(loaded == Settings { notes: loaded.notes.clone(), ..Settings::default() } && loaded.notes.len() == 1);
        assert!(matches!(settings.save_to(&path, &loaded), Err(UpdateError::Unreadable(_))));
        assert_eq!(std::fs::read(&path).unwrap(), b"{\"vsync\": tru", "left as it was");
        let (aside, written) = settings.replace_unreadable_at(&path).unwrap();
        assert_eq!(std::fs::read(&aside).unwrap(), b"{\"vsync\": tru");
        assert!(!written.vsync && file(&path)["vsync"] == false);

        let text = r#"{"future": {"a": [1]}, "hud": "yes", "wireframe": true, "masters": ["https://m.example.org"]}"#;
        std::fs::write(&path, text).unwrap();
        let saved = Settings::load_from(&path);
        assert!(saved.wireframe && saved.hud, "the rest read, `hud` its default");
        assert!(saved.notes.len() == 1 && saved.notes[0].contains("\"hud\""), "{:?}", saved.notes);
        let settings = Settings { sfx: false, ..saved.clone() };
        let written = settings.save_to(&path, &saved).unwrap();
        let v = file(&path);
        assert_eq!((v["future"].clone(), v["hud"].clone()), (serde_json::json!({"a": [1]}), Json::from("yes")));
        assert!(v["sfx"] == false && v.get("masters").is_none(), "{v}");
        assert!(!written.sfx && written.wireframe);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
