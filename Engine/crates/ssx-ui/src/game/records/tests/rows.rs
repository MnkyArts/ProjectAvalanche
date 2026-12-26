use std::collections::BTreeSet;

use ssx_ridernet_proto::association::ListMember;
use ssx_ridernet_proto::stats::{BoardValues, StatColumn, StatGroup};
use ssx_ridernet_proto::{AccountName, DropKey, EntityId};

use super::row;
use crate::game::friends::lists::{Lists, Names};
use crate::game::records::board::{Boards, Columns};
use crate::game::records::passed::{Passed, leaderboard_reward, old_is_better};
use crate::game::records::posts::PassedRow;
use crate::game::records::rows::{
    self, FriendSource, KIND_FRIEND, KIND_GHOST, KIND_OWN, OwnBest, Row, Take, board_entities, fallback, ghost_request,
    own_key, rival_pick,
};

const DROP: DropKey = DropKey(0x0053_5D34);
const ME: u64 = 7;

fn member(id: u64, name: &str) -> ListMember {
    ListMember { entity: EntityId::new(id).expect("an id"), name: AccountName::from_username(name).expect("a name") }
}

fn lists() -> Lists {
    Lists { friends: Some(vec![member(12, "ben"), member(11, "anna")].into()), pending: Some(Vec::new().into()) }
}

fn boards(entries: &[(u64, u32, u32, i32)]) -> Boards {
    let group = StatGroup {
        columns: ["score", "score_modified_time", "equip_wall_id", "ghostid"]
            .iter()
            .map(|n| StatColumn { name: (*n).into() })
            .collect(),
    };
    let rows = entries
        .iter()
        .map(|&(id, v, m, g)| row(id, &[&v.to_string(), &m.to_string(), "4294967295", &g.to_string()]))
        .collect();
    let mut b = Boards::default();
    assert_eq!(b.keep(DROP, &Columns::new(&group), &BoardValues { rows }), Ok(true));
    b
}

fn summary(rows: &[Row]) -> Vec<(u32, u64, u32)> {
    rows.iter().map(|r| (r.kind, r.entity, r.value)).collect()
}

#[test]
fn the_entity_set_is_the_friend_list_and_the_own_id_in_order() {
    let ids = board_entities(&lists(), EntityId::new(ME));
    assert_eq!(ids.iter().map(|e| e.get()).collect::<Vec<_>>(), [7, 11, 12]);
    assert_eq!(board_entities(&Lists::default(), None), []);
}

#[test]
fn the_friends_rows_leave_out_the_own_entry_the_hidden_and_those_off_the_list_unless_all() {
    let lists = lists();
    let mut names = Names::default();
    names.rebuild(&lists);
    let hidden: BTreeSet<u64> = [12].into();
    let src = FriendSource { lists: &lists, names: &names, hidden: &hidden, controller: 2, own: EntityId::new(ME) };
    let b = boards(&[(13, 50, 1, -1), (12, 300, 2, 8), (11, 200, 3, 9), (ME, 999, 4, -1)]);
    let own =
        OwnBest { value: 250, modified: 6, key: own_key("me"), name: "me".into(), picture: "p".into(), ghost: None };
    let take = Take { own: true, friends: true, all: false };
    let ghost = Row { value: 280, ..Row::new(KIND_GHOST) };
    let rows = rows::build(vec![ghost], &b, DROP, Some(&src), Some(&own), take, false);
    assert_eq!(summary(&rows), [(KIND_GHOST, 0, 280), (KIND_OWN, own.key, 250), (KIND_FRIEND, 11, 200)]);
    let anna = &rows[2];
    assert_eq!((anna.name.as_str(), anna.picture.as_str()), ("anna", "img://gamerpic://2_anna_0.dds"));
    assert_eq!((anna.ghost_type, anna.ghost, anna.modified), (1, 9, 3));
    assert_eq!(ghost_request(anna), Some((1, 9)));
    assert_eq!(ghost_request(&rows[1]), None, "no local ghost of the best");
    let rows = rows::build(Vec::new(), &b, DROP, Some(&src), None, Take { all: true, ..take }, false);
    assert_eq!(summary(&rows), [(1, 12, 300), (1, 11, 200), (1, 13, 50)]);
    assert_eq!(rows[2].name, "");
    let rows = rows::build(Vec::new(), &b, DropKey(1), Some(&src), Some(&own), take, false);
    assert_eq!(summary(&rows), [(KIND_OWN, own.key, 250)]);
    let kept = OwnBest { ghost: Some((250, 4)), ..own.clone() };
    let rows = rows::build(Vec::new(), &b, DropKey(1), None, Some(&kept), take, false);
    assert_eq!(ghost_request(&rows[0]), Some((4, 4)));
    let other = OwnBest { ghost: Some((251, 4)), ..own };
    assert_eq!(ghost_request(&rows::build(Vec::new(), &b, DropKey(1), None, Some(&other), take, false)[0]), None);
}

#[test]
fn the_sort_puts_none_last_and_the_player_first_or_last_on_ties() {
    let r = |kind, value| Row { value, ..Row::new(kind) };
    let mut v = vec![r(1, u32::MAX), r(1, 10), r(2, 20), r(1, 20), r(3, 5)];
    rows::sort_rows(&mut v, false, true);
    assert_eq!(v.iter().map(|r| (r.kind, r.value)).collect::<Vec<_>>(), [(2, 20), (1, 20), (1, 10), (3, 5), (1, !0)]);
    rows::sort_rows(&mut v, true, false);
    assert_eq!(v.iter().map(|r| (r.kind, r.value)).collect::<Vec<_>>(), [(3, 5), (1, 10), (1, 20), (2, 20), (1, !0)]);
}

#[test]
fn the_rival_pick_takes_the_challenged_friend_else_the_row_ahead_of_the_player() {
    let r = |kind, entity, value| Row { entity, value, ..Row::new(kind) };
    let rows = vec![r(1, 11, 900), r(1, 12, 700), r(2, 1, 500), r(1, 13, 100)];
    assert_eq!(fallback(&rows).map(|r| r.entity), Some(12));
    assert_eq!(fallback(&rows[2..]).map(|r| r.kind), Some(KIND_OWN), "the player first: its own row");
    assert_eq!(fallback(&rows[..2]).map(|r| r.entity), Some(12), "no own row: the last");
    assert_eq!(fallback(&[]), None);
    let pick = rival_pick(&rows, DROP, DROP.0, 11);
    assert_eq!((pick.row.map(|r| r.entity), pick.clear_friend), (Some(11), false));
    let pick = rival_pick(&rows, DROP, DROP.0, 99);
    assert_eq!((pick.row.map(|r| r.entity), pick.clear_friend), (Some(12), false), "UI 0x12 kept");
    let pick = rival_pick(&rows, DROP, 5, 11);
    assert_eq!((pick.row.map(|r| r.entity), pick.clear_friend), (Some(12), true));
}

#[test]
fn the_old_value_is_better_only_strictly_and_never_when_it_is_none() {
    assert!(!old_is_better(false, 5, u32::MAX));
    assert!(old_is_better(false, u32::MAX, 5));
    assert!(old_is_better(false, 4, 5) && !old_is_better(false, 5, 5) && !old_is_better(false, 6, 5));
    assert!(old_is_better(true, 6, 5) && !old_is_better(true, 5, 5) && !old_is_better(true, 4, 5));
}

#[test]
fn the_results_step_places_the_run_and_pays_the_places_it_gained() {
    let r = |kind, entity, value| Row { entity, value, ..Row::new(kind) };
    let run = |value| Row { picture: "img://gamerpic://0_me_0@local.dds".into(), ..r(KIND_OWN, 1, value) };
    let board = vec![r(1, 11, 900), r(1, 12, 700), r(1, 13, 500), r(2, 1, 400)];
    let out = leaderboard_reward(2, board.clone(), run(750), false, 2_500);
    assert!(out.enabled && out.with_places);
    assert_eq!((out.gained, out.credits, out.total, out.friends_passed), (2, 5_000, 5_000, 2));
    let passed: Vec<(u64, u32)> = out.passed.iter().map(|Passed { row, place }| (row.entity, *place)).collect();
    assert_eq!(passed, [(12, 2), (13, 3)]);
    assert_eq!(out.passed_rows(), [PassedRow { kind: 1, entity: 12 }, PassedRow { kind: 1, entity: 13 }]);
    assert_eq!(summary(out.rows.as_deref().expect("rows")), [(1, 11, 900), (2, 1, 750), (1, 12, 700), (1, 13, 500)]);
    let out = leaderboard_reward(2, board.clone(), run(300), false, 2_500);
    assert!(out.enabled && !out.with_places && out.passed.is_empty());
    assert_eq!((out.gained, out.credits), (0, 0));
    assert_eq!(out.rows.as_deref().map(summary), Some(summary(&board)));
    let out = leaderboard_reward(2, board.clone(), run(500), false, 2_500);
    assert_eq!((out.gained, out.friends_passed), (1, 1));
    let out = leaderboard_reward(6, vec![r(1, 11, 61_000), r(1, 12, 62_000)], run(60_000), true, 100);
    assert_eq!((out.gained, out.credits, out.friends_passed), (2, 200, 2));
    let out = leaderboard_reward(2, vec![r(1, 11, 9), r(1, 12, 8)], run(10), false, i32::MAX);
    assert_eq!((out.total, out.credits), (2 * i64::from(i32::MAX), -2));
    assert_eq!(leaderboard_reward(3, board, run(1), false, 1), Default::default());
}
