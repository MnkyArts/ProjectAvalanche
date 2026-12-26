use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::sfx_aems::MIXER_RATE;
use crate::sfx_bus::CorePlugin;
use crate::sfx_dsp::{self, Resampler};

pub const BUS: &str = "Cinematic_BUS";
pub const VOICE: &str = "RWMovie Voice";
pub const PLUGINS: [&[u8; 4]; 5] = [b"PPl0", b"Rch0", b"Rsp0", b"Pau0", b"Sen0"];
pub const MOVIE_SOURCE: u32 = u32::MAX - 1;

pub struct MovieAudio {
    pub channels: usize,
    pub rate: u32,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    queue: VecDeque<f32>,
    finished: bool,
    stopped: bool,
    paused: bool,
    played: u64,
    heard_ns: u64,
    attached: bool,
    started: bool,
    fade: Option<(u64, u64)>,
    pos: Resampler,
}

impl MovieAudio {
    pub fn new(channels: usize, rate: u32) -> Arc<Self> {
        Arc::new(Self { channels: channels.max(1), rate: rate.max(1), state: Mutex::new(State::default()) })
    }

    pub fn set_paused(&self, paused: bool) {
        self.state().paused = paused;
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn push(&self, frames: &[f32]) {
        self.state().queue.extend(frames);
    }

    pub fn finish(&self) {
        self.state().finished = true;
    }

    pub fn stop(&self) {
        self.state().stopped = true;
    }

    // PORT(choice): the port's intro (`ssx-bevy` `shell/game_mode/intro.rs`) fades its sound out with its picture when
    // the menu takes over; the game's movie voice has a volume setter (0x828B2DA0) that nothing calls, and its movies
    // end at their last packet or are stopped at once.
    pub fn fade_out(&self, seconds: f32) {
        let mut s = self.state();
        if s.fade.is_none() {
            let frames = (f64::from(seconds.max(0.0)) * f64::from(MIXER_RATE)).round() as u64;
            s.fade = Some((frames.max(1), 0));
        }
    }

    pub fn attach(&self) {
        self.state().attached = true;
    }

    pub fn attached(&self) -> bool {
        self.state().attached
    }

    pub fn stopped(&self) -> bool {
        self.state().stopped
    }

    pub fn queued_frames(&self) -> usize {
        self.state().queue.len() / self.channels
    }

    pub fn played_seconds(&self) -> Option<f64> {
        let s = self.state();
        s.started.then(|| s.played as f64 / f64::from(self.rate))
    }

    pub fn audible_seconds(&self) -> Option<f64> {
        let s = self.state();
        let ahead = match s.heard_ns {
            0 => 0.0,
            at => Duration::from_nanos(at).saturating_sub(super::output::stats::epoch().elapsed()).as_secs_f64(),
        };
        s.started.then(|| (s.played as f64 / f64::from(self.rate) - ahead).max(0.0))
    }

    pub fn is_over(&self) -> bool {
        let s = self.state();
        s.stopped || (s.finished && s.queue.len() < self.channels)
    }

    pub fn fill(&self, pitch: f32, out: &mut [Vec<f32>]) -> bool {
        let ch = self.channels;
        let mut s = self.state();
        if s.stopped {
            return false;
        }
        if s.paused {
            out.iter_mut().for_each(|c| c.fill(0.0));
            return true;
        }
        s.started = true;
        let n = out.first().map_or(0, Vec::len);
        let step = Resampler::step(pitch * self.rate as f32 / MIXER_RATE as f32);
        let mut probe = s.pos.clone();
        for _ in 0..n {
            probe.advance(step);
        }
        let need = probe.index as usize + 1;
        let have = s.queue.len() / ch;
        if have < need && !s.finished {
            out.iter_mut().for_each(|c| c.fill(0.0));
            return true;
        }
        let mut native = vec![vec![0.0f32; n]; ch];
        let frame = |q: &VecDeque<f32>, i: usize, c: usize| q.get(i * ch + c).copied().unwrap_or(0.0);
        for k in 0..n {
            let i = s.pos.index as usize;
            for (c, dst) in native.iter_mut().enumerate() {
                dst[k] = s.pos.sample(frame(&s.queue, i, c), frame(&s.queue, i + 1, c));
            }
            s.pos.advance(step);
        }
        let used = (s.pos.index as usize).min(have);
        s.queue.drain(..used * ch);
        s.pos.index -= used as u64;
        s.played += used as u64;
        s.heard_ns = super::output::heard_after(n);
        let conv = if out.len() == ch { native } else { sfx_dsp::rechannel(&native, out.len()) };
        for (o, c) in out.iter_mut().zip(conv) {
            o.copy_from_slice(&c);
        }
        if let Some((frames, done)) = s.fade {
            for (k, gain) in (0..n as u64).map(|k| (k, 1.0 - (done + k + 1) as f32 / frames as f32)) {
                for c in out.iter_mut() {
                    c[k as usize] *= gain.max(0.0);
                }
            }
            let done = done + n as u64;
            s.fade = Some((frames, done));
            if done >= frames {
                s.stopped = true;
                return false;
            }
        }
        !(s.finished && s.queue.len() < ch)
    }

    pub fn plugins(&self) -> Vec<CorePlugin> {
        PLUGINS.iter().map(|f| CorePlugin { fourcc: **f, channels: self.channels, ctor: Vec::new() }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preroll_keeps_the_first_samples_and_clock_until_video_is_ready() {
        let audio = MovieAudio::new(1, 48_000);
        audio.set_paused(true);
        audio.push(&[0.25; 20]);
        audio.finish();
        let mut out = vec![vec![1.0; 256]];
        assert!(audio.fill(1.0, &mut out));
        assert!(out[0].iter().all(|&v| v == 0.0));
        assert_eq!(audio.played_seconds(), None);
        assert_eq!(audio.queued_frames(), 20);
        audio.set_paused(false);
        assert!(!audio.fill(1.0, &mut out));
        assert_eq!(audio.played_seconds(), Some(20.0 / 48_000.0));
        assert!(audio.is_over());
    }

    #[test]
    fn clock_waits_for_mixer_and_holds_during_packet_underrun() {
        let audio = MovieAudio::new(2, 48_000);
        assert_eq!(audio.played_seconds(), None);
        audio.push(&vec![0.25; 128 * 2]);
        let mut out = vec![vec![1.0; 256]; 2];
        assert!(audio.fill(1.0, &mut out));
        assert_eq!(audio.played_seconds(), Some(0.0));
        assert_eq!(audio.queued_frames(), 128);
        assert!(out.iter().flatten().all(|&x| x == 0.0));
        audio.push(&vec![0.25; 129 * 2]);
        assert!(audio.fill(1.0, &mut out));
        assert_eq!(audio.played_seconds(), Some(256.0 / 48_000.0));
        assert_eq!(audio.queued_frames(), 1);
        assert!(audio.fill(1.0, &mut out));
        assert_eq!(audio.played_seconds(), Some(256.0 / 48_000.0));
    }

    #[test]
    fn clock_counts_source_frames_not_pitched_output_frames() {
        let audio = MovieAudio::new(1, 48_000);
        audio.push(&vec![0.25; 513]);
        let mut out = vec![vec![0.0; 256]];
        assert!(audio.fill(2.0, &mut out));
        assert_eq!(audio.played_seconds(), Some(512.0 / 48_000.0));
        assert_eq!(audio.queued_frames(), 1);
    }

    #[test]
    fn a_fade_out_ramps_to_silence_and_ends_the_voice() {
        let audio = MovieAudio::new(1, MIXER_RATE);
        audio.push(&vec![1.0; 4096]);
        audio.fade_out(512.0 / MIXER_RATE as f32);
        let mut out = vec![vec![0.0; 256]];
        assert!(audio.fill(1.0, &mut out));
        assert!((out[0][0] - (1.0 - 1.0 / 512.0)).abs() < 1e-6 && (out[0][255] - 0.5).abs() < 1e-6);
        assert!(out[0].windows(2).all(|w| w[1] < w[0]));
        audio.fade_out(10.0);
        assert!(!audio.fill(1.0, &mut out), "the second call keeps the first fade");
        assert!(out[0][255].abs() < 1e-6 && (out[0][0] - (0.5 - 1.0 / 512.0)).abs() < 1e-6);
        assert!(audio.stopped() && audio.is_over());
        assert!(!audio.fill(1.0, &mut out));
    }

    #[test]
    fn final_packet_does_not_count_padding_and_stop_holds_clock() {
        let audio = MovieAudio::new(1, 48_000);
        audio.push(&[0.25; 20]);
        audio.finish();
        let mut out = vec![vec![0.0; 256]];
        assert!(!audio.fill(1.0, &mut out));
        assert_eq!(audio.played_seconds(), Some(20.0 / 48_000.0));
        assert!(audio.is_over());
        audio.stop();
        assert!(!audio.fill(1.0, &mut out));
        assert_eq!(audio.played_seconds(), Some(20.0 / 48_000.0));
    }
}
