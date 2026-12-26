use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RangeMovies {
    #[default]
    EveryTime,
    FirstTimeOnly,
}

impl RangeMovies {
    pub const ALL: [RangeMovies; 2] = [RangeMovies::EveryTime, RangeMovies::FirstTimeOnly];
    pub const MEMBER: &str = "range_movies";
    pub const FLAG: &str = "--range-movies";

    pub fn name(self) -> &'static str {
        match self {
            RangeMovies::EveryTime => "EveryTime",
            RangeMovies::FirstTimeOnly => "FirstTimeOnly",
        }
    }

    pub fn from_name(name: &str) -> Option<RangeMovies> {
        RangeMovies::ALL.into_iter().find(|r| r.name() == name)
    }

    pub fn arg(self) -> &'static str {
        match self {
            RangeMovies::EveryTime => "every-time",
            RangeMovies::FirstTimeOnly => "first-time-only",
        }
    }
}

impl fmt::Display for RangeMovies {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.arg())
    }
}

impl FromStr for RangeMovies {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        RangeMovies::ALL.into_iter().find(|r| r.arg() == s).ok_or_else(|| {
            let values: Vec<&str> = RangeMovies::ALL.iter().map(|r| r.arg()).collect();
            format!("{}: one of {}", ssx_core::text::quoted_max(s, 64), values.join(", "))
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BootMovie {
    #[default]
    EveryStart,
    Skip,
}

impl BootMovie {
    pub const ALL: [BootMovie; 2] = [BootMovie::EveryStart, BootMovie::Skip];
    pub const MEMBER: &str = "boot_movie";
    pub const FLAG: &str = "--boot-movie";

    pub fn name(self) -> &'static str {
        match self {
            BootMovie::EveryStart => "EveryStart",
            BootMovie::Skip => "Skip",
        }
    }

    pub fn from_name(name: &str) -> Option<BootMovie> {
        BootMovie::ALL.into_iter().find(|b| b.name() == name)
    }

    pub fn arg(self) -> &'static str {
        match self {
            BootMovie::EveryStart => "every-start",
            BootMovie::Skip => "skip",
        }
    }

    pub fn skip_intro(self) -> bool {
        self == BootMovie::Skip
    }
}

impl fmt::Display for BootMovie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.arg())
    }
}

impl FromStr for BootMovie {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        BootMovie::ALL.into_iter().find(|b| b.arg() == s).ok_or_else(|| {
            let values: Vec<&str> = BootMovie::ALL.iter().map(|b| b.arg()).collect();
            format!("{}: one of {}", ssx_core::text::quoted_max(s, 64), values.join(", "))
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MenuFocus {
    #[default]
    FirstItem,
    LastItem,
}

impl MenuFocus {
    pub const ALL: [MenuFocus; 2] = [MenuFocus::FirstItem, MenuFocus::LastItem];
    pub const MEMBER: &str = "menu_focus";
    pub const FLAG: &str = "--menu-focus";

    pub fn name(self) -> &'static str {
        match self {
            MenuFocus::FirstItem => "FirstItem",
            MenuFocus::LastItem => "LastItem",
        }
    }

    pub fn from_name(name: &str) -> Option<MenuFocus> {
        MenuFocus::ALL.into_iter().find(|r| r.name() == name)
    }

    pub fn arg(self) -> &'static str {
        match self {
            MenuFocus::FirstItem => "first-item",
            MenuFocus::LastItem => "last-item",
        }
    }
}

impl fmt::Display for MenuFocus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.arg())
    }
}

impl FromStr for MenuFocus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        MenuFocus::ALL.into_iter().find(|r| r.arg() == s).ok_or_else(|| {
            let values: Vec<&str> = MenuFocus::ALL.iter().map(|r| r.arg()).collect();
            format!("{}: one of {}", ssx_core::text::quoted_max(s, 64), values.join(", "))
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DiscordPresence {
    On,
    // PORT(choice): off is the game's default without the flag (a run that is not the launcher's, a test's or a
    // developer's, never reaches the player's Discord); the launcher's switch is on by default and passes `on`. The
    // console had no Discord.
    #[default]
    Off,
}

impl DiscordPresence {
    pub const ALL: [DiscordPresence; 2] = [DiscordPresence::On, DiscordPresence::Off];
    pub const MEMBER: &str = "discord_presence";
    pub const FLAG: &str = "--discord-presence";

    pub fn name(self) -> &'static str {
        match self {
            DiscordPresence::On => "On",
            DiscordPresence::Off => "Off",
        }
    }

    pub fn from_name(name: &str) -> Option<DiscordPresence> {
        DiscordPresence::ALL.into_iter().find(|d| d.name() == name)
    }

    pub fn arg(self) -> &'static str {
        match self {
            DiscordPresence::On => "on",
            DiscordPresence::Off => "off",
        }
    }
}

impl fmt::Display for DiscordPresence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.arg())
    }
}

impl FromStr for DiscordPresence {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        DiscordPresence::ALL.into_iter().find(|d| d.arg() == s).ok_or_else(|| {
            let values: Vec<&str> = DiscordPresence::ALL.iter().map(|d| d.arg()).collect();
            format!("{}: one of {}", ssx_core::text::quoted_max(s, 64), values.join(", "))
        })
    }
}

// PORT(choice): the view distance slider (the player's setting, in metres; the console's is fixed at 600 m).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ViewDistance(u32);

impl ViewDistance {
    pub const ORIGINAL: ViewDistance = ViewDistance(600);
    pub const MIN: u32 = 200;
    pub const MAX: u32 = 8000;
    pub const STEP: u32 = 100;
    pub const MEMBER: &str = "view_distance";
    pub const FLAG: &str = "--view-distance";

    pub fn nearest(meters: f64) -> Option<ViewDistance> {
        if !meters.is_finite() {
            return None;
        }
        let clamped = meters.clamp(f64::from(Self::MIN), f64::from(Self::MAX));
        let steps = (clamped / f64::from(Self::STEP)).round();
        Some(ViewDistance((steps as u32 * Self::STEP).clamp(Self::MIN, Self::MAX)))
    }

    pub fn meters(self) -> u32 {
        self.0
    }

    pub fn is_original(self) -> bool {
        self == Self::ORIGINAL
    }
}

impl Default for ViewDistance {
    fn default() -> Self {
        Self::ORIGINAL
    }
}

impl fmt::Display for ViewDistance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for ViewDistance {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.parse::<u32>() {
            Ok(m) if (Self::MIN..=Self::MAX).contains(&m) => Ok(ViewDistance(m)),
            _ => {
                Err(format!("{}: whole metres from {} to {}", ssx_core::text::quoted_max(s, 64), Self::MIN, Self::MAX))
            }
        }
    }
}

mod frame_limit;
pub use frame_limit::{Fps, FrameLimit, REFRESH_CAP_MHZ, refresh_period};
mod perf_overlay;
pub use perf_overlay::PerfOverlay;
mod anisotropic;
pub use anisotropic::{AnisotropicFiltering, GraphicsSupport};
mod ui_anti_aliasing;
pub use ui_anti_aliasing::{UiAntiAliasing, UiLevels};
mod anti_aliasing;
pub use anti_aliasing::AntiAliasing;

// PORT(choice): the resolution scale with FSR 1's four modes (AMD's factors: Ultra Quality 1.3, Quality 1.5,
// Balanced 1.7, Performance 2.0 per axis) and two supersampling steps (the scene at 200 % and 133 % of the screen per
// axis, 4 and 1.78 times its pixels, brought down by a box filter: FSR 1 only scales up); the console rendered at
// 1280 × 720 and its scaler brought that to the TV, with no supersampling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ResolutionScale {
    Supersampling200,
    Supersampling133,
    #[default]
    Native,
    UltraQuality,
    Quality,
    Balanced,
    Performance,
}

impl ResolutionScale {
    pub const ALL: [ResolutionScale; 7] = [
        ResolutionScale::Supersampling200,
        ResolutionScale::Supersampling133,
        ResolutionScale::Native,
        ResolutionScale::UltraQuality,
        ResolutionScale::Quality,
        ResolutionScale::Balanced,
        ResolutionScale::Performance,
    ];
    pub const MEMBER: &str = "resolution_scale";
    pub const FLAG: &str = "--resolution-scale";

    pub fn name(self) -> &'static str {
        match self {
            ResolutionScale::Supersampling200 => "Supersampling200",
            ResolutionScale::Supersampling133 => "Supersampling133",
            ResolutionScale::Native => "Native",
            ResolutionScale::UltraQuality => "UltraQuality",
            ResolutionScale::Quality => "Quality",
            ResolutionScale::Balanced => "Balanced",
            ResolutionScale::Performance => "Performance",
        }
    }

    pub fn from_name(name: &str) -> Option<ResolutionScale> {
        ResolutionScale::ALL.into_iter().find(|r| r.name() == name)
    }

    pub fn arg(self) -> &'static str {
        match self {
            ResolutionScale::Supersampling200 => "supersampling-200",
            ResolutionScale::Supersampling133 => "supersampling-133",
            ResolutionScale::Native => "native",
            ResolutionScale::UltraQuality => "ultra-quality",
            ResolutionScale::Quality => "quality",
            ResolutionScale::Balanced => "balanced",
            ResolutionScale::Performance => "performance",
        }
    }

    pub fn factor(self) -> Option<f64> {
        match self {
            ResolutionScale::Supersampling200 => Some(0.5),
            ResolutionScale::Supersampling133 => Some(0.75),
            ResolutionScale::Native => None,
            ResolutionScale::UltraQuality => Some(1.3),
            ResolutionScale::Quality => Some(1.5),
            ResolutionScale::Balanced => Some(1.7),
            ResolutionScale::Performance => Some(2.0),
        }
    }

    pub fn render_size(self, display: (u32, u32)) -> (u32, u32) {
        let side = |d: u32| match self.factor() {
            Some(f) => ((f64::from(d) / f).round() as u32).max(1),
            None => d,
        };
        (side(display.0), side(display.1))
    }

    pub fn supersampled(self) -> bool {
        self.factor().is_some_and(|f| f < 1.0)
    }

    pub fn fits(self, display: (u32, u32), max_side: u32) -> bool {
        let (w, h) = self.render_size(display);
        w.max(h) <= max_side
    }
}

impl fmt::Display for ResolutionScale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.arg())
    }
}

impl FromStr for ResolutionScale {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        ResolutionScale::ALL.into_iter().find(|r| r.arg() == s).ok_or_else(|| {
            let values: Vec<&str> = ResolutionScale::ALL.iter().map(|r| r.arg()).collect();
            format!("{}: one of {}", ssx_core::text::quoted_max(s, 64), values.join(", "))
        })
    }
}

// PORT(choice): two lower shadow levels for slower machines, each offered for a measured saving (1920 × 1080 on the
// development laptop's Arc iGPU: Medium 0.52 ms a frame less on alps0101's first Vorassay drop, Low 0.25 ms less GPU):
// the same three cascades (the terrain's LODs and the receiver's pick hold three) over a shorter reach, and at Low a
// 512² map; the console had only the game's 1024² over 400 m.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ShadowQuality {
    #[default]
    Original,
    Medium,
    Low,
}

impl ShadowQuality {
    pub const ALL: [ShadowQuality; 3] = [ShadowQuality::Original, ShadowQuality::Medium, ShadowQuality::Low];
    pub const MEMBER: &str = "shadow_quality";
    pub const FLAG: &str = "--shadow-quality";
    pub const GAME_MAP_SIZE: u32 = 1024;
    pub const GAME_REACH: f32 = 400.0;

    pub fn name(self) -> &'static str {
        match self {
            ShadowQuality::Original => "Original",
            ShadowQuality::Medium => "Medium",
            ShadowQuality::Low => "Low",
        }
    }

    pub fn from_name(name: &str) -> Option<ShadowQuality> {
        ShadowQuality::ALL.into_iter().find(|q| q.name() == name)
    }

    pub fn arg(self) -> &'static str {
        match self {
            ShadowQuality::Original => "original",
            ShadowQuality::Medium => "medium",
            ShadowQuality::Low => "low",
        }
    }

    pub fn map_size(self) -> u32 {
        match self {
            ShadowQuality::Original | ShadowQuality::Medium => ShadowQuality::GAME_MAP_SIZE,
            ShadowQuality::Low => 512,
        }
    }

    pub fn reach(self) -> f32 {
        match self {
            ShadowQuality::Original => ShadowQuality::GAME_REACH,
            ShadowQuality::Medium => 250.0,
            ShadowQuality::Low => 200.0,
        }
    }
}

impl fmt::Display for ShadowQuality {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.arg())
    }
}

impl FromStr for ShadowQuality {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        ShadowQuality::ALL.into_iter().find(|q| q.arg() == s).ok_or_else(|| {
            let values: Vec<&str> = ShadowQuality::ALL.iter().map(|q| q.arg()).collect();
            format!("{}: one of {}", ssx_core::text::quoted_max(s, 64), values.join(", "))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphicsLevers {
    pub resolution_scale: ResolutionScale,
    pub shadow_quality: ShadowQuality,
    pub bloom: bool,
    pub anti_aliasing: AntiAliasing,
    pub view_distance: ViewDistance,
    pub anisotropic_filtering: AnisotropicFiltering,
    pub ui_anti_aliasing: UiAntiAliasing,
}

// PORT(choice): presets of the port's own graphics settings, chosen by the player (never by the adapter's name: the
// port has no measurements of other GPUs, and a wrong pick would change the picture unasked); the console had one
// picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GraphicsPreset {
    #[default]
    Original,
    High,
    Medium,
    Low,
}

impl GraphicsPreset {
    pub const ALL: [GraphicsPreset; 4] =
        [GraphicsPreset::Original, GraphicsPreset::High, GraphicsPreset::Medium, GraphicsPreset::Low];

    pub fn name(self) -> &'static str {
        match self {
            GraphicsPreset::Original => "Original",
            GraphicsPreset::High => "High",
            GraphicsPreset::Medium => "Medium",
            GraphicsPreset::Low => "Low",
        }
    }

    pub fn levers(self) -> GraphicsLevers {
        let original = GraphicsLevers {
            resolution_scale: ResolutionScale::Native,
            shadow_quality: ShadowQuality::Original,
            bloom: true,
            anti_aliasing: AntiAliasing::Fxaa,
            view_distance: ViewDistance::ORIGINAL,
            anisotropic_filtering: AnisotropicFiltering::Off,
            ui_anti_aliasing: UiAntiAliasing::Off,
        };
        match self {
            GraphicsPreset::Original => original,
            GraphicsPreset::High => GraphicsLevers { resolution_scale: ResolutionScale::UltraQuality, ..original },
            GraphicsPreset::Medium => GraphicsLevers {
                resolution_scale: ResolutionScale::Quality,
                shadow_quality: ShadowQuality::Medium,
                ..original
            },
            GraphicsPreset::Low => GraphicsLevers {
                resolution_scale: ResolutionScale::Performance,
                shadow_quality: ShadowQuality::Low,
                ..original
            },
        }
    }

    pub fn of(levers: &GraphicsLevers) -> Option<GraphicsPreset> {
        GraphicsPreset::ALL.into_iter().find(|p| p.levers() == *levers)
    }
}

// PORT(choice): optional behaviour of contributors' pull requests and the user's decision of 2026-12-18, each behind a
// switch that is off unless the player turns it on; the console had none of these switches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Qol {
    pub camera_cycle_forward: bool,
    pub smooth_close_camera: bool,
    pub keep_camera: bool,
    pub globe_memory: bool,
    pub gear_by_perk: bool,
}

impl Qol {
    pub const MEMBERS: [&str; 5] =
        ["camera_cycle_forward", "smooth_close_camera", "keep_camera", "globe_memory", "gear_by_perk"];

    pub const RETIRED_MEMBERS: [&str; 1] = ["smooth_trails"];

    pub fn flags(&self) -> [bool; 5] {
        [self.camera_cycle_forward, self.smooth_close_camera, self.keep_camera, self.globe_memory, self.gear_by_perk]
    }

    pub fn flags_mut(&mut self) -> [&mut bool; 5] {
        [
            &mut self.camera_cycle_forward,
            &mut self.smooth_close_camera,
            &mut self.keep_camera,
            &mut self.globe_memory,
            &mut self.gear_by_perk,
        ]
    }

    pub fn is_original(&self) -> bool {
        *self == Qol::default()
    }

    pub fn on(&self) -> Vec<&'static str> {
        Qol::MEMBERS.into_iter().zip(self.flags()).filter(|(_, on)| *on).map(|(m, _)| m).collect()
    }
}

// PORT(choice): the player picks the set, default the Xbox 360's (this disc's own platform); the pictures switch, and
// the port's own texts that name buttons in words take their PlayStation 3 wordings (round ps3words1: the strings'
// `_PS3` keys); the platform the movies and the scripts see stays XENON. The console's build fixed the set by its
// platform: the Xbox 360's drew the Xbox pictures, the PlayStation 3's the PlayStation pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ButtonIcons {
    #[default]
    Xbox360,
    PlayStation3,
}

impl ButtonIcons {
    pub const ALL: [ButtonIcons; 2] = [ButtonIcons::Xbox360, ButtonIcons::PlayStation3];
    pub const MEMBER: &str = "button_icons";

    pub fn name(self) -> &'static str {
        match self {
            ButtonIcons::Xbox360 => "Xbox360",
            ButtonIcons::PlayStation3 => "PlayStation3",
        }
    }

    pub fn from_name(name: &str) -> Option<ButtonIcons> {
        ButtonIcons::ALL.into_iter().find(|b| b.name() == name)
    }

    pub fn tag(self) -> &'static str {
        match self {
            ButtonIcons::Xbox360 => "xbox",
            ButtonIcons::PlayStation3 => "ps3",
        }
    }

    pub fn is_playstation(self) -> bool {
        self == ButtonIcons::PlayStation3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quality_of_life_switches_are_off_by_default_and_apart() {
        let q = Qol::default();
        assert!(q.is_original() && q.flags().iter().all(|on| !on) && q.on().is_empty());
        let mut names = Qol::MEMBERS.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Qol::MEMBERS.len(), "distinct members");
        assert!(Qol::RETIRED_MEMBERS.iter().all(|m| !Qol::MEMBERS.contains(m)), "a retired member is no switch");
        for k in 0..Qol::MEMBERS.len() {
            let mut q = Qol::default();
            *q.flags_mut()[k] = true;
            assert!(!q.is_original());
            assert_eq!(q.on(), vec![Qol::MEMBERS[k]], "member {k} alone");
        }
    }

    #[test]
    fn the_choices_read_back_by_name_and_by_flag_value() {
        assert_eq!(RangeMovies::default(), RangeMovies::EveryTime);
        for r in RangeMovies::ALL {
            assert_eq!(RangeMovies::from_name(r.name()), Some(r));
            assert_eq!(r.arg().parse::<RangeMovies>(), Ok(r));
            assert_eq!(r.to_string(), r.arg());
        }
        for bad in ["", "everytime", "firsttimeonly", "FIRST-TIME-ONLY", " every-time", "EveryTime", "first"] {
            assert!(bad.parse::<RangeMovies>().is_err(), "{bad:?}");
        }
        for bad in ["", "everyTime", "first-time-only", "FirstTimeOnly ", "Once"] {
            assert_eq!(RangeMovies::from_name(bad), None, "{bad:?}");
        }
        let e = "x\u{1b}[2J".repeat(100).parse::<RangeMovies>().unwrap_err();
        assert!(!e.contains('\u{1b}') && e.len() < 200 && e.ends_with("every-time, first-time-only"), "{e}");
    }

    #[test]
    fn the_boot_movie_choices_read_back_by_name_and_by_flag_value() {
        assert_eq!(BootMovie::default(), BootMovie::EveryStart);
        assert!(!BootMovie::EveryStart.skip_intro() && BootMovie::Skip.skip_intro());
        for b in BootMovie::ALL {
            assert_eq!(BootMovie::from_name(b.name()), Some(b));
            assert_eq!(b.arg().parse::<BootMovie>(), Ok(b));
            assert_eq!(b.to_string(), b.arg());
        }
        for bad in ["", "Skip", "skip ", "SKIP", "every_start", "EveryStart", "off", "true"] {
            assert!(bad.parse::<BootMovie>().is_err(), "{bad:?}");
        }
        for bad in ["", "skip", "every-start", "Skip ", "Off", "true"] {
            assert_eq!(BootMovie::from_name(bad), None, "{bad:?}");
        }
        let e = "x\u{1b}[2J".repeat(100).parse::<BootMovie>().unwrap_err();
        assert!(!e.contains('\u{1b}') && e.len() < 200 && e.ends_with("every-start, skip"), "{e}");
    }

    #[test]
    fn the_menu_focus_reads_back_by_name_and_by_flag_value() {
        assert_eq!(MenuFocus::default(), MenuFocus::FirstItem);
        for m in MenuFocus::ALL {
            assert_eq!(MenuFocus::from_name(m.name()), Some(m));
            assert_eq!(m.arg().parse::<MenuFocus>(), Ok(m));
            assert_eq!(m.to_string(), m.arg());
        }
        for bad in ["", "firstitem", "LAST-ITEM", " last-item", "LastItem", "last", "remember"] {
            assert!(bad.parse::<MenuFocus>().is_err(), "{bad:?}");
        }
        for bad in ["", "firstItem", "last-item", "LastItem ", "Remember"] {
            assert_eq!(MenuFocus::from_name(bad), None, "{bad:?}");
        }
        let e = "x\u{1b}[2J".repeat(100).parse::<MenuFocus>().unwrap_err();
        assert!(!e.contains('\u{1b}') && e.len() < 200 && e.ends_with("first-item, last-item"), "{e}");
    }

    #[test]
    fn the_button_icons_read_back_by_name_with_the_discs_tags() {
        assert_eq!(ButtonIcons::default(), ButtonIcons::Xbox360);
        for b in ButtonIcons::ALL {
            assert_eq!(ButtonIcons::from_name(b.name()), Some(b));
        }
        assert_eq!((ButtonIcons::Xbox360.tag(), ButtonIcons::PlayStation3.tag()), ("xbox", "ps3"));
        assert!(ButtonIcons::PlayStation3.is_playstation() && !ButtonIcons::Xbox360.is_playstation());
        for bad in ["", "xbox360", "PS3", "PlayStation 3", "Xbox360 ", "playstation3", "xbox", "ps3", "Xbox 360"] {
            assert_eq!(ButtonIcons::from_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_discord_presence_choices_read_back_by_name_and_by_flag_value() {
        assert_eq!(DiscordPresence::default(), DiscordPresence::Off);
        for d in DiscordPresence::ALL {
            assert_eq!(DiscordPresence::from_name(d.name()), Some(d));
            assert_eq!(d.arg().parse::<DiscordPresence>(), Ok(d));
            assert_eq!(d.to_string(), d.arg());
        }
        for bad in ["", "On", "ON", "true", "1", "yes", " on", "off "] {
            assert!(bad.parse::<DiscordPresence>().is_err(), "{bad:?}");
        }
        for bad in ["", "on", "off", "true", "ON"] {
            assert_eq!(DiscordPresence::from_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_view_distance_reads_whole_metres_and_clamps_the_files_value() {
        assert_eq!(ViewDistance::default().meters(), 600);
        assert!(ViewDistance::default().is_original());
        assert_eq!("650".parse::<ViewDistance>().map(ViewDistance::meters), Ok(650));
        assert_eq!(ViewDistance::ORIGINAL.to_string().parse::<ViewDistance>(), Ok(ViewDistance::ORIGINAL));
        for bad in ["", "199", "8001", "600.0", "-600", " 600", "6e2", "NaN", "inf", "99999999999"] {
            assert!(bad.parse::<ViewDistance>().is_err(), "{bad:?}");
        }
        let e = "x\u{1b}[2J".repeat(100).parse::<ViewDistance>().unwrap_err();
        assert!(!e.contains('\u{1b}') && e.len() < 200, "{e}");
        let nearest = |m: f64| ViewDistance::nearest(m).map(ViewDistance::meters);
        assert_eq!(
            (nearest(600.0), nearest(649.0), nearest(650.0), nearest(0.0)),
            (Some(600), Some(600), Some(700), Some(200))
        );
        assert_eq!((nearest(-1e300), nearest(1e300), nearest(7990.0)), (Some(200), Some(8000), Some(8000)));
        assert_eq!((nearest(f64::NAN), nearest(f64::INFINITY)), (None, None));
    }

    #[test]
    fn the_resolution_scale_reads_back_and_divides_the_screen() {
        assert_eq!(ResolutionScale::default(), ResolutionScale::Native);
        for r in ResolutionScale::ALL {
            assert_eq!(ResolutionScale::from_name(r.name()), Some(r));
            assert_eq!(r.arg().parse::<ResolutionScale>(), Ok(r));
            assert_eq!(r.to_string(), r.arg());
        }
        let sizes: Vec<_> = ResolutionScale::ALL.iter().map(|r| r.render_size((2560, 1440))).collect();
        assert_eq!(
            sizes,
            [(5120, 2880), (3413, 1920), (2560, 1440), (1969, 1108), (1707, 960), (1506, 847), (1280, 720)]
        );
        let at = |r: ResolutionScale, d| r.render_size(d);
        assert_eq!(at(ResolutionScale::Supersampling133, (1920, 1080)), (2560, 1440));
        assert_eq!(at(ResolutionScale::Supersampling200, (3840, 2160)), (7680, 4320));
        assert_eq!(at(ResolutionScale::Supersampling200, (1, 1)), (2, 2));
        assert_eq!(at(ResolutionScale::Supersampling200, (u32::MAX, 3)), (u32::MAX, 6), "saturated, not wrapped");
        assert_eq!(ResolutionScale::Performance.render_size((1, 1)), (1, 1));
        assert_eq!(ResolutionScale::Performance.render_size((u32::MAX, 3)), (2_147_483_648, 2));
        let supersampled: Vec<_> = ResolutionScale::ALL.into_iter().filter(|r| r.supersampled()).collect();
        assert_eq!(supersampled, [ResolutionScale::Supersampling200, ResolutionScale::Supersampling133]);
        assert!(ResolutionScale::Supersampling200.fits((3840, 2160), 8192));
        assert!(!ResolutionScale::Supersampling200.fits((5120, 1440), 8192), "10240 wide");
        assert!(ResolutionScale::Supersampling200.fits((5120, 1440), 16384));
        assert!(
            ResolutionScale::Supersampling133.fits((6144, 3456), 8192)
                && !ResolutionScale::Supersampling133.fits((6145, 3456), 8192)
        );
        assert!(ResolutionScale::ALL.iter().filter(|r| !r.supersampled()).all(|r| r.fits((8192, 8192), 8192)));
        for bad in ["", "Native", "ultra_quality", "UltraQuality", " quality", "perf", "1.5"] {
            assert!(bad.parse::<ResolutionScale>().is_err(), "{bad:?}");
        }
        for bad in ["", "native", "ultra-quality", "Quality ", "Ultra"] {
            assert_eq!(ResolutionScale::from_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_presets_are_told_apart_and_original_is_every_default() {
        let original = GraphicsPreset::Original.levers();
        assert_eq!(
            (original.resolution_scale, original.shadow_quality, original.bloom, original.anti_aliasing),
            (ResolutionScale::default(), ShadowQuality::default(), true, AntiAliasing::default())
        );
        assert!(original.view_distance.is_original());
        for p in GraphicsPreset::ALL {
            assert_eq!(GraphicsPreset::of(&p.levers()), Some(p), "{p:?}");
        }
        for a in AntiAliasing::ALL.into_iter().filter(|&a| a != AntiAliasing::Fxaa) {
            let custom = GraphicsLevers { anti_aliasing: a, ..original };
            assert_eq!(GraphicsPreset::of(&custom), None, "{a:?}");
        }
        assert!(GraphicsPreset::ALL.iter().all(|p| p.levers().anti_aliasing == AntiAliasing::Fxaa));
        let moved = GraphicsLevers { view_distance: ViewDistance::nearest(800.0).unwrap(), ..original };
        assert_eq!(GraphicsPreset::of(&moved), None);
        assert_eq!(original.anisotropic_filtering, AnisotropicFiltering::default());
        assert_eq!(original.ui_anti_aliasing, UiAntiAliasing::default());
        let finer = GraphicsLevers { anisotropic_filtering: AnisotropicFiltering::X16, ..original };
        let smoother = GraphicsLevers { ui_anti_aliasing: UiAntiAliasing::X2, ..original };
        assert_eq!((GraphicsPreset::of(&finer), GraphicsPreset::of(&smoother)), (None, None));
    }

    #[test]
    fn the_shadow_quality_reads_back_and_original_is_the_games() {
        assert_eq!(ShadowQuality::default(), ShadowQuality::Original);
        for q in ShadowQuality::ALL {
            assert_eq!(ShadowQuality::from_name(q.name()), Some(q));
            assert_eq!(q.arg().parse::<ShadowQuality>(), Ok(q));
            assert_eq!(q.to_string(), q.arg());
        }
        assert_eq!((ShadowQuality::Original.map_size(), ShadowQuality::Original.reach()), (1024, 400.0));
        for w in ShadowQuality::ALL.windows(2) {
            assert!(w[1].map_size() <= w[0].map_size() && w[1].reach() < w[0].reach(), "{w:?}");
        }
        for bad in ["", "Original", "high", " low", "0"] {
            assert!(bad.parse::<ShadowQuality>().is_err(), "{bad:?}");
        }
        for bad in ["", "original", "Low ", "High"] {
            assert_eq!(ShadowQuality::from_name(bad), None, "{bad:?}");
        }
    }
}
