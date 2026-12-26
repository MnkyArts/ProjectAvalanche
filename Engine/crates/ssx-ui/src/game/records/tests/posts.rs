use ssx_assets::career::Profile;
use ssx_ridernet_proto::activityfeed::{OutgoingPost, PostAnswer, PostId, PostRequest, PostToWall};
use ssx_ridernet_proto::association::{FriendLists, ListMember};
use ssx_ridernet_proto::stats::{BoardValues, EntityStats, StatColumn, StatGroup};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::useridentification::{UserDataEntry, UserDataResponse};
use ssx_ridernet_proto::wall::{ExploreRecord, MAX_PAST};
use ssx_ridernet_proto::{AccountName, DropKey, EntityId, OnlineError};

use super::super::Failure;
use super::super::board::{Boards, Columns, Entry, EntryValues, changed};
use super::super::feed_list::{KIND_EXPLORE_RECORD, MAX_ITEMS, insert_record, record_item};
use super::super::posts::{PAST_ROW_KIND, Parts, PassedRow, RecordPost, STAT_GHOST_NUM_UPLOADED, on_result};
use super::super::report::{ReportResult, RunReport};
use crate::game::activity::wall::{Item, List, Payload, SenderType, Wall};
use crate::game::friends::Friends;

const TRACK: DropKey = DropKey(0x0053_5D34);
const ME: u64 = 7;

fn run() -> RunReport {
    RunReport {
        track: TRACK,
        score: 51_234,
        ghost: 77,
        timed: false,
        equip_wall_id: 0x0000_1234,
        better: true,
        board_value: 40_000,
        dead: false,
        challenge: None,
        ui_1d7: false,
    }
}

fn boards(track: DropKey, rows: &[(u64, u32)]) -> Boards {
    let names = ["score", "ghostid", "score_modified_time", "equip_wall_id"];
    let group = StatGroup { columns: names.iter().map(|name| StatColumn { name: (*name).into() }).collect() };
    let rows = rows
        .iter()
        .map(|&(id, value)| EntityStats {
            entity: EntityId::new(id).expect("an id"),
            values: vec![value.to_string(), "-1".into(), "100".into(), "4294967295".into()],
        })
        .collect();
    let mut boards = Boards::default();
    assert_eq!(boards.keep(track, &Columns::new(&group), &BoardValues { rows }), Ok(true));
    boards
}

fn entry(entity: u64, value: u32) -> Entry {
    Entry { entity, value, modified: 100, wall: u32::MAX, ghost: -1 }
}

fn friends() -> Friends {
    let name = |s: &str| AccountName::try_from(s.to_owned()).expect("a name");
    let id = |n: u64| EntityId::new(n).expect("an id");
    let mut friends = Friends::default();
    let members =
        vec![ListMember { entity: id(31), name: name("ann") }, ListMember { entity: id(32), name: name("bob") }];
    friends.lists.file(FriendLists { friends: members, pending: Vec::new() });
    let users = vec![
        UserDataEntry { entity: id(31), name: name("ann"), flags: 3, data: Default::default() },
        UserDataEntry { entity: id(32), name: name("bob"), flags: 1, data: Default::default() },
    ];
    friends.users.answered(&UserDataResponse { users }, std::time::Instant::now());
    friends
}

struct World {
    online: Scripted,
    feed: Wall,
    boards: Boards,
    profile: Profile,
    friends: Friends,
}

impl World {
    fn new(rows: &[(u64, u32)]) -> Self {
        let (online, feed, boards, profile) = (Scripted::new(), Wall::default(), boards(TRACK, rows), Profile::new());
        Self { online, feed, boards, profile, friends: friends() }
    }

    fn result(&mut self, result: ReportResult, run: &RunReport, me: Option<u64>) -> Option<RecordPost> {
        let me = me.map(|id| EntityId::new(id).expect("an id"));
        let parts = Parts {
            online: &mut self.online,
            me,
            now: 1_800_000_000,
            feed: &mut self.feed,
            boards: &mut self.boards,
            profile: &mut self.profile,
            friends: &self.friends,
        };
        let passed = [
            PassedRow { kind: PAST_ROW_KIND, entity: 21 },
            PassedRow { kind: 0, entity: 22 },
            PassedRow { kind: PAST_ROW_KIND, entity: 23 },
        ];
        on_result(result, run, &passed, parts)
    }
}

#[test]
fn the_stat_is_the_registration_s_index_0x17() {
    assert_eq!(STAT_GHOST_NUM_UPLOADED, "GhostNumUploaded");
    assert_eq!(super::super::numbers::fnv1(STAT_GHOST_NUM_UPLOADED.as_bytes()), 0x187F_9502);
}

#[test]
fn a_better_run_s_result_0_posts_the_record_puts_the_entry_and_adds_the_stat() {
    let mut world = World::new(&[(ME, 40_000), (9, 60_000)]);
    world.online.answer::<PostToWall>(&PostAnswer { post: PostId::new(5).expect("an id") }, 1).expect("scripted");
    let mut post = world.result(ReportResult::Notified { error: 0 }, &run(), Some(ME)).expect("posted");
    let sent = world.online.sent_request::<PostToWall>(0).expect("sent").expect("read");
    let record = ExploreRecord {
        drop: TRACK,
        unk_pscr: 40_000,
        unk_scr: 51_234,
        unk_ghst: 77,
        unk_past: vec![EntityId::new(21).expect("an id"), EntityId::new(23).expect("an id")],
        unk_ewid: 0x1234,
    };
    let targets = vec![EntityId::new(31).expect("an id")];
    assert_eq!(sent, PostRequest { post: OutgoingPost::ExploreRecord(record), targets });
    assert_eq!(world.online.sent()[0].timeout_ms, 10_000);
    let item = Item {
        post: PostId::new(0).expect("a post"),
        sender: ME,
        sender_type: SenderType::NONE,
        time: 1_800_000_000,
        flag: 0,
        payload: Payload::ExploreRecord { drop: TRACK, board_value: 40_000, value: 51_234 },
    };
    assert_eq!(world.feed.items(List::Feed), std::slice::from_ref(&item));
    assert_eq!(item.payload.kind(), KIND_EXPLORE_RECORD);
    let own = Entry { entity: ME, value: 51_234, modified: 1_800_000_000, wall: 0x1234, ghost: 77 };
    assert_eq!(world.boards.entries(TRACK), Some(&[own, entry(9, 60_000)][..]));
    assert_eq!(world.profile.persistent_stat(STAT_GHOST_NUM_UPLOADED), 1);
    assert_eq!(post.end(), None);
    for _ in 0..3 {
        post.update(&mut world.online);
    }
    assert_eq!(post.end(), Some(&Ok(PostAnswer { post: PostId::new(5).expect("an id") })));
    assert_eq!(world.online.in_flight(), 0);
}

#[test]
fn any_other_result_or_a_run_that_was_not_better_does_nothing() {
    let mut world = World::new(&[(ME, 40_000)]);
    let not_better = RunReport { better: false, ..run() };
    assert!(world.result(ReportResult::Notified { error: 0 }, &not_better, Some(ME)).is_none());
    assert!(world.result(ReportResult::Notified { error: 0x4009_0000 }, &run(), Some(ME)).is_none());
    assert!(world.result(ReportResult::TimedOut, &run(), Some(ME)).is_none());
    assert!(world.online.sent().is_empty());
    assert!(world.feed.items(List::Feed).is_empty());
    assert_eq!(world.boards.entries(TRACK), Some(&[entry(ME, 40_000)][..]));
    assert_eq!(world.profile.persistent_stat(STAT_GHOST_NUM_UPLOADED), 0);
}

#[test]
fn without_a_local_user_the_board_is_left_and_the_item_has_no_poster() {
    let mut world = World::new(&[(ME, 40_000)]);
    world.result(ReportResult::Notified { error: 0 }, &run(), None).expect("posted");
    assert_eq!(world.online.sent().len(), 1);
    assert_eq!(world.feed.items(List::Feed)[0].sender, 0);
    assert_eq!(world.boards.entries(TRACK), Some(&[entry(ME, 40_000)][..]));
    assert_eq!(world.profile.persistent_stat(STAT_GHOST_NUM_UPLOADED), 1);
    let mut world = World::new(&[]);
    let elsewhere = RunReport { track: DropKey(0x0066_C699), ..run() };
    world.result(ReportResult::Notified { error: 0 }, &elsewhere, Some(ME)).expect("posted");
    assert_eq!(world.boards.entries(DropKey(0x0066_C699)), None);
}

#[test]
fn a_post_that_cannot_be_sent_ends_at_once_and_the_rest_still_happens() {
    let zero = [PassedRow { kind: PAST_ROW_KIND, entity: 0 }];
    assert!(matches!(RecordPost::request(&run(), &zero, &friends()), Err(Failure::Unsendable(_))));
    let many: Vec<PassedRow> =
        (1..=MAX_PAST as u64 + 1).map(|entity| PassedRow { kind: PAST_ROW_KIND, entity }).collect();
    let mut online = Scripted::new();
    let mut feed = Wall::default();
    let mut boards = boards(TRACK, &[]);
    let mut profile = Profile::new();
    let parts = Parts {
        online: &mut online,
        me: EntityId::new(ME),
        now: 5,
        feed: &mut feed,
        boards: &mut boards,
        profile: &mut profile,
        friends: &Friends::default(),
    };
    let post = on_result(ReportResult::Notified { error: 0 }, &run(), &many, parts).expect("ran");
    assert!(matches!(post.end(), Some(Err(Failure::Unsendable(_)))));
    assert!(online.sent().is_empty());
    assert_eq!(feed.items(List::Feed).len(), 1);
    assert_eq!(boards.entries(TRACK).map(<[Entry]>::len), Some(1));
    assert_eq!(profile.persistent_stat(STAT_GHOST_NUM_UPLOADED), 1);
    let mut world = World::new(&[]);
    world.online.fail(<PostToWall as ssx_ridernet_proto::Endpoint>::PATH, OnlineError::Offline, 0);
    let mut post = world.result(ReportResult::Notified { error: 0 }, &run(), Some(ME)).expect("posted");
    post.update(&mut world.online);
    assert_eq!(post.end(), Some(&Err(Failure::Online(OnlineError::Offline))));
}

#[test]
fn the_own_entry_is_replaced_only_by_a_better_value_in_the_drop_s_order() {
    let values = |value: u32| EntryValues { value, modified: 9, wall: 3, ghost: 4 };
    let written = |value: u32| Entry { entity: ME, value, modified: 9, wall: 3, ghost: 4 };
    let mut b = boards(TRACK, &[(ME, 500)]);
    assert_eq!(b.put(TRACK, ME, false, values(400), 0), Some(0));
    assert_eq!(b.entry(TRACK, ME), Some(&entry(ME, 500)));
    assert_eq!(b.put(TRACK, ME, false, values(600), 0), Some(changed::WRITTEN));
    assert_eq!(b.entry(TRACK, ME), Some(&written(600)));
    let mut b = boards(TRACK, &[(ME, 500)]);
    assert_eq!(b.put(TRACK, ME, true, values(600), 0), Some(0));
    assert_eq!(b.put(TRACK, ME, true, values(400), 0), Some(changed::WRITTEN));
    assert_eq!(b.put(TRACK, ME, true, values(400), 0), Some(0));
    assert_eq!(b.put(TRACK, ME, true, values(u32::MAX), 0), Some(0));
    let mut b = boards(TRACK, &[(ME, u32::MAX)]);
    assert_eq!(b.put(TRACK, ME, true, values(70_000), 0), Some(changed::WRITTEN));
    let mut b = boards(TRACK, &[(9, 500)]);
    assert_eq!(b.put(TRACK, ME, false, values(10), 0), Some(changed::WRITTEN | changed::ADDED));
    assert_eq!(b.entries(TRACK), Some(&[entry(9, 500), written(10)][..]));
    assert_eq!(b.put(DropKey(1), ME, false, values(10), 0), None);
}

#[test]
fn the_other_entry_is_passed_when_it_was_ahead_and_the_new_value_beats_it() {
    let values = |value: u32| EntryValues { value, modified: 9, wall: 3, ghost: 4 };
    let mut b = boards(TRACK, &[(ME, 500), (9, 550)]);
    assert_eq!(b.put(TRACK, ME, false, values(600), 9), Some(changed::WRITTEN | changed::OTHER_PASSED));
    let mut b = boards(TRACK, &[(ME, 500), (9, 450)]);
    assert_eq!(b.put(TRACK, ME, false, values(600), 9), Some(changed::WRITTEN));
    let mut b = boards(TRACK, &[(ME, 500), (9, 650)]);
    assert_eq!(b.put(TRACK, ME, false, values(600), 9), Some(changed::WRITTEN));
    let mut b = boards(TRACK, &[(9, 550)]);
    assert_eq!(
        b.put(TRACK, ME, false, values(600), 9),
        Some(changed::WRITTEN | changed::ADDED | changed::OTHER_PASSED)
    );
}

fn item(time: u32, value: u32) -> Item {
    record_item(ME, time, TRACK, 0, value)
}

#[test]
fn the_feed_list_keeps_the_newest_first_and_gives_back_the_last_at_100() {
    let mut feed = Wall::default();
    insert_record(&mut feed, item(10, 1));
    insert_record(&mut feed, item(30, 2));
    let synced = Item {
        post: PostId::new(5).expect("a post"),
        sender: 9,
        sender_type: SenderType::USER,
        time: 25,
        flag: 1,
        payload: Payload::Text { body: "hi".into() },
    };
    feed.insert(List::Feed, synced.clone());
    insert_record(&mut feed, item(20, 3));
    insert_record(&mut feed, item(20, 4));
    let order: Vec<(u32, u32)> = feed
        .items(List::Feed)
        .iter()
        .map(|i| match i.payload {
            Payload::ExploreRecord { value, .. } => (i.time, value),
            _ => (i.time, u32::MAX),
        })
        .collect();
    assert_eq!(order, [(30, 2), (25, u32::MAX), (20, 3), (20, 4), (10, 1)]);
    assert_eq!(feed.items(List::Feed)[1], synced);
    feed.clear_lists();
    assert!(feed.items(List::Feed).is_empty());
    for k in 0..MAX_ITEMS as u32 - 1 {
        insert_record(&mut feed, item(1_000 + k, k));
    }
    assert_eq!(feed.items(List::Feed).len(), MAX_ITEMS - 1);
    insert_record(&mut feed, item(5, 999));
    assert_eq!(feed.items(List::Feed).len(), MAX_ITEMS - 1);
    assert!(feed.items(List::Feed).iter().all(|i| i.time >= 1_000), "the new, oldest item went");
    insert_record(&mut feed, item(5_000, 1_000));
    assert_eq!(feed.items(List::Feed).len(), MAX_ITEMS - 1);
    let items = feed.items(List::Feed);
    assert_eq!((items[0].time, items.last().map(|i| i.time)), (5_000, Some(1_001)));
}
