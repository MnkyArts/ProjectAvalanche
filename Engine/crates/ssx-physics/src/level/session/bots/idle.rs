use std::sync::Arc;

use glam::{Quat, Vec3};
use ssx_assets::ghosts::GhostIdle;

use super::BotRequest;

#[derive(Clone, Copy)]
pub struct RacerLevel<'a> {
    pub track: Option<&'a str>,
    pub starts: Option<&'a crate::spawn::DropStart>,
    pub world: &'a crate::rider::World,
}

#[derive(Clone, Debug)]
pub struct StartIdle {
    graph: GhostIdle,
    offset: Vec3,
    orientation: Quat,
    warp: crate::tags::TagTracker,
}

impl StartIdle {
    pub fn new(graph: GhostIdle, offset: Vec3, orientation: Quat) -> Self {
        let warp = crate::tags::TagTracker::new(&[crate::levelstart::IDLE_WARP_WINDOW]);
        Self { graph, offset, orientation, warp }
    }

    pub fn position(&self) -> Vec3 {
        Vec3::from_array(self.graph.placed(self.offset.to_array(), self.orientation.to_array()))
    }

    pub fn update(&mut self, dt_ticks: f32) -> (Vec3, bool) {
        let before = self.graph.elapsed();
        self.graph.update(dt_ticks);
        let (mut warped, mut saved) = (false, false);
        if self.warp.update(before) {
            for (_, e) in self.warp.process() {
                crate::levelstart::IDLE_WARP_TAG.on(e, &mut warped, &mut saved);
            }
        }
        (self.position(), warped)
    }

    pub fn elapsed(&self) -> f32 {
        self.graph.elapsed()
    }

    pub fn frame(&self) -> (Vec3, Quat) {
        (self.offset, self.orientation)
    }

    pub fn reset(&mut self) {
        self.graph.reset();
        self.warp = crate::tags::TagTracker::new(&[crate::levelstart::IDLE_WARP_WINDOW]);
    }
}

#[derive(Clone, Debug, Default)]
pub struct StartIdles {
    hologram: Option<GhostIdle>,
    characters: Vec<(u32, GhostIdle)>,
    slots: Vec<(Vec3, Quat)>,
}

impl StartIdles {
    pub fn load(
        big_root: &std::path::Path,
        level: RacerLevel,
        db: &ssx_assets::anim_db::AssetDb,
        floats: &[String],
        requests: &[BotRequest],
    ) -> (Arc<Self>, Vec<String>) {
        let mut problems = Vec::new();
        let world = level.world;
        let slots = level.starts.map_or_else(Vec::new, |d| {
            (0..d.slots.len())
                .filter_map(|i| d.slot(i))
                .map(|(p, q)| (crate::levelstart::offset_level_start(world, p).unwrap_or(p), q))
                .collect()
        });
        let idle = |rig: anyhow::Result<ssx_assets::ghosts::GhostRig>| rig.and_then(|r| GhostIdle::new(db, &r, floats));
        let hologram = match idle(ssx_assets::ghosts::load_ghost_rig(big_root, level.track)) {
            Ok(g) => Some(g),
            Err(e) => {
                problems.push(format!("the hologram racers' idle: {e:#}"));
                None
            }
        };
        let mut characters: Vec<(u32, GhostIdle)> = Vec::new();
        for r in requests.iter().filter(|r| !is_hologram(r)) {
            if characters.iter().any(|(c, _)| *c == r.character) {
                continue;
            }
            let name = super::character_name(r.character);
            match idle(ssx_assets::ghosts::load_bot_rig(big_root, level.track, name)) {
                Ok(g) => characters.push((r.character, g)),
                Err(e) => problems.push(format!("{name}'s idle: {e:#}")),
            }
        }
        (Arc::new(Self { hologram, characters, slots }), problems)
    }

    pub fn load_alone(
        big_root: &std::path::Path,
        level: RacerLevel,
        requests: &[BotRequest],
    ) -> anyhow::Result<(Arc<Self>, Vec<String>)> {
        let db = ssx_assets::anim_db::AssetDb::load(big_root, &[ssx_assets::rig_anim::RIG_BUNDLE])?;
        let floats = ssx_assets::rig_anim::float_dofs(big_root)?;
        Ok(Self::load(big_root, level, &db, &floats, requests))
    }

    pub fn racer_idle(&self, r: &BotRequest) -> anyhow::Result<StartIdle> {
        // PORT(choice): a request whose start slot the drop does not have (a package's rival row) gets no idle, so no
        // racer (the caller lists it); the console reads the slot list unchecked at the row's `startingidx` × 0x30
        // (`GameMode_BuildBotRequests` 0x8247EE5C…0x8247EE80, `GameMode_BuildExploreGhostRequests` 0x82480A74…0x82480A9C).
        let slot = usize::try_from(r.start_slot).ok().and_then(|i| self.slots.get(i));
        let &(offset, orientation) = slot.ok_or_else(|| {
            anyhow::anyhow!("start slot {} is not one of the drop's {} slots", r.start_slot, self.slots.len())
        })?;
        let graph = if is_hologram(r) {
            self.hologram.clone().ok_or_else(|| anyhow::anyhow!("the hologram's idle did not load"))?
        } else {
            let found = self.characters.iter().find(|(c, _)| *c == r.character).map(|(_, g)| g.clone());
            found.ok_or_else(|| anyhow::anyhow!("{}'s idle did not load", super::character_name(r.character)))?
        };
        Ok(StartIdle::new(graph, offset, orientation))
    }
}

fn is_hologram(r: &BotRequest) -> bool {
    r.racer_type == 0
}
