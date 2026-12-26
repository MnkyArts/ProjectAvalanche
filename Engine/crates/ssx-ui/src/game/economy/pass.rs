use super::dime::Scan;
use super::{EVENT_CATALOGUE, EVENT_RESCAN, EVENT_STORE};

pub const COUNTDOWN: u32 = 0x14;
pub const DISCONNECTED_TICKS: u32 = 0x64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub id: u32,
    pub value: u32,
}

pub const STATE_CHANGED: u32 = 0xDEA1_2104;
pub const SCAN_CONTENT: u32 = 2;
pub const PARSE_CONFIG: u32 = 1;
pub const CATALOGUE_LOADED: u32 = 0xDEA1_4000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rest {
    #[default]
    Initial,
    Ready,
    Disconnected {
        ticks: u32,
    },
    Looping,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    Pending,
    Set,
    Kept,
}

#[derive(Clone, Debug)]
pub struct Pass {
    pub rest: Rest,
    live: Option<bool>,
    pub countdown: u32,
    connected: Option<bool>,
    clock: u32,
    rescan: bool,
}

impl Default for Pass {
    fn default() -> Self {
        Pass { rest: Rest::Initial, live: None, countdown: 0, connected: None, clock: 0, rescan: true }
    }
}

impl Pass {
    pub fn live(&self) -> Option<bool> {
        self.live
    }

    // PORT(choice): XN_LIVE_CONNECTIONCHANGED is the port's link reaching or leaving `Connected` (the service's check);
    // the console's system sent it when the Xbox Live connection changed.
    pub fn observe(&mut self, signed_in: bool, connected: bool) {
        self.live.get_or_insert(signed_in);
        if self.connected.replace(connected).is_some_and(|before| before != connected) {
            self.connection_changed();
        }
    }

    fn refresh(&mut self, signed_in: bool) -> bool {
        self.live.replace(signed_in).unwrap_or(signed_in)
    }

    fn run(&mut self, scan: Scan, signed_in: bool) -> Vec<Event> {
        if self.live != Some(true) {
            self.refresh(signed_in);
        }
        let mut posts = vec![Event { id: STATE_CHANGED, value: SCAN_CONTENT }];
        for _ in 0..scan.loads {
            posts.push(Event { id: STATE_CHANGED, value: PARSE_CONFIG });
            posts.push(Event { id: CATALOGUE_LOADED, value: 0 });
            posts.push(Event { id: STATE_CHANGED, value: SCAN_CONTENT });
        }
        if scan.looping {
            self.rest = Rest::Looping;
            return posts;
        }
        self.rescan = false;
        let live = self.live == Some(true);
        if scan.listed {
            posts.push(Event { id: EVENT_CATALOGUE, value: 0 });
        }
        posts.push(Event { id: EVENT_RESCAN, value: u32::from(!live) });
        if live {
            posts.push(Event { id: EVENT_STORE, value: 1 });
            self.rest = Rest::Ready;
        } else {
            self.rest = Rest::Disconnected { ticks: 0 };
        }
        posts
    }

    pub fn refresh_request(&mut self) -> Refresh {
        if self.rescan {
            return Refresh::Pending;
        }
        match self.rest {
            Rest::Ready | Rest::Disconnected { .. } => {
                self.rescan = true;
                Refresh::Set
            }
            Rest::Initial | Rest::Looping => Refresh::Kept,
        }
    }

    pub fn load(&mut self, scan: &mut dyn FnMut() -> Option<Scan>, signed_in: bool) -> Vec<Event> {
        self.live.get_or_insert(signed_in);
        if self.rest == Rest::Looping {
            return Vec::new();
        }
        match scan() {
            Some(scan) => self.run(scan, signed_in),
            None => Vec::new(),
        }
    }

    pub fn user_changed(&mut self, scan: &mut dyn FnMut() -> Scan, signed_in: bool) -> Vec<Event> {
        self.live.get_or_insert(signed_in);
        self.countdown = COUNTDOWN;
        match self.rest {
            Rest::Initial | Rest::Looping => Vec::new(),
            Rest::Ready | Rest::Disconnected { .. } => self.run(scan(), signed_in),
        }
    }

    pub fn connection_changed(&mut self) {
        self.countdown = COUNTDOWN;
    }

    pub fn tick(&mut self, scan: &mut dyn FnMut() -> Scan, signed_in: bool) -> Vec<Event> {
        let mut posts = Vec::new();
        match self.rest {
            Rest::Disconnected { ticks } if ticks < DISCONNECTED_TICKS => {
                self.rest = Rest::Disconnected { ticks: ticks + 1 };
            }
            Rest::Disconnected { .. } => {
                self.rest = Rest::Disconnected { ticks: 0 };
                self.refresh(signed_in);
                if self.live == Some(true) {
                    posts.extend(self.run(scan(), signed_in));
                }
            }
            Rest::Ready if self.rescan => posts.extend(self.run(scan(), signed_in)),
            Rest::Initial | Rest::Ready | Rest::Looping => {}
        }
        if self.countdown > 0 {
            self.countdown -= 1;
            if self.countdown == 0 {
                let before = self.refresh(signed_in);
                let now = self.live == Some(true);
                match (before, now, self.rest) {
                    (true, false, Rest::Ready) | (false, true, Rest::Ready | Rest::Disconnected { .. }) => {
                        posts.extend(self.run(scan(), signed_in));
                    }
                    (false, false, _) => self.countdown = COUNTDOWN,
                    _ => {}
                }
            }
        }
        posts
    }

    // PORT(choice): the port runs DIME's ticks in the store's update, two per three FE updates (50 ms each at 30 Hz);
    // the PC port has no DIME thread. The console's thread 0x829127E0 ran the pump 0x82906C68 (0x829128B8) and slept
    // 50 ms after each one (0x829128D8 → 0x8287C908 → KeDelayExecutionThread, the word DimeManager+0x20 = 0x32 set at
    // 0x83137244 / 0x83137264), so its countdown of 20 ticks took a second and state 6's 100 ticks five, plus the
    // pumps' own time.
    pub fn update(&mut self, scan: &mut dyn FnMut() -> Scan, signed_in: bool) -> Vec<Event> {
        self.live.get_or_insert(signed_in);
        self.clock += 2;
        let mut posts = Vec::new();
        while self.clock >= 3 {
            self.clock -= 3;
            posts.extend(self.tick(scan, signed_in));
        }
        posts
    }
}
