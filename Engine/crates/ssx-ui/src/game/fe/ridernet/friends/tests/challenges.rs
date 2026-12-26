use ssx_ridernet_proto::stats::{BoardValues, EntityStats, StatColumn, StatGroup};
use ssx_ridernet_proto::{DropKey, EntityId};

use super::*;
use crate::game::challenges::{DAY_S, Since};
use crate::game::fe::globe::{RIVAL_PANEL, write_rival_panel};
use crate::game::friends::screen::STATE_FRIEND;
use crate::game::records::board::Columns;
use crate::game::signin::glue::hub_clock;

const DROP: u32 = 0x0053_5D34;
const ANN: u64 = 10;

const CHALLENGE_FIELDS: [&str; 16] = [
    "strTitle",
    "strBody1",
    "strBody2",
    "strTimer",
    "strReward",
    "isExecutable",
    "isNew",
    "strExecute",
    "isGlobalEvent",
    "strDifficulty",
    "strEquipment",
    "strDropCost",
    "itemId",
    "eventAdvance",
    "eventAdvanceParam",
    "eventBack",
];

fn with_board(s: &mut Screen) {
    let mut e = crate::game::fe::globe::event_record(0, ssx_assets::career::DropType::Explore, 0);
    (e.key, e.drop, e.difficulty) = (DROP, 0x77, 2);
    s.fe.career = ssx_assets::career::CareerDb { events: vec![e], ..Default::default() };
    s.fe.profile
        .explore_scores
        .insert(DROP, ssx_assets::career::profile::ExploreScore { score: 500, ..Default::default() });
    let group = StatGroup {
        columns: ["score", "score_modified_time", "equip_wall_id", "ghostid"]
            .iter()
            .map(|n| StatColumn { name: (*n).into() })
            .collect(),
    };
    let rows = vec![EntityStats {
        entity: EntityId::new(ANN).expect("an id"),
        values: vec!["800".into(), hub_clock().to_string(), u32::MAX.to_string(), "4".into()],
    }];
    assert_eq!(s.fe.boards.keep(DropKey(DROP), &Columns::new(&group), &BoardValues { rows }), Ok(true));
    s.values.set_str(0x22B, "me");
    s.values.set_bool(0xA2, true);
    s.values.set_int(0x231, -1);
}

fn challenge_rows(s: &mut Screen) -> Vec<(Vec<String>, String, String, bool)> {
    let mut lib = crate::display::tests::empty_lib();
    let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
    let mut cx = vm.ctx(&mut lib, &mut player);
    let list = build(&mut s.fe, &mut cx, &mut s.loc, DP_CHALLENGES).expect("the challenges");
    let n = cx.get_member(&list, "length").unwrap_or_default();
    let n = cx.to_number(&n) as usize;
    (0..n)
        .map(|k| {
            let o = cx.get_member(&list, &k.to_string()).unwrap_or_default();
            let names = cx.enumerate(&o).iter().map(|s| s.to_string()).collect();
            let mut text = |name: &str| {
                let v = cx.get_member(&o, name).unwrap_or_default();
                cx.to_string(&v).map(|s| s.to_string()).unwrap_or_default()
            };
            let (title, body) = (text("strTitle"), text("strBody1"));
            let executable = text("isExecutable") == "true";
            (names, title, body, executable)
        })
        .collect()
}

#[test]
fn a_friend_ahead_has_a_challenge_whose_start_makes_her_the_drop_screens_rival() {
    let (mut s, mut fake) = connected();
    with_board(&mut s);
    s.act(&mut fake, "A_ActivityFeedFriendSelectItem", 0.0);
    let table = &s.fe.friend_screen.challenges;
    assert_eq!(table.len(), 1, "{:#?}", s.fe.log);
    assert_eq!((table[0].drop, table[0].friend, table[0].kind, table[0].valid), (DROP, ANN, 0, true));
    assert!(table[0].new, "kept now, after the object's time");
    assert!(s.fe.publish.iter().any(|p| p == DP_CHALLENGES));
    s.fe.publish.clear();
    s.frames(&mut fake, 2);
    assert_eq!(s.fe.publish.iter().filter(|p| *p == DP_CHALLENGES).count(), 2);
    let param = ActionParam {
        fields: [("maxData".to_string(), 4.0), ("unselectableData".to_string(), 2.0)].into(),
        ..ActionParam::default()
    };
    s.call(&mut fake, |fe, env| action(fe, env, "A_ActivityFeedFriendChallengeSetup", &param));
    let rows = challenge_rows(&mut s);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, CHALLENGE_FIELDS.map(String::from));
    assert!(rows[0].1.starts_with("TXT_SCORE_CHALLENGE_COLON"), "{}", rows[0].1);
    assert!(rows[0].2.starts_with("TXT_SCORE_TO_BEAT_COLON"), "{}", rows[0].2);
    assert!(rows[0].3);
    s.act(&mut fake, "A_ActivityFeedFriendChallengeSelectItem", 0.0);
    assert_eq!((s.fe.friend_screen.save_mode, s.fe.friend_screen.challenge_selected), (1, 0));
    assert_eq!(s.values.int(0x231), 0);
    let nothing = ssx_ridernet_proto::activityfeed::WhileOut::default();
    fake.net.answer::<ssx_ridernet_proto::activityfeed::PeekWhileOut>(&nothing, 0).expect("an answer");
    fake.net.answer::<ssx_ridernet_proto::activityfeed::Withdraw>(&nothing, 0).expect("an answer");
    for _ in 0..600 {
        s.call(&mut fake, crate::game::fe::savemgr::update);
        if s.fe.savemgr.take_write().is_some() {
            s.fe.savemgr.written(true);
        }
        if !s.nav.is_empty() {
            break;
        }
    }
    let explore_drop = crate::game::fe::screens::nav_event(0xE).expect("the drop screen's event");
    assert_eq!(s.nav, ["close_activity_feed", explore_drop]);
    assert_eq!((s.values.int(0x10) as u32, s.values.long(0x12) as u64), (DROP, ANN));
    assert_eq!((s.fe.screen, s.fe.game_mode, s.fe.menu_selection, s.fe.globe.drop), (0xE, 0, 0, DROP));
    assert_eq!(s.values.int(0xB3), 3);
    s.call(&mut fake, |fe, env| write_rival_panel(fe, env, DROP));
    let panel = s.values.rival(RIVAL_PANEL).expect("the panel");
    assert_eq!((panel.rival_name.as_str(), panel.personal_best, panel.target), ("ann", false, 800));
    assert_eq!(s.fe.explore_list.friend(DROP).map(|r| r.entity), Some(ANN));
}

#[test]
fn the_back_empties_the_table_and_a_friend_behind_has_no_challenge() {
    let (mut s, mut fake) = connected();
    with_board(&mut s);
    s.act(&mut fake, "A_ActivityFeedFriendSelectItem", 0.0);
    assert_eq!(s.fe.friend_screen.challenges.len(), 1);
    s.act(&mut fake, "A_ActivityFeedFriendChallengeBack", 0.0);
    assert!(s.fe.friend_screen.challenges.is_empty());
    assert_eq!((s.fe.friend_screen.challenge_max, s.fe.friend_screen.challenge_start), (0, 0));
    assert!(challenge_rows(&mut s).is_empty());
    s.act(&mut fake, "A_ActivityFeedFriendChallengeSelectItem", 0.0);
    assert_eq!(s.fe.friend_screen.save_mode, 0, "no entry at +0xA8: no save");
    s.fe.profile.explore_scores.get_mut(&DROP).expect("the best").score = 900;
    s.act(&mut fake, "A_ActivityFeedFriendSelectItem", 0.0);
    assert!(s.fe.friend_screen.challenges.is_empty());
}

#[test]
fn the_rows_count_a_friend_s_challenges_at_the_activation_and_after_a_sync_s_refresh() {
    let before = hub_clock();
    let (mut s, mut fake) = connected();
    let Since(since) = s.fe.recommend.since;
    assert!(since != 0 && since <= hub_clock() - DAY_S && since >= before - DAY_S, "+0x1CC a day back: {since}");
    with_board(&mut s);
    s.call(&mut fake, |fe, env| fe.deactivate(env, "activityfeedfriend", PAGE_VIEW_MODEL));
    s.call(&mut fake, |fe, env| fe.activate(env, "activityfeedfriend", PAGE_VIEW_MODEL));
    assert_eq!(s.fe.recommend.since, Since(since), "kept once made");
    let counts = |s: &Screen| -> Vec<(u64, i32, i32, i32)> {
        s.fe.friends.records.iter().map(|r| (r.id, r.state, r.challenges, r.new_challenges)).collect()
    };
    assert_eq!(counts(&s), [(ANN, STATE_FRIEND, 1, 1), (30, STATE_FRIEND, 0, 0), (50, 2, 0, 0)]);
    let came = ListUpdate {
        list: FriendList::Friends,
        updates: vec![MemberUpdate { update: ListUpdateType::Add, member: member(50, "pia") }],
    };
    let lists = FriendLists { friends: vec![member(30, "zed"), member(10, "ann"), member(50, "pia")], pending: vec![] };
    answer_sync(&mut fake.net, &lists);
    assert!(fake.table.dispatch(Notification::ListMembersUpdated(came)));
    s.frames(&mut fake, 3);
    assert!(!s.fe.friends.refresh_due());
    assert_eq!(counts(&s), [(ANN, STATE_FRIEND, 1, 1), (30, STATE_FRIEND, 0, 0), (50, STATE_FRIEND, 0, 0)]);
}

const CUSTOM: u32 = 0x00C0_0001;
const PEAK: u32 = 0x0BEE_0001;

fn with_custom_event(s: &mut Screen) {
    with_board(s);
    let mut e = crate::game::fe::globe::event_record(2, ssx_assets::career::DropType::Custom, 0);
    (e.key, e.drop, e.difficulty, e.peak_ref) = (CUSTOM, 0x78, 3, PEAK);
    s.fe.career.events.push(e);
    s.fe.career.peaks.push(ssx_assets::career::Peak {
        key: PEAK,
        name: String::new(),
        range: 0x0BEE_0000,
        title: String::new(),
        info: String::new(),
        image: String::new(),
        selectable: true,
        campaign_type: 0,
        unk_flag: false,
        unk_floats: [0.0; 3],
    });
    s.fe.drop_db = crate::game::drop_db::DropDb::of(&s.fe.career);
    assert_eq!(s.fe.drop_db.query_career(&s.fe.career, 3), [CUSTOM]);
    s.now = hub_clock();
    let mut event =
        crate::game::liveevents::cache::Entry::new(ssx_ridernet_proto::liveevents::EventId::new(5).expect("an event"));
    event.drop = crate::game::liveevents::drops::DropHandle { collection: CUSTOM, run_time: false, word: 0x78 };
    (event.ends_at, event.pool, event.entry_fee) = (s.now + 7200, 40_000, 250);
    event.friends.insert(EntityId::new(ANN).expect("an id"), 12_345);
    s.events.entries.push(event);
    s.events.answered = true;
    s.values.set_bool(0xA3, true);
}

#[test]
fn a_friends_custom_event_is_counted_listed_first_refreshed_and_started() {
    let (mut s, mut fake) = connected();
    with_custom_event(&mut s);
    s.call(&mut fake, |fe, env| fe.deactivate(env, "activityfeedfriend", PAGE_VIEW_MODEL));
    s.call(&mut fake, |fe, env| fe.activate(env, "activityfeedfriend", PAGE_VIEW_MODEL));
    let ann = s.fe.friends.records.iter().find(|r| r.id == ANN).expect("ann's record").clone();
    assert_eq!((ann.challenges, ann.new_challenges, ann.events), (1, 1, 1));
    let zed = s.fe.friends.records.iter().find(|r| r.id == 30).expect("zed's record");
    assert_eq!(zed.events, 0, "not in the event's member map");
    s.act(&mut fake, "A_ActivityFeedFriendHighlightItem", 0.0);
    {
        let mut lib = crate::display::tests::empty_lib();
        let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
        let mut cx = vm.ctx(&mut lib, &mut player);
        build(&mut s.fe, &mut cx, &mut s.loc, DP_DETAILS).expect("the details");
    }
    assert_eq!(s.detail("strItem"), Some(Field::Text("ann".into())));
    assert_eq!(s.detail("numActiveGlobalEvents"), Some(Field::Number(1)));
    assert_eq!(s.detail("numChallenges"), Some(Field::Number(1)));
    assert_eq!(s.detail("numNewChallenges"), Some(Field::Number(1)));

    s.act(&mut fake, "A_ActivityFeedFriendSelectItem", 0.0);
    let table = s.fe.friend_screen.challenges.clone();
    assert_eq!(
        table.iter().map(|e| (e.drop, e.kind, e.friend)).collect::<Vec<_>>(),
        [(CUSTOM, 3, ANN), (DROP, 0, ANN)]
    );
    let e = &table[0];
    assert_eq!((e.timer.as_str(), e.remaining_ms, e.valid, e.new), ("02:00:00", 7_200_000, true, true));
    assert_eq!((e.reward, e.reward_text.clone()), (40_000, s.loc.currency(40_000, true)));
    assert_eq!(e.value_text, s.loc.currency32(250, true));
    assert_eq!(e.difficulty, s.loc.text("TXT_DIFFICULTY_EXTREME"));
    let param = ActionParam {
        fields: [("maxData".to_string(), 4.0), ("unselectableData".to_string(), 2.0)].into(),
        ..ActionParam::default()
    };
    s.call(&mut fake, |fe, env| action(fe, env, "A_ActivityFeedFriendChallengeSetup", &param));
    let rows = challenge_rows(&mut s);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, CHALLENGE_FIELDS.map(String::from));
    assert_eq!((rows[0].1.as_str(), rows[0].2.as_str(), rows[0].3), (e.heading.as_str(), "", true));
    assert!(rows[1].1.starts_with("TXT_SCORE_CHALLENGE_COLON"), "{}", rows[1].1);

    s.now += 60;
    s.fe.publish.clear();
    s.frames(&mut fake, 2);
    assert_eq!(s.fe.friend_screen.challenges[0].timer, "01:59:00");
    assert_eq!(s.fe.publish.iter().filter(|p| *p == DP_CHALLENGES).count(), 2);
    s.now += 7140;
    s.frames(&mut fake, 1);
    let ended = s.loc.text("TXT_ACTIVITYFEED_GLOBALEVENTENDED");
    assert_eq!(
        (s.fe.friend_screen.challenges[0].timer.as_str(), s.fe.friend_screen.challenges[0].valid),
        (&*ended, false)
    );
    s.events.entries.clear();
    s.frames(&mut fake, 1);
    let first = &s.fe.friend_screen.challenges[0];
    assert_eq!((first.timer.as_str(), first.valid, first.kind), (&*ended, false, 3));
    s.act(&mut fake, "A_ActivityFeedFriendChallengeSelectItem", 0.0);
    assert_eq!(s.fe.friend_screen.save_mode, 0, "the selected event cannot be started: no save");
}

#[test]
fn a_friends_running_custom_event_starts_the_global_events_drop_screen() {
    let (mut s, mut fake) = connected();
    with_custom_event(&mut s);
    s.call(&mut fake, |fe, env| fe.deactivate(env, "activityfeedfriend", PAGE_VIEW_MODEL));
    s.call(&mut fake, |fe, env| fe.activate(env, "activityfeedfriend", PAGE_VIEW_MODEL));
    s.act(&mut fake, "A_ActivityFeedFriendSelectItem", 0.0);
    assert_eq!(s.fe.friend_screen.challenges[0].kind, 3);
    s.act(&mut fake, "A_ActivityFeedFriendChallengeSelectItem", 0.0);
    assert_eq!((s.fe.friend_screen.save_mode, s.fe.friend_screen.challenge_selected), (1, 0));
    let nothing = ssx_ridernet_proto::activityfeed::WhileOut::default();
    fake.net.answer::<ssx_ridernet_proto::activityfeed::PeekWhileOut>(&nothing, 0).expect("an answer");
    fake.net.answer::<ssx_ridernet_proto::activityfeed::Withdraw>(&nothing, 0).expect("an answer");
    for _ in 0..600 {
        s.call(&mut fake, crate::game::fe::savemgr::update);
        if s.fe.savemgr.take_write().is_some() {
            s.fe.savemgr.written(true);
        }
        if !s.nav.is_empty() {
            break;
        }
    }
    let global_drop = crate::game::fe::screens::nav_event(0x11).expect("the Global Events drop screen's event");
    assert_eq!(s.nav, ["close_activity_feed", global_drop]);
    assert_eq!((s.fe.screen, s.fe.game_mode, s.fe.menu_selection, s.fe.globe.drop), (0x11, 3, 2, CUSTOM));
}
