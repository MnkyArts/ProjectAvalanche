use serde_json::json;

use super::check::{Known, Provided};
use super::json::{Limits, Read, read};
use super::nav::Chart;
use super::*;

const LIM: Limits = Limits { bytes: 4096, depth: 8, values: 256, string: 64 };

fn disc(text: &str) -> json::Parsed {
    read(text.as_bytes(), &LIM, Read::Disc).unwrap()
}

#[test]
fn the_games_reader_keeps_what_it_read_before_a_syntax_error() {
    let p = disc(r#"{"title": "T", "buttons": [{"label": "A", "event": "a"}, {"label": "B", "event": "b"}, ]}"#);
    assert!(p.stopped.is_some());
    assert_eq!(p.root, json!({"title": "T", "buttons": [{"label": "A", "event": "a"}, {"label": "B", "event": "b"}]}));
    let p = disc(r#"{"a": [1, {"b": "x", "c": tru"#);
    assert_eq!(p.root, json!({"a": [1, {"b": "x"}]}));
    assert_eq!(disc(r#"{"a": [1, 2 x]}"#).root, json!({"a": [1]}));
    assert_eq!(disc(r#"{"a": 5 "#).root, json!({}));
    assert_eq!(disc(r#"{"a": "s", "k": "#).root, json!({"a": "s"}));
    assert_eq!(disc(r#"{"a": 1, }"#).root, json!({"a": 1}));
    assert_eq!(disc(r#"{"a": 1} trailing"#).root, json!({"a": 1}));
    assert_eq!(disc("{\"a\": 1, // c\n \"b\": 2}").root, json!({"a": 1}));
    assert_eq!(disc("{\"a\": \"x\ty\", \"b\": 2}").root, json!({}));
}

#[test]
fn the_strict_reader_refuses_every_error_and_the_caps() {
    let strict = |t: &str| read(t.as_bytes(), &LIM, Read::Strict);
    assert_eq!(strict(r#"{"a": [1, 2.5, -3e2, true, null, "\u00e9 \ud83d\ude00"]}"#).unwrap().stopped, None);
    assert!(strict(r#"{"a": [1, ]}"#).unwrap_err().contains("line 1"));
    assert!(strict(r#"{"a": 1, }"#).is_err());
    assert!(strict(r#"[1] 2"#).is_err());
    assert!(strict(r#""top""#).is_err());
    assert!(strict(r#"{"a": 1, "a": 2}"#).unwrap_err().contains("twice"));
    assert!(strict(&format!("{}{}", "[".repeat(9), "]".repeat(9))).unwrap_err().contains("deeper"));
    assert!(strict(&format!("[{}0]", "0, ".repeat(300))).unwrap_err().contains("values"));
    assert!(strict(&format!(r#"["{}"]"#, "x".repeat(65))).unwrap_err().contains("bytes"));
    assert!(strict(&" ".repeat(4097)).unwrap_err().contains("4097 bytes"));
    assert!(read(br#"{"a": "\u0041"}"#, &LIM, Read::Disc).is_err());
    assert!(read(br#"{"a": 1, "a": 2}"#, &LIM, Read::Disc).is_err());
}

#[test]
fn flow_ids_and_names() {
    let id = |s: &str| ContentId::parse(s).unwrap();
    assert_eq!(Flow::of(&id("ssx:ui/popups/equip_low_surival")), Some(Flow::Popup));
    assert_eq!(Flow::of(&id("ssx:ui/viewmodels/equipment")), Some(Flow::ViewModel));
    assert_eq!(Flow::of(&id("ssx:ui/viewmodels/datadefinitions/equipment")), Some(Flow::Definition));
    assert_eq!(Flow::of(&id("ssx:ui/ssxgame")), Some(Flow::Nav));
    assert_eq!(Flow::of(&id("shop:ui/ssxgame")), None);
    assert!(
        Flow::Popup.takes("json") && Flow::Nav.takes("swf") && Flow::View.takes("JSON") && !Flow::View.takes("gfx")
    );
    assert_eq!((Flow::Popup.max_bytes(), Flow::View.max_bytes()), (4096, 256 * 1024));
    assert_eq!(Flow::of(&id("shop:ui/nav/button")), Some(Flow::NavPatch));
    assert_eq!(Flow::of(&id("shop:ui/views/shop")), Some(Flow::View));
    assert_eq!(Flow::of(&id("ssx:ui/views/equipment")), None, "the disc's screens are movies");
    assert_eq!(Flow::of(&id("ssx:ui/popups/a/b")), None);
    assert_eq!(disc_path(&id("ssx:ui/popups/x")).as_deref(), Some("data/common/fe/popups/x.pop"));
    assert_eq!(
        disc_id("data/common/fe/viewmodels/datadefinitions/hud.dd"),
        Some(id("ssx:ui/viewmodels/datadefinitions/hud"))
    );
    assert_eq!(disc_id("data/common/fe/viewmodels/hud.dd"), None);
    assert_eq!(game_name(&id("shop:ui/popups/buy")).as_deref(), Some("shop:buy"));
    assert_eq!(game_name(&id("shop:ui/popups/a-b")), None);
    assert!(is_name("EquipmentUser") && is_name("shop:open_shop"));
    assert!(!is_name("ssx:x") && !is_name("ava:x") && !is_name("a b") && !is_name(""));
    assert!(is_json(b"\xef\xbb\xbf \n{}") && !is_json(b"FWS\x0a"));
}

#[test]
fn package_files_have_the_disc_files_members_only() {
    let pop = json!({"title": "TXT_T", "defaultButton": 1, "buttons": [
        {"label": "TXT_YES", "event": "shop:yes"}, {"label": "shop:string/no", "event": "shop:no"}]});
    assert_eq!(files::popup(&pop).unwrap().buttons.len(), 2);
    assert!(files::popup(&json!({"title": "TXT_T", "buttons": [], "extra": 1})).is_err());
    assert!(
        files::popup(&json!({"title": "TXT_T", "defaultButton": 2, "buttons": [{"label": "A", "event": "e"}]}))
            .is_err()
    );
    let plain =
        files::popup(&json!({"title": "Sign In Cancelled", "body": "", "buttons": [{"label": "OK", "event": "e"}]}));
    assert_eq!(plain.as_ref().map(|p| p.body.as_deref()), Ok(Some("")));
    assert!(check::popup_texts(&plain.unwrap()).is_ok());
    let lines = files::popup(&json!({"title": "TXT_T", "body": "TXT_GOLD\nTXT_SILVER\nTXT_BRONZE"})).unwrap();
    assert!(check::popup_texts(&lines).is_ok());
    let markup = files::popup(&json!({"title": "<img src=\"x\">", "buttons": []})).unwrap();
    assert!(check::popup(&markup, &["shop"], None).unwrap_err().contains("`title`"));
    assert!(check::popup_texts(&files::popup(&json!({"title": "<b>bold</b>"})).unwrap()).is_ok());
    let label = files::popup(&json!({"title": "TXT_T", "buttons": [{"label": "a\u{7}", "event": "shop:x"}]})).unwrap();
    assert!(check::popup(&label, &["shop"], None).unwrap_err().contains("button 1"));
    assert!(files::view_model(&json!({"view": "equipment", "dataproviders": ["equipment", "equipment"]})).is_err());
    let d = json!({"actions": [{"viewname": "go", "actionname": "A_Go", "argumenttype": "int"}],
        "data": [{"viewname": "x", "type": "object", "dpname": "dp_x", "deps": [], "actions": []}],
        "databindings": [{"viewname": "b", "bindingname": "B"}]});
    let d = files::definition(&d).unwrap();
    assert_eq!(d.actions[0].argument.as_deref(), Some("int"));
    let same =
        json!({"databindings": [{"viewname": "t", "bindingname": "db_t"}, {"viewname": "t", "bindingname": "db_t"}]});
    assert_eq!(files::definition(&same).unwrap().bindings.len(), 2);
    let two =
        json!({"databindings": [{"viewname": "t", "bindingname": "db_t"}, {"viewname": "t", "bindingname": "db_u"}]});
    assert!(files::definition(&two).unwrap_err().contains("bound to db_t and to db_u"));
    assert!(files::definition(&json!({"data": [{"viewname": "x", "type": "pointer", "dpname": "dp"}]})).is_err());
}

fn chart() -> serde_json::Value {
    json!({"name": "root", "type": "state", "initial": {"targets": ["A"]}, "states": [
        {"name": "A", "onEnter": [["loadView", ["a"]]], "transitions": [{"event": "go_b", "targets": ["B"]}]},
        {"name": "B", "transitions": [{"event": "go_a", "targets": ["A"]}, {"event": "pop", "targets": [],
            "actions": [["pushPopup", ["p"]]]}]}
    ]})
}

fn known(c: &Chart) -> Known {
    let mut k = Known::default();
    k.add_chart_actions(c);
    for (vm, view) in [("a", "a"), ("shop:shop", "shop:shop"), ("shop:button", "shop:button")] {
        k.view_models.insert(vm.into(), view.into());
    }
    k.popups.insert("p".into(), vec!["p_yes".into()]);
    k
}

#[test]
fn the_parsers_asserts_hold_for_a_chart() {
    assert!(Chart::read(&chart()).is_ok());
    let mut dup = chart();
    dup["states"][1]["name"] = json!("A");
    assert!(Chart::read(&dup).unwrap_err().contains("two states"));
    let mut missing = chart();
    missing["states"][0]["transitions"][0]["targets"] = json!(["Z"]);
    assert!(Chart::read(&missing).unwrap_err().contains("no state"));
    let mut init = chart();
    init["initial"] = json!({"targets": ["root"]});
    assert!(Chart::read(&init).is_err());
    let mut ext = chart();
    ext["states"][1]["type"] = json!("external");
    assert!(Chart::read(&ext).is_err());
    let mut cond = chart();
    cond["states"][0]["transitions"][0]["cond"] = json!("return true");
    assert!(Chart::read(&cond).unwrap_err().contains("Lua"));
    let mut third = chart();
    third["states"][0]["onEnter"] = json!([["pushPopup", ["p", "pop_all"], ["setGlobeInputEnabled", ["false"]]]]);
    let acts = &Chart::read(&third).unwrap().states[1].on_enter;
    assert_eq!((acts[0].name.as_str(), acts[0].args.len()), ("pushPopup", 2));
    let mut none = chart();
    none["states"][0]["onEnter"] = json!([[]]);
    assert!(Chart::read(&none).is_err());
    let par = json!({"name": "p", "type": "parallel", "states": [
        {"name": "R1", "transitions": [{"event": "x", "targets": ["R2"]}]}, {"name": "R2"}]});
    assert!(Chart::read(&par).unwrap_err().contains("region"));
    for (initial, error) in
        [(json!({}), "no targets"), (json!({"targets": []}), "empty"), (json!({"targets": ["A", "Z"]}), "not a child")]
    {
        let mut c = chart();
        c["initial"] = initial;
        assert!(Chart::read(&c).unwrap_err().contains(error), "{}", c["initial"]);
    }
    let mut empty_par = par.clone();
    empty_par["states"][0]["transitions"] = json!([]);
    assert!(Chart::read(&empty_par).is_ok());
    empty_par["initial"] = json!({"targets": []});
    assert!(Chart::read(&empty_par).unwrap_err().contains("parallel"));
    let mut leaf = chart();
    leaf["states"][1]["initial"] = json!({"targets": ["A"]});
    assert!(Chart::read(&leaf).unwrap_err().contains("not a child"));
}

#[test]
fn the_invoke_graph_enters_and_exits_as_harel_does() {
    let names = ["e_m", "x_m", "e_f", "x_f", "e_s", "e_p", "e_r1", "e_x", "e_r2", "x_r2", "x_n"];
    let ev: Vec<_> = names.iter().map(|n| json!({"event": n, "targets": []})).collect();
    let inv = |n: &str| json!([["invoke", [n]]]);
    let c = Chart::read(&json!({"name": "root", "initial": {"targets": ["M"]}, "transitions": ev, "states": [
        {"name": "M", "onEnter": inv("e_m"), "onExit": inv("x_m"), "transitions": [{"event": "to_m", "targets": ["M"]}],
            "states": [
            {"name": "F", "onEnter": inv("e_f"), "onExit": inv("x_f"), "transitions": [{"event": "to_s", "targets": ["S"]}]},
            {"name": "S", "onEnter": inv("e_s")},
            {"name": "P", "type": "parallel", "onEnter": inv("e_p"), "states": [
                {"name": "R1", "initial": {"targets": ["X"]}, "onEnter": inv("e_r1"),
                    "states": [{"name": "X0"}, {"name": "X", "onEnter": inv("e_x")}]},
                {"name": "R2", "onEnter": inv("e_r2"), "onExit": inv("x_r2"),
                    "transitions": [{"event": "in_r2", "targets": ["R2"]}]}]}]},
        {"name": "N", "onExit": inv("x_n"), "transitions": [{"event": "to_x", "targets": ["X"]}]}
    ]}))
    .unwrap();
    let g = c.invokes();
    let edges = |e: &str| g[e].iter().copied().collect::<Vec<_>>();
    assert_eq!(edges("to_x"), ["e_m", "e_p", "e_r1", "e_r2", "e_x", "x_n"]);
    assert_eq!(edges("to_m"), ["e_f", "e_m", "x_f", "x_m", "x_r2"]);
    assert_eq!(edges("to_s"), ["e_s", "x_f"]);
    assert_eq!(edges("in_r2"), ["e_r2", "x_r2"]);
    assert!(edges("e_m").is_empty());
    assert_eq!(c.invoke_cycle(), None);
}

#[test]
fn a_hand_built_chart_with_looping_initials_ends() {
    let mut c = Chart::read(&json!({"name": "root", "initial": {"targets": ["A"]},
        "onEnter": [["invoke", ["back"]]], "states": [
        {"name": "A", "initial": {"targets": ["A1"]}, "states": [
            {"name": "A1", "transitions": [{"event": "back", "targets": ["A"]}]}, {"name": "A2"}]},
        {"name": "B", "transitions": [{"event": "to_b", "targets": ["B"]}]}
    ]}))
    .unwrap();
    assert_eq!(c.invoke_cycle(), None);
    let id = |c: &Chart, n: &str| c.by_name[n];
    let (root, a, a1, a2, b) = (id(&c, "root"), id(&c, "A"), id(&c, "A1"), id(&c, "A2"), id(&c, "B"));
    c.states[a].initial = vec!["root".into()];
    assert_eq!(c.invoke_cycle(), Some(vec!["back".to_string(), "back".to_string()]));
    c.states[a].initial = vec!["A".into()];
    c.states[a1].initial = vec!["A2".into()];
    c.states[a2].initial = vec!["A1".into()];
    c.states[a1].children = vec![a2];
    c.states[a2].children = vec![a1];
    assert_eq!(c.invoke_cycle(), None);
    c.states[root].parent = Some(a);
    c.states[b].parent = Some(999);
    c.states[b].children = vec![999, b];
    c.by_name.insert("ghost".into(), 999);
    c.states[b].transitions[0].targets = vec!["ghost".into(), "A1".into()];
    assert_eq!(c.ancestors(a1).len(), c.states.len());
    assert_eq!(c.ancestors(999), [999]);
    assert_eq!(c.invokes().keys().copied().collect::<Vec<_>>(), ["back", "to_b"]);
    if let Some(cycle) = c.invoke_cycle() {
        assert!(cycle.len() >= 2 && cycle.first() == cycle.last(), "{cycle:?}");
    }
}

fn fragment(j: serde_json::Value) -> Result<serde_json::Value, String> {
    let p = patch::parse(&j, &["shop"])?;
    let mut replaced = patch::Replaced::new();
    let new = p.apply(&chart(), "shop", &mut replaced)?;
    let c = Chart::read(&new)?;
    known(&Chart::read(&chart())?).patch(&p, &c, &["shop"])?;
    Ok(new)
}

#[test]
fn a_fragment_adds_a_screen_with_a_way_back() {
    let ok = json!({"format": 1,
        "states": [{"parent": "root", "state": {"name": "shop:Shop", "onEnter": [["loadView", ["shop:shop"]]],
            "onExit": [["unloadView", ["shop:shop"]]], "transitions": [{"event": "shop:back", "targets": ["A"]}]}}],
        "transitions": [{"state": "A", "transition": {"event": "shop:open", "targets": ["shop:Shop"]}}],
        "onEnter": [{"state": "A", "actions": [["loadView", ["shop:button"]]]}],
        "onExit": [{"state": "A", "actions": [["unloadView", ["shop:button"]]]}]});
    let new = fragment(ok.clone()).unwrap();
    let c = Chart::read(&new).unwrap();
    assert_eq!(check::own_events(&c, "shop").into_iter().collect::<Vec<_>>(), ["shop:back", "shop:open"]);
    assert_eq!(c.state("A").unwrap().on_enter.len(), 2);
    let mut bad = ok.clone();
    bad["transitions"][0]["transition"]["targets"] = json!(["shop:Nowhere"]);
    assert!(fragment(bad).unwrap_err().contains("no state"));
    let mut bad = ok.clone();
    bad["states"][0]["state"]["transitions"] = json!([]);
    assert!(fragment(bad).unwrap_err().contains("no way back"));
    let mut bad = ok.clone();
    bad["states"][0]["state"]["name"] = json!("other:Shop");
    assert!(fragment(bad).is_err());
    let mut bad = ok.clone();
    bad["transitions"][0]["transition"]["event"] = json!("go_b");
    assert!(fragment(bad).unwrap_err().contains("own events"));
    let mut bad = ok.clone();
    bad["onEnter"][0]["actions"] = json!([["format_disc", []]]);
    assert!(fragment(bad).unwrap_err().contains("no such action"));
    let mut bad = ok;
    bad["onEnter"][0]["actions"] = json!([["loadView", ["shop:missing"]]]);
    assert!(fragment(bad).unwrap_err().contains("no view model"));
}

#[test]
fn a_fragment_replaces_a_transition_once_and_closes_no_cycle() {
    let take_out = json!({"format": 1, "replace": [{"state": "B", "event": "pop", "actions": [["loadView", ["a"]]]}]});
    let new = fragment(take_out.clone()).unwrap();
    assert_eq!(Chart::read(&new).unwrap().state("B").unwrap().transitions[1].actions[0].name, "loadView");
    let p = patch::parse(&take_out, &["other"]).unwrap();
    let mut replaced = patch::Replaced::new();
    replaced.insert(("B".into(), "pop".into()), "shop".into());
    assert!(p.apply(&chart(), "other", &mut replaced).unwrap_err().contains("replaced by shop"));
    let stuck = json!({"format": 1, "replace": [{"state": "B", "event": "go_a", "targets": []}]});
    assert!(fragment(stuck).unwrap_err().contains("way out"));
    let cycle = json!({"format": 1,
        "transitions": [{"state": "A", "transition": {"event": "shop:x", "targets": [], "actions": [["invoke", ["shop:y"]]]}},
                        {"state": "A", "transition": {"event": "shop:y", "targets": [], "actions": [["invoke", ["shop:x"]]]}}]});
    assert!(fragment(cycle).unwrap_err().contains("cycle"));
    let menu = |first: serde_json::Value, second: serde_json::Value| {
        json!({"format": 1,
            "states": [{"parent": "root", "state": {"name": "shop:Menu", "transitions": [
                {"event": "shop:back", "targets": ["A"]}, {"event": "shop:again", "targets": ["shop:Menu"]}],
                "states": [{"name": "shop:First", "onEnter": first}, {"name": "shop:Second", "onEnter": second}]}}],
            "transitions": [{"state": "A", "transition": {"event": "shop:open", "targets": ["shop:Menu"]}}]})
    };
    let again = json!([["invoke", ["shop:again"]]]);
    assert!(fragment(menu(again.clone(), json!([]))).unwrap_err().contains("shop:again → shop:again"));
    assert!(fragment(menu(json!([]), again.clone())).is_ok());
    let up = json!({"format": 1,
        "states": [{"parent": "root", "state": {"name": "shop:Menu", "initial": {"targets": ["shop:First"]},
            "onExit": again, "transitions": [{"event": "shop:back", "targets": ["A"]}],
            "states": [{"name": "shop:First", "transitions": [{"event": "shop:again", "targets": ["shop:Menu"]}]}]}}],
        "transitions": [{"state": "A", "transition": {"event": "shop:open", "targets": ["shop:Menu"]}}]});
    assert!(fragment(up).unwrap_err().contains("shop:again → shop:again"));
    let regions = json!({"format": 1,
        "states": [{"parent": "root", "state": {"name": "shop:Menu", "initial": {"targets": ["shop:P"]},
            "transitions": [{"event": "shop:back", "targets": ["A"]}, {"event": "shop:z", "targets": ["shop:X"]}],
            "states": [{"name": "shop:P", "type": "parallel", "states": [
                {"name": "shop:R1", "states": [{"name": "shop:X"}]},
                {"name": "shop:R2", "onEnter": [["invoke", ["shop:z"]]]}]}]}}],
        "transitions": [{"state": "A", "transition": {"event": "shop:open", "targets": ["shop:Menu"]}}]});
    assert!(fragment(regions).unwrap_err().contains("shop:z → shop:z"));
    let mut deep = json!({"name": "shop:S0", "transitions": [{"event": "shop:b", "targets": ["A"]}]});
    for i in 1..30 {
        deep = json!({"name": format!("shop:S{i}"), "initial": {"targets": [format!("shop:S{}", i - 1)]},
            "states": [deep], "transitions": [{"event": "shop:b", "targets": ["A"]}]});
    }
    assert!(
        fragment(json!({"format": 1, "states": [{"parent": "root", "state": deep}]})).unwrap_err().contains("deeper")
    );
    assert!(fragment(json!({"format": 2})).is_err());
    assert!(fragment(json!({"format": 1, "states": "x"})).is_err());
}

#[test]
fn overrides_name_only_what_exists() {
    let base = files::definition(&json!({"actions": [{"viewname": "go", "actionname": "A_Go", "argumenttype": "int"}],
        "data": [{"viewname": "x", "type": "object", "dpname": "dp_x"}],
        "databindings": [{"viewname": "b", "bindingname": "B"}]}))
    .unwrap();
    let base = Provided::of(&base);
    let renamed =
        files::definition(&json!({"actions": [{"viewname": "start", "actionname": "A_Go", "argumenttype": "int"}],
        "data": []}))
        .unwrap();
    assert!(check::definition(&renamed, &base).is_ok());
    let unknown = files::definition(&json!({"data": [{"viewname": "y", "type": "object", "dpname": "dp_y"}]})).unwrap();
    assert!(check::definition(&unknown, &base).unwrap_err().contains("dp_y"));
    let retyped = files::definition(&json!({"actions": [{"viewname": "go", "actionname": "A_Go"}]})).unwrap();
    assert!(check::definition(&retyped, &base).unwrap_err().contains("its argument is int, not none"));
    let both = files::definition(&json!({"actions": [{"viewname": "go", "actionname": "A_Go", "argumenttype": "float"}],
        "data": [{"viewname": "x", "type": "object", "dpname": "dp_x", "actions": [{"viewname": "y", "actionname": "A_Go"}]}]}))
    .unwrap();
    let both = Provided::of(&both);
    assert!(check::definition(&retyped, &both).is_ok());
    let mut k = Known::default();
    k.views.insert("equipment".into());
    k.providers.insert("equipment".into(), base);
    let vm = |p: &str| files::view_model(&json!({"view": "equipment", "dataproviders": [p]})).unwrap();
    assert!(k.view_model(&vm("equipment"), &[], true).is_ok());
    assert!(k.view_model(&vm("nosuchprovider"), &[], true).unwrap_err().contains("does not exist"));
    assert!(k.view_model(&vm("other:p"), &["shop"], false).unwrap_err().contains("package other"));
    let pop = files::popup(&json!({"title": "T", "buttons": [{"label": "L", "event": "go_b"}]})).unwrap();
    assert!(check::popup(&pop, &["shop"], Some(&["go_b".to_string()])).is_ok());
    assert!(check::popup(&pop, &["shop"], None).is_err());
}

#[test]
fn a_packages_fragment_stays_at_64_changes_and_the_ports_overlay_at_its_own_cap() {
    assert_eq!((caps::PATCH_CHANGES, caps::PORT_OVERLAY_ADDITIONS), (64, 128));
    let own = |i: usize| json!({"state": "A", "transition": {"event": format!("shop:e{i}"), "targets": []}});
    let package = |n: usize| json!({"format": 1, "transitions": (0..n).map(own).collect::<Vec<_>>()});
    assert_eq!(patch::parse(&package(caps::PATCH_CHANGES), &["shop"]).unwrap().transitions.len(), 64);
    assert!(patch::parse(&package(caps::PATCH_CHANGES + 1), &["shop"]).unwrap_err().contains("(at most 64)"));
    let state = |i: usize| {
        json!({"parent": "root", "state": {"name": format!("shop:S{i}"),
        "transitions": [{"event": "shop:back", "targets": ["A"]}]}})
    };
    let split = json!({"format": 1, "states": (0..32).map(state).collect::<Vec<_>>(),
        "transitions": (0..33).map(own).collect::<Vec<_>>()});
    assert!(patch::parse(&split, &["shop"]).unwrap_err().contains("65 changes (at most 64)"));

    let port_transition = |i: usize| json!({"state": "A", "transition": {"event": format!("e{i}"), "targets": []}});
    let port_state = |i: usize| json!({"parent": "root", "state": {"name": format!("S{i}")}});
    let overlay = |states: usize, transitions: usize| {
        json!({"format": 1, "states": (0..states).map(port_state).collect::<Vec<_>>(),
            "transitions": (0..transitions).map(port_transition).collect::<Vec<_>>()})
    };
    let p = patch::port(&overlay(14, caps::PATCH_CHANGES)).unwrap();
    assert_eq!((p.states.len(), p.transitions.len()), (14, 64));
    assert_eq!(patch::port(&overlay(0, caps::PORT_OVERLAY_ADDITIONS)).unwrap().transitions.len(), 128);
    assert_eq!(patch::port(&overlay(64, 64)).unwrap().states.len(), 64);
    let long = patch::port(&overlay(0, caps::PORT_OVERLAY_ADDITIONS + 1)).unwrap_err();
    assert!(long.contains("129 entries in `transitions` (at most 128)"), "{long}");
    let together = patch::port(&overlay(64, 65)).unwrap_err();
    assert!(together.contains("more than 128 additions"), "{together}");
}

mod plan {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use serde_json::{Value, json};

    use super::super::files;
    use super::super::nav::Chart;
    use super::super::plan::{Base, Offer, Plan};
    use crate::id::ContentId;
    use crate::registry::Layer;

    fn base() -> Base {
        let mut b = Base { nav: super::chart(), ..Base::default() };
        b.view_models.insert("a".into(), files::view_model(&json!({"view": "a", "dataproviders": ["pa"]})).unwrap());
        b.definitions.insert(
            "pa".into(),
            files::definition(&json!({"actions": [{"viewname": "go", "actionname": "A_Go"}],
                "data": [{"viewname": "x", "type": "object", "dpname": "dp_x"}]}))
            .unwrap(),
        );
        b.popups.insert(
            "p".into(),
            files::popup(&json!({"title": "T", "buttons": [{"label": "Y", "event": "p_yes"}]})).unwrap(),
        );
        b
    }

    fn layout(ns: &str, name: &str, inputs: Value) -> Value {
        let sym = format!("Mod_{ns}_{name}");
        json!({"format": 1, "view": format!("{ns}:{name}"), "layer": "popup", "stage": [1280, 720], "frame_rate": 30,
            "imports": [], "symbols": [{"name": sym, "export": true, "children": [
                {"instance": "mcBack", "rect": {"width": 100, "height": 50, "color": "#102030c0"}}]}],
            "view_symbol": {"symbol": sym}, "logic": {"data": [], "inputs": inputs}})
    }

    fn shop(ns: &str) -> Vec<(String, Value)> {
        let e = |n: &str| format!("{ns}:{n}");
        vec![
            (format!("{ns}:ui/views/button"), layout(ns, "button", json!([{"key": "ADVANCE", "event": e("open")}]))),
            (format!("{ns}:ui/views/shop"), layout(ns, "shop", json!([{"key": "BACK", "event": e("back")}]))),
            (format!("{ns}:ui/viewmodels/button"), json!({"view": e("button"), "dataproviders": []})),
            (format!("{ns}:ui/viewmodels/shop"), json!({"view": e("shop"), "dataproviders": ["pa"]})),
            (
                format!("{ns}:ui/nav/shop"),
                json!({"format": 1,
                "states": [{"parent": "root", "state": {"name": e("Shop"),
                    "onEnter": [["loadView", [e("shop")]]], "onExit": [["unloadView", [e("shop")]]],
                    "transitions": [{"event": e("back"), "targets": ["A"]}]}}],
                "transitions": [{"state": "A", "transition": {"event": e("open"), "targets": [e("Shop")]}}],
                "onEnter": [{"state": "A", "actions": [["loadView", [e("button")]]]}],
                "onExit": [{"state": "A", "actions": [["unloadView", [e("button")]]]}]}),
            ),
        ]
    }

    type PackageFiles<'a> = (&'a str, i32, Vec<(String, Value)>);

    fn offers(files: &[PackageFiles<'_>]) -> BTreeMap<ContentId, Vec<Offer>> {
        let mut out: BTreeMap<ContentId, Vec<Offer>> = BTreeMap::new();
        for (source, priority, list) in files {
            for (id, v) in list {
                let bytes: Arc<[u8]> = Arc::from(serde_json::to_vec(v).unwrap());
                let o = Offer { source: source.to_string(), layer: Layer::ClientMods, priority: *priority, bytes };
                out.entry(ContentId::parse(id).unwrap()).or_default().push(o);
            }
        }
        for list in out.values_mut() {
            list.sort_by_key(|o| std::cmp::Reverse(o.priority));
        }
        out
    }

    #[test]
    fn two_packages_each_add_a_button_and_both_apply() {
        let p = Plan::build(&base(), &offers(&[("shop", 0, shop("shop")), ("other", 0, shop("other"))]));
        assert_eq!(p.refused, vec![], "{:?}", p.refused.iter().map(|r| r.line()).collect::<Vec<_>>());
        assert_eq!((p.views.len(), p.view_models.len(), p.fragments.len()), (4, 4, 2));
        let c = Chart::read(p.nav.as_ref().unwrap()).unwrap();
        let a = c.state("A").unwrap();
        let opens: Vec<&str> = a.transitions.iter().map(|t| t.event.as_str()).collect();
        assert_eq!(opens, ["go_b", "other:open", "shop:open"]);
        assert_eq!(a.on_enter.len(), 3);
        assert_eq!(p.events["shop"].iter().collect::<Vec<_>>(), ["shop:back", "shop:open"]);
    }

    #[test]
    fn a_broken_file_falls_back_and_says_why() {
        let mut bad = shop("shop");
        bad[3].1 = json!({"view": "shop:shop", "dataproviders": ["nosuch"]});
        let p = Plan::build(&base(), &offers(&[("shop", 0, bad), ("other", 0, shop("other"))]));
        let lines: Vec<String> = p.refused.iter().map(|r| r.line()).collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("shop:ui/viewmodels/shop from shop (") && lines[0].contains("nosuch does not exist"));
        assert!(lines[1].contains("shop:ui/nav/shop") && lines[1].contains("no view model shop:shop"));
        assert_eq!(p.fragments.len(), 1);
        let pop = |e: &str| {
            vec![("ssx:ui/popups/p".to_string(), json!({"title": "T", "buttons": [{"label": "Y", "event": e}]}))]
        };
        let p = Plan::build(&base(), &offers(&[("hi", 1, pop("go_b")), ("lo", 0, pop("lo:yes"))]));
        assert_eq!(p.refused[0].line().split("; ").last(), Some("lo is used instead"));
        assert_eq!((p.popups.len(), p.popups[0].source.as_str()), (1, "lo"));
        let p = Plan::build(&base(), &offers(&[("hi", 1, pop("go_b"))]));
        assert!(p.refused[0].line().ends_with("the disc's file is used instead"));
        let mut o = offers(&[("srv", 0, pop("srv:yes"))]);
        o.values_mut().for_each(|l| l[0].layer = Layer::Server);
        assert!(Plan::build(&base(), &o).refused[0].why.contains("a server's front-end flow"));
    }

    #[test]
    fn overrides_reach_only_what_the_disc_has() {
        let o = offers(&[(
            "m",
            0,
            vec![
                ("ssx:ui/viewmodels/nosuch".into(), json!({"view": "a", "dataproviders": []})),
                (
                    "ssx:ui/viewmodels/datadefinitions/pa".into(),
                    json!({"data": [{"viewname": "y", "type": "object", "dpname": "dp_x"}]}),
                ),
                (
                    "m:ui/viewmodels/datadefinitions/own".into(),
                    json!({"data": [{"viewname": "y", "type": "object", "dpname": "dp_y"}]}),
                ),
                ("ssx:ui/viewmodels/a".into(), json!({"view": "a", "dataproviders": ["pa"]})),
            ],
        )]);
        let p = Plan::build(&base(), &o);
        let why: Vec<&str> = p.refused.iter().map(|r| r.why.as_str()).collect();
        assert_eq!(why.len(), 2, "{why:?}");
        assert!(
            why.iter().any(|w| w.contains("names its movies' names `m:<name>`"))
                && why.iter().any(|w| w.contains("has no view model nosuch"))
        );
        assert_eq!((p.definitions.len(), p.view_models.len()), (1, 1));
        assert!(p.nav.is_none(), "no fragment: the nav as it is");
    }

    #[test]
    fn a_file_alone_is_read_as_the_plan_reads_it() {
        use super::super::plan::read_alone;
        let id = |s: &str| ContentId::parse(s).unwrap();
        let bytes = |v: Value| serde_json::to_vec(&v).unwrap();
        for (i, v) in shop("shop") {
            assert_eq!(read_alone(&id(&i), &bytes(v), "shop"), Ok(()), "{i}");
        }
        let own = json!({"actions": [{"viewname": "m:go", "actionname": "m:go"}]});
        assert_eq!(read_alone(&id("m:ui/viewmodels/datadefinitions/own"), &bytes(own.clone()), "m"), Ok(()));
        let theirs = read_alone(&id("o:ui/viewmodels/datadefinitions/own"), &bytes(own), "m").unwrap_err();
        assert!(theirs.contains("cannot replace"), "{theirs}");
        let bare = json!({"actions": [{"viewname": "go", "actionname": "m:go"}]});
        let own_dd = read_alone(&id("m:ui/viewmodels/datadefinitions/own"), &bytes(bare), "m");
        assert!(own_dd.unwrap_err().contains("`m:<name>`"));
        let pop = json!({"title": "T", "buttons": [{"label": "Y", "event": "other:yes"}]});
        let theirs = read_alone(&id("m:ui/popups/p"), &bytes(pop), "m").unwrap_err();
        assert!(theirs.contains("raises other:yes"), "{theirs}");
        let comma = b"{\"title\": \"T\", \"buttons\": [{\"label\": \"Y\", \"event\": \"p_yes\"},]}";
        assert!(read_alone(&id("ssx:ui/popups/p"), comma, "m").is_err());
        let deep = format!("{{\"format\": 1, \"states\": {}{}}}", "[".repeat(200), "]".repeat(200));
        assert!(read_alone(&id("m:ui/nav/x"), deep.as_bytes(), "m").unwrap_err().contains("nest"));
        let other_event = json!({"format": 1, "transitions": [{"state": "A",
            "transition": {"event": "other:go", "targets": []}}]});
        assert!(read_alone(&id("m:ui/nav/x"), &bytes(other_event), "m").is_err());
        assert!(read_alone(&id("m:ui/views/v"), b"FWS\x08", "m").unwrap_err().contains("a movie"));
    }

    #[test]
    fn a_whole_chart_keeps_the_ways_out_the_chart_before_has() {
        let mut b = base();
        let overlay = json!({"format": 1, "states": [{"parent": "root", "state": {"name": "Notice",
            "transitions": [{"event": "notice_close", "targets": []}]}}], "transitions": []});
        b.overlays.push(super::super::patch::port(&overlay).unwrap());
        let same = vec![("ssx:ui/ssxgame".to_string(), super::chart())];
        let p = Plan::build(&b, &offers(&[("whole", 0, same)]));
        assert_eq!(p.refused, vec![], "{:?}", p.refused.iter().map(|r| r.line()).collect::<Vec<_>>());
        assert!(p.whole_nav.is_some() && Chart::read(p.nav.as_ref().unwrap()).unwrap().state("Notice").is_some());
        let mut cut = super::chart();
        cut["states"][1]["transitions"] = json!([]);
        let p = Plan::build(&b, &offers(&[("whole", 0, vec![("ssx:ui/ssxgame".to_string(), cut)])]));
        assert!(p.whole_nav.is_none() && p.refused[0].why.contains("the state B has no way out"), "{:?}", p.refused);
    }

    fn store(ns: &str) -> Value {
        let n = |x: &str| format!("{ns}:{x}");
        json!({"actions": [{"viewname": n("buy"), "actionname": n("buy"), "argumenttype": "int"}],
            "data": [{"viewname": n("items"), "type": "array", "dpname": "items",
                "actions": [{"viewname": n("pick"), "actionname": n("pick")}]},
                {"viewname": n("title"), "type": "string", "dpname": "title", "deps": ["items"]}]})
    }

    fn lines(p: &Plan) -> Vec<String> {
        p.refused.iter().map(|r| r.line()).collect()
    }

    #[test]
    fn a_package_provider_binds_its_own_view_models_only() {
        let dd = |ns: &str| (format!("{ns}:ui/viewmodels/datadefinitions/store"), store(ns));
        let vm = |id: &str, providers: Value| (id.to_string(), json!({"view": "a", "dataproviders": providers}));
        let o = offers(&[
            ("shop", 0, vec![dd("shop"), vm("shop:ui/viewmodels/shop", json!(["pa", "shop:store"]))]),
            ("other", 0, vec![vm("other:ui/viewmodels/v", json!(["shop:store"]))]),
            ("m", 0, vec![dd("m"), vm("ssx:ui/viewmodels/a", json!(["pa", "m:store"]))]),
        ]);
        let p = Plan::build(&base(), &o);
        let l = lines(&p);
        assert_eq!(l.len(), 2, "{l:?}");
        assert!(l.iter().any(|x| x.contains("other:ui/viewmodels/v") && x.contains("is the package shop's")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("ssx:ui/viewmodels/a") && x.contains("m:store is a package's")), "{l:?}");
        let names: Vec<&str> = p.definitions.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["m:store", "shop:store"]);
        assert_eq!(p.view_models.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["shop:shop"]);
        let o = offers(&[("hi", 5, vec![dd("shop")]), ("shop", 0, vec![dd("shop")])]);
        let p = Plan::build(&base(), &o);
        assert!(lines(&p)[0].contains("hi cannot replace") && lines(&p)[0].ends_with("shop is used instead"));
        assert_eq!((p.definitions.len(), p.definitions[0].source.as_str()), (1, "shop"));
        let many: Vec<(String, Value)> =
            (0..17).map(|i| (format!("m:ui/viewmodels/datadefinitions/p{i:02}"), store("m"))).collect();
        let p = Plan::build(&base(), &offers(&[("m", 0, many)]));
        assert_eq!((p.definitions.len(), p.refused.len()), (16, 1));
        assert!(p.refused[0].why.contains("16 at most") && p.refused[0].id.as_str().ends_with("p16"));
        let mut bound = store("m");
        bound["databindings"] = json!([{"viewname": "m:b", "bindingname": "b"}]);
        let p = Plan::build(&base(), &offers(&[("m", 0, vec![("m:ui/viewmodels/datadefinitions/s".into(), bound)])]));
        assert!(p.refused[0].why.contains("a binding is one of the game's components"), "{:?}", lines(&p));
    }

    #[test]
    fn a_fragment_runs_its_own_providers_actions() {
        let frag = |action: &str| {
            json!({"format": 1, "transitions": [{"state": "A", "transition": {"event": "m:buy_it", "targets": [],
                "actions": [[action, ["3"]]]}}]})
        };
        let files = |action: &str| {
            vec![
                ("m:ui/viewmodels/datadefinitions/store".to_string(), store("m")),
                ("m:ui/nav/buy".to_string(), frag(action)),
            ]
        };
        for (action, why) in [
            ("m:buy", None),
            ("m:pick", None),
            ("m:sell", Some("no data definition of the package declares this action")),
            ("o:buy", Some("the package o's")),
        ] {
            let p = Plan::build(&base(), &offers(&[("m", 0, files(action))]));
            match why {
                None => assert!(p.refused.is_empty() && p.fragments.len() == 1, "{action}: {:?}", lines(&p)),
                Some(w) => assert!(p.refused[0].why.contains(w), "{action}: {:?}", lines(&p)),
            }
        }
    }

    #[test]
    fn hide_files_join_strongest_first_and_keep_the_way_back() {
        let hide = |ns: &str, menu: &str, names: Value| (format!("{ns}:ui/menus/{menu}"), json!({"hide": names}));
        let o = offers(&[
            ("a", 2, vec![hide("a", "main", json!(["global_events", "ridernet"]))]),
            ("b", 1, vec![hide("b", "main", json!(["global_events", "world_tour"]))]),
            ("c", 0, vec![hide("c", "main", json!(["explore", "global_events", "nosuch"]))]),
            ("d", 0, vec![hide("d", "pause", json!(["quit"]))]),
            ("e", 0, vec![hide("e", "nomenu", json!([]))]),
        ]);
        let p = Plan::build(&base(), &o);
        let l = lines(&p);
        assert_eq!(l.len(), 4, "{l:?}");
        assert!(l.iter().any(|x| x.contains("b:ui/menus/main") && x.contains("with the entries a hides")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("c:ui/menus/main") && x.contains("1:36: \"nosuch\" is no entry")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("d:ui/menus/pause") && x.contains("quit is the menu pause's way back")));
        assert!(l.iter().any(|x| x.contains("e:ui/menus/nomenu") && x.contains("no menu \"nomenu\"")), "{l:?}");
        assert_eq!(
            super::super::menus::notices(&p.menus),
            ["content: the menu main: explore hidden by c; global_events by a, c; ridernet by a"]
        );
        assert_eq!(p.menu_files.iter().map(|t| t.source.as_str()).collect::<Vec<_>>(), ["a", "c"]);
    }
}

mod scripted {
    use super::super::files;
    use super::super::menus::{self, MENUS};
    use super::super::script::{Top, accepts, check};
    use crate::id::ContentId;
    use serde_json::json;

    #[test]
    fn data_objects_take_the_values_of_their_type() {
        assert!(accepts("bool", Top::Bool).is_ok() && accepts("bool", Top::Number(1.0)).is_err());
        assert!(accepts("int", Top::Number(-2147483648.0)).is_ok());
        assert!(accepts("int", Top::Number(2147483648.0)).unwrap_err().contains("within 32 bits"));
        assert!(accepts("int", Top::Number(1.5)).is_err() && accepts("number", Top::Number(1.5)).is_ok());
        assert!(accepts("number", Top::Number(f64::INFINITY)).unwrap_err().contains("not finite"));
        assert!(accepts("string", Top::String).is_ok() && accepts("string", Top::Nil).unwrap_err().contains("nil"));
        assert!(accepts("array", Top::List(3)).is_ok() && accepts("array", Top::Map).is_err());
        assert!(accepts("object", Top::Map).is_ok() && accepts("object", Top::List(0)).is_ok());
        assert!(accepts("object", Top::List(2)).unwrap_err().contains("a list"));
    }

    #[test]
    fn a_script_providers_names_are_its_own() {
        let d = |j| files::definition(&j).unwrap();
        let ok = d(json!({"data": [{"viewname": "m:a", "type": "int", "dpname": "a"},
            {"viewname": "m:b", "type": "int", "dpname": "m:b", "deps": ["a"]}]}));
        assert_eq!(check(&ok, "m"), Ok(()));
        let theirs = d(json!({"data": [{"viewname": "o:a", "type": "int", "dpname": "a"}]}));
        assert!(check(&theirs, "m").unwrap_err().contains("the package o's"));
        let dp = d(json!({"data": [{"viewname": "m:a", "type": "int", "dpname": "o:a"}]}));
        assert!(check(&dp, "m").unwrap_err().contains("another package's"));
        let dep = d(json!({"data": [{"viewname": "m:a", "type": "int", "dpname": "a", "deps": ["dp_x"]}]}));
        assert!(check(&dep, "m").unwrap_err().contains("no data object of the provider"));
        let action = d(json!({"actions": [{"viewname": "m:a", "actionname": "A_GamePause"}]}));
        assert!(check(&action, "m").unwrap_err().contains("the actionname A_GamePause"));
    }

    #[test]
    fn a_hide_file_names_entries_where_they_are() {
        let id = |s: &str| ContentId::parse(s).unwrap();
        let h = menus::read(&id("m:ui/menus/main"), b"{\n  \"hide\": [\"ridernet\",\n    \"nope\"]\n}", "m").unwrap();
        assert_eq!(h.entries.iter().copied().collect::<Vec<_>>(), ["ridernet"]);
        assert_eq!(h.unknown.len(), 1);
        assert_eq!((h.unknown[0].0.line, h.unknown[0].0.col), (3, 5));
        let refused = |text: &str| menus::read(&id("m:ui/menus/main"), text.as_bytes(), "m").unwrap_err().line();
        assert!(refused(r#"{"hide": ["world_tour", "ridernet"]}"#).starts_with("1:10: every one of world_tour"));
        assert!(refused(r#"{"hide": ["ridernet", "ridernet"]}"#).contains("given twice"));
        assert!(refused(r#"{"hide": [1]}"#).contains("a string"));
        assert!(refused(r#"{"show": []}"#).starts_with("1:2: an unknown member `show`"));
        assert!(refused(r#"{"hide": [}"#).starts_with("1:"));
        let theirs = menus::read(&id("o:ui/menus/main"), b"{\"hide\": []}", "m").unwrap_err();
        assert!(theirs.why.contains("cannot replace"));
        for m in MENUS {
            let all = m.entries.iter().copied().collect();
            assert!(menus::check_set(m, &all).is_err(), "{}", m.name);
            assert!(
                m.keep_one_of.iter().all(|e| m.entries.contains(e)) && m.back.is_none_or(|b| m.entries.contains(&b))
            );
        }
    }
}
