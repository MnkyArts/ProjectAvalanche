use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use glam::{Quat, Vec3};
use ssx_assets::career::geotags::{RIDE_GEOTAGS, geotag_key, pickup_value};
use ssx_assets::career::random::GameRandom;
use ssx_assets::track_objects::Placement;
use ssx_assets::track_objects::geotags::{GeotagController, offline_tier};
use ssx_assets::vault_db::{fnv1, with_track_db};
use ssx_formats::csvdb::Geotag;
use ssx_lua::game::controllers::{Controller, ControllerWorld, Phase, Track, TrackCall};
use ssx_lua::game::objectives::Name;

use crate::triggers::{IG_PLAYER, PLAYER_TOUCH_RADIUS, TriggerVolume, TriggerVolumeRecord};

mod online;
#[cfg(test)]
mod online_tests;
pub mod placing;
mod press;
pub mod trail;
mod walk;

pub use online::{GeotagSet, OnlineRide, SELF_SCHEMA, online_tier};

pub const MIN_SPACING_M: i32 = 100;

pub const DEFAULT_GEOTAG_SEED: u32 = 1;

#[derive(Clone, Debug, PartialEq)]
pub struct GeotagRecord {
    pub key: u64,
    pub row: Geotag,
    pub value: i64,
    pub tier: usize,
}

pub fn place(
    rows: &[Geotag],
    track_key: u32,
    collected: impl Fn(u64) -> bool,
    rng: &mut dyn GameRandom,
) -> Vec<GeotagRecord> {
    let mut list = records(rows, track_key, collected);
    thin(&mut list, RIDE_GEOTAGS, MIN_SPACING_M, rng);
    list
}

pub fn records(rows: &[Geotag], track_key: u32, collected: impl Fn(u64) -> bool) -> Vec<GeotagRecord> {
    rows.iter()
        .filter_map(|g| {
            let key = geotag_key(track_key, g.id);
            (!collected(key)).then(|| GeotagRecord {
                key,
                row: *g,
                value: i64::from(pickup_value(g.level, g.quality) as u32),
                tier: offline_tier(g.level),
            })
        })
        .collect()
}

pub trait Thinned {
    fn key(&self) -> u64;
    fn spacing_point(&self) -> Vec3;
}

impl Thinned for GeotagRecord {
    fn key(&self) -> u64 {
        self.key
    }

    fn spacing_point(&self) -> Vec3 {
        Vec3::from_array(self.row.position)
    }
}

pub fn thin(list: &mut Vec<GeotagRecord>, max: usize, spacing: i32, rng: &mut dyn GameRandom) {
    thin_with(list, max, spacing, rng, |_, _| true);
}

pub fn thin_with<T: Thinned>(
    list: &mut Vec<T>,
    max: usize,
    spacing: i32,
    rng: &mut dyn GameRandom,
    first_wins: impl Fn(&T, &T) -> bool,
) {
    let d2 = (spacing.wrapping_mul(spacing) as u32) as f32;
    let mut i = 0;
    while i < list.len() {
        let a = list[i].spacing_point();
        let mut j = i;
        let mut lost = false;
        while j < list.len() {
            let d = a - list[j].spacing_point();
            if list[j].key() != list[i].key() && d2 >= d.x * d.x + d.y * d.y + d.z * d.z {
                if first_wins(&list[i], &list[j]) {
                    list.remove(j);
                    continue;
                }
                lost = true;
                break;
            }
            j += 1;
        }
        if lost {
            list.remove(i);
        } else {
            i += 1;
        }
    }
    let n0 = list.len() as u32;
    let mut i = 0;
    while i < list.len() && list.len() > max {
        if rng.below(n0) as usize > max {
            list.remove(i);
        } else {
            i += 1;
        }
    }
    while list.len() > max {
        list.remove(0);
    }
}

#[derive(Clone, Debug)]
pub struct GeotagData {
    pub track: String,
    pub track_key: u32,
    pub rows: Vec<Geotag>,
    pub controller: GeotagController,
    pub volumes: Vec<TriggerVolumeRecord>,
    pub disc_total: usize,
    pub online: Option<OnlineObjects>,
}

#[derive(Clone, Debug)]
pub struct OnlineObjects {
    pub default_states: Vec<Option<String>>,
    pub volumes: Vec<TriggerVolumeRecord>,
}

impl GeotagData {
    pub fn load(big_root: &Path, track: &str) -> Result<Option<Self>> {
        use ssx_assets::track_objects::geotags as g;
        let Some(rows) = g::load_rows(big_root, track)? else { return Ok(None) };
        Self::with_rows(big_root, track, rows).map(Some)
    }

    pub fn load_online(big_root: &Path, track: &str) -> Result<Self> {
        use ssx_assets::track_objects::geotags as g;
        let rows = g::load_rows(big_root, track)?.unwrap_or_default();
        let mut data = Self::with_rows(big_root, track, rows)?;
        let assets = g::load_online(big_root, track)?;
        let volumes = collect_volumes(big_root, track, &assets)?;
        data.online = Some(OnlineObjects { default_states: assets.controller.default_states, volumes });
        Ok(data)
    }

    fn with_rows(big_root: &Path, track: &str, rows: Vec<Geotag>) -> Result<Self> {
        use ssx_assets::track_objects::geotags as g;
        let assets = g::load(big_root, track)?;
        let volumes = collect_volumes(big_root, track, &assets)?;
        Ok(GeotagData {
            track: track.to_string(),
            track_key: fnv1(&format!("{track}_track")),
            rows,
            controller: assets.controller,
            volumes,
            disc_total: g::disc_total(big_root).context("the geotag manifest")?,
            online: None,
        })
    }
}

fn collect_volumes(
    big_root: &Path,
    track: &str,
    assets: &ssx_assets::track_objects::geotags::GeotagAssets,
) -> Result<Vec<TriggerVolumeRecord>> {
    let volumes = with_track_db(big_root, track, |db| {
        assets
            .objects
            .iter()
            .map(|o| crate::spawn::trigger_volume_record(db, o.trigger_volume.0, o.trigger_volume.1))
            .collect::<Result<Vec<_>>>()
    })?;
    for (v, o) in volumes.iter().zip(&assets.objects) {
        anyhow::ensure!(
            v.name == assets.controller.collect_volume,
            "{}: volume {:?}, the controller tests {:?}",
            o.game_object,
            v.name,
            assets.controller.collect_volume
        );
    }
    Ok(volumes)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GeotagPhase {
    Idle,
    Collecting,
    PostCollected,
}

#[derive(Clone, Debug, PartialEq)]
enum GeotagInst {
    Bounce(f32),
    Move { start: Vec3, remaining: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum GeotagSource {
    Disc(GeotagRecord),
    Online(OnlineSpawn),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnlineSpawn {
    pub schema: usize,
    pub kind: u32,
    pub key: u64,
    pub position: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeotagObject {
    Offline(usize),
    Online(usize),
}

impl GeotagSource {
    pub fn object(&self) -> GeotagObject {
        match self {
            GeotagSource::Disc(r) => GeotagObject::Offline(r.tier),
            GeotagSource::Online(o) => GeotagObject::Online(o.schema),
        }
    }

    pub fn position(&self) -> Vec3 {
        match self {
            GeotagSource::Disc(r) => Vec3::from_array(r.row.position),
            GeotagSource::Online(o) => o.position,
        }
    }

    pub fn disc(&self) -> Option<&GeotagRecord> {
        match self {
            GeotagSource::Disc(r) => Some(r),
            GeotagSource::Online(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeotagEntity {
    pub source: GeotagSource,
    pub position: Vec3,
    pub rotation: Quat,
    pub controller: Controller,
    inst: std::collections::BTreeMap<u64, GeotagInst>,
    pub phase: GeotagPhase,
    pub collected: bool,
    pub pickups: u32,
    pub visible: bool,
    pub scale: f32,
    pub set: GeotagSet,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GeotagEvent {
    Touched { entity: usize },
    Collected { entity: usize, key: u64, id: u32, value: i64, tier: usize, position: Vec3, rotation: Quat },
    CollectedOnline { entity: usize, kind: u32, key: u64, schema: usize, position: Vec3, rotation: Quat },
    CollectedAgain { entity: usize, tier: usize, position: Vec3, rotation: Quat },
}

#[derive(Clone, Debug)]
pub struct GeotagRun {
    pub data: Arc<GeotagData>,
    pub entities: Vec<GeotagEntity>,
    pub result_list: Vec<i64>,
    pub shown: bool,
    pub events: Vec<GeotagEvent>,
    started: bool,
    pub online_collected: std::collections::BTreeSet<u64>,
    pub placing: Option<placing::Placing>,
    rewind: placing::Rewind,
}

impl GeotagRun {
    pub fn new(data: Arc<GeotagData>, collected: impl Fn(u64) -> bool, rng: &mut dyn GameRandom) -> Self {
        let records = place(&data.rows, data.track_key, collected, rng);
        Self::spawn(data, records.into_iter().take(RIDE_GEOTAGS).map(GeotagSource::Disc).collect())
    }

    pub fn spawn(data: Arc<GeotagData>, sources: Vec<GeotagSource>) -> Self {
        let mut run = GeotagRun {
            data,
            entities: Vec::new(),
            result_list: Vec::new(),
            shown: false,
            events: Vec::new(),
            started: false,
            online_collected: Default::default(),
            placing: None,
            rewind: Default::default(),
        };
        run.entities =
            sources.into_iter().map(|s| GeotagEntity::new(&run, s, GeotagSet::Geocache, 1.0)).collect::<Vec<_>>();
        run
    }

    pub fn credits(&self) -> i64 {
        i64::from(ssx_assets::career::geotags::result_list_sum(self.result_list.iter().map(|&v| v as u32)))
    }

    fn default_state(&self, e: &GeotagEntity) -> Option<Name> {
        let state = match e.source.object() {
            GeotagObject::Offline(t) => self.data.controller.default_states.get(t),
            GeotagObject::Online(s) => self.data.online.as_ref().and_then(|o| o.default_states.get(s)),
        };
        state.and_then(|s| s.as_deref()).map(Name::new)
    }

    pub fn volume(&self, e: &GeotagEntity) -> Option<TriggerVolume> {
        let pl = Placement {
            scale: [1.0; 3],
            rotation: e.rotation.to_array(),
            position: e.position.to_array(),
            unk: [1.0, 1.0, 1.0, 0.0, 0.0, 0.0],
        };
        let record = match e.source.object() {
            GeotagObject::Offline(t) => self.data.volumes.get(t),
            GeotagObject::Online(s) => self.data.online.as_ref().and_then(|o| o.volumes.get(s)),
        }?;
        Some(TriggerVolume::place(record, &pl))
    }

    pub fn update(&mut self, dt_s: f32, player: Vec3, world_hidden: bool) {
        self.events.clear();
        let show = !world_hidden;
        if show != self.shown {
            for e in &mut self.entities {
                let key = match &e.source {
                    GeotagSource::Disc(r) => r.key,
                    GeotagSource::Online(o) => o.key,
                };
                if e.set == GeotagSet::Geocache && show && self.online_collected.contains(&key) {
                    continue;
                }
                e.visible = show;
            }
            self.shown = show;
        }
        let first = !std::mem::replace(&mut self.started, true);
        for i in 0..self.entities.len() {
            let mut e = self.entities[i].clone();
            let mut controller = std::mem::replace(&mut e.controller, Controller::new(Default::default(), 0));
            let before = e.phase;
            {
                let mut w = GeotagWorld { run: self, e: &mut e, i, player };
                if first {
                    let default = w.run.default_state(w.e);
                    controller.set_state(default.as_ref(), &mut w);
                }
                controller.update(dt_s, &mut w);
            }
            e.phase = GeotagPhase::of(&controller);
            if before == GeotagPhase::Idle && e.phase != GeotagPhase::Idle {
                let at = self.events.iter().position(|ev| match ev {
                    GeotagEvent::Collected { entity, .. }
                    | GeotagEvent::CollectedAgain { entity, .. }
                    | GeotagEvent::CollectedOnline { entity, .. } => *entity == i,
                    GeotagEvent::Touched { .. } => false,
                });
                self.events.insert(at.unwrap_or(self.events.len()), GeotagEvent::Touched { entity: i });
            }
            e.controller = controller;
            self.entities[i] = e;
        }
    }

    pub fn reset_in_place(&mut self, player: Vec3) {
        let active = self.started;
        for i in 0..self.entities.len() {
            let mut e = self.entities[i].clone();
            let mut controller = std::mem::replace(&mut e.controller, Controller::new(Default::default(), 0));
            if active {
                controller.exit(&mut GeotagWorld { run: self, e: &mut e, i, player });
            }
            (e.position, e.rotation) = (e.source.position(), Quat::IDENTITY);
            if active {
                let default = self.default_state(&e);
                controller.set_state(default.as_ref(), &mut GeotagWorld { run: self, e: &mut e, i, player });
            }
            e.phase = GeotagPhase::of(&controller);
            e.controller = controller;
            self.entities[i] = e;
        }
    }
}

impl GeotagPhase {
    fn of(controller: &Controller) -> Self {
        let states = controller.states();
        if states.iter().any(|s| s == "PostCollected") {
            GeotagPhase::PostCollected
        } else if states.iter().any(|s| s == "Collecting") {
            GeotagPhase::Collecting
        } else {
            GeotagPhase::Idle
        }
    }
}

struct GeotagWorld<'a> {
    run: &'a mut GeotagRun,
    e: &'a mut GeotagEntity,
    i: usize,
    player: Vec3,
}

impl ControllerWorld for GeotagWorld<'_> {
    fn trigger_volume(&mut self, volume: &str, entity: &str, client: &str) -> Option<bool> {
        if entity != crate::controllers::PLAYER || client != "Touch" {
            return None;
        }
        let Some(v) = self.run.volume(self.e) else { return Some(false) };
        Some(
            (volume.is_empty() || v.name == volume)
                && v.interacts & IG_PLAYER != 0
                && v.overlaps_sphere(self.player, PLAYER_TOUCH_RADIUS),
        )
    }
    fn track(&mut self, c: TrackCall<'_>, phase: Phase) {
        let e = &mut *self.e;
        match (c.kind, phase) {
            (Track::TransformAnimation { rotate, bounce }, Phase::Update(dt)) => {
                if let Some(r) = rotate {
                    let half = r * dt * 0.5;
                    let q = Quat::from_xyzw(0.0, half.sin(), 0.0, half.cos());
                    e.rotation = (q * e.rotation).normalize();
                }
                if let Some((amplitude, speed)) = bounce {
                    let GeotagInst::Bounce(phi) = e.inst.entry(c.inst).or_insert(GeotagInst::Bounce(0.0)) else {
                        return;
                    };
                    let before = phi.sin().abs();
                    *phi += speed * dt;
                    e.position.y += amplitude * (phi.sin().abs() - before);
                }
            }
            (Track::MoveToEntity { time, .. }, Phase::Begin) => {
                e.inst.insert(c.inst, GeotagInst::Move { start: e.position, remaining: *time });
            }
            (Track::MoveToEntity { time, .. }, Phase::Update(dt)) => {
                if let Some(GeotagInst::Move { start, remaining }) = e.inst.get_mut(&c.inst) {
                    *remaining -= dt;
                    let p = self.player;
                    e.position = if *remaining > 0.0 { p + (*start - p) * (*remaining / time) } else { p };
                }
            }
            (Track::MoveToEntity { .. } | Track::TransformAnimation { .. }, Phase::End) => {
                e.inst.remove(&c.inst);
            }
            (Track::GeoCache, Phase::Begin) => {
                e.pickups += 1;
                let r = match &e.source {
                    GeotagSource::Disc(r) => r,
                    GeotagSource::Online(o) => {
                        (e.visible, e.collected) = (false, true);
                        let (entity, kind, key, schema) = (self.i, o.kind, o.key, o.schema);
                        let (position, rotation) = (e.position, e.rotation);
                        let ev = GeotagEvent::CollectedOnline { entity, kind, key, schema, position, rotation };
                        self.run.events.push(ev);
                        return;
                    }
                };
                if e.collected {
                    e.visible = false;
                    let (entity, tier, position, rotation) = (self.i, r.tier, e.position, e.rotation);
                    self.run.events.push(GeotagEvent::CollectedAgain { entity, tier, position, rotation });
                    return;
                }
                (e.visible, e.collected) = (false, true);
                self.run.result_list.push(r.value);
                self.run.events.push(GeotagEvent::Collected {
                    entity: self.i,
                    key: r.key,
                    id: r.row.id,
                    value: r.value,
                    tier: r.tier,
                    position: e.position,
                    rotation: e.rotation,
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx_assets::career::random::Mt19937;

    const SET: &str = r#"
local s = CreateStateSet( "GeoCache" )
local st = s:AddState( "Active" )
st:AddUpdateTrack( SubStateTrack( "Passive" ) )
st:AddUpdateTrack( SubStateTrack( "CollectionIdle" ) )
st = s:AddState( "Passive" )
local t = TransformAnimationTrack()
t:Rotate( 300.0 )
t:Bounce( 1.0, 4.0 )
st:AddUpdateTrack( t )
st = s:AddState( "CollectionIdle" )
local tr = st:AddTransition( "Collecting" )
tr:AddCondition( TriggerVolumeCondition( "world_geotag_collect_group", "Player1", "Touch" ) )
st = s:AddState( "Collecting" )
st:AddUpdateTrack( MoveToEntityTrack( "Player1", 0.25 ) )
st:AddUpdateTrack( SubStateTrack( "Collected" ), 0.25 )
tr = st:AddTransition( "PostCollected" )
tr:AddCondition( StateTimeCondition( 4.0 ) )
st = s:AddState( "Collected" )
st:AddEnterTrack( GeoCacheTrack( "x" ) )
st = s:AddState( "PostCollected" )
"#;

    pub(super) fn row(id: u32, x: f32, level: u32) -> Geotag {
        Geotag { id, quality: 1, level, position: [x, 0.0, 0.0] }
    }

    pub(super) fn data(rows: Vec<Geotag>) -> Arc<GeotagData> {
        let volume = TriggerVolumeRecord {
            name: "world_geotag_collect_group".into(),
            type_text: "collect".into(),
            shape: crate::triggers::SHAPE_BOX,
            scale: Vec3::splat(6.0),
            position: Vec3::new(0.0, 1.5, 0.0),
            orientation: Quat::IDENTITY,
        };
        Arc::new(GeotagData {
            track: "test".into(),
            track_key: 7,
            rows,
            controller: ssx_assets::track_objects::geotags::geotag_controller(crate::controllers::script_sets(
                "c.lua", SET,
            ))
            .expect("the test set"),
            volumes: vec![volume.clone(); 3],
            disc_total: 599,
            online: Some(OnlineObjects {
                default_states: [None, None, None, Some("Passive"), Some("Passive"), Some("Passive"), Some("Passive")]
                    .map(|s| s.map(str::to_string))
                    .to_vec(),
                volumes: vec![volume; 7],
            }),
        })
    }

    #[test]
    fn spacing_keeps_the_first_of_close_pairs_and_the_walk_keeps_25_in_order() {
        let rows = [row(1, 0.0, 5), row(2, 50.0, 6), row(3, 150.0, 8), row(4, 250.0, 1), row(5, 400.0, 2)];
        let mut rng = Mt19937::seeded(DEFAULT_GEOTAG_SEED);
        let kept = place(&rows, 7, |k| k == geotag_key(7, 5), &mut rng);
        assert_eq!(kept.iter().map(|r| r.row.id).collect::<Vec<_>>(), [1, 3]);
        assert_eq!(kept[0].tier, 0);
        assert_eq!((kept[0].tier, kept[1].tier, kept[1].value), (0, 2, 51_200));
        let many: Vec<Geotag> = (0..40).map(|i| row(i, i as f32 * 200.0, 4)).collect();
        let kept = place(&many, 7, |_| false, &mut rng);
        assert_eq!(kept.len(), RIDE_GEOTAGS);
        assert!(kept.windows(2).all(|w| w[0].row.id < w[1].row.id), "file order is kept");
    }

    #[test]
    fn a_geotag_spins_bounces_flies_to_the_rider_and_pays_once() {
        let mut rng = Mt19937::seeded(1);
        let mut run = GeotagRun::new(data(vec![row(9, 0.0, 6)]), |_| false, &mut rng);
        let dt = 1.0 / 30.0;
        let far = Vec3::new(0.0, 0.0, 50.0);
        for _ in 0..30 {
            run.update(dt, far, false);
        }
        let e = &run.entities[0];
        assert!(e.visible && e.phase == GeotagPhase::Idle);
        let (axis, angle) = e.rotation.to_axis_angle();
        assert!((axis.y.abs() - 1.0).abs() < 1e-4 && ((angle - 300f32.to_radians()).abs() < 1e-3));
        assert!((e.position.y - 4f32.sin().abs()).abs() < 1e-4, "y {}", e.position.y);
        let rider = Vec3::new(2.0, 1.0, 2.5);
        run.update(dt, rider, false);
        assert_eq!(run.events, [GeotagEvent::Touched { entity: 0 }]);
        let mut collected = Vec::new();
        for k in 0..130 {
            run.update(dt, rider, false);
            if run.events.iter().any(|ev| matches!(ev, GeotagEvent::Collected { .. })) {
                collected.push(k);
            }
        }
        assert_eq!(collected, [6]);
        assert_eq!(run.credits(), i64::from(pickup_value(6, 1)));
        assert_eq!(run.entities[0].phase, GeotagPhase::PostCollected);
        assert!(!run.entities[0].visible);
    }

    #[test]
    fn a_loop_reset_brings_a_collected_geotag_back_unpaid() {
        let mut rng = Mt19937::seeded(1);
        let mut run = GeotagRun::new(data(vec![row(9, 0.0, 6)]), |_| false, &mut rng);
        let dt = 1.0 / 30.0;
        let rider = Vec3::new(2.0, 1.0, 2.5);
        let mut collected = 0;
        for _ in 0..140 {
            run.update(dt, rider, false);
            collected += run.events.iter().filter(|ev| matches!(ev, GeotagEvent::Collected { .. })).count();
        }
        assert_eq!((collected, run.entities[0].phase, run.entities[0].pickups), (1, GeotagPhase::PostCollected, 1));
        assert!(run.entities[0].position.length() > 1.0, "flown off its record towards the rider");
        let paid = run.credits();
        run.reset_in_place(rider);
        let e = &run.entities[0];
        assert_eq!((e.position, e.rotation, e.phase), (Vec3::ZERO, Quat::IDENTITY, GeotagPhase::Idle));
        assert!(!e.visible, "the reset leaves the render flag (the GeoCache component's +0x20 is empty)");
        let mut events = Vec::new();
        for _ in 0..10 {
            run.update(dt, rider, false);
            events.extend(run.events.iter().cloned());
        }
        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!(events[0], GeotagEvent::Touched { entity: 0 });
        assert!(matches!(events[1], GeotagEvent::CollectedAgain { entity: 0, .. }), "{events:?}");
        assert_eq!((run.credits(), run.result_list.len(), run.entities[0].pickups), (paid, 1, 2));
    }

    #[test]
    fn the_flag_follows_the_world_render_switch_only_when_it_changes() {
        let mut rng = Mt19937::seeded(1);
        let mut run = GeotagRun::new(data(vec![row(1, 0.0, 2), row(2, 300.0, 9)]), |_| false, &mut rng);
        let (dt, far) = (1.0 / 30.0, Vec3::new(0.0, 0.0, 5_000.0));
        run.update(dt, far, true);
        assert!(run.entities.iter().all(|e| !e.visible));
        run.update(dt, far, false);
        assert!(run.entities.iter().all(|e| e.visible));
        run.entities[1].visible = false;
        run.update(dt, far, false);
        assert!(run.entities[0].visible && !run.entities[1].visible);
        run.update(dt, far, true);
        assert!(run.entities.iter().all(|e| !e.visible));
    }

    #[test]
    fn an_online_tag_hands_its_type_and_key_to_the_pickup_and_a_passive_one_is_never_touched() {
        let at = |x: f32| Vec3::new(x, 0.0, 0.0);
        let online = |schema, key, x| GeotagSource::Online(OnlineSpawn { schema, kind: 0, key, position: at(x) });
        let mut run = GeotagRun::spawn(data(vec![]), vec![online(2, 77, 0.0), online(3, 78, 300.0)]);
        assert_eq!(
            run.entities.iter().map(|e| e.source.object()).collect::<Vec<_>>(),
            [GeotagObject::Online(2), GeotagObject::Online(3)]
        );
        let dt = 1.0 / 30.0;
        let mut events = Vec::new();
        for rider in [at(2.0), at(302.0)] {
            for _ in 0..40 {
                run.update(dt, rider + Vec3::new(0.0, 1.0, 2.5), false);
                events.extend(run.events.iter().cloned());
            }
        }
        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!(events[0], GeotagEvent::Touched { entity: 0 });
        assert!(matches!(events[1], GeotagEvent::CollectedOnline { entity: 0, kind: 0, key: 77, schema: 2, .. }));
        assert_eq!((run.credits(), run.entities[1].phase, run.entities[1].pickups), (0, GeotagPhase::Idle, 0));
        let mut bare = (*data(vec![])).clone();
        bare.online = None;
        let mut run = GeotagRun::spawn(Arc::new(bare), vec![online(0, 5, 0.0)]);
        for _ in 0..40 {
            run.update(dt, at(2.0) + Vec3::new(0.0, 1.0, 2.5), false);
            assert!(run.events.is_empty());
        }
    }
}
