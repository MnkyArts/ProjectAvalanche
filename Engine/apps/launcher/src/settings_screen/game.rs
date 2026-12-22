use ssx_assets::port_options::{
    AnisotropicFiltering, AntiAliasing, BootMovie, ButtonIcons, GraphicsLevers, GraphicsPreset, MenuFocus, RangeMovies,
    ResolutionScale, ShadowQuality, UiAntiAliasing, ViewDistance,
};

use super::{choice, choice_of, percent, picked, select, switched, volume};
use crate::app::Launcher;
use crate::pad_names::{Pad, names};
use crate::settings::Music;
use crate::ui::settings::table::{Control, Group, Input, Key, Row, Slide, Table};

// PORT(choice): the GAME sections' words, the approved mockup's app.js `S.GAME` (the leads, the groups, the rows' names
// and lines, the short option names: "Every time", "First time only", "Every start", "Skip", "First item", "Last
// picked", "Native"), with the launcher's own options and their names where the mockup has others (the presets
// Original, Low, Medium, High and the state Custom; six anti-aliasing levels; five texture filterings; four menu and HUD
// anti-aliasing levels; the music's four choices; the quality-of-life switches as main has them). The console had no
// launcher.
const GRAPHICS_LEAD: &str =
    "How the game looks and how hard it works your graphics card. Applies the next time the game starts.";
const AUDIO_LEAD: &str = "The game's music and sound. Applies the next time the game starts.";
const CONTROLS_LEAD: &str = "The game was made for an Xbox 360 pad. The keyboard works too.";
const GAMEPLAY_LEAD: &str = "The game's text and the options the port adds. Off is always the original game.";

const PRESETS: [GraphicsPreset; 4] =
    [GraphicsPreset::Original, GraphicsPreset::Low, GraphicsPreset::Medium, GraphicsPreset::High];

fn scale_label(r: ResolutionScale) -> &'static str {
    match r {
        ResolutionScale::Supersampling200 => "Supersampling 200 % (×2)",
        ResolutionScale::Supersampling133 => "Supersampling 133 % (×1.33)",
        ResolutionScale::Native => "Native",
        ResolutionScale::UltraQuality => "Ultra Quality (÷1.3)",
        ResolutionScale::Quality => "Quality (÷1.5)",
        ResolutionScale::Balanced => "Balanced (÷1.7)",
        ResolutionScale::Performance => "Performance (÷2)",
    }
}

// PORT(choice): the filtering levels written with the multiplication sign, as the approved mockup writes them (app.js
// `S.GAME.Graphics`: "Off|4×|8×|16×"); the settings file keeps its own names ("4x"). The console had no launcher.
fn filtering_label(a: AnisotropicFiltering) -> &'static str {
    match a {
        AnisotropicFiltering::Off => "Off",
        AnisotropicFiltering::X2 => "2\u{d7}",
        AnisotropicFiltering::X4 => "4\u{d7}",
        AnisotropicFiltering::X8 => "8\u{d7}",
        AnisotropicFiltering::X16 => "16\u{d7}",
    }
}

fn shadow_label(q: ShadowQuality) -> String {
    let what = format!("{}² over {} m", q.map_size(), q.reach());
    match q {
        ShadowQuality::Original => format!("Original ({what})"),
        ShadowQuality::Medium => format!("Medium ({what})"),
        ShadowQuality::Low => format!("Low ({what})"),
    }
}

fn music_label(m: Music) -> &'static str {
    match m {
        Music::Auto => "Auto (the drop's own)",
        Music::DeadlyDescent => "Deadly Descent",
        Music::Licensed => "Licensed tracks",
        Music::Off => "Off",
    }
}

const MUSIC: [Music; 4] = [Music::Auto, Music::DeadlyDescent, Music::Licensed, Music::Off];

fn range_movies_label(r: RangeMovies) -> &'static str {
    match r {
        RangeMovies::EveryTime => "Every time",
        RangeMovies::FirstTimeOnly => "First time only",
    }
}

fn boot_movie_label(b: BootMovie) -> &'static str {
    match b {
        BootMovie::EveryStart => "Every start",
        BootMovie::Skip => "Skip",
    }
}

fn menu_focus_label(m: MenuFocus) -> &'static str {
    match m {
        MenuFocus::FirstItem => "First item",
        MenuFocus::LastItem => "Last picked",
    }
}

// PORT(choice): the game's own names of the two sets (its Options, Menu Settings, Button Icons: "Xbox 360",
// "PlayStation 3", TXT_AVA_OPT_BUTTON_ICONS_XBOX360 / _PLAYSTATION3 of the port's strings). The console had no
// launcher.
fn button_icons_label(b: ButtonIcons) -> &'static str {
    match b {
        ButtonIcons::Xbox360 => "Xbox 360",
        ButtonIcons::PlayStation3 => "PlayStation 3",
    }
}

fn distance_fraction(meters: u32) -> f32 {
    let (min, max) = (f64::from(ViewDistance::MIN), f64::from(ViewDistance::MAX));
    ((f64::from(meters) / min).ln() / (max / min).ln()) as f32
}

fn distance_at(fraction: f32) -> Option<ViewDistance> {
    let (min, max) = (f64::from(ViewDistance::MIN), f64::from(ViewDistance::MAX));
    ViewDistance::nearest(min * (max / min).powf(f64::from(fraction.clamp(0.0, 1.0))))
}

const EFFECTS: [(Key, &str, &str); 5] = [
    (Key::Particles, "Particles", "Snow spray, sparks, smoke"),
    (Key::SnowTracks, "Snow tracks", "Board trails in the snow"),
    (Key::LocalLights, "Local lights", "Lamps, flares, torches"),
    (Key::PostProcessing, "Post-processing", "The game's colour grading and effects"),
    (Key::Sky, "Sky", "The animated sky and clouds"),
];

// PORT(choice): the approved mockup's names and lines of the five switches (app.js `S.GAME.Gameplay`), each checked
// against what the switch does (`ssx_assets::port_options::Qol`): the close camera hangs 8 m back and 11 m in the air
// instead of 4 m and 8 m, its place and aim steadied; the kept camera is the one a failed run, a Freeride's next lap
// or death, the pause menu and a rewind used to bring back; the gear is grouped by perk, each group by value. The
// console had none of the five (the original game is each one off).
const QOL: [(u8, &str, &str); 5] = [
    (0, "Camera order", "The camera button steps default, far, close"),
    (1, "Smoother close camera", "The close camera sits higher in the air and follows more smoothly"),
    (2, "Always keep my camera", "Your camera pick survives a failed run, a death, a rewind and the next lap"),
    (3, "Remember the globe", "Explore, World Tour, Freeride and Global Events open on the drop you looked at last"),
    (4, "Gear grouped by perk", "Suits and boards on View More sorted by their perk"),
];

impl Launcher {
    fn levers(&self) -> GraphicsLevers {
        let s = &self.settings;
        GraphicsLevers {
            resolution_scale: s.resolution_scale,
            shadow_quality: s.shadow_quality,
            bloom: s.bloom,
            anti_aliasing: s.anti_aliasing,
            view_distance: s.view_distance,
            anisotropic_filtering: s.anisotropic_filtering,
            ui_anti_aliasing: s.ui_anti_aliasing,
        }
    }

    fn effect(&mut self, key: Key) -> Option<&mut bool> {
        let s = &mut self.settings;
        Some(match key {
            Key::Bloom => &mut s.bloom,
            Key::Particles => &mut s.particles,
            Key::SnowTracks => &mut s.snow_tracks,
            Key::LocalLights => &mut s.local_lights,
            Key::PostProcessing => &mut s.game_post,
            Key::Sky => &mut s.game_sky,
            Key::Qol(0) => &mut s.camera_cycle_forward,
            Key::Qol(1) => &mut s.smooth_close_camera,
            Key::Qol(2) => &mut s.keep_camera,
            Key::Qol(3) => &mut s.globe_memory,
            Key::Qol(4) => &mut s.gear_by_perk,
            _ => return None,
        })
    }

    pub(super) fn graphics_table(&mut self) -> Table {
        let preset = GraphicsPreset::of(&self.levers());
        let s = &self.settings;
        let mut options: Vec<(String, bool)> = PRESETS.iter().map(|p| (p.name().to_owned(), true)).collect();
        options.push(("Custom".to_owned(), false));
        let on = Some(preset.and_then(|p| PRESETS.iter().position(|q| *q == p)).unwrap_or(PRESETS.len()));
        let preset_row = Row::new(
            Key::Preset,
            "Preset",
            "Sets every row below at once; changing a row makes it Custom",
            Control::Segments { options, on },
        )
        .original(preset == Some(GraphicsPreset::Original));
        let scale = Row::new(
            Key::ResolutionScale,
            "Resolution scale",
            "Lower: sharper with AMD FSR 1 and faster. Higher: supersampling, smoother, up to four times the cost",
            select(
                ResolutionScale::ALL.iter().map(|r| scale_label(*r).to_owned()).collect(),
                ResolutionScale::ALL.iter().position(|r| *r == s.resolution_scale),
            ),
        )
        .original(s.resolution_scale == ResolutionScale::default())
        .words("fsr upscaling supersampling render");
        let aa = Row::new(
            Key::AntiAliasing,
            "Anti-aliasing",
            "Smooths jagged edges. FXAA is the console's; SMAA costs a little more",
            choice_of(&AntiAliasing::ALL, &s.anti_aliasing, |a| a.label().to_owned()),
        )
        .original(s.anti_aliasing == AntiAliasing::default())
        .words("aa smaa fxaa jaggies");
        let af = Row::new(
            Key::TextureFiltering,
            "Texture filtering",
            "Sharper ground at a distance",
            choice_of(&AnisotropicFiltering::ALL, &s.anisotropic_filtering, |a| filtering_label(*a).to_owned()),
        )
        .original(s.anisotropic_filtering == AnisotropicFiltering::default())
        .words("anisotropic af");
        let meters = s.view_distance.meters();
        let distance = Row::new(
            Key::ViewDistance,
            "View distance",
            "How far the mountain is drawn",
            Control::Slider { fraction: distance_fraction(meters), shown: format!("{meters} m") },
        )
        .original(s.view_distance.is_original())
        .words("draw distance lod");
        let shadows = Row::new(
            Key::Shadows,
            "Shadows",
            "Shadow map size and reach",
            choice_of(&ShadowQuality::ALL, &s.shadow_quality, |q| shadow_label(*q)),
        )
        .original(s.shadow_quality == ShadowQuality::default())
        .words("shadow quality");
        let mut effects =
            vec![Row::new(Key::Bloom, "Bloom", "Glow around bright light", Control::Switch(s.bloom)).original(s.bloom)];
        for (key, name, line) in EFFECTS {
            let on = match key {
                Key::Particles => s.particles,
                Key::SnowTracks => s.snow_tracks,
                Key::LocalLights => s.local_lights,
                Key::PostProcessing => s.game_post,
                _ => s.game_sky,
            };
            effects.push(Row::new(key, name, line, Control::Switch(on)).original(on));
        }
        let ui_aa = Row::new(
            Key::UiAntiAliasing,
            "Menu and HUD anti-aliasing",
            "Smoother edges on the menus' and HUD's shapes",
            choice_of(&UiAntiAliasing::ALL, &s.ui_anti_aliasing, |a| a.name().to_owned()),
        )
        .original(s.ui_anti_aliasing == UiAntiAliasing::default());
        Table::new(
            GRAPHICS_LEAD,
            vec![
                Group::new("", vec![preset_row]),
                Group::new("Image", vec![scale, aa, af]),
                Group::new("World", vec![distance, shadows]),
                Group::new("Effects", effects),
                Group::new("Menus", vec![ui_aa]),
            ],
        )
    }

    pub(super) fn audio_table(&self) -> Table {
        let s = &self.settings;
        let music = Row::new(
            Key::Music,
            "Music",
            "The drop's own tracks, the licensed songs, or none",
            choice_of(&MUSIC, &s.music, |m| music_label(*m).to_owned()),
        )
        .original(s.music == Music::default())
        .words("soundtrack songs");
        let music_volume = Row::new(
            Key::MusicVolume,
            "Music volume",
            "",
            Control::Slider { fraction: s.music_volume, shown: percent(s.music_volume) },
        )
        .words("sound audio")
        .enabled(s.music != Music::Off);
        let sfx =
            Row::new(Key::SoundEffects, "Sound effects", "", Control::Switch(s.sfx)).original(s.sfx).words("sfx audio");
        let sfx_volume = Row::new(
            Key::EffectsVolume,
            "Effects volume",
            "",
            Control::Slider { fraction: s.sfx_volume, shown: percent(s.sfx_volume) },
        )
        .words("sound audio sfx")
        .enabled(s.sfx);
        let stereo = Row::new(
            Key::StereoOutput,
            "Stereo output",
            "For a headset or sound program that shows Windows surround speakers it doesn't have",
            Control::Switch(s.stereo),
        )
        .original(!s.stereo)
        .words("sound audio surround 5.1 7.1 headphones speakers");
        Table::new(
            AUDIO_LEAD,
            vec![
                Group::new("Music", vec![music, music_volume]),
                Group::new("Sound effects", vec![sfx, sfx_volume]),
                Group::new("Output", vec![stereo]),
            ],
        )
    }
}

// PORT(choice): the keys and the pad as main's Controls page names them, one row each: the keys of the menus and of
// the mountain with the pad's controls they stand for (in mono, named in the player's button icons' set,
// `crate::pad_names`), the pad's moves in this launcher (LB / RB the top bar's pages and Y "What's new" since the
// redesign's keys); the mockup's own rows are samples. The console had no keyboard.
const KEYS_MENUS: [(&str, &str, &[Pad]); 9] = [
    ("Enter", "", &[Pad::Start]),
    ("Space", "", &[Pad::A]),
    ("Backspace", "", &[Pad::B]),
    ("X", "", &[Pad::X]),
    ("Y", "", &[Pad::Y]),
    ("Arrow keys", "", &[Pad::Dpad]),
    ("Q / E", "", &[Pad::Lb, Pad::Rb]),
    ("W A S D", "The globe", &[Pad::LeftStick]),
    ("F1", "Skips a movie", &[]),
];
const KEYS_MOUNTAIN: [(&str, &str, &[Pad]); 10] = [
    ("Arrow keys or W A S D", "Steer, tuck, brake", &[Pad::LeftStick]),
    ("Numpad 8 / 4 / 6 / 2", "Grabs; up: jump; down: ready for the helicopter", &[Pad::RightStick]),
    ("Numpad 5", "Classic controls: oxygen", &[Pad::RightStickClick]),
    ("Space", "Jump", &[Pad::A]),
    ("I / J / L / K", "", &[Pad::Y, Pad::X, Pad::B, Pad::A]),
    ("Shift", "", &[Pad::Rt]),
    ("Ctrl", "", &[Pad::Lt]),
    ("E", "Standard controls: wingsuit and oxygen", &[Pad::Rb]),
    ("Backspace", "Rewind", &[Pad::Lb]),
    ("Esc", "Pause", &[Pad::Start]),
];
const PAD_LAUNCHER: [(&[Pad], &str, &str); 5] = [
    (&[Pad::Dpad, Pad::LeftStick], " or ", "Move between controls (held: repeats)"),
    (&[Pad::A], "", "Select or change; on the Play page, start the game"),
    (&[Pad::B], "", "Back"),
    (&[Pad::Lb, Pad::Rb], " / ", "The page before / after"),
    (&[Pad::Y], "", "What's new: the release notes"),
];

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn key_rows(keys: &[(&str, &str, &[Pad])], first: u8, icons: ButtonIcons) -> Vec<Row> {
    let at = |i: usize| u8::try_from(i).unwrap_or(u8::MAX);
    keys.iter()
        .enumerate()
        .map(|(i, (name, what, pad))| {
            let control = if pad.is_empty() { Control::None } else { Control::Mono(names(pad, " / ", icons)) };
            Row::new(Key::Binding(first, at(i)), *name, *what, control)
        })
        .collect()
}

impl Launcher {
    pub(super) fn controls_table(&self) -> Table {
        let keyboard = self.redesign.controls_keyboard;
        let icons = self.settings.button_icons;
        let show = Row::new(
            Key::ControlsShow,
            "Show",
            "",
            choice(vec!["Gamepad".into(), "Keyboard".into()], Some(usize::from(keyboard))),
        )
        .words("keyboard gamepad controller bindings");
        if keyboard {
            return Table::new(
                CONTROLS_LEAD,
                vec![
                    Group::new("", vec![show]),
                    Group::new("In the menus", key_rows(&KEYS_MENUS, 0, icons)),
                    Group::new("On the mountain", key_rows(&KEYS_MOUNTAIN, 1, icons)),
                ],
            );
        }
        let mountain = KEYS_MOUNTAIN
            .iter()
            .filter(|(_, what, pad)| !what.is_empty() && !pad.is_empty())
            .enumerate()
            .map(|(i, (key, what, pad))| {
                let at = u8::try_from(i).unwrap_or(u8::MAX);
                Row::new(
                    Key::Binding(2, at),
                    capital(&names(pad, " / ", icons)),
                    *what,
                    Control::Mono((*key).to_owned()),
                )
            })
            .collect();
        let launcher = PAD_LAUNCHER
            .iter()
            .enumerate()
            .map(|(i, (pads, between, what))| {
                let name = capital(&names(pads, between, icons));
                Row::new(Key::Binding(3, u8::try_from(i).unwrap_or(u8::MAX)), name, *what, Control::None)
            })
            .collect();
        let pads = self.pads.connected();
        let line = match self.pads.error() {
            Some(e) => format!("Pads cannot be read: {e}"),
            None => "A pad works here while this window has the focus; the prompts at the bottom follow the pad or the keys used last".to_owned(),
        };
        let count = if pads.is_empty() { "None connected".to_owned() } else { format!("{} connected", pads.len()) };
        let mut pad_rows = vec![Row::new(Key::Pads, "Pads", line, Control::Mono(count))];
        for (i, pad) in pads.iter().enumerate() {
            let glyphs = match crate::ui::nav::Device::Pad(pad.style).shown_with(icons) {
                crate::ui::nav::Device::Pad(crate::ui::nav::PadStyle::PlayStation) => "PlayStation buttons",
                _ => "Xbox buttons",
            };
            let id = match (pad.vendor, pad.product) {
                (Some(v), Some(p)) => format!(" \u{b7} {v:04x}:{p:04x}"),
                _ => String::new(),
            };
            let key = Key::Binding(4, u8::try_from(i).unwrap_or(u8::MAX));
            pad_rows.push(Row::new(key, crate::ui::widgets::shown(&pad.name), format!("{glyphs}{id}"), Control::None));
        }
        Table::new(
            CONTROLS_LEAD,
            vec![
                Group::new("", vec![show]),
                Group::new("On the mountain", mountain),
                Group::new("In this launcher", launcher),
                Group::new("Pads", pad_rows),
            ],
        )
    }

    pub(super) fn gameplay_table(&self) -> Table {
        let s = &self.settings;
        let language = if self.languages.is_empty() {
            Row::new(
                Key::Language,
                "Language",
                "Text, and speech in French and German; read from the game data",
                Control::Mono("Set up the game data first".into()),
            )
        } else {
            let codes: Vec<&str> = self.languages.iter().map(|(c, _)| *c).collect();
            let now = s.language.as_deref().unwrap_or("eng_us");
            Row::new(
                Key::Language,
                "Language",
                "Text, and speech in French and German",
                select(
                    self.languages.iter().map(|(_, n)| (*n).to_owned()).collect(),
                    codes.iter().position(|c| *c == now),
                ),
            )
        }
        .words("text subtitles french german");
        let range = Row::new(
            Key::RangeMovies,
            "Range movies",
            "The intro movie of each mountain range",
            choice_of(&RangeMovies::ALL, &s.range_movies, |r| range_movies_label(*r).to_owned()),
        )
        .original(s.range_movies == RangeMovies::default())
        .words("intro skip cutscene");
        let boot = Row::new(
            Key::BootMovie,
            "Boot movie",
            "The movie at every start",
            choice_of(&BootMovie::ALL, &s.boot_movie, |b| boot_movie_label(*b).to_owned()),
        )
        .original(s.boot_movie == BootMovie::default())
        .words("intro skip logo");
        let menus = Row::new(
            Key::OpenMenus,
            "Open menus",
            "Where the cursor starts in a menu",
            choice_of(&MenuFocus::ALL, &s.menu_focus, |m| menu_focus_label(*m).to_owned()),
        )
        .original(s.menu_focus == MenuFocus::default());
        // PORT(choice): the game's Button Icons (its Options, Menu Settings, round padicons1) as a row of the Menus
        // group after Open menus, in its style: the two sets as segments, the Xbox 360's the console's (this disc's
        // platform); the line says it names the buttons here too (Controls, the button guide). The console had no
        // launcher.
        let icons = Row::new(
            Key::ButtonIcons,
            "Button icons",
            "The pad's buttons in the game, and their names here",
            choice_of(&ButtonIcons::ALL, &s.button_icons, |b| button_icons_label(*b).to_owned()),
        )
        .original(s.button_icons == ButtonIcons::default())
        .words("buttons prompts playstation ps3 xbox controller");
        let qol = QOL
            .iter()
            .map(|(i, name, line)| {
                let on = match i {
                    0 => s.camera_cycle_forward,
                    1 => s.smooth_close_camera,
                    2 => s.keep_camera,
                    3 => s.globe_memory,
                    _ => s.gear_by_perk,
                };
                Row::new(Key::Qol(*i), *name, *line, Control::Switch(on)).original(!on)
            })
            .collect();
        Table::new(
            GAMEPLAY_LEAD,
            vec![
                Group::new("Language", vec![language]),
                Group::new("Movies", vec![range, boot]),
                Group::new("Menus", vec![menus, icons]),
                Group::new("Quality of life (off is the original)", qol),
            ],
        )
    }
}

impl Launcher {
    pub(super) fn apply_game(&mut self, key: Key, input: &Input) -> bool {
        if let (Some(on), Some(flag)) = (switched(input), self.effect(key)) {
            *flag = on;
            return true;
        }
        let s = &mut self.settings;
        match key {
            Key::Preset => {
                if let Some(p) = picked(input, &PRESETS) {
                    let l = p.levers();
                    (s.resolution_scale, s.shadow_quality, s.bloom, s.anti_aliasing, s.view_distance) =
                        (l.resolution_scale, l.shadow_quality, l.bloom, l.anti_aliasing, l.view_distance);
                    (s.anisotropic_filtering, s.ui_anti_aliasing) = (l.anisotropic_filtering, l.ui_anti_aliasing);
                }
            }
            Key::ResolutionScale => {
                s.resolution_scale = picked(input, &ResolutionScale::ALL).unwrap_or(s.resolution_scale)
            }
            Key::AntiAliasing => s.anti_aliasing = picked(input, &AntiAliasing::ALL).unwrap_or(s.anti_aliasing),
            Key::TextureFiltering => {
                s.anisotropic_filtering = picked(input, &AnisotropicFiltering::ALL).unwrap_or(s.anisotropic_filtering);
            }
            Key::ViewDistance => {
                let meters = s.view_distance.meters();
                let moved = match input {
                    Input::Slide(Slide::Step(steps)) => {
                        let next = i64::from(meters) + i64::from(*steps) * i64::from(ViewDistance::STEP);
                        ViewDistance::nearest(
                            next.clamp(i64::from(ViewDistance::MIN), i64::from(ViewDistance::MAX)) as f64
                        )
                    }
                    Input::Slide(Slide::To(fraction)) => distance_at(*fraction),
                    _ => None,
                };
                s.view_distance = moved.unwrap_or(s.view_distance);
            }
            Key::Shadows => s.shadow_quality = picked(input, &ShadowQuality::ALL).unwrap_or(s.shadow_quality),
            Key::UiAntiAliasing => {
                s.ui_anti_aliasing = picked(input, &UiAntiAliasing::ALL).unwrap_or(s.ui_anti_aliasing)
            }
            Key::Music => s.music = picked(input, &MUSIC).unwrap_or(s.music),
            Key::MusicVolume => s.music_volume = volume(s.music_volume, input).unwrap_or(s.music_volume),
            Key::SoundEffects => s.sfx = switched(input).unwrap_or(s.sfx),
            Key::EffectsVolume => s.sfx_volume = volume(s.sfx_volume, input).unwrap_or(s.sfx_volume),
            Key::StereoOutput => s.stereo = switched(input).unwrap_or(s.stereo),
            Key::ControlsShow => {
                if let Input::Pick(i) = input {
                    self.redesign.controls_keyboard = *i == 1;
                }
            }
            Key::Language => {
                let codes: Vec<Option<String>> = self.languages.iter().map(|(c, _)| Some((*c).to_owned())).collect();
                if let Some(code) = picked(input, &codes) {
                    self.settings.language = code;
                }
            }
            Key::RangeMovies => s.range_movies = picked(input, &RangeMovies::ALL).unwrap_or(s.range_movies),
            Key::BootMovie => s.boot_movie = picked(input, &BootMovie::ALL).unwrap_or(s.boot_movie),
            Key::OpenMenus => s.menu_focus = picked(input, &MenuFocus::ALL).unwrap_or(s.menu_focus),
            Key::ButtonIcons => s.button_icons = picked(input, &ButtonIcons::ALL).unwrap_or(s.button_icons),
            Key::Binding(..) | Key::Pads => {}
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_controls_name_the_pad_in_the_chosen_set() {
        let pad_column = |icons| -> Vec<String> {
            let rows = KEYS_MENUS.iter().chain(&KEYS_MOUNTAIN).filter(|(_, _, pad)| !pad.is_empty());
            let mut all: Vec<String> = rows.map(|(_, _, pad)| names(pad, " / ", icons)).collect();
            all.extend(PAD_LAUNCHER.iter().map(|(pads, between, _)| capital(&names(pads, between, icons))));
            all
        };
        let xbox = pad_column(ButtonIcons::Xbox360);
        for shown in
            ["START", "A", "B", "X", "Y", "D-pad", "LB / RB", "left stick", "right stick click", "Y / X / B / A"]
        {
            assert!(xbox.iter().any(|n| n == shown), "{shown}: {xbox:?}");
        }
        assert!(xbox.iter().any(|n| n == "D-pad or left stick") && xbox.iter().any(|n| n == "LB / RB"));
        let ps3 = pad_column(ButtonIcons::PlayStation3);
        assert_eq!(ps3.len(), xbox.len());
        for name in &ps3 {
            assert!(!crate::pad_names::names_an_xbox_button(name), "{name}");
        }
        for shown in
            ["START", "Cross", "Circle", "Square", "Triangle", "L1 / R1", "R3", "Triangle / Square / Circle / Cross"]
        {
            assert!(ps3.iter().any(|n| n == shown), "{shown}: {ps3:?}");
        }
        assert_eq!(button_icons_label(ButtonIcons::Xbox360), "Xbox 360");
        assert_eq!(button_icons_label(ButtonIcons::PlayStation3), "PlayStation 3");
    }

    #[test]
    fn the_guide_shows_the_playstation_glyphs_with_its_icons() {
        use crate::ui::nav::{Device, PadStyle};
        let xbox_pad = Device::Pad(PadStyle::Xbox);
        assert_eq!(xbox_pad.shown_with(ButtonIcons::Xbox360), xbox_pad);
        assert_eq!(xbox_pad.shown_with(ButtonIcons::PlayStation3), Device::Pad(PadStyle::PlayStation));
        let ps_pad = Device::Pad(PadStyle::PlayStation);
        assert_eq!(ps_pad.shown_with(ButtonIcons::Xbox360), ps_pad, "a PlayStation pad's own glyphs");
        for device in [Device::Keys, Device::Mouse] {
            assert_eq!(device.shown_with(ButtonIcons::PlayStation3), device);
        }
    }

    #[test]
    fn the_view_distance_slider_spans_its_range() {
        assert!(distance_fraction(ViewDistance::MIN).abs() < 1e-6);
        assert!((distance_fraction(ViewDistance::MAX) - 1.0).abs() < 1e-6);
        assert_eq!(distance_at(0.0).map(|v| v.meters()), Some(ViewDistance::MIN));
        assert_eq!(distance_at(1.0).map(|v| v.meters()), Some(ViewDistance::MAX));
    }
}
