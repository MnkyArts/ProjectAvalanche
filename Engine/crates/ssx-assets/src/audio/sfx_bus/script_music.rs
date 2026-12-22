use ssx_formats::ptch::VoiceV1;

use super::*;

pub const SCRIPT_VOICE: &str = "Script_Music";
pub const SCRIPT_SUBMIX: &str = "Script_MusicSubmix";
pub const SCRIPT_BYPASS: &str = "Script_Music_Bypass";
pub const SCRIPT_MASTER: &str = "Script_Music_Master_BUS";
pub const SCRIPT_REMIX: &str = "Script ";

const BYPASS_LEVEL: u8 = 14;
const BYPASS_GAIN: f64 = 0.75;

// PORT(choice): a package's song (the scripts' music player and `playMusic`) is not compressed by its own loudness:
// where the compressor of `Music_Master_BUS` (threshold -30 dB, ratio 16, attack 0.1 s, release 1.04 s) has no side
// chain and follows the music itself, the copy of that bus the songs go through takes this gain, with the same attack
// and release; with the side chain fed (the speech bus, all through a ride) it takes the gain the game's music takes.
// -11 dB is what the compressor takes off the disc's own songs there: 40 s of each of the 36 songs of the disc's
// MusicBox, remix off, -7.8 to -13.8 dB, mean -10.7, median -10.9 (The Big Pink "Stay Gold" -11.5, Run-DMC "It's
// Tricky" -13.8, Noisia "Machine Gun" -7.9), so a song keeps its own dynamics at the loudness the disc's songs have.
// The console has no packages and no scripts' songs.
pub const SCRIPT_GAIN_DB: f64 = -11.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Key {
    #[default]
    Own,
    // PORT(choice): the game's music is compressed as it was while the packages' songs went through its bus: in a
    // crossfade it gives way by the fade alone (a compressor that heard it alone would take the fade back, ratio 16),
    // and after a song it comes back at the gain the song left (the compressor would have let go in the silence: 11 dB
    // too loud for its attack of 0.1 s). The console has no packages' songs.
    WithSongs,
    Fixed(f32),
}

fn sends_into(def: &VoiceV1) -> Option<&str> {
    let send = def.plugins.iter().position(|p| &p.fourcc == b"Sen0")?;
    def.links.iter().find(|l| usize::from(l.plugin) == send).map(|l| l.target.as_str())
}

impl Graph {
    fn music_buses(&self) -> Option<(String, String)> {
        let voice = self.set.voices.get("music_voice_patch")?.modules.iter().find_map(|m| match &m.kind {
            ModuleV1Kind::Voice(v) => Some(v),
            _ => None,
        })?;
        let submix = sends_into(voice)?;
        let master = sends_into(self.bus_def(submix)?)?;
        Some((submix.to_string(), master.to_string()))
    }

    pub fn add_script_music(&mut self, source: u32) -> Option<usize> {
        let (submix, master) = self.music_buses()?;
        let master = self.script_master(&master)?;
        let bypass = match self.submix_input(SCRIPT_BYPASS) {
            Some(input) => input,
            None => {
                let plugins = [b"Sub0", b"Sen0"].map(|f| CorePlugin { fourcc: *f, channels: 1, ctor: Vec::new() });
                let (slot, input) = self.add_core_voice(SCRIPT_BYPASS, BYPASS_LEVEL, &plugins);
                self.set_send_target(slot, 1, Some(master));
                self.set_plugin_attr(slot, 1, 0, BYPASS_GAIN);
                input?
            }
        };
        let submix = match self.submix_input(SCRIPT_SUBMIX) {
            Some(input) => input,
            None => {
                let slot = self.copy_bus(&submix, SCRIPT_SUBMIX)?;
                self.redirect_voice_send(slot, Some(bypass));
                self.submix_input(SCRIPT_SUBMIX)?
            }
        };
        let plugins = [b"SnP1", b"Sen0"].map(|f| CorePlugin { fourcc: *f, channels: 2, ctor: Vec::new() });
        let (slot, _) = self.add_core_voice(SCRIPT_VOICE, 1, &plugins);
        self.set_voice_source(slot, Some(source));
        self.set_send_target(slot, 1, Some(submix));
        Some(slot)
    }

    fn script_master(&mut self, master: &str) -> Option<usize> {
        if self.submix_input(SCRIPT_MASTER).is_none() {
            let from = self.voices.iter().position(|v| v.as_ref().is_some_and(|v| v.name == master))?;
            let slot = self.copy_bus(master, SCRIPT_MASTER)?;
            let fader = |v: &MixVoice| {
                let p = v.plugins.iter().find(|p| &p.fourcc == b"GaF0")?;
                let Stage::Fader { fade } = &p.stage else { return None };
                Some((p.attrs.clone(), *fade))
            };
            let at = self.voices[from].as_ref().and_then(fader);
            if let Some(p) = self.voices[slot].as_mut()?.plugins.iter_mut().find(|p| &p.fourcc == b"GaF0")
                && let Some((attrs, fade)) = at
            {
                p.attrs = attrs;
                p.stage = Stage::Fader { fade };
            }
        }
        for v in self.voices.iter_mut().flatten() {
            let copy = v.name == SCRIPT_MASTER;
            if !copy && v.name != master {
                continue;
            }
            for p in &mut v.plugins {
                if let Stage::Compressor { state, key, .. } = &mut p.stage {
                    *key = Key::WithSongs;
                    if copy {
                        *state = dsp::Compressor::default();
                        *key = Key::Fixed(10f64.powf(SCRIPT_GAIN_DB / 20.0) as f32);
                    }
                }
            }
        }
        self.submix_input(SCRIPT_MASTER)
    }
}

#[cfg(test)]
mod tests {
    use ssx_formats::ptch::{BindingV1, LinkV1, ModuleV1, PluginV1};

    use super::*;

    const MUSIC: u32 = 1;
    const SONG: u32 = 2;
    const SPEECH: u32 = 3;

    #[derive(Default)]
    struct Levels([f32; 4]);

    impl SourceHost for Levels {
        fn fill(&mut self, source: u32, _: f32, out: &mut [Vec<f32>]) -> bool {
            out.iter_mut().for_each(|c| c.fill(self.0[source as usize]));
            true
        }
    }

    const COMPRESSOR: [(&str, f32); 4] = [("T", -30.0), ("R", 16.0), ("A", 0.1), ("L", 1.0435)];

    fn voice(name: &str, level: u8, plugins: &[&[u8; 4]], links: &[(u8, &str)]) -> ModuleV1 {
        let bind = |k: usize| BindingV1 { variable: COMPRESSOR[k].0.into(), kind: 0, plugin: 2, index: k as u8 };
        let compressor = plugins.get(2) == Some(&b"Co10");
        let kind = ModuleV1Kind::Voice(VoiceV1 {
            unk_0: 1,
            level,
            mute: String::new(),
            gain: String::new(),
            mute_output: String::new(),
            name: name.into(),
            plugins: plugins.iter().map(|f| PluginV1 { fourcc: **f, channels: 2, n_ctor: 0 }).collect(),
            links: links
                .iter()
                .map(|(plugin, target)| LinkV1 {
                    target: (*target).into(),
                    namespace: 1,
                    plugin: *plugin,
                    source_channel: 0,
                    target_channel: 0,
                    channels: 0,
                })
                .collect(),
            priority_mode: 0,
            priority: None,
            channel_vars: Vec::new(),
            params: if compressor { (0..4).map(bind).collect() } else { Vec::new() },
            readbacks: Vec::new(),
            ctor_params: Vec::new(),
        });
        ModuleV1 { offset: 0, fourcc: *b"ACV0", kind }
    }

    fn graph() -> Graph {
        let data = COMPRESSOR.iter().flat_map(|(_, v)| v.to_bits().to_be_bytes()).collect();
        let patch = |name: &str, data: Vec<u8>, modules: Vec<ModuleV1>| PatchV1 {
            name: name.into(),
            variables: Vec::new(),
            data,
            modules,
        };
        let buses = vec![
            voice("Music_Other", 10, &[b"Sub0", b"Sen0"], &[(0, "Music_Other"), (1, "B")]),
            voice("A", 10, &[b"Sub0", b"GaF0", b"Sen0"], &[(0, "A"), (2, "B")]),
            voice("B", 220, &[b"Sub0", b"GaF0", b"Co10", b"Sen0"], &[(0, "B"), (2, "Key"), (3, DAC)]),
        ];
        let music = voice("MusicSource", 0, &[b"SnP1", b"Sen0"], &[(1, "A")]);
        let at = |k: usize| (COMPRESSOR[k].0.to_string(), (4 * k, 0u8));
        let names = [
            ("Global_patch", Names::default()),
            ("buses_patch", Names::new((0..4).map(at).collect())),
            ("music_voice_patch", Names::default()),
        ];
        let set = PatchSet {
            global: patch("g", Vec::new(), Vec::new()),
            buses: patch("buses_patch", data, buses),
            voices: [("music_voice_patch".to_string(), patch("music_voice_patch", Vec::new(), vec![music]))].into(),
            names: names.into_iter().map(|(k, n)| (k.to_string(), n)).collect(),
        };
        let mut g = Graph::new(Arc::new(set));
        g.controller_update(0.0);
        g.add_aems_voice("music_voice_patch", "MusicSource", 2, MUSIC).expect("the music voice");
        g
    }

    fn speech(g: &mut Graph) -> usize {
        let plugins = [b"SnP1", b"Sen0"].map(|f| CorePlugin { fourcc: *f, channels: 2, ctor: Vec::new() });
        let (slot, _) = g.add_core_voice("Speech", 131, &plugins);
        g.set_voice_source(slot, Some(SPEECH));
        let key = g.accs.iter().position(|a| a.key.0 == "Key");
        g.set_send_target(slot, 1, key);
        slot
    }

    fn run(g: &mut Graph, levels: [f32; 4], blocks: usize) -> Vec<f32> {
        let (mut host, mut ended) = (Levels(levels), Vec::new());
        (0..blocks).flat_map(|_| g.process(&mut host, &mut ended)[0].clone()).collect()
    }

    const WAY: f32 = 2.0 * BYPASS_GAIN as f32 * 0.707;
    const OWN: f32 = 0.281_838;

    fn gains(out: &[f32], level: f32) -> Vec<f32> {
        out.iter().map(|x| x / (level * WAY)).collect()
    }

    #[test]
    fn a_packages_song_keeps_its_own_dynamics() {
        for level in [0.02, 0.2, 0.9] {
            let mut g = graph();
            run(&mut g, [0.0; 4], 8);
            g.add_script_music(SONG).expect("the songs' voice");
            for x in gains(&run(&mut g, [0.0, 0.0, level, 0.0], 200), level) {
                assert!((x - OWN).abs() < 1e-5, "level {level}: {x}");
            }
        }
    }

    #[test]
    fn the_games_music_keeps_its_bus_and_its_gain_beside_a_packages_song() {
        let script = [(0.5, 0.0), (0.5, 0.0), (0.25, 0.4), (0.0, 0.8), (0.0, 0.8), (0.5, 0.0), (0.5, 0.0)];
        let play = |apart: bool, shared: bool, game: bool| {
            let mut g = graph();
            let mut slot = None;
            let mut out = Vec::new();
            for (k, (music, song)) in script.iter().enumerate() {
                match (apart && (1..5).contains(&k), slot) {
                    (true, None) => slot = g.add_script_music(SONG),
                    (false, Some(s)) => {
                        g.remove_voice(s);
                        slot = None;
                    }
                    _ => {}
                }
                let music = if game { *music } else { 0.0 } + if shared { song * WAY } else { 0.0 };
                out.extend(run(&mut g, [0.0, music, *song, 0.0], 60));
            }
            out
        };
        let (new, song, before) = (play(true, false, true), play(true, false, false), play(false, true, true));
        let mut checked = 0;
        for (k, ((n, s), b)) in new.iter().zip(&song).zip(&before).enumerate() {
            let (music, song) = script[k / (60 * BLOCK)];
            if music + song == 0.0 {
                continue;
            }
            let was = b * music / (music + song * WAY);
            assert!((n - s - was).abs() < 1e-5, "sample {k}: {} now, {was} before", n - s);
            checked += usize::from(was > 0.01);
        }
        assert!(checked > 5 * 60 * BLOCK / 2, "{checked} samples of the game's music");
    }

    #[test]
    fn a_packages_songs_gain_ramps_to_the_side_chains_and_back() {
        let mut g = graph();
        g.add_script_music(SONG).expect("the songs' voice");
        let levels = |speech: f32| [0.0, 0.0, 0.5, speech];
        let mut out = run(&mut g, levels(0.0), 40);
        let slot = speech(&mut g);
        out.extend(run(&mut g, levels(0.0), 600));
        let open = out.len();
        out.extend(run(&mut g, levels(0.5), 200));
        let ducked = out.len();
        g.remove_voice(slot);
        out.extend(run(&mut g, levels(0.0), 800));
        let gain = gains(&out, 0.5);
        let step = gain.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(step < 1e-3, "a step of {step}");
        assert!(gain[open - 1] > 0.99, "the game's gain under a silent speech bus: {}", gain[open - 1]);
        assert!((gain[ducked - 1] - 0.0755).abs() < 2e-3, "ducked by a line: {}", gain[ducked - 1]);
        assert!((gain[gain.len() - 1] - OWN).abs() < 3e-3, "its own again: {}", gain[gain.len() - 1]);
        let duck = |song: bool| {
            let mut g = graph();
            if song {
                g.add_script_music(SONG).expect("the songs' voice");
            }
            speech(&mut g);
            run(&mut g, [0.0, 0.5, 0.0, 0.5], 200)
        };
        assert_eq!(duck(true), duck(false));
    }

    #[test]
    fn the_songs_bus_starts_with_the_masters_fader() {
        let mut g = graph();
        g.fade_by_name("B", 0.0, 0.1);
        run(&mut g, [0.0, 0.5, 0.0, 0.0], 30);
        g.add_script_music(SONG).expect("the songs' voice");
        assert!(run(&mut g, [0.0, 0.0, 0.5, 0.0], 10).iter().all(|x| *x == 0.0));
        g.fade_by_name(SCRIPT_MASTER, 1.0, 0.1);
        let out = run(&mut g, [0.0, 0.0, 0.5, 0.0], 30);
        assert!((gains(&out, 0.5)[out.len() - 1] - OWN).abs() < 1e-5);
    }
}
