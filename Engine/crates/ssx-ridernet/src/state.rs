use std::time::{Duration, Instant};

// PORT(choice): 5 s, doubled per failure up to 5 min, each wait spread by ±20 % so that players do not come back all at
// once after an outage; the console had Blaze's own reconnects, which the port does not have.
pub const FIRST_WAIT: Duration = Duration::from_secs(5);
pub const MAX_WAIT: Duration = Duration::from_secs(300);
const SPREAD_PERCENT: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    SignedOut,
    Connecting,
    Online,
    Unreachable { since: Instant, retry_at: Instant },
}

#[derive(Debug)]
pub(crate) struct Link {
    state: State,
    down_since: Option<Instant>,
    wait: Duration,
    first: Duration,
    max: Duration,
}

impl Link {
    pub(crate) fn new(signed_in: bool) -> Self {
        let state = if signed_in { State::Connecting } else { State::SignedOut };
        Self { state, down_since: None, wait: FIRST_WAIT, first: FIRST_WAIT, max: MAX_WAIT }
    }

    pub(crate) fn with_waits(mut self, first: Duration, max: Duration) -> Self {
        (self.wait, self.first, self.max) = (first, first, max.max(first));
        self
    }

    pub(crate) fn state(&self) -> State {
        self.state
    }

    pub(crate) fn gate(&self, now: Instant) -> Result<(), Instant> {
        match self.state {
            State::Unreachable { since, retry_at } if now < retry_at => Err(since),
            _ => Ok(()),
        }
    }

    pub(crate) fn sending(&mut self) {
        if !matches!(self.state, State::Online) {
            self.state = State::Connecting;
        }
    }

    pub(crate) fn reached(&mut self) {
        self.state = State::Online;
        self.down_since = None;
        self.wait = self.first;
    }

    pub(crate) fn unreachable(&mut self, now: Instant, spread: u64) {
        let since = *self.down_since.get_or_insert(now);
        let wait_ms = self.wait.as_millis() as u64;
        let range = wait_ms * SPREAD_PERCENT / 100;
        let spread_ms = if range == 0 { 0 } else { spread % (2 * range + 1) };
        let retry_at = now + Duration::from_millis(wait_ms - range + spread_ms);
        self.state = State::Unreachable { since, retry_at };
        self.wait = (self.wait * 2).min(self.max);
    }

    pub(crate) fn signed_out(&mut self) {
        self.state = State::SignedOut;
    }

    pub(crate) fn signed_in(&mut self) {
        if matches!(self.state, State::SignedOut) {
            self.state = State::Connecting;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_backoff_doubles_spreads_and_resets() {
        let t0 = Instant::now();
        let mut link = Link::new(true);
        assert_eq!(link.state(), State::Connecting);
        link.unreachable(t0, 0);
        let State::Unreachable { since, retry_at } = link.state() else { panic!("unreachable") };
        assert_eq!((since, retry_at), (t0, t0 + Duration::from_secs(4)), "5 s less its 20 %");
        assert_eq!(link.gate(t0 + Duration::from_secs(3)), Err(t0));
        assert_eq!(link.gate(t0 + Duration::from_secs(4)), Ok(()));
        link.sending();
        assert_eq!(link.state(), State::Connecting);
        let t1 = t0 + Duration::from_secs(4);
        link.unreachable(t1, u64::MAX);
        let State::Unreachable { since, retry_at } = link.state() else { panic!("unreachable") };
        assert_eq!(since, t0, "unreachable since the first failure");
        assert!(retry_at >= t1 + Duration::from_secs(8) && retry_at <= t1 + Duration::from_secs(12), "{retry_at:?}");
        for _ in 0..20 {
            link.unreachable(t1, 7);
        }
        assert_eq!(link.wait, MAX_WAIT);
        link.reached();
        assert_eq!((link.state(), link.wait, link.gate(t1)), (State::Online, FIRST_WAIT, Ok(())));
        link.signed_out();
        assert_eq!(link.state(), State::SignedOut);
        link.signed_in();
        assert_eq!(link.state(), State::Connecting);
        assert_eq!(Link::new(false).state(), State::SignedOut);
    }
}
