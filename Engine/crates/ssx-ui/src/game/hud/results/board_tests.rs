use super::post_leaderboard;
use crate::game::loc::{Language, Localization};
use crate::game::records::passed::leaderboard_reward;
use crate::game::records::rows::{KIND_FRIEND, KIND_OWN, Row};
use crate::game::ride::LeaderboardStep;
use crate::game::values::{UiValue, UiValues, id};

fn row(kind: u32, entity: u64, value: u32, name: &str) -> Row {
    Row { entity, value, name: name.into(), picture: format!("pic{entity}"), ..Row::new(kind) }
}

fn post(event_type: i64, board: Vec<Row>, run: u32, per: i32) -> (UiValues, LeaderboardStep) {
    let ascending = matches!(event_type, 5..=7);
    let outcome = leaderboard_reward(event_type, board, row(KIND_OWN, 1, run, ""), ascending, per);
    let step = LeaderboardStep { outcome, event_type, per_place: per };
    let mut v = UiValues::new();
    let mut loc = Localization::empty(Language::English);
    post_leaderboard(&mut v, &mut loc, &step, "me");
    (v, step)
}

fn rows(v: &UiValues) -> Vec<crate::game::values::LeaderboardRow> {
    match v.get(id::RESULT_LEADERBOARD_LEADERBOARD) {
        Some(UiValue::Rows(r)) => r.clone(),
        other => panic!("no rows: {other:?}"),
    }
}

#[test]
fn places_gained_list_the_player_then_the_rows_passed() {
    let board = vec![row(KIND_FRIEND, 11, 900, "anna"), row(KIND_FRIEND, 12, 600, "ben"), row(KIND_OWN, 1, 400, "me")];
    let (v, step) = post(0, board, 950, 50);
    assert!(v.bool(id::RESULT_LEADERBOARD_IS_ENABLED));
    assert_eq!(
        (v.int(id::RESULT_LEADERBOARD_TOTAL_PASSED_COUNT), v.int(id::RESULT_LEADERBOARD_TOTAL_REWARD)),
        (2, 100)
    );
    assert_eq!((step.outcome.friends_passed, step.outcome.total), (2, 100));
    let r = rows(&v);
    let seen: Vec<_> =
        r.iter().map(|r| (r.name.as_str(), r.rank, r.is_player, r.player_passed, r.reward.as_str())).collect();
    assert_eq!(
        seen,
        [
            ("me", 1, true, false, "TXT_DOLLAR100"),
            ("anna", 2, false, true, "TXT_DOLLAR100"),
            ("ben", 3, false, true, "TXT_DOLLAR50"),
        ]
    );
    assert_eq!(r[0].icon, "pic1", "the run's row keeps its own picture");
    let passed: Vec<_> = step.outcome.passed_rows().iter().map(|p| (p.kind, p.entity)).collect();
    assert_eq!(passed, [(KIND_FRIEND, 11), (KIND_FRIEND, 12)]);
}

#[test]
fn a_run_short_of_the_best_shows_the_window() {
    let board = vec![row(KIND_FRIEND, 11, 900, "anna"), row(KIND_OWN, 1, 700, "me"), row(KIND_FRIEND, 12, 600, "ben")];
    let (v, step) = post(0, board, 650, 50);
    assert!(v.bool(id::RESULT_LEADERBOARD_IS_ENABLED) && !step.outcome.with_places);
    assert_eq!((v.int(id::RESULT_LEADERBOARD_TOTAL_PASSED_COUNT), v.int(id::RESULT_LEADERBOARD_TOTAL_REWARD)), (0, 0));
    let seen: Vec<_> = rows(&v).iter().map(|r| (r.name.clone(), r.rank, r.medal, r.player_passed)).collect();
    let expect = [("anna", 1, -1, false), ("me", 2, -1, false), ("ben", 3, -1, false)];
    assert_eq!(seen, expect.map(|(n, k, m, p)| (n.to_string(), k, m, p)));
    assert!(step.outcome.passed_rows().is_empty());
}

#[test]
fn races_rank_by_the_lower_time_and_other_types_turn_the_board_off() {
    let board = vec![row(KIND_FRIEND, 11, 60_000, "anna"), row(KIND_OWN, 1, 65_000, "me")];
    let (v, step) = post(6, board.clone(), 59_000, 30);
    assert_eq!((step.outcome.gained, v.int(id::RESULT_LEADERBOARD_TOTAL_REWARD)), (1, 30));
    for t in [3, 8] {
        let (v, step) = post(t, board.clone(), 1, 30);
        assert!(!step.outcome.enabled && !v.bool(id::RESULT_LEADERBOARD_IS_ENABLED));
        assert!(!v.written(id::RESULT_LEADERBOARD_LEADERBOARD), "type {t}: no rows written");
    }
}
