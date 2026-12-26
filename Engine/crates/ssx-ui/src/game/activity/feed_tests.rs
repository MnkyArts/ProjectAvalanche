use ssx_assets::career::profile::{ExploreScore, Profile};
use ssx_assets::career::{CareerDb, DropType, Event};
use ssx_formats::attrib::fnv1;
use ssx_ridernet_proto::activityfeed::{
    DeleteWallPosts, DevWalls, GetDevWalls, GetWallPosts, OutgoingPost, PostId, PostToWall, PostType, TouchWallPost,
    WallContent, WallPost, WallPosts, WallQuery,
};
use ssx_ridernet_proto::association::{FriendLists, ListMember};
use ssx_ridernet_proto::error::{ErrorAnswer, Refusal};
use ssx_ridernet_proto::liveevents::{EventId, ScoreId};
use ssx_ridernet_proto::stats::{BoardValues, EntityStats, StatColumn, StatGroup};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::useridentification::{UserDataEntry, UserDataResponse};
use ssx_ridernet_proto::wall::{ExploreRecord, GenericDrop, LiveEventFinished};
use ssx_ridernet_proto::{AccountName, DropKey, Endpoint, EntityId, OnlineError};

use super::equipment::Store;
use super::sync::{ERR_AUTHENTICATION_REQUIRED, SDK_ERR_NOT_CONNECTED, State, SyncOp};
use super::tests::event;
use super::wall::{BRACKET_STATS, Item, List, MAX_DEV_ITEMS, MAX_FEED_ITEMS, Payload, Reader, SenderType, Wall};
use crate::game::fe::inventory::Inventory;
use crate::game::friends::Friends;
use crate::game::liveevents::cache::EventCache;
use crate::game::liveevents::drops::DropHandle;
use crate::game::records::board::{Boards, Columns, Entry};

const ME: u64 = 100;
const ALICE: u64 = 200;
const BOB: u64 = 300;
const DEV: u64 = 900;
const DROP: u32 = 0x51;
const NOW: u32 = 1_000;

fn id(v: u64) -> EntityId {
    EntityId::new(v).expect("an id")
}

fn drops(d: DropKey) -> bool {
    d.0 == DROP
}

fn timed(_: DropKey) -> bool {
    false
}

fn member(v: u64, name: &str) -> ListMember {
    ListMember { entity: id(v), name: AccountName::try_from(name.to_owned()).expect("a name") }
}

fn user(v: u64, name: &str, flags: u32) -> UserDataEntry {
    UserDataEntry {
        entity: id(v),
        name: AccountName::try_from(name.to_owned()).expect("a name"),
        flags,
        data: Default::default(),
    }
}

fn post(sender: u64, mgid: u32, time: u32, content: WallContent) -> WallPost {
    WallPost {
        sender: id(sender),
        name: None,
        post: PostId::new(mgid).expect("an id"),
        time,
        title: String::new(),
        body: String::new(),
        unk_stat: 1,
        content,
    }
}

fn finished(earned: u32, bracket: u32) -> LiveEventFinished {
    LiveEventFinished {
        drop: DropKey(DROP),
        event: EventId::new(7).expect("an event"),
        score: ScoreId::Views,
        earned,
        bracket,
    }
}

fn record(drop: u32, scr: u32, past: &[u64]) -> ExploreRecord {
    ExploreRecord {
        drop: DropKey(drop),
        unk_pscr: 5,
        unk_scr: scr,
        unk_ghst: -1,
        unk_past: past.iter().map(|&v| id(v)).collect(),
        unk_ewid: 0,
    }
}

fn item(time: u32, mgid: u32) -> Item {
    Item {
        post: PostId::new(mgid).expect("an id"),
        sender: ALICE,
        sender_type: SenderType::USER,
        time,
        flag: 0,
        payload: Payload::Text { body: String::new() },
    }
}

struct World {
    online: Scripted,
    wall: Wall,
    profile: Profile,
    friends: Friends,
    own: Option<EntityId>,
    boards: Boards,
    events: EventCache,
    inventory: Option<Box<Inventory>>,
    career: CareerDb,
}

impl World {
    fn new() -> Self {
        let mut friends = Friends::default();
        let lists = FriendLists { friends: vec![member(ALICE, "alice"), member(BOB, "bob")], pending: Vec::new() };
        friends.lists.file(lists);
        friends.names.rebuild(&friends.lists);
        friends.own = Some(id(ME));
        let mut profile = Profile::new();
        profile.stats.writeable = true;
        World {
            online: Scripted::new(),
            wall: Wall::default(),
            profile,
            friends,
            own: Some(id(ME)),
            boards: Boards::default(),
            events: EventCache::default(),
            inventory: None,
            career: CareerDb::default(),
        }
    }

    fn update(&mut self, op: &mut SyncOp) -> Option<u32> {
        let mut r = Reader {
            online: &mut self.online,
            own: self.own,
            drops: &drops,
            profile: &mut self.profile,
            friends: &mut self.friends,
            boards: &mut self.boards,
            timed: &timed,
            events: &mut self.events,
            store: Store { inventory: &mut self.inventory, career: &self.career, now_ms: 0 },
            now: NOW,
        };
        op.update(&mut self.wall, &mut r)
    }

    fn run(&mut self, op: &mut SyncOp) -> u32 {
        for _ in 0..50 {
            if let Some(result) = self.update(op) {
                return result;
            }
        }
        panic!("the sync did not end: {:?}", op.state());
    }

    fn sent<E: Endpoint>(&self) -> Vec<E::Request> {
        (0..self.online.sent().len())
            .filter_map(|i| self.online.sent_request::<E>(i))
            .map(|r| r.expect("reads"))
            .collect()
    }

    fn stat(&self, name: &str) -> u32 {
        self.profile.stats.records.get(&fnv1(name.as_bytes())).map_or(0, |r| r.value)
    }
}

fn query(wall: u64, types: &[PostType], unk_stat: u32, page_size: u32, page: u32) -> WallQuery {
    WallQuery { wall: id(wall), types: types.to_vec(), unk_stat, page_size, page }
}

fn page(posts: Vec<WallPost>) -> WallPosts {
    WallPosts { posts }
}

#[test]
fn a_list_keeps_the_newest_first_and_gives_the_last_back_at_its_cap() {
    let mut wall = Wall::default();
    wall.insert(List::Feed, item(5, 1));
    wall.insert(List::Feed, item(9, 2));
    wall.insert(List::Feed, item(5, 3));
    wall.insert(List::Feed, item(u32::MAX, 4));
    let order: Vec<u32> = wall.items(List::Feed).iter().map(|i| i.post.get()).collect();
    assert_eq!(order, [4, 2, 1, 3]);
    for n in 0..200 {
        wall.insert(List::Feed, item(1000 + n, 10 + n));
        wall.insert(List::Dev, item(1000 + n, 10 + n));
    }
    assert_eq!((wall.items(List::Feed).len(), wall.items(List::Dev).len()), (MAX_FEED_ITEMS - 1, MAX_DEV_ITEMS - 1));
    let times: Vec<u32> = wall.items(List::Feed).iter().take(2).map(|i| i.time).collect();
    assert_eq!(times, [u32::MAX, 1199], "the newest first, unsigned");
    wall.insert(List::Feed, item(0, 999));
    assert!(wall.items(List::Feed).iter().all(|i| i.post.get() != 999));
    let _ = SyncOp::start(&mut wall);
    assert!(wall.items(List::Feed).is_empty() && wall.items(List::Dev).is_empty());
}

#[test]
fn a_sync_asks_every_wall_in_the_game_s_order_and_reads_each_page() {
    let mut w = World::new();
    w.profile.explore_scores.insert(DROP, ExploreScore { score: 800, ..Default::default() });
    w.online.answer::<GetDevWalls>(&DevWalls { walls: vec![id(DEV)] }, 0).expect("scripted");
    let like = WallContent::LikeIt(GenericDrop { drop: DropKey(DROP), mode: 0 });
    let answers = [
        page(vec![post(DEV, 1, 10, WallContent::Unk03F6(GenericDrop { drop: DropKey(DROP), mode: 0 }))]),
        page(vec![]),
        page(vec![
            post(ALICE, 2, 20, like.clone()),
            post(ALICE, 3, 30, WallContent::ExploreRecord(record(DROP, 9, &[42]))),
        ]),
        page(vec![]),
        page(vec![post(BOB, 4, 40, WallContent::LikeIt(GenericDrop { drop: DropKey(0x99), mode: 0 }))]),
        page(vec![
            post(ME, 5, 50, WallContent::LiveEventFinished(finished(300, 1))),
            post(ME, 6, 60, WallContent::LiveEventFinished(finished(70, 4))),
        ]),
        page(vec![post(ME, 7, 5, WallContent::LiveEventFinished(finished(10, 0)))]),
        page(vec![
            post(ME, 8, 80, WallContent::ExploreRecord(record(DROP, 800, &[]))),
            post(ME, 9, 90, WallContent::ExploreRecord(record(DROP, 700, &[]))),
        ]),
    ];
    for a in &answers {
        w.online.answer::<GetWallPosts>(a, 0).expect("scripted");
    }
    let mut op = SyncOp::start(&mut w.wall);
    assert_eq!(w.run(&mut op), 0);
    assert_eq!(w.online.unused_scripts(), 0);
    let kinds = [PostType::ExploreRecord, PostType::LikeIt, PostType::EquipmentUpdate];
    let joined = [PostType::LiveEventJoined];
    assert_eq!(
        w.sent::<GetWallPosts>(),
        [
            query(DEV, &[PostType::EquipmentUpdate, PostType::Unk03F6], 0, 10, 0),
            query(ALICE, &joined, 0, 50, 0),
            query(ALICE, &kinds, 0, 50, 0),
            query(BOB, &joined, 0, 50, 0),
            query(BOB, &kinds, 0, 50, 0),
            query(ME, &[PostType::LiveEventJoined, PostType::LiveEventFinished], 0, 50, 0),
            query(ME, &[PostType::LiveEventFinished], 2, 10, 0),
            query(ME, &[PostType::ExploreRecord, PostType::Unk03FE], 0, 50, 0),
        ]
    );
    assert_eq!(w.wall.dev_walls, [id(DEV)]);
    assert!(w.wall.items(List::Dev).is_empty());
    let feed: Vec<(u32, u32)> = w.wall.items(List::Feed).iter().map(|i| (i.post.get(), i.payload.kind())).collect();
    assert_eq!(feed, [(8, 8), (6, 0xB), (5, 0xB), (3, 8), (2, 3), (7, 0xB)]);
    assert_eq!(w.wall.items(List::Feed)[0].flag, 1, "STAT & 3");
    let listed: Vec<(u32, i32, i32)> = w.wall.listed.iter().map(|r| (r.post, r.bracket, r.earned)).collect();
    assert_eq!(listed, [(5, 1, 300), (6, 4, 70)]);
    let touched: Vec<u32> = w.sent::<TouchWallPost>().iter().map(|t| t.post.get()).collect();
    assert_eq!(touched, [5, 6]);
    assert_eq!((w.stat(BRACKET_STATS[1]), w.stat(BRACKET_STATS[0])), (1, 0));
    let offers: Vec<(u64, u64)> = w.friends.add.offers(&w.friends.lists).iter().map(|o| (o.player, o.via)).collect();
    assert_eq!(offers, [(42, ALICE)]);
    assert_eq!(w.friends.add.lookups_in_flight(), 1, "its name asked (0x82455880)");
    assert!(w.wall.in_flight());
    w.wall.poll(&mut w.online);
    assert!(w.wall.in_flight(), "the touches wait for their answers");
    w.wall.cancel(&mut w.online);
    assert!(!w.wall.in_flight());
}

#[test]
fn a_full_page_asks_the_next_one() {
    let mut w = World::new();
    w.friends.lists.file(FriendLists { friends: Vec::new(), pending: Vec::new() });
    w.online.answer::<GetDevWalls>(&DevWalls { walls: vec![id(DEV)] }, 0).expect("scripted");
    let ten = |sender: u64, from: u32| {
        page(
            (0..10)
                .map(|n| post(sender, from + n, n, WallContent::Unk03F6(GenericDrop { drop: DropKey(1), mode: 0 })))
                .collect(),
        )
    };
    let results = |from: u32| {
        page((0..10).map(|n| post(ME, from + n, n, WallContent::LiveEventFinished(finished(1, 9)))).collect())
    };
    for a in [ten(DEV, 100), results(200), page(vec![]), page(vec![]), page(vec![]), page(vec![])] {
        w.online.answer::<GetWallPosts>(&a, 0).expect("scripted");
    }
    let mut op = SyncOp::start(&mut w.wall);
    assert_eq!(w.run(&mut op), 0);
    let sent = w.sent::<GetWallPosts>();
    let asked: Vec<(u64, u32, u32)> = sent.iter().map(|q| (q.wall.get(), q.unk_stat, q.page)).collect();
    assert_eq!(asked, [(DEV, 0, 0), (ME, 0, 0), (ME, 2, 0), (ME, 0, 0), (DEV, 0, 1), (ME, 0, 1)]);
    assert_eq!(sent[5].types, [PostType::LiveEventJoined, PostType::LiveEventFinished]);
    assert_eq!(w.wall.listed.len(), 10);
}

#[test]
fn the_sync_ends_on_the_handlers_errors_and_counts_the_others_down() {
    let refused = OnlineError::Refused(ErrorAnswer::new(Refusal::Forbidden, ""));
    let mut w = World::new();
    w.online.fail(GetDevWalls::PATH, refused, 0);
    let mut op = SyncOp::start(&mut w.wall);
    assert_eq!(w.run(&mut op), ssx_ridernet_proto::error::ERR_SYSTEM);
    assert!(w.sent::<GetWallPosts>().is_empty());

    let mut w = World::new();
    w.own = None;
    w.online.answer::<GetDevWalls>(&DevWalls { walls: vec![id(DEV)] }, 0).expect("scripted");
    let mut op = SyncOp::start(&mut w.wall);
    assert_eq!(w.update(&mut op), None, "the developer walls asked");
    assert_eq!(op.state(), State::DevWalls);
    assert_eq!(w.run(&mut op), ERR_AUTHENTICATION_REQUIRED, "an end, not a wait");
    assert_eq!(op.state(), State::End);
    assert!(w.sent::<GetWallPosts>().is_empty(), "no wall asked");
    assert!(w.wall.dev_walls.is_empty(), "the answer's walls not taken");
    assert_eq!(w.online.in_flight(), 0);

    let mut w = World::new();
    w.online.answer::<GetDevWalls>(&DevWalls { walls: vec![] }, 0).expect("scripted");
    w.online.fail(GetWallPosts::PATH, OnlineError::TimedOut, 0);
    let mut op = SyncOp::start(&mut w.wall);
    assert_eq!(w.run(&mut op), ssx_ridernet_proto::error::ERR_TIMEOUT);
    assert_eq!(w.online.in_flight(), 0, "the pages left forgotten at the end");

    let mut w = World::new();
    w.friends.lists.file(FriendLists { friends: Vec::new(), pending: Vec::new() });
    w.online.answer::<GetDevWalls>(&DevWalls { walls: vec![] }, 0).expect("scripted");
    let wrong = page(vec![post(ME, 1, 1, WallContent::LikeIt(GenericDrop { drop: DropKey(DROP), mode: 0 }))]);
    for a in [wrong, page(vec![]), page(vec![])] {
        w.online.answer::<GetWallPosts>(&a, 0).expect("scripted");
    }
    let mut op = SyncOp::start(&mut w.wall);
    assert_eq!(w.run(&mut op), 0);
    assert!(w.wall.items(List::Feed).is_empty());
    assert!(op.notes.iter().any(|n| n.contains("0x40010000")));

    let mut w = World::new();
    w.online.answer::<GetDevWalls>(&DevWalls { walls: vec![] }, 0).expect("scripted");
    w.online.fail(GetWallPosts::PATH, OnlineError::Offline, 0);
    let mut op = SyncOp::start(&mut w.wall);
    assert_eq!(w.run(&mut op), SDK_ERR_NOT_CONNECTED);
}

#[test]
fn the_reader_makes_an_item_only_where_its_handler_does() {
    let mut w = World::new();
    let mut text = post(ME, 1, 1, WallContent::Unk03FE);
    text.title = "t".into();
    let mut untitled = text.clone();
    untitled.title.clear();
    let mut done = text.clone();
    done.body = "b".into();
    let stranger = post(555, 2, 2, WallContent::ExploreRecord(record(DROP, 1, &[])));
    let own = post(ME, 3, 3, WallContent::ExploreRecord(record(DROP, 1, &[])));
    let joined = ssx_ridernet_proto::wall::LiveEventJoined {
        drop: DropKey(DROP),
        event: EventId::new(7).expect("an event"),
        unk_bscr: None,
        unk_expr: 0,
        unk_efee: 0,
        unk_sprt: 0,
    };
    let posts = [text, untitled, done.clone(), stranger, own, post(ALICE, 4, 4, WallContent::LiveEventJoined(joined))];
    let mut r = Reader {
        online: &mut w.online,
        own: w.own,
        drops: &drops,
        profile: &mut w.profile,
        friends: &mut w.friends,
        boards: &mut w.boards,
        timed: &timed,
        events: &mut w.events,
        store: Store { inventory: &mut w.inventory, career: &w.career, now_ms: 0 },
        now: NOW,
    };
    w.wall.read(&mut r, &posts, List::Feed);
    let items = w.wall.items(List::Feed);
    assert_eq!(items.len(), 2);
    let event = EventId::new(7).expect("an event");
    assert_eq!(items[0].payload, Payload::LiveEventJoined { event, unk_sprt: 0 });
    assert_eq!(items[1].payload, Payload::Text { body: "b".into() });
    let entry = w.events.get(event).expect("made by 0x82416C98");
    assert_eq!((entry.friends.get(&id(ALICE)).copied(), entry.friends_competing), (Some(u32::MAX), 1));
    let history = [post(ME, 9, 9, WallContent::LiveEventFinished(finished(5, 0))), done];
    w.wall.read_history(&history, List::Feed);
    assert_eq!(w.wall.items(List::Feed)[0].post.get(), 9);
    assert!(w.wall.listed.is_empty() && !w.wall.in_flight());
}

#[test]
fn the_reader_puts_a_friend_s_record_on_the_board_and_deletes_an_unk_03ff() {
    let mut w = World::new();
    let group = StatGroup { columns: ["score", "ghostid"].iter().map(|n| StatColumn { name: (*n).into() }).collect() };
    let rows = vec![EntityStats { entity: id(ALICE), values: vec!["10".into(), "-1".into()] }];
    assert_eq!(w.boards.keep(DropKey(DROP), &Columns::new(&group), &BoardValues { rows }), Ok(true));
    let worse = post(ALICE, 1, 100, WallContent::ExploreRecord(record(DROP, 9, &[])));
    let better = post(ALICE, 2, 200, WallContent::ExploreRecord(record(DROP, 11, &[])));
    let mut deleted = post(BOB, 3, 300, WallContent::Unk03FF(GenericDrop { drop: DropKey(DROP), mode: 2 }));
    deleted.title = "a title".into();
    let foreign = post(BOB, 4, 400, WallContent::Unk03FF(GenericDrop { drop: DropKey(0x99), mode: 0 }));
    let mut r = Reader {
        online: &mut w.online,
        own: w.own,
        drops: &drops,
        profile: &mut w.profile,
        friends: &mut w.friends,
        boards: &mut w.boards,
        timed: &timed,
        events: &mut w.events,
        store: Store { inventory: &mut w.inventory, career: &w.career, now_ms: 0 },
        now: NOW,
    };
    w.wall.read(&mut r, &[worse, better, deleted, foreign], List::Dev);
    let entry = w.boards.entry(DropKey(DROP), ALICE).copied();
    assert_eq!(entry, Some(Entry { entity: ALICE, value: 11, modified: 200, wall: 0, ghost: -1 }));
    assert!(w.wall.take_globe_repost() && !w.wall.take_globe_repost());
    let kinds: Vec<(u32, u32)> = w.wall.items(List::Dev).iter().map(|i| (i.post.get(), i.payload.kind())).collect();
    assert_eq!(kinds, [(3, 5), (2, 8), (1, 8)], "newest first");
    let payload = Payload::Unk03FF { drop: DropKey(DROP), mode: 2, title: "a title".into(), body: String::new() };
    assert_eq!(w.wall.items(List::Dev)[0].payload, payload);
    let posts: Vec<u32> = w.sent::<DeleteWallPosts>().iter().map(|r| r.post.get()).collect();
    assert_eq!(posts, [3, 4], "0x82452F18 before the drop's test");
    assert!(w.wall.in_flight());
    w.wall.cancel(&mut w.online);
    assert!(!w.wall.in_flight());
}

#[test]
fn the_favourite_posts_a_drop_of_the_game() {
    let mut w = World::new();
    let live = EventCache::default();
    let mut e: Event = event(DROP, 0x77, 0, 0);
    let handle = |e: &Event| DropHandle { collection: DROP, run_time: false, word: e.drop };
    let like = |w: &mut World, h: &DropHandle, t| w.wall.like_it(&mut w.online, &w.friends, DropKey(DROP), h, t, &live);
    assert!(like(&mut w, &handle(&e), e.drop_type));
    let looked_up = |a, b| UserDataResponse { users: vec![user(ALICE, "alice", a), user(BOB, "bob", b)] };
    w.friends.users.answered(&looked_up(3, 1), std::time::Instant::now());
    e.drop_type = DropType::Campaign;
    assert!(like(&mut w, &handle(&e), e.drop_type));
    e.drop_type = DropType::Explore;
    e.drop = 0;
    assert!(!like(&mut w, &handle(&e), e.drop_type));
    assert!(!like(&mut w, &DropHandle::default(), DropType::None));
    w.friends.users.answered(&looked_up(3, 3), std::time::Instant::now());
    e.drop = 0x77;
    assert!(like(&mut w, &handle(&e), e.drop_type));
    let quick = DropHandle { collection: DROP, run_time: false, word: 0x88 };
    assert!(like(&mut w, &quick, DropType::None));
    let sent: Vec<(OutgoingPost, Vec<u64>)> =
        w.sent::<PostToWall>().into_iter().map(|r| (r.post, r.targets.iter().map(|t| t.get()).collect())).collect();
    let post = |mode| OutgoingPost::LikeIt(GenericDrop { drop: DropKey(DROP), mode });
    let both = vec![ALICE, BOB];
    assert_eq!(sent, [(post(0), vec![]), (post(1), vec![ALICE]), (post(0), both.clone()), (post(u32::MAX), both)]);
    assert!(w.wall.in_flight());
}

#[test]
fn the_favourite_of_a_generated_drop_posts_its_live_event() {
    let mut w = World::new();
    let mut live = EventCache::default();
    let mut entry = crate::game::liveevents::cache::Entry::new(EventId::new(15).expect("an event"));
    entry.drop = DropHandle { collection: DROP, run_time: true, word: 0x77 };
    live.entries.push(entry);
    let handle = DropHandle { collection: DROP, run_time: true, word: 0x77 };
    let other = DropHandle { collection: DROP + 1, ..handle };
    let mut like = |live: &EventCache, h: &DropHandle| {
        w.wall.like_it(&mut w.online, &w.friends, DropKey(DROP), h, DropType::Custom, live)
    };
    assert!(!like(&live, &handle), "no public answer yet");
    live.answered = true;
    assert!(!like(&live, &other), "no entry of that drop");
    assert!(like(&live, &handle));
    let sent: Vec<OutgoingPost> = w.sent::<PostToWall>().into_iter().map(|r| r.post).collect();
    assert_eq!(sent, [OutgoingPost::LikeIt(GenericDrop { drop: DropKey(15), mode: 3 })]);
}

#[test]
fn the_hub_leaving_state_6_empties_the_three_lists() {
    let mut wall = Wall::default();
    for list in [List::Feed, List::Dev, List::Geotags] {
        wall.insert(list, item(5, 1));
        wall.insert(list, item(9, 2));
    }
    let lens = |w: &Wall| [List::Feed, List::Dev, List::Geotags].map(|l| w.items(l).len());
    for status in [6, 7, i32::MAX] {
        wall.state_changed(status);
        assert_eq!(lens(&wall), [2, 2, 2], "{status}: logged in");
    }
    wall.clear_lists();
    assert_eq!(lens(&wall), [0, 0, 2], "the sync's start keeps the geotags (0x82451DD8)");
    wall.insert(List::Feed, item(5, 1));
    wall.state_changed(5);
    assert_eq!(lens(&wall), [0, 0, 0], "below 6: all three");
    for status in [0, -1, i32::MIN] {
        wall.insert(List::Geotags, item(5, 1));
        wall.state_changed(status);
        assert_eq!(lens(&wall), [0, 0, 0], "{status}: signed");
    }
}

fn equipment(ewid: Option<u32>, kind: u8) -> WallContent {
    WallContent::EquipmentUpdate(ssx_ridernet_proto::wall::EquipmentUpdate {
        unk_ewid: ewid,
        unk_type: kind,
        unk_grtp: 3,
        unk_stat: Vec::new(),
        unk_name: ssx_ridernet_proto::wall::NameInfo { unk_name: 0, unk_desc: 0, unk_stat: 0, unk_equp: 0 },
        unk_fein: ssx_ridernet_proto::wall::FeInfo { unk_cost: 100, unk_lvl: 1, unk_rare: 0 },
        unk_lock: 0,
        unk_dky1: 0,
        unk_dky2: 0,
        unk_etim: 0,
    })
}

#[test]
fn the_reader_grants_a_developer_wall_s_equipment_update() {
    let mut w = World::new();
    let posts = [
        post(ME, 1, 1, equipment(Some(0x51), 2)),
        post(DEV, 2, 2, equipment(Some(0x52), 2)),
        post(DEV, 3, 3, equipment(Some(0x53), 9)),
    ];
    let mut r = Reader {
        online: &mut w.online,
        own: w.own,
        drops: &drops,
        profile: &mut w.profile,
        friends: &mut w.friends,
        boards: &mut w.boards,
        timed: &timed,
        events: &mut w.events,
        store: Store { inventory: &mut w.inventory, career: &w.career, now_ms: 4_000 },
        now: NOW,
    };
    w.wall.read(&mut r, &posts, List::Dev);
    assert!(w.wall.items(List::Dev).is_empty() && w.wall.equipment_updates.is_empty());
    let inv = w.inventory.as_ref().expect("made at the grant");
    let first = ssx_assets::career::store::FIRST_STOCK_ID;
    let item = inv.store.find(2, first).expect("granted");
    assert_eq!((item.wall_id, item.special, item.duration_ms, item.expires_ms), (0x52, true, 10, 4_010));
    assert_eq!(inv.store.offered[2], [first]);
    assert!(w.wall.notes.iter().any(|n| n.contains("no stock item (Kind(9))")), "{:?}", w.wall.notes);
    let mut w = World::new();
    let row =
        |equip_id, wall_id| ssx_assets::career::profile::GeneratedItem { equip_id, wall_id, ..Default::default() };
    w.profile.generated.insert(5, row(5, 0x52));
    w.profile.generated.insert(6, row(6, -1));
    let posts = [post(DEV, 2, 2, equipment(Some(0x52), 2)), post(DEV, 4, 4, equipment(None, 2))];
    let mut r = Reader {
        online: &mut w.online,
        own: w.own,
        drops: &drops,
        profile: &mut w.profile,
        friends: &mut w.friends,
        boards: &mut w.boards,
        timed: &timed,
        events: &mut w.events,
        store: Store { inventory: &mut w.inventory, career: &w.career, now_ms: 0 },
        now: NOW,
    };
    w.wall.read(&mut r, &posts, List::Dev);
    assert!(w.inventory.is_none(), "nothing granted, nothing made");
    let mut r = Reader {
        online: &mut w.online,
        own: w.own,
        drops: &drops,
        profile: &mut w.profile,
        friends: &mut w.friends,
        boards: &mut w.boards,
        timed: &timed,
        events: &mut w.events,
        store: Store { inventory: &mut w.inventory, career: &w.career, now_ms: 0 },
        now: NOW,
    };
    w.wall.read(&mut r, &[post(ALICE, 5, 5, equipment(Some(0x55), 2))], List::Feed);
    assert_eq!(w.wall.equipment_updates.iter().map(|s| s.sender.get()).collect::<Vec<_>>(), [ALICE]);
    assert!(w.inventory.is_none() && w.wall.items(List::Feed).is_empty());
}

#[test]
fn a_bought_item_s_update_posts_its_words_and_the_grant_reads_them_back() {
    use ssx_assets::career::store::StoreItem;
    use ssx_ridernet_proto::wall::{EquipmentStat, EquipmentUpdate, FeInfo, NameInfo};

    use super::equipment::{grant, update_of};
    let mut w = World::new();
    let item = StoreItem {
        id: 1_000_004,
        kind: 2,
        slot: 3,
        level: 4,
        rarity: 5,
        charlock: 0x77,
        descriptions: [8, 9],
        cost: 4_500,
        stats: [(1, 20), (-1, 0), (6, 3), (-1, 0), (-1, 0), (-1, 0)],
        name_format: [10, 11, 12, -13],
        special: true,
        wall_id: 1_766_400_000,
        duration_ms: 600_000,
        expires_ms: 601_000,
        ..StoreItem::default()
    };
    let want = EquipmentUpdate {
        unk_ewid: Some(1_766_400_000),
        unk_type: 2,
        unk_grtp: 3,
        unk_stat: vec![EquipmentStat { unk_type: 1, unk_valu: 20 }, EquipmentStat { unk_type: 6, unk_valu: 3 }],
        unk_name: NameInfo { unk_name: 10, unk_desc: 11, unk_stat: 12, unk_equp: -13 },
        unk_fein: FeInfo { unk_cost: 4_500, unk_lvl: 4, unk_rare: 5 },
        unk_lock: 0x77,
        unk_dky1: 8,
        unk_dky2: 9,
        unk_etim: 0,
    };
    assert_eq!(update_of(&item), Some(want.clone()));
    let back = grant(&want, NOW, 0).expect("no time limit");
    let stats = [(1, 20), (6, 3), (-1, 0), (-1, 0), (-1, 0), (-1, 0)];
    let kept = |i: &StoreItem| (i.kind, i.slot, i.level, i.rarity, i.charlock, i.descriptions, i.cost, i.name_format);
    assert_eq!((kept(&back), back.stats, back.wall_id), (kept(&item), stats, item.wall_id));
    assert!(w.wall.equipment_update(&mut w.online, &w.friends, &item));
    for wall_id in [0, -1, i64::from(u32::MAX)] {
        assert!(!w.wall.equipment_update(&mut w.online, &w.friends, &StoreItem { wall_id, ..item.clone() }));
    }
    let sent: Vec<(OutgoingPost, usize)> =
        w.sent::<PostToWall>().into_iter().map(|r| (r.post, r.targets.len())).collect();
    assert_eq!(sent, [(OutgoingPost::EquipmentUpdate(want), 0)], "the friends online: none before the lookup");
    assert!(w.wall.in_flight());
}

fn costing(ewid: u32, cost: u32) -> WallContent {
    let WallContent::EquipmentUpdate(mut u) = equipment(Some(ewid), 1) else { unreachable!("an equipment update") };
    u.unk_fein.unk_cost = cost;
    WallContent::EquipmentUpdate(u)
}

fn dev_read(w: &mut World, posts: &[WallPost]) -> Vec<String> {
    let mut r = Reader {
        online: &mut w.online,
        own: w.own,
        drops: &drops,
        profile: &mut w.profile,
        friends: &mut w.friends,
        boards: &mut w.boards,
        timed: &timed,
        events: &mut w.events,
        store: Store { inventory: &mut w.inventory, career: &w.career, now_ms: 0 },
        now: NOW,
    };
    w.wall.read(&mut r, posts, List::Dev);
    std::mem::take(&mut w.wall.notes)
}

#[test]
fn a_developer_wall_is_asked_for_at_most_its_pages() {
    use super::sync::{FULL_PAGE, MAX_DEV_PAGES};
    use ssx_assets::career::store::granted::MAX_GRANTED_STOCK;
    use ssx_ridernet_proto::activityfeed::MAX_DEV_WALLS;
    assert_eq!(MAX_GRANTED_STOCK, MAX_DEV_WALLS * MAX_DEV_PAGES as usize * FULL_PAGE);
    let mut w = World::new();
    w.friends.lists.file(FriendLists { friends: Vec::new(), pending: Vec::new() });
    w.online.answer::<GetDevWalls>(&DevWalls { walls: vec![id(DEV)] }, 0).expect("scripted");
    let full = |p: u32| {
        let drop = WallContent::Unk03F6(GenericDrop { drop: DropKey(1), mode: 0 });
        page((0..10).map(|n| post(DEV, 1 + p * 10 + n, n, drop.clone())).collect())
    };
    w.online.answer::<GetWallPosts>(&full(0), 0).expect("scripted");
    for _ in 0..3 {
        w.online.answer::<GetWallPosts>(&page(vec![]), 0).expect("scripted");
    }
    for p in 1..100 {
        w.online.answer::<GetWallPosts>(&full(p), 0).expect("scripted");
    }
    let mut op = SyncOp::start(&mut w.wall);
    let ended = (0..300).find_map(|_| w.update(&mut op));
    assert_eq!(ended, Some(0));
    let pages: Vec<u32> = w.sent::<GetWallPosts>().iter().filter(|q| q.wall == id(DEV)).map(|q| q.page).collect();
    assert_eq!(pages, (0..MAX_DEV_PAGES).collect::<Vec<_>>());
    assert!(op.notes.iter().any(|n| n.contains("page 21 of developer wall 900")), "{:?}", op.notes);
}

#[test]
fn a_developer_page_with_a_cost_past_an_int_is_refused() {
    let sync = |w: &mut World, answer: Vec<u8>| {
        w.friends.lists.file(FriendLists { friends: Vec::new(), pending: Vec::new() });
        w.online.answer::<GetDevWalls>(&DevWalls { walls: vec![id(DEV)] }, 0).expect("scripted");
        w.online.answer_bytes(GetWallPosts::PATH, answer, 0);
        for _ in 0..3 {
            w.online.answer::<GetWallPosts>(&page(vec![]), 0).expect("scripted");
        }
        let mut op = SyncOp::start(&mut w.wall);
        assert_eq!(w.run(&mut op), 0);
        op.notes
    };
    for cost in [0x8000_0000, 0xC000_0000, u32::MAX] {
        let mut w = World::new();
        let hostile = page(vec![post(DEV, 1, 1, costing(0x11, cost)), post(DEV, 2, 2, costing(0x12, 0x7FFF_FFFF))]);
        let notes = sync(&mut w, serde_json::to_vec(&hostile).expect("writes"));
        assert!(w.inventory.is_none(), "{cost:#x}: nothing granted");
        assert!(notes.iter().any(|n| n.contains("page 0 of wall 900: 0x40010000")), "{cost:#x}: {notes:?}");
    }
    let mut w = World::new();
    let honest = page(vec![post(DEV, 2, 2, costing(0x12, 0x7FFF_FFFF))]);
    sync(&mut w, serde_json::to_vec(&honest).expect("writes"));
    let inv = w.inventory.as_ref().expect("granted");
    let costs: Vec<i64> = inv.store.stock[1].iter().map(|i| i.cost).collect();
    assert_eq!(costs, [0x7FFF_FFFF]);
}

#[test]
fn every_read_grants_again_until_the_stock_s_bound() {
    use ssx_assets::career::store::granted::MAX_GRANTED_STOCK;
    let mut w = World::new();
    let one: Vec<WallPost> = (0..10).map(|i| post(DEV, 100 + i, 1, costing(1_000 + i, 500))).collect();
    for _ in 0..100 {
        dev_read(&mut w, &one);
    }
    let stock = |w: &World| w.inventory.as_ref().map_or(0, |i| i.store.stock.iter().map(Vec::len).sum::<usize>());
    let copies =
        |w: &World| w.inventory.as_ref().map_or(0, |i| i.store.stock[1].iter().filter(|i| i.wall_id == 1_000).count());
    assert_eq!((stock(&w), copies(&w)), (1_000, 100), "a copy per read");
    let mut last = Vec::new();
    for p in 0..1_000u32 {
        let posts: Vec<WallPost> =
            (0..10).map(|i| post(DEV, 1 + p * 10 + i, 1, costing(2_000 + p * 10 + i, 1))).collect();
        last = dev_read(&mut w, &posts);
    }
    assert_eq!(stock(&w), MAX_GRANTED_STOCK);
    assert!(last.iter().all(|n| n.contains("no stock item (Full)")), "{last:?}");
}
