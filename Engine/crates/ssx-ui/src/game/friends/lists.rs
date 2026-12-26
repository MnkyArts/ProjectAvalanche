use std::collections::{BTreeMap, BTreeSet};

use ssx_ridernet_proto::association::{
    FriendList, FriendLists, ListMember, ListUpdate, ListUpdateType, MAX_FRIENDS, MAX_PENDING,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Members {
    list: Vec<ListMember>,
    ids: BTreeSet<u64>,
}

impl Members {
    pub fn contains(&self, id: u64) -> bool {
        self.ids.contains(&id)
    }

    fn push(&mut self, member: ListMember) {
        self.ids.insert(member.entity.get());
        self.list.push(member);
    }

    fn remove(&mut self, at: usize) -> ListMember {
        let member = self.list.remove(at);
        if !self.list.iter().any(|m| m.entity == member.entity) {
            self.ids.remove(&member.entity.get());
        }
        member
    }
}

impl From<Vec<ListMember>> for Members {
    fn from(list: Vec<ListMember>) -> Self {
        let ids = list.iter().map(|m| m.entity.get()).collect();
        Members { list, ids }
    }
}

impl std::ops::Deref for Members {
    type Target = [ListMember];

    fn deref(&self) -> &[ListMember] {
        &self.list
    }
}

impl<'a> IntoIterator for &'a Members {
    type Item = &'a ListMember;
    type IntoIter = std::slice::Iter<'a, ListMember>;

    fn into_iter(self) -> Self::IntoIter {
        self.list.iter()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lists {
    pub friends: Option<Members>,
    pub pending: Option<Members>,
}

impl Lists {
    // PORT(choice): the service names the two lists by their role (`friends`, `pending`) instead of a `TYPE` number,
    // and the port files them by that role, so the pending list's `TYPE` needs no value; an update of `pending` reaches
    // the list `getLists` answered as `pending`. The console filed each answered list under the `TYPE` EA's answer
    // gave it (the type map +0x1D4) and the pending list's `TYPE` is not in the executable.
    pub fn file(&mut self, answer: FriendLists) {
        self.friends = Some(answer.friends.into());
        self.pending = Some(answer.pending.into());
    }

    fn list_mut(&mut self, list: FriendList) -> Option<&mut Members> {
        match list {
            FriendList::Friends => self.friends.as_mut(),
            FriendList::Pending => self.pending.as_mut(),
            FriendList::Sent => None,
        }
    }

    pub fn apply(&mut self, update: &ListUpdate) -> Vec<Change> {
        let Some(members) = self.list_mut(update.list) else { return Vec::new() };
        let cap = match update.list {
            FriendList::Pending => MAX_PENDING,
            FriendList::Friends | FriendList::Sent => MAX_FRIENDS,
        };
        let mut changes = Vec::new();
        for u in &update.updates {
            let at = members.iter().position(|m| m.entity == u.member.entity);
            match (u.update, at) {
                (ListUpdateType::Add, None) => {
                    // PORT(choice): an add past the list's cap (100, the answers' own) is dropped, so a service that
                    // sends more cannot grow the game's list without bound; the console's list had no cap.
                    if members.len() < cap {
                        members.push(u.member.clone());
                        changes.push(Change {
                            list: update.list,
                            update: ListUpdateType::Add,
                            member: u.member.clone(),
                        });
                    }
                }
                (ListUpdateType::Remove, Some(i)) => {
                    let member = members.remove(i);
                    changes.push(Change { list: update.list, update: ListUpdateType::Remove, member });
                }
                _ => {}
            }
        }
        changes
    }

    pub fn is_friend(&self, id: u64) -> bool {
        self.friends.as_ref().is_some_and(|l| l.contains(id))
    }

    pub fn is_pending(&self, id: u64) -> bool {
        self.pending.as_ref().is_some_and(|l| l.contains(id))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub list: FriendList,
    pub update: ListUpdateType,
    pub member: ListMember,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    map: BTreeMap<u64, String>,
    new_count: i32,
    last_new: String,
}

impl Names {
    pub fn clear(&mut self) {
        self.map.clear();
    }

    pub fn rebuild(&mut self, lists: &Lists) {
        let Some(friends) = lists.friends.as_ref() else { return };
        if self.changed(friends) {
            self.map = friends.iter().map(|m| (m.entity.get(), m.name.as_str().to_owned())).collect();
        }
    }

    fn changed(&mut self, friends: &[ListMember]) -> bool {
        let mut changed = friends.len() != self.map.len();
        for m in friends {
            if !self.map.contains_key(&m.entity.get()) {
                m.name.as_str().clone_into(&mut self.last_new);
                self.new_count = self.new_count.saturating_add(1);
                changed = true;
            }
        }
        changed
    }

    pub fn get(&self, id: u64) -> Option<&str> {
        self.map.get(&id).map(String::as_str)
    }

    pub fn new_friends(&self) -> (i32, &str) {
        (self.new_count, &self.last_new)
    }

    pub fn reset_new(&mut self) {
        self.new_count = 0;
    }
}
