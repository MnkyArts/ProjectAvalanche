use bevy::prelude::{info, warn};
use ssx_assets::ghosts::GhostReplay;
use ssx_physics::session::bots::leader_ghost_request;
use ssx_physics::session::player_state_value;
use ssx_ridernet_proto::locker::ContentId;
use ssx_ui::game::GameUi;
use ssx_ui::game::liveevents::Message;

use super::{GhostDue, LevelGame};
use crate::ride::Ride;
use crate::shell::game_mode::GameUiRes;

#[derive(Default)]
pub(super) struct LeaderGhost {
    due: Option<(ContentId, String)>,
    loaded: Option<Option<GhostReplay>>,
}

impl LevelGame {
    pub(super) fn live_ride_frame(&mut self, ride: &mut Ride, ui: &mut GameUi) {
        ui.live_events.nis_ready_loop =
            ride.state.start.as_ref().and_then(|l| l.intro.as_ref()).is_some_and(|i| i.in_ready_loop());
        bigworld_rider(ride, ui);
        for message in ui.take_live_ride() {
            match message {
                Message::PlayerStateValue { index, value } => player_value(ride, index, value),
                Message::LeaderGhost { ghost, name } => self.leader_ghost_asked(ride, ui, ghost, name),
                Message::UploadGhost { score, name } => {
                    info!("level: the Global Event's upload takes the run's ghost (score {score})");
                    let live = Some(name);
                    let due =
                        GhostDue { drop: self.launch.drop, score, keep: false, upload: false, live, new_slot: false };
                    self.ghost_due.push(due);
                }
                Message::HeatHold => {
                    info!("level: the heat's pad hold (0x1F9AD76C)");
                    ride.session.hold_for_heat();
                }
                Message::HeatRelease => {
                    info!("level: the heat's countdown ended: the pads go (0x4669B0A4)");
                    ride.session.release_heat_hold();
                }
                Message::HeatGhosts(members) => {
                    info!("level: the heat's {} ready rider(s) to the BigWorld session", members.len());
                    ui.bigworld_heat_round(&members);
                }
                _ => {}
            }
        }
        if let Some(replay) = self.leader_ghost.loaded.take() {
            self.leader_ghost_raced(ride, ui, replay);
        }
        if self.live_start_due && ui.live_level_start(ride.session.bots.as_mut().and_then(|b| b.spawner.as_mut())) {
            self.live_start_due = false;
            ui.live_level_started();
            super::frame::restart_started(ride, ui);
        }
    }

    fn leader_ghost_asked(&mut self, ride: &mut Ride, ui: &mut GameUi, ghost: ContentId, name: String) {
        let request = leader_ghost_request(ghost.get(), String::new());
        let stored = ride.session.bots.as_ref().and_then(|race| race.storage.find(&request)).cloned();
        if let Some(replay) = stored {
            info!("level: the Global Event's leader's ghost {} is in the ghost cache's storage", ghost.get());
            let replay = Some(replay);
            self.leader_ghost.due = Some((ghost, name));
            self.leader_ghost_raced(ride, ui, replay);
            return;
        }
        info!("level: the Global Event's leader's ghost {} is fetched", ghost.get());
        self.leader_ghost.due = Some((ghost, name));
    }

    fn leader_ghost_raced(&mut self, ride: &mut Ride, ui: &mut GameUi, replay: Option<GhostReplay>) {
        let Some((ghost, name)) = self.leader_ghost.due.take() else { return };
        match (replay, ride.session.bots.as_mut()) {
            (Some(replay), Some(race)) => {
                let request = leader_ghost_request(ghost.get(), name);
                match race.add_leader_ghost(request, replay) {
                    Ok(()) => info!("level: the Global Event's leader's ghost {} races", ghost.get()),
                    Err(e) => warn!("level: the Global Event's leader's ghost {} has no racer: {e:#}", ghost.get()),
                }
                if let Some(sp) = race.spawner.as_mut() {
                    ui.bigworld_spawner_apply(sp);
                }
            }
            (Some(_), None) => {
                warn!("level: the ride has no race: the Global Event's leader's ghost {} has no racer", ghost.get());
            }
            (None, _) => info!("level: the Global Event's leader's ghost {} did not load: no racer", ghost.get()),
        }
        ui.live_leader_ghost_loaded();
    }

    pub fn leader_ghost_fetch_due(&self) -> Option<(u32, i32)> {
        let due = self.leader_ghost.due.as_ref().filter(|_| self.leader_ghost.loaded.is_none());
        due.map(|(ghost, _)| (self.launch.drop, ghost.get()))
    }

    pub fn leader_ghost_fetched(&mut self, replay: Option<GhostReplay>) {
        if self.leader_ghost.due.is_some() {
            self.leader_ghost.loaded = Some(replay);
        }
    }

    pub(super) fn ghosts_module_reloaded(ride: &mut Ride, ui: &mut GameUi) {
        if ride.session.bots.as_mut().is_some_and(|b| b.ghosts_module_reloaded()) {
            info!("level: the restart shuts the ghosts down: the leader's racer goes");
        }
        ghost_list_emptied(ui);
    }
}

pub(super) fn ghost_list_emptied(ui: &mut GameUi) {
    let id = ssx_ui::game::values::id::GHOST_LIST;
    ui.values.set(id, ssx_ui::game::values::UiValue::Markers(Vec::new()));
}

fn player_value(ride: &mut Ride, index: u32, value: u32) {
    match player_state_value(index, value) {
        Some((id, v)) if ride.session.write_player_value(id, v) => {
            info!("level: the live event manager writes the player's game-state value {id:#x} ({v:?})");
        }
        _ => {
            warn!("level: the live event manager's game-state value {index:#x} ({value}) reaches no value of the ride")
        }
    }
}

fn bigworld_rider(ride: &Ride, ui: &mut GameUi) {
    if ui.live_events.bigworld.session().is_none() {
        return;
    }
    let p = ride.state.traj.to_array();
    let posi = ssx_ui::game::liveevents::bigworld::records::posi_payload(p).to_vec();
    // PORT(choice): while the rewind node's block is unknown to the port (none packed since the node was built, or
    // the rider's graph lacked a joint the block reads, `GhostRecorder::node_block`) the `GMPY` record goes empty, as
    // the getter 0x824B6420 sends one without a record object; the console's node always held 0xF0 bytes.
    let gmpy = ride.session.recorder.node_block().map(|b| b.to_bytes().to_vec()).unwrap_or_default();
    let latches = &ride.session.ghost_manager;
    let enable = latches.hud_list || latches.ready_latch;
    ui.bigworld_rider(Some(ssx_ui::game::liveevents::bigworld::Local { position: p, posi, gmpy }), Some(enable));
}

pub(super) fn spawner_sync(
    ride: Option<bevy::prelude::ResMut<Ride>>,
    ui: Option<bevy::prelude::ResMut<GameUiRes>>,
    cameras: bevy::prelude::Query<
        (&bevy::prelude::Camera, &bevy::prelude::GlobalTransform),
        crate::model_view::GameCamera3d,
    >,
) {
    let (Some(mut ride), Some(mut ui)) = (ride, ui) else { return };
    let Some(sp) = ride.session.bots.as_mut().and_then(|b| b.spawner.as_mut()) else { return };
    sp.view = cameras.iter().find(|(c, _)| c.is_active).map(|(c, t)| crate::ride::bots::racers_view(c, t));
    ui.0.bigworld_spawner_sync(sp);
}

pub(super) fn spawner_apply(ride: Option<bevy::prelude::ResMut<Ride>>, ui: Option<bevy::prelude::ResMut<GameUiRes>>) {
    let (Some(mut ride), Some(mut ui)) = (ride, ui) else { return };
    let Some(sp) = ride.session.bots.as_mut().and_then(|b| b.spawner.as_mut()) else { return };
    ui.0.bigworld_spawner_apply(sp);
}

pub(super) fn streamed_wants(
    ride: Option<bevy::prelude::Res<Ride>>,
    ui: Option<bevy::prelude::Res<GameUiRes>>,
    bots: Option<bevy::prelude::ResMut<crate::ride::bots::Bots>>,
) {
    let (Some(ride), Some(ui), Some(mut bots)) = (ride, ui, bots) else { return };
    let owner = &ui.0.live_events.bigworld.owner;
    let mut want = std::collections::BTreeMap::new();
    if let Some(sp) = ride.session.bots.as_ref().and_then(|b| b.spawner.as_ref()) {
        for (holder, entry) in sp.bound() {
            let ssx_physics::session::bots::spawner::Holder::Record(key) = holder else { continue };
            let made = sp.entries.get(entry).is_some_and(|e| e.entity.is_some());
            let (Some(record), Ok(id)) = (owner.record(key).filter(|_| made), u16::try_from(entry)) else { continue };
            let look = crate::ride::bots::live::LiveLook {
                name: String::from_utf8_lossy(&record.name).into_owned(),
                character: record.word,
                gear: u16::from(record.name_flags & 3),
                hologram: true,
            };
            want.insert(id, look);
        }
    }
    let streamed = &mut bots.streamed;
    streamed.set_tint(ui.0.live_events.executable.notified_record_tint());
    for id in streamed.wanted_ids() {
        if !want.contains_key(&id) {
            streamed.forget(id);
        }
    }
    for (id, look) in want {
        streamed.want(id, look);
    }
}
