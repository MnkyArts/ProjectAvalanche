use std::collections::BTreeSet;

use ssx_formats::attrib::fnv1;
use ssx_physics::stats::{AchievementCall, StatsStore};

use super::*;

#[test]
fn fifty_names_are_registered_with_their_ids() {
    let ids: BTreeSet<u32> = REGISTERED.iter().map(|(_, id)| *id).collect();
    let names: BTreeSet<&str> = REGISTERED.iter().map(|(n, _)| *n).collect();
    assert_eq!((ids.len(), names.len()), (50, 50));
    let expected: BTreeSet<u32> = (0x07..=0x3A).filter(|id| !matches!(id, 0x2B | 0x2C)).collect();
    assert_eq!(ids, expected);
    assert!(ids.iter().all(|&id| is_registered(id as u16)) && !is_registered(0x2B) && !is_registered(0x3B));
}

#[test]
fn the_award_by_name_queues_what_its_tests_pass() {
    let mut m = AchievementManager::new();
    let name = |n: &str| fnv1(n.as_bytes());
    assert!(!m.award(name("GearPack"), 0, 1), "no registration");
    assert!(!m.award(name("TeamSSX"), 4, 1), "controller 4");
    assert!(!m.award(name("TeamSSX"), 0, 0), "not signed in");
    m.enabled = false;
    assert!(!m.award(name("TeamSSX"), 0, 1), "disabled");
    m.enabled = true;
    assert!(m.award(name("TeamSSX"), 0, 2));
    assert!(m.award(name("ThatWasEasy"), -1, 1), "a negative controller passes the signed test");
    assert_eq!((m.pending(), m.jobs()), (2, 0));
    assert_eq!(m.update(1_000), [(0, 0x0E), (-1, 0x18)]);
    assert_eq!((m.pending(), m.jobs()), (0, 0));
    assert_eq!(m.unlocked.iter().collect::<Vec<_>>(), [(0x0E, 1_000), (0x18, 1_000)]);
    assert_eq!(m.take_new(), [0x0E, 0x18]);
    assert!(m.update(2_000).is_empty());
    assert!(m.award(name("TeamSSX"), 0, 1));
    assert_eq!(m.update(3_000), [(0, 0x0E)]);
    assert_eq!((m.unlocked.time(0x0E), m.take_new()), (Some(1_000), vec![]));
}

#[test]
fn the_raw_award_queues_any_id_up_to_the_queues_room() {
    let mut m = AchievementManager::new();
    assert!(m.award_raw(0x7F, 1, 1));
    assert!(m.award_raw(-5, 1, 1), "the word as given");
    for _ in 2..PENDING_KEPT {
        assert!(m.award_raw(0x07, 0, 1));
    }
    assert!(!m.award_raw(0x07, 0, 1), "the 81st");
    let job = m.update(5);
    assert_eq!((job.len(), job[0], job[1]), (PENDING_KEPT, (1, 0x7F), (1, 0xFFFF_FFFB)));
    assert_eq!((m.unlocked.iter().collect::<Vec<_>>(), m.take_new()), (vec![(0x07, 5)], vec![0x07]));
}

#[test]
fn the_store_logs_the_calls_and_the_take_hands_them_on_once() {
    let mut s = StatsStore::default();
    s.award_achievement("TeamSSX");
    s.writeable = false;
    s.award_achievement("ThatWasEasy");
    s.award_achievement_raw(0x2A);
    let calls: Vec<AchievementCall> = s.achievement_log.since(0).collect();
    assert_eq!(calls, [AchievementCall::Named(fnv1(b"TeamSSX")), AchievementCall::Raw(0x2A)]);
    let mut m = AchievementManager::new();
    let next = take_calls(&mut m, &s.achievement_log, 0, 0, 1);
    assert_eq!(take_calls(&mut m, &s.achievement_log, next, 0, 1), next, "nothing new");
    assert_eq!(m.update(1), [(0, 0x0E), (0, 0x2A)]);
}
