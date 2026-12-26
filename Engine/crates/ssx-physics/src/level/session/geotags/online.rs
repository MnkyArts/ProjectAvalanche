use std::collections::BTreeSet;
use std::sync::Arc;

use glam::{Quat, Vec3};

use ssx_assets::track_objects::geotags::placeable_schema;

use super::placing::{HIDDEN_AT, Link, PREVIEW_SCALE, Placing, Rewind, State, Ui};
use super::{GeotagData, GeotagEntity, GeotagRun, GeotagSource, OnlineSpawn};

pub const SELF_SCHEMA: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GeotagSet {
    #[default]
    Geocache,
    Placeable,
}

pub fn online_tier(kind: u32, option_1: u32, option_2: u32) -> usize {
    let level = match kind {
        0 => option_1,
        1 => option_2,
        _ => 0,
    };
    if level >= 9 {
        2
    } else if level >= 7 {
        1
    } else {
        0
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OnlineRide {
    pub own: Vec<OnlineSpawn>,
    pub preview_levels: Vec<u32>,
    pub sources: Vec<GeotagSource>,
    pub state: State,
    pub online_collected: BTreeSet<u64>,
    pub link: Link,
    pub tombstones: Option<crate::session::tombstones::OnlineStart>,
}

impl GeotagRun {
    pub fn spawn_online(data: Arc<GeotagData>, ride: OnlineRide) -> Self {
        let (first_preview, n_previews) = (ride.own.len(), ride.preview_levels.len());
        let own = ride.own.into_iter().map(|o| (GeotagSource::Online(o), GeotagSet::Placeable, 1.0));
        let previews = ride.preview_levels.iter().map(|&level| {
            let o = OnlineSpawn { schema: placeable_schema(level), kind: 0, key: 0, position: HIDDEN_AT };
            (GeotagSource::Online(o), GeotagSet::Placeable, PREVIEW_SCALE)
        });
        let drop = ride.sources.into_iter().map(|s| (s, GeotagSet::Geocache, 1.0));
        let mut run = Self::spawn(data, Vec::new());
        run.entities =
            own.chain(previews).chain(drop).map(|(s, set, scale)| GeotagEntity::new(&run, s, set, scale)).collect();
        run.online_collected = ride.online_collected;
        let mut placing = Placing::new(ride.state, (first_preview..first_preview + n_previews).collect());
        placing.link = ride.link;
        run.placing = Some(placing);
        run
    }

    pub fn set_link(&mut self, link: Link) {
        let Some(p) = self.placing.as_mut() else { return };
        let ended = p.link.connected && !link.connected;
        p.link = link;
        if ended {
            self.teardown();
        }
    }

    pub fn restart(&mut self) {
        if let Some(p) = self.placing.as_mut() {
            p.state.restart();
        }
    }

    pub fn manager_update(&mut self, dt_s: f32, player: Vec3) {
        let Some(p) = self.placing.as_mut() else { return };
        if p.a_held {
            p.press(&mut self.entities);
        }
        if dt_s > 0.0 && p.link.connected {
            p.update(player, self.rewind, dt_s, &mut self.entities);
        } else if !p.link.connected {
            p.ui = Some(Ui::ClearIfSet);
        }
    }

    pub fn teardown(&mut self) {
        for e in &mut self.entities {
            let online = matches!(e.source, GeotagSource::Online(o) if o.kind != 3);
            if e.set == GeotagSet::Placeable || online {
                (e.position, e.visible) = (HIDDEN_AT, false);
            }
        }
    }

    pub fn paid_online(&mut self, value: i64, key: Option<u64>) {
        self.result_list.push(value);
        if let Some(k) = key {
            self.online_collected.insert(k);
        }
    }

    pub fn rewind_seen(&mut self, active: bool, speed: f32) {
        self.rewind = Rewind { active, speed };
    }
}

impl GeotagEntity {
    pub(super) fn new(run: &GeotagRun, source: GeotagSource, set: GeotagSet, scale: f32) -> Self {
        GeotagEntity {
            position: source.position(),
            source,
            rotation: Quat::IDENTITY,
            controller: ssx_lua::game::controllers::Controller::new(
                run.data.controller.sets.clone(),
                run.data.controller.set,
            ),
            inst: Default::default(),
            phase: super::GeotagPhase::Idle,
            collected: false,
            pickups: 0,
            visible: false,
            scale,
            set,
        }
    }
}
