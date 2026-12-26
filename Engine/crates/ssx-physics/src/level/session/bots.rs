use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use glam::Vec3;
use ssx_formats::attrib::collection::{self, FieldData};
use ssx_formats::attrib::{Value, Vault, fnv1};
use ssx_formats::vmx;

use ssx_assets::career::random::GameRandom;

use crate::event::Rival;

pub const CLASS_BOT_CATCHUP: u32 = fnv1(b"bot_catchup");
pub const FIELD_CATCHUP_CURVE: u32 = 0xFC3D_2D7F;
pub const CATCHUP_NONE: u32 = fnv1(b"none");
pub const FIELD_UI_DROP_RIVAL_CHARACTERS: u32 = 0xC211_FF58;
pub const CLASS_CHARACTER: u32 = fnv1(b"character");
pub const CLASS_UI_DROP: u32 = fnv1(b"ui_drop");
pub const BOT_TINT: u32 = 0xFF05_B8F3;
pub const GENERIC_CHARACTER: u32 = fnv1(b"griff");
pub const GENERIC_TINT: u32 = 0xFF50_4E0C;
pub const CATCHUP_CLAMP_HEIGHT: f32 = 500.0;
pub const GHOST_COLLISION_DISTANCE: f32 = 0.75;

#[derive(Clone, Debug, PartialEq)]
pub struct CatchUpCurve {
    points: Vec<(f32, f32)>,
}

impl CatchUpCurve {
    pub fn new(points: Vec<(f32, f32)>) -> Result<Self, String> {
        if points.is_empty() || points.len() > 8 {
            return Err(format!("{} points (1 to the struct's 8)", points.len()));
        }
        ssx_assets::content::data::vault_records::check_catchup_points(&points)?;
        Ok(Self { points })
    }

    pub fn from_raw(b: &[u8]) -> Option<Self> {
        let f = |o: usize| b.get(o..o + 4).map(|w| f32::from_be_bytes([w[0], w[1], w[2], w[3]]));
        let n = u32::from_be_bytes(b.get(0x10..0x14)?.try_into().ok()?) as usize;
        if n == 0 || n > 8 {
            return None;
        }
        let points = (0..n).map(|k| Some((f(0x14 + 4 * k)?, f(0x34 + 4 * k)?))).collect::<Option<Vec<_>>>()?;
        Self::new(points).ok()
    }

    pub fn points(&self) -> &[(f32, f32)] {
        &self.points
    }

    pub fn eval(&self, x: f32) -> f32 {
        let p = &self.points;
        let n = p.len();
        if x.partial_cmp(&p[0].0) != Some(std::cmp::Ordering::Greater) {
            return p[0].1;
        }
        let Some(k) = p.iter().position(|q| x < q.0) else { return p[n - 1].1 };
        let ((_, ym), (x0, y0), (x1, y1), (_, y2)) = (p[k.saturating_sub(2)], p[k - 1], p[k], p[(k + 1).min(n - 1)]);
        let t = (x - x0) / (x1 - x0);
        let m1 = (y2 - y0) * 0.5;
        let m0 = (y1 - ym) * 0.5;
        let t2 = t * t;
        let a = -t.mul_add(2.0, -3.0);
        let t3 = t2 * t;
        let t2x3 = t2 * 3.0;
        let ay1 = a * y1;
        let h10 = -t2.mul_add(2.0, -t3);
        let h11 = t3 - t2;
        let h00 = t3.mul_add(2.0, -t2x3);
        let ay1t = ay1 * t;
        let h10 = h10 + t;
        let m1h11 = m1 * h11;
        let h00 = h00 + 1.0;
        let r = h10.mul_add(m0, m1h11);
        let r = h00.mul_add(y0, r);
        ay1t.mul_add(t, r)
    }
}

pub fn catch_up_factor(curve: Option<&CatchUpCurve>, lead: f32, height_left: f32, finished: bool) -> f32 {
    let f = match curve {
        Some(c) if !finished => c.eval(lead),
        _ => 1.0,
    };
    if height_left < CATCHUP_CLAMP_HEIGHT { held_to_unit(f) } else { f }
}

fn held_to_unit(f: f32) -> f32 {
    let fsel = |a: f32, b: f32, c: f32| if a >= 0.0 { b } else { c };
    let f = fsel(-f, 0.0, f);
    fsel(1.0 - f, f, 1.0)
}

pub fn descent_and_height_left(start_y: f32, end_y: f32, y: f32) -> (f32, f32) {
    let range = start_y - end_y;
    ((start_y - y).max(0.0).min(range), (y - end_y).max(0.0).min(range))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotRequest {
    pub ghost_id: i32,
    pub ghost_type: u32,
    pub start_slot: i32,
    pub character: u32,
    pub catchup: u32,
    pub racer_type: u32,
    pub racer_kind: u32,
    pub collision: bool,
    pub tint: u32,
    pub score: u32,
    pub name: RacerName,
}

pub const GHOST_TYPE_DISC: u32 = 5;
pub const GHOST_TYPE_SAVED: u32 = 4;
pub const GHOST_TYPE_FRIEND: u32 = 1;

impl BotRequest {
    pub fn identity_kind(&self) -> u32 {
        match self.racer_kind {
            1 => 1,
            2 => 3,
            _ => 2,
        }
    }

    pub fn is_rival(&self) -> bool {
        matches!(self.identity_kind(), 1 | 2)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RacerName {
    Character,
    Text(&'static str),
    Player(String),
}

pub fn racer_label_colour(tint: u32, alpha: f32) -> u32 {
    let [_, b1, b2, b3] = tint.to_be_bytes();
    let a = (alpha.clamp(0.0, 1.0) * 255.0) as u32;
    a << 24 | u32::from(b3) << 16 | u32::from(b2) << 8 | u32::from(b1)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RacerAlphaInputs {
    pub world_render_disabled: bool,
    pub outro_active: bool,
    pub explore: bool,
}

pub const RACER_ALPHA_DRAWN_ABOVE: f32 = f32::from_bits(0x3400_0000);

pub fn racer_alpha(
    racer_type: u32,
    fade: f32,
    ready_gate: bool,
    inputs: RacerAlphaInputs,
    in_nis: bool,
    clock_ms: u32,
) -> f32 {
    let gated = racer_type == EXPLORE_RACER_TYPE && !ready_gate;
    let player = inputs.world_render_disabled || (inputs.outro_active && !in_nis);
    let waiting = inputs.explore && clock_ms == 0;
    if gated || player || waiting { 0.0 } else { fade }
}

pub fn bot_requests(
    rival_characters: &[u32],
    rows: &[Rival],
    known: impl Fn(u32) -> bool,
    mut pick: impl FnMut(usize) -> usize,
) -> Vec<BotRequest> {
    let mut chosen = Vec::new();
    let mut take = |cands: Vec<&Rival>, chosen: &mut Vec<Rival>| match cands.len() {
        0 => {}
        1 => chosen.push(*cands[0]),
        n => chosen.push(*cands[pick(n).min(n - 1)]),
    };
    take(rows.iter().filter(|r| !known(r.character)).collect(), &mut chosen);
    for &c in rival_characters {
        take(rows.iter().filter(|r| r.character == c).collect(), &mut chosen);
    }
    chosen
        .into_iter()
        .map(|r| {
            let generic = !known(r.character);
            BotRequest {
                ghost_id: r.ghost_id,
                ghost_type: GHOST_TYPE_DISC,
                start_slot: r.starting_idx,
                character: if generic { GENERIC_CHARACTER } else { r.character },
                catchup: if generic { 0 } else { r.catchup },
                racer_type: if generic { 0 } else { 1 },
                racer_kind: 1,
                collision: !generic,
                tint: if generic { GENERIC_TINT } else { BOT_TINT },
                score: r.score,
                name: RacerName::Character,
            }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartDropRacers {
    Bots,
    ExploreGhosts,
    None,
}

pub fn start_drop_racers(event_type: crate::event::EventType, free_ride: bool) -> StartDropRacers {
    use crate::event::EventType;
    match event_type {
        EventType::RaceBots | EventType::TrickBots => StartDropRacers::Bots,
        EventType::RaceGhosts | EventType::TrickGhosts if !free_ride => StartDropRacers::ExploreGhosts,
        _ => StartDropRacers::None,
    }
}

pub const GLOBAL_EVENT_GAME_MODE: i64 = 3;

pub fn start_drop_runs(game_mode: i64) -> bool {
    game_mode != GLOBAL_EVENT_GAME_MODE
}

pub const EXPLORE_RACER_TYPE: u32 = 2;

pub fn explore_requests(def: &crate::event::EventDef) -> Vec<BotRequest> {
    def.ghost_board()
        .into_iter()
        .zip(ssx_assets::ghosts::MEDAL_LABELS)
        .map(|(g, medal)| {
            let row = g.row.and_then(|i| def.rivals.get(i));
            BotRequest {
                ghost_id: row.map_or(-1, |r| r.ghost_id),
                ghost_type: GHOST_TYPE_DISC,
                start_slot: row.map_or(0, |r| r.starting_idx),
                character: g.character,
                catchup: row.map_or(0, |r| r.catchup),
                racer_type: EXPLORE_RACER_TYPE,
                racer_kind: 1,
                collision: false,
                tint: BOT_TINT,
                score: row.map_or(0, |r| r.score),
                name: RacerName::Text(medal),
            }
        })
        .collect()
}

pub const OWN_GHOST_CHARACTER: u32 = fnv1(b"elise");

pub fn own_ghost_request(slot: usize) -> BotRequest {
    BotRequest {
        ghost_id: i32::try_from(slot).unwrap_or(-1),
        ghost_type: GHOST_TYPE_SAVED,
        start_slot: 0,
        character: OWN_GHOST_CHARACTER,
        catchup: 0,
        racer_type: 0,
        racer_kind: 0,
        collision: false,
        tint: GENERIC_TINT,
        score: 0,
        name: RacerName::Text("TXT_PERSONAL_BEST"),
    }
}

pub fn friend_ghost_request(ghost: i32, name: String) -> BotRequest {
    BotRequest { ghost_id: ghost, ghost_type: GHOST_TYPE_FRIEND, name: RacerName::Player(name), ..own_ghost_request(0) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BotClock {
    pub seconds: f32,
}

impl BotClock {
    pub fn advance(&mut self, speed: f32, dt_s: f32) {
        self.seconds = speed.mul_add(dt_s, self.seconds);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AvoidInputs {
    pub position: Vec3,
    pub velocity: Vec3,
    pub player_location: Vec3,
    pub player_velocity: Vec3,
}

pub fn playback_time_scale(scale: f32, avoid: Option<AvoidInputs>) -> (f32, bool) {
    let (target, rate) = match avoid {
        Some(a) => {
            let d = a.position - a.player_location;
            let w = a.velocity - a.player_velocity;
            let (dn, wn, vn) = (d.normalize_or_zero(), w.normalize_or_zero(), a.player_velocity.normalize_or_zero());
            let delta = if dn.dot(wn) < 0.0 { if dn.dot(vn) > 0.0 { 2.0 } else { -1.0 } } else { 0.0 };
            (1.0 + delta, 1.0 / (1.0 + 0.5 * d.length()))
        }
        None => (1.0, 0.1),
    };
    let diff = vmx::sub(target, scale);
    let size = vmx::abs(diff);
    let step = if vmx::gt(size, rate) { vmx::mul(vmx::mul(vmx::recip(size), diff), rate) } else { diff };
    let s = vmx::add(scale, step);
    (s, !vmx::gt(vmx::abs(vmx::sub(s, 1.0)), 1.192_092_9e-7))
}

// TODO(guess): the `Distance Filter`'s `Comparison` 2 read as "closer than" (its inputs unresolved) and the `GameState Compare` filter as passed; settle: `DistanceQueryFilterAsset`'s and `ValueCompareQueryFilterAsset`'s evaluation (the query runtime's kernels).
pub fn ghost_query(enabled: bool, bot_position: Vec3, bot_velocity: Vec3, player_position: Vec3) -> Option<Vec3> {
    if enabled {
        crate::guess_hit!();
    }
    (enabled && bot_position.distance(player_position) < GHOST_COLLISION_DISTANCE).then_some(bot_velocity)
}

fn read_pair(vlt: &Path) -> Result<(Vec<u8>, Vec<u8>)> {
    let bin = vlt.with_extension("bin");
    Ok((
        std::fs::read(vlt).with_context(|| format!("reading {}", vlt.display()))?,
        std::fs::read(&bin).with_context(|| format!("reading {}", bin.display()))?,
    ))
}

fn values(d: &FieldData) -> Vec<&Value> {
    match d {
        FieldData::Single(v) => vec![v],
        FieldData::Array(vs) => vs.iter().collect(),
    }
}

#[derive(Clone, Debug, Default)]
pub struct BotData {
    pub curves: HashMap<u32, CatchUpCurve>,
    pub characters: Vec<u32>,
    pub rival_characters: HashMap<u32, Vec<u32>>,
}

impl BotData {
    pub fn load(big_root: &Path) -> Result<Self> {
        let dir = big_root.join("bootcache/data/xenon/attribdb");
        let (cols, decoded, index) = ssx_assets::content::data::events::read_attribdb(big_root)?;
        let mut out = Self::default();
        for (i, c) in cols.iter().enumerate() {
            if c.class == CLASS_CHARACTER {
                out.characters.push(c.key);
                continue;
            }
            if c.class != CLASS_BOT_CATCHUP && c.class != CLASS_UI_DROP {
                continue;
            }
            let fields = collection::with_inherited(&cols, &decoded, &index, i)?;
            let field = |k: u32| fields.iter().find(|(_, f)| f.key == k).map(|(_, f)| &f.data);
            if c.class == CLASS_BOT_CATCHUP {
                if let Some(Value::Raw { bytes, .. }) =
                    field(FIELD_CATCHUP_CURVE).and_then(|d| values(d).first().copied())
                    && let Some(curve) = CatchUpCurve::from_raw(bytes)
                {
                    out.curves.insert(c.key, curve);
                }
            } else if let Some(d) = field(FIELD_UI_DROP_RIVAL_CHARACTERS) {
                let chars: Vec<u32> = values(d)
                    .into_iter()
                    .filter_map(|v| if let Value::Ref(r) = v { Some(r.collection) } else { None })
                    .filter(|&k| k != 0)
                    .collect();
                out.rival_characters.insert(c.key, chars);
            }
        }
        if let Ok((gv, gb)) = read_pair(&dir.join("ge_attribdb.vlt")) {
            let gvault = Vault::parse(&gv, &gb).context("parsing ge_attribdb.vlt")?;
            out.characters
                .extend(collection::collections(&gvault)?.iter().filter(|c| c.class == CLASS_CHARACTER).map(|c| c.key));
        }
        Ok(out)
    }
}

pub const CHARACTER_NAMES: [&str; 12] =
    ["alex", "eddie", "elise", "griff", "kaori", "mac", "moby", "psymon", "tane", "travis", "tyler", "zoe"];

pub fn character_name(key: u32) -> &'static str {
    CHARACTER_NAMES.iter().copied().find(|n| fnv1(n.as_bytes()) == key).unwrap_or("griff")
}

pub const DEFAULT_BOT_SEED: u32 = 1;

#[derive(Clone, Debug)]
pub struct Bot {
    pub request: BotRequest,
    pub replay: ssx_assets::ghosts::GhostReplay,
    pub playback: ssx_assets::ghosts::GhostPlayback,
    pub curve: Option<CatchUpCurve>,
    pub clock: BotClock,
    pub position: Vec3,
    pub velocity: Vec3,
    pub idle: Option<StartIdle>,
    pub pose: Option<ssx_assets::ghosts::GhostPose>,
    pub factor: f32,
    pub lead: f32,
    pub finish_ms: Option<u32>,
    pub removed: bool,
    pub kept: Option<Option<racers::KeptPin>>,
    pub ended: Option<f32>,
    pub slot: u32,
    pub entry: Option<racers::RacerEntry>,
    pub present: bool,
    pub trigger_wipeout: bool,
    pub player_is_grinding: bool,
    pub in_air: bool,
    pub avoid_grind_collision: bool,
    pub player_location: Vec3,
    pub player_velocity: Vec3,
    pub contacts: u32,
    pub wipeout: Option<wipeout::Wipeout>,
    pub warp: crate::helicopter::WarpState,
}

impl Bot {
    pub fn new(
        request: BotRequest,
        curve: Option<CatchUpCurve>,
        replay: ssx_assets::ghosts::GhostReplay,
        flow: Option<&wipeout::WipeoutFlow>,
        idle: Option<StartIdle>,
    ) -> Self {
        let position = idle.as_ref().map_or(Vec3::ZERO, StartIdle::position);
        Self {
            request,
            curve,
            replay,
            playback: ssx_assets::ghosts::GhostPlayback::new(),
            clock: BotClock::default(),
            position,
            velocity: Vec3::ZERO,
            idle,
            pose: None,
            factor: 1.0,
            lead: 0.0,
            finish_ms: None,
            removed: false,
            kept: None,
            ended: None,
            slot: 0,
            entry: None,
            present: false,
            trigger_wipeout: false,
            in_air: false,
            player_is_grinding: false,
            avoid_grind_collision: false,
            player_location: Vec3::ZERO,
            player_velocity: Vec3::ZERO,
            contacts: 0,
            wipeout: flow.map(wipeout::Wipeout::new),
            warp: crate::helicopter::WarpState::default(),
        }
    }
}

fn ghost_binding(s: &crate::rider::RiderState) -> Option<(&crate::nis::IntroState, crate::nis::Rt)> {
    let intro = s.start.as_ref()?.intro.as_ref()?;
    let (_, _, at) = intro.ghost()?;
    Some((intro, at))
}

pub const GHOST_GRINDING_DISTANCE: f32 = 20.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GhostLatches {
    pub hud_list: bool,
    pub ready_latch: bool,
}

impl GhostLatches {
    pub fn update(&mut self, race_start: bool, ready_loop: bool) -> Option<bool> {
        if race_start {
            self.hud_list = true;
        }
        if self.hud_list {
            return None;
        }
        self.ready_latch |= ready_loop;
        Some(self.ready_latch)
    }

    pub fn on_results(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Debug, Default)]
pub struct BotRace {
    pub bots: Vec<Bot>,
    pub own_request: Option<BotRequest>,
    pub leader_request: Option<BotRequest>,
    pub wipeout: Option<std::sync::Arc<wipeout::WipeoutFlow>>,
    pub idles: Option<std::sync::Arc<StartIdles>>,
    pub course: Option<crate::event::Course>,
    pub running: bool,
    pub ready_gate: bool,
    pub explore_mode: bool,
    pub forced_wipeout: Option<usize>,
    pub scores: Vec<u32>,
    pub live: Vec<live::LiveRacer>,
    pub live_slots: live::LiveSlots,
    pub storage: storage::GhostStorage,
    pub slots_made: u32,
    pub spawner: Option<spawner::Spawner>,
    pub streamed_rivals: rivals::StreamedRivals,
}

impl BotRace {
    pub fn load(
        big_root: &Path,
        level: RacerLevel,
        def: &crate::event::EventDef,
        data: &BotData,
        rng: &mut dyn GameRandom,
        course: Option<crate::event::Course>,
    ) -> (Self, Vec<String>) {
        let chars = data.rival_characters.get(&def.key).cloned().unwrap_or_default();
        let known = |c: u32| data.characters.contains(&c);
        let reqs = bot_requests(&chars, &def.rivals, known, |n| rng.below(n as u32) as usize);
        let scores = reqs.iter().map(|r| r.score).collect();
        Self::load_requests(big_root, level, reqs, scores, data, course)
    }

    pub fn for_event(
        big_root: &Path,
        level: RacerLevel,
        def: &crate::event::EventDef,
        data: &BotData,
        rng: &mut dyn GameRandom,
        course: Option<crate::event::Course>,
        free_ride: bool,
    ) -> Option<(Self, Vec<String>)> {
        match start_drop_racers(def.event_type?, free_ride) {
            StartDropRacers::Bots => Some(Self::load(big_root, level, def, data, rng, course)),
            StartDropRacers::ExploreGhosts => {
                Some(Self::load_requests(big_root, level, explore_requests(def), Vec::new(), data, course))
            }
            StartDropRacers::None => None,
        }
    }

    pub fn add_own_ghost(&mut self, request: BotRequest, replay: ssx_assets::ghosts::GhostReplay) -> Result<()> {
        self.own_request = Some(request.clone());
        let idle = self.racer_idle(&request)?;
        self.storage.take(&request, &replay)?;
        let bot = Bot::new(request, None, replay, self.wipeout.as_deref(), idle);
        self.bots.insert(0, bot);
        self.slot_made(0);
        Ok(())
    }

    fn racer_idle(&self, r: &BotRequest) -> Result<Option<StartIdle>> {
        self.idles.as_ref().map(|i| i.racer_idle(r)).transpose()
    }

    pub fn add_friend_ghost(&mut self, request: BotRequest, replay: ssx_assets::ghosts::GhostReplay) -> Result<()> {
        self.add_own_ghost(request, replay)
    }

    pub fn request_own_ghost(&mut self, request: BotRequest) {
        self.own_request = Some(request);
    }

    pub fn requests(&self) -> Vec<BotRequest> {
        let vacant = self.own_request.clone().filter(|_| self.own_vacant());
        let leader = self.leader_request.clone().filter(|_| self.leader_vacant());
        vacant.into_iter().chain(self.bots.iter().map(|b| b.request.clone())).chain(leader).collect()
    }

    pub fn request_racer(&self, k: usize) -> Option<(usize, &Bot)> {
        let i = k.checked_sub(usize::from(self.own_vacant()))?;
        self.bots.get(i).map(|b| (i, b))
    }

    fn own_vacant(&self) -> bool {
        self.own_request.as_ref().is_some_and(|r| self.bots.first().is_none_or(|b| b.request != *r))
    }

    pub fn friend_ghost(&self) -> Option<i32> {
        let r = self.own_request.as_ref().filter(|r| r.ghost_type == GHOST_TYPE_FRIEND)?;
        Some(r.ghost_id)
    }

    pub fn ghosts_module_reloaded(&mut self) -> bool {
        let leader = self.remove_leader_ghost();
        let own = self.own_request.clone();
        let mut storage = std::mem::take(&mut self.storage);
        storage.release();
        self.forget_racers(|b| own.as_ref() == Some(&b.request) || storage.take(&b.request, &b.replay).is_ok());
        self.storage = storage;
        leader
    }

    pub fn own_ghost_slot(&self) -> Option<usize> {
        let r = self.own_request.as_ref().filter(|r| r.ghost_type == GHOST_TYPE_SAVED)?;
        usize::try_from(r.ghost_id).ok()
    }

    pub fn reload_own_ghost(&mut self, replay: Option<ssx_assets::ghosts::GhostReplay>) -> Result<()> {
        let Some(request) = self.own_request.clone() else { return Ok(()) };
        self.forget_racers(|b| b.request != request);
        if let Some(replay) = replay {
            let idle = self.racer_idle(&request)?;
            self.storage.take(&request, &replay)?;
            let bot = Bot::new(request, None, replay, self.wipeout.as_deref(), idle);
            self.bots.insert(0, bot);
            self.slot_made(0);
        }
        Ok(())
    }

    pub fn load_requests(
        big_root: &Path,
        level: RacerLevel,
        reqs: Vec<BotRequest>,
        scores: Vec<u32>,
        data: &BotData,
        course: Option<crate::event::Course>,
    ) -> (Self, Vec<String>) {
        let (mut bots, mut problems) = (Vec::new(), Vec::new());
        let mut listed = Vec::new();
        for r in reqs {
            let (kind, id) = (r.ghost_type, r.ghost_id);
            let twice = id != -1 && kind != 0;
            if !storage::enter_list(&mut listed, r) && twice {
                problems.push(format!("ghost request {{{kind}, {id}}}: in the request list already (0x8247C258)"));
            }
        }
        let reqs = listed;
        let db = ssx_assets::anim_db::AssetDb::load(big_root, &[ssx_assets::rig_anim::RIG_BUNDLE]);
        let flow = db.as_ref().map_err(|e| anyhow::anyhow!("{e:#}")).and_then(wipeout::WipeoutFlow::load);
        let flow = match flow {
            Ok(f) => Some(std::sync::Arc::new(f)),
            Err(e) => {
                problems.push(format!("sf_ghost_wipeout: {e:#}"));
                None
            }
        };
        let floats = ssx_assets::rig_anim::float_dofs(big_root);
        let idles = match (&db, &floats) {
            (Ok(db), Ok(floats)) => {
                let (idles, failed) = StartIdles::load(big_root, level, db, floats, &reqs);
                problems.extend(failed);
                idles
            }
            (Err(e), _) | (_, Err(e)) => {
                problems.push(format!("the racers' idles: {e:#}"));
                std::sync::Arc::new(StartIdles::default())
            }
        };
        let mut storage = storage::GhostStorage::default();
        // PORT(choice): the disc ghosts take their buffers in the requests' order, before a drop screen's own or friend's
        // ghost (the shell's load after the level's, `Self::add_own_ghost`) and a Global Event's leader (after the start's
        // answer): the port reads its files one after another on the level's loading thread. The console started every
        // request's load at once (`GhostCache_Update` state 2) and a buffer went to each load as it ended
        // (`GhostManager_LoadGhostFile` 0x824B7480; the disc reads polled in the list's order, state 3 / 0x8253F5F0), so
        // which of more than four ghosts got none followed the reads' timing. A disc event requests at most four: a bot
        // event a generic row and three rival characters, an explore drop three medal ghosts and the picked row.
        for r in reqs {
            let idle = match idles.racer_idle(&r) {
                Ok(i) => i,
                Err(e) => {
                    problems.push(format!("bot ghost {}: {e:#}", r.ghost_id));
                    continue;
                }
            };
            match ssx_assets::ghosts::GhostReplay::load(big_root, r.ghost_id as u32) {
                Ok(replay) => match storage.take(&r, &replay) {
                    Ok(()) => {
                        let curve = data.curves.get(&r.catchup).cloned();
                        bots.push(Bot::new(r, curve, replay, flow.as_deref(), Some(idle)));
                    }
                    Err(full) => problems.push(format!("bot ghost {}: {full}", r.ghost_id)),
                },
                Err(e) => problems.push(format!("bot ghost {}: {e:#}", r.ghost_id)),
            }
        }
        let idles = Some(idles);
        let mut race = Self { bots, wipeout: flow, idles, course, scores, storage, ..Self::default() };
        for i in 0..race.bots.len() {
            race.slot_made(i);
        }
        (race, problems)
    }

    pub fn step(
        &mut self,
        s: &mut crate::rider::RiderState,
        race_start: bool,
        sim_dt_s: f32,
        feed_dt_s: f32,
        graph_ticks: f32,
    ) {
        for b in &mut self.bots {
            let _no_request = b.warp.game_loop();
        }
        if race_start {
            self.running = true;
            for b in &mut self.bots {
                b.clock = BotClock::default();
            }
        }
        if !self.running {
            let bound = ghost_binding(s).is_some();
            for (_, b) in self.bots.iter_mut().enumerate().filter(|(k, _)| !(bound && *k == 0)) {
                if let Some(idle) = b.idle.as_mut() {
                    let warped;
                    (b.position, warped) = idle.update(graph_ticks);
                    b.warp.this_frame |= warped;
                }
            }
            return;
        }
        let course = self.course.unwrap_or(crate::event::Course { start_y: 0.0, end_y: -1.0 });
        let (player_descent, _) = descent_and_height_left(course.start_y, course.end_y, s.traj.y);
        let grinding = s.grind.is_grinding();
        let mut contact = None;
        let forced = self.forced_wipeout.take();
        for (k, b) in self.bots.iter_mut().enumerate().filter(|(_, b)| b.playing()) {
            let (descent, height_left) = descent_and_height_left(course.start_y, course.end_y, b.position.y);
            b.lead = descent - player_descent;
            b.factor = catch_up_factor(b.curve.as_ref(), b.lead, height_left, b.finish_ms.is_some());
            let speed = if b.entry.is_some() {
                let scale = b.wipeout.as_ref().and_then(wipeout::Wipeout::time_scale_override);
                scale.map_or(b.factor, |scale| scale * b.factor)
            } else {
                1.0
            };
            let before = b.clock.seconds;
            b.clock.advance(speed, feed_dt_s);
            if b.playback.update_at(&b.replay, b.clock.seconds) == ssx_assets::ghosts::Feed::Ended {
                b.end_playback(before);
                if b.removed
                    && let Some(pose) = b.playback.pose(&b.replay)
                {
                    b.position = Vec3::from_array(pose.trajectory_position);
                    b.velocity = Vec3::from_array(pose.velocity);
                    b.in_air = pose.flags & ssx_formats::ghost::FLAG_IN_AIR != 0;
                    b.pose = Some(pose);
                }
                continue;
            }
            if let Some(pose) = b.playback.pose(&b.replay) {
                b.position = Vec3::from_array(pose.trajectory_position);
                b.velocity = Vec3::from_array(pose.velocity);
                b.in_air = pose.flags & ssx_formats::ghost::FLAG_IN_AIR != 0;
                b.pose = Some(pose);
            }
            if let Some(w) = b.wipeout.as_mut().filter(|_| b.playback.ring().len() >= 2) {
                // TODO(guess): the ghost's velocity operand (rig set +0x58 entry +0x30) is taken as the replayed `VEC_Velocity`: the avoid branch of `RewindPlayback_GhostPose` 0x82C652B0 (0x82C65548…0x82C65930) takes `w` = that − `VEC_PlayerVelocity` beside `d` = rig set +0x44 entry +0x20 (the trajectory position) − `VEC_PlayerLocation`; settle: the rig set's writer.
                crate::guess_hit!();
                let avoid = (b.player_is_grinding && b.avoid_grind_collision).then_some(AvoidInputs {
                    position: b.position,
                    velocity: b.velocity,
                    player_location: b.player_location,
                    player_velocity: b.player_velocity,
                });
                (w.time_scale, w.override_time_scale) = playback_time_scale(w.time_scale, avoid);
            }
            b.avoid_grind_collision = b.position.distance(s.traj) < GHOST_GRINDING_DISTANCE;
            b.player_is_grinding = grinding && b.avoid_grind_collision;
            if b.avoid_grind_collision {
                (b.player_location, b.player_velocity) = (s.traj_cached, s.traj_velocity);
            }
            b.trigger_wipeout = false;
            if let Some(v) = ghost_query(b.request.collision, b.position, b.velocity, s.traj) {
                b.trigger_wipeout = true;
                b.contacts += 1;
                contact = Some(v);
            }
            if forced == Some(k) {
                b.trigger_wipeout = true;
            }
            if let (Some(w), Some(flow)) = (b.wipeout.as_mut(), self.wipeout.as_deref()) {
                w.update(flow, b.trigger_wipeout, b.player_is_grinding, b.in_air, sim_dt_s * 60.0);
            }
        }
        if contact.is_some() {
            s.ghost_impact = contact;
        }
    }

    pub fn reset(&mut self) {
        (self.running, self.ready_gate) = (false, false);
        if let Some(sp) = self.spawner.as_mut() {
            sp.teardown();
        }
        self.slots_made = 0;
        for b in &mut self.bots {
            b.slot = 0;
            b.clock = BotClock::default();
            (b.playback, b.pose) = (ssx_assets::ghosts::GhostPlayback::new(), None);
            if let Some(idle) = b.idle.as_mut() {
                idle.reset();
            }
            b.position = b.idle.as_ref().map_or(Vec3::ZERO, StartIdle::position);
            (b.velocity, b.factor, b.lead, b.finish_ms, b.removed) = (Vec3::ZERO, 1.0, 0.0, None, false);
            (b.kept, b.ended, b.entry, b.present) = (None, None, None, false);
            (b.trigger_wipeout, b.player_is_grinding, b.contacts) = (false, false, 0);
            (b.avoid_grind_collision, b.player_location, b.player_velocity) = (false, Vec3::ZERO, Vec3::ZERO);
            b.wipeout = self.wipeout.as_deref().map(wipeout::Wipeout::new);
            b.warp = crate::helicopter::WarpState::default();
        }
        for i in 0..self.bots.len() {
            if self.own_request.as_ref() != Some(&self.bots[i].request) {
                self.slot_made(i);
            }
        }
    }

    pub fn after_scene(&mut self, s: &crate::rider::RiderState) {
        if let Some((intro, (_, p))) = ghost_binding(s)
            && let Some(b) = self.bots.first_mut()
        {
            crate::nis::apply_warp_tags(intro.node_game_state_events(), &mut b.warp.this_frame);
            if !self.running {
                b.position = p;
            }
        }
        for b in &mut self.bots {
            b.warp.end_step();
        }
    }

    pub fn racers(&self, w: &crate::rider::World) -> [Option<crate::event::RacerInput>; crate::event::MAX_RACERS] {
        let mut out = [None; crate::event::MAX_RACERS];
        let set = &w.triggers;
        let touches_end = |p: Vec3| {
            set.touching(p, crate::triggers::PLAYER_TOUCH_RADIUS, crate::triggers::IG_GHOST)
                .any(|i| set.volumes[i].name == "end")
        };
        for (k, id) in self.live_slots.occupants() {
            if let Some(r) = self.live.iter().find(|r| r.id == id) {
                out[k] = Some(crate::event::RacerInput {
                    y: Some(r.position.y),
                    touching_end: touches_end(r.position),
                    points: 0.0,
                    trigger_wipeout: false,
                    in_air: r.in_air,
                });
            }
        }
        for (k, b) in self.bots.iter().take(crate::event::MAX_RACERS).enumerate() {
            let touching_end = !b.removed && touches_end(b.position);
            out[k] = Some(crate::event::RacerInput {
                y: Some(b.position.y),
                touching_end,
                points: b.playback.points(),
                trigger_wipeout: b.trigger_wipeout,
                in_air: b.in_air,
            });
        }
        for (k, entry) in self.streamed_rival_slots() {
            out[k] = Some(self.streamed_rivals.input(entry, touches_end));
        }
        out
    }
}

pub mod idle;
mod leader;
pub mod live;
pub mod racers;
pub mod ribbon;
pub mod rivals;
pub mod spawner;
pub mod storage;
pub mod wipeout;

pub use idle::{RacerLevel, StartIdle, StartIdles};
pub use leader::{GHOST_TYPE_LIVE_EVENT, leader_ghost_request};
pub use racers::{FADE_STEP_S, KeptPin, RACER_POOL, RACER_SPHERE_RADIUS, RacerEntry, RacersView};

#[cfg(test)]
mod tests;
