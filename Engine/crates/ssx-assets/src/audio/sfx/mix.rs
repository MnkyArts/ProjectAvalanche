use super::*;

pub trait MusicSource: Send {
    fn render(&mut self, out: &mut [f32]);

    fn render_pathfinder(&mut self, out: &mut [f32]) {
        out.fill(0.0);
    }

    fn render_script(&mut self, out: &mut [f32]) {
        out.fill(0.0);
    }

    fn script_part(&self) -> bool {
        false
    }

    fn finished(&self) -> bool {
        false
    }

    fn script_song(&self) -> bool {
        false
    }
}

pub struct OutputMix {
    pub music: Option<Box<dyn MusicSource>>,
    pub music_tail: Option<Box<dyn MusicSource>>,
    music_rate: u32,
    resamplers: [crate::sfx_mixer::StreamResampler; 4],
    pub sfx: Option<SfxEngine>,
    pub music_volume: f32,
    pub sfx_volume: f32,
    pub remix_event_type: i32,
    pub swapped: bool,
    scratch: Vec<f32>,
}

impl OutputMix {
    pub fn new(music: Option<Box<dyn MusicSource>>, music_rate: u32, sfx: Option<SfxEngine>) -> Self {
        Self {
            music,
            music_tail: None,
            music_rate,
            resamplers: std::array::from_fn(|_| {
                crate::sfx_mixer::StreamResampler::new(music_rate, crate::sfx_aems::MIXER_RATE)
            }),
            sfx,
            music_volume: 1.0,
            sfx_volume: 1.0,
            remix_event_type: 1,
            swapped: false,
            scratch: Vec::new(),
        }
    }

    pub fn music_rate(&self) -> u32 {
        self.music_rate
    }

    pub fn render(&mut self, out: &mut [f32]) {
        self.render_channels(out, 2);
    }

    pub fn render_channels(&mut self, out: &mut [f32], channels: usize) {
        out.fill(0.0);
        if self.music_tail.as_ref().is_some_and(|t| t.finished()) {
            self.music_tail = None;
        }
        if let Some(sfx) = self.sfx.as_mut() {
            sfx.set_trims(self.sfx_volume, self.music_volume);
            sfx.script_song = self.music.as_ref().is_some_and(|m| m.script_song());
            sfx.mixer.set_music(self.music.is_some() || self.music_tail.is_some());
            let script = [&self.music, &self.music_tail].into_iter().flatten().any(|m| m.script_part());
            sfx.set_script_music(script);
            sfx.mixer.sources.music = self.music.take();
            sfx.mixer.sources.music_tail = self.music_tail.take();
            sfx.mixer.sources.music_rate = self.music_rate;
            if channels == crate::sfx_bus::DAC_CHANNELS {
                sfx.render_dac(out);
            } else {
                sfx.render(out);
            }
            self.music = sfx.mixer.sources.music.take();
            self.music_tail = sfx.mixer.sources.music_tail.take();
            return;
        }
        if channels != 2 {
            let mut stereo = vec![0.0f32; out.len() / channels * 2];
            self.render_channels(&mut stereo, 2);
            for (o, s) in out.chunks_exact_mut(channels).zip(stereo.as_chunks::<2>().0) {
                (o[0], o[1]) = (s[0], s[1]);
            }
            return;
        }
        let [r0, r1, r2, r3] = &mut self.resamplers;
        let (scratch, volume) = (&mut self.scratch, self.music_volume);
        for (m, (musicbox, pathfinder)) in [(&mut self.music, (r0, r2)), (&mut self.music_tail, (r1, r3))] {
            let Some(m) = m.as_mut() else { continue };
            scratch.resize(out.len(), 0.0);
            musicbox.render(scratch, &mut |b| {
                m.render(b);
                if m.script_part() {
                    let mut script = vec![0.0; b.len()];
                    m.render_script(&mut script);
                    b.iter_mut().zip(&script).for_each(|(o, x)| *o += x);
                }
            });
            for (o, x) in out.iter_mut().zip(scratch.iter()) {
                *o += x * volume;
            }
            pathfinder.render(scratch, &mut |b| m.render_pathfinder(b));
            for (o, x) in out.iter_mut().zip(scratch.iter()) {
                *o += x * volume;
            }
        }
    }
}
