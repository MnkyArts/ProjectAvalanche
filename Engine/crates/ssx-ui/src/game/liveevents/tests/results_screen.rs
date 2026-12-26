use ssx_assets::career::CareerDb;

use super::super::brackets::Row;
use super::super::results_screen::{self, Row as MenuRow};
use super::super::ui;
use crate::game::fe::FrontEnd;
use crate::game::fe::pause::FIRST_TUTORIAL;
use crate::game::hud::results::{LIVEEVENT_DATA, RESULTS_DATA, bound_dirty, bracket_icon, liveevent_members};
use crate::game::loc::{Language, Localization};
use crate::game::plain::Plain;
use crate::game::values::{UiValue, UiValues};

fn rows() -> Vec<Row> {
    let row = |name: &str, score, pot, bracket| Row { name: name.into(), score, pot, bracket, account: None };
    vec![row("bob", 900, 5000, 0), row("me", 600, 3000, 1), row("eve", 400, 1000, 2)]
}

fn object(values: &UiValues, loc: &mut Localization, survive: bool) -> Vec<(&'static str, Plain)> {
    let data = RESULTS_DATA.iter().find(|o| o.name == LIVEEVENT_DATA).expect("the object");
    let mut p = data.plain(values, loc);
    liveevent_members(&mut p, values, loc, survive);
    let Plain::Record(fields) = p else { panic!("a record") };
    fields
}

fn get<'a>(o: &'a [(&'static str, Plain)], name: &str) -> &'a Plain {
    &o.iter().find(|(k, _)| *k == name).unwrap_or_else(|| panic!("{name}")).1
}

fn strs(p: &Plain) -> Vec<String> {
    let Plain::List(l) = p else { panic!("a list: {p:?}") };
    l.iter().map(|v| if let Plain::Str(s) = v { s.clone() } else { format!("{v:?}") }).collect()
}

fn values(kind: i32, show: bool) -> UiValues {
    let mut v = UiValues::new();
    v.set_int(ui::SCORE_ID, kind);
    v.set_int(ui::USER_BRACKET, 1);
    v.set_bool(ui::SHOW_LEADERBOARD, show);
    v.set(ui::BRACKET_PLAYER_SCORE, UiValue::BracketRows(rows()));
    v.set_int(ui::USER_BEST, 600);
    v.set_int(ui::CURRENT_SCORE, 500);
    v.set_int(ui::USER_POT_SHARE, 3000);
    v
}

#[test]
fn the_members_list_every_row_with_the_board_shown() {
    let mut loc = Localization::empty(Language::English);
    let v = values(1, true);
    let o = object(&v, &mut loc, false);
    assert_eq!(strs(get(&o, "leaderboardGamertagList")), ["bob", "me", "eve"]);
    assert_eq!(strs(get(&o, "leaderboardScoreList")), ["900", "600", "400"]);
    let pots: Vec<String> = [5000, 3000, 1000].iter().map(|&p| loc.currency32(p, true)).collect();
    assert_eq!(strs(get(&o, "leaderboardEarningsList")), pots);
    assert_eq!(strs(get(&o, "leaderboardIconList"))[1], "assets/results_Icons/GE_platinum_small.dds");
    assert_eq!(
        strs(get(&o, "leaderboardBracketNameList")),
        ["TXT_BRACKETNAME_0", "TXT_BRACKETNAME_1", "TXT_BRACKETNAME_2"]
    );
    assert_eq!(get(&o, "leaderboardBracketList"), &Plain::List(vec![Plain::int(0), Plain::int(1), Plain::int(2)]));
    let place = |name: &str| o.iter().position(|(k, _)| *k == name).expect("a member");
    assert!(place("leaderboardBracketList") < place("leaderboardIconList"), "the binding's place");
    assert_eq!(get(&o, "leaderboardUserIndex"), &Plain::int(1));
    assert_eq!(get(&o, "currentBracket"), &Plain::Str("TXT_BRACKETNAME_1".into()));
    assert_eq!(get(&o, "calculatingScore"), &Plain::Bool(false));
    assert_eq!(get(&o, "bestResultLabel"), &Plain::Str("TXT_LE_RESULTS_BEST_VIEWS".into()));
    assert_eq!(get(&o, "leaderboardScoreHeader"), &Plain::Str("TXT_LE_LEADERBOARD_HDR_SCORE".into()));
    assert_eq!(get(&o, "bestResult"), &Plain::Str("600".into()));
    assert_eq!(get(&o, "resultsMetric"), &Plain::Str("500".into()));
    assert_eq!(get(&o, "curScoreLabel"), &Plain::Str("TXT_LE_RESULTS_CURRENT_SCORE_LABEL".into()));
    assert_eq!(get(&o, "scoreQualified"), &Plain::Bool(true));
    assert_eq!(get(&o, "projectedEarnings"), &Plain::Str(loc.currency32(3000, true)));
    assert_eq!(get(&o, "currentBracketIcon"), &Plain::Str("assets/results_Icons/GE_platinum.dds".into()));
}

#[test]
fn a_hidden_board_shows_the_player_s_bracket_alone() {
    let mut loc = Localization::empty(Language::English);
    let mut v = values(0, false);
    v.set_int(ui::CURRENT_SCORE, -1);
    v.set_bool(0x1B2, true);
    let o = object(&v, &mut loc, false);
    assert_eq!(strs(get(&o, "leaderboardGamertagList")), ["me"]);
    assert_eq!(strs(get(&o, "leaderboardEarningsList")), ["TXT_HIDDEN"]);
    assert_eq!(strs(get(&o, "leaderboardIconList")), ["assets/results_Icons/GE_dnp_small.dds"]);
    assert_eq!(get(&o, "leaderboardBracketList"), &Plain::List(vec![Plain::int(5)]));
    assert_eq!(
        (get(&o, "currentBracket"), get(&o, "leaderboardUserIndex")),
        (&Plain::Str("TXT_HIDDEN".into()), &Plain::int(0))
    );
    assert_eq!(get(&o, "resultsMetric"), &Plain::Str(String::new()));
    assert_eq!(get(&o, "curScoreLabel"), &Plain::Str("TXT_RESULTS_DNQ".into()));
    assert_eq!(get(&o, "scoreQualified"), &Plain::Bool(false));
    assert_eq!(get(&o, "projectedEarnings"), &Plain::Str("TXT_HIDDEN".into()));
    assert_eq!(get(&o, "currentBracketIcon"), &Plain::Str("assets/results_Icons/GE_dnp.dds".into()));

    v.set_int(ui::USER_BRACKET, 7);
    let o = object(&v, &mut loc, false);
    assert!(strs(get(&o, "leaderboardGamertagList")).is_empty());
    assert_eq!(get(&o, "currentBracket"), &Plain::Str("TXT_RESULTS_CALCULATING".into()));
    assert_eq!((get(&o, "leaderboardUserIndex"), get(&o, "calculatingScore")), (&Plain::int(-1), &Plain::Bool(true)));
}

#[test]
fn a_kind_from_3_on_reads_the_shared_text() {
    let mut loc = Localization::empty(Language::English);
    let o = object(&values(3, true), &mut loc, true);
    let mut pot = |p| loc.currency32(p, true);
    assert_eq!(strs(get(&o, "leaderboardScoreList")), [String::new(), pot(5000), pot(3000)]);
    assert_eq!(get(&o, "bestResult"), &Plain::Str("TXT_LE_LEADERBOARD_HDR_TIME".into()));
    assert_eq!(get(&o, "resultsMetric"), &Plain::Str("TXT_LE_LEADERBOARD_HDR_TIME".into()));
    assert_eq!(get(&o, "curScoreLabel"), &Plain::Str("TXT_LE_RESULTS_CURRENT_TIME_LABEL".into()));
}

#[test]
fn the_icons_and_the_bound_value() {
    let names = (0..=5).map(|b| bracket_icon(b, false)).collect::<Vec<_>>();
    assert_eq!(names[0], "assets/results_Icons/GE_diamond.dds");
    assert_eq!(names[4], "assets/results_Icons/GE_bronze.dds");
    assert_eq!(names[5], "assets/results_Icons/GE_dnp.dds");
    assert_eq!(bracket_icon(u32::MAX, true), "assets/results_Icons/GE_dnp_small.dds");
    let mut v = UiValues::new();
    assert!(!bound_dirty(LIVEEVENT_DATA, &v));
    v.set_bool(0x1B2, true);
    assert!(bound_dirty(LIVEEVENT_DATA, &v));
    assert!(!bound_dirty("dp_race_results_data", &v));
}

#[test]
fn the_menu_rows_follow_the_game_mode() {
    let v = UiValues::new();
    let mut fe = FrontEnd::without_data(CareerDb::default());
    fe.game_mode = 3;
    let continue_row = MenuRow { text: "TXT_CONTINUE", enabled: true, advance: Some("A_GameAdvanceFlow") };
    assert_eq!(results_screen::rows(&fe, &v), [continue_row]);
    fe.game_mode = 1;
    fe.current_drop = 0x1234;
    let quit = MenuRow { text: "TXT_LE_RESULTS_QUIT", enabled: true, advance: Some("A_GameQuitStage") };
    let restart = MenuRow { text: "TXT_LE_RESULTS_RESTART", enabled: true, advance: Some("A_GameRestartStage") };
    assert_eq!(results_screen::rows(&fe, &v), [restart, quit.clone()]);
    fe.current_drop = FIRST_TUTORIAL;
    let disabled = MenuRow { text: "TXT_PAUSE_MENU_RESTART_DISABLED", enabled: false, advance: None };
    assert_eq!(results_screen::rows(&fe, &v), [disabled, quit]);
}

#[test]
fn the_actions_go_to_their_screens() {
    let geocache = crate::game::geocache::GeoCache::new(0);
    let mut rn = crate::game::ridernet::NoRiderNet::default();
    let mut cache = crate::game::liveevents::cache::EventCache::default();
    let mut values = UiValues::new();
    let mut loc = Localization::empty(Language::English);
    let mut nav = Vec::new();
    let mut fe = FrontEnd::without_data(CareerDb::default());
    for (mode, action, screen, options) in [
        (3, "A_GameAdvanceFlow", Some(0x25), Some(0x19)),
        (1, "A_GameAdvanceFlow", None, None),
        (1, "A_GameRestartStage", Some(0x3F), None),
        (3, "A_GameQuitStage", Some(0x40), None),
    ] {
        fe.game_mode = mode;
        fe.screen = 0x22;
        values.set_int(0xA5, 0);
        let mut env = crate::game::fe::FeEnv {
            values: &mut values,
            loc: &mut loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut rn,
            live_events: (&mut cache, 0),
            geocache: &geocache,
        };
        fe.action(&mut env, "raceresults", action, &crate::game::fe::ActionParam::default());
        assert_eq!(fe.screen, screen.unwrap_or(0x22), "{mode} {action}");
        assert_eq!(values.int(0xA5), options.unwrap_or(0), "{mode} {action}");
    }
}

#[test]
fn the_3_02_object_adds_six_rows_and_heads_a_heat_s_board() {
    use crate::game::hud::results::LIVEEVENT_DATA_302;
    let disc = RESULTS_DATA.iter().find(|o| o.name == LIVEEVENT_DATA).expect("the object");
    let tu = &LIVEEVENT_DATA_302;
    assert_eq!((tu.fields.len() + tu.statics.len(), disc.fields.len() + disc.statics.len()), (34, 28));
    let mut fields: Vec<_> = disc.fields.iter().map(|f| (f.name, f.value, f.kind, f.fmt)).collect();
    let at = fields.iter().position(|f| f.0 == "isEventTimeZero").expect("the row") + 1;
    let added = [
        ("isH2HEvent", ui::IS_HEAD_TO_HEAD_EVENT, 0, 0),
        ("isH2HHeatFinished", ui::IS_HEAD_TO_HEAD_HEAT_FINISHED, 0, 0),
    ];
    fields.splice(at..at, added);
    assert_eq!(tu.fields.iter().map(|f| (f.name, f.value, f.kind, f.fmt)).collect::<Vec<_>>(), fields);
    let n = disc.statics.len();
    assert_eq!(tu.statics[..n], *disc.statics);
    let added = [
        ("leaderboardEarningsHeaderH2H", "TXT_LE_LEADERBOARD_HDR_EARNINGS_H2H"),
        ("advanceCalloutLabel", "TXT_LE_RESULTS_ADVANCE"),
        ("restartCalloutLabel", "TXT_LE_RESULTS_PLAYAGAIN"),
        ("quitCalloutLabel", "TXT_LE_RESULTS_QUIT"),
    ];
    assert_eq!(tu.statics[n..], added);
    let mut loc = Localization::empty(Language::English);
    let heads = [
        (1, "TXT_LE_LEADERBOARD_HDR_SCORE_H2H", "TXT_LE_RESULTS_BEST_VIEWS"),
        (0, "TXT_LE_LEADERBOARD_HDR_TIME_H2H", "TXT_LE_RESULTS_BEST_TIME"),
        (2, "TXT_LE_LEADERBOARD_HDR_TIME_H2H", "TXT_LE_RESULTS_BEST_DISTANCE"),
    ];
    for (kind, header, best) in heads {
        let mut v = values(kind, true);
        v.set_bool(ui::IS_HEAD_TO_HEAD_EVENT, true);
        let o = object(&v, &mut loc, false);
        assert_eq!(get(&o, "leaderboardScoreHeader"), &Plain::Str(header.into()), "kind {kind}");
        assert_eq!(get(&o, "bestResultLabel"), &Plain::Str(best.into()), "kind {kind}");
    }
}
