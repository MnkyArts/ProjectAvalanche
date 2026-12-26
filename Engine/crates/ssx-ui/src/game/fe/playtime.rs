use std::sync::OnceLock;
use std::time::Instant;

pub const TIME_BASE_HZ: u64 = 49_875_000;

const HALF: f32 = f32::from_bits(0x3EFF_FEB0);

fn ms_scale() -> f32 {
    (1.0_f32 / TIME_BASE_HZ as f32) * 1000.0
}

fn to_f64(v: u64) -> f64 {
    let cut = (u64::BITS - v.leading_zeros()).saturating_sub(f64::MANTISSA_DIGITS);
    ((v >> cut) << cut) as f64
}

// PORT(choice): the time base is the PC's monotonic clock (`Instant`) since its first reading in the process, counted
// at the console's 49 875 000 ticks per second; the console reads the processor's time base register (`mftb`).
pub fn time_base() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let ns = EPOCH.get_or_init(Instant::now).elapsed().as_nanos();
    u64::try_from(ns.saturating_mul(u128::from(TIME_BASE_HZ)) / 1_000_000_000).unwrap_or(u64::MAX)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stopwatch {
    start: Option<u64>,
    total: u64,
}

impl Stopwatch {
    pub fn loaded(ms: u32) -> Self {
        let ticks = (f64::from(ms) as f32 / ms_scale()) + HALF;
        Stopwatch { start: None, total: ticks as i64 as u64 }
    }

    pub fn start(&mut self, tb: u64) {
        if self.start.is_none() {
            self.start = Some(tb);
        }
    }

    pub fn stop(&mut self, tb: u64) {
        if let Some(s) = self.start.take() {
            self.total = self.total.wrapping_sub(s).wrapping_add(tb);
        }
    }

    pub fn running(&self) -> bool {
        self.start.is_some()
    }

    pub fn elapsed_ms(&self, tb: u64) -> u64 {
        let ticks = self.start.map_or(self.total, |s| self.total.wrapping_add(tb.wrapping_sub(s)));
        ms_scale().mul_add(to_f64(ticks) as f32, HALF) as i64 as u64
    }

    pub fn saved(&self, tb: u64) -> u32 {
        self.elapsed_ms(tb) as u32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Playtime {
    pub watch: Stopwatch,
    latch: bool,
}

impl Playtime {
    pub fn race_start(&mut self, tb: u64) {
        if !self.latch {
            self.watch.start(tb);
            self.latch = true;
        }
    }

    pub fn race_end(&mut self, tb: u64) {
        self.watch.stop(tb);
        self.latch = false;
    }

    pub fn meta_update(&mut self, paused: bool, tb: u64) {
        if paused {
            self.watch.stop(tb);
        } else if self.latch {
            self.watch.start(tb);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: u64 = TIME_BASE_HZ;

    #[test]
    fn the_watch_counts_milliseconds_of_the_time_base() {
        assert_eq!(ms_scale().to_bits(), 0x37A8_3151);
        let mut w = Stopwatch::default();
        assert_eq!(w.elapsed_ms(5 * SECOND), 0, "a new watch is stopped at zero");
        w.start(100);
        assert!(w.running());
        assert_eq!(w.elapsed_ms(100 + SECOND), 1000, "the running stretch counts");
        w.start(100 + SECOND);
        assert_eq!(w.elapsed_ms(100 + 2 * SECOND), 2000, "a second start keeps the first");
        w.stop(100 + 2 * SECOND);
        w.stop(100 + 9 * SECOND);
        assert_eq!(w.elapsed_ms(100 + 9 * SECOND), 2000, "a stopped watch keeps its total");
        w.start(200 * SECOND);
        assert_eq!(w.elapsed_ms(3800 * SECOND), 3_602_000);
    }

    #[test]
    fn a_saved_time_resumes_in_single_precision() {
        for ms in [0, 1, 999, 1000, 65_535, 3_600_000, 4_000_000] {
            let w = Stopwatch::loaded(ms);
            assert!(!w.running());
            assert_eq!(w.saved(12_345), ms, "{ms} ms");
        }
        assert_eq!(Stopwatch::loaded(1).total, 49_875);
        assert_eq!(Stopwatch::loaded(38_658_224).total, 1_928_078_950_400);
        assert_eq!(Stopwatch::loaded(38_658_224).saved(0), 38_658_224);
        assert_eq!(Stopwatch::loaded(8_380_049).saved(0), 8_380_050);
        let w = Stopwatch::loaded(u32::MAX);
        assert_eq!((w.total, w.elapsed_ms(0), w.saved(0)), (214_211_493_888_000, 1 << 32, 0));
        let mut w = Stopwatch::loaded(1000);
        w.start(7);
        assert_eq!(w.saved(7 + SECOND / 2), 1500, "a loaded watch runs on from its total");
    }

    #[test]
    fn the_ticks_become_a_double_cut_to_53_bits() {
        assert_eq!(to_f64(0), 0.0);
        assert_eq!(to_f64((1 << 53) - 1), ((1_u64 << 53) - 1) as f64);
        assert_eq!(to_f64((1 << 54) + 3), (1_u64 << 54) as f64, "rounding would give 2^54 + 4");
        assert_eq!(to_f64(u64::MAX), (u64::MAX - 0x7FF) as f64);
    }

    #[test]
    fn the_watch_runs_from_the_race_start_to_its_end_but_not_paused() {
        let mut p = Playtime::default();
        p.meta_update(false, 0);
        assert!(!p.watch.running(), "no latch, no start");
        p.race_start(SECOND);
        assert!(p.watch.running());
        p.meta_update(true, 3 * SECOND);
        assert!(!p.watch.running(), "paused");
        assert_eq!(p.watch.elapsed_ms(10 * SECOND), 2000);
        p.meta_update(false, 10 * SECOND);
        assert!(p.watch.running(), "the pause's end with the latch");
        p.race_start(11 * SECOND);
        assert_eq!(p.watch.elapsed_ms(12 * SECOND), 4000, "a start with the latch set changes nothing");
        p.race_end(12 * SECOND);
        p.meta_update(false, 20 * SECOND);
        assert!(!p.watch.running());
        assert_eq!(p.watch.saved(30 * SECOND), 4000);
        p.race_start(40 * SECOND);
        assert_eq!(p.watch.saved(41 * SECOND), 5000, "the next race adds to the total");
    }
}
