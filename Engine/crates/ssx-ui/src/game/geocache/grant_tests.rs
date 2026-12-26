use ssx_assets::career::Profile;
use ssx_ridernet_proto::geocache::{AddGeoCacheRecord, GetGeoCacheUpdates, MAX_ITEMS};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{Empty, Endpoint};

use ssx_assets::career::store::{FIRST_STOCK_ID, KIND_GEOTAG};

use super::grant::{Grant, Levels, grants};
use super::tests::connected;
use super::{Config, GeoCache, Parts};
use crate::game::fe::FrontEnd;
use crate::game::fe::inventory::Inventory;
use crate::game::loc::{Language, Localization};
use crate::game::ridernet::NoRiderNet;
use crate::game::values::UiValues;

fn levels(before: i64, after: i64) -> Levels {
    Levels { before, after }
}

#[test]
fn the_grant_needs_a_rise_the_configuration_and_mlvl() {
    assert!(grants(levels(2, 3), Some(3)), "level index 3 reaches MLVL 3");
    assert!(grants(levels(0, 5), Some(3)), "a jump past it: one grant");
    assert!(!grants(levels(1, 2), Some(3)), "below MLVL");
    assert!(!grants(levels(3, 3), Some(3)), "no rise");
    assert!(!grants(levels(4, 3), Some(0)), "a fall");
    assert!(!grants(levels(2, 3), None), "no configuration (+0xBF09 clear): offline never grants");
    assert!(grants(levels(0, 1), Some(0)));
}

#[test]
fn a_hostile_mlvl_is_the_images_word_arithmetic() {
    assert!(!grants(levels(2, 3), Some(0x8000_0000)), "3 − (−2^31) wraps negative");
    assert!(grants(levels(2, 3), Some(0x8000_0004)), "3 − 0x80000004 = 0x7FFFFFFF, not negative");
    assert!(!grants(levels(3, 4), Some(0x8000_0004)), "4 − 0x80000004 = 0x80000000, negative");
    assert!(grants(levels(0, 1), Some(u32::MAX)), "1 − (−1) = 2");
    assert!(!grants(levels(2, 3), Some(0x7FFF_FFFF)));
    for mlvl in [0, 1, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_FFFE, u32::MAX] {
        let _ = grants(levels(i64::MIN, i64::MAX), Some(mlvl));
    }
}

#[test]
fn the_placements_mlvl_is_the_same_word_arithmetic() {
    let level_ok = |mlvl: u32, level: i64| {
        let mut raw = super::tests::config();
        raw.constants.min_rider_level = mlvl;
        let mut g = GeoCache::new(15);
        g.config = Some(super::Config::accept(raw, 15).expect("kept"));
        g.link(true, false, level).level_ok
    };
    assert!(level_ok(3, 3) && !level_ok(3, 2), "the service's MLVL 3: index 3 places, index 2 does not");
    assert!(!level_ok(0x8000_0000, 5), "5 − (−2^31) wraps negative");
    assert!(level_ok(0x8000_0004, 3), "3 − 0x80000004 = 0x7FFFFFFF, not negative");
    assert!(!level_ok(0x8000_0004, 4), "4 − 0x80000004 = 0x80000000, negative");
    assert!(level_ok(u32::MAX, 5), "5 − (−1) = 6: the image places");
    assert!(!level_ok(0x7FFF_FFFF, 5));
    assert!(GeoCache::new(15).link(true, false, 0).level_ok);
    for mlvl in [0, 1, 3, 0x7FFF_FFFF, 0x8000_0000, 0x8000_0004, 0xFFFF_FFFE, u32::MAX] {
        for level in 0..16 {
            assert_eq!(grants(levels(level - 1, level), Some(mlvl)), level_ok(mlvl, level), "MLVL {mlvl:#x}, {level}");
        }
        let _ = (level_ok(mlvl, i64::MIN), level_ok(mlvl, i64::MAX));
    }
}

fn parts<'a>(online: &'a mut Scripted, profile: &'a mut Profile, values: &'a mut UiValues, c: bool) -> Parts<'a> {
    Parts { online, values, profile, connected: c }
}

#[test]
fn a_connected_grant_sends_its_item_and_the_answer_asks_the_updates() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = connected(&mut online, &mut profile, &mut values);
    g.updated = true;
    let before = online.sent().len();
    online.answer::<AddGeoCacheRecord>(&Empty {}, 0).expect("scripted");
    g.add_record(&mut parts(&mut online, &mut profile, &mut values, true), 0x0000_0042);
    assert!(!g.updated, "+0xBF0A cleared");
    let sent = online.sent_request::<AddGeoCacheRecord>(before).expect("sent").expect("decodes");
    assert_eq!(sent.items, vec![0x42]);
    assert_eq!(online.sent()[before].timeout_ms, 10_000, "li r8,0x2710 at 0x82446D40");
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 1.0 / 30.0);
    assert_eq!(g.records_in_flight(), 0);
    assert!(online.sent()[before + 1..].iter().any(|s| s.path == GetGeoCacheUpdates::PATH), "the updates asked");
}

#[test]
fn an_offline_grant_is_kept_and_sent_when_the_connection_starts() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = GeoCache::new(15);
    for item in [0x9000_0000, 7, 0x42, 7] {
        g.add_record(&mut parts(&mut online, &mut profile, &mut values, false), item);
    }
    assert!(online.sent().is_empty());
    assert_eq!(g.queued_items().iter().copied().collect::<Vec<_>>(), vec![7, 0x42, 0x9000_0000]);
    assert!(g.dirty, "the updates are due from the start (+0xBF08 = 1)");
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 1.0 / 30.0);
    let sent = online.sent_request::<AddGeoCacheRecord>(0).expect("the set first").expect("decodes");
    assert_eq!(sent.items, vec![7, 0x42, 0x9000_0000], "in the set's order");
    assert!(g.queued_items().is_empty());
}

#[test]
fn the_set_waits_for_due_updates_and_goes_in_requests_of_at_most_100() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = GeoCache::new(15);
    g.dirty = false;
    for item in 0..(MAX_ITEMS as u32 * 2 + 5) {
        g.add_record(&mut parts(&mut online, &mut profile, &mut values, false), item);
    }
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 1.0 / 30.0);
    assert!(online.sent().iter().all(|s| s.path != AddGeoCacheRecord::PATH), "not due: kept");
    assert_eq!(g.queued_items().len(), MAX_ITEMS * 2 + 5);
    g.frame(&mut parts(&mut online, &mut profile, &mut values, false), 1.0 / 30.0);
    g.dirty = true;
    let before = online.sent().len();
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 1.0 / 30.0);
    let sizes: Vec<usize> = (before..online.sent().len())
        .filter_map(|i| online.sent_request::<AddGeoCacheRecord>(i))
        .map(|r| r.expect("decodes").items.len())
        .collect();
    assert_eq!(sizes, vec![MAX_ITEMS, MAX_ITEMS, 5]);
    assert_eq!(g.records_in_flight(), 3);
}

fn career(rows: Vec<u32>) -> ssx_assets::career::CareerDb {
    use ssx_assets::career::data::{StoreTables, StoreTemplate};
    let template = |key: u32, kind: i64, members: Vec<u32>| StoreTemplate {
        key,
        title: String::new(),
        slot: -1,
        kind,
        stats: Vec::new(),
        price_scale: 1.0,
        charlock_chance: 0,
        bonus_chance: 0,
        min_level: 0,
        max_level: 100,
        min_rarity: 0,
        max_rarity: 5,
        fixed_points: -1,
        bonus_stats: Vec::new(),
        descriptions: Vec::new(),
        members,
    };
    let store = StoreTables {
        groups: vec![100, 101, 102, 103, 104],
        rarity_weights: vec![1000, 0, 0, 0, 0],
        rarity_bands: vec![30, 0, 35, 28, 7],
        rarity_price: vec![1.12, 1.12, 1.2, 1.45, 1.85],
        stat_points: vec![(35, 50), (50, 65)],
        bonus_points: vec![(0, 0), (5, 10)],
        prices: (0..10).map(|i| (100 + 1000 * i, 1100 + 1000 * i)).collect(),
        price_spread: vec![0, 100, 100, 200, 300, 400],
        durations: vec![10, 30, 90],
        special_interval: (12, 15),
        special_min_rarity: 4,
        mystery_chance: 64,
        stat_cap: 95,
        bonus_min_rarity: 2,
        bonus_price: 1.2,
        name_variants: [1, 2, 1, 1],
        suit_match_chance: 50,
        sell_percent: 22,
        suit_score: 43,
    };
    let templates = vec![template(15, KIND_GEOTAG, Vec::new()), template(104, -1, rows)];
    ssx_assets::career::CareerDb { store, templates, ..Default::default() }
}

fn level_up(career: ssx_assets::career::CareerDb) -> (Option<u32>, FrontEnd, Profile, GeoCache) {
    let mut fe = FrontEnd::without_data(career);
    let mut inv = Inventory::new(&fe.career);
    inv.rider = 0x0052_1D3B;
    fe.equipment.inv = Some(Box::new(inv));
    let mut g = GeoCache::new(15);
    g.config = Some(Config::accept(super::tests::config(), 15).expect("the test's configuration"));
    let (mut profile, mut values, mut loc) = (Profile::new(), UiValues::new(), Localization::empty(Language::English));
    let mut rn = NoRiderNet::default();
    let grant = Grant {
        fe: &mut fe,
        profile: &mut profile,
        geocache: &mut g,
        ridernet: &mut rn,
        values: &mut values,
        loc: &mut loc,
    };
    let item = grant.level_up(levels(2, 3));
    (item, fe, profile, g)
}

#[test]
fn a_geotag_group_with_no_row_grants_nothing_and_a_keyless_row_grants_its_offer() {
    let (item, fe, profile, g) = level_up(career(Vec::new()));
    assert_eq!(item, None);
    assert!(fe.unlocks.is_empty() && profile.generated.is_empty() && g.queued_items().is_empty());
    let store = fe.equipment.inv.as_ref().map(|inv| &inv.store).expect("the inventory back in the front end");
    assert!(store.stock.iter().all(Vec::is_empty) && store.offered.iter().all(Vec::is_empty));
    assert_eq!(store.next_id, FIRST_STOCK_ID);

    let (item, fe, profile, g) = level_up(career(vec![0]));
    let item = item.expect("the zero-template offer granted");
    let row = profile.generated.get(&item).expect("its row");
    assert_eq!((row.kind, row.slot, row.cost), (0, 0, 100), "kind word 0, gear type 0, the floor price");
    assert_eq!(fe.unlocks.len(), 1, "the notice");
    assert_eq!(g.queued_items().iter().copied().collect::<Vec<_>>(), vec![item], "kept for the connection");
}
