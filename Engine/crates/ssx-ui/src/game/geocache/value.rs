use ssx_assets::career::store::GeotagPrices;
use ssx_ridernet_proto::geocache::value::{HOURS_MAX, ONE, finder_base, owner_base, scaled};
use ssx_ridernet_proto::geocache::{GeoCacheConfig, GeoCacheData, GeoCacheGroup, GeoCacheType};

pub use ssx_ridernet_proto::geocache::value::Mode;

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub raw: GeoCacheConfig,
    qualities: usize,
}

impl Config {
    // PORT(choice): a configuration is kept only when its reward table is rectangular, has a level for each of the
    // rider's `rider_levels` levels, and no value the formula gives with it passes 2³¹ − 1: every value `value` and
    // `projected` can return for a record they keep, computed with their own single-precision products truncated to
    // the low 32 bits (GPBN; GTCB × 24; GTCR × each whole hour 1…24; GTCR × a type's GEMS hours + UGCB; each × 1 or ×
    // every sponsor's RWRD; GTCR × type 0's GEMS hours + UGCB). The payment 0x82440238 takes the value as a signed
    // amount, so one of 2³¹ or more would take the whole balance; GPBN 2 147 483 647 and GTCB 89 478 485 × 24 are
    // below 2³¹ exactly but round to 2³¹ in single precision. Else the manager stays without one (the disc's formula,
    // no online records). The console kept any answer and read past the table's end for a level, rarity or rider
    // level it lacks (0x82443DB8; an unknown sponsor gives 0x824407A8's −1 index).
    pub fn accept(raw: GeoCacheConfig, rider_levels: usize) -> Result<Config, &'static str> {
        let qualities = raw.reward_levels.first().map_or(0, |level| level.qualities.len());
        if qualities == 0 || raw.reward_levels.iter().any(|level| level.qualities.len() != qualities) {
            return Err("the reward table is empty or not rectangular");
        }
        if raw.reward_levels.len() < rider_levels {
            return Err("the reward table has fewer levels than the riders");
        }
        let config = Config { raw, qualities };
        if config.passes_i32() {
            return Err("a value the formula gives passes 2^31 - 1");
        }
        Ok(config)
    }

    #[cfg(test)]
    pub(super) fn unchecked(raw: GeoCacheConfig) -> Config {
        let qualities = raw.reward_levels.first().map_or(0, |level| level.qualities.len());
        Config { raw, qualities }
    }

    fn passes_i32(&self) -> bool {
        const MOST: u32 = i32::MAX as u32;
        for kind in [GeoCacheType::Normal, GeoCacheType::Sponsored, GeoCacheType::Tombstone] {
            let rewards: Vec<f32> = match kind {
                GeoCacheType::Sponsored => self.raw.sponsors.iter().map(|s| s.reward).collect(),
                _ => vec![ONE],
            };
            let rarities = if kind == GeoCacheType::Normal { self.qualities } else { 1 };
            let expiry = self.raw.expiry_hours(kind);
            for (level, row) in self.raw.reward_levels.iter().enumerate() {
                let own = kind != GeoCacheType::Tombstone || level == 0;
                for q in row.qualities.iter().take(rarities) {
                    let owned = own.then(|| {
                        let collected = (ONE as u32..=HOURS_MAX as u32).map(|h| owner_base(q, h as f32, false));
                        [q.placement_bonus, owner_base(q, expiry, true)].into_iter().chain(collected)
                    });
                    let mut bases = std::iter::once(finder_base(q)).chain(owned.into_iter().flatten());
                    if bases.any(|b| rewards.iter().any(|&r| scaled(b, r) > MOST)) {
                        return true;
                    }
                    if own && self.raw.projected_of(q) > MOST {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn store_prices(&self) -> GeotagPrices {
        let levels = self.raw.reward_levels.iter().map(|l| l.qualities.iter().map(|q| q.price).collect()).collect();
        GeotagPrices { levels }
    }

    pub fn cap(&self) -> usize {
        self.raw.constants.max_shown_tags as usize
    }

    // PORT(choice): a record whose level (type 0 `OPT1`, type 1 `OPT2`) or rarity (type 0 `OPT2`) the reward table
    // lacks, or whose sponsor (type 1 `OPT1`) the configuration does not name, is not kept by the manager; the console
    // kept it and read past the table's end when it valued it (0x82443DB8; an unknown sponsor gives 0x824407A8's −1).
    pub fn fits(&self, g: &GeoCacheGroup) -> bool {
        let levels = self.raw.reward_levels.len();
        match g.kind {
            GeoCacheType::Normal => (g.option_1 as usize) < levels && (g.option_2 as usize) < self.qualities,
            GeoCacheType::Sponsored => (g.option_2 as usize) < levels && self.raw.sponsor_reward(g.option_1).is_some(),
            GeoCacheType::Tombstone => true,
        }
    }

    pub fn lifetime_ms(&self, kind: GeoCacheType) -> u64 {
        self.raw.lifetime_ms(kind)
    }

    pub fn value(&self, mode: Mode, record: &GeoCacheData, rider_level: usize) -> Option<u32> {
        if !self.fits(&record.group) {
            return None;
        }
        self.raw.value(mode, record, rider_level)
    }

    pub fn projected(&self, g: &GeoCacheGroup) -> Option<u32> {
        if !self.fits(g) {
            return None;
        }
        self.raw.projected(g)
    }
}
