use super::*;
use crate::game::activity::wall_menu::Entry;
use crate::game::fe::globe::scene::{GlobeEntry, GlobeScene};
use crate::game::fe::wallmenu::global_event::{self, GE_PUBLISH, GE_PUBLISH_ITEMS, GLOBAL_EVENT_DATA};
use crate::game::plain::Plain;

fn mode_3(s: &mut Screen, finished: bool) {
    let e = Entry { title: "TXT_T".into(), finished, bracket: 2, earned: 1_500, drop: EXP, ..Entry::default() };
    s.fe.wall_menu = WallMenu { active: true, mode: 3, entries: vec![e], selected: 1, ..WallMenu::default() };
    let mut scene = GlobeScene::new(Default::default());
    scene.level = Some(4);
    let record = |key, x| GlobeEntry { key, x, y: 20.0, ..GlobeEntry::default() };
    scene.list = vec![record(1, 10.5), record(2, -3.5)];
    s.fe.globe_scene = Some(scene);
    s.values.set_int(GLOBE_LIST_TYPE, 0);
}

fn names(p: &Plain) -> Vec<&'static str> {
    match p {
        Plain::Record(f) => f.iter().map(|(k, _)| *k).collect(),
        _ => Vec::new(),
    }
}

fn field<'p>(p: &'p Plain, name: &str) -> Option<&'p Plain> {
    match p {
        Plain::Record(f) => f.iter().find(|(k, _)| *k == name).map(|(_, v)| v),
        _ => None,
    }
}

#[test]
fn the_object_has_the_constructors_fields() {
    let fields: Vec<(u16, u8, u8, &str)> =
        GE_PUBLISH_ITEMS.fields.iter().map(|f| (f.value, f.kind, f.fmt, f.name)).collect();
    assert_eq!((fields.len(), GE_PUBLISH_ITEMS.statics.len()), (32, 17));
    assert_eq!(fields[..3], [(0x153, 0, 0, "isEnabled"), (0x193, 1, 0, "dropType"), (0x59, 1, 0, "dropCost")]);
    assert_eq!(fields[11], (0x179, 2, 2, "userPotShareLocalized"));
    assert_eq!(fields[24], (0x17C, 11, 0, "topFriendsList"));
    assert_eq!(fields[31], (0x181, 4, 0, "currentBracketIcon"));
    let mut s = Screen::new();
    mode_3(&mut s, false);
    s.values.set_int(0x178, 4);
    let built = global_event::build(&mut s.fe, &s.values, &mut s.loc);
    assert_eq!(names(&built).len(), 49);
    assert_eq!(names(&built)[..2], ["isEnabled", "dropType"]);
    assert_eq!(names(&built)[48], "projectedEarningsLabel");
    assert_eq!(field(&built, "numUsers"), Some(&Plain::int(4)));
}

#[test]
fn the_object_is_built_when_its_values_change_in_mode_3() {
    let mut s = Screen::new();
    mode_3(&mut s, false);
    s.values.clear_dirty();
    assert_eq!(global_event::check(&mut s.fe, &s.values, &mut s.loc), None);
    assert!(s.fe.wall_menu.kept.is_none() && !s.fe.wall_menu.kept_new, "the constructor's empty object");
    s.values.set_int(0x175, 3);
    let built = global_event::check(&mut s.fe, &s.values, &mut s.loc).expect("built");
    assert_eq!(field(&built, "numFriendsCompeting"), Some(&Plain::int(3)));
    assert_eq!((s.fe.wall_menu.kept.as_ref(), s.fe.wall_menu.kept_new), (Some(&built), true));
    for (active, mode) in [(true, 0), (false, 3)] {
        (s.fe.wall_menu.active, s.fe.wall_menu.mode, s.fe.wall_menu.kept) = (active, mode, None);
        assert_eq!(global_event::check(&mut s.fe, &s.values, &mut s.loc), None, "{active} {mode}");
        assert!(s.fe.wall_menu.kept.is_none());
    }
}

#[test]
fn the_first_billboard_takes_the_kept_object_once() {
    for finished in [false, true] {
        let mut s = Screen::new();
        mode_3(&mut s, finished);
        s.values.set_int(0x17F, 4);
        global_event::check(&mut s.fe, &s.values, &mut s.loc).expect("built");
        let mut lib = crate::display::tests::empty_lib();
        let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
        let mut cx = vm.ctx(&mut lib, &mut player);
        let list = build(&mut s.fe, &mut cx, &s.values, &mut s.loc, DP_BILLBOARDS).expect("the billboards");
        let record = |cx: &mut Ctx, k: usize| cx.get_member(&list, &k.to_string()).unwrap_or_default();
        let (first, second) = (record(&mut cx, 0), record(&mut cx, 1));
        let members = |cx: &mut Ctx, o: &Value| cx.enumerate(o).iter().map(|m| m.to_string()).collect::<Vec<_>>();
        assert_eq!(members(&mut cx, &first), ["x", "y", "title", "forceRefresh", GLOBAL_EVENT_DATA]);
        assert_eq!(members(&mut cx, &second), ["x", "y", "title", "forceRefresh"]);
        let x = cx.get_member(&second, "x").unwrap_or_default();
        assert_eq!(cx.to_number(&x), -3.0, "fctiwz");
        assert!(!s.fe.wall_menu.kept_new);
        let kept = s.fe.wall_menu.kept.clone().expect("kept");
        let bracket = if finished { 2 } else { 4 };
        assert_eq!(field(&kept, "currentBracketValue"), Some(&Plain::int(bracket)));
        assert_eq!(field(&kept, "isPastGlobalEvent").is_some(), finished);
        if finished {
            let earned = s.loc.currency32(1_500, true);
            assert_eq!(field(&kept, "projectedEarnings"), Some(&Plain::Str(earned)));
            assert_eq!(field(&kept, "currentBracketString"), Some(&Plain::str("")));
            assert_eq!(field(&kept, "isUserAMember"), Some(&Plain::Bool(true)));
            assert_eq!(names(&kept).len(), 50, "isPastGlobalEvent added, the other nine replaced");
        }
        let again = build(&mut s.fe, &mut cx, &s.values, &mut s.loc, DP_BILLBOARDS).expect("the billboards");
        let first = cx.get_member(&again, "0").unwrap_or_default();
        assert_eq!(members(&mut cx, &first), ["x", "y", "title", "forceRefresh"]);
    }
}

#[test]
fn the_check_comes_after_the_frame_s_publishes() {
    use crate::game::store::Subscriber;
    let chart: serde_json::Value =
        serde_json::from_str(r#"{"name":"root","states":[{"name":"idle"}]}"#).expect("chart");
    let mut ui = crate::game::GameUi::for_tests(crate::game::nav::Nav::from_json(&chart).expect("the nav"));
    let mut s = Screen::new();
    mode_3(&mut s, false);
    ui.fe = Some(s.fe);
    let sub = |dp: &str| Subscriber {
        path: format!("_level0.{dp}"),
        name: dp.into(),
        dp: dp.into(),
        provider: PROVIDER.into(),
        served: true,
        worded: false,
    };
    ui.store.subscribers = vec![sub(DP_BILLBOARDS), sub(GE_PUBLISH)];
    let mut lib = crate::display::tests::empty_lib();
    let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
    let mut cx = vm.ctx(&mut lib, &mut player);
    let wall = |ui: &crate::game::GameUi| ui.fe.as_ref().map(|f| (f.wall_menu.kept.is_some(), f.wall_menu.kept_new));
    let frame = |ui: &mut crate::game::GameUi, cx: &mut Ctx| {
        if let Some(f) = ui.fe.as_mut() {
            f.publish.push(DP_BILLBOARDS.into());
        }
        let before = ui.stats.publishes;
        ui.publish(cx);
        ui.values.clear_dirty();
        let n = usize::try_from(ui.stats.publishes - before).unwrap_or(usize::MAX);
        let all: Vec<String> =
            ui.stats.published.iter().map(|p| p.split(' ').next().unwrap_or_default().into()).collect();
        all[all.len().saturating_sub(n)..].to_vec()
    };
    ui.values.clear_dirty();
    assert_eq!(frame(&mut ui, &mut cx), [DP_BILLBOARDS]);
    assert_eq!(wall(&ui), Some((false, false)));
    ui.values.set_int(0x178, 9);
    assert_eq!(frame(&mut ui, &mut cx), [DP_BILLBOARDS, GE_PUBLISH], "the billboards before the check");
    assert_eq!(wall(&ui), Some((true, true)));
    assert_eq!(frame(&mut ui, &mut cx), [DP_BILLBOARDS]);
    assert_eq!(wall(&ui), Some((true, false)), "taken by the next frame's billboards");
    ui.store.subscribers[1].served = false;
    if let Some(f) = ui.fe.as_mut() {
        f.wall_menu.kept = None;
    }
    assert_eq!(frame(&mut ui, &mut cx), [DP_BILLBOARDS, GE_PUBLISH]);
    assert_eq!(wall(&ui), Some((true, true)));
}

#[test]
fn the_3_02_object_adds_six_rows() {
    use crate::game::fe::data::HEAD_TO_HEAD_ICON;
    use crate::game::fe::wallmenu::global_event::GE_PUBLISH_ITEMS_302;
    use crate::game::liveevents::ui;
    let (disc, tu) = (&GE_PUBLISH_ITEMS, &GE_PUBLISH_ITEMS_302);
    assert_eq!((tu.fields.len(), tu.statics.len(), tu.literals.len()), (34, 20, 1));
    let mut fields: Vec<(u16, u8, u8, &str)> = disc.fields.iter().map(|f| (f.value, f.kind, f.fmt, f.name)).collect();
    let at = fields.iter().position(|f| f.3 == "numUserActiveEvents").expect("the row") + 1;
    let added = [
        (ui::IS_HEAD_TO_HEAD_EVENT, 0, 0, "isHeadToHeadEvent"),
        (ui::SETTING_COUNT_DOWN_SPEED_H2H, 4, 0, "headToHeadCountDownSpeed"),
    ];
    fields.splice(at..at, added);
    assert_eq!(tu.fields.iter().map(|f| (f.value, f.kind, f.fmt, f.name)).collect::<Vec<_>>(), fields);
    let mut statics = disc.statics.to_vec();
    let at = statics.iter().position(|s| s.0 == "customEventRewindLabel").expect("the constant") + 1;
    let added = [
        ("heatCostLabel", "TXT_LIVEEVENT_EVENT_HEAT_COST"),
        ("heatPaceLabel", "TXT_LIVEEVENT_EVENT_HEAT_TIMER"),
        ("headToHeadDescription", "TXT_H2H_EVENT_DESCRIPTION"),
    ];
    statics.splice(at..at, added);
    assert_eq!(tu.statics, statics.as_slice());
    let mut s = Screen::new();
    mode_3(&mut s, false);
    s.fe.executable = ssx_physics::executable::Executable::TITLE_UPDATE_3_02;
    s.loc.add_port_string(HEAD_TO_HEAD_ICON, "not the path").expect("a string");
    let built = global_event::build(&mut s.fe, &s.values, &mut s.loc);
    assert_eq!(names(&built).len(), 55);
    assert_eq!(field(&built, "headToHeadIconPath"), Some(&Plain::str(HEAD_TO_HEAD_ICON)));
}
