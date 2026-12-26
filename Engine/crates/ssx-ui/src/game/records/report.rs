use ssx_ridernet_proto::error::ERR_TIMEOUT;
use ssx_ridernet_proto::gamereporting::{ExploreReport, ExploreStats, SubmitOfflineGameReport};
use ssx_ridernet_proto::locker::GhostRef;
use ssx_ridernet_proto::notifications::Notification;
use ssx_ridernet_proto::online::{self, Pending};
use ssx_ridernet_proto::{DropKey, Online, OnlineError, Status};

use super::Failure;
use crate::game::notifications::{Lane, Notifications, Subscription};

pub const TIMER_SECONDS: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunReport {
    pub track: DropKey,
    pub score: u32,
    pub ghost: GhostRef,
    pub timed: bool,
    pub equip_wall_id: u32,
    pub better: bool,
    pub board_value: u32,
    pub dead: bool,
    pub challenge: Option<Challenge>,
    pub ui_1d7: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Challenge {
    pub id: i64,
    pub beaten: bool,
}

pub fn explore_report(run: &RunReport) -> ExploreReport {
    ExploreReport {
        track: run.track,
        stats: ExploreStats {
            score: (run.score != u32::MAX).then_some(run.score),
            ghost: run.ghost,
            unk_flag: run.timed,
            equip_wall_id: run.equip_wall_id,
            unk_scha: run.challenge.map_or(0, |c| c.id),
            unk_tlst: !run.challenge.map_or(run.ui_1d7, |c| c.beaten),
            unk_dead: run.dead,
            unk_vald: run.better,
            percent: 100,
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportResult {
    Notified { error: i32 },
    TimedOut,
}

impl ReportResult {
    pub fn error(self) -> u32 {
        match self {
            Self::Notified { error } => error as u32,
            Self::TimedOut => ERR_TIMEOUT,
        }
    }
}

#[derive(Debug)]
pub struct ReportSend {
    pending: Option<Pending<SubmitOfflineGameReport>>,
    sent: Option<Result<(), OnlineError>>,
    timer: Option<f32>,
    result: Option<ReportResult>,
    notified: Option<Subscription>,
}

impl ReportSend {
    pub fn send(
        online: &mut dyn Online,
        notifications: &Notifications,
        report: &ExploreReport,
    ) -> Result<Self, Failure> {
        let notified = notifications.subscribe(Lane::REPORT_RESULT);
        let pending = online::send::<SubmitOfflineGameReport>(online, report)?;
        Ok(Self {
            pending: Some(pending),
            sent: None,
            timer: Some(TIMER_SECONDS),
            result: None,
            notified: Some(notified),
        })
    }

    pub fn update(&mut self, online: &mut dyn Online, dt: f32) {
        if let Some(pending) = self.pending
            && let Status::Ready(end) = pending.poll(online)
        {
            self.pending = None;
            // PORT(choice): once the send ended well the report asks for a poll, which brings the result the port's
            // service queued as it took the report (the poll's cadence alone could be 30 s, past the 10 s timer). The
            // console's server pushed the ResultNotification on the Blaze connection, to the handler 0x82C24668.
            if end.is_ok()
                && let Some(notified) = &self.notified
            {
                notified.poll_soon();
            }
            self.sent = Some(end.map(|_| ()));
        }
        let came = self.notified.as_mut().and_then(Subscription::take);
        if let Some(Notification::ReportResult(result)) = came {
            self.end(ReportResult::Notified { error: result.error });
        }
        if let Some(left) = self.timer.as_mut() {
            *left -= dt;
            if *left <= 0.0 {
                self.end(ReportResult::TimedOut);
            }
        }
    }

    fn end(&mut self, result: ReportResult) {
        self.timer = None;
        self.result = Some(result);
        self.notified = None;
    }

    pub fn sent(&self) -> Option<&Result<(), OnlineError>> {
        self.sent.as_ref()
    }

    pub fn result(&self) -> Option<ReportResult> {
        self.result
    }

    pub fn ended(&self) -> bool {
        self.sent.is_some() && self.result.is_some()
    }

    pub fn cancel(self, online: &mut dyn Online) {
        if let Some(pending) = self.pending {
            pending.cancel(online);
        }
    }
}
