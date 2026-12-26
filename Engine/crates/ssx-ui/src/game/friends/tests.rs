use ssx_ridernet_proto::association::{
    AddUsersToList, FriendList, FriendLists, GetListForUser, GetLists, ListMember, ListMembers, ListUpdate,
    ListUpdateType, MemberId, MemberUpdate, RemoveUsersFromList, UpdateListMembersResponse,
};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::useridentification::{LookupUser, LookupUsers, UserData, UserDataResponse};
use ssx_ridernet_proto::{AccountName, Endpoint, EntityId};

use super::screen::{self, Record, STATE_FRIEND, STATE_PENDING, STATE_POTENTIAL};
use super::*;

mod counts;
mod users;

fn member(id: u64, name: &str) -> ListMember {
    ListMember {
        entity: EntityId::new(id).expect("an id"),
        name: AccountName::try_from(name.to_owned()).expect("a name"),
    }
}

fn update(list: FriendList, kind: ListUpdateType, m: ListMember) -> ListUpdate {
    ListUpdate { list, updates: vec![MemberUpdate { update: kind, member: m }] }
}

fn answer_sync(net: &mut Scripted, friends: Vec<ListMember>, pending: Vec<ListMember>, after: u32) {
    let looks_up = !friends.is_empty();
    net.answer::<GetLists>(&FriendLists { friends, pending }, after).expect("an answer");
    if looks_up {
        net.answer::<LookupUsers>(&UserDataResponse { users: Vec::new() }, 0).expect("an answer");
    }
}

fn synced(f: &mut Friends, net: &mut Scripted, friends: Vec<ListMember>, pending: Vec<ListMember>) {
    answer_sync(net, friends, pending, 0);
    f.step(net, true);
    f.start_sign_in(net);
    for _ in 0..3 {
        f.step(net, true);
    }
}

#[test]
fn the_sort_orders_by_the_comparator_and_keeps_every_record() {
    let mut x: u32 = 0x9E37_79B9;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x
    };
    for n in [0usize, 1, 2, 5, 28, 29, 64, 225] {
        for _ in 0..20 {
            let mut v: Vec<Record> = (0..n)
                .map(|i| Record {
                    id: i as u64,
                    hidden: next() % 4 == 0,
                    state: (next() % 3) as i32,
                    challenges: (next() % 3) as i32,
                    new_challenges: (next() % 2) as i32,
                    ..Record::default()
                })
                .collect();
            let mut ids: Vec<u64> = v.iter().map(|r| r.id).collect();
            sort::sort(&mut v, screen::less);
            assert!(v.windows(2).all(|w| !screen::less(&w[1], &w[0])), "sorted for {n}");
            let mut after: Vec<u64> = v.iter().map(|r| r.id).collect();
            ids.sort_unstable();
            after.sort_unstable();
            assert_eq!(ids, after, "every record kept");
        }
    }
}

#[test]
fn up_to_28_records_keep_their_order_among_equals_as_the_insertion_sort_does() {
    let mut v: Vec<(u32, u32)> = (0..28).map(|i| (i % 3, i)).collect();
    sort::sort(&mut v, |a, b| a.0 < b.0);
    let expected: Vec<(u32, u32)> =
        (0..3).flat_map(|k| (0..28).filter(move |i| i % 3 == k).map(move |i| (k, i))).collect();
    assert_eq!(v, expected);
}

#[test]
fn a_list_update_adds_absent_members_and_removes_present_ones_in_order() {
    let mut lists = Lists::default();
    let add = update(FriendList::Friends, ListUpdateType::Add, member(5, "eve"));
    assert!(lists.apply(&add).is_empty(), "no list before the first answer: nothing");
    lists.file(FriendLists { friends: vec![member(1, "ann"), member(2, "bob")], pending: vec![] });
    assert_eq!(lists.apply(&add).len(), 1);
    assert!(lists.apply(&add).is_empty(), "already there");
    let gone = update(FriendList::Friends, ListUpdateType::Remove, member(1, "ann"));
    assert_eq!(lists.apply(&gone).len(), 1);
    assert!(lists.apply(&gone).is_empty(), "not there any more");
    let ids: Vec<u64> = lists.friends.iter().flatten().map(|m| m.entity.get()).collect();
    assert_eq!(ids, [2, 5]);
    let pending = update(FriendList::Pending, ListUpdateType::Add, member(9, "ivy"));
    assert_eq!(lists.apply(&pending).len(), 1);
    assert!(lists.is_pending(9) && !lists.is_friend(9));
}

#[test]
fn the_name_map_counts_friends_new_to_it_and_the_sign_in_resets_the_count() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    synced(&mut f, &mut net, vec![member(1, "ann"), member(2, "bob")], vec![]);
    assert!(f.signed_in());
    assert_eq!(f.names.get(2), Some("bob"));
    assert_eq!(f.take_new_friends(), None, "no notice at the sign-in");
    answer_sync(&mut net, vec![member(1, "ann"), member(2, "bob"), member(3, "cy")], vec![], 1);
    let changes = f.on_list_update(&update(FriendList::Friends, ListUpdateType::Add, member(3, "cy")));
    assert_eq!(changes.len(), 1);
    for _ in 0..3 {
        f.step(&mut net, true);
    }
    assert_eq!(f.take_new_friends(), Some((1, "cy".to_owned())));
    assert_eq!(f.take_new_friends(), None);
    assert_eq!(net.sent().iter().filter(|s| s.path == "/v1/association/getLists").count(), 2);
}

#[test]
fn a_card_holds_off_the_update_syncs_and_its_close_syncs_and_refreshes() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    synced(&mut f, &mut net, vec![member(1, "ann")], vec![member(7, "gil")]);
    f.build_records();
    assert_eq!(f.records.iter().map(|r| (r.id, r.state)).collect::<Vec<_>>(), [(1, STATE_FRIEND), (7, STATE_PENDING)]);
    assert!(!f.open_card(0), "offline: no card (0x82385650 needs UI 0x22F = 2)");
    assert!(f.open_card(2));
    let sends = net.sent().len();
    f.on_list_update(&update(FriendList::Friends, ListUpdateType::Add, member(7, "gil")));
    f.on_list_update(&update(FriendList::Pending, ListUpdateType::Remove, member(7, "gil")));
    assert_eq!(net.sent().len(), sends, "no sync while the card is up");
    answer_sync(&mut net, vec![member(1, "ann"), member(7, "gil")], vec![], 0);
    f.close_card(&mut net);
    f.records_dirty = false;
    for _ in 0..3 {
        f.step(&mut net, true);
    }
    assert!(!f.card && f.records_dirty);
    assert!(f.take_globe_repost() && !f.take_globe_repost(), "0x824A5240 answered: message 0x03C0FC45, once");
    assert_eq!(f.records.iter().map(|r| (r.id, r.state)).collect::<Vec<_>>(), [(1, STATE_FRIEND), (7, STATE_FRIEND)]);
    assert_eq!(f.records[1].name, "gil");
}

#[test]
fn the_records_are_built_from_friends_by_id_pending_and_named_friends_of_friends() {
    let mut f = Friends { controller: 2, ..Friends::default() };
    let mut net = Scripted::new();
    synced(&mut f, &mut net, vec![member(30, "zed"), member(10, "ann")], vec![member(50, "pia")]);
    let own = EntityId::new(99).expect("an id");
    net.answer::<LookupUser>(
        &UserData { entity: EntityId::new(60).expect("id"), name: AccountName::try_from("fay".to_owned()).expect("n") },
        0,
    )
    .expect("an answer");
    f.add.offer(&mut net, &f.lists, own, &[60, 61, 10, 99, 50], 10);
    f.step(&mut net, true);
    f.hidden.insert(10);
    f.build_records();
    let got: Vec<(u64, i32, bool, &str, &str)> =
        f.records.iter().map(|r| (r.id, r.state, r.hidden, r.name.as_str(), r.via.as_str())).collect();
    assert_eq!(
        got,
        [
            (30, STATE_FRIEND, false, "zed", ""),
            (60, STATE_POTENTIAL, false, "fay", "ann"),
            (50, STATE_PENDING, false, "pia", ""),
            (10, STATE_FRIEND, true, "ann", ""),
        ]
    );
    assert_eq!(f.records[0].picture, "img://gamerpic://2_zed_1.dds");
    assert!(f.hide_show(3), "a friend's record");
    assert!(f.hidden.is_empty() && !f.records[3].hidden);
    assert!(!f.hide_show(2), "a request's record is neither hidden nor shown");
}

#[test]
fn the_add_friend_list_holds_25_entries_and_leaves_new_friends() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    synced(&mut f, &mut net, vec![member(1, "ann")], vec![]);
    let own = EntityId::new(2).expect("an id");
    let ids: Vec<u64> = (100..140).collect();
    f.add.offer(&mut net, &f.lists, own, &ids, 1);
    assert_eq!(f.add.lookups_in_flight(), add::MAX_ENTRIES);
    f.add.offer(&mut net, &f.lists, own, &ids, 1);
    assert_eq!(f.add.lookups_in_flight(), add::MAX_ENTRIES, "one lookup per id in flight");
    f.lists.file(FriendLists { friends: vec![member(1, "ann"), member(100, "new")], pending: vec![member(101, "p")] });
    f.add.prune(&f.lists);
    let offered: Vec<u64> = f.add.offers(&f.lists).iter().map(|o| o.player).collect();
    assert_eq!(offered, (102..125).collect::<Vec<_>>(), "100 a friend now, 101 pending");
}

#[test]
fn the_management_sends_one_action_at_a_time_and_reads_the_sent_list() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    assert_eq!(f.manage.request_by_name(&mut net, "  \u{7}bad"), None, "no account name");
    net.answer::<AddUsersToList>(&UpdateListMembersResponse { added: vec![], removed: vec![] }, 0).expect("answer");
    assert_eq!(f.manage.request_by_name(&mut net, " zoe "), Some(true));
    assert!(!f.manage.start(&mut net, manage::Action::Remove(EntityId::new(4).expect("id"))), "busy");
    let sent = net.sent_request::<AddUsersToList>(0).expect("sent").expect("read");
    assert_eq!(sent.members, [MemberId::Name(AccountName::try_from("zoe".to_owned()).expect("n"))]);
    net.answer::<GetListForUser>(&ListMembers { members: vec![member(8, "zoe")] }, 0).expect("answer");
    f.manage.read_sent(&mut net);
    f.step(&mut net, false);
    assert!(f.manage.take_outcome().is_some_and(|o| o.end.is_ok()));
    assert_eq!(f.manage.sent.as_ref().map(Vec::len), Some(1));
    assert!(f.manage.start(&mut net, manage::Action::Withdraw(EntityId::new(8).expect("id"))));
    assert!(net.sent_request::<RemoveUsersFromList>(2).is_some());
}

#[test]
fn a_sign_out_drops_the_accounts_friends_but_the_profile_s_hidden_set() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    synced(&mut f, &mut net, vec![member(1, "ann")], vec![]);
    f.build_records();
    assert!(f.hide_show(0));
    f.reset(&mut net);
    assert!(f.lists.friends.is_none() && f.records.is_empty() && f.records_dirty && !f.signed_in());
    assert_eq!(f.save_hidden(), [1], "save chunk 8's set; no friend list to keep it to (0x82452038)");
}

#[test]
fn the_hidden_set_loads_and_saves_as_save_chunk_8() {
    let mut f = Friends::default();
    f.hidden.insert(5);
    let big = 1u64 << 63;
    f.load_hidden(&[30, big, 10, 30, 2]);
    assert_eq!(f.save_hidden(), [big, 2, 5, 10, 30]);
    let mut net = Scripted::new();
    let mut g = Friends::default();
    synced(&mut g, &mut net, vec![member(10, "ann"), member(30, "zed")], vec![member(50, "pia")]);
    g.load_hidden(&[50, 10, 77]);
    assert_eq!(g.hidden.iter().copied().collect::<Vec<_>>(), [10]);
    g.hidden.insert(77);
    assert_eq!(g.save_hidden(), [10]);
    let mut h = Friends::default();
    synced(&mut h, &mut net, vec![], vec![]);
    h.load_hidden(&[3, 4]);
    assert_eq!(h.save_hidden(), [3, 4]);
}

#[test]
fn a_sync_s_refresh_waits_for_the_counts_and_a_cleared_screen_drops_it() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    synced(&mut f, &mut net, vec![member(1, "ann")], vec![member(7, "gil")]);
    assert!(!f.refresh_due(), "no records: no refresh (0x82470790 is skipped)");
    f.build_records();
    answer_sync(&mut net, vec![member(1, "ann"), member(7, "gil")], vec![], 0);
    f.request_sync(&mut net, Completion::FriendsChanged);
    for _ in 0..3 {
        f.poll_requests(&mut net, true, Instant::now());
    }
    assert!(f.refresh_due());
    assert_eq!(f.records[1].state, STATE_PENDING, "not refreshed before refresh_records");
    assert!(f.refresh_records(None));
    assert_eq!(f.records[1].state, STATE_FRIEND);
    assert!(!f.refresh_due() && !f.refresh_records(None), "once");
    answer_sync(&mut net, vec![member(1, "ann")], vec![], 0);
    f.request_sync(&mut net, Completion::FriendsChanged);
    for _ in 0..3 {
        f.poll_requests(&mut net, true, Instant::now());
    }
    f.clear_records();
    assert!(!f.refresh_due() && !f.refresh_records(None), "the provider's end leaves nothing to refresh");
}

#[test]
fn the_list_updates_come_on_their_lane_and_survive_a_sign_out_s_reset() {
    let table = crate::game::notifications::Notifications::default();
    let mut f = Friends::default();
    let mut net = Scripted::new();
    f.listen(&table);
    synced(&mut f, &mut net, vec![member(1, "ann")], vec![]);
    let came = Notification::ListMembersUpdated(update(FriendList::Pending, ListUpdateType::Add, member(7, "gil")));
    assert!(table.dispatch(came), "the friends hold AssociationLists' lane 1");
    f.step(&mut net, true);
    assert_eq!(f.lists.pending.as_ref().map(|l| l.len()), Some(1), "applied at the next step");
    let syncs = |net: &Scripted| net.sent().iter().filter(|s| s.path == GetLists::PATH).count();
    let sends = syncs(&net);
    let came = Notification::ListMembersUpdated(update(FriendList::Friends, ListUpdateType::Add, member(7, "gil")));
    assert!(table.dispatch(came));
    answer_sync(&mut net, vec![member(1, "ann"), member(7, "gil")], vec![], 0);
    for _ in 0..3 {
        f.step(&mut net, true);
    }
    assert_eq!(syncs(&net), sends + 1, "one sync");
    assert_eq!(f.take_new_friends(), Some((1, "gil".to_owned())));
    f.reset(&mut net);
    assert!(f.lists.friends.is_none());
    let came = Notification::ListMembersUpdated(update(FriendList::Pending, ListUpdateType::Add, member(8, "hal")));
    assert!(table.dispatch(came), "the lane stays the friends' after a sign-out");
}

#[test]
fn the_feed_s_offer_waits_for_the_own_id() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    synced(&mut f, &mut net, vec![member(10, "ann")], vec![]);
    assert!(!f.offer(&mut net, &[60, 99], 10), "the own id not answered yet: nothing offered");
    assert!(f.add.offers(&f.lists).is_empty());
    f.own = Some(EntityId::new(99).expect("an id"));
    assert!(f.offer(&mut net, &[60, 99], 10));
    let ids: Vec<u64> = f.add.offers(&f.lists).iter().map(|o| o.player).collect();
    assert_eq!(ids, [60], "the own id is skipped (0x825050B0)");
}
