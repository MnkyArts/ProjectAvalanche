use std::time::Instant;

use ssx_assets::career::{CareerDb, DropType};
use ssx_formats::attrib::fnv1;
use ssx_physics::Vec3;
use ssx_physics::session::geotags::placing::Request;
use ssx_ridernet_proto::activityfeed::{OutgoingPost, PostRequest, PostToWall};
use ssx_ridernet_proto::association::{FriendLists, ListMember};
use ssx_ridernet_proto::geocache::{GeoCacheGroup, GeoCacheType, SetGeoCacheData};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::useridentification::{UserDataEntry, UserDataResponse};
use ssx_ridernet_proto::wall::GenericDrop;
use ssx_ridernet_proto::{AccountName, ConnectionState, DropKey, Empty, Endpoint, EntityId, OnlineError};

use super::globe_count_tests::Net;
use super::tests::config;
use super::*;
use crate::game::fe::FrontEnd;
use crate::game::liveevents::cache::EventCache;
use crate::game::loc::{Language, Localization};
use crate::game::ridernet::NoRiderNet;

const ALICE: u64 = 11;
const BOB: u64 = 12;
const EXPLORE: u32 = 0x51;
const TOUR: u32 = 0x52;
const TEMPLATE: u32 = 0x53;
const UNTYPED: u32 = 0x54;
const NO_GE_DROP: u32 = 0x55;
const NO_RECORD: u32 = 0x56;
const GE_DROP: u32 = 0x77;
const TRACK: &str = "alps0101";
const BONUS: u32 = 2_000;

fn member(id: u64, name: &str) -> ListMember {
    ListMember { entity: EntityId::new(id).expect("an id"), name: AccountName::try_from(name.to_owned()).expect("n") }
}

fn user(id: u64, name: &str, flags: u32) -> UserDataEntry {
    UserDataEntry {
        entity: EntityId::new(id).expect("an id"),
        name: AccountName::try_from(name.to_owned()).expect("n"),
        flags,
        data: Default::default(),
    }
}

struct World {
    fe: FrontEnd,
    net: Net,
    g: GeoCache,
    values: UiValues,
    loc: Localization,
}

impl World {
    fn new(friends: Vec<ListMember>) -> Self {
        let event = |key, drop, drop_type| {
            let mut e = crate::game::fe::globe::event_record(0, drop_type, 0);
            (e.key, e.drop) = (key, drop);
            e
        };
        let events = vec![
            event(EXPLORE, GE_DROP, DropType::Explore),
            event(TOUR, GE_DROP, DropType::Campaign),
            event(TEMPLATE, GE_DROP, DropType::Custom),
            event(UNTYPED, GE_DROP, DropType::None),
            event(NO_GE_DROP, 0, DropType::Explore),
        ];
        let mut fe = FrontEnd::without_data(CareerDb { events, ..Default::default() });
        fe.hub_status = crate::game::signin::LOGGED_IN;
        fe.profile.stats.writeable = true;
        fe.friends.lists.file(FriendLists { friends, pending: Vec::new() });
        fe.friends.names.rebuild(&fe.friends.lists);
        let looked_up = UserDataResponse { users: vec![user(ALICE, "alice", 3), user(BOB, "bob", 1)] };
        fe.friends.users.answered(&looked_up, Instant::now());
        let mut net = Net { online: Scripted::new(), inner: NoRiderNet::default() };
        net.online.set_state(ConnectionState::Online);
        let mut g = GeoCache::new(15);
        g.config = Some(Config::accept(config(), 15).expect("kept"));
        g.dirty = false;
        World { fe, net, g, values: UiValues::new(), loc: Localization::empty(Language::English) }
    }

    fn with_friends() -> Self {
        World::new(vec![member(ALICE, "alice"), member(BOB, "bob")])
    }

    fn load(&mut self, drop: u32) {
        self.fe.geocache_calls.push(Call::DropLoad { drop, track: TRACK.into() });
        glue::calls(&mut self.g, &mut self.fe, &mut self.net, &mut self.values, &EventCache::default());
    }

    fn place(&mut self, answer: Option<Empty>) {
        match answer {
            Some(a) => self.net.online.answer::<SetGeoCacheData>(&a, 0).expect("scripted"),
            None => self.net.online.fail(SetGeoCacheData::PATH, OnlineError::TimedOut, 0),
        }
        let flags = (0..5).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
        let request = Request { sponsored: false, option_1: 3, option_2: 0, flags, item: 0x1234 };
        let p = &mut Parts {
            online: &mut self.net.online,
            values: &mut self.values,
            profile: &mut self.fe.profile,
            connected: true,
        };
        assert!(self.g.place(p, &request), "sent");
    }

    fn frame(&mut self) {
        let events = EventCache::default();
        glue::frame(&mut self.g, Some(&mut self.fe), &mut self.net, &mut self.values, &mut self.loc, 0.04, &events);
    }

    fn posts(&self, from: usize) -> Vec<(OutgoingPost, Vec<u64>)> {
        let online = &self.net.online;
        let sent = (from..online.sent().len()).filter_map(|i| online.sent_request::<PostToWall>(i));
        sent.map(|r| r.expect("reads"))
            .map(|r: PostRequest| (r.post, r.targets.iter().map(|t| t.get()).collect()))
            .collect()
    }

    fn stat(&self, name: &str) -> u32 {
        self.fe.profile.stats.records.get(&fnv1(name.as_bytes())).map_or(0, |r| r.value)
    }

    fn placed_notices(&self) -> usize {
        self.fe.notifications.queued().iter().filter(|r| r.head.kind == glue::KIND_GEOTAG_PLACED).count()
    }
}

fn geotag_placed(drop: u32, mode: u32) -> OutgoingPost {
    OutgoingPost::GeotagPlaced(GenericDrop { drop: DropKey(drop), mode })
}

#[test]
fn the_answer_posts_the_drop_to_the_friends_online_and_notifies() {
    let mut w = World::with_friends();
    w.load(EXPLORE);
    let credits = w.fe.profile.credits();
    w.place(Some(Empty {}));
    let before = w.net.online.sent().len();
    assert_eq!((w.posts(0), w.placed_notices()), (vec![], 0), "nothing before the answer");
    w.frame();
    assert_eq!(w.posts(before), [(geotag_placed(EXPLORE, 0), vec![ALICE])]);
    assert_eq!(w.placed_notices(), 1, "the notification of the same answer");
    assert!(w.fe.feed.in_flight(), "polled and dropped as the wall's other posts");
    assert_eq!(w.fe.profile.credits(), credits + i64::from(BONUS));
    let after = w.net.online.sent().len();
    w.frame();
    assert_eq!((w.posts(after), w.placed_notices()), (vec![], 1));
}

#[test]
fn every_drop_type_posts_its_value() {
    let mut w = World::with_friends();
    let mut posted = Vec::new();
    for drop in [TOUR, TEMPLATE, UNTYPED] {
        w.load(drop);
        w.place(Some(Empty {}));
        let before = w.net.online.sent().len();
        w.frame();
        posted.extend(w.posts(before).into_iter().map(|(post, _)| post));
    }
    assert_eq!(posted, [geotag_placed(TOUR, 1), geotag_placed(TEMPLATE, 3), geotag_placed(UNTYPED, u32::MAX)]);
    assert_eq!(w.placed_notices(), 3);
}

#[test]
fn a_drop_that_does_not_hold_posts_nothing_and_notifies_nothing() {
    let mut w = World::with_friends();
    for drop in [NO_GE_DROP, NO_RECORD] {
        w.load(drop);
        let credits = w.fe.profile.credits();
        let placed = w.stat(STAT_NUM_PLACED);
        w.place(Some(Empty {}));
        w.frame();
        assert_eq!(w.fe.profile.credits(), credits + i64::from(BONUS));
        assert_eq!(w.stat(STAT_NUM_PLACED), placed + 1);
    }
    assert_eq!((w.posts(0), w.placed_notices()), (vec![], 0));
    assert!(w.fe.log.iter().any(|l| l.contains("no drop of the game")), "{:?}", w.fe.log);
}

#[test]
fn an_error_or_a_tombstone_answer_gives_nothing() {
    let mut w = World::with_friends();
    w.load(EXPLORE);
    w.place(None);
    w.frame();
    assert_eq!((w.posts(0), w.placed_notices()), (vec![], 0), "the error");
    w.net.online.answer::<SetGeoCacheData>(&Empty {}, 0).expect("scripted");
    let flag = ssx_ridernet_proto::geocache::Flag { x: 0.0, y: 0.0, z: 0.0 };
    let group = GeoCacheGroup {
        kind: GeoCacheType::Tombstone,
        track_key: track_key(TRACK),
        drop_id: GE_DROP,
        option_1: 15,
        option_2: 0,
        flags: vec![flag],
        equipment: None,
    };
    let p =
        &mut Parts { online: &mut w.net.online, values: &mut w.values, profile: &mut w.fe.profile, connected: true };
    assert!(w.g.send_group(p, group));
    w.frame();
    assert_eq!((w.posts(0), w.placed_notices()), (vec![], 0), "the tombstone");
    w.place(Some(Empty {}));
    w.frame();
    assert_eq!((w.posts(0).len(), w.placed_notices()), (1, 1));
}

#[test]
fn a_post_that_cannot_be_sent_still_notifies() {
    let mut w = World::new(vec![member(ALICE, "alice"), member(ALICE, "alice")]);
    w.load(EXPLORE);
    w.place(Some(Empty {}));
    w.frame();
    assert_eq!((w.posts(0), w.placed_notices()), (vec![], 1));
    assert!(w.fe.feed.notes.iter().any(|n| n.contains("placement on 0x00000051 not posted")), "{:?}", w.fe.feed.notes);
    assert!(!w.fe.feed.in_flight());
}
