use std::collections::HashMap;

use super::*;
use crate::display::tests::{empty_lib, movie, movie_with};
use crate::library::{CharRef, Import};

#[test]
fn the_plan_of_each_phase_and_part() {
    use Part::*;
    use Phase::*;
    let reload = Plan::Reload { then_unload: false };
    let and_unload = Plan::Reload { then_unload: true };
    let table = [
        (Asked, View, Plan::Nothing),
        (Asked, Loaded, Plan::Nothing),
        (Asked, Imported, Plan::Nothing),
        (Loading, View, Plan::Serve),
        (Loading, Loaded, Plan::Serve),
        (Loading, Imported, reload),
        (Entered, View, reload),
        (Entered, Loaded, Plan::Serve),
        (Entered, Imported, reload),
        (Leaving, View, and_unload),
        (Leaving, Loaded, Plan::Serve),
        (Leaving, Imported, and_unload),
    ];
    for (phase, part, want) in table {
        assert_eq!(plan(phase, part), want, "{phase:?} {part:?}");
    }
}

#[test]
fn the_view_of_a_path() {
    let containers = vec![
        ("equipment".to_string(), "_level0.app.nav.main.equipment".to_string()),
        ("equipmentinventory".to_string(), "_level0.app.nav.main.equipmentinventory".to_string()),
        ("popup".to_string(), "_level0.app.nav.popups.popup".to_string()),
    ];
    assert_eq!(view_of("_level0.app.nav.main.equipment", &containers), Some(("equipment", true)));
    assert_eq!(view_of("_level0.app.nav.main.equipment.mView.list", &containers), Some(("equipment", false)));
    assert_eq!(
        view_of("_level0.app.nav.main.equipmentinventory.mView", &containers),
        Some(("equipmentinventory", false))
    );
    assert_eq!(view_of("_level0.app.nav.popups.popup", &containers), Some(("popup", true)));
    assert_eq!(view_of("_level0.app.nav.main", &containers), None);
    assert_eq!(view_of("_level10", &containers), None);
    assert!(under("_level0.a.b", "_level0.a") && under("_level0.a", "_level0.a") && !under("_level0.ab", "_level0.a"));
}

#[test]
fn an_entered_view_is_loaded_again_and_holds_the_nav_until_it_entered() {
    let mut s = Stops::default();
    assert!(!s.holds_nav());
    s.begin("equipment", false);
    assert!(s.holds_nav());
    assert_eq!(s.step(true, |_| false), vec![(navev::LOAD_VIEW, "equipment".to_string())]);
    assert_eq!(s.step(true, |v| v == "equipment"), vec![]);
    assert!(s.holds_nav());
    assert_eq!(s.step(true, |_| false), vec![]);
    assert!(!s.holds_nav());
}

#[test]
fn a_leaving_view_is_loaded_again_then_unloaded() {
    let mut s = Stops::default();
    s.begin("pausemenu", true);
    assert_eq!(s.step(true, |_| false), vec![(navev::LOAD_VIEW, "pausemenu".to_string())]);
    assert_eq!(s.step(true, |_| true), vec![]);
    assert_eq!(s.step(true, |_| false), vec![(navev::UNLOAD_VIEW, "pausemenu".to_string())]);
    assert!(!s.holds_nav());
}

#[test]
fn a_view_stopped_again_is_loaded_once_more() {
    let mut s = Stops::default();
    s.begin("store", true);
    assert_eq!(s.step(true, |_| false).len(), 1);
    s.begin("store", false);
    assert_eq!(s.views().collect::<Vec<_>>(), vec!["store"]);
    assert_eq!(s.step(true, |_| true), vec![(navev::LOAD_VIEW, "store".to_string())]);
    assert_eq!(s.step(true, |_| false), vec![(navev::UNLOAD_VIEW, "store".to_string())]);
    s.begin("a", false);
    s.begin("b", false);
    assert_eq!(s.step(true, |_| false).len(), 2);
    assert_eq!(s.step(true, |v| v == "b"), vec![]);
    assert_eq!(s.views().collect::<Vec<_>>(), vec!["b"]);
}

#[test]
fn a_new_stacks_views_load_in_turn() {
    let mut s = Stops::default();
    s.begin("equipment", false);
    s.ask_reboot();
    assert!(s.holds_nav() && s.reboot_due());
    let views = ["background", "mainmenu", "background", "popup"].map(String::from);
    s.rebuild(&views);
    assert!(!s.reboot_due() && s.holds_nav());
    assert_eq!(s.views().collect::<Vec<_>>(), vec!["background", "mainmenu", "popup"]);
    assert_eq!(s.step(false, |_| false), vec![]);
    assert_eq!(s.step(true, |_| false), vec![(navev::LOAD_VIEW, "background".to_string())]);
    assert!(s.in_turn("background") && !s.in_turn("equipment"));
    assert_eq!(s.step(true, |v| v == "background"), vec![]);
    assert_eq!(s.step(true, |_| false), vec![]);
    assert_eq!(s.step(true, |_| false), vec![(navev::LOAD_VIEW, "mainmenu".to_string())]);
    s.begin("mainmenu", false);
    assert_eq!(s.step(true, |_| false), vec![(navev::LOAD_VIEW, "mainmenu".to_string())]);
    assert_eq!(s.step(true, |_| false), vec![]);
    assert_eq!(s.step(true, |_| false), vec![(navev::LOAD_VIEW, "popup".to_string())]);
    assert_eq!(s.step(true, |_| false), vec![]);
    assert!(!s.holds_nav());
    s.ask_reboot();
    s.reboot_refused();
    assert!(!s.holds_nav());
}

#[test]
fn a_components_importers_are_found_transitively() {
    let mut lib = empty_lib();
    let component = movie(&mut lib, vec![vec![]]);
    let import = |m: MovieId| {
        HashMap::from([(
            20,
            Import { url: "c.swf".into(), name: "Clip".into(), target: Some(CharRef { movie: m, id: 10 }) },
        )])
    };
    let view = movie_with(&mut lib, vec![vec![]], HashMap::new(), import(component));
    let outer = movie_with(&mut lib, vec![vec![]], HashMap::new(), import(view));
    let other = movie(&mut lib, vec![vec![]]);
    let found = importers(&lib, component);
    assert_eq!(found, vec![view, outer]);
    assert!(!found.contains(&other) && !found.contains(&component));
    assert!(importers(&lib, other).is_empty());
}

#[test]
fn the_framework_movies() {
    for p in ["bootstrapper.gfx", "application.gfx", "classloader.gfx", "ux/classloader.gfx"] {
        assert!(is_framework(p), "{p}");
    }
    for p in ["views/equipment.gfx", "views/application.gfx", "components/classloader.gfx"] {
        assert!(!is_framework(p), "{p}");
    }
}

#[test]
fn a_stopped_views_subscriptions_are_dropped() {
    use crate::game::fe::popup::DP_POPUP;
    let container = "_level0.app.nav.main.equipment";
    let own = "_level0.app.nav.main.equipment.mView";
    let mut store = DataStore::default();
    assert!(store.subscribe(own, DP_POPUP));
    assert!(!store.subscribe("_level0.app.nav.main.equipment.mView.mcList", "equipment_categories"));
    assert!(!store.subscribe("_level0.app.nav.main.equipmentinventory.mView", "equipment_score"));
    let mut input = InputProvider::default();
    input.subscribe("_level0.app.nav.main.equipment.mView");
    input.subscribe("_level0.app.mInputManager");
    store.subscribers.iter_mut().for_each(|s| s.served = true);
    assert!(store.subscribe(own, DP_POPUP));
    assert_eq!(store.subscriptions.iter().filter(|s| s.path == own).count(), 1);
    assert!(store.subscribers.iter().any(|s| s.path == own && !s.served));
    assert_eq!(drop_under(&mut store, &mut input, container), 3);
    let paths: Vec<&str> = store.subscriptions.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(paths, vec!["_level0.app.nav.main.equipmentinventory.mView"]);
    assert!(store.subscribers.is_empty(), "the popup's went with its subscription");
    assert_eq!(input.subscribers, vec!["_level0.app.mInputManager".to_string()]);
    assert!(store.subscribe(own, DP_POPUP));
    assert!(store.subscribers.iter().any(|s| s.path == own && !s.served));
    assert_eq!(drop_under(&mut store, &mut input, "_level0.app.nav.main.equipmentinv"), 0);
}

#[test]
fn a_dimmer_view_coming_back_is_sent_its_state() {
    use super::dimmer::DimmerView;
    let e = |a: i32, s: &str| (a, s.to_string());
    let label = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    let mut d = DimmerView::default();
    assert!(d.subscribed().is_empty());
    d.sent(&[e(0, "left"), e(0, "full")]);
    assert_eq!(d.shown().stack, ["full"]);
    d.taken(Some(("full".into(), label("left", "full"))));
    d.taken(Some(("none".into(), None)));
    assert_eq!(d.shown().stack, ["none"]);
    let again = d.subscribed();
    assert_eq!(again, vec![e(0, "left"), e(1, "left"), e(2, ""), e(0, "full"), e(1, "full"), e(2, "")]);
    assert_eq!(d.shown().stack, ["full"]);
    d.sent(&[e(1, "full")]);
    d.taken(Some(("full".into(), label("left", "full"))));
    d.unheard(&[e(2, "")]);
    let again = d.subscribed();
    assert_eq!(again.first(), Some(&e(0, "left")));
    assert_eq!(d.shown().stack, ["full"]);
    d.sent(&[e(1, "hud")]);
    assert!(!d.taken(None));
    assert_eq!(d.subscribed(), vec![e(0, "full"), e(1, "hud")]);
    assert!(d.subscribed().is_empty());
    assert_eq!(d.shown().stack, ["none"]);
    d.sent(&[e(0, "left"), e(0, "full")]);
    d.seen(Some(("full".into(), label("left", "full"))));
    d.seen(None);
    assert!(d.taken(None));
    assert_eq!(d.subscribed(), vec![e(0, "left"), e(1, "left"), e(2, ""), e(0, "full"), e(1, "full"), e(2, "")]);
}
