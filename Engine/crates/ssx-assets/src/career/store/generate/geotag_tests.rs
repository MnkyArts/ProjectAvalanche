use super::super::tests::{ctx, data};
use super::super::{GeotagPrices, KIND_GEOTAG, KIND_SUIT, OFFERS_PER_KIND, Store, StoreContext, StoreDraws, StoreItem};
use super::geotag_bounds;
use crate::career::random::GameRandom;

fn prices(gcpc: u32) -> GeotagPrices {
    GeotagPrices { levels: vec![vec![gcpc; 5]; 2] }
}

fn geotag() -> StoreItem {
    StoreItem { template: 15, kind: KIND_GEOTAG, slot: -1, level: 1, rarity: 2, wall_id: -1, ..Default::default() }
}

#[test]
fn the_bounds_follow_the_games_signed_words() {
    assert_eq!(geotag_bounds(10_000, 100), (9_900, 10_100));
    assert_eq!(geotag_bounds(50, 100), (0, 150), "a negative low end is 0 (the sign bit masks it)");
    assert_eq!(geotag_bounds(u32::MAX, 100), (0, 99), "GCPC 0xFFFFFFFF is −1 as a signed word");
    let top = i64::from(i32::MAX - 100);
    assert_eq!(geotag_bounds(i32::MAX as u32, 100), (top, top), "the high end wraps below the low one: the low");
    assert_eq!(geotag_bounds(1_000, -300), (1_300, 1_300), "a negative spread: the high end is the low one");
}

#[test]
fn a_geotag_offer_is_drawn_around_the_configurations_price() {
    let d = data();
    let t = d.templates[&15].clone();
    let c = StoreContext { geotags: Some(prices(10_000)), ..ctx() };
    let mut s = Store::new(3);
    let mut draws = s.rng.clone();
    let price = s.price(&d, &c, &geotag(), &t, (12, 1), true);
    assert_eq!(price, (9_900 + draws.below_i(201)) / 100 * 100);
    assert_eq!(s.rng.next_u32(), draws.next_u32(), "one draw");
    let c = StoreContext { geotags: Some(prices(i32::MAX as u32)), ..ctx() };
    let mut draws = s.rng.clone();
    assert_eq!(s.price(&d, &c, &geotag(), &t, (12, 1), false), 2_147_483_500);
    assert_eq!(s.rng.next_u32(), draws.next_u32(), "no draw");
    let c = StoreContext { geotags: Some(prices(0)), ..ctx() };
    assert_eq!(s.price(&d, &c, &geotag(), &t, (12, 1), false), 100);
}

#[test]
fn without_the_configuration_a_geotag_offer_takes_the_buckets_price() {
    let d = data();
    let t = d.templates[&15].clone();
    let mut s = Store::new(5);
    let mut draws = s.rng.clone();
    let price = s.price(&d, &ctx(), &geotag(), &t, (12, 1), true);
    assert_eq!(price, (1_200 + draws.below_i(201)) / 100 * 100);
    let short = StoreContext { geotags: Some(GeotagPrices { levels: vec![vec![10_000; 2]; 2] }), ..ctx() };
    let (mut a, mut b) = (Store::new(7), Store::new(7));
    assert_eq!(a.price(&d, &short, &geotag(), &t, (12, 1), true), b.price(&d, &ctx(), &geotag(), &t, (12, 1), true));
    let suit = StoreItem { kind: KIND_SUIT, ..geotag() };
    let configured = StoreContext { geotags: Some(prices(10_000)), ..ctx() };
    let (mut a, mut b) = (Store::new(9), Store::new(9));
    assert_eq!(a.price(&d, &configured, &suit, &t, (43, 1), true), b.price(&d, &ctx(), &suit, &t, (43, 1), true));
}

#[test]
fn the_refresh_offers_geotags_only_with_the_configuration() {
    let d = data();
    let mut s = Store::new(21);
    s.refresh(&d, &ctx(), 0);
    assert!(s.stock[KIND_GEOTAG as usize].is_empty(), "no configuration: no geotag offer");
    let c = StoreContext { geotags: Some(prices(10_000)), ..ctx() };
    let mut s = Store::new(21);
    s.refresh(&d, &c, 0);
    let offers = &s.stock[KIND_GEOTAG as usize];
    assert_eq!(offers.len(), OFFERS_PER_KIND);
    let costs: Vec<i64> = offers.iter().map(|i| i.cost).collect();
    assert!(costs.iter().all(|c| [9_900, 10_000, 10_100].contains(c)), "GCPC ± 100: {costs:?}");
}
