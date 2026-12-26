use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use bevy::camera::Hdr;
use bevy::prelude::{
    App, ButtonInput, Commands, DetectChangesMut, Entity, FixedUpdate, Has, IntoScheduleConfigs, KeyCode, Msaa, Mut,
    PostUpdate, Query, ResMut, Resource, Update, With, Without, World, info, resource_exists, warn,
};
use bevy::ui::IsDefaultUiCamera;
use ssx_formats::csvdb::Geotag;
use ssx_physics::event::EventResult;
use ssx_ui::game::fe::Launch;
use ssx_ui::game::fe::host::Step;
use ssx_ui::game::fe::pause::GameRequest;
use ssx_ui::game::feed::HudFeed;

use crate::camera::FlyCam;
use crate::ride::{Ride, RideStepSet};
use crate::shell::game_mode::GameUiRes;
use crate::ui;

mod frame;
mod live_ride;
mod online;
mod pause;
mod photo;
mod prompt_player;
mod results;
mod step;

pub use frame::level_frame;
pub use pause::pause_frame;
pub use photo::photo_frame;
pub use results::stats_from_ride;
pub use step::nis_state;
use step::{feed_step, prompt_step};

pub struct LevelOptions {
    pub launch: Launch,
    pub stat_names: std::sync::Arc<std::collections::BTreeMap<u32, String>>,
    pub big_root: PathBuf,
    pub shots: Vec<(f32, PathBuf)>,
    pub stop_after: Option<f32>,
    pub script: String,
    pub shot_dir: PathBuf,
    pub debug_hud: bool,
    pub autoplay: bool,
    pub follow_prompts: bool,
    pub win_after: Option<f32>,
}

pub struct LevelLoad {
    opts: LevelOptions,
    rivals: ssx_ui::game::ride::DropRivals,
    rival_idles: Vec<ssx_physics::session::bots::StartIdle>,
    geotags: Vec<Geotag>,
    script: Vec<(f64, Step)>,
    rival_values: Vec<u32>,
    bot_scores: Vec<u32>,
    tricky_warn: f32,
}

impl LevelLoad {
    pub fn load(opts: LevelOptions, data: &crate::shell::level::LevelData) -> Result<LevelLoad> {
        let def = data
            .ride
            .as_ref()
            .filter(|_| opts.launch.map.is_none())
            .and_then(|r| r.ride().world().events.iter().find(|e| e.key == opts.launch.drop).cloned());
        let mut rivals = ssx_ui::game::ride::drop_rivals(&opts.big_root, def.as_ref());
        let rival_idles = match data.ride.as_ref().map(|r| r.ride()) {
            Some(ride) => {
                let race = ride.session.bots.as_ref().and_then(|b| b.idles.as_deref());
                ssx_ui::game::ride::rival_idles(&opts.big_root, ride.racer_level(), def.as_ref(), &mut rivals, race)
            }
            None => Vec::new(),
        };
        for p in &rivals.problems {
            warn!("level: {p}");
        }
        let geotags = if opts.launch.map.is_some() {
            Vec::new()
        } else {
            match ssx_assets::track_objects::geotags::load_rows(&opts.big_root, &opts.launch.track) {
                Ok(rows) => rows.unwrap_or_default(),
                Err(e) => {
                    warn!("level: the geotags of {} did not load: {e:#}", opts.launch.track);
                    Vec::new()
                }
            }
        };
        let script = ssx_ui::game::fe::host::parse_script(&opts.script).context("the level's script")?;
        let tricky_warn = ssx_ui::game::feed::tricky_warn_ticks(&opts.big_root).context("fe_trickhud")?;
        let rival_values = def.as_ref().map_or_else(Vec::new, |d| d.rivals.iter().map(|r| r.value()).collect());
        let bot_scores = match (def.as_ref(), data.ride.as_ref()) {
            (Some(d), Some(r)) => ssx_ui::game::ride::bot_scores(d, r.ride().session.bots.as_ref()),
            _ => Vec::new(),
        };
        Ok(LevelLoad { opts, rivals, rival_idles, geotags, script, rival_values, bot_scores, tricky_warn })
    }
}

#[cfg(feature = "scripts")]
impl LevelGame {
    pub(crate) fn script_view(&self) -> (&HudFeed, &Launch) {
        (&self.feed, &self.launch)
    }

    pub(crate) fn script_ghost(&self, id: u64) -> Option<(usize, [f32; 3], [f32; 3], bool)> {
        let (k, r, play) = self.ghosts.playback(id)?;
        if !play.playing() {
            return None;
        }
        Some(match play.pose(r) {
            Some(pose) => {
                let air = pose.flags & ssx_formats::ghost::FLAG_IN_AIR != 0;
                (k, pose.trajectory_position, pose.velocity, air)
            }
            None => (k, self.ghosts.idle_position(id)?, [0.0; 3], false),
        })
    }
}

#[derive(Resource)]
pub struct LevelGame {
    launch: Launch,
    badges_seen: usize,
    feed: HudFeed,
    ghosts: ssx_ui::game::ride::RivalGhosts,
    ghosts0: ssx_ui::game::ride::RivalGhosts,
    feed0: HudFeed,
    geotag_rows: Vec<Geotag>,
    fed: u64,
    fed_paused: u64,
    result: Option<EventResult>,
    results_posted: bool,
    up: bool,
    ready_frames: u32,
    spawned: Instant,
    shots: Vec<(f32, PathBuf)>,
    frame_ms: Vec<f64>,
    ui_ms: Vec<f64>,
    next_log: f32,
    script_a_until: Option<f64>,
    script_back_until: Option<f64>,
    script_bumper_until: Option<(KeyCode, f64)>,
    pub(crate) script_inputs: Vec<(String, bool)>,
    requests: Vec<GameRequest>,
    restart_at: Option<RestartSwitches>,
    restarts: u32,
    ui_frames: u32,
    script: Vec<(f64, Step)>,
    clock: f64,
    shot_dir: PathBuf,
    stop_after: Option<f32>,
    stopped: bool,
    ride_seconds: f32,
    save_due: bool,
    results_request: online::ResultsRequest,
    ghost_due: Vec<GhostDue>,
    ghost_kept: Vec<KeptGhost>,
    own_ghost_reload: OwnGhostReload,
    leader_ghost: live_ride::LeaderGhost,
    live_start_due: bool,
    paused: bool,
    sim_hold: Option<ssx_ui::game::sim_hold::SimHold>,
    autoplay: bool,
    popup_since: Option<f64>,
    popup_presses: u32,
    popup_text: Option<String>,
    flags: std::collections::BTreeSet<u32>,
    prompts: Option<prompt_player::PromptPlayer>,
    win_after: Option<f32>,
    rival_values: Vec<u32>,
    bot_scores: Vec<u32>,
    live: bool,
    live_rounds: bool,
}

#[derive(Clone, Copy, Debug)]
struct RestartSwitches {
    asked: u64,
    out_done: bool,
}

impl RestartSwitches {
    fn out_due(&self, updates: u64) -> bool {
        !self.out_done && updates + 1 >= self.asked + frame::RESTART_SWITCH_OUT
    }

    fn in_due(&self, updates: u64) -> bool {
        self.out_done && updates + 1 >= self.asked + frame::RESTART_SWITCH_IN
    }
}

#[derive(Default)]
enum OwnGhostReload {
    #[default]
    None,
    Due(usize),
    FriendDue(i32),
    Loaded(Option<ssx_assets::ghosts::GhostReplay>),
}

pub struct KeptGhost {
    pub drop: u32,
    pub score: u32,
    pub file: Option<ssx_formats::ghost::GhostFile>,
    pub keep: bool,
    pub upload: bool,
    pub live: bool,
    pub new_slot: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct GhostDue {
    drop: u32,
    score: u32,
    keep: bool,
    upload: bool,
    live: Option<String>,
    new_slot: bool,
}

fn header_gamertag(name: &str) -> String {
    let name = name.split('\0').next().unwrap_or_default();
    // PORT(choice): the name is cut at a character boundary at most 0x30 bytes long, so the header holds valid UTF-8;
    // an Xbox gamertag is at most 15 ASCII characters, and the console cuts the bytes.
    let mut end = name.len().min(ssx_formats::ghost::GAMERTAG_MAX - 1);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].to_string()
}

fn header_gear(setup: &ssx_ui::game::fe::setup::GameSetup) -> u16 {
    const HEAD_LAMP: usize = 6;
    const ICE_AXE: usize = 2;
    u16::from(!setup.gear[HEAD_LAMP].is_cleared()) | u16::from(!setup.gear[ICE_AXE].is_cleared()) << 1
}

fn ghost_saves_due<T>(due: &mut Vec<T>, halted: bool, ending: bool) -> Vec<T> {
    if halted || ending { std::mem::take(due) } else { Vec::new() }
}

impl LevelGame {
    #[cfg(any(feature = "net", feature = "scripts"))]
    pub fn holds_ride(&self) -> bool {
        !self.up || self.restart_at.is_some()
    }

    pub fn is_up(&self) -> bool {
        self.up
    }

    pub fn takes_input(&self) -> bool {
        self.up && !self.results_posted
    }

    pub fn results_shown(&self) -> bool {
        self.results_posted
    }

    pub fn result(&self) -> Option<&EventResult> {
        self.result.as_ref()
    }

    pub fn restarts(&self) -> u32 {
        self.restarts
    }

    pub fn test_run_done(&self) -> bool {
        self.shots.is_empty() && (self.script.is_empty() || !self.live)
    }

    #[cfg(feature = "net")]
    pub fn session_results_shown(&mut self, shown: bool) {
        self.results_posted = shown;
    }

    #[cfg(feature = "net")]
    pub fn set_session_hud(&mut self, hud: Option<ssx_ui::game::session_board::SessionHud>) {
        self.feed.session = hud;
    }

    pub fn ghost_pending(&self) -> bool {
        !self.ghost_due.is_empty() || !self.ghost_kept.is_empty()
    }

    pub fn take_save(&mut self) -> bool {
        std::mem::take(&mut self.save_due)
    }

    pub fn take_ghost(&mut self, ride: &Ride, gamertag: &str, leaving: bool) -> Vec<KeptGhost> {
        let mut out = std::mem::take(&mut self.ghost_kept);
        out.extend(self.take_due_ghosts(ride, gamertag, leaving));
        out
    }

    pub fn take_ghost_at_restart(&mut self, ride: &Ride, gamertag: &str) {
        let taken = self.take_due_ghosts(ride, gamertag, true);
        if !taken.is_empty() {
            info!(
                "level: the restart ends the kept run's ghost save's wait (the ghosts module's shutdown): its recording \
                 is kept as it stands"
            );
        }
        self.ghost_kept.extend(taken);
    }

    pub fn own_ghost_reload_due(&self) -> Option<(u32, usize)> {
        match self.own_ghost_reload {
            OwnGhostReload::Due(slot) => Some((self.launch.drop, slot)),
            _ => None,
        }
    }

    pub fn friend_ghost_fetch_due(&self) -> Option<(u32, i32)> {
        match self.own_ghost_reload {
            OwnGhostReload::FriendDue(id) => Some((self.launch.drop, id)),
            _ => None,
        }
    }

    pub fn own_ghost_reloaded(&mut self, replay: Option<ssx_assets::ghosts::GhostReplay>) {
        if matches!(self.own_ghost_reload, OwnGhostReload::Due(_) | OwnGhostReload::FriendDue(_)) {
            self.own_ghost_reload = OwnGhostReload::Loaded(replay);
        }
    }

    fn take_due_ghosts(&mut self, ride: &Ride, gamertag: &str, ending: bool) -> Vec<KeptGhost> {
        let rec = &ride.session.recorder;
        let due = ghost_saves_due(&mut self.ghost_due, rec.halted(), ending);
        if ending && !rec.halted() && !due.is_empty() {
            info!("level: the ghost recorder had not stopped: the kept run's recording is taken as it stands");
        }
        // PORT(choice): an update package of another XEX version than 1.02 / 3.02 names no executable the port has an
        // image of, so its ghosts carry the disc's build 0x6DA1D; the console has only the disc's build and the two
        // updates' (0x6DB6A, 0x6E1B2).
        let build = ride.world().tuning.executable.build_number().unwrap_or(ssx_formats::ghost::RECORDER_BUILD);
        due.into_iter()
            .map(|GhostDue { drop, score, keep, upload, live, new_slot }| {
                let name = live.as_deref().unwrap_or(gamertag);
                let header = ssx_formats::ghost::UserHeader {
                    gamertag: header_gamertag(name),
                    gear_flags: header_gear(&self.launch.setup),
                    score,
                    build,
                };
                let file = rec.recording(header);
                KeptGhost { drop, score, file, keep, upload, live: live.is_some(), new_slot }
            })
            .collect()
    }

    pub fn popup_presses(&self) -> u32 {
        self.popup_presses
    }

    pub fn request(&mut self, r: GameRequest) {
        self.requests.push(r);
    }

    pub fn ui_cpu(&mut self, d: Duration) {
        if self.up {
            self.ui_ms.push(d.as_secs_f64() * 1000.0);
        }
    }

    pub fn summary(&self) -> String {
        let n = self.frame_ms.len();
        let avg = self.frame_ms.iter().sum::<f64>() / n.max(1) as f64;
        let ui = self.ui_ms.iter().sum::<f64>() / self.ui_ms.len().max(1) as f64;
        let result = self.result.as_ref().map_or_else(
            || "no result".to_string(),
            |r| {
                format!(
                    "time {} ms, points {}, place {:?}, medal {:?}, failed {}",
                    r.time_ms,
                    r.points,
                    r.rank.map(|k| k + 1),
                    r.medal,
                    r.failed
                )
            },
        );
        format!(
            "{}: ride {:.1} s, {result}; frame time {avg:.2} ms average over {n} frames, the UI's CPU {ui:.2} ms",
            self.place(),
            self.ride_seconds
        )
    }

    pub fn place(&self) -> String {
        let on = if self.launch.track.is_empty() { "a new track" } else { self.launch.track.as_str() };
        format!("{} on {on}", self.launch.event)
    }
}

pub fn register(app: &mut App) {
    let up = resource_exists::<LevelGame>;
    app.add_systems(FixedUpdate, live_ride::spawner_sync.before(RideStepSet).run_if(up))
        .add_systems(FixedUpdate, live_ride::spawner_apply.after(RideStepSet).run_if(up))
        .add_systems(Update, live_ride::spawner_sync.before(RideStepSet).run_if(up))
        .add_systems(Update, live_ride::spawner_apply.after(RideStepSet).run_if(up))
        .add_systems(PostUpdate, live_ride::streamed_wants.before(crate::ride::bots::RacersDrawSet).run_if(up));
    app.add_systems(FixedUpdate, prompt_step.before(RideStepSet).run_if(up))
        .add_systems(FixedUpdate, feed_step.after(RideStepSet).run_if(up))
        .add_systems(Update, feed_step.after(RideStepSet).before(level_frame).run_if(up))
        .add_systems(Update, camera_type_to_fe.run_if(up))
        .add_systems(PostUpdate, sync_ui_camera.run_if(up));
    crate::shell::level::scoped::<LevelGame>(app);
    crate::shell::level::scoped::<CameraTypeLink>(app);
}

#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct CameraTypeLink {
    pub restore: Option<i32>,
    pub current: Option<i32>,
    pub picked: Option<i32>,
}

fn camera_type_to_fe(link: Option<ResMut<CameraTypeLink>>, mut ui: ResMut<GameUiRes>) {
    let Some(mut link) = link else { return };
    let picked = link.picked.take();
    let Some(t) = link.current else { return };
    let Some(fe) = ui.0.fe.as_mut() else { return };
    if fe.camera_type != Some(t) {
        info!("level: the camera's INT_CameraType is {t}");
        fe.camera_type = Some(t);
    }
    if let Some(p) = picked {
        ssx_ui::game::fe::flow::store_camera_pick(fe, p);
    }
}

pub fn end(world: &mut World) {
    if let Some(mut ui) = world.get_resource_mut::<GameUiRes>() {
        ui.0.bigworld_reset();
    }
    world.resource_scope(|world, mut keys: Mut<ButtonInput<KeyCode>>| {
        if let Some(p) = world.get_resource_mut::<LevelGame>().as_mut().and_then(|l| l.prompts.as_mut()) {
            p.release(keys.bypass_change_detection());
        }
        if world.get_resource::<LevelGame>().is_some_and(|l| l.script_a_until.is_some()) {
            keys.bypass_change_detection().release(KeyCode::Space);
        }
        if world.get_resource::<LevelGame>().is_some_and(|l| l.script_back_until.is_some()) {
            keys.bypass_change_detection().release(KeyCode::KeyC);
        }
    });
}

pub fn start(world: &mut World, load: LevelLoad) {
    let LevelLoad { opts, rivals, rival_idles, geotags, script, rival_values, bot_scores, tricky_warn } = load;
    let event_type =
        world.get_resource::<Ride>().and_then(|r| r.session.event.setup.event_type).map_or(-1, |t| t as i32);
    let event_type = if opts.launch.map.is_some() { opts.launch.event_type as i32 } else { event_type };
    let mut badges_seen = 0;
    let mut flags = std::collections::BTreeSet::new();
    if world.contains_resource::<Ride>() {
        world.resource_scope(|world, mut ride: Mut<Ride>| {
            if let Some(fe) = world.resource_mut::<GameUiRes>().into_inner().0.fe.as_mut() {
                let names = opts.stat_names.clone();
                let link = ssx_ui::game::stats::StatsLink::begin(&mut ride.session.stats, &mut fe.profile, names);
                fe.ride_stats = Some(link);
                ride.session.seed_named_flags(fe.profile.named_flags.iter().copied());
                flags = fe.profile.named_flags.clone();
                info!("level: the flag store: {} permanent named flags from the profile", flags.len());
                badges_seen = ride.session.stats.awards[2].len();
                info!(
                    "level: the stats store: {} persistent stats, {} badges from the profile",
                    ride.session.stats.maps[ssx_physics::stats::PERSISTENT].len(),
                    ride.session.stats.awards[2].len()
                );
            }
            ride.build_scripts_ahead();
        });
    }
    let launched = ssx_ui::game::ride::game_setup(&opts.launch.setup);
    let in_session = world.get_resource::<crate::shell::live::LiveSession>().is_some();
    let handed = match (&opts.launch.setup.presentation, in_session) {
        (Some(p), true) => ssx_ui::game::ride::game_setup(p),
        _ => launched.clone(),
    };
    if let Some(ride) = world.get_resource::<Ride>()
        && launched.character != 0
        && ride.game_setup.as_ref().is_none_or(|g| g.items != handed.items)
    {
        warn!("level: the ride was not handed the launch's game setup (`RideOptions::setup`): the event's loadout");
    }
    let live_rules = world.get_resource::<crate::shell::live::LiveSession>().and_then(|l| l.rules);
    let rivals = match live_rules {
        Some(rules) if !rules.explore_ghosts => {
            info!("level: a network session without the event's explore ghosts: no medal ghosts");
            ssx_ui::game::ride::DropRivals { rider_titles: rivals.rider_titles, ..Default::default() }
        }
        _ => rivals,
    };
    let mut feed = HudFeed::new(&opts.launch.rider, tricky_warn);
    let mut ghosts = ssx_ui::game::ride::RivalGhosts::new(rivals.replays, &rivals.rivals).with_idles(rival_idles);
    feed.explore.rivals = rivals.rivals;
    let mut no_drop_screen = false;
    if let Some(fe) = world.resource_mut::<GameUiRes>().0.fe.as_mut() {
        feed.explore.pictures = fe.career.riders.iter().map(|r| (r.title.clone(), r.icon.clone())).collect();
        // PORT(choice): a launch that passed no Explore drop screen (the hub's, a network session's round, the
        // `--launch` test option) has the game mode's leaderboard list built here as the drop screen builds it
        // (0x82481A50: 0x8247C308 empties it, 0x82481540 the medal ghosts, 0x82480D70 the picked row: the own best of
        // 0x824A7B90 or a friend's ahead of it), and
        // outside a network session the rival panel (0x82480D70: UI 0x90, 0x85, 0x91, which the results' bonus
        // and the race leaderboard's own picture read) in the Explore game mode, whose drop screen writes it
        // (0x82481D10); the console launches an Explore drop only from its drop screen, whose selection built both.
        if fe.explore_list.drop != opts.launch.drop {
            fe.explore_list = ssx_ui::game::fe::explore::ExploreList::build(&fe.profile, opts.launch.drop);
            no_drop_screen = fe.game_mode == 0;
        }
    }
    if no_drop_screen && !in_session {
        let drop = opts.launch.drop;
        world
            .resource_mut::<GameUiRes>()
            .0
            .fe_call(|fe, env| ssx_ui::game::fe::globe::write_rival_panel(fe, env, drop));
    }
    feed.rider_titles = rivals.rider_titles;
    let board = world.get_resource::<Ride>().and_then(|r| r.map.as_ref()?.mode.as_ref()).and_then(|m| {
        (m.gamemode.is_some() && m.rules.rivals() != ssx_content::gamemode::Rivals::None)
            .then(|| m.rules.board_values())
    });
    if let Some(values) = board {
        let rows = ssx_ui::game::ride::target_rows(&values);
        info!("level: the map's gamemode's board {values:?} as the HUD's rows");
        feed.explore.rivals = rows.clone();
        ghosts = ghosts.with_targets(rows);
    }
    let nis = world.get_resource::<Ride>().is_some_and(|r| ssx_ui::game::feed::nis_is_active(&r.state, &r.session));
    let free_ride =
        opts.launch.free_ride || world.get_resource::<Ride>().is_some_and(|r| r.session.event.setup.free_ride);
    world.resource_mut::<GameUiRes>().set_drop(opts.launch.drop, event_type, free_ride, nis);
    if world.contains_resource::<Ride>() {
        world.resource_scope(|world, mut ui: Mut<GameUiRes>| {
            let ride = world.resource::<Ride>();
            feed.score_manager_feed(&mut ui.0, &ride.state, &ride.session);
        });
    }
    world.resource_mut::<GameUiRes>().fe_call(|fe, _| ssx_ui::game::fe::flow::simulation_begins(fe));
    live_ride::ghost_list_emptied(&mut world.resource_mut::<GameUiRes>().0);
    world.resource_mut::<GameUiRes>().0.live_simulation_begin();
    let saved = world.resource::<GameUiRes>().0.fe.as_ref().map_or(-1, |f| f.profile.camera_type());
    info!("level: the profile's camera type (CTYP) {saved}");
    world.insert_resource(CameraTypeLink::default());
    if let Some(mut ride) = world.get_resource_mut::<Ride>() {
        ride.hold = true;
    }
    let cams: Vec<Entity> = world.query_filtered::<Entity, With<FlyCam>>().iter(world).collect();
    match cams.first() {
        Some(&c) => _ = world.entity_mut(c).insert((ui::UiCamera, IsDefaultUiCamera)),
        None => warn!("level: no 3-D camera for the HUD"),
    }
    if opts.debug_hud {
        info!("level: the viewer's debug text is on (--debug-hud)");
    }
    let live_rules = world.get_resource::<crate::shell::live::LiveSession>().and_then(|l| l.rules);
    let live = live_rules.is_some();
    let live_rounds = live_rules.is_some_and(|r| r.rounds);
    if live {
        info!("level: a network session's level (the pause, the popups and the results as multiplayer has them)");
    }
    world.insert_resource(LevelGame {
        live,
        live_rounds,
        launch: opts.launch,
        badges_seen,
        feed0: feed.clone(),
        feed,
        ghosts0: ghosts.clone(),
        ghosts,
        geotag_rows: geotags,
        fed: 0,
        fed_paused: 0,
        result: None,
        results_posted: false,
        up: false,
        ready_frames: 0,
        spawned: Instant::now(),
        shots: opts.shots,
        frame_ms: Vec::new(),
        ui_ms: Vec::new(),
        next_log: 10.0,
        script_a_until: None,
        script_back_until: None,
        script_bumper_until: None,
        script_inputs: Vec::new(),
        requests: Vec::new(),
        restart_at: None,
        restarts: 0,
        ui_frames: 0,
        script,
        clock: 0.0,
        shot_dir: opts.shot_dir,
        stop_after: opts.stop_after,
        stopped: false,
        ride_seconds: 0.0,
        save_due: false,
        results_request: online::ResultsRequest::default(),
        ghost_due: Vec::new(),
        ghost_kept: Vec::new(),
        own_ghost_reload: OwnGhostReload::None,
        leader_ghost: live_ride::LeaderGhost::default(),
        live_start_due: false,
        paused: false,
        sim_hold: None,
        autoplay: opts.autoplay,
        popup_since: None,
        popup_presses: 0,
        popup_text: None,
        flags,
        prompts: opts.follow_prompts.then(prompt_player::PromptPlayer::default),
        win_after: opts.win_after,
        rival_values,
        bot_scores,
    });
}

type SceneCamera<'a> = (Has<Hdr>, &'a Msaa);
type UiCameraSettings<'a> = (Entity, Has<Hdr>, &'a mut Msaa);

fn sync_ui_camera(
    mut commands: Commands,
    scene: Query<SceneCamera, With<FlyCam>>,
    mut ui_cams: Query<UiCameraSettings, (With<ui::UiCamera>, Without<FlyCam>)>,
) {
    let Some((hdr, msaa)) = scene.iter().next() else { return };
    for (e, ui_hdr, mut ui_msaa) in &mut ui_cams {
        if *ui_msaa != *msaa {
            *ui_msaa = *msaa;
        }
        match (hdr, ui_hdr) {
            (true, false) => _ = commands.entity(e).insert(Hdr),
            (false, true) => _ = commands.entity(e).remove::<Hdr>(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod ghost_tests {
    use super::ghost_saves_due;

    #[test]
    fn a_kept_ghosts_wait_ends_at_the_halt_the_exit_or_a_restart() {
        let mut due = vec![(0xA1, 500)];
        assert!(ghost_saves_due(&mut due, false, false).is_empty());
        assert_eq!(due, vec![(0xA1, 500)]);
        due.push((0xA1, 700));
        assert_eq!(ghost_saves_due(&mut due, true, false), vec![(0xA1, 500), (0xA1, 700)]);
        assert!(due.is_empty());
        let mut due = vec![(0xB2, 9)];
        assert_eq!(ghost_saves_due(&mut due, false, true), vec![(0xB2, 9)]);
        assert!(ghost_saves_due(&mut due, true, true).is_empty());
    }
}

#[cfg(test)]
mod restart_tests {
    use super::RestartSwitches;

    #[test]
    fn a_restart_switches_out_after_the_last_step_and_back_in_two_iterations_later() {
        let mut r = RestartSwitches { asked: 10, out_done: false };
        assert!(!r.out_due(10) && !r.in_due(10), "the last BE step (11) is still to run");
        assert!(r.out_due(11) && !r.in_due(11));
        r.out_done = true;
        assert!(!r.out_due(11), "once");
        assert!(!r.in_due(12), "the loading state's step (13) is still to run");
        assert!(r.in_due(13));
        let r = RestartSwitches { asked: 10, out_done: false };
        assert!(r.out_due(13));
        assert!(RestartSwitches { out_done: true, ..r }.in_due(13));
    }
}
