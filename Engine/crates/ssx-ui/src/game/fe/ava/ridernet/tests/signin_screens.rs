use super::*;
use crate::game::fe::ActionParam;
use crate::game::fe::screens;
use crate::game::nav::REFUSED;

const RECONNECT: &str = "go_to_fereconnect";

fn connect(menu: &mut Menu, ridernet: &mut dyn RiderNet) {
    menu.call(ridernet, |fe, env| menu::action(fe, env, "A_MenuConnectEAServer"));
}

#[test]
fn the_connection_button_signs_in_with_the_ports_prompt_and_stays_on_the_main_menu() {
    let mut menu = Menu::new(true);
    let mut fake = Fake::default();
    let (screen, mode) = (menu.fe.screen, menu.fe.game_mode);
    connect(&mut menu, &mut fake);
    assert_eq!((menu.raised(), menu.fe.ava.ridernet.entry), (vec![PROMPT.to_string()], Entry::Connect));
    menu.call(&mut fake, |fe, env| nav_action(fe, env, SIGN_IN_ACTION));
    assert_eq!((menu.raised(), fake.began), (vec![WAIT.to_string()], 1));
    fake.ends = VecDeque::from([Some(Ok(Session::SignedIn { name: "frosty".into() }))]);
    fake.session = Some("frosty".into());
    fake.link = Link::Connecting;
    menu.call(&mut fake, update);
    assert_eq!((menu.raised().len(), menu.fe.ava.ridernet.flow), (0, Flow::Connecting));
    fake.link = Link::Connected;
    menu.call(&mut fake, update);
    assert_eq!(menu.frames_until_raised(&mut fake, 40), [SIGNIN_SUCCESS, WAIT_CLOSE]);
    assert_eq!((menu.online(), menu.fe.ava.ridernet.flow), ((true, true, 2), Flow::Idle));
    assert_eq!((menu.fe.screen, menu.fe.game_mode), (screen, mode), "the main menu stays");
    let mut menu = Menu::new(true);
    let mut fake = Fake::default();
    connect(&mut menu, &mut fake);
    menu.raised();
    menu.call(&mut fake, |fe, env| nav_action(fe, env, CLOSED_ACTION));
    assert_eq!((menu.raised().len(), menu.fe.ava.ridernet.flow), (0, Flow::Idle));
}

#[test]
fn the_connection_button_opens_screen_0x45_otherwise() {
    let mut menu = Menu::new(true);
    let mut fake = Fake { session: Some("frosty".into()), ..Fake::default() };
    menu.values.set_bool(ONLINE_ENABLED, true);
    connect(&mut menu, &mut fake);
    assert_eq!((menu.raised(), menu.fe.screen), (vec![RECONNECT.to_string()], screens::id::FE_RECONNECT));
    assert_eq!(fake.entered, 0, "the values set: no prompt");
    let mut menu = Menu::new(false);
    connect(&mut menu, &mut Fake::default());
    assert_eq!(menu.raised(), [RECONNECT]);
    let mut menu = Menu::new(true);
    connect(&mut menu, &mut NoRiderNet::default());
    assert_eq!(menu.raised(), [RECONNECT]);
}

#[test]
fn the_online_pass_button_opens_nothing() {
    let mut menu = Menu::new(true);
    let screen = menu.fe.screen;
    menu.call(&mut Fake::default(), |fe, env| menu::action(fe, env, "A_MenuOnlinePass"));
    assert!(menu.raised().is_empty());
    assert_eq!((menu.fe.screen, menu.values.str(0x32)), (screen, ""));
}

#[test]
fn no_action_of_the_main_menu_or_the_online_pass_reaches_the_sign_in_screens() {
    const MENUHUB: [&str; 17] = [
        "A_MenuActivityFeed",
        "A_MenuActivityFeedHighlight",
        "A_MenuCampaign",
        "A_MenuCampaignHighlight",
        "A_MenuConnectEAServer",
        "A_MenuExplore",
        "A_MenuExploreHighlight",
        "A_MenuFreeRide",
        "A_MenuFreeRideHighlight",
        "A_MenuLiveEvents",
        "A_MenuLiveEventsHighlight",
        "A_MenuOnlinePass",
        "A_MenuQuickSelect",
        "A_MenuQuickSelectHighlight",
        "A_MenuRiderNet",
        "A_MenuShowcase",
        "A_MenuSponsoredEvent",
    ];
    const ONLINEPASS: [&str; 3] =
        ["A_OnlinePassRedeemCode", "A_OnlinePassPurchaseOnlinePass", "A_OnlinePassSkipOnlinePass"];
    let actions = MENUHUB.iter().map(|a| ("menuhub", *a)).chain(ONLINEPASS.iter().map(|a| ("onlinepass", *a)));
    for (provider, name) in actions {
        for (layer, enabled, status) in [(true, false, 0), (true, true, 0), (true, true, 2), (false, false, 0)] {
            let mut menu = Menu::new(layer);
            menu.values.set_bool(0xA2, true);
            menu.values.set_bool(ONLINE_ENABLED, enabled);
            menu.values.set_int(ONLINE_STATUS, status);
            let param = ActionParam::default();
            menu.call(&mut Fake::default(), |fe, env| fe.action(env, provider, name, &param));
            let raised = menu.raised();
            assert!(raised.iter().all(|e| !REFUSED.contains(&e.as_str())), "{name}: {raised:?}");
            assert!(!(0x13..=0x1C).contains(&menu.fe.screen), "{name}: screen {:#x}", menu.fe.screen);
        }
    }
}
