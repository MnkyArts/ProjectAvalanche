use std::time::{Duration, Instant};

use ssx_ridernet_proto::notifications::{
    Frame, MAX_NEXT_POLL_MS, MAX_WAIT_MS, MIN_NEXT_POLL_MS, Poll, PollRequest, Pushed,
};
use ssx_ridernet_proto::online::{self, Pending};
use ssx_ridernet_proto::{Online, OnlineError, Status};

use super::Notifications;

pub const RETRY_FIRST_MS: u32 = 1_000;

// PORT(choice): notifications fetched by polling, held by the service up to 20 s (MAX_WAIT_MS) on a lane of the
// transport's own, with the cadence above (the delay answered is 0, at once after a held poll but no sooner than 1 s
// after an empty one, or 1 s to 5 min; the failures' wait 1 s to 5 min), a connection of the service's that the polls
// keep, and the commands naming it so that their answers bring what was pushed ahead of them, handed to the dispatcher
// before the answers. The console's Blaze hub received each notification pushed on its one open connection at once,
// ahead of any answer sent after it, and its component's handler took it at once (0x82AEE680, 0x82C3B4B8, 0x82AF4688,
// 0x82C24668); a lost connection lost what was pushed to it. The port has no such connection.
#[derive(Debug, Default)]
pub struct Poller {
    ack: u64,
    connection: u64,
    pending: Option<(Pending<Poll>, PollRequest, Instant)>,
    next: Option<Instant>,
    failures: u32,
    again: bool,
    connected: bool,
    hold: bool,
}

impl Poller {
    pub fn held() -> Self {
        Self { hold: true, ..Self::default() }
    }

    pub fn restart(&mut self, online: &mut dyn Online) {
        if let Some((pending, _, _)) = self.pending.take() {
            pending.cancel(online);
        }
        *self = Self { hold: self.hold, ..Self::default() };
        online.set_frame(Frame::default());
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }

    pub fn taken(&self) -> u64 {
        self.ack
    }

    pub fn update(
        &mut self,
        online: &mut dyn Online,
        connected: bool,
        now: Instant,
        notifications: &Notifications,
    ) -> Option<OnlineError> {
        if notifications.take_poll_soon() {
            match self.pending {
                Some(_) => self.again = true,
                None => self.next = None,
            }
        }
        if connected && !self.connected {
            self.next = None;
            self.connection = 0;
        }
        self.connected = connected;
        let mut failed = self.take_pushed(online, now, notifications);
        failed = self.take_answer(online, now, notifications).or(failed);
        if connected && self.pending.is_none() && self.next.is_none_or(|due| now >= due) {
            let wait_ms = if self.hold { MAX_WAIT_MS } else { 0 };
            let request = PollRequest { ack: self.ack, connection: self.connection, wait_ms };
            match online::send::<Poll>(online, &request) {
                Ok(pending) => self.pending = Some((pending, request, now)),
                Err(e) => failed = Some(self.failed(now, OnlineError::InvalidAnswer(e.to_string()))),
            }
        }
        let connection = if connected { self.connection } else { 0 };
        online.set_frame(Frame { connection, ack: self.ack });
        failed
    }

    fn take_pushed(
        &mut self,
        online: &mut dyn Online,
        now: Instant,
        notifications: &Notifications,
    ) -> Option<OnlineError> {
        let mut failed = None;
        for part in online.take_pushed() {
            match Pushed::from_json(&part) {
                Ok(pushed) => {
                    for queued in pushed.items {
                        if queued.seq > self.ack {
                            self.ack = queued.seq;
                            notifications.dispatch(queued.notification);
                        }
                    }
                }
                Err(e) => failed = Some(self.failed(now, OnlineError::InvalidAnswer(format!("a pushed part: {e}")))),
            }
        }
        failed
    }

    fn take_answer(
        &mut self,
        online: &mut dyn Online,
        now: Instant,
        notifications: &Notifications,
    ) -> Option<OnlineError> {
        let (pending, sent, sent_at) = self.pending?;
        let answer = match pending.poll(online) {
            Status::Pending => return None,
            Status::Ready(answer) => answer,
        };
        self.pending = None;
        let answer = match answer {
            Ok(answer) => match answer.answers(&sent) {
                Ok(()) => answer,
                Err(why) => return Some(self.failed(now, OnlineError::InvalidAnswer(why.to_string()))),
            },
            Err(e) => return Some(self.failed(now, e)),
        };
        self.connection = answer.connection;
        let brought = !answer.items.is_empty();
        for queued in answer.items {
            if queued.seq > self.ack {
                self.ack = queued.seq;
                notifications.dispatch(queued.notification);
            }
        }
        self.failures = 0;
        let soonest = sent_at + Duration::from_millis(MIN_NEXT_POLL_MS.into());
        self.next = match (std::mem::take(&mut self.again), answer.next_poll_ms) {
            (true, _) => None,
            (false, 0) if brought || now >= soonest => None,
            (false, 0) => Some(soonest),
            (false, delay) => Some(now + Duration::from_millis(delay.into())),
        };
        None
    }

    fn failed(&mut self, now: Instant, error: OnlineError) -> OnlineError {
        self.failures = self.failures.saturating_add(1);
        let doubled = u64::from(RETRY_FIRST_MS) << self.failures.saturating_sub(1).min(20);
        let wait = doubled.min(u64::from(MAX_NEXT_POLL_MS));
        self.next = Some(now + Duration::from_millis(wait));
        self.again = false;
        error
    }
}
