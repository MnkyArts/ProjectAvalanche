use ssx_assets::career::Event;
use ssx_ridernet_proto::liveevents::{EventId, EventSetting};

use super::{BODY_MAX, Entry, Sources, TIME_AGO_MAX, USER_CONTROLLER_ID, USER_GAMERPIC, drop_type_value, title};
use crate::game::activity::welcome::drop_name;
use crate::game::fe::notify::record_text;
use crate::game::friends::screen::picture;
use crate::game::liveevents::cache::Entry as CacheEntry;
use crate::game::liveevents::drops::DropHandle;
use crate::game::loc::{FormatArg, Localization, format_positional};

pub const JOINED_MAX: usize = 0x32;
pub const GE_DEFAULT_ICON: &str = "assets\\results_Icons\\GE_default.dds";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Participants {
    pub count: u32,
    pub key: u64,
}

pub fn participants(friends: &crate::game::friends::Friends, event: EventId) -> Participants {
    let mut p = Participants { count: 0, key: 0 };
    for member in friends.lists.friends.iter().flatten() {
        let id = member.entity.get();
        let Some(user) = friends.users.get(id) else { continue };
        if user.data.bigworld.is_some_and(|a| a.event == event) {
            p.key = id;
            p.count = p.count.wrapping_add(1);
        }
    }
    p
}

fn handle(e: &Event, runtime: bool) -> DropHandle {
    DropHandle { collection: e.key, run_time: runtime, word: e.drop }
}

fn matched<'s>(s: &'s Sources<'_>) -> Vec<(u32, &'s Event, &'s CacheEntry)> {
    let mut out = Vec::new();
    for id in s.drops.query_career(s.career, 3) {
        let Some(e) = s.career.event(id).filter(|e| e.drop != 0) else { continue };
        let runtime = s.career.runtime_events.iter().any(|r| r.key == id);
        if let Some(c) = s.events.generated_entry(&handle(e, runtime), e.drop_type) {
            out.push((id, e, c));
        }
    }
    out
}

fn text(loc: &mut Localization, key: &str, args: &[FormatArg]) -> String {
    let t = loc.text(key);
    format_positional(&t, args)
}

pub fn joined(s: &Sources<'_>, loc: &mut Localization) -> Vec<Entry> {
    let now = record_text(&loc.text("TXT_WALL_NOW"), TIME_AGO_MAX);
    let controller = i64::from(s.values.int(USER_CONTROLLER_ID));
    let mut out = Vec::new();
    for (id, e, c) in matched(s) {
        let place = drop_name(loc, s.career, id);
        let base = Entry {
            time_ago: now.clone(),
            key: s.own,
            time: s.now,
            drop_type: drop_type_value(e.drop_type),
            drop: id,
            ..Entry::default()
        };
        let entry = if c.joined {
            let count = c.friends_competing;
            let first = c.friends.keys().next().and_then(|f| s.friends.names.get(f.get()).map(|n| (f.get(), n)));
            let (body, name, account) = match first {
                _ if count > 1 => {
                    let args = [FormatArg::Int(i64::from(count)), FormatArg::Str(&place)];
                    (text(loc, "TXT_WALL_GLOBALEVENT_YOU_ARE_COMPETING_WITH_FRIENDS", &args), String::new(), 0)
                }
                Some((f, name)) if count == 1 => {
                    let args = [FormatArg::Str(name), FormatArg::Str(&place)];
                    (text(loc, "TXT_WALL_GLOBALEVENT_YOU_ARE_COMPETING_WITH_A_FRIEND", &args), name.to_string(), f)
                }
                _ => {
                    let body = text(loc, "TXT_WALL_GLOBALEVENT_YOU_ARE_COMPETING", &[FormatArg::Str(&place)]);
                    (body, String::new(), 0)
                }
            };
            let competing = count.wrapping_add(500);
            let icon = s.values.str(USER_GAMERPIC).to_string();
            Entry { icon, name, account, body: record_text(&body, BODY_MAX), competing, ..base }
        } else {
            if c.friends_competing == 0 {
                continue;
            }
            let p = participants(s.friends, c.event);
            let Some(entry) = not_joined(s, loc, c, &place, p, controller, base) else { continue };
            entry
        };
        out.push(Entry { title: title(s.career, loc, id), ..entry });
    }
    ssx_core::eastl::sort(&mut out, |a, b| a.competing.cast_signed() > b.competing.cast_signed());
    out.truncate(JOINED_MAX);
    out
}

pub fn not_joined(
    s: &Sources<'_>,
    loc: &mut Localization,
    c: &CacheEntry,
    place: &str,
    p: Participants,
    controller: i64,
    base: Entry,
) -> Option<Entry> {
    let account = if p.count > 0 { p.key } else { c.friends.keys().next()?.get() };
    let name = s.friends.names.get(account)?.to_string();
    let icon = picture(controller, &name);
    let (key, args, competing) = if p.count > 0 {
        let n = p.count.cast_signed();
        let rightnow = match n {
            2 => ("TXT_WALL_GLOBALEVENT_JOE_AND_ONE_FRIEND_COMPETING_RIGHTNOW", Some(1)),
            n if n > 2 => ("TXT_WALL_GLOBALEVENT_FRIENDS_COMPETING_RIGHTNOW", Some(i64::from(n.wrapping_sub(1)))),
            _ => ("TXT_WALL_GLOBALEVENT_FRIEND_COMPETING_RIGHTNOW", None),
        };
        (rightnow.0, rightnow.1, p.count.wrapping_add(100))
    } else {
        let count = c.friends_competing;
        let plain = match count {
            2 => ("TXT_WALL_GLOBALEVENT_JOE_AND_ONE_FRIEND_COMPETING", Some(1)),
            n if n > 2 => ("TXT_WALL_GLOBALEVENT_FRIENDS_COMPETING", Some(i64::from(n.wrapping_sub(1)))),
            _ => ("TXT_WALL_GLOBALEVENT_FRIEND_COMPETING", None),
        };
        (plain.0, plain.1, count)
    };
    if competing.cast_signed() <= 0 {
        return None;
    }
    let body = match args {
        Some(n) => text(loc, key, &[FormatArg::Str(&name), FormatArg::Int(n), FormatArg::Str(place)]),
        None => text(loc, key, &[FormatArg::Str(&name), FormatArg::Str(place)]),
    };
    Some(Entry { icon, name, account, body: record_text(&body, BODY_MAX), competing, ..base })
}

#[derive(Default)]
struct Best<'c> {
    a: Option<&'c CacheEntry>,
    b: Option<&'c CacheEntry>,
    c: Option<&'c CacheEntry>,
    d: Option<&'c CacheEntry>,
    pot_affordable: i64,
    pot_free: i64,
    players_affordable: u32,
    players_free: u32,
}

impl<'c> Best<'c> {
    fn offer(&mut self, balance: i64, e: &'c CacheEntry) {
        let affordable = balance > i64::from(e.entry_fee);
        if affordable && self.pot_affordable < e.pool {
            (self.pot_affordable, self.a) = (e.pool, Some(e));
        }
        if e.entry_fee == 0 && self.pot_free < e.pool {
            (self.pot_free, self.b) = (e.pool, Some(e));
        }
        if affordable && self.players_affordable < e.players {
            (self.players_affordable, self.c) = (e.players, Some(e));
        }
        if e.entry_fee == 0 && self.players_free < e.players {
            (self.players_free, self.d) = (e.players, Some(e));
        }
    }
}

fn key(e: Option<&CacheEntry>) -> u32 {
    e.map_or(0, |e| e.drop.key())
}

pub fn suggestions(s: &Sources<'_>, loc: &mut Localization) -> Vec<Entry> {
    // PORT(choice): the balance is the whole 64-bit one (it has no cap, `Profile::add_credits`), so each fee's compare
    // gives its answer; the console's r27 is `BILL`'s word (0x824A7910, `mr r27,r3` at 0x8245A488), within 0 …
    // 0x7FFFFFFF.
    let balance = s.profile.credits();
    let mut best = Best::default();
    for (_, _, c) in matched(s) {
        best.offer(balance, c);
    }
    let blocks = [
        (best.b.filter(|b| b.pool > 0), "TXT_WALL_GLOBALEVENT_LARGEST_POT_FREE"),
        (best.a.filter(|a| a.pool > 0 && key(best.b) != a.drop.key()), "TXT_WALL_GLOBALEVENT_LARGEST_POT_AFFORDABLE"),
        (best.d.filter(|_| best.players_free != 0), "TXT_WALL_GLOBALEVENT_MOST_PLAYERS_COMPETING_FREE"),
        (
            best.c.filter(|c| best.players_affordable != 0 && key(best.d) != c.drop.key()),
            "TXT_WALL_GLOBALEVENT_MOST_PLAYERS_COMPETING_AFFORDABLE",
        ),
    ];
    let mut out = Vec::new();
    for (buffer, template) in blocks {
        let Some(c) = buffer else { continue };
        let drop = c.drop.key();
        let place = drop_name(loc, s.career, drop);
        let body = text(loc, template, &[FormatArg::Str(&place)]);
        let drop_type = s.career.event(drop).map_or(-1, |e| drop_type_value(e.drop_type));
        out.push(Entry {
            icon: GE_DEFAULT_ICON.to_string(),
            body: record_text(&body, BODY_MAX),
            title: title(s.career, loc, drop),
            time_ago: record_text(&loc.text("TXT_WALL_NOW"), TIME_AGO_MAX),
            key: 0,
            time: s.now,
            drop_type,
            drop,
            ..Entry::default()
        });
    }
    out
}

pub const H2H_ICON: &str = "assets\\drop_selector_icons\\headtohead_icon.dds";

struct H2hBest<'c> {
    count: u32,
    entry: Option<&'c CacheEntry>,
    name: String,
}

impl H2hBest<'_> {
    fn new() -> Self {
        H2hBest { count: 0, entry: None, name: String::new() }
    }
}

pub fn head_to_head(s: &Sources<'_>, loc: &mut Localization) -> Vec<Entry> {
    let balance = i32::try_from(s.profile.credits()).unwrap_or(i32::MAX);
    let (mut trick, mut race, mut friends_trick, mut friends_race) =
        (H2hBest::new(), H2hBest::new(), H2hBest::new(), H2hBest::new());
    for (_, _, c) in matched(s) {
        if !c.settings.contains(EventSetting::HeadToHead) {
            continue;
        }
        let kind = c.score as i32;
        let p = participants(s.friends, c.event);
        let n = p.count;
        if n > 0
            && let Some(name) = s.friends.names.get(p.key)
        {
            let best = match kind {
                1 => Some(&mut friends_trick),
                0 => Some(&mut friends_race),
                _ => None,
            };
            if let Some(best) = best.filter(|b| n > b.count) {
                *best = H2hBest { count: n, entry: Some(c), name: name.to_string() };
            }
        }
        if balance > c.entry_fee && c.h2h_members != 0 {
            let best = match kind {
                1 => Some(&mut trick),
                0 => Some(&mut race),
                _ => None,
            };
            if let Some(best) = best.filter(|b| c.h2h_members > b.count) {
                *best = H2hBest { count: c.h2h_members, entry: Some(c), name: String::new() };
            }
        }
    }
    let mut out = Vec::new();
    for (best, one, more) in [
        (&trick, "TXT_WALL_H2H_JOIN_TRICK", None),
        (&race, "TXT_WALL_H2H_JOIN_RACE", None),
        (&friends_trick, "TXT_WALL_H2H_JOIN_FRIEND_TRICK", Some("TXT_WALL_H2H_JOIN_FRIENDS_TRICK")),
        (&friends_race, "TXT_WALL_H2H_JOIN_FRIEND_RACE", Some("TXT_WALL_H2H_JOIN_FRIENDS_RACE")),
    ] {
        let Some(c) = best.entry else { continue };
        let drop = c.drop.key();
        let place = drop_name(loc, s.career, drop);
        let body = match more {
            None => text(loc, one, &[FormatArg::Str(&place)]),
            Some(_) if best.count == 1 => text(loc, one, &[FormatArg::Str(&best.name), FormatArg::Str(&place)]),
            Some(more) => {
                let others = i64::from(best.count.wrapping_sub(1).cast_signed());
                text(loc, more, &[FormatArg::Str(&best.name), FormatArg::Int(others), FormatArg::Str(&place)])
            }
        };
        let drop_type = s.career.event(drop).map_or(-1, |e| drop_type_value(e.drop_type));
        out.push(Entry {
            icon: H2H_ICON.to_string(),
            body: record_text(&body, BODY_MAX),
            title: title(s.career, loc, drop),
            time_ago: record_text(&loc.text("TXT_WALL_NOW"), TIME_AGO_MAX),
            key: 0,
            time: s.now,
            drop_type,
            drop,
            ..Entry::default()
        });
    }
    out
}
