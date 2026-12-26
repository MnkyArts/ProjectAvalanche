use super::engine::{Candidate, Collector, Extra, Objects, kind, unit};
use super::feed::{self, Feed};
use crate::game::liveevents::cache::Entry;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Maxima {
    // PORT(choice): the bank is the whole 64-bit balance (it has no cap, `Profile::add_credits`), so the fee's compare
    // (`cmpw` at 0x8246AEF4 and the kinds after it) gives the whole balance's answer; the console's +0x00 is a word,
    // `BILL` within 0 … 0x7FFFFFFF.
    pub bank: i64,
    pub players: u32,
    pub friends: u32,
    pub pool: i64,
}

impl Maxima {
    pub fn of<'e>(bank: i64, entries: impl IntoIterator<Item = &'e Entry>) -> Self {
        let mut row = Maxima { bank, ..Maxima::default() };
        for e in entries {
            row.pool = row.pool.max(e.pool);
            row.players = row.players.max(e.players);
            row.friends = row.friends.max(friends_kept(e));
        }
        row
    }
}

fn friends_kept(e: &Entry) -> u32 {
    u32::try_from(e.friends.len()).unwrap_or(u32::MAX)
}

fn first_friend(e: &Entry) -> u64 {
    e.friends.keys().next().map_or(0, |id| id.get())
}

fn single(v: u32) -> f32 {
    f64::from(v) as f32
}

pub fn candidate(k: u32, row: &Maxima, e: &Entry) -> Option<Candidate> {
    if !e.drop.valid() {
        return None;
    }
    let made = |score: f32, extra: Extra| Candidate { mode: 3, extra, ..Candidate::new(k, score, e.drop.key()) };
    let affordable = row.bank > i64::from(e.entry_fee);
    match k {
        kind::LARGEST_POT => (!e.joined && affordable && e.pool > 0 && row.pool > 0).then(|| {
            let score = unit((e.pool as f64) as f32 / (row.pool as f64) as f32);
            made(score, Extra::Pot { pool: e.pool })
        }),
        kind::MOST_USERS => (!e.joined && affordable && e.players != 0 && row.players != 0)
            .then(|| made(unit(single(e.players) / single(row.players)), Extra::Users { players: e.players })),
        kind::AFFORDABLE => (!e.joined && e.entry_fee == 0).then(|| made(0.0, Extra::Fee { fee: 0 })),
        kind::STANDING => (e.joined && row.friends != 0).then(|| {
            let author = if e.friends_competing != 0 { first_friend(e) } else { 0 };
            let score = unit(single(e.friends_competing) / single(row.friends));
            made(score, Extra::Standing { pool: e.pool, friends: e.friends_competing, author })
        }),
        kind::FRIENDS_JOINED => (!e.joined && affordable && friends_kept(e) > 0).then(|| {
            let score = if row.friends != 0 { unit(single(e.friends_competing) / single(row.friends)) } else { 0.0 };
            made(score, Extra::Joined { author: first_friend(e), friends: e.friends_competing })
        }),
        _ => None,
    }
}

pub fn global<'e>(
    src: &Feed<'_>,
    keys: &[u32],
    bank: i64,
    lookup: &dyn Fn(u32) -> Option<&'e Entry>,
    collector: &mut Collector,
    objects: &mut Objects,
) {
    feed::walk(src, keys, feed::FLAG_GLOBAL, &|_| None, collector, objects);
    let row = Maxima::of(bank, keys.iter().filter_map(|&k| lookup(k)));
    for &key in keys {
        let Some(e) = lookup(key) else { continue };
        let mut own = Collector::default();
        for k in kind::LARGEST_POT..=kind::FRIENDS_JOINED {
            if let Some(c) = candidate(k, &row, e).and_then(|c| objects.make(c)) {
                own.add(c, objects);
            }
        }
        if let Some(best) = own.best() {
            collector.add(best.clone(), objects);
        }
    }
}
