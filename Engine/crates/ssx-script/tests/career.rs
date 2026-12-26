use std::time::Duration;

use ssx_content::manifest::{Declarations, Files, Scripts};
use ssx_content::rules::{RuleSwitches, SessionRules};
use ssx_script::Limits;
use ssx_script::host::game::GameFrame;
use ssx_script::host::game::career::{CareerDone, CareerOp, PER_SECOND};
use ssx_script::host::game::state::ShellView;
use ssx_script::host::package::PackageScripts;
use ssx_script::host::{HostConfig, ScriptHost, Side};

fn package(name: &str, career: bool, rules: bool, src: &str) -> PackageScripts {
    let scripts = Scripts { client: vec!["client/**/*.luau".into()], server: vec![], shared: vec![] };
    let files = [("client/main.luau".to_string(), src.to_string())];
    let limits = HostConfig::new(Side::Client).limits;
    let mut p = PackageScripts::from_memory(
        name,
        Side::Client,
        &scripts,
        &Files::default(),
        toml::Table::new(),
        &files,
        &limits,
    )
    .unwrap();
    p.api = 2;
    p.grants = Declarations { career, rules, ..Declarations::NONE };
    p
}

fn host() -> ScriptHost {
    let mut c = HostConfig::new(Side::Client);
    let b = &mut c.limits.budgets;
    (b.call, b.call_backstop) = (Limits::MAX_CHECKPOINTS, Duration::from_secs(2));
    (b.chain, b.chain_backstop) = (u64::MAX, Duration::from_secs(4));
    (b.tick, b.tick_checkpoints, b.tick_backstop) = (Duration::from_secs(4), u64::MAX, Duration::from_secs(4));
    c.limits.game.frame_bound = Duration::from_secs(4);
    ScriptHost::new(c).unwrap()
}

fn out(h: &ScriptHost, name: &str) -> Vec<String> {
    h.take_output(name).map(|o| o.lines).unwrap_or_default()
}

fn at(t: u64, state: &'static str, session: bool) -> GameFrame {
    let shell = ShellView { state, session, ..ShellView::default() };
    GameFrame { now: Duration::from_millis(t * 16), shell, ..GameFrame::default() }
}

#[test]
fn writes_and_switches_are_absent_without_their_declarations() {
    let h = host();
    let probe = "print(type(career.getProfile), type(career.setCredits), type(career.sell), type(rules))";
    for (name, c, r, want) in [
        ("none", false, false, "function\tnil\tnil\tnil"),
        ("career", true, false, "function\tfunction\tfunction\tnil"),
        ("rules", false, true, "function\tnil\tnil\ttable"),
    ] {
        h.start(package(name, c, r, probe)).unwrap();
        assert_eq!(out(&h, name), [want], "{name}");
    }
}

#[test]
fn a_write_is_ordered_in_the_menus_and_its_outcome_raised_to_its_package() {
    let h = host();
    let src = "print(career.setCredits(5)) \
               addEventHandler('onClientStateChange', root, function(new) print(new, career.setCredits(1000000)) end) \
               addEventHandler('onClientCareerResult', root, function(id, ok, v, why) print('result', id, ok, v, why) end)";
    h.start(package("cheat", true, false, src)).unwrap();
    h.start(package("other", true, false, src)).unwrap();
    for name in ["cheat", "other"] {
        assert_eq!(out(&h, name), ["nil\tthe profile is changed only in the menus (the game is in boot)"]);
    }
    h.frame(at(1, "boot", false)).unwrap();
    let r = h.frame(at(2, "menu", false)).unwrap();
    assert_eq!(out(&h, "cheat"), ["menu\t1\tnil"]);
    assert_eq!(out(&h, "other"), ["menu\t2\tnil"]);
    let w = &r.orders.career.writes;
    assert_eq!((w.len(), w[0].package.as_str(), w[0].id, &w[0].op), (2, "cheat", 1, &CareerOp::SetCredits(1_000_000)));
    let mut f = at(3, "menu", false);
    f.career = vec![
        CareerDone { package: "cheat".into(), id: 1, ok: true, value: Some(1_000_000), reason: None },
        CareerDone { package: "other".into(), id: 2, ok: false, value: None, reason: Some("not in the menus".into()) },
    ];
    h.frame(f).unwrap();
    assert_eq!(out(&h, "cheat"), ["result\t1\ttrue\t1000000\tnil"]);
    assert_eq!(out(&h, "other"), ["result\t2\tfalse\tnil\tnot in the menus"]);
    let r = h.frame(at(4, "ride", true)).unwrap();
    assert_eq!(out(&h, "cheat"), ["ride\tnil\tthe profile is not changed in a network session"]);
    assert!(r.orders.career.writes.is_empty());
}

#[test]
fn hostile_writes_are_refused() {
    let h = host();
    let src = "addEventHandler('onClientStateChange', root, function() \
                 print(pcall(career.setCredits, -1)) print(pcall(career.setCredits, 2^54)) \
                 print(pcall(career.setRiderLevel, nil, 16)) print(pcall(career.grantItem, 'not an id')) \
                 print(career.grantItem('ssx:track/alps0101')) print(pcall(career.equip, 'ssx:gear/x', 99)) \
                 for i = 1, 30 do local id, why = career.addCredits(1) if id == nil then print(i, why) break end end \
               end)";
    h.start(package("bad", true, false, src)).unwrap();
    h.frame(at(1, "boot", false)).unwrap();
    let r = h.frame(at(2, "main_menu", false)).unwrap();
    let lines = out(&h, "bad");
    for l in &lines[..4] {
        assert!(l.starts_with("false\t"), "{l}");
    }
    assert_eq!(lines[4], "nil\tssx:track/alps0101 is not a rider, gear or board id");
    assert!(lines[5].starts_with("false\t"), "slot 99 raises: {}", lines[5]);
    assert_eq!(lines[6], format!("{}\tat most {PER_SECOND} profile writes a second per package", PER_SECOND + 1));
    assert_eq!(r.orders.career.writes.len(), PER_SECOND);
}

#[test]
fn switches_are_set_with_their_package_and_set_back_when_it_stops() {
    let h = host();
    let src = "print(rules.set('gear.neverWears', true)) print(rules.set('store.rarityFloor', 3)) \
               print(rules.set('store.rarityFloor', 9)) print(rules.set('mods.kept', 'yes')) \
               print(pcall(rules.set, 'gear.unlimited', true)) \
               print(rules.get('gear.neverWears'), rules.get('store.rarityFloor'), rules.get('mods.kept'))";
    h.start(package("cheat", false, true, src)).unwrap();
    let lines = out(&h, "cheat");
    assert_eq!(
        lines[..4],
        ["true\tnil", "true\tnil", "false\trarity 9 is outside 0 to 4", "false\tmods.kept takes true or false"]
    );
    assert!(lines[4].starts_with("false"), "{}", lines[4]);
    assert_eq!(lines[5], "true\t3\tfalse");
    let r = h.frame(at(1, "menu", false)).unwrap();
    let rules = r.orders.career.rules.expect("the switches handed over");
    let want = RuleSwitches { gear_never_wears: true, store_rarity_floor: 3, ..RuleSwitches::OFF };
    assert_eq!((rules.switches, rules.by("gear.neverWears")), (want, Some("cheat")));
    assert!(h.frame(at(2, "menu", false)).unwrap().orders.career.rules.is_none(), "handed over once per change");
    h.stop("cheat", "test");
    let r = h.frame(at(3, "menu", false)).unwrap();
    assert_eq!(r.orders.career.rules, Some(SessionRules::OFF));
}

#[test]
fn the_rewind_switches_take_their_ranges() {
    let h = host();
    let src = "print(rules.set('rewinds.history', 600)) print(rules.set('rewinds.heldSpeed', 2.5)) \
               print(rules.set('rewinds.history', 20.5)) print(rules.set('rewinds.history', 601)) \
               print(rules.set('rewinds.heldSpeed', 0/0)) print(rules.set('rewinds.heldSpeed', math.huge)) \
               print(rules.set('rewinds.heldSpeed', 0.2)) print(rules.set('rewinds.heldSpeed', 'fast')) \
               print(rules.get('rewinds.history'), rules.get('rewinds.heldSpeed'))";
    h.start(package("rewinder", false, true, src)).unwrap();
    let lines = out(&h, "rewinder");
    assert_eq!(
        lines[..9],
        [
            "true\tnil",
            "true\tnil",
            "false\trewinds.history takes a whole number of seconds from 15 to 600",
            "false\ta rewind history of 601 s is outside 15 to 600",
            "false\ta held rewind speed of NaN is outside 0.25 to 40",
            "false\ta held rewind speed of inf is outside 0.25 to 40",
            "false\ta held rewind speed of 0.2 is outside 0.25 to 40",
            "false\trewinds.heldSpeed takes a number from 0.25 to 40",
            "600\t2.5",
        ]
    );
    let r = h.frame(at(1, "menu", false)).unwrap();
    let rules = r.orders.career.rules.expect("the switches handed over");
    assert_eq!((rules.switches.rewind_history_s, rules.switches.rewind_held_speed.get()), (600, 2.5));
    assert_eq!((rules.by("rewinds.history"), rules.by("rewinds.heldSpeed")), (Some("rewinder"), Some("rewinder")));
}

#[test]
fn the_walk_off_the_board_takes_a_boolean_and_no_session() {
    let h = host();
    let src = "print(rules.set('rider.onFoot', 1)) print(rules.set('rider.onFoot', 'yes')) \
               print(rules.set('rider.onFoot', 0/0)) print(rules.set('rider.onFoot', true)) \
               print(rules.get('rider.onFoot')) \
               addEventHandler('onClientStateChange', root, function(new) \
                 print(new, rules.set('rider.onFoot', false)) end)";
    h.start(package("walker", false, true, src)).unwrap();
    let lines = out(&h, "walker");
    let wrong = "false\trider.onFoot takes true or false";
    assert_eq!(lines[..5], [wrong, wrong, wrong, "true\tnil", "true"]);
    let r = h.frame(at(1, "menu", false)).unwrap();
    let rules = r.orders.career.rules.expect("the switches handed over");
    assert_eq!((rules.switches.on_foot, rules.by("rider.onFoot")), (true, Some("walker")));
    h.frame(at(2, "ride", true)).unwrap();
    assert_eq!(out(&h, "walker"), ["ride\tfalse\tthe rules are not changed in a network session"]);
}
