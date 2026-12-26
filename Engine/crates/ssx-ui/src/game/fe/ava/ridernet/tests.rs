use std::collections::VecDeque;

use ssx_ridernet_proto::{Online, Switch};

use super::*;
use crate::game::loc::{Language, Localization};
use crate::game::ridernet::{NoRiderNet, RiderNet};
use crate::game::signin::reconnect::{SIGNIN_FAILED, SIGNIN_SUCCESS};
use crate::game::signin::status::{ONLINE_PRIVILEGE, ONLINE_STATUS};
use crate::game::values::UiValues;

const GLOBAL_WALL: &str = "go_to_global_wall_menu";

#[derive(Default)]
struct Fake {
    online: Switch,
    session: Option<String>,
    link: Link,
    refuse_begin: Option<SignInFailure>,
    ends: VecDeque<Option<Result<Session, SignInFailure>>>,
    entered: usize,
    began: usize,
    cancelled: usize,
    connects: usize,
    account: std::sync::OnceLock<ssx_ridernet_proto::session::SessionUser>,
}

impl RiderNet for Fake {
    fn online(&mut self) -> &mut dyn Online {
        &mut self.online
    }
    fn entered(&mut self) -> Session {
        self.entered += 1;
        self.session.clone().map_or(Session::NotSignedIn, |name| Session::SignedIn { name })
    }
    fn can_sign_in(&self) -> bool {
        true
    }
    fn begin_sign_in(&mut self) -> Result<(), SignInFailure> {
        self.began += 1;
        self.refuse_begin.clone().map_or(Ok(()), Err)
    }
    fn poll_sign_in(&mut self) -> Option<Result<Session, SignInFailure>> {
        self.ends.pop_front().flatten()
    }
    fn cancel_sign_in(&mut self) {
        self.cancelled += 1;
    }
    fn link(&self) -> Link {
        self.link
    }
    fn connect(&mut self) {
        self.connects += 1;
    }
    fn frame(&mut self) {}
    fn me(&self) -> Option<&ssx_ridernet_proto::session::SessionUser> {
        use ssx_ridernet_proto::{AccountName, EntityId};
        (self.link == Link::Connected).then(|| {
            self.account.get_or_init(|| ssx_ridernet_proto::session::SessionUser {
                id: EntityId::new(7).expect("an id"),
                name: AccountName::from_username("frosty").expect("a name"),
            })
        })
    }
}

struct Menu {
    fe: FrontEnd,
    values: UiValues,
    loc: Localization,
    nav: Vec<String>,
    live: crate::game::liveevents::LiveEvents,
}

impl Menu {
    fn new(port_layer: bool) -> Self {
        let career = ssx_assets::career::CareerDb { events: vec![explore_event()], ..Default::default() };
        let mut fe = FrontEnd::without_data(career);
        fe.ava.hub.on = port_layer;
        fe.pads.active = Some(0);
        let mut loc = Localization::empty(Language::English);
        for (key, text) in crate::game::port::builtin_strings().expect("the port's strings") {
            loc.add_port_string(&key, &text).expect("a port string");
        }
        let mut values = UiValues::new();
        values.set_bool(ONLINE_ENABLED, false);
        values.set_bool(ONLINE_PRIVILEGE, false);
        values.set_int(ONLINE_STATUS, 0);
        values.set_bool(0xA3, true);
        Menu { fe, values, loc, nav: Vec::new(), live: Default::default() }
    }

    fn frames_until_raised(&mut self, ridernet: &mut dyn RiderNet, n: usize) -> Vec<String> {
        for _ in 0..n {
            let fe = Some(&mut self.fe);
            crate::game::signin::glue::game_frame(&mut self.live, fe, ridernet, &mut self.values, &mut self.loc, 1.0);
            self.call(ridernet, crate::game::signin::reconnect::complete);
            self.call(ridernet, update);
            if !self.nav.is_empty() {
                break;
            }
        }
        self.raised()
    }

    fn call<R>(&mut self, ridernet: &mut dyn RiderNet, f: impl FnOnce(&mut FrontEnd, &mut FeEnv) -> R) -> R {
        let (values, loc, nav_events) = (&mut self.values, &mut self.loc, &mut self.nav);
        f(
            &mut self.fe,
            &mut FeEnv {
                values,
                loc,
                nav_events,
                nav_idle: true,
                ridernet,
                live_events: (&mut Default::default(), 0),
                geocache: &crate::game::geocache::GeoCache::new(0),
            },
        )
    }

    fn live_events(&mut self, ridernet: &mut dyn RiderNet) {
        self.call(ridernet, |fe, env| menu::action(fe, env, LIVE_EVENTS));
    }

    fn raised(&mut self) -> Vec<String> {
        std::mem::take(&mut self.nav)
    }

    fn online(&self) -> (bool, bool, i32) {
        (self.values.bool(ONLINE_ENABLED), self.values.bool(ONLINE_PRIVILEGE), self.values.int(ONLINE_STATUS))
    }
}

#[test]
fn the_gate_and_the_row_stay_the_discs_without_the_port_layer_or_a_sign_in() {
    let mut menu = Menu::new(false);
    let mut fake = Fake::default();
    assert!(!menu.call(&mut fake, gate), "no port layer: the disc's popup");
    assert!(!menu.call(&mut fake, rider_net), "no port layer: the disc's home");
    let mut menu = Menu::new(true);
    assert!(!menu.call(&mut NoRiderNet::default(), gate), "no sign-in in this program: the disc's popup");
    assert!(!menu.call(&mut NoRiderNet::default(), rider_net));
    menu.live_events(&mut NoRiderNet::default());
    assert_eq!(menu.raised(), ["fe_online_user_required_gate"]);
    assert_eq!(fake.entered, 0);
}

#[test]
fn the_online_values_follow_the_hubs_status_and_the_session() {
    let mut menu = Menu::new(true);
    let mut fake = Fake { session: Some("frosty".into()), link: Link::Connecting, ..Fake::default() };
    menu.frames_until_raised(&mut fake, 1);
    assert_eq!(menu.online(), (false, false, 0), "the first frame sees no change: the hub's 6, 7, 8 post next");
    fake.link = Link::Connected;
    menu.frames_until_raised(&mut fake, 1);
    assert_eq!(
        (menu.fe.hub_status, menu.online()),
        (3, (true, true, 0)),
        "1, 2, 3 posted: 1 → 2 crosses 2 (0x82393A18)"
    );
    menu.frames_until_raised(&mut fake, 1);
    assert_eq!(menu.fe.hub_status, 4, "CONNECTED (9) posted the update after");
    fake.link = Link::Unreachable;
    menu.frames_until_raised(&mut fake, 2);
    assert_eq!((menu.fe.hub_status, menu.online()), (0, (true, true, 0)), "9 → 3 posted: the session is held");
    fake.link = Link::SignedOut;
    menu.frames_until_raised(&mut fake, 1);
    assert_eq!(menu.online(), (false, false, 0), "the session ended: the values again");
    let mut menu = Menu::new(true);
    menu.fe.pads.active = None;
    fake.link = Link::SignedOut;
    menu.frames_until_raised(&mut fake, 1);
    fake.link = Link::Connected;
    menu.frames_until_raised(&mut fake, 1);
    assert_eq!(menu.online(), (false, false, 0));
}

#[test]
fn connected_global_events_take_the_discs_direct_route() {
    let mut menu = Menu::new(true);
    let mut fake = Fake { session: Some("frosty".into()), link: Link::Connected, ..Fake::default() };
    menu.fe.signin.start_sign_in_message(&mut menu.values);
    assert_eq!(menu.frames_until_raised(&mut fake, 40), [SIGNIN_SUCCESS]);
    assert_eq!((menu.fe.hub_status, menu.online()), (6, (true, true, 2)));
    menu.live_events(&mut fake);
    assert_eq!(menu.raised(), [GLOBAL_WALL]);
    assert_eq!((menu.fe.game_mode, menu.values.int(0x232)), (3, 0xF));
    assert_eq!(fake.entered, 0, "the values set: no gate");
}

#[test]
fn the_prompt_signs_in_connects_and_chooses_global_events_again() {
    let mut menu = Menu::new(true);
    let mut fake = Fake::default();
    menu.live_events(&mut fake);
    assert_eq!((menu.raised(), menu.fe.ava.ridernet.flow), (vec![PROMPT.to_string()], Flow::Prompt));
    menu.call(&mut fake, |fe, env| nav_action(fe, env, SIGN_IN_ACTION));
    assert_eq!((menu.raised(), menu.fe.ava.ridernet.flow, fake.began), (vec![WAIT.to_string()], Flow::SigningIn, 1));
    assert!(menu.values.str(crate::game::fe::popup::POPUP_BODY).contains("web browser"));
    assert!(menu.fe.busy.choice().1.is_some(), "the busy icon shows while it waits");
    fake.ends = VecDeque::from([None, Some(Ok(Session::SignedIn { name: "frosty".into() }))]);
    menu.call(&mut fake, update);
    assert!(menu.raised().is_empty(), "still waiting");
    fake.session = Some("frosty".into());
    fake.link = Link::Connecting;
    menu.call(&mut fake, update);
    assert_eq!((menu.raised().len(), menu.fe.ava.ridernet.flow), (0, Flow::Connecting), "the wait stays up");
    menu.call(&mut fake, update);
    assert_eq!(menu.online(), (false, false, 0));
    fake.link = Link::Connected;
    menu.call(&mut fake, update);
    assert!(menu.raised().is_empty(), "the wait stays up until the online sign-in op ended");
    assert_eq!(menu.frames_until_raised(&mut fake, 40), [SIGNIN_SUCCESS, WAIT_CLOSE, GLOBAL_WALL]);
    assert!(menu.fe.signin.logged_in() && !menu.fe.signin.running());
    assert_eq!((menu.online(), menu.fe.game_mode), ((true, true, 2), 3));
    assert_eq!(menu.fe.ava.ridernet.flow, Flow::Idle);
    assert!(menu.fe.busy.choice().1.is_none(), "the busy icon is gone");
}

#[test]
fn a_player_signed_in_waits_for_the_connection_at_the_gate() {
    let mut menu = Menu::new(true);
    let mut fake = Fake { session: Some("frosty".into()), link: Link::Connecting, ..Fake::default() };
    menu.live_events(&mut fake);
    assert_eq!((menu.raised(), menu.fe.ava.ridernet.flow), (vec![WAIT.to_string()], Flow::Connecting));
    assert_eq!((fake.connects, fake.began, menu.fe.signin.running()), (0, 0, true));
    assert!(menu.values.str(crate::game::fe::popup::POPUP_BODY).contains("Connecting"));
    fake.link = Link::Unreachable;
    let raised = menu.frames_until_raised(&mut fake, 20);
    assert_eq!(fake.connects, 1, "the check's connect job sent the service's check");
    assert_eq!(raised, [SIGNIN_FAILED, WAIT_CLOSE, MESSAGE]);
    let text = menu.loc.text("TXT_ONLINE_REQUIRED").to_string();
    let shown = crate::game::fe::ava::shown(&text, menu.fe.ava.glyphs.as_ref());
    assert_eq!(menu.values.str(crate::game::fe::popup::POPUP_BODY), shown);
    menu.call(&mut fake, |fe, env| nav_action(fe, env, CLOSED_ACTION));
    assert_eq!((menu.raised().len(), menu.fe.ava.ridernet.flow), (0, Flow::Idle), "the main menu, offline");
    assert_eq!(menu.online(), (true, true, 0));
    menu.live_events(&mut fake);
    assert_eq!((menu.raised(), menu.values.int(0x1F4)), (vec!["go_to_fereconnect".to_string()], 3));
    let mut menu = Menu::new(true);
    let mut fake = Fake { session: Some("frosty".into()), link: Link::Connecting, ..Fake::default() };
    menu.live_events(&mut fake);
    menu.call(&mut fake, |fe, env| nav_action(fe, env, CANCEL_ACTION));
    assert_eq!((menu.raised(), menu.fe.ava.ridernet.flow, fake.cancelled), (vec![WAIT.to_string()], Flow::Idle, 0));
    assert!(menu.fe.signin.running(), "the op runs on");
    let mut menu = Menu::new(true);
    menu.live_events(&mut fake);
    menu.raised();
    fake.link = Link::SignedOut;
    menu.call(&mut fake, update);
    assert_eq!((menu.raised(), menu.fe.ava.ridernet.flow), (vec![WAIT_CLOSE.to_string()], Flow::Idle));
}

#[test]
fn the_gate_posts_the_sign_in_op_once_connected_and_a_failed_op_shows_its_text() {
    let mut menu = Menu::new(true);
    let mut fake = Fake { session: Some("frosty".into()), link: Link::Connecting, ..Fake::default() };
    menu.live_events(&mut fake);
    menu.raised();
    assert_eq!(menu.fe.signin.state(), Some(0));
    assert_eq!(menu.values.int(0x2E), 1, "dp_background_transition.transitionState");
    fake.link = Link::Connected;
    for _ in 0..40 {
        if menu.fe.signin.state() == Some(8) {
            break;
        }
        assert!(menu.frames_until_raised(&mut fake, 1).is_empty(), "the wait stays up");
    }
    assert_eq!(menu.fe.signin.state(), Some(8));
    fake.link = Link::Unreachable;
    for _ in 0..3 {
        let fe = Some(&mut menu.fe);
        crate::game::signin::glue::game_frame(&mut menu.live, fe, &mut fake, &mut menu.values, &mut menu.loc, 1.0);
    }
    assert!(!menu.fe.signin.running());
    fake.link = Link::Connected;
    menu.call(&mut fake, crate::game::signin::reconnect::complete);
    menu.call(&mut fake, update);
    assert_eq!(menu.raised(), [SIGNIN_FAILED, WAIT_CLOSE, MESSAGE]);
    let text = menu.loc.text("TXT_ONLINE_REQUIRED").to_string();
    let shown = crate::game::fe::ava::shown(&text, menu.fe.ava.glyphs.as_ref());
    assert_eq!(menu.values.str(crate::game::fe::popup::POPUP_BODY), shown);
    assert_eq!(menu.fe.ava.ridernet.flow, Flow::Message);
    assert!(!menu.fe.signin.running(), "no op posted again");
    menu.call(&mut fake, |fe, env| nav_action(fe, env, CLOSED_ACTION));
    assert_eq!((menu.raised().len(), menu.fe.ava.ridernet.flow), (0, Flow::Idle));
    menu.frames_until_raised(&mut fake, 5);
    assert!(!menu.fe.signin.running() && !menu.fe.signin.logged_in());
}

#[test]
fn ridernets_row_asks_for_a_sign_in_and_opens_the_home_either_way() {
    let mut menu = Menu::new(true);
    let mut fake = Fake::default();
    assert!(menu.call(&mut fake, rider_net));
    assert_eq!((menu.raised(), menu.fe.ava.ridernet.entry), (vec![PROMPT.to_string()], Entry::RiderNet));
    menu.call(&mut fake, |fe, env| nav_action(fe, env, CLOSED_ACTION));
    assert_eq!(menu.raised(), [RIDERNET_HOME]);
    assert!(menu.call(&mut fake, rider_net));
    menu.call(&mut fake, |fe, env| nav_action(fe, env, SIGN_IN_ACTION));
    fake.ends = VecDeque::from([Some(Ok(Session::SignedIn { name: "frosty".into() }))]);
    fake.session = Some("frosty".into());
    fake.link = Link::Connecting;
    menu.call(&mut fake, update);
    menu.raised();
    fake.link = Link::Connected;
    assert_eq!(menu.frames_until_raised(&mut fake, 40), [SIGNIN_SUCCESS, WAIT_CLOSE, RIDERNET_HOME]);
    assert_eq!(menu.online(), (true, true, 2));
    fake.link = Link::Unreachable;
    assert!(!menu.call(&mut fake, rider_net));
    assert_eq!((menu.raised().len(), fake.connects), (0, 1));
    let mut fake = Fake::default();
    menu.call(&mut fake, rider_net);
    menu.call(&mut fake, |fe, env| nav_action(fe, env, SIGN_IN_ACTION));
    menu.raised();
    fake.ends = VecDeque::from([Some(Err(SignInFailure::TimedOut))]);
    menu.call(&mut fake, update);
    assert_eq!(menu.raised(), [WAIT_CLOSE, MESSAGE]);
    menu.call(&mut fake, |fe, env| nav_action(fe, env, CLOSED_ACTION));
    assert_eq!(menu.raised(), [RIDERNET_HOME]);
}

#[test]
fn a_sign_in_that_did_not_finish_says_why_and_cancel_ends_the_wait() {
    let mut menu = Menu::new(true);
    let mut fake = Fake::default();
    menu.call(&mut fake, gate);
    menu.call(&mut fake, |fe, env| nav_action(fe, env, SIGN_IN_ACTION));
    menu.raised();
    fake.ends = VecDeque::from([Some(Err(SignInFailure::Denied("access_denied (The fake said no)".into())))]);
    menu.call(&mut fake, update);
    assert_eq!(menu.raised(), [WAIT_CLOSE, MESSAGE]);
    let body = menu.values.str(crate::game::fe::popup::POPUP_BODY).to_string();
    assert!(body.contains("did not finish") && body.contains("access_denied"), "{body}");
    assert_eq!(menu.fe.ava.ridernet.flow, Flow::Message);
    menu.call(&mut fake, |fe, env| nav_action(fe, env, CLOSED_ACTION));
    assert_eq!(menu.fe.ava.ridernet.flow, Flow::Idle);
    menu.call(&mut fake, gate);
    menu.call(&mut fake, |fe, env| nav_action(fe, env, SIGN_IN_ACTION));
    menu.call(&mut fake, |fe, env| nav_action(fe, env, CANCEL_ACTION));
    assert_eq!((fake.cancelled, menu.fe.ava.ridernet.flow), (1, Flow::Idle));
    menu.raised();
    fake.ends = VecDeque::from([Some(Ok(Session::SignedIn { name: "late".into() }))]);
    menu.call(&mut fake, update);
    assert!(menu.raised().is_empty(), "nothing after a cancel");
}

#[test]
fn a_sign_in_that_cannot_start_says_why_without_a_wait() {
    let mut menu = Menu::new(true);
    let mut fake = Fake { refuse_begin: Some(SignInFailure::NoBrowser("no browser".into())), ..Fake::default() };
    menu.call(&mut fake, gate);
    menu.raised();
    menu.call(&mut fake, |fe, env| nav_action(fe, env, SIGN_IN_ACTION));
    assert_eq!(menu.raised(), [MESSAGE]);
    assert!(menu.values.str(crate::game::fe::popup::POPUP_BODY).contains("could not be opened"));
    assert_eq!(menu.fe.ava.ridernet.flow, Flow::Message);
}

fn explore_event() -> ssx_assets::career::Event {
    ssx_assets::career::Event {
        key: 0x51,
        name: String::new(),
        drop: 0x77,
        event_type: 0,
        drop_type: ssx_assets::career::DropType::Explore,
        mode: String::new(),
        slot: String::new(),
        peak_short: String::new(),
        hud_title: String::new(),
        hud_body: String::new(),
        goal_body: String::new(),
        results_title: String::new(),
        results_body: String::new(),
        unlock_text: String::new(),
        deadly_descent: false,
        warning: 0,
        time_of_day: 0,
        cost: 0,
        difficulty: 0,
        reward: 0,
        places: None,
        targets: Vec::new(),
        required: Vec::new(),
        unk_b683b553: Vec::new(),
        rivals: Vec::new(),
        forced: Vec::new(),
        ghost_drop: false,
        unk_89d02fa4: false,
        unk_12bccfb5: 0,
        unk_0b03fc19: None,
        unk_98e9ebcc: Vec::new(),
        custom_status: 0,
        unk_links: [0; 3],
        peak_ref: 0,
        helicopter: 0,
        map_point: [0.0; 2],
        point: [0.0; 3],
    }
}

#[test]
fn a_restart_and_a_quit_reach_the_live_events_in_game_mode_3() {
    let mut menu = Menu::new(true);
    let mut rn = NoRiderNet::default();
    menu.fe.game_mode = 3;
    (menu.live.charge, menu.live.charge_latch) = (false, true);
    menu.call(&mut rn, crate::game::fe::menus::pause::do_restart);
    assert_eq!(menu.fe.level_messages, [2]);
    crate::game::signin::glue::game_frame(
        &mut menu.live,
        Some(&mut menu.fe),
        &mut rn,
        &mut menu.values,
        &mut menu.loc,
        1.0,
    );
    assert!(menu.live.charge && !menu.live.charge_latch, "state 2: the latch copied, then cleaned up");
    assert!(menu.fe.level_messages.is_empty());
    menu.live.in_event_level = true;
    menu.call(&mut rn, crate::game::fe::flow::leave_level);
    assert_eq!(menu.fe.level_messages, [5]);
    crate::game::signin::glue::game_frame(
        &mut menu.live,
        Some(&mut menu.fe),
        &mut rn,
        &mut menu.values,
        &mut menu.loc,
        1.0,
    );
    assert!(!menu.live.in_event_level, "state 5: +0x3FC cleared");
    menu.fe.game_mode = 0;
    (menu.live.charge, menu.live.charge_latch) = (false, true);
    menu.call(&mut rn, crate::game::fe::menus::pause::do_restart);
    crate::game::signin::glue::game_frame(
        &mut menu.live,
        Some(&mut menu.fe),
        &mut rn,
        &mut menu.values,
        &mut menu.loc,
        1.0,
    );
    assert!(!menu.live.charge && menu.live.charge_latch && menu.fe.level_messages.is_empty());
}

#[test]
fn online_the_post_flags_wait_for_the_results_object_s_end() {
    use crate::game::records::results::{self, ReportFacts, ResultsRun, RunFacts};
    let mut menu = Menu::new(true);
    let mut rn = NoRiderNet::default();
    let facts = RunFacts {
        drop: 1,
        event_type: 0,
        score: 10,
        dead: false,
        board_value: u32::MAX,
        equip_wall_id: u32::MAX,
        challenge: None,
        ui_1d7: false,
    };
    let live = ReportFacts { live: true, board: false, state: 6 };
    let run = ResultsRun::posted(results::run_report(facts), 0, false, 0, live);
    menu.fe.results_run = Some(run);
    menu.call(&mut rn, |fe, env| crate::game::fe::flow::results_posted(fe, env, false));
    menu.call(&mut rn, crate::game::fe::flow::results_processed);
    assert!(!menu.values.bool(0x1B2), "not at Results_Process");
    crate::game::signin::glue::game_frame(
        &mut menu.live,
        Some(&mut menu.fe),
        &mut rn,
        &mut menu.values,
        &mut menu.loc,
        1.0,
    );
    assert!(!menu.values.bool(0x1B2), "not before the profile's save ended");
    menu.fe.results_run.as_mut().expect("the object").saved(0);
    crate::game::signin::glue::game_frame(
        &mut menu.live,
        Some(&mut menu.fe),
        &mut rn,
        &mut menu.values,
        &mut menu.loc,
        1.0,
    );
    assert!(menu.fe.results_run.is_none() && menu.values.bool(0x1B2) && menu.values.bool(0x1B3), "outcome 0");
    let off = ReportFacts { live: false, board: true, state: 0 };
    menu.fe.results_run = Some(ResultsRun::posted(results::run_report(facts), 0, false, 2, off));
    menu.call(&mut rn, |fe, env| crate::game::fe::flow::results_posted(fe, env, false));
    menu.call(&mut rn, crate::game::fe::flow::results_processed);
    assert!(!menu.values.bool(0x1B2), "offline not at Results_Process either");
    menu.fe.results_run.as_mut().expect("the object").saved(2);
    crate::game::signin::glue::game_frame(
        &mut menu.live,
        Some(&mut menu.fe),
        &mut rn,
        &mut menu.values,
        &mut menu.loc,
        1.0,
    );
    assert!(menu.fe.results_run.is_none() && menu.values.bool(0x1B2) && menu.values.bool(0x1B3), "outcome 1 offline");
    menu.call(&mut rn, |fe, env| crate::game::fe::flow::results_posted(fe, env, false));
    menu.call(&mut rn, crate::game::fe::flow::results_processed);
    assert!(menu.values.bool(0x1B2) && menu.values.bool(0x1B3), "no object: at once");
    let mut v = UiValues::new();
    for (outcome, live, once, successful) in [
        (1, false, true, true),
        (1, true, false, true),
        (1, true, true, false),
        (2, true, true, true),
        (5, false, false, false),
    ] {
        crate::game::fe::flow::upload_ended(&mut v, outcome, live, once);
        assert_eq!((v.bool(0x1B2), v.bool(0x1B3)), (true, successful), "outcome {outcome}, live {live}, once {once}");
    }
}

#[test]
fn the_hub_s_status_changes_reach_the_live_events_in_game_mode_3() {
    let mut menu = Menu::new(true);
    let mut fake = Fake { session: Some("frosty".into()), link: Link::Connected, ..Fake::default() };
    menu.live.game_state = -1;
    let frames = |menu: &mut Menu, fake: &mut Fake| {
        for _ in 0..2 {
            let fe = Some(&mut menu.fe);
            crate::game::signin::glue::game_frame(&mut menu.live, fe, fake, &mut menu.values, &mut menu.loc, 1.0);
        }
    };
    frames(&mut menu, &mut fake);
    assert_eq!((menu.fe.hub_status, menu.live.game_state), (4, 4), "game mode 0: the manager's own listener");
    menu.fe.game_mode = 3;
    fake.link = Link::SignedOut;
    frames(&mut menu, &mut fake);
    assert_eq!((menu.fe.hub_status, menu.live.game_state), (0, 0));
    fake.link = Link::Connected;
    frames(&mut menu, &mut fake);
    assert_eq!((menu.fe.hub_status, menu.live.game_state), (4, 4));
    assert!(!menu.fe.hub_logged_in_once, "status 4 is not 6");
}

mod reconnect;
mod signin_screens;
