use ssx_ridernet_proto::liveevents::{EventId, SubscribeBrackets};
use ssx_ridernet_proto::online::Online;
use ssx_ridernet_proto::{DropKey, EntityId};

use super::brackets::NONE;
use super::cache::{Entry, EventCache};

pub const FRIENDS_KEPT: usize = 10;

// PORT(choice): at most 256 keys. An honest event's keys are the characters its friends ride: 0x82425150 takes the
// most counted as the ride's racers, each a `character` key it erases from the class's keys (0x825166E0), and the
// disc's class holds 12 riders; 256 keeps those and 244 riders that packages add, more than the friends of one event
// (at most 100, MAX_FRIENDS, the targets of 0x82452598) ride, while a hostile server's notices of ever new keys stop
// growing the map (it is cloned with every ride's record). The port's service pushes a 0x404 once per start of the
// poster's, to the poster's friends only. With the map full a new key is not counted; a key it holds is counted on as
// before. The console inserted every new key (0x82412E90 → 0x8309C998) unbounded.
pub const MAX_CHIDS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JoinedPost {
    pub event: EventId,
    pub track: DropKey,
    pub score: u32,
    pub ends_at: u32,
    pub fee: u32,
    pub author: EntityId,
    pub unk_sprt: u32,
    pub post: u32,
}

pub fn own_refused(race: bool, new: u32, best: u32) -> bool {
    crate::game::records::passed::old_is_better(race, new, best)
}

pub fn friend_takes(race: bool, new: u32, kept: u32) -> bool {
    if new == NONE {
        return false;
    }
    if kept == NONE {
        return true;
    }
    if race { new < kept } else { new > kept }
}

pub fn friend_score(entry: &Entry, author: EntityId) -> Option<u32> {
    entry.friends.get(&author).copied()
}

impl EventCache {
    pub fn count_chid(&mut self, event: EventId, chid: u32) -> bool {
        let Some(e) = self.get_mut(event) else { return false };
        let room = e.character_counts.len() < MAX_CHIDS;
        match e.character_counts.get_mut(&chid) {
            Some(n) => *n = n.wrapping_add(1),
            None if room => {
                e.character_counts.insert(chid, 1);
            }
            None => {}
        }
        true
    }

    pub fn joined_post(&mut self, online: &mut dyn Online, own: Option<EntityId>, j: &JoinedPost) {
        if self.get(j.event).is_none() {
            self.query_event(online, j.event, j.track, j.ends_at, j.fee.cast_signed());
        }
        let Some(e) = self.get_mut(j.event) else { return };
        if own != Some(j.author) {
            match e.friends.get_mut(&j.author) {
                Some(kept) => *kept = j.score,
                None => {
                    e.friends_competing = e.friends_competing.wrapping_add(1);
                    if e.friends.len() < FRIENDS_KEPT {
                        e.friends.insert(j.author, j.score);
                    }
                }
            }
            e.unk_sprt = e.unk_sprt.min(j.unk_sprt.wrapping_add(1));
            return;
        }
        e.best = j.score;
        e.bracket = NONE;
        e.joined = true;
        e.share = 0;
        e.post = j.post;
        let sprt = j.unk_sprt;
        self.no_completion.send::<SubscribeBrackets>(online, j.event, &mut self.notes);
        self.renew_joined(j.event);
        if let Some(e) = self.get_mut(j.event) {
            e.unk_sprt = e.unk_sprt.min(sprt);
        }
    }
}
