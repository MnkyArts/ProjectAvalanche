use super::engine::{Candidate, Extra, kind};
use super::{Entry, GEAR_BODIES, GEAR_NAMES, USER_GAMERTAG};
use crate::game::activity::push::record::{elapsed, kind as value_kind, results_kind};
use crate::game::fe::FrontEnd;
use crate::game::fe::pads::USER_CONTROLLER_ID;
use crate::game::leaderboard::value_text;
use crate::game::loc::{FormatArg, Localization, format_positional};
use crate::game::records::rows::own_key;
use crate::game::values::UiValues;

pub fn title_icon(event_type: i64) -> &'static str {
    match event_type {
        0..=2 => "assets\\drop_selector_icons\\trick_icon.dds",
        3 | 4 => "assets\\drop_selector_icons\\survive_icon.dds",
        5..=7 => "assets\\drop_selector_icons\\race_icon.dds",
        _ => "",
    }
}

pub fn fill(fe: &FrontEnd, values: &UiValues, loc: &mut Localization, now: u32, c: &Candidate) -> Entry {
    let e = fe.career.event(c.drop);
    let event_type = e.map_or(-1, |e| e.event_type);
    let title_key = e.and_then(|e| fe.career.title_of(e)).unwrap_or("");
    let drop_title = loc.text(title_key);
    let mut entry = Entry {
        id: if c.kind == kind::POST { 0 } else { c.id },
        title: String::new(),
        body: String::new(),
        drop_body: String::new(),
        title_icon: title_icon(event_type).into(),
        picture: String::new(),
        friend: 0,
        gamertag: String::new(),
    };
    match c.kind {
        kind::FIRST_TRACKS => {
            entry.title = loc.text("TXT_RECOMMENDATION_EXPLORE_TITLE_FIRST_TRACKS");
            let body = match event_type {
                0..=2 => "TXT_RECOMMENDATION_EXPLORE_DESCRIPTION_GLOBE_FIRST_TRACKS_TRICK",
                3 | 4 => "TXT_RECOMMENDATION_EXPLORE_DESCRIPTION_GLOBE_FIRST_TRACKS_SURVIVE",
                5..=7 => "TXT_RECOMMENDATION_EXPLORE_DESCRIPTION_GLOBE_FIRST_TRACKS_RACE",
                _ => "",
            };
            if !body.is_empty() {
                entry.body = loc.format(body, &[&drop_title]);
            }
        }
        kind::FAVORITE => {
            entry.title = loc.format("TXT_RECOMMENDATION_FAVORITEDROP_TITLE", &[&drop_title]);
            let body = match event_type {
                5..=7 => "TXT_RECOMMENDATION_FAVORITEDROP_RACE_DESCRIPTION",
                0..=2 => "TXT_RECOMMENDATION_FAVORITEDROP_TRICK_DESCRIPTION",
                3 | 4 => "TXT_RECOMMENDATION_FAVORITEDROP_SURVIVE_DESCRIPTION",
                _ => "",
            };
            if !body.is_empty() {
                entry.body = loc.format(body, &[&drop_title]);
            }
        }
        kind::GEAR => {
            let (name, body) = (GEAR_NAMES.get(c.gear), GEAR_BODIES.get(c.gear));
            let gear = name.map_or_else(String::new, |k| loc.text(k));
            entry.title = loc.format("TXT_RECOMMENDATION_LIKEIT_GEARREQUIRED_TITLE", &[&gear]);
            if let Some(body) = body {
                entry.body = loc.format(body, &[&gear, &drop_title]);
            }
        }
        kind::RIVAL => rival(fe, values, loc, &mut entry, c.rival.entity, event_type, &drop_title),
        _ => {
            let cx = Context { fe, values, now, event_type, drop: &drop_title };
            online(&cx, loc, &mut entry, c);
        }
    }
    entry
}

#[derive(Clone, Copy)]
struct Context<'a> {
    fe: &'a FrontEnd,
    values: &'a UiValues,
    now: u32,
    event_type: i64,
    drop: &'a str,
}

fn name_of(fe: &FrontEnd, id: u64) -> String {
    fe.friends.names.get(id).unwrap_or("").to_owned()
}

fn picture(values: &UiValues, name: &str) -> String {
    let controller = values.int(USER_CONTROLLER_ID) as u32;
    format!("img://gamerpic://{controller}_{name}_0.dds")
}

fn format(loc: &mut Localization, key: &str, args: &[FormatArg]) -> String {
    format_positional(&loc.text(key), args)
}

fn rival(
    fe: &FrontEnd,
    values: &UiValues,
    loc: &mut Localization,
    entry: &mut Entry,
    id: u64,
    event_type: i64,
    drop: &str,
) {
    let gamertag = name_of(fe, id);
    entry.title = loc.format("TXT_EXPLORE_RIVAL_COLON_NAME", &[&gamertag]);
    let body = match event_type {
        0..=2 => "TXT_RECOMMENDATION_EXPLORE_DESCRIPTION_GLOBE_CHALLENGE_FRIEND_TRICK",
        5..=7 => "TXT_RECOMMENDATION_EXPLORE_DESCRIPTION_GLOBE_CHALLENGE_FRIEND_RACE",
        _ => "",
    };
    if !body.is_empty() {
        entry.body = loc.format(body, &[&gamertag, drop]);
    }
    entry.picture = picture(values, &gamertag);
    entry.friend = id;
    entry.gamertag = gamertag;
}

fn online(cx: &Context<'_>, loc: &mut Localization, entry: &mut Entry, c: &Candidate) {
    use FormatArg::{Int, Str};
    let Context { fe, values, now, drop, .. } = *cx;
    match (c.kind, &c.extra) {
        (kind::LARGEST_POT, &Extra::Pot { pool }) => {
            let pot = loc.currency(pool, true);
            entry.title = loc.format("TXT_RECOMMENDATION_LIVEEVENT_TITLE_LARGESTPOT", &[&pot]);
            entry.body = format(loc, "TXT_RECOMMENDATION_LIVEEVENT_DESCRIPTION_LARGESTPOT", &[Str(drop), Int(pool)]);
        }
        (kind::MOST_USERS, &Extra::Users { players }) => {
            let n = Int(i64::from(players));
            entry.title = format(loc, "TXT_RECOMMENDATION_LIVEEVENT_TITLE_MOSTUSERS", std::slice::from_ref(&n));
            entry.body = format(loc, "TXT_RECOMMENDATION_LIVEEVENT_DESCRIPTION_MOSTUSERS", &[Str(drop), n]);
        }
        (kind::AFFORDABLE, &Extra::Fee { fee }) => {
            let cost = loc.currency32(fee, true);
            entry.title = if fee == 0 {
                loc.text("TXT_RECOMMENDATION_LIVEEVENT_FREE")
            } else {
                loc.format("TXT_RECOMMENDATION_LIVEEVENT_TITLE_AFFORDABLE", &[&cost])
            };
            entry.body = loc.format("TXT_RECOMMENDATION_LIVEEVENT_DESCRIPTION_AFFORDABLE", &[drop, &cost]);
        }
        (kind::STANDING, &Extra::Standing { pool, friends, author }) => {
            entry.title = match friends {
                1 => {
                    let name = name_of(fe, author);
                    loc.format("TXT_RECOMMENDATION_LIVEEVENT_YOUANDFREINDCOMPETING", &[&name])
                }
                0 => loc.text("TXT_RECOMMENDATION_LIVEEVENT_TITLE_UPGRADEYOURSTANDING"),
                n => format(loc, "TXT_RECOMMENDATION_LIVEEVENT_YOUANDFREINDSCOMPETING", &[Int(i64::from(n))]),
            };
            let key = "TXT_RECOMMENDATION_LIVEEVENT_DESCRIPTION_UPGRADEYOURSTANDING";
            entry.body = format(loc, key, &[Str(drop), Int(pool)]);
        }
        (kind::FRIENDS_JOINED, &Extra::Joined { author, friends }) => {
            let name = name_of(fe, author);
            entry.title = if friends <= 1 {
                loc.format("TXT_RECOMMENDATION_FRIEND_TITLE_JOINED_LIVEEVENT", &[&name])
            } else {
                format(loc, "TXT_RECOMMENDATION_FRIENDS_TITLE_JOINED_LIVEEVENT", &[Int(i64::from(friends))])
            };
            friend(values, entry, author, name);
        }
        (kind::FRIEND_RECORD, &Extra::Record { time, value, own, poster }) => {
            record(cx, loc, entry, (time, value, own, poster));
        }
        (kind::FRIEND_FAVORITE, &Extra::Favorite { time, poster }) => {
            let name = name_of(fe, poster);
            entry.title = loc.format("TXT_RECOMMENDATION_FRIEND_LIKETRACK", &[&name]);
            let age = elapsed(loc, now.wrapping_sub(time));
            entry.body = loc.format("TXT_RECOMMENDATION_FRIEND_DESCRIPTION_LIKETRACK", &[&name, drop, &age]);
            entry.drop_body = entry.body.clone();
            friend(values, entry, poster, name);
        }
        (kind::POST, Extra::Post { title, body, .. }) => {
            entry.title = title.clone();
            entry.body = body.clone();
            entry.drop_body = body.clone();
            let gamertag = values.str(USER_GAMERTAG).to_owned();
            let controller = values.int(USER_CONTROLLER_ID) as u32;
            entry.picture = format!("img://gamerpic://{controller}_{gamertag}_0@local.dds");
            entry.friend = own_key(&gamertag);
            entry.gamertag = gamertag;
        }
        _ => {}
    }
}

fn friend(values: &UiValues, entry: &mut Entry, id: u64, name: String) {
    entry.picture = picture(values, &name);
    entry.friend = id;
    entry.gamertag = name;
}

fn record(
    cx: &Context<'_>,
    loc: &mut Localization,
    entry: &mut Entry,
    (time, value, own, poster): (u32, u32, u32, u64),
) {
    let name = name_of(cx.fe, poster);
    entry.title = loc.format("TXT_EXPLORE_RIVAL_COLON_NAME", &[&name]);
    let age = elapsed(loc, if cx.now > time { cx.now - time } else { 1 });
    let delta = value.abs_diff(own) as i32;
    let body = match value_kind(cx.event_type) {
        0 => Some((
            value_text(loc, results_kind(cx.event_type), delta, true),
            "TXT_RECOMMENDATION_FRIEND_DESCRIPTION_BEATTIME",
        )),
        1 => Some((loc.int32(delta), "TXT_RECOMMENDATION_FRIEND_DESCRIPTION_BEATSCORE")),
        2 => {
            let decimals = if delta <= 1000 { 2 } else { 0 };
            let metres = (f64::from(delta) as f32) * f32::from_bits(0x3A83_126F);
            Some((loc.distance_long(metres, decimals), "TXT_RECOMMENDATION_FRIEND_DESCRIPTION_DESCENT"))
        }
        _ => None,
    };
    if let Some((shown, key)) = body {
        entry.body = loc.format(key, &[&name, &shown, cx.drop, &age]);
        entry.drop_body = entry.body.clone();
    }
    friend(cx.values, entry, poster, name);
}
