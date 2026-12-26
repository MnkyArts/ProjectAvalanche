use std::collections::BTreeSet;

use ssx_assets::career::Profile;
use ssx_ridernet_proto::liveevents::{BracketInfo, EventId, ScoreId};
use ssx_ridernet_proto::notifications::{EventBrackets, Notification};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{AccountName, EntityId, Online};

use super::super::brackets::NONE;
use super::super::cache::{Entry, EventCache};
use super::super::drops::Records;
use super::super::screen::friend_rows;
use super::super::top_friends::{TOP_FRIENDS, publish};
use super::super::{LiveEvents, Message, Parts, lane};
use super::trick_brackets;
use crate::game::fe::globe::rival_value;
use crate::game::fe::pads::USER_CONTROLLER_ID;
use crate::game::friends::Friends;
use crate::game::loc::{Language, Localization};
use crate::game::notifications::Notifications;
use crate::game::ridernet::{Link, RiderNet, Session, SignInFailure};
use crate::game::values::{FriendRow, UiValue, UiValues};

fn id(v: u64) -> EntityId {
    EntityId::new(v).expect("an id")
}

fn event(v: u32) -> EventId {
    EventId::new(v).expect("an id")
}

fn friends() -> Friends {
    let mut friends = Friends::default();
    let member = |v: u64, name: &str| ssx_ridernet_proto::association::ListMember {
        entity: id(v),
        name: AccountName::try_from(name.to_owned()).expect("a name"),
    };
    let lists = vec![member(10, "ann"), member(20, "bob"), member(30, "cid")];
    friends.lists.file(ssx_ridernet_proto::association::FriendLists { friends: lists, pending: Vec::new() });
    friends.names.rebuild(&friends.lists);
    friends
}

fn values(controller: i32) -> UiValues {
    let mut v = UiValues::new();
    v.set_int(USER_CONTROLLER_ID, controller);
    v
}

fn record(score: ScoreId, ascending: bool, friends: &[(u64, u32)]) -> Entry {
    let mut e = Entry::new(event(21));
    e.ends_at = 100_000;
    e.score = score;
    e.ascending = ascending;
    e.friends.extend(friends.iter().map(|&(f, v)| (id(f), v)));
    e
}

fn rows(v: &UiValues) -> Vec<(String, u32, String, i32)> {
    v.friend_rows(TOP_FRIENDS).iter().map(|r| (r.name.clone(), r.value, r.score.clone(), r.bracket)).collect()
}

#[test]
fn the_row_is_what_its_constructor_makes() {
    let row = FriendRow::default();
    assert_eq!((row.icon.as_str(), row.score.as_str(), row.name.as_str()), ("", "", ""));
    assert_eq!((row.bracket, row.value, row.is_player), (5, u32::MAX, false));
}

#[test]
fn the_picture_and_the_name_come_from_the_controller_and_the_name_map() {
    let (friends, mut loc) = (friends(), Localization::empty(Language::English));
    let mut v = values(3);
    publish(&mut v, &mut loc, &friends.names, &record(ScoreId::Views, false, &[(20, 5), (40, 4)]), None);
    let got: Vec<(&str, &str)> =
        v.friend_rows(TOP_FRIENDS).iter().map(|r| (r.icon.as_str(), r.name.as_str())).collect();
    assert_eq!(got, [("img://gamerpic://3_bob_0.dds", "bob"), ("img://gamerpic://3__0.dds", "")]);
}

#[test]
fn the_value_text_follows_the_score_kind() {
    let friends = friends();
    let text = |language, score, value| {
        let mut loc = Localization::empty(language);
        let mut v = values(0);
        publish(&mut v, &mut loc, &friends.names, &record(score, true, &[(10, value)]), None);
        v.friend_rows(TOP_FRIENDS)[0].score.clone()
    };
    assert_eq!(text(Language::English, ScoreId::Time, 83_456), "01:23.45");
    assert_eq!(text(Language::English, ScoreId::Time, 3_683_456), "01:23.45", "61 minutes: modulo 60");
    assert_eq!(text(Language::German, ScoreId::Time, 83_456), "01:23,45", "format id 0x20");
    assert_eq!(text(Language::English, ScoreId::Views, 1_234_567), "1,234,567");
    assert_eq!(text(Language::English, ScoreId::Descended, 328_110), "328.11");
    for score in [ScoreId::Time, ScoreId::Views, ScoreId::Descended] {
        assert_eq!(text(Language::English, score, NONE), "TXT_N_A", "{score:?}");
    }
    let mut loc = Localization::empty(Language::English);
    assert_eq!(rival_value(&mut loc, 0, 83_456, true), "01:23.45 TXT_RANK_TIME_ABBR");
    assert_eq!(rival_value(&mut loc, 0, NONE, true), "TXT_N_A");
    assert_eq!(rival_value(&mut loc, u32::MAX, 83_456, false), "", "kind 3 or more: `b 0x824377CC` at `0x82437578`");
}

#[test]
fn the_record_writer_makes_a_row_per_friend_and_sorts_it() {
    let (friends, mut loc) = (friends(), Localization::empty(Language::English));
    let mut v = values(1);
    v.set(TOP_FRIENDS, UiValue::Friends(vec![FriendRow { name: "old".into(), ..FriendRow::default() }]));
    v.clear_dirty();
    let map = [(30, 300), (10, NONE), (40, 300), (20, 100)];
    publish(&mut v, &mut loc, &friends.names, &record(ScoreId::Views, false, &map), None);
    assert!(v.is_dirty(TOP_FRIENDS));
    let row = |name: &str, value: u32, text: &str| (name.to_string(), value, text.to_string(), 5);
    let (cid, blank, bob, ann) =
        (row("cid", 300, "300"), row("", 300, "300"), row("bob", 100, "100"), row("ann", NONE, "TXT_N_A"));
    assert_eq!(rows(&v), [cid.clone(), blank.clone(), bob.clone(), ann.clone()], "falling, −1 last, ties kept");
    publish(&mut v, &mut loc, &friends.names, &record(ScoreId::Views, true, &map), None);
    assert_eq!(rows(&v), [bob, cid, blank, ann], "rising, −1 last");
    publish(&mut v, &mut loc, &friends.names, &record(ScoreId::Views, false, &[(10, 0x8000_0000), (20, 5)]), None);
    let values: Vec<u32> = rows(&v).into_iter().map(|r| r.1).collect();
    assert_eq!(values, [0x8000_0000, 5]);
    v.clear_dirty();
    publish(&mut v, &mut loc, &friends.names, &record(ScoreId::Views, false, &[]), None);
    assert!(v.friend_rows(TOP_FRIENDS).is_empty() && v.is_dirty(TOP_FRIENDS));
}

#[test]
fn the_message_s_brackets_name_each_row_s_bracket_below_six() {
    let (friends, mut loc) = (friends(), Localization::empty(Language::English));
    let mut v = values(1);
    let map = [(10, 900), (20, 600), (30, 750), (40, 50), (50, NONE)];
    publish(&mut v, &mut loc, &friends.names, &record(ScoreId::Views, false, &map), Some(&trick_brackets()));
    let got: Vec<(u32, i32)> = rows(&v).into_iter().map(|r| (r.1, r.3)).collect();
    assert_eq!(got, [(900, 0), (750, 3), (600, 1), (50, 3), (NONE, 5)]);
    let seven: Vec<BracketInfo> = (0..7u32)
        .map(|k| {
            let score = 70 - 10 * k;
            BracketInfo { pot: 100, top: super::player("t", Some(score)), bottom: super::player("b", Some(score)) }
        })
        .collect();
    let map = [(10, 100), (20, 60), (30, 65), (40, 5)];
    publish(&mut v, &mut loc, &friends.names, &record(ScoreId::Views, false, &map), Some(&seven));
    let got: Vec<(u32, i32)> = rows(&v).into_iter().map(|r| (r.1, r.3)).collect();
    assert_eq!(got, [(100, 0), (65, 5), (60, 1), (5, 5)], "beats the first TOP: 0; the count 7: not kept");
}

#[test]
fn the_set_writer_lists_each_friend_once_unsorted() {
    let friends = friends();
    let mut v = values(2);
    v.set(TOP_FRIENDS, UiValue::Friends(vec![FriendRow { name: "old".into(), value: 5, ..FriendRow::default() }]));
    v.clear_dirty();
    let set: BTreeSet<EntityId> = [40, 30, 10, 20].into_iter().map(id).collect();
    friend_rows(&mut v, &friends.names, &set);
    assert!(v.is_dirty(TOP_FRIENDS));
    let got: Vec<(&str, &str, u32, &str, i32)> = v
        .friend_rows(TOP_FRIENDS)
        .iter()
        .map(|r| (r.name.as_str(), r.icon.as_str(), r.value, r.score.as_str(), r.bracket))
        .collect();
    assert_eq!(
        got,
        [
            ("ann", "img://gamerpic://2_ann_0.dds", NONE, "", 5),
            ("bob", "img://gamerpic://2_bob_0.dds", NONE, "", 5),
            ("cid", "img://gamerpic://2_cid_0.dds", NONE, "", 5),
            ("", "img://gamerpic://2__0.dds", NONE, "", 5),
        ]
    );
}

struct Run {
    online: Scripted,
    values: UiValues,
    profile: Profile,
    notes: Notifications,
    loc: Localization,
    friends: Friends,
    drops: Records,
    wall: crate::game::activity::wall::Wall,
}

impl Run {
    fn new() -> Self {
        Run {
            online: Scripted::new(),
            values: values(1),
            profile: Profile::new(),
            notes: Notifications::default(),
            loc: Localization::empty(Language::English),
            friends: friends(),
            drops: Records::default(),
            wall: crate::game::activity::wall::Wall::default(),
        }
    }

    fn frame(&mut self, m: &mut LiveEvents) {
        m.messages.clear();
        let mut p = Parts {
            online: &mut self.online,
            values: &mut self.values,
            profile: &mut self.profile,
            notifications: &self.notes,
            me: None,
            now: 1000,
            drops: &mut self.drops,
            loc: &mut self.loc,
            event_mode: true,
            friends: &self.friends,
            wall: &mut self.wall,
        };
        m.frame(&mut p, 1.0 / 30.0);
    }
}

fn brackets_of(ev: u32) -> Notification {
    Notification::BracketInfoUpdated(EventBrackets { event: event(ev), brackets: trick_brackets() })
}

fn posted(m: &LiveEvents) -> bool {
    m.messages.iter().any(|x| matches!(x, Message::Brackets { .. }))
}

#[test]
fn the_brackets_message_rebuilds_the_list_of_the_record_s_event() {
    let mut r = Run::new();
    let mut m = LiveEvents::default();
    let e = record(ScoreId::Views, false, &[(10, 900), (20, 600)]);
    let mut other = record(ScoreId::Views, false, &[(30, 700)]);
    other.event = event(22);
    m.cache.entries = vec![e.clone(), other];
    m.cache.follow(&mut r.online, &r.notes, Some(event(21)));
    m.record = Some(e);
    let kept = || UiValue::Friends(vec![FriendRow { name: "kept".into(), ..FriendRow::default() }]);
    r.values.set(TOP_FRIENDS, kept());
    assert!(r.notes.dispatch(brackets_of(21)));
    r.frame(&mut m);
    assert!(m.messages.contains(&Message::Brackets { event: event(21), brackets: trick_brackets() }));
    let row = |name: &str, value: u32, bracket: i32| (name.to_string(), value, value.to_string(), bracket);
    assert_eq!(rows(&r.values), [row("ann", 900, 0), row("bob", 600, 1)]);
    r.values.set(TOP_FRIENDS, kept());
    assert!(r.notes.dispatch(brackets_of(22)));
    r.frame(&mut m);
    assert!(!posted(&m));
    assert_eq!(rows(&r.values)[0].0, "kept");
    m.cache.follow(&mut r.online, &r.notes, Some(event(22)));
    assert!(r.notes.dispatch(brackets_of(22)));
    r.frame(&mut m);
    assert!(posted(&m));
    assert_eq!(rows(&r.values)[0].0, "kept");
    m.record = None;
    assert!(r.notes.dispatch(brackets_of(22)));
    r.frame(&mut m);
    assert!(posted(&m));
    assert_eq!(rows(&r.values)[0].0, "kept");
}

#[test]
fn the_record_s_brackets_are_projected_on_the_disc_s_image_too() {
    use super::super::ui;
    let mut r = Run::new();
    let mut m = LiveEvents::default();
    assert!(!m.executable.runs_head_to_head(), "the disc's image");
    let mut e = record(ScoreId::Views, false, &[]);
    e.best = 600;
    let mut other = record(ScoreId::Views, false, &[]);
    other.event = event(22);
    m.cache.entries = vec![e.clone(), other];
    m.cache.follow(&mut r.online, &r.notes, Some(event(21)));
    m.record = Some(e);
    assert!(r.notes.dispatch(brackets_of(22)));
    r.frame(&mut m);
    assert_eq!(m.record.as_ref().map(|x| x.bracket), Some(NONE), "another event's brackets: no projection");
    assert!(r.values.bracket_rows(ui::IN_GAME_LEADERBOARD_BRACKETS).is_empty());
    assert!(r.notes.dispatch(brackets_of(21)));
    r.frame(&mut m);
    let projected = m.record.as_ref().map(|x| (x.bracket, x.share));
    assert_eq!(projected, Some((1, 2000)), "600 is in cid 700 / dan 500");
    assert_eq!((r.values.int(ui::USER_BRACKET), r.values.int(ui::USER_POT_SHARE)), (1, 2000));
    let ladder: Vec<_> = r.values.bracket_rows(ui::IN_GAME_LEADERBOARD_BRACKETS).iter().map(|x| x.score).collect();
    assert_eq!(ladder, [800, 500, 100], "every bracket's BTM");
    let rows: Vec<_> =
        r.values.bracket_rows(ui::BRACKET_PLAYER_SCORE).iter().map(|x| (x.score, x.pot, x.bracket)).collect();
    assert_eq!(rows, [(800, 5000, 0), (600, 2000, 1), (400, 500, 2)], "BTM above, the player, TOP below");
    assert!(m.held_brackets.is_none(), "3.02's copy only");
}

#[test]
fn the_cache_s_constructor_installs_record_1() {
    let notes = Notifications::default();
    let mut cache = EventCache::default();
    let mut e = record(ScoreId::Views, false, &[]);
    e.best = 600;
    cache.entries.push(e);
    assert!(!notes.dispatch(brackets_of(21)), "a default cache holds no record");
    cache.info_note = Some(notes.subscribe(lane::INFO));
    cache.construct(&notes);
    assert!(cache.info_note.is_none(), "record 2 cleared");
    assert!(notes.dispatch(brackets_of(21)));
    let mut messages = Vec::new();
    cache.notifications(&mut messages);
    assert_eq!(messages, [Message::EntryChanged { drop: 0, event: event(21) }]);
    assert_eq!((cache.entries[0].bracket, cache.entries[0].share), (1, 2000));
}

struct Hub {
    net: Scripted,
    table: Notifications,
}

impl RiderNet for Hub {
    fn online(&mut self) -> &mut dyn Online {
        &mut self.net
    }
    fn entered(&mut self) -> Session {
        Session::NotSignedIn
    }
    fn can_sign_in(&self) -> bool {
        false
    }
    fn begin_sign_in(&mut self) -> Result<(), SignInFailure> {
        Ok(())
    }
    fn poll_sign_in(&mut self) -> Option<Result<Session, SignInFailure>> {
        None
    }
    fn cancel_sign_in(&mut self) {}
    fn link(&self) -> Link {
        Link::Connected
    }
    fn connect(&mut self) {}
    fn frame(&mut self) {}
    fn notifications(&self) -> &Notifications {
        &self.table
    }
}

#[test]
fn the_shell_s_ridernet_takes_the_cache_s_record_1() {
    let table = Notifications::default();
    let mut ui = crate::game::GameUi::for_tests(crate::game::nav::Nav::default());
    assert!(ui.live_events.cache.brackets_note.is_none());
    assert!(!table.dispatch(brackets_of(21)));
    ui.set_ridernet(Box::new(Hub { net: Scripted::new(), table: table.clone() }));
    assert!(ui.live_events.cache.brackets_note.as_ref().is_some_and(|s| s.lane() == lane::BRACKETS && s.holds()));
    assert!(table.dispatch(brackets_of(21)));
}
