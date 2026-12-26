use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::fe::pause::{FIRST_TUTORIAL, restart_allowed};
use crate::game::fe::{FeEnv, FrontEnd, screens};
use crate::game::loc::Localization;
use crate::game::value_names::ui_key;
use crate::game::values::UiValues;

pub const MENU: &str = "dp_race_results_liveevent_menu";
pub const MENU_INDEX: &str = "dp_race_results_liveevent_menu_index";
const POST_RACE_MENU_OPTIONS: u16 = ui_key("FLOW_PostRaceMenuOptions");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub text: &'static str,
    pub enabled: bool,
    pub advance: Option<&'static str>,
}

pub fn rows(fe: &FrontEnd, values: &UiValues) -> Vec<Row> {
    if fe.game_mode != 1 {
        return vec![Row { text: "TXT_CONTINUE", enabled: true, advance: Some("A_GameAdvanceFlow") }];
    }
    let enabled = restart_allowed(fe, values) && fe.current_drop != FIRST_TUTORIAL;
    let restart = if enabled { "TXT_LE_RESULTS_RESTART" } else { "TXT_PAUSE_MENU_RESTART_DISABLED" };
    vec![
        Row { text: restart, enabled, advance: enabled.then_some("A_GameRestartStage") },
        Row { text: "TXT_LE_RESULTS_QUIT", enabled: true, advance: Some("A_GameQuitStage") },
    ]
}

pub fn build(fe: &FrontEnd, cx: &mut Ctx, values: &UiValues, loc: &mut Localization, dp: &str) -> Option<Value> {
    match dp {
        MENU_INDEX => Some(Value::Number(0.0)),
        MENU => {
            let mut out = Vec::new();
            for row in rows(fe, values) {
                let o = Value::Object(cx.new_object());
                let _ = cx.set_member(&o, "strItem", Value::str(&loc.text(row.text)));
                let _ = cx.set_member(&o, "bEnabled", Value::Bool(row.enabled));
                let _ = cx.set_member(&o, "bFocusable", Value::Bool(row.enabled));
                if let Some(advance) = row.advance {
                    let _ = cx.set_member(&o, "eventAdvance", Value::str(advance));
                }
                out.push(o);
            }
            Some(Value::Object(cx.new_array(out)))
        }
        _ => None,
    }
}

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str) {
    match action {
        "A_GameRestartStage" | "A_GameQuitStage" => {
            fe.note("live event results: SplashScreenDisplayMessage (0x576B3006)");
            let quit = action == "A_GameQuitStage";
            fe.go_to_screen(env, if quit { screens::id::QUIT_STAGE } else { screens::id::RESTART_STAGE });
        }
        "A_GameAdvanceFlow" if fe.game_mode == 3 => {
            env.values.set_int(POST_RACE_MENU_OPTIONS, 0x19);
            fe.go_to_screen(env, screens::id::EXPLORE_POST_MENU);
        }
        _ => {}
    }
}
