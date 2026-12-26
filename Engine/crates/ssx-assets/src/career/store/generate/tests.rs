use super::super::tests::{ctx, data};
use super::super::{FIRST_STOCK_ID, KINDS, Request, Store, StoreContext, StoreData, StoreDraws, StoreItem};
use crate::career::random::GameRandom;

fn with_rows(kind: usize, members: Vec<u32>) -> StoreData {
    let mut d = data();
    d.tables.rarity_weights = vec![1000, 0, 0, 0, 0];
    let group = d.tables.groups[kind];
    if let Some(g) = d.templates.get_mut(&group) {
        g.members = members;
    }
    d
}

#[test]
fn the_record_is_stocked_and_its_rarity_drawn_before_the_template_search() {
    let c = StoreContext { gear_types: (1 << 3) | (1 << 5), ..ctx() };
    let mut s = Store::new(5);
    let first = s.generate(&data(), &c, 1, &Request::NORMAL, 0).expect("a board");
    let second = s.generate(&data(), &c, 1, &Request::NORMAL, 0).expect("a board");
    let ids: Vec<u32> = s.stock[1].iter().map(|i| i.id).collect();
    assert_eq!(ids, vec![first, second], "each record at its stock's end");
    for kind in [1, 2] {
        let mut draws = s.rng.clone();
        assert_eq!(s.generate(&with_rows(kind, Vec::new()), &c, kind, &Request::NORMAL, 0), None);
        draws.below_i(1000);
        if kind == 2 {
            draws.below_i(2);
        }
        assert_eq!(s.rng.next_u32(), draws.next_u32(), "kind {kind}: the rarity first, then the search's own draws");
    }
}

#[test]
fn a_row_without_a_template_key_makes_the_zero_template_offer() {
    let d = with_rows(1, vec![0]);
    let c = StoreContext { level: 0, ..ctx() };
    let mut s = Store::new(9);
    let id = s.generate(&d, &c, 1, &Request { charlock: 7, ..Request::NORMAL }, 0).expect("the zero-template offer");
    assert_eq!((id, s.next_id), (FIRST_STOCK_ID, FIRST_STOCK_ID + 1));
    let item = s.stock[1].last().cloned().expect("stocked");
    assert_eq!((item.id, item.template, item.kind, item.slot), (id, 0, 0, 0));
    assert_eq!((item.level, item.rarity, item.charlock, item.special), (0, 0, 7, false));
    assert_eq!(item.stats, [(-1, 0); 6]);
    assert_eq!(item.cost, 100);
    assert_eq!((item.name_format[0], item.name_format[2], item.name_format[3]), (0, 0, 0), "one variant each");
    assert!((0..2).contains(&item.name_format[1]), "info's two variants: {:?}", item.name_format);
    assert_eq!((item.expires_ms, item.wall_id), (90 * 60_000, -1), "a normal offer's last duration");
    assert_eq!(s.offered[1], vec![id], "{{id, 1}} on the shown list");
    let shown: Vec<u32> = s.offers(&d, &c, 1).iter().map(|o| o.id).collect();
    assert_eq!(shown, vec![id], "the page lists it");
    let id = s.generate(&d, &c, 1, &Request::NORMAL, 0).expect("the zero-template offer");
    assert_eq!(s.stock[1].last().map(|i| (i.id, i.charlock)), Some((id, 0)));
}

#[test]
fn a_row_naming_no_collection_makes_the_zero_template_offer_too() {
    let d = with_rows(1, vec![999]);
    let c = StoreContext { level: 0, ..ctx() };
    let mut s = Store::new(9);
    let id = s.generate(&d, &c, 1, &Request::NORMAL, 0).expect("the zero-template offer");
    let item = s.stock[1].last().cloned().expect("stocked");
    assert_eq!((item.id, item.template, item.kind, item.slot, item.cost), (id, 999, 0, 0, 100));
    assert_eq!(item.stats, [(-1, 0); 6]);
    let mut z = Store::new(9);
    z.generate(&with_rows(1, vec![0]), &c, 1, &Request::NORMAL, 0).expect("the key 0's offer");
    let zero = z.stock[1].last().cloned().expect("stocked");
    assert_eq!(StoreItem { template: 999, ..zero }, item, "the same record and draws as a row of key 0");
    assert_eq!(s.generate(&d, &ctx(), 1, &Request::NORMAL, 0), None, "level 1: no row passes");
}

#[test]
fn every_generated_id_is_a_fresh_counter_value() {
    let d = with_rows(1, vec![0, 11]);
    let c = StoreContext { level: 0, ..ctx() };
    let mut s = Store::new(11);
    let ids: Vec<u32> = (0..40).filter_map(|_| s.generate(&d, &c, 1, &Request::NORMAL, 0)).collect();
    assert_eq!(ids, (FIRST_STOCK_ID..FIRST_STOCK_ID + 40).collect::<Vec<_>>());
    assert!(!ids.contains(&u32::MAX));
    let templates: Vec<u32> = s.stock[1].iter().map(|i| i.template).collect();
    assert!(templates.contains(&0) && templates.contains(&11), "both rows drawn: {templates:?}");
    assert_eq!(s.offered[1], ids, "each on the shown list");
    assert_eq!(s.generate(&with_rows(1, Vec::new()), &c, 1, &Request::NORMAL, 0), None);
    assert_eq!(s.generate(&d, &c, 1, &Request::NORMAL, 0), Some(FIRST_STOCK_ID + 40), "no id taken");
}

#[test]
fn a_search_with_no_row_leaves_the_store_as_it_was_but_for_its_draws() {
    let c = ctx();
    let mut s = Store::new(13);
    for k in 0..KINDS {
        s.generate(&data(), &c, k, &Request::NORMAL, 0).expect("an offer");
    }
    let mut high = data();
    for t in high.templates.values_mut() {
        t.min_level = 50;
    }
    for (k, d) in [(0, with_rows(0, Vec::new())), (3, with_rows(3, Vec::new())), (4, high)] {
        let before = s.clone();
        let mut draws = s.rng.clone();
        assert_eq!(s.generate(&d, &c, k, &Request::NORMAL, 0), None, "kind {k}");
        assert_eq!((&s.stock, &s.offered, s.next_id), (&before.stock, &before.offered, before.next_id));
        draws.below_i(1000);
        assert_eq!(s.rng.next_u32(), draws.next_u32(), "kind {k}: only the rarity drawn");
    }
    let (before, mut draws) = (s.clone(), s.rng.clone());
    assert_eq!(s.generate(&data(), &c, KINDS, &Request::NORMAL, 0), None);
    assert_eq!((&s.stock, &s.offered, s.next_id), (&before.stock, &before.offered, before.next_id));
    assert_eq!(s.rng.next_u32(), draws.next_u32(), "no draw");
}
