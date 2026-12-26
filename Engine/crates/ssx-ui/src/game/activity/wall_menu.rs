use ssx_assets::career::profile::Profile;
use ssx_assets::career::{CareerDb, DropType};
use ssx_ridernet_proto::DropKey;

use super::push::record::elapsed;
use super::wall::{Item, List, Payload, Wall};
use super::welcome::{bracket_name, drop_name};
use crate::game::drop_db::DropDb;
use crate::game::fe::notify::{GEOTAG_ICON, record_text};
use crate::game::friends::Friends;
use crate::game::friends::screen::picture;
use crate::game::liveevents::cache::EventCache;
use crate::game::loc::Localization;
use crate::game::values::UiValues;

mod global;
#[cfg(test)]
mod tests;

pub use global::{GE_DEFAULT_ICON, JOINED_MAX};

pub const TEXT_DROP: u32 = 0xE389832F;
pub const BODY_MAX: usize = 0x60 - 2;
pub const TIME_AGO_MAX: usize = 0x40 - 2;
const USER_CONTROLLER_ID: u16 = crate::game::fe::pads::USER_CONTROLLER_ID;
const USER_GAMERTAG: u16 = 0x22B;
const USER_GAMERPIC: u16 = 0x22C;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub icon: String,
    pub name: String,
    pub body: String,
    pub title: String,
    pub time_ago: String,
    pub key: u64,
    pub time: u32,
    pub drop_type: i32,
    pub drop: u32,
    pub kind: i32,
    pub competing: u32,
    pub earned: u32,
    pub score_kind: u32,
    pub bracket: u32,
    pub finished: bool,
    pub account: u64,
}

impl Default for Entry {
    fn default() -> Self {
        Entry {
            icon: String::new(),
            name: String::new(),
            body: String::new(),
            title: String::new(),
            time_ago: String::new(),
            key: 0,
            time: u32::MAX,
            drop_type: -1,
            drop: 0,
            kind: -1,
            competing: 0,
            earned: 0,
            score_kind: 0,
            bracket: 0,
            finished: false,
            account: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Authors {
    Own,
    Others,
    All,
}

impl Authors {
    fn take(self, own: bool) -> bool {
        match self {
            Authors::Own => own,
            Authors::Others => !own,
            Authors::All => true,
        }
    }
}

pub struct Sources<'a> {
    pub wall: &'a Wall,
    pub friends: &'a Friends,
    pub profile: &'a Profile,
    pub career: &'a CareerDb,
    pub drops: &'a DropDb,
    pub values: &'a UiValues,
    pub own: u64,
    pub now: u32,
    pub events: &'a EventCache,
}

pub fn fill(mode: i64, s: &Sources<'_>, loc: &mut Localization) -> Vec<Entry> {
    match mode {
        0 => explore(s, loc),
        3 => global_events(s, loc),
        _ => Vec::new(),
    }
}

fn explore(s: &Sources<'_>, loc: &mut Localization) -> Vec<Entry> {
    let mut out = Vec::new();
    select(s, loc, &mut out, 0x800A, Authors::Others, 0);
    select(s, loc, &mut out, 0x20100, Authors::All, 0);
    by_time(&mut out);
    out
}

fn global_events(s: &Sources<'_>, loc: &mut Localization) -> Vec<Entry> {
    let mut out = if s.wall.head_to_head {
        let mut out = global::head_to_head(s, loc);
        let joined = global::joined(s, loc);
        out.extend(global::suggestions(s, loc));
        out.extend(joined);
        out
    } else {
        let mut out = global::joined(s, loc);
        out.extend(global::suggestions(s, loc));
        out
    };
    let mut block = Vec::new();
    select(s, loc, &mut block, 0x200, Authors::All, 3);
    select(s, loc, &mut block, 0x800, Authors::Own, 3);
    by_time(&mut block);
    out.extend(block);
    out
}

fn by_time(entries: &mut [Entry]) {
    entries.sort_by_key(|e| std::cmp::Reverse(e.time));
}

struct Author {
    icon: String,
    name: String,
}

struct Node<'a> {
    item: &'a Item,
    own: bool,
    author: Author,
    mode: i64,
}

fn select(s: &Sources<'_>, loc: &mut Localization, out: &mut Vec<Entry>, mask: u32, authors: Authors, mode: i64) {
    let controller = i64::from(s.values.int(USER_CONTROLLER_ID));
    for item in s.wall.items(List::Feed) {
        if s.friends.hidden.contains(&item.sender) {
            continue;
        }
        let own = item.sender == s.own;
        if !authors.take(own) {
            continue;
        }
        let author = if own {
            Author { icon: s.values.str(USER_GAMERPIC).to_string(), name: s.values.str(USER_GAMERTAG).to_string() }
        } else {
            match s.friends.names.get(item.sender) {
                Some(name) => Author { icon: picture(controller, name), name: name.to_string() },
                None => break,
            }
        };
        let seconds = if item.time < s.now { s.now - item.time } else { 1 };
        let age = elapsed(loc, seconds);
        let time_ago = record_text(&loc.format("TXT_TIME_AGO", &[&age]), TIME_AGO_MAX);
        let kind = item.payload.kind();
        if mask & (1u32 << kind) == 0 {
            continue;
        }
        let entry = Entry {
            icon: author.icon.clone(),
            name: author.name.clone(),
            time_ago,
            key: item.sender,
            time: item.time,
            kind: kind as i32,
            account: item.sender,
            ..Entry::default()
        };
        let node = Node { item, own, author, mode };
        if let Some(e) = posted(s, loc, &node, entry, out) {
            out.push(e);
        }
    }
    if mask & 0x20000 != 0 {
        for item in s.wall.items(List::Geotags) {
            if s.friends.hidden.contains(&item.sender) || !authors.take(item.sender == s.own) {
                continue;
            }
            if let Some(e) = collected(s, loc, item, controller) {
                out.push(e);
            }
        }
    }
}

fn posted(s: &Sources<'_>, loc: &mut Localization, n: &Node<'_>, base: Entry, out: &[Entry]) -> Option<Entry> {
    if let Payload::LiveEventJoined { event, unk_sprt } = &n.item.payload {
        let e = s.events.get(*event)?;
        return joined(s, loc, n, base, e, *unk_sprt);
    }
    entry(s, loc, n, base, out)
}

fn joined(
    s: &Sources<'_>,
    loc: &mut Localization,
    n: &Node<'_>,
    base: Entry,
    e: &crate::game::liveevents::cache::Entry,
    sprt: u32,
) -> Option<Entry> {
    let generated = e.drop.key();
    let (drop_type, title) = drop_of_mode(s, loc, DropKey(generated), n.mode)?;
    let place = drop_name(loc, s.career, generated);
    let key = match (sprt, e.public) {
        (0, false) => "TXT_WALL_GLOBALEVENT_FRIEND_CREATED_CUSTOMEVENT",
        (_, true) => "TXT_WALL_GLOBALEVENT_FRIEND_JOINED_EVENT",
        (_, false) => "TXT_WALL_GLOBALEVENT_FRIEND_JOINED_CUSTOMEVENT",
    };
    let text = loc.format(key, &[&n.author.name, &place]);
    Some(Entry { body: record_text(&text, BODY_MAX), drop_type, drop: generated, title, ..base })
}

fn entry(s: &Sources<'_>, loc: &mut Localization, n: &Node<'_>, base: Entry, out: &[Entry]) -> Option<Entry> {
    let body = |text: String| record_text(&text, BODY_MAX);
    match &n.item.payload {
        Payload::Text { body: text } => {
            Some(Entry { body: body(text.clone()), drop: TEXT_DROP, title: n.author.name.clone(), ..base })
        }
        Payload::LikeIt { drop, .. } => {
            let (drop_type, title) = drop_of_mode(s, loc, *drop, n.mode)?;
            let place = drop_name(loc, s.career, drop.0);
            let text = loc.format("TXT_WALL_EXPLORE_FRIEND_LIKEIT", &[&n.author.name, &place]);
            Some(Entry { body: body(text), drop_type, drop: drop.0, title, ..base })
        }
        Payload::ExploreRecord { drop, board_value, value } => {
            explore_record(s, loc, n, base, out, (*drop, *board_value, *value))
        }
        Payload::LiveEventFinished(f) => {
            let (_, title) = drop_of_mode(s, loc, f.drop, n.mode)?;
            let bracket = loc.text(bracket_name(f.bracket));
            let earned = loc.currency32(f.earned.cast_signed(), true);
            let place = drop_name(loc, s.career, f.drop.0);
            let text = loc.format("TXT_WALL_GLOBALEVENT_PLAYER_RESULTS", &[&bracket, &earned, &place]);
            Some(Entry {
                name: String::new(),
                body: body(text),
                drop: f.drop.0,
                title,
                earned: f.earned,
                score_kind: f.score as u32,
                bracket: f.bracket,
                finished: true,
                ..base
            })
        }
        Payload::GeotagPlaced { drop } => {
            let (drop_type, title) = drop_of_mode(s, loc, *drop, n.mode)?;
            let place = drop_name(loc, s.career, drop.0);
            let text = loc.format("TXT_WALL_EXPLORE_FRIEND_PLACE_GEOTAG", &[&n.author.name, &place]);
            Some(Entry { body: body(text), drop_type, drop: drop.0, title, ..base })
        }
        Payload::LiveEventJoined { .. } | Payload::Unk03FF { .. } | Payload::GeotagCollected { .. } => None,
    }
}

fn explore_record(
    s: &Sources<'_>,
    loc: &mut Localization,
    n: &Node<'_>,
    base: Entry,
    out: &[Entry],
    (drop, board_value, value): (DropKey, u32, u32),
) -> Option<Entry> {
    let (drop_type, title) = drop_of_mode(s, loc, drop, n.mode)?;
    let best = s.profile.explore_scores.get(&drop.0).filter(|b| b.score != u32::MAX);
    if n.own && best.is_none_or(|b| b.score != value) {
        return None;
    }
    let timed = time_class(s.career, drop.0);
    let beat = !n.own
        && best.is_some_and(|b| {
            better(timed, value, b.score) && better(timed, b.score, board_value) && n.item.time > b.score_modified
        });
    let place = drop_name(loc, s.career, drop.0);
    let event_type = s.career.event(drop.0).map_or(-1, |e| e.event_type);
    let metric = loc.text(match event_type {
        3 | 4 => "TXT_DESCENT",
        5..=7 => "TXT_TIME",
        _ => "TXT_SCORE",
    });
    let text = if beat {
        loc.format("TXT_WALL_EXPLORE_FRIEND_BEAT_YOUR_SCORE", &[&n.author.name, &metric, &place])
    } else {
        let medal = loc.text(match medal(s.career, drop.0, value, timed) {
            Some(2) => "TXT_GOLD_MEDAL",
            Some(1) => "TXT_SILVER_MEDAL",
            Some(0) => "TXT_BRONZE_MEDAL",
            _ => "TXT_NEW",
        });
        loc.format("TXT_WALL_EXPLORE_FRIEND_NEW_RECORD", &[&n.author.name, &medal, &metric, &place])
    };
    if !beat && out.iter().any(|e| e.kind == 8 && e.key == n.item.sender && e.drop == drop.0) {
        return None;
    }
    Some(Entry { body: record_text(&text, BODY_MAX), drop_type, drop: drop.0, title, ..base })
}

fn collected(s: &Sources<'_>, loc: &mut Localization, item: &Item, controller: i64) -> Option<Entry> {
    let Payload::GeotagCollected { text, collector } = &item.payload else { return None };
    let (icon, name) = if item.sender == s.own {
        (s.values.str(USER_GAMERPIC).to_string(), s.values.str(USER_GAMERTAG).to_string())
    } else {
        match s.friends.names.get(item.sender) {
            Some(name) => (picture(controller, name), name.to_string()),
            None => (GEOTAG_ICON.to_string(), collector.clone()),
        }
    };
    let age = elapsed(loc, s.now.wrapping_sub(item.time));
    let time_ago = record_text(&loc.format("TXT_TIME_AGO", &[&age]), TIME_AGO_MAX);
    Some(Entry {
        icon,
        name,
        body: text.clone(),
        title: loc.format("TXT_GEOTAG_COLLECTED_MULTIPLE", &[]),
        time_ago,
        key: item.sender,
        time: item.time,
        drop: TEXT_DROP,
        kind: 0x11,
        account: item.sender,
        ..Entry::default()
    })
}

fn drop_of_mode(s: &Sources<'_>, loc: &mut Localization, drop: DropKey, mode: i64) -> Option<(i32, String)> {
    let e = s.career.event(drop.0).filter(|e| e.drop != 0)?;
    let drop_type = drop_type_value(e.drop_type);
    if mode != 4 && i64::from(drop_type) != mode {
        return None;
    }
    Some((drop_type, title(s.career, loc, drop.0)))
}

pub(crate) fn drop_type_value(t: DropType) -> i32 {
    match t {
        DropType::Explore => 0,
        DropType::Campaign => 1,
        DropType::Type2 => 2,
        DropType::Custom => 3,
        DropType::None => -1,
    }
}

pub fn title(career: &CareerDb, loc: &mut Localization, drop: u32) -> String {
    let Some(e) = career.event(drop).filter(|e| e.drop != 0) else { return String::new() };
    let (peak, range) = career.peak_and_range(e);
    match (career.range(range), career.peak(peak)) {
        (Some(r), Some(p)) => {
            let (range, peak) = (loc.text(&r.title), loc.text(&p.title));
            format!("{range}: {peak}")
        }
        _ => String::new(),
    }
}

fn time_class(career: &CareerDb, drop: u32) -> bool {
    career.event(drop).is_some_and(|e| matches!(e.event_type, 5..=7))
}

fn better(timed: bool, new: u32, old: u32) -> bool {
    ssx_assets::career::profile::is_better(timed, new, old)
}

fn medal(career: &CareerDb, drop: u32, value: u32, timed: bool) -> Option<u8> {
    let reaches =
        |rival: u32| rival == u32::MAX || (value != u32::MAX && if timed { value <= rival } else { rival <= value });
    match career.rivals(drop).filter(|g| reaches(g.value())).count() {
        1 => Some(0),
        2 => Some(1),
        3 => Some(2),
        _ => None,
    }
}
