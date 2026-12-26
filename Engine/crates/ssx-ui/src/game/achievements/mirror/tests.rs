use ssx_ridernet_proto::OnlineError;
use ssx_ridernet_proto::testkit::Scripted;

use super::*;

fn id(n: u64) -> EntityId {
    EntityId::new(n).expect("an id")
}

fn set(unlocks: &[(u16, i64)]) -> proto::Unlocked {
    proto::Unlocked { achievements: unlocks.iter().map(|&(id, time)| Unlock { id, time }).collect() }
}

fn sent(online: &Scripted, k: usize) -> Vec<(u16, i64)> {
    let body = online.sent_request::<Sync>(k).expect("sent").expect("decodes");
    body.achievements.iter().map(|u| (u.id, u.time)).collect()
}

#[test]
fn a_sign_in_syncs_once_and_merges_the_union() {
    let (mut m, mut online, mut record) = (Mirror::default(), Scripted::new(), Unlocked::default());
    record.unlock(7, 500);
    record.unlock(8, 100);
    assert_eq!(m.update(0.1, &mut online, None, &mut record), Synced::Nothing);
    assert!(online.sent().is_empty());
    online.answer::<Sync>(&set(&[(7, 300), (8, 100), (0x30, 50)]), 1).unwrap();
    assert_eq!(m.update(0.1, &mut online, Some(id(5)), &mut record), Synced::Nothing);
    assert_eq!(sent(&online, 0), [(7, 500), (8, 100)]);
    assert!(m.syncing());
    assert_eq!(m.update(0.1, &mut online, Some(id(5)), &mut record), Synced::Nothing, "one pending poll");
    let merged = m.update(0.1, &mut online, Some(id(5)), &mut record);
    assert_eq!(merged, Synced::Merged { added: vec![0x30], changed: true });
    assert_eq!(record.iter().collect::<Vec<_>>(), [(7, 300), (8, 100), (0x30, 50)]);
    for _ in 0..5 {
        assert_eq!(m.update(0.1, &mut online, Some(id(5)), &mut record), Synced::Nothing);
    }
    assert_eq!(online.sent().len(), 1);
    record.unlock(9, 900);
    m.unlocked();
    online.answer::<Sync>(&set(&[(7, 300), (8, 100), (9, 900), (0x30, 50)]), 0).unwrap();
    m.update(0.1, &mut online, Some(id(5)), &mut record);
    assert_eq!(sent(&online, 1), [(7, 300), (8, 100), (9, 900), (0x30, 50)]);
    let merged = m.update(0.1, &mut online, Some(id(5)), &mut record);
    assert_eq!(merged, Synced::Merged { added: vec![], changed: false });
    m.update(0.1, &mut online, None, &mut record);
    online.answer::<Sync>(&set(&[]), 0).unwrap();
    m.update(0.1, &mut online, Some(id(6)), &mut record);
    assert_eq!(online.sent().len(), 3);
}

#[test]
fn a_failed_sync_is_sent_again_after_its_wait() {
    let (mut m, mut online, mut record) = (Mirror::default(), Scripted::new(), Unlocked::default());
    record.unlock(7, 1);
    online.fail(proto::PATH, OnlineError::TimedOut, 0);
    m.update(0.0, &mut online, Some(id(5)), &mut record);
    assert!(matches!(m.update(0.0, &mut online, Some(id(5)), &mut record), Synced::Failed(_)));
    m.update(RETRY_SECONDS - 1.0, &mut online, Some(id(5)), &mut record);
    assert_eq!(online.sent().len(), 1, "not before the wait");
    online.answer::<Sync>(&set(&[(7, 1)]), 0).unwrap();
    m.update(1.0, &mut online, Some(id(5)), &mut record);
    assert_eq!(online.sent().len(), 2);
    let merged = m.update(0.0, &mut online, Some(id(5)), &mut record);
    assert_eq!(merged, Synced::Merged { added: vec![], changed: false });
}

#[test]
fn an_answer_for_another_account_is_not_taken() {
    let (mut m, mut online, mut record) = (Mirror::default(), Scripted::new(), Unlocked::default());
    online.answer::<Sync>(&set(&[(0x2D, 4)]), 0).unwrap();
    m.update(0.0, &mut online, Some(id(5)), &mut record);
    assert_eq!(m.update(0.0, &mut online, Some(id(6)), &mut record), Synced::Nothing);
    assert!(record.is_empty());
    online.answer::<Sync>(&set(&[]), 0).unwrap();
    m.update(0.0, &mut online, Some(id(6)), &mut record);
    assert_eq!(online.sent().len(), 2);
}
