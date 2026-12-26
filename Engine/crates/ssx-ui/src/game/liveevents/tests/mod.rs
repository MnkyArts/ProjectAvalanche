mod disconnect;
mod front;
mod hostile;
mod manager;
mod presentation;
mod pushed;
mod results_screen;
mod ride_end;
mod screen;
mod top_friends;

use ssx_ridernet_proto::AccountName;
use ssx_ridernet_proto::liveevents::{BracketInfo, BracketPlayer};

use super::brackets::{self, NONE, Row};
use super::clock::{self, Style, Timing};
use crate::game::loc::{Language, Localization};

fn player(name: &str, score: Option<u32>) -> BracketPlayer {
    let name = (!name.is_empty()).then(|| AccountName::try_from(name.to_owned()).expect("a name"));
    BracketPlayer { name, ghost: None, score, account: None }
}

fn trick_brackets() -> Vec<BracketInfo> {
    let b = |pot, top: (&str, u32), btm: (&str, u32)| BracketInfo {
        pot,
        top: player(top.0, Some(top.1)),
        bottom: player(btm.0, Some(btm.1)),
    };
    vec![b(5000, ("ann", 1000), ("bob", 800)), b(2000, ("cid", 700), ("dan", 500)), b(500, ("eve", 400), ("fay", 100))]
}

#[test]
fn comparators_test_none_first() {
    assert!(brackets::at_least(false, NONE, NONE));
    assert!(brackets::at_least(true, 5, NONE));
    assert!(!brackets::at_least(true, NONE, 5));
    assert!(brackets::at_least(true, 5, 5) && brackets::at_least(false, 5, 5));
    assert!(brackets::at_least(true, 4, 5) && !brackets::at_least(false, 4, 5));
    assert!(!brackets::beats(true, NONE, NONE));
    assert!(brackets::beats(false, 1, NONE));
    assert!(!brackets::beats(true, 5, 5) && !brackets::beats(false, 5, 5));
    assert!(brackets::beats(true, 4, 5) && brackets::beats(false, 6, 5));
}

#[test]
fn bracket_of_follows_0x8241c818() {
    let b = trick_brackets();
    assert_eq!(brackets::bracket_of(false, &b, NONE), NONE);
    assert_eq!(brackets::bracket_of(false, &[], 900), NONE);
    assert_eq!(brackets::bracket_of(false, &b, 1200), 0, "beats the first TOP");
    assert_eq!(brackets::bracket_of(false, &b, 1000), 0);
    assert_eq!(brackets::bracket_of(false, &b, 800), 0);
    assert_eq!(brackets::bracket_of(false, &b, 600), 1);
    assert_eq!(brackets::bracket_of(false, &b, 750), 3, "between two brackets: the count");
    assert_eq!(brackets::bracket_of(false, &b, 50), 3);
}

#[test]
fn next_bracket_and_its_guard() {
    let b = trick_brackets();
    let first = brackets::next(false, &b, 0, 900, 5000).expect("the first");
    assert_eq!(first, brackets::Next { bracket: 0, score: 900, earnings: 5000 });
    assert_eq!(brackets::next(false, &b, 2, 300, 500), Some(brackets::Next { bracket: 1, score: 500, earnings: 2000 }));
    let mut holes = trick_brackets();
    holes[0].bottom.score = None;
    assert_eq!(brackets::next(false, &holes, 1, 600, 2000), None);
}

#[test]
fn rows_place_the_player() {
    let b = trick_brackets();
    let names = |rows: &[Row]| rows.iter().map(|r| (r.name.clone(), r.bracket)).collect::<Vec<_>>();
    let unplaced = brackets::player_rows(&b, NONE, NONE, "me");
    assert_eq!(names(&unplaced), [("bob".into(), 0), ("dan".into(), 1), ("fay".into(), 2), ("me".into(), -1)]);
    assert_eq!((unplaced[3].score, unplaced[3].pot), (0, 0));
    let second = brackets::player_rows(&b, 1, 600, "me");
    assert_eq!(names(&second), [("bob".into(), 0), ("me".into(), 1), ("eve".into(), 2)]);
    let first = brackets::player_rows(&b, 0, 900, "me");
    assert_eq!(names(&first), [("ann".into(), 0), ("me".into(), 0), ("cid".into(), 1), ("eve".into(), 2)]);
    let at_top = brackets::player_rows(&b, 0, 1000, "me");
    assert_eq!(names(&at_top)[0], ("me".into(), 0), "the player's best is the TOP's score: no TOP row");
    let ladder = brackets::ladder(&b);
    assert_eq!(brackets::projected(false, &ladder, 600), 1);
    assert_eq!(brackets::projected(true, &ladder, 600), 0);
}

#[test]
fn leader_follows_0x8242d6d0() {
    let b = trick_brackets();
    assert!(brackets::leader(false, &[], 5).is_none());
    assert_eq!(brackets::leader(false, &b, NONE).map(|l| l.score), Some(Some(100)), "no best: the last BTM");
    assert_eq!(brackets::leader(false, &b, 900).map(|l| l.score), Some(Some(1000)), "in the first: its TOP");
    assert_eq!(brackets::leader(false, &b, 600).map(|l| l.score), Some(Some(800)), "the BTM above");
    assert_eq!(brackets::leader(false, &b, 1200).map(|l| l.score), Some(Some(100)), "beats every TOP: the last BTM");
}

#[test]
fn clock_parts() {
    assert_eq!(clock::remaining_ms(100, 40), 60_000);
    assert_eq!(clock::remaining_ms(100, 100), 0);
    assert_eq!(clock::remaining_ms(5_000_000, 0), 5_000_000u32.wrapping_mul(1000), "the 32-bit product");
    assert_eq!(clock::state(0, 1000), 0);
    assert_eq!(clock::state(50, 1000), 1);
    assert_eq!(clock::state(200, 1000), 2);
    assert_eq!(clock::state(201, 1000), 3);
    assert_eq!((clock::state(1, 0), clock::state(0, 0)), (3, 0), "no duration");
    let mut loc = Localization::empty(Language::English);
    let w = "TXT_LE_RESULTS_TIME_W_SHORT_LOW";
    let d = "TXT_LE_RESULTS_TIME_D_SHORT_LOW";
    let h = "TXT_LE_RESULTS_TIME_H_SHORT_LOW";
    let m = "TXT_LE_RESULTS_TIME_M_SHORT_LOW";
    let s = "TXT_LE_RESULTS_TIME_S_SHORT_LOW";
    assert_eq!(clock::countdown(&mut loc, 90_500, Style::Both), format!("1{m} 30{s}"));
    assert_eq!(clock::countdown(&mut loc, 3 * 3_600_000 + 60_000, Style::Both), format!("3{h} 1{m}"));
    assert_eq!(clock::countdown(&mut loc, 2 * 86_400_000 + 3_600_000, Style::Both), format!("2{d} 0{h}"));
    assert_eq!(clock::countdown(&mut loc, 604_800_000 + 86_400_000, Style::Both), format!("1{w} 1{d}"));
    assert_eq!(clock::countdown(&mut loc, 59_000, Style::Short), format!("0{m}"));
}

#[test]
fn timing_estimate() {
    let mut t = Timing::default();
    t.sent(1000);
    t.answered(60_000, 1400);
    assert_eq!(t.estimate, Some(59_800));
    assert_eq!(t.left(2400), Some(58_800));
}
