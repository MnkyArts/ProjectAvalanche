use super::{ActionParam, FeEnv, FrontEnd, screens};

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str, param: &ActionParam) {
    match action {
        "Pause" => fe.go_to_screen(env, screens::id::PAUSE),
        "Blank" => fe.go_to_screen(env, 0),
        "Results" => screen(fe, env, param.number as i32),
        _ => {}
    }
}

pub fn screen(fe: &mut FrontEnd, env: &mut FeEnv, screen: i32) {
    match screen {
        0x21..=0x24 | 0x28 => fe.go_to_screen(env, screen as u32),
        0x26 => fe.go_to_screen(env, screens::id::RESULTS),
        0x27 if fe.profile.new_game_active() => {
            fe.profile.skip_new_game();
            fe.note("0x825DFE98(0x27) with the new game active: Profile_SkipNewGame (22), the FE manager's +0x40");
            super::flow::leave_level(fe, env);
        }
        0x27 => fe.go_to_screen(env, screens::id::DEATH_SCREEN),
        _ => fe.note(format!("0x825DFE98({screen:#x}): no screen")),
    }
}

pub fn results_message(fe: &mut FrontEnd, kind: i32) {
    let screen: i32 = match kind {
        1 => 0x22,
        2 => 0x23,
        3 => 0x26,
        4 => 0x27,
        _ => 0x21,
    };
    fe.note(format!("FEShowResultsScreenMessage {{{kind}}} → 0x82407560: Results {{{screen:#x}}}"));
    fe.game_actions.push(("Results".into(), ActionParam::number(f64::from(screen))));
}

#[cfg(test)]
mod tests {
    use ssx_assets::career::CareerDb;

    use super::*;
    use crate::game::GameUi;
    use crate::game::fe::pause::reason;

    fn game(loaded: &[(&str, &str)]) -> GameUi {
        let mut ui = GameUi::for_tests(crate::game::nav::Nav::default());
        let mut fe = FrontEnd::without_data(CareerDb::default());
        fe.profile.skip_new_game();
        ui.fe = Some(fe);
        for (view_model, provider) in loaded {
            ui.store.load_for_tests(view_model, &[provider]);
        }
        ui
    }

    fn fe(ui: &mut GameUi) -> &mut FrontEnd {
        ui.fe.as_mut().expect("the front end")
    }

    fn took(ui: &GameUi, line: &str) -> usize {
        ui.stats.actions.iter().filter(|a| *a == line).count()
    }

    #[test]
    fn pause_and_unpause_reach_their_providers() {
        let mut ui = game(&[]);
        fe(&mut ui).screen = screens::id::HUD;
        ui.game_input(true);
        assert_eq!(fe(&mut ui).screen, screens::id::HUD, "no `hud` registrant");
        assert!(fe(&mut ui).game_pause.requests[reason::START]);
        assert!(
            fe(&mut ui)
                .log
                .iter()
                .any(|l| l.ends_with("] game action Pause: no loaded view model's registrant has it"))
        );
        let mut ui = game(&[("hud", "hud")]);
        fe(&mut ui).screen = screens::id::HUD;
        ui.game_input(true);
        assert_eq!(fe(&mut ui).screen, screens::id::PAUSE);
        assert_eq!(took(&ui, "game action Pause → Pause (hud)"), 1);
        ui.store.load_for_tests("pausemenu", &["pausemenu"]);
        (fe(&mut ui).pause.active, fe(&mut ui).pause.resume_requested) = (true, true);
        ui.game_input(false);
        assert_eq!(fe(&mut ui).screen, screens::id::HUD);
        assert_eq!(took(&ui, "game action Unpause → Unpause (pausemenu)"), 1);
        assert!(!fe(&mut ui).pause.resume_requested);
    }

    #[test]
    fn the_results_message_reaches_the_hud_provider() {
        let mut ui = game(&[("hud", "hud")]);
        ui.fe_call(|fe, env| crate::game::fe::flow::results_posted(fe, env, false));
        assert_eq!(fe(&mut ui).screen, screens::id::EXPLORE_RESULTS);
        ui.fe_call(|fe, env| crate::game::fe::flow::results_posted(fe, env, true));
        assert_eq!(fe(&mut ui).screen, screens::id::DEATH_SCREEN);
        for (kind, screen) in [(0, 0x21), (1, 0x22), (2, 0x23), (3, 0x21), (4, 0x27), (5, 0x21), (-1, 0x21)] {
            fe(&mut ui).screen = screens::id::HUD;
            ui.fe_call(|fe, _| results_message(fe, kind));
            assert_eq!(fe(&mut ui).screen, screen, "kind {kind}");
        }
        assert_eq!(took(&ui, "game action Results → Results (hud)"), 9);
        fe(&mut ui).screen = screens::id::HUD;
        fe(&mut ui).profile.new_game_state = 1;
        ui.fe_call(|fe, env| crate::game::fe::flow::results_posted(fe, env, true));
        assert!(!fe(&mut ui).profile.new_game_active(), "skipped");
        assert_eq!(fe(&mut ui).screen, screens::id::HUD, "no death screen");
        assert!(fe(&mut ui).requests.contains(&crate::game::fe::pause::GameRequest::Quit), "the level left");
        let mut ui = game(&[("hud", "hud")]);
        fe(&mut ui).game_mode = 2;
        ui.fe_call(|fe, env| crate::game::fe::flow::results_posted(fe, env, false));
        assert_eq!(took(&ui, "game action Results → Results (hud)"), 2);
        assert!(ui.values.bool(0x1B2) && ui.values.bool(0x1B3));
        assert_eq!(fe(&mut ui).screen, screens::id::EXPLORE_RESULTS);
    }

    #[test]
    fn blank_and_the_screen_requests_table() {
        let mut ui = game(&[("hud", "hud")]);
        fe(&mut ui).screen = screens::id::HUD;
        ui.fe_call(|fe, env| action(fe, env, "ScoreComboEnded", &ActionParam::default()));
        assert_eq!(fe(&mut ui).screen, screens::id::HUD);
        ui.fe_call(|fe, env| action(fe, env, "Blank", &ActionParam::default()));
        assert_eq!(fe(&mut ui).screen, 0);
        for (asked, shown) in [(0x24, 0x24), (0x28, 0x28), (0x25, 0x28), (0x29, 0x28), (i32::MIN, 0x28)] {
            ui.fe_call(|fe, env| screen(fe, env, asked));
            assert_eq!(fe(&mut ui).screen, shown, "{asked:#x}");
        }
    }

    #[test]
    fn loaded_on_the_equipment_screen_does_nothing() {
        let mut ui = game(&[("equipment", "equipment")]);
        fe(&mut ui).screen = screens::id::EQUIPMENT;
        let state = fe(&mut ui).equipment.state;
        let log = fe(&mut ui).log.len();
        ui.fe_call(|fe, _| fe.game_actions.push(("Loaded".into(), ActionParam::default())));
        assert_eq!(took(&ui, "game action Loaded → Loaded (equipment)"), 1);
        let f = fe(&mut ui);
        assert_eq!((f.screen, f.equipment.state), (screens::id::EQUIPMENT, state));
        assert!(f.publish.is_empty());
        assert!(
            f.log[log..].len() == 1 && f.log[log].ends_with("] action Loaded (equipment, 0)"),
            "{:?}",
            &f.log[log..]
        );
    }
}
