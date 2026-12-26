use std::collections::VecDeque;

use crate::game::ridernet::Link;

pub mod hub {
    pub const INITIALIZED: u32 = 3;
    pub const NETWORK_INITIALIZE_TRANSITION: u32 = 6;
    pub const NETWORK_INITIALIZED: u32 = 7;
    pub const CONNECT_TRANSITION: u32 = 8;
    pub const CONNECTED: u32 = 9;
    pub const AUTHENTICATE_TRANSITION: u32 = 10;
    pub const AUTHENTICATED: u32 = 11;
}

pub const ERR_NETWORK_INIT: u32 = 0x800D_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transition {
    pub old: u32,
    pub new: u32,
    pub error: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateChanged {
    pub new: i32,
    pub previous: i32,
    pub error_flag: bool,
    pub error: u32,
}

pub fn mapped(hub: u32) -> i32 {
    match hub {
        6..=11 => hub as i32 - 5,
        _ => 0,
    }
}

pub const RING_SLOTS: usize = 11;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateQueue {
    slots: VecDeque<Transition>,
}

impl StateQueue {
    pub fn push(&mut self, t: Transition) {
        if self.slots.len() == RING_SLOTS - 1 {
            self.slots.pop_front();
        }
        self.slots.push_back(t);
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn drain(&mut self) -> Vec<StateChanged> {
        self.slots
            .drain(..)
            .map(|t| StateChanged {
                new: mapped(t.new),
                previous: mapped(t.old),
                error_flag: t.error != 0,
                error: t.error,
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Received {
    pub reset_config: bool,
    pub crossed_2: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineManager {
    hub: u32,
    state: i32,
    pub queue: StateQueue,
}

impl Default for OnlineManager {
    fn default() -> Self {
        OnlineManager { hub: hub::INITIALIZED, state: 0, queue: StateQueue::default() }
    }
}

impl OnlineManager {
    pub fn hub(&self) -> u32 {
        self.hub
    }

    pub fn state(&self) -> i32 {
        self.state
    }

    pub fn service_connected(&self) -> bool {
        self.hub >= hub::CONNECTED
    }

    pub fn set_hub(&mut self, new: u32, error: u32) -> Option<Transition> {
        if new == self.hub {
            return None;
        }
        let t = Transition { old: self.hub, new, error };
        self.hub = new;
        self.queue.push(t);
        Some(t)
    }

    pub fn post(&mut self) -> Vec<(StateChanged, Received)> {
        self.queue
            .drain()
            .into_iter()
            .map(|m| {
                let previous = self.state;
                self.state = m.new;
                let received = Received { reset_config: m.new < 4, crossed_2: (m.new < 2) != (previous < 2) };
                (m, received)
            })
            .collect()
    }

    // PORT(choice): the port's link stands for Blaze's connection: a check under way below 8 walks the connect's states
    // 6, 7, 8 (0x82C5A420 below 9, the timer 0x82C5C5B0 at 6, 0x82C5C4F0 below 8); the check answered is CONNECTED 9;
    // the link lost (the check failed, a later request did, or the session ended) runs the disconnect 0x82BEF1F0 (9,
    // only above 9) and the network's end at INITIALIZED 3 (only above 3) with the network-init timeout's error value
    // 0x800D0000, the one value the console's hub passed when its network did not come up (its readers, the connect
    // job 0x828A8E30 and the entitlement job 0x828A9130, only tell it from other non-zero values for a result that
    // 0x824AE7B8 and 0x824AF720 then treat as any failure). The console's hub ran these states on Xbox Live's network
    // and the redirector, which the PC port does not have; the login's states 10 and 11 are the login's
    // ([`super::login`]).
    pub fn pump(&mut self, link: Link) -> Vec<Transition> {
        let mut out = Vec::new();
        let mut set = |m: &mut Self, new, error| out.extend(m.set_hub(new, error));
        match link {
            Link::Connecting | Link::Connected => {
                if self.hub < hub::NETWORK_INITIALIZE_TRANSITION {
                    set(self, hub::NETWORK_INITIALIZE_TRANSITION, 0);
                }
                if self.hub < hub::NETWORK_INITIALIZED {
                    set(self, hub::NETWORK_INITIALIZED, 0);
                }
                if self.hub < hub::CONNECT_TRANSITION {
                    set(self, hub::CONNECT_TRANSITION, 0);
                }
                if link == Link::Connected && self.hub < hub::CONNECTED {
                    set(self, hub::CONNECTED, 0);
                }
            }
            Link::Unreachable | Link::SignedOut => {
                if self.hub > hub::CONNECTED {
                    set(self, hub::CONNECTED, 0);
                }
                if self.hub > hub::INITIALIZED {
                    set(self, hub::INITIALIZED, ERR_NETWORK_INIT);
                }
            }
        }
        out
    }
}
