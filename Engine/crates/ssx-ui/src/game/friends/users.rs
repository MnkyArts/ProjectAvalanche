use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use ssx_ridernet_proto::notifications::Notification;
use ssx_ridernet_proto::session::SessionUser;
use ssx_ridernet_proto::useridentification::{ExtendedData, LookupUsersRequest, UserDataResponse};
use ssx_ridernet_proto::{AccountName, EntityId};

use super::lists::Lists;

pub const MAX_USERS: usize = 0x80;
pub const VALID_FOR: Duration = Duration::from_millis(1000);
pub const STATUS_ONLINE: u8 = 2;
pub const LOOKUP_OVER_CAP: u32 = 0x4001_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub name: AccountName,
    pub word: u32,
    pub data: ExtendedData,
    holds: u16,
    added: bool,
    answered: Option<Instant>,
}

impl User {
    pub fn status(&self) -> u8 {
        if self.word & 1 == 0 { 0 } else { 1 + ((self.word >> 1) & 1) as u8 }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    Nothing,
    OverCap,
    Send(LookupUsersRequest),
}

#[derive(Clone, Debug, Default)]
pub struct Users {
    users: HashMap<u64, User>,
    cached: VecDeque<u64>,
    held: VecDeque<u64>,
    local: Option<u64>,
}

impl Users {
    pub fn len(&self) -> usize {
        self.users.len()
    }

    pub fn is_empty(&self) -> bool {
        self.users.is_empty()
    }

    pub fn get(&self, id: u64) -> Option<&User> {
        self.users.get(&id)
    }

    // PORT(choice): the user is looked up by its id at every read. The console cached the user object's address in the
    // list member (+0x58, 0x82C05C74, by 0x82C05C18) until the member was made again at the next `getLists` answer
    // (0x82C06A90 from 0x82C0738C), which reads the same user while it lives; a user freed in between (dropped at the
    // cap, or let go by `UserRemoved`) left that address pointing at the freed object.
    pub fn status(&self, id: u64) -> Option<u8> {
        self.users.get(&id).map(User::status)
    }

    // PORT(choice): `ALOC` and `EXID` pass: the port's users carry the entity id as `EXID` (the id fills the game's
    // XUID slots, never 0), and the protocol carries no locale, so `ALOC` is not carried. On the console
    // EA's answers carried both (0x82C0C7A8 stores EXID, 0x82C0C7B8 ALOC while it is 0), and a user without them was
    // looked up again at every sync.
    pub fn valid(&self, id: u64, now: Instant) -> bool {
        self.users.get(&id).is_some_and(|user| {
            let fresh = user.answered.is_some_and(|at| now.saturating_duration_since(at) <= VALID_FOR);
            user.holds != 0 || fresh
        })
    }
}

impl Users {
    // PORT(choice): the friend list's members (type 1, the list the two readers of the status walk: 0x8246FC88 and
    // 0x82452598), by their entity ids. The console looked up every id of its Xbox Live roster, friends and requests
    // alike, by external id (0x828AA198 → 0x82C0E550).
    pub fn lookup(&self, lists: &Lists, now: Instant) -> Lookup {
        let Some(friends) = lists.friends.as_ref() else { return Lookup::Nothing };
        let users: Vec<EntityId> = friends.iter().map(|m| m.entity).filter(|id| !self.valid(id.get(), now)).collect();
        if users.is_empty() {
            return Lookup::Nothing;
        }
        let held = self.users.len() - self.cached.len();
        if users.len() + held > MAX_USERS {
            return Lookup::OverCap;
        }
        Lookup::Send(LookupUsersRequest { users })
    }

    pub fn answered(&mut self, answer: &UserDataResponse, now: Instant) {
        for entry in &answer.users {
            if let Some(user) = self.file(entry.entity, &entry.name, true).and_then(|key| self.users.get_mut(&key)) {
                user.word = entry.flags;
                user.data = entry.data;
                user.answered = Some(now);
            }
        }
    }

    pub fn on_notification(&mut self, notification: &Notification) -> Option<u64> {
        match notification {
            Notification::UserAdded(added) => {
                let key = self.file(added.entity, &added.name, false)?;
                if let Some(user) = self.users.get_mut(&key)
                    && !std::mem::replace(&mut user.added, true)
                {
                    user.data = added.data;
                    return Some(key);
                }
                self.release(key);
            }
            Notification::UserRemoved(removed) => {
                let key = removed.entity.get();
                if let Some(user) = self.users.get_mut(&key)
                    && std::mem::replace(&mut user.added, false)
                {
                    self.release(key);
                }
            }
            Notification::UserUpdated(status) => {
                if let Some(user) = self.users.get_mut(&status.entity.get()) {
                    user.word = status.flags;
                }
            }
            Notification::UserExtendedDataUpdated(update) => {
                let key = update.entity.get();
                let user = self.users.get_mut(&key)?;
                user.data = update.data;
                return Some(key);
            }
            _ => {}
        }
        None
    }

    // PORT(choice): made when the port's service has answered the session's account (`RiderNet::me`); the console made
    // it at Blaze's login state 11 from the login's user slot (+0xB4, +0xE8), which the port's sign-in replaces.
    pub fn sign_in(&mut self, me: &SessionUser) {
        if self.local.is_none() {
            self.local = self.file(me.id, &me.name, false);
        }
    }

    // PORT(choice): a member without a user is not a target. The console read the status word of the user 0x82C05C18
    // returned without a test for none (0x824525EC → 0x824525F0), so a member without one read the word at address
    // 0x44.
    pub fn targets(&self, lists: &Lists) -> Vec<EntityId> {
        let members = lists.friends.iter().flatten();
        members.filter(|m| self.status(m.entity.get()) == Some(STATUS_ONLINE)).map(|m| m.entity).collect()
    }
}

impl Users {
    // PORT(choice): a user is found by its key alone. The console searched by name next (0x82C0B708: the cached list,
    // then the held list, names equal but for the case of A-Z, 0x82BFA150) and gave a user so found the new key
    // (0x82C0C6FC-0x82C0C76C): its names were Xbox Live gamertags, one account each, so a name found was the same
    // account met under another kind of key. The port keys every user by its account's id, and its names are not one
    // account each: only the account's id is unique, not its name. The search by name would only ever find another
    // account of the same name and take it over:
    // two friends of one name would share one user (one of them always offline, never a post's target, asked again at
    // every sync), and a `UserAdded` of a stranger named like a friend would take the friend's user.
    fn file(&mut self, id: EntityId, name: &AccountName, cache: bool) -> Option<u64> {
        let key = id.get();
        match self.users.get_mut(&key) {
            Some(user) => {
                name.clone_into(&mut user.name);
                self.unlink(key);
            }
            None => {
                if self.users.len() == MAX_USERS
                    && let Some(&oldest) = self.cached.back()
                {
                    self.release(oldest);
                }
                // PORT(choice): no user is made past MAX_USERS (0x80), so a service cannot make the game hold users
                // without bound; the console's pool took more from its "OverflowMemList" (0x82C0EEC8 at 0x82C0C674)
                // when no cached user was left to drop.
                if self.users.len() >= MAX_USERS {
                    return None;
                }
                let user = User {
                    name: name.clone(),
                    word: 0,
                    data: ExtendedData::default(),
                    holds: 0,
                    added: false,
                    answered: None,
                };
                self.users.insert(key, user);
            }
        }
        let user = self.users.get_mut(&key)?;
        if cache && user.holds == 0 {
            self.cached.push_front(key);
        } else {
            user.holds = user.holds.wrapping_add(1);
            self.held.push_front(key);
        }
        Some(key)
    }

    fn release(&mut self, key: u64) {
        let Some(user) = self.users.get_mut(&key) else { return };
        let was_held = user.holds != 0;
        if was_held {
            user.holds -= 1;
            if user.holds != 0 {
                return;
            }
        }
        self.unlink(key);
        if was_held {
            self.cached.push_back(key);
        } else {
            self.users.remove(&key);
            if self.local == Some(key) {
                self.local = None;
            }
        }
    }

    fn unlink(&mut self, key: u64) {
        if let Some(at) = self.cached.iter().position(|k| *k == key) {
            self.cached.remove(at);
        } else if let Some(at) = self.held.iter().position(|k| *k == key) {
            self.held.remove(at);
        }
    }
}
