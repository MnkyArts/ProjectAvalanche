use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Instant;

use anyhow::{Context, Result};
use bevy::camera::visibility::RenderLayers;
use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::prelude::{
    App, AppExit, Camera, Camera2d, ClearColorConfig, Color, Component, DefaultPlugins, Deref, DerefMut, Entity,
    FixedUpdate, IntoScheduleConfigs, Last, Msaa, PluginGroup, PreUpdate, Res, ResMut, Resource, Sprite, Startup,
    Update, Vec2, Visibility, WindowPlugin, World, default, error, info, warn,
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

use crate::audio::music::frontend as fe_audio;
use crate::shell::game_level;
use crate::shell::level::{self, LevelData};
use crate::ui;

mod backdrop;
mod benchmark;
mod capture;
mod check;
mod display;
mod exit;
pub(crate) use exit::ExitWait;
mod frame;
mod ghosts;
pub(crate) mod icon_studio;
mod intro;
mod live;
mod maps;
mod mod_input;
mod mod_menus;
mod pace;
mod pads;
mod perf_overlay;
mod pointer;
#[cfg(feature = "scripts")]
pub(crate) use pointer::PIXELS_PER_NOTCH;
pub use pointer::{PlaceInput, PlaceInputKind, PlaceRegion, PlacementPointer};
mod presence;
mod profile;
#[cfg(feature = "scripts")]
mod relaunch;
mod save;
mod showcase;
mod stage;
mod window;
mod world;

pub use crate::ride::PadScript;
pub use capture::MenuCapture;
pub use check::{UiPipelinesReady, WorldCheck, report_pipelines, ride_shot_path, screenshot, ui_cover};
pub use display::{DisplayCli, DisplayState, WindowSpec, alt_held, print_displays};
use frame::{shell_input, shell_step};
pub use live::shown_text;
pub use pace::{FramePace, Unfocused};
pub use pads::{KeyboardStart, PadSlots, ScriptPad, input_frames, keyboard_frame, pad_frame, pads_frame};
pub use save::SaveSlot;
pub use window::{WindowHidden, hidden_frame};
use world::shell_world;

pub const SETTINGS_VALUES: [u16; 12] = [0x1F0, 0x9D, 0x9E, 0x28, 0x23, 0x26, 0x21, 0x2A, 0x24, 0x27, 0x22, 0x29];

pub fn settings_values(values: &ssx_ui::game::values::UiValues) -> Vec<(u16, i32)> {
    SETTINGS_VALUES.iter().filter(|&&id| values.written(id)).map(|&id| (id, values.int(id))).collect()
}

pub struct GameArgs {
    pub big_root: PathBuf,
    pub save: Option<PathBuf>,
    pub profile: Option<String>,
    pub lang: String,
    pub range_movies: ssx_assets::port_options::RangeMovies,
    pub boot_movie: ssx_assets::port_options::BootMovie,
    pub menu_focus: ssx_assets::port_options::MenuFocus,
    pub discord_presence: ssx_assets::port_options::DiscordPresence,
    pub window: WindowSpec,
    pub script: String,
    pub movie_cap: Option<f64>,
    pub seconds: Option<f64>,
    pub rides: Option<u32>,
    pub ride_limits: Vec<f32>,
    pub ride_shots: Vec<f32>,
    pub level_scripts: Vec<String>,
    pub shot_dir: PathBuf,
    pub autoplay: bool,
    pub follow_prompts: bool,
    pub pad_script: Option<PadScript>,
    pub ride_trace: Option<PathBuf>,
    pub ride_win: Option<f32>,
    pub debug_hud: bool,
    pub fade_shots: u32,
    pub subdivide: Option<u32>,
    pub no_objects: bool,
    pub view_distance: ssx_assets::port_options::ViewDistance,
    pub frame_limit: ssx_assets::port_options::FrameLimit,
    pub perf_overlay: ssx_assets::port_options::PerfOverlay,
    pub resolution_scale: ssx_assets::port_options::ResolutionScale,
    pub shadow_quality: ssx_assets::port_options::ShadowQuality,
    pub post_levels: crate::render::post::PostLevels,
    pub anisotropic_filtering: ssx_assets::port_options::AnisotropicFiltering,
    pub ui_anti_aliasing: ssx_assets::port_options::UiAntiAliasing,
    pub launch: Option<(String, f64)>,
    pub launch_map: Option<(String, f64)>,
    pub launch_mode: Option<String>,
    pub mods: bool,
    pub classic_front_end: bool,
    pub connect: Option<NetConnect>,
    pub open_view: Option<String>,
    pub mod_menu_sample: bool,
    pub play_movie: Option<String>,
    #[cfg(feature = "net")]
    pub link: Option<ssx_ui::game::fe::ava::browser::ServerAddress>,
    #[cfg(feature = "net")]
    pub fake_servers: Option<usize>,
    pub mod_dev: Option<PathBuf>,
    pub dlc_root: Option<PathBuf>,
    pub tuner: Option<PathBuf>,
    pub tu_root: Option<PathBuf>,
    pub benchmark: Option<crate::shell::benchmark::SceneRun>,
    pub record: Option<crate::shell::screenshot::record::Recording>,
}

#[derive(Clone, Debug)]
pub struct NetConnect {
    pub server: String,
    pub password_file: Option<PathBuf>,
    pub name: Option<String>,
}

fn apply_controller_scheme(ui: Res<GameUiRes>, ride: Option<ResMut<crate::ride::Ride>>) {
    let Some(mut ride) = ride else { return };
    let classic = ui.values.int(ssx_ui::game::values::id::SETTINGS_GAMEPLAY_CONTROLLER_SCHEME) != 0;
    if ride.scheme() != classic {
        ride.set_classic(classic);
    }
}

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

fn tell_graphics_support(
    ui: Option<ResMut<GameUiRes>>,
    adapter: Option<Res<bevy::render::renderer::RenderAdapter>>,
    device: Option<Res<bevy::render::renderer::RenderDevice>>,
    held: Option<Res<display::SupersamplingHolds>>,
) {
    let (Some(mut ui), Some(adapter), Some(device)) = (ui, adapter, device) else { return };
    let support = ssx_assets::port_options::GraphicsSupport {
        anisotropic_filtering: crate::render::anisotropy::supported(&adapter),
        ui_anti_aliasing: ui::gpu::offered(&adapter, &device),
        supersampling: held.map_or([true; 2], |h| h.0),
    };
    if let Some(fe) = ui.fe.as_mut() {
        ssx_ui::game::fe::ava::options::tell_graphics_support(fe, support);
    }
}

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

pub fn mount(big_root: &Path, classic: bool) -> Result<Box<dyn ssx_ui::fs::FileSource>> {
    ssx_ui::game::port::files::mount(big_root, classic)
}

pub fn ui_library(big_root: &Path, lang: Language, classic: bool) -> Result<ssx_ui::library::Library> {
    let mut lib = ssx_ui::library::Library::new(mount(big_root, classic)?);
    lib.load_font_library(lang.font_region())?;
    Ok(lib)
}

pub fn boot_ui(big_root: &Path, lang: Language, classic: bool, display: DisplayClass) -> Result<(GameUi, ui::UiScene)> {
    use ssx_ui::avm1::Vm;
    use ssx_ui::display::Player;
    let mut game = GameUi::new(mount(big_root, classic)?.as_ref(), lang)?;
    let mut lib = ui_library(big_root, lang, classic)?;
    let mut player = Player::new();
    let mut vm = Vm::new();
    game.boot(&mut vm, &mut lib, &mut player, display).context("the UI's boot")?;
    let ((w, h), wide) = (display.size(), display.widescreen);
    info!("UI: the movies are told a {w} × {h} display (widescreen {wide})");
    let mut scene = ui::UiSceneState::new(lib, player);
    scene.vm = Some(vm);
    scene.playing = false;
    Ok((game, ui::UiScene::new(scene)))
}

const MOVIE_LAYER: usize = 7;

const FE_BACKGROUND: Color = Color::BLACK;

#[derive(Resource, Deref, DerefMut)]
pub struct GameUiRes(pub GameUi);

#[derive(Resource)]
struct UiFiles {
    big_root: PathBuf,
    classic: bool,
}

fn ui_reboot(mut ui: ResMut<GameUiRes>, scene: Option<ResMut<ui::UiScene>>, files: Res<UiFiles>) {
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
    let ui::UiSceneState { lib, player, vm, .. } = sc;
    let Some(vm) = vm.as_mut() else { return };
    match ui.reboot(vm, lib, player) {
        Ok(()) => info!("ui: the UI's stack made anew ({})", ui.reboots()),
        Err(e) => warn!("ui: the UI's stack made anew did not boot: {e:#}"),
    }
}

fn take_view_distance(ui: Option<ResMut<GameUiRes>>, distance: Option<ResMut<crate::render::terrain::ViewDistance>>) {
    use bevy::ecs::change_detection::DetectChangesMut;
    let Some(mut ui) = ui else { return };
    let Some(v) = ui.fe.as_mut().and_then(|fe| fe.ava.options.view_distance_request.take()) else { return };
    if let Some(mut d) = distance {
        d.set_if_neq(crate::render::terrain::ViewDistance(v));
    }
    info!("shell: the terrain's view distance {} m (the Options)", v.meters());
}

fn take_perf_overlay(ui: Option<ResMut<GameUiRes>>, mut overlay: ResMut<perf_overlay::PerfOverlayState>) {
    let Some(mut ui) = ui else { return };
    let Some(level) = ui.fe.as_mut().and_then(|fe| fe.ava.options.perf_overlay_request.take()) else { return };
    overlay.level = level;
    info!("shell: the performance overlay {level} (the Options)");
}

fn take_camera_qol(ui: Option<Res<GameUiRes>>, qol: Option<ResMut<crate::camera::chase::CameraQol>>) {
    use bevy::ecs::change_detection::DetectChangesMut;
    let (Some(ui), Some(mut qol)) = (ui, qol) else { return };
    let Some(fe) = ui.fe.as_ref() else { return };
    if qol.set_if_neq(crate::camera::chase::CameraQol(fe.qol)) {
        info!("shell: the camera's quality-of-life switches on {:?}", fe.qol.on());
    }
}

fn take_graphics(
    ui: Option<ResMut<GameUiRes>>,
    mut pace: ResMut<pace::FramePace>,
    mut scale: ResMut<display::SceneScale>,
    mut shadows: ResMut<crate::render::shadows::ShadowSettings>,
    mut post: ResMut<crate::render::post::PostLevels>,
    mut edges: ResMut<ui::UiEdges>,
) {
    use bevy::ecs::change_detection::DetectChangesMut;
    let Some(mut ui) = ui else { return };
    let Some(g) = ui.fe.as_mut().and_then(|fe| fe.ava.options.graphics_request.take()) else { return };
    let limit = pace::FramePace { limit: g.frame_limit, ..*pace };
    pace.set_if_neq(limit);
    if scale.scale != g.resolution_scale {
        scale.scale = g.resolution_scale;
    }
    shadows.set_if_neq(crate::render::shadows::ShadowSettings(g.shadow_quality));
    let levels = crate::render::post::PostLevels { bloom: g.bloom, anti_aliasing: g.anti_aliasing, ..*post };
    post.set_if_neq(levels);
    crate::render::anisotropy::set(g.anisotropic_filtering);
    edges.set_if_neq(ui::UiEdges(g.ui_anti_aliasing));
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

#[derive(Component)]
pub struct FrontEndCamera;

fn spawn_front_end_camera(world: &mut World) {
    world.spawn((
        Camera2d,
        Camera { clear_color: ClearColorConfig::Custom(FE_BACKGROUND), ..default() },
        Tonemapping::None,
        Msaa::Off,
        ui::UiCamera,
        FrontEndCamera,
    ));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Menus,
    Loading,
    Level,
}

pub struct LoadedLevel {
    pub data: LevelData,
    pub music: Option<crate::audio::music::MusicLevel>,
    pub sfx: Option<crate::audio::sfx::SfxLevel>,
    pub game: game_level::LevelLoad,
    pub speech_block: Option<ssx_assets::sfx::speech::launch::LaunchBlock>,
}

enum WorldOp {
    Spawn(Box<LoadedLevel>),
    Teardown,
}

#[derive(Resource)]
struct Shell {
    host: Host,
    big_root: PathBuf,
    speech_lang: crate::audio::sfx_input::SpeechLanguage,
    stage: Stage,
    save: SaveSlot,
    ghosts: ghosts::GhostSave,
    save_icon: bool,
    device: Option<stage::DeviceWrite>,
    exiting: Option<exit::Exiting>,
    exit_writing: bool,
    own_ghost_cancelled: bool,
    stat_names: std::sync::Arc<std::collections::BTreeMap<u32, String>>,
    loading: Option<(std::sync::Mutex<Receiver<Result<LoadedLevel>>>, Instant)>,
    op: std::sync::Mutex<Option<WorldOp>>,
    op_audio: bool,
    stats_in: Option<u32>,
    op_stats: bool,
    launch: Option<ssx_ui::game::fe::Launch>,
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
    display_pending: Option<(DisplayClass, f64)>,
    movie: Option<ui::movie::MoviePlayback>,
    movie_ended: Option<u32>,
    lang: String,
    movie_sprite: Entity,
    movie_camera: Entity,
    backdrop: backdrop::BackdropMovie,
    intro: intro::IntroView,
    ready_frames: u32,
    startup_ahead: bool,
    started: bool,
    hold: u32,
    pending_shots: Vec<String>,
    log_seen: (usize, usize),
    notes: Vec<String>,
    done_at: Option<f64>,
    test_launch: Option<(String, f64)>,
    session_launch: bool,
    launch_start_at: f64,
    mod_input: mod_input::ModInput,
    test_map: Option<(String, f64)>,
    test_map_mode: Option<String>,
    mod_menu_sample: bool,
    map_rides: std::collections::BTreeMap<String, u32>,
    popup_reported: bool,
    frame_sleep: Option<u64>,
    input_log: bool,
    fade_shots: u32,
    fade_frames: u32,
    fade_last: f32,
    live_profile: Option<Profile>,
    live_quit_asked: bool,
    live_away: Option<live::Away>,
    live_hub_at: f64,
    live_next_since: Option<f64>,
    #[cfg(feature = "scripts")]
    relaunch: Option<relaunch::Relaunch>,
    #[cfg(feature = "scripts")]
    relaunched: bool,
    #[cfg(feature = "scripts")]
    relaunch_lost: Option<String>,
    #[cfg(feature = "net")]
    link: Option<ssx_ui::game::fe::ava::browser::ServerAddress>,
    #[cfg(feature = "net")]
    name_prompt_after_launch: bool,
}

const LAUNCH_BOOT_WAIT: f64 = 20.0;
/// The equipment icons the Enhanced Menus mod ships made beforehand (in its folder).
const ICON_PACK: &str = "icons/hd-icons.pack";

pub fn run(mut a: GameArgs) -> Result<AppExit> {
    use ssx_ui::game::fe::host::parse_script;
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
    let speech_lang = crate::audio::sfx_input::SpeechLanguage::of(Some(lang));
    let (mods, dev) = mount_mods(&a);
    // (what the packages ask the menus for, by their manifests)
    use ssx_core::package_features as features;
    features::set_packages(mods.iter().flat_map(|r| &r.mounted).map(|m| {
        let dir = ssx_assets::setup::app_dir().join(ssx_assets::content::mods::MODS_DIR).join(&m.folder);
        (dir, m.request.clone())
    }));
    // (the test peak and its events are added to the game's data as it's read, so before any is)
    use ssx_assets::content::data::dev_peak;
    dev_peak::set_enabled(features::asked(features::TEST_PEAK));
    if dev_peak::enabled() {
        info!("mods: {}: the Rockies have the Test Peak and its drops", features::TEST_PEAK);
    }
    // (the riders in 3-D in the character select and equipment menus, the shop)
    ssx_core::rider_showcase::set_enabled(features::asked(features::RIDER_SHOWCASE));
    if ssx_core::rider_showcase::enabled() {
        info!("mods: feature.riderShowcase: the riders in 3-D, the shop");
    }
    // (the equipment's icons rendered from the 3-D models, and drawn for the mods and geotags)
    use ssx_core::icon_studio as icons;
    icons::set_enabled(features::asked(features::MODEL_ICONS));
    if icons::enabled() {
        info!("mods: {}: the equipment's icons are rendered from the 3-D models", features::MODEL_ICONS);
        // (the icons the mod ships made beforehand, unpacked into the baked icons once: shown from the first run)
        icons::set_pack(features::path(features::MODEL_ICONS, ICON_PACK));
    }
    let dlc = a.dlc_root.as_ref().map(|root| ssx_assets::content::GameContent::of(&a.big_root).mount_dlc(root));
    let id = profile::parse_id(a.profile.as_deref())?;
    let played = profile::resolve(&ssx_assets::setup::app_dir(), a.save.as_deref(), id.as_ref())?;
    let save_path = played.save.clone();
    #[cfg(feature = "scripts")]
    let played_save = crate::script::PlayedSave(save_path.clone());
    #[cfg(feature = "scripts")]
    let succession_places = crate::script::succession::Places::new(ssx_assets::setup::app_dir(), save_path.clone());
    #[cfg(feature = "scripts")]
    let succession_notes = if a.mods { crate::script::succession::carry_out(&succession_places) } else { Vec::new() };
    let tuner_note = match ssx_assets::content::tuner::load(a.tuner.as_deref(), Some(&save_path)) {
        Ok(Some(loaded)) => {
            let line = loaded.line();
            ssx_assets::data_roots::set_tuner(Some(ssx_assets::data_roots::TunerVault::from_pack(
                &loaded.pack,
                loaded.source,
            )));
            line
        }
        Ok(None) => "tuner: off (no tuner pack: 10 levels)".to_string(),
        Err(e) => format!("ERROR: tuner: not used ({e:#}): 10 levels"),
    };
    let tu = a
        .tu_root
        .as_ref()
        .map(|root| ssx_assets::content::GameContent::of(&a.big_root).mount_title_update(root, &a.big_root));
    // PORT(choice): when a mounted package brings records (Mount Eddie's objects and materials), the disc's record
    // names (`DiscRecords::names`: every vault of the disc read and its names recovered, once a session) are worked
    // out on a thread of their own from here on; the first level's load did it on its loading thread, where alps0101's
    // objects, the ride's collision and the rider's looks waited 2.1 s for them (development laptop). They are read
    // from the disc's vaults alone, so they are the same whenever they are made; the first reader that comes before
    // they are done waits for them as before. The console reads its records by key and names none of them.
    let content = ssx_assets::content::GameContent::of(&a.big_root);
    let _names = std::thread::Builder::new().name("record names".into()).spawn(move || content.name_records_ahead());
    #[cfg(feature = "scripts")]
    let scripts = crate::script::ScriptPlugin {
        big_root: a.big_root.clone(),
        packages: mods
            .iter()
            .flat_map(|r| r.mounted.iter().filter(|m| m.scripts > 0))
            .map(|m| ssx_assets::setup::app_dir().join(ssx_assets::content::mods::MODS_DIR).join(&m.folder))
            .collect(),
        dev: dev.clone(),
        storage: ssx_assets::setup::app_dir().join("ScriptData").join("local"),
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
        server_storage: ssx_assets::setup::app_dir().join("ScriptData").join("local-server"),
        settings_pages: mods
            .iter()
            .flat_map(|r| &r.mounted)
            .filter_map(|m| {
                let page = m.settings_ui.clone()?;
                let shown = ssx_script::host::game::ui::shown_of(&m.resource);
                Some(crate::script::MountedPage { name: m.name.clone(), page, shown })
            })
            .collect(),
    };
    crate::render::fx_states::init(&a.big_root);
    crate::render::anisotropy::set(a.anisotropic_filtering);
    let (mut game, mut scene) = boot_ui(&a.big_root, lang, a.classic_front_end, a.window.expected_display())?;
    // PORT(choice): a PC start has no launch data (the Xbox's `XamLoaderGetLaunchData`, which 0x82366560 reads and the
    // UI table's start stores as `BOOT_SkipIntro` at 0x823820D4); the option stands in for the one byte the game's
    // restart after a sign-out hands itself (1, written at 0x82366F64: no boot movie, the start screen with its intro).
    game.set_launch_data(a.boot_movie);
    let mut fe = ssx_ui::game::fe::FrontEnd::with_files(
        mount(&a.big_root, a.classic_front_end)?.as_ref(),
        &a.big_root,
        Profile::new(),
    )?;
    if let Some(s) = scene.state() {
        s.lib.decode_ahead(ssx_ui::game::fe::notify::ride_icons(&fe.rules));
    }
    fe.ava.options.file = Some(ssx_assets::setup::app_dir().join("settings.json"));
    ssx_ui::game::fe::ava::options::reload(&mut fe);
    fe.range_movies = a.range_movies;
    fe.menu_focus = a.menu_focus;
    fe.qol = fe.ava.options.kept.qol;
    fe.button_icons = fe.ava.options.kept.button_icons;
    #[cfg(feature = "net")]
    {
        fe.ava.browser.app_dir = Some(ssx_assets::setup::app_dir());
        fe.ava.browser.fake = a.fake_servers;
    }
    let schema = SaveSchema::load(&a.big_root, &fe.career)?;
    let stat_names = std::sync::Arc::new(ssx_assets::career::save::modelled_stats(&schema));
    let (ghost_save, ghost_note) = ghosts::GhostSave::load(ghosts::ghosts_path(&save_path), &schema)?;
    let (save, mut profile, note) = SaveSlot::load(save_path, schema)?;
    let mut notes = vec![cpu_note, played.note.clone(), note, ghost_note];
    notes.push(tuner_note);
    #[cfg(feature = "scripts")]
    notes.extend(succession_notes);
    if a.boot_movie != ssx_assets::port_options::BootMovie::default() {
        notes.push(format!("options: boot movie {} (port option; the game plays it at every start)", a.boot_movie));
    }
    if a.range_movies != ssx_assets::port_options::RangeMovies::default() {
        notes.push(format!("options: range movies {} (port option; the game plays them every time)", a.range_movies));
    }
    if a.menu_focus != ssx_assets::port_options::MenuFocus::default() {
        notes.push(format!(
            "options: menu focus {} (port option; the game opens its menus on the first item)",
            a.menu_focus
        ));
    }
    if !fe.qol.is_original() {
        notes.push(format!("options: quality-of-life switches on {:?} (port options; the game has none)", fe.qol.on()));
    }
    if fe.button_icons != ssx_assets::port_options::ButtonIcons::default() {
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
    fe.saveload.no_file = !save.found;
    fe.saveload.ghosts = ghost_save.read_state();
    game.fe = Some(fe);
    game.set_profile(played.lease);
    if let Some(name) = &a.play_movie {
        if ssx_assets::content::fmv::movie_id(name).is_none() {
            anyhow::bail!("--play-movie {name:?}: not a movie id (`ssx:movie/<name>` or `<package>:movie/<path>`)");
        }
        let request = ssx_ui::game::fe::MovieRequest::new(name.clone(), "test");
        game.fe_call(|fe, _| fe.queue_movie(request));
    }
    if !a.classic_front_end {
        let port = ssx_ui::game::port::PortFe::new(a.open_view.as_deref())?;
        game.enable_port_fe(mount(&a.big_root, false)?.as_ref(), port)?;
        if a.mod_menu_sample {
            mod_menus::install_sample(&mut game)?;
        }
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
    let mut segments: std::collections::VecDeque<_> =
        a.script.split('|').map(parse_script).collect::<Result<_>>().context("--script")?;
    let mut host = Host::new(&a.big_root, segments.pop_front().unwrap_or_default());
    host.phase = HostPhase::Riding;
    host.external_movies = true;
    host.external_pause = true;
    host.movie_cap = a.movie_cap.unwrap_or(f64::INFINITY);
    let mut globe_note: Option<Result<String, String>> = None;
    let globe_assets = game.fe.as_ref().and_then(|fe| fe.globe_scene.as_ref()).and_then(|s| {
        ui::globe::GlobeAssets::load(&a.big_root, &s.data)
            .map(std::sync::Arc::new)
            .inspect(|g| globe_note = Some(Ok(g.texture_line())))
            .inspect_err(|e| globe_note = Some(Err(format!("{e:#}"))))
            .ok()
    });
    let fe_audio_data = std::sync::Mutex::new(fe_audio::load(Some(&a.big_root)));
    start_failure_hook();
    let mut app = App::new();
    app.insert_resource(ui::UiEdges(a.ui_anti_aliasing));
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(a.window.window("Project Avalanche")),
                close_when_requested: false,
                ..default()
            })
            .set(if a.record.as_ref().is_some_and(|r| r.fixed_clock()) {
                crate::shell::screenshot::on_fixed_clock(level::render_plugin())
            } else {
                level::render_plugin()
            })
            .set(level::log_plugin())
            .set(level::task_pool_plugin())
            .disable::<bevy::audio::AudioPlugin>(),
        FrameTimeDiagnosticsPlugin::default(),
        ui::UiPlugin,
        ui::globe::GlobePlugin,
        crate::render::uploads::LevelUploadsPlugin,
    ));
    app.add_systems(Startup, (report_gpu, tell_graphics_support));
    app.add_systems(
        Update,
        tell_graphics_support
            .run_if(bevy::ecs::schedule::common_conditions::resource_changed::<display::SupersamplingHolds>),
    );
    app.insert_resource(ui::UiHookSource::new(ssx_assets::content::GameContent::of(&a.big_root)));
    app.insert_resource(crate::shell::device_loss::ShellEndsOnRenderStop::default());
    let rendered = ssx_assets::content::GameContent::of(&a.big_root).recipe_counts().targets > 0;
    #[cfg(feature = "scripts")]
    let follow = dev.is_some() || rendered || !scripts.packages.is_empty();
    #[cfg(not(feature = "scripts"))]
    let follow = dev.is_some() || rendered;
    if follow {
        app.add_plugins(crate::render::reload::ReloadPlugin { big_root: a.big_root.clone(), watch: dev.clone() });
    }
    #[cfg(feature = "scripts")]
    {
        app.insert_resource(played_save);
        if let Some(report) = &mods {
            let mounted = report.mounted.iter().map(|m| m.name.clone()).collect();
            app.insert_resource(crate::script::succession::Successions::start(succession_places, mounted))
                .add_systems(Update, crate::script::succession::frame);
        }
        if scripts.wanted() {
            app.add_plugins(scripts);
        }
    }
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
    app.add_systems(Startup, move || match &tu {
        Some(report) => {
            for line in &report.notes {
                let text = ssx_core::text::Text::from(line.clone());
                let problem = line.contains("skipped") || line.contains("not ready");
                if problem { warn!("{text}") } else { info!("{text}") }
            }
        }
        None => info!("title update: off (--tu-root names the installed updates)"),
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
    crate::audio::music::register(&mut app);
    crate::audio::sfx::register(&mut app);
    fe_audio::register(&mut app);
    game_level::register(&mut app);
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
        app.insert_resource(crate::ride::RideTest { pad_script });
    }
    if let Some(path) = a.ride_trace.as_deref() {
        let trace =
            crate::ride::RideTraceFile::create(path).with_context(|| format!("--ride-trace {}", path.display()))?;
        app.insert_resource(trace);
    }
    app.init_resource::<crate::ride::rumble::RumbleTarget>();
    display::register(&mut app, &a.window, !test_run, !test_run || real_focus, a.resolution_scale);
    app.insert_resource(scene)
        .insert_resource(ui::globe::GlobeView { assets: globe_assets, ..default() })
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
            Tonemapping::None,
            Msaa::Off,
            movie_layer,
            ui::fade::FadeCamera,
        ))
        .id();
    let intro = intro::IntroView::spawn(app.world_mut());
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
            startup_ahead: false,
            started: false,
            hold: 0,
            pending_shots: Vec::new(),
            log_seen: (0, 0),
            notes,
            done_at: None,
            test_launch: a.launch.clone(),
            session_launch: false,
            launch_start_at: 0.0,
            mod_input: Default::default(),
            test_map: a.launch_map.clone(),
            test_map_mode: a.launch_mode.clone(),
            mod_menu_sample: a.mod_menu_sample,
            popup_reported: false,
            frame_sleep: std::env::var("SSX_SHELL_FRAME_SLEEP_MS").ok().and_then(|v| v.parse().ok()),
            input_log: std::env::var_os("SSX_SHELL_INPUT_LOG").is_some(),
            live_profile: None,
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
            let values = settings_values(&world.resource::<GameUiRes>().values);
            fe_audio::apply_audio_settings(world, &audio_values(&values));
            if let Some(a) = stored_audio {
                fe_audio::apply_stored_settings(world, &a);
            }
            let stats = level::stats(world);
            info!("shell: the front end's world: {stats}");
        })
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
                .after(crate::ride::RideStepSet),
        )
        .add_systems(Update, (take_view_distance, take_graphics, take_perf_overlay, take_camera_qol).after(shell_step))
        .add_systems(Update, ui_reboot.after(shell_step))
        .add_systems(Last, exit::settle_writers)
        .add_systems(Update, game_level::photo_frame.after(shell_step).after(crate::camera::chase::follow))
        .insert_resource(UiFiles { big_root: a.big_root.clone(), classic: a.classic_front_end })
        .init_resource::<showcase::ShowcaseState>()
        .add_systems(Update, showcase::showcase_system.after(shell_step));
    perf_overlay::register(&mut app, a.perf_overlay);
    lag_marks(&mut app);
    icon_studio::register(&mut app);
    presence::register(&mut app, a.discord_presence);
    if let Some(scene) = a.benchmark.clone() {
        app.add_plugins(crate::shell::benchmark::record::RecordPlugin(scene))
            .add_systems(
                Update,
                (benchmark::scene_frame, benchmark::flight_camera)
                    .chain()
                    .after(crate::ride::RideStepSet)
                    .after(crate::camera::chase::follow),
            )
            .add_systems(FixedUpdate, benchmark::end_step.after(crate::ride::RideStepSet));
    }
    app.sub_app_mut(RenderApp).add_systems(ExtractSchedule, report_pipelines);
    if let Some(recording) = a.record.take() {
        app.add_plugins(crate::shell::screenshot::record::RecordingPlugin(recording));
    }
    #[cfg(any(feature = "net", feature = "scripts"))]
    crate::world_scene::register(&mut app);
    #[cfg(any(feature = "net", feature = "scripts"))]
    crate::world_props::register(&mut app);
    #[cfg(feature = "net")]
    if !a.classic_front_end {
        crate::net::register(&mut app);
        app.insert_resource(crate::shell::session_content::SessionRoot(a.big_root.clone()));
        app.add_plugins(crate::shell::session_content::SessionContentPlugin);
    }
    if let Some(connect) = a.connect.clone() {
        if a.classic_front_end {
            anyhow::bail!("--connect {}: not with the classic front end", connect.server);
        }
        #[cfg(feature = "net")]
        crate::net::connect_at_start(&mut app, connect);
        #[cfg(not(feature = "net"))]
        anyhow::bail!("--connect {}: this build has no network session (the `net` feature)", connect.server);
    }
    let exit = app.run();
    ssx_core::output::flush();
    Ok(exit)
}

fn mount_mods(
    a: &GameArgs,
) -> (Option<ssx_assets::content::mods::ModsReport>, Option<std::sync::Arc<ssx_assets::content::dev::DevWatch>>) {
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

/// The frame's stages timed (`SSX_LAG`).
fn lag_marks(app: &mut App) {
    use bevy::app::MainScheduleOrder;
    use bevy::app::{First, Last, PostUpdate, RunFixedMainLoop};
    use bevy::ecs::schedule::{Schedule, ScheduleLabel};
    #[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
    struct LagMark(&'static str);
    if !ssx_core::lag::on() {
        return;
    }
    fn add(app: &mut App, after: impl ScheduleLabel, name: &'static str) {
        let label = LagMark(name);
        app.add_schedule(Schedule::new(label.clone()));
        app.world_mut().resource_mut::<MainScheduleOrder>().insert_after(after, label.clone());
        app.add_systems(label, move || {
            ssx_core::lag::mark(name);
            if name == "First, render"
                && let Some(l) = ssx_core::lag::frame()
            {
                info!("{l}");
            }
        });
    }
    use bevy::render::{Render, RenderSystems as Rs};
    let r = app.sub_app_mut(RenderApp);
    r.add_systems(
        Render,
        (
            (|| ssx_core::lag::mark("extract")).in_set(Rs::ExtractCommands),
            (|| ssx_core::lag::mark("r assets")).after(Rs::PrepareMeshes).before(Rs::CreateViews),
            (|| ssx_core::lag::mark("r views")).after(Rs::CreateViews).before(Rs::Queue),
            (|| ssx_core::lag::mark("r queue")).after(Rs::Queue).before(Rs::PhaseSort),
            (|| ssx_core::lag::mark("r resources")).after(Rs::PrepareResources).before(Rs::PrepareBindGroups),
            (|| ssx_core::lag::mark("r prepare")).after(Rs::Prepare).before(Rs::Render),
            (|| ssx_core::lag::mark("r render")).after(Rs::Render).before(Rs::Cleanup),
        ),
    );
    add(app, First, "First, render");
    add(app, PreUpdate, "PreUpdate");
    add(app, RunFixedMainLoop, "Fixed");
    add(app, Update, "Update");
    add(app, PostUpdate, "PostUpdate");
    add(app, Last, "Last");
}
