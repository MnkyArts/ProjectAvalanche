pub mod add;
pub mod lists;
pub mod manage;
pub mod screen;
pub mod sort;
#[cfg(test)]
mod tests;
pub mod users;

use std::collections::{BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use ssx_ridernet_proto::association::{FriendList, GetLists, ListUpdate};
use ssx_ridernet_proto::notifications::Notification;
use ssx_ridernet_proto::session::SessionUser;
use ssx_ridernet_proto::useridentification::{LookupUsers, LookupUsersRequest};
use ssx_ridernet_proto::{Empty, EntityId, Online, OnlineError, Pending, Status, online};

use self::add::AddFriends;
use self::lists::{Change, Lists, Names};
use self::screen::{Record, Sources};
use self::users::{Lookup, Users};
use crate::game::challenges;
use crate::game::notifications::{Lane, MAX_HELD, Notifications, Subscription};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    SignIn,
    FriendsChanged,
    CardClosed,
}

// PORT(choice): at most three syncs wait, one per completion (a second of a kind that already waits adds nothing: the
// same lists are read and the same steps run), so a stream of list updates cannot queue requests without bound; the
// console queued each FriendSyncOp in its op processor (0x8289D448).
const MAX_QUEUED: usize = 3;

#[derive(Debug)]
enum Stage {
    Lists(Pending<GetLists>),
    Users(Pending<LookupUsers>, LookupUsersRequest),
}

const LANES: [Lane; 5] =
    [Lane::LIST_MEMBERS_UPDATED, Lane::USER_ADDED, Lane::USER_REMOVED, Lane::USER_UPDATED, Lane::USER_EXTENDED_DATA];

/// The least time from one sync a list update started to the next ([`Completion::FriendsChanged`]; the PORT(choice) at
/// [`Friends::on_list_update`]).
pub const LIST_SYNC_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Default)]
pub struct Friends {
    pub lists: Lists,
    pub names: Names,
    pub add: AddFriends,
    pub hidden: BTreeSet<u64>,
    pub records: Vec<Record>,
    pub records_dirty: bool,
    refresh_due: bool,
    globe_repost: bool,
    pub card: bool,
    pub manage: manage::Manage,
    pub controller: i64,
    pub own: Option<ssx_ridernet_proto::EntityId>,
    pub users: Users,
    pub told: Vec<u64>,
    sync: Option<(Stage, Completion)>,
    queued: VecDeque<Completion>,
    list_sync_due: bool,
    list_sync_at: Option<Instant>,
    connected: bool,
    signed_in: bool,
    notified: Vec<Subscription>,
}

impl Friends {
    pub fn step(&mut self, online: &mut dyn Online, connected: bool) {
        self.poll_requests(online, connected, Instant::now());
        self.refresh_records(None);
    }

    pub fn poll_requests(&mut self, online: &mut dyn Online, connected: bool, now: Instant) {
        self.connected = connected;
        self.take_notifications();
        self.send_list_sync(online, now);
        self.poll_sync(online, now);
        self.add.poll(online);
        self.manage.poll(online);
    }

    pub fn listen(&mut self, notifications: &Notifications) {
        if self.notified.is_empty() {
            self.notified = LANES.iter().map(|&lane| notifications.subscribe(lane)).collect();
        }
    }

    fn take_notifications(&mut self) {
        self.told.clear();
        for _ in 0..MAX_HELD * LANES.len() {
            let next = self.notified.iter().enumerate().filter_map(|(i, s)| s.next_arrival().map(|a| (a, i))).min();
            let Some(n) = next.and_then(|(_, i)| self.notified.get_mut(i)).and_then(Subscription::take) else {
                return;
            };
            self.on_notification(&n);
        }
    }

    fn send_list_sync(&mut self, online: &mut dyn Online, now: Instant) {
        if !self.list_sync_due {
            return;
        }
        if self.card {
            self.list_sync_due = false;
            return;
        }
        if self.list_sync_at.is_some_and(|at| now.saturating_duration_since(at) < LIST_SYNC_INTERVAL) {
            return;
        }
        self.list_sync_due = false;
        self.list_sync_at = Some(now);
        self.request_sync(online, Completion::FriendsChanged);
    }

    // PORT(choice): a sign-out of the port's RiderNet account drops everything of the account's friends, their users
    // with their status among it, so another account signing in never sees them, but keeps the profile's hidden set
    // (+0xC), which the profile's next save writes back (0x82452328, after 0x82452038 kept it to the friend list there
    // then); on the console the account was the profile's own, its sign-out took the player out of the online modes,
    // the UserManager let go of the local user and of the users held for it (0x82C0C9D4-0x82C0CA50) but kept the
    // cached ones, and the set came only from the profile's Load (0x82452C90) and the hide-and-show (0x82452DC0).
    pub fn reset(&mut self, online: &mut dyn Online) {
        match self.sync.take() {
            Some((Stage::Lists(pending), _)) => pending.cancel(online),
            Some((Stage::Users(pending, _), _)) => pending.cancel(online),
            None => {}
        }
        self.add.cancel(online);
        self.manage.cancel(online);
        let (notified, hidden) = (std::mem::take(&mut self.notified), std::mem::take(&mut self.hidden));
        *self = Friends { records_dirty: !self.records.is_empty(), notified, hidden, ..Friends::default() };
    }

    pub fn signed_in(&self) -> bool {
        self.connected && self.signed_in
    }

    pub fn start_sign_in(&mut self, online: &mut dyn Online) {
        self.signed_in = false;
        self.request_sync(online, Completion::SignIn);
    }

    pub fn sign_in_ended(&self) -> bool {
        self.signed_in
    }

    pub fn session(&self) -> bool {
        self.connected
            || self.lists.friends.is_some()
            || self.lists.pending.is_some()
            || !self.users.is_empty()
            || self.sync.is_some()
    }

    pub fn set_me(&mut self, me: Option<&SessionUser>) {
        self.own = me.map(|user| user.id);
        if let Some(me) = me {
            self.users.sign_in(me);
        }
    }

    pub fn post_targets(&self) -> Vec<EntityId> {
        self.users.targets(&self.lists)
    }

    pub fn request_sync(&mut self, online: &mut dyn Online, completion: Completion) {
        if self.sync.is_some() {
            if !self.queued.contains(&completion) && self.queued.len() < MAX_QUEUED {
                self.queued.push_back(completion);
            }
            return;
        }
        if completion == Completion::SignIn {
            self.names.clear();
        }
        match online::send::<GetLists>(online, &Empty {}) {
            Ok(pending) => self.sync = Some((Stage::Lists(pending), completion)),
            Err(_) => self.complete(completion, false),
        }
    }

    fn poll_sync(&mut self, online: &mut dyn Online, now: Instant) {
        match self.sync.take() {
            Some((Stage::Lists(pending), completion)) => match pending.poll(online) {
                Status::Pending => self.sync = Some((Stage::Lists(pending), completion)),
                Status::Ready(Ok(lists)) => {
                    self.lists.file(lists);
                    self.look_up(online, completion, now);
                    if let Some((Stage::Users(..), _)) = &self.sync {
                        self.poll_sync(online, now);
                    }
                }
                Status::Ready(Err(_)) => self.end_sync(online, completion, false),
            },
            Some((Stage::Users(pending, asked), completion)) => match pending.poll(online) {
                Status::Pending => self.sync = Some((Stage::Users(pending, asked), completion)),
                Status::Ready(end) => {
                    let end = end.and_then(|answer| match answer.answers(&asked) {
                        Ok(()) => Ok(answer),
                        Err(e) => Err(OnlineError::InvalidAnswer(format!("lookupUsers: {e}"))),
                    });
                    let answered = end.map(|answer| self.users.answered(&answer, now)).is_ok();
                    self.end_sync(online, completion, answered);
                }
            },
            None => {}
        }
    }

    // PORT(choice): a lookup ended locally ends the sync in the same step. The console's 0x82C0D6F0 queued a job
    // instead (0x4C bytes, vtable 0x82151C3C, on the hub's scheduler +0x550 with no delay: 0x82C0D780-0x82C0D850),
    // which ran the completion from the scheduler.
    fn look_up(&mut self, online: &mut dyn Online, completion: Completion, now: Instant) {
        match self.users.lookup(&self.lists, now) {
            Lookup::Nothing => self.end_sync(online, completion, true),
            Lookup::OverCap => self.end_sync(online, completion, false),
            Lookup::Send(request) => match online::send::<LookupUsers>(online, &request) {
                Ok(pending) => self.sync = Some((Stage::Users(pending, request), completion)),
                Err(_) => self.end_sync(online, completion, false),
            },
        }
    }

    fn end_sync(&mut self, online: &mut dyn Online, completion: Completion, answered: bool) {
        self.complete(completion, answered);
        if let Some(next) = self.queued.pop_front() {
            self.request_sync(online, next);
        }
    }

    fn complete(&mut self, completion: Completion, answered: bool) {
        match completion {
            Completion::SignIn => {
                self.names.rebuild(&self.lists);
                self.names.reset_new();
                self.signed_in = true;
            }
            Completion::FriendsChanged => {
                self.names.rebuild(&self.lists);
                self.after_change();
            }
            Completion::CardClosed => {
                if answered {
                    self.names.rebuild(&self.lists);
                    self.globe_repost = true;
                }
                self.card = false;
                self.after_change();
            }
        }
    }

    fn after_change(&mut self) {
        self.add.prune(&self.lists);
        if !self.records.is_empty() {
            self.refresh_due = true;
        }
        self.records_dirty = true;
    }

    pub fn take_globe_repost(&mut self) -> bool {
        std::mem::take(&mut self.globe_repost)
    }

    pub fn refresh_due(&self) -> bool {
        self.refresh_due
    }

    pub fn refresh_records(&mut self, counts: Option<&challenges::CountSource>) -> bool {
        if !std::mem::take(&mut self.refresh_due) || self.records.is_empty() {
            return false;
        }
        let mut records = std::mem::take(&mut self.records);
        screen::refresh(&mut records, &Sources { counts, ..self.sources(&[]) });
        self.records = records;
        true
    }
}

impl Friends {
    pub fn sources<'a>(&'a self, offers: &'a [add::Offer]) -> Sources<'a> {
        Sources {
            lists: &self.lists,
            names: &self.names,
            controller: self.controller,
            hidden: &self.hidden,
            offers,
            own: self.own,
            users: &self.users,
            counts: None,
        }
    }

    pub fn build_records(&mut self) {
        self.build_records_with(None);
    }

    pub fn build_records_with(&mut self, counts: Option<&challenges::CountSource>) {
        let offers = self.add.offers(&self.lists);
        self.records = screen::build(&Sources { counts, ..self.sources(&offers) });
        self.records_dirty = true;
    }

    pub fn clear_records(&mut self) {
        self.records.clear();
        self.refresh_due = false;
        self.records_dirty = true;
    }

    pub fn offer(&mut self, online: &mut dyn Online, ids: &[u64], via: u64) -> bool {
        let Some(own) = self.own else { return false };
        self.add.offer(online, &self.lists, own, ids, via);
        true
    }

    pub fn on_notification(&mut self, notification: &Notification) -> Vec<Change> {
        match notification {
            Notification::ListMembersUpdated(update) => self.on_list_update(update),
            Notification::UserAdded(_)
            | Notification::UserRemoved(_)
            | Notification::UserUpdated(_)
            | Notification::UserExtendedDataUpdated(_) => {
                if let Some(key) = self.users.on_notification(notification) {
                    self.told.push(key);
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    pub fn on_list_update(&mut self, update: &ListUpdate) -> Vec<Change> {
        let changes = self.lists.apply(update);
        // PORT(choice): an update of the friend list stands for the console's XN_FRIENDS_FRIEND_ADDED / REMOVED as well
        // (0x04000002 / 0x04000003, 0x82393B20 → 0x823855C0): a sync with completion 0x82384D88 follows, none while a
        // card is up (+0x1FF8), and at most one per LIST_SYNC_INTERVAL (5 s) from the last: the first goes at the next
        // step, the updates within 5 s of it make one more at the interval's end. Each sync's end refreshes the screen's
        // records with the challenge counts (0x82470790 → 0x8246FC88 → 0x8246E7C8 over every Explore drop's rows, 154
        // drops of up to 101 rows; at the caps of 100 friends 3-6 ms a refresh since the counts take one pass, 230-260
        // ms before), and the service can push an update with every answer and every poll, so a sync per update would
        // let it ask for a refresh in every frame. The console's events came from Xbox Live, whose friends the friend
        // list mirrored, each with its sync.
        if update.list == FriendList::Friends && !self.card {
            self.list_sync_due = true;
        }
        changes
    }

    pub fn open_card(&mut self, online_status: i32) -> bool {
        if online_status != 2 || self.card {
            return false;
        }
        self.card = true;
        true
    }

    pub fn close_card(&mut self, online: &mut dyn Online) {
        if self.card {
            self.request_sync(online, Completion::CardClosed);
        }
    }

    pub fn take_new_friends(&mut self) -> Option<(i32, String)> {
        let (count, name) = self.names.new_friends();
        if count <= 0 {
            return None;
        }
        let out = (count, name.to_owned());
        self.names.reset_new();
        Some(out)
    }

    pub fn hide_show(&mut self, index: usize) -> bool {
        let Some(r) = self.records.get_mut(index) else { return false };
        if r.state != screen::STATE_FRIEND {
            return false;
        }
        let hide = !r.hidden;
        if hide {
            self.hidden.insert(r.id);
        } else {
            self.hidden.remove(&r.id);
        }
        r.hidden = hide;
        self.keep_friends_hidden();
        self.records_dirty = true;
        true
    }

    fn keep_friends_hidden(&mut self) {
        if let Some(friends) = self.lists.friends.as_ref().filter(|l| !l.is_empty()) {
            let members: BTreeSet<u64> = friends.iter().map(|m| m.entity.get()).collect();
            self.hidden.retain(|id| members.contains(id));
        }
    }

    pub fn load_hidden(&mut self, ids: &[u64]) {
        self.hidden.extend(ids.iter().copied());
        self.keep_friends_hidden();
    }

    pub fn save_hidden(&mut self) -> Vec<u64> {
        self.keep_friends_hidden();
        let mut ids: Vec<u64> = self.hidden.iter().copied().collect();
        ids.sort_by_key(|&id| id as i64);
        ids
    }
}
