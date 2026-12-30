//! The game shell: one session from the boot to a drop and back in one window and one process — the front end, a
//! launched drop loaded under the loading screen, ridden, torn down (`Docs/architecture/game-shell.md`).

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Instant;

use anyhow::{Context, Result};
use bevy::camera::visibility::RenderLayers;
use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::prelude::{
    App, AppExit, Camera, Camera2d, ClearColorConfig, Color, Component, DefaultPlugins, Entity, FixedUpdate,
    IntoScheduleConfigs, Last, Msaa, PluginGroup, PreUpdate, Res, ResMut, Resource, Sprite, Startup, Update, Vec2,
    Visibility, WindowPlugin, World, default, error, info, warn,
};
use bevy::render::view::Tonemapping;
use bevy::render::{ExtractSchedule, RenderApp};
use ssx_assets::career::Profile;
use ssx_assets::career::profile::DropState;
use ssx_assets::career::save::SaveSchema;
use ssx_ui::game::GameUi;
use ssx_ui::game::display_class::DisplayClass;
use ssx_ui::game::fe::host::{Host, Phase as HostPhase, Step};
use ssx_ui::game::loc::Language;

use crate::shell::game_level;
use crate::shell::level::{self, LevelData};
use ssx_bevy_audio::music::frontend as fe_audio;

// the port's notice of an unlocked achievement (round rnachieve1)
mod achievement_notice;
mod backdrop;
mod benchmark;
// contributors' additions (round scriptprs1, from PR #142): the menu keys a package holds
mod capture;
mod check;
// the computer's clipboard (round rnclipboard1)
mod clipboard;
// the window's modes (round display1)
mod display;
mod event_links;
mod exit;
pub use exit::ExitWait;
mod frame;
// a friend's ghost of the drop screen's request (rnwire2)
mod friend_ghost;
mod ghosts;
// the Project Avalanche intro instead of the start screen's wait (round paintro1)
mod intro;
mod live;
// maps (M8b)
mod maps;
mod mod_menus;
mod pace;
mod pads;
// the performance overlay (round opt1, #126)
mod perf_overlay;
mod pointer;
// the scripts' wheel notches are the pointer's (round scriptprs1, from PR #142)
#[cfg(feature = "scripts")]
pub use pointer::PIXELS_PER_NOTCH;
// API level 2: a placement that takes the wheel and drags (round modmenukeys1)
pub use pointer::{PlaceInput, PlaceInputKind, PlaceRegion, PlacementPointer};
// Discord Rich Presence (round drp1)
mod presence;
// the profile the game plays (round prof1, #123)
mod profile;
// world (modworld1)
#[cfg(feature = "scripts")]
mod relaunch;
#[cfg(feature = "net")]
pub mod ridernet_chat;
mod save;
mod stage;
mod window;
mod world;

pub use capture::MenuCapture;
pub use check::{UiPipelinesReady, WorldCheck, report_pipelines, ride_shot_path, screenshot, ui_cover};
pub use display::{DisplayCli, DisplayState, WindowSpec, print_displays};
use frame::{shell_input, shell_step};
pub use live::shown_text;
pub use pace::{FramePace, Unfocused};
pub use pads::{KeyboardStart, PadSlots, input_frames, keyboard_frame, pad_frame, pads_frame};
pub use save::SaveSlot;
pub use ssx_bevy_world::ride::PadScript;
pub use window::{WindowHidden, hidden_frame};
use world::shell_world;

/// The settings' UI values: the front-end chunk's three (0x1F0, 0x9D, 0x9E; chunk 9, `save.md` §2) and the nine
/// `AUDIOSETTING_*` values (0x21…0x2A without 0x25), which go to the audio's settings.
pub const SETTINGS_VALUES: [u16; 12] = [0x1F0, 0x9D, 0x9E, 0x28, 0x23, 0x26, 0x21, 0x2A, 0x24, 0x27, 0x22, 0x29];

pub fn settings_values(values: &ssx_ui::game::values::UiValues) -> Vec<(u16, i32)> {
    SETTINGS_VALUES.iter().filter(|&&id| values.written(id)).map(|&id| (id, values.int(id))).collect()
}

pub struct GameArgs {
    pub big_root: PathBuf,
    /// `--save FILE`: that file, with no profile (tests, tools); without it the profile's (`profile`).
    pub save: Option<PathBuf>,
    /// `--profile ID`: the profile to play (the launcher's Play passes the active one); none: the list's active one.
    pub profile: Option<String>,
    pub lang: String,
    /// `--range-movies`: when the World Tour's range screen plays a range's movie (port feature; the default is the
    /// game's, every time).
    pub range_movies: ssx_config::port_options::RangeMovies,
    /// `--menu-focus`: where the game's own menus put the highlight when they open again (port feature; the default
    /// is the game's, the first item).
    pub menu_focus: ssx_config::port_options::MenuFocus,
    // Discord Rich Presence (round drp1)
    /// `--discord-presence`: the player's Discord profile shows what they are doing (port feature, `presence`; off:
    /// no connection to Discord at all).
    pub discord_presence: ssx_config::port_options::DiscordPresence,
    pub window: WindowSpec,
    /// Test options (`game-shell.md` §5): the press script (`|` segments), the movie cap, the FE seconds, the levels.
    pub script: String,
    pub movie_cap: Option<f64>,
    pub seconds: Option<f64>,
    pub rides: Option<u32>,
    pub ride_limits: Vec<f32>,
    pub ride_shots: Vec<f32>,
    /// Per level a press script (`;`-separated; seconds since the level came up).
    pub level_scripts: Vec<String>,
    pub shot_dir: PathBuf,
    pub autoplay: bool,
    pub follow_prompts: bool,
    /// `--pad-script`: the rides' controls from the test pad (`ride/pad_script.rs`).
    pub pad_script: Option<PadScript>,
    /// `--ride-trace FILE`: a row per ride step (`ride/ride_trace.rs`).
    pub ride_trace: Option<PathBuf>,
    pub ride_win: Option<f32>,
    pub debug_hud: bool,
    pub fade_shots: u32,
    pub subdivide: Option<u32>,
    pub no_objects: bool,
    /// `--view-distance` (the terrain's and the placed objects', metres).
    pub view_distance: ssx_config::port_options::ViewDistance,
    /// `--frame-limit`: the most frames a second (off: the present mode's pace).
    pub frame_limit: ssx_config::port_options::FrameLimit,
    /// `--perf-overlay`: the performance overlay's level at the start (off by default, in test runs too).
    pub perf_overlay: ssx_config::port_options::PerfOverlay,
    /// `--resolution-scale`: the 3-D scene's resolution under the screen's (FSR 1 up to it; native: the screen's).
    pub resolution_scale: ssx_config::port_options::ResolutionScale,
    /// `--shadow-quality`: the sun's shadows' maps and reach.
    pub shadow_quality: ssx_config::port_options::ShadowQuality,
    /// `--no-bloom`, `--anti-aliasing`: the post chain's levels.
    pub post_levels: ssx_bevy_render::post::PostLevels,
    /// `--anisotropic-filtering`: the surfaces' ([`ssx_bevy_render::anisotropy`]; off: the game's filtering).
    pub anisotropic_filtering: ssx_config::port_options::AnisotropicFiltering,
    /// `--ui-anti-aliasing`: the menus' and the HUD's ([`ssx_bevy_ui::UiEdges`]; off: the game's one sample a pixel).
    pub ui_anti_aliasing: ssx_config::port_options::UiAntiAliasing,
    pub launch: Option<(String, f64)>,
    // maps (M8b)
    /// `--launch-map`: a map ridden (its id) at this front-end second, from the Project Avalanche menu.
    pub launch_map: Option<(String, f64)>,
    // gamemodes (M8c)
    /// `--launch-mode`: the mode `--launch-map` rides (a built-in mode's name or a gamemode's id; none: the map's
    /// first); with `--launch`, `freeride` (the TU's Freeride on a disc drop).
    pub launch_mode: Option<String>,
    /// Mount the player's enabled client mods (`<app dir>/mods.toml`; off with `--no-mods`).
    pub mods: bool,
    /// The disc's front end alone (`--classic-front-end`, `SSX_FE_HUB=off`): no Project Avalanche menu, none of the
    /// port's screens (`ssx_ui::game::port`).
    pub classic_front_end: bool,
    /// `--connect`: a network session with this server (the `net` feature; `Docs/architecture/multiplayer.md` §12).
    pub connect: Option<NetConnect>,
    /// The network session's entry points (`ssx-bevy-net`, above the shell): the program hands them over.
    #[cfg(feature = "net")]
    pub net: NetHooks,
    /// The client mods' script host's entry points (`ssx-bevy-script`, above the shell): the program hands them over.
    #[cfg(feature = "scripts")]
    pub scripts: ScriptHooks,
    /// A test option: this port screen opened once the Project Avalanche menu is idle.
    pub open_view: Option<String>,
    /// A test option: the packages' menus show the port's two sample menus (`ssx_ui::game::fe::ava::mods::sample`;
    /// the scripts' `ui` library is not wired yet), their events answered as a package would.
    pub mod_menu_sample: bool,
    /// A test option: a movie played by its id at the start (modding M6b).
    pub play_movie: Option<String>,
    /// A test option: the game called ready for the Project Avalanche intro's sound at this second of its clock
    /// (`ssx_ui::game::fe::ava::intro::Intro::ready_at`).
    pub intro_ready_at: Option<f64>,
    /// `--link avalanche://event/<code>` (read strictly): the live event is joined through the front end's join entry.
    pub event_link: Option<ssx_ridernet_proto::event_links::LinkCode>,
    /// `--link avalanche://connect/host:port` (read strictly): the browser opens with the server for the player's yes.
    #[cfg(feature = "net")]
    pub link: Option<ssx_ui::game::fe::ava::browser::ServerAddress>,
    /// `--fake-servers N` / `SSX_FAKE_SERVERS`: the browser's fake list (a test option).
    #[cfg(feature = "net")]
    pub fake_servers: Option<usize>,
    /// `--mod-dev`: the package folder watched and reloaded while the game runs.
    pub mod_dev: Option<PathBuf>,
    /// The installed DLC packages' folder (`<app dir>/DLC`; the launcher passes it): mounted as base content above the
    /// disc. `None`: no DLC.
    pub dlc_root: Option<PathBuf>,
    /// The player's level-15 data (`--tuner`): a level-15 save, its 0x57800 buffer, a tuner pack, or the launcher's
    /// folder. `None`: the profile's chunk 7 is asked.
    pub tuner: Option<PathBuf>,
    /// The installed title updates' folder (`<app dir>/DLC/Title Updates`; the launcher passes it): one update is
    /// applied above the disc and the DLC, and it must be 3.02 (`title_update::require_3_02`). `None`: that folder of
    /// the app folder.
    pub tu_root: Option<PathBuf>,
    /// A benchmark scene's process (`--benchmark-scene`, `shell::benchmark`): the scene's own test options replace
    /// these, its frames are recorded.
    pub benchmark: Option<crate::shell::benchmark::SceneRun>,
    /// `--record` / `--record-map` (a test option): the run's frames on a fixed clock into a video, a row per frame.
    pub record: Option<crate::shell::screenshot::record::Recording>,
}

/// A network session the game starts with (`--connect`, `--password-file`).
#[derive(Clone, Debug)]
pub struct NetConnect {
    /// `host:port` or an address (the default port when none is given).
    pub server: String,
    /// The file holding the server's password (empty or none: an open server).
    pub password_file: Option<PathBuf>,
    /// The name the server shows (the name rule; `None`: the settings' name, which the first start's name prompt asks
    /// for when there is none).
    pub name: Option<String>,
}

/// The network session's entry points (`ssx-bevy-net`, above the shell; pull request #185), which the program hands
/// over: its plugin and systems, a `--connect` session at the start, the server browser's requests, a session's end
/// shown. A resource of the game's app as well (the shell's frame hands it the browser's requests).
#[cfg(feature = "net")]
#[derive(Resource, Clone, Copy)]
pub struct NetHooks {
    pub register: fn(&mut App),
    pub connect_at_start: fn(&mut App, NetConnect),
    pub request: fn(&mut bevy::prelude::Commands, ssx_ui::game::fe::ava::browser::NetRequest),
    pub finished: fn(&mut bevy::prelude::Commands),
}

/// The network session's round as the Discord presence reads it (`presence.rs`): the instance's mode when it runs
/// rounds and its state, as the session's round tracker holds them; the session writes it in [`NetRoundSync`].
#[cfg(feature = "net")]
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetRoundStatus {
    pub mode: Option<ssx_net_proto::Mode>,
    pub state: Option<ssx_net_proto::InstanceState>,
}

/// Where the session writes [`NetRoundStatus`]: after the shell's frame (its requests' commands applied: a session's
/// start resets the round) and before the presence reads it, as the presence read the round tracker itself.
#[cfg(feature = "net")]
#[derive(bevy::ecs::schedule::SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct NetRoundSync;

/// The folder below the app folder where scripts keep their storage: `local` for the client mods', a server's key
/// (64 hex digits) for that server's resources (`scripting.md` §15.11). (Pull request #185: out of
/// `session_content`, which only a network session builds; the script host names it too.)
#[cfg(feature = "scripts")]
pub const SCRIPT_DATA: &str = "ScriptData";

/// What the client mods' script host (`ssx-bevy-script`, above the shell; pull request #185) is set up with: the shell
/// works it out of the run's arguments and the mounted packages, [`ScriptHooks::install`] adds the host.
#[cfg(feature = "scripts")]
pub struct ScriptSetup {
    pub big_root: PathBuf,
    /// The profile played this run: the scripts' per-profile stores beside its save (`storage.getProfile`).
    pub save: PathBuf,
    /// The mounted packages with scripts, the --mod-dev package.
    pub packages: Vec<PathBuf>,
    pub dev: Option<std::sync::Arc<ssx_assets::content::dev::DevWatch>>,
    pub monitor: bool,
    /// maps (M8b): a map's markers are drawn by the scripts' marker scene.
    pub maps: bool,
    /// resources (net6): a server may bring client scripts or markers (the host comes up with that session).
    pub sessions: bool,
    /// scripts (net7): the gamemodes' server scripts in single player's local script host.
    pub server_packages: Vec<(String, PathBuf)>,
    /// the settings book (modset1): every mounted package's settings page, with a script or without — its name, the
    /// page, and its name and details in the Mods list.
    pub settings_pages: Vec<(String, ssx_content::manifest::SettingsPage, (String, String))>,
    /// package succession (modfiles2): the client packages mounted from `Mods/` (none without the mods' report).
    pub mounted: Option<Vec<String>>,
}

/// The client mods' script host's entry points (`ssx-bevy-script`, above the shell), which the program hands over.
#[cfg(feature = "scripts")]
#[derive(Clone, Copy)]
pub struct ScriptHooks {
    /// Package succession (modfiles2): the moves the player said yes to, carried out for the played save (its path);
    /// the notes for the log.
    pub carry_out_successions: fn(&Path) -> Vec<String>,
    /// The host into the app: the played save, the successions' frame (with the mods' report), the script plugin when
    /// there is anything to run, draw or set.
    pub install: fn(&mut App, ScriptSetup),
}

/// Steps waiting at most in [`ScriptInputs`] (a script's steps are its own; more is refused and said).
#[cfg(feature = "scripts")]
pub const MAX_SCRIPT_INPUTS: usize = 256;

/// The scripts' keys and test pad buttons waiting for the game's input (`ssx-bevy-script`'s `test_input` sends them;
/// the shell's frame takes the `--script` steps).
// PORT(choice): a test run's script (`--script`, `--level-script`, only given on the game's command line as its other
// test options) presses keys and the test pad's buttons and moves its sticks through Bevy's input messages, as the
// window system and a pad's backend do (the mouse's buttons and wheel as the window system does); no package and no
// player-facing path reaches it (the scripts' API has no input of its own), so no script can press a key for another.
// The console's tests had no such path in the shipped game.
#[cfg(feature = "scripts")]
#[derive(Resource, Default)]
pub struct ScriptInputs {
    pub pending: Vec<(String, bool)>,
    /// The test pad, once spawned.
    pub pad: Option<Entity>,
}

#[cfg(feature = "scripts")]
impl ScriptInputs {
    /// A script's steps in order; those past [`MAX_SCRIPT_INPUTS`] are given back (the caller says they are not taken).
    pub fn take(&mut self, mut steps: Vec<(String, bool)>) -> Vec<(String, bool)> {
        let room = MAX_SCRIPT_INPUTS.saturating_sub(self.pending.len());
        let over = steps.split_off(steps.len().min(room));
        self.pending.extend(steps);
        over
    }
}

/// The settings' controller scheme reaches a ride already running (`0x1F0`; the settings commit writes it): the ride's
/// trick scene op, press and HUD follow on the next frame.
fn apply_controller_scheme(ui: Res<GameUiRes>, ride: Option<ResMut<ssx_bevy_world::ride::Ride>>) {
    let Some(mut ride) = ride else { return };
    let classic = ui.values.int(ssx_ui::game::values::id::SETTINGS_GAMEPLAY_CONTROLLER_SCHEME) != 0;
    if ride.scheme() != classic {
        ride.set_classic(classic);
    }
}

/// The start-up line: the adapter, its backend and driver, the device features used, and a warning for a software
/// adapter (`game-shell.md` §9.4).
fn report_gpu(
    info: Option<Res<bevy::render::renderer::RenderAdapterInfo>>,
    device: Option<Res<bevy::render::renderer::RenderDevice>>,
) {
    use bevy::render::render_resource::WgpuFeatures as F;
    let (Some(info), Some(device)) = (info, device) else {
        warn!("shell: GPU: no adapter or device in the world at start-up");
        return;
    };
    let f = device.features();
    let yes = |on: bool| if on { "yes" } else { "NO" };
    info!(
        "shell: GPU {:?} — backend {:?}, {:?}, driver {:?} {:?}; BC textures {}, clamp-to-border sampling {}, \
         timestamp queries {}; largest 2-D texture {}, {} bind groups",
        info.name,
        info.backend,
        info.device_type,
        info.driver,
        info.driver_info,
        yes(f.contains(F::TEXTURE_COMPRESSION_BC)),
        yes(f.contains(F::ADDRESS_MODE_CLAMP_TO_BORDER)),
        yes(f.contains(F::TIMESTAMP_QUERY)),
        device.limits().max_texture_dimension_2d,
        device.limits().max_bind_groups,
    );
    if info.device_type == wgpu::DeviceType::Cpu {
        // PORT(choice): a software adapter (Mesa's llvmpipe / lavapipe, WARP) is named as such with what to do: the
        // adapter search takes one only when no graphics card's driver answered; on lavapipe the front end draws 2
        // frames a second and the boot movie's 3.7 s take 21 s (1600 × 900). The console had one GPU.
        warn!(
            "shell: GPU {:?} draws on the processor (a software renderer): no driver of a graphics card answered for \
             {:?}, so every frame is drawn by the CPU — a few frames a second, the movies and cut-scenes slowed with \
             it. Install the graphics card's driver (on Linux its Vulkan driver: Mesa's RADV / ANV, or NVIDIA's with \
             its Vulkan part)",
            info.name, info.backend,
        );
    }
}

/// What the graphics card offers of the picture settings, told to the Options (their rows show it): at the start, and
/// again when the supersampling steps it holds at the screen's size change.
fn tell_graphics_support(
    ui: Option<ResMut<GameUiRes>>,
    adapter: Option<Res<bevy::render::renderer::RenderAdapter>>,
    device: Option<Res<bevy::render::renderer::RenderDevice>>,
    held: Option<Res<display::SupersamplingHolds>>,
) {
    let (Some(mut ui), Some(adapter), Some(device)) = (ui, adapter, device) else { return };
    let support = ssx_config::port_options::GraphicsSupport {
        anisotropic_filtering: ssx_bevy_render::anisotropy::supported(&adapter),
        ui_anti_aliasing: ssx_bevy_ui::gpu::offered(&adapter, &device),
        supersampling: held.map_or([true; 2], |h| h.0),
    };
    if let Some(fe) = ui.fe.as_mut() {
        ssx_ui::game::fe::ava::options::tell_graphics_support(fe, support);
    }
}

/// A panic before the first frame repeated as one plain line on stderr with what to try (`game-shell.md` §9.4).
fn start_failure_hook() {
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |p| {
            before(p);
            let text = p.payload_as_str().unwrap_or("(no message)");
            let hint = if text.contains("Unable to find a GPU") || text.contains("adapter") {
                " — no usable graphics adapter: update the graphics driver; WGPU_BACKEND=dx12 or =vulkan chooses the \
                 backend"
            } else if text.contains("feature") || text.contains("Failed to create") || text.contains("device") {
                " — the graphics device refused what the viewer asked for: update the graphics driver, or try the \
                 other backend with WGPU_BACKEND=vulkan or =dx12"
            } else {
                ""
            };
            ssx_core::eprintln!("Project Avalanche stopped: {text}{hint}");
        }));
    });
}

/// A profile's numbers for the log.
pub fn summary(p: &Profile) -> String {
    let count = |s: DropState| p.drop_states.values().filter(|&&d| d == s).count();
    format!(
        "credits {}, earned {}, drops unlocked {} / completed {}, chapter drops {}, scores {}, new-game state {}, \
         collected geotags {}, movies {}",
        p.credits(),
        p.earned(),
        count(DropState::Unlocked),
        count(DropState::Completed),
        p.chapter_drops.len(),
        p.explore_scores.len(),
        p.new_game_state,
        p.collected_geotags.len(),
        p.movies.len()
    )
}

/// The session's files: the packages' movies over the port's front-end files over the disc
/// (`ssx_ui::game::port::files::mount`; no port files with the classic front end).
pub fn mount(big_root: &Path, classic: bool) -> Result<Box<dyn ssx_gfx::fs::FileSource>> {
    ssx_ui::game::port::files::mount(big_root, classic)
}

/// The UI's library over the session's files (`mount`) with the font library of `lang`'s region (the packages' fonts
/// applied): the boot's, and a stack's made anew ([`ui_reboot`]).
pub fn ui_library(big_root: &Path, lang: Language, classic: bool) -> Result<ssx_gfx::library::Library> {
    let mut lib = ssx_gfx::library::Library::new(mount(big_root, classic)?);
    lib.load_font_library(lang.font_region())?;
    Ok(lib)
}

/// The front end's UI booted the game's way (`GameUi::boot`): the `_global`s for `display` (the window's, as far as it
/// is known before the window opens: `WindowSpec::expected_display`), the bootstrapper movie until `OnAllSwfsLoaded`,
/// then the class `utility.ViewUtil`'s `RepositionIfSD` the port's (`ssx_ui::game::display_class`).
pub fn boot_ui(
    big_root: &Path,
    lang: Language,
    classic: bool,
    display: DisplayClass,
) -> Result<(GameUi, ssx_bevy_ui::UiScene)> {
    use ssx_gfx::avm1::Vm;
    use ssx_gfx::display::Player;
    let mut game = GameUi::new(mount(big_root, classic)?.as_ref(), lang)?;
    let mut lib = ui_library(big_root, lang, classic)?;
    let mut player = Player::new();
    let mut vm = Vm::new();
    game.boot(&mut vm, &mut lib, &mut player, display).context("the UI's boot")?;
    let ((w, h), wide) = (display.size(), display.widescreen);
    info!("UI: the movies are told a {w} × {h} display (widescreen {wide})");
    let mut scene = ssx_bevy_ui::UiSceneState::new(lib, player);
    scene.vm = Some(vm);
    scene.playing = false;
    Ok((game, ssx_bevy_ui::UiScene::new(scene)))
}

/// The render layer of the movie's sprite and camera (`ssx_bevy_ui::movie`).
const MOVIE_LAYER: usize = 7;

/// Behind the UI when the front end has no 3-D frame: black, as `main.scrape`'s `drawblack` (`globe.md` §18).
const FE_BACKGROUND: Color = Color::BLACK;

// the game's UI as a resource is the UI layer's (its frame reads the HUD layout screen from it; pull request #185)
pub use ssx_bevy_ui::GameUiRes;

/// The session's files the UI's library is made over ([`ui_library`]): a stack made anew takes them again.
#[derive(Resource)]
struct UiFiles {
    big_root: PathBuf,
    classic: bool,
}

/// A framework movie of a package stopped in this frame's UI update (`GameUi::reboot_due`): the UI's stack made anew
/// over a new library of the session's files ([`ssx_bevy_ui::UiSceneState::new_stack`], `GameUi::reboot`), the
/// notifications' icons decoded ahead as at the start; a library that cannot be made leaves the stack as it is
/// (`GameUi::reboot_refused`).
fn ui_reboot(mut ui: ResMut<GameUiRes>, scene: Option<ResMut<ssx_bevy_ui::UiScene>>, files: Res<UiFiles>) {
    if !ui.reboot_due() {
        return;
    }
    let Some(mut scene) = scene else { return };
    let Some(sc) = scene.state() else { return };
    if sc.vm.is_none() {
        ui.reboot_refused("the UI has no VM");
        return;
    }
    let mut lib = match ui_library(&files.big_root, ui.loc.language, files.classic) {
        Ok(lib) => lib,
        Err(e) => {
            ui.reboot_refused(&format!("its library: {e:#}"));
            return;
        }
    };
    if let Some(fe) = ui.fe.as_ref() {
        lib.decode_ahead(ssx_ui::game::fe::notify::ride_icons(&fe.rules));
    }
    sc.new_stack(lib);
    let ssx_bevy_ui::UiSceneState { lib, player, vm, .. } = sc;
    let Some(vm) = vm.as_mut() else { return };
    match ui.reboot(vm, lib, player) {
        Ok(()) => info!("ui: the UI's stack made anew ({})", ui.reboots()),
        Err(e) => warn!("ui: the UI's stack made anew did not boot: {e:#}"),
    }
}

/// A view distance the Options saved: taken at once (the terrain's choice reads it every frame).
fn take_view_distance(ui: Option<ResMut<GameUiRes>>, distance: Option<ResMut<ssx_bevy_render::terrain::ViewDistance>>) {
    use bevy::ecs::change_detection::DetectChangesMut;
    let Some(mut ui) = ui else { return };
    let Some(v) = ui.fe.as_mut().and_then(|fe| fe.ava.options.view_distance_request.take()) else { return };
    if let Some(mut d) = distance {
        d.set_if_neq(ssx_bevy_render::terrain::ViewDistance(v));
    }
    info!("shell: the terrain's view distance {} m (the Options)", v.meters());
}

/// A performance overlay level the Options saved: shown at once (round opt1, #126).
fn take_perf_overlay(ui: Option<ResMut<GameUiRes>>, mut overlay: ResMut<perf_overlay::PerfOverlayState>) {
    let Some(mut ui) = ui else { return };
    let Some(level) = ui.fe.as_mut().and_then(|fe| fe.ava.options.perf_overlay_request.take()) else { return };
    overlay.level = level;
    info!("shell: the performance overlay {level} (the Options)");
}

/// The front end's quality-of-life switches handed to the ride's camera (round qol1): every frame, so a save in the
/// Options is seen from the next camera step (the Options are the hub's: from the next ride).
fn take_camera_qol(ui: Option<Res<GameUiRes>>, qol: Option<ResMut<ssx_bevy_world::camera::chase::CameraQol>>) {
    use bevy::ecs::change_detection::DetectChangesMut;
    let (Some(ui), Some(mut qol)) = (ui, qol) else { return };
    let Some(fe) = ui.fe.as_ref() else { return };
    if qol.set_if_neq(ssx_bevy_world::camera::chase::CameraQol(fe.qol)) {
        info!("shell: the camera's quality-of-life switches on {:?}", fe.qol.on());
    }
}

/// Graphics settings the Options saved: taken at once — the frame limit by winit's next wait, the resolution scale by
/// the scene's camera the next frame, the shadows' maps and reach and the post chain's levels from the next frame on.
fn take_graphics(
    ui: Option<ResMut<GameUiRes>>,
    mut pace: ResMut<pace::FramePace>,
    mut scale: ResMut<display::SceneScale>,
    mut shadows: ResMut<ssx_bevy_render::shadows::ShadowSettings>,
    mut post: ResMut<ssx_bevy_render::post::PostLevels>,
    mut edges: ResMut<ssx_bevy_ui::UiEdges>,
) {
    use bevy::ecs::change_detection::DetectChangesMut;
    let Some(mut ui) = ui else { return };
    let Some(g) = ui.fe.as_mut().and_then(|fe| fe.ava.options.graphics_request.take()) else { return };
    let limit = pace::FramePace { limit: g.frame_limit, ..*pace };
    pace.set_if_neq(limit);
    if scale.scale != g.resolution_scale {
        scale.scale = g.resolution_scale;
    }
    shadows.set_if_neq(ssx_bevy_render::shadows::ShadowSettings(g.shadow_quality));
    // the Post-Processing switch is the Effects page's, taken at the next start (the launcher's `SSX_GAME_POST`)
    let levels = ssx_bevy_render::post::PostLevels { bloom: g.bloom, anti_aliasing: g.anti_aliasing, ..*post };
    post.set_if_neq(levels);
    // (the Options are the menu's: the next level's surfaces are built with it)
    ssx_bevy_render::anisotropy::set(g.anisotropic_filtering);
    edges.set_if_neq(ssx_bevy_ui::UiEdges(g.ui_anti_aliasing));
    info!(
        "shell: frame limit {}, resolution scale {}, shadows {}, bloom {}, anti-aliasing {}, anisotropic filtering {}, \
         menu and HUD anti-aliasing {} (the Options)",
        g.frame_limit,
        g.resolution_scale,
        g.shadow_quality,
        g.bloom,
        g.anti_aliasing,
        g.anisotropic_filtering,
        g.ui_anti_aliasing
    );
}

/// The front end's UI camera, clearing to [`FE_BACKGROUND`]; a level's own UI camera replaces it.
#[derive(Component)]
pub struct FrontEndCamera;

fn spawn_front_end_camera(world: &mut World) {
    world.spawn((
        Camera2d,
        Camera { clear_color: ClearColorConfig::Custom(FE_BACKGROUND), ..default() },
        // Bevy 0.20's Camera2d default is Tonemapping::Linear: the 2-D cameras pass their colours unchanged
        Tonemapping::None,
        Msaa::Off,
        ssx_bevy_ui::UiCamera,
        FrontEndCamera,
    ));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Menus,
    /// The loading screen: the level's data on a worker thread.
    Loading,
    /// The level is in the world, until the front end has left the drop.
    Level,
}

/// What the worker thread hands back: the level's data, its music and SFX, its game side's data.
pub struct LoadedLevel {
    pub data: LevelData,
    pub music: Option<ssx_bevy_audio::music::MusicLevel>,
    pub sfx: Option<ssx_bevy_audio::sfx::SfxLevel>,
    pub game: game_level::LevelLoad,
    /// `ssx_audio::sfx::speech::launch`.
    pub speech_block: Option<ssx_audio::sfx::speech::launch::LaunchBlock>,
}

/// A change of the world the shell asks for (run by the exclusive [`shell_world`]).
enum WorldOp {
    Spawn(Box<LoadedLevel>),
    Teardown,
}

/// The shell: the front end's host for the script and the pad, the profile file, the level's load.
#[derive(Resource)]
struct Shell {
    /// The UI demos' host (`ssx_ui::game::fe::host`); its own headless ride stays off.
    host: Host,
    big_root: PathBuf,
    /// The speech the levels load (the game's language, [`ssx_bevy_audio::sfx_input::SpeechLanguage`]).
    speech_lang: ssx_bevy_audio::sfx_input::SpeechLanguage,
    stage: Stage,
    save: SaveSlot,
    /// The profile's own ghosts (`ghosts.rs`).
    ghosts: ghosts::GhostSave,
    /// The dock's "Saving" icon is up for the exit's wait ([`Shell::update_save_icon`]).
    save_icon: bool,
    /// The save library's write under way on a writer ([`Shell::device_frame`]).
    device: Option<stage::DeviceWrite>,
    /// The game's exit, once asked for: it waits for the writers with the frames going on (`exit.rs`).
    exiting: Option<exit::Exiting>,
    /// The exit waits for a writer: the "Saving" icon stays up for it.
    exit_writing: bool,
    /// Dialog 0xB's "Cancel" for the launch's own ghost: the launch goes on without it.
    own_ghost_cancelled: bool,
    /// The friend's ghost the launch (or a restart) waits for (`stage.rs`).
    friend_fetch: Option<friend_ghost::FriendFetch>,
    /// A Global Event's leader's ghost the level's start waits for (`stage.rs`, `game_level::live_ride`).
    leader_fetch: Option<friend_ghost::FriendFetch>,
    /// The persistent stats the profile models itself (`ssx_assets::career::save::modelled_stats`).
    stat_names: std::sync::Arc<std::collections::BTreeMap<u32, String>>,
    /// The level being loaded (a mutex: `Send`, not `Sync`), the world change asked for, the launch of the level up.
    loading: Option<(std::sync::Mutex<Receiver<Result<LoadedLevel>>>, Instant)>,
    op: std::sync::Mutex<Option<WorldOp>>,
    op_audio: bool,
    /// Frames until the world's numbers are logged after a teardown (the leak check), and that log due.
    stats_in: Option<u32>,
    op_stats: bool,
    launch: Option<ssx_ui::game::fe::Launch>,
    /// Levels started / ended; the script's later segments (timed from each end of a ride).
    rides: u32,
    rides_done: u32,
    segments: std::collections::VecDeque<Vec<(f64, Step)>>,
    segment_started: bool,
    max_rides: Option<u32>,
    ride_limits: Vec<f32>,
    ride_shots: Vec<f32>,
    level_scripts: Vec<String>,
    seconds: Option<f64>,
    movie_cap: f64,
    shot_dir: PathBuf,
    autoplay: bool,
    follow_prompts: bool,
    ride_win: Option<f32>,
    debug_hud: bool,
    subdivide: Option<u32>,
    no_objects: bool,
    aspect: f32,
    /// A display class the window's shape asks for and since when (`display::display_class_frame`).
    display_pending: Option<(DisplayClass, f64)>,
    movie: Option<ssx_bevy_ui::movie::MoviePlayback>,
    movie_ended: Option<u32>,
    lang: String,
    movie_sprite: Entity,
    movie_camera: Entity,
    /// The port's movie slot behind the globe (`backdrop.rs`).
    backdrop: backdrop::BackdropMovie,
    /// The Project Avalanche intro's camera, sprites and player (`intro.rs`).
    intro: intro::IntroView,
    /// The window has drawn the UI for some frames (the script and the screenshots wait for it).
    ready_frames: u32,
    started: bool,
    hold: u32,
    pending_shots: Vec<String>,
    log_seen: (usize, usize),
    notes: Vec<String>,
    done_at: Option<f64>,
    /// `--launch` (or a network session's drop) and when its START on the boot screen is due.
    test_launch: Option<(String, f64)>,
    /// The pending `test_launch` is a network session's drop: launched with the session's equip first
    /// (`flow::launch_session`), not as the `--launch` test option's direct launch.
    session_launch: bool,
    launch_start_at: f64,
    // maps (M8b)
    /// `--launch-map` and when it is due.
    test_map: Option<(String, f64)>,
    // gamemodes (M8c)
    test_map_mode: Option<String>,
    /// `--mod-menu-sample`: the sample menus' events answered ([`Shell::mod_menus_frame`]).
    mod_menu_sample: bool,
    // helicopter (content16)
    /// Each map's rides started this game (by map id): a map's intro path as a range's visits make a drop's.
    map_rides: std::collections::BTreeMap<String, u32>,
    popup_reported: bool,
    frame_sleep: Option<u64>,
    input_log: bool,
    fade_shots: u32,
    fade_frames: u32,
    fade_last: f32,
    /// The career profile as a network session's level found it (put back at the session's end).
    live_profile: Option<Profile>,
    /// The profile's stopwatch as the session's level found it, put back with the profile.
    // PORT(choice): a network session's rides add no time to the save's play time (the profile's stopwatch is put back
    // with the profile: no progress from multiplayer); the console has no network session.
    live_playtime: Option<ssx_ui::game::fe::playtime::Stopwatch>,
    /// The session's end asked the level to be left; the next ask for the Project Avalanche menu.
    live_quit_asked: bool,
    /// A network session's rider in the equipment screen between two levels (`live.rs`).
    live_away: Option<live::Away>,
    live_hub_at: f64,
    /// The host's time the level was left for a round's next drop (the menu's wait is bounded).
    live_next_since: Option<f64>,
    // world (modworld1)
    /// Single player's relaunch under way (`relaunch.rs`); its level launched and not up yet; why it was lost.
    #[cfg(feature = "scripts")]
    relaunch: Option<relaunch::Relaunch>,
    #[cfg(feature = "scripts")]
    relaunched: bool,
    #[cfg(feature = "scripts")]
    relaunch_lost: Option<String>,
    /// `--link`'s server, handed to the browser once the menu is idle.
    #[cfg(feature = "net")]
    link: Option<ssx_ui::game::fe::ava::browser::ServerAddress>,
    /// A test launch's start (`--launch`, `--launch-map`): the name prompt is armed once its drop is launched.
    #[cfg(feature = "net")]
    name_prompt_after_launch: bool,
}

/// FE seconds `--launch` waits for the boot flow's end before it gives up.
const LAUNCH_BOOT_WAIT: f64 = 20.0;

pub fn run(mut a: GameArgs) -> Result<AppExit> {
    use ssx_ui::game::fe::host::parse_script;
    // first, before the game starts a thread: each thread inherits the request
    let cpu_note = crate::shell::cpu::place_threads();
    if let Some(scene) = a.benchmark.clone() {
        benchmark::prepare(&mut a, &scene);
    }
    // PORT(choice): `--lang` takes any of the six text languages. The executable takes the console's (0x82563068 /
    // 0x82569608: XGetLanguage 1 English, 2 Japanese, 3 German, 4 French, 5 Spanish, 6 Italian, else English), then in
    // the Japanese game region (XGetGameRegion 0x0101 → 0x837FB23C = 2) every language but English and Japanese becomes
    // Japanese and in the other regions Japanese becomes English, so Japanese never ran beside the European four; a PC
    // has no console region.
    let lang = Language::parse(&a.lang).with_context(|| format!("--lang {}", a.lang))?;
    // the rider's and pilot's speech follows the game's language (the disc's speech folders are eng / fre / ger;
    // `SSX_SPEECH_LANG` still overrides it for tests)
    let speech_lang = ssx_bevy_audio::sfx_input::SpeechLanguage::of(Some(lang));
    // the player's enabled client mods (layer L2) before anything is read from the data folder
    // (`Docs/architecture/content.md` §9); the report goes to the log at start-up
    let (mods, dev) = mount_mods(&a);
    // the installed DLC packages (layer L0, above the disc) before the front end reads the career's vaults
    // (`Docs/architecture/content.md` §3)
    let dlc = a.dlc_root.as_ref().map(|root| ssx_assets::content::GameContent::of(&a.big_root).mount_dlc(root));
    // The player's level-15 data before the front end reads the career's vaults: `--tuner` when asked, else the
    // profile's chunk 7 (`Docs/research/dlc.md` §8.6). An invalid pack is not applied; the log says why and the game
    // keeps the disc's 10 levels. So is a pack that makes a range only the globe's third phase makes with the mounted
    // packages (`ssx_assets::content::tuner::check_at_load`, `Docs/architecture/content.md` §3.3).
    // the profile (`profile.rs`): leased for the run before anything of it is read
    let id = profile::parse_id(a.profile.as_deref())?;
    let played = profile::resolve(&ssx_assets::setup::app_dir(), a.save.as_deref(), id.as_ref())?;
    let save_path = played.save.clone();
    // package succession (modfiles2): the moves the player said yes to, carried out before the profile is read and
    // before any script runs (nothing holds their data yet); only with the mods on (the script host's, `ScriptHooks`)
    #[cfg(feature = "scripts")]
    let succession_notes = if a.mods { (a.scripts.carry_out_successions)(&save_path) } else { Vec::new() };
    let tuner_note = match ssx_assets::content::tuner::load(a.tuner.as_deref(), Some(&save_path)) {
        Ok(Some(loaded)) => match ssx_assets::content::tuner::check_at_load(&a.big_root, &loaded.pack) {
            Ok(()) => {
                let line = loaded.line();
                ssx_assets::data_roots::set_tuner(Some(ssx_assets::data_roots::TunerVault::from_pack(
                    &loaded.pack,
                    loaded.source,
                )));
                line
            }
            Err(e) => format!("ERROR: tuner: not used ({}: {e:#}): 10 levels", loaded.source),
        },
        Ok(None) => "tuner: off (no tuner pack: 10 levels)".to_string(),
        Err(e) => format!("ERROR: tuner: not used ({e:#}): 10 levels"),
    };
    // the one title update (above the disc, below the packages): its `patch0.big` overlay for the path loaders and its
    // textures at base priority between the disc and the DLC (`Docs/architecture/content.md` §3.1). The game always runs
    // as 3.02 (`title_update::require_3_02`): without it, it stops here, before anything reads the data. Without
    // `--tu-root`, the folder the launcher installs the updates into.
    let tu_root = a.tu_root.clone().unwrap_or_else(|| {
        ssx_assets::content::title_update::root(&ssx_assets::setup::app_dir().join(ssx_assets::content::dlc::DLC_DIR))
    });
    let tu = ssx_assets::content::GameContent::of(&a.big_root).mount_title_update(&tu_root, &a.big_root);
    if let Err(why) = ssx_assets::content::title_update::require_3_02(&tu.set) {
        anyhow::bail!(
            "{why}. The port always runs as SSX's title update 3.02 and needs its files: install it with the launcher \
             (Play offers the download), or name the folder of the installed updates with --tu-root"
        );
    }
    // the disc's record names once the packages are mounted, beside the boot
    // `Docs/architecture/performance.md` §33
    // PORT(choice): when a mounted package brings records (Mount Eddie's objects and materials), the disc's record
    // names (`DiscRecords::names`: every vault of the disc read and its names recovered, once a session) are worked
    // out on a thread of their own from here on; the first level's load did it on its loading thread, where alps0101's
    // objects, the ride's collision and the rider's looks waited 2.1 s for them (development laptop). They are read
    // from the disc's vaults alone, so they are the same whenever they are made; the first reader that comes before
    // they are done waits for them as before. The console reads its records by key and names none of them.
    let content = ssx_assets::content::GameContent::of(&a.big_root);
    // without a thread (the OS refused one) the first reader works them out, as before
    let _names = std::thread::Builder::new().name("record names".into()).spawn(move || content.name_records_ahead());
    // the client mods' scripts (M7b): the mounted packages with scripts, the --mod-dev package
    #[cfg(feature = "scripts")]
    let script_setup = ScriptSetup {
        big_root: a.big_root.clone(),
        save: save_path.clone(),
        packages: mods
            .iter()
            .flat_map(|r| r.mounted.iter().filter(|m| m.scripts > 0))
            .map(|m| ssx_assets::setup::app_dir().join(ssx_assets::content::mods::MODS_DIR).join(&m.folder))
            .collect(),
        dev: dev.clone(),
        monitor: a.mod_dev.is_some(),
        maps: mods.iter().flat_map(|r| &r.mounted).any(|m| m.kinds.contains_key(&ssx_content::Kind::Map)),
        sessions: cfg!(feature = "net"),
        server_packages: mods
            .iter()
            .flat_map(|r| r.mounted.iter().filter(|m| m.server_scripts > 0))
            .map(|m| {
                (m.name.clone(), ssx_assets::setup::app_dir().join(ssx_assets::content::mods::MODS_DIR).join(&m.folder))
            })
            .collect(),
        settings_pages: mods
            .iter()
            .flat_map(|r| &r.mounted)
            .filter_map(|m| {
                let page = m.settings_ui.clone()?;
                let shown = ssx_script::host::game::ui::shown_of(&m.resource);
                Some((m.name.clone(), page, shown))
            })
            .collect(),
        mounted: mods.as_ref().map(|report| report.mounted.iter().map(|m| m.name.clone()).collect()),
    };
    // the effect states before the App: the sky's pipelines read them at `RenderStartup` (a `OnceLock`)
    ssx_bevy_render::fx_states::init(&a.big_root);
    ssx_bevy_render::anisotropy::set(a.anisotropic_filtering);
    let (mut game, mut scene) = boot_ui(&a.big_root, lang, a.classic_front_end, a.window.expected_display())?;
    let mut fe = ssx_ui::game::fe::FrontEnd::with_files(
        mount(&a.big_root, a.classic_front_end)?.as_ref(),
        &a.big_root,
        Profile::new(),
    )?;
    // the executable whose stats registration and save job the profile's load and saves follow (3.02's, mounted
    // and required above), and whose UI value registration names the table's values
    fe.executable = ssx_physics::executable::Executable::mounted();
    game.values.set_registry(ssx_ui::game::value_names::Registry::of(fe.executable));
    // the notifications' icons decoded ahead of the frame that shows one (`Library::decode_ahead`)
    if let Some(s) = scene.state() {
        s.lib.decode_ahead(ssx_ui::game::fe::notify::ride_icons(&fe.rules));
    }
    // the Options' port settings: the launcher's file, which it starts the game with (read now: the player name the
    // sign-in shows)
    fe.ava.options.file = Some(ssx_assets::setup::app_dir().join("settings.json"));
    ssx_ui::game::fe::ava::options::reload(&mut fe);
    // PORT(choice): a launcher whose window was skipped told nobody about a new version, so the game asks at its start in
    // its place, by the launcher's own switch (Check at start) and variable; Options then marks the launcher's row. The
    // console's dashboard looked for title updates before a game started.
    let skipped =
        std::env::var_os(ssx_assets::launcher_start::STARTED_BY).is_some() && fe.ava.options.kept.skip_launcher;
    if skipped && fe.ava.options.kept.check_at_start && std::env::var_os("SSX_NO_UPDATE_CHECK").is_none() {
        ssx_ui::game::fe::ava::launcher::check(&mut fe);
    }
    // the port's option "Range movies" (the launcher passes its setting; the Options' Movie Settings change it)
    fe.range_movies = a.range_movies;
    // the port's option "Menus" (the launcher passes its setting; the Options' Menu Settings change it)
    fe.menu_focus = a.menu_focus;
    // the port's quality-of-life switches (round qol1): the launcher's file as just read (the Options change them)
    fe.qol = fe.ava.options.kept.qol;
    // the button icons (round padicons1): the launcher's file as just read (the Options change them)
    fe.button_icons = fe.ava.options.kept.button_icons;
    // the server browser's `servers.json`, identity and trusted keys: the app folder
    #[cfg(feature = "net")]
    {
        fe.ava.browser.app_dir = Some(ssx_assets::setup::app_dir());
        fe.ava.browser.fake = a.fake_servers;
    }
    let schema = SaveSchema::load(&a.big_root, &fe.career)?;
    let stat_names = std::sync::Arc::new(ssx_assets::career::save::modelled_stats(&schema));
    let (ghost_save, ghost_note) = ghosts::GhostSave::load(ghosts::ghosts_path(&save_path), &schema)?;
    let (mut save, mut profile, note) = SaveSlot::load(save_path, schema)?;
    // the DLC manager's inventory unlock (message 0x5FB83523 → 0x82491FB8): every profile load takes the mounted
    // packages' `unlockables_*.txt` (no DLC: none, and the lines are empty)
    let mut notes = vec![cpu_note, played.note.clone(), note, ghost_note];
    notes.push(tuner_note);
    #[cfg(feature = "scripts")]
    notes.extend(succession_notes);
    if a.range_movies != ssx_config::port_options::RangeMovies::default() {
        notes.push(format!("options: range movies {} (port option; the game plays them every time)", a.range_movies));
    }
    if a.menu_focus != ssx_config::port_options::MenuFocus::default() {
        notes.push(format!(
            "options: menu focus {} (port option; the game opens its menus on the first item)",
            a.menu_focus
        ));
    }
    if !fe.qol.is_original() {
        notes.push(format!("options: quality-of-life switches on {:?} (port options; the game has none)", fe.qol.on()));
    }
    if fe.button_icons != ssx_config::port_options::ButtonIcons::default() {
        notes.push(format!(
            "options: button icons {} (port option; this disc draws the Xbox 360's)",
            fe.button_icons.name()
        ));
    }
    notes.extend(profile.apply_unlockables(&fe.career));
    for problem in &fe.career.unlock_problems {
        notes.push(format!("dlc: {problem}"));
    }
    if let Some((class, count)) = fe.career.unknown_classes.first() {
        notes.push(format!(
            "dlc: {count} collections of class {class:#010x} are left out (the disc's schema does not define it)"
        ));
    }
    fe.saveload.load_error = save.damaged.then_some(ssx_ui::game::fe::saveload::LoadError::Corrupt);
    // no file: the load flow saves a new one (`saveload::lead_profile_load`)
    fe.saveload.no_file = !save.found;
    // the sign-in's load of the ghosts group's common region (0x825082B0 state 5) takes the boot's read
    fe.saveload.ghosts = ghost_save.read_state();
    game.fe = Some(fe);
    // the online geotag manager's drop load reads the track's disc rows (`SSX_GEOTAG_SEED` as the ride's)
    game.geocache.disc =
        Some(ssx_ui::game::geocache::DiscRows { big_root: a.big_root.clone(), seed: ssx_bevy_render::geotags::seed() });
    // the profile's lease to the front end: the sign-in's name, the Options' and the name prompt's renames
    game.set_profile(played.lease);
    // the executable that runs (3.02's, mounted and required above): its live event manager has the
    // head-to-head heat (`ssx_ui::game::liveevents::heat`), its activity manager the wall menu's head-to-head entries
    let executable = ssx_physics::executable::Executable::mounted();
    game.set_executable(executable);
    // the game's RiderNet (`Docs/architecture/ridernet-glue.md` §4): the session the app folder holds (the launcher's
    // sign-in) read without the network, the client over it or `Offline`; the front end's gate and every game system
    // reach it through the UI (`GameUi::online`)
    #[cfg(feature = "net")]
    {
        // the executable that runs named on every request (`ssx_ridernet_proto::build`): 3.02's
        let mut setup = ssx_ridernet_game::Setup::of_build(ssx_assets::setup::app_dir());
        setup.options.build = ssx_ui::game::ridernet::client_build(executable);
        game.set_ridernet(Box::new(ssx_ridernet_game::GameRiderNet::start(setup)));
    }
    if let Some(name) = &a.play_movie {
        // (by its id, as every movie: `stage.rs` `play_movie`; before the Project Avalanche intro, which begins after
        // it, and before a classic front end's boot movie, which the boot screen queues)
        if ssx_assets::content::fmv::movie_id(name).is_none() {
            anyhow::bail!("--play-movie {name:?}: not a movie id (`ssx:movie/<name>` or `<package>:movie/<path>`)");
        }
        let request = ssx_ui::game::fe::MovieRequest::new(name.clone(), "test");
        game.fe_call(|fe, _| fe.queue_movie(request));
    }
    // the Project Avalanche intro's player state, which its front end follows (`intro.rs` plays the sound)
    let intro_sound = std::sync::Arc::new(ssx_audio::sfx::intro::Shared::default());
    if !a.classic_front_end {
        let port = ssx_ui::game::port::PortFe::new(a.open_view.as_deref())?;
        game.enable_port_fe(mount(&a.big_root, false)?.as_ref(), port)?;
        if let Some(fe) = game.fe.as_mut() {
            fe.ava.intro.attach(Some(intro_sound.clone()));
            if let Some(t) = a.intro_ready_at {
                fe.ava.intro.ready_at(t);
            }
        }
        if a.mod_menu_sample {
            mod_menus::install_sample(&mut game)?;
        }
        // the first start's name prompt (`multiplayer.md` §10.6); a test launch's start arms it once its drop is
        // launched (`name_prompt_after_launch`); a benchmark scene never asks (every run the same, with or without a
        // stored name)
        #[cfg(feature = "net")]
        if a.launch.is_none()
            && a.launch_map.is_none()
            && a.benchmark.is_none()
            && a.connect.as_ref().is_none_or(|c| c.name.is_none())
        {
            game.arm_name_prompt();
        }
    }
    let stored_audio = save.profile_into(&mut game, profile, &a.big_root);
    // the achievements beside the save into the front end (once: a retry of the load keeps them, round rnachieve1)
    if let Some(fe) = game.fe.as_mut() {
        save.achievements_into(fe);
    }
    let mut segments: std::collections::VecDeque<_> =
        a.script.split('|').map(parse_script).collect::<Result<_>>().context("--script")?;
    let mut host = Host::new(&a.big_root, segments.pop_front().unwrap_or_default());
    host.phase = HostPhase::Riding;
    host.external_movies = true;
    // the pause manager is stepped by `game_level::pause_frame`
    host.external_pause = true;
    host.movie_cap = a.movie_cap.unwrap_or(f64::INFINITY);
    // the front end's audio and the 3-D globe's assets load before the window opens
    let mut globe_note: Option<Result<String, String>> = None;
    let globe_assets = game.fe.as_ref().and_then(|fe| fe.globe_scene.as_ref()).and_then(|s| {
        ssx_bevy_ui::globe::GlobeAssets::load(&a.big_root, &s.data)
            .map(std::sync::Arc::new)
            .inspect(|g| globe_note = Some(Ok(g.texture_line())))
            .inspect_err(|e| globe_note = Some(Err(format!("{e:#}"))))
            .ok()
    });
    let fe_audio_data = std::sync::Mutex::new(fe_audio::load(Some(&a.big_root)));
    start_failure_hook();
    let mut app = App::new();
    app.insert_resource(ssx_bevy_ui::UiEdges(a.ui_anti_aliasing));
    app.add_plugins((
        DefaultPlugins
            // the window's close asks for the game's exit, which waits for the writers (`exit.rs`)
            .set(WindowPlugin {
                primary_window: Some(a.window.window("Project Avalanche")),
                close_when_requested: false,
                ..default()
            })
            .set(if a.record.as_ref().is_some_and(|r| r.fixed_clock()) {
                crate::shell::screenshot::on_fixed_clock(ssx_bevy_core::render_setup::render_plugin())
            } else {
                ssx_bevy_core::render_setup::render_plugin()
            })
            .set(level::log_plugin())
            .set(level::task_pool_plugin()),
        FrameTimeDiagnosticsPlugin::default(),
        ssx_bevy_ui::UiPlugin,
        ssx_bevy_ui::globe::GlobePlugin,
        // a level's meshes over the loading screen's frames
        ssx_bevy_render::uploads::LevelUploadsPlugin,
    ));
    app.add_systems(Startup, (report_gpu, tell_graphics_support));
    app.add_systems(
        Update,
        tell_graphics_support
            .run_if(bevy::ecs::schedule::common_conditions::resource_changed::<display::SupersamplingHolds>),
    );
    // the client mods' UI shader hook (`[shaders] ui`, `content.md` §15.6): the fills draw through it once composed
    app.insert_resource(ssx_bevy_ui::UiHookSource::new(ssx_assets::content::GameContent::of(&a.big_root)));
    // a stopped renderer ends the game through its exit (`exit.rs`: the writers first)
    app.insert_resource(crate::shell::device_loss::ShellEndsOnRenderStop::default());
    // the content's changes followed (the images built from changed ids built again): `--mod-dev`'s reloads, and the
    // run-time overrides of the client packages' scripts (API level 2's `content.override`, round modfiles1)
    // and the client packages' rendered textures (their render recipes, round modrendertex1)
    let rendered = ssx_assets::content::GameContent::of(&a.big_root).recipe_counts().targets > 0;
    #[cfg(feature = "scripts")]
    let follow = dev.is_some() || rendered || !script_setup.packages.is_empty();
    #[cfg(not(feature = "scripts"))]
    let follow = dev.is_some() || rendered;
    if follow {
        app.add_plugins(crate::reload::ReloadPlugin { big_root: a.big_root.clone(), watch: dev.clone() });
    }
    // the script host (`ssx-bevy-script`): the profile played this run (the scripts' per-profile stores beside its
    // save, `storage.getProfile`), package succession's offers among the client packages mounted from `Mods/`
    // (modfiles2), the scripts' plugin when there is anything to run, draw or set
    #[cfg(feature = "scripts")]
    (a.scripts.install)(&mut app, script_setup);
    app.add_systems(Startup, move || match &mods {
        Some(report) => {
            for line in report.lines() {
                let problem =
                    ["mods: skipped", "mods: conflict", "mods: none mounted"].iter().any(|p| line.starts_with(p));
                if problem { warn!("{line}") } else { info!("{line}") }
            }
        }
        None => info!("mods: off (--no-mods)"),
    });
    app.add_systems(Startup, move || match &dlc {
        Some(report) => {
            for line in report.lines() {
                let text = line.to_string();
                let problem = text.contains("skipped") || text.contains("not mounted") || text.contains("NOT READY");
                if problem { warn!("{line}") } else { info!("{line}") }
            }
        }
        None => info!("dlc: off (--dlc-root names the installed packages)"),
    });
    app.add_systems(Startup, move || {
        for line in &tu.notes {
            let text = ssx_core::text::Text::from(line.clone());
            let problem = line.contains("skipped") || line.contains("not ready");
            if problem { warn!("{text}") } else { info!("{text}") }
        }
    });
    app.add_systems(Startup, move || match &globe_note {
        Some(Ok(line)) => info!("globe assets: {line}"),
        Some(Err(e)) => error!("globe assets: {e}"),
        None => {}
    });
    level::register(
        &mut app,
        level::Registration {
            view_distance: a.view_distance,
            viewer_hud: a.debug_hud,
            shadow_quality: a.shadow_quality,
            post_levels: a.post_levels,
        },
    );
    ssx_bevy_audio::music::register(&mut app);
    ssx_bevy_audio::sfx::register(&mut app);
    // their frames, which read the ride (the world's, above the audio)
    crate::audio_bridge::register(&mut app);
    fe_audio::register(&mut app);
    game_level::register(&mut app);
    // a test run: the scripts play pad 0, the window's focus is the script's; a benchmark scene is one (the front end's
    // scene presses nothing: the intro starts the game)
    let test_run = a.benchmark.is_some()
        || !a.script.is_empty()
        || !a.level_scripts.is_empty()
        || a.autoplay
        || a.follow_prompts
        || a.pad_script.is_some()
        || a.launch.is_some()
        || a.launch_map.is_some()
        || a.seconds.is_some()
        || a.rides.is_some();
    let real_focus = std::env::var("SSX_SHELL_REAL_FOCUS").is_ok_and(|v| v == "1");
    app.insert_resource(PadSlots::new(test_run, !test_run || real_focus));
    if let Some(pad_script) = a.pad_script.take() {
        app.insert_resource(ssx_bevy_world::ride::RideTest { pad_script });
    }
    if let Some(path) = a.ride_trace.as_deref() {
        let trace = ssx_bevy_world::ride::RideTraceFile::create(path)
            .with_context(|| format!("--ride-trace {}", path.display()))?;
        app.insert_resource(trace);
    }
    app.init_resource::<ssx_bevy_world::ride::rumble::RumbleTarget>();
    display::register(&mut app, &a.window, !test_run, !test_run || real_focus, a.resolution_scale);
    app.insert_resource(scene)
        .insert_resource(ssx_bevy_ui::globe::GlobeView { assets: globe_assets, ..default() })
        .insert_resource(pace::FramePace { limit: a.frame_limit, ..default() })
        .insert_resource(pace::FramePace { limit: a.frame_limit, ..default() }.settings())
        .init_resource::<pace::PhaseLock>()
        .insert_resource(WindowHidden::from_env())
        .init_resource::<UiPipelinesReady>()
        .init_resource::<WorldCheck>()
        .init_resource::<ExitWait>()
        .init_resource::<MenuCapture>()
        .init_resource::<PlacementPointer>();
    let (w, h) = (a.window.width as f32, a.window.height as f32);
    let movie_layer = RenderLayers::layer(MOVIE_LAYER);
    let movie_sprite = app
        .world_mut()
        .spawn((Sprite { custom_size: Some(Vec2::new(w, h)), ..default() }, Visibility::Hidden, movie_layer.clone()))
        .id();
    let movie_camera = app
        .world_mut()
        .spawn((
            Camera2d,
            Camera { order: 1, clear_color: ClearColorConfig::None, is_active: false, ..default() },
            // Bevy 0.20's Camera2d default is Tonemapping::Linear: the 2-D cameras pass their colours unchanged
            Tonemapping::None,
            Msaa::Off,
            movie_layer,
            // the screen fade over the movie
            ssx_bevy_ui::fade::FadeCamera,
        ))
        .id();
    let intro = intro::IntroView::spawn(app.world_mut(), intro_sound);
    // world (modworld1): single player's relaunch for a script's rider
    #[cfg(feature = "scripts")]
    app.init_resource::<crate::shell::relaunch::MapRelaunch>();
    app.insert_resource(GameUiRes(game))
        .insert_resource(speech_lang)
        .insert_resource(Shell {
            host,
            big_root: a.big_root.clone(),
            speech_lang,
            stage: Stage::Menus,
            save,
            ghosts: ghost_save,
            save_icon: false,
            device: None,
            exiting: None,
            exit_writing: false,
            own_ghost_cancelled: false,
            friend_fetch: None,
            leader_fetch: None,
            stat_names,
            loading: None,
            op: std::sync::Mutex::new(None),
            op_audio: false,
            stats_in: None,
            op_stats: false,
            launch: None,
            rides: 0,
            rides_done: 0,
            map_rides: std::collections::BTreeMap::new(),
            segments,
            segment_started: false,
            max_rides: a.rides,
            ride_limits: a.ride_limits.clone(),
            ride_shots: a.ride_shots.clone(),
            level_scripts: a.level_scripts.clone(),
            seconds: a.seconds,
            movie_cap: a.movie_cap.unwrap_or(f64::INFINITY),
            shot_dir: a.shot_dir.clone(),
            autoplay: a.autoplay,
            follow_prompts: a.follow_prompts,
            ride_win: a.ride_win,
            fade_shots: a.fade_shots,
            fade_frames: 0,
            fade_last: 0.0,
            debug_hud: a.debug_hud,
            subdivide: a.subdivide,
            no_objects: a.no_objects,
            aspect: w / h,
            display_pending: None,
            movie: None,
            movie_ended: None,
            lang: a.lang.clone(),
            movie_sprite,
            movie_camera,
            backdrop: backdrop::BackdropMovie::new(ssx_assets::content::GameContent::of(&a.big_root)),
            intro,
            ready_frames: 0,
            started: false,
            hold: 0,
            pending_shots: Vec::new(),
            log_seen: (0, 0),
            notes,
            done_at: None,
            test_launch: a.launch.clone(),
            session_launch: false,
            launch_start_at: 0.0,
            test_map: a.launch_map.clone(),
            test_map_mode: a.launch_mode.clone(),
            mod_menu_sample: a.mod_menu_sample,
            popup_reported: false,
            frame_sleep: std::env::var("SSX_SHELL_FRAME_SLEEP_MS").ok().and_then(|v| v.parse().ok()),
            input_log: std::env::var_os("SSX_SHELL_INPUT_LOG").is_some(),
            live_profile: None,
            live_playtime: None,
            live_quit_asked: false,
            live_away: None,
            live_hub_at: 0.0,
            live_next_since: None,
            #[cfg(feature = "scripts")]
            relaunch: None,
            #[cfg(feature = "scripts")]
            relaunched: false,
            #[cfg(feature = "scripts")]
            relaunch_lost: None,
            #[cfg(feature = "net")]
            link: a.link.clone(),
            #[cfg(feature = "net")]
            name_prompt_after_launch: !a.classic_front_end
                && a.benchmark.is_none()
                && (a.launch.is_some() || a.launch_map.is_some()),
        })
        .add_systems(Startup, move |world: &mut World| {
            spawn_front_end_camera(world);
            let data = fe_audio_data.lock().ok().and_then(|mut d| d.take());
            fe_audio::start(world, data);
            // the `AUDIOSETTING_*` values are not saved (`save.md` §3)
            let values = settings_values(&world.resource::<GameUiRes>().values);
            fe_audio::apply_audio_settings(world, &audio_values(&values));
            // the store's other entries (entry 7: the front-end music's last picks)
            if let Some(a) = stored_audio {
                fe_audio::apply_stored_settings(world, &a);
            }
            let stats = level::stats(world);
            info!("shell: the front end's world: {stats}");
        })
        // the world changes run at the next frame's start; the pads and the focus before them, after Bevy's input
        .add_systems(
            PreUpdate,
            (
                exit::exit_input,
                hidden_frame,
                pace::apply_pace,
                pace::lock_phase,
                pads_frame,
                pads::rumble_target,
                shell_world,
                capture::hold_ride,
                game_level::pause_frame,
            )
                .chain()
                .after(bevy::input::InputSystems),
        )
        .add_systems(
            Update,
            (apply_controller_scheme, game_level::level_frame, shell_input, pointer::pointer_system, shell_step)
                .chain()
                .after(ssx_bevy_core::ride_shared::RideStepSet),
        )
        .add_systems(Update, (take_view_distance, take_graphics, take_perf_overlay, take_camera_qol).after(shell_step))
        .add_systems(Update, ui_reboot.after(shell_step))
        // a fixed clock's frame: its writes end within it
        .add_systems(Last, exit::settle_writers)
        // the photo camera (modcam1): after the UI's poll of its controls and the chase camera's view
        .add_systems(Update, game_level::photo_frame.after(shell_step).after(ssx_bevy_world::camera::chase::follow))
        .insert_resource(UiFiles { big_root: a.big_root.clone(), classic: a.classic_front_end });
    // RiderNet's chat (round rnchat1): its keys after the frame's text input, and the ride's hold while the player writes
    #[cfg(feature = "net")]
    app.add_systems(Update, ridernet_chat::keys.after(shell_input).before(shell_step))
        .add_systems(PreUpdate, ridernet_chat::hold_ride.after(capture::hold_ride).before(game_level::pause_frame));
    // the performance overlay (round opt1, #126): its camera, text and GPU timer
    perf_overlay::register(&mut app, a.perf_overlay);
    // the achievement notice (round rnachieve1): its camera and nodes, the title's table read off the main thread
    achievement_notice::register(&mut app, &a.big_root);
    // Discord Rich Presence (round drp1): its thread and its system, or nothing at all when off
    presence::register(&mut app, a.discord_presence);
    app.init_resource::<clipboard::SystemClipboard>();
    event_links::register(&mut app, a.event_link);
    // the network session's hooks for the frame (the browser's requests, a session's end) and where it writes the
    // round the presence reads: after the frame, before the presence
    #[cfg(feature = "net")]
    app.insert_resource(a.net).configure_sets(Update, NetRoundSync.after(shell_step));
    // a benchmark scene: its frames recorded, its window marked after the ride's step and the chase camera, its last
    // ride step's place taken in the fixed step
    if let Some(scene) = a.benchmark.clone() {
        app.add_plugins(crate::shell::benchmark::record::RecordPlugin(scene))
            .add_systems(
                Update,
                (benchmark::scene_frame, benchmark::flight_camera)
                    .chain()
                    .after(ssx_bevy_core::ride_shared::RideStepSet)
                    .after(ssx_bevy_world::camera::chase::follow),
            )
            .add_systems(FixedUpdate, benchmark::end_step.after(ssx_bevy_core::ride_shared::RideStepSet));
    }
    app.sub_app_mut(RenderApp).add_systems(ExtractSchedule, report_pipelines);
    if let Some(recording) = a.record.take() {
        app.add_plugins(crate::shell::screenshot::record::RecordingPlugin(recording));
    }
    // world (modworld1): a server script's scene on the level
    #[cfg(any(feature = "net", feature = "scripts"))]
    crate::world_scene::register(&mut app);
    // props (modprops1): a server script's props in the ride's collision and drawn
    #[cfg(any(feature = "net", feature = "scripts"))]
    crate::world_props::register(&mut app);
    // the network plugin with the Project Avalanche menu (its server browser starts sessions at run time); its systems
    // run only while a session lasts; the classic front end has none of it
    #[cfg(feature = "net")]
    if !a.classic_front_end {
        (a.net.register)(&mut app);
        // resources (net6): the session's server resources, their changes followed, their end
        app.insert_resource(ssx_bevy_core::world_bridge::SessionRoot(a.big_root.clone()));
        app.add_plugins(crate::shell::session_content::SessionContentPlugin);
    }
    if let Some(connect) = a.connect.clone() {
        if a.classic_front_end {
            anyhow::bail!("--connect {}: not with the classic front end", connect.server);
        }
        #[cfg(feature = "net")]
        (a.net.connect_at_start)(&mut app, connect);
        #[cfg(not(feature = "net"))]
        anyhow::bail!("--connect {}: this build has no network session (the `net` feature)", connect.server);
    }
    let exit = app.run();
    // the log's last lines written (the writer ends with the app's world; this covers an app its runner kept)
    ssx_core::output::flush();
    Ok(exit)
}

/// The enabled client mods (`--mods`) and the `--mod-dev` package (watched; its installed copy left out).
fn mount_mods(
    a: &GameArgs,
) -> (Option<ssx_assets::content::mods::ModsReport>, Option<std::sync::Arc<ssx_assets::content::dev::DevWatch>>) {
    // the packages' tuning and scoring pass the simulation's readers of the bundle from the first read on (the front
    // end's rigs read it before a ride does: `content.md` §21.5)
    ssx_assets::content::data::tuning::set_bundle_reader(ssx_physics::tuning::read_check);
    let content = ssx_assets::content::GameContent::of(&a.big_root);
    let app_dir = ssx_assets::setup::app_dir();
    let Some(dir) = &a.mod_dev else { return (a.mods.then(|| content.mount_client_mods(&app_dir)), None) };
    let name = ssx_content::PackageSource::open(dir).ok().map(|p| p.manifest.resource.name);
    let report = a.mods.then(|| content.mount_client_mods_except(&app_dir, name.as_deref()));
    let mounted = report.iter().flat_map(|r| r.mounted.iter().map(|m| (m.name.clone(), m.version))).collect();
    (report, Some(ssx_assets::content::dev::watch(dir, content, mounted)))
}

fn audio_values(list: &[(u16, i32)]) -> Vec<(u32, i32)> {
    list.iter().filter(|(id, _)| (0x21..=0x2A).contains(id)).map(|&(id, v)| (u32::from(id), v)).collect()
}
