use ssx_assets::ghosts::GhostPose;
use ssx_assets::ghosts::playback::PoseEntry;
use ssx_physics::Vec3;
use ssx_physics::session::bots::spawner::{
    Effect, NOTIFIED_KIND, NOTIFIED_PRIORITY, NOTIFIED_RACER_TYPE, NetRecord, SPAWNER_FLAGS, Spawner,
};

use super::records::{self, Ask, Tag};
use super::{BigWorld, Online};

fn pose_entry(time: f32, payload: &[u8]) -> Option<PoseEntry> {
    let block = records::pose_block(payload)?;
    Some(PoseEntry { time, pose: GhostPose::of(&block) })
}

impl BigWorld {
    pub fn spawner_sync(&mut self, sp: &mut Spawner) {
        if self.spawner_controller.replace(self.controller) != Some(self.controller) {
            sp.release_all();
        }
        self.synced = true;
        for key in self.owner.take_gmpy_resets() {
            sp.clear_ring(key);
        }
        sp.records = (self.owner.records().iter())
            .filter(|r| r.flags & records::FLAG_STREAMED != 0)
            .map(|r| NetRecord {
                key: r.key,
                sender: r.sender,
                flags: r.flags,
                priority: NOTIFIED_PRIORITY,
                racer_type: NOTIFIED_RACER_TYPE,
                kind: NOTIFIED_KIND,
                character: r.word,
                position: Vec3::from_array(r.position),
                mask: r.mask,
            })
            .collect();
        let held: Vec<u32> = (sp.bound())
            .filter_map(|(h, _)| match h {
                ssx_physics::session::bots::spawner::Holder::Record(k) => Some(k),
                ssx_physics::session::bots::spawner::Holder::Racer(_) => None,
            })
            .filter(|k| sp.records.binary_search_by_key(k, |r| r.key).is_err())
            .collect();
        for key in held {
            sp.release_record(key);
        }
        let now = self.tick();
        sp.clock = self.session().map_or(0.0, |s| s.clock(now));
        sp.head_to_head = self.session().is_some_and(|s| s.head_to_head);
        sp.session = self.session().is_some();
        for t in self.poses.drain(..) {
            if let Some(entry) = pose_entry(t.time, &t.payload) {
                sp.push_pose(t.key, entry);
            }
        }
    }

    pub fn spawner_apply(&mut self, online: &mut dyn Online, sp: &mut Spawner) {
        let friends = self.session().map(|s| s.friends.clone()).unwrap_or_default();
        let wanted = |user: u64| friends.binary_search_by_key(&user, |&(u, _)| u).is_ok();
        let mut asks = Vec::new();
        let mut streams: Vec<Vec<records::StreamPair>> = Vec::new();
        for effect in sp.take_effects() {
            match effect {
                Effect::Mask { key, mask } => {
                    self.owner.set_mask(key, mask);
                }
                Effect::ResetGmpy { key } => self.owner.reset_gmpy_of(key),
                Effect::Streams(pairs) => {
                    streams
                        .push(pairs.into_iter().map(|(player, mask)| records::StreamPair { player, mask }).collect());
                }
                Effect::Silent { key } => self.owner.far_silent(key, &wanted, &mut asks),
                Effect::Bound { key, .. } => {
                    let held: Vec<PoseEntry> = (self.owner.record(key))
                        .and_then(|r| r.store(Tag::Gmpy))
                        .map(|s| s.samples().filter_map(|(t, p)| pose_entry(t, p)).collect())
                        .unwrap_or_default();
                    for entry in held {
                        sp.push_pose(key, entry);
                    }
                }
            }
        }
        for r in &sp.records {
            self.owner.set_spawner_flags(r.key, r.flags, SPAWNER_FLAGS);
        }
        let Some(session) = self.session_mut() else { return };
        for pairs in streams {
            session.update_streams(online, &pairs);
        }
        for ask in asks {
            match ask {
                Ask::Stream(player) => session.update_streams(online, &[records::StreamPair { player, mask: 1 }]),
                Ask::Refuse(player) => session.reject(online, player),
            }
        }
    }
}

impl super::super::LiveEvents {
    pub fn spawner_roster(&mut self, sp: &mut Spawner) {
        if sp.roster_taken.0 != self.roster_installs {
            let rows: Vec<ssx_physics::session::bots::spawner::Row> = (self.roster_rows.iter())
                .map(|r| ssx_physics::session::bots::spawner::Row {
                    style: r.game_object,
                    style_flag: r.unk_04,
                    unk_08: r.unk_08,
                    character: r.character,
                })
                .collect();
            sp.install_rows(&rows);
            sp.roster_taken.0 = self.roster_installs;
        }
        while sp.roster_taken.1 < self.roster_copies {
            sp.copy_rows();
            sp.roster_taken.1 += 1;
        }
    }

    pub fn level_start_poll(&mut self, sp: Option<&mut Spawner>) -> bool {
        if self.spawn_ready()
            && let Some(sp) = sp
        {
            self.spawner_roster(sp);
            sp.spawn_entities();
        }
        self.spawn_ready()
    }
}

impl crate::game::GameUi {
    pub fn bigworld_spawner_sync(&mut self, sp: &mut Spawner) {
        self.live_events.spawner_roster(sp);
        self.live_events.bigworld.spawner_sync(sp);
    }

    pub fn bigworld_spawner_apply(&mut self, sp: &mut Spawner) {
        let online = self.ridernet.get().online();
        self.live_events.bigworld.spawner_apply(online, sp);
    }
}
