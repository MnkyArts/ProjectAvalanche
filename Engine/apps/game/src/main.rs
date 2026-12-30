//! Project Avalanche, the game: SSX (2012) as one session in one window (`ssx_bevy_shell::game_mode`,
//! `Docs/architecture/game-shell.md`); the launcher's Play starts it.

use std::path::PathBuf;

use anyhow::{Context, Result};
use bevy::prelude::AppExit;
use clap::Parser;
use ssx_bevy_render::terrain::look as terrain_look;
use ssx_bevy_shell::{RenderArgs, game_mode};
use ssx_config::port_options::{
    DiscordPresence, FrameLimit, MenuFocus, PerfOverlay, RangeMovies, ResolutionScale, UiAntiAliasing,
};
use ssx_ridernet_proto::event_links::{self, LinkCode};

/// The game: the front end from the Project Avalanche intro to a drop and back in one window, the profile loaded and
/// saved. The data come from --big-root (or the default search). Keys: Enter START,
/// Space A, Backspace B, X, Y, arrows the D-pad, Q / E the bumpers, Z / C or Page Up / Page Down the triggers, W / A /
/// S / D the globe's stick (or a gamepad); riding: the ride's controls, Esc the pause menu.
#[derive(Parser, Debug)]
#[command(name = "avalanche-game", version = ssx_core::build::shown())]
#[command(after_help = "--self-check alone: exits with 0 when this computer can start the program, nothing else done")]
struct Cli {
    /// The asset viewer's former switch for the game (`asset-viewer --game`): accepted and ignored, so the command
    /// lines of before keep working.
    #[arg(long = "game", hide = true)]
    _game: bool,

    /// Extracted archive root holding cache1/ (vaults) and cache3/ (textures).
    /// Defaults to the one above Game-Data/Extracted/big/data0/data/xenon/gameexplorer/alps0101, searched for upwards
    /// from the current directory, then in the game data folder the launcher set up.
    #[arg(long, value_name = "DIR")]
    big_root: Option<PathBuf>,

    #[command(flatten)]
    render: RenderArgs,

    /// A save file to play with no profile (tests, tools); without it the profile's save
    /// (`<app dir>/Profiles/<id>/ssxvprofile`).
    #[arg(long, value_name = "FILE", conflicts_with = "profile")]
    save: Option<PathBuf>,

    /// The profile to play (its id, the launcher's Play passes the active one); without it the active profile.
    #[arg(long, value_name = "ID")]
    profile: Option<String>,

    /// The text language (`eng_us`, `fre_fr`, `ger_de`, `ita_it`, `spa_es`, `jpn_jp`).
    #[arg(long, value_name = "LANG", default_value = "eng_us")]
    lang: String,

    /// When the World Tour's range screen plays a range's movie: `every-time` (the game's) or `first-time-only` (at
    /// the range's first selection in the profile; the record is kept beside the save). The launcher passes its
    /// setting.
    #[arg(long, value_name = "WHEN", default_value_t = RangeMovies::EveryTime)]
    range_movies: RangeMovies,

    /// The former option "Boot movie" (`every-start` / `skip`, which a launcher of before passes): accepted and
    /// ignored, so the command lines of before keep working. The game starts with the Project Avalanche intro and
    /// never plays the disc's boot movie (`Docs/research/frontend.md` §4).
    #[arg(long = "boot-movie", value_name = "WHEN", hide = true)]
    _boot_movie: Option<String>,

    /// Where the game's own menus (the main menu, the pause menu, the settings menu) put the highlight when they open
    /// again: `first-item` (the game's) or `last-item` (the item last picked). The launcher passes its setting.
    #[arg(long, value_name = "WHERE", default_value_t = MenuFocus::FirstItem)]
    menu_focus: MenuFocus,

    /// Start also when the player's saves and settings, last written by another version, could not be copied to a backup
    /// first (a full disk, a game playing a profile). Without it the game says why and does not start.
    #[arg(long)]
    without_backup: bool,

    // Discord Rich Presence (round drp1)
    /// Whether the player's Discord profile shows what they are doing in the game (`on`, through the Discord app on
    /// this computer) or not (`off`: no connection to Discord at all). The launcher passes its setting; without it,
    /// off.
    #[arg(long, value_name = "ON_OFF", default_value_t = DiscordPresence::Off)]
    discord_presence: DiscordPresence,

    /// The most frames a second the game draws: `off` (the default: as the present mode lets it, the display's
    /// refresh rate with VSync), `refresh` (the refresh rate of the monitor the window is on, followed as the window
    /// moves; no cap while the system reports none) or a whole number from 10 to 1000 (`30`, `60`, `120`, `144`,
    /// `165` …). The launcher passes its setting.
    #[arg(long, value_name = "off|refresh|FPS", default_value_t = FrameLimit::Off)]
    frame_limit: FrameLimit,

    /// The performance overlay in the window's bottom right corner: `off` (the default), `fps` (the frames a second),
    /// `frame-time` (and the mean frame time), `detailed` (also the 1 % low and the worst frame, the GPU's frame time,
    /// the process's CPU and memory, the frame limit and VSync). The Home key steps through them while the game runs.
    /// The launcher passes its setting.
    #[arg(long, value_name = "LEVEL", default_value_t = PerfOverlay::Off)]
    perf_overlay: PerfOverlay,

    /// The 3-D scene's resolution: `native` (the default: the screen's), rendered smaller and brought up to the screen
    /// by AMD FSR 1: `ultra-quality` (÷1.3 per side), `quality` (÷1.5), `balanced` (÷1.7), `performance` (÷2), or
    /// larger and brought down by a box filter: `supersampling-200` (×2 per side), `supersampling-133` (×4/3; a step
    /// too large for the graphics card is drawn at native). The HUD and the menus stay at the screen's resolution. The
    /// launcher passes its setting.
    #[arg(long, value_name = "MODE", default_value_t = ResolutionScale::Native)]
    resolution_scale: ResolutionScale,

    /// The anti-aliasing of the menus and the HUD: `off` (the default: the original's one sample a pixel), `2x`, `4x` or
    /// `8x`; a level the graphics card does not have is drawn at the nearest one it has. The launcher passes its
    /// setting.
    #[arg(long, value_name = "LEVEL", default_value_t = UiAntiAliasing::Off)]
    ui_anti_aliasing: UiAntiAliasing,

    /// A test option: every frame of the run on a fixed clock (1/60 s of game time a frame, `--record-fps 30`: 1/30 s),
    /// whatever the machine's speed, encoded as it goes by the system's `ffmpeg` (H.264 in Matroska) into FILE, which
    /// must not exist; bound the run with --seconds. A row per frame goes to `FILE.frames.tsv` (or --record-map). The
    /// sound device stays on the wall clock: record the sound from a real-time run of the same script
    /// (`SSX_AUDIO_CAPTURE` with --record-map).
    #[arg(long, value_name = "FILE")]
    record: Option<PathBuf>,
    /// `--record`'s frames a second: 60 (the default) or 30.
    #[arg(long, value_name = "FPS", requires = "record")]
    record_fps: Option<u32>,
    /// `--record`'s x264 quality: 0 (lossless) to 51; default 10.
    #[arg(long, value_name = "CRF", requires = "record")]
    record_crf: Option<u8>,
    /// `--record` writes the frames from this second of its clock on (default 0).
    #[arg(long, value_name = "S", requires = "record")]
    record_from: Option<f64>,
    /// `--record`'s clock: `fixed` (the default) or `real`: the game on the wall clock, the frames the window draws
    /// each on the video's frame nearest its time (a gap repeats the one before), the sound device's capture of the
    /// same run under it — for a network session (--connect), whose server and other riders run in real time.
    #[arg(long, value_name = "CLOCK", value_parser = ["fixed", "real"], requires = "record")]
    record_clock: Option<String>,
    /// A test option: a row per frame into FILE (must not exist) — the frame, the clocks, the ride's step, the sound
    /// output's position (`video_frame app_frame clock_s wall_ms ride step audio_pulled audio_queued`). Without
    /// --record the run keeps the wall clock: a sound pass whose `SSX_AUDIO_CAPTURE` the rows place step by step.
    #[arg(long, value_name = "FILE")]
    record_map: Option<PathBuf>,

    /// A test option: the window in pixels at scale factor 1 (e.g. `1280x720`), windowed; the launcher's display
    /// settings neither read nor kept.
    #[arg(long, value_name = "WxH")]
    window: Option<String>,

    /// The window's mode, monitor and sizes (`--window-mode`, `--monitor`, `--video-mode`, `--window-size`,
    /// `--list-displays`).
    #[command(flatten)]
    display: game_mode::DisplayCli,

    /// A test option: pad presses `<seconds>:<step>,…` on the front end's clock (`start`, `a`, `b`, `x`, `y`, `up`,
    /// `down`, `left`, `right`, `lb`, `rb`, `skip`, `shot=NAME`, `nav=EVENT`); `|` starts the next segment, timed
    /// from the next return from a drop.
    #[arg(long, value_name = "SCRIPT", allow_hyphen_values = true)]
    script: Option<String>,

    /// Test options: a movie's seconds at most; the front end's seconds to run; the drops to play before the session
    /// ends; per drop a ride time limit in seconds (0 = none); screenshots at these ride seconds.
    #[arg(long, value_name = "S")]
    movie_cap: Option<f64>,
    #[arg(long, value_name = "S")]
    seconds: Option<f64>,
    #[arg(long, value_name = "N")]
    rides: Option<u32>,
    #[arg(long, value_name = "S[,S...]", value_delimiter = ',')]
    ride_limit: Vec<f32>,
    #[arg(long, value_name = "S[,S...]", value_delimiter = ',')]
    ride_shots: Vec<f32>,
    /// A test option: pad presses in each level, `;` between the levels (`<seconds>:<step>,…` as --script, seconds
    /// since the level came up; `start` is the pause).
    #[arg(long, value_name = "SCRIPTS", allow_hyphen_values = true)]
    level_script: Option<String>,

    /// Where `shot=NAME` and the ride screenshots go (default: the development tree's Game-Data/Converted/screenshots,
    /// else `<app dir>/Screenshots`).
    #[arg(long, value_name = "DIR")]
    shot_dir: Option<PathBuf>,

    /// A test option: launch this `ui_drop` directly at this front-end second, e.g.
    /// `exp_alps_grandgolliat_drop_1_race@12`: with the rider and items the globe's path to the drop equips (the
    /// tutorial branch, the final drop's start or the equipment screen's rider), without its screens.
    #[arg(long, value_name = "UI_DROP@S")]
    launch: Option<String>,

    /// A test option: ride this installed map (`<namespace>:map/<name>`) from the Project Avalanche menu at this
    /// front-end second (default 0: once the menu is idle).
    #[arg(long, value_name = "MAP_ID[@S]", conflicts_with_all = ["launch", "classic_front_end"])]
    launch_map: Option<String>,

    /// A test option: the mode `--launch-map` rides — a built-in mode (`race`, `trick`, `survive`, `death`,
    /// `freeride`) or an installed gamemode's id (`<namespace>:gamemode/<name>`); default the map's first mode. With
    /// `--launch`, only `freeride`: the drop's world without its event (the TU's mode).
    #[arg(long, value_name = "MODE")]
    launch_mode: Option<String>,

    /// A test option: the drops are ridden by the HUD tools' scripted player.
    #[arg(long)]
    autoplay: bool,

    /// A test option: the drops are played by a player that reads the screen's prompts (a tutorial popup, the
    /// tutorial HUD's buttons, the start message) and presses the keyboard keys they name.
    #[arg(long, conflicts_with = "autoplay")]
    follow_prompts: bool,

    /// A test option: the rides' controls from a test pad (the scripts' pad, device 0) — `<step>:<control>=<value>`
    /// entries, `+` between several controls of one step, `,` between the entries: from that ride step on (counted
    /// from the ride's start, as the log names it) the control is at the value, the buttons `a b x y lb rb lt rt back
    /// start ls rs up down left right` (0 or 1; `lt` / `rt` a travel 0 … 1) and the sticks' axes `lx ly rx ry` (−1 … 1).
    #[arg(long, value_name = "SCRIPT", allow_hyphen_values = true, conflicts_with_all = ["autoplay", "follow_prompts"])]
    pad_script: Option<String>,

    /// A test option: one TSV row per ride step into FILE — the rider's rotation, travel and `FLT_Prewind`, what the step
    /// read, the air rotation's spin (the columns of `ride_sim --twist-trace` and more).
    #[arg(long, value_name = "FILE")]
    ride_trace: Option<PathBuf>,

    /// A test option: a ride without a result after S ride seconds ends won — a result that beats every rival of the
    /// event (the window's counterpart of the example `fe_run --save IN --complete DROP`, for the front end's flow
    /// after a drop the test player cannot finish).
    #[arg(long, value_name = "S")]
    ride_win: Option<f32>,

    /// The asset viewer's debug text over the ride (off: the game's HUD only).
    #[arg(long)]
    debug_hud: bool,

    /// Start without the client mods the enabled list (`<app dir>/mods.toml`) names.
    #[arg(long)]
    no_mods: bool,

    /// Mod development: mount this package folder (in place of an installed package of its name) and reload it while
    /// the game runs — a changed texture is decoded and uploaded again; an overlay lists the mods, overrides and
    /// conflicts.
    #[arg(long, value_name = "DIR")]
    mod_dev: Option<PathBuf>,

    /// The installed DLC packages' folder (`<app dir>/DLC`): its enabled packages are mounted as the game's own base
    /// content above the disc (`dlc.toml`; the launcher's Downloadable Content section writes it).
    #[arg(long, value_name = "DIR")]
    dlc_root: Option<PathBuf>,

    /// The player's level-15 data: a level-15 save (`ssxvprofile`, the console file or its 0x57800 buffer), a tuner
    /// pack (the chunk-7 EB) or the launcher's folder holding `tuner.bin`. Without it the profile's own chunk 7 is used;
    /// without either the game keeps the disc's 10 levels.
    #[arg(long, value_name = "FILE|DIR")]
    tuner: Option<PathBuf>,

    /// The installed title updates' folder (`<app dir>/DLC/Title Updates`): one update (the newest enabled) is applied
    /// above the disc and the DLC packages (`tu.toml`; the launcher's install writes it). The game always runs as title
    /// update 3.02 and stops at its start without it. Default: that folder of the app folder.
    #[arg(long, value_name = "DIR")]
    tu_root: Option<PathBuf>,

    /// A test option: screenshots across the screen fades — every third frame while the fade is up (its alpha above
    /// 0) and the frame it ends, at most N (`fade_<FE seconds>_<alpha>.png` in the shot folder).
    #[arg(long, value_name = "N")]
    fade_shots: Option<u32>,

    /// The disc's front end alone, without the Project Avalanche menu (also `SSX_FE_HUB=off`).
    #[arg(long)]
    classic_front_end: bool,

    /// A test option: a screen of the Project Avalanche menu (keyboard, credits, options) opened once the menu is up.
    #[arg(long, value_name = "VIEW", conflicts_with = "classic_front_end")]
    open_view: Option<String>,

    /// A test option: the Mods screens (Options and pause menu) show the port's two sample menus, their events answered
    /// as a package would (every kind of row, a sub-page, a confirmation, a list of 1 200 items with tabs and search).
    #[arg(long, conflicts_with = "classic_front_end")]
    mod_menu_sample: bool,

    /// A test option: a movie played by its id at the start, before the Project Avalanche intro (`--classic-front-end`:
    /// the boot movie) (`ssx:movie/<name>`, or a package's added movie `<package>:movie/<path>`).
    #[arg(long, value_name = "ID")]
    play_movie: Option<String>,

    /// A test option: the game is called ready for the Project Avalanche intro's sound at this second of its clock,
    /// not when the main menu is up (before 3.57 s the composed seven seconds play; later the sound holds until then).
    #[arg(long, value_name = "S", conflicts_with = "classic_front_end")]
    intro_ready_at: Option<f64>,

    /// Join this multiplayer server (`host:port`, an address, or a name; the port 27450 when none is given) and ride
    /// its drop with the others; a refusal or the session's end shows its reason on the Project Avalanche menu. Without
    /// --name and a stored Player Name the join waits for the name the menu asks for first.
    #[arg(long, value_name = "ADDR", conflicts_with_all = ["classic_front_end", "launch", "launch_map"])]
    connect: Option<String>,

    /// The file holding the server's password (one line).
    #[arg(long, value_name = "FILE", requires = "connect")]
    password_file: Option<PathBuf>,

    /// The name the server shows over your rider (the game's fonts' characters, at most 20; default: the Options'
    /// Player Name, which the menu asks for when there is none; "Player" if that is cancelled).
    #[arg(long, value_name = "NAME", requires = "connect")]
    name: Option<String>,

    /// An `avalanche://connect/host:port` link (the launcher passes one the system handed it): the server browser opens
    /// with the server and asks before anything is sent to it; or an `avalanche://event/<code>` link: the game goes to
    /// that Global Event's screen.
    #[arg(long, value_name = "URL", conflicts_with_all = ["classic_front_end", "connect", "launch", "launch_map"])]
    link: Option<String>,

    /// A test option: the server browser's tabs show N generated servers (also `SSX_FAKE_SERVERS=N`).
    #[arg(long, value_name = "N")]
    fake_servers: Option<usize>,

    /// Runs the benchmark: fixed scenes, each played the same way in a window of its own from a fresh profile, with
    /// the other options given here (the display, the rendering, the data); every frame's time recorded and one
    /// report written (JSON and text). Scenes: fe, alps, whitehorn, heli, eddie (DLC), deathzone, night, flight; none
    /// named: all.
    #[arg(
        long,
        value_name = "SCENE",
        num_args = 0..,
        value_delimiter = ',',
        conflicts_with_all = [
            "script", "level_script", "launch", "launch_map", "launch_mode", "autoplay", "follow_prompts", "pad_script",
            "ride_trace", "seconds",
            "rides", "ride_limit", "ride_shots", "ride_win", "connect", "link", "play_movie", "intro_ready_at",
            "open_view", "mod_menu_sample", "mod_dev",
            "fade_shots", "benchmark_scene", "record", "record_map"
        ]
    )]
    benchmark: Option<Vec<String>>,

    /// The benchmark's report (`.json`, the text beside it as `.txt`; default
    /// `<app dir>/Benchmarks/benchmark-<date>.json`).
    #[arg(long, value_name = "FILE", requires = "benchmark")]
    out: Option<PathBuf>,

    /// A benchmark scene's process (the benchmark starts the game with it): the scene to play and where its result
    /// goes.
    #[arg(long, value_name = "SCENE", hide = true, requires = "benchmark_part")]
    benchmark_scene: Option<String>,
    #[arg(long, value_name = "FILE", hide = true, requires = "benchmark_scene")]
    benchmark_part: Option<PathBuf>,
}

/// The exit code of an app folder that cannot be used, as the launcher's (`ssx_assets::app_folder`).
const APP_FOLDER_EXIT: std::num::NonZero<u8> = std::num::NonZero::<u8>::MIN.saturating_add(2);

/// The exit code when the player's files could not be copied before this build touches them ([`backed_up`]): 4.
const BACKUP_EXIT: std::num::NonZero<u8> = std::num::NonZero::<u8>::MIN.saturating_add(3);

/// Another build's profiles and settings copied before this one reads them (`ssx_assets::app_folder::backup`; started
/// by the launcher, it has done so). `false`: they could not be, and the player did not say to go on without
/// (`--without-backup`); the reason is said.
fn backed_up(app: &std::path::Path, without: bool) -> bool {
    use ssx_assets::app_folder::backup::{self, Before};
    match backup::before_start(app) {
        Ok(Before::Made(made)) => {
            ssx_core::println!(
                "your saves and settings (version {}) were copied to {}/{} first",
                made.version(),
                backup::BACKUPS_DIR,
                made.name
            );
            true
        }
        Ok(Before::SameBuild | Before::NoData) => true,
        Err(stopped) => {
            ssx_core::eprintln!("error: your saves and settings could not be copied to a backup first: {stopped}");
            if without && stopped.may_go_on {
                if let Err(e) = backup::without(app) {
                    ssx_core::eprintln!("note: {e}");
                }
                return true;
            }
            ssx_core::eprintln!(
                "the game did not start, and nothing was changed: start the launcher, which asks what to do, or start \
                 the game with --without-backup"
            );
            false
        }
    }
}

fn main() -> AppExit {
    ssx_core::self_check::answer();
    let starter = ssx_assets::launcher_start::Starter::of_this_process();
    let exit = played();
    if ssx_assets::launcher_start::asked() && !starter.runs() {
        open_launcher();
    }
    exit
}

// PORT(choice): the launcher that started the game is still there and shows itself when the game asked for it; a game
// started without one (by its own file, or with its launcher closed since) starts it once it has ended, so the
// launcher finds the game closed and may update it. The console went back to its dashboard.
fn open_launcher() {
    let opened = ssx_assets::launcher_start::launcher()
        .ok_or_else(|| std::io::Error::other("its place is not known"))
        .and_then(|launcher| ssx_assets::launcher_start::open(&launcher));
    if let Err(e) = opened {
        ssx_core::eprintln!("error: the launcher was not opened: {e}");
    }
}

fn played() -> AppExit {
    ssx_core::program_build!();
    let cli = Cli::parse();
    if cli.display.list_displays {
        return game_mode::print_displays();
    }
    // the app folder (the launcher hands its own on, `PROJECT_AVALANCHE_HOME`; started directly the same rule finds
    // it): one that cannot be used is said before anything is read or written, never another folder taken
    match ssx_assets::app_folder::checked() {
        Ok(folder) => {
            folder.ignored.iter().for_each(|note| ssx_core::eprintln!("note: {note}"));
            if !backed_up(&folder.path, cli.without_backup) {
                return AppExit::Error(BACKUP_EXIT);
            }
        }
        Err(e) => {
            ssx_core::eprintln!("error: {e}");
            return AppExit::Error(APP_FOLDER_EXIT);
        }
    }
    if let Some(scenes) = cli.benchmark {
        use ssx_bevy_shell::benchmark::driver;
        let forwarded = driver::forwarded(std::env::args_os().skip(1));
        return match driver::run(driver::DriverArgs { scenes, out: cli.out, forwarded }) {
            Ok((_, true)) => AppExit::Success,
            Ok((report, false)) => {
                ssx_core::eprintln!("benchmark: no scene was measured (the report: {})", report.display());
                AppExit::error()
            }
            Err(e) => {
                ssx_core::eprintln!("benchmark: {e:#}");
                AppExit::error()
            }
        };
    }
    ssx_core::println!("Project Avalanche {}", ssx_core::build::shown());
    match game_args(cli).and_then(game_mode::run) {
        Ok(exit) => exit,
        Err(e) => {
            // the error may quote a package's or a server's text: escaped and bounded
            ssx_core::eprintln!("error: {e:#}");
            AppExit::error()
        }
    }
}

/// The shell's options from the command line.
fn game_args(cli: Cli) -> Result<game_mode::GameArgs> {
    let big_root = match cli.big_root {
        Some(r) => r,
        None => {
            let needs = "the game needs the extracted archive root (--big-root)";
            let track_dir = ssx_bevy_shell::find_default_track().context(needs)?;
            terrain_look::find_big_root(&track_dir).context(needs)?
        }
    };
    let vsync = !cli.render.no_vsync;
    // the launcher's display settings (its `settings.json`), the options over them
    let settings = ssx_assets::setup::app_dir().join("settings.json");
    let window = game_mode::WindowSpec::new(cli.window.as_deref(), &cli.display, vsync, Some(&settings))?;
    let classic_front_end = cli.classic_front_end || std::env::var("SSX_FE_HUB").is_ok_and(|v| v == "off");
    if classic_front_end && cli.open_view.is_some() {
        anyhow::bail!("--open-view opens a screen of the Project Avalanche menu: not with SSX_FE_HUB=off");
    }
    let shot_dir = cli.shot_dir.unwrap_or_else(|| {
        let cwd = std::env::current_dir().unwrap_or_default();
        let found = cwd.ancestors().map(|d| d.join("Game-Data/Converted/screenshots")).find(|p| p.is_dir());
        // (outside the development tree: the app folder, nothing is written to the working directory)
        found.unwrap_or_else(|| ssx_assets::setup::app_dir().join("Screenshots"))
    });
    let record = ssx_bevy_shell::screenshot::record::Recording::from_options(
        cli.record,
        cli.record_fps.unwrap_or(60),
        cli.record_crf.unwrap_or(10),
        cli.record_from.unwrap_or(0.0),
        match cli.record_clock.as_deref() {
            Some("real") => ssx_bevy_shell::screenshot::record::Clock::Real,
            _ => ssx_bevy_shell::screenshot::record::Clock::Fixed,
        },
        cli.record_map,
    )
    .map_err(anyhow::Error::msg)?;
    let benchmark = match (cli.benchmark_scene, cli.benchmark_part) {
        (Some(scene), Some(part)) => Some(ssx_bevy_shell::benchmark::SceneRun::new(&scene, part)?),
        _ => None,
    };
    let link = match &cli.link {
        Some(l) => read_link(l).with_context(|| format!("--link {l:?}"))?,
        None => Link::default(),
    };
    Ok(game_mode::GameArgs {
        benchmark,
        record,
        big_root,
        save: cli.save,
        profile: cli.profile,
        lang: cli.lang,
        range_movies: cli.range_movies,
        menu_focus: cli.menu_focus,
        discord_presence: cli.discord_presence,
        window,
        script: cli.script.unwrap_or_default(),
        movie_cap: cli.movie_cap,
        seconds: cli.seconds,
        rides: cli.rides,
        ride_limits: cli.ride_limit,
        ride_shots: cli.ride_shots,
        level_scripts: cli
            .level_script
            .as_deref()
            .map_or_else(Vec::new, |s| s.split(';').map(str::to_string).collect()),
        shot_dir,
        autoplay: cli.autoplay,
        follow_prompts: cli.follow_prompts,
        pad_script: match cli.pad_script.as_deref() {
            Some(v) => Some(game_mode::PadScript::parse(v).map_err(|e| anyhow::anyhow!("--pad-script: {e}"))?),
            None => None,
        },
        ride_trace: cli.ride_trace,
        ride_win: cli.ride_win,
        debug_hud: cli.debug_hud,
        fade_shots: cli.fade_shots.unwrap_or(0),
        subdivide: cli.render.subdivide,
        no_objects: cli.render.no_objects,
        view_distance: cli.render.view_distance,
        frame_limit: cli.frame_limit,
        perf_overlay: cli.perf_overlay,
        resolution_scale: cli.resolution_scale,
        shadow_quality: cli.render.shadow_quality,
        post_levels: cli.render.post_levels(),
        anisotropic_filtering: cli.render.anisotropic_filtering,
        ui_anti_aliasing: cli.ui_anti_aliasing,
        mods: !cli.no_mods,
        classic_front_end,
        open_view: cli.open_view,
        mod_menu_sample: cli.mod_menu_sample,
        play_movie: cli.play_movie,
        intro_ready_at: cli.intro_ready_at,
        mod_dev: cli.mod_dev,
        dlc_root: cli.dlc_root,
        tuner: cli.tuner,
        tu_root: cli.tu_root,
        event_link: link.event,
        link: link.server,
        fake_servers: match cli.fake_servers {
            Some(n) => Some(n),
            None => match std::env::var("SSX_FAKE_SERVERS") {
                Ok(v) => Some(v.parse().with_context(|| format!("SSX_FAKE_SERVERS={v}"))?),
                Err(_) => None,
            },
        },
        connect: cli.connect.map(|server| game_mode::NetConnect {
            server,
            password_file: cli.password_file,
            name: cli.name,
        }),
        // the network session and the client mods' script host, above the shell (pull request #185)
        net: ssx_bevy_net::hooks(),
        scripts: ssx_bevy_script::hooks(),
        launch: match &cli.launch {
            Some(s) => {
                let (name, at) = s.rsplit_once('@').with_context(|| format!("--launch {s}: UI_DROP@SECONDS"))?;
                Some((name.to_string(), at.parse().with_context(|| format!("--launch {s}"))?))
            }
            None => None,
        },
        launch_map: match &cli.launch_map {
            Some(s) => Some(match s.rsplit_once('@') {
                Some((id, at)) => (id.to_string(), at.parse().with_context(|| format!("--launch-map {s}"))?),
                None => (s.clone(), 0.0),
            }),
            None => None,
        },
        launch_mode: match cli.launch_mode.clone() {
            Some(m) if cli.launch.is_none() && cli.launch_map.is_none() => {
                anyhow::bail!("--launch-mode {m}: needs --launch (freeride) or --launch-map")
            }
            Some(m) if cli.launch.is_some() && m != "freeride" => {
                anyhow::bail!("--launch-mode {m}: a drop's direct launch rides only freeride")
            }
            m => m,
        },
    })
}

/// What `--link` names: a server or a live event.
#[derive(Debug, Default, PartialEq)]
struct Link {
    server: Option<ssx_bevy_shell::browser::ServerAddress>,
    event: Option<LinkCode>,
}

/// A link read strictly (`avalanche://connect/host:port` or `avalanche://event/<code>`, nothing else).
fn read_link(link: &str) -> Result<Link> {
    if link.starts_with(event_links::SCHEME) {
        let event = LinkCode::of_link(link).context("the link's event code is not a whole one")?;
        return Ok(Link { event: Some(event), ..Link::default() });
    }
    let server = ssx_bevy_shell::browser::parse_link(link).map_err(anyhow::Error::msg)?;
    Ok(Link { server: Some(server), ..Link::default() })
}

#[cfg(test)]
mod tests {
    use clap::error::ErrorKind;
    use clap::{CommandFactory, Parser};

    use super::{Cli, LinkCode, read_link};

    /// `--link` is one of the two links whole, or the game does not start.
    #[test]
    fn a_link_names_a_server_or_an_event() {
        let event = read_link("avalanche://event/0123456789abcdef").expect("an event");
        assert_eq!((event.event, event.server), (LinkCode::read("0123456789abcdef"), None));
        let server = read_link("avalanche://connect/127.0.0.1:27450").expect("a server");
        assert!(server.event.is_none() && server.server.is_some());
        for bad in ["", "event/0123456789abcdef", "avalanche://event/", "avalanche://event/0123456789abcdeF"] {
            assert!(read_link(bad).is_err(), "{bad}");
        }
        for bad in ["avalanche://event/0123456789abcdef/", "avalanche://mod/x", "https://projavalanche.com/event/0"] {
            assert!(read_link(bad).is_err(), "{bad}");
        }
    }

    /// `--help` / `-h` are clap's usage with exit code 0, a word that is no option is refused with its name and exit
    /// code 2; `main` parses before anything else, so neither opens a window or touches a folder.
    #[test]
    fn help_is_the_usage_and_an_unknown_word_is_refused() {
        Cli::command().debug_assert();
        for help in ["--help", "-h"] {
            let e = Cli::try_parse_from(["avalanche-game", help]).unwrap_err();
            assert_eq!((e.kind(), e.exit_code()), (ErrorKind::DisplayHelp, 0), "{help}");
            assert!(e.to_string().contains("--big-root <DIR>"), "{help}: {e}");
        }
        let refused: [&[&str]; 4] = [&["--bogus"], &["extra"], &["--save", "s.bin", "--Help"], &["--seconds=3", "-x"]];
        for words in refused {
            let e = Cli::try_parse_from(std::iter::once("avalanche-game").chain(words.iter().copied())).unwrap_err();
            assert_eq!((e.kind(), e.exit_code()), (ErrorKind::UnknownArgument, 2), "{words:?}: {e}");
            let word = words.last().expect("a word");
            assert!(e.to_string().contains(&format!("'{word}'")), "{words:?}: {e}");
        }
    }

    /// The asset viewer's debug views are not the game's: `--shading` (and its alias `--color`) and `--wireframe` are
    /// refused as any other unknown option (`ssx_bevy_shell::DebugViewArgs`, `ssx_bevy_render::debug_views`).
    #[test]
    fn the_viewers_debug_views_are_refused() {
        let refused: [&[&str]; 5] = [
            &["--shading", "height"],
            &["--shading=material"],
            &["--shading", "textured"],
            &["--color", "height"],
            &["--wireframe"],
        ];
        for words in refused {
            let e = Cli::try_parse_from(std::iter::once("avalanche-game").chain(words.iter().copied())).unwrap_err();
            assert_eq!((e.kind(), e.exit_code()), (ErrorKind::UnknownArgument, 2), "{words:?}: {e}");
        }
        let help = Cli::command().render_long_help().to_string();
        assert!(!help.contains("--shading") && !help.contains("--wireframe"), "{help}");
        assert!(help.contains("--subdivide") && help.contains("--no-objects"), "the shared level options stay: {help}");
    }

    /// `--record`'s settings need `--record`; a benchmark records its own frames and takes neither option.
    #[test]
    fn the_record_settings_need_record() {
        for words in [["--record-fps", "30"], ["--record-crf", "0"], ["--record-from", "5"], ["--record-clock", "real"]]
        {
            let e = Cli::try_parse_from(["avalanche-game"].into_iter().chain(words)).unwrap_err();
            assert_eq!(e.kind(), ErrorKind::MissingRequiredArgument, "{words:?}: {e}");
        }
        let ok =
            ["avalanche-game", "--record", "a.mkv", "--record-fps", "30", "--record-from", "12.5", "--seconds", "9"];
        let cli = Cli::try_parse_from(ok).expect("a recording");
        assert_eq!((cli.record_fps, cli.record_from), (Some(30), Some(12.5)));
        let real =
            Cli::try_parse_from(["avalanche-game", "--record", "a.mkv", "--record-clock", "real"]).expect("real");
        assert_eq!(real.record_clock.as_deref(), Some("real"));
        let e = Cli::try_parse_from(["avalanche-game", "--record", "a.mkv", "--record-clock", "wall"]).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::InvalidValue, "{e}");
        assert!(Cli::try_parse_from(["avalanche-game", "--record-map", "m.tsv"]).is_ok(), "a sound pass's rows");
        for other in ["--record", "--record-map"] {
            let e = Cli::try_parse_from(["avalanche-game", "--benchmark", other, "a"]).unwrap_err();
            assert_eq!(e.kind(), ErrorKind::ArgumentConflict, "{other}: {e}");
        }
    }
}
