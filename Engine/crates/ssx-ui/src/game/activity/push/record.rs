use ssx_ridernet_proto::activityfeed::WallPost;
use ssx_ridernet_proto::wall::ExploreRecord;

use super::Parts;
use super::build::{game_drop, poster_icon, poster_name, record};
use crate::game::activity::welcome::drop_name;
use crate::game::fe::notify::{Data, MESSAGE_MAX, Notification, Record, TITLE_MAX, record_text};
use crate::game::hud::results::result_kind;
use crate::game::leaderboard::value_text;
use crate::game::loc::Localization;

pub fn explore_record(p: &mut Parts<'_>, post: &WallPost, r: &ExploreRecord) -> Option<(Record, u64)> {
    if !game_drop(p, r.drop) {
        return None;
    }
    let sender = post.sender.get();
    let friend = p.friends.names.get(sender)?.to_owned();
    let event_type = p.career.event(r.drop.0).map_or(0, |e| e.event_type);
    let label = drop_name(p.loc, p.career, r.drop.0);
    let timed = kind(event_type) == 0;
    let own = p.friends.own;
    let bits = p.wall.put_record(p.boards, timed, sender, post.time, r, own);
    let past: Vec<u64> = r.unk_past.iter().map(|id| id.get()).collect();
    p.friends.offer(p.online, &past, sender);
    let score = p.profile.explore_scores.get(&r.drop.0).map(|row| row.score).filter(|&s| s != u32::MAX);
    let passed = score.filter(|&s| ahead(timed, s, r.unk_pscr) && ahead(timed, r.unk_scr, s));
    let (title, message) = match passed {
        Some(score) => passed_you(p, post, r, (event_type, score), &friend, &label),
        None => leaderboard(p.loc, post, r, event_type, &label),
    };
    let head = Notification {
        kind: 8,
        id: 0,
        title: record_text(&title, TITLE_MAX),
        message: record_text(&message, MESSAGE_MAX),
        icon: poster_icon(p, sender),
    };
    let data = Data::ExploreRecord { drop: r.drop.0, board_value: r.unk_pscr, value: r.unk_scr };
    Some((record(post, head, data), bits))
}

fn passed_you(
    p: &mut Parts<'_>,
    post: &WallPost,
    r: &ExploreRecord,
    (event_type, score): (i64, u32),
    friend: &str,
    label: &str,
) -> (String, String) {
    let loc = &mut *p.loc;
    let title = loc.text("TXT_EXPLORE_FRIEND_PASSED_YOU_SUBJECT");
    let age = if p.now > post.time { p.now - post.time } else { 1 };
    let difference = difference(r.unk_scr, score);
    let (key, value) = match kind(event_type) {
        0 => (
            "TXT_RECOMMENDATION_FRIEND_DESCRIPTION_BEATTIME",
            value_text(loc, results_kind(event_type), difference, true),
        ),
        1 => ("TXT_RECOMMENDATION_FRIEND_DESCRIPTION_BEATSCORE", loc.int32(difference)),
        2 => ("TXT_RECOMMENDATION_FRIEND_DESCRIPTION_DESCENT", loc.distance(difference as f32 * 1000.0, 2)),
        _ => return (title, String::new()),
    };
    let age = elapsed(loc, age);
    let message = loc.format(key, &[friend, &value, label, &age]);
    (title, message)
}

pub(super) fn difference(scr: u32, score: u32) -> i32 {
    scr.abs_diff(score).cast_signed()
}

fn leaderboard(
    loc: &mut Localization,
    post: &WallPost,
    r: &ExploreRecord,
    event_type: i64,
    label: &str,
) -> (String, String) {
    let title = loc.text("TXT_EXPLORE_FRIEND_UPDATE_LEADERBOARD");
    let key = match kind(event_type) {
        0 => "TXT_EXPLORE_FRIEND_UPDATE_LEADERBOARD_TIME_BODY",
        1 => "TXT_EXPLORE_FRIEND_UPDATE_LEADERBOARD_BODY",
        2 => "TXT_EXPLORE_FRIEND_UPDATE_LEADERBOARD_DESCENT_BODY",
        _ => return (title, String::new()),
    };
    let value = board_value(loc, results_kind(event_type), r.unk_scr);
    (title, loc.format(key, &[poster_name(post), &value, label]))
}

fn ahead(timed: bool, first: u32, second: u32) -> bool {
    if first == u32::MAX {
        return false;
    }
    if second == u32::MAX {
        return true;
    }
    if timed { first < second } else { first > second }
}

pub(crate) fn kind(event_type: i64) -> u32 {
    match event_type {
        0..=2 => 1,
        5..=7 => 0,
        3 | 4 | 8 => 2,
        _ => 3,
    }
}

pub(crate) fn results_kind(event_type: i64) -> u8 {
    i32::try_from(event_type).map_or(u8::MAX, result_kind)
}

fn board_value(loc: &mut Localization, kind: u8, value: u32) -> String {
    if value == u32::MAX {
        return loc.text("TXT_N_A");
    }
    match kind {
        0 => {
            let time = loc.race_time(value);
            format!("{time} {}", loc.text("TXT_RANK_TIME_ABBR"))
        }
        1 => loc.abbreviated_int(value),
        2 => loc.distance_with_unit(value as f32 * f32::from_bits(0x3A83_126F), 2),
        _ => String::new(),
    }
}

pub fn elapsed(loc: &mut Localization, seconds: u32) -> String {
    let units = [
        (604_800, "TXT_WEEK", "TXT_WEEKS"),
        (86_400, "TXT_DAY", "TXT_DAYS"),
        (3_600, "TXT_HOUR", "TXT_HOURS"),
        (60, "TXT_MINUTE", "TXT_MINUTES"),
    ];
    let (count, one, more) = units
        .iter()
        .map(|&(size, one, more)| ((seconds / size) as i32, one, more))
        .find(|&(count, ..)| count > 0)
        .unwrap_or((seconds as i32, "TXT_SECOND", "TXT_SECONDS"));
    let unit = loc.text(if count == 1 { one } else { more });
    format!("{count} {unit}")
}
