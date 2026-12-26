use std::collections::BTreeMap;

use ssx_assets::career::globe::GlobeData;

// PORT(choice): a row counts at most 1024 drops, the first 1024 in rising key order. The console's recount 0x82442DD8
// collects a row's drops into a 0x1000-byte stack buffer (r1+0x90…r1+0x1090 set at 0x82442E64…0x82442E80: 1024
// pointers) whose push 0x8239D628 checks no capacity, so a 1025th drop is written past its end. The disc's drop
// database holds 262 drops (153 of `UI_DropType` 0; a range covers at most 20); a package can add more.
pub const MAX_COVERED: usize = 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub key: u32,
    pub kind: i32,
    pub count: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DropTrees {
    peak_range: BTreeMap<u32, u32>,
    drop_peak: BTreeMap<u32, (u32, i64)>,
}

impl DropTrees {
    pub fn build(data: &GlobeData) -> Self {
        let peak_range: BTreeMap<u32, u32> =
            data.peaks.iter().filter(|p| p.range != 0).map(|p| (p.key, p.range)).collect();
        let drop_peak = data
            .drops
            .iter()
            .filter(|d| d.peak != 0 && peak_range.contains_key(&d.peak))
            .map(|d| (d.key, (d.peak, d.drop_type)))
            .collect();
        DropTrees { peak_range, drop_peak }
    }

    pub fn drops(&self) -> usize {
        self.drop_peak.len()
    }

    pub fn peaks(&self) -> usize {
        self.peak_range.len()
    }

    pub fn covered(&self, kind: i32, key: u32, valid: impl Fn(u32) -> bool) -> Vec<u32> {
        let owned = |peak: u32| match kind {
            0 => true,
            1 => self.peak_range.get(&peak) == Some(&key),
            2 => peak == key,
            _ => false,
        };
        self.drop_peak
            .iter()
            .filter(|&(&drop, &(peak, drop_type))| owned(peak) && valid(drop) && drop_type == 0)
            .map(|(&drop, _)| drop)
            .take(MAX_COVERED)
            .collect()
    }
}

pub fn recount(rows: &mut [Row], trees: &DropTrees, ids: impl Fn(u32) -> Option<(u32, u32)>, records: &[(u32, u32)]) {
    for row in rows {
        row.count = 0;
        for drop in trees.covered(row.kind, row.key, |d| ids(d).is_some()) {
            let Some(id) = ids(drop) else { continue };
            let on = records.iter().filter(|&&r| r == id).count();
            row.count = row.count.wrapping_add(u32::try_from(on).unwrap_or(u32::MAX).cast_signed());
        }
    }
}

pub fn rebuild(old: &[Row], kind: i32, keys: impl IntoIterator<Item = u32>, carry: bool) -> Vec<Row> {
    let mut kept = BTreeMap::new();
    if carry {
        for r in old {
            kept.entry(r.key).or_insert(r.count);
        }
    }
    keys.into_iter().map(|key| Row { key, kind, count: kept.get(&key).copied().unwrap_or(0) }).collect()
}
