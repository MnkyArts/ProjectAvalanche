use std::time::{Duration, Instant};

use ssx_ridernet_proto::association::{FriendLists, GetLists};
use ssx_ridernet_proto::notifications::Notification;
use ssx_ridernet_proto::session::SessionUser;
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::useridentification::{
    LookupUsers, LookupUsersRequest, UserAdded, UserDataEntry, UserDataResponse, UserRemoved, UserStatus,
};
use ssx_ridernet_proto::{AccountName, Endpoint, EntityId, OnlineError};

use super::member;
use crate::game::friends::users::{Lookup, MAX_USERS, STATUS_ONLINE, VALID_FOR};
use crate::game::friends::{Completion, Friends};
use crate::game::notifications::Notifications;

fn id(n: u64) -> EntityId {
    EntityId::new(n).expect("an id")
}

fn name(s: &str) -> AccountName {
    AccountName::try_from(s.to_owned()).expect("a name")
}

fn entry(n: u64, who: &str, flags: u32) -> UserDataEntry {
    UserDataEntry { entity: id(n), name: name(who), flags, data: Default::default() }
}

fn added(n: u64, who: &str) -> Notification {
    Notification::UserAdded(UserAdded { entity: id(n), name: name(who), data: Default::default() })
}

fn removed(n: u64) -> Notification {
    Notification::UserRemoved(UserRemoved { entity: id(n) })
}

fn updated(n: u64, flags: u32) -> Notification {
    Notification::UserUpdated(UserStatus { entity: id(n), flags })
}

fn lookups(net: &Scripted) -> Vec<LookupUsersRequest> {
    (0..net.sent().len()).filter_map(|i| net.sent_request::<LookupUsers>(i)).map(|r| r.expect("reads")).collect()
}

fn four() -> FriendLists {
    FriendLists {
        friends: vec![member(1, "ann"), member(2, "bob"), member(3, "cy"), member(4, "dee")],
        pending: vec![],
    }
}

fn signed_in(net: &mut Scripted, f: &mut Friends, answer: Vec<UserDataEntry>) {
    signed_in_to(net, f, four(), answer);
}

fn signed_in_to(net: &mut Scripted, f: &mut Friends, lists: FriendLists, answer: Vec<UserDataEntry>) {
    net.answer::<GetLists>(&lists, 0).expect("an answer");
    net.answer::<LookupUsers>(&UserDataResponse { users: answer }, 0).expect("an answer");
    f.step(net, true);
    f.start_sign_in(net);
    for _ in 0..3 {
        f.step(net, true);
    }
}

#[test]
fn the_sync_looks_up_its_friends_in_one_request_and_their_flags_are_the_status() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    let answer = vec![entry(1, "ann", 3), entry(2, "bob", 1), entry(3, "cy", 2), entry(4, "dee", 0)];
    signed_in(&mut net, &mut f, answer);
    assert!(f.sign_in_ended(), "the sign-in's completion ran after the lookup");
    let sent = lookups(&net);
    assert_eq!(sent, [LookupUsersRequest { users: vec![id(1), id(2), id(3), id(4)] }], "one request, the list's order");
    let lookup_at = net.sent().iter().position(|s| s.path == LookupUsers::PATH).expect("sent");
    let lists_at = net.sent().iter().position(|s| s.path == GetLists::PATH).expect("sent");
    assert!(lists_at < lookup_at, "after the lists' answer (0x828AA198)");
    assert_eq!(net.sent()[lookup_at].timeout_ms, 10_000);
    let status: Vec<Option<u8>> = (1..=4).map(|n| f.users.status(n)).collect();
    assert_eq!(status, [Some(2), Some(1), Some(0), Some(0)]);
    assert_eq!(f.users.get(1).map(|u| u.word), Some(3), "the word kept whole");
    f.build_records();
    let online: Vec<(u64, bool)> = f.records.iter().map(|r| (r.id, r.online)).collect();
    assert_eq!(online, [(1, true), (2, false), (3, false), (4, false)]);
    assert_eq!(f.post_targets(), [id(1)]);
}

#[test]
fn a_status_change_is_read_at_the_next_build_and_targets_follow_the_list_s_order() {
    let table = Notifications::default();
    let mut f = Friends::default();
    let mut net = Scripted::new();
    f.listen(&table);
    signed_in(&mut net, &mut f, vec![entry(1, "ann", 0), entry(2, "bob", 0), entry(3, "cy", 0), entry(4, "dee", 0)]);
    f.build_records();
    assert!(f.records.iter().all(|r| !r.online));
    for n in [updated(4, 3), updated(2, 7), updated(1, 1)] {
        assert!(table.dispatch(n), "the friends hold UserSessions' lanes");
    }
    f.records_dirty = false;
    f.step(&mut net, true);
    assert_eq!((f.users.status(4), f.users.status(2), f.users.status(1)), (Some(2), Some(2), Some(1)));
    assert!(!f.records_dirty && f.records.iter().all(|r| !r.online), "the records wait for their next build");
    assert_eq!(f.post_targets(), [id(2), id(4)], "type-1 members in the list's order");
    f.build_records();
    let online: Vec<u64> = f.records.iter().filter(|r| r.online).map(|r| r.id).collect();
    assert_eq!(online, [2, 4]);
}

#[test]
fn an_update_of_a_user_the_manager_lacks_makes_none() {
    let table = Notifications::default();
    let mut f = Friends::default();
    let mut net = Scripted::new();
    f.listen(&table);
    signed_in(&mut net, &mut f, vec![entry(1, "ann", 3)]);
    assert!(table.dispatch(updated(2, 3)));
    assert!(table.dispatch(updated(9, 3)));
    f.step(&mut net, true);
    assert_eq!(f.users.get(2), None, "0x82C0C460 finds no user: nothing");
    assert_eq!(f.users.get(9), None);
    assert_eq!(f.users.len(), 1);
    assert_eq!(f.post_targets(), [id(1)]);
}

#[test]
fn user_added_holds_a_user_with_status_0_and_user_removed_lets_go_keeping_the_status() {
    let table = Notifications::default();
    let mut f = Friends::default();
    let mut net = Scripted::new();
    f.listen(&table);
    signed_in(&mut net, &mut f, Vec::new());
    assert_eq!(f.users.len(), 0, "the answer named nobody");
    for n in [added(2, "bob"), updated(2, 3), added(2, "bob"), updated(3, 3), added(3, "cy")] {
        assert!(table.dispatch(n));
    }
    f.step(&mut net, true);
    assert_eq!(f.users.status(2), Some(STATUS_ONLINE));
    assert_eq!(f.users.status(3), Some(0), "an update before the add found no user; the new one starts at 0");
    let later = Instant::now() + VALID_FOR * 10;
    assert!(f.users.valid(2, later) && f.users.valid(3, later));
    assert!(table.dispatch(removed(2)));
    f.step(&mut net, true);
    assert_eq!(f.users.status(2), Some(STATUS_ONLINE), "0x82C0C4E8 does not touch +0x44");
    assert!(!f.users.valid(2, later), "nobody holds it, and it was never answered");
    assert!(table.dispatch(removed(2)));
    assert!(table.dispatch(removed(9)));
    f.step(&mut net, true);
    assert_eq!(f.users.len(), 2, "a second removal and an unknown one change nothing");
    assert_eq!(f.post_targets(), [id(2)], "bob is a friend with status 2");
}

#[test]
fn a_user_is_valid_for_a_second_after_its_answer_and_a_held_one_always() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    let t0 = Instant::now();
    net.answer::<GetLists>(&four(), 0).expect("an answer");
    let answer = vec![entry(1, "ann", 0), entry(2, "bob", 0), entry(3, "cy", 0), entry(4, "dee", 0)];
    net.answer::<LookupUsers>(&UserDataResponse { users: answer }, 0).expect("an answer");
    f.start_sign_in(&mut net);
    f.poll_requests(&mut net, true, t0);
    assert!(f.sign_in_ended(), "both answers came in the step");
    assert_eq!(f.users.lookup(&f.lists, t0 + VALID_FOR), Lookup::Nothing);
    let all = LookupUsersRequest { users: vec![id(1), id(2), id(3), id(4)] };
    assert_eq!(f.users.lookup(&f.lists, t0 + VALID_FOR + Duration::from_millis(1)), Lookup::Send(all));
    f.on_notification(&added(2, "bob"));
    let rest = LookupUsersRequest { users: vec![id(1), id(3), id(4)] };
    assert_eq!(f.users.lookup(&f.lists, t0 + VALID_FOR * 10), Lookup::Send(rest));
    net.answer::<GetLists>(&four(), 0).expect("an answer");
    f.request_sync(&mut net, Completion::FriendsChanged);
    f.records_dirty = false;
    f.poll_requests(&mut net, true, t0 + Duration::from_millis(500));
    assert!(f.records_dirty, "0x82384D88 ran");
    assert_eq!(lookups(&net).len(), 1, "only the sign-in's lookup");
    net.answer::<GetLists>(&four(), 0).expect("an answer");
    net.answer::<LookupUsers>(&UserDataResponse { users: vec![entry(3, "cy", 3)] }, 0).expect("an answer");
    f.request_sync(&mut net, Completion::FriendsChanged);
    f.poll_requests(&mut net, true, t0 + Duration::from_secs(2));
    assert_eq!(lookups(&net).last(), Some(&LookupUsersRequest { users: vec![id(1), id(3), id(4)] }));
    assert_eq!(f.users.status(3), Some(STATUS_ONLINE));
    assert_eq!(net.unused_scripts(), 0);
}

fn card_sync(f: &mut Friends, net: &mut Scripted, reply: impl FnOnce(&mut Scripted)) -> bool {
    net.answer::<GetLists>(&four(), 0).expect("an answer");
    reply(net);
    assert!(f.open_card(2));
    f.close_card(net);
    for _ in 0..3 {
        f.step(net, true);
    }
    assert!(!f.card, "the sync ended (0x82383868)");
    f.take_globe_repost()
}

#[test]
fn hostile_lookup_answers_end_the_sync_as_an_error_and_make_no_user() {
    let json = |list: Vec<UserDataEntry>| serde_json::to_string(&UserDataResponse { users: list }).expect("writes");
    let mut stray = vec![entry(1, "ann", 3), entry(2, "bob", 3), entry(3, "cy", 3), entry(4, "dee", 3)];
    stray.push(entry(9, "mal", 3));
    let entries = |n: u64| (1..=n).map(|k| format!(r#"{{"entity":{k},"name":"u{k}","flags":3}}"#)).collect::<Vec<_>>();
    let twice = format!(r#"{{"users":[{},{}]}}"#, entries(1)[0], entries(1)[0]);
    let huge = format!(r#"{{"users":[{}]}}"#, entries(101).join(","));
    let long =
        format!(r#"{{"users":[{}],"pad":"{}"}}"#, entries(1).join(","), "x".repeat(LookupUsers::MAX_RESPONSE_BYTES));
    let cases: Vec<(&str, String)> = vec![
        ("more users than asked", json(stray)),
        ("an id not asked", json(vec![entry(9, "mal", 3)])),
        ("an id twice", twice),
        ("more entries than the cap", huge),
        ("more bytes than the limit", long),
        ("FLGS past 32 bits", r#"{"users":[{"entity":1,"name":"ann","flags":4294967296}]}"#.into()),
        ("an empty name", r#"{"users":[{"entity":1,"name":"","flags":3}]}"#.into()),
        ("no JSON", "users".into()),
    ];
    for (what, body) in cases {
        let mut f = Friends::default();
        let mut net = Scripted::new();
        let reply = |net: &mut Scripted| net.answer_bytes(LookupUsers::PATH, body.into_bytes(), 0);
        assert!(!card_sync(&mut f, &mut net, reply), "{what}: the sync ended with an error");
        assert_eq!(f.users.len(), 0, "{what}: no user made");
        assert_eq!(f.lists.friends.as_ref().map(|l| l.len()), Some(4), "{what}: the lists were filed before it");
        assert_eq!(lookups(&net).len(), 1, "{what}");
    }
}

#[test]
fn a_lookup_error_ends_the_sync_and_a_lists_error_sends_no_lookup() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    let answered = card_sync(&mut f, &mut net, |net| net.fail(LookupUsers::PATH, OnlineError::TimedOut, 0));
    assert!(!answered, "0x828A9F08: the lookup's error is the sync's");
    assert_eq!(f.lists.friends.as_ref().map(|l| l.len()), Some(4));
    let ok = card_sync(&mut f, &mut net, |net| {
        net.answer::<LookupUsers>(&UserDataResponse { users: vec![entry(4, "dee", 3)] }, 0).expect("an answer")
    });
    assert!(ok, "answered: 0x824A5240 posts its message");
    assert_eq!(f.post_targets(), [id(4)]);
    let mut f = Friends::default();
    let mut net = Scripted::new();
    net.fail(GetLists::PATH, OnlineError::TimedOut, 0);
    assert!(f.open_card(2));
    f.close_card(&mut net);
    f.step(&mut net, true);
    assert!(!f.card && !f.take_globe_repost());
    assert!(lookups(&net).is_empty());
}

#[test]
fn at_the_cap_a_new_user_drops_the_oldest_cached_one_and_a_lookup_past_it_ends_locally() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    let answer = vec![entry(1, "ann", 3), entry(2, "bob", 3), entry(3, "cy", 3), entry(4, "dee", 3)];
    signed_in(&mut net, &mut f, answer);
    let held = MAX_USERS as u64 - 4;
    for n in 0..held {
        f.on_notification(&added(1000 + n, &format!("u{n}")));
    }
    assert_eq!(f.users.len(), MAX_USERS, "four cached, the rest held");
    f.on_notification(&added(2000, "new"));
    assert_eq!((f.users.len(), f.users.get(1)), (MAX_USERS, None), "ann's user dropped (0x82C0C628-0x82C0C660)");
    for (n, gone) in [(2001, 2), (2002, 3), (2003, 4)] {
        f.on_notification(&added(n, &format!("new{n}")));
        assert_eq!(f.users.get(gone), None);
    }
    f.on_notification(&added(2004, "over"));
    assert_eq!((f.users.len(), f.users.get(2004)), (MAX_USERS, None));
    f.on_notification(&updated(2004, 3));
    assert_eq!(f.users.get(2004), None);
    assert_eq!(f.users.lookup(&f.lists, Instant::now()), Lookup::OverCap);
    let sent = lookups(&net).len();
    assert!(!card_sync(&mut f, &mut net, |_| {}), "an error: 0x824A5240 posts nothing");
    assert_eq!(lookups(&net).len(), sent, "no request");
    assert!(f.post_targets().is_empty());
}

#[test]
fn a_lookup_of_exactly_the_cap_is_sent_and_the_local_user_counts() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    f.set_me(Some(&SessionUser { id: id(99), name: name("me") }));
    assert_eq!(f.own, Some(id(99)));
    assert_eq!((f.users.len(), f.users.status(99)), (1, Some(0)), "held, no status (0x82C0C878)");
    assert!(f.users.valid(99, Instant::now() + VALID_FOR * 10));
    f.set_me(Some(&SessionUser { id: id(99), name: name("me") }));
    assert_eq!(f.users.len(), 1, "made once");
    for n in 0..MAX_USERS as u64 - 5 {
        f.on_notification(&added(1000 + n, &format!("u{n}")));
    }
    signed_in(&mut net, &mut f, vec![entry(2, "bob", 3)]);
    assert_eq!(lookups(&net).len(), 1);
    assert_eq!(f.users.len(), MAX_USERS - 3);
    f.on_notification(&added(5000, "more"));
    let stale = Instant::now() + VALID_FOR * 2;
    assert_eq!(f.users.lookup(&f.lists, stale), Lookup::OverCap, "4 + 125 held");
}

#[test]
fn a_stranger_named_like_a_friend_gets_a_user_of_its_own_and_a_sign_out_drops_every_user() {
    let table = Notifications::default();
    let mut f = Friends::default();
    let mut net = Scripted::new();
    f.listen(&table);
    signed_in(&mut net, &mut f, vec![entry(1, "ann", 3)]);
    // found by its key alone (the PORT(choice) at `Users::file`): the stranger 5 named "ANN" is not the friend 1
    assert!(table.dispatch(added(5, "ANN")));
    f.step(&mut net, true);
    assert_eq!(f.users.get(1).map(|u| (u.name.as_str(), u.word)), Some(("ann", 3)), "the friend's user, word and all");
    assert_eq!(f.users.get(5).map(|u| (u.name.as_str(), u.word)), Some(("ANN", 0)), "a new user");
    assert!(f.users.valid(5, Instant::now() + VALID_FOR * 10), "held by the add");
    assert_eq!(f.post_targets(), [id(1)], "the friend is still a target");
    f.reset(&mut net);
    assert!(f.users.is_empty() && f.users.status(5).is_none());
    assert!(table.dispatch(updated(5, 3)), "the lanes survive the reset");
    f.step(&mut net, true);
    assert!(f.users.is_empty());
}

#[test]
fn two_friends_of_one_name_have_a_user_each() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    let lists =
        FriendLists { friends: vec![member(1, "a_very_long_user"), member(2, "a_very_long_user")], pending: vec![] };
    signed_in_to(&mut net, &mut f, lists, vec![entry(1, "a_very_long_user", 3), entry(2, "a_very_long_user", 1)]);
    assert!(f.sign_in_ended());
    assert_eq!((f.users.len(), f.users.status(1), f.users.status(2)), (2, Some(2), Some(1)));
    f.build_records();
    let online: Vec<(u64, bool)> = f.records.iter().map(|r| (r.id, r.online)).collect();
    assert_eq!(online, [(1, true), (2, false)]);
    assert_eq!(f.post_targets(), [id(1)]);
}

#[test]
fn a_friend_named_like_the_player_leaves_the_local_user_alone() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    f.set_me(Some(&SessionUser { id: id(9), name: name("rider") }));
    let lists = FriendLists { friends: vec![member(1, "RIDER")], pending: vec![] };
    signed_in_to(&mut net, &mut f, lists, vec![entry(1, "RIDER", 1)]);
    assert!(f.sign_in_ended());
    let far = Instant::now() + VALID_FOR * 10;
    assert_eq!(f.users.get(9).map(|u| u.name.as_str()), Some("rider"));
    assert!(f.users.valid(9, far), "the local user, held");
    assert_eq!(f.users.get(1).map(|u| (u.name.as_str(), u.word)), Some(("RIDER", 1)));
    assert!(!f.users.valid(1, far), "the friend's user is cached, valid for VALID_FOR only, so it is asked again");
}

#[test]
fn a_lookup_answer_for_a_user_held_meanwhile_holds_it_once_more() {
    let table = Notifications::default();
    let mut f = Friends::default();
    let mut net = Scripted::new();
    f.listen(&table);
    net.answer::<GetLists>(&four(), 0).expect("an answer");
    net.answer::<LookupUsers>(&UserDataResponse { users: vec![entry(2, "bob", 3)] }, 2).expect("an answer");
    f.start_sign_in(&mut net);
    f.step(&mut net, true);
    assert!(!f.sign_in_ended(), "the lookup is in flight");
    assert!(table.dispatch(added(2, "bob")));
    for _ in 0..3 {
        f.step(&mut net, true);
    }
    assert!(f.sign_in_ended());
    assert_eq!(f.users.status(2), Some(STATUS_ONLINE), "the answer's word");
    assert!(table.dispatch(removed(2)));
    f.step(&mut net, true);
    assert!(f.users.valid(2, Instant::now() + VALID_FOR * 10), "still held");
}

#[test]
fn first_adds_and_held_users_updates_are_told_with_their_data() {
    use ssx_ridernet_proto::liveevents::EventId;
    use ssx_ridernet_proto::useridentification::{BigWorldAttribute, ExtendedData, UserExtendedData};
    let at = |e: u32, p: u32| ExtendedData {
        bigworld: Some(BigWorldAttribute { event: EventId::new(e).expect("e"), player: p }),
    };
    let table = Notifications::default();
    let mut f = Friends::default();
    let mut net = Scripted::new();
    f.listen(&table);
    signed_in(&mut net, &mut f, vec![UserDataEntry { data: at(5, 50), ..entry(1, "ann", 3) }]);
    assert_eq!(f.users.get(1).map(|u| u.data), Some(at(5, 50)), "EDAT taken");
    assert!(f.told.is_empty(), "the lookup's answer tells no listener");
    let update = |n: u64, data| Notification::UserExtendedDataUpdated(UserExtendedData { entity: id(n), data });
    let first = Notification::UserAdded(UserAdded { entity: id(2), name: name("bob"), data: at(5, 60) });
    let again = Notification::UserAdded(UserAdded { entity: id(2), name: name("bob"), data: at(6, 61) });
    for n in [first, again, update(1, at(5, 51)), update(9, at(5, 90)), update(2, ExtendedData::default())] {
        assert!(table.dispatch(n));
    }
    f.step(&mut net, true);
    assert_eq!(f.told, [2, 1, 2], "bob's first add, ann's update, bob's update; not the second add nor user 9");
    assert_eq!(f.users.get(1).map(|u| u.data), Some(at(5, 51)));
    assert_eq!(f.users.get(2).map(|u| u.data), Some(ExtendedData::default()), "the update replaced the add's data");
    assert!(f.users.get(9).is_none());
    f.step(&mut net, true);
    assert!(f.told.is_empty(), "nobody took them: dropped at the next step");
}
