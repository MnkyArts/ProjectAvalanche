use super::BLOCK;
use crate::sfx_dsp::{self as dsp, RATE};

// PORT(choice): a package's song through its remix (Harmony) is held to the level it has with the remix off. The
// remix's effects raise the music (carving by 4 dB, its plain path by 1.7 dB) and the music bus's compressor takes that
// back from the game's songs, but a package's song takes a fixed gain there (`SCRIPT_GAIN_DB`) and would come up over
// the game's sounds. The levels in (`INTO`) and out (`OUT_OF`) are followed the same way, so a song's loud and quiet
// parts pass as they are, and an effect that lowers it is left alone. `OFF_RATIO` is the level out over the level in
// with the remix off, measured (0.2173 / 0.2898). The console has no packages' songs.
const INTO: &str = "Script Remix On Off Submix";
const OUT_OF: &str = "Script FinalMerge";
const OFF_RATIO: f32 = 0.75;

const RISE: f32 = 0.01;
const FALL: f32 = 0.3;
const GAIN_DOWN: f32 = 0.02;
const GAIN_UP: f32 = 0.15;
const SILENT: f32 = 1e-9;

fn toward(from: f32, to: f32, secs: f32) -> f32 {
    from + (to - from) * (1.0 - (-(BLOCK as f32) / (secs * RATE)).exp())
}

fn follow(level: &mut f32, buf: &[Vec<f32>]) {
    let p = buf.iter().flatten().map(|x| x * x).sum::<f32>() / BLOCK as f32;
    *level = toward(*level, p, if p > *level { RISE } else { FALL });
}

#[derive(Debug)]
pub(super) struct SongLevel {
    dry: f32,
    wet: f32,
    gain: f32,
}

impl SongLevel {
    pub(super) fn new() -> Self {
        Self { dry: 0.0, wet: 0.0, gain: 1.0 }
    }

    pub(super) fn submix(&mut self, name: &str, buf: &mut [Vec<f32>]) {
        if name == INTO {
            follow(&mut self.dry, buf);
        } else if name == OUT_OF {
            follow(&mut self.wet, buf);
            self.hold(buf);
        }
    }

    fn hold(&mut self, buf: &mut [Vec<f32>]) {
        let want = if self.wet > SILENT && self.dry > SILENT {
            (OFF_RATIO * (self.dry / self.wet).sqrt()).min(1.0)
        } else {
            self.gain
        };
        let last = self.gain;
        self.gain = toward(last, want, if want < last { GAIN_DOWN } else { GAIN_UP });
        buf.iter_mut().for_each(|c| dsp::apply_gain(c, last, self.gain));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(secs: f32) -> usize {
        (secs * RATE) as usize / BLOCK
    }

    fn run(l: &mut SongLevel, level: impl Fn(usize) -> f32, remix: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|k| {
                let mut dry = vec![vec![level(k); BLOCK]; 2];
                l.submix(INTO, &mut dry);
                let mut wet = vec![vec![level(k) * remix; BLOCK]; 2];
                l.submix(OUT_OF, &mut wet);
                wet[0][BLOCK - 1]
            })
            .collect()
    }

    #[test]
    fn a_songs_level_is_held_while_the_remix_raises_it() {
        let mut l = SongLevel::new();
        let out = run(&mut l, |_| 0.1, 1.5, blocks(1.0));
        assert!((out.last().unwrap() - 0.075).abs() < 0.001, "{:?}", out.last());
        let mut l = SongLevel::new();
        let out = run(&mut l, |_| 0.1, 0.3, blocks(1.0));
        assert!(out.iter().all(|x| (x - 0.03).abs() < 1e-6));
    }

    #[test]
    fn a_songs_own_beats_do_not_move_the_gain() {
        let mut l = SongLevel::new();
        let beat = |k: usize| if k % 94 < 20 { 0.4 } else { 0.05 };
        run(&mut l, beat, 1.2, blocks(2.0));
        let out = run(&mut l, beat, 1.2, 94);
        for (k, x) in out.iter().enumerate() {
            assert!((x / beat(k) - OFF_RATIO).abs() < 0.01, "{k}: {}", x / beat(k));
        }
    }
}
