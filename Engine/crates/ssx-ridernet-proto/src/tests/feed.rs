use super::samples::{equipment_update, explore_record, finished, wall_contents, wall_post};
use super::{id, worst_text};
use crate::activityfeed::{MAX_BODY_BYTES, MAX_TITLE_BYTES, WallContent, WallPost};
use crate::notifications::{self, Notification, Poll, PollAnswer, Queued};
use crate::wall::{self, EquipmentStat};
use crate::{Component, DropKey, Endpoint, Validate};

fn worst(content: WallContent) -> WallPost {
    WallPost {
        sender: id(i64::MAX as u64),
        name: Some(super::worst_name(1)),
        post: super::samples::post_id(u32::MAX - 1),
        time: u32::MAX,
        title: worst_text(MAX_TITLE_BYTES, 1),
        body: worst_text(MAX_BODY_BYTES, 1),
        unk_stat: 3,
        content,
    }
}

fn widest() -> [WallContent; 2] {
    let mut record = explore_record();
    record.drop = DropKey(u32::MAX);
    record.unk_pscr = u32::MAX;
    record.unk_scr = u32::MAX;
    record.unk_ghst = i32::MIN;
    record.unk_ewid = u32::MAX;
    record.unk_past = (0..wall::MAX_PAST as u64).map(|n| id(i64::MAX as u64 - n)).collect();
    let mut update = equipment_update();
    update.unk_ewid = Some(u32::MAX - 1);
    update.unk_stat = vec![EquipmentStat { unk_type: u8::MAX, unk_valu: u8::MAX }; wall::MAX_EQUIPMENT_STATS];
    update.unk_name = wall::NameInfo { unk_name: i32::MIN, unk_desc: i32::MIN, unk_stat: i32::MIN, unk_equp: i32::MIN };
    update.unk_fein = wall::FeInfo { unk_cost: wall::MAX_EQUIPMENT_COST, unk_lvl: u32::MAX, unk_rare: u32::MAX };
    [WallContent::ExploreRecord(record), WallContent::EquipmentUpdate(update)]
}

#[test]
fn a_post_is_activityfeed_notification_1() {
    for content in wall_contents() {
        let notification = Notification::ServerActivity(wall_post(7, content));
        assert_eq!((notification.component(), notification.id()), (Component::ActivityFeed, 1));
        assert_eq!(notification.kind(), "server_activity");
        let json = serde_json::to_value(&notification).expect("writes");
        assert_eq!(json.as_object().and_then(|o| o.keys().next().cloned()).as_deref(), Some("server_activity"));
        let bytes = notification.to_json().expect("written");
        assert_eq!(Notification::from_json(&bytes).ok().as_ref(), Some(&notification));
    }
}

#[test]
fn an_invalid_post_is_never_written_nor_read() {
    let mut post = wall_post(7, WallContent::LiveEventFinished(finished()));
    post.title = "x".repeat(MAX_TITLE_BYTES + 1);
    let notification = Notification::ServerActivity(post.clone());
    assert!(notification.to_json().is_err());
    let raw = serde_json::to_vec(&notification).expect("serde writes it");
    assert!(Notification::from_json(&raw).is_err());
    post.title = "line\nbreak".to_owned();
    assert!(Notification::ServerActivity(post.clone()).validate().is_err());
    post.title = String::new();
    post.unk_stat = 4;
    assert!(Notification::ServerActivity(post).validate().is_err());
    let post = |id: &str, extra: &str| {
        let fields = r#""time":0,"title":"","body":"","unk_stat":0,"content":"message""#;
        format!(r#"{{"server_activity":{{"sender":1,"post":{id},{fields}{extra}}}}}"#)
    };
    assert!(Notification::from_json(post("1", "").as_bytes()).is_ok());
    assert!(Notification::from_json(post("1", r#","flag":1"#).as_bytes()).is_err());
    let named = Notification::from_json(post("1", r#","name":"Rider_1""#).as_bytes());
    let Ok(Notification::ServerActivity(named)) = named else { panic!("a named post is read: {named:?}") };
    assert_eq!(named.name.as_ref().map(crate::AccountName::as_str), Some("Rider_1"));
    for bad in [r#""""#, r#""abcdefghijklmnopq""#, r#""a\nb""#, "1"] {
        let raw = post("1", &format!(r#","name":{bad}"#));
        assert!(Notification::from_json(raw.as_bytes()).is_err(), "{bad}");
    }
    let unnamed = Notification::ServerActivity(wall_post(7, WallContent::Message));
    let written = String::from_utf8(unnamed.to_json().expect("written")).expect("UTF-8");
    assert!(!written.contains("\"name\""), "an absent name is not written: {written}");
    assert!(Notification::from_json(post("4294967295", "").as_bytes()).is_err());
}

#[test]
fn the_largest_post_fits_one_notification_and_a_full_poll() {
    let mut largest = 0;
    for content in widest() {
        let notification = Notification::ServerActivity(worst(content));
        let bytes = notification.to_json().expect("the largest post is written as a notification");
        assert_eq!(Notification::from_json(&bytes).ok().as_ref(), Some(&notification));
        largest = largest.max(bytes.len());
        let one = Queued { seq: notifications::MAX_SEQ, notification };
        let full = PollAnswer {
            items: vec![one; notifications::MAX_ITEMS],
            next_poll_ms: 1_000,
            connection: notifications::MAX_SEQ,
        };
        let answer = serde_json::to_vec(&full).expect("writes");
        assert!(answer.len() <= Poll::MAX_RESPONSE_BYTES, "{}", answer.len());
    }
    // the PORT(choice) at MAX_NOTIFICATION_BYTES names LiveEvents' EventOver (4 176 bytes) as the largest
    assert_eq!(largest, 2_753);
    assert!(largest < 4_176);
}

#[test]
fn an_event_result_pays_at_most_the_largest_pot() {
    use crate::Reason;
    use crate::activityfeed::WallPosts;
    use crate::liveevents::MAX_POOL;
    let result = |earned: u32| WallContent::LiveEventFinished(wall::LiveEventFinished { earned, ..finished() });
    let most = u32::try_from(MAX_POOL).expect("fits");
    assert_eq!(Notification::ServerActivity(wall_post(7, result(most))).validate(), Ok(()));
    for earned in [most + 1, u32::MAX] {
        let pushed = Notification::ServerActivity(wall_post(7, result(earned)));
        assert_eq!(pushed.validate().map_err(|e| e.reason), Err(Reason::OutOfRange), "{earned}");
        let raw = serde_json::to_vec(&pushed).expect("serde writes it");
        assert!(Notification::from_json(&raw).is_err(), "{earned}");
        assert!(WallPosts { posts: vec![wall_post(1, result(earned))] }.validate().is_err(), "{earned}");
    }
}

#[test]
fn an_equipment_update_costs_at_most_an_int() {
    use crate::Reason;
    use crate::activityfeed::{OutgoingPost, WallPosts};
    use crate::wall::MAX_EQUIPMENT_COST;
    let costing = |unk_cost: u32| {
        let mut update = equipment_update();
        update.unk_fein.unk_cost = unk_cost;
        update
    };
    assert_eq!(MAX_EQUIPMENT_COST, 0x7FFF_FFFF);
    for cost in [0, MAX_EQUIPMENT_COST] {
        let pushed = Notification::ServerActivity(wall_post(7, WallContent::EquipmentUpdate(costing(cost))));
        assert_eq!(pushed.validate(), Ok(()), "{cost:#x}");
    }
    for cost in [MAX_EQUIPMENT_COST + 1, 0xC000_0000, u32::MAX] {
        let content = WallContent::EquipmentUpdate(costing(cost));
        let pushed = Notification::ServerActivity(wall_post(7, content.clone()));
        assert_eq!(pushed.validate().map_err(|e| e.reason), Err(Reason::OutOfRange), "{cost:#x}");
        let raw = serde_json::to_vec(&pushed).expect("serde writes it");
        assert!(Notification::from_json(&raw).is_err(), "{cost:#x}");
        assert!(WallPosts { posts: vec![wall_post(1, content)] }.validate().is_err(), "{cost:#x}");
        assert!(OutgoingPost::EquipmentUpdate(costing(cost)).validate().is_err(), "{cost:#x}");
    }
}

#[test]
fn a_payload_of_another_class_or_with_a_field_missing_is_refused() {
    let post = |content: &str| {
        let fields = r#""sender":1,"post":5,"time":0,"title":"t","body":"b","unk_stat":0"#;
        format!(r#"{{"server_activity":{{{fields},"content":{content}}}}}"#)
    };
    let read = |content: &str| Notification::from_json(post(content).as_bytes());
    let Ok(Notification::ServerActivity(ok)) = read(r#"{"unk_03ff":{"drop":81,"mode":2}}"#) else {
        panic!("a generic drop is read as 0x3FF's payload")
    };
    assert_eq!(ok.content, WallContent::Unk03FF(wall::GenericDrop { drop: DropKey(81), mode: 2 }));
    let record = r#"{"drop":81,"unk_pscr":1,"unk_scr":2,"unk_ghst":-1,"unk_past":[],"unk_ewid":0}"#;
    assert!(read(&format!(r#"{{"explore_record":{record}}}"#)).is_ok());
    for bad in [
        format!(r#"{{"unk_03ff":{record}}}"#),
        r#"{"explore_record":{"drop":81,"mode":2}}"#.to_owned(),
        r#"{"unk_03ff":{"drop":81}}"#.to_owned(),
        r#"{"unk_03ff":{"drop":81,"mode":-1}}"#.to_owned(),
        r#"{"explore_record":{"drop":81,"unk_pscr":1,"unk_scr":2,"unk_ghst":-1,"unk_past":[]}}"#.to_owned(),
        r#"{"explore_record":{"drop":81,"unk_pscr":1,"unk_scr":4294967296,"unk_ghst":-1,"unk_past":[],"unk_ewid":0}}"#
            .to_owned(),
        r#"{"unk_03ff":{"drop":81,"mode":2},"explore_record":{"drop":81,"mode":2}}"#.to_owned(),
    ] {
        assert!(read(&bad).is_err(), "{bad}");
    }
}
