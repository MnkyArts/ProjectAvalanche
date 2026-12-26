use super::super::tests::{ctx, data};
use super::*;

fn id(s: &str) -> ItemId {
    s.parse().unwrap()
}

const BOARD: Base = Base { kind: 1, slot: -1, descriptions: [0xB0A2_D000, 0], rider: 0 };

#[test]
fn a_made_item_is_rolled_through_the_generator() {
    let (d, c) = (data(), ctx());
    let mut s = Store::new(5);
    let row = s.roll_made(&d, &c, &BOARD, 1, Roll { rarity: 3, stats: None }, 0).unwrap();
    assert_eq!((row.kind, row.slot, row.level, row.rarity), (1, -1, 1, 3));
    assert_eq!(row.descriptions, BOARD.descriptions);
    assert_eq!(row.charlock, 0);
    assert!(row.stats[..3].iter().all(|s| s.0 != -1 && s.1 > 0), "{:?}", row.stats);
    assert!(row.cost >= 100 && row.cost % 100 == 0);
    assert_eq!(s.next_id, FIRST_STOCK_ID_FOR_TEST, "no stock id taken");
    assert!(s.stock.iter().all(Vec::is_empty));
    let fixed = [(1, 90), (0, 90), (30, 7)];
    let (mut a, mut b) = (Store::new(9), Store::new(9));
    let rolled = a.roll_made(&d, &c, &BOARD, 1, Roll { rarity: 2, stats: None }, 7).unwrap();
    let given = b.roll_made(&d, &c, &BOARD, 1, Roll { rarity: 2, stats: Some(&fixed) }, 7).unwrap();
    assert_eq!(given.stats, [(1, 90), (0, 90), (-1, 0), (-1, 0), (-1, 0), (30, 7)]);
    assert_eq!(given.charlock, 7);
    assert_eq!(rolled.name_format, given.name_format, "the same draws");
    for bad in [&[(5, 10)][..], &[(0, 96)], &[(30, 11)], &[(0, 1), (0, 2)]] {
        let r = b.roll_made(&d, &c, &BOARD, 1, Roll { rarity: 2, stats: Some(bad) }, 0);
        assert!(matches!(r, Err(MadeError::NoTemplate { .. })), "{bad:?}");
    }
    let t = &d.templates[&11];
    assert!(given_stats(&d, t, 1, 1, &[(30, 7)]).unwrap_err().contains("rarity"), "a bonus from rarity 2");
    assert!(given_stats(&d, t, 1, 2, &[(9, 7)]).unwrap_err().contains("not one the template"));
    let suit = Base { kind: 0, slot: 12, descriptions: [1, 2], rider: 7 };
    let row = s.roll_made(&d, &c, &suit, 1, Roll { rarity: 0, stats: None }, 0).unwrap();
    assert_eq!((row.charlock, row.level, row.descriptions), (7, 0, [1, 2]));
    let gear = Base { kind: 2, slot: 9, descriptions: [3, 0], rider: 0 };
    assert!(matches!(
        s.roll_made(&d, &c, &gear, 1, Roll { rarity: 0, stats: None }, 0),
        Err(MadeError::NoTemplate { .. })
    ));
}

const FIRST_STOCK_ID_FOR_TEST: u32 = super::super::FIRST_STOCK_ID;

#[test]
fn a_made_offer_is_stocked_once_and_kept_as_made() {
    let (d, c) = (data(), ctx());
    let mut s = Store::new(1);
    let item = id("boards:item/neon");
    let row = s.roll_made(&d, &c, &BOARD, 1, Roll { rarity: 2, stats: None }, 0).unwrap();
    let stock = s.offer_made(&d, &item, &row, 1000).unwrap();
    let o = s.find(1, stock).unwrap();
    assert_eq!(o.made.as_ref(), Some(&item));
    assert_eq!(o.expires_ms, 1000 + 90 * 60_000);
    assert_eq!(crate::career::profile::GeneratedItem::from_offer(o), row);
    assert_eq!(s.offer_made(&d, &item, &row, 1000), Err(MadeError::Offered(item.clone())));
    s.purge(false, 2000);
    assert_eq!(s.made_offer(&item).map(|(k, _)| k), Some(1));
    let locked = id("boards:item/locked");
    let suit = Base { kind: 0, slot: 12, descriptions: [1, 2], rider: 7 };
    let row = s.roll_made(&d, &c, &suit, 1, Roll { rarity: 0, stats: None }, 0).unwrap();
    let k = s.offer_made(&d, &locked, &row, 0).unwrap();
    let mut o = s.find(0, k).unwrap().clone();
    assert!(!super::super::fits_rider(&d, &mut o, 8));
    assert_eq!((o.charlock, o.descriptions), (7, [1, 2]));
    s.withdraw_made(&locked);
    assert!(s.made_offer(&locked).is_none() && !s.offered[0].contains(&k));
}

#[test]
fn a_restock_generates_the_requests_then_refreshes() {
    let (d, c) = (data(), ctx());
    let mut s = Store::new(3);
    s.update(&d, &c, false, 0);
    let before: Vec<u32> = s.stock[1].iter().map(|o| o.id).collect();
    assert_eq!(before.len(), 4);
    let req = Request { special: false, charlock: 0, level: -1, min_rarity: 4, slot: SLOT_ANY };
    let gear = Request { slot: 9, ..Request::NORMAL };
    let reqs = [(1, req), (1, req), (2, gear)].map(|(kind, req)| Restock::Request { kind, req });
    let failed = s.restock(&d, &c, &reqs, 10);
    assert_eq!(failed, Ok(vec![2]));
    let boards: Vec<&StoreItem> = s.offered[1].iter().filter_map(|&k| s.find(1, k)).collect();
    assert_eq!(boards.len(), 4, "topped up to four");
    assert!(boards[0].rarity == 4 && boards[1].rarity == 4, "the requests first: {boards:?}");
    let mut ids = s.offered[1].clone();
    ids.dedup();
    assert_eq!(ids.len(), s.offered[1].len(), "each once");
}

#[test]
fn a_restock_by_design_offers_a_plain_generated_item() {
    use crate::career::profile::Profile;
    use crate::career::store::purchase::OfferPurchase;
    let (d, c) = (data(), ctx());
    let mut s = Store::new(3);
    s.update(&d, &c, false, 0);
    let design = |rarity, stats: &[(i64, u8)], base, charlock| Restock::Design {
        base,
        level: -1,
        rarity,
        stats: Some(stats.to_vec()),
        charlock,
    };
    let board = design(4, &[(1, 60), (30, 8)], BOARD, 0);
    assert_eq!(s.restock(&d, &c, std::slice::from_ref(&board), 10), Ok(vec![]));
    let shown = s.offered[1].clone();
    assert_eq!(shown.len(), 4, "the design first, then the refresh's top-up");
    let o = s.find(1, shown[0]).unwrap().clone();
    assert_eq!((o.rarity, o.level, o.descriptions, o.charlock), (4, 1, BOARD.descriptions, 0));
    assert_eq!(o.stats, [(1, 60), (-1, 0), (-1, 0), (-1, 0), (-1, 0), (30, 8)]);
    assert!(o.made.is_none() && o.id >= FIRST_STOCK_ID_FOR_TEST && o.cost >= 100 && o.cost % 100 == 0);
    assert_eq!(o.expires_ms, 10 + 90 * 60_000, "a normal offer's time");
    let mut p = Profile::new();
    p.add_credits(1_000_000, false);
    let purchase = OfferPurchase { kind: 1, id: o.id, clock_s: 0, now_ms: 20 };
    let equip_id = p.buy_offer(&mut s, &d, &c, purchase, &mut 0).unwrap();
    let row = &p.generated[&equip_id];
    assert_eq!((row.stats, row.rarity, row.level, row.descriptions), (o.stats, 4, 1, o.descriptions));
    assert!(p.made.is_empty(), "no run-time item");
    let floored = StoreContext { rarity_floor: 3, ..c.clone() };
    assert_eq!(s.restock(&d, &floored, &[design(1, &[(0, 40)], BOARD, 0)], 30), Ok(vec![]));
    assert_eq!(s.find(1, s.offered[1][0]).map(|o| (o.rarity, o.stats[0])), Some((3, (0, 40))));
    let (stock, next) = (s.stock.clone(), s.next_id);
    let suit = Base { kind: 0, slot: 12, descriptions: [1, 2], rider: 7 };
    let gear = Base { kind: 2, slot: 9, descriptions: [3, 0], rider: 0 };
    for (i, (bad, why)) in [
        (design(4, &[(5, 10)], BOARD, 0), "not one the template"),
        (design(1, &[(30, 8)], BOARD, 0), "from rarity 2"),
        (design(4, &[(0, 96)], BOARD, 0), "not 1…95"),
        (design(0, &[], suit, 8), "locked to that rider"),
        (Restock::Design { base: gear, level: -1, rarity: 0, stats: None, charlock: 0 }, "no store template"),
    ]
    .into_iter()
    .enumerate()
    {
        let calls = [Restock::Request { kind: 1, req: Request::NORMAL }, bad];
        match s.restock(&d, &c, &calls, 40) {
            Err(MadeError::Design { request: 1, why: w }) => assert!(w.contains(why), "{i}: {w}"),
            r => panic!("{i}: {r:?}"),
        }
    }
    assert_eq!((s.stock.clone(), s.next_id), (stock, next), "a refusal changes nothing");
    assert_eq!(s.restock(&d, &c, &[design(0, &[], suit, 0)], 50), Ok(vec![]));
    assert!(s.stock[0].iter().any(|o| o.charlock == 7 && o.descriptions == [1, 2] && o.level == 0));
}

#[test]
fn a_design_draws_only_rows_that_name_a_template() {
    let mut d = data();
    if let Some(g) = d.templates.get_mut(&101) {
        g.members = vec![0, 999, 11];
    }
    let c = StoreContext { level: 0, ..ctx() };
    let mut s = Store::new(3);
    for _ in 0..40 {
        let item = s.designed(&d, &c, &BOARD, (0, Roll { rarity: 0, stats: None }), 0, 0).expect("a board design");
        assert_eq!((item.template, item.kind), (11, 1));
    }
    let takes = design_takes(&d, &c, &BOARD, (0, 0), None, 0);
    assert_eq!(takes, Ok(()), "the template takes it");
}
