use ssx_formats::attrib::fnv1;

use super::*;
use crate::career::data::{Item, Rider};
use crate::career::profile::{ATTRIB_CREDITS, ATTRIB_FLAGS, Rules, START_CREDITS, STAT_LIFETIME_EARNINGS};

fn rider(name: &str, display: &str) -> Rider {
    Rider {
        key: fnv1(name.as_bytes()),
        name: name.into(),
        title: String::new(),
        display_name: display.into(),
        cost: 10_000,
        locked: true,
        default: false,
        score: 0,
        stat_bonuses: Vec::new(),
        game_object: 0,
        portrait: String::new(),
        description: String::new(),
        round_icon: String::new(),
        icon: String::new(),
        content: None,
    }
}

fn item(name: &str, kind: i64, slot: i64, cost: i64) -> Item {
    Item {
        key: fnv1(name.as_bytes()),
        group: 0,
        title: String::new(),
        kind,
        slot,
        rider: 0,
        locked: false,
        default: false,
        level: 1,
        quality: 0,
        cost,
        attributes: Vec::new(),
        unk_b6ef00c6: 0,
        descriptions: Vec::new(),
        content: None,
    }
}

fn db() -> CareerDb {
    CareerDb {
        riders: vec![rider("zoe", "Zoe"), rider("elise", "Elise"), rider("eddie", "Eddie")],
        items: vec![
            item("suit_default_zoe", 0, -1, 0),
            item("board_zoe_default", 1, -1, 0),
            item("gear_headlamp", 2, 5, 3000),
            item("gear_far", 2, 40, 3000),
            item("geotag_one", 4, -1, 500),
        ],
        table_caps: TableCaps { equipment: 3, generated: 500, character_stats: 2 },
        ..CareerDb::default()
    }
}

fn key(name: &str) -> u32 {
    fnv1(name.as_bytes())
}

fn profile() -> Profile {
    let mut p = Profile::new();
    p.riders.insert(key("zoe"), RiderStats::default());
    p.attribs.insert(crate::career::profile::ATTRIB_LAST_RIDER, i64::from(key("zoe")));
    p
}

#[test]
fn script_numbers_are_the_games_ints_or_refused() {
    assert_eq!(game_int(5.0), Ok(5));
    assert_eq!(game_int(-2_147_483_648.0), Ok(i32::MIN));
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.5, 2_147_483_648.0, -2_147_483_649.0, 1e300] {
        assert!(matches!(game_int(bad), Err(CareerError::NotAnInteger(_))), "{bad}");
    }
}

#[test]
fn credits_set_and_add_through_the_one_path() {
    let mut p = profile();
    assert_eq!(p.package_set_credits(100_000), Ok(100_000 - START_CREDITS));
    assert_eq!((p.credits(), p.earned(), p.persistent_stat(STAT_LIFETIME_EARNINGS)), (100_000, 0, 0));
    assert_eq!(p.package_set_credits(40), Ok(40 - 100_000));
    assert_eq!(p.persistent_stat(crate::career::profile::STAT_LIFETIME_SPENDING), 100_000 - 40);
    assert_eq!(p.package_add_credits(-1_000), Ok(0), "the game's clamp at 0");
    assert_eq!(p.package_add_credits(i64::from(i32::MAX)), Ok(i64::from(i32::MAX)));
    assert_eq!(p.package_add_credits(5), Ok(i64::from(i32::MAX) + 5), "no clamp at 2³¹ − 1");
    assert_eq!(p.package_set_credits(5_000_000_000), Ok(5_000_000_000 - i64::from(i32::MAX) - 5));
    assert_eq!(p.credits(), 5_000_000_000, "past 2³² − 1");
    assert_eq!(p.package_add_credits(i64::MAX), Ok(i64::MAX), "saturates at the 64-bit top");
    assert_eq!(p.package_add_credits(i64::MIN), Ok(0), "and at 0");
    assert_eq!(p.package_set_credits(i64::MAX), Ok(i64::MAX));
    assert_eq!(p.persistent_stat(crate::career::profile::STAT_LIFETIME_SPENDING), u32::MAX);
    for bad in [-1, i64::MIN] {
        assert_eq!(p.package_set_credits(bad), Err(CareerError::CreditsOutOfRange(bad)));
    }
    assert_eq!(p.attribs[&ATTRIB_CREDITS], i64::MAX, "a refusal writes nothing");
}

#[test]
fn xp_is_added_upwards_and_set_within_the_signed_field() {
    let (d, r, mut p) = (db(), Rules::default(), profile());
    let zoe = key("zoe");
    assert_eq!(p.package_add_rider_xp(&d, 0, 9_000), Ok(9_000), "0 is the equipped rider");
    assert_eq!(p.package_add_rider_xp(&d, zoe, 0), Ok(9_000));
    assert_eq!(p.package_set_rider_xp(&d, &r, zoe, 12_000), Ok(12_000));
    assert_eq!(p.package_set_rider_xp(&d, &r, zoe, 100), Ok(100));
    assert_eq!(p.riders[&zoe].money_earned, 100);
    assert_eq!(p.package_set_rider_xp(&d, &r, zoe, 12_000), Ok(12_000));
    for bad in [-1, i64::from(i32::MAX) + 1, i64::MIN] {
        assert_eq!(p.package_set_rider_xp(&d, &r, zoe, bad), Err(CareerError::XpOutOfRange(bad)));
    }
    assert_eq!(p.package_set_rider_xp(&d, &r, 0x1234, 5), Err(CareerError::UnknownRider(0x1234)));
    assert_eq!(
        p.package_add_rider_xp(&d, zoe, -1),
        Err(CareerError::XpNotRaised { rider: zoe, xp: 12_000, wanted: 11_999 })
    );
    let over = i64::from(i32::MAX) - 11_999;
    assert_eq!(
        p.package_add_rider_xp(&d, zoe, over),
        Err(CareerError::XpOverflow { rider: zoe, xp: 12_000, amount: over })
    );
    assert_eq!(p.package_add_rider_xp(&d, zoe, over - 1), Ok(i64::from(i32::MAX)));
    assert_eq!(p.package_add_rider_xp(&d, 0x1234, 1), Err(CareerError::UnknownRider(0x1234)));
    assert_eq!(p.package_add_rider_xp(&d, key("elise"), 1), Ok(1));
    assert_eq!(p.riders[&key("elise")].money_earned, 1);
    assert_eq!(p.riders[&zoe].max_achieved_level, 0);
}

mod levels;

#[test]
fn a_spend_the_switch_keeps_writes_nothing() {
    use crate::career::profile::{STAT_CURRENT_FUNDS, STAT_LIFETIME_SPENDING};
    use crate::career::switches::RuleSwitches;
    let mut p = profile();
    let keep = RuleSwitches { credits_never_spent: true, ..RuleSwitches::OFF };
    let before = p.clone();
    assert_eq!(p.spend_under(4_000, &keep), 0);
    assert_eq!(p, before, "nothing written");
    assert_eq!(p.spend_under(4_000, &RuleSwitches::OFF), 4_000);
    assert_eq!((p.credits(), p.persistent_stat(STAT_LIFETIME_SPENDING)), (START_CREDITS - 4_000, 4_000));
    let funds = p.persistent_stat(STAT_CURRENT_FUNDS);
    assert_eq!(p.spend_under(0, &RuleSwitches::OFF), 0);
    assert_eq!(p.persistent_stat(STAT_CURRENT_FUNDS), funds + 500, "the game's call for a free item");
}
