use ssx_assets::career::profile::ExploreScore;
use ssx_ridernet_proto::activityfeed::{DeleteWallPosts, PostId, PostRef, WallContent};
use ssx_ridernet_proto::liveevents::{EventId, ScoreId};
use ssx_ridernet_proto::stats::{BoardValues, EntityStats, StatColumn, StatGroup};
use ssx_ridernet_proto::wall::{ExploreRecord, GenericDrop, LiveEventFinished};
use ssx_ridernet_proto::{DropKey, Endpoint, EntityId};

use super::record::{difference, elapsed};
use super::tests::{DROP, FRIEND, ME, STRANGER, World, post};
use crate::game::activity::tests::{event, ge_drop};
use crate::game::activity::ui;
use crate::game::activity::wall::{List, MAX_FEED_ITEMS, Payload};
use crate::game::activity::welcome::ResultRow;
use crate::game::fe::notify::{Data, GENERIC_ICON};
use crate::game::loc::{Language, Localization};
use crate::game::records::board::{Boards, Columns, Entry};

const SCORED: u32 = 0x52;
const DESCENT: u32 = 0x53;

fn id(v: u64) -> EntityId {
    EntityId::new(v).expect("an id")
}

fn record(drop: u32, pscr: u32, scr: u32, past: &[u64]) -> ExploreRecord {
    ExploreRecord {
        drop: DropKey(drop),
        unk_pscr: pscr,
        unk_scr: scr,
        unk_ghst: 77,
        unk_past: past.iter().map(|&v| id(v)).collect(),
        unk_ewid: 0x1234,
    }
}

fn world() -> World {
    let mut w = World::new();
    w.friends.own = Some(id(ME));
    w.career.drops.push(ge_drop(0x78, "TXT_NM_DRP_TEST"));
    w.career.events.push(event(SCORED, 0x78, 0, 0));
    w.career.events.push(event(DESCENT, 0x78, 3, 0));
    for (key, text) in [
        ("TXT_EXPLORE_FRIEND_PASSED_YOU_SUBJECT", "Passed!"),
        ("TXT_EXPLORE_FRIEND_UPDATE_LEADERBOARD", "Board"),
        ("TXT_RECOMMENDATION_FRIEND_DESCRIPTION_BEATTIME", "T %1s|%2s|%3s|%4s"),
        ("TXT_RECOMMENDATION_FRIEND_DESCRIPTION_BEATSCORE", "S %1s|%2s|%3s|%4s"),
        ("TXT_RECOMMENDATION_FRIEND_DESCRIPTION_DESCENT", "D %1s|%2s|%3s|%4s"),
        ("TXT_EXPLORE_FRIEND_UPDATE_LEADERBOARD_TIME_BODY", "LT %1s|%2s|%3s"),
        ("TXT_EXPLORE_FRIEND_UPDATE_LEADERBOARD_BODY", "LS %1s|%2s|%3s"),
        ("TXT_EXPLORE_FRIEND_UPDATE_LEADERBOARD_DESCENT_BODY", "LD %1s|%2s|%3s"),
        ("TXT_RANK_TIME_ABBR", "sec"),
        ("TXT_HOURS", "hours"),
        ("TXT_ONLINE_PASS_TITLE", "Online Pass"),
        ("TXT_ONLINE_PASS_DESCRIPTION", "Earned %1s"),
    ] {
        w.loc.add_port_string(key, text).expect("a test string");
    }
    let names = ["score", "ghostid", "score_modified_time", "equip_wall_id"];
    let group = StatGroup { columns: names.iter().map(|name| StatColumn { name: (*name).into() }).collect() };
    let rows = vec![EntityStats {
        entity: id(ME),
        values: vec!["60000".into(), "-1".into(), "100".into(), "4294967295".into()],
    }];
    w.boards = Boards::default();
    assert_eq!(w.boards.keep(DropKey(DROP), &Columns::new(&group), &BoardValues { rows }), Ok(true));
    w
}

fn explore(sender: u64, mgid: u32, r: ExploreRecord) -> ssx_ridernet_proto::activityfeed::WallPost {
    post(sender, Some("Alice_W"), mgid, WallContent::ExploreRecord(r))
}

#[test]
fn a_friend_s_record_goes_on_the_board_and_its_bit_picks_the_lists() {
    let mut w = world();
    assert!(w.push(explore(FRIEND, 20, record(DROP, 70_000, 65_000, &[42, ME, FRIEND])), false).is_empty());
    let entry = w.boards.entry(DropKey(DROP), FRIEND).copied();
    assert_eq!(entry, Some(Entry { entity: FRIEND, value: 65_000, modified: 1_020, wall: 0x1234, ghost: 77 }));
    let r = w.queue.queued().back().cloned().expect("queued");
    assert_eq!((r.head.kind, r.sender, r.post, r.time, r.stat), (8, FRIEND, 20, 1_020, 2));
    assert_eq!(r.data, Data::ExploreRecord { drop: DROP, board_value: 70_000, value: 65_000 });
    assert_eq!(r.head.icon, "img://gamerpic://1_alice_1.dds", "the map has the poster");
    let feed = w.wall.items(List::Feed);
    let payload = Payload::ExploreRecord { drop: DropKey(DROP), board_value: 70_000, value: 65_000 };
    assert_eq!((feed.len(), feed[0].payload.clone(), feed[0].time), (1, payload, 1_020));
    assert!(w.wall.take_globe_repost() && !w.wall.take_globe_repost(), "message 0x03C0FC45, once");
    let offers: Vec<(u64, u64)> = w.friends.add.offers(&w.friends.lists).iter().map(|o| (o.player, o.via)).collect();
    assert_eq!(offers, [(42, FRIEND)]);
    w.push(explore(FRIEND, 21, record(DROP, 65_000, 66_000, &[])), false);
    assert_eq!((w.queue.queued().len(), w.wall.items(List::Feed).len()), (2, 1));
    assert_eq!(w.boards.entry(DropKey(DROP), FRIEND).map(|e| e.value), Some(65_000));
    assert!(w.wall.take_globe_repost());
    w.push(explore(FRIEND, 22, record(SCORED, 1, 2, &[])), false);
    assert_eq!((w.queue.queued().len(), w.wall.items(List::Feed).len()), (3, 1));
    assert!(w.boards.entries(DropKey(SCORED)).is_none() && w.wall.take_globe_repost());
    w.push(explore(STRANGER, 23, record(DROP, 1, 2, &[43])), false);
    w.push(explore(FRIEND, 24, record(0x99, 1, 2, &[43])), false);
    assert_eq!((w.queue.queued().len(), w.wall.items(List::Feed).len()), (3, 1));
    assert!(w.boards.entry(DropKey(DROP), STRANGER).is_none() && !w.wall.take_globe_repost());
    assert_eq!(w.friends.add.offers(&w.friends.lists).len(), 1);
}

#[test]
fn the_board_compares_lower_first_on_a_timed_drop_and_minus_one_loses() {
    let mut w = world();
    w.push(explore(FRIEND, 30, record(DROP, 70_000, 65_000, &[])), false);
    w.push(explore(FRIEND, 31, record(DROP, 65_000, u32::MAX, &[])), false);
    assert_eq!(w.boards.entry(DropKey(DROP), FRIEND).map(|e| e.value), Some(65_000));
    assert_eq!(w.wall.items(List::Feed).len(), 1);
    w.push(explore(FRIEND, 32, record(DROP, 65_000, 59_000, &[])), false);
    assert_eq!(w.boards.entry(DropKey(DROP), FRIEND).map(|e| (e.value, e.modified)), Some((59_000, 1_032)));
    assert_eq!(w.wall.items(List::Feed).len(), 2);
}

#[test]
fn the_passed_you_texts_by_the_drop_s_kind() {
    let mut w = world();
    w.profile.explore_scores.insert(DROP, ExploreScore { score: 60_000, ..Default::default() });
    w.now = 1_040 + 7_200;
    w.push(explore(FRIEND, 40, record(DROP, 70_000, 50_000, &[])), false);
    let r = w.queue.queued().back().cloned().expect("queued");
    assert_eq!(r.head.title, "Passed!");
    assert_eq!(r.head.message, "T alice|00:10.00 sec|Test Peak|2 hours", "the map's name, not NAME");
    w.now = 0;
    w.profile.explore_scores.insert(SCORED, ExploreScore { score: 1_000, ..Default::default() });
    w.push(explore(FRIEND, 41, record(SCORED, 900, 2_500, &[])), false);
    assert_eq!(
        w.queue.queued().back().map(|r| r.head.message.clone()),
        Some("S alice|1,500|Test Peak|1 TXT_SECOND".into())
    );
    w.push(explore(FRIEND, 42, record(SCORED, 1_100, 2_500, &[])), false);
    let r = w.queue.queued().back().cloned().expect("queued");
    assert_eq!((r.head.title.as_str(), r.head.message.as_str()), ("Board", "LS Alice_W|2,500|Test Peak"));
    w.profile.explore_scores.insert(DESCENT, ExploreScore { score: 2_000, ..Default::default() });
    w.push(explore(FRIEND, 43, record(DESCENT, 1_000, 3_500, &[])), false);
    let d = w.loc.distance(1_500.0 * 1000.0, 2);
    assert_eq!(
        w.queue.queued().back().map(|r| r.head.message.clone()),
        Some(format!("D alice|{d}|Test Peak|1 TXT_SECOND"))
    );
    w.profile.explore_scores.remove(&DESCENT);
    w.push(explore(FRIEND, 44, record(DESCENT, 1_000, 3_500, &[])), false);
    let d = w.loc.distance_with_unit(3_500.0 * f32::from_bits(0x3A83_126F), 2);
    assert_eq!(w.queue.queued().back().map(|r| r.head.message.clone()), Some(format!("LD Alice_W|{d}|Test Peak")));
    w.profile.explore_scores.insert(DROP, ExploreScore { score: u32::MAX, ..Default::default() });
    w.push(explore(FRIEND, 45, record(DROP, 1, u32::MAX, &[])), false);
    assert_eq!(w.queue.queued().back().map(|r| r.head.message.clone()), Some("LT Alice_W|TXT_N_A|Test Peak".into()));
}

#[test]
fn the_difference_is_the_two_words_absolute_difference_read_as_a_signed_word() {
    assert_eq!(difference(2_500, 1_000), 1_500);
    assert_eq!(difference(1_000, 2_500), 1_500);
    assert_eq!(difference(7, 7), 0);
    assert_eq!(difference(0, 0), 0);
    assert_eq!(difference(u32::MAX - 1, u32::MAX - 1), 0);
    assert_eq!(difference(0x7FFF_FFFF, 0), i32::MAX);
    assert_eq!(difference(0, 0x7FFF_FFFF), i32::MAX);
    assert_eq!(difference(0x8000_0004, 0), -0x7FFF_FFFC);
    assert_eq!(difference(0, 0x8000_0004), -0x7FFF_FFFC);
    assert_eq!(difference(u32::MAX - 1, 0), -2, "a wrapping subtraction's magnitude would say 2");
    assert_eq!(difference(0, u32::MAX - 1), -2);
}

#[test]
fn a_hostile_record_s_difference_from_two_to_the_31_is_written_with_its_sign() {
    let mut w = world();
    w.loc.add_port_string("TXT_CURRENCY_BILLIONS", "Billion").expect("a test string");
    w.now = 0;
    w.profile.explore_scores.insert(SCORED, ExploreScore { score: 1, ..Default::default() });
    w.push(explore(FRIEND, 46, record(SCORED, 0, 0x8000_0005, &[])), false);
    assert_eq!(
        w.queue.queued().back().map(|r| r.head.message.clone()),
        Some("S alice|-2.1 Billion|Test Peak|1 TXT_SECOND".into())
    );
    w.profile.explore_scores.insert(DROP, ExploreScore { score: 60_000, ..Default::default() });
    w.push(explore(FRIEND, 47, record(DROP, 70_000, 50_000, &[])), false);
    assert_eq!(
        w.queue.queued().back().map(|r| r.head.message.clone()),
        Some("T alice|00:10.00 sec|Test Peak|1 TXT_SECOND".into())
    );
}

#[test]
fn an_unk_03ff_deletes_its_post_first_and_goes_to_the_feed_list_only() {
    let mut w = world();
    let mut p = post(FRIEND, Some("Alice_W"), 50, WallContent::Unk03FF(GenericDrop { drop: DropKey(DROP), mode: 4 }));
    p.title = "t".repeat(127);
    p.body = "b".repeat(95);
    assert!(w.push(p.clone(), false).is_empty());
    assert!(w.queue.queued().is_empty(), "r31 0: no notification");
    let payload = Payload::Unk03FF { drop: DropKey(DROP), mode: 4, title: p.title.clone(), body: p.body.clone() };
    let feed = w.wall.items(List::Feed);
    assert_eq!((feed.len(), feed[0].payload.clone(), feed[0].post.get(), feed[0].flag), (1, payload, 50, 2));
    p.post = PostId::new(51).expect("a post");
    p.content = WallContent::Unk03FF(GenericDrop { drop: DropKey(0x99), mode: 0 });
    w.push(p, false);
    assert_eq!(w.wall.items(List::Feed).len(), 1);
    let deleted: Vec<PostRef> = (0..w.online.sent().len())
        .filter_map(|i| w.online.sent_request::<DeleteWallPosts>(i))
        .map(|r| r.expect("reads"))
        .collect();
    let refs = |ids: &[u32]| ids.iter().map(|&v| PostRef { post: PostId::new(v).expect("a post") }).collect::<Vec<_>>();
    assert_eq!(deleted, refs(&[50, 51]));
    assert_eq!(DeleteWallPosts::TIMEOUT_MS, 10_000);
    assert!(w.wall.in_flight(), "the deletes wait for their answers, which nothing reads");
    for mgid in 100..300 {
        let content = WallContent::Unk03FF(GenericDrop { drop: DropKey(DROP), mode: 0 });
        w.push(post(FRIEND, None, mgid, content), false);
    }
    assert_eq!(w.wall.items(List::Feed).len(), MAX_FEED_ITEMS - 1);
}

fn result(earned: u32) -> WallContent {
    WallContent::LiveEventFinished(LiveEventFinished {
        drop: DropKey(DROP),
        event: EventId::new(9).expect("an event"),
        score: ScoreId::Time,
        earned,
        bracket: 1,
    })
}

#[test]
fn the_pass_notice_counts_the_larger_of_ui_3_and_the_listed_earnings_with_the_result() {
    let mut w = world();
    w.threshold = 1_000;
    w.wall.listed = vec![
        ResultRow { post: 1, drop: DROP, bracket: 0, earned: 300 },
        ResultRow { post: 2, drop: DROP, bracket: 4, earned: 400 },
        ResultRow { post: 3, drop: DROP, bracket: 5, earned: 5_000 },
        ResultRow { post: 4, drop: DROP, bracket: -1, earned: -7 },
    ];
    w.values.set_int(ui::EVENTS, 600);
    w.push(post(4, None, 60, result(300)), true);
    assert_eq!(w.queue.queued().iter().map(|r| r.head.kind).collect::<Vec<_>>(), [0xB]);
    w.push(post(4, None, 61, result(101)), true);
    let kinds: Vec<(u32, u32)> = w.queue.queued().iter().map(|r| (r.head.kind, r.time)).collect();
    assert_eq!(kinds, [(0xB, 1_060), (0xB, 1_061), (0xD, u32::MAX)]);
    assert!(w.queue.queued()[1].head.id > w.queue.queued()[2].head.id, "the notice's add first");
    let n = w.queue.queued()[2].clone();
    let amount = w.loc.currency(1_001, true);
    assert_eq!((n.head.title.as_str(), n.head.message.clone()), ("Online Pass", format!("Earned {amount}")));
    assert_eq!(
        (n.head.icon.as_str(), n.sender, n.post, n.time, n.stat, n.data),
        (GENERIC_ICON, 0, 0, u32::MAX, 0, Data::None)
    );
    w.wall.listed = vec![ResultRow { post: 5, drop: DROP, bracket: -1, earned: i32::MAX }];
    w.values.set_int(ui::EVENTS, 0);
    w.threshold = u32::MAX - 1;
    w.push(post(4, None, 62, result(i32::MAX.cast_unsigned())), false);
    assert_eq!(w.queue.queued().iter().filter(|r| r.head.kind == 0xD).count(), 1, "2³¹ − 1 + 2³¹ − 1 = 2³² − 2");
    w.push(post(4, None, 63, result(i32::MAX.cast_unsigned() + 1)), false);
    assert_eq!(w.queue.queued().iter().filter(|r| r.head.kind == 0xD).count(), 2, "2³² − 1 is above it");
}

#[test]
fn an_age_takes_its_largest_unit() {
    let mut loc = Localization::empty(Language::English);
    for (key, text) in [("TXT_WEEK", "week"), ("TXT_WEEKS", "weeks"), ("TXT_DAYS", "days"), ("TXT_MINUTE", "minute")] {
        loc.add_port_string(key, text).expect("a test string");
    }
    assert_eq!(elapsed(&mut loc, 604_800), "1 week");
    assert_eq!(elapsed(&mut loc, 604_799), "6 days");
    assert_eq!(elapsed(&mut loc, 3 * 604_800 + 5), "3 weeks");
    assert_eq!(elapsed(&mut loc, 119), "1 minute");
    assert_eq!(elapsed(&mut loc, 59), "59 TXT_SECONDS");
    assert_eq!(elapsed(&mut loc, 1), "1 TXT_SECOND");
    assert_eq!(elapsed(&mut loc, u32::MAX), "7101 weeks");
}
