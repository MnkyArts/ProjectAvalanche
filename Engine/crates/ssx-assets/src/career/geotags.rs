use std::collections::BTreeSet;

use ssx_formats::csvdb::Geotag;

use super::profile::Profile;

pub const RIDE_GEOTAGS: usize = 25;

pub const STAT_GEOCACHE_TOTAL_EARNINGS: &str = "GeoCacheTotalEarnings";
pub const STAT_GEOCACHE_COLLECTED_BY_PLAYER_EARNINGS: &str = "GeoCacheCollectedByPlayerEarnings";
pub const STAT_GEOCACHE_NUM_COLLECTED: &str = "GeoCacheNumCollected";
pub const STAT_GEOCACHE_NUM_COLLECTED_FROM_FRIEND: &str = "GeoCacheNumCollectedFromFriend";

pub const ONLINE_GEOTAGS: usize = ssx_formats::save::chunks::GEOTAG_SET_LIMIT;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnlineGeotags(BTreeSet<u64>);

impl OnlineGeotags {
    pub fn from_saved(keys: impl IntoIterator<Item = u64>) -> Self {
        let mut set = OnlineGeotags::default();
        for key in keys.into_iter().filter(|&k| k != 0) {
            set.insert(key);
        }
        set
    }

    pub fn contains(&self, id: u64) -> bool {
        self.0.contains(&id)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn keys(&self) -> Vec<u64> {
        self.0.iter().copied().collect()
    }

    // PORT(choice): a full set erases its smallest id (the leftmost node, 0x825061B8 with the header's left
    // *(db+0x5E20)) and then inserts, the branch 0x82505BB0 takes when its insert (0x825066F0) did not keep the key; on
    // the console that branch was reached only through a fault: the node allocator 0x82506570 returns NULL once its
    // 1 000 nodes are used and the insert writes through it (the key at 0x8250660C, NULL + 8 at 0x82B95228).
    pub fn insert(&mut self, id: u64) {
        if id == 0 || self.0.contains(&id) {
            return;
        }
        if self.0.len() >= ONLINE_GEOTAGS {
            self.0.pop_first();
        }
        self.0.insert(id);
    }
}

pub fn pickup_value(level: u32, quality: u32) -> i32 {
    let exponent = f64::from(level as f32);
    let power = 2f64.powf(exponent) as f32;
    let power = power as i64 as i32;
    let factor = quality.wrapping_add(1) as i32;
    power.wrapping_mul(factor).wrapping_mul(100)
}

pub fn result_list_sum(words: impl IntoIterator<Item = u32>) -> i32 {
    words.into_iter().fold(0i32, |sum, w| sum.wrapping_add(w as i32))
}

pub fn geotag_key(track: u32, id: u32) -> u64 {
    (u64::from(id) << 32).wrapping_add(u64::from(track).wrapping_mul(10_000_000_000))
}

impl Profile {
    pub fn collect_geotag(&mut self, track: u32, g: &Geotag) -> Option<i64> {
        let key = geotag_key(track, g.id);
        if !self.collected_geotags.insert(key) {
            return None;
        }
        let value = pickup_value(g.level, g.quality);
        let earned = value as u32;
        self.add_persistent_stat(STAT_GEOCACHE_TOTAL_EARNINGS, earned);
        self.add_persistent_stat(STAT_GEOCACHE_COLLECTED_BY_PLAYER_EARNINGS, earned);
        self.add_persistent_stat(STAT_GEOCACHE_NUM_COLLECTED, 1);
        self.add_persistent_stat(STAT_GEOCACHE_NUM_COLLECTED_FROM_FRIEND, 0);
        Some(self.pay_geotag(value))
    }

    pub fn pay_geotag(&mut self, value: i32) -> i64 {
        // PORT(choice): the sum is 64-bit (the balance has no cap, `Profile::add_credits`), so a value never wraps it:
        // only a negative value larger than the balance pays −BILL. The console's sum is a 32-bit `add.` (the 32-bit
        // mode's CR0): BILL (0x824A7910, the attribute's word, 0 without it) plus a value that takes it past 2³¹ − 1
        // wrapped below 0, and the pickup took the balance back to 0 (`neg` at 0x82440268).
        let bill = self.credits();
        let value = i64::from(value);
        let amount = if bill.saturating_add(value) < 0 { bill.saturating_neg() } else { value };
        self.add_credits(amount, true);
        amount
    }

    pub fn geotag_placed(&self, track: u32, id: u32) -> bool {
        !self.collected_geotags.contains(&geotag_key(track, id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_double_per_level_and_scale_with_quality() {
        assert_eq!(pickup_value(1, 0), 200);
        assert_eq!(pickup_value(5, 1), 6400);
        assert_eq!(pickup_value(11, 4), 1_024_000);
        assert_eq!(geotag_key(0, 7), 7 << 32);
        assert_eq!(geotag_key(1, 0), 10_000_000_000);
    }

    #[test]
    fn hostile_levels_and_qualities_wrap_as_the_console_does() {
        const MAX: u32 = u32::MAX;
        let expected: [(u32, [i32; 3]); 9] = [
            (0, [100, 200, 0]),
            (1, [200, 400, 0]),
            (30, [0, 0, 0]),
            (31, [0, 0, 0]),
            (32, [0, 0, 0]),
            (127, [-100, -200, 0]),
            (128, [-100, -200, 0]),
            (255, [-100, -200, 0]),
            (MAX, [-100, -200, 0]),
        ];
        for (level, values) in expected {
            for (quality, value) in [0, 1, MAX].into_iter().zip(values) {
                assert_eq!(pickup_value(level, quality), value, "level {level}, quality {quality}");
            }
        }
        assert_eq!(pickup_value(29, 0), i32::MIN);
        assert_eq!(pickup_value(25, 0), -939_524_096);
        assert_eq!(pickup_value(24, 0), 1_677_721_600);
        assert_eq!(pickup_value(0, 21_474_836), -2_147_483_596);
        assert_eq!(pickup_value(0, 0x7FFF_FFFF), 0);
        assert_eq!(pickup_value(127, 0x7FFF_FFFE), 100);
        for level in 0..=1100u32 {
            let want = match level {
                0..=30 => (1i32 << level).wrapping_mul(100),
                31..=62 => 0,
                _ => -100,
            };
            assert_eq!(pickup_value(level, 0), want, "level {level}");
        }
        assert_eq!(pickup_value((1 << 24) + 1, 1), -200);
    }

    #[test]
    fn the_results_sum_wraps_in_32_bits() {
        assert_eq!(result_list_sum([100, 200]), 300);
        assert_eq!(result_list_sum([pickup_value(127, 0) as u32]), -100);
        assert_eq!(result_list_sum([0x8000_0000, 0x8000_0000]), 0);
        assert_eq!(result_list_sum([i32::MAX as u32, 1]), i32::MIN);
        assert_eq!(result_list_sum(std::iter::empty()), 0);
    }

    #[test]
    fn the_payment_adds_without_a_cap_and_the_stats_add_the_word() {
        let g = |id, level, quality| Geotag { id, quality, level, position: [0.0; 3] };
        let stat = |p: &Profile| p.persistent_stat(STAT_GEOCACHE_TOTAL_EARNINGS);
        let mut p = Profile::new();
        p.add_credits(i64::from(i32::MAX) - 4500, false);
        assert_eq!(p.credits(), i64::from(i32::MAX));
        assert_eq!(p.collect_geotag(9, &g(1, 1, 0)), Some(200));
        assert_eq!((p.credits(), stat(&p)), (i64::from(i32::MAX) + 200, 200));
        let mut p = Profile::new();
        p.add_credits(i64::from(u32::MAX) - 4500, false);
        assert_eq!(p.collect_geotag(9, &g(1, 1, 0)), Some(200));
        assert_eq!(p.credits(), i64::from(u32::MAX) + 200);
        p.add_credits(i64::MAX, false);
        assert_eq!(p.collect_geotag(9, &g(2, 1, 0)), Some(200));
        assert_eq!(p.credits(), i64::MAX);
        let mut p = Profile::new();
        assert_eq!(p.collect_geotag(9, &g(2, 127, 0)), Some(-100));
        assert_eq!((p.credits(), stat(&p)), (4400, 0xFFFF_FF9C));
        assert_eq!(p.collect_geotag(9, &g(3, 127, 99)), Some(-4400));
        assert_eq!((p.credits(), stat(&p)), (0, u32::MAX));
        let mut p = Profile::new();
        assert_eq!(p.collect_geotag(9, &g(4, 0, 21_474_836)), Some(-4500));
        assert_eq!((p.credits(), stat(&p)), (0, 2_147_483_700));
        let mut p = Profile::new();
        assert_eq!(p.collect_geotag(9, &g(5, 32, 7)), Some(0));
        assert_eq!((p.credits(), stat(&p), p.persistent_stat(STAT_GEOCACHE_NUM_COLLECTED)), (4500, 0, 1));
    }

    #[test]
    fn the_online_set_gives_up_its_smallest_id_when_full() {
        let mut set = OnlineGeotags::from_saved([0, 5, 3, 5]);
        assert_eq!(set.keys(), vec![3, 5]);
        set.insert(0);
        assert_eq!(set.len(), 2);
        let mut full = OnlineGeotags::from_saved(1..=ONLINE_GEOTAGS as u64);
        assert_eq!(full.len(), ONLINE_GEOTAGS);
        full.insert(500);
        assert_eq!(full.len(), ONLINE_GEOTAGS);
        assert!(full.contains(1));
        full.insert(2_000);
        assert_eq!(
            (full.len(), full.contains(1), full.contains(2), full.contains(2_000)),
            (ONLINE_GEOTAGS, false, true, true)
        );
        let mut low = OnlineGeotags::from_saved(10..10 + ONLINE_GEOTAGS as u64);
        low.insert(1);
        assert_eq!((low.contains(1), low.contains(10), low.len()), (true, false, ONLINE_GEOTAGS));
    }

    #[test]
    fn a_geotag_pays_once() {
        let mut p = Profile::new();
        let g = Geotag { id: 3, quality: 2, level: 4, position: [0.0; 3] };
        assert_eq!(p.collect_geotag(9, &g), Some(4800));
        assert_eq!((p.credits(), p.earned()), (4500 + 4800, 4800));
        assert_eq!(p.collect_geotag(9, &g), None);
        assert!(!p.geotag_placed(9, 3) && p.geotag_placed(9, 4));
    }

    #[test]
    fn a_pickup_counts_in_the_stats_while_they_are_writeable() {
        let mut p = Profile::new();
        let g = |id| Geotag { id, quality: 1, level: 5, position: [0.0; 3] };
        assert_eq!(p.collect_geotag(9, &g(1)), Some(6400));
        assert_eq!(p.collect_geotag(9, &g(2)), Some(6400));
        let stats = |p: &Profile| {
            [
                STAT_GEOCACHE_TOTAL_EARNINGS,
                STAT_GEOCACHE_COLLECTED_BY_PLAYER_EARNINGS,
                STAT_GEOCACHE_NUM_COLLECTED,
                STAT_GEOCACHE_NUM_COLLECTED_FROM_FRIEND,
            ]
            .map(|s| p.persistent_stat(s))
        };
        assert_eq!(stats(&p), [12800, 12800, 2, 0]);
        assert!(p.stats.records.contains_key(&ssx_formats::attrib::fnv1(b"GeoCacheNumCollectedFromFriend")));
        p.stats.writeable = false;
        assert_eq!(p.collect_geotag(9, &g(3)), Some(6400));
        assert_eq!((stats(&p), p.credits()), ([12800, 12800, 2, 0], 4500 + 3 * 6400));
    }
}
