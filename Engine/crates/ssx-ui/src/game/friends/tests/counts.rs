use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use ssx_ridernet_proto::association::{FriendList, FriendLists, GetLists, ListUpdateType};
use ssx_ridernet_proto::stats::{BoardValues, EntityStats, StatColumn, StatGroup};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{DropKey, Endpoint, EntityId};

use super::{answer_sync, member, synced, update};
use crate::game::challenges::{self, BoardDrop, CountSource, CustomDrop, friend_counts};
use crate::game::friends::{Friends, LIST_SYNC_INTERVAL};
use crate::game::records::board::{Boards, Columns};
use crate::game::records::rows::{FriendSource, OwnBest};

const ME: u64 = 99;

fn stream(seed: u32) -> impl FnMut() -> u32 {
    let mut x = seed;
    move || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x
    }
}

fn keep(boards: &mut Boards, drop: DropKey, entries: &[(u64, u32, u32)]) {
    let group = StatGroup {
        columns: ["score", "score_modified_time", "equip_wall_id", "ghostid"]
            .iter()
            .map(|n| StatColumn { name: (*n).into() })
            .collect(),
    };
    let rows = entries
        .iter()
        .map(|&(id, value, modified)| EntityStats {
            entity: EntityId::new(id).expect("an id"),
            values: vec![value.to_string(), modified.to_string(), u32::MAX.to_string(), "-1".into()],
        })
        .collect();
    assert_eq!(boards.keep(drop, &Columns::new(&group), &BoardValues { rows }), Ok(true));
}

fn best(value: u32) -> OwnBest {
    OwnBest { value, modified: 0, key: 1 << 40, name: "me".into(), picture: String::new(), ghost: None }
}

fn friends_of(f: &Friends) -> FriendSource<'_> {
    FriendSource { lists: &f.lists, names: &f.names, hidden: &f.hidden, controller: f.controller, own: f.own }
}

#[test]
fn one_pass_counts_what_each_friend_s_own_count_counts() {
    use crate::game::liveevents::cache::Entry as CacheEntry;
    use ssx_ridernet_proto::liveevents::EventId;
    for seed in 1..=30u32 {
        let mut next = stream(0x9E37_79B9 ^ seed.wrapping_mul(0x85EB_CA6B));
        let mut f = Friends { own: EntityId::new(ME), ..Friends::default() };
        f.lists.file(FriendLists { friends: (1..=12).map(|k| member(k, &format!("f{k}"))).collect(), pending: vec![] });
        f.names.rebuild(&f.lists);
        f.hidden = BTreeSet::from([2, 5, 15]);
        let (mut boards, mut drops) = (Boards::default(), Vec::new());
        for k in 0..40u32 {
            let key = DropKey(0x100 + k);
            let mut entries = Vec::new();
            for id in (1..=20u64).chain([ME]) {
                if !next().is_multiple_of(3) {
                    entries.push((id, next() % 8, next() % 6));
                }
            }
            keep(&mut boards, key, &entries);
            let event_type = [0, 2, 3, 5, 6, 7][(next() % 6) as usize];
            let own = (!next().is_multiple_of(4)).then(|| best(next() % 8));
            drops.push(BoardDrop { key, event_type, own });
        }
        let events: Vec<CacheEntry> = (1..=6u32)
            .map(|n| {
                let mut e = CacheEntry::new(EventId::new(n).expect("an event"));
                for id in 1..=20u64 {
                    if next().is_multiple_of(4) {
                        e.friends.insert(EntityId::new(id).expect("an id"), next() % 1000);
                    }
                }
                e
            })
            .collect();
        let customs: Vec<CustomDrop> =
            events.iter().enumerate().map(|(k, entry)| CustomDrop { key: 0x900 + k as u32, entry }).collect();
        let src = CountSource { boards: &boards, drops: &drops, since: 3, customs: &customs };
        let tally = challenges::tally(&src, &friends_of(&f));
        for id in (1..=20).chain([ME]) {
            let want = friend_counts(&src, &friends_of(&f), id);
            assert_eq!(tally.of(id), want, "seed {seed}, entity {id}");
            let held = events.iter().filter(|e| e.friends.keys().any(|k| k.get() == id)).count();
            assert_eq!(want.events as usize, held, "seed {seed}, entity {id}: 0x8246D868");
        }
        f.build_records_with(Some(&src));
        for r in &f.records {
            let want = friend_counts(&src, &friends_of(&f), r.id);
            assert_eq!((r.challenges, r.new_challenges, r.events), (want.challenges, want.new_challenges, want.events));
        }
    }
}

#[test]
fn the_refresh_at_the_caps_counts_every_friend_as_its_own_count_does() {
    let lists =
        || FriendLists { friends: (1..=100).map(|k| member(k, &format!("friend{k:09}"))).collect(), pending: vec![] };
    let mut f = Friends::default();
    let mut net = Scripted::new();
    synced(&mut f, &mut net, lists().friends, vec![]);
    let mut boards = Boards::default();
    let drops: Vec<BoardDrop> = (1..=154)
        .map(|k| {
            let entries: Vec<(u64, u32, u32)> = (1..=101).map(|id| (id, 1000 + id as u32, 2_000_000_000)).collect();
            keep(&mut boards, DropKey(k), &entries);
            BoardDrop { key: DropKey(k), event_type: 0, own: Some(best(500)) }
        })
        .collect();
    let src = CountSource { boards: &boards, drops: &drops, since: 0, customs: &[] };
    f.build_records_with(None);
    answer_sync(&mut net, lists().friends, vec![], 0);
    f.on_list_update(&update(FriendList::Friends, ListUpdateType::Add, member(1, "friend000000001")));
    f.poll_requests(&mut net, true, Instant::now());
    assert!(f.refresh_records(Some(&src)), "the sync's end asked for the refresh");
    assert_eq!(f.records.len(), 100);
    assert!(f.records.iter().all(|r| (r.challenges, r.new_challenges) == (154, 154)));
    for id in [1, 50, 100] {
        let want = friend_counts(&src, &friends_of(&f), id);
        let r = f.records.iter().find(|r| r.id == id).expect("the friend's record");
        assert_eq!((r.challenges, r.new_challenges), (want.challenges, want.new_challenges));
    }
}

#[test]
fn a_stream_of_list_updates_makes_at_most_one_sync_per_interval() {
    let mut f = Friends::default();
    let mut net = Scripted::new();
    synced(&mut f, &mut net, vec![member(1, "ann")], vec![]);
    f.build_records();
    let syncs = |net: &Scripted| net.sent().iter().filter(|s| s.path == GetLists::PATH).count();
    let before = syncs(&net);
    let answer = FriendLists { friends: vec![member(1, "ann")], pending: vec![] };
    let t0 = Instant::now();
    let mut refreshed = Vec::new();
    for frame in 0..720u64 {
        let now = t0 + Duration::from_millis(frame * 1000 / 60);
        if net.unused_scripts() == 0 {
            answer_sync(&mut net, answer.friends.clone(), vec![], 0);
        }
        f.on_list_update(&update(FriendList::Friends, ListUpdateType::Add, member(1, "ann")));
        f.poll_requests(&mut net, true, now);
        if f.refresh_records(None) {
            refreshed.push(frame);
        }
    }
    assert_eq!(LIST_SYNC_INTERVAL, Duration::from_secs(5));
    assert_eq!(syncs(&net), before + 3);
    assert_eq!(refreshed, [0, 300, 600], "a refresh at each sync's end, in its frame");
    let last = t0 + Duration::from_millis(600 * 1000 / 60);
    f.on_list_update(&update(FriendList::Friends, ListUpdateType::Add, member(1, "ann")));
    f.poll_requests(&mut net, true, last + LIST_SYNC_INTERVAL - Duration::from_millis(1));
    assert_eq!(syncs(&net), before + 3);
    f.poll_requests(&mut net, true, last + LIST_SYNC_INTERVAL);
    assert_eq!(syncs(&net), before + 4);
    let later = last + LIST_SYNC_INTERVAL * 3;
    f.on_list_update(&update(FriendList::Friends, ListUpdateType::Add, member(1, "ann")));
    assert!(f.open_card(2));
    f.on_list_update(&update(FriendList::Friends, ListUpdateType::Add, member(1, "ann")));
    f.poll_requests(&mut net, true, later);
    assert_eq!(syncs(&net), before + 4, "none while the card is up (0x823855C0, +0x1FF8)");
    answer_sync(&mut net, answer.friends.clone(), vec![], 0);
    f.close_card(&mut net);
    assert_eq!(syncs(&net), before + 5);
}
