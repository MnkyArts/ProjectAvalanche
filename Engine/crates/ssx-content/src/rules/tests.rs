use super::*;

#[test]
fn the_rarity_floor_is_one_of_the_five_rarities() {
    for ok in 0..RARITIES {
        assert_eq!(RuleSwitches::OFF.with_rarity_floor(ok).map(|s| s.store_rarity_floor), Ok(ok));
    }
    for bad in [-1, RARITIES, i64::MAX, i64::MIN] {
        assert_eq!(RuleSwitches::OFF.with_rarity_floor(bad), Err(SwitchError::RarityOutOfRange(bad)));
    }
    assert_eq!(SwitchError::RarityOutOfRange(7).to_string(), "rarity 7 is outside 0 to 4");
}

#[test]
fn spends_and_the_simulations_switches() {
    let s = RuleSwitches { credits_never_spent: true, ..RuleSwitches::OFF };
    assert_eq!((s.spent(5_000), RuleSwitches::OFF.spent(5_000)), (0, 5_000));
    assert_eq!((RuleSwitches::OFF.affords(5_000, 5_000), RuleSwitches::OFF.affords(5_001, 5_000)), (true, false));
    assert!(s.affords(5_001, 5_000) && s.affords(i64::from(i32::MAX), 0));
    assert!(!s.changes_sim() && s.sim_names().is_empty(), "the credits are the front end's");
    let kept = RuleSwitches { mods_kept: true, store_rarity_floor: 4, ..RuleSwitches::OFF };
    assert!(!kept.changes_sim(), "the mods and the store leave the ride as it is");
    let ride = RuleSwitches { gear_never_wears: true, unlimited_rewinds: true, ..RuleSwitches::OFF };
    assert_eq!(ride.sim_names(), ["gear.neverWears", "rewinds.unlimited"]);
    assert!(ride.changes_sim());
    let history = RuleSwitches::OFF.with_rewind_history(16).unwrap();
    assert_eq!((history.sim_names(), history.changes_sim()), (vec!["rewinds.history"], true));
    let held = RuleSwitches::OFF.with("rewinds.heldSpeed", RuleValue::Number(0.5)).unwrap();
    assert_eq!((held.sim_names(), held.changes_sim()), (vec!["rewinds.heldSpeed"], true));
    assert_eq!(RuleSwitches::default(), RuleSwitches::OFF, "the default is the game");
}

#[test]
fn the_rewinds_history_and_held_speed_stay_in_their_ranges() {
    assert_eq!(RuleSwitches::OFF.rewind_snapshots(), 450);
    for (s, n) in [(15, 450), (16, 480), (600, 18_000)] {
        assert_eq!(RuleSwitches::OFF.with_rewind_history(s).map(|r| r.rewind_snapshots()), Ok(n));
    }
    for bad in [14, 601, 0, -15, i64::MAX, i64::MIN] {
        assert_eq!(RuleSwitches::OFF.with_rewind_history(bad), Err(SwitchError::HistoryOutOfRange(bad)));
    }
    assert_eq!(SwitchError::HistoryOutOfRange(601).to_string(), "a rewind history of 601 s is outside 15 to 600");
    for ok in [0.25, 1.0, 2.5, 40.0] {
        assert_eq!(HeldSpeed::new(ok).map(HeldSpeed::get), Ok(ok as f32));
    }
    for bad in [0.249_999, 40.000_001, 0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX] {
        assert!(HeldSpeed::new(bad).is_err(), "{bad}");
    }
    assert_eq!(SwitchError::HeldSpeedOutOfRange(41.0).to_string(), "a held rewind speed of 41 is outside 0.25 to 40");
    assert_eq!(HeldSpeed::GAME.get(), 1.0);
}

#[test]
fn each_switch_by_its_name() {
    let mut s = RuleSwitches::OFF;
    for r in RULES {
        let on = match (r.kind, r.name) {
            (RuleKind::Flag, _) => RuleValue::Bool(true),
            (RuleKind::Whole, "rewinds.history") => RuleValue::Int(300),
            (RuleKind::Whole, _) => RuleValue::Int(3),
            (RuleKind::Real, _) => RuleValue::Number(2.5),
        };
        assert!(!s.is_on(r.name));
        s = s.with(r.name, on).expect(r.name);
        assert_eq!(s.get(r.name), Some(on));
        assert!(s.is_on(r.name));
        assert_eq!(s.changes_sim(), RULES.iter().any(|q| q.sim && s.is_on(q.name)));
    }
    assert_eq!(
        s,
        RuleSwitches {
            credits_never_spent: true,
            mods_kept: true,
            store_rarity_floor: 3,
            gear_never_wears: true,
            unlimited_rewinds: true,
            rewind_history_s: 300,
            rewind_held_speed: HeldSpeed::new(2.5).unwrap(),
            on_foot: true,
            gear: GearKept {
                wingsuit: true,
                ice_axe: true,
                armour: true,
                solar: true,
                oxygen: true,
                head_lamp: true,
                pulse_goggles: true,
            },
        }
    );
    let refused = [
        ("gear.unlimited", RuleValue::Bool(true), "no rule is named \"gear.unlimited\""),
        ("mods.kept", RuleValue::Int(1), "mods.kept takes true or false"),
        ("store.rarityFloor", RuleValue::Bool(true), "store.rarityFloor takes an integer from 0 to 4"),
        ("store.rarityFloor", RuleValue::Int(5), "rarity 5 is outside 0 to 4"),
        ("store.rarityFloor", RuleValue::Number(2.5), "store.rarityFloor takes an integer from 0 to 4"),
        ("rewinds.history", RuleValue::Int(14), "a rewind history of 14 s is outside 15 to 600"),
        ("rewinds.history", RuleValue::Number(20.5), "rewinds.history takes a whole number of seconds from 15 to 600"),
        ("rewinds.history", RuleValue::Bool(true), "rewinds.history takes a whole number of seconds from 15 to 600"),
        ("rewinds.heldSpeed", RuleValue::Int(41), "a held rewind speed of 41 is outside 0.25 to 40"),
        ("rewinds.heldSpeed", RuleValue::Number(f64::NAN), "a held rewind speed of NaN is outside 0.25 to 40"),
        ("rewinds.heldSpeed", RuleValue::Number(0.1), "a held rewind speed of 0.1 is outside 0.25 to 40"),
        ("rewinds.heldSpeed", RuleValue::Bool(true), "rewinds.heldSpeed takes a number from 0.25 to 40"),
        ("rewinds.unlimited", RuleValue::Number(1.0), "rewinds.unlimited takes true or false"),
        ("rider.onFoot", RuleValue::Int(1), "rider.onFoot takes true or false"),
        ("rider.onFoot", RuleValue::Number(f64::NAN), "rider.onFoot takes true or false"),
    ];
    for (name, value, why) in refused {
        assert_eq!(s.with(name, value).map_err(|e| e.to_string()), Err(why.to_string()), "{name}");
    }
    assert_eq!(s.get("nothing"), None);
    assert_eq!(
        s.with("rewinds.heldSpeed", RuleValue::Int(4)).map(|s| s.get("rewinds.heldSpeed")),
        Ok(Some(RuleValue::Number(4.0)))
    );
}

#[test]
fn the_session_names_each_switchs_package() {
    let mut r = SessionRules::OFF;
    r.set("gear.neverWears", RuleValue::Bool(true), "a").unwrap();
    r.set("rewinds.unlimited", RuleValue::Bool(true), "b").unwrap();
    r.set("store.rarityFloor", RuleValue::Int(2), "a").unwrap();
    assert_eq!((r.by("gear.neverWears"), r.by("rewinds.unlimited")), (Some("a"), Some("b")));
    r.set("store.rarityFloor", RuleValue::Int(0), "b").unwrap();
    assert_eq!(r.by("store.rarityFloor"), None, "the game's value names none");
    assert!(r.set("store.rarityFloor", RuleValue::Int(9), "b").is_err());
    assert_eq!(r.switches.store_rarity_floor, 0, "a refused value changes nothing");
    assert!(r.drop_package("a"));
    assert!(!r.switches.gear_never_wears && r.switches.unlimited_rewinds);
    assert_eq!(r.by.len(), 1);
    assert!(!r.drop_package("a"), "nothing left of it");
    assert!(r.drop_package("b"));
    assert_eq!(r, SessionRules::OFF);
    r.set("rewinds.history", RuleValue::Int(600), "c").unwrap();
    r.set("rewinds.heldSpeed", RuleValue::Number(8.0), "c").unwrap();
    assert_eq!((r.by("rewinds.history"), r.by("rewinds.heldSpeed")), (Some("c"), Some("c")));
    r.set("rewinds.heldSpeed", RuleValue::Int(1), "c").unwrap();
    assert_eq!(r.by("rewinds.heldSpeed"), None, "the game's step names none");
    assert!(r.drop_package("c"));
    assert_eq!(r, SessionRules::OFF, "a stopped package's history goes back to the game's");
    let all = SessionRules::all_by(RuleSwitches { mods_kept: true, ..RuleSwitches::OFF }, "t");
    assert_eq!(all.by.into_iter().collect::<Vec<_>>(), [("mods.kept".to_string(), "t".to_string())]);
}

#[test]
fn the_sim_rows_hash_a_flag_as_before_and_a_value_by_its_value() {
    let s = RuleSwitches { gear_never_wears: true, unlimited_rewinds: true, ..RuleSwitches::OFF };
    let s = s.with_rewind_history(600).and_then(|s| s.with("rewinds.heldSpeed", RuleValue::Number(2.5))).unwrap();
    let rows: Vec<(&str, String)> = s.sim_rows();
    let want = [
        ("gear.neverWears", "gear.neverWears=true"),
        ("rewinds.unlimited", "rewinds.unlimited=true"),
        ("rewinds.history", "rewinds.history=600"),
        ("rewinds.heldSpeed", "rewinds.heldSpeed=2.5"),
    ];
    assert_eq!(rows, want.map(|(n, t)| (n, t.to_string())));
    assert!(RuleSwitches::OFF.sim_rows().is_empty());
    let point3 = RuleSwitches::OFF.with("rewinds.heldSpeed", RuleValue::Number(0.3)).unwrap();
    assert_eq!(point3.get("rewinds.heldSpeed"), Some(RuleValue::Number(0.3)));
    assert_eq!(point3.sim_rows(), [("rewinds.heldSpeed", "rewinds.heldSpeed=0.3".to_string())]);
}

#[test]
fn each_piece_of_gear_is_kept_by_itself() {
    type Piece = fn(&GearKept) -> bool;
    let pieces: [(&str, Piece); 7] = [
        ("gear.neverWears.wingsuit", |g| g.wingsuit),
        ("gear.neverWears.iceAxe", |g| g.ice_axe),
        ("gear.neverWears.armor", |g| g.armour),
        ("gear.neverWears.solar", |g| g.solar),
        ("gear.neverWears.oxygen", |g| g.oxygen),
        ("gear.neverWears.headlamp", |g| g.head_lamp),
        ("gear.neverWears.pulseGoggles", |g| g.pulse_goggles),
    ];
    assert_eq!(RuleSwitches::OFF.gear_kept(), GearKept::NONE);
    for (name, _) in pieces {
        let kept = RuleSwitches::OFF.with(name, RuleValue::Bool(true)).expect(name).gear_kept();
        for (other, on) in pieces {
            assert_eq!(on(&kept), other == name, "{name} on: {other}");
        }
    }
    let all = RuleSwitches { gear_never_wears: true, ..RuleSwitches::OFF }.gear_kept();
    assert_eq!(all, GearKept { solar: false, ..all });
    assert!(pieces.iter().all(|(n, on)| on(&all) != (*n == "gear.neverWears.solar")), "all that wear");
}
