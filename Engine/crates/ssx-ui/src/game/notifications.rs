mod poll;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use ssx_ridernet_proto::Component;
use ssx_ridernet_proto::notifications::Notification;

pub use poll::{Poller, RETRY_FIRST_MS};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Lane {
    pub component: Component,
    pub id: u16,
}

impl Lane {
    pub const REPORT_RESULT: Self = Self { component: Component::GameReporting, id: 114 };
    pub const LIST_MEMBERS_UPDATED: Self = Self { component: Component::AssociationLists, id: 1 };
    pub const SERVER_ACTIVITY: Self = Self { component: Component::ActivityFeed, id: 1 };
    pub const USER_ADDED: Self = Self { component: Component::UserSessions, id: 2 };
    pub const USER_REMOVED: Self = Self { component: Component::UserSessions, id: 3 };
    pub const USER_UPDATED: Self = Self { component: Component::UserSessions, id: 5 };
    pub const USER_EXTENDED_DATA: Self = Self { component: Component::UserSessions, id: 1 };

    pub const fn of(notification: &Notification) -> Self {
        Self { component: notification.component(), id: notification.id() }
    }
}

// PORT(choice): 200, at least as many as an honest service queues for one account, so a feature that takes its
// notifications each frame never loses one. The console called the component's functor at once on receiving the
// notification (0x82C24668 → component+0xC) and held none.
pub const MAX_HELD: usize = 200;

#[derive(Clone, Default)]
pub struct Notifications {
    table: Arc<Mutex<Table>>,
}

impl std::fmt::Debug for Notifications {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let table = self.lock();
        f.debug_struct("Notifications").field("lanes", &table.lanes.len()).finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Table {
    lanes: HashMap<Lane, Holder>,
    next: u64,
    poll_soon: bool,
    arrivals: u64,
}

struct Holder {
    subscription: u64,
    held: VecDeque<(u64, Notification)>,
}

impl Notifications {
    pub fn none() -> &'static Self {
        static NONE: OnceLock<Notifications> = OnceLock::new();
        NONE.get_or_init(Self::default)
    }

    pub fn subscribe(&self, lane: Lane) -> Subscription {
        let mut table = self.lock();
        let subscription = table.next;
        table.next = table.next.wrapping_add(1);
        table.lanes.insert(lane, Holder { subscription, held: VecDeque::new() });
        Subscription { table: Arc::clone(&self.table), lane, id: subscription }
    }

    pub fn dispatch(&self, notification: Notification) -> bool {
        let mut table = self.lock();
        let arrival = table.arrivals;
        let Some(holder) = table.lanes.get_mut(&Lane::of(&notification)) else { return false };
        if holder.held.len() >= MAX_HELD {
            holder.held.pop_front();
        }
        holder.held.push_back((arrival, notification));
        table.arrivals = arrival.wrapping_add(1);
        true
    }

    fn take_poll_soon(&self) -> bool {
        std::mem::take(&mut self.lock().poll_soon)
    }

    fn lock(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Subscription {
    table: Arc<Mutex<Table>>,
    lane: Lane,
    id: u64,
}

impl std::fmt::Debug for Subscription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subscription").field("lane", &self.lane).field("holds", &self.holds()).finish()
    }
}

impl Subscription {
    pub fn lane(&self) -> Lane {
        self.lane
    }

    pub fn holds(&self) -> bool {
        self.lock().lanes.get(&self.lane).is_some_and(|h| h.subscription == self.id)
    }

    pub fn take(&mut self) -> Option<Notification> {
        let mut table = self.lock();
        let holder = table.lanes.get_mut(&self.lane).filter(|h| h.subscription == self.id)?;
        holder.held.pop_front().map(|(_, notification)| notification)
    }

    pub fn next_arrival(&self) -> Option<u64> {
        let table = self.lock();
        let holder = table.lanes.get(&self.lane).filter(|h| h.subscription == self.id)?;
        holder.held.front().map(|(arrival, _)| *arrival)
    }

    pub fn poll_soon(&self) {
        self.lock().poll_soon = true;
    }

    fn lock(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let mut table = self.lock();
        if table.lanes.get(&self.lane).is_some_and(|h| h.subscription == self.id) {
            table.lanes.remove(&self.lane);
        }
    }
}
