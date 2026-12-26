use ssx_ridernet_proto::liveevents::EventId;

use super::engine::{Candidate, Collector, Extra, Objects, kind};
use crate::game::activity::push::record::kind as value_kind;
use crate::game::activity::wall::{Item, Payload, SenderType};
use crate::game::liveevents::cache::EventCache;
use crate::game::records::rows::{KIND_FRIEND, KIND_OWN, Row};

pub const FLAG_EXPLORE: u32 = 1;
pub const FLAG_GLOBAL: u32 = 2;

pub const WINDOW: u32 = 0x240C_8400;

pub fn recency(now: u32, time: u32) -> f32 {
    let age = now.wrapping_sub(time);
    if age >= WINDOW {
        return 0.0;
    }
    (f64::from(WINDOW - age) as f32) * f32::from_bits(0x30E3_3F38)
}

pub struct Feed<'a> {
    pub items: &'a [Item],
    pub users: &'a [u64],
    pub own: u64,
    pub own_key: u64,
    pub now: u32,
    pub events: &'a EventCache,
    pub valid: &'a dyn Fn(u32) -> bool,
}

pub type Boards<'r> = dyn Fn(u32) -> Option<(&'r [Row], i64)> + 'r;

pub fn walk<'r>(
    src: &Feed<'_>,
    keys: &[u32],
    flags: u32,
    boards: &Boards<'r>,
    collector: &mut Collector,
    objects: &mut Objects,
) {
    let explore = flags & FLAG_EXPLORE != 0;
    let global = flags & FLAG_GLOBAL != 0;
    for item in src.items {
        let user = item.sender_type == SenderType::USER;
        let target = if user { item.sender } else { 0 };
        if target != src.own && !(user && src.users.contains(&item.sender)) {
            continue;
        }
        let made = match &item.payload {
            Payload::Unk03FF { drop, mode, title, body }
                if ((explore && *mode == 0) || (global && *mode == 3)) && keys.contains(&drop.0) =>
            {
                post(src, drop.0, *mode, title, body, item.time)
            }
            Payload::ExploreRecord { drop, board_value, value } if explore && keys.contains(&drop.0) => {
                record(src, boards, drop.0, target, (*board_value, *value), item.time)
            }
            Payload::LikeIt { drop, mode } if explore && *mode == 0 => {
                keys.contains(&drop.0).then(|| favorite(src, drop.0, target, 0, item.time)).flatten()
            }
            Payload::LikeIt { drop, mode } if global && *mode == 3 => EventId::new(drop.0)
                .and_then(|event| src.events.get(event))
                .map(|e| e.drop.key())
                .filter(|key| keys.contains(key))
                .and_then(|key| favorite(src, key, target, 3, item.time)),
            _ => None,
        };
        if let Some(c) = made.and_then(|c| objects.make(c)) {
            collector.add(c, objects);
        }
    }
}

fn post(src: &Feed<'_>, drop: u32, mode: u32, title: &str, body: &str, time: u32) -> Option<Candidate> {
    (src.valid)(drop).then(|| Candidate {
        mode: i64::from(mode),
        extra: Extra::Post { title: title.to_owned(), body: body.to_owned(), time },
        ..Candidate::new(kind::POST, recency(src.now, time), drop)
    })
}

fn record(
    src: &Feed<'_>,
    boards: &Boards<'_>,
    drop: u32,
    poster: u64,
    (board_value, value): (u32, u32),
    time: u32,
) -> Option<Candidate> {
    if !(src.valid)(drop) || poster == src.own_key {
        return None;
    }
    let (rows, event_type) = boards(drop)?;
    let own_at = rows.iter().position(|r| r.kind == KIND_OWN);
    let at = rows.iter().position(|r| r.kind == KIND_FRIEND && r.entity == poster)?;
    let own = &rows[own_at.filter(|&o| at < o)?];
    let timed = value_kind(event_type) == 0;
    let better = ssx_assets::career::profile::is_better;
    if !(better(timed, value, own.value) && better(timed, own.value, board_value) && time > own.modified) {
        return None;
    }
    Some(Candidate {
        extra: Extra::Record { time, value, own: own.value, poster },
        ..Candidate::new(kind::FRIEND_RECORD, recency(src.now, time), drop)
    })
}

fn favorite(src: &Feed<'_>, drop: u32, poster: u64, mode: i64, time: u32) -> Option<Candidate> {
    (src.valid)(drop).then(|| Candidate {
        mode,
        extra: Extra::Favorite { time, poster },
        ..Candidate::new(kind::FRIEND_FAVORITE, recency(src.now, time), drop)
    })
}
