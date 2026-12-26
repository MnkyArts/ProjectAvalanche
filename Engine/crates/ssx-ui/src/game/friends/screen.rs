use std::collections::BTreeSet;

use super::add::Offer;
use super::lists::{Lists, Names};
use super::sort::sort;
use super::users::{STATUS_ONLINE, Users};
use crate::game::challenges::{self, CountSource, FriendCounts, Tally};
use crate::game::records::rows::FriendSource;

pub const STATE_FRIEND: i32 = 0;
pub const STATE_POTENTIAL: i32 = 1;
pub const STATE_PENDING: i32 = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub via: String,
    pub picture: String,
    pub id: u64,
    pub state: i32,
    pub challenges: i32,
    pub new_challenges: i32,
    pub events: i32,
    pub unk_c8: u8,
    pub unk_ca: u8,
    pub online: bool,
    pub hidden: bool,
}

pub fn less(a: &Record, b: &Record) -> bool {
    if a.hidden != b.hidden {
        !a.hidden
    } else if a.state != b.state {
        a.state < b.state
    } else if a.unk_ca != b.unk_ca {
        a.unk_ca == 1
    } else if a.unk_c8 != b.unk_c8 {
        a.unk_c8 == 1
    } else if a.new_challenges != b.new_challenges {
        b.new_challenges < a.new_challenges
    } else {
        b.challenges < a.challenges
    }
}

pub struct Sources<'a> {
    pub lists: &'a Lists,
    pub names: &'a Names,
    pub controller: i64,
    pub hidden: &'a BTreeSet<u64>,
    pub offers: &'a [Offer],
    pub own: Option<ssx_ridernet_proto::EntityId>,
    pub users: &'a Users,
    pub counts: Option<&'a CountSource<'a>>,
}

pub fn picture(controller: i64, name: &str) -> String {
    format!("img://gamerpic://{}_{name}_1.dds", controller as u32)
}

fn fill_friend(r: &mut Record, id: u64, src: &Sources, counts: Option<&Tally>) {
    let name = src.names.get(id).unwrap_or("");
    r.name = name.to_owned();
    r.picture = picture(src.controller, name);
    r.id = id;
    r.state = STATE_FRIEND;
    r.unk_c8 = 0;
    r.online = src.users.status(id) == Some(STATUS_ONLINE);
    r.unk_ca = 0;
    let counts = counts.map_or_else(FriendCounts::default, |t| t.of(id));
    r.events = counts.events;
    r.challenges = counts.challenges;
    r.new_challenges = counts.new_challenges;
    r.hidden = src.hidden.contains(&id);
}

fn tally(src: &Sources, friends: &[u64]) -> Option<Tally> {
    let counts = src.counts.filter(|_| !friends.is_empty())?;
    let source = FriendSource {
        lists: src.lists,
        names: src.names,
        hidden: src.hidden,
        controller: src.controller,
        own: src.own,
    };
    Some(challenges::tally(counts, &source))
}

pub(crate) fn friend_ids(lists: &Lists) -> Vec<u64> {
    let mut ids: Vec<u64> = lists.friends.iter().flatten().map(|m| m.entity.get()).collect();
    ids.sort_by_key(|&id| id as i64);
    ids.dedup();
    ids
}

pub fn build(src: &Sources) -> Vec<Record> {
    let mut out = Vec::new();
    let friends = friend_ids(src.lists);
    let counts = tally(src, &friends);
    for id in friends {
        let mut r = Record::default();
        fill_friend(&mut r, id, src, counts.as_ref());
        out.push(r);
    }
    for m in src.lists.pending.iter().flatten() {
        out.push(Record {
            name: m.name.as_str().to_owned(),
            picture: picture(src.controller, m.name.as_str()),
            id: m.entity.get(),
            state: STATE_PENDING,
            ..Record::default()
        });
    }
    for o in src.offers.iter().filter(|o| !o.name.is_empty()) {
        out.push(Record {
            name: o.name.clone(),
            via: src.names.get(o.via).unwrap_or(&o.name).to_owned(),
            picture: picture(src.controller, &o.name),
            id: o.player,
            state: STATE_POTENTIAL,
            ..Record::default()
        });
    }
    sort(&mut out, less);
    out
}

pub fn refresh(records: &mut [Record], src: &Sources) {
    let friends = friend_ids(src.lists);
    let counts = tally(src, &friends);
    for r in records.iter_mut() {
        if friends.binary_search_by_key(&(r.id as i64), |&id| id as i64).is_ok() {
            let id = r.id;
            fill_friend(r, id, src, counts.as_ref());
        } else {
            r.state = if src.lists.is_pending(r.id) { STATE_PENDING } else { STATE_POTENTIAL };
        }
    }
}
