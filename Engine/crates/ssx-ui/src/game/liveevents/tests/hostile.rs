use ssx_ridernet_proto::DropKey;
use ssx_ridernet_proto::liveevents::{
    EventId, MAX_ENTRY_FEE, MAX_QUERY_TRACKS, PublicEvents, QueryPublicEvents, QueryPublicEventsRequest, ScoreId,
};
use ssx_ridernet_proto::testkit::Scripted;

use super::super::Message;
use super::super::cache::{Entry, EventCache, Frame};
use super::super::drops::Records;
use super::manager::record;
use crate::game::notifications::Notifications;

fn known() -> Records {
    Records::explore(1..=153)
}

fn tick(
    cache: &mut EventCache,
    online: &mut Scripted,
    drops: &mut Records,
    messages: &mut Vec<Message>,
    now: u32,
    dt: f32,
) {
    let notifications = Notifications::default();
    let mut f = Frame { online, now, dt, clock_ms: 0, messages, notifications: &notifications, drops };
    cache.tick(&mut f);
}

fn queries(online: &Scripted) -> Vec<QueryPublicEventsRequest> {
    (0..online.sent().len())
        .filter_map(|i| online.sent_request::<QueryPublicEvents>(i))
        .map(|r| r.expect("reads"))
        .collect()
}

#[test]
fn a_public_answer_on_drops_nobody_asked_for_is_refused_and_the_query_runs_on() {
    let (mut online, mut cache, mut messages) = (Scripted::new(), EventCache::default(), Vec::new());
    let mut drops = known();
    cache.want((1..=153).map(DropKey));
    let hostile = PublicEvents {
        events: (0..256).map(|i| record(1 + i, 0x4000_0000 + i, ScoreId::Time, 0, 0, u32::MAX)).collect(),
    };
    online.answer::<QueryPublicEvents>(&hostile, 0).expect("the answer passes the protocol's own checks");
    tick(&mut cache, &mut online, &mut drops, &mut messages, 1_000_000, 0.016);
    tick(&mut cache, &mut online, &mut drops, &mut messages, 1_000_000, 0.016);
    assert!(cache.answered);
    assert!(cache.entries.is_empty(), "no record of the answer taken");
    assert_eq!(cache.tracks.len(), 153, "the asked drops still want one");
    assert!(
        cache.notes.iter().any(|n| n.contains("no public events") && n.contains("did not name")),
        "{:?}",
        cache.notes
    );
    let fair = PublicEvents { events: vec![record(9_999, 1, ScoreId::Time, 0, 0, u32::MAX)] };
    online.answer::<QueryPublicEvents>(&fair, 0).expect("scripted");
    for _ in 0..9 {
        online.answer::<QueryPublicEvents>(&PublicEvents { events: Vec::new() }, 0).expect("scripted");
    }
    for _ in 0..10 {
        tick(&mut cache, &mut online, &mut drops, &mut messages, 1_000_000, 31.0);
        assert!(cache.tracks.len() <= MAX_QUERY_TRACKS);
    }
    assert_eq!(queries(&online).len(), 11, "one query a period, none refused");
    assert!(cache.get(EventId::new(9_999).expect("id")).is_some(), "the fair answer taken");
    assert_eq!(cache.tracks.len(), 152, "drop 1 got its event");
}

#[test]
fn more_wanted_drops_than_a_query_takes_are_asked_in_turns() {
    let (mut online, mut cache, mut messages) = (Scripted::new(), EventCache::default(), Vec::new());
    let mut drops = known();
    cache.want((1..=400).map(DropKey));
    for _ in 0..3 {
        online.answer::<QueryPublicEvents>(&PublicEvents { events: Vec::new() }, 0).expect("scripted");
    }
    for _ in 0..3 {
        tick(&mut cache, &mut online, &mut drops, &mut messages, 1000, 31.0);
        tick(&mut cache, &mut online, &mut drops, &mut messages, 1000, 0.016);
    }
    let sent = queries(&online);
    assert_eq!(sent.len(), 3);
    let keys = |q: &QueryPublicEventsRequest| q.tracks.iter().map(|d| d.0).collect::<Vec<_>>();
    assert_eq!(keys(&sent[0]), (1..=265).collect::<Vec<_>>());
    assert_eq!(keys(&sent[1]), (266..=400).chain(1..=130).collect::<Vec<_>>(), "on from the last asked, round again");
    assert_eq!(keys(&sent[2]), (131..=395).collect::<Vec<_>>());
    assert!(!cache.notes.iter().any(|n| n.contains("not asked")), "{:?}", cache.notes);
    let mut small = EventCache::default();
    small.want([DropKey(9), DropKey(3)]);
    online.answer::<QueryPublicEvents>(&PublicEvents { events: Vec::new() }, 0).expect("scripted");
    tick(&mut small, &mut online, &mut drops, &mut messages, 1000, 0.016);
    assert_eq!(queries(&online).last().map(keys), Some(vec![3, 9]));
}

#[test]
fn a_created_event_with_a_cached_id_fills_its_own_entry() {
    let (mut online, mut cache, mut messages) = (Scripted::new(), EventCache::default(), Vec::new());
    let id = EventId::new(500).expect("id");
    cache.query_event(&mut online, id, DropKey(7), u32::MAX, 0);
    cache.joined.push(id);
    let notifications = Notifications::default();
    let mut drops = known();
    let mut f = Frame {
        online: &mut online,
        now: 1_000_000,
        dt: 0.0,
        clock_ms: 0,
        messages: &mut messages,
        notifications: &notifications,
        drops: &mut drops,
    };
    cache.insert_created(&mut f, &record(500, 9, ScoreId::Time, 0, 0, u32::MAX), true);
    let tracks: Vec<_> = cache.entries.iter().map(|e| (e.event.get(), e.track.0, e.ends_at, e.joined)).collect();
    assert_eq!(tracks, [(500, 7, u32::MAX, false), (500, 9, u32::MAX, true)], "the new entry is the one filled");
    assert_eq!(f.messages.as_slice(), [Message::EntryFilled { track: DropKey(9), event: id }]);
    cache.tick(&mut f);
    assert_eq!(cache.entries.len(), 2, "nothing expired");
    assert_eq!(cache.joined, [id]);
    assert!(cache.tracks.is_empty(), "drop 0 not wanted");
    assert!(!messages.iter().any(|m| matches!(m, Message::Expired { .. })));
}

#[test]
fn an_expired_event_wants_its_drop_again_only_on_a_drop_of_the_game() {
    let (mut online, mut cache, mut messages) = (Scripted::new(), EventCache::default(), Vec::new());
    let notifications = Notifications::default();
    let mut drops = known();
    let mut f = Frame {
        online: &mut online,
        now: 1_000_000,
        dt: 0.0,
        clock_ms: 0,
        messages: &mut messages,
        notifications: &notifications,
        drops: &mut drops,
    };
    cache.insert_created(&mut f, &record(600, 0x4000_0000, ScoreId::Views, 0, 0, u32::MAX), true);
    cache.insert_created(&mut f, &record(601, 12, ScoreId::Views, 0, 0, 999_999), true);
    assert_eq!(cache.entries[0].ends_at, 0, "not a drop of the game");
    cache.tick(&mut f);
    assert!(cache.entries.is_empty(), "both over");
    assert_eq!(cache.tracks.iter().copied().collect::<Vec<_>>(), [12], "only the game's drop wanted again");
    let expired = messages.iter().filter(|m| matches!(m, Message::Expired { .. })).count();
    assert_eq!(expired, 2);
}

#[test]
fn the_largest_fee_is_the_number_the_join_adds() {
    let e = Entry::from_record(&record(700, 12, ScoreId::Time, 0, MAX_ENTRY_FEE, u32::MAX));
    assert_eq!(e.fee(), 1_000_000);
    assert_eq!(Entry::from_record(&record(701, 12, ScoreId::Time, 0, 0, u32::MAX)).fee(), 0);
}
