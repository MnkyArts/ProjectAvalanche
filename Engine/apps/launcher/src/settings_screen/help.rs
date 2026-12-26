use eframe::egui;

use super::{choice, select, switched};
use crate::app::Launcher;
use crate::catalog;
use crate::command;
use crate::jobs::Program;
use crate::settings::{Mode, Shading};
use crate::ui::footer;
use crate::ui::settings::table::{Button, Control, Group, Input, Key, Row, Slide, Table};

// PORT(choice): the HELP sections' words, the approved mockup's app.js `S.HELP` (the leads; Game log, Show commands,
// Benchmark; Track, Rider, Lighting, Wireframe and the launch; Links, What it contacts, Licences, with their lines), with
// the launcher's own rows of Extras, Tools, Log and About: the run (viewer or test ride), the drop, the viewer text, the
// boost meter, the subdivision, the shading, the commands, the output, the credits. The console had no launcher.
const TROUBLE_LEAD: &str = "When something goes wrong: the log, the commands, the benchmark.";
const DEVELOPER_LEAD: &str = "For modders and testers: the asset viewer and the test ride. Not the game.";
const ABOUT_TEXT: &str = "An open-source PC port of SSX (2012), a reimplementation in Rust. No game data is included.";

const MAX_BOOST: f32 = 150.0;
// PORT(choice): 5 a key press (30 steps over the 150 of `MAX_BOOST`), as the Tools page before the redesign; the
// test ride's meter is the port's tool. The console had no such slider.
const BOOST_STEP: f32 = 5.0;
// PORT(choice): the last 400 lines of an output are shown in its row (the launcher's own log view; the old Log page
// showed all lines the thread kept); the console had no launcher.
const OUTPUT_LINES: usize = 400;

const RELEASES: &str = "https://github.com/MnkyArts/ProjectAvalanche/releases";
const ISSUES: &str = "https://github.com/MnkyArts/ProjectAvalanche/issues";

fn shading_label(s: Shading) -> &'static str {
    match s {
        Shading::Auto => "Auto (textured when possible)",
        Shading::Textured => "Textured (the game's materials)",
        Shading::Height => "Height tint",
        Shading::Material => "Material debug palette",
    }
}

const SHADINGS: [Shading; 4] = [Shading::Auto, Shading::Textured, Shading::Height, Shading::Material];
// PORT(choice): levels 0 to 3 offered, as the Tools page before the redesign: 0 the raw shape, the game's 2, one more
// for a closer look. The console ran the game's level only.
const LEVELS: [u32; 4] = [0, 1, 2, 3];

fn contacts() -> &'static str {
    if crate::updater::IN_USE && !crate::update::managed_by_recomplauncher() {
        "Updates: the project's two update addresses (updates.projavalanche.com, \
         mnkyarts.github.io/ProjectAvalanche-Builds), for a signed update. News: projavalanche.com, for the news feed \
         and its pictures, at the start and every three hours while News on the Play page is on. Mods: \
         projavalanche.com, for the mod index and its pictures, when Browse mods opens, and once a session when \
         Installed lists a mod from the index whose icon is not kept yet. Discord status: only the Discord app on this \
         computer. No identifier and no cookie is sent"
    } else {
        "Updates: GitHub, for the project's latest release. News: projavalanche.com, for the news feed and its \
         pictures, at the start and every three hours while News on the Play page is on. Mods: projavalanche.com, \
         for the mod index and its pictures, when Browse mods opens, and once a session when Installed lists a mod \
         from the index whose icon is not kept yet. Discord status: only the Discord app on this computer. No \
         identifier and no cookie is sent"
    }
}

impl Launcher {
    pub(super) fn troubleshooting_table(&mut self) -> Table {
        self.look_for_report();
        let name = self.started.name();
        let running = self.running();
        let (line, log) = match &self.viewer {
            Some(v) => {
                let lines = v.log.lock().map(|l| {
                    let from = l.len().saturating_sub(OUTPUT_LINES);
                    l[from..].join("\n")
                });
                let words = self.started_words().map(|(_, text)| text).unwrap_or_default();
                (words, Some(lines.unwrap_or_default()))
            }
            None => (
                "Nothing was started yet: Play, or Launch under Developer tools, and the output appears here"
                    .to_owned(),
                None,
            ),
        };
        let output = Row::new(
            Key::GameLog,
            format!("{name} log"),
            line,
            Control::Buttons(vec![Button::new("Copy").enabled(log.is_some())]),
        )
        .log(log)
        .words("log output crash error");
        let commands = Row::new(
            Key::ShowCommands,
            "Show commands",
            "The command lines Play and Launch run, to copy (with the options chosen here)",
            Control::Switch(self.show_command),
        )
        .words("command line arguments");
        let mut rows = vec![output, commands];
        if self.show_command {
            rows.push(
                Row::new(Key::Commands, "Commands", "", Control::Buttons(vec![Button::new("Copy")]))
                    .log(Some(self.commands_text())),
            );
        }
        let ready = self.data_ready && !self.tracks.is_empty();
        let mut bench = Row::new(
            Key::Benchmark,
            "Benchmark",
            "Plays fixed scenes with your settings and writes a report of the frame times",
            Control::Buttons(vec![Button::new("Run").enabled(!running && ready), Button::new("Open reports")]),
        )
        .words("performance fps frame rate");
        if let Some((path, text)) = &self.benchmark.report {
            bench = bench.path(path.display().to_string()).log(Some(text.clone()));
        }
        rows.push(bench);
        Table::new(TROUBLE_LEAD, vec![Group::new("", rows)])
    }

    fn commands_text(&self) -> String {
        let big = self.settings.big_root();
        let profile = self.profiles.active().map(|(id, _)| id);
        let (game, tool) = (command::game(&self.settings, &big, profile), command::viewer(&self.settings, &big));
        format!("{}\n{}", game.display(), tool.display())
    }

    pub(super) fn about_table(&self) -> Table {
        let lead = format!("Project Avalanche {}. {ABOUT_TEXT}", footer::version());
        let links = Row::new(
            Key::Links,
            "Links",
            "",
            Control::Buttons(vec![Button::new("Discord"), Button::new("Releases"), Button::new("Report an issue")]),
        );
        let contact = Row::new(Key::Contacts, "What it contacts", contacts(), Control::None).words("privacy network");
        let licences = Row::new(Key::Licences, "Licences", LICENCES, Control::None).words("legal fonts mit ofl");
        let ai = Row::new(Key::AiNote, "AI assistance", AI_NOTE, Control::None);
        let credits = CREDITS.iter().enumerate().map(|(g, (group, list))| {
            let rows = list
                .iter()
                .enumerate()
                .map(|(i, (name, url, what))| {
                    let key = Key::Credit(u8::try_from(g).unwrap_or(u8::MAX), u8::try_from(i).unwrap_or(u8::MAX));
                    let control = match url {
                        Some(_) => Control::Buttons(vec![Button::new("Open")]),
                        None => Control::None,
                    };
                    Row::new(key, *name, *what, control)
                })
                .collect();
            Group::new(*group, rows)
        });
        let mut groups = vec![Group::new("", vec![links, contact, licences, ai])];
        groups.extend(credits);
        Table::new(lead, groups)
    }
}

const LICENCES: &str = "The port's own code is free software under the GNU General Public License, version 3 or later (LICENSE.txt), \
     with a permission that lets mods use any licence (LICENSING.txt); the Rust crates keep their own licences. Type: Geist and Geist Mono \
     (\u{a9} 2024 The Geist Project Authors), Saira Condensed (\u{a9} 2016 The Saira Project Authors) and Noto Sans \
     Mono (\u{a9} 2022 The Noto Project Authors), SIL Open Font License 1.1; DejaVu Sans, the Bitstream Vera and Arev \
     fonts' licence. SSX (2012) and everything on its disc belong to Electronic Arts and are not part of this project \
     or its builds. SSX is a trademark of Electronic Arts Inc.; Project Avalanche is not affiliated with or endorsed by \
     Electronic Arts.";

const AI_NOTE: &str = "AI tools assisted parts of the development and documentation. Findings are verified against the \
     retail disc wherever possible \u{2014} whole-disc verification for every parser, cross-checks against the game's \
     code, comparisons with reference decoders \u{2014} but errors may remain. Assumptions not yet decoded are \
     marked TODO(guess) in the code. All analysis used the maintainer's own copy of the game; no game data, assets or \
     proprietary code are included.";

type Credit = (&'static str, Option<&'static str>, &'static str);

const CREDITS: &[(&str, &[Credit])] = &[
    (
        "SSX community",
        &[
            (
                "SSX-Library",
                Some("https://github.com/GlitcherOG/SSX-Library"),
                "The community's research into the SSX (2012) formats on the PS3 disc: BIG archives, GEOM models, attribute vaults, the skinned models' scene files (CRSF)",
            ),
            (
                "SSX Collection Multitool",
                Some("https://github.com/GlitcherOG/SSX-Collection-Multitool"),
                "The same research as a tool",
            ),
            ("bigfile", Some("https://github.com/SSXModding/bigfile"), "EA BIG archives and RefPack compression"),
            ("SSXTools", Some("https://github.com/SSXModding/SSXTools"), "EA BIG archives and RefPack compression"),
            ("SSX wiki", Some("https://ssx.computernewb.com/wiki/Formats/Common:BIG"), "The BIG format"),
        ],
    ),
    (
        "Xbox 360",
        &[
            (
                "Xenia",
                Some("https://github.com/xenia-canary/xenia-canary"),
                "GPU texture tiling and formats, XPR, LZX, XEX loading, XMA packet headers, kernel import tables, and the PowerPC / VMX128 opcode tables",
            ),
            ("Velocity", Some("https://github.com/hetelek/Velocity"), "STFS and XEX notes"),
            (
                "extract-xiso",
                Some("https://github.com/XboxDev/extract-xiso"),
                "The lead for our XDVDFS disc reader, and its cross-check",
            ),
            (
                "XeXtractor",
                Some("https://github.com/XboxChef/XeXtractor"),
                "XEX2 structures, the base file's decryption and decompression",
            ),
        ],
    ),
    (
        "Audio and video",
        &[
            (
                "vgmstream",
                Some("https://github.com/vgmstream/vgmstream"),
                "The EA audio containers (SNR / SNS, ABK / AST, SBR / SBS, Pathfinder MPF / MUS), EALayer3 and the EA movies' audio; through it, Zench's ealayer3",
            ),
            (
                "FFmpeg",
                Some("https://ffmpeg.org"),
                "The EA movie container, the VP6 decoder and its codec tables, the WMA Pro / XMA decoder; the reference our movie and MP3 decoding was checked against",
            ),
            ("mpg123", Some("https://www.mpg123.de"), "A reference decoder for our MPEG audio decoding"),
            ("minimp3", Some("https://github.com/lieff/minimp3"), "A reference decoder for our MPEG audio decoding"),
            ("nanomp3", None, "A minimp3 port; a reference decoder for our MPEG audio decoding"),
            (
                "symphonia",
                Some("https://github.com/pdeljanov/Symphonia"),
                "Its tables were the lead when transcribing the MP3 layer III tables",
            ),
        ],
    ),
    (
        "Flash and Scaleform",
        &[
            ("SWF 10 file format specification", None, "The tags, the shapes and the AVM1 actions (Adobe)"),
            ("Ruffle", Some("https://github.com/ruffle-rs/ruffle"), "Its AVM1 implementation as reading material"),
            (
                "JPEXS Free Flash Decompiler",
                Some("https://github.com/jindrapetrik/jpexs-decompiler"),
                "Tag lists for Scaleform's own tags",
            ),
        ],
    ),
    (
        "Other references",
        &[
            (
                "Lua 5.1",
                Some("https://www.lua.org"),
                "The reference manual and the sources our Lua implementation follows (Lua.org, PUC-Rio)",
            ),
            (
                "Microsoft DDS documentation",
                Some("https://learn.microsoft.com/en-us/windows/win32/direct3ddds/dx-graphics-dds-pguide"),
                "DDS_HEADER, DDS_PIXELFORMAT",
            ),
            (
                "libmspack",
                Some("https://github.com/kyz/libmspack"),
                "The LZX conventions our LZX decoder was compared with",
            ),
            ("lzxd", Some("https://crates.io/crates/lzxd"), "The cross-check of our LZX decoder"),
        ],
    ),
    (
        "Reverse engineering",
        &[
            ("Ghidra", Some("https://ghidra-sre.org"), "The analysis of the game's executable (NSA)"),
            ("GhidraMCP", Some("https://github.com/bethington/ghidra-mcp"), "Served to our tools by GhidraMCP"),
            ("ImHex", Some("https://github.com/WerWolv/ImHex"), "Hex work (WerWolv)"),
            ("Kaitai Struct", Some("https://kaitai.io"), "Structure work"),
            (
                "skate-3-rust-engine",
                Some("https://github.com/SK8-ENGINE/skate-3-rust-engine"),
                "Ideas from a comparable Rust / Bevy port of an EA Xbox 360 game",
            ),
            (
                "skate-3-trick-toolkit",
                Some("https://github.com/chasmlol/skate-3-trick-toolkit"),
                "The ABIN animation importer",
            ),
            ("Skate 3 Custom Engine Layer contributors", None, "The collision mesh reader"),
        ],
    ),
    (
        "The engine",
        &[
            ("Bevy", Some("https://bevy.org"), "The engine"),
            ("egui / eframe", Some("https://github.com/emilk/egui"), "The launcher"),
            ("The Rust crates in Engine/Cargo.lock", None, "The other libraries the port builds on"),
            (
                "Geist and Geist Mono",
                Some("https://github.com/vercel/geist-font"),
                "The launcher's type, SIL Open Font License (Geist-OFL.txt)",
            ),
            (
                "Saira Condensed",
                Some("https://fonts.google.com/specimen/Saira+Condensed"),
                "The launcher's earlier type, SIL Open Font License (OFL.txt)",
            ),
        ],
    ),
];

impl Launcher {
    pub(super) fn developer_table(&mut self) -> Table {
        let ready = self.data_ready && !self.tracks.is_empty();
        let mut rows = if ready { self.viewer_table_rows() } else { Vec::new() };
        let s = &self.settings;
        rows.push(Row::new(Key::Wireframe, "Wireframe", "", Control::Switch(s.wireframe)));
        let original = ssx_assets::subdiv::GAME_LEVELS as u32;
        let level = |n: u32| if n == original { format!("{n} (the game's)") } else { n.to_string() };
        let levels = choice(LEVELS.iter().map(|n| level(*n)).collect(), LEVELS.iter().position(|n| *n == s.subdivide));
        rows.push(
            Row::new(
                Key::Subdivision,
                "Subdivision",
                "How finely the terrain is smoothed; the game uses it too",
                levels,
            )
            .original(s.subdivide == original)
            .words("terrain smooth"),
        );
        let shadings = select(
            SHADINGS.iter().map(|v| shading_label(*v).to_owned()).collect(),
            SHADINGS.iter().position(|v| *v == s.shading),
        );
        rows.push(Row::new(
            Key::Shading,
            "Shading",
            "How the viewer colours the terrain; never the game's look",
            shadings,
        ));
        let launch = match ready {
            true => {
                let line = self.started_words().map_or_else(|| "Opens in its own window".to_owned(), |(_, text)| text);
                let free = !self.running();
                let buttons =
                    vec![Button::new("Launch the viewer").enabled(free), Button::new("Test ride").enabled(free)];
                Row::new(Key::Launch, "", line, Control::Buttons(buttons))
            }
            false => Row::new(
                Key::Launch,
                "",
                "The tools need the game data: set it up first",
                Control::Buttons(vec![Button::new("Open the setup")]),
            ),
        };
        rows.push(launch);
        Table::new(DEVELOPER_LEAD, vec![Group::new("", rows)])
    }

    fn viewer_table_rows(&mut self) -> Vec<Row> {
        let big = self.settings.big_root();
        let at = self.tracks.iter().position(|t| *t == self.settings.track);
        let mut rows = vec![Row::new(Key::Track, "Track", "", select(self.tracks.clone(), at))];
        let drops = self.drops.get(&big, &self.settings.track).clone();
        let mut lighting = None;
        match drops {
            Err(e) => rows.push(Row::new(Key::Drop, "Drop", format!("Drops unavailable: {e}"), Control::None)),
            Ok(drops) => {
                let s = &mut self.settings;
                if s.drop > drops.len() {
                    s.drop = 0;
                }
                if s.lighting.as_ref().is_some_and(|l| !drops.iter().any(|d| &d.lighting == l)) {
                    s.lighting = None;
                }
                let name = |i: usize| {
                    drops.get(i).map_or("-".to_string(), |d| format!("{}  \u{b7}  {}", d.text_id, d.lighting))
                };
                let names = (0..=drops.len()).map(|n| match n {
                    0 => format!("Default: 1. {}", name(0)),
                    n => format!("{n}. {}", name(n - 1)),
                });
                let line = match s.lighting.is_some() {
                    true => "A lighting preset chooses the drop: the first one it lights",
                    false => "",
                };
                rows.push(
                    Row::new(Key::Drop, "Drop", line, select(names.collect(), Some(s.drop)))
                        .enabled(s.lighting.is_none()),
                );
                let presets: Vec<String> =
                    std::iter::once("The drop's own".to_owned()).chain(catalog::presets(&drops)).collect();
                let on = match &s.lighting {
                    None => Some(0),
                    Some(l) => presets.iter().skip(1).position(|p| p == l).map(|i| i + 1),
                };
                lighting = Some(Row::new(Key::Lighting, "Lighting", "", select(presets, on)));
            }
        }
        let s = &self.settings;
        rows.push(match &self.riders {
            Ok(riders) if !riders.is_empty() => {
                let at = riders.iter().position(|r| r.name == s.character);
                Row::new(Key::Rider, "Rider", "", select(riders.iter().map(|r| r.label.clone()).collect(), at))
            }
            Ok(_) => Row::new(
                Key::Rider,
                "Rider",
                "",
                Control::Text { text: s.character.clone(), hint: String::new(), max: 64, mono: false, password: false },
            ),
            Err(e) => Row::new(Key::Rider, "Rider", format!("Riders unavailable: {e}"), Control::None),
        });
        rows.extend(lighting);
        rows.push(Row::new(
            Key::ViewerText,
            "Viewer text",
            "The viewer's text over the picture",
            Control::Switch(s.hud),
        ));
        let meter = Control::Slider { fraction: s.boost_meter / MAX_BOOST, shown: format!("{:.0}", s.boost_meter) };
        rows.push(Row::new(Key::BoostMeter, "Boost meter", "At the test ride's start", meter));
        rows
    }
}

impl Launcher {
    pub(super) fn apply_help(&mut self, ctx: &egui::Context, key: Key, input: &Input) -> bool {
        let big = self.settings.big_root();
        match (key, input) {
            (Key::GameLog, Input::Press(_)) => {
                let lines = self.viewer.as_ref().and_then(|v| v.log.lock().ok().map(|l| l.join("\n")));
                if let Some(lines) = lines {
                    ctx.copy_text(lines);
                }
            }
            (Key::ShowCommands, input) => self.show_command = switched(input).unwrap_or(self.show_command),
            (Key::Commands, Input::Press(_)) => ctx.copy_text(self.commands_text()),
            (Key::Benchmark, Input::Press(0)) => {
                if !self.running() && self.data_ready && !self.tracks.is_empty() {
                    self.run_benchmark(ctx);
                }
            }
            (Key::Benchmark, Input::Press(_)) => {
                if let Err(e) = ssx_assets::setup::open_folder(&command::benchmark_dir()) {
                    self.launch_error = Some(e);
                }
            }
            (Key::Track, Input::Pick(i)) => {
                if let Some(track) = self.tracks.get(*i).cloned()
                    && track != self.settings.track
                {
                    self.settings.track = track;
                    self.settings.drop = 0;
                    self.settings.lighting = None;
                }
            }
            (Key::Drop, Input::Pick(i)) => {
                let count = self.drops.get(&big, &self.settings.track).as_ref().map_or(0, Vec::len);
                if *i <= count {
                    self.settings.drop = *i;
                }
            }
            (Key::Lighting, Input::Pick(i)) => {
                let presets = self
                    .drops
                    .get(&big, &self.settings.track)
                    .as_ref()
                    .map(|drops| catalog::presets(drops))
                    .unwrap_or_default();
                match i {
                    0 => self.settings.lighting = None,
                    i => {
                        if let Some(preset) = presets.get(i - 1) {
                            self.settings.lighting = Some(preset.clone());
                        }
                    }
                }
            }
            (Key::Rider, Input::Pick(i)) => {
                if let Ok(riders) = &self.riders
                    && let Some(rider) = riders.get(*i)
                {
                    self.settings.character = rider.name.clone();
                }
            }
            (Key::Rider, Input::Text(text)) => {
                self.settings.character = text.chars().take(64).collect();
            }
            (Key::ViewerText, input) => self.settings.hud = switched(input).unwrap_or(self.settings.hud),
            (Key::BoostMeter, Input::Slide(slide)) => {
                let s = &mut self.settings;
                s.boost_meter = match slide {
                    Slide::Step(steps) => ((s.boost_meter / BOOST_STEP).round() + *steps as f32) * BOOST_STEP,
                    Slide::To(fraction) => (fraction * MAX_BOOST).round(),
                }
                .clamp(0.0, MAX_BOOST);
            }
            (Key::Launch, Input::Press(i)) => {
                if !self.data_ready || self.tracks.is_empty() {
                    self.go_to_setup();
                } else if !self.running() {
                    self.settings.mode = if *i == 0 { Mode::Viewer } else { Mode::Ride };
                    let inv = command::viewer(&self.settings, &big);
                    self.start(ctx, &inv, Program::Viewer);
                }
            }
            (Key::Subdivision, Input::Pick(i)) => {
                self.settings.subdivide = LEVELS.get(*i).copied().unwrap_or(self.settings.subdivide)
            }
            (Key::Shading, Input::Pick(i)) => {
                self.settings.shading = SHADINGS.get(*i).copied().unwrap_or(self.settings.shading)
            }
            (Key::Wireframe, input) => self.settings.wireframe = switched(input).unwrap_or(self.settings.wireframe),
            (Key::Links, Input::Press(i)) => {
                let url = match i {
                    0 => crate::ui::DISCORD,
                    1 => RELEASES,
                    _ => ISSUES,
                };
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
            (Key::Credit(g, i), Input::Press(_)) => {
                let url = CREDITS.get(usize::from(g)).and_then(|(_, list)| list.get(usize::from(i))).and_then(|c| c.1);
                if let Some(url) = url {
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                }
            }
            (
                Key::GameLog
                | Key::Commands
                | Key::Benchmark
                | Key::Track
                | Key::Drop
                | Key::Lighting
                | Key::Rider
                | Key::BoostMeter
                | Key::Launch
                | Key::Subdivision
                | Key::Shading
                | Key::Links
                | Key::Contacts
                | Key::Licences
                | Key::AiNote
                | Key::Credit(..),
                _,
            ) => {}
            _ => return false,
        }
        true
    }
}
