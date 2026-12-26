use ssx_assets::career::{CareerDb, DropType};
use ssx_ridernet_proto::Online;
use ssx_ridernet_proto::testkit::Scripted;

use super::*;
use crate::game::fe::popup::POPUP_BODY;
use crate::game::fe::progression::{NO_SCREEN, PENDING_NAVIGATION, PREVIOUS};
use crate::game::liveevents::cache::EventCache;
use crate::game::loc::{Language, Localization};
use crate::game::ridernet::{Link, RiderNet, Session, SignInFailure};
use crate::game::values::UiValues;

const CAMPAIGN: u32 = 0x0062_0002;
const CUSTOM: u32 = 0x0062_0003;

struct Net {
    link: Link,
    online: Scripted,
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
}

struct Quit {
    fe: FrontEnd,
    values: UiValues,
    link: Link,
}

impl Quit {
    fn new(drop: u32, mode: i64, connected: bool) -> Self {
        let mut career = CareerDb::default();
        for (key, t) in [(CAMPAIGN, DropType::Campaign), (CUSTOM, DropType::Custom)] {
            career.events.push(crate::game::liveevents::drops::record(key, 0, t, 0, 0));
        }
        let mut fe = FrontEnd::without_data(career);
        fe.current_drop = drop;
        fe.game_mode = mode;
        if connected {
            fe.signin.hub.pump(Link::Connected);
        }
        assert_eq!(fe.signin.hub.manager.service_connected(), connected);
        let mut values = UiValues::default();
        values.set_int(PENDING_NAVIGATION, NO_SCREEN as i32);
        let link = if connected { Link::Connected } else { Link::Unreachable };
        Quit { fe, values, link }
    }

    fn call(&mut self, f: impl FnOnce(&mut FrontEnd, &mut FeEnv)) -> Vec<String> {
        let mut loc = Localization::empty(Language::English);
        let mut nav = Vec::new();
        let mut net = Net { link: self.link, online: Scripted::new() };
        let mut cache = EventCache::default();
        let geocache = crate::game::geocache::GeoCache::new(0);
        let mut env = FeEnv {
            values: &mut self.values,
            loc: &mut loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut net,
            live_events: (&mut cache, 0),
            geocache: &geocache,
        };
        f(&mut self.fe, &mut env);
        nav
    }

    fn pending(&self) -> u32 {
        self.values.int(PENDING_NAVIGATION) as u32
    }

    fn set_quit_to_main_menu(&mut self, second: &str) -> Vec<String> {
        let args = ["disconnect".to_owned(), second.to_owned()];
        self.call(|fe, env| set_quit_to_main_menu(fe, env, &args))
    }
}

#[test]
fn online_the_global_events_quit_goes_on_without_the_popup() {
    let mut q = Quit::new(CUSTOM, 3, true);
    let nav = q.call(game_quit_complete);
    assert!(!nav.iter().any(|n| n == QUITSTAGE_DISCONNECT), "{nav:?}");
    assert_eq!(q.values.str(POPUP_BODY), "");
    assert_eq!(q.pending(), PREVIOUS, "the quit's return (0x82635980)");
}

#[test]
fn offline_the_global_events_quit_shows_the_popup_with_the_tags_text() {
    for (link, key) in [
        (Link::Connected, EA_SERVERS_TEXT),
        (Link::Unreachable, FIRST_PARTY_TEXT),
        (Link::Connecting, FIRST_PARTY_TEXT),
        (Link::SignedOut, FIRST_PARTY_TEXT),
    ] {
        let mut q = Quit::new(CUSTOM, 3, false);
        q.link = link;
        let nav = q.call(game_quit_complete);
        assert_eq!(nav, [QUITSTAGE_DISCONNECT], "{link:?}");
        assert_eq!(q.values.str(POPUP_BODY), key, "{link:?}");
        assert_eq!(q.pending(), NO_SCREEN, "no quit's return before the popup's close");
    }
}

#[test]
fn outside_game_mode_3_no_popup_either_way() {
    for connected in [false, true] {
        let mut q = Quit::new(CUSTOM, 0, connected);
        let nav = q.call(game_quit_complete);
        assert!(nav.is_empty(), "{nav:?}");
        assert_eq!(q.pending(), PREVIOUS);
    }
}

#[test]
fn quit_to_main_menu_set_skips_the_popup_and_returns_to_the_main_menu() {
    let mut q = Quit::new(CUSTOM, 3, false);
    q.fe.quit_to_main_menu = true;
    q.fe.recommend.chosen = Some(7);
    q.fe.change_gear = true;
    let nav = q.call(game_quit_complete);
    assert!(nav.is_empty(), "{nav:?}");
    assert_eq!(q.pending(), crate::game::fe::screens::id::MAIN_MENU);
    assert!(!q.fe.quit_to_main_menu && !q.fe.change_gear);
    assert_eq!(q.fe.recommend.chosen, None);
}

#[test]
fn the_world_tours_return_keeps_quit_to_main_menu() {
    let mut q = Quit::new(CAMPAIGN, 1, false);
    q.fe.quit_to_main_menu = true;
    q.call(game_quit_complete);
    assert!(q.fe.quit_to_main_menu);
    assert_ne!(q.pending(), crate::game::fe::screens::id::MAIN_MENU);
}

#[test]
fn set_quit_to_main_menu_sets_the_flag_and_quits_only_on_do_quit_action() {
    let mut q = Quit::new(CUSTOM, 3, false);
    assert_eq!(q.set_quit_to_main_menu("no_quit_action"), ["eventtimer_disable"]);
    assert!(q.fe.quit_to_main_menu);
    assert_eq!(q.pending(), NO_SCREEN);
    let mut q = Quit::new(CUSTOM, 3, false);
    let short = ["disconnect".to_owned()];
    assert_eq!(q.call(|fe, env| set_quit_to_main_menu(fe, env, &short)), ["eventtimer_disable"]);
    assert!(q.fe.quit_to_main_menu);
    assert_eq!(q.pending(), NO_SCREEN, "no second argument: no quit");
    let mut q = Quit::new(CUSTOM, 3, false);
    assert_eq!(q.set_quit_to_main_menu(DO_QUIT_ACTION), ["eventtimer_disable"]);
    assert_eq!(q.pending(), crate::game::fe::screens::id::MAIN_MENU);
    assert!(!q.fe.quit_to_main_menu, "the return took it");
}

#[test]
fn both_disconnect_routes_end_on_the_main_menu() {
    let mut q = Quit::new(CUSTOM, 3, false);
    q.set_quit_to_main_menu("no_quit_action");
    let nav = q.call(game_quit_complete);
    assert!(nav.is_empty(), "{nav:?}");
    assert_eq!(q.pending(), crate::game::fe::screens::id::MAIN_MENU);
    let mut q = Quit::new(CUSTOM, 3, false);
    assert_eq!(q.call(game_quit_complete), [QUITSTAGE_DISCONNECT]);
    q.set_quit_to_main_menu(DO_QUIT_ACTION);
    assert_eq!(q.pending(), crate::game::fe::screens::id::MAIN_MENU);
}

#[test]
fn the_main_menu_pending_navigation_opens_the_main_menu_or_the_ports_menu() {
    use crate::game::fe::screens::{id::MAIN_MENU, nav_event};
    for hub in [false, true] {
        let mut q = Quit::new(CUSTOM, 3, false);
        q.fe.ava.hub.on = hub;
        q.set_quit_to_main_menu(DO_QUIT_ACTION);
        let nav = q.call(crate::game::fe::progression::pending_navigation);
        let open = if hub { crate::game::fe::ava::hub::OPEN } else { nav_event(MAIN_MENU).unwrap_or_default() };
        assert_eq!(nav, [open], "hub {hub}");
        assert_eq!(q.fe.screen, MAIN_MENU);
        assert_eq!(q.pending(), NO_SCREEN);
    }
}
