use ssx_assets::career::CareerDb;
use ssx_ridernet_proto::DropKey;
use ssx_ridernet_proto::liveevents::EventId;

use super::super::cache::Entry;
use super::super::drops::DropHandle;
use super::super::front::{self, Call, Post, create_result_text};
use super::super::{LiveEvents, Message};
use crate::game::fe::FrontEnd;
use crate::game::fe::popup::POPUP_BODY;
use crate::game::loc::{Language, Localization};
use crate::game::values::UiValues;

#[test]
fn the_create_result_texts_follow_the_router_s_switch() {
    assert_eq!(create_result_text(0), "TXT_GLOBAL_EVENT_CREATE_SUCCESS");
    assert_eq!(create_result_text(1), "TXT_GLOBAL_EVENT_CREATE_FAILURE_MAX_EVENTS_ON_SERVER");
    assert_eq!(create_result_text(2), "TXT_GLOBAL_EVENT_CREATE_FAILURE_MAX_EVENTS_CREATED");
    assert_eq!(create_result_text(3), "TXT_GLOBAL_EVENT_CREATE_FAILURE_MAX_EVENTS_CREATED_ON_DROP");
    for other in [4, -1, i32::MAX] {
        assert_eq!(create_result_text(other), "TXT_GLOBAL_EVENT_CREATE_FAILURE_GENERIC", "code {other}");
    }
}

#[test]
fn the_answers_route_the_create_s_messages_to_the_front_end() {
    let (old, new) = (DropKey(0x51), DropKey(0x52));
    let id = EventId::new(77).expect("an id");
    let mut live = LiveEvents::default();
    for drop in [old, new] {
        let mut e = Entry::new(id);
        e.drop = DropHandle { collection: drop.0, run_time: false, word: 1 };
        live.cache.entries.push(e);
    }
    let unknown = EventId::new(78).expect("an id");
    live.messages = vec![
        Message::EntryFilled { track: DropKey(0x8000_0001), event: id },
        Message::SelectedGlobeNode { event: id },
        Message::SelectedGlobeNode { event: unknown },
        Message::CreateResult(3),
        Message::CreateResult(0),
    ];
    let mut fe = FrontEnd::without_data(CareerDb::default());
    let mut rn = crate::game::ridernet::NoRiderNet::default();
    let mut values = UiValues::new();
    let mut loc = Localization::empty(Language::English);
    front::answers(&mut live, &mut fe, &mut rn, &mut values, &mut loc);
    assert!(fe.game_actions.is_empty(), "the answers raise nothing before their posts are delivered");
    assert_eq!(
        fe.live_posts,
        [
            Post::EntryFilled(DropKey(0x8000_0001)),
            Post::Node(new.0),
            Post::Node(0),
            Post::CreateResult(3),
            Post::CreateResult(0),
        ]
    );
    let mut cache = crate::game::liveevents::cache::EventCache::default();
    let geocache = crate::game::geocache::GeoCache::new(0);
    for post in std::mem::take(&mut fe.live_posts).into_iter().filter(|p| !matches!(p, Post::Node(_))) {
        let mut nav = Vec::new();
        let mut env = crate::game::fe::FeEnv {
            values: &mut values,
            loc: &mut loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut rn,
            live_events: (&mut cache, 0),
            geocache: &geocache,
        };
        front::deliver(&mut fe, &mut env, post);
    }
    let actions: Vec<(&str, f64)> = fe.game_actions.iter().map(|(n, p)| (n.as_str(), p.number)).collect();
    assert_eq!(
        actions,
        [
            ("A_TrackGlobalEventInfoChanged", f64::from(0x8000_0001u32)),
            ("A_LiveEventCreateResult", 0.0),
            ("A_LiveEventCreateResult", 1.0),
        ]
    );
    assert_eq!(values.str(POPUP_BODY), "TXT_GLOBAL_EVENT_CREATE_SUCCESS", "the last result's text");
}

#[test]
fn an_entry_s_change_reaches_the_front_end_in_its_place() {
    let id = EventId::new(77).expect("an id");
    let (track, drop) = (DropKey(0x8000_0001), 0x0063_0005u32);
    let mut live = LiveEvents::default();
    let mut fe = FrontEnd::without_data(CareerDb::default());
    let mut rn = crate::game::ridernet::NoRiderNet::default();
    let mut values = UiValues::new();
    let mut loc = Localization::empty(Language::English);
    live.messages = vec![Message::InfoUpdated { event: id, drop }, Message::EntryChanged { drop, event: id }];
    front::answers(&mut live, &mut fe, &mut rn, &mut values, &mut loc);
    assert_eq!(fe.live_posts, [Post::EntryChanged(drop)]);
    assert!(fe.game_actions.is_empty() && fe.live_calls.is_empty());
    fe.live_posts.clear();
    live.messages = vec![
        Message::EntryFilled { track, event: id },
        Message::InfoUpdated { event: id, drop },
        Message::EntryChanged { drop, event: id },
        Message::CreateResult(0),
    ];
    front::answers(&mut live, &mut fe, &mut rn, &mut values, &mut loc);
    assert_eq!(
        fe.live_posts,
        [Post::EntryFilled(track), Post::Info { event: id, drop }, Post::EntryChanged(drop), Post::CreateResult(0)]
    );
    let mut cache = crate::game::liveevents::cache::EventCache::default();
    let geocache = crate::game::geocache::GeoCache::new(0);
    let mut nav = Vec::new();
    let mut env = crate::game::fe::FeEnv {
        values: &mut values,
        loc: &mut loc,
        nav_events: &mut nav,
        nav_idle: true,
        ridernet: &mut rn,
        live_events: (&mut cache, 0),
        geocache: &geocache,
    };
    front::deliver(&mut fe, &mut env, Post::Info { event: id, drop });
    assert_eq!(fe.live_calls, [Call::Listener { event: id, drop }]);
    assert!(fe.game_actions.is_empty());
    front::deliver(&mut fe, &mut env, Post::EntryChanged(drop));
    let actions: Vec<(&str, f64)> = fe.game_actions.iter().map(|(n, p)| (n.as_str(), p.number)).collect();
    assert_eq!(actions, [("A_TrackGlobalEventInfoChanged", f64::from(drop))]);
}

#[test]
fn two_entry_changes_interleave_with_their_listeners() {
    let chart: serde_json::Value =
        serde_json::from_str(r#"{"name":"root","states":[{"name":"idle"}]}"#).expect("the chart");
    let mut ui = crate::game::GameUi::for_tests(crate::game::nav::Nav::from_json(&chart).expect("the nav"));
    ui.nav.run();
    ui.fe = Some(FrontEnd::without_data(CareerDb::default()));
    ui.store.load_for_tests("globe", &["globe"]);
    let (first, second) = (EventId::new(81).expect("an id"), EventId::new(82).expect("an id"));
    let (d1, d2) = (0x0063_0011u32, 0x0063_0012u32);
    ui.live_events.messages = vec![
        Message::InfoUpdated { event: first, drop: d1 },
        Message::EntryChanged { drop: d1, event: first },
        Message::InfoUpdated { event: second, drop: d2 },
        Message::EntryChanged { drop: d2, event: second },
    ];
    let fe = ui.fe.as_mut().expect("the front end");
    front::answers(&mut ui.live_events, fe, ui.ridernet.get(), &mut ui.values, &mut ui.loc);
    assert_eq!(fe.live_posts, [Post::EntryChanged(d1), Post::Info { event: second, drop: d2 }, Post::EntryChanged(d2)]);
    ui.live_posts();
    let fe = ui.fe.as_ref().expect("the front end");
    assert!(fe.live_posts.is_empty() && fe.live_calls.is_empty() && fe.game_actions.is_empty());
    let at =
        |what: &str| fe.log.iter().position(|l| l.contains(what)).unwrap_or_else(|| panic!("{what}: {:?}", fe.log));
    let order = ["0xA053F399 {0x00630011}", "0x82428790 {82, 0x00630012}", "0xA053F399 {0x00630012}"];
    assert!(order.windows(2).all(|w| at(w[0]) < at(w[1])), "{:?}", fe.log);
    let raised = ui.stats.actions.iter().filter(|a| a.contains("A_TrackGlobalEventInfoChanged (globe)")).count();
    assert_eq!(raised, 2);
}

#[test]
fn the_create_s_posts_reach_the_front_end_in_the_manager_s_order() {
    use ssx_assets::career::{DropType, Event, Peak};
    let (seed, created, peak, range) = (0x0063_0001u32, 0x0063_0002u32, 0x0063_00A0u32, 0x0063_00B0u32);
    let chart: serde_json::Value = serde_json::from_str(
        r#"{"name":"root","states":[
            {"name":"create","transitions":[{"event":"globalevent_creation_success","targets":["success"]},
                                            {"event":"globalevent_creation_failure","targets":["failure"]}]},
            {"name":"success"},{"name":"failure"}]}"#,
    )
    .expect("the chart");
    let mut ui = crate::game::GameUi::for_tests(crate::game::nav::Nav::from_json(&chart).expect("the nav"));
    ui.nav.run();
    let record = super::super::drops::record;
    let events = vec![
        Event { peak_ref: peak, ..record(seed, 0x71, DropType::Custom, 3, 1) },
        Event { peak_ref: peak, ..record(created, 0x72, DropType::Custom, 2, 2) },
    ];
    let p = Peak {
        key: peak,
        name: String::new(),
        range,
        title: String::new(),
        info: String::new(),
        image: String::new(),
        selectable: true,
        campaign_type: 1,
        unk_flag: false,
        unk_floats: [0.0; 3],
    };
    let mut fe = FrontEnd::without_data(CareerDb { events, peaks: vec![p], ..Default::default() });
    (fe.game_mode, fe.screen, fe.globe.drop) = (3, 6, seed);
    ui.fe = Some(fe);
    ui.store.load_for_tests("customevent", &["customevent"]);
    let id = EventId::new(90).expect("an id");
    let mut e = Entry::new(id);
    e.drop = DropHandle { collection: created, run_time: false, word: 0x72 };
    ui.live_events.cache.entries.push(e);
    ui.live_events.messages = vec![
        Message::EntryFilled { track: DropKey(seed), event: id },
        Message::SelectedGlobeNode { event: id },
        Message::CreateResult(0),
    ];
    let fe = ui.fe.as_mut().expect("the front end");
    front::answers(&mut ui.live_events, fe, ui.ridernet.get(), &mut ui.values, &mut ui.loc);
    ui.live_posts();

    let fe = ui.fe.as_ref().expect("the front end");
    assert!(fe.live_posts.is_empty() && fe.live_calls.is_empty() && fe.game_actions.is_empty());
    let at =
        |what: &str| fe.log.iter().position(|l| l.contains(what)).unwrap_or_else(|| panic!("{what}: {:?}", fe.log));
    let order = [
        "0x481D9669",
        "game action A_TrackGlobalEventInfoChanged: no loaded view model's registrant has it",
        "0xDB93F5D1",
        "slot +0x24 (0x82429400)",
        "0x5D5875E2 {0}",
        "customevent: created",
    ];
    assert!(order.windows(2).all(|w| at(w[0]) < at(w[1])), "{:?}", fe.log);
    assert_eq!((fe.globe.range, fe.globe.peak, fe.globe.drop), (range, peak, created), "the node handler's focus");
    assert_eq!((fe.equipment.drop, fe.current_drop), (created, created), "0x82606F28 read the node handler's drop");
    assert_eq!(ui.values.str(POPUP_BODY), "TXT_GLOBAL_EVENT_CREATE_SUCCESS");
    assert_eq!(ui.stats.actions.iter().filter(|a| a.contains("A_LiveEventCreateResult")).count(), 1);
    ui.nav.run();
    assert!(ui.nav.is_active("success"), "{:?}", ui.nav.active_leaves());
}

#[test]
fn a_global_event_ride_ends_through_the_manager_not_a_results_object() {
    use ssx_assets::career::{DropType, Rider};
    let zoe = ssx_formats::attrib::fnv1(b"zoe");
    let rider = Rider {
        key: zoe,
        name: "zoe".into(),
        title: String::new(),
        display_name: "Zoe".into(),
        cost: 0,
        locked: false,
        default: true,
        score: 95,
        stat_bonuses: Vec::new(),
        portrait: String::new(),
        description: String::new(),
        round_icon: String::new(),
        icon: "zoe_icon".into(),
        content: None,
        game_object: 0,
    };
    let chart: serde_json::Value =
        serde_json::from_str(r#"{"name":"root","states":[{"name":"idle"}]}"#).expect("chart");
    let career = || CareerDb {
        events: vec![super::super::drops::record(70, 0x71, DropType::Explore, 2, 0)],
        riders: vec![rider.clone()],
        ..Default::default()
    };
    for (points, state, completed, successful, code) in [(500, 6, true, true, 0), (900, 3, true, false, 2)] {
        let mut ui = crate::game::GameUi::for_tests(crate::game::nav::Nav::from_json(&chart).expect("the nav"));
        let mut fe = FrontEnd::without_data(career());
        fe.game_mode = 3;
        assert!(!front::makes_results_object(Some(&fe)), "game mode 3's handlers make none");
        fe.game_mode = 2;
        assert!(front::makes_results_object(Some(&fe)) && front::makes_results_object(None));
        fe.game_mode = 3;
        ui.fe = Some(fe);
        ui.event_type = 2;
        ui.store.load_for_tests("hud", &["hud"]);
        let mut e = Entry::new(EventId::new(12).expect("an id"));
        e.drop = DropHandle { collection: 70, run_time: false, word: 0x71 };
        (e.score, e.players, e.bracket, e.best) = (ssx_ridernet_proto::liveevents::ScoreId::Views, 4, 1, 600);
        ui.live_events.record = Some(e);
        ui.live_events.state_changed(state, 3);
        let r = ssx_physics::event::EventResult {
            event_type: None,
            points,
            time_ms: 0,
            descent_mm: 0,
            heat_ms: 0,
            rewinds: 0,
            loops: 0,
            failed: false,
            value: points,
            rivals: Vec::new(),
            rank: None,
            medal: None,
            place: 0,
            geotag_credits: 0,
            geotag_count: 0,
        };
        ui.live_results(super::super::ride_end::RideEnd::default(), &r);
        let fe = ui.fe.as_ref().expect("the front end");
        assert_eq!(fe.screen, crate::game::hud::LIVEEVENT_RESULTS_SCREEN, "{:?}", fe.log);
        assert!(fe.results_run.is_none(), "no results object");
        assert_eq!(ui.values.bool(0x1B2), completed, "{points}");
        assert_eq!(ui.values.bool(0x1B3), successful, "{points}");
        assert_eq!(ui.values.int(0x18C), code, "{points}");
        assert_eq!(fe.profile.riders.get(&zoe).map(|s| s.money_earned), Some(320), "0x8241CDC8: players 4, bracket 1");
        assert_eq!(ui.values.str(crate::game::values::id::RESULT_LEVELUP_CHARACTER_PIC), "zoe_icon");
        assert_eq!(ui.values.int(crate::game::values::id::RESULT_LEVELUP_OLD_LEVEL), 1);
        assert!(ui.values.written(crate::game::values::id::RESULT_LEVELUP_XP_GAINED));
        let at = |what: &str| fe.log.iter().position(|l| l.contains(what)).unwrap_or_else(|| panic!("{what}"));
        assert!(at("GoToScreen(0x22)") < at("Results_AddRiderXp"), "the screen's post before the XP");
    }
}

#[test]
fn results_add_rider_xp_adds_nothing_for_no_xp() {
    let mut fe = FrontEnd::without_data(CareerDb::default());
    let mut values = UiValues::new();
    let mut loc = Localization::empty(Language::English);
    for xp in [0, -50] {
        crate::game::hud::results::add_rider_xp(&mut fe, &mut values, &mut loc, xp);
        assert!(fe.profile.riders.values().all(|s| s.money_earned == 0));
        assert!(values.written(crate::game::values::id::RESULT_LEVELUP_XP_GAINED));
        assert!(!fe.log.iter().any(|l| l.contains("not added")), "no add asked: {:?}", fe.log);
    }
}

fn join_game(equipment: bool) -> crate::game::GameUi {
    let chart: serde_json::Value = serde_json::from_str(
        r#"{"name":"root","states":[
            {"name":"equipment","transitions":[{"event":"go_to_live_event_join_failure_popup","targets":["refused"]}]},
            {"name":"refused"}]}"#,
    )
    .expect("the chart");
    let mut ui = crate::game::GameUi::for_tests(crate::game::nav::Nav::from_json(&chart).expect("the nav"));
    ui.nav.run();
    let mut fe = FrontEnd::without_data(CareerDb::default());
    (fe.game_mode, fe.fe_mode, fe.equipment.state) = (3, 3, crate::game::fe::equipment::state::ADVANCE);
    ui.fe = Some(fe);
    if equipment {
        ui.store.load_for_tests("equipment", &["equipment"]);
    }
    ui
}

fn answer_and_deliver(ui: &mut crate::game::GameUi) {
    let fe = ui.fe.as_mut().expect("the front end");
    front::answers(&mut ui.live_events, fe, ui.ridernet.get(), &mut ui.values, &mut ui.loc);
    ui.live_posts();
}

#[test]
fn the_join_s_result_reaches_the_equipment_screen_in_the_pass_of_its_post() {
    let mut ui = join_game(true);
    ui.live_events.messages = vec![Message::Busy(false), Message::JoinResult(0)];
    let fe = ui.fe.as_mut().expect("the front end");
    front::answers(&mut ui.live_events, fe, ui.ridernet.get(), &mut ui.values, &mut ui.loc);
    assert_eq!(fe.live_posts, [Post::JoinResult(0)]);
    assert!(fe.game_actions.is_empty(), "no game action waits for a later pass");
    ui.live_posts();
    let fe = ui.fe.as_ref().expect("the front end");
    assert!(fe.live_posts.is_empty() && fe.game_actions.is_empty());
    let actions: Vec<&String> = ui.stats.actions.iter().collect();
    assert_eq!(actions, ["game action A_LiveEventJoinResult → A_LiveEventJoinResult (equipment)"]);
    assert!(fe.savemgr.busy(), "the FE manager's save (+0xC4)");
    assert_eq!(fe.input_lock, 1, "0x82405FB0's input lock");
    assert!(ui.values.bool(crate::game::fe::savemgr::POPUP_DISABLE_INPUT));
    assert_eq!(fe.equipment.state, crate::game::fe::equipment::state::ADVANCE, "the launch's state stays");
    assert_eq!(ui.live_events.messages, [Message::Busy(false), Message::JoinResult(0)], "not yet taken");
    let at =
        |what: &str| fe.log.iter().position(|l| l.contains(what)).unwrap_or_else(|| panic!("{what}: {:?}", fe.log));
    assert!(at("0xBA9B5B6D {0} → 0x82407B50") < at("equipment: A_LiveEventJoinResult 0: game setup"));
    assert!(at("equipment: A_LiveEventJoinResult 0: game setup") < at("FE manager save (+0xC4 0x82405FB0)"));
    ui.nav.run();
    assert!(ui.nav.is_active("equipment"), "no popup: {:?}", ui.nav.active_leaves());
}

#[test]
fn each_refused_join_shows_its_popup_in_the_pass_of_its_post() {
    use crate::game::fe::equipment::{JOIN_FAILURE_CLOSE, JOIN_FAILURE_EVENT, state};
    use crate::game::fe::saveload;
    for (code, text) in [
        (1, "TXT_LE_JOIN_FAIL_EVENT_FULL"),
        (2, "TXT_LE_JOIN_FAIL_INVALID_EVENT"),
        (3, "TXT_LE_JOIN_FAIL_PERMISSION_DENIED"),
        (4, "TXT_LE_JOIN_FAIL_GENERIC"),
        (-1, "TXT_LE_JOIN_FAIL_GENERIC"),
    ] {
        let mut ui = join_game(true);
        ui.live_events.messages = vec![Message::JoinResult(code)];
        answer_and_deliver(&mut ui);
        let fe = ui.fe.as_ref().expect("the front end");
        assert!(fe.live_posts.is_empty() && fe.game_actions.is_empty(), "code {code}");
        assert_eq!(fe.equipment.state, state::READY, "code {code}");
        assert!(fe.publish.iter().any(|p| p == "dp_screen_state"), "code {code}");
        assert_eq!(ui.values.str(saveload::MESSAGE), text, "code {code}");
        assert_eq!((ui.values.int(saveload::DEFAULT_BUTTON), ui.values.int(saveload::TYPE)), (0, 0), "code {code}");
        assert_eq!(ui.values.str(saveload::IMAGE), "", "code {code}");
        let Some(crate::game::values::UiValue::Buttons(buttons)) = ui.values.get(saveload::BUTTONS) else {
            panic!("code {code}: no buttons");
        };
        assert_eq!(buttons.len(), 1, "code {code}");
        assert_eq!((buttons[0].label.as_str(), buttons[0].event.as_str()), ("TXT_OK", JOIN_FAILURE_CLOSE));
        assert!(!fe.savemgr.busy() && fe.input_lock == 0, "code {code}: no save");
        ui.nav.run();
        assert!(ui.nav.is_active("refused"), "code {code}: {JOIN_FAILURE_EVENT} raised: {:?}", ui.nav.active_leaves());
    }
}

#[test]
fn what_follows_the_join_s_post_comes_after_its_listener() {
    let mut ui = join_game(true);
    let (event, drop) = (EventId::new(91).expect("an id"), 0x0063_0021u32);
    ui.live_events.messages =
        vec![Message::JoinResult(1), Message::InfoUpdated { event, drop }, Message::CreateResult(2)];
    let fe = ui.fe.as_mut().expect("the front end");
    front::answers(&mut ui.live_events, fe, ui.ridernet.get(), &mut ui.values, &mut ui.loc);
    assert_eq!(fe.live_posts, [Post::JoinResult(1), Post::Info { event, drop }, Post::CreateResult(2)]);
    assert!(fe.live_calls.is_empty(), "the listener waits behind the join's post");
    ui.live_posts();
    let fe = ui.fe.as_ref().expect("the front end");
    assert!(fe.live_posts.is_empty() && fe.live_calls.is_empty() && fe.game_actions.is_empty());
    let at =
        |what: &str| fe.log.iter().position(|l| l.contains(what)).unwrap_or_else(|| panic!("{what}: {:?}", fe.log));
    let order = [
        "0xBA9B5B6D {1} → 0x82407B50",
        "equipment: A_LiveEventJoinResult 1: TXT_LE_JOIN_FAIL_EVENT_FULL",
        "0x82428790 {91, 0x00630021}",
        "0x5D5875E2 {2}",
    ];
    assert!(order.windows(2).all(|w| at(w[0]) < at(w[1])), "{:?}", fe.log);
}

#[test]
fn a_join_s_result_no_view_registered_does_nothing() {
    let mut ui = join_game(false);
    ui.live_events.messages = vec![Message::JoinResult(0)];
    answer_and_deliver(&mut ui);
    let fe = ui.fe.as_ref().expect("the front end");
    assert!(fe.live_posts.is_empty() && fe.game_actions.is_empty(), "dropped");
    assert!(fe.log.iter().any(|l| l.contains("game action A_LiveEventJoinResult: no loaded view model's registrant")));
    assert!(ui.stats.actions.is_empty() && !fe.savemgr.busy() && fe.input_lock == 0);
    assert_eq!(fe.equipment.state, crate::game::fe::equipment::state::ADVANCE);
    ui.nav.run();
    assert!(ui.nav.is_active("equipment"), "{:?}", ui.nav.active_leaves());
}
