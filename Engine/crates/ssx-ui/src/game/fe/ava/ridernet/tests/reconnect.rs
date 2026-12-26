use super::*;
use crate::game::fe::popup::POPUP_BODY;
use crate::game::signin::reconnect::{
    self, DO_FE_SIGNIN, DO_RECONNECT_CANCEL, DO_RECONNECT_SUCCESS, RECONNECTING_MODE, SIGNIN_FAILED, SIGNIN_SUCCESS,
};
use crate::game::signin::status::{self, KIND_DISCONNECT};

const RECONNECT: &str = "go_to_fereconnect";
const POSTED: usize = 2;

fn logged_in() -> (Menu, Fake) {
    let mut menu = Menu::new(true);
    let mut fake = Fake { session: Some("frosty".into()), link: Link::Connecting, ..Fake::default() };
    menu.live_events(&mut fake);
    menu.raised();
    fake.link = Link::Connected;
    assert_eq!(menu.frames_until_raised(&mut fake, 40), [SIGNIN_SUCCESS, WAIT_CLOSE, GLOBAL_WALL]);
    assert_eq!((menu.fe.hub_status, menu.online()), (6, (true, true, 2)));
    menu.fe.game_mode = -1;
    (menu, fake)
}

fn action(menu: &mut Menu, fake: &mut Fake, name: &'static str) {
    menu.call(fake, |fe, env| assert!(reconnect::nav_action(fe, env, name)));
}

fn queued(menu: &Menu) -> Vec<(u32, String)> {
    menu.fe.notifications.queued().iter().map(|r| (r.head.kind, r.head.title.clone())).collect()
}

#[test]
fn the_status_maps_to_the_online_status_as_0x82393e30() {
    let mapped: Vec<i32> = (-1..=7).map(status::online_status_value).collect();
    assert_eq!(mapped, [0, 0, 0, 0, 0, 0, 1, 2, 0]);
    let mut loc = Localization::empty(Language::English);
    let r = status::disconnect_record(&mut loc, true, true);
    assert_eq!((r.head.kind, r.time, r.head.icon.as_str()), (7, 0, crate::game::fe::notify::GENERIC_ICON));
    assert_eq!(r.head.title, loc.text("TXT_DISCONNECT_TITLE_EA"));
    let r = status::disconnect_record(&mut loc, false, false);
    assert_eq!((r.head.kind, r.head.message.clone()), (KIND_DISCONNECT, loc.text("TXT_DISCONNECT_DESC")));
}

#[test]
fn a_lost_connection_posts_the_notice_empties_the_lists_and_global_events_reconnect() {
    let (mut menu, mut fake) = logged_in();
    menu.live.cache.answered = true;
    menu.live.cache.tracks.insert(9);
    let before = queued(&menu).len();
    fake.link = Link::Unreachable;
    menu.frames_until_raised(&mut fake, POSTED);
    assert_eq!((menu.fe.hub_status, menu.online()), (0, (true, true, 0)), "the session held: 0x22D stays");
    assert!(menu.live.cache.tracks.is_empty() && !menu.live.cache.answered, "0x82413608 (the frame's last step)");
    let notices = queued(&menu);
    assert_eq!(notices.len(), before + 1);
    let title = menu.loc.text("TXT_DISCONNECT_TITLE");
    assert!(notices.contains(&(KIND_DISCONNECT, title)), "type 6, not connected: the plain texts");
    menu.live_events(&mut fake);
    assert_eq!((menu.raised(), menu.values.int(RECONNECTING_MODE)), (vec![RECONNECT.to_string()], 3));
    action(&mut menu, &mut fake, DO_FE_SIGNIN);
    assert_eq!((menu.raised(), menu.fe.screen), (vec!["backgroundcontainer_enable".to_string()], 0x45));
    assert!(menu.fe.signin.running());
    let connects = fake.connects;
    assert_eq!(menu.frames_until_raised(&mut fake, 40), [SIGNIN_FAILED]);
    assert_eq!(fake.connects, connects + 1, "the configuration fetch sent the service's check again");
    let failed = crate::game::signin::failure_text(1, 2, false);
    assert_eq!(menu.values.str(POPUP_BODY), menu.loc.text(failed), "the failed op's text for the disc's popup");
    fake.link = Link::Connected;
    action(&mut menu, &mut fake, DO_FE_SIGNIN);
    menu.raised();
    assert_eq!(menu.frames_until_raised(&mut fake, 40), [SIGNIN_SUCCESS]);
    assert_eq!(menu.online(), (true, true, 2));
    action(&mut menu, &mut fake, DO_RECONNECT_SUCCESS);
    assert_eq!(menu.raised(), [GLOBAL_WALL]);
    assert_eq!((menu.fe.game_mode, menu.values.int(RECONNECTING_MODE)), (3, 0));
}

#[test]
fn a_service_that_stops_answering_during_the_op_ends_it_and_cancel_goes_back() {
    let (mut menu, mut fake) = logged_in();
    fake.link = Link::Unreachable;
    menu.frames_until_raised(&mut fake, POSTED);
    menu.live_events(&mut fake);
    menu.raised();
    fake.link = Link::Connected;
    action(&mut menu, &mut fake, DO_FE_SIGNIN);
    menu.raised();
    menu.frames_until_raised(&mut fake, 1);
    fake.link = Link::Unreachable;
    assert_eq!(menu.frames_until_raised(&mut fake, 40), [SIGNIN_FAILED]);
    assert!(!menu.fe.signin.running() && !menu.fe.signin.logged_in());
    action(&mut menu, &mut fake, DO_RECONNECT_CANCEL);
    assert_eq!((menu.raised(), menu.values.int(RECONNECTING_MODE)), (vec!["go_to_menu".to_string()], 0));
}

#[test]
fn explores_gate_continues_offline_or_reconnects_to_explores_wall() {
    let (mut menu, mut fake) = logged_in();
    menu.values.set_bool(0xA2, true);
    fake.link = Link::Unreachable;
    menu.frames_until_raised(&mut fake, POSTED);
    let explore = |menu: &mut Menu, fake: &mut Fake| menu.call(fake, |fe, env| menu::action(fe, env, "A_MenuExplore"));
    explore(&mut menu, &mut fake);
    assert_eq!((menu.raised(), menu.values.int(RECONNECTING_MODE)), (vec!["explore_gate_execute".to_string()], 2));
    action(&mut menu, &mut fake, DO_RECONNECT_CANCEL);
    assert_eq!((menu.raised(), menu.values.int(RECONNECTING_MODE)), (vec!["go_to_explorerange".to_string()], 0));
    explore(&mut menu, &mut fake);
    menu.raised();
    action(&mut menu, &mut fake, DO_RECONNECT_SUCCESS);
    assert_eq!((menu.raised(), menu.fe.game_mode), (vec!["go_to_explore_wall_menu".to_string()], 0));
}

#[test]
fn a_session_that_ends_clears_the_values_and_the_gate_asks_again() {
    let (mut menu, mut fake) = logged_in();
    fake.link = Link::SignedOut;
    fake.session = None;
    menu.frames_until_raised(&mut fake, POSTED);
    assert_eq!((menu.fe.hub_status, menu.online()), (0, (false, false, 0)));
    menu.live_events(&mut fake);
    assert_eq!(menu.raised(), [PROMPT]);
}

#[test]
fn the_game_modes_take_the_status_change_their_way() {
    let (mut menu, mut fake) = logged_in();
    menu.fe.game_mode = 3;
    let before = queued(&menu).len();
    fake.link = Link::Unreachable;
    menu.frames_until_raised(&mut fake, POSTED);
    assert!(menu.live.ending_notice);
    assert_eq!(queued(&menu).len(), before);
    let (mut menu, mut fake) = logged_in();
    (menu.fe.game_mode, menu.fe.level_start.set_up) = (0, true);
    fake.link = Link::Unreachable;
    menu.frames_until_raised(&mut fake, POSTED);
    assert!(queued(&menu).iter().any(|(kind, _)| *kind == KIND_DISCONNECT + 1));
}

#[test]
fn the_friends_screen_offers_its_disconnect_popup_outside_global_events() {
    for mode in [-1, 3] {
        let (mut menu, mut fake) = logged_in();
        menu.fe.game_mode = mode;
        menu.fe.friend_screen.active = true;
        menu.values.clear_dirty();
        fake.link = Link::Unreachable;
        menu.frames_until_raised(&mut fake, POSTED);
        menu.call(&mut fake, crate::game::fe::ridernet::friends::update);
        let popup = menu.raised().iter().any(|e| e == "go_to_activityfeed_networkdisconnect_popup");
        assert_eq!(popup, mode != 3, "game mode {mode}");
        if popup {
            let body = menu.loc.text("TXT_ACTIVITYFEED_FIRST_PARTY_DISCONNECT_BODY");
            assert_eq!(menu.values.str(POPUP_BODY), body, "not connected: the first party's text");
        }
    }
}
