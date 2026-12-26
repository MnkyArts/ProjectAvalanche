use super::*;

fn template(key: u32, members: Vec<u32>) -> StoreTemplate {
    StoreTemplate {
        key,
        title: String::new(),
        slot: 0,
        kind: 0,
        stats: Vec::new(),
        price_scale: 0.0,
        charlock_chance: 0,
        bonus_chance: 0,
        min_level: 0,
        max_level: 0,
        min_rarity: 0,
        max_rarity: 0,
        fixed_points: 0,
        bonus_stats: Vec::new(),
        descriptions: Vec::new(),
        members,
    }
}

#[test]
fn the_search_reaches_info_s_groups_and_their_rows_in_the_class() {
    let mut out = vec![template(10, Vec::new()), template(100, vec![10, 20, 0, 999])];
    let held = |k: u32| [10, 100, 20, 200, 30, 40, 300].contains(&k);
    let members = |k: u32| match k {
        200 => vec![30, 20],
        300 => vec![40],
        _ => Vec::new(),
    };
    let mut reads = Vec::new();
    let read = |k: u32| {
        reads.push(k);
        Ok(template(k, members(k)))
    };
    reached(&mut out, &[100, 200, 0, 999, 200], held, read).expect("no read fails");
    assert_eq!(out.iter().map(|t| t.key).collect::<Vec<_>>(), [10, 100, 200, 20, 30]);
    assert_eq!(reads, [200, 20, 30], "each key once, only those the class holds");
    let mut out = vec![template(100, vec![20])];
    let failed = reached(&mut out, &[100], |_| true, |k| Err(anyhow::anyhow!("collection {k:#x}")));
    assert!(failed.is_err());
}
