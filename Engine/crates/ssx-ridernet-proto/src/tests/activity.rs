use super::samples::{
    equipment_update, event, explore_record, finished, generic_drop, joined, outgoing_posts, post_id, wall_contents,
    wall_post, wall_query,
};
use super::{fits, id, reason, refuses_unknown_field, round_trip, worst_text};
use crate::activityfeed::*;
use crate::wall::{self, EquipmentStat, LiveEventStartedCompeting};
use crate::{DropKey, Empty, Endpoint, Reason, Validate};

fn while_out() -> WhileOut {
    WhileOut { unk_gwin: 250, unk_gchl: 1, unk_gern: 4_000, unk_leea: 300, unk_gcea: 120 }
}

#[test]
fn every_command_round_trips() {
    round_trip::<PeekWhileOut>(&Empty {}, &while_out());
    round_trip::<Withdraw>(&while_out(), &while_out());
    for request in outgoing_posts() {
        round_trip::<PostToWall>(&request, &PostAnswer { post: post_id(5) });
    }
    let posts = WallPosts { posts: wall_contents().into_iter().zip(1..).map(|(c, n)| wall_post(n, c)).collect() };
    round_trip::<GetWallPosts>(&wall_query(), &posts);
    round_trip::<DeleteWallPosts>(&PostRef { post: post_id(5) }, &Empty {});
    let notice =
        NoticeRequest { notice: LiveEventStartedCompeting { event: event(42), character: 9 }, targets: vec![id(4)] };
    round_trip::<PostNotification>(&notice, &Empty {});
    round_trip::<GetDevWalls>(&Empty {}, &DevWalls { walls: vec![id(1), id(2)] });
    round_trip::<TouchWallPost>(&PostRef { post: post_id(0) }, &Empty {});
}

#[test]
fn unknown_fields_are_refused() {
    refuses_unknown_field(&while_out(), &[]);
    let paths: [&[&str]; 5] = [
        &["post", "like_it"],
        &["post", "explore_record"],
        &["post", "geotag_placed"],
        &["post", "live_event_joined"],
        &["post", "equipment_update"],
    ];
    for (request, path) in outgoing_posts().iter().zip(paths) {
        refuses_unknown_field(request, &[]);
        refuses_unknown_field(request, path);
    }
    let update = PostRequest { post: OutgoingPost::EquipmentUpdate(equipment_update()), targets: Vec::new() };
    for path in [&["unk_stat", "0"][..], &["unk_name"], &["unk_fein"]] {
        let full: Vec<&str> = ["post", "equipment_update"].into_iter().chain(path.iter().copied()).collect();
        refuses_unknown_field(&update, &full);
    }
    refuses_unknown_field(&PostAnswer { post: post_id(1) }, &[]);
    refuses_unknown_field(&wall_query(), &[]);
    let posts = WallPosts { posts: vec![wall_post(1, WallContent::LiveEventFinished(finished()))] };
    refuses_unknown_field(&posts, &["posts", "0"]);
    refuses_unknown_field(&posts, &["posts", "0", "content", "live_event_finished"]);
    refuses_unknown_field(&PostRef { post: post_id(1) }, &[]);
    let notice =
        NoticeRequest { notice: LiveEventStartedCompeting { event: event(1), character: 0 }, targets: Vec::new() };
    refuses_unknown_field(&notice, &[]);
    refuses_unknown_field(&notice, &["notice"]);
    refuses_unknown_field(&DevWalls { walls: vec![id(1)] }, &[]);
}

#[test]
fn post_types_carry_their_codes() {
    let codes: Vec<u32> = wall_contents().iter().map(|content| content.kind().code()).collect();
    assert_eq!(codes, [0x3F3, 0x3F6, 0x3F9, 0x3FD, 0x3FE, 0x3FF, 0x400, 0x404, 0x406, 0x408, 0x409]);
    let sent: Vec<u32> = outgoing_posts().iter().map(|request| request.post.kind().code()).collect();
    assert_eq!(sent, [0x3F9, 0x3FD, 0x400, 0x406, 0x409]);
    for request in outgoing_posts() {
        let kind = request.post.kind();
        assert_eq!(WallContent::from(request.post).kind(), kind, "a written post comes back as its type");
    }
    assert_eq!(serde_json::to_string(&PostType::Unk03F6).ok().as_deref(), Some(r#""unk_03f6""#));
    let refused = r#"{"post":{"message":null},"targets":[]}"#;
    assert!(crate::decode_request::<PostToWall>(refused.as_bytes()).is_err(), "the game never writes 0x3F3");
    let mismatched = r#"{"post":{"geotag_placed":{"drop":1,"mode":2,"event":3}},"targets":[]}"#;
    let fine = r#"{"post":{"geotag_placed":{"drop":1,"mode":2}},"targets":[]}"#;
    assert!(crate::decode_request::<PostToWall>(fine.as_bytes()).is_ok(), "the same post without the field");
    assert!(crate::decode_request::<PostToWall>(mismatched.as_bytes()).is_err());
    assert!(PostId::new(u32::MAX).is_none(), "0xFFFFFFFF is the game's no-post");
    assert!(serde_json::from_str::<PostRef>(r#"{"post":4294967295}"#).is_err());
}

#[test]
fn wall_limits() {
    let query = |types: Vec<PostType>| WallQuery { types, ..wall_query() };
    assert!(matches!(reason(&query(Vec::new())), Reason::TooFew { .. }));
    let four = vec![PostType::LikeIt, PostType::Message, PostType::Unk03FE, PostType::Unk03FF];
    assert!(matches!(reason(&query(four)), Reason::TooMany { max: MAX_QUERY_TYPES, .. }));
    assert!(matches!(reason(&query(vec![PostType::LikeIt, PostType::LikeIt])), Reason::Inconsistent(_)));
    for (unk_stat, ok) in [(0, true), (1, false), (2, true), (3, false)] {
        assert_eq!(WallQuery { unk_stat, ..wall_query() }.validate().is_ok(), ok, "STAT {unk_stat}");
    }
    for (page_size, ok) in [(10, true), (50, true), (0, false), (11, false), (51, false)] {
        assert_eq!(WallQuery { page_size, ..wall_query() }.validate().is_ok(), ok, "PSIZ {page_size}");
    }
    assert_eq!(WallQuery { page: MAX_PAGE_INDEX, ..wall_query() }.validate(), Ok(()));
    assert_eq!(reason(&WallQuery { page: MAX_PAGE_INDEX + 1, ..wall_query() }), Reason::OutOfRange);

    let content = || WallContent::LikeIt(generic_drop());
    let page = |n: u32| WallPosts { posts: (0..n).map(|m| wall_post(m, content())).collect() };
    assert_eq!(page(MAX_PAGE_SIZE).validate(), Ok(()));
    assert!(matches!(reason(&page(MAX_PAGE_SIZE + 1)), Reason::TooMany { .. }));
    assert!(matches!(
        reason(&WallPosts { posts: vec![wall_post(1, content()), wall_post(1, content())] }),
        Reason::Inconsistent(_)
    ));
    let small = WallQuery { page_size: 10, ..wall_query() };
    assert_eq!(page(10).answers(&small), Ok(()));
    assert!(page(11).answers(&small).is_err(), "more than the page size");
    let other = WallPosts { posts: vec![wall_post(1, WallContent::Message)] };
    assert!(other.answers(&wall_query()).is_err(), "a type the query did not ask for");

    let mut post = wall_post(1, content());
    post.title = "t".repeat(MAX_TITLE_BYTES);
    post.body = "b".repeat(MAX_BODY_BYTES);
    assert_eq!(post.validate(), Ok(()));
    post.title.push('t');
    assert!(matches!(reason(&post), Reason::TooLong { max: MAX_TITLE_BYTES, .. }));
    post.title.pop();
    post.body.push('b');
    assert!(matches!(reason(&post), Reason::TooLong { max: MAX_BODY_BYTES, .. }));
    post.body = "line\nbreak".to_owned();
    assert_eq!(reason(&post), Reason::ControlCharacter);
    let mut post = wall_post(1, content());
    post.unk_stat = 4;
    assert_eq!(reason(&post), Reason::OutOfRange, "the game keeps STAT & 3");

    let walls = |n: u64| DevWalls { walls: (1..=n).map(id).collect() };
    assert_eq!(walls(MAX_DEV_WALLS as u64).validate(), Ok(()));
    assert!(matches!(reason(&walls(MAX_DEV_WALLS as u64 + 1)), Reason::TooMany { .. }));

    let mut record = explore_record();
    record.unk_past = (1..=wall::MAX_PAST as u64).map(id).collect();
    assert_eq!(OutgoingPost::ExploreRecord(record.clone()).validate(), Ok(()));
    record.unk_past.push(id(9_999));
    assert!(matches!(reason(&OutgoingPost::ExploreRecord(record)), Reason::TooMany { .. }));
    let mut update = equipment_update();
    update.unk_stat = vec![EquipmentStat { unk_type: 0, unk_valu: 0 }; wall::MAX_EQUIPMENT_STATS];
    assert_eq!(update.validate(), Ok(()));
    update.unk_stat.push(EquipmentStat { unk_type: 0, unk_valu: 0 });
    assert!(matches!(reason(&update), Reason::TooMany { .. }));
    update.unk_stat.clear();
    update.unk_ewid = Some(u32::MAX);
    assert!(matches!(reason(&update), Reason::Inconsistent(_)));
    let mut joined = joined();
    joined.unk_bscr = Some(u32::MAX);
    assert!(matches!(reason(&joined), Reason::Inconsistent(_)));
}

#[test]
fn the_largest_bodies_fit_their_limits() {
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
    let targets: Vec<_> = (0..MAX_TARGETS as u64).map(|n| id(i64::MAX as u64 - 1_000 - n)).collect();
    for post in [OutgoingPost::ExploreRecord(record.clone()), OutgoingPost::EquipmentUpdate(update.clone())] {
        fits(&PostRequest { post, targets: targets.clone() }, PostToWall::MAX_REQUEST_BYTES);
    }
    let pushed = WallPost {
        sender: id(i64::MAX as u64),
        name: Some(super::worst_name(0)),
        post: post_id(u32::MAX - 1),
        time: u32::MAX,
        title: String::new(),
        body: String::new(),
        unk_stat: 3,
        content: WallContent::ExploreRecord(record.clone()),
    };
    fits(&crate::notifications::Notification::ServerActivity(pushed), crate::notifications::MAX_NOTIFICATION_BYTES);
    let worst = |n: u32, content: WallContent| WallPost {
        sender: id(i64::MAX as u64),
        name: Some(super::worst_name(n as usize)),
        post: post_id(u32::MAX - 1 - n),
        time: u32::MAX,
        title: worst_text(MAX_TITLE_BYTES, n as usize),
        body: worst_text(MAX_BODY_BYTES, n as usize),
        unk_stat: 3,
        content,
    };
    let records =
        WallPosts { posts: (0..MAX_PAGE_SIZE).map(|n| worst(n, WallContent::ExploreRecord(record.clone()))).collect() };
    let size = fits(&records, GetWallPosts::MAX_RESPONSE_BYTES);
    assert!(size > GetWallPosts::MAX_RESPONSE_BYTES / 2, "{size}");
    let updates = WallPosts {
        posts: (0..MAX_PAGE_SIZE).map(|n| worst(n, WallContent::EquipmentUpdate(update.clone()))).collect(),
    };
    fits(&updates, GetWallPosts::MAX_RESPONSE_BYTES);
    let query = WallQuery {
        wall: id(i64::MAX as u64),
        types: vec![PostType::LiveEventStartedCompeting, PostType::LiveEventFinished, PostType::EquipmentUpdate],
        unk_stat: 2,
        page_size: 50,
        page: MAX_PAGE_INDEX,
    };
    fits(&query, GetWallPosts::MAX_REQUEST_BYTES);
    let max =
        WhileOut { unk_gwin: u32::MAX, unk_gchl: u32::MAX, unk_gern: u32::MAX, unk_leea: u32::MAX, unk_gcea: u32::MAX };
    fits(&max, PeekWhileOut::MAX_RESPONSE_BYTES);
    fits(&max, Withdraw::MAX_REQUEST_BYTES);
    fits(
        &DevWalls { walls: (0..MAX_DEV_WALLS as u64).map(|n| id(i64::MAX as u64 - n)).collect() },
        GetDevWalls::MAX_RESPONSE_BYTES,
    );
    let notice =
        NoticeRequest { notice: LiveEventStartedCompeting { event: event(u32::MAX), character: u32::MAX }, targets };
    fits(&notice, PostNotification::MAX_REQUEST_BYTES);
    fits(&PostRef { post: post_id(u32::MAX - 1) }, DeleteWallPosts::MAX_REQUEST_BYTES);
    fits(&PostAnswer { post: post_id(u32::MAX - 1) }, PostToWall::MAX_RESPONSE_BYTES);
}

#[test]
fn a_post_s_targets_are_at_most_100_distinct_accounts() {
    let post = || OutgoingPost::LikeIt(generic_drop());
    let request = |targets| PostRequest { post: post(), targets };
    let notice =
        |targets| NoticeRequest { notice: LiveEventStartedCompeting { event: event(1), character: 2 }, targets };
    let full: Vec<_> = (1..=MAX_TARGETS as u64).map(id).collect();
    assert_eq!(MAX_TARGETS, 100);
    assert_eq!(request(Vec::new()).validate(), Ok(()), "no friend online");
    assert_eq!(request(full.clone()).validate(), Ok(()));
    assert_eq!(notice(full.clone()).validate(), Ok(()));
    let mut over = full.clone();
    over.push(id(101));
    assert_eq!(reason(&request(over.clone())), Reason::TooMany { max: 100, got: 101 });
    assert_eq!(reason(&notice(over)), Reason::TooMany { max: 100, got: 101 });
    let twice = vec![id(5), id(6), id(5)];
    assert!(matches!(reason(&request(twice.clone())), Reason::Inconsistent(_)));
    assert!(matches!(reason(&notice(twice)), Reason::Inconsistent(_)));
    let like = r#"{"like_it":{"drop":1,"mode":0}}"#;
    let start = r#"{"event":1,"character":2}"#;
    for targets in ["[0]", "[-1]", "[3,-1]", "[9223372036854775808]", "[1.5]", "null"] {
        let body = format!(r#"{{"post":{like},"targets":{targets}}}"#);
        assert!(crate::decode_request::<PostToWall>(body.as_bytes()).is_err(), "postToWall targets {targets}");
        let body = format!(r#"{{"notice":{start},"targets":{targets}}}"#);
        assert!(crate::decode_request::<PostNotification>(body.as_bytes()).is_err(), "postNotification {targets}");
    }
    let body = format!(r#"{{"post":{like},"targets":[9223372036854775807,1]}}"#);
    assert!(crate::decode_request::<PostToWall>(body.as_bytes()).is_ok(), "EntityId::MAX is an account's id");
    let missing = format!(r#"{{"post":{like}}}"#);
    assert!(crate::decode_request::<PostToWall>(missing.as_bytes()).is_err(), "TGTS is always written");
    let missing = format!(r#"{{"notice":{start}}}"#);
    assert!(crate::decode_request::<PostNotification>(missing.as_bytes()).is_err(), "TGTS is always written");
    let over: Vec<String> = (1..=101).map(|n| n.to_string()).collect();
    let body = format!(r#"{{"post":{like},"targets":[{}]}}"#, over.join(","));
    assert!(crate::decode_request::<PostToWall>(body.as_bytes()).is_err(), "101 targets");
    let body = format!(r#"{{"post":{like},"targets":[4,4]}}"#);
    assert!(crate::decode_request::<PostToWall>(body.as_bytes()).is_err(), "a target twice");
}

#[test]
fn game_update_descs_take_a_packed_lang() {
    let en_us = GameUpdateDescsRequest { lang: 0x656E_5553 };
    let answer = GameUpdateDescriptions {
        body: "b".into(),
        descriptions: vec![GameUpdateDesc { text: "d".into(), time: u32::MAX }],
        image: "i".into(),
        title: "t".into(),
    };
    round_trip::<GetGameUpdateDescs>(&en_us, &answer);
    refuses_unknown_field(&en_us, &[]);
    refuses_unknown_field(&answer, &["descriptions", "0"]);
    for code in [*b"enUS", *b"jaUS", *b"zzZZ", *b"aaAA"] {
        let request = GameUpdateDescsRequest { lang: u32::from_be_bytes(code) };
        assert!(request.validate().is_ok(), "{code:?}");
        fits(&request, GetGameUpdateDescs::MAX_REQUEST_BYTES);
    }
    for code in [*b"ENus", *b"enus", *b"ENUS", *b"en\0\0", *b"e1US", *b"en_S", [0xE9, b'n', b'U', b'S'], [0; 4]] {
        let request = GameUpdateDescsRequest { lang: u32::from_be_bytes(code) };
        assert_eq!(reason(&request), Reason::OutOfRange, "{code:?}");
    }
}
