use ssx_ridernet_proto::DropKey;
use ssx_ridernet_proto::locker::{GhostCategory, GhostRef};

use super::board::{Boards, Entry};
use super::report::{ReportResult, ReportSend, RunReport, explore_report};
use super::upload::{GhostUpload, OwnerGroup};
use crate::game::notifications::Notifications;
use ssx_ridernet_proto::Online;

pub const UPLOAD_EXPLORE: u64 = 1 << 1;
pub const SAVE_LOCAL: u64 = 1 << 4;
pub const UPLOAD_FAILED: i32 = 0x4009_0000;
pub const REPORT_UNBUILT: i32 = 0x8006_0000_u32 as i32;

pub fn own_entry(result: u32, live: bool, boards: &Boards, drop: u32, own: Option<u64>) -> Option<Entry> {
    if result != 0 || !live {
        return None;
    }
    boards.entry(DropKey(drop), own?).copied()
}

pub fn results_time(result: u32, live: bool, clock: u32) -> u32 {
    if result == 0 && live { clock } else { u32::MAX }
}

pub fn upload_mask(logged_in: bool, ghost_drop: bool, better: bool, kept: bool) -> u64 {
    let mut mask = 0;
    if logged_in && ghost_drop && better {
        mask |= UPLOAD_EXPLORE;
    }
    if ghost_drop && kept {
        mask |= SAVE_LOCAL;
    }
    mask
}

pub fn beats_board(event_type: i64, score: u32, board_value: u32, dead: bool) -> bool {
    let better = ssx_assets::career::profile::is_better(matches!(event_type, 5..=7), score, board_value);
    if matches!(event_type, 3 | 4) { better } else { better && !dead }
}

pub fn repost_kept(event_type: i64, score: u32, dead: bool) -> bool {
    beats_board(event_type, score, u32::MAX, dead)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunFacts {
    pub drop: u32,
    pub event_type: i64,
    pub score: u32,
    pub dead: bool,
    pub board_value: u32,
    pub equip_wall_id: u32,
    pub challenge: Option<super::report::Challenge>,
    pub ui_1d7: bool,
}

pub fn run_report(f: RunFacts) -> RunReport {
    RunReport {
        track: DropKey(f.drop),
        score: f.score,
        ghost: -1,
        timed: matches!(f.event_type, 5..=7),
        equip_wall_id: f.equip_wall_id,
        better: beats_board(f.event_type, f.score, f.board_value, f.dead),
        board_value: f.board_value,
        dead: f.dead,
        challenge: f.challenge,
        ui_1d7: f.ui_1d7,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReportFacts {
    pub live: bool,
    pub board: bool,
    pub state: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stages {
    pub request: u32,
    pub save: u32,
    pub ghost: u32,
    pub sent: u32,
    pub error: u32,
}

impl Default for Stages {
    fn default() -> Self {
        Self { request: u32::MAX, save: u32::MAX, ghost: u32::MAX, sent: u32::MAX, error: u32::MAX }
    }
}

impl Stages {
    pub fn outcome(&self) -> u32 {
        if self.request != 0 {
            return 1;
        }
        if self.save == 0 && self.ghost == 0 {
            return u32::from(self.sent != 0 || self.error != 0);
        }
        if matches!(self.ghost, 2 | 6) || self.sent != 0 || self.error != 0 {
            return 1;
        }
        if matches!(self.save, 1..=3) || self.ghost == 4 { 2 } else { 3 }
    }
}

enum Stage {
    Task { upload: Option<GhostUpload>, uploaded: Option<(bool, GhostRef)>, saved: Option<bool> },
    Report(Box<ReportSend>),
    Ended,
}

pub struct ResultsOnline {
    mask: u64,
    stage: Stage,
    pub status: u32,
    pub ghost: GhostRef,
    pub error: Option<i32>,
    pub stages: Stages,
    pub result: Option<ReportResult>,
    locker: Option<OwnerGroup>,
    pub notes: Vec<String>,
}

impl ResultsOnline {
    pub fn saved(mask: u64, ghost_drop: bool, begun: Stages) -> Self {
        let mut this = Self {
            mask: 0,
            stage: Stage::Ended,
            status: 0,
            ghost: -1,
            error: None,
            stages: begun,
            result: None,
            locker: None,
            notes: Vec::new(),
        };
        if mask & (UPLOAD_EXPLORE | SAVE_LOCAL) == 0 || !ghost_drop {
            this.notes.push("0x8251B9A0: no ghost task, the report with no ghost".into());
            this.stage = Stage::Task { upload: None, uploaded: Some((false, -1)), saved: Some(true) };
            return this;
        }
        let uploaded = (mask & UPLOAD_EXPLORE == 0).then_some((false, -1));
        let saved = (mask & SAVE_LOCAL == 0).then_some(true);
        this.stage = Stage::Task { upload: None, uploaded, saved };
        this
    }

    pub fn awaits_recording(&self) -> bool {
        matches!(self.stage, Stage::Task { upload: None, uploaded: None, .. })
    }

    // PORT(choice): a recording the port cannot write (`None`: a pose sample without its block) or a file the upload
    // refuses to send ends the upload as the Locker job's failure (status bit 1), as the local save keeps no ghost of
    // it either; the console's deflate wrote every recording it was given.
    pub fn deflated(&mut self, online: &mut dyn Online, file: Option<Vec<u8>>) {
        if !self.awaits_recording() {
            return;
        }
        let Stage::Task { upload, uploaded, .. } = &mut self.stage else { return };
        match file.map(|file| GhostUpload::start(online, GhostCategory::Explore, 0, file)) {
            Some(Ok(job)) => *upload = Some(job),
            Some(Err(e)) => {
                self.notes.push(format!("the ghost task's upload failed at its start: {e:?}"));
                *uploaded = Some((true, -1));
            }
            None => {
                self.notes.push("the ghost task's upload has no recording".into());
                *uploaded = Some((true, -1));
            }
        }
    }

    pub fn local_saved(&mut self, ok: bool) {
        if let Stage::Task { saved, .. } = &mut self.stage
            && saved.is_none()
        {
            *saved = Some(ok);
        }
    }

    pub fn awaits_local_save(&self) -> bool {
        matches!(self.stage, Stage::Task { saved: None, .. })
    }

    pub fn update(
        &mut self,
        online: &mut dyn Online,
        notifications: &Notifications,
        run: &mut RunReport,
        facts: ReportFacts,
        dt: f32,
    ) -> Option<u32> {
        if let Some(group) = self.locker.as_mut() {
            group.update(online);
            if group.failed().is_some() {
                self.locker = None;
            }
        }
        if let Stage::Task { upload, uploaded, saved } = &mut self.stage {
            if let Some(task) = upload.as_mut()
                && let Some(end) = task.update(online)
            {
                *uploaded = Some((end.failed, end.ghost));
                self.locker = task.take_owner_group();
                *upload = None;
            }
            let (Some((failed, ghost)), Some(ok)) = (*uploaded, *saved) else { return None };
            self.status = (if failed { 2 } else { 0 }) | (if ok { 0 } else { 4 });
            self.ghost = ghost;
            self.mask |= 4;
            self.notes.push(format!("0x8251AD30: the task's status {}, its ghost {}", self.status, self.ghost));
            self.stage = self.report(online, notifications, run, facts);
        }
        if let Stage::Report(send) = &mut self.stage {
            send.update(online, dt);
            if !send.ended() {
                return None;
            }
            let result = send.result()?;
            self.stages.sent = match send.sent() {
                Some(Ok(())) | None => 0,
                Some(Err(e)) => crate::game::activity::sync::status(e),
            };
            self.stages.error = result.error();
            self.result = Some(result);
            self.error = Some(result.error() as i32);
            self.stage = Stage::Ended;
        }
        self.error?;
        Some(self.stages.outcome())
    }

    pub fn cancel(self, online: &mut dyn Online) {
        if let Some(group) = self.locker {
            group.cancel(online);
        }
        match self.stage {
            Stage::Task { upload: Some(upload), .. } => upload.cancel(online),
            Stage::Report(send) => send.cancel(online),
            Stage::Task { upload: None, .. } | Stage::Ended => {}
        }
    }

    fn report(
        &mut self,
        online: &mut dyn Online,
        notifications: &Notifications,
        run: &mut RunReport,
        facts: ReportFacts,
    ) -> Stage {
        self.stages.ghost = self.status;
        if !facts.live || !facts.board {
            return self.unsent(0);
        }
        if self.status & 2 != 0 {
            return self.unsent(UPLOAD_FAILED as u32);
        }
        if facts.state < crate::game::signin::LOGGED_IN {
            self.notes.push(format!("0x82517408: the online state {} is below 6, no report", facts.state));
            return self.unsent(REPORT_UNBUILT as u32);
        }
        run.ghost = self.ghost;
        match ReportSend::send(online, notifications, &explore_report(run)) {
            Ok(send) => Stage::Report(Box::new(send)),
            // PORT(choice): a report the port cannot write (a value outside the vocabulary's bounds) ends as 0x82517408's
            // report that cannot be built: +0x1E0 0x80060000 (0x8251AD30), nothing sent.
            Err(e) => {
                self.notes.push(format!("the report could not be sent: {e:?}"));
                self.unsent(REPORT_UNBUILT as u32)
            }
        }
    }

    fn unsent(&mut self, error: u32) -> Stage {
        self.error = Some(error as i32);
        self.stages.error = error;
        self.stages.sent = error;
        Stage::Ended
    }
}

pub struct ResultsRun {
    pub report: RunReport,
    mask: u64,
    ghost_drop: bool,
    facts: ReportFacts,
    request: u32,
    object: Option<ResultsOnline>,
    recording: Option<Option<Vec<u8>>>,
    local: Option<bool>,
    pub ended: Option<(u32, u32, Option<ReportResult>)>,
    pub locker: Option<OwnerGroup>,
    pub passed: Vec<super::posts::PassedRow>,
    pub mode: Option<usize>,
    pub notes: Vec<String>,
}

impl ResultsRun {
    pub fn posted(report: RunReport, mask: u64, ghost_drop: bool, request: u32, facts: ReportFacts) -> Self {
        Self {
            report,
            mask,
            ghost_drop,
            facts,
            request,
            object: None,
            recording: None,
            local: None,
            ended: None,
            locker: None,
            passed: Vec::new(),
            mode: None,
            notes: Vec::new(),
        }
    }

    pub fn mask(&self) -> u64 {
        self.mask
    }

    pub fn recording(&mut self, file: Option<Vec<u8>>) {
        if self.mask & UPLOAD_EXPLORE != 0 && self.recording.is_none() {
            self.recording = Some(file);
        }
    }

    pub fn local_saved(&mut self, ok: bool) {
        if self.mask & SAVE_LOCAL != 0 && self.local.is_none() {
            self.local = Some(ok);
        }
    }

    pub fn saved(&mut self, result: u32) {
        if self.object.is_none() && self.ended.is_none() {
            let begun = Stages { request: self.request, save: result, ..Stages::default() };
            self.object = Some(ResultsOnline::saved(self.mask, self.ghost_drop, begun));
        }
    }

    pub fn update(
        &mut self,
        online: &mut dyn Online,
        notifications: &Notifications,
        live: bool,
        state: i32,
        dt: f32,
    ) -> Option<u32> {
        self.facts.live = live;
        self.facts.state = state;
        let object = self.object.as_mut()?;
        if object.awaits_recording()
            && let Some(file) = self.recording.take()
        {
            object.deflated(online, file);
        }
        if object.awaits_local_save()
            && let Some(ok) = self.local.take()
        {
            object.local_saved(ok);
        }
        let outcome = object.update(online, notifications, &mut self.report, self.facts, dt);
        self.notes.append(&mut object.notes);
        let outcome = outcome?;
        self.ended = Some((outcome, object.status, object.result));
        self.locker = object.locker.take();
        self.object = None;
        Some(outcome)
    }

    pub fn cancel(mut self, online: &mut dyn Online) {
        if let Some(object) = self.object.take() {
            object.cancel(online);
        }
        if let Some(group) = self.locker.take() {
            group.cancel(online);
        }
    }
}
