use ssx_ridernet_proto::activityfeed::{WallContent, WallPost};
use ssx_ridernet_proto::liveevents::ScoreId;
use ssx_ridernet_proto::wall::{GenericDrop, LiveEventFinished};
use ssx_ridernet_proto::{AccountName, DropKey};

use super::Parts;
use crate::game::activity::ui;
use crate::game::activity::welcome::{ResultRow, bracket_name, drop_name};
use crate::game::fe::notify::{
    Data, GENERIC_ICON, GEOTAG_ICON, MESSAGE_MAX, Notification, Record, TITLE_MAX, record_text,
};
use crate::game::loc::Localization;
use crate::game::values::UiValues;

pub(super) fn record(post: &WallPost, head: Notification, data: Data) -> Record {
    Record {
        head,
        sender: post.sender.get(),
        post: post.post.get(),
        time: post.time,
        stat: post.unk_stat & 3,
        data,
        ..Record::default()
    }
}

pub(super) fn game_drop(p: &Parts<'_>, drop: DropKey) -> bool {
    p.career.event(drop.0).is_some_and(|e| e.drop != 0)
}

pub(super) fn poster_icon(p: &Parts<'_>, sender: u64) -> String {
    match p.friends.names.get(sender) {
        Some(name) => {
            let controller = i64::from(p.values.int(crate::game::fe::pads::USER_CONTROLLER_ID));
            crate::game::friends::screen::picture(controller, name)
        }
        None => GENERIC_ICON.into(),
    }
}

pub(super) fn poster_name(post: &WallPost) -> &str {
    post.name.as_ref().map_or("", AccountName::as_str)
}

pub fn text(p: &Parts<'_>, post: &WallPost) -> Option<Record> {
    if post.title.is_empty() || post.body.is_empty() {
        return None;
    }
    let (kind, data) = match post.content {
        WallContent::Unk03FE => (1, Data::Text { body: post.body.clone() }),
        _ => (0, Data::None),
    };
    let icon = poster_icon(p, post.sender.get());
    let head = Notification { kind, id: 0, title: post.title.clone(), message: post.body.clone(), icon };
    Some(record(post, head, data))
}

pub fn drop_post(p: &mut Parts<'_>, post: &WallPost, g: GenericDrop) -> Option<Record> {
    if !game_drop(p, g.drop) {
        return None;
    }
    let head = match post.content {
        WallContent::LikeIt(_) => {
            let title = record_text(&p.loc.text("TXT_LIKEIT_NOTIFICATION_TITLE"), TITLE_MAX);
            let icon = poster_icon(p, post.sender.get());
            let name = drop_name(p.loc, p.career, g.drop.0);
            let body = p.loc.format("TXT_LIKEIT_NOTIFICATION_BODY", &[poster_name(post), &name]);
            Notification { kind: 3, id: 0, title, message: record_text(&body, MESSAGE_MAX), icon }
        }
        _ => Notification {
            kind: 2,
            id: 0,
            title: post.title.clone(),
            message: post.body.clone(),
            icon: GENERIC_ICON.into(),
        },
    };
    Some(record(post, head, Data::Drop { drop: g.drop.0, mode: g.mode }))
}

pub fn geotag_placed(p: &mut Parts<'_>, post: &WallPost, g: GenericDrop) -> Option<Record> {
    if !game_drop(p, g.drop) {
        return None;
    }
    let title = record_text(&p.loc.text("TXT_GEOCACHEPLACED_NOTIFICATION_TITLE"), TITLE_MAX);
    let name = drop_name(p.loc, p.career, g.drop.0);
    let body = p.loc.format("TXT_GEOCACHEPLACED_NOTIFICATION_BODY", &[poster_name(post), &name]);
    let head =
        Notification { kind: 0xF, id: 0, title, message: record_text(&body, MESSAGE_MAX), icon: GEOTAG_ICON.into() };
    Some(record(post, head, Data::GeotagPlaced { drop: g.drop.0 }))
}

pub fn event_end(p: &mut Parts<'_>, post: &WallPost, f: &LiveEventFinished) -> Record {
    let title = if game_drop(p, f.drop) {
        let name = drop_name(p.loc, p.career, f.drop.0);
        let key = match f.score {
            ScoreId::Time => "TXT_RACE_EVENT_END_NOTIFICATION_TITLE",
            ScoreId::Views => "TXT_TRICK_EVENT_END_NOTIFICATION_TITLE",
            ScoreId::Descended => "TXT_SURVIVE_EVENT_END_NOTIFICATION_TITLE",
        };
        p.loc.format(key, &[&name])
    } else {
        p.loc.text("TXT_EVENT_END_NOTIFICATION_TITLE")
    };
    let message = record_text(&p.loc.text("TXT_EVENT_END_NOTIFICATION_BODY"), MESSAGE_MAX);
    let head = Notification {
        kind: 0xB,
        id: 0,
        title: record_text(&title, TITLE_MAX),
        message,
        icon: bracket_icon(f.bracket),
    };
    Record {
        money: p.loc.currency32(f.earned.cast_signed(), true),
        bracket_text: p.loc.text(bracket_name(f.bracket)),
        unk_earnings_label: p.loc.text("TXT_FINAL_EARNINGS_NOTIFICATION"),
        bracket: f.bracket,
        ..record(post, head, Data::Finished(*f))
    }
}

pub fn unk_03ff(p: &mut Parts<'_>, post: &WallPost, g: GenericDrop) -> Option<Record> {
    p.wall.delete(p.online, post.post);
    if !game_drop(p, g.drop) {
        return None;
    }
    let head = Notification {
        kind: 5,
        id: 0,
        title: post.title.clone(),
        message: post.body.clone(),
        icon: GENERIC_ICON.into(),
    };
    let data = Data::Unk03FF { drop: g.drop.0, mode: g.mode, title: post.title.clone(), body: post.body.clone() };
    Some(record(post, head, data))
}

pub fn pass_notice(
    loc: &mut Localization,
    values: &UiValues,
    listed: &[ResultRow],
    threshold: u32,
    earned: u32,
) -> Option<Record> {
    let sum = listed
        .iter()
        .filter(|row| row.bracket < 5 && row.earned > 0)
        .fold(0u32, |sum, row| sum.wrapping_add(row.earned.cast_unsigned()));
    let count = values.int(ui::EVENTS).cast_unsigned().max(sum).wrapping_add(earned);
    if count <= threshold {
        return None;
    }
    let amount = loc.currency(i64::from(count), true);
    let head = Notification {
        kind: 0xD,
        id: 0,
        title: record_text(&loc.text("TXT_ONLINE_PASS_TITLE"), TITLE_MAX),
        message: record_text(&loc.format("TXT_ONLINE_PASS_DESCRIPTION", &[&amount]), MESSAGE_MAX),
        icon: GENERIC_ICON.into(),
    };
    Some(Record::keyed(head, u32::MAX))
}

pub fn bracket_icon(bracket: u32) -> String {
    let medal = match bracket {
        0 => "GE_diamond",
        1 => "GE_platinum",
        2 => "GE_gold",
        3 => "GE_silver",
        4 => "GE_bronze",
        _ => "GE_dnp",
    };
    format!("assets/results_Icons/{medal}.dds")
}
