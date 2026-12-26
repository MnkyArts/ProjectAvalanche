use ssx_assets::port_options::MenuFocus;

use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::fe::{FeEnv, FrontEnd, screens};

pub const GROUND_TUTORIAL: u32 = 0xB0F3_51A2;

pub const DP_SPONSORED: &str = "dp_sponsored_events_data";

pub const SPONSORED_EVENT: &str = "A_MenuSponsoredEvent";

pub const ENTRIES: [(&str, &str); 4] = [
    ("A_MenuCampaign", "world_tour"),
    ("A_MenuExplore", "explore"),
    ("A_MenuLiveEvents", "global_events"),
    ("A_MenuRiderNet", "ridernet"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuItem {
    pub item: String,
    pub desc: String,
    pub enabled: bool,
    pub focusable: bool,
    pub advance: &'static str,
    pub highlight: &'static str,
    pub rider_net: bool,
    pub back: &'static str,
}

#[derive(Clone, Debug, Default)]
pub struct MainMenu {
    pub items: Vec<MenuItem>,
    pub index: i32,
    pub locked: bool,
    pub active: bool,
    pub last: Option<&'static str>,
}

pub fn write_progress(fe: &FrontEnd, env: &mut FeEnv) {
    let cpro = fe.profile.attribs.get(&u32::from_be_bytes(*b"CPRO")).copied().unwrap_or(0);
    env.values.set_int(0x45, cpro as i32);
    env.values.set_int(0x58, fe.profile.deadly_descents_completed() as i32);
    let (medals, total) = crate::game::fe::explore::node_counts(fe, 0, 0);
    env.values.set_int(0x6F, medals);
    env.values.set_int(0x70, total);
    let earnings = fe.profile.persistent_stat(crate::game::activity::stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS);
    env.values.set_int(0x16E, earnings as i32);
}

pub fn ground_tutorial_done(fe: &FrontEnd) -> bool {
    fe.profile.drop_state(GROUND_TUTORIAL) == ssx_assets::career::profile::DropState::Completed
}

pub fn activate(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.menu.locked = false;
    fe.set_game_mode(env, -1);
    fe.set_screen(screens::id::MAIN_MENU);
    let unlocked = ground_tutorial_done(fe);
    env.values.set_bool(crate::game::values::id::FLOW_RECEIVE_NOTIFICATIONS, true);
    env.values.set_bool(0xA1, true);
    env.values.set_bool(0xA2, unlocked);
    env.values.set_bool(0xA3, unlocked);
    if unlocked {
        fe.profile.add_persistent_stat("TutorialComplete", 1);
        let id = ssx_physics::stats::stat_id(fe.executable, "TutorialComplete").unwrap_or_default();
        let add = if fe.executable.registers_game_update_time_stamp() { "TU2 0x825532E0" } else { "0x82588238" };
        fe.note(format!("menu: stat TutorialComplete += 1 ({add}({id:#x}, 2, 1))"));
    }
    let home = env.loc.text("TXT_SSX_HOME");
    env.values.set_str(0x32, home);
    env.values.set_str(0x33, "");
    env.values.set_int(0x1F4, 0);
    fe.note("FE manager event 1 (message 0xAD162AF6 {1})");
    write_progress(fe, env);
    build_list(fe, env);
    fe.menu.active = true;
    fe.publish.extend(["dp_debug_menu".into(), "dp_debug_menu_index".into(), DP_SPONSORED.into()]);
    env.nav_events.push("backgroundcontainer_disable".into());
}

pub fn build_list(fe: &mut FrontEnd, env: &mut FeEnv) {
    let v = &*env.values;
    let open = !v.bool(0x1B4);
    let campaign = open && v.bool(0xA1);
    let explore = open && v.bool(0xA2);
    let live = open && v.bool(0xA3);
    let (dd, done, total, earnings) = (v.int(0x58), v.int(0x6F), v.int(0x70), v.int(0x16E));
    let loc = &mut *env.loc;
    let earnings = loc.currency32(earnings, true);
    let back = if fe.ava.hub.on { crate::game::fe::ava::hub::MAIN_MENU_BACK } else { "" };
    fe.menu.items = vec![
        MenuItem {
            item: loc.text("TXT_M_GLOBE_CAMPAIGN"),
            desc: loc.format("TXT_MAIN_MENU_CAMPAIGN_DD_PROGRESS", &[&dd.to_string()]),
            enabled: campaign,
            focusable: campaign,
            advance: "A_MenuCampaign",
            highlight: "A_MenuCampaignHighlight",
            rider_net: false,
            back,
        },
        MenuItem {
            item: loc.text("TXT_M_GLOBE_EXPLORE"),
            desc: loc.format("TXT_MAIN_MENU_EXPLORE_PROGRESS", &[&done.to_string(), &total.to_string()]),
            enabled: explore,
            focusable: explore,
            advance: "A_MenuExplore",
            highlight: "A_MenuExploreHighlight",
            rider_net: false,
            back,
        },
        MenuItem {
            item: loc.text("TXT_M_GLOBE_LIVE_EVENTS"),
            desc: loc.format("TXT_MAIN_MENU_GLOBEL_EVENT_EARNINGS", &[&earnings]),
            enabled: live,
            focusable: live,
            advance: "A_MenuLiveEvents",
            highlight: "A_MenuLiveEventsHighlight",
            rider_net: false,
            back,
        },
        MenuItem {
            item: String::new(),
            desc: loc.text("TXT_MAIN_MENU_RIDERNET_DESC"),
            enabled: open,
            focusable: true,
            advance: "A_MenuRiderNet",
            highlight: "",
            rider_net: true,
            back,
        },
    ];
    let hidden = fe.hidden.get("main").cloned().unwrap_or_default();
    fe.menu.items.retain(|it| ENTRIES.iter().find(|(a, _)| *a == it.advance).is_none_or(|(_, e)| !hidden.contains(e)));
    let at = |advance: &str| fe.menu.items.iter().position(|it| it.advance == advance);
    let modes = [(campaign, "A_MenuCampaign"), (explore, "A_MenuExplore"), (live, "A_MenuLiveEvents")];
    let first_open = modes.iter().find_map(|&(open, a)| if open { at(a) } else { None });
    let first_open = first_open.and_then(|i| i32::try_from(i).ok()).unwrap_or(0);
    fe.menu.index = match fe.menu_focus {
        MenuFocus::FirstItem => first_open,
        // PORT(choice): the option "Menus: the last item picked" focuses the item last picked while it is enabled and
        // focusable (else the first open mode); the game's build 0x825DC168 always focuses the first open mode.
        MenuFocus::LastItem => last_picked(&fe.menu).unwrap_or(first_open),
    };
}

fn last_picked(menu: &MainMenu) -> Option<i32> {
    let last = menu.last?;
    let at = menu.items.iter().position(|it| it.advance == last && it.enabled && it.focusable)?;
    i32::try_from(at).ok()
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    if !fe.menu.active || fe.screen != screens::id::MAIN_MENU {
        return;
    }
    let mut published = false;
    if fe.feed.sponsored.take_dirty() {
        fe.publish.push(DP_SPONSORED.into());
        published = true;
    }
    let status = crate::game::signin::status::ONLINE_STATUS;
    if (env.values.is_dirty(status) && env.values.int(status) != 2) || fe.menu.locked {
        build_list(fe, env);
        fe.publish.push("dp_debug_menu".into());
        if !published {
            fe.publish.push(DP_SPONSORED.into());
        }
    }
    fe.menu.locked = env.values.bool(0x1B4);
}

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str) {
    if let Some(it) = fe.menu.items.iter().find(|it| it.advance == action) {
        fe.menu.last = Some(it.advance);
    }
    match action {
        "A_MenuCampaign" => {
            fe.note("FE manager event 5 (FEMoveFromModeSelectToGlobe {1}): game mode 1");
            fe.set_game_mode(env, 1);
            fe.fe_mode = 1;
            fe.menu_selection = 1;
            if fe.profile.new_game_active() {
                fe.profile.start_new_game();
                fe.note(format!("Profile_StartNewGame → state {}", fe.profile.new_game_state));
            } else {
                fe.go_to_screen(env, screens::id::CAMPAIGN_RANGE);
            }
            fe.note("message 0x32B67D88");
            fe.menu.active = false;
        }
        "A_MenuExplore" if env.values.bool(0xA2) => {
            env.values.set_int(0x232, screens::id::EXPLORE_RANGE as i32);
            let online_enabled = env.values.bool(0x22D);
            if online_enabled && env.values.int(0x22F) != 2 {
                env.values.set_int(0x1F4, 2);
                env.nav_events.push("explore_gate_execute".into());
            } else {
                fe.note("FE manager event 2 (FEMoveFromModeSelectToGlobe {0}): game mode 0");
                fe.set_game_mode(env, 0);
                fe.go_to_screen(env, screens::id::EXPLORE_WALL_MENU);
                fe.menu.active = false;
            }
        }
        "A_MenuLiveEvents" if env.values.bool(0xA3) => {
            env.values.set_int(0x232, screens::id::GLOBAL_RANGE as i32);
            if !env.values.bool(0x22D) {
                if !crate::game::fe::ava::ridernet::gate(fe, env) {
                    env.nav_events.push("fe_online_user_required_gate".into());
                }
            } else if env.values.int(0x22F) != 2 {
                env.values.set_int(0x1F4, 3);
                env.nav_events.push("go_to_fereconnect".into());
            } else {
                fe.note("FE manager event 3 (FEMoveFromModeSelectToGlobe {3}): game mode 3");
                fe.set_game_mode(env, 3);
                fe.go_to_screen(env, screens::id::GLOBAL_WALL_MENU);
                fe.menu.active = false;
            }
        }
        "A_MenuFreeRide" => {
            fe.set_game_mode(env, 2);
            fe.fe_mode = 2;
            fe.menu_selection = 3;
            fe.go_to_screen(env, screens::id::CAMPAIGN_RANGE);
            fe.menu.active = false;
        }
        "A_MenuRiderNet" if !env.values.bool(0x1B4) => {
            // PORT(choice): a RiderNet entry reads the port's RiderNet session file again (`ava::ridernet::rider_net`),
            // so a sign-in or a sign-out made in the launcher while the game runs is taken; on the console the
            // profile's Xbox Live sign-in was the system's (the Guide), which restarted the game when the profile
            // changed.
            if !crate::game::fe::ava::ridernet::rider_net(fe, env) {
                env.nav_events.push("open_activity_feed".into());
            }
        }
        "A_MenuQuickSelect" => {
            fe.menu_selection = 4;
            fe.go_to_screen(env, screens::id::QUICKTRACK);
        }
        // PORT(choice): the main menu's X "CONNECT TO RIDERNET" (shown while UI 0x22F ≠ 2, `onlinepass::build`) with no
        // RiderNet session in the game (UI 0x22D clear) brings the port's sign-in prompt, RiderNet's page in the
        // browser (`ava::ridernet::connect_to_server`), after which the main menu stays; with a session it opens screen
        // 0x45 as the console did, the reconnect route over the port's online sign-in op (`signin::reconnect`). The
        // console opened screen 0x45 in either case (`li r4,0x45` at 0x825DE168, the screen navigator's vtable +8),
        // whose state `FEReconnect` in `ssxgame.nav` also holds EA's account sign-in (`SSXReconnectLogin`, entered by
        // `go_to_ssx_login`, screen 0x13), which the port refuses (`nav::REFUSED`).
        "A_MenuConnectEAServer" => {
            if env.values.bool(0x22D) || !crate::game::fe::ava::ridernet::connect_to_server(fe, env) {
                fe.go_to_screen(env, screens::id::FE_RECONNECT);
            }
        }
        // PORT(choice): the main menu's Y "Get Online Pass" (`A_MenuOnlinePass`, shown only to a player online without
        // the pass, never: `onlinepass::HELD`) opens nothing; the Online Pass screen is not built (the user's decision
        // of 2026-12-23). The console localised `TXT_ONLINE_PASS_CAPS` into UI 0x32 `BREADCRUMB_Mode` (0x8256A878 and
        // 0x823A1958, 0x825DE1A0…0x825DE1C4) and opened screen 0x1B, `go_to_getonlinepass` (`li r4,0x1b` at
        // 0x825DE1D0), the Online Pass screen.
        "A_MenuOnlinePass" => fe.note("A_MenuOnlinePass opens nothing (the Online Pass is not built)"),
        "A_MenuExploreHighlight"
        | "A_MenuCampaignHighlight"
        | "A_MenuLiveEventsHighlight"
        | "A_MenuActivityFeedHighlight" => {
            let event = match action {
                "A_MenuExploreHighlight" => 6,
                "A_MenuLiveEventsHighlight" => 7,
                "A_MenuCampaignHighlight" => 8,
                _ => 9,
            };
            fe.note(format!("FE manager event {event} (message 0xAD162AF6)"));
        }
        _ => {}
    }
}

pub fn build(fe: &FrontEnd, cx: &mut Ctx, dp: &str) -> Option<Value> {
    match dp {
        "dp_debug_menu" => Some(items_value(cx, &fe.menu.items)),
        "dp_debug_menu_index" => Some(Value::Number(f64::from(fe.menu.index))),
        _ => Some(sponsored_events(fe, cx)),
    }
}

pub fn items_value(cx: &mut Ctx, items: &[MenuItem]) -> Value {
    let mut out = Vec::new();
    for (k, it) in items.iter().enumerate() {
        let o = Value::Object(cx.new_object());
        let _ = cx.set_member(&o, "strItem", Value::str(&it.item));
        let _ = cx.set_member(&o, "strModeDesc", Value::str(&it.desc));
        let _ = cx.set_member(&o, "bEnabled", Value::Bool(it.enabled));
        let _ = cx.set_member(&o, "bFocusable", Value::Bool(it.focusable));
        if it.rider_net {
            let _ = cx.set_member(&o, "bUseRiderNetCell", Value::Bool(true));
        }
        let _ = cx.set_member(&o, "eventAdvance", Value::str(it.advance));
        if !it.back.is_empty() {
            let _ = cx.set_member(&o, "eventBack", Value::str(it.back));
        }
        if !it.highlight.is_empty() {
            let _ = cx.set_member(&o, "eventHighlight", Value::str(it.highlight));
            let _ = cx.set_member(&o, "eventHighlightParam", Value::Number(k as f64));
        }
        out.push(o);
    }
    Value::Object(cx.new_array(out))
}

pub fn sponsored_events(fe: &FrontEnd, cx: &mut Ctx) -> Value {
    let entries = if ground_tutorial_done(fe) { fe.feed.sponsored.entries() } else { &[] };
    let o = Value::Object(cx.new_object());
    let _ = cx.set_member(&o, "bIsMenuItemList", Value::Bool(!entries.is_empty()));
    let mut list = Vec::with_capacity(entries.len());
    for e in entries {
        let item = Value::Object(cx.new_object());
        let _ = cx.set_member(&item, "strImage", Value::str(&e.image));
        let _ = cx.set_member(&item, "strDescription", Value::str(&e.description));
        let _ = cx.set_member(&item, "eventAdvance", Value::str(SPONSORED_EVENT));
        let _ = cx.set_member(&item, "eventAdvanceParam", Value::Number(f64::from(e.id as i32)));
        list.push(item);
    }
    let list = Value::Object(cx.new_array(list));
    let _ = cx.set_member(&o, "arrEventsList", list);
    o
}

pub fn select_sponsored(fe: &mut FrontEnd, env: &mut FeEnv, number: f64) {
    use crate::game::activity::sponsored::Kind;
    let id = number as i64 as u32;
    let event = match fe.feed.sponsored.find(id).map(|e| e.kind) {
        Some(Kind::Event(event)) => event,
        Some(Kind::Offer(content)) => {
            let user = env.values.int(crate::game::fe::pads::USER_CONTROLLER_ID);
            fe.note(format!("A_MenuSponsoredEvent: the store op 0x8249BF50 {{{content:#x}, {user}}}"));
            fe.economy.offer(content, user);
            return;
        }
        None => return,
    };
    let Some(drop) = env.live_events.0.get(event).map(|e| e.drop).filter(|d| d.valid()) else { return };
    env.values.set_bool(crate::game::fe::globe::custom_list::SPONSORED_TRANSITIONING, true);
    fe.busy.add(env, crate::game::fe::busy::LEVEL);
    fe.note("A_MenuSponsoredEvent: FEPendDisconnectHandlingMessage (0x5F180CE2) {1}");
    use crate::game::liveevents::disconnect::{FeNotification, post};
    post(fe, FeNotification::PendDisconnect(1));
    let screen = crate::game::fe::flow::DropScreen::GlobalEvents;
    fe.note(format!("A_MenuSponsoredEvent: message 0x8983A20F {{{:#x}, {:#010x}}}", screen.id(), drop.key()));
    crate::game::fe::flow::drop_message(fe, env, screen, drop.key());
    fe.menu.active = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(advance: &'static str, open: bool) -> MenuItem {
        MenuItem { enabled: open, focusable: open, advance, ..MenuItem::default() }
    }

    #[test]
    fn the_last_pick_is_found_only_while_it_can_be_picked() {
        let mut m = MainMenu {
            items: vec![item("A_MenuCampaign", true), item("A_MenuExplore", true), item("A_MenuRiderNet", true)],
            ..MainMenu::default()
        };
        assert_eq!(last_picked(&m), None, "nothing picked yet");
        m.last = Some("A_MenuExplore");
        assert_eq!(last_picked(&m), Some(1));
        m.items[1] = item("A_MenuExplore", false);
        assert_eq!(last_picked(&m), None, "a locked item is not focused");
        m.last = Some("A_MenuQuickSelect");
        assert_eq!(last_picked(&m), None, "an item the list does not have");
    }

    #[test]
    fn the_lifetime_earnings_are_the_persistent_stat() {
        let mut fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
        let stat = crate::game::activity::stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS;
        fe.profile.add_persistent_stat(stat, 1500);
        let mut values = crate::game::values::UiValues::new();
        let mut loc = crate::game::loc::Localization::empty(crate::game::loc::Language::English);
        let mut nav = Vec::new();
        let mut ridernet = crate::game::ridernet::NoRiderNet::default();
        let mut env = FeEnv {
            values: &mut values,
            loc: &mut loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut ridernet,
            live_events: (&mut Default::default(), 0),
            geocache: &crate::game::geocache::GeoCache::new(0),
        };
        write_progress(&fe, &mut env);
        assert_eq!(values.int(0x16E), 1500);
    }
}
