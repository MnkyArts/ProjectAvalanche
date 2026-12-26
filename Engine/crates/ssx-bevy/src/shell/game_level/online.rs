use bevy::prelude::info;
use ssx_physics::event::EventResult;
use ssx_ui::game::GameUi;
use ssx_ui::game::records::board::Entry;
use ssx_ui::game::records::posts::PassedRow;
use ssx_ui::game::records::results::{self, ReportFacts, ResultsRun, RunFacts};
use ssx_ui::game::signin::glue::{Creator, live_bit};

use crate::ride::Ride;

#[derive(Debug, Default)]
pub(super) struct ResultsRequest {
    started: bool,
    answer: Option<(u32, bool)>,
    reposts: Vec<Repost>,
}

#[derive(Debug)]
struct Repost {
    drop: u32,
    result: EventResult,
}

pub(super) struct Reposted {
    pub drop: u32,
    pub result: EventResult,
}

impl ResultsRequest {
    pub(super) fn frame(&mut self, ride: &mut Ride, ui: &mut GameUi) {
        let live = live_bit(ui.ridernet().link());
        ride.session.results_live = live;
        ride.session.results_object = ssx_ui::game::liveevents::front::makes_results_object(ui.fe.as_ref());
        let job = &ride.session.results_job;
        if !job.pending() && !job.done() {
            let reposts = std::mem::take(&mut self.reposts);
            *self = Self { reposts, ..Self::default() };
        }
        if !ride.session.results_job.waits_online() {
            return;
        }
        let user = ui.values.int(ssx_ui::game::fe::pads::USER_CONTROLLER_ID) as u32;
        let Some(fe) = ui.fe.as_mut() else { return };
        if !self.started {
            let new_friends = fe.friends.names.new_friends().0;
            fe.signin.start_results(user, new_friends, false, &mut ui.values);
            self.started = true;
            info!("level: the results request is the online sign-in op (0x8251DA90): {new_friends} new friend(s)");
            return;
        }
        if let Some(end) = fe.signin.take_end(Creator::Results) {
            info!("level: the results request ended with {} (0x8251D858)", end.result);
            self.answer = Some((end.result, live));
            ride.session.results_job.answer(end.result);
        }
    }

    pub(super) fn leaderboard_live(&self, ui: &mut GameUi) -> bool {
        self.answer.is_some_and(|(result, _)| result == 0) && live_bit(ui.ridernet().link())
    }

    pub(super) fn processed(&self, ui: &mut GameUi, drop: u32) -> (Option<u32>, Option<Entry>) {
        let Some((result, live)) = self.answer else { return (None, None) };
        let time = results::results_time(result, live, ssx_ui::game::signin::glue::hub_clock());
        let own = ui.ridernet().me().map(|user| user.id.get());
        let entry = ui.fe.as_ref().and_then(|fe| results::own_entry(result, live, &fe.boards, drop, own));
        ((time != u32::MAX).then_some(time), entry)
    }
}

impl ResultsRequest {
    pub(super) fn posted(&self, ui: &mut GameUi, drop: u32, r: &EventResult, posted: Posted<'_>) {
        let Posted { entry, kept, passed, request } = posted;
        let link = ui.ridernet().link();
        let live = live_bit(link);
        let ui_1d7 = ui.values.bool(ssx_ui::game::values::id::RESULT_GOAL_IS_COMPLETE);
        let challenge =
            ui.fe.as_ref().and_then(|fe| ssx_ui::game::fe::globe::run_challenge(fe, &ui.values, drop, r.value));
        if let Some(mut old) = ui.fe.as_mut().and_then(|fe| fe.results_run.take()) {
            let locker = old.locker.take();
            old.cancel(ui.ridernet().online());
            if let Some(fe) = ui.fe.as_mut() {
                fe.locker.extend(locker);
            }
        }
        let Some(fe) = ui.fe.as_mut() else { return };
        let Some(e) = fe.career.event(drop) else { return };
        let (event_type, ghost_drop, board) = (e.event_type, e.ghost_drop, !e.mode.is_empty());
        let equip_wall_id =
            fe.equipment.inv.as_ref().map_or(u32::MAX, |inv| inv.equip_wall_id(&fe.career, &fe.profile));
        let report = results::run_report(RunFacts {
            drop,
            event_type,
            score: r.value,
            dead: r.failed,
            board_value: entry.map_or(u32::MAX, |e| e.value),
            equip_wall_id,
            challenge,
            ui_1d7,
        });
        let mask = results::upload_mask(fe.signin.logged_in(), ghost_drop, report.better, kept);
        info!(
            "level: the results object's run: better {} than the board's {:#x}, the upload request's mask {mask:#x}",
            report.better, report.board_value
        );
        let state = fe.signin.status();
        let mut run = ResultsRun::posted(report, mask, ghost_drop, request, ReportFacts { live, board, state });
        run.passed = passed.to_vec();
        run.mode = ssx_ui::game::records::restart::mode_index(fe.game_mode);
        fe.results_run = Some(run);
    }
}

pub(super) struct Posted<'a> {
    pub entry: Option<Entry>,
    pub kept: bool,
    pub passed: &'a [PassedRow],
    pub request: u32,
}

impl ResultsRequest {
    pub(super) fn repost_frame(
        &mut self,
        ui: &mut GameUi,
        drop: u32,
        result: Option<&EventResult>,
    ) -> Option<Reposted> {
        let asked = ui.fe.as_mut().map_or(0, |fe| std::mem::take(&mut fe.explore_reposts));
        for _ in 0..asked {
            let Some(r) = result else {
                info!("level: a repost asked with no results of this level: nothing to send again");
                break;
            };
            let user = ui.values.int(ssx_ui::game::fe::pads::USER_CONTROLLER_ID) as u32;
            let Some(fe) = ui.fe.as_mut() else { break };
            let new_friends = fe.friends.names.new_friends().0;
            fe.signin.start_results(user, new_friends, true, &mut ui.values);
            self.reposts.push(Repost { drop, result: r.clone() });
            info!("level: a repost's results object (0x8247D860 with 1): the online sign-in op, +0x1E clear");
        }
        if self.reposts.is_empty() {
            return None;
        }
        let end = ui.fe.as_mut()?.signin.take_end(Creator::Repost)?;
        let live = live_bit(ui.ridernet().link());
        let Repost { drop, result } = self.reposts.remove(0);
        info!(
            "level: the repost's request ended with {} (0x8251D858; Results_Process skipped, 0x8251D9A4)",
            end.result
        );
        self.reposted(ui, drop, &result, end.result, live);
        Some(Reposted { drop, result })
    }

    fn reposted(&self, ui: &mut GameUi, drop: u32, r: &EventResult, result: u32, live: bool) {
        let own = ui.ridernet().me().map(|user| user.id.get());
        let entry = ui.fe.as_ref().and_then(|fe| results::own_entry(result, live, &fe.boards, drop, own));
        let Some(event_type) = ui.fe.as_ref().and_then(|fe| fe.career.event(drop)).map(|e| e.event_type) else {
            return;
        };
        let kept = results::repost_kept(event_type, r.value, r.failed);
        self.posted(ui, drop, r, Posted { entry, kept, passed: &[], request: result });
    }
}
