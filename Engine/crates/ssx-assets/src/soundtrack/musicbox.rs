use std::path::Path;
use std::sync::Arc;

mod dlc;
mod package;
mod posts;
pub mod selection;

use dlc::MAX_BANK_BYTES;
pub use dlc::{BankFiles, DlcMusic, music_sets};
pub use package::{FIRST_PACKAGE_SONG, PackageSongs, SongAudio, SongSwitches};
pub use posts::{RACE_EVENT_PERIOD_MS, RemixClock, remix};
pub use selection::{RaceEvent, Session, session};

use posts::{RacePosts, ms_frames};

use anyhow::{Context, Result, bail};
use ssx_formats::eaac::Sps;
use ssx_formats::ealayer3_decode::SectionDecoder;
use ssx_formats::reader::Reader;
use ssx_formats::sbr::{SampleBank, SoundRef};
use ssx_formats::speech::{evt::EventSystem, grf::Graffiti, rep::RepetitionPools};

use crate::music::find_file;
use crate::sfx_stream::{
    BlockKind, BlockType, Lease, Next, Pool, Ring, Slot, StreamFile, UNSTEALABLE, music_pool, new_owner,
};

#[derive(Clone, Debug)]
pub struct Song {
    pub id: u32,
    pub unk: [u32; 6],
    pub info: Vec<(String, String)>,
}

impl Song {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.info.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
    pub fn flag(&self, key: &str) -> bool {
        self.get(key) == Some("True")
    }
    pub fn label(&self) -> String {
        format!("{} - {}", self.get("Artist").unwrap_or("?"), self.get("Title").unwrap_or("?"))
    }

    pub fn level(&self) -> u32 {
        self.unk[2]
    }

    pub fn weight(&self) -> u32 {
        self.unk[4]
    }

    pub fn default_weight(&self) -> u32 {
        self.unk[3]
    }
}

pub fn select_levelled(songs: &[Song], candidates: &[u32]) -> Vec<u32> {
    let mut level = 1i32;
    let mut out = Vec::new();
    for &id in candidates {
        let Some(s) = songs.iter().find(|s| s.id == id) else { continue };
        if s.weight() == 0 || (s.level() as i32) < level {
            continue;
        }
        if s.level() as i32 > level {
            out.clear();
            level = s.level() as i32;
        }
        out.push(id);
        if s.level() == 3 {
            break;
        }
    }
    out
}

fn cstr(d: &[u8], o: usize) -> Result<String> {
    let s = d.get(o..).context("string offset past the end")?;
    let end = s.iter().position(|&b| b == 0).context("unterminated string")?;
    Ok(String::from_utf8_lossy(&s[..end]).into_owned())
}

pub fn parse_song_info(d: &[u8]) -> Result<Vec<Song>> {
    let mut r = Reader::be(d);
    r.expect(b"MBSI")?;
    let mut h = [0u32; 6];
    for x in &mut h {
        *x = r.u32()?;
    }
    let (count, first) = (h[4] as usize, h[5] as usize);
    const RECORD: usize = 0x24;
    first
        .checked_add(count.checked_mul(RECORD).context("MBSI count")?)
        .filter(|&e| e <= d.len())
        .context("MBSI records past the end")?;
    let mut songs = Vec::with_capacity(count);
    for i in 0..count {
        let o = first + i * RECORD;
        r.seek(o)?;
        let id = r.u32()?;
        let mut unk = [0u32; 6];
        for x in &mut unk {
            *x = r.u32()?;
        }
        let (pairs, table) = (r.u32()? as usize, r.u32()? as usize);
        if pairs > 64 {
            bail!("MBSI record {id:#x}: {pairs} string pairs");
        }
        let mut info = Vec::with_capacity(pairs);
        for p in 0..pairs {
            r.seek(table.checked_add(8 * p).context("MBSI string table")?)?;
            let (k, v) = (r.u32()? as usize, r.u32()? as usize);
            info.push((cstr(d, k)?, cstr(d, v)?));
        }
        songs.push(Song { id, unk, info });
    }
    Ok(songs)
}

pub fn parse_graffiti_ids(d: &[u8]) -> Result<Vec<u32>> {
    let mut r = Reader::be(d);
    r.expect(b"GRF0")?;
    r.seek(0x30)?;
    if r.u32()? != 0x18 {
        bail!("GRF0: unexpected layout");
    }
    let n = r.u32()? as usize;
    (0..n).map(|_| Ok(r.u32()?)).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaceType {
    Menu,
    RaceIt,
    TrickIt,
    SurviveIt,
}

pub const TUTORIAL_DROPS: [u32; 2] = [0xC145_699A, 0xB0F3_51A2];

impl RaceType {
    pub fn from_event(ui_drop: u32, kind: i32) -> Option<Self> {
        let class = if TUTORIAL_DROPS.contains(&ui_drop) { 2 } else { kind };
        match class {
            1 | 5 => Some(RaceType::RaceIt),
            2 => Some(RaceType::TrickIt),
            3 | 4 => Some(RaceType::SurviveIt),
            _ => None,
        }
    }

    fn flag(self) -> Option<&'static str> {
        match self {
            RaceType::Menu => None,
            RaceType::RaceIt => Some("RaceIt"),
            RaceType::TrickIt => Some("TrickIt"),
            RaceType::SurviveIt => Some("SurviveIt"),
        }
    }
}

struct Bank {
    bank: SampleBank,
    data: Vec<u8>,
    sbs: Arc<StreamFile>,
}

pub struct MusicBox {
    pub songs: Vec<Song>,
    pub selectable: Vec<u32>,
    pub selections: Vec<selection::SelectionData>,
    pub events: EventSystem,
    pub graffiti: Vec<Graffiti>,
    pub pools: RepetitionPools,
    banks: Vec<Bank>,
    pub package: PackageSongs,
    pub package_switches: std::collections::BTreeMap<ssx_content::ContentId, bool>,
    pub dlc_sets: Vec<String>,
}

impl MusicBox {
    pub fn load(big_root: &Path) -> Result<Self> {
        let rel = |f: &str| format!("data/xenon/audio/music/{f}");
        let read = |f: &str| -> Result<Vec<u8>> {
            let p = find_file(big_root, &rel(f)).with_context(|| format!("{} not found", rel(f)))?;
            Ok(std::fs::read(p)?)
        };
        let songs = parse_song_info(&read("music_musicboxsonginfo.bin")?)?;
        let grf = read("music_graffitidata.bin")?;
        let selectable = parse_graffiti_ids(&grf)?;
        let graffiti = Graffiti::parse(&grf)?;
        let selections = selection::parse_selections(&read("music_musicboxselections.bin")?)?;
        let events = EventSystem::parse(&read("music_eventsubscr.bin")?)?;
        let pools = RepetitionPools::parse(&read("music_repetitionpools.bin")?)?;
        let bank_data = read("music_samples.sbr")?;
        let bank = SampleBank::parse(&bank_data)?;
        let sbs_path = find_file(big_root, &rel("music_samples.sbs")).context("music_samples.sbs not found")?;
        let sbs = StreamFile::open(&sbs_path)?;
        let mut mb = Self {
            songs,
            selectable,
            selections: vec![selections],
            events,
            graffiti: vec![graffiti],
            pools,
            banks: vec![Bank { bank, data: bank_data, sbs }],
            package: Default::default(),
            package_switches: Default::default(),
            dlc_sets: Vec::new(),
        };
        for set in music_sets(big_root) {
            mb.add_music_set(set);
        }
        Ok(mb)
    }

    fn add_music_set(&mut self, set: DlcMusic) {
        let source = set.source.clone();
        let songs = set.songs.len();
        let mut banks = 0usize;
        for files in &set.banks {
            let read = |p: &Path| -> Result<Vec<u8>> {
                let meta = std::fs::metadata(p).with_context(|| format!("{}", p.display()))?;
                if !meta.is_file() || meta.len() > MAX_BANK_BYTES {
                    bail!("{}: not a file of at most {MAX_BANK_BYTES} bytes", p.display());
                }
                Ok(std::fs::read(p)?)
            };
            let data = match read(&files.sbr) {
                Ok(d) => d,
                Err(e) => {
                    ssx_core::eprintln!(
                        "musicbox: {}: sample bank {}: {}",
                        ssx_core::text::shown_max(&source, 160),
                        ssx_core::text::shown_max(&files.sbr.display().to_string(), 160),
                        ssx_core::text::shown_max(&format!("{e:#}"), 240)
                    );
                    continue;
                }
            };
            let bank = match SampleBank::parse(&data) {
                Ok(b) => b,
                Err(e) => {
                    ssx_core::eprintln!(
                        "musicbox: {}: sample bank {}: {}",
                        ssx_core::text::shown_max(&source, 160),
                        ssx_core::text::shown_max(&files.sbr.display().to_string(), 160),
                        ssx_core::text::shown_max(&format!("{e:#}"), 240)
                    );
                    continue;
                }
            };
            let sbs = match StreamFile::open(&files.sbs) {
                Ok(b) => b,
                Err(e) => {
                    ssx_core::eprintln!(
                        "musicbox: {}: stream {}: {}",
                        ssx_core::text::shown_max(&source, 160),
                        ssx_core::text::shown_max(&files.sbs.display().to_string(), 160),
                        ssx_core::text::shown_max(&format!("{e:#}"), 240)
                    );
                    continue;
                }
            };
            self.banks.push(Bank { bank, data, sbs });
            banks += 1;
        }
        if banks == 0 {
            ssx_core::eprintln!(
                "musicbox: {}: no sample bank opened; its songs are not loaded",
                ssx_core::text::shown_max(&source, 160)
            );
            return;
        }
        for song in set.songs {
            match self.songs.iter_mut().find(|s| s.id == song.id) {
                Some(old) => *old = song,
                None => self.songs.push(song),
            }
        }
        self.selectable.extend(set.selectable);
        self.graffiti.push(set.graffiti);
        self.selections.push(set.selections);
        for pool in set.pools.pools {
            if self.pools.pool(pool.id).is_none() {
                self.pools.pools.push(pool);
            }
        }
        ssx_core::eprintln!(
            "musicbox: {}: {songs} songs, one Graffiti list, {banks} sample bank(s)",
            ssx_core::text::shown_max(&source, 160)
        );
        self.dlc_sets.push(source);
    }

    pub fn song(&self, id: u32) -> Option<&Song> {
        self.songs.iter().find(|s| s.id == id)
    }

    pub fn set_event_class(&mut self, race: Option<RaceType>) {
        let flag = race.and_then(RaceType::flag);
        for s in self.songs.iter_mut().filter(|s| s.get("Index").is_some()) {
            s.unk[4] = match flag {
                Some(f) if s.flag(f) => 1000,
                Some(_) => 1,
                None => s.default_weight(),
            };
        }
    }

    pub fn apply_song_flags(&mut self, flags: &[(u32, bool)]) {
        for &(id, on) in flags.iter().filter(|(id, _)| *id != 0) {
            if let Some(s) = self.songs.iter_mut().find(|s| s.id == id) {
                s.unk[2] = u32::from(on);
            }
        }
    }

    pub fn duration(&self, id: u32) -> Option<f64> {
        let (bank, offset) = self.sps_offset(id).ok()?;
        let header = self.banks.get(bank)?.sbs.read_sps_header(offset as u64).ok()?;
        Some(f64::from(header.num_samples) / f64::from(header.sample_rate.max(1)))
    }

    pub fn decode_song(&self, id: u32) -> Result<(Vec<f32>, u32, u16)> {
        let (bank, offset) = self.sps_offset(id)?;
        let sbs = &self.banks.get(bank).context("bank gone")?.sbs;
        let bytes = sbs.read_blocks(BlockKind::Sps, offset as u64, MAX_SONG_BYTES)?;
        let sps = Sps::read(&bytes, 0)?;
        let d = ssx_formats::ealayer3_decode::decode_sound(&sps.header, &sps.blocks)?;
        Ok((d.samples, d.sample_rate, u16::from(d.channels)))
    }

    pub fn song_frames(&self, id: u32) -> Result<DiscSongFrames> {
        let (bank, offset) = self.sps_offset(id)?;
        let sbs = &self.banks.get(bank).context("bank gone")?.sbs;
        let bytes = sbs.read_blocks(BlockKind::Sps, offset as u64, MAX_SONG_BYTES)?;
        let sps = Sps::read(&bytes, 0)?;
        if sps.header.codec != ssx_formats::eaac::Codec::EaLayer3V1 || !(1..=2).contains(&sps.header.channels) {
            bail!("song {id:#x}: not an EALayer3 song of one or two channels");
        }
        let sections = sps
            .blocks
            .sections
            .iter()
            .map(|sec| sec.iter().map(|b| (b.payload.to_vec(), b.samples as usize)).collect())
            .collect();
        Ok(DiscSongFrames {
            id,
            channels: sps.header.channels,
            rate: sps.header.sample_rate,
            frames: u64::from(sps.header.num_samples),
            sections,
            at: (0, 0),
            dec: None,
            tmp: Vec::new(),
        })
    }

    fn sps_offset(&self, id: u32) -> Result<(usize, usize)> {
        for (i, b) in self.banks.iter().enumerate() {
            let Some(s) = b.bank.sounds.iter().find(|s| s.id == id) else { continue };
            return match b.bank.resolve(&b.data, s)? {
                SoundRef::Sps { sps_offset } => Ok((i, sps_offset as usize)),
                SoundRef::SnrSns { .. } => bail!("sound {id:#x} is not an SPS sound"),
            };
        }
        bail!("no sound {id:#x} in any sample bank")
    }
}

pub struct DiscSongFrames {
    id: u32,
    channels: u8,
    rate: u32,
    frames: u64,
    sections: Vec<Vec<(Vec<u8>, usize)>>,
    at: (usize, usize),
    dec: Option<SectionDecoder>,
    tmp: Vec<f32>,
}

impl crate::content::audio::stream::FrameSource for DiscSongFrames {
    fn rate(&self) -> u32 {
        self.rate
    }

    fn channels(&self) -> u16 {
        u16::from(self.channels)
    }

    fn frames(&self) -> u64 {
        self.frames
    }

    fn next(&mut self, out: &mut Vec<f32>) -> std::result::Result<bool, String> {
        let id = self.id;
        while self.sections.get(self.at.0).is_some_and(|s| self.at.1 >= s.len()) {
            (self.at, self.dec) = ((self.at.0 + 1, 0), None);
        }
        let Some(section) = self.sections.get(self.at.0) else { return Ok(false) };
        let (payload, want) = &section[self.at.1];
        let last = self.at.1 + 1 == section.len();
        let dec = match &mut self.dec {
            Some(d) => d,
            None => self.dec.insert(SectionDecoder::new(self.channels).map_err(|e| format!("song {id:#x}: {e:#}"))?),
        };
        self.tmp.clear();
        let n = dec.decode_payload(payload, &mut self.tmp).map_err(|e| format!("song {id:#x}: {e:#}"))?;
        if n < *want || (n > *want && !last) {
            return Err(format!("song {id:#x}: a block decodes to {n} frames, its header states {want}"));
        }
        let ch = usize::from(self.channels);
        out.extend_from_slice(&self.tmp[..want * ch]);
        self.at.1 += 1;
        Ok(true)
    }
}

#[derive(Clone, Debug)]
pub struct Playlist {
    pub ids: Vec<u32>,
    pub next: usize,
}

impl Playlist {
    pub fn new(mb: &MusicBox, race: RaceType, seed: u64) -> Self {
        let disc: &[u32] = if mb.package.replace_disc { &[] } else { &mb.selectable };
        let candidates: Vec<u32> = disc
            .iter()
            .chain(&mb.package.added)
            .copied()
            .filter(|&id| race.flag().is_none_or(|f| mb.song(id).is_some_and(|s| s.flag(f))))
            .collect();
        let mut ids = select_levelled(&mb.songs, &candidates);
        let mut x = seed | 1;
        for i in (1..ids.len()).rev() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            ids.swap(i, (x % (i as u64 + 1)) as usize);
        }
        Self { ids, next: 0 }
    }
}

pub const MUSIC_SUBMIX_LEVEL: f32 = 0.5;

static PLAYING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn playing() -> bool {
    PLAYING.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn paused() -> bool {
    PAUSED.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_paused(on: bool) {
    PAUSED.store(on, std::sync::atomic::Ordering::Relaxed);
}

static STOPPING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static STOPS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn stopping() -> bool {
    STOPPING.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn stops() -> u32 {
    STOPS.load(std::sync::atomic::Ordering::Relaxed)
}

fn note_stop_music() {
    STOPPING.store(false, std::sync::atomic::Ordering::Relaxed);
    PLAYING.store(false, std::sync::atomic::Ordering::Relaxed);
    STOPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NowPlaying {
    pub id: u32,
    pub title: String,
    pub artist: String,
}

static SELECTIONS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static SELECTED: std::sync::Mutex<Option<NowPlaying>> = std::sync::Mutex::new(None);
static CONTROLLER_PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn note_selection(song: NowPlaying) {
    if let Ok(mut s) = SELECTED.lock() {
        *s = Some(song);
    }
    SELECTIONS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn selections() -> u32 {
    SELECTIONS.load(std::sync::atomic::Ordering::Relaxed)
}

static GAME_CARD_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_game_card_hidden(on: bool) {
    GAME_CARD_HIDDEN.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn game_card_hidden() -> bool {
    GAME_CARD_HIDDEN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_controller_paused(on: bool) {
    CONTROLLER_PAUSED.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn now_playing() -> Option<NowPlaying> {
    if CONTROLLER_PAUSED.load(std::sync::atomic::Ordering::Relaxed) || !playing() {
        return None;
    }
    SELECTED.lock().ok().and_then(|s| s.clone())
}

#[cfg(test)]
pub(crate) mod test_state {
    pub fn set_playing(on: bool) {
        super::PLAYING.store(on, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn stop_music() {
        super::note_stop_music();
    }
}

struct SongStream {
    id: u32,
    source: SongSource,
    buf: Vec<f32>,
    pos: usize,
    gain: f32,
}

enum SongSource {
    Disc(Box<DiscSong>),
    Package { stream: Box<crate::content::audio::stream::MusicStream>, _hold: Lease },
    Refused,
}

const MAX_SONG_BYTES: u64 = 64 << 20;

struct DiscSong {
    lease: Lease,
    channels: usize,
    dec: Option<SectionDecoder>,
}

const PACKAGE_CHUNK: usize = 1024;

enum Refill {
    More,
    Behind,
    End,
}

pub struct LicensedMusic {
    pub mb: MusicBox,
    pub playlist: Playlist,
    cur: Option<SongStream>,
    tmp: Vec<f32>,
    pub played: Vec<(u32, String)>,
    once: bool,
    game: Option<RacePosts>,
    fade: Option<(f32, f32, u64)>,
    owner: u64,
    pool: Pool,
}

impl Drop for LicensedMusic {
    fn drop(&mut self) {
        if self.fade.is_some() {
            STOPPING.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

impl LicensedMusic {
    pub fn new(mb: MusicBox, playlist: Playlist) -> Self {
        let owner = new_owner();
        Self {
            mb,
            playlist,
            cur: None,
            tmp: Vec::new(),
            played: Vec::new(),
            once: false,
            game: None,
            fade: None,
            owner,
            pool: music_pool().clone(),
        }
    }

    pub fn beside_the_music_pool(mut self) -> Self {
        self.pool = Pool::new(Ring::MUSIC, 1);
        self
    }

    // TODO(guess): a post's song starts at the check's frame (the game checks on its 60 Hz audio-manager update, then the MusicBox opens the stream with disc latency); settle: the MusicBox's stream start (0x83111DE0 → 0x8310BF18) timed on a console.
    pub fn game(mut mb: MusicBox, race: RaceType) -> Self {
        mb.set_event_class(Some(race));
        let posts = RacePosts::new(RaceEvent::new(race), session(), remix());
        let mut player = Self::new(mb, Playlist { ids: Vec::new(), next: 0 });
        player.game = Some(posts);
        player
    }

    pub fn menu(mb: MusicBox) -> Self {
        Self::menu_with(mb, session(), remix())
    }

    pub fn menu_with(
        mut mb: MusicBox,
        session: &'static std::sync::Mutex<Session>,
        remix: &'static std::sync::Mutex<RemixClock>,
    ) -> Self {
        mb.set_event_class(None);
        let mut posts = RacePosts::new(RaceEvent::new(RaceType::Menu), session, remix);
        posts.next = posts::first_menu_check(remix.lock().ok().and_then(|r| r.take_over(std::time::Instant::now())));
        let mut player = Self::new(mb, Playlist { ids: Vec::new(), next: 0 });
        player.game = Some(posts);
        player
    }

    pub fn hold_posts(&mut self, held: bool) {
        if let Some(g) = self.game.as_mut() {
            g.held = held;
        }
    }

    pub fn song_open(&self) -> bool {
        self.cur.is_some()
    }

    pub fn song_id(&self) -> Option<u32> {
        self.cur.as_ref().map(|s| s.id)
    }

    pub fn replace_packages(&mut self, plan: &crate::content::audio::MusicPlan, race: Option<RaceType>) {
        let playing_package = self.cur.as_ref().is_some_and(|s| matches!(s.source, SongSource::Package { .. }));
        self.mb.clear_packages();
        self.mb.add_packages(plan);
        self.mb.set_event_class(race);
        if playing_package {
            self.stop(0.5);
        }
    }

    pub fn event_setup(&mut self) {
        let mut remix_of = remix();
        if let Some(g) = self.game.as_mut() {
            let first = (f64::from(crate::sfx_game::tuning::MUSIC_RACE_EVENT_DELAY) * 1000.0) as u64;
            g.next = Some(g.clock + ms_frames(first));
            remix_of = g.remix;
        }
        if let Ok(mut r) = remix_of.lock() {
            r.arm(std::time::Instant::now());
        }
    }

    pub fn candidates(mb: &MusicBox, race: RaceType) -> Vec<(u32, u32)> {
        let ev = RaceEvent::new(race);
        mb.candidates(&ev).into_iter().map(|id| (id, mb.song(id).map_or(0, Song::weight))).collect()
    }

    pub fn song(mb: MusicBox, id: u32) -> Self {
        let mut player = Self::new(mb, Playlist { ids: vec![id], next: 0 });
        player.once = true;
        player
    }

    pub fn playing(&self) -> bool {
        self.cur.is_some()
            || self.game.is_some()
            || (self.playlist.next < self.playlist.ids.len())
            || (!self.once && !self.playlist.ids.is_empty())
    }

    fn started(&mut self, id: u32, label: String) {
        let get = |k: &str| self.mb.song(id).and_then(|s| s.get(k)).unwrap_or("").to_string();
        note_selection(NowPlaying { id, title: get("Title"), artist: get("Artist") });
        self.played.push((id, label));
    }

    fn open_song(&mut self, id: u32) -> Option<SongStream> {
        let label = self.mb.song(id).map_or_else(|| format!("song {id:#x}"), Song::label);
        let lease = match self.pool.acquire(self.owner, UNSTEALABLE, &format!("musicbox {label}")) {
            Ok(Some(lease)) => lease,
            Ok(None) => {
                let pool = &self.pool;
                ssx_core::eprintln!(
                    "musicbox: {label}: no Music slot free ({} held: {}), the song stays silent until stopped",
                    pool.held(),
                    pool.holders().join(", ")
                );
                self.started(id, label);
                // TODO(guess): a song whose stream got no slot stays silent and counts as playing until stopped —
                // decoded: SndPlayer1 clears a request that gets no slot (0x82A4FB58: +0x2E = 0, +0x14 = 0) and its
                // process (0x82A39778) then writes none of +0x1A8…+0x1B8 and returns 0; guessed: the MusicBox's
                // status (0x8310C3A8: playing while read-back 1 < read-back 2 (0x82A2CD28, the doubles at the voice's
                // +0x10) or SndPlayer1's attribute 0 (0x82A48DA8; descriptor `SndPlayer1` 0x83830B10, attribute
                // records 0x83831310) < the player's +0x1C) keeps reporting the song; tried: no reader of
                // +0x1AC…+0x1B8 outside the process in 0x82A38800…0x82A3A400; settle: which SndPlayer1 fields feed
                // that attribute and those read-backs.
                return Some(SongStream { id, source: SongSource::Refused, buf: Vec::new(), pos: 0, gain: 1.0 });
            }
            Err(e) => {
                ssx_core::eprintln!("musicbox: {label}: {e:#}");
                return None;
            }
        };
        if let Some(a) = self.mb.package_audio(id).cloned() {
            ssx_core::eprintln!("musicbox: {label}: {} from {}", a.file.rel, a.label);
            self.started(id, label);
            let stream = crate::content::audio::stream::MusicStream::open(a.file, a.looping);
            // PORT(choice): a package's song (read by the port's worker, not through a pool slot) holds the MusicBox
            // player's `Music` slot for its length, as the disc's song it plays in place of does, so the Tricky voices
            // and Pathfinder find the pool as with the disc's songs; the console's songs are all the disc's.
            let source = SongSource::Package { stream: Box::new(stream), _hold: lease };
            return Some(SongStream { id, source, buf: Vec::new(), pos: 0, gain: a.gain });
        }
        let opened = self.mb.sps_offset(id).and_then(|(bank, o)| {
            let b = self.mb.banks.get(bank).context("bank gone")?;
            lease.with(|slot| slot.queue(b.sbs.clone(), o as u64, BlockKind::Sps)).context("the slot was taken over")
        });
        match opened {
            Ok(_) => {
                self.started(id, label);
                let source = SongSource::Disc(Box::new(DiscSong { lease, channels: 0, dec: None }));
                Some(SongStream { id, source, buf: Vec::new(), pos: 0, gain: 1.0 })
            }
            Err(e) => {
                ssx_core::eprintln!("musicbox: {label}: {e:#}");
                None
            }
        }
    }

    fn open_next(&mut self) -> Option<SongStream> {
        for _ in 0..self.playlist.ids.len() {
            if self.once && self.playlist.next >= self.playlist.ids.len() {
                return None;
            }
            let id = *self.playlist.ids.get(self.playlist.next % self.playlist.ids.len().max(1))?;
            self.playlist.next += 1;
            if let Some(s) = self.open_song(id) {
                return Some(s);
            }
        }
        None
    }

    fn poll(&mut self, now: u64) -> Result<(), u64> {
        let Some(g) = self.game.as_mut() else { return Err(u64::MAX) };
        let Some(next) = g.next.as_mut() else { return Err(u64::MAX) };
        let period = ms_frames(RACE_EVENT_PERIOD_MS);
        if now > *next {
            *next += (now - *next).div_ceil(period) * period;
        }
        if now < *next {
            return Err(*next - now);
        }
        *next = now + period;
        if g.held {
            return Err(period);
        }
        let (event, session) = (g.event, g.session);
        let pick = session.lock().ok().and_then(|mut s| Some((s.select(&self.mb, &event)?, s.seed(), s.picks.len())));
        match pick.and_then(|(id, seed, n)| Some((self.open_song(id)?, seed, n))) {
            Some((s, seed, n)) => {
                let t = now as f64 / f64::from(crate::pathfinder::SAMPLE_RATE);
                let label = self.mb.song(s.id).map_or_else(|| format!("{:#x}", s.id), Song::label);
                ssx_core::eprintln!(
                    "musicbox: music_race_event {event:?} at {t:.2} s → {:#x} {label} (pick {n}, seed {seed:#x})",
                    s.id
                );
                self.cur = Some(s);
                Ok(())
            }
            None => Err(ms_frames(RACE_EVENT_PERIOD_MS)),
        }
    }

    pub fn stop(&mut self, secs: f32) {
        if self.fade.is_some() && secs > 0.0 {
            return;
        }
        if self.cur.is_none() || secs <= 0.0 {
            self.stop_music();
            return;
        }
        let frames = (f64::from(secs) * f64::from(crate::pathfinder::SAMPLE_RATE)).round().max(1.0) as u64;
        self.fade = Some((1.0, 1.0 / frames as f32, frames));
        STOPPING.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    fn stop_music(&mut self) {
        if let Some(s) = self.cur.take() {
            let label = self.mb.song(s.id).map_or_else(|| format!("{:#x}", s.id), Song::label);
            ssx_core::eprintln!("musicbox: StopMusic ({label})");
        }
        self.fade = None;
        note_stop_music();
    }

    pub fn restart(&mut self) {
        let secs = if paused() { 0.0 } else { crate::sfx_game::tuning::MUSIC_LEVEL_END_FADE };
        self.stop(secs);
        self.event_setup();
    }

    pub fn level_end(&mut self) {
        if let Some(g) = &self.game {
            g.hand_over();
        }
        (self.game, self.playlist.ids) = (None, Vec::new());
        let secs = if paused() { 0.0 } else { crate::sfx_game::tuning::MUSIC_LEVEL_END_FADE };
        self.stop(secs);
    }

    pub fn end_posts(&mut self, secs: f32) {
        if let Some(g) = &self.game {
            g.hand_over();
        }
        self.game = None;
        self.stop(secs);
    }

    pub fn finished(&self) -> bool {
        self.cur.is_none() && self.game.is_none() && self.fade.is_none() && self.playlist.ids.is_empty()
    }

    pub fn render(&mut self, out: &mut [f32], gain: f32) {
        if paused() {
            out.fill(0.0);
            return;
        }
        self.render_songs(out, gain);
        let Some((mut level, step, mut left)) = self.fade else { return };
        let (frames, _) = out.as_chunks_mut::<2>();
        let fading = frames.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        for frame in &mut frames[..fading] {
            level = (level - step).max(0.0);
            frame[0] *= level;
            frame[1] *= level;
        }
        left -= fading as u64;
        self.fade = Some((level, step, left));
        if left == 0 {
            for frame in &mut frames[fading..] {
                *frame = [0.0; 2];
            }
            self.stop_music();
        }
    }

    fn render_songs(&mut self, out: &mut [f32], gain: f32) {
        PLAYING.store(self.cur.is_some(), std::sync::atomic::Ordering::Relaxed);
        let frames = out.len() / 2;
        let start = self.game.as_ref().map_or(0, |g| g.clock);
        if let Some(g) = self.game.as_mut() {
            g.clock += frames as u64;
        }
        let mut f = 0;
        while f < frames {
            if self.cur.is_none() {
                if self.game.is_some() {
                    if let Err(wait) = self.poll(start + f as u64) {
                        let n = wait.min((frames - f) as u64) as usize;
                        out[f * 2..(f + n) * 2].fill(0.0);
                        f += n;
                    }
                    continue;
                }
                self.cur = self.open_next();
                if self.cur.is_none() {
                    out[f * 2..].fill(0.0);
                    return;
                }
            }
            let s = self.cur.as_mut().unwrap();
            if s.pos * 2 >= s.buf.len() {
                s.buf.clear();
                s.pos = 0;
                match Self::refill(s, &mut self.tmp) {
                    Refill::More => {}
                    Refill::Behind => {
                        out[f * 2..].fill(0.0);
                        return;
                    }
                    Refill::End => self.cur = None,
                }
                continue;
            }
            let g = gain * s.gain;
            out[2 * f] = s.buf[2 * s.pos] * g;
            out[2 * f + 1] = s.buf[2 * s.pos + 1] * g;
            s.pos += 1;
            f += 1;
        }
    }

    fn refill(s: &mut SongStream, tmp: &mut Vec<f32>) -> Refill {
        let id = s.id;
        match &mut s.source {
            SongSource::Disc(d) => d.decode_block(id, &mut s.buf, tmp),
            SongSource::Refused => Refill::Behind,
            SongSource::Package { stream, .. } => {
                s.buf.resize(PACKAGE_CHUNK * 2, 0.0);
                let n = stream.render(&mut s.buf);
                s.buf.truncate(n * 2);
                if n > 0 {
                    return Refill::More;
                }
                match stream.ended() {
                    None => Refill::Behind,
                    Some(Ok(())) => Refill::End,
                    Some(Err(e)) => {
                        ssx_core::eprintln!("musicbox: song {id:#x} ended: {e}");
                        Refill::End
                    }
                }
            }
        }
    }
}

impl DiscSong {
    fn decode_block(&mut self, id: u32, buf: &mut Vec<f32>, tmp: &mut Vec<f32>) -> Refill {
        let (channels, dec) = (&mut self.channels, &mut self.dec);
        self.lease.with(|slot| Self::decode_from(slot, channels, dec, id, buf, tmp)).unwrap_or(Refill::End)
    }

    fn decode_from(
        slot: &mut Slot,
        channels: &mut usize,
        song_dec: &mut Option<SectionDecoder>,
        id: u32,
        buf: &mut Vec<f32>,
        tmp: &mut Vec<f32>,
    ) -> Refill {
        loop {
            let block = match slot.next_block() {
                Next::Block(b) => b,
                Next::Pending => return Refill::Behind,
                Next::Idle => return Refill::End,
                Next::Failed { error, .. } => {
                    ssx_core::eprintln!("musicbox: sound {id:#x}: {error}");
                    return Refill::End;
                }
            };
            match block.ty {
                BlockType::Header => {
                    let header = match ssx_formats::eaac::SoundHeader::parse(block.payload) {
                        Ok(h) if h.version == 1 && !h.looped => h,
                        Ok(h) => {
                            ssx_core::eprintln!("musicbox: sound {id:#x}: header {h:?} not a one-shot SPS sound");
                            return Refill::End;
                        }
                        Err(e) => {
                            ssx_core::eprintln!("musicbox: sound {id:#x}: {e:#}");
                            return Refill::End;
                        }
                    };
                    *channels = usize::from(header.channels);
                    match SectionDecoder::new(header.channels) {
                        Ok(d) => *song_dec = Some(d),
                        Err(e) => {
                            ssx_core::eprintln!("musicbox: sound {id:#x}: {e:#}");
                            return Refill::End;
                        }
                    }
                }
                BlockType::Data => {
                    let Some(dec) = song_dec.as_mut() else {
                        ssx_core::eprintln!("musicbox: sound {id:#x}: a data block before the H block");
                        return Refill::End;
                    };
                    tmp.clear();
                    let Ok(n) = dec.decode_payload(block.payload, tmp) else {
                        ssx_core::eprintln!("musicbox: sound {id:#x}: an undecodable block");
                        return Refill::End;
                    };
                    let ch = *channels;
                    for k in 0..n.min(block.samples as usize) {
                        if ch == 1 {
                            buf.extend_from_slice(&[tmp[k], tmp[k]]);
                        } else {
                            buf.extend_from_slice(&tmp[k * ch..k * ch + 2]);
                        }
                    }
                    return Refill::More;
                }
                BlockType::End | BlockType::Other => return Refill::End,
            }
        }
    }
}

impl LicensedMusic {
    pub fn now_playing(&self) -> Option<String> {
        self.cur.as_ref().and_then(|s| self.mb.song(s.id)).map(Song::label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: u32, level: u32, weight: u32) -> Song {
        Song { id, unk: [1, 1, level, 100, weight, 4], info: Vec::new() }
    }

    fn one_song(count: usize) -> Vec<u8> {
        let mut d = b"MBSI".to_vec();
        for v in [0x0002_0002u32, 0, 0x14, 0, u32::try_from(count).unwrap(), 0x1c] {
            d.extend(v.to_be_bytes());
        }
        d.extend(0xBEu32.to_be_bytes());
        for v in [1u32, 1, 1, 100, 100, 4, 1, 0x40] {
            d.extend(v.to_be_bytes());
        }
        for v in [0x48u32, 0x4E] {
            d.extend(v.to_be_bytes());
        }
        d.extend(b"Index\0");
        d.extend(b"101\0");
        d
    }

    #[test]
    fn the_song_tables_header_is_the_record_count() {
        let songs = parse_song_info(&one_song(1)).unwrap();
        assert_eq!(songs.len(), 1);
        assert_eq!((songs[0].id, songs[0].get("Index")), (0xBE, Some("101")));
        assert!(parse_song_info(&one_song(2)).is_err());
    }

    #[test]
    fn a_song_switched_off_is_never_a_candidate() {
        let songs = vec![song(1, 1, 100), song(2, 0, 100), song(3, 1, 100), song(4, 1, 0)];
        assert_eq!(select_levelled(&songs, &[1, 2, 3, 4]), [1, 3], "level 0 and weight 0 are left out");
        let off = vec![song(1, 0, 100), song(2, 0, 100)];
        assert!(select_levelled(&off, &[1, 2]).is_empty(), "the level starts at 1: all off plays nothing");
    }

    #[test]
    fn the_highest_level_wins_and_level_3_ends_the_scan() {
        let songs = vec![song(1, 1, 100), song(2, 2, 100), song(3, 1, 100), song(4, 2, 100), song(5, 3, 100)];
        assert_eq!(select_levelled(&songs, &[1, 2, 3, 4]), [2, 4]);
        assert_eq!(select_levelled(&songs, &[1, 5, 2]), [5]);
    }
}
