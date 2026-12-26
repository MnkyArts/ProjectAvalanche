use ssx_ridernet_proto::gamereporting::{ExploreReport, ExploreStats, SubmitOfflineGameReport};
use ssx_ridernet_proto::online::{self, Pending};
use ssx_ridernet_proto::{DropKey, Online, Status};

use crate::game::fe::FrontEnd;
use crate::game::liveevents::ride_end::RideEnd;

pub const MODES: usize = 3;

pub fn mode_index(game_mode: i64) -> Option<usize> {
    usize::try_from(game_mode).ok().filter(|&m| m < MODES)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Request {
    pub drop: u32,
    pub challenge: Option<i64>,
    pub loops: u32,
    pub fraction: f32,
    pub equip_wall_id: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsent {
    NoBoard,
    Offline(i32),
    NoChallenge,
    Gate,
    Unsendable(String),
}

impl Request {
    pub fn build(race: Option<RideEnd>, drop: u32, challenge: Option<i64>, equip_wall_id: u32) -> Self {
        let (loops, fraction) =
            race.map_or((0, 0.0), |r| (if (r.racer_loops as i32) < 0 { 0 } else { r.racer_loops }, r.progress));
        Request { drop, challenge, loops, fraction, equip_wall_id }
    }

    pub fn passes_gate(&self) -> bool {
        let percent = self.fraction * 100.0;
        self.loops >= 1 || percent >= 10.0 || percent.is_nan()
    }

    pub fn report(&self, state: i32) -> Result<ExploreReport, Unsent> {
        if state < crate::game::signin::LOGGED_IN {
            return Err(Unsent::Offline(state));
        }
        let challenge = self.challenge.ok_or(Unsent::NoChallenge)?;
        if !self.passes_gate() {
            return Err(Unsent::Gate);
        }
        Ok(ExploreReport {
            track: DropKey(self.drop),
            stats: ExploreStats {
                score: None,
                ghost: -1,
                unk_flag: false,
                equip_wall_id: self.equip_wall_id,
                unk_scha: challenge,
                unk_tlst: true,
                unk_dead: false,
                unk_vald: false,
                percent: 100,
            },
        })
    }

    pub fn send(
        &self,
        online: &mut dyn Online,
        board: bool,
        state: i32,
    ) -> Result<Pending<SubmitOfflineGameReport>, Unsent> {
        if !board {
            return Err(Unsent::NoBoard);
        }
        let report = self.report(state)?;
        online::send::<SubmitOfflineGameReport>(online, &report).map_err(|e| Unsent::Unsendable(e.to_string()))
    }
}

#[derive(Debug, Default)]
pub struct RestartReports {
    pub finished: [bool; MODES],
    queued: Vec<Request>,
    sending: Vec<Pending<SubmitOfflineGameReport>>,
}

impl RestartReports {
    pub fn queued(&self) -> &[Request] {
        &self.queued
    }

    pub fn in_flight(&self) -> usize {
        self.sending.len()
    }
}

pub fn mode_slot(fe: &mut FrontEnd, leaving: bool) {
    if fe.game_mode == 3 {
        fe.live_calls.push(crate::game::liveevents::front::Call::ModeSlot { leaving });
    }
    let race = if leaving { fe.race_interface.take() } else { fe.race_interface };
    let Some(mode) = mode_index(fe.game_mode) else { return };
    if fe.restart_reports.finished[mode] {
        fe.note("0x82482738: the mode's report is finished (+0xB41B): no branch-0 request");
        return;
    }
    let drop = fe.launch.as_ref().map_or(0, |l| l.drop);
    let challenge = fe.explore_list.friend(drop).map(|row| row.entity as i64);
    let equip_wall_id = fe.equipment.inv.as_ref().map_or(u32::MAX, |inv| inv.equip_wall_id(&fe.career, &fe.profile));
    let request = Request::build(race, drop, challenge, equip_wall_id);
    fe.note(format!(
        "0x82482738: the branch-0 request of drop {drop:#010x} ({}): +0x18 {}, +0x1C {}, challenge {:?}",
        if leaving { "the level left" } else { "a restart" },
        request.loops,
        request.fraction,
        request.challenge,
    ));
    fe.restart_reports.queued.push(request);
}

pub fn frame(fe: &mut FrontEnd, online: &mut dyn Online, state: i32, log: &mut Vec<String>) {
    for request in std::mem::take(&mut fe.restart_reports.queued) {
        let board = fe.career.event(request.drop).is_some_and(|e| !e.mode.is_empty());
        match request.send(online, board, state) {
            Ok(sent) => {
                log.push(format!("0x82517790: the branch-0 report of drop {:#010x} sent", request.drop));
                fe.restart_reports.sending.push(sent);
            }
            Err(why) => log.push(format!("0x82517790: no branch-0 report of drop {:#010x}: {why:?}", request.drop)),
        }
    }
    fe.restart_reports.sending.retain(|sent| matches!(sent.poll(online), Status::Pending));
}

pub fn results_ended(fe: &mut FrontEnd, mode: Option<usize>, outcome: u32) {
    if outcome == 0
        && let Some(m) = mode.filter(|&m| m < MODES)
    {
        fe.restart_reports.finished[m] = true;
    }
}

pub fn race_start(fe: &mut FrontEnd) {
    if let Some(m) = mode_index(fe.game_mode) {
        fe.restart_reports.finished[m] = false;
    }
}
