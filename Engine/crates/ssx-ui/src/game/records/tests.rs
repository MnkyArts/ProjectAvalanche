use ssx_ridernet_proto::stats::{
    BoardRequest, BoardValues, EntityStats, GetKeyScopesMap, GetStatGroup, GetStatsByGroupAsync, StatColumn, StatGroup,
};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{ConnectionState, DropKey, Empty, EntityId, Offline, OnlineError};

use super::Failure;
use super::board::{Boards, Entry};
use super::fetch::{BoardFetch, MAX_VIEWS};

mod deadline;
mod ghost_cache;
mod posts;
mod restart;
mod results;
mod rows;
mod transfers;

fn entity(id: u64) -> EntityId {
    EntityId::new(id).expect("an id")
}

fn group(names: &[&str]) -> StatGroup {
    StatGroup { columns: names.iter().map(|name| StatColumn { name: (*name).into() }).collect() }
}

fn row(id: u64, values: &[&str]) -> EntityStats {
    EntityStats { entity: entity(id), values: values.iter().map(|v| (*v).into()).collect() }
}

fn finish(fetch: &mut BoardFetch, online: &mut Scripted, boards: &mut Boards) -> Result<(), Failure> {
    for _ in 0..100 {
        if let Some(end) = fetch.update(online, boards) {
            return end;
        }
    }
    panic!("the read did not end");
}

#[test]
fn a_board_read_asks_each_drop_with_ten_in_flight_and_keeps_its_rows_as_the_game_reads_them() {
    let mut online = Scripted::new();
    online.answer::<GetKeyScopesMap>(&Empty {}, 1).expect("scripted");
    online.answer::<GetStatGroup>(&group(&["ghostid", "equip_wall_id", "score", "score_modified_time"]), 0).expect("s");
    let tracks: Vec<DropKey> = (1..=12u32).rev().map(|k| DropKey(k * 7)).collect();
    for track in 1..=12u32 {
        let values = BoardValues { rows: vec![row(5, &["42", "7", &format!("{}", 1000 + track), " 99"])] };
        online.answer::<GetStatsByGroupAsync>(&values, 2).expect("scripted");
    }
    let mut boards = Boards::default();
    let mut fetch = BoardFetch::start(&mut online, &tracks, &[entity(5), entity(3), entity(5)]).expect("started");
    assert_eq!(fetch.update(&mut online, &mut boards), None);
    assert_eq!(fetch.update(&mut online, &mut boards), None);
    assert_eq!(fetch.update(&mut online, &mut boards), None);
    assert_eq!(online.sent().len(), 2 + MAX_VIEWS);
    let first = online.sent_request::<GetStatsByGroupAsync>(2).expect("a board request").expect("read");
    assert_eq!(first, BoardRequest { entities: vec![entity(3), entity(5)], track: DropKey(7) });
    assert_eq!(finish(&mut fetch, &mut online, &mut boards), Ok(()));
    assert_eq!(online.sent().len(), 2 + 12);
    assert_eq!(online.in_flight(), 0);
    let tenth = DropKey(7 * 10);
    let expected = Entry { entity: 5, value: 1010, modified: 99, wall: 7, ghost: 42 };
    assert_eq!(boards.entries(tenth), Some(&[expected][..]));
    assert_eq!(boards.entry(tenth, 5), Some(&expected));
    assert_eq!(boards.entry(tenth, 3), None);
}

#[test]
fn columns_the_game_does_not_find_by_name_all_read_the_first() {
    let mut online = Scripted::new();
    online.answer::<GetKeyScopesMap>(&Empty {}, 0).expect("scripted");
    online.answer::<GetStatGroup>(&group(&["SCORE", "GHOSTID"]), 0).expect("scripted");
    online.answer::<GetStatsByGroupAsync>(&BoardValues { rows: vec![row(9, &["51234", "17"])] }, 0).expect("s");
    let mut boards = Boards::default();
    let mut fetch = BoardFetch::start(&mut online, &[DropKey(1)], &[entity(9)]).expect("started");
    assert_eq!(finish(&mut fetch, &mut online, &mut boards), Ok(()));
    let read = Entry { entity: 9, value: 51_234, modified: 51_234, wall: 51_234, ghost: 51_234 };
    assert_eq!(boards.entries(DropKey(1)), Some(&[read][..]));
}

#[test]
fn a_bad_answer_ends_the_read_and_cancels_the_rest_keeping_what_came_before() {
    let mut online = Scripted::new();
    online.answer::<GetKeyScopesMap>(&Empty {}, 0).expect("scripted");
    online.answer::<GetStatGroup>(&group(&["score", "ghostid"]), 0).expect("scripted");
    online.answer::<GetStatsByGroupAsync>(&BoardValues { rows: vec![row(2, &["10", "-1"])] }, 0).expect("s");
    online.answer::<GetStatsByGroupAsync>(&BoardValues { rows: vec![row(2, &["10"])] }, 1).expect("scripted");
    let mut boards = Boards::default();
    let tracks = [DropKey(1), DropKey(2), DropKey(3)];
    let mut fetch = BoardFetch::start(&mut online, &tracks, &[entity(2)]).expect("started");
    assert!(matches!(
        finish(&mut fetch, &mut online, &mut boards),
        Err(Failure::Online(OnlineError::InvalidAnswer(_)))
    ));
    assert_eq!(online.in_flight(), 0, "the third drop's request cancelled");
    assert_eq!(boards.entry(DropKey(1), 2).map(|e| e.ghost), Some(-1));
    assert_eq!(boards.entries(DropKey(2)), None);
    let mut online = Scripted::new();
    online.answer::<GetKeyScopesMap>(&Empty {}, 0).expect("scripted");
    online.answer::<GetStatGroup>(&group(&["score"]), 0).expect("scripted");
    online.answer::<GetStatsByGroupAsync>(&BoardValues { rows: vec![row(8, &["1"])] }, 0).expect("scripted");
    let mut fetch = BoardFetch::start(&mut online, &[DropKey(1)], &[entity(2)]).expect("started");
    assert!(matches!(
        finish(&mut fetch, &mut online, &mut boards),
        Err(Failure::Online(OnlineError::InvalidAnswer(_)))
    ));
}

#[test]
fn offline_the_read_ends_at_its_first_poll_and_keeps_nothing() {
    let mut boards = Boards::default();
    let mut offline = Offline::default();
    let mut fetch = BoardFetch::start(&mut offline, &[DropKey(1)], &[entity(1)]).expect("started");
    assert_eq!(fetch.update(&mut offline, &mut boards), Some(Err(Failure::Online(OnlineError::Offline))));
    assert_eq!(boards, Boards::default());
    let mut online = Scripted::new();
    online.set_state(ConnectionState::NotSignedIn);
    let mut fetch = BoardFetch::start(&mut online, &[DropKey(1)], &[entity(1)]).expect("started");
    assert_eq!(fetch.update(&mut online, &mut boards), Some(Err(Failure::Online(OnlineError::Offline))));
    assert!(matches!(BoardFetch::start(&mut online, &[DropKey(1)], &[]), Err(Failure::Unsendable(_))));
}
