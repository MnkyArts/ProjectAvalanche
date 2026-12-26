use std::collections::BTreeSet;

use super::super::{Data, KIND_BADGE, KIND_PORT, Notification, Notifications, QUEUE_KEPT, Record};
use super::asked;

fn rec(kind: u32, key: u32) -> Record {
    Record::keyed(Notification { kind, ..Notification::default() }, key)
}

fn ids(q: &Notifications) -> Vec<i32> {
    q.queued().iter().map(|r| r.head.id).collect()
}

fn keys(q: &Notifications) -> Vec<u32> {
    q.queued().iter().map(|r| r.time).collect()
}

fn none() -> BTreeSet<u64> {
    BTreeSet::new()
}

#[test]
fn the_add_sorts_unsigned_and_stable() {
    let mut q = Notifications::default();
    for key in [u32::MAX, 0, 5, u32::MAX, 0, 0x8000_0000] {
        assert!(q.add(rec(1, key), &none()));
    }
    assert_eq!(keys(&q), [0, 0, 5, 0x8000_0000, u32::MAX, u32::MAX]);
    assert_eq!(ids(&q), [1, 4, 2, 5, 0, 3], "equal keys in arrival order");
}

#[test]
fn holding_25_the_add_unlinks_the_tail() {
    let mut q = Notifications::default();
    for _ in 0..QUEUE_KEPT {
        q.add(rec(1, 7), &none());
    }
    assert_eq!(q.queued().len(), 24);
    assert!(q.add(rec(1, 100), &none()), "queued, then unlinked as the tail");
    assert_eq!((q.queued().len(), ids(&q).contains(&24)), (24, false), "the largest key goes");
    q.add(rec(1, 3), &none());
    assert_eq!(q.queued().len(), 24);
    assert_eq!(ids(&q).first(), Some(&25), "the smaller key at the head");
    assert!(!ids(&q).contains(&23), "the newest of the equal largest keys goes");
    assert_eq!(ids(&q)[1..], (0..23).collect::<Vec<_>>()[..]);
    q.add(rec(1, 7), &none());
    assert!(!ids(&q).contains(&26), "a new record with the largest key is its own tail");
    for key in [u32::MAX, 0, u32::MAX] {
        q.add(rec(KIND_BADGE, key), &none());
        assert_eq!(q.queued().len(), 24);
    }
    assert_eq!(keys(&q).first(), Some(&0));
}

#[test]
fn a_bracket_record_replaces_its_events_bracket_records() {
    let mut q = Notifications::default();
    let live = |kind, event| Record { data: Data::LiveEvent { event }, ..rec(kind, u32::MAX) };
    q.add(live(0xA, 7), &none());
    q.add(live(0xA, 8), &none());
    q.add(live(9, 7), &none());
    q.add(live(0xA, 7), &none());
    assert_eq!(ids(&q), [1, 2, 3]);
    q.add(live(9, 8), &none());
    assert_eq!(ids(&q), [1, 2, 3, 4], "type 9 removes nothing");
}

#[test]
fn a_hidden_senders_record_is_not_queued() {
    let mut q = Notifications::default();
    let hidden = BTreeSet::from([42u64]);
    let from = |sender, kind| Record { sender, data: Data::LiveEvent { event: 7 }, ..rec(kind, u32::MAX) };
    assert!(q.add(from(0, 0xA), &hidden));
    assert!(!q.add(from(42, 0xA), &hidden));
    assert!(!q.add(from(42, 2), &hidden));
    assert!(q.add(from(43, 2), &hidden));
    assert_eq!(ids(&q), [0, 3], "the hidden one's 0xA removed nothing");
    assert!(!q.add(rec(KIND_BADGE, u32::MAX), &BTreeSet::from([0u64])), "a set holding 0 holds the local ones");
}

fn walk(n: usize, refused: &[i32], times: usize) -> (Vec<i32>, Vec<i32>) {
    let mut q = Notifications::default();
    for key in 0..n {
        q.add(rec(1, key as u32), &none());
    }
    let mut tested = Vec::new();
    let mut notes = Vec::new();
    for _ in 0..times {
        q.cleanup(
            &mut |r| {
                tested.push(r.head.id);
                Ok(!refused.contains(&r.head.id))
            },
            &mut notes,
        );
    }
    (tested, ids(&q))
}

#[test]
fn the_cleanup_walks_from_the_tail_and_skips_after_a_refusal() {
    assert_eq!(walk(5, &[], 1), (vec![4, 3, 2, 1, 0], vec![0, 1, 2, 3, 4]), "all pass: each tested once");
    assert_eq!(walk(5, &[3], 1), (vec![4, 3, 1, 0], vec![0, 1, 2, 4]), "2, before the refused 3, is skipped");
    assert_eq!(walk(5, &[1, 0], 1), (vec![4, 3, 2, 1], vec![0, 2, 3, 4]), "after 1 the walk stands on the head");
    assert_eq!(walk(5, &[0], 1), (vec![4, 3, 2, 1, 0, 4, 3, 2, 1], vec![1, 2, 3, 4]), "the head: again from the tail");
    assert_eq!(walk(5, &[0, 1, 2, 3, 4], 1), (vec![4, 2, 0, 3], vec![1]), "all refused: 1 is never tested");
    assert_eq!(walk(5, &[0, 1, 2, 3, 4], 2).1, Vec::<i32>::new(), "the count's and the publish's cleanups");
    assert_eq!(walk(1, &[0], 1), (vec![0], vec![]), "the only record");
    assert_eq!(walk(0, &[], 1), (vec![], vec![]));
}

#[test]
fn an_untested_record_is_kept() {
    let mut q = Notifications::default();
    for key in 0..3 {
        q.add(rec(1, key), &none());
    }
    let mut notes = Vec::new();
    q.cleanup(&mut |r| if r.head.id == 1 { Err("no input") } else { Ok(r.head.id != 0) }, &mut notes);
    assert_eq!(ids(&q), [1, 2]);
    assert!(notes.iter().any(|n| n.contains("kept untested: no input")), "{notes:?}");
}

#[test]
fn the_type_filter_per_request() {
    let one: Vec<u32> = (0..=0x18).filter(|&k| asked(k, false)).collect();
    assert_eq!(one, [7, 0xE, 0x10, 0x14, 0x17]);
    assert!(asked(KIND_PORT, false));
    assert!((0..=0x18).chain([KIND_PORT]).all(|k| asked(k, true)));
}

#[test]
fn the_publish_shows_the_first_asked_and_unlinks_the_head() {
    let mut q = Notifications::default();
    q.add(rec(1, 0), &none());
    q.add(rec(KIND_BADGE, u32::MAX), &none());
    q.add(rec(1, 5), &none());
    let mut notes = Vec::new();
    let mut publish = |q: &mut Notifications, all| {
        q.publish(all, &mut |_| Ok(true), &mut |r| Ok(r.head.kind != 2), &mut notes).map(|r| r.head.id)
    };
    assert_eq!(publish(&mut q, false), Some(1), "the badge");
    assert_eq!(ids(&q), [2, 1], "the type-1 head unlinked unseen, the badge still queued");
    assert_eq!(publish(&mut q, false), Some(1), "the badge again");
    assert_eq!(ids(&q), [1]);
    assert_eq!(publish(&mut q, false), Some(1));
    assert_eq!(ids(&q), Vec::<i32>::new());
    q.add(rec(1, 0), &none());
    q.add(rec(2, 1), &none());
    assert_eq!(publish(&mut q, false), None, "no asked type: nothing unlinked");
    assert_eq!(ids(&q), [3, 4]);
    assert_eq!(publish(&mut q, true), Some(3), "request 2");
    assert_eq!(publish(&mut q, true), None, "type 2 not selected: the queue as it was");
    assert_eq!(ids(&q), [4]);
}

#[test]
fn the_publish_cleans_up_first() {
    let mut q = Notifications::default();
    q.add(rec(0xE, 0), &none());
    q.add(rec(KIND_BADGE, u32::MAX), &none());
    let mut notes = Vec::new();
    let shown = q.publish(false, &mut |r| Ok(r.head.kind != 0xE), &mut |_| Ok(true), &mut notes);
    assert_eq!(shown.map(|r| r.head.kind), Some(KIND_BADGE));
    assert_eq!(ids(&q), Vec::<i32>::new(), "the pickup refused, the badge the head");
    assert!(notes.iter().any(|n| n.contains("unlinked by 0x82459E20")), "{notes:?}");
}
