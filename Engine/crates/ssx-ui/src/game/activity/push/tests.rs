use ssx_assets::career::CareerDb;
use ssx_assets::career::profile::Profile;
use ssx_ridernet_proto::activityfeed::{PostId, WallContent, WallPost};
use ssx_ridernet_proto::association::{FriendLists, ListMember};
use ssx_ridernet_proto::liveevents::{EventId, ScoreId};
use ssx_ridernet_proto::notifications::Notification;
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::wall::{GenericDrop, LiveEventFinished};
use ssx_ridernet_proto::{AccountName, DropKey, EntityId};

use super::{Parts, ServerActivity};
use crate::game::activity::tests::{event, ge_drop};
use crate::game::activity::wall::{List, Payload, Wall};
use crate::game::activity::{Counters, ui};
use crate::game::fe::notify::{Data, GENERIC_ICON, GEOTAG_ICON, Notifications as Queue};
use crate::game::friends::Friends;
use crate::game::liveevents::cache::EventCache;
use crate::game::loc::{Language, Localization};
use crate::game::notifications::Notifications;
use crate::game::records::board::Boards;
use crate::game::values::UiValues;

pub(super) const FRIEND: u64 = 200;
pub(super) const STRANGER: u64 = 300;
pub(super) const ME: u64 = 100;
pub(super) const DROP: u32 = 0x51;

pub(super) struct World {
    pub lane: Notifications,
    pub functor: ServerActivity,
    pub values: UiValues,
    pub counters: Counters,
    pub profile: Profile,
    pub queue: Queue,
    pub wall: Wall,
    pub loc: Localization,
    pub career: CareerDb,
    pub friends: Friends,
    pub online: Scripted,
    pub boards: Boards,
    pub events: EventCache,
    pub store_now_ms: i64,
    pub now: u32,
    pub threshold: u32,
}

impl World {
    pub fn new() -> Self {
        let lane = Notifications::default();
        let functor = ServerActivity::subscribe(&lane);
        let mut profile = Profile::new();
        profile.stats.writeable = true;
        let mut loc = Localization::empty(Language::English);
        for (key, text) in [
            ("TXT_LIKEIT_NOTIFICATION_BODY", "%1s likes %2s"),
            ("TXT_GEOCACHEPLACED_NOTIFICATION_BODY", "%1s hid a GEOTAG on %2s"),
            ("TXT_RACE_EVENT_END_NOTIFICATION_TITLE", "Race over: %1s"),
            ("TXT_NM_DRP_TEST", "Test Peak"),
        ] {
            loc.add_port_string(key, text).expect("a test string");
        }
        let mut career = CareerDb::default();
        career.drops.push(ge_drop(0x77, "TXT_NM_DRP_TEST"));
        career.events.push(event(DROP, 0x77, 6, 0));
        let mut friends = Friends::default();
        let name = AccountName::try_from("alice".to_owned()).expect("a name");
        let entity = EntityId::new(FRIEND).expect("an id");
        friends.lists.file(FriendLists { friends: vec![ListMember { entity, name }], pending: Vec::new() });
        friends.names.rebuild(&friends.lists);
        let mut values = UiValues::new();
        values.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, 1);
        World {
            lane,
            functor,
            values,
            counters: Counters::default(),
            profile,
            queue: Queue::default(),
            wall: Wall::default(),
            loc,
            career,
            friends,
            online: Scripted::new(),
            boards: Boards::default(),
            events: EventCache::default(),
            store_now_ms: 0,
            now: 50_000,
            threshold: super::PASS_THRESHOLD,
        }
    }

    pub fn push(&mut self, post: WallPost, pass: bool) -> Vec<String> {
        assert!(self.lane.dispatch(Notification::ServerActivity(post)));
        self.functor.take(&mut Parts {
            values: &mut self.values,
            counters: &mut self.counters,
            profile: &mut self.profile,
            pass,
            queue: &mut self.queue,
            wall: &mut self.wall,
            loc: &mut self.loc,
            career: &self.career,
            friends: &mut self.friends,
            online: &mut self.online,
            boards: &mut self.boards,
            events: &mut self.events,
            store_now_ms: self.store_now_ms,
            now: self.now,
            pass_threshold: self.threshold,
        })
    }
}

pub(super) fn post(sender: u64, name: Option<&str>, mgid: u32, content: WallContent) -> WallPost {
    WallPost {
        sender: EntityId::new(sender).expect("an id"),
        name: name.map(|n| AccountName::try_from(n.to_owned()).expect("a name")),
        post: PostId::new(mgid).expect("a post"),
        time: 1_000 + mgid,
        title: String::new(),
        body: String::new(),
        unk_stat: 6 & 3,
        content,
    }
}

fn finished(drop: u32, score: ScoreId, earned: u32, bracket: u32) -> LiveEventFinished {
    LiveEventFinished { drop: DropKey(drop), event: EventId::new(9).expect("an event"), score, earned, bracket }
}

#[test]
fn a_pushed_result_is_paid_with_the_pass_and_queued_with_its_money_and_bracket() {
    let mut w = World::new();
    let start = w.profile.credits();
    let notes = w.push(post(4, None, 5, WallContent::LiveEventFinished(finished(DROP, ScoreId::Time, 250, 1))), false);
    assert_eq!(notes, ["ServerActivity 0x408: event 9 not paid (no pass)"]);
    assert_eq!(w.profile.credits(), start, "no pass: not paid");
    let r = w.queue.queued().back().cloned().expect("queued without the pass too");
    assert_eq!((r.head.kind, r.head.title.as_str()), (0xB, "Race over: Test Peak"));
    assert_eq!(
        (r.head.message.as_str(), r.head.icon.as_str()),
        ("TXT_EVENT_END_NOTIFICATION_BODY", "assets/results_Icons/GE_platinum.dds")
    );
    assert_eq!((r.bracket_text.as_str(), r.bracket, r.count), ("TXT_BRACKETNAME_1", 1, 0));
    assert_eq!(r.money, w.loc.currency32(250, true));
    assert_eq!((r.sender, r.post, r.time, r.stat), (4, 5, 1_005, 2));
    assert!(w.wall.items(List::Feed).is_empty(), "0x408's record goes to the queue only");
    let notes = w.push(post(4, None, 6, WallContent::LiveEventFinished(finished(0x99, ScoreId::Views, 250, 7))), true);
    assert_eq!(notes, ["ServerActivity 0x408: event 9 paid 250"]);
    assert_eq!((w.profile.credits(), w.counters.events, w.values.int(ui::EVENTS)), (start + 250, 250, 250));
    let r = w.queue.queued().back().cloned().expect("queued");
    assert_eq!(
        (r.head.title.as_str(), r.head.icon.as_str()),
        ("TXT_EVENT_END_NOTIFICATION_TITLE", "assets/results_Icons/GE_dnp.dds")
    );
    assert_eq!(
        (r.bracket_text.as_str(), r.unk_earnings_label.as_str()),
        ("TXT_BRACKETNAME_NONE", "TXT_FINAL_EARNINGS_NOTIFICATION")
    );
}

#[test]
fn a_like_names_its_poster_and_a_placed_geotag_too() {
    let mut w = World::new();
    let like = GenericDrop { drop: DropKey(DROP), mode: 0 };
    assert!(w.push(post(FRIEND, Some("Alice_W"), 7, WallContent::LikeIt(like)), false).is_empty());
    let r = w.queue.queued().back().cloned().expect("queued");
    assert_eq!((r.head.kind, r.head.message.as_str()), (3, "Alice_W likes Test Peak"));
    assert_eq!(r.head.icon, "img://gamerpic://1_alice_1.dds");
    assert_eq!(r.data, Data::Drop { drop: DROP, mode: 0 });
    let feed = w.wall.items(List::Feed);
    assert_eq!((feed.len(), feed[0].payload.clone()), (1, Payload::LikeIt { drop: DropKey(DROP), mode: 0 }));
    w.push(post(STRANGER, None, 8, WallContent::LikeIt(like)), false);
    let r = w.queue.queued().back().cloned().expect("queued");
    assert_eq!((r.head.message.as_str(), r.head.icon.as_str()), (" likes Test Peak", GENERIC_ICON));
    let other = GenericDrop { drop: DropKey(0x99), mode: 0 };
    w.push(post(FRIEND, Some("Alice_W"), 9, WallContent::LikeIt(other)), false);
    assert_eq!((w.queue.queued().len(), w.wall.items(List::Feed).len()), (2, 2));
    w.push(post(FRIEND, Some("Alice_W"), 10, WallContent::GeotagPlaced(like)), false);
    let r = w.queue.queued().back().cloned().expect("queued");
    assert_eq!((r.head.kind, r.head.message.as_str()), (0xF, "Alice_W hid a GEOTAG on Test Peak"));
    assert_eq!((r.head.icon.as_str(), r.data.clone()), (GEOTAG_ICON, Data::GeotagPlaced { drop: DROP }));
    assert_eq!(w.wall.items(List::Feed)[0].payload, Payload::GeotagPlaced { drop: DropKey(DROP) });
}

#[test]
fn the_server_texts_and_a_hidden_friend() {
    let mut w = World::new();
    let mut text = post(FRIEND, None, 11, WallContent::Message);
    text.title = "Hello".into();
    w.push(text.clone(), false);
    assert!(w.queue.queued().is_empty(), "no body: nothing");
    text.body = "A body".into();
    w.push(text.clone(), false);
    let r = w.queue.queued().back().cloned().expect("queued");
    assert_eq!((r.head.kind, r.head.title.as_str(), r.head.message.as_str()), (0, "Hello", "A body"));
    assert!(w.wall.items(List::Feed).is_empty());
    text.content = WallContent::Unk03FE;
    text.post = PostId::new(12).expect("a post");
    w.push(text.clone(), false);
    assert_eq!(
        w.queue.queued().back().map(|r| (r.head.kind, r.data.clone())),
        Some((1, Data::Text { body: "A body".into() }))
    );
    assert_eq!(w.wall.items(List::Feed)[0].payload, Payload::Text { body: "A body".into() });
    text.content = WallContent::Unk03F6(GenericDrop { drop: DropKey(DROP), mode: 3 });
    w.push(text.clone(), false);
    let r = w.queue.queued().back().cloned().expect("queued");
    assert_eq!((r.head.kind, r.head.icon.as_str(), r.data), (2, GENERIC_ICON, Data::Drop { drop: DROP, mode: 3 }));
    assert_eq!(w.wall.items(List::Feed).len(), 1);
    w.friends.hidden.insert(FRIEND);
    let queued = w.queue.queued().len();
    text.content = WallContent::Unk03FE;
    text.post = PostId::new(13).expect("a post");
    let notes = w.push(text, false);
    assert_eq!(w.queue.queued().len(), queued);
    assert_eq!(w.wall.items(List::Feed).len(), 2);
    assert_eq!(notes, ["ServerActivity: type 0x1 of hidden 200 not queued"]);
}
