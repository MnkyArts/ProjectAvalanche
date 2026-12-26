use ssx_ridernet_proto::activityfeed::{
    GAME_UPDATE_SLOTS, GameUpdateDesc, GameUpdateDescriptions, GameUpdateDescsRequest, GetGameUpdateDescs,
    MAX_GAME_UPDATE_TITLE_BYTES,
};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{Endpoint, OnlineError};

use super::game_updates::GameUpdates;
use super::wall::Wall;

const EN_US: u32 = 0x656E_5553;

fn desc(text: &str, time: u32) -> GameUpdateDesc {
    GameUpdateDesc { text: text.into(), time }
}

fn answer(descriptions: Vec<GameUpdateDesc>) -> GameUpdateDescriptions {
    GameUpdateDescriptions { body: "body".into(), descriptions, image: "img.dds".into(), title: "title".into() }
}

fn filled() -> GameUpdates {
    let mut u = GameUpdates::default();
    u.complete(Ok(&answer(vec![desc("old", 7)])));
    assert_eq!((u.time, u.descriptions.len()), (7, 1));
    u
}

#[test]
fn an_answer_with_entries_is_kept() {
    let mut u = filled();
    u.complete(Ok(&answer(vec![desc("a", 5), desc("b", 9), desc("c", 2)])));
    assert_eq!((u.title.as_str(), u.body.as_str(), u.image.as_str()), ("title", "body", "img.dds"));
    assert_eq!(u.descriptions, ["a", "b", "c"]);
    assert_eq!(u.time, 9, "the greatest TIME, not the last");
    u.complete(Ok(&answer(vec![desc("a", 1), desc("b", u32::MAX)])));
    assert_eq!(u.time, u32::MAX);
}

#[test]
fn an_error_or_an_empty_list_leaves_the_feed_empty() {
    let mut u = filled();
    u.complete(Err(&OnlineError::TimedOut));
    assert_eq!(u, GameUpdates::default());
    let mut u = filled();
    u.complete(Ok(&answer(Vec::new())));
    assert_eq!(u, GameUpdates::default(), "no GUDL entry: not even the strings");
}

#[test]
fn only_the_first_fifteen_entries_are_walked() {
    let mut list: Vec<GameUpdateDesc> = (0..GAME_UPDATE_SLOTS as u32).map(|i| desc(&format!("d{i}"), i)).collect();
    list.push(desc("late", 1_000));
    let mut u = GameUpdates::default();
    u.complete(Ok(&answer(list)));
    assert_eq!(u.descriptions.len(), GAME_UPDATE_SLOTS);
    assert_eq!(u.descriptions.last().map(String::as_str), Some("d14"));
    assert_eq!(u.time, 14, "the 16th's time is not compared");
}

#[test]
fn the_wall_clears_then_sends_and_stores_the_answer() {
    let mut online = Scripted::new();
    online.answer::<GetGameUpdateDescs>(&answer(vec![desc("new", 3)]), 1).expect("scripted");
    let mut wall = Wall::default();
    wall.game_updates = filled();
    wall.request_game_updates(&mut online, EN_US);
    assert_eq!(wall.game_updates, GameUpdates::default(), "cleared at the send");
    assert!(wall.in_flight());
    let sent = &online.sent()[0];
    assert_eq!((sent.path, sent.timeout_ms), (GetGameUpdateDescs::PATH, 10_000));
    let request = online.sent_request::<GetGameUpdateDescs>(0).expect("sent").expect("decoded");
    assert_eq!(request, GameUpdateDescsRequest { lang: EN_US });
    wall.poll(&mut online);
    assert_eq!(wall.game_updates, GameUpdates::default(), "not answered yet");
    wall.poll(&mut online);
    assert_eq!((wall.game_updates.descriptions.as_slice(), wall.game_updates.time), (&["new".to_string()][..], 3));
    assert!(!wall.in_flight());
}

#[test]
fn hostile_answers_leave_the_feed_empty() {
    let long = "x".repeat(MAX_GAME_UPDATE_TITLE_BYTES + 1);
    let many: Vec<_> = (0..65).map(|i| serde_json::json!({"text": "d", "time": i})).collect();
    let bodies = [
        serde_json::json!({"body": "", "descriptions": [{"text": "d", "time": 1}], "image": "", "title": long}),
        serde_json::json!({"body": "\u{7}", "descriptions": [{"text": "d", "time": 1}], "image": "", "title": ""}),
        serde_json::json!({"body": "", "descriptions": [{"text": "d", "time": -1}], "image": "", "title": ""}),
        serde_json::json!({"body": "", "descriptions": [], "image": "", "title": "", "extra": 1}),
        serde_json::json!({"body": "", "descriptions": many, "image": "", "title": ""}),
    ];
    for body in bodies {
        let mut online = Scripted::new();
        online.answer_bytes(GetGameUpdateDescs::PATH, body.to_string().into_bytes(), 0);
        let mut wall = Wall::default();
        wall.request_game_updates(&mut online, EN_US);
        wall.game_updates = filled();
        wall.poll(&mut online);
        assert_eq!(wall.game_updates, GameUpdates::default(), "{body}");
        assert!(!wall.in_flight());
    }
}

#[test]
fn the_cancel_drops_the_request() {
    let mut online = Scripted::new();
    let mut wall = Wall::default();
    wall.request_game_updates(&mut online, EN_US);
    assert!(wall.in_flight());
    wall.cancel(&mut online);
    assert!(!wall.in_flight());
    assert_eq!(online.in_flight(), 0);
}
