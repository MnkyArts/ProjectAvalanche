use std::collections::BTreeMap;

use ssx_ridernet_proto::useridentification::{LookupUser, LookupUserRequest};
use ssx_ridernet_proto::{EntityId, Online, Pending, Status, online};

use super::lists::Lists;

pub const MAX_ENTRIES: usize = 25;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub player: u64,
    pub via: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub name: String,
    pub player: u64,
    pub via: u64,
}

#[derive(Debug, Default)]
pub struct AddFriends {
    entries: BTreeMap<i64, Entry>,
    lookups: BTreeMap<i64, Pending<LookupUser>>,
}

impl AddFriends {
    pub fn offer(&mut self, online: &mut dyn Online, lists: &Lists, own: EntityId, ids: &[u64], via: u64) {
        if lists.friends.is_none() {
            return;
        }
        for &id in ids {
            if id == own.get() || lists.is_friend(id) || self.entries.len() >= MAX_ENTRIES {
                continue;
            }
            let key = id as i64;
            self.entries.insert(key, Entry { name: String::new(), player: id, via });
            let Some(entity) = EntityId::new(id) else { continue };
            // PORT(choice): one `lookupUser` in flight per id: an id offered again while its lookup runs takes that
            // lookup's answer, so a stream of posts cannot pile up requests; the console sent one per offer
            // (0x82C0CBB0, which answers from BlazeSDK's user cache when it can).
            if self.lookups.contains_key(&key) {
                continue;
            }
            if let Ok(pending) = online::send::<LookupUser>(online, &LookupUserRequest { entity }) {
                self.lookups.insert(key, pending);
            }
        }
    }

    pub fn poll(&mut self, online: &mut dyn Online) {
        let mut ended = Vec::new();
        for (&id, pending) in &self.lookups {
            match pending.poll(online) {
                Status::Pending => {}
                Status::Ready(answer) => {
                    ended.push(id);
                    if let Ok(user) = answer
                        && let Some(entry) = self.entries.get_mut(&(user.entity.get() as i64))
                    {
                        user.name.as_str().clone_into(&mut entry.name);
                    }
                }
            }
        }
        for id in ended {
            self.lookups.remove(&id);
        }
    }

    pub fn prune(&mut self, lists: &Lists) {
        if lists.friends.is_some() {
            self.entries.retain(|_, e| !lists.is_friend(e.player));
        }
    }

    pub fn offers(&self, lists: &Lists) -> Vec<Offer> {
        self.entries
            .values()
            .filter(|e| !lists.is_pending(e.player))
            .map(|e| Offer { name: e.name.clone(), player: e.player, via: e.via })
            .collect()
    }

    pub fn lookups_in_flight(&self) -> usize {
        self.lookups.len()
    }

    pub fn cancel(&mut self, online: &mut dyn Online) {
        for (_, pending) in std::mem::take(&mut self.lookups) {
            pending.cancel(online);
        }
    }

    pub fn first_named(&self) -> (usize, Option<&str>) {
        let name = self.entries.values().map(|e| e.name.as_str()).find(|n| !n.is_empty());
        (self.entries.len(), name)
    }
}
