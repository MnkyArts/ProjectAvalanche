use std::path::Path;

use anyhow::Result;
use bevy::camera::visibility::DynamicSkinnedMeshBounds;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::prelude::{
    App, Assets, Camera, ChildOf, Commands, Entity, FixedUpdate, GlobalTransform, Handle, Image, IntoScheduleConfigs,
    Mat4, Mesh, Mesh3d, MeshMaterial3d, Name, PostUpdate, Quat, Query, Res, ResMut, Resource, Time, Transform, Update,
    Vec3, Vec4, Visibility, With, World, info, resource_exists, warn,
};
use bevy::render::storage::ShaderBuffer;
use ssx_assets::anim_db::AssetDb;
use ssx_assets::content::characters::budget::RiderLooks;
use ssx_assets::content::characters::dress::LookChoice;
use ssx_assets::ghosts::{GhostAnimation, GhostRig, load_bot_model};
use ssx_content::{ContentId, Kind};
use ssx_physics::session::bots::{
    Bot, BotRace, FADE_STEP_S, RACER_POOL, RACER_SPHERE_RADIUS, RacerAlphaInputs, RacersView, racer_alpha,
};

use crate::render::lighting::GameLighting;
use crate::render::lighting::game::GameLightAssets;
use crate::render::objects::foreground::ForegroundMaterial;
use crate::render::objects::material::ObjectMaterial;
use crate::render::objects::{LoadedPart, MaterialHandle, part_from_mesh};
use crate::render::ribbons::Ribbons;
use crate::render::warm_up;
use crate::rider::anim::{JointRecord, world_records};
use crate::rider::ghosts::{GhostFrame, GhostMaterial, Hologram};
use crate::rider::material::{CharacterMaterial, RacerFrame};

struct BotPart {
    label: String,
    part: LoadedPart,
    palette: Vec<usize>,
    inverse_binds: Vec<Mat4>,
}

pub(super) struct LoadedBot {
    name: &'static str,
    rig: GhostRig,
    anim: GhostAnimation,
    lods: Vec<Vec<BotPart>>,
    thresholds: Vec<f32>,
    model_box: (Vec3, Vec3),
    bound_joints: Vec<usize>,
    lamps: Vec<Vec<BotLamp>>,
    gear_flags: u16,
    axes: Vec<(usize, usize, usize)>,
    racer_type: u32,
    hologram: Option<Hologram>,
    tint: u32,
    board: Option<LoadedPart>,
}

#[derive(Resource)]
pub struct PendingBots {
    bots: Vec<Option<LoadedBot>>,
    board: Option<LoadedPart>,
    floats: Vec<String>,
    riders: RiderLooks,
    vault_track: Option<String>,
    keys: Option<std::sync::Arc<Vec<crate::render::objects::keys::KeyedPart>>>,
}

#[derive(Clone, Debug)]
struct BotLamp {
    joint: usize,
    local: JointRecord,
    light: ssx_assets::track_lights::SceneLight,
}

pub(super) struct BotVisual {
    name: &'static str,
    lamps: Vec<Vec<BotLamp>>,
    gear_flags: u16,
    lamp_on: bool,
    lods: Vec<Entity>,
    thresholds: Vec<f32>,
    model_box: (Vec3, Vec3),
    bound_joints: Vec<usize>,
    lod: Option<usize>,
    wipeout_clips: Vec<String>,
    rig: GhostRig,
    anim: GhostAnimation,
    root: Entity,
    nodes: Vec<Entity>,
    board: Option<Entity>,
    axes: Vec<(usize, usize, usize)>,
    snapshots: [Option<snapshot::RacerSnapshot>; 2],
    drawn: Vec<JointRecord>,
    trigger_step: Option<u64>,
    frame: Option<RacerFrame>,
    ghost: Option<GhostFrame>,
    racer_type: u32,
    tint: u32,
    fade: HoloFade,
    holo: Vec4,
    alpha: f32,
    trail: trail::RacerTrail,
}

#[derive(Clone, Copy, Debug, Default)]
struct HoloFade {
    on_screen: bool,
    off_screen_s: f32,
    updates: u32,
    alpha: f32,
}

impl HoloFade {
    fn activated(on_screen: bool) -> Self {
        Self { on_screen, ..Self::default() }
    }

    fn screen(&mut self, visible: bool, dt_s: f32) {
        if !visible {
            self.off_screen_s = if self.on_screen { 0.0 } else { self.off_screen_s + dt_s };
        }
        self.on_screen = visible;
    }

    fn update(
        &mut self,
        racer_type: u32,
        fade: f32,
        d2: f32,
        outnumbered: bool,
        mut random: impl FnMut(f32) -> f32,
    ) -> Vec4 {
        let t = ((d2 - 4.0) / 12.0).clamp(0.0, 1.0);
        let x = 1.0 - (3.0 - 2.0 * t) * t * t;
        if racer_type == HOLOGRAM_RACER_TYPE {
            self.alpha = fade * ((d2 - 0.6) / 0.9).clamp(0.0, 1.0);
            return Vec4::new(x, random(0.7 * x), 0.0, 0.0);
        }
        let mut fade = fade;
        let far =
            if self.on_screen { (d2 > 9025.0).then(|| (d2 - 9025.0) / 975.0) } else { Some(self.off_screen_s * 0.5) };
        if let Some(f) = far.filter(|_| outnumbered) {
            fade = fade.min(1.0 - f.clamp(0.0, 1.0));
        }
        self.alpha = fade;
        let y = (1.0 - fade).max(random(0.7 * x));
        Vec4::new(x, y, 0.0, 0.0)
    }
}

// PORT(choice): the aspect of the port's game camera's projection (the window's); the console's camera view took the
// display mode's, 1280 / 720 widescreen or 960 / 720 (0x82EE83F0 → 0x82EEA5C0 → 0x82EE9B58), the only shapes it drew.
pub(crate) fn racers_view(camera: &Camera, at: &GlobalTransform) -> RacersView {
    let clip = camera.clip_from_view();
    let aspect = if clip.x_axis.x.abs() > 0.0 { clip.y_axis.y.abs() / clip.x_axis.x.abs() } else { 1.0 };
    RacersView::of_camera(at.translation(), at.forward().into(), at.up().into(), aspect)
}

impl BotVisual {
    fn fade_update(
        &mut self,
        updates: u32,
        fade: f32,
        visible: bool,
        d2: f32,
        racers: usize,
        rng: &mut dyn ssx_assets::career::random::GameRandom,
    ) {
        if updates == 0 || updates <= self.fade.updates {
            self.fade = HoloFade::activated(visible);
            if updates == 0 {
                return;
            }
        }
        self.fade.updates = updates;
        self.fade.screen(visible, FADE_STEP_S);
        self.holo = self.fade.update(self.racer_type, fade, d2, racers > RACER_POOL, |max| rng.range_f(0.0, max));
    }
}

impl BotVisual {
    fn racer_alpha(&self, b: &Bot, race: &BotRace, inputs: RacerAlphaInputs, in_nis: bool) -> f32 {
        let fade = if matches!(self.racer_type, 0 | 2) { self.fade.alpha } else { 1.0 };
        let clock_ms = b.entry.map_or(0, |e| e.race_clock_ms);
        racer_alpha(self.racer_type, fade, race.ready_gate, inputs, in_nis, clock_ms)
    }
}

fn alpha_inputs(ride: &crate::ride::Ride, race: &BotRace) -> RacerAlphaInputs {
    let intro = ride.state.start.as_ref().and_then(|l| l.intro.as_ref());
    RacerAlphaInputs {
        world_render_disabled: ride.world_hidden,
        outro_active: intro.is_some_and(|i| i.outro_active()),
        explore: race.explore_mode,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FadeClock {
    steps: u64,
    paused: u64,
}

impl FadeClock {
    fn advance(&mut self, steps: u64, paused: u64) -> u64 {
        let new = if steps >= self.steps { steps - self.steps } else { steps };
        let new = new + paused.saturating_sub(self.paused);
        *self = FadeClock { steps, paused };
        new
    }
}

// PORT(choice): no update while the port holds its ride before the level is up (the port loads asynchronously and
// takes the ride's first step when its level is there); the console's `FSGameSimulationBE_Step` 0x823D2DF0 runs the
// fades from its level-start branch too (+0x21 = 1, 0x823D2F70), which polls the game mode's ready query (0x8239A550 →
// slot +0x30: 0x8247E0F8 in modes 0, 1 and 2, words 0x82024738 / 0x82028828 / 0x8202CFB0; 0x82420D18 in the Global
// Event mode 3, word 0x8201E868, true once +0x3F8 is set; whose readiness spawns the racers: `Racers_SpawnEntities`
// 0x82503940) at the simulation's rate for as long as the console's loading takes.
fn fade_step(
    ride: Option<Res<crate::ride::Ride>>,
    paused: Option<Res<crate::ride::PausedFrames>>,
    bots: Option<ResMut<Bots>>,
    cameras: Query<(&Camera, &GlobalTransform), crate::model_view::GameCamera3d>,
) {
    let (Some(ride), Some(mut bots)) = (ride, bots) else { return };
    let Some(race) = ride.session.bots.as_ref() else { return };
    let phases = bots.faded.advance(ride.steps, paused.map_or(0, |p| p.0));
    let Some(view) = cameras.iter().find(|(c, _)| c.is_active).map(|(c, t)| racers_view(c, t)) else { return };
    let racers = race.bots.len() + bots.live.drawn() + bots.streamed.drawn();
    let Bots { list, rng, live, streamed, .. } = &mut *bots;
    for phase in 0..phases {
        let behind = u32::try_from(phases - 1 - phase).unwrap_or(u32::MAX);
        if let Some(sp) = race.spawner.as_ref() {
            streamed.fade_step_streamed(sp, (ride.state.traj, &view, behind), racers, rng);
        }
        for (k, v) in list.iter_mut().enumerate() {
            let (Some(v), Some((_, b))) = (v.as_mut(), race.request_racer(k)) else { continue };
            let Some(e) = b.entry.filter(|_| matches!(v.racer_type, 0 | 2)) else { continue };
            let Some(updates) = e.updates.checked_sub(behind) else { continue };
            let at = b.position;
            let visible = view.sees(at, RACER_SPHERE_RADIUS);
            v.fade_update(updates, e.fade, visible, b.position.distance_squared(ride.state.traj), racers, rng);
        }
        live.fade_step(ride.state.traj, &view, racers, rng);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct RibbonClock {
    run: Option<u32>,
    steps: u64,
    paused: u64,
    flags: [bool; 3],
}

fn ribbon_step(
    ride: Option<Res<crate::ride::Ride>>,
    paused: Option<Res<crate::ride::PausedFrames>>,
    bots: Option<ResMut<Bots>>,
) {
    let (Some(ride), Some(mut bots)) = (ride, bots) else { return };
    let Some(race) = ride.session.bots.as_ref() else { return };
    let paused = paused.map_or(0, |p| p.0);
    let Bots { list, points, ribbons, .. } = &mut *bots;
    if ribbons.run != Some(ride.run()) {
        for v in list.iter_mut().flatten() {
            v.trail = trail::RacerTrail::default();
        }
        *ribbons = RibbonClock { run: Some(ride.run()), steps: 0, paused, flags: [false; 3] };
    }
    let steps = ride.steps.saturating_sub(ribbons.steps);
    let phases = steps + paused.saturating_sub(ribbons.paused);
    (ribbons.steps, ribbons.paused) = (ride.steps, paused);
    if phases == 0 {
        return;
    }
    let ghost = ride.state.start.as_ref().and_then(|l| l.intro.as_ref()).and_then(|i| i.ghost()).is_some();
    let inputs = alpha_inputs(&ride, race);
    let laying = trail::TrailStep {
        race,
        inputs,
        ghost,
        steps,
        ride_steps: ride.steps,
        flags: ribbons.flags,
        collision: &ride.world().collision,
    };
    // PORT(choice): only the session's racers (bots, explore rivals, the own ghost) carry a ribbon, the live racers (a
    // network session's riders, `live`) none: the console hides a networked record's ribbon in its type-2 branch
    // (`Racers_UpdateFade` 0x82501BA0 ANDs its flag r25 with the record's remote bit clear at 0x825020C0, and
    // `Racer_SetTint` 0x824FD6A0 hands r25 on as the ribbon's visibility) and has no live racers of the port's kind.
    for (k, v) in list.iter_mut().enumerate() {
        let Some(v) = v.as_mut() else { continue };
        trail::step(v, k, points.get(k).copied().flatten(), &laying);
    }
    ribbons.flags = ride.session.objectives.as_ref().map_or([false; 3], |o| o.runner.events.flags);
}

fn ribbon_draws(
    ride: Option<Res<crate::ride::Ride>>,
    bots: Option<Res<Bots>>,
    draws: Option<ResMut<crate::render::ribbons::RibbonDraws>>,
) {
    let (Some(ride), Some(bots), Some(mut draws)) = (ride, bots, draws) else { return };
    let lag = (ride.steps as f32 / ssx_physics::SIM_HZ - ride.render_time).max(0.0);
    let t = 1.0 - (lag * ssx_physics::SIM_HZ).clamp(0.0, 1.0);
    draws.racers.resize_with(bots.list.len(), || None);
    for (k, (slot, v)) in draws.racers.iter_mut().zip(&bots.list).enumerate() {
        let Some(v) = v.as_ref() else {
            *slot = None;
            continue;
        };
        let mut d = slot.take().unwrap_or_default();
        trail::draw(v, t, bots.trajectories.get(k).copied().flatten(), &mut d);
        *slot = Some(d);
    }
}

#[derive(Resource)]
pub struct Bots {
    list: Vec<Option<BotVisual>>,
    pub boards: Vec<Option<JointRecord>>,
    points: Vec<Option<JointRecord>>,
    pub trajectories: Vec<Option<JointRecord>>,
    snapped: Option<snapshot::SnapClock>,
    nis_db: Option<(String, std::sync::Arc<AssetDb>)>,
    floats: Vec<String>,
    rng: ssx_assets::career::random::GlobalRandom,
    faded: FadeClock,
    ribbons: RibbonClock,
    board_mesh: Option<(Handle<Mesh>, Handle<CharacterMaterial>)>,
    pub live: live::LiveVisuals,
    pub streamed: live::LiveVisuals,
    vault_track: Option<String>,
}

#[derive(Resource)]
struct BotCam(usize, Vec3);

fn follow_bot(
    cam: Res<BotCam>,
    bots: Option<Res<Bots>>,
    mode: Option<Res<crate::camera::CameraMode>>,
    mut cameras: Query<&mut Transform, With<crate::camera::FlyCam>>,
) {
    let (Some(bots), Some(mode)) = (bots, mode) else { return };
    let Some(Some(at)) = bots.trajectories.get(cam.0) else { return };
    if *mode != crate::camera::CameraMode::Fly {
        return;
    }
    let target = at.p + Vec3::Y;
    for mut t in &mut cameras {
        *t = Transform::from_translation(target + cam.1).looking_at(target, Vec3::Y);
    }
}

pub type Loaded = PendingBots;

impl PendingBots {
    pub fn queue_images(&mut self, uploads: &mut crate::render::uploads::LevelUploads, images: &mut Assets<Image>) {
        for bot in self.bots.iter_mut().flatten() {
            for p in bot.lods.iter_mut().flatten() {
                p.part.queue_images(uploads, images);
            }
            if let Some(b) = bot.board.as_mut() {
                b.queue_images(uploads, images);
            }
        }
        if let Some(b) = self.board.as_mut() {
            b.queue_images(uploads, images);
        }
    }
}

#[derive(bevy::ecs::schedule::SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RacersDrawSet;

mod draw;
mod keys;
pub mod live;
mod snapshot;
mod trail;

use draw::{FrameFacts, RacerDraw};

pub fn register(app: &mut App) {
    app.add_systems(crate::shell::level::LevelStartup, spawn.run_if(resource_exists::<PendingBots>))
        .add_systems(crate::shell::level::LevelStartup, warm_keys.run_if(resource_exists::<PendingBots>))
        .add_systems(
            PostUpdate,
            (live::spawn_live.run_if(resource_exists::<Bots>).run_if(resource_exists::<GameLightAssets>), update)
                .chain()
                .in_set(RacersDrawSet)
                .before(bevy::transform::TransformSystems::Propagate)
                .before(crate::render::lighting::local::DynamicLightsUpload),
        )
        .add_systems(
            FixedUpdate,
            (fade_step, ribbon_step.run_if(resource_exists::<Ribbons>), snapshot::snapshot)
                .chain()
                .after(crate::ride::RideStepSet)
                .run_if(resource_exists::<Bots>),
        )
        .add_systems(
            Update,
            (fade_step, ribbon_step.run_if(resource_exists::<Ribbons>), snapshot::snapshot)
                .chain()
                .after(crate::ride::RideStepSet)
                .run_if(resource_exists::<Bots>),
        )
        .add_systems(
            PostUpdate,
            ribbon_draws
                .in_set(RacersDrawSet)
                .after(update)
                .before(bevy::transform::TransformSystems::Propagate)
                .run_if(resource_exists::<Ribbons>),
        )
        .add_systems(
            PostUpdate,
            follow_bot
                .after(update)
                .before(bevy::transform::TransformSystems::Propagate)
                .run_if(resource_exists::<BotCam>),
        );
    crate::shell::level::scoped::<PendingBots>(app);
    crate::shell::level::scoped::<BotCam>(app);
    crate::shell::level::scoped::<Bots>(app);
    crate::render::ribbons::register(app);
}

pub fn insert(world: &mut World, loaded: Loaded) {
    let lamps: u32 = loaded.bots.iter().flatten().map(|b| b.lamps.iter().map(Vec::len).max().unwrap_or(0) as u32).sum();
    if let Some(mut reserve) = world.get_resource_mut::<crate::render::lighting::local::DynamicLightReserve>() {
        reserve.0 += lamps;
    }
    world.insert_resource(loaded);
    if let Some((k, offset)) = world.get_resource::<crate::viewer_controls::ViewerCamera>().and_then(|v| v.bot) {
        world.insert_resource(BotCam(k, offset));
    }
}

pub fn load_level(
    big_root: Option<&Path>,
    track: &str,
    ride: &crate::ride::Ride,
    riders: Option<&RiderLooks>,
) -> Option<Loaded> {
    let root = big_root?;
    let race = ride.session.bots.as_ref()?;
    let mut loaded = loaded_racers(root, Some(track), race, riders)?;
    if ride.live.is_some() {
        loaded.keys = Some(keys::racer_keys(root, Some(track), &loaded.riders));
    }
    Some(loaded)
}

pub fn load_map_level(
    big_root: &Path,
    vault_track: Option<&str>,
    ride: &crate::ride::Ride,
    riders: Option<&RiderLooks>,
) -> Option<Loaded> {
    let race = ride.session.bots.as_ref()?;
    loaded_racers(big_root, vault_track, race, riders)
}

fn loaded_racers(
    root: &Path,
    track: Option<&str>,
    race: &ssx_physics::session::bots::BotRace,
    riders: Option<&RiderLooks>,
) -> Option<Loaded> {
    let requests: Vec<_> = (race.requests().into_iter().enumerate())
        .map(|(k, r)| (r, race.request_racer(k).map_or(0, |(_, b)| b.replay.header.gear_flags)))
        .collect();
    let loaded = match load(root, track, &requests, riders) {
        Ok(l) => l,
        Err(e) => {
            warn!("bots unavailable: {e:#}");
            return None;
        }
    };
    for (k, b) in loaded.bots.iter().enumerate() {
        let Some(b) = b else { continue };
        let parts: Vec<usize> = b.lods.iter().map(Vec::len).collect();
        let nodes = b.lamps.iter().map(Vec::len).max().unwrap_or(0);
        for l in b.lamps.first().into_iter().flatten() {
            info!("bots: {} head lamp node on joint {}: {:?}", b.name, l.joint, l.light);
        }
        let start = race.request_racer(k).and_then(|(_, r)| r.idle.as_ref()).map(|i| i.frame().0);
        info!(
            "bots: {} (parts per LOD {parts:?}, head lamp nodes {nodes}, gear flags {:#x}, start {start:?})",
            b.name, b.gear_flags
        );
    }
    Some(loaded)
}

fn load(
    root: &Path,
    track: Option<&str>,
    requests: &[(ssx_physics::session::bots::BotRequest, u16)],
    riders: Option<&RiderLooks>,
) -> Result<PendingBots> {
    let floats = ssx_assets::rig_anim::float_dofs(root)?;
    let db = AssetDb::load(root, &[ssx_assets::rig_anim::RIG_BUNDLE])?;
    let characters: Vec<_> = requests.iter().filter(|(r, _)| r.racer_type != HOLOGRAM_RACER_TYPE).collect();
    let names: Vec<&'static str> =
        characters.iter().map(|(r, _)| ssx_physics::session::bots::character_name(r.character)).collect();
    let ids: Vec<ContentId> =
        names.iter().filter_map(|n| ContentId::new(ssx_content::BASE_NAMESPACE, Kind::Character, n).ok()).collect();
    let content = ssx_assets::content::GameContent::of(root);
    let before = riders.cloned().unwrap_or_default();
    let (riders, looks) = if ids.len() == names.len() {
        content.more_rider_looks(&before, &ids)
    } else {
        (before, vec![LookChoice::Disc; names.len()])
    };
    let mut characters = names.into_iter().zip(looks);
    let jobs: Vec<_> = requests
        .iter()
        .map(|(r, gear_flags)| (r, *gear_flags, (r.racer_type != HOLOGRAM_RACER_TYPE).then(|| characters.next())))
        .collect();
    let src = RacerSources { root, track, db: &db, floats: &floats };
    let built = crate::load_pool::ordered("bots", &jobs, |(r, gear_flags, look)| match look {
        None => load_hologram_racer(&src, *gear_flags, r.tint),
        Some(look) => {
            let Some((name, look)) = look else { anyhow::bail!("a racer's look") };
            let mut bot = load_racer_as(&src, name, *gear_flags, r.racer_type, look, None)?;
            bot.tint = r.tint;
            Ok(bot)
        }
    });
    let what = |k: usize| match requests.get(k) {
        Some((r, _)) if r.racer_type == HOLOGRAM_RACER_TYPE => "a hologram racer".to_string(),
        Some((r, _)) => ssx_physics::session::bots::character_name(r.character).to_string(),
        None => String::new(),
    };
    let bots = kept_visuals(built, what);
    let board = crate::rider::visual::load_board(root, track).ok().map(crate::rider::visual::LoadedBoard::into_part);
    Ok(PendingBots { bots, board, floats, riders, vault_track: track.map(str::to_string), keys: None })
}

// PORT(choice): a racer whose model does not load (a package's rival on a map, a mod's character) is not drawn and the
// reason is logged; the other racers are drawn and its replay races and ranks as before (the race does not read the
// visuals). The console's racers are the disc's, whose models always load.
fn kept_visuals<T>(built: Vec<Result<T>>, what: impl Fn(usize) -> String) -> Vec<Option<T>> {
    let kept = built.into_iter().enumerate().map(|(k, b)| match b {
        Ok(b) => Some(b),
        Err(e) => {
            let name = what(k);
            warn!("bots: racer {k} ({name}) is not drawn: {e:#}");
            None
        }
    });
    kept.collect()
}

pub fn load_live_only(big_root: &Path, vault_track: Option<&str>, riders: Option<&RiderLooks>) -> Option<Loaded> {
    let floats = match ssx_assets::rig_anim::float_dofs(big_root) {
        Ok(f) => f,
        Err(e) => {
            warn!("live racers unavailable: {e:#}");
            return None;
        }
    };
    let board = match crate::rider::visual::load_board(big_root, vault_track) {
        Ok(b) => Some(b.into_part()),
        Err(e) => {
            warn!("live racers: the board is not drawn: {e:#}");
            None
        }
    };
    info!("live racers: none loaded yet, their models from {}", vault_track.unwrap_or("ge_attribdb"));
    let riders = riders.cloned().unwrap_or_default();
    let keys = Some(keys::racer_keys(big_root, vault_track, &riders));
    Some(PendingBots { bots: Vec::new(), board, floats, riders, vault_track: vault_track.map(str::to_string), keys })
}

#[derive(Clone, Copy)]
pub(super) struct RacerSources<'a> {
    pub root: &'a Path,
    pub track: Option<&'a str>,
    pub db: &'a AssetDb,
    pub floats: &'a [String],
}

struct RacerPart {
    label: String,
    mesh: ssx_content::model::Mesh,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
    palette: Vec<usize>,
    inverse_binds: Vec<Mat4>,
    material: ssx_content::material::MaterialDef,
}

const HOLOGRAM_RACER_TYPE: u32 = 0;

fn load_hologram_racer(src: &RacerSources, gear_flags: u16, tint: u32) -> Result<LoadedBot> {
    let RacerSources { root, track, db, floats } = *src;
    let hologram = Hologram::load(root, track)?;
    for p in &hologram.model.problems {
        info!("hologram racer model: {p}");
    }
    let (anim, problems) = GhostAnimation::new(root, db, &hologram.info.ghost, floats)?;
    for p in problems {
        info!("hologram racer animation: {p}");
    }
    let model_box = crate::render::objects::model_box(hologram.model.parts().iter().filter_map(|p| p.mesh.bounds));
    let bound_joints =
        bound_joints(hologram.model.lod_parts.iter().flatten().flat_map(|p| &p.skin.palette).map(|j| j.node));
    info!("hologram racer: LODs {:?} at {:?}", hologram.model.lods, hologram.model.lod_thresholds);
    Ok(LoadedBot {
        name: "ghost",
        rig: hologram.info.ghost.clone(),
        anim,
        lods: Vec::new(),
        thresholds: hologram.model.lod_thresholds.clone(),
        model_box,
        bound_joints,
        lamps: Vec::new(),
        gear_flags,
        axes: hologram.info.axes.clone(),
        racer_type: HOLOGRAM_RACER_TYPE,
        hologram: Some(hologram),
        tint,
        board: None,
    })
}

fn bound_joints(nodes: impl IntoIterator<Item = usize>) -> Vec<usize> {
    let mut joints: Vec<usize> = nodes.into_iter().collect();
    joints.sort_unstable();
    joints.dedup();
    joints
}

pub(super) fn load_racer_as(
    src: &RacerSources,
    name: &'static str,
    gear_flags: u16,
    racer_type: u32,
    look: &LookChoice,
    added: Option<&ContentId>,
) -> Result<LoadedBot> {
    let RacerSources { root, track, db, floats } = *src;
    let model = load_bot_model(root, track, name)?;
    for p in &model.problems {
        info!("bot {name} model: {p}");
    }
    let board = match &model.board {
        Some(b) => match crate::rider::visual::board_part(root, &b.geom, &b.material) {
            Ok(board) => {
                info!("bot {name}: board {} ({})", b.mesh_name, board.source);
                Some(board.into_part())
            }
            Err(e) => {
                warn!("bot {name}: its board {} is not drawn (the level's is): {e:#}", b.mesh_name);
                None
            }
        },
        None => {
            info!("bot {name}: its game object reaches no board (the level's is drawn)");
            None
        }
    };
    let content = ssx_assets::content::GameContent::of(root);
    let package = match look {
        LookChoice::Disc => None,
        LookChoice::Package(at) => {
            let id = match added {
                Some(id) => id.clone(),
                None => ContentId::new(ssx_content::BASE_NAMESPACE, Kind::Character, name)?,
            };
            match ssx_assets::content::characters::bots::bot_look(root, &id, at, model.lods.len()) {
                Ok(l) => {
                    for n in &l.notes {
                        info!("bot {name} look: {n}");
                    }
                    info!("bot {name}: {id}'s look from {} ({})", at.source, at.layer);
                    Some(l)
                }
                Err(e) => {
                    warn!("bot {name}: the package's look is not drawn (the game object's is): {e:#}");
                    None
                }
            }
        }
    };
    let (rig_graph, rig_bind) = package.as_ref().map_or((&model.rig, &model.bind), |l| (&l.rig, &l.bind));
    let rig = GhostRig::from_rig(root, rig_graph, rig_bind)?;
    let (anim, problems) = GhostAnimation::bot(root, db, &rig, floats, name)?;
    for p in problems {
        info!("bot {name} animation: {p}");
    }
    let riders = ssx_assets::content::resolve::MaterialUse::Riders;
    let skin_of = |s: &ssx_assets::character::Skin| -> (Vec<usize>, Vec<Mat4>) {
        (
            s.palette.iter().map(|j| j.node).collect(),
            s.palette.iter().map(|j| Mat4::from_cols_array_2d(&j.inverse_bind)).collect(),
        )
    };
    let racer_lods: Vec<Vec<RacerPart>> = match package {
        None => model
            .lods
            .into_iter()
            .map(|parts| {
                parts
                    .into_iter()
                    .map(|p| {
                        let (palette, inverse_binds) = skin_of(&p.skin);
                        RacerPart {
                            material: content.material_for(&p.material, riders),
                            label: p.mesh_name,
                            mesh: p.mesh,
                            joints: p.skin.joints,
                            weights: p.skin.weights,
                            palette,
                            inverse_binds,
                        }
                    })
                    .collect()
            })
            .collect(),
        Some(l) => l
            .lods
            .into_iter()
            .map(|parts| {
                parts
                    .into_iter()
                    .map(|p| {
                        let (palette, inverse_binds) = skin_of(&p.skin);
                        RacerPart {
                            material: match &p.material {
                                ssx_assets::character::PartMaterial::Disc(m) => content.material_for(m, riders),
                                ssx_assets::character::PartMaterial::Def(d) => (**d).clone(),
                            },
                            label: p.mesh_name,
                            mesh: p.mesh,
                            joints: p.skin.joints,
                            weights: p.skin.weights,
                            palette,
                            inverse_binds,
                        }
                    })
                    .collect()
            })
            .collect(),
    };
    let model_box =
        crate::render::objects::model_box(racer_lods.first().into_iter().flatten().filter_map(|p| p.mesh.bounds));
    let bound_joints = bound_joints(racer_lods.iter().flatten().flat_map(|p| p.palette.iter().copied()));
    let mut lods = Vec::new();
    for parts in racer_lods {
        let mut loaded = Vec::new();
        for p in parts {
            let label = p.label;
            match part_from_mesh(root, p.mesh, &label, &p.material).and_then(|part| part.with_skin(p.joints, p.weights))
            {
                Ok(part) => loaded.push(BotPart { label, part, palette: p.palette, inverse_binds: p.inverse_binds }),
                Err(e) => warn!("bot {name} part {label}: {e:#}"),
            }
        }
        lods.push(loaded);
    }
    let (thresholds, game_object) = (model.lod_thresholds, model.game_object);
    let lamps: Vec<Vec<BotLamp>> = model
        .light_nodes
        .iter()
        .map(|nodes| {
            nodes
                .iter()
                .filter(|n| n.group_name == "character_headlamp_group")
                .filter_map(|n| {
                    let joint = rig.rig.find(&n.joint_name)?;
                    let [x, y, z, w] = n.orientation;
                    Some(BotLamp {
                        joint,
                        local: JointRecord {
                            s: Vec3::new(n.scale[0], n.scale[1], n.scale[2]),
                            q: Quat::from_xyzw(x, y, z, w),
                            p: Vec3::new(n.position[0], n.position[1], n.position[2]),
                        },
                        light: n.light.clone()?,
                    })
                })
                .collect()
        })
        .collect();
    info!(
        "bot {name}: game object {game_object:08x}, LODs {:?} at {thresholds:?}",
        lods.iter().map(|l| l.iter().map(|p| p.label.as_str()).collect::<Vec<_>>()).collect::<Vec<_>>()
    );
    let axes = [("LeftAxeAux", "LeftIceAxe"), ("RightAxeAux", "RightIceAxe")]
        .iter()
        .filter_map(|&(s, t)| {
            let (s, t) = (rig.rig.find(s)?, rig.rig.find(t)?);
            Some((s, t, rig.rig.nodes[t].parent?))
        })
        .collect();
    Ok(LoadedBot {
        name,
        rig,
        anim,
        lods,
        thresholds,
        model_box,
        bound_joints,
        lamps,
        gear_flags,
        axes,
        racer_type,
        hologram: None,
        tint: ssx_physics::session::bots::BOT_TINT,
        board,
    })
}

fn record_transform(r: &JointRecord) -> Transform {
    Transform { translation: r.p, rotation: r.q, scale: r.s }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct RacerSpawner<'w, 's> {
    commands: Commands<'w, 's>,
    meshes: ResMut<'w, Assets<Mesh>>,
    images: ResMut<'w, Assets<Image>>,
    objects: ResMut<'w, Assets<ObjectMaterial>>,
    foreground: ResMut<'w, Assets<ForegroundMaterial>>,
    characters: ResMut<'w, Assets<CharacterMaterial>>,
    ghosts: ResMut<'w, Assets<GhostMaterial>>,
    ghost_hooks: ResMut<'w, crate::render::hooks::follow::FollowedHooks<GhostMaterial>>,
    bindposes: ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
    buffers: ResMut<'w, Assets<ShaderBuffer>>,
    light: Res<'w, GameLightAssets>,
    post: Option<Res<'w, crate::render::post::PostSettings>>,
}

impl RacerSpawner<'_, '_> {
    fn board(&mut self, part: LoadedPart) -> (Handle<Mesh>, Handle<CharacterMaterial>) {
        part.add_character(&mut self.meshes, &mut self.images, &self.light, &mut self.characters)
    }

    pub(super) fn spawn_racer(
        &mut self,
        board_mesh: Option<&(Handle<Mesh>, Handle<CharacterMaterial>)>,
        mut b: LoadedBot,
    ) -> BotVisual {
        let own_board = b.board.take().map(|p| self.board(p));
        let commands = &mut self.commands;
        let root =
            commands.spawn((Name::new(format!("bot {}", b.name)), Transform::default(), Visibility::Hidden)).id();
        let rig_root = commands.spawn((Name::new("bot rig"), Transform::default(), ChildOf(root))).id();
        let bind = world_records(&b.rig.rig, &b.rig.bind, Vec3::ZERO);
        let nodes: Vec<Entity> = b
            .rig
            .rig
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let r = bind.get(i).copied().unwrap_or(JointRecord { s: Vec3::ONE, q: Quat::IDENTITY, p: Vec3::ZERO });
                commands.spawn((Name::new(n.name.clone()), record_transform(&r), ChildOf(rig_root))).id()
            })
            .collect();
        let mut lods = Vec::new();
        let frame = b.hologram.is_none().then(|| RacerFrame::new(&mut self.buffers));
        let mut ghost = None;
        if let Some(h) = &b.hologram {
            let ldr = self.post.is_some();
            let normal = h.normal_handle(&mut self.images);
            let g = GhostFrame::new(Vec4::from_array(ssx_assets::ghosts::tint_rgba(b.tint)), &mut self.buffers);
            let material = self.ghosts.add(h.material(normal, g.handle(), ldr));
            self.ghost_hooks.add(&format!("hologram racer {}", b.name), &h.hook, vec![material.id()]);
            ghost = Some(g);
            for (k, parts) in h.model.lod_parts.iter().enumerate() {
                let lod = commands
                    .spawn((
                        Name::new(format!("bot {} LOD {k}", b.name)),
                        Transform::default(),
                        Visibility::Hidden,
                        ChildOf(root),
                    ))
                    .id();
                lods.push(lod);
                for (mesh, inverse_bindposes, palette, label) in
                    crate::rider::ghosts::spawn_parts(parts, &mut self.meshes, &mut self.bindposes)
                {
                    let joints: Vec<Entity> = palette.iter().map(|&n| nodes[n]).collect();
                    let warm = (Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), bevy::light::NotShadowCaster);
                    warm_up::spawn_skinned(commands, warm, inverse_bindposes.clone(), joints.len());
                    commands.spawn((
                        Name::new(format!("bot {} {label}", b.name)),
                        Mesh3d(mesh),
                        MeshMaterial3d(material.clone()),
                        SkinnedMesh { inverse_bindposes, joints },
                        DynamicSkinnedMeshBounds,
                        bevy::light::NotShadowCaster,
                        Transform::default(),
                        ChildOf(lod),
                    ));
                }
            }
        }
        for (k, parts) in b.lods.into_iter().enumerate() {
            let lod = commands
                .spawn((
                    Name::new(format!("bot {} LOD {k}", b.name)),
                    Transform::default(),
                    Visibility::Hidden,
                    ChildOf(root),
                ))
                .id();
            lods.push(lod);
            for p in parts {
                let inverse_bindposes = self.bindposes.add(SkinnedMeshInverseBindposes::from(p.inverse_binds));
                let joints: Vec<Entity> = p.palette.iter().map(|&n| nodes[n]).collect();
                let warm_skin = (inverse_bindposes.clone(), joints.len());
                let bundle = (
                    Name::new(format!("bot {} {}", b.name, p.label)),
                    SkinnedMesh { inverse_bindposes, joints },
                    DynamicSkinnedMeshBounds,
                    Transform::default(),
                    ChildOf(lod),
                );
                if p.part.is_character() {
                    let (mesh, material) =
                        p.part.add_character(&mut self.meshes, &mut self.images, &self.light, &mut self.characters);
                    if let Some(f) = &frame
                        && let Some(mut m) = self.characters.get_mut(&material)
                    {
                        f.bind(&mut m);
                    }
                    let warm = (Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()));
                    warm_up::spawn_skinned(commands, warm, warm_skin.0, warm_skin.1);
                    commands.spawn((bundle, Mesh3d(mesh), MeshMaterial3d(material)));
                    continue;
                }
                let (mesh, material) = p.part.add(
                    &mut self.meshes,
                    &mut self.images,
                    &self.light,
                    &mut self.objects,
                    &mut self.foreground,
                );
                let (skin, n) = warm_skin;
                match &material {
                    MaterialHandle::Object(m) => {
                        warm_up::spawn_skinned(commands, (Mesh3d(mesh.clone()), MeshMaterial3d(m.clone())), skin, n)
                    }
                    MaterialHandle::Foreground(m) => {
                        warm_up::spawn_skinned(commands, (Mesh3d(mesh.clone()), MeshMaterial3d(m.clone())), skin, n)
                    }
                };
                let mut e = commands.spawn((bundle, Mesh3d(mesh)));
                match material {
                    MaterialHandle::Object(m) => e.insert(MeshMaterial3d(m)),
                    MaterialHandle::Foreground(m) => e.insert(MeshMaterial3d(m)),
                };
            }
        }
        let board = own_board.as_ref().or(board_mesh).filter(|_| b.hologram.is_none()).map(|(mesh, material)| {
            let material = self.characters.get(material).cloned().map_or_else(
                || material.clone(),
                |mut m| {
                    if let Some(f) = &frame {
                        f.bind(&mut m);
                    }
                    self.characters.add(m)
                },
            );
            commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), warm_up::draw()));
            commands
                .spawn((
                    Name::new(format!("bot {} snowboard", b.name)),
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material),
                    Transform::default(),
                    ChildOf(root),
                ))
                .id()
        });
        BotVisual {
            name: b.name,
            lods,
            thresholds: b.thresholds,
            model_box: b.model_box,
            bound_joints: b.bound_joints,
            lod: None,
            lamps: b.lamps,
            gear_flags: b.gear_flags,
            lamp_on: false,
            wipeout_clips: Vec::new(),
            rig: b.rig,
            anim: b.anim,
            root,
            nodes,
            board,
            axes: b.axes,
            snapshots: [None, None],
            drawn: Vec::new(),
            trigger_step: None,
            frame,
            ghost,
            racer_type: b.racer_type,
            tint: b.tint,
            fade: HoloFade::default(),
            holo: Vec4::ZERO,
            alpha: 0.0,
            trail: trail::RacerTrail::default(),
        }
    }
}

fn spawn(mut pending: ResMut<PendingBots>, mut spawner: RacerSpawner, paused: Option<Res<crate::ride::PausedFrames>>) {
    // TODO(guess): `dynamicAOMult` stays 1 (the racer's `AoGroundContactTrack` needs interface 0x57EF8508, creator 0x82928AB0); settle: the `ghost_<character>` animatable's QueryInterface (0x82AC0440 / 0x82ACA240).
    let board_mesh = pending.board.take().map(|p| spawner.board(p));
    if let Some((mesh, material)) = &board_mesh {
        spawner.commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), warm_up::draw()));
    }
    let list: Vec<Option<BotVisual>> = std::mem::take(&mut pending.bots)
        .into_iter()
        .map(|b| b.map(|b| spawner.spawn_racer(board_mesh.as_ref(), b)))
        .collect();
    let n = list.len();
    let rng = ssx_assets::career::random::GlobalRandom;
    let floats = std::mem::take(&mut pending.floats);
    let riders = std::mem::take(&mut pending.riders);
    let vault_track = pending.vault_track.take();
    let live = live::LiveVisuals::with_riders(riders);
    spawner.commands.insert_resource(Bots {
        list,
        boards: vec![None; n],
        points: vec![None; n],
        trajectories: vec![None; n],
        snapped: None,
        nis_db: None,
        floats,
        rng,
        faded: FadeClock { steps: 0, paused: paused.map_or(0, |p| p.0) },
        ribbons: RibbonClock::default(),
        board_mesh,
        streamed: live.sibling(),
        live,
        vault_track,
    });
}

// PORT(choice): a network session's level draws, at its start, one warm-up draw for each pipeline key of the 12 disc
// riders' game objects (LOD parts, boards) and of the looks the riders' decision gives the disc riders and the
// server's riders; the console's racers were loaded with the level.
fn warm_keys(
    mut commands: Commands,
    mut pending: ResMut<PendingBots>,
    mut assets: crate::render::objects::keys::KeyAssets,
) {
    let Some(parts) = pending.keys.take() else { return };
    let mut seen = std::collections::HashSet::new();
    let drawn = crate::render::objects::keys::spawn(&mut commands, &mut assets, &parts, &mut seen);
    info!("racer keys: {} parts, {} distinct pipeline keys, {} warm-up draws", parts.len(), seen.len(), drawn.draws);
}

fn update(
    time: Res<Time>,
    ride: Option<Res<crate::ride::Ride>>,
    bots: Option<ResMut<Bots>>,
    cameras: Query<(&Camera, &GlobalTransform), crate::model_view::GameCamera3d>,
    lighting: Option<Res<GameLighting>>,
    mut draw: RacerDraw,
) {
    let (Some(ride), Some(mut bots)) = (ride, bots) else { return };
    let Some(race) = ride.session.bots.as_ref() else { return };
    let view = cameras.iter().find(|(c, _)| c.is_active).map(|(c, t)| {
        let clip = c.clip_from_view();
        (t.translation(), 1.0 / clip.x_axis.x.abs().max(clip.y_axis.y.abs()))
    });
    let night = lighting.as_ref().is_some_and(|l| l.f("isNightCondition") > 0.0);
    let facts = FrameFacts { view, night, steps: ride.steps };
    let dt_ticks = if ride.hold { 0.0 } else { (time.delta_secs() * 60.0).min(4.0) };
    let lag_ticks = ((ride.steps as f32 / ssx_physics::SIM_HZ - ride.render_time).max(0.0)) * 60.0;
    let frac = 1.0 - (lag_ticks / ssx_physics::DT_TICKS).clamp(0.0, 1.0);
    let Bots { list, trajectories, live, streamed, .. } = &mut *bots;
    let bound = ride.state.start.as_ref().and_then(|l| l.intro.as_ref()).and_then(|i| i.ghost()).is_some();
    let inputs = alpha_inputs(&ride, race);
    for (k, v) in list.iter_mut().enumerate() {
        let Some(v) = v.as_mut() else { continue };
        let Some((i, b)) = race.request_racer(k).filter(|(_, b)| b.entry.is_some()) else {
            draw.hide(v);
            trajectories[k] = None;
            continue;
        };
        if matches!(v.racer_type, 0 | 2) {
            draw.holo(v);
        }
        v.alpha = v.racer_alpha(b, race, inputs, i == 0 && bound);
        draw.tint(v);
        let Some(shown) = snapshot::drawn(v, frac) else {
            draw.hide(v);
            trajectories[k] = None;
            continue;
        };
        let lamp_on = night && v.gear_flags & 1 != 0 && race.running;
        let records = std::mem::take(&mut v.drawn);
        (_, trajectories[k]) = draw.place(&format!("bot {k}"), v, &records, facts, lamp_on, shown);
        v.drawn = records;
    }
    live.update(race, &ride, live::LiveFrame { facts, dt_ticks, inputs }, &mut draw);
    streamed.update_streamed(race, live::LiveFrame { facts, dt_ticks, inputs }, &mut draw);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RacerLabel {
    pub bot: usize,
    pub position: Vec3,
    pub alpha: f32,
}

impl Bots {
    pub fn labels(&self, race: &ssx_physics::session::bots::BotRace) -> Vec<RacerLabel> {
        let mut out = Vec::new();
        for (k, v) in self.list.iter().enumerate() {
            let (Some(v), Some((i, b))) = (v.as_ref(), race.request_racer(k)) else { continue };
            let Some(Some(at)) = self.trajectories.get(k) else { continue };
            if b.entry.is_none() {
                continue;
            }
            out.push(RacerLabel { bot: i, position: at.p, alpha: v.alpha });
        }
        out
    }

    #[cfg(feature = "scripts")]
    pub(crate) fn drawn_racer(&self, race: &ssx_physics::session::bots::BotRace, bot: usize) -> bool {
        self.list.iter().enumerate().any(|(k, v)| {
            v.as_ref().is_some_and(|v| v.alpha > ssx_physics::session::bots::RACER_ALPHA_DRAWN_ABOVE)
                && race.request_racer(k).is_some_and(|(i, b)| i == bot && b.entry.is_some())
        })
    }
}

pub fn hud_line(ride: &crate::ride::Ride) -> String {
    let Some(race) = ride.session.bots.as_ref() else { return String::new() };
    let ev = &ride.session.event;
    let split = ev.split_times.last().copied();
    let clock = |ms: u32| format!("{}:{:06.3}", ms / 60_000, (ms % 60_000) as f32 / 1000.0);
    let items: Vec<String> = race
        .bots
        .iter()
        .enumerate()
        .map(|(k, b)| {
            let name = ssx_physics::session::bots::character_name(b.request.character).to_uppercase();
            let r = ev.racers.get(k);
            let state = match (r.and_then(|r| r.finish_ms), b.removed, b.kept.is_some()) {
                (Some(ms), ..) => format!("FINISHED {}", clock(ms)),
                (None, true, _) => "removed".to_string(),
                (None, _, true) => "kept".to_string(),
                (None, false, false) => format!("{:.0}%", 100.0 * r.map_or(0.0, |r| r.progress)),
            };
            let state = match &b.entry {
                Some(e) => format!("{state} fade {:.2}", e.fade),
                None if b.removed => format!("{state}, gone"),
                None => format!("{state}, inactive"),
            };
            let gap = split
                .zip(r)
                .and_then(|((k, ms), r)| {
                    let at = r.split_ms[usize::try_from(k).ok()?];
                    (r.split >= k).then(|| (ms as f32 - at as f32) / 1000.0)
                })
                .map_or(String::new(), |d| format!(" {d:+.2} s"));
            format!(
                "{name} {state} | clock {:.1} s x{:.2} lead {:+.0} m{gap}{}",
                b.clock.seconds,
                b.factor,
                b.lead,
                if b.contacts > 0 { format!(" | {} contacts", b.contacts) } else { String::new() }
            )
        })
        .collect();
    let when = if race.running { "racing" } else { "waiting for the start" };
    let split = split.map_or(String::new(), |(k, _)| format!(", gaps at split #{}, + = behind", k + 1));
    let on = |b: bool| if b { "on" } else { "off" };
    let latches = format!(", list {}, gate {}", on(ride.session.ghost_manager.hud_list), on(race.ready_gate));
    format!("\nBOTS ({when}{latches}{split}):\n  {}\n", items.join("\n  "))
}

#[cfg(test)]
mod tests;
