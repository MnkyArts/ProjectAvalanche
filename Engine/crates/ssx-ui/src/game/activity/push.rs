mod build;
#[cfg(test)]
mod joined_tests;
pub mod record;
#[cfg(test)]
mod record_tests;
#[cfg(test)]
mod tests;

pub use build::{bracket_icon, pass_notice};

use ssx_assets::career::CareerDb;
use ssx_assets::career::profile::Profile;
use ssx_ridernet_proto::DropKey;
use ssx_ridernet_proto::activityfeed::{WallContent, WallPost};
use ssx_ridernet_proto::notifications::Notification;
use ssx_ridernet_proto::online::Online;
use ssx_ridernet_proto::wall::LiveEventJoined;

use super::joined::{self, Joined};
use super::wall::{Item, List, POST_SENDER_TYPE, Payload, Wall};
use super::{Counters, Credit, credit, equipment};
use crate::game::fe::notify::{Data, Notification as Head, Notifications as Queue, Record};
use crate::game::friends::Friends;
use crate::game::liveevents::cache::EventCache;
use crate::game::loc::Localization;
use crate::game::notifications::{Lane, Notifications, Subscription};
use crate::game::records::board::Boards;
use crate::game::values::UiValues;

#[derive(Debug)]
pub struct ServerActivity {
    lane: Subscription,
}

pub struct Parts<'a> {
    pub values: &'a mut UiValues,
    pub counters: &'a mut Counters,
    pub profile: &'a mut Profile,
    pub pass: bool,
    pub queue: &'a mut Queue,
    pub wall: &'a mut Wall,
    pub loc: &'a mut Localization,
    pub career: &'a CareerDb,
    pub friends: &'a mut Friends,
    pub online: &'a mut dyn Online,
    pub boards: &'a mut Boards,
    pub events: &'a mut EventCache,
    pub store_now_ms: i64,
    pub now: u32,
    pub pass_threshold: u32,
}

pub const PASS_THRESHOLD: u32 = 10_000;

impl ServerActivity {
    pub fn subscribe(notifications: &Notifications) -> Self {
        Self { lane: notifications.subscribe(Lane::SERVER_ACTIVITY) }
    }

    pub fn take(&mut self, p: &mut Parts<'_>) -> Vec<String> {
        let mut notes = Vec::new();
        while let Some(notification) = self.lane.take() {
            let Notification::ServerActivity(post) = notification else { continue };
            handle(p, &post, &mut notes);
        }
        notes
    }
}

fn handle(p: &mut Parts<'_>, post: &WallPost, notes: &mut Vec<String>) {
    let code = post.content.kind().code();
    let (built, queue, feed) = match &post.content {
        WallContent::Message => (build::text(p, post), true, false),
        WallContent::Unk03FE => (build::text(p, post), true, true),
        WallContent::Unk03F6(drop) => (build::drop_post(p, post, *drop), true, false),
        WallContent::LikeIt(drop) => (build::drop_post(p, post, *drop), true, true),
        WallContent::ExploreRecord(r) => match record::explore_record(p, post, r) {
            Some((built, bits)) => (Some(built), true, bits & 1 != 0),
            None => (None, true, false),
        },
        WallContent::Unk03FF(drop) => (build::unk_03ff(p, post, *drop), false, true),
        WallContent::GeotagPlaced(drop) => (build::geotag_placed(p, post, *drop), true, true),
        WallContent::LiveEventFinished(result) => (Some(build::event_end(p, post, result)), true, false),
        WallContent::LiveEventJoined(data) => (joined_record(p, post, data), true, true),
        WallContent::LiveEventStartedCompeting(n) => {
            if !p.events.count_chid(n.event, n.character) {
                notes.push(format!("ServerActivity {code:#x}: event {} is not cached", n.event.get()));
            }
            (None, false, false)
        }
        WallContent::EquipmentUpdate(u) => {
            if let Some(grant) = equipment::grant(u, p.now, p.store_now_ms) {
                equipment::keep(&mut p.wall.equipment_updates, post.sender, grant);
            }
            (None, false, false)
        }
    };
    if let WallContent::LiveEventFinished(result) = &post.content {
        let listed = &p.wall.listed;
        if let Some(notice) = build::pass_notice(p.loc, p.values, listed, p.pass_threshold, result.earned) {
            add(p, notice, notes);
        }
        if p.pass {
            let paid = Credit { category: 2, unk_word1: result.event.get(), amount: result.earned };
            credit(p.values, p.counters, Some(p.profile), paid);
            notes.push(format!("ServerActivity 0x408: event {} paid {}", result.event.get(), result.earned));
        } else {
            notes.push(format!("ServerActivity 0x408: event {} not paid (no pass)", result.event.get()));
        }
    }
    if let Some(record) = built {
        let item = if feed { item(&record) } else { None };
        if queue {
            add(p, record, notes);
        }
        if let Some(item) = item {
            p.wall.insert(List::Feed, item);
        }
    }
}

fn joined_record(p: &mut Parts<'_>, post: &WallPost, data: &LiveEventJoined) -> Option<Record> {
    let career = p.career;
    let drops = |d: DropKey| career.event(d.0).is_some_and(|e| e.drop != 0);
    let race = |d: DropKey| career.event(d.0).is_some_and(|e| matches!(e.event_type, 5..=7));
    let mut j = Joined {
        online: &mut *p.online,
        events: &mut *p.events,
        own: p.friends.own,
        drops: &drops,
        race: &race,
        now: p.now,
    };
    if !joined::joined(p.wall, &mut j, post, data) {
        return None;
    }
    let head = Head { kind: joined::KIND, ..Head::default() };
    Some(build::record(post, head, Data::Joined { event: data.event, unk_sprt: data.unk_sprt }))
}

fn add(p: &mut Parts<'_>, record: Record, notes: &mut Vec<String>) {
    let (kind, sender) = (record.head.kind, record.sender);
    if !p.queue.add(record, &p.friends.hidden) {
        notes.push(format!("ServerActivity: type {kind:#x} of hidden {sender} not queued"));
    }
}

fn item(r: &Record) -> Option<Item> {
    let payload = match (&r.data, r.head.kind) {
        (Data::Text { body }, 1) => Payload::Text { body: body.clone() },
        (Data::Drop { drop, mode }, 3) => Payload::LikeIt { drop: ssx_ridernet_proto::DropKey(*drop), mode: *mode },
        (Data::Unk03FF { drop, mode, title, body }, 5) => Payload::Unk03FF {
            drop: ssx_ridernet_proto::DropKey(*drop),
            mode: *mode,
            title: title.clone(),
            body: body.clone(),
        },
        (Data::ExploreRecord { drop, board_value, value }, 8) => Payload::ExploreRecord {
            drop: ssx_ridernet_proto::DropKey(*drop),
            board_value: *board_value,
            value: *value,
        },
        (Data::GeotagPlaced { drop }, 0xF) => Payload::GeotagPlaced { drop: ssx_ridernet_proto::DropKey(*drop) },
        (Data::Joined { event, unk_sprt }, joined::KIND) => {
            Payload::LiveEventJoined { event: *event, unk_sprt: *unk_sprt }
        }
        _ => return None,
    };
    let post = ssx_ridernet_proto::activityfeed::PostId::new(r.post)?;
    Some(Item { post, sender: r.sender, sender_type: POST_SENDER_TYPE, time: r.time, flag: r.stat, payload })
}
