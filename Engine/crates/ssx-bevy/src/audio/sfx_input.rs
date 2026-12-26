use ssx_assets::music_script::GameMusicState;
use ssx_assets::sfx_avalanche::AvalancheMsg;
use ssx_assets::sfx_dsp::sound3d::{Emitter, EmitterTable};
use ssx_assets::sfx_game::{LandMsg, OxygenTank, RideAudio, SurfaceWeights, Vignettes};
use ssx_physics::Quat;
use ssx_physics::rewind::RewindStep;
use ssx_physics::rider::{RiderState, World};
use ssx_physics::session::Session;
use ssx_physics::surface::ROCK;

#[derive(Default)]
pub struct InputTrack {
    ride_state: Option<ssx_physics::rider::RideState>,
    dead_by_death_plane: bool,
    zones_inside: [bool; 3],
    tunnel: (bool, bool),
    advise_inside: [bool; ADVISE_ZONES.len()],
    advised: Option<Advised>,
    wingsuit_deployed: bool,
    air_ms: i32,
    land_ms: i32,
}

impl InputTrack {
    fn air_counter(&mut self, in_air: bool, dt_ms: i32) -> i32 {
        if !in_air {
            self.air_ms = 0;
        } else if ((self.air_ms as u32) & 0xFFFF) < (0xFFFF_i32.wrapping_sub(dt_ms)) as u32 {
            self.air_ms = self.air_ms.wrapping_add(dt_ms);
        }
        self.air_ms
    }

    fn land_counter(&mut self, ticks: f32, dt_ms: i32, wingsuit: bool, in_air: bool) -> i32 {
        if wingsuit {
            if self.land_ms > dt_ms {
                self.land_ms -= dt_ms / 3;
            }
        } else if !in_air {
            self.land_ms = if self.land_ms >= dt_ms { self.land_ms - dt_ms } else { 0 };
        } else {
            let estimate = fctiwz(ticks * f32::from_bits(0x4205_5555));
            let x = (self.land_ms as f32)
                .mul_add(f32::from_bits(0x3F66_6666), estimate as f32 * f32::from_bits(0x3DCC_CCCD));
            let x = if -x >= 0.0 { 0.0 } else { x };
            let x = if 65525.0 - x >= 0.0 { x } else { 65525.0 };
            self.land_ms = fctiwz(x);
        }
        self.land_ms
    }
}

fn fctiwz(x: f32) -> i32 {
    if x.is_nan() { i32::MIN } else { x as i32 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Advised {
    Wingsuit,
    Ridge,
    JumpDeath,
    HeliGrab,
}

pub const ADVISE_ZONES: [(&str, Advised); 7] = [
    ("audupwingsuit", Advised::Wingsuit),
    ("audinjumpdeath", Advised::JumpDeath),
    ("audinheligrab", Advised::HeliGrab),
    ("audinridgeboth", Advised::Ridge),
    ("audinridgeleft", Advised::Ridge),
    ("audinridgeright", Advised::Ridge),
    ("audinwingsuit", Advised::Wingsuit),
];

pub fn advise_zones(session: &Session, world: &World) -> [bool; ADVISE_ZONES.len()] {
    ADVISE_ZONES.map(|(n, _)| session.tracker.touching_name(&world.triggers, n))
}

impl InputTrack {
    pub fn death_scenario(&self, c: &mut ssx_assets::sfx::speech::game::DeathCauses) {
        c.wingsuit_deployed = self.wingsuit_deployed;
        c.wingsuit_gap = self.advised == Some(Advised::Wingsuit);
        c.ridge = self.advised == Some(Advised::Ridge);
        c.jump_short = self.advised == Some(Advised::JumpDeath);
        c.heli_grab = self.advised == Some(Advised::HeliGrab);
    }
}

pub const REVERB_ZONES: [&str; 3] = ["sfxreverbsml", "sfxreverbbig", "sfxtriggerout"];

pub fn reverb_zones(session: &Session, world: &World) -> [bool; 3] {
    REVERB_ZONES.map(|n| session.tracker.touching_name(&world.triggers, n))
}

#[derive(Clone, Debug, Default)]
pub struct FrameEvents {
    pub rider_dead: bool,
    pub ended_by_death: bool,
    pub reverb_zones: [bool; 3],
    pub advise_zones: [bool; ADVISE_ZONES.len()],
    pub sim_dt: f32,
    pub ground_material: i32,
    pub lands: Vec<LandMsg>,
}

pub fn land_message(s: &RiderState, speed_into_terrain: f32) -> LandMsg {
    let wipeout = s.landing.tumbling && !s.recovering_from_uber_bail();
    LandMsg { speed_into_terrain, crashed: wipeout || s.landing.backslide || s.graph.uber_bail_sliding }
}

pub fn ground_material(
    s: &RiderState,
    world: &World,
    objects: &ssx_assets::sfx_game::audio_objects::AudioObjects,
) -> i32 {
    let Some(c) = s.contact.as_ref() else { return 0 };
    let Some(a) = world.collision.entity(c.entity).and_then(|e| e.audio) else { return 0 };
    objects.get(&a.type_name, &a.sub_type).map_or(0, |m| m.board)
}

pub const GEOTAG_COLLECTED: (u32, &str) = (14683, "geotag_collected");

pub const GEOTAG_PLACED: (u32, &str) = (24172, "geotag_placed");

pub fn geotag_placements(session: &Session, seen: &mut usize) -> usize {
    let n = session.geotags.as_ref().and_then(|g| g.placing.as_ref()).map_or(0, |p| p.placed as usize);
    let new = n.saturating_sub(*seen);
    *seen = n;
    new
}

pub fn geotag_pickups(session: &Session, seen: &mut usize) -> usize {
    let n = session.geotags.as_ref().map_or(0, |g| g.result_list.len());
    let new = n.saturating_sub(*seen);
    *seen = n;
    new
}

pub fn end_of_game(session: &Session) -> bool {
    session.event.state == ssx_physics::event::EventState::Results
}

pub fn ended_by_death(session: &Session) -> bool {
    session.event_ended && session.event.result.as_ref().is_some_and(|r| r.failed)
}

fn avalanche_msg(s: &RiderState) -> AvalancheMsg {
    let p = &s.avalanche.published;
    let a = &p.aggregate;
    let o = a.orientation;
    let distance = p.aggregate_pos.distance(s.traj);
    AvalancheMsg {
        position: p.aggregate_pos.to_array(),
        orientation: [o.x, o.y, o.z, o.w],
        span: [a.span.x, a.span.z],
        speed: a.speed,
        mass: a.mass,
        probe_mass: p.probe.mass,
        distance,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RiderPose {
    pub base: [f32; 3],
    pub rotation: [f32; 4],
}

impl RiderPose {
    pub fn of(s: &RiderState) -> Self {
        let q = if s.graph.driven {
            s.graph.traj_rotation
        } else {
            s.traj_orientation * Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2)
        };
        RiderPose { base: s.traj.to_array(), rotation: [q.x, q.y, q.z, q.w] }
    }
}

pub fn rider_emitters(pose: RiderPose, table: &EmitterTable) -> [Emitter; 2] {
    let at = |bus, settings| Emitter { bus, settings, base: pose.base, rotation: pose.rotation, velocity: [0.0; 3] };
    [at("Board_Center_BUS", table.board_center), at("Rider_Speech_BUS", table.rider_voice)]
}

pub fn rewind_speed(step: &RewindStep) -> f32 {
    if step.active { step.speed } else { 0.0 }
}

pub fn rewinding(step: &RewindStep) -> bool {
    let word = rewind_speed(step);
    (word != 0.0 && word != 1.0) || step.stopped_at_start
}

pub fn ride_audio(s: &RiderState, rewind: Option<&RewindStep>, ev: FrameEvents, t: &mut InputTrack) -> RideAudio {
    let w = &s.weights;
    let weights = SurfaceWeights {
        windswept: w[0],
        crusty: w[1],
        wet: w[2],
        groomed: w[3],
        crud: w[4],
        powder: w[5],
        rock: w[6],
        ice: w[7],
        wood: w[8],
        metal: w[9],
        concrete: w[10],
        metal_hollow: w[11],
        coverage: w[13],
        heli: 0.0,
    };
    let awesome = s.score.is_awesome;
    use ssx_physics::rider::RideState as Rs;
    let in_ride = s.start.is_none() && !rewind.is_some_and(|r| r.active);
    let airborne = matches!(s.state, Rs::Airborne | Rs::Jump) && in_ride;
    let ground_before = t.ride_state.is_none_or(|p| p == Rs::Riding);
    let jumped = airborne && ground_before;
    t.ride_state = in_ride.then_some(s.state);
    let dt_ms = fctiwz(ev.sim_dt * 1000.0);
    let dead_latch = ev.rider_dead || t.dead_by_death_plane;
    for (k, inside) in ev.reverb_zones.into_iter().enumerate() {
        if inside && !t.zones_inside[k] {
            t.tunnel = [(true, false), (false, true), (false, false)][k];
        }
        t.zones_inside[k] = inside;
    }
    for (k, inside) in ev.advise_zones.into_iter().enumerate() {
        if inside && !t.advise_inside[k] {
            t.advised = Some(ADVISE_ZONES[k].1);
        }
        t.advise_inside[k] = inside;
    }
    if s.wingsuit.signal && t.advised == Some(Advised::Wingsuit) {
        t.wingsuit_deployed = true;
    }
    if !ev.lands.is_empty() && !dead_latch {
        t.advised = None;
        t.wingsuit_deployed = false;
    }
    t.dead_by_death_plane = s.death.dead_by_death_plane;
    let sv = &s.survival;
    let walking = s.walking();
    RideAudio {
        grounded: s.close.is_very_close && s.contact.is_some(),
        wingsuit: s.wingsuit.signal,
        dead_by_death_plane: dead_latch,
        awesome,
        super_awesome: s.score.is_super_awesome,
        boosting: s.boost.is_boosting,
        goofy: s.goofy,
        crashing: s.landing.is_bailing(),
        sliding: s.landing.backslide || s.graph.uber_bail_sliding,
        grinding: s.grind.is_grinding(),
        ice_axe: s.ice_axe.frame.active,
        ice_axe_blend: s.ice_axe.blend_weight,
        big_landing: s.score.is_big_landing,
        speed: if walking { 0.0 } else { s.player_speed },
        board_velocity_angle: s.board_velocity_angle,
        spray: if walking { 0.0 } else { s.spray.carving.length() },
        lean: s.kin.lean_norm,
        nose_tail: s.nose_tail,
        weights,
        boost_percent: s.score.boost_percent,
        awesome_percent: s.score.awesome_time_percent,
        stick: ssx_physics::graph::stick_axes(s.stick_prev).to_array(),
        jumped,
        lands: ev.lands,
        tricking: s.tricks.is_tricking,
        spin_speed: s.air.outputs.spin_speed,
        flip_speed: s.air.outputs.flip_speed,
        rewinding: rewind.is_some_and(rewinding),
        rewind_speed: rewind.map_or(0.0, rewind_speed),
        time_dilation: 1.0,
        tunnel_small: t.tunnel.0,
        tunnel_large: t.tunnel.1,
        ground_material: ev.ground_material,
        ms_to_land: t.land_counter(s.ballistic.ticks, dt_ms, s.wingsuit.signal, s.bln_in_air()),
        ms_in_air: t.air_counter(s.bln_in_air(), dt_ms),
        vignettes: Vignettes {
            oxygen: sv.vignette_oxygen,
            temperature: sv.vignette_temperature,
            health: sv.vignette_health,
        },
        oxygen_tank: OxygenTank { level: sv.oxygen_tank, use_requested: sv.oxygen_use_requested },
        event_ended_by_death: ev.ended_by_death,
        avalanche: avalanche_msg(s),
        board_particle: s.board_particle.enabled,
        trick_update: s.score.trick_update.map(|r| (r.kind as i32, r.interaction)),
        ..RideAudio::default()
    }
}

pub fn music_state(s: &RiderState, session: &Session, rewind_backwards: bool) -> GameMusicState {
    let sv = &s.survival;
    GameMusicState {
        nis_active: s.start.is_some(),
        descent: s.score.descent,
        speed: s.player_speed,
        surface_rock: s.weights[ROCK],
        awesome: s.score.is_awesome,
        super_awesome: s.score.is_super_awesome,
        rewind_backwards,
        rewind_count: session.manager.count.rewinds_left,
        wingsuit: s.wingsuit.signal,
        in_air: !s.on_ground,
        grinding: s.grind.is_grinding(),
        ticks_to_landing: s.ballistic.valid.then_some(s.ballistic.ticks),
        track_finished: Some(session.flow.track_finished),
        armour: Some(sv.armour),
        oxygen_tank: Some(sv.oxygen_tank),
        vignette_oxygen: Some(sv.vignette_oxygen),
        temperature: Some(sv.temperature),
        temperature_max: Some(sv.temperature_max),
        race_started: false,
        // TODO(guess): without the results screens no result 1 (success), "failure" (2) once the death timer ended the event (0x830CCBD8 treats 2 and 3 alike); settle: running the front end's results flow around the ride (UI 0x1ED).
        result: if ended_by_death(session) { 2 } else { 0 },
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SpeechStep {
    pub race_start: bool,
    pub rider_dead: Option<ssx_physics::death::RiderDead>,
    pub death_timer_end: bool,
    pub flushed: [Option<ssx_physics::scoring::BanksFlushed>; 5],
    pub advice: [Option<(Advice, u32)>; MAX_ADVICE],
    pub collisions: [Option<CollisionMsg>; MAX_COLLISIONS],
    pub splits: u32,
    pub rivals: RivalsMade,
    pub progress: RivalsProgress,
    pub passing: Passes,
    pub generic: GenericSfx,
}

use ssx_assets::sfx::speech::game::{CollisionMsg, PassingMsg};
use ssx_assets::sfx::speech::hazard::Advice;
use ssx_assets::sfx_game::generic::{GenericLoop, GenericSfxMsg};
use ssx_physics::event::MAX_RACERS;

pub type RivalsMade = [Option<(u32, u32)>; MAX_RACERS];

pub type RivalsProgress = [Option<(u32, f32)>; MAX_RACERS];

pub type Passes = [Option<PassingMsg>; MAX_PASSING];

// PORT(choice): one audio frame keeps at most 16 of the player's collision messages that the speech acts on (the steps
// since the last frame together); further ones are dropped with a warning. The original handles each when the boarder
// component sends it (one per update for the frame's impact, one per `collision` post), without a queue; the port's
// slow frame gathers several steps, and a mod's objectives could post without end.
pub const MAX_COLLISIONS: usize = 16;

pub type GenericSfx = [Option<GenericSfxMsg>; MAX_GENERIC_SFX];

// PORT(choice): one audio frame keeps at most 16 of the player's generic sound messages (title update 3.02's
// 0xA86D49FD, the steps since the last frame together); further ones are dropped with a warning. The original sends
// each to the board SFX object's receiver (0x8305F860 → 0x830C71A8) when the boarder component makes it, without a
// queue: one per post and one per update at most (Mount Eddie's fireworks: a few in a frame); the port's slow frame
// gathers several steps, and a mod's objectives could post without end.
pub const MAX_GENERIC_SFX: usize = 16;

// PORT(choice): one audio frame keeps at most 16 of the rivals' passing messages (at most one per racer and step, the
// steps since the last frame together); further ones are dropped with a warning. The original handles each when the
// rival's component sends it, without a queue; the port's slow frame gathers several steps.
pub const MAX_PASSING: usize = 16;

fn add_into<T: Copy, const N: usize>(into: &mut [Option<T>; N], items: impl Iterator<Item = T>) -> usize {
    let mut dropped = 0;
    for a in items {
        match into.iter_mut().find(|s| s.is_none()) {
            Some(slot) => *slot = Some(a),
            None => dropped += 1,
        }
    }
    dropped
}

// PORT(choice): one audio frame keeps at most 16 of the helicopter's hazard posts (the steps since the last frame
// together); further ones are dropped with a warning. The original handles each post when the objective runs it
// (0x824DC1D0 → 0x8312E458 → the trigger module's handler), without a queue; the track objectives post one per trigger
// volume entered, at most a few in a frame, and a mod's objectives could post without end.
pub const MAX_ADVICE: usize = 16;

const DROP_HELI: u32 = ssx_formats::attrib::fnv1(b"DropHeli");

fn heli_advice(posts: &[ssx_physics::session::AudioPost]) -> impl Iterator<Item = (Advice, u32)> + '_ {
    posts
        .iter()
        .filter(|p| p.entity.hash == DROP_HELI)
        .filter_map(|p| Advice::from_event(p.event.hash).map(|a| (a, p.parameter.hash)))
}

impl SpeechStep {
    pub fn merge(a: Option<SpeechStep>, b: Option<SpeechStep>) -> Option<SpeechStep> {
        match (a, b) {
            (Some(a), Some(b)) => {
                let mut m = SpeechStep {
                    race_start: a.race_start || b.race_start,
                    rider_dead: b.rider_dead.or(a.rider_dead),
                    death_timer_end: a.death_timer_end || b.death_timer_end,
                    splits: a.splits.saturating_add(b.splits),
                    ..a
                };
                let dropped = add_into(&mut m.advice, b.advice.into_iter().flatten());
                if dropped > 0 {
                    bevy::log::warn!("speech: {dropped} hazard post(s) over the frame's {MAX_ADVICE} dropped");
                }
                for f in b.flushed.into_iter().flatten() {
                    if let Some(slot) = m.flushed.iter_mut().find(|s| s.is_none()) {
                        *slot = Some(f);
                    }
                }
                let dropped = add_into(&mut m.collisions, b.collisions.into_iter().flatten());
                if dropped > 0 {
                    bevy::log::warn!(
                        "speech: {dropped} collision message(s) over the frame's {MAX_COLLISIONS} dropped"
                    );
                }
                add_into(&mut m.rivals, b.rivals.into_iter().flatten());
                for (p, q) in m.progress.iter_mut().zip(b.progress) {
                    *p = q.or(*p);
                }
                let dropped = add_into(&mut m.passing, b.passing.into_iter().flatten());
                if dropped > 0 {
                    bevy::log::warn!("speech: {dropped} passing message(s) over the frame's {MAX_PASSING} dropped");
                }
                let dropped = add_into(&mut m.generic, b.generic.into_iter().flatten());
                if dropped > 0 {
                    bevy::log::warn!(
                        "sfx: {dropped} generic sound message(s) over the frame's {MAX_GENERIC_SFX} dropped"
                    );
                }
                Some(m)
            }
            (a, b) => a.or(b),
        }
    }

    pub fn new(
        e: &ssx_physics::session::Execution,
        s: &RiderState,
        session: &Session,
        world: &World,
        objects: &ssx_assets::sfx_game::audio_objects::AudioObjects,
        collision_impact: f32,
        boarders: &mut BoarderTrack,
    ) -> Self {
        let mut advice = [None; MAX_ADVICE];
        let dropped = add_into(&mut advice, heli_advice(&session.audio_posts));
        if dropped > 0 {
            bevy::log::warn!("speech: {dropped} hazard post(s) over a step's {MAX_ADVICE} dropped");
        }
        let death_timer_end = e.timer == ssx_physics::death::DeathTimerEvent::EventEnds;
        let mut collisions = [None; MAX_COLLISIONS];
        let gathered = boarders.collisions(e, s, session, world, objects, death_timer_end);
        let dropped = add_into(&mut collisions, gathered.into_iter().filter(|m| collision_impact <= m.impact));
        if dropped > 0 {
            bevy::log::warn!("speech: {dropped} collision message(s) over a step's {MAX_COLLISIONS} dropped");
        }
        let (rivals, progress, passing) = boarders.rivals(s, session);
        let mut generic = [None; MAX_GENERIC_SFX];
        let dropped = add_into(&mut generic, boarders.generic(session, world).into_iter());
        if dropped > 0 {
            bevy::log::warn!("sfx: {dropped} generic sound message(s) over a step's {MAX_GENERIC_SFX} dropped");
        }
        SpeechStep {
            race_start: e.race_start,
            rider_dead: e.rider_dead,
            death_timer_end,
            flushed: s.score.flushed,
            advice,
            collisions,
            splits: u32::from(e.event.split.is_some()),
            rivals,
            progress,
            passing,
            generic,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BoarderTrack {
    racing: bool,
    rivals: [RivalAudio; MAX_RACERS],
    generic: GenericLoop,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum RivalAudio {
    #[default]
    Unmade,
    Without,
    Made {
        last: f32,
    },
}

impl BoarderTrack {
    fn collisions(
        &mut self,
        e: &ssx_physics::session::Execution,
        s: &RiderState,
        session: &Session,
        world: &World,
        objects: &ssx_assets::sfx_game::audio_objects::AudioObjects,
        death_timer_end: bool,
    ) -> Vec<CollisionMsg> {
        use ssx_assets::sfx::speech::game::impact_side;
        let mut out = Vec::new();
        if self.race_flag(e.race_start, e.event.results, death_timer_end) {
            let v = s.impact.impact_velocity;
            let entity = world.collision.entity(s.collision_entity).and_then(|x| x.audio);
            out.push(CollisionMsg {
                impact: v.length(),
                side: impact_side(v.to_array(), s.board_particle.enabled),
                material: entity.and_then(|a| objects.get(&a.type_name, &a.sub_type)).map(|m| m.collision),
            });
            for p in session.audio_posts.iter().filter(|p| p.entity.hash == PLAYER1 && p.event.hash == COLLISION) {
                out.push(CollisionMsg {
                    impact: s.player_speed,
                    side: 4,
                    material: objects.get("GenericObject", &p.parameter.text).map(|m| m.collision),
                });
            }
        }
        out
    }

    fn race_flag(&mut self, race_start: bool, results: bool, death_timer_end: bool) -> bool {
        let racing = self.racing;
        if race_start {
            self.racing = true;
        }
        if results || death_timer_end {
            self.racing = false;
        }
        racing
    }

    fn generic(&mut self, session: &Session, world: &World) -> Vec<GenericSfxMsg> {
        generic_messages(&mut self.generic, world.tuning.executable, &session.audio_posts, session.scripting_updates)
    }

    fn rivals(&mut self, s: &RiderState, session: &Session) -> (RivalsMade, RivalsProgress, Passes) {
        let (mut made, mut progress, mut passing) = ([None; MAX_RACERS], [None; MAX_RACERS], [None; MAX_PASSING]);
        let Some(b) = session.bots.as_ref() else { return (made, progress, passing) };
        // PORT(choice): a network session's live racers (the slots after the bots) get no component, so no speech
        // object and no passing lines; the console had no live racers.
        for (k, bot) in b.bots.iter().enumerate().take(MAX_RACERS) {
            if !matches!(bot.request.racer_type, 1 | 2) {
                continue;
            }
            let audio = rival_audio(k);
            let race = session.event.racers.get(k).copied().unwrap_or_default();
            match self.rivals[k].update(bot.request.identity_kind(), race.descent_lead) {
                RivalStep::Made => made[k] = Some((audio, bot.request.character)),
                RivalStep::Updated(passed) => {
                    progress[k] = Some((audio, race.descent));
                    if let Some(side) = passed {
                        let distance = bot.position.distance(s.traj_cached);
                        add_into(&mut passing, std::iter::once(PassingMsg { rival: audio, side, distance }));
                    }
                }
                RivalStep::Nothing => {}
            }
        }
        (made, progress, passing)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RivalStep {
    Nothing,
    Made,
    Updated(Option<i32>),
}

impl RivalAudio {
    fn update(&mut self, kind: u32, gap: f32) -> RivalStep {
        use ssx_assets::sfx::speech::game::passing_side;
        match *self {
            RivalAudio::Unmade if kind == 1 => {
                *self = RivalAudio::Made { last: 0.0 };
                RivalStep::Made
            }
            RivalAudio::Unmade => {
                *self = RivalAudio::Without;
                RivalStep::Nothing
            }
            RivalAudio::Without => RivalStep::Nothing,
            RivalAudio::Made { last } => {
                let (side, last) = passing_side(gap, last);
                *self = RivalAudio::Made { last };
                RivalStep::Updated(side)
            }
        }
    }
}

fn rival_audio(k: usize) -> u32 {
    k as u32 + 1
}

const PLAYER1: u32 = ssx_formats::attrib::fnv1(b"Player1");
const COLLISION: u32 = ssx_formats::attrib::fnv1(b"collision");

fn generic_messages(
    state: &mut GenericLoop,
    exe: ssx_physics::executable::Executable,
    posts: &[ssx_physics::session::AudioPost],
    updates: u32,
) -> Vec<GenericSfxMsg> {
    let mut out = Vec::new();
    if !exe.boarder_generic_sfx() {
        return out;
    }
    for update in 0..updates {
        for p in posts.iter().filter(|p| p.update == update && p.entity.hash == PLAYER1) {
            out.extend(state.post(p.event.hash, p.parameter.hash, p.rider_position.to_array()));
        }
        out.extend(state.frame_end());
    }
    out
}

#[derive(Default)]
pub struct SpeechTrack {
    set_up: bool,
    crashing: bool,
    finished: bool,
    causes: ssx_physics::death::RiderDead,
    death_sent: bool,
}

impl SpeechTrack {
    pub fn respawn(&mut self, sfx: &mut ssx_assets::sfx::SfxEngine) {
        if let Some(sp) = sfx.speech.as_mut() {
            sp.restart();
            sp.rivals_removed();
        }
        *self = Self::default();
    }
}

pub fn event_kind(session: &Session) -> i32 {
    session.event.setup.event_type.map_or(6, |t| ssx_assets::sfx_game::event_kind(t as u32))
}

pub fn speech_kind(session: &Session) -> ssx_assets::sfx::speech::game::EventKind {
    ssx_assets::sfx::speech::game::EventKind::from_kind(event_kind(session))
}

pub fn trick_msg(f: &ssx_physics::scoring::BanksFlushed) -> ssx_assets::sfx::speech::game::TrickMsg {
    ssx_assets::sfx::speech::game::TrickMsg {
        points_captured: f.is_points_captured,
        bad_landing: f.is_bad_landing,
        air_bank: f.air_bank,
        grind_bank: f.grind_bank,
        interactions_bank: f.interactions_bank,
    }
}

#[derive(Clone, Copy)]
pub struct SpeechInputs<'a> {
    pub s: &'a RiderState,
    pub world: &'a World,
    pub session: &'a Session,
    pub step: &'a SpeechStep,
    pub input: &'a InputTrack,
    pub r: &'a RideAudio,
    pub t: f32,
    pub reverse_camera: bool,
    pub game_vars: &'a LevelGameVars,
    pub weather: Option<ssx_assets::sfx::speech::game::WeatherMsg>,
}

pub fn player_game_vars(s: &RiderState, sim_dt: f32, paused: bool) -> ssx_assets::sfx::speech::game_vars::PlayerIn {
    ssx_assets::sfx::speech::game_vars::PlayerIn {
        sim_dt,
        paused,
        in_air: s.bln_in_air(),
        wingsuit: s.wingsuit.signal,
        ticks_to_landing: s.ballistic.ticks,
        position: s.traj.to_array(),
    }
}

#[derive(Clone, Debug, Default)]
pub struct LevelGameVars {
    pub pairs: Vec<(u16, u16)>,
    pub game_mode: i32,
    pub sky: (i32, i32),
}

#[derive(Clone, Debug)]
pub struct SpeechIn {
    drop_vars: [bool; 3],
    step: SpeechStep,
    scenario: ssx_assets::sfx::speech::game::DeathCauses,
    crashing: bool,
    finished: bool,
    run_end: Option<ssx_physics::event::RunEnd>,
    frame: ssx_assets::sfx::speech::game::SpeechFrame,
    reverse_camera: bool,
    game_vars: LevelGameVars,
}

impl SpeechIn {
    pub fn posts_run_end(&self, was_finished: bool) -> bool {
        self.finished && !was_finished && self.run_end.is_some()
    }

    pub fn finished_now(&self) -> bool {
        self.finished
    }

    pub fn read(f: SpeechInputs) -> Self {
        let SpeechInputs { s, world, session, step, input, r, t, reverse_camera, game_vars, weather } = f;
        let d = &world.survival;
        let mut scenario = ssx_assets::sfx::speech::game::DeathCauses::default();
        input.death_scenario(&mut scenario);
        let finished = session.results_job.done();
        let run_end = finished
            .then(|| {
                let scores = session.bots.as_ref().map_or(&[][..], |b| &b.scores[..]);
                session.event.result.as_ref().and_then(|res| res.run_end(&session.event.setup, scores))
            })
            .flatten();
        let sv = &s.survival;
        let course = session.event.setup.course;
        let (distance, length) = (s.score.descent, course.map_or(0.0, |c| c.start_y - c.end_y));
        let m = &r.avalanche;
        let frame = ssx_assets::sfx::speech::game::SpeechFrame {
            time: t,
            speed: s.player_speed,
            distance,
            track_length: length,
            boost: s.score.boost,
            boost_enabled: r.boosting,
            awesome: r.awesome,
            dead: r.dead_by_death_plane || !s.death.alive,
            tunnel: r.tunnel_small || r.tunnel_large,
            rewinding: r.rewinding,
            vignette_temperature: sv.vignette_temperature,
            health: sv.health,
            vignette_oxygen: sv.vignette_oxygen,
            internal_temperature: sv.temperature,
            in_shade: false,
            jumped: r.jumped,
            landed: r.lands.len(),
            avalanche: (m.mass > 0.0).then_some((m.distance, m.mass, m.speed, m.probe_mass)),
            race_ms: session.event.clock.running.then_some((session.event.clock.seconds * 1000.0) as i32),
            points: s.score.score,
            flight_distance: s.score.flight_distance,
            paused: r.paused,
            rewind_speed: r.rewind_speed,
            split_gap: session.event.split_gap,
            weather,
        };
        Self {
            drop_vars: [d.cold, d.low_oxygen, d.avalanche.avalanche_drop],
            step: *step,
            scenario,
            crashing: r.crashing,
            finished,
            run_end,
            frame,
            reverse_camera,
            game_vars: game_vars.clone(),
        }
    }
}

pub fn drive_speech(
    sfx: &mut ssx_assets::sfx::SfxEngine,
    f: &SpeechIn,
    track: &mut SpeechTrack,
    log: &mut Vec<String>,
) {
    use ssx_assets::sfx::speech::{game::DeathCauses, vars::id};
    let Some(sp) = sfx.speech.as_mut() else { return };
    let t = f.frame.time;
    if !track.set_up {
        track.set_up = true;
        let [cold, low_oxygen, avalanche_drop] = f.drop_vars;
        if cold {
            sp.set_game_var(id::IS_COLD_DROP, 1);
        }
        if low_oxygen {
            sp.set_game_var(id::IS_LOW_OXYGEN_DROP, 1);
        }
        if avalanche_drop {
            sp.set_game_var(id::IS_AVALANCHE_DROP, 1);
        }
        sp.set_game_var(id::GAME_MODE, f.game_vars.game_mode);
        sp.set_game_var(id::SKY_CONDITION, f.game_vars.sky.0);
        sp.set_game_var(id::TIME_OF_DAY, f.game_vars.sky.1);
        let a = ssx_physics::avalanche::AvalancheSwitches::default();
        let probability = if matches!(a.tuning_set, 1 | 2) { a.carving_sensitivity } else { 0.0 };
        sp.event_setup(t, probability);
    }
    for &(var, value) in &f.game_vars.pairs {
        sp.set_game_var(i32::from(var), i32::from(value));
    }
    let step = &f.step;
    for &(audio, character) in step.rivals.iter().flatten() {
        sp.rival_joined(audio, character);
    }
    for &(audio, descent) in step.progress.iter().flatten() {
        sp.rival_progress(audio, descent);
    }
    if step.race_start {
        sp.race_start(t);
    }
    if let Some(m) = step.rider_dead {
        track.causes = m;
    }
    if step.death_timer_end && !track.death_sent {
        track.death_sent = true;
        let m = track.causes;
        let c = DeathCauses {
            health: m.by_health,
            freezing: m.by_freezing,
            asphyxia: m.by_asphyxia,
            death_volume: m.by_death_volume,
            ..f.scenario
        };
        sp.death(&c);
    }
    if f.crashing != track.crashing {
        track.crashing = f.crashing;
        sp.crash(f.crashing);
    }
    for m in step.flushed.iter().flatten() {
        sp.trick_message(t, &trick_msg(m));
    }
    for &(advice, parameter) in step.advice.iter().flatten() {
        sp.hazard(advice, parameter, f.reverse_camera);
    }
    for m in step.collisions.iter().flatten() {
        sp.collision(m);
    }
    for _ in 0..step.splits {
        sp.split(t);
    }
    for m in step.passing.iter().flatten() {
        sp.passing(m);
    }
    if f.finished && !track.finished {
        log.push(format!("speech: RUN_END {:?}", f.run_end));
        if let Some(end) = &f.run_end {
            sp.run_end(end);
        }
    }
    track.finished = f.finished;
    sfx.speech_frame(&f.frame);
}

pub fn speech_enabled() -> bool {
    let mode = std::env::var("SSX_SPEECH").unwrap_or_default().to_ascii_lowercase();
    !matches!(mode.as_str(), "off" | "0" | "false")
}

pub fn drop_audio_helicopter(big_root: &std::path::Path, def: Option<&ssx_physics::event::EventDef>) -> u32 {
    use ssx_assets::sfx::speech::{DEFAULT_HELICOPTER, audio_helicopter};
    let heli = def.and_then(|d| d.helicopter(big_root).ok());
    heli.and_then(|c| audio_helicopter(big_root, &c).ok()).unwrap_or(DEFAULT_HELICOPTER)
}

pub fn speech_pilot(big_root: &std::path::Path, heli: u32) -> anyhow::Result<(i32, String)> {
    ssx_assets::sfx::speech::helicopter_pilot(big_root, heli)
}

pub fn speech_code(lang: ssx_ui::game::loc::Language) -> &'static str {
    use ssx_ui::game::loc::Language;
    match lang {
        Language::French => "fre",
        Language::German => "ger",
        Language::English | Language::Spanish | Language::Italian | Language::Japanese => "eng",
    }
}

#[derive(bevy::prelude::Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeechLanguage(&'static str);

impl SpeechLanguage {
    pub fn of(lang: Option<ssx_ui::game::loc::Language>) -> Self {
        let asked = std::env::var("SSX_SPEECH_LANG").ok();
        let asked = asked.and_then(|l| ["eng", "fre", "ger"].into_iter().find(|&code| code == l));
        SpeechLanguage(asked.unwrap_or_else(|| lang.map_or("eng", speech_code)))
    }

    pub fn code(self) -> &'static str {
        self.0
    }

    pub fn name(self) -> &'static str {
        match self.0 {
            "fre" => "French",
            "ger" => "German",
            _ => "English",
        }
    }
}

#[cfg(test)]
mod speech_language_tests {
    use super::*;
    use ssx_ui::game::loc::Language;

    #[test]
    fn the_text_language_picks_the_speech_the_disc_has() {
        assert_eq!(speech_code(Language::French), "fre");
        assert_eq!(speech_code(Language::German), "ger");
        for l in [Language::English, Language::Spanish, Language::Italian, Language::Japanese] {
            assert_eq!(speech_code(l), "eng", "{l:?}");
        }
    }
}

pub struct SpeechDrop<'a> {
    pub big_root: &'a std::path::Path,
    pub rider: &'a ssx_assets::sfx::RiderAudioInfo,
    pub track: &'a ssx_assets::sfx::TrackAudioInfo,
    pub pilot: (i32, String),
    pub kind: ssx_assets::sfx::speech::game::EventKind,
    pub drop: Option<u32>,
    pub deadly_descent: bool,
    pub rng: ssx_assets::sfx::speech::context::SpeechRandom,
    pub race: ssx_assets::sfx::speech::game::GameInfoRace,
    pub random: ssx_assets::career::random::Source,
    pub lang: SpeechLanguage,
    pub tuning: ssx_assets::sfx_game::AudioTuning,
}

impl SpeechDrop<'_> {
    pub fn setup(self) -> ssx_assets::sfx::speech::SpeechSetup {
        let bank = self.rider.speech_name.to_ascii_lowercase();
        let big_root = self.big_root;
        ssx_assets::sfx::speech::SpeechSetup {
            lang: self.lang.code().to_string(),
            rider: bank.to_string(),
            rider_id: self.rider.speech_id,
            pilot_id: self.pilot.0,
            pilot: self.pilot.1,
            region_id: self.track.region_id,
            kind: self.kind,
            deadly_descent: self.deadly_descent,
            rng: self.rng,
            race: self.race,
            random: self.random,
            drop_info: self
                .drop
                .and_then(|k| ssx_assets::sfx::speech::drop_audio_game_info(big_root, k).ok().flatten()),
            tuning: self.tuning,
        }
    }
}

pub fn nis_audio_type(name: &str) -> i32 {
    match name {
        "nis_avalanche_intro" => 2,
        "nis_heli_intro" | "nis_intro_long" => 1,
        "nis_snow_start_intro" => 3,
        "nis_deadly_descent_intro" => 5,
        _ => 0,
    }
}

pub fn event_nis_audio_type(big_root: &std::path::Path, scripts: &[String]) -> i32 {
    for s in scripts.iter().filter(|s| s.contains("eventtype_")) {
        let root = ssx_assets::content::script_overrides::ScriptRoot::Common;
        let Some(read) = ssx_assets::content::script_overrides::read(big_root, root, &format!("scripts/{s}")) else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(&read.source) else { continue };
        if let Some(at) = text.find("DO_SetNisAudioType(") {
            let rest = &text[at..];
            if let Some(name) = rest.split('"').nth(1) {
                return nis_audio_type(name);
            }
        }
    }
    0
}

#[derive(Clone, Debug, Default)]
pub struct IntroFrame {
    pub nis_message: Option<u8>,
    pub heli: Option<ssx_assets::sfx::heli::HeliTransform>,
    pub tags: Vec<String>,
}

struct NisScenes {
    assets: std::sync::Arc<ssx_physics::nis::IntroAssets>,
    tags: Vec<Vec<ssx_assets::sfx::nis::NisAudioTag>>,
}

impl NisScenes {
    fn index(i: &ssx_physics::nis::IntroState) -> usize {
        let cabin = i.assets.nis.cabin.len();
        match (i.cabin, i.scene) {
            (Some(c), _) => c.index,
            (None, ssx_physics::nis::Scene::Ready { .. }) => cabin,
            (None, ssx_physics::nis::Scene::Jump { .. }) => cabin + 1,
        }
    }

    fn load(big_root: &std::path::Path, i: &std::sync::Arc<ssx_physics::nis::IntroAssets>) -> anyhow::Result<Self> {
        let read;
        let db = match i.loaded.as_deref() {
            Some(db) => db,
            None => {
                read = ssx_assets::anim_db::AssetDb::load(
                    big_root,
                    &i.nis.bundles.iter().map(String::as_str).collect::<Vec<_>>(),
                )?;
                &read
            }
        };
        let scenes = i.nis.cabin.iter().map(|c| &c.scene).chain([&i.nis.ready, &i.nis.jump]);
        let tags = scenes
            .map(|scene| {
                let all = ssx_assets::sfx::nis::nis_audio_tags_in(db, &scene.sequence)?;
                Ok(all
                    .into_iter()
                    .filter(|t| {
                        t.role == ssx_assets::nis::ROLE_CHARACTER1 && t.system == ssx_assets::sfx::nis::ANT_TAGS_SYSTEM
                    })
                    .collect())
            })
            .collect::<anyhow::Result<_>>()?;
        Ok(Self { assets: i.clone(), tags })
    }
}

#[derive(Default)]
pub struct IntroAudio {
    pub audio_type: i32,
    big_root: std::path::PathBuf,
    scenes: Option<NisScenes>,
    tracker: Option<(usize, ssx_physics::tags::TagTracker)>,
    flow: u8,
    reported: (u8, bool),
    heli: Option<ssx_assets::sfx::heli::HeliTransform>,
}

impl IntroAudio {
    pub fn load(
        big_root: &std::path::Path,
        intro: Option<&std::sync::Arc<ssx_physics::nis::IntroAssets>>,
        scripts: &[String],
    ) -> anyhow::Result<Self> {
        Ok(Self {
            audio_type: event_nis_audio_type(big_root, scripts),
            big_root: big_root.to_path_buf(),
            scenes: intro.map(|i| NisScenes::load(big_root, i)).transpose()?,
            ..Self::default()
        })
    }

    pub fn heli(&self) -> Option<ssx_assets::sfx::heli::HeliTransform> {
        self.heli
    }

    pub fn reported(&self) -> (u8, bool) {
        self.reported
    }

    pub fn tags(&self) -> impl Iterator<Item = &ssx_assets::sfx::nis::NisAudioTag> {
        self.scenes.iter().flat_map(|s| s.tags.iter().flatten())
    }

    pub fn frame(&mut self, s: &RiderState, heli: Option<&ssx_physics::helicopter::Helicopter>) -> IntroFrame {
        use ssx_assets::sfx::heli::HeliTransform;
        let intro = s.start.as_ref().and_then(|l| l.intro.as_ref());
        if let Some(i) = intro
            && self.scenes.as_ref().is_none_or(|n| !std::sync::Arc::ptr_eq(&n.assets, &i.assets))
        {
            self.scenes = NisScenes::load(&self.big_root, &i.assets).ok();
            self.tracker = None;
        }
        let scenes =
            self.scenes.as_ref().filter(|n| intro.is_some_and(|i| std::sync::Arc::ptr_eq(&n.assets, &i.assets)));
        let k = intro.map(NisScenes::index);
        let active = s.start.is_some();
        let ready = intro.is_some_and(|i| i.in_ready_loop());
        let now = match (active, ready) {
            (false, _) => 0u8,
            (true, false) => 1,
            (true, true) => 2,
        };
        let message = match (now, self.flow) {
            (0, 1 | 2) => Some(3),
            (1 | 2, 0) => Some(1),
            (2, 1) => Some(2),
            _ => None,
        };
        let mut f = IntroFrame { nis_message: message, ..IntroFrame::default() };
        if self.flow == 0 && self.reported.0 != 0 {
            self.audio_type = 0;
        }
        let inside = intro.is_some_and(|i| i.assets.heli.is_ok() && i.signals().iter().any(|n| n == "BLN_InsideHeli"));
        self.reported = (self.flow, inside);
        self.flow = now;
        if let Some(h) = heli {
            let (q, p) = h.traj;
            self.heli = Some(HeliTransform::new(p.to_array(), [q.x, q.y, q.z, q.w], h.velocity.to_array()));
        }
        if let (Some(i), Some(k), Some(n)) = (intro, k, scenes) {
            if self.tracker.as_ref().is_none_or(|(sk, _)| *sk != k) {
                let windows: Vec<_> =
                    n.tags[k].iter().map(|t| ssx_physics::tags::TagWindow::new(t.time, t.duration, false)).collect();
                self.tracker = Some((k, ssx_physics::tags::TagTracker::new(&windows)));
            }
            if let Some((k, tr)) = self.tracker.as_mut()
                && tr.update(i.sequence_time(i.ticks()))
            {
                for (t, e) in tr.process() {
                    if e == ssx_physics::tags::TagEvent::Enter {
                        f.tags.push(n.tags[*k][t].name.clone());
                    }
                }
            }
        } else {
            self.tracker = None;
        }
        f.heli = self.heli;
        f
    }
}

pub fn nis_camera(s: &RiderState) -> Option<([f32; 3], [f32; 3])> {
    let intro = s.start.as_ref()?.intro.as_ref()?;
    let q = (s.traj_orientation * Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2)).normalize();
    let v = intro.camera((q, s.traj))?;
    Some((v.position.to_array(), (v.rotation * ssx_physics::Vec3::X).to_array()))
}

#[cfg(test)]
mod tests {
    use super::SpeechStep;

    #[test]
    fn the_rewind_test_holds_until_the_replay_runs_at_normal_speed() {
        use ssx_physics::rewind::{RewindState as S, RewindStep};
        let step = |state: S, active: bool, speed: f32, stopped_at_start: bool| RewindStep {
            physics: !active,
            next_dilation: 1.0,
            active,
            terminating: false,
            speed,
            stopped_at_start,
            state,
            delta_ticks: 2.0,
        };
        for (s, want) in [
            (step(S::Idle, false, 0.0, false), false),
            (step(S::PreRewind, false, 0.0, false), false),
            (step(S::Abort, false, 0.0, false), false),
            (step(S::Enter, true, -0.203, false), true),
            (step(S::Rewinding, true, -1.0, false), true),
            (step(S::Rewinding, true, 0.0, true), true),
            (step(S::Decelerate, true, -0.01, false), true),
            (step(S::Accelerate, true, 0.4, false), true),
            (step(S::Replay, true, 1.0, false), false),
            (step(S::Accelerate, false, 0.4, false), false),
        ] {
            assert_eq!(super::rewinding(&s), want, "{s:?}");
        }
    }

    #[test]
    fn a_carried_step_merges_into_the_next() {
        let carried = SpeechStep { race_start: true, death_timer_end: true, ..Default::default() };
        let next = SpeechStep { ..Default::default() };
        let m = SpeechStep::merge(Some(carried), Some(next)).expect("a step");
        assert!(m.race_start && m.death_timer_end);
        assert!(SpeechStep::merge(None, None).is_none());
        assert!(SpeechStep::merge(Some(carried), None).is_some());
    }

    fn post(entity: &str, event: &str, parameter: &str) -> ssx_physics::session::AudioPost {
        post_in(0, entity, event, parameter)
    }

    fn post_in(update: u32, entity: &str, event: &str, parameter: &str) -> ssx_physics::session::AudioPost {
        use ssx_physics::objectives::Name;
        ssx_physics::session::AudioPost {
            entity: Name::new(entity),
            event: Name::new(event),
            parameter: Name::new(parameter),
            update,
            rider_position: ssx_physics::Vec3::new(1.0, 2.0, 3.0),
        }
    }

    #[test]
    fn the_generic_sounds_follow_each_scripting_update() {
        use super::generic_messages;
        use ssx_assets::sfx_game::generic::{GenericLoop, GenericMode};
        use ssx_physics::executable::Executable;
        let first = [
            post_in(0, "Player1", "genericSfxLoopEvent", "sfxLoopEventType4"),
            post_in(0, "DropHeli", "genericSfxEvent", "sfxEventType0"),
            post_in(1, "Player1", "genericSfxEvent", "sfxEventType4"),
            post_in(1, "Player1", "genericSfxLoopEvent", "sfxLoopEventType4"),
        ];
        for exe in [Executable::DISC, Executable::TITLE_UPDATE_1_02] {
            assert!(generic_messages(&mut GenericLoop::default(), exe, &first, 2).is_empty());
        }
        let exe = Executable::TITLE_UPDATE_3_02;
        let mut state = GenericLoop::default();
        let m = generic_messages(&mut state, exe, &first, 2);
        let got: Vec<_> = m.iter().map(|m| (m.mode, m.id, m.position)).collect();
        assert_eq!(
            got,
            [(GenericMode::LoopStart, 58, [1.0, 2.0, 3.0]), (GenericMode::OneShot, 54, [1.0, 2.0, 3.0])],
            "the loop held through both updates"
        );
        let stop = generic_messages(&mut state, exe, &[], 1);
        assert_eq!(stop.iter().map(|m| (m.mode, m.id)).collect::<Vec<_>>(), [(GenericMode::LoopStop, 58)]);
        let late = [post_in(1, "Player1", "genericSfxLoopEvent", "sfxLoopEventType3")];
        assert_eq!(generic_messages(&mut state, exe, &late, 2).len(), 1);
        assert!(state.playing());
    }

    #[test]
    fn the_helicopters_advice_reaches_the_speech_in_order() {
        use super::{Advice, MAX_ADVICE, add_into, heli_advice};
        use ssx_formats::attrib::fnv1;
        let posts = [
            post("DropHeli", "adviseOfupcoming", "audUPkicker"),
            post("Player1", "adviseOfEntered", "audINwingsuit"),
            post("DropHeli", "moveToLocation", "audGotoChasm"),
            post("DropHeli", "adviseOfExited", "audEXtrees"),
        ];
        let got: Vec<_> = heli_advice(&posts).collect();
        assert_eq!(got, [(Advice::Upcoming, fnv1(b"audUPkicker")), (Advice::Exited, fnv1(b"audEXtrees"))]);
        let mut a = SpeechStep::default();
        assert_eq!(add_into(&mut a.advice, got.iter().copied()), 0);
        let mut b = SpeechStep::default();
        add_into(&mut b.advice, [(Advice::Entered, 7)].into_iter());
        let m = SpeechStep::merge(Some(a), Some(b)).expect("a step");
        let merged: Vec<_> = m.advice.iter().flatten().map(|x| x.0).collect();
        assert_eq!(merged, [Advice::Upcoming, Advice::Exited, Advice::Entered]);
        let mut full = SpeechStep::default();
        assert_eq!(add_into(&mut full.advice, std::iter::repeat_n((Advice::Entered, 1), MAX_ADVICE + 3)), 3);
    }

    #[test]
    fn the_collision_messages_go_out_while_the_race_flag_holds() {
        let mut b = super::BoarderTrack::default();
        assert!(!b.race_flag(true, false, false), "the race start's step: not yet");
        assert!(b.race_flag(false, false, false));
        assert!(b.race_flag(false, true, false), "the results' step still sends");
        assert!(!b.race_flag(false, false, false));
        b.race_flag(true, false, false);
        assert!(b.race_flag(false, false, true), "the death timer's end");
        assert!(!b.race_flag(false, false, false));
    }

    #[test]
    fn a_characters_racer_makes_its_object_then_reports_its_passes() {
        use super::{RivalAudio, RivalStep};
        let mut r = RivalAudio::default();
        assert_eq!(r.update(1, 5.0), RivalStep::Made);
        assert_eq!(r.update(1, 5.0), RivalStep::Updated(None), "the first test arms it");
        assert_eq!(r.update(1, -2.0), RivalStep::Updated(Some(2)));
        assert_eq!(r.update(1, 3.0), RivalStep::Updated(Some(1)));
        let mut ghost = RivalAudio::default();
        assert_eq!(ghost.update(2, 5.0), RivalStep::Nothing);
        assert_eq!(ghost.update(1, -5.0), RivalStep::Nothing, "latched without an object");
    }
}
