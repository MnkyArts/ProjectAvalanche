use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use ssx_assets::content::audio::stream::MusicStream;
use ssx_assets::musicbox::MUSIC_SUBMIX_LEVEL;

use super::discard;

const RATE: f32 = ssx_assets::content::audio::stream::MUSIC_RATE as f32;
const VOLUME_RAMP: f32 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    None,
    FrontEnd,
    Level,
}

pub(crate) struct Slot {
    pub owner: Owner,
    pub song: Option<ScriptSong>,
    pub outgoing: Option<ScriptSong>,
}

impl Slot {
    pub fn play(&mut self, song: ScriptSong, fade: f32) {
        if let Some(mut old) = self.song.replace(song)
            && fade > 0.0
            && !old.done()
        {
            old.stop(fade);
            discard(self.outgoing.replace(old));
        } else {
            discard(self.outgoing.take());
        }
    }

    pub fn clear(&mut self) {
        if let Some(s) = &self.song {
            s.status.serial.store(0, Relaxed);
        }
        discard((self.song.take(), self.outgoing.take()));
    }
}

pub(crate) type ScriptSlot = Arc<Mutex<Slot>>;

#[derive(Clone)]
pub(crate) struct Player {
    pub slot: ScriptSlot,
    pub status: Arc<SongStatus>,
    pub menu_music_off: Arc<AtomicBool>,
}

impl Player {
    pub fn new() -> Self {
        let slot = Slot { owner: Owner::None, song: None, outgoing: None };
        Self { slot: Arc::new(Mutex::new(slot)), status: Arc::default(), menu_music_off: Arc::default() }
    }

    pub fn hold_menu_music(&self, off: bool) -> bool {
        self.menu_music_off.swap(off, Relaxed) != off
    }

    pub fn own(&self, bus: Owner) {
        if let Ok(mut s) = self.slot.lock() {
            s.owner = bus;
            if bus == Owner::None
                && let Some(song) = &s.song
            {
                song.report(true);
            }
        }
    }
}

pub(crate) const PLAYING: u8 = 1;
pub(crate) const HELD: u8 = 2;

#[derive(Default)]
pub(crate) struct SongStatus {
    pub serial: AtomicU64,
    pub position: AtomicU64,
    pub flags: AtomicU8,
    pub ended: AtomicU64,
}

pub(crate) struct ScriptSong {
    pub serial: u64,
    stream: MusicStream,
    paused: bool,
    volume: f32,
    target: f32,
    blend: f32,
    step: f32,
    stopping: bool,
    position: u64,
    status: Arc<SongStatus>,
    tmp: Vec<f32>,
}

fn step(fade: f32) -> f32 {
    if fade > 0.0 { 1.0 / (fade * RATE) } else { 1.0 }
}

impl ScriptSong {
    pub fn new(serial: u64, stream: MusicStream, from: u64, fade: f32, status: Arc<SongStatus>) -> Self {
        status.serial.store(serial, Relaxed);
        status.position.store(from, Relaxed);
        let s = step(fade);
        Self {
            serial,
            stream,
            paused: false,
            volume: 1.0,
            target: 1.0,
            blend: s.min(1.0),
            step: s,
            stopping: false,
            position: from,
            status,
            tmp: Vec::new(),
        }
    }

    pub fn starting(mut self, volume: f32, paused: bool) -> Self {
        self.set_volume(volume);
        (self.volume, self.paused) = (self.target, paused);
        self
    }

    pub fn seek(&mut self, stream: MusicStream, at: u64) {
        (self.stream, self.position) = (stream, at);
    }

    pub fn pause(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn set_volume(&mut self, v: f32) {
        self.target = v.clamp(0.0, ssx_script::api::MAX_SONG_VOLUME as f32);
    }

    pub fn stop(&mut self, fade: f32) {
        (self.stopping, self.step) = (true, step(fade));
    }

    pub fn covers(&self) -> bool {
        self.blend >= 1.0 && !self.stopping
    }

    pub fn done(&self) -> bool {
        (self.stopping && self.blend <= 0.0) || self.stream.ended().is_some()
    }

    pub fn render(&mut self, out: &mut [f32], songs: &mut [f32]) {
        self.tmp.resize(out.len(), 0.0);
        if self.paused {
            self.tmp.fill(0.0);
        } else {
            self.position += self.stream.render(&mut self.tmp) as u64;
        }
        let ramp = 1.0 / (VOLUME_RAMP * RATE);
        let parts = out.as_chunks_mut::<2>().0.iter_mut().zip(songs.as_chunks_mut::<2>().0);
        for ((o, p), s) in parts.zip(self.tmp.as_chunks::<2>().0) {
            self.volume += (self.target - self.volume).clamp(-ramp, ramp);
            self.blend = if self.stopping { self.blend - self.step } else { self.blend + self.step }.clamp(0.0, 1.0);
            let (g, k) = (1.0 - self.blend, self.blend * self.volume * MUSIC_SUBMIX_LEVEL);
            for c in 0..2 {
                o[c] *= g;
                p[c] = p[c] * g + s[c] * k;
            }
        }
        self.report(false);
    }

    pub fn report(&self, held: bool) {
        let mut flags = if held { HELD } else { 0 };
        if !self.paused && !held && !self.stopping {
            flags |= PLAYING;
        }
        self.status.position.store(self.position, Relaxed);
        self.status.flags.store(flags, Relaxed);
    }

    pub fn failure(&self) -> Option<String> {
        self.stream.ended().and_then(|e| e.as_ref().err().cloned())
    }
}

pub(crate) fn holds(slot: &ScriptSlot, bus: Owner) -> bool {
    slot.lock().is_ok_and(|s| s.owner == bus && s.song.as_ref().is_some_and(|sg| !sg.stopping))
}

pub(crate) fn game_gain(slot: &ScriptSlot, bus: Owner, held: bool) -> f32 {
    let Ok(s) = slot.lock() else { return 1.0 };
    if s.owner != bus || held {
        return 1.0;
    }
    if s.song.as_ref().is_some_and(ScriptSong::covers) {
        return 0.0;
    }
    s.song.iter().chain(s.outgoing.iter()).map(|sg| 1.0 - sg.blend).product()
}

// PORT(choice): Pathfinder's part of a bus (the menu music) is pulled by its own voice (`Pathfinder_BUS`, apart from
// the MusicBox's `MusicSubmix`), so it takes a script song's crossfade as the song's last render left it, ramped over
// its own pull of 2048 frames (46 ms) instead of sample by sample with the song; the console has no script songs.
pub(crate) fn ramp_gain(out: &mut [f32], last: &mut Option<f32>, to: f32) {
    let from = last.unwrap_or(to);
    *last = Some(to);
    let (frames, _) = out.as_chunks_mut::<2>();
    let n = frames.len().max(1) as f32;
    for (k, f) in frames.iter_mut().enumerate() {
        let g = from + (to - from) * (k + 1) as f32 / n;
        f[0] *= g;
        f[1] *= g;
    }
}

pub(crate) fn wait(slot: &ScriptSlot, bus: Owner) -> bool {
    let Ok(mut s) = slot.lock() else { return false };
    if s.owner != bus {
        return false;
    }
    discard(s.outgoing.take());
    let Some(song) = s.song.as_mut() else { return false };
    if song.stopping {
        song.status.serial.store(0, Relaxed);
        discard(s.song.take());
        return false;
    }
    song.blend = 1.0;
    song.volume = song.target;
    song.report(true);
    true
}

pub(crate) struct MenuHold {
    off: Arc<AtomicBool>,
    gain: Option<f32>,
}

impl MenuHold {
    pub fn new(player: &Player) -> Self {
        Self { off: player.menu_music_off.clone(), gain: None }
    }

    // PORT(choice): the menus' own music (`ssx_fe`, and the packages' songs the menus' `music_race_event` posts draw) is
    // silent while a package says so (`music.setGameMenuMusic(false)`), `ssx_fe` going on unheard, so that the menus'
    // sounds keep its beat and it comes back where it is in its piece; the change takes one pull of 2048 frames (46 ms).
    // The music menu's preview, which the player asks for, plays on. The console has no packages and no scripts' music
    // player.
    pub fn apply(&mut self, out: &mut [f32]) {
        ramp_gain(out, &mut self.gain, if self.off.load(Relaxed) { 0.0 } else { 1.0 });
    }
}

pub(crate) fn waits(slot: &ScriptSlot, bus: Owner) -> bool {
    slot.lock().is_ok_and(|s| s.owner == bus && (s.song.is_some() || s.outgoing.is_some()))
}

pub(crate) fn hand_over(part: &mut Vec<f32>, out: &mut [f32]) {
    let n = part.len().min(out.len());
    out[..n].copy_from_slice(&part[..n]);
    out[n..].fill(0.0);
    part.clear();
}

pub(crate) fn render_bus(
    slot: &ScriptSlot,
    bus: Owner,
    held: bool,
    out: &mut [f32],
    songs: &mut [f32],
    render_game: &mut dyn FnMut(&mut [f32], &mut [f32]),
) -> bool {
    let Ok(mut s) = slot.lock() else {
        render_game(out, songs);
        return false;
    };
    let owned = s.owner == bus;
    if !owned || (s.song.is_none() && s.outgoing.is_none()) {
        drop(s);
        render_game(out, songs);
        return false;
    }
    if held {
        if let Some(song) = &s.song {
            song.report(true);
        }
        drop(s);
        render_game(out, songs);
        return false;
    }
    let Slot { song, outgoing, .. } = &mut *s;
    if song.as_ref().is_some_and(ScriptSong::covers) {
        out.fill(0.0);
        discard(outgoing.take());
    } else {
        render_game(out, songs);
        if let Some(o) = outgoing {
            o.render(out, songs);
        }
    }
    if let Some(sg) = song {
        sg.render(out, songs);
    }
    if outgoing.as_ref().is_some_and(ScriptSong::done) {
        discard(outgoing.take());
    }
    if song.as_ref().is_some_and(ScriptSong::done)
        && let Some(sg) = song.take()
    {
        if let Some(why) = sg.failure() {
            ssx_core::eprintln!("warning: scripts: the music player's song: {why}");
        }
        if !sg.stopping {
            sg.status.ended.store(sg.serial, Relaxed);
        }
        sg.status.serial.store(0, Relaxed);
        discard(sg);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx_assets::content::audio::stream::FrameSource;

    struct Silence(u64);

    impl FrameSource for Silence {
        fn rate(&self) -> u32 {
            44_100
        }
        fn channels(&self) -> u16 {
            2
        }
        fn frames(&self) -> u64 {
            self.0
        }
        fn next(&mut self, out: &mut Vec<f32>) -> Result<bool, String> {
            let n = self.0.min(1024);
            self.0 -= n;
            out.extend(std::iter::repeat_n(0.0, 2 * n as usize));
            Ok(n > 0)
        }
    }

    struct Tone(f32, u64);

    impl FrameSource for Tone {
        fn rate(&self) -> u32 {
            44_100
        }
        fn channels(&self) -> u16 {
            2
        }
        fn frames(&self) -> u64 {
            self.1
        }
        fn next(&mut self, out: &mut Vec<f32>) -> Result<bool, String> {
            let n = self.1.min(1024);
            self.1 -= n;
            out.extend(std::iter::repeat_n(self.0, 2 * n as usize));
            Ok(n > 0)
        }
    }

    fn song(fade: f32) -> ScriptSong {
        let stream = MusicStream::play("test".into(), Box::new(Silence(441_000)));
        ScriptSong::new(1, stream, 0, fade, Arc::default())
    }

    #[test]
    fn the_menu_music_takes_the_script_songs_crossfade() {
        let player = Player::new();
        assert_eq!(game_gain(&player.slot, Owner::FrontEnd, false), 1.0, "no song");
        player.own(Owner::FrontEnd);
        player.slot.lock().unwrap().play(song(1.0), 0.0);
        let g = game_gain(&player.slot, Owner::FrontEnd, false);
        assert!(g > 0.99 && g < 1.0, "a song fading in over 1 s: {g}");
        assert_eq!(game_gain(&player.slot, Owner::Level, false), 1.0, "another bus's song");
        assert_eq!(game_gain(&player.slot, Owner::FrontEnd, true), 1.0, "a bus that holds its music");
        player.slot.lock().unwrap().play(song(0.0), 0.0);
        assert_eq!(game_gain(&player.slot, Owner::FrontEnd, false), 0.0, "a song that covers the bus");
    }

    #[test]
    fn a_package_holds_the_menu_music_silent() {
        let player = Player::new();
        let mut hold = MenuHold::new(&player);
        let pull = |h: &mut MenuHold| {
            let mut out = vec![1.0f32; 8];
            h.apply(&mut out);
            out
        };
        assert_eq!(pull(&mut hold), [1.0; 8]);
        assert!(player.hold_menu_music(true) && !player.hold_menu_music(true));
        assert_eq!(pull(&mut hold), [0.75, 0.75, 0.5, 0.5, 0.25, 0.25, 0.0, 0.0]);
        assert_eq!(pull(&mut hold), [0.0; 8]);
        assert_eq!(pull(&mut MenuHold::new(&player)), [0.0; 8], "the menus back after a ride");
        assert!(player.hold_menu_music(false));
        assert_eq!(pull(&mut hold), [0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0]);
        assert_eq!(pull(&mut hold), [1.0; 8]);
    }

    #[test]
    fn the_packages_songs_are_a_part_of_their_own() {
        let tone = |x: f32| MusicStream::play("test".into(), Box::new(Tone(x, 44_100)));
        let player = Player::new();
        player.own(Owner::FrontEnd);
        let pull = || {
            let (mut out, mut songs) = (vec![0.0f32; 2048], vec![0.0f32; 2048]);
            let had = render_bus(&player.slot, Owner::FrontEnd, false, &mut out, &mut songs, &mut |o, _| o.fill(1.0));
            (had, out, songs)
        };
        assert!(!waits(&player.slot, Owner::FrontEnd));
        assert_eq!(pull(), (false, vec![1.0; 2048], vec![0.0; 2048]));
        let play = |x: f32, fade: f32| {
            player.slot.lock().unwrap().play(ScriptSong::new(1, tone(x), 0, fade, Arc::default()), fade);
            assert!(waits(&player.slot, Owner::FrontEnd) && !waits(&player.slot, Owner::Level));
            std::thread::sleep(std::time::Duration::from_millis(200));
        };
        play(0.5, 2048.0 / RATE);
        let (had, out, songs) = pull();
        let at = |k: usize| (k + 1) as f32 / 2048.0;
        assert!(had);
        for k in 0..1024 {
            assert!((out[2 * k] - (1.0 - at(k))).abs() < 1e-3, "{k}: the game's {}", out[2 * k]);
            assert!((songs[2 * k + 1] - 0.5 * at(k) * MUSIC_SUBMIX_LEVEL).abs() < 1e-3, "{k}: {}", songs[2 * k + 1]);
        }
        play(0.25, 2048.0 / RATE);
        let (_, out, songs) = pull();
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(near(out[1023], 0.75 * 0.75) && near(out[2047], 0.5), "{} {}", out[1023], out[2047]);
        let half = MUSIC_SUBMIX_LEVEL;
        assert!(near(songs[1023], half * (0.5 * 0.25 * 0.75 + 0.25 * 0.25)), "{}", songs[1023]);
        assert!(near(songs[2047], half * 0.25 * 0.5), "{}", songs[2047]);
        pull();
        assert_eq!(pull().1, vec![0.0; 2048]);
        player.slot.lock().unwrap().song.as_mut().unwrap().stop(0.0);
        let (had, _, songs) = pull();
        assert!(had && songs.iter().all(|x| *x == 0.0));
        assert!(!waits(&player.slot, Owner::FrontEnd));
        let (mut part, mut out) = (vec![0.5f32; 4], vec![1.0f32; 6]);
        hand_over(&mut part, &mut out);
        assert_eq!(out, [0.5, 0.5, 0.5, 0.5, 0.0, 0.0]);
        hand_over(&mut part, &mut out);
        assert_eq!(out, [0.0; 6], "once");
    }

    #[test]
    fn a_song_starts_as_its_package_ordered() {
        let render = |volume: f32, paused: bool| {
            let stream = MusicStream::play("test".into(), Box::new(Tone(0.5, 44_100)));
            let mut song = ScriptSong::new(1, stream, 0, 0.0, Arc::default()).starting(volume, paused);
            std::thread::sleep(std::time::Duration::from_millis(200));
            let (mut out, mut songs) = (vec![1.0f32; 64], vec![0.0f32; 64]);
            song.render(&mut out, &mut songs);
            assert_eq!(out, [0.0; 64]);
            songs
        };
        assert!(render(1.5, false).iter().all(|x| (x - 0.5 * 1.5 * MUSIC_SUBMIX_LEVEL).abs() < 1e-3));
        assert_eq!(render(1.0, true), [0.0; 64]);
    }

    #[test]
    fn a_song_kept_waiting_starts_at_its_beginning_with_no_fade() {
        let player = Player::new();
        player.own(Owner::FrontEnd);
        let slot = &player.slot;
        assert!(!wait(slot, Owner::FrontEnd), "no song");
        let stream = MusicStream::play("test".into(), Box::new(Tone(0.5, 44_100)));
        let song = ScriptSong::new(1, stream, 0, 2.0, player.status.clone());
        slot.lock().unwrap().play(song, 2.0);
        assert!(!wait(slot, Owner::Level), "another bus's song");
        assert!(wait(slot, Owner::FrontEnd) && wait(slot, Owner::FrontEnd));
        assert_eq!(player.status.flags.load(Relaxed), HELD);
        assert_eq!(player.status.position.load(Relaxed), 0);
        assert!(slot.lock().unwrap().song.as_ref().unwrap().covers());
        slot.lock().unwrap().song.as_mut().unwrap().stop(1.0);
        assert!(!wait(slot, Owner::FrontEnd) && slot.lock().unwrap().song.is_none(), "stopped while it waited");
    }

    #[test]
    fn a_change_of_the_gain_ramps_over_the_pull() {
        let mut last = None;
        let mut out = vec![1.0f32; 8];
        ramp_gain(&mut out, &mut last, 0.5);
        assert!(out.iter().all(|&x| x == 0.5), "no ramp before the first pull: {out:?}");
        let mut out = vec![1.0f32; 8];
        ramp_gain(&mut out, &mut last, 0.0);
        assert_eq!(out, [0.375, 0.375, 0.25, 0.25, 0.125, 0.125, 0.0, 0.0]);
    }
}
