use std::collections::BTreeSet;

use ssx_assets::career::profile::{Profile, RiderStats};

use super::worn_and_shown;

#[test]
fn before_the_inventory_the_equipped_riders_saved_loadout_is_worn() {
    let mut p = Profile::default();
    assert_eq!(worn_and_shown(&p, None), (BTreeSet::new(), BTreeSet::new()), "no rider: nothing worn");
    let (zoe, elise) = (0x405D_C1D5, 0x5C44_61EF);
    p.set_last_rider(zoe);
    let none = (0, 2);
    p.riders.insert(
        zoe,
        RiderStats {
            last_board: (5, 1),
            last_suit: (7, 0),
            last_gear: [(9, 1), none, none, none],
            last_geotags: [none, (11, 1), none, none],
            ..RiderStats::default()
        },
    );
    p.riders.insert(elise, RiderStats { last_suit: (13, 1), ..RiderStats::default() });
    let (worn, shown) = worn_and_shown(&p, None);
    assert_eq!(worn, BTreeSet::from([5, 9, 11]), "the generated rows of the equipped rider's slots, not another's");
    assert!(shown.is_empty(), "no store before the front end stocks one");
}

fn career_rider(key: u32, name: &str, display_name: &str) -> ssx_assets::career::data::Rider {
    ssx_assets::career::data::Rider {
        key,
        name: name.to_string(),
        title: String::new(),
        display_name: display_name.to_string(),
        cost: 0,
        locked: false,
        default: false,
        score: 0,
        stat_bonuses: Vec::new(),
        portrait: name.to_string(),
        description: String::new(),
        round_icon: String::new(),
        icon: String::new(),
        content: None,
    }
}

#[test]
fn the_retro_riders_are_in_the_profile_by_ids_of_their_own() {
    let (mac, dlcmac, dlczoe) = (0x1111_1111, 0x2222_2222, 0x3333_3333);
    let db = ssx_assets::career::CareerDb {
        riders: vec![
            career_rider(mac, "mac", "Mac"),
            career_rider(dlcmac, "DLCMac", "Mac"),
            ssx_assets::career::data::Rider { portrait: "dlcZoe".into(), ..career_rider(dlczoe, "Retro Zoe", "Zoe") },
        ],
        ..Default::default()
    };
    let ids = super::super::career::retro_ids(&db, None);
    assert_eq!(ids.len(), 2, "only the `dlc…` riders: {ids:?}");
    assert_eq!(ids[&dlcmac].as_str(), "ssx:character/dlcmac");
    assert_eq!(ids[&dlczoe].as_str(), "ssx:character/dlczoe", "by its portrait's name when its own isn't `dlc…`");

    let mut p = Profile::default();
    p.riders.insert(dlcmac, RiderStats::default());
    let mut rules = ssx_assets::career::profile::Rules::default();
    rules.rider_names.insert(dlcmac, "dlcmac".to_string());
    let view = super::read(&p, &rules, None, &ids);
    assert_eq!(view.riders.len(), 1, "the retro rider listed");
    assert_eq!(view.riders[0].id.as_str(), "ssx:character/dlcmac");
    assert_eq!(view.riders[0].name, "Retro Mac", "named as the menus name it, not by its id");
}
