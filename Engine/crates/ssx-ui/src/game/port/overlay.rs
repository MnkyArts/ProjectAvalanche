use anyhow::{Context, Result};
use serde_json::Value as Json;
use ssx_content::ui::flow::patch::{self, Patch, Replaced};
use ssx_content::ui::flow::{caps, json};

#[derive(Clone, Debug)]
pub struct Overlay(pub Patch);

impl Overlay {
    pub fn parse(text: &str) -> Result<Overlay> {
        let root = json::read(text.as_bytes(), &caps::NAV_PATCH, json::Read::Strict)
            .map_err(anyhow::Error::msg)
            .context("the nav overlay")?
            .root;
        Ok(Overlay(patch::port(&root).map_err(anyhow::Error::msg)?))
    }

    pub fn apply(&self, root: &Json) -> Result<Json> {
        self.0.apply(root, ssx_content::PORT_NAMESPACE, &mut Replaced::new()).map_err(anyhow::Error::msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart() -> Json {
        serde_json::json!({"name": "root", "type": "parallel", "states": [
            {"name": "main", "initial": {"targets": ["A"]}, "states": [
                {"name": "A", "transitions": [{"event": "go_b", "targets": ["B"]}]},
                {"name": "B"}
            ]}
        ]})
    }

    #[test]
    fn states_and_transitions_are_added() {
        let o = Overlay::parse(
            r#"{"format": 1,
                "states": [{"parent": "main", "state": {"name": "C", "onEnter": [["loadView", ["c"]]]}}],
                "transitions": [{"state": "main", "transition": {"event": "go_c", "targets": ["C"]}}]}"#,
        )
        .unwrap();
        let j = o.apply(&chart()).unwrap();
        let mut nav = crate::game::nav::Nav::from_json(&j).unwrap();
        while nav.next_action().is_some() {
            nav.complete();
        }
        nav.raise("go_c");
        assert_eq!(nav.next_action().map(|a| a.to_string()), Some("loadView(c)".into()));
        nav.complete();
        assert!(nav.is_active("C"));
    }

    #[test]
    fn the_disc_states_are_only_extended() {
        let dup = r#"{"format": 1, "states": [{"parent": "main", "state": {"name": "A"}}]}"#;
        assert!(Overlay::parse(dup).unwrap().apply(&chart()).is_err());
        let taken = r#"{"format": 1, "transitions": [{"state": "A", "transition": {"event": "go_b", "targets": []}}]}"#;
        assert!(Overlay::parse(taken).unwrap().apply(&chart()).is_err());
        let missing = r#"{"format": 1, "transitions": [{"state": "Z", "transition": {"event": "x"}}]}"#;
        assert!(Overlay::parse(missing).unwrap().apply(&chart()).is_err());
        assert!(Overlay::parse(r#"{"format": 1, "extra": 1}"#).is_err());
        assert!(Overlay::parse(r#"{"format": 2}"#).is_err());
    }

    fn disc_shape(start: &str) -> Json {
        serde_json::json!({"name": "root", "type": "parallel", "states": [
            {"name": "main", "initial": {"targets": [start]}, "states": [
                {"name": "BootFlow", "states": [{"name": "bootlogo"}]},
                {"name": "ActivityFeedEnabled", "type": "parallel", "states": [
                    {"name": "MainFrontEndGlobe", "states": [{"name": "FrontEndGlobe", "states": [
                        {"name": "MenuHub", "states": [{"name": "MainMenu"}]},
                        {"name": "ExploreMode", "states": [{"name": "ExploreWallMenu"}, {"name": "ExploreRange"}]},
                        {"name": "GlobalEvents", "states": [
                            {"name": "GlobalWallMenu"}, {"name": "GlobalRange"}, {"name": "GlobalDrop"}
                        ]},
                        {"name": "Equipment", "initial": {"targets": ["EquipmentUser"]}, "states": [
                            {"name": "EquipmentUser", "transitions": [
                                {"event": "go_to_equipment_inventory", "targets": ["EquipmentInventory"]}
                            ]},
                            {"name": "EquipmentInventory"}
                        ]}
                    ]}]},
                    {"name": "MainActivityFeed", "states": [{"name": "ActivityFeed", "transitions": [
                        {"event": "go_to_activity_feed_friends", "targets": ["ActivityFeedFriends"]}
                    ], "states": [
                        {"name": "ActivityFeedClosed"}, {"name": "ActivityFeedFriends"}
                    ]}]}
                ]},
                {"name": "EquipmentLoading"},
                {"name": "Gameplay", "states": [
                    {"name": "HUDLoaded", "states": [{"name": "HUD", "transitions": [
                        {"event": "go_to_quit_stage", "targets": ["QuitStaging"]}
                    ]}, {"name": "PauseMenu"}, {"name": "InGameSettingsMenu"}]},
                    {"name": "HUDUnloaded", "states": [{"name": "QuitStaging"}]}
                ]}
            ]},
            toggled("finishmessage", "finishmessage", "hud_finishmessage"),
            toggled("nisprompt", "nisprompt", "hud_nisprompt"),
            toggled("hintpanel", "hint", "hint"),
            toggled("hudmeters", "hudmeters", "hud_hudmeters")
        ]})
    }

    fn toggled(region: &str, name: &str, view: &str) -> Json {
        let (on, off) = (format!("{name}_on"), format!("{name}_off"));
        serde_json::json!({"name": region, "initial": {"targets": [off]}, "states": [
            {"name": on, "onEnter": [["loadView", [view]]], "onExit": [["unloadView", [view]]],
                "transitions": [{"event": format!("{name}_disable"), "targets": [off]}]},
            {"name": off, "transitions": [{"event": format!("{name}_enable"), "targets": [on]}]}
        ]})
    }

    fn settle(nav: &mut crate::game::nav::Nav) {
        while nav.next_action().is_some() {
            nav.complete();
        }
    }

    #[test]
    fn the_maps_page_is_reached_from_a_quit_a_refused_load_and_the_hub() {
        let text = super::super::read_text(
            &super::super::files::PortFiles,
            &format!("{}nav/overlay.json", super::super::ROOT),
        )
        .unwrap();
        let overlay = Overlay::parse(&text).unwrap();
        for (start, before) in [("HUD", Some("go_to_quit_stage")), ("EquipmentLoading", None), ("MenuHub", None)] {
            let mut nav = crate::game::nav::Nav::from_json(&overlay.apply(&disc_shape(start)).unwrap()).unwrap();
            settle(&mut nav);
            if let Some(e) = before {
                nav.raise(e);
                settle(&mut nav);
                assert!(nav.is_active("QuitStaging"));
            }
            nav.raise("go_to_ava_maps");
            settle(&mut nav);
            assert!(nav.is_active("AvaMaps") && nav.is_active("FrontEndGlobe"), "from {start}");
            assert!(!nav.is_active("Gameplay") && !nav.is_active("EquipmentLoading"), "from {start}");
        }
    }

    #[test]
    fn the_maps_page_goes_to_the_equipment_screen_and_back() {
        let text = super::super::read_text(
            &super::super::files::PortFiles,
            &format!("{}nav/overlay.json", super::super::ROOT),
        )
        .unwrap();
        let overlay = Overlay::parse(&text).unwrap();
        for inventory in [false, true] {
            let mut nav = crate::game::nav::Nav::from_json(&overlay.apply(&disc_shape("MenuHub")).unwrap()).unwrap();
            settle(&mut nav);
            nav.raise("go_to_ava_maps");
            settle(&mut nav);
            nav.raise("go_to_equipment");
            settle(&mut nav);
            assert!(nav.is_active("EquipmentUser") && !nav.is_active("AvaMaps"));
            if inventory {
                nav.raise("go_to_equipment_inventory");
                settle(&mut nav);
                assert!(nav.is_active("EquipmentInventory"));
            }
            nav.raise("go_to_ava_maps");
            settle(&mut nav);
            assert!(nav.is_active("AvaMaps") && !nav.is_active("Equipment"), "inventory {inventory}");
        }
    }

    #[test]
    fn the_hud_layout_screen_loads_its_examples_and_leaves_the_rest() {
        use crate::game::fe::ava::hud_layout::{CLOSE_PAUSE, OPEN_PAUSE};
        let text = super::super::read_text(
            &super::super::files::PortFiles,
            &format!("{}nav/overlay.json", super::super::ROOT),
        )
        .unwrap();
        let overlay = Overlay::parse(&text).unwrap();
        let run = |nav: &mut crate::game::nav::Nav, event: &str| {
            nav.raise(event);
            let mut got = Vec::new();
            while let Some(a) = nav.next_action() {
                got.push(a.to_string());
                nav.complete();
            }
            got
        };
        let mut nav =
            crate::game::nav::Nav::from_json(&overlay.apply(&disc_shape("InGameSettingsMenu")).unwrap()).unwrap();
        settle(&mut nav);
        run(&mut nav, "nisprompt_enable");
        let opened = run(&mut nav, OPEN_PAUSE);
        assert!(nav.is_active("AvaHudLayoutPause") && !nav.is_active("InGameSettingsMenu"));
        for view in ["avahudlayoutpause", "hud_hudmeters", "hud_finishmessage", "hint"] {
            assert!(opened.contains(&format!("loadView({view})")), "{view}: {opened:?}");
        }
        assert!(!opened.iter().any(|a| a.contains("hud_nisprompt")), "{opened:?}");
        assert!(
            nav.is_active("finishmessage_example") && nav.is_active("hint_example") && nav.is_active("nisprompt_on")
        );
        let finish = run(&mut nav, "finishmessage_enable");
        assert_eq!(finish, ["unloadView(hud_finishmessage)", "loadView(hud_finishmessage)"]);
        let closed = run(&mut nav, CLOSE_PAUSE);
        assert!(nav.is_active("InGameSettingsMenu"));
        assert!(
            closed.contains(&"unloadView(hint)".to_string())
                && closed.contains(&"unloadView(hud_hudmeters)".to_string())
        );
        assert!(!closed.iter().any(|a| a.contains("nisprompt") || a.contains("finishmessage")), "{closed:?}");
        assert!(nav.is_active("finishmessage_on") && nav.is_active("nisprompt_on") && nav.is_active("hint_off"));
    }

    #[test]
    fn a_lost_levels_message_comes_up_over_any_screen_and_its_ok_goes_on() {
        let files = super::super::files::PortFiles;
        let pop = super::super::read_text(&files, &format!("{}popups/ava_level_lost.pop", super::super::ROOT)).unwrap();
        let def = crate::game::fe::popup::parse("ava_level_lost", &pop).unwrap();
        assert!(def.use_override, "the reason is the body");
        assert_eq!(def.buttons, [("TXT_OK".to_string(), "ava_level_lost_ok".to_string())]);
        let text = super::super::read_text(&files, &format!("{}nav/overlay.json", super::super::ROOT)).unwrap();
        let overlay = Overlay::parse(&text).unwrap();
        for start in ["EquipmentLoading", "MenuHub", "bootlogo"] {
            let mut nav = crate::game::nav::Nav::from_json(&overlay.apply(&disc_shape(start)).unwrap()).unwrap();
            settle(&mut nav);
            nav.raise(crate::game::fe::level_lost::MESSAGE);
            assert_eq!(nav.next_action().map(|a| a.to_string()), Some("pushPopup(ava_level_lost)".into()), "{start}");
            nav.complete();
            settle(&mut nav);
            nav.raise("ava_level_lost_ok");
            let mut got = Vec::new();
            while let Some(a) = nav.next_action() {
                got.push(a.to_string());
                nav.complete();
            }
            let ok = format!("{}()", crate::game::fe::level_lost::MESSAGE_OK);
            assert_eq!(got, ["popPopup(ava_level_lost)".to_string(), ok], "{start}");
            assert!(nav.is_active(start), "{start}");
        }
    }

    #[test]
    fn the_ridernet_sign_in_popups_come_up_on_the_main_menu() {
        use crate::game::fe::ava::ridernet as rn;
        let files = super::super::files::PortFiles;
        let read = |name: &str| super::super::read_text(&files, &format!("{}{name}", super::super::ROOT)).unwrap();
        let prompt = crate::game::fe::popup::parse(rn::PROMPT, &read("popups/ava_ridernet_signin.pop")).unwrap();
        let labels: Vec<&str> = prompt.buttons.iter().map(|b| b.0.as_str()).collect();
        assert_eq!(labels, ["TXT_SIGN_IN", "TXT_CANCEL"], "the disc's own button words");
        assert!(
            crate::game::fe::popup::parse(rn::MESSAGE, &read("popups/ava_ridernet_message.pop")).unwrap().use_override
        );
        let overlay = Overlay::parse(&read("nav/overlay.json")).unwrap();
        let mut nav = crate::game::nav::Nav::from_json(&overlay.apply(&disc_shape("MainMenu")).unwrap()).unwrap();
        settle(&mut nav);
        let mut answer = |event: &str| {
            nav.raise(event);
            let mut got = Vec::new();
            while let Some(a) = nav.next_action() {
                got.push(a.to_string());
                nav.complete();
            }
            settle(&mut nav);
            got
        };
        assert_eq!(answer(rn::PROMPT), ["pushPopup(ava_ridernet_signin)"]);
        assert_eq!(answer("ava_ridernet_signin_yes"), ["popPopup(ava_ridernet_signin)", "do_ava_ridernet_signin()"]);
        assert_eq!(answer(rn::WAIT), ["pushPopup(ava_ridernet_wait)"]);
        assert_eq!(answer("ava_ridernet_wait_cancel"), ["popPopup(ava_ridernet_wait)", "do_ava_ridernet_cancel()"]);
        assert_eq!(answer(rn::WAIT), ["pushPopup(ava_ridernet_wait)"]);
        assert_eq!(answer(rn::WAIT_CLOSE), ["popPopup(ava_ridernet_wait)"]);
        assert_eq!(answer(rn::MESSAGE), ["pushPopup(ava_ridernet_message)"]);
        assert_eq!(answer("ava_ridernet_message_ok"), ["popPopup(ava_ridernet_message)", "do_ava_ridernet_closed()"]);
        assert_eq!(answer("ava_ridernet_signin_no"), ["popPopup(ava_ridernet_signin)", "do_ava_ridernet_closed()"]);
        assert!(nav.is_active("MainMenu"));
    }

    #[test]
    fn the_suspension_popup_comes_up_over_any_screen() {
        use crate::game::fe::ava::ridernet as rn;
        let files = super::super::files::PortFiles;
        let read = |name: &str| super::super::read_text(&files, &format!("{}{name}", super::super::ROOT)).unwrap();
        let def = crate::game::fe::popup::parse(rn::ACCOUNT, &read("popups/ava_ridernet_account.pop")).unwrap();
        assert!(def.use_override, "the text is the body");
        assert_eq!(def.buttons, [("TXT_OK".to_string(), "ava_ridernet_account_ok".to_string())]);
        let overlay = Overlay::parse(&read("nav/overlay.json")).unwrap();
        for start in ["MainMenu", "MenuHub", "bootlogo"] {
            let mut nav = crate::game::nav::Nav::from_json(&overlay.apply(&disc_shape(start)).unwrap()).unwrap();
            settle(&mut nav);
            let mut answer = |event: &str| {
                nav.raise(event);
                let mut got = Vec::new();
                while let Some(a) = nav.next_action() {
                    got.push(a.to_string());
                    nav.complete();
                }
                settle(&mut nav);
                got
            };
            assert_eq!(answer(rn::ACCOUNT), ["pushPopup(ava_ridernet_account)"], "{start}");
            let ok = format!("{}()", rn::ACCOUNT_ACTION);
            assert_eq!(
                answer("ava_ridernet_account_ok"),
                ["popPopup(ava_ridernet_account)".to_string(), ok],
                "{start}"
            );
            assert!(nav.is_active(start), "{start}");
        }
    }

    #[test]
    fn the_friends_cards_come_up_on_the_friends_screen_and_the_wall_menus() {
        let files = super::super::files::PortFiles;
        let read = |name: &str| super::super::read_text(&files, &format!("{}{name}", super::super::ROOT)).unwrap();
        let cards = [
            ("friend", &["TXT_AVA_FRIENDS_REMOVE", "TXT_BACK"][..], &["remove"][..], &["remove"][..]),
            (
                "pending",
                &["TXT_AVA_FRIENDS_ACCEPT", "TXT_AVA_FRIENDS_DECLINE", "TXT_BACK"],
                &["accept", "decline"],
                &["accept", "decline"],
            ),
            ("sent", &["TXT_AVA_FRIENDS_WITHDRAW", "TXT_BACK"], &["withdraw"], &["withdraw"]),
            ("potential", &["TXT_SEND_FRIEND_REQUEST", "TXT_BACK"], &["request"], &["request"]),
        ];
        let overlay = Overlay::parse(&read("nav/overlay.json")).unwrap();
        for (start, over) in [
            ("ActivityFeedFriends", false),
            ("ExploreWallMenu", false),
            ("GlobalWallMenu", false),
            ("ExploreWallMenu", true),
        ] {
            let mut nav = crate::game::nav::Nav::from_json(&overlay.apply(&disc_shape(start)).unwrap()).unwrap();
            settle(&mut nav);
            if over {
                nav.raise("go_to_activity_feed_friends");
                settle(&mut nav);
                assert!(nav.is_active("ActivityFeedFriends") && nav.is_active("ExploreWallMenu"));
            }
            let mut answer = |event: &str| {
                nav.raise(event);
                let mut got = Vec::new();
                while let Some(a) = nav.next_action() {
                    got.push(a.to_string());
                    nav.complete();
                }
                settle(&mut nav);
                got
            };
            for (kind, labels, buttons, actions) in cards {
                let pop = format!("ava_friends_card_{kind}");
                let popup = crate::game::fe::popup::parse(&pop, &read(&format!("popups/{pop}.pop"))).unwrap();
                assert!(popup.use_override, "{pop}");
                assert_eq!(popup.buttons.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), labels, "{pop}");
                for (b, a) in buttons.iter().zip(actions) {
                    assert_eq!(answer(&pop), [format!("pushPopup({pop})")], "{start}");
                    assert_eq!(
                        answer(&format!("{pop}_{b}")),
                        [format!("popPopup({pop})"), format!("do_ava_friends_{a}()")],
                        "{start}"
                    );
                }
                assert_eq!(answer(&pop), [format!("pushPopup({pop})")], "{start}");
                assert_eq!(
                    answer(&format!("{pop}_back")),
                    [format!("popPopup({pop})"), "do_ava_friends_closed()".into()],
                    "{start}"
                );
            }
            assert_eq!(answer("ava_friends_message"), ["pushPopup(ava_friends_message)"], "{start}");
            assert_eq!(
                answer("ava_friends_message_ok"),
                ["popPopup(ava_friends_message)", "do_ava_friends_done()"],
                "{start}"
            );
            assert!(nav.is_active(start), "{start}");
        }
    }

    #[test]
    fn the_results_card_comes_up_on_the_results_screens() {
        let files = super::super::files::PortFiles;
        let read = |name: &str| super::super::read_text(&files, &format!("{}{name}", super::super::ROOT)).unwrap();
        let overlay = Overlay::parse(&read("nav/overlay.json")).unwrap();
        let mut nav = crate::game::nav::Nav::from_json(&overlay.apply(&disc_shape("QuitStaging")).unwrap()).unwrap();
        settle(&mut nav);
        assert!(nav.is_active("HUDUnloaded") && !nav.is_active("ActivityFeedEnabled"));
        let mut answer = |event: &str| {
            nav.raise(event);
            let mut got = Vec::new();
            while let Some(a) = nav.next_action() {
                got.push(a.to_string());
                nav.complete();
            }
            got
        };
        let pop = "ava_friends_card_potential";
        assert_eq!(answer(pop), [format!("pushPopup({pop})")]);
        assert_eq!(answer(&format!("{pop}_request")), [format!("popPopup({pop})"), "do_ava_friends_request()".into()]);
        assert_eq!(answer(pop), [format!("pushPopup({pop})")]);
        assert_eq!(answer(&format!("{pop}_back")), [format!("popPopup({pop})"), "do_ava_friends_closed()".into()]);
        assert_eq!(answer("ava_friends_message"), ["pushPopup(ava_friends_message)"]);
        assert_eq!(answer("ava_friends_message_ok"), ["popPopup(ava_friends_message)", "do_ava_friends_done()"]);
        assert!(nav.is_active("QuitStaging"));
    }

    fn global_quit_shape(start: &str) -> Json {
        use ssx_content::ui::flow::patch::find_mut;
        let mut j = disc_shape(start);
        for (state, t) in [
            ("Gameplay", serde_json::json!({"event": "go_to_menu", "targets": ["MainMenu"]})),
            ("Gameplay", serde_json::json!({"event": "go_to_globaldrop", "targets": ["GlobalDrop"]})),
            (
                "QuitStaging",
                serde_json::json!({"event": "globalevent_quitstage_disconnect", "targets": [],
                    "actions": [["pushPopup", ["globalevent_quitstage_disconnect_popup", "pop_all"]]]}),
            ),
            (
                "QuitStaging",
                serde_json::json!({"event": "globalevent_quitstage_disconnect_close_popup", "targets": [],
                    "actions": [["popPopup", ["globalevent_quitstage_disconnect_popup"]],
                                ["setQuitToMainMenu", ["disconnect", "do_quit_action"]]]}),
            ),
            ("EquipmentLoading", serde_json::json!({"event": "go_to_menu", "targets": ["MainMenu"]})),
        ] {
            let s = find_mut(&mut j, state).and_then(Json::as_object_mut).expect(state);
            let list = s.entry("transitions").or_insert_with(|| Json::Array(Vec::new()));
            list.as_array_mut().expect("transitions").push(t);
        }
        j
    }

    #[test]
    fn a_lost_level_answers_a_global_events_quit_as_the_quit_staging_does() {
        let overlay = Overlay::parse(
            &super::super::read_text(
                &super::super::files::PortFiles,
                &format!("{}nav/overlay.json", super::super::ROOT),
            )
            .unwrap(),
        )
        .unwrap();
        let run = |nav: &mut crate::game::nav::Nav, event: &str| {
            nav.raise(event);
            let mut got = Vec::new();
            while let Some(a) = nav.next_action() {
                got.push(a.to_string());
                nav.complete();
            }
            got
        };
        let fresh = |start: &str| {
            let mut nav = crate::game::nav::Nav::from_json(&overlay.apply(&global_quit_shape(start)).unwrap()).unwrap();
            settle(&mut nav);
            nav
        };
        for start in ["QuitStaging", "EquipmentLoading"] {
            let mut nav = fresh(start);
            assert_eq!(
                run(&mut nav, "globalevent_quitstage_disconnect"),
                ["pushPopup(globalevent_quitstage_disconnect_popup, pop_all)"],
                "{start}"
            );
            assert_eq!(
                run(&mut nav, "globalevent_quitstage_disconnect_close_popup"),
                ["popPopup(globalevent_quitstage_disconnect_popup)", "setQuitToMainMenu(disconnect, do_quit_action)"],
                "{start}"
            );
            assert!(nav.is_active(start), "{start}: the popup's events keep the state");
            for (event, end) in [("go_to_globaldrop", "GlobalDrop"), ("go_to_menu", "MainMenu")] {
                let mut nav = fresh(start);
                run(&mut nav, event);
                assert!(nav.is_active(end) && nav.is_active("FrontEndGlobe"), "{start}: {event}");
                assert!(!nav.is_active("Gameplay") && !nav.is_active("EquipmentLoading"), "{start}: {event}");
            }
        }
        let mut nav = fresh("EquipmentLoading");
        run(&mut nav, crate::game::fe::ava::hub::OPEN);
        assert!(nav.is_active("AvaHub") && !nav.is_active("EquipmentLoading"));
    }

    struct Driven {
        fe: crate::game::fe::FrontEnd,
        nav: crate::game::nav::Nav,
        values: crate::game::values::UiValues,
        loc: crate::game::loc::Localization,
        ridernet: crate::game::ridernet::NoRiderNet,
        cache: crate::game::liveevents::cache::EventCache,
        geocache: crate::game::geocache::GeoCache,
    }

    impl Driven {
        fn global_event(connected: bool, hub: bool, start: &str) -> Self {
            use ssx_assets::career::{CareerDb, DropType};
            const DROP: u32 = 0x0062_0003;
            let mut career = CareerDb::default();
            career.events.push(crate::game::liveevents::drops::record(DROP, 0, DropType::Custom, 0, 0));
            let mut fe = crate::game::fe::FrontEnd::without_data(career);
            fe.current_drop = DROP;
            fe.game_mode = 3;
            fe.ava.hub.on = hub;
            if connected {
                fe.signin.hub.pump(crate::game::ridernet::Link::Connected);
            }
            let files = super::super::files::PortFiles;
            let pop = super::super::read_text(&files, &format!("{}popups/ava_level_lost.pop", super::super::ROOT));
            fe.popups.add(crate::game::fe::popup::parse("ava_level_lost", &pop.unwrap()).unwrap()).unwrap();
            let text = super::super::read_text(&files, &format!("{}nav/overlay.json", super::super::ROOT)).unwrap();
            let chart = Overlay::parse(&text).unwrap().apply(&global_quit_shape(start)).unwrap();
            let mut values = crate::game::values::UiValues::new();
            values.set_int(
                crate::game::fe::progression::PENDING_NAVIGATION,
                crate::game::fe::progression::NO_SCREEN as i32,
            );
            let mut d = Driven {
                fe,
                nav: crate::game::nav::Nav::from_json(&chart).unwrap(),
                values,
                loc: crate::game::loc::Localization::empty(crate::game::loc::Language::English),
                ridernet: crate::game::ridernet::NoRiderNet::default(),
                cache: Default::default(),
                geocache: crate::game::geocache::GeoCache::new(0),
            };
            d.raise(&[]);
            d
        }

        fn call(&mut self, f: impl FnOnce(&mut crate::game::fe::FrontEnd, &mut crate::game::fe::FeEnv)) {
            let mut events = Vec::new();
            let mut env = crate::game::fe::FeEnv {
                values: &mut self.values,
                loc: &mut self.loc,
                nav_events: &mut events,
                nav_idle: true,
                ridernet: &mut self.ridernet,
                live_events: (&mut self.cache, 0),
                geocache: &self.geocache,
            };
            f(&mut self.fe, &mut env);
            for (action, param) in std::mem::take(&mut self.fe.game_actions) {
                self.fe.action(&mut env, "gameactions", &action, &param);
            }
            self.raise(&events);
        }

        fn raise(&mut self, events: &[String]) {
            for e in events {
                self.nav.raise(e);
            }
            while let Some(a) = self.nav.next_action() {
                self.nav.complete();
                let name = a.args.first().cloned().unwrap_or_default();
                match a.name.as_str() {
                    "pushPopup" => {
                        self.fe.popups.push(&name, a.args.get(1).map_or("", String::as_str));
                    }
                    "popPopup" => {
                        self.fe.popups.pop(&name);
                    }
                    "loadView" | "unloadView" => {}
                    other => {
                        let (other, args) = (other.to_string(), a.args.clone());
                        self.call(|fe, env| {
                            fe.nav_action(env, &other, &args);
                        });
                    }
                }
            }
        }

        fn press(&mut self, popup: &str, event: &str) {
            assert_eq!(self.fe.popups.stack.last().map(String::as_str), Some(popup), "{event}");
            self.raise(&[event.to_string()]);
        }
    }

    #[test]
    fn a_lost_global_event_level_ends_where_the_events_quit_ends() {
        use crate::game::fe::{flow, level_lost, popup::POPUP_BODY, progression};
        const REASON: &str = "alps0103: no track folder";
        for (connected, hub) in [(true, true), (true, false), (false, true), (false, false)] {
            let case = format!("connected {connected}, the port's layer {hub}");
            let mut d = Driven::global_event(connected, hub, "EquipmentLoading");
            d.call(|fe, env| level_lost::lost(fe, env, REASON));
            d.call(flow::front_end_entered);
            if hub {
                assert_eq!(d.fe.popups.stack, [level_lost::MESSAGE], "{case}");
                assert!(d.values.str(POPUP_BODY).contains(REASON), "{case}");
                d.call(progression::pending_navigation);
                assert!(d.nav.is_active("EquipmentLoading"), "{case}");
                d.press(level_lost::MESSAGE, "ava_level_lost_ok");
                assert!(!d.fe.level_lost.message_up, "{case}");
            }
            if connected {
                assert!(d.fe.popups.stack.is_empty(), "{case}");
                d.call(progression::pending_navigation);
                assert!(d.nav.is_active("GlobalDrop") && !d.nav.is_active("EquipmentLoading"), "{case}");
                continue;
            }
            assert_eq!(d.fe.popups.stack, ["globalevent_quitstage_disconnect_popup"], "{case}");
            assert_eq!(d.values.str(POPUP_BODY), flow::FIRST_PARTY_TEXT, "{case}");
            assert!(!d.fe.level_lost.disconnect_due, "{case}");
            d.press("globalevent_quitstage_disconnect_popup", "globalevent_quitstage_disconnect_close_popup");
            assert!(d.fe.popups.stack.is_empty(), "{case}");
            d.call(progression::pending_navigation);
            let end = if hub { "AvaHub" } else { "MainMenu" };
            assert!(d.nav.is_active(end) && !d.nav.is_active("EquipmentLoading"), "{case}");
        }
    }

    #[test]
    fn a_global_events_offline_quit_ends_on_the_main_menu_or_the_project_avalanche_menu() {
        use crate::game::fe::{flow, popup::POPUP_BODY, progression, screens};
        for hub in [true, false] {
            let case = format!("the port's layer {hub}");
            let mut d = Driven::global_event(false, hub, "QuitStaging");
            d.call(flow::front_end_entered);
            assert_eq!(d.fe.popups.stack, ["globalevent_quitstage_disconnect_popup"], "{case}");
            assert_eq!(d.values.str(POPUP_BODY), flow::FIRST_PARTY_TEXT, "{case}");
            d.press("globalevent_quitstage_disconnect_popup", "globalevent_quitstage_disconnect_close_popup");
            assert!(d.fe.popups.stack.is_empty() && !d.fe.quit_to_main_menu, "{case}");
            assert_eq!(d.values.int(progression::PENDING_NAVIGATION), screens::id::MAIN_MENU as i32, "{case}");
            assert!(d.nav.is_active("QuitStaging"), "{case}");
            d.call(progression::pending_navigation);
            let end = if hub { "AvaHub" } else { "MainMenu" };
            assert!(d.nav.is_active(end) && !d.nav.is_active("Gameplay"), "{case}");
        }
    }
}
