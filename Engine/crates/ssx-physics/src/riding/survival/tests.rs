use super::*;
use crate::death::{DeathState, Vitals};
use crate::testutil::{survival, tuning};
use ssx_assets::career::switches::{GearKept, RuleSwitches};

fn props() -> ResolvedCharacterProperties {
    ResolvedCharacterProperties::resolve(&tuning().cp_max).expect("test properties")
}

const RUN: RunFlags = RunFlags { started: true, finished: false, nis: false, kept: GearKept::NONE };

#[test]
fn impact_damage_is_quantised_and_capped() {
    let t = survival();
    assert_eq!(impact_damage(&t, 0.0, Vec3::ZERO), 0.0);
    assert!((impact_damage(&t, 0.2, Vec3::X * 0.2) - 0.2).abs() < 1e-6);
    assert_eq!(impact_damage(&t, 2.0, Vec3::ZERO), 0.395);
}

#[test]
fn armour_absorbs_then_health_takes_and_regenerates() {
    let (t, r, d) = (survival(), props(), DropSurvival::default());
    let mut s = SurvivalState::default();
    s.init_outputs(&t, &r);
    assert_eq!(s.armour, 1.0, "an armour item (R.PhysicalDamageModifier 0.15 > 0)");
    s.ticks_since_impact_damage = 8.0;
    let hit = ImpactInputs { this_frame: true, speed: 2.0, ..ImpactInputs::default() };
    s.update_health(&t, &r, &d, RUN, hit, 2.0);
    assert!((s.armour - (1.0 - 0.15 * 0.395)).abs() < 1e-6 && s.health == 1.0);
    s.armour = 0.0;
    s.ticks_since_impact_damage = 8.0;
    s.update_health(&t, &r, &d, RUN, hit, 2.0);
    assert!((s.health - 0.605).abs() < 1e-6 && s.ticks_since_damaged == 0.0);
    let h0 = s.health;
    for _ in 0..3 {
        s.update_health(&t, &r, &d, RUN, ImpactInputs::default(), 2.0);
    }
    assert!((s.health - (h0 + 2.0 * 0.006_666_667 * 3.0)).abs() < 1e-5, "{}", s.health);
}

#[test]
fn minimum_health_impact_bail_and_permanent_death() {
    let (t, r) = (survival(), props());
    let mut d = DropSurvival::default();
    let mut s = SurvivalState { armour: 0.0, health: 0.1, ticks_since_impact_damage: 8.0, ..Default::default() };
    let hit = ImpactInputs { this_frame: true, speed: 2.0, ..ImpactInputs::default() };
    s.update_health(&t, &r, &d, RUN, hit, 2.0);
    assert!(s.at_min_health && s.trigger_impact_bail && s.health > 0.0);
    d.death_permanent = true;
    let mut s = SurvivalState { armour: 0.0, health: 0.1, ticks_since_impact_damage: 8.0, ..Default::default() };
    s.update_health(&t, &r, &d, RUN, hit, 2.0);
    assert_eq!(s.health, 0.0);
    assert!((s.health_max - (1.0 - 0.395 * 0.25)).abs() < 1e-6, "the permanent loss lowers the maximum");
    let mut death = DeathState::default();
    let v = Vitals { health: s.health, death_permanent: true, ..Vitals::default() };
    let msg = death.update_vitals(&v, 2.0).expect("MsgRiderDead");
    assert!(msg.by_health && !death.is_alive() && death.time_since_death == 2.0);
}

#[test]
fn shade_freezes_and_the_sun_warms_a_thermal_suit() {
    let (t, d) = (survival(), DropSurvival::default());
    let mut bare = props();
    (bare.temperature_loss_modifier, bare.temperature_gain_modifier) = (1.0, 0.0);
    let mut s = SurvivalState { shade: 0.0, ..Default::default() };
    s.update_temperature(&t, &bare, &d, RUN, 0.0, 2.0);
    assert!((s.temperature - 0.996).abs() < 1e-6 && (s.temperature_max - 0.996).abs() < 1e-6);
    let suit = props();
    let mut s = SurvivalState { shade: 0.0, ..Default::default() };
    s.update_temperature(&t, &suit, &d, RUN, 0.0, 2.0);
    s.shade = 1.0;
    s.update_temperature(&t, &suit, &d, RUN, 0.0, 2.0);
    assert!((s.temperature - s.temperature_max).abs() < 1e-6 && s.temperature_max > 0.9999, "{s:?}");
    let mut death = DeathState::default();
    let air = Vitals { temperature: 0.0, in_air: true, ..Vitals::default() };
    assert_eq!(death.update_vitals(&air, 2.0), None);
    let ground = Vitals { temperature: 0.0, ..Vitals::default() };
    assert!(death.update_vitals(&ground, 2.0).is_some_and(|m| m.by_freezing));
}

#[test]
fn low_oxygen_drains_and_the_tank_refills() {
    let (t, r, d) = (survival(), props(), DropSurvival::default());
    let mut s = SurvivalState { low_oxygen: true, ..Default::default() };
    s.init_outputs(&t, &r);
    s.update_oxygen(&t, &r, &d, RUN, 30.0, false, 0.0, 2.0);
    assert!((s.oxygen - (1.0 - 2.0 * 0.0105 * 0.1)).abs() < 1e-6, "{}", s.oxygen);
    let o = s.oxygen;
    s.oxygen_pad.use_oxygen = true;
    s.update_oxygen(&t, &r, &d, RUN, 30.0, false, 0.0, 2.0);
    assert!(s.oxygen > o && s.oxygen_tank < 1.0 && s.oxygen_use_requested);
    let mut calm = SurvivalState::default();
    calm.init_outputs(&t, &r);
    calm.update_oxygen(&t, &r, &d, RUN, 0.0, false, 0.0, 2.0);
    assert_eq!(calm.oxygen, 1.0);
}

#[test]
fn the_classic_controls_use_the_tank_with_the_right_sticks_click() {
    let (t, r, d) = (survival(), props(), DropSurvival::default());
    for (classic, pad, uses) in [
        (false, OxygenPad { use_oxygen: true, use_oxygen_classic: false }, true),
        (false, OxygenPad { use_oxygen: false, use_oxygen_classic: true }, false),
        (true, OxygenPad { use_oxygen: true, use_oxygen_classic: false }, false),
        (true, OxygenPad { use_oxygen: false, use_oxygen_classic: true }, true),
    ] {
        let mut s = SurvivalState { low_oxygen: true, oxygen_pad: pad, ..Default::default() };
        s.init_outputs(&t, &r);
        s.update_oxygen(&t, &r, &d, RUN, 30.0, classic, 0.0, 2.0);
        assert_eq!((s.oxygen_use_requested, s.oxygen_tank < 1.0), (uses, uses), "classic {classic}, {pad:?}");
    }
}

#[test]
fn batteries_spring_and_loadout() {
    let (t, r) = (survival(), props());
    let mut s = SurvivalState::default();
    s.update_batteries(&t, &r, RUN, 2.0);
    assert!((s.head_lamp_battery - (1.0 - 2.0 / (18_000.0 * 2.9))).abs() < 1e-7);
    s.update_batteries(&t, &r, RunFlags::default(), 2.0);
    assert!((s.head_lamp_battery - (1.0 - 2.0 / (18_000.0 * 2.9))).abs() < 1e-7, "only while running");
    let (mut x, mut v) = (1.0, 0.0);
    for _ in 0..400 {
        (x, v) = spring(x, v, 0.0, 0.05, 2.0);
        assert!(x >= -1e-6);
    }
    assert!(x.abs() < 1e-6);
    let g = loadout(&[4, 3, 7], 100.0);
    assert!(g.slots[3] && g.slots[4] && g.stats[11] == 100.0 && g.stats[15] == 100.0 && !g.slots[5]);
}

#[test]
fn gear_that_never_wears_keeps_its_values() {
    let (t, r, d) = (survival(), props(), DropSurvival::default());
    let never = RunFlags { kept: RuleSwitches { gear_never_wears: true, ..RuleSwitches::OFF }.gear_kept(), ..RUN };
    let mut s = SurvivalState::default();
    s.init_outputs(&t, &r);
    s.ticks_since_impact_damage = 8.0;
    let hit = ImpactInputs { this_frame: true, speed: 2.0, ..ImpactInputs::default() };
    s.update_health(&t, &r, &d, never, hit, 2.0);
    assert_eq!((s.armour, s.health), (1.0, 1.0), "the armour takes it all and keeps its value");
    s.ice_axe_effectiveness = 1.0;
    s.ice_axe_wear(&t, &r, never, 1.0, 2.0);
    assert_eq!(s.ice_axe_effectiveness, 1.0);
    s.ice_axe_wear(&t, &r, RUN, 1.0, 2.0);
    assert!(s.ice_axe_effectiveness < 1.0, "the game's wear");
    s.update_batteries(&t, &r, never, 2.0);
    assert_eq!((s.head_lamp_battery, s.pulse_goggles_battery), (1.0, 1.0));
    let mut o = SurvivalState { low_oxygen: true, ..Default::default() };
    o.init_outputs(&t, &r);
    o.update_oxygen(&t, &r, &d, never, 30.0, false, 0.0, 2.0);
    let before = o.oxygen;
    o.oxygen_pad.use_oxygen = true;
    o.update_oxygen(&t, &r, &d, never, 30.0, false, 0.0, 2.0);
    assert!(o.oxygen > before && o.oxygen_tank == 1.0 && o.oxygen_use_requested);
}

fn worn(kept: GearKept) -> [f32; 6] {
    let (t, r, d) = (survival(), props(), DropSurvival::default());
    let f = RunFlags { kept, ..RUN };
    let mut s = SurvivalState { low_oxygen: true, shade: 0.0, ..Default::default() };
    s.init_outputs(&t, &r);
    s.oxygen_pad.use_oxygen = true;
    s.ticks_since_impact_damage = 8.0;
    let hit = ImpactInputs { this_frame: true, speed: 2.0, ..ImpactInputs::default() };
    s.update_health(&t, &r, &d, f, hit, 2.0);
    s.ice_axe_wear(&t, &r, f, 1.0, 2.0);
    s.update_temperature(&t, &r, &d, f, 0.0, 2.0);
    s.update_oxygen(&t, &r, &d, f, 30.0, false, 0.0, 2.0);
    s.update_batteries(&t, &r, f, 2.0);
    [s.ice_axe_effectiveness, s.armour, s.temperature, s.oxygen_tank, s.head_lamp_battery, s.pulse_goggles_battery]
}

#[test]
fn each_piece_of_gear_kept_leaves_the_others_to_wear() {
    assert!(worn(GearKept::NONE).iter().all(|&v| v < 1.0), "all worn: {:?}", worn(GearKept::NONE));
    let ones = [
        GearKept { ice_axe: true, ..GearKept::NONE },
        GearKept { armour: true, ..GearKept::NONE },
        GearKept { solar: true, ..GearKept::NONE },
        GearKept { oxygen: true, ..GearKept::NONE },
        GearKept { head_lamp: true, ..GearKept::NONE },
        GearKept { pulse_goggles: true, ..GearKept::NONE },
    ];
    for (i, kept) in ones.into_iter().enumerate() {
        for (j, v) in worn(kept).into_iter().enumerate() {
            assert_eq!(v == 1.0, i == j, "{kept:?}: {j} at {v}");
        }
    }
}

#[test]
fn gear_switched_on_after_it_ran_out_is_full_again() {
    let mut r = props();
    let empty = SurvivalState {
        armour: 0.0,
        ice_axe_effectiveness: 0.0,
        oxygen_tank: 0.0,
        head_lamp_battery: 0.0,
        pulse_goggles_battery: 0.0,
        temperature: 0.2,
        total_temperature_loss: 0.8,
        ..Default::default()
    };
    let all = GearKept {
        wingsuit: true,
        ice_axe: true,
        armour: true,
        solar: true,
        oxygen: true,
        head_lamp: true,
        pulse_goggles: true,
    };
    let mut s = empty;
    s.refill(&GearKept::NONE, &r);
    assert_eq!(s, empty);
    s.refill(&all, &r);
    let h = s.hud();
    assert_eq!((h.armour, h.ice_axe_effectiveness, h.oxygen_tank), (1.0, 1.0, 1.0));
    assert_eq!((h.head_lamp_battery, h.pulse_goggles_battery, h.temperature), (1.0, 1.0, 1.0));
    (r.physical_damage_modifier, r.temperature_gain_modifier) = (0.0, 0.0);
    let mut s = empty;
    s.refill(&all, &r);
    assert_eq!((s.armour, s.temperature), (0.0, 0.2), "no armour or solar panel worn: none given");
}
