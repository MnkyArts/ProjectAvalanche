use ssx_assets::career::{CareerDb, DropType};
use ssx_ridernet_proto::Online;
use ssx_ridernet_proto::testkit::Scripted;

use super::*;
use crate::game::fe::popup::POPUP_BODY;
use crate::game::liveevents::cache::EventCache;
use crate::game::liveevents::front::Call;
use crate::game::liveevents::results_screen::{MENU, MENU_INDEX};
use crate::game::loc::{Language, Localization};
use crate::game::ridernet::{Link, RiderNet, Session, SignInFailure};
use crate::game::values::UiValues;

const EXPLORE: u32 = 0x0062_0001;
const CAMPAIGN: u32 = 0x0062_0002;
const CUSTOM: u32 = 0x0062_0003;

struct Net {
    link: Link,
    online: Scripted,
    me: Option<ssx_ridernet_proto::session::SessionUser>,
}

impl RiderNet for Net {
    fn online(&mut self) -> &mut dyn Online {
        &mut self.online
    }
    fn entered(&mut self) -> Session {
        Session::NotSignedIn
    }
    fn can_sign_in(&self) -> bool {
        false
    }
    fn begin_sign_in(&mut self) -> Result<(), SignInFailure> {
        Ok(())
    }
    fn poll_sign_in(&mut self) -> Option<Result<Session, SignInFailure>> {
        None
    }
    fn cancel_sign_in(&mut self) {}
    fn link(&self) -> Link {
        self.link
    }
    fn connect(&mut self) {}
    fn frame(&mut self) {}
    fn me(&self) -> Option<&ssx_ridernet_proto::session::SessionUser> {
        self.me.as_ref()
    }
}

fn ann() -> ssx_ridernet_proto::session::SessionUser {
    ssx_ridernet_proto::session::SessionUser {
        id: ssx_ridernet_proto::EntityId::new(100).expect("an id"),
        name: ssx_ridernet_proto::AccountName::try_from("ann".to_owned()).expect("a name"),
    }
}

fn front_end(drop: u32, mode: i64) -> FrontEnd {
    let mut career = CareerDb::default();
    for (key, t) in [(EXPLORE, DropType::Explore), (CAMPAIGN, DropType::Campaign), (CUSTOM, DropType::Custom)] {
        career.events.push(crate::game::liveevents::drops::record(key, 0, t, 0, 0));
    }
    let mut fe = FrontEnd::without_data(career);
    fe.current_drop = drop;
    fe.game_mode = mode;
    fe.construct(&UiValues::new(), PROVIDER);
    activate(&mut fe);
    fe
}

fn with_env(
    fe: &mut FrontEnd,
    values: &mut UiValues,
    link: Link,
    f: impl FnOnce(&mut FrontEnd, &mut FeEnv),
) -> Vec<String> {
    let mut loc = Localization::empty(Language::English);
    let mut nav = Vec::new();
    let mut net = Net { link, online: Scripted::new(), me: Some(ann()) };
    let mut cache = EventCache::default();
    let geocache = crate::game::geocache::GeoCache::new(0);
    let mut env = FeEnv {
        values,
        loc: &mut loc,
        nav_events: &mut nav,
        nav_idle: true,
        ridernet: &mut net,
        live_events: (&mut cache, 0),
        geocache: &geocache,
    };
    f(fe, &mut env);
    nav
}

const DT: f64 = 1.0 / 30.0;

fn step(fe: &mut FrontEnd, env: &mut FeEnv) {
    update(fe, env, DT);
}

fn ended(fe: &mut FrontEnd, values: &mut UiValues, successful: bool, link: Link) -> Vec<String> {
    values.clear_dirty();
    values.set_bool(POST_COMPLETED, true);
    values.set_bool(POST_SUCCESSFUL, successful);
    let nav = with_env(fe, values, link, step);
    values.clear_dirty();
    nav
}

#[test]
fn the_dialog_is_raised_only_when_every_condition_holds() {
    let raised = |drop: u32, mode: i64, successful: bool, finished: bool| {
        let mut fe = front_end(drop, mode);
        let mut v = UiValues::default();
        v.set_bool(EVENT_FINISHED, finished);
        let nav = ended(&mut fe, &mut v, successful, Link::SignedOut);
        let up = nav.iter().any(|e| e == POPUP_EVENT);
        assert_eq!(fe.raceresults.upload, Some(!up), "isComplete 0 on the raise, else MODE_ispostcompleted");
        assert_eq!(v.bool(POST_COMPLETED), !up);
        up
    };
    assert!(raised(EXPLORE, 0, false, false), "drop type 0");
    assert!(raised(CUSTOM, 3, false, false), "drop type 3");
    assert!(!raised(CAMPAIGN, 1, false, false), "drop type 1");
    assert!(!raised(EXPLORE, 0, true, false), "the post was successful");
    assert!(raised(EXPLORE, 0, false, true), "isEventFinished counts in game mode 3 alone");
    assert!(!raised(CUSTOM, 3, false, true), "game mode 3 with the event finished");
    assert!(!raised(0x0062_0009, 0, false, false), "a drop the career does not hold");
    let mut fe = front_end(EXPLORE, 0);
    let mut v = UiValues::default();
    v.set_bool(POST_COMPLETED, false);
    assert!(with_env(&mut fe, &mut v, Link::SignedOut, step).is_empty());
    assert_eq!(fe.raceresults.upload, Some(false));
}

#[test]
fn the_body_is_the_servers_text_with_both_tags() {
    for (link, key) in [
        (Link::Connected, SERVERS_DOWN_TEXT),
        (Link::Unreachable, UPLOAD_FAILED_TEXT),
        (Link::Connecting, UPLOAD_FAILED_TEXT),
        (Link::SignedOut, UPLOAD_FAILED_TEXT),
    ] {
        let mut fe = front_end(EXPLORE, 0);
        let mut v = UiValues::default();
        assert_eq!(ended(&mut fe, &mut v, false, link), [POPUP_EVENT]);
        assert_eq!(v.str(POPUP_BODY), key, "{link:?}");
    }
}

#[test]
fn the_confirm_reposts_by_game_mode() {
    for (mode, drop, reposts, call) in [
        (0, EXPLORE, 1, None),
        (3, CUSTOM, 0, Some(Call::Repost(CUSTOM))),
        (1, CAMPAIGN, 0, None),
        (2, EXPLORE, 0, None),
    ] {
        let mut fe = front_end(drop, mode);
        let mut v = UiValues::default();
        ended(&mut fe, &mut v, false, Link::SignedOut);
        let (completed, successful) = (v.bool(POST_COMPLETED), v.bool(POST_SUCCESSFUL));
        confirm(&mut fe);
        assert_eq!(fe.explore_reposts, reposts, "game mode {mode}");
        assert_eq!(fe.live_calls.first().copied(), call, "game mode {mode}");
        assert_eq!((v.bool(POST_COMPLETED), v.bool(POST_SUCCESSFUL)), (completed, successful));
    }
    let mut fe = front_end(EXPLORE, 0);
    for _ in 0..5 {
        confirm(&mut fe);
    }
    assert_eq!(fe.explore_reposts, 5, "no retry limit (0x825CA850 counts nothing)");
}

#[test]
fn every_failed_outcome_raises_the_dialog_again() {
    let mut fe = front_end(EXPLORE, 0);
    let mut v = UiValues::default();
    assert_eq!(ended(&mut fe, &mut v, false, Link::SignedOut), [POPUP_EVENT]);
    assert!(with_env(&mut fe, &mut v, Link::SignedOut, step).is_empty());
    confirm(&mut fe);
    assert_eq!(ended(&mut fe, &mut v, false, Link::SignedOut), [POPUP_EVENT], "the repost failed too");
    assert!(ended(&mut fe, &mut v, true, Link::SignedOut).is_empty(), "the repost went through");
    assert_eq!(fe.raceresults.upload, Some(true));
}

#[test]
fn the_forfeit_completes_the_upload_and_ends_the_updates_calls() {
    let mut fe = front_end(EXPLORE, 0);
    let mut v = UiValues::default();
    assert_eq!(ended(&mut fe, &mut v, false, Link::SignedOut), [POPUP_EVENT]);
    assert!(!v.bool(POST_COMPLETED));
    forfeit(&mut fe);
    assert!(fe.raceresults.forfeited);
    fe.publish.clear();
    assert!(with_env(&mut fe, &mut v, Link::SignedOut, step).is_empty());
    assert!(v.bool(POST_COMPLETED));
    assert_eq!(fe.raceresults.upload, Some(true));
    assert!(fe.publish.iter().any(|d| d == DP_UPLOAD));
    assert!(ended(&mut fe, &mut v, false, Link::SignedOut).is_empty());
    assert_eq!(fe.raceresults.upload, Some(true));
    assert_eq!(with_env(&mut fe, &mut v, Link::SignedOut, upload_view), [POPUP_EVENT]);
    destroy(&mut fe);
    fe.construct(&UiValues::new(), PROVIDER);
    assert!(!fe.raceresults.forfeited);
}

#[test]
fn the_views_call_runs_the_gate_and_needs_the_provider() {
    let mut fe = front_end(EXPLORE, 0);
    let mut v = UiValues::default();
    v.set_bool(POST_COMPLETED, true);
    v.clear_dirty();
    assert_eq!(with_env(&mut fe, &mut v, Link::SignedOut, upload_view), [POPUP_EVENT]);
    destroy(&mut fe);
    v.set_bool(POST_COMPLETED, true);
    assert!(with_env(&mut fe, &mut v, Link::SignedOut, upload_view).is_empty());
    assert!(with_env(&mut fe, &mut v, Link::SignedOut, step).is_empty());
    confirm(&mut fe);
    forfeit(&mut fe);
    assert_eq!((fe.explore_reposts, fe.raceresults.forfeited), (0, false), "the actions are the provider's");
}

#[test]
fn the_restart_flag_publishes_the_menu_on_a_change() {
    let mut fe = front_end(CUSTOM, 3);
    let mut v = UiValues::default();
    with_env(&mut fe, &mut v, Link::SignedOut, step);
    assert!(fe.publish.iter().any(|d| d == MENU) && fe.publish.iter().any(|d| d == MENU_INDEX));
    fe.publish.clear();
    with_env(&mut fe, &mut v, Link::SignedOut, step);
    assert!(fe.publish.is_empty(), "{:?}", fe.publish);
    v.set_int(crate::game::fe::pause::LIVEEVENT_REMAINING_MS, 60_000);
    with_env(&mut fe, &mut v, Link::SignedOut, step);
    assert_eq!(fe.raceresults.restart_allowed, Some(true));
    assert!(fe.publish.iter().any(|d| d == MENU));
}

#[test]
fn the_close_latch_goes_to_the_post_menu() {
    let mut fe = front_end(EXPLORE, 0);
    let mut v = UiValues::default();
    fe.raceresults.close = 1;
    v.set_bool(POST_COMPLETED, true);
    let nav = with_env(&mut fe, &mut v, Link::SignedOut, step);
    assert_eq!(fe.screen, screens::id::EXPLORE_POST_MENU);
    assert!(!nav.iter().any(|e| e == POPUP_EVENT), "{nav:?}");
    assert_eq!((fe.raceresults.close, fe.raceresults.upload), (0, None));
}

#[test]
fn the_callout_is_published_by_the_next_update() {
    let mut fe = front_end(EXPLORE, 0);
    let mut v = UiValues::default();
    let mut param = ActionParam::default();
    param.fields.insert("showCallout".into(), 1.0);
    param.texts.insert("gamertag".into(), "Elise".into());
    with_env(&mut fe, &mut v, Link::SignedOut, |fe, env| get_callout(fe, env, &param));
    assert_eq!(fe.raceresults.callout, Some((true, "TXT_PROFILE_GAMERTAG".into())));
    assert!(fe.raceresults.callout_due);
    fe.publish.clear();
    with_env(&mut fe, &mut v, Link::SignedOut, step);
    assert!(fe.publish.iter().any(|d| d == DP_CALLOUT) && !fe.raceresults.callout_due);
    fe.publish.clear();
    with_env(&mut fe, &mut v, Link::SignedOut, step);
    assert!(!fe.publish.iter().any(|d| d == DP_CALLOUT));
    let param = ActionParam::default();
    with_env(&mut fe, &mut v, Link::SignedOut, |fe, env| get_callout(fe, env, &param));
    assert_eq!(fe.raceresults.callout, Some((false, String::new())));
}

#[test]
fn the_activation_clears_a_campaign_drop_s_offer_flag() {
    use ssx_assets::career::profile::DropCounts;
    let set = DropCounts { completions: 0, failures: 3, unk_flag: 1 };
    let mut fe = front_end(CAMPAIGN, 1);
    fe.profile.drop_counts.insert(CAMPAIGN, set);
    activate(&mut fe);
    assert_eq!(fe.profile.drop_counts[&CAMPAIGN], DropCounts { unk_flag: 0, ..set });
    let mut fe = front_end(CAMPAIGN, 1);
    fe.profile.drop_counts.clear();
    activate(&mut fe);
    assert_eq!(fe.profile.drop_counts.get(&CAMPAIGN), Some(&DropCounts::default()));
    for drop in [EXPLORE, CUSTOM, 0x0062_0009] {
        let mut fe = front_end(drop, 0);
        fe.profile.drop_counts.clear();
        fe.profile.drop_counts.insert(EXPLORE, set);
        fe.profile.drop_counts.insert(CUSTOM, set);
        activate(&mut fe);
        assert_eq!(fe.profile.drop_counts.len(), 2, "{drop:#x}");
        assert!(fe.profile.drop_counts.values().all(|c| *c == set), "{drop:#x}");
    }
}

#[test]
fn the_update_reaches_the_leaderboard_unless_closing_or_forfeited() {
    let mut fe = front_end(EXPLORE, 0);
    let mut v = UiValues::default();
    with_env(&mut fe, &mut v, Link::SignedOut, step);
    assert_eq!(fe.raceresults.leaderboard_due, Some(DT));
    fe.raceresults.leaderboard_due = None;
    fe.raceresults.close = 1;
    with_env(&mut fe, &mut v, Link::SignedOut, step);
    assert_eq!((fe.raceresults.leaderboard_due, fe.raceresults.close), (None, 0), "the close arm");
    with_env(&mut fe, &mut v, Link::SignedOut, step);
    assert_eq!(fe.raceresults.leaderboard_due, Some(DT), "the latch was one update");
    fe.raceresults.leaderboard_due = None;
    forfeit(&mut fe);
    for _ in 0..3 {
        with_env(&mut fe, &mut v, Link::SignedOut, step);
        assert_eq!(fe.raceresults.leaderboard_due, None, "forfeited");
    }
    let mut fe = front_end(EXPLORE, 0);
    destroy(&mut fe);
    with_env(&mut fe, &mut v, Link::SignedOut, step);
    assert_eq!(fe.raceresults.leaderboard_due, None);
}

#[test]
fn the_results_leaderboard_binds_and_updates_through_its_provider() {
    use crate::game::hud::{Component, with_hud};
    with_hud(&["root"], |cx, env| {
        let root = |cx: &mut Ctx| Clip::resolve(cx, "_level0.root").expect("made");
        let mut fe = front_end(EXPLORE, 0);
        let mut v = UiValues::default();
        let clip = root(cx);
        assert!(!bind_leaderboard(&mut fe, cx, env, "db_hud_frame", clip), "not the component's");
        let clip = root(cx);
        assert!(bind_leaderboard(&mut fe, cx, env, "db_hud_leaderboard", clip));
        assert_eq!(fe.raceresults.leaderboard_at.len(), 1);
        let mut forfeited = front_end(EXPLORE, 0);
        let clip = root(cx);
        assert!(bind_leaderboard(&mut forfeited, cx, env, "db_hud_leaderboard", clip));
        forfeit(&mut forfeited);
        for _ in 0..3 {
            with_env(&mut forfeited, &mut v, Link::SignedOut, step);
            leaderboard_update(&mut forfeited, cx, env);
        }
        assert!(root(cx).visible(cx), "a forfeited provider's component stands still");
        for _ in 0..3 {
            with_env(&mut fe, &mut v, Link::SignedOut, step);
            leaderboard_update(&mut fe, cx, env);
            assert_eq!(fe.raceresults.leaderboard_due, None, "taken");
        }
        assert!(!root(cx).visible(cx));
        assert!(!unbind_leaderboard(&mut fe, "db_hud_leaderboard_row0"));
        assert!(unbind_leaderboard(&mut fe, "db_hud_leaderboard"));
        assert!(fe.raceresults.leaderboard_at.is_empty());
        let clip = root(cx);
        assert!(bind_leaderboard(&mut fe, cx, env, "db_hud_leaderboard", clip));
        leaderboard_view_gone(&mut fe, Some("_level0.elsewhere"));
        assert_eq!(fe.raceresults.leaderboard_at.len(), 1, "a view elsewhere");
        leaderboard_view_gone(&mut fe, None);
        assert!(fe.raceresults.leaderboard_at.is_empty());
        assert!(fe.raceresults.leaderboard.bindings().contains(&"db_hud_leaderboard"));
        destroy(&mut fe);
        let clip = root(cx);
        assert!(!bind_leaderboard(&mut fe, cx, env, "db_hud_leaderboard", clip));
    });
}

#[test]
fn the_results_profile_opens_the_card_of_the_rows_account() {
    use crate::game::fe::ridernet::friend_card::{Origin, REQUEST, Stage};
    use crate::game::liveevents::brackets::Row;
    use crate::game::liveevents::ui;
    use crate::game::values::UiValue;
    use ssx_ridernet_proto::EntityId;
    let id = |n: u64| EntityId::new(n).expect("an id");
    let row = |name: &str, bracket: i32, account: Option<u64>| Row {
        name: name.into(),
        score: 100,
        pot: 0,
        bracket,
        account: account.map(id),
    };
    let rows = vec![
        row("bob", 0, Some(7)),
        row("ann", 1, None),
        row("noid", 2, None),
        row("annalias", 2, Some(100)),
        row("twin", 3, Some(8)),
        row("twin", 4, Some(9)),
        row("mate", 1, Some(11)),
    ];
    let profile = |name: &str, status: i32, hub: bool, show_board: bool| {
        let mut fe = front_end(CUSTOM, 3);
        fe.ava.hub.on = hub;
        let mut v = UiValues::default();
        v.set_int(0x22F, status);
        v.set(ui::BRACKET_PLAYER_SCORE, UiValue::BracketRows(rows.clone()));
        v.set_bool(ui::SHOW_LEADERBOARD, show_board);
        v.set_int(ui::USER_BRACKET, 1);
        let mut param = ActionParam::default();
        param.texts.insert("gamertag".into(), name.into());
        let nav = with_env(&mut fe, &mut v, Link::Connected, |fe, env| {
            fe.data_action(env, PROVIDER, "dp_race_results_gamertag", "A_OnlineViewProfile", &param);
        });
        (fe, v, nav)
    };
    let (mut fe, mut v, nav) = profile("bob", 2, true, true);
    assert!(fe.log.iter().any(|l| l.contains("raceresults: message 0x6E033C40 {bob, \"\"}")), "{:?}", fe.log);
    assert_eq!(nav, ["ava_friends_card_potential"]);
    let card = &fe.friend_screen.card;
    assert_eq!(
        (card.stage, card.name.as_str(), card.origin, card.id),
        (Stage::Open, "bob", Origin::Results, Some(id(7)))
    );
    assert!(fe.friends.card, "the card's guide mark (+0x1FF8)");
    assert!(v.str(POPUP_BODY).contains("TXT_AVA_FRIENDS_CARD_POTENTIAL"), "{}", v.str(POPUP_BODY));
    with_env(&mut fe, &mut v, Link::Connected, |fe, env| {
        fe.nav_action(env, REQUEST, &[]);
    });
    assert!(fe.log.iter().any(|l| l.ends_with("friends: Request(Entity(EntityId(7)))")), "{:?}", fe.log);
    assert_eq!(fe.friend_screen.card.stage, Stage::Busy);
    let (fe, _, nav) = profile("mate", 2, true, false);
    assert_eq!(
        (fe.friend_screen.card.id, nav.as_slice()),
        (Some(id(11)), &["ava_friends_card_potential".to_owned()][..])
    );
    let long = "a".repeat(17);
    for (name, status, hub, board) in [
        ("bob", 0, true, true),
        ("bob", 1, true, true),
        ("bob", 2, false, true),
        ("ann", 2, true, true),
        ("noid", 2, true, true),
        ("annalias", 2, true, true),
        ("twin", 2, true, true),
        ("carol", 2, true, true),
        ("bob", 2, true, false),
        ("", 2, true, true),
        (long.as_str(), 2, true, true),
    ] {
        let (fe, _, nav) = profile(name, status, hub, board);
        assert_eq!((fe.friend_screen.card.stage, fe.friends.card), (Stage::Idle, false), "{name:?} {status} {hub}");
        assert!(nav.is_empty(), "{name:?} {status} {hub}");
    }
    let (mut fe, mut v, _) = profile("bob", 2, true, true);
    with_env(&mut fe, &mut v, Link::Connected, |fe, env| fe.deactivate(env, PROVIDER, "liveeventresults"));
    assert_eq!(fe.friend_screen.card.stage, Stage::Idle);
    assert!(!fe.raceresults.live);
}

#[test]
fn the_rows_carry_the_answers_accounts() {
    use crate::game::liveevents::{board, ui};
    use ssx_ridernet_proto::liveevents::{BracketInfo, BracketPlayer};
    use ssx_ridernet_proto::{AccountName, EntityId};
    let player = |name: &str, score: u32, account: Option<u64>| BracketPlayer {
        name: Some(AccountName::try_from(name.to_owned()).expect("a name")),
        ghost: None,
        score: Some(score),
        account: account.and_then(EntityId::new),
    };
    let list = vec![
        BracketInfo { pot: 50, top: player("top", 900, Some(5)), bottom: player("low", 800, Some(6)) },
        BracketInfo { pot: 20, top: player("mid", 700, None), bottom: player("end", 600, None) },
    ];
    let mut v = UiValues::default();
    v.set_bool(ui::SHOW_LEADERBOARD, true);
    board::publish_rows(&mut v, &list, 1, 650, "ann");
    let shown: Vec<_> = crate::game::hud::results::shown_rows(&v).map(|r| (r.name.as_str(), r.account)).collect();
    assert_eq!(shown, [("low", EntityId::new(6)), ("ann", None)]);
    assert_eq!(row_account(&v, "low"), Ok(EntityId::new(6).expect("an id")));
    assert_eq!(row_account(&v, "ann"), Err("a row of that name has no account"));
    assert_eq!(row_account(&v, "top"), Err("no row has that name"), "not a shown row");
}
