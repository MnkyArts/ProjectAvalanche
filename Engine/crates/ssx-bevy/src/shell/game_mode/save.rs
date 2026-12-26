use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::Instant;

use anyhow::{Context, Result, anyhow};
use bevy::prelude::{error, info, warn};
use ssx_assets::career::Profile;
use ssx_assets::career::save::credits::{self, Applied, Entry};
use ssx_assets::career::save::{SaveExtras, SaveSchema};
use ssx_assets::musicbox::opener::Opener;
use ssx_content::audio::opener::mark;
use ssx_content::hash::ContentHash;
use ssx_content::profile_state::ModState;
use ssx_ui::game::GameUi;

use super::summary;

mod achievements;
mod writer;

const MAX_REASONS_SHOWN: usize = 2048;

pub struct SaveSlot {
    path: PathBuf,
    pub(super) schema: SaveSchema,
    pub(super) extras: SaveExtras,
    headed: bool,
    pub(super) damaged: bool,
    pub(super) found: bool,
    tickets: u64,
    asides: Arc<writer::Asides>,
    written_state: ModState,
    // PORT(choice): the profile is written on a thread of its own, the save writer (the newest save asked for, each
    // after the one before: the file whole with `ssx_files::replace`, synced, renamed, the folder synced), so that the
    // frames go on while the disk takes its time — on the frame's thread a boot's save stopped them for up to 1.3 s
    // by itself (the syncs of the new folder and the file), 16–48 s with another program writing 3 GB, and 17.5 s
    // once ended a network session (btrfs, 2026-11-16); the reads of the file and the game's exit wait for it. The
    // console's save is a job of the save-load manager (0x82457FE8 → 0x8250B278 → 0x8244E038 → `FlowProgressSave`
    // 0x8316C588 → `FlowAutoSave` 0x83173E60) that the frame loop runs over frames through the save library, the
    // dock's "Saving" icon up meanwhile.
    writer: writer::Writer,
    achievements: achievements::Record,
}

struct SaveRead {
    bytes: Option<u64>,
    hash: Option<ContentHash>,
    headed: bool,
    profile: Result<(Profile, SaveExtras)>,
}

fn size(bytes: Option<u64>) -> String {
    match bytes {
        Some(n) => format!("{n} bytes"),
        None => "not a plain file".to_string(),
    }
}

impl SaveSlot {
    fn read(path: &Path, schema: &SaveSchema) -> Result<Option<SaveRead>> {
        let max = ssx_formats::save::MAX_FILE_LEN;
        let refused =
            |bytes, why: String| Ok(Some(SaveRead { bytes, hash: None, headed: false, profile: Err(anyhow!(why)) }));
        let file = match ssx_files::open_plain(path) {
            Ok(Some(file)) => file,
            // PORT(choice): a link, a folder, a pipe or a device at the profile's path is not read (never through a
            // link, never waiting on a pipe) and counts as a damaged profile, the dialog's "Create a new …" moving it
            // aside; the file beside it (`ssxvghosts`) and the mod state are read the same way. The console's save is
            // a file of the content package (`XamContentCreateEx` 0x833C6818), never a link.
            Ok(None) => return refused(None, "a link, a folder or another kind of file is not read".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        let len = file.metadata().with_context(|| format!("reading {}", path.display()))?.len();
        if len > max as u64 {
            return refused(Some(len), format!("larger than a profile file, {max} bytes"));
        }
        let mut bytes = Vec::with_capacity(len as usize);
        file.take(max as u64 + 1).read_to_end(&mut bytes).with_context(|| format!("reading {}", path.display()))?;
        if bytes.len() > max {
            return refused(Some(bytes.len() as u64), format!("larger than a profile file, {max} bytes"));
        }
        let (headed, profile) = match ssx_formats::save::split(&bytes) {
            Ok((header, buffer)) => {
                let profile = ssx_formats::save::ProfileFile::parse(buffer)
                    .map_err(anyhow::Error::from)
                    .and_then(|file| Profile::from_save(&file, schema));
                (header.is_some(), profile)
            }
            Err(e) => (false, Err(anyhow::Error::from(e))),
        };
        Ok(Some(SaveRead { bytes: Some(bytes.len() as u64), hash: Some(ContentHash::of(&bytes)), headed, profile }))
    }

    pub fn load(path: PathBuf, schema: SaveSchema) -> Result<(Self, Profile, String)> {
        let asides = Arc::new(writer::Asides::default());
        let writer =
            writer::start(Arc::clone(&asides)).context("the profile's save writer (a thread) could not start")?;
        let (achievements, achieved) = achievements::Record::load(&path, ssx_ui::game::achievements::is_registered)
            .context("the achievements' writer (a thread) could not start")?;
        let slot = |path, schema, extras, headed, damaged| SaveSlot {
            path,
            schema,
            extras,
            headed,
            damaged,
            found: true,
            tickets: 0,
            asides,
            written_state: ModState::default(),
            writer,
            achievements,
        };
        match Self::read(&path, &schema)? {
            None => {
                let mut note = format!("save: {} does not exist: a new profile", path.display());
                let mut s = slot(path, schema, SaveExtras::fresh(), false, false);
                s.found = false;
                note.push_str(&s.read_credits(None));
                note.push_str(&achieved);
                Ok((s, Profile::new(), note))
            }
            Some(SaveRead { bytes, hash, headed, profile: Ok((mut profile, extras)) }) => {
                let mut s = slot(path, schema, extras, headed, false);
                let credits = s.read_credits(hash.as_ref().map(|h| (h, &mut profile)));
                let mut note = format!("save: loaded {} ({}): {}", s.path.display(), size(bytes), summary(&profile));
                note.push_str(&credits);
                note.push_str(&s.read_mod_state(&mut profile));
                note.push_str(&s.read_package_record(&mut profile));
                note.push_str(&achieved);
                Ok((s, profile, note))
            }
            Some(SaveRead { bytes, profile: Err(e), .. }) => {
                // PORT(choice): a file whose CRC is right but whose chunks the port cannot read (another chunk count, a
                // chunk refused) is damaged too: the dialog asks and the file is kept aside before a write. The console
                // never writes such a file; reading one, its chunk loader 0x825580D0 (from 0x82506BD0) loads nothing
                // when the count is not the registered count (+8) and reports no error, so the game starts a fresh
                // profile without a dialog and its next save replaces the file.
                let mut note = format!(
                    "save: ERROR: {} ({}) is not a profile the game can read ({e:#}); a new profile starts and the \
                     sign-in asks what to do with the file",
                    path.display(),
                    size(bytes),
                );
                let s = slot(path, schema, SaveExtras::fresh(), false, true);
                note.push_str(&s.read_credits(None));
                note.push_str(&achieved);
                Ok((s, Profile::new(), note))
            }
        }
    }

    pub(super) fn describe(&self, no_saving: bool) -> String {
        self.writer.settle();
        let state = if no_saving {
            "not written in this session (continue without saving)".to_string()
        } else if self.damaged {
            "damaged and not written (the dialog was not answered)".to_string()
        } else {
            match Self::read(&self.path, &self.schema) {
                Ok(Some(SaveRead { bytes, hash, profile: Ok((mut p, _)), .. })) => {
                    if let Some(hash) = hash {
                        credits::apply_record(&self.path, &hash, &mut p);
                    }
                    format!("{}, reads back: {}", size(bytes), summary(&p))
                }
                Ok(Some(SaveRead { bytes, profile: Err(e), .. })) => {
                    format!("ERROR {}, not a profile: {e:#}", size(bytes))
                }
                Ok(None) => "not written yet".to_string(),
                Err(e) => format!("ERROR {e:#}"),
            }
        };
        format!("{}: {state}", self.path.display())
    }

    fn read_mod_state(&mut self, profile: &mut Profile) -> String {
        let state = ssx_content::profile_state::state_path(&self.path);
        let mut unread = self.asides.state_unread.lock().unwrap_or_else(PoisonError::into_inner);
        self.written_state = ModState::default();
        match ModState::read_file(&state) {
            Ok(Some(st)) => {
                *unread = None;
                let note = format!("; mod state: {} entries", st.entries.len());
                self.written_state = st.clone();
                profile.mod_state = st;
                note
            }
            Ok(None) => {
                *unread = None;
                String::new()
            }
            Err(e) => {
                let shown = ssx_core::text::shown_max(&e, MAX_REASONS_SHOWN).to_string();
                let note = format!("; ERROR: the mod state is not read ({shown}); it is kept aside at the next save");
                *unread = Some(shown);
                note
            }
        }
    }

    fn read_credits(&self, read: Option<(&ContentHash, &mut Profile)>) -> String {
        let mut state = self.asides.credits.lock().unwrap_or_else(PoisonError::into_inner);
        let (applied, on_disk) = match read {
            Some((hash, profile)) => {
                let (applied, kept) = credits::apply_record(&self.path, hash, profile);
                state.kept = kept;
                (applied, Some(Entry { save: *hash, credits: profile.credits(), earned: profile.earned() }))
            }
            None => match credits::CreditsRecord::read_file(&self.path) {
                Ok(r) => {
                    state.kept = r.and_then(|r| r.kept());
                    (Applied::NoRecord, None)
                }
                Err(e) => {
                    state.kept = None;
                    (Applied::Unread(format!("{e:#}")), None)
                }
            },
        };
        state.on_disk = on_disk;
        state.unread = matches!(applied, Applied::Unread(_));
        match applied {
            Applied::NoRecord | Applied::NotForThisSave => String::new(),
            Applied::Taken(e) => {
                format!("; credits {} and earned {} from their record beside the save", e.credits, e.earned)
            }
            Applied::Disagrees(e) => format!(
                "; the credits record names this save with credits {} and earned {}, which its fields do not hold: the \
                 save's stand",
                e.credits, e.earned
            ),
            Applied::Unread(why) => {
                let shown = ssx_core::text::shown_max(&why, MAX_REASONS_SHOWN).to_string();
                format!("; ERROR: the credits record is not read ({shown}); it is kept aside at the next save")
            }
        }
    }

    fn read_package_record(&self, profile: &mut Profile) -> String {
        use ssx_assets::career::save::packages::PackageRecord;
        let unread = &self.asides.record_unread;
        match PackageRecord::read_file(&self.path) {
            Ok(r) => {
                unread.store(false, std::sync::atomic::Ordering::Release);
                profile.package_record = r.unwrap_or_default();
                let n = profile.package_record.writes.len();
                if n > 0 {
                    format!("; written by {n} package(s) (their record beside the save)")
                } else {
                    String::new()
                }
            }
            Err(e) => {
                unread.store(true, std::sync::atomic::Ordering::Release);
                let shown = ssx_core::text::shown_max(&format!("{e:#}"), MAX_REASONS_SHOWN).to_string();
                format!("; ERROR: the packages' record is not read ({shown}); it is kept aside at the next save")
            }
        }
    }

    pub(super) fn retry(&mut self) -> Option<Profile> {
        self.writer.settle();
        match Self::read(&self.path, &self.schema) {
            Ok(Some(SaveRead { bytes, hash, headed, profile: Ok((mut profile, extras)) })) => {
                let credits = self.read_credits(hash.as_ref().map(|h| (h, &mut profile)));
                let mut state = credits;
                state.push_str(&self.read_mod_state(&mut profile));
                state.push_str(&self.read_package_record(&mut profile));
                info!("save: retry: loaded {} ({}): {}{state}", self.path.display(), size(bytes), summary(&profile));
                self.extras = extras;
                self.headed = headed;
                self.damaged = false;
                Some(profile)
            }
            Ok(None) => {
                info!("save: retry: {} is gone: the new profile stays", self.path.display());
                self.damaged = false;
                None
            }
            Ok(Some(SaveRead { bytes, profile: Err(e), .. })) => {
                error!("save: retry: {} ({}) still is not a profile ({e:#})", self.path.display(), size(bytes));
                None
            }
            Err(e) => {
                error!("save: retry: {e:#}");
                None
            }
        }
    }

    // PORT(choice): the damaged file is kept aside under another name: the port deletes no player's file (deleting one
    // needs the user's word, none given; kept aside as recommended). The console deletes it:
    // the load flow's save (state 0x11, `FlowAutoSave`) finds the content (0x16 → 0x18), deletes the file it replaces
    // (`FlowSave` state 2, `OperationDelete` 0x83176FF0) and creates a new content package — each save of the game a
    // new timestamped name, the old one gone (Xenia, 2026-11-30: `ssxvprofile 20261114100828A` replaced by
    // `ssxvprofile 20261130020235A` at one save).
    pub(super) fn replace_damaged(&mut self) {
        self.damaged = false;
        self.asides.damaged.store(true, std::sync::atomic::Ordering::Release);
        info!("save: {} is kept aside by the save writer before the new profile is written", self.path.display());
    }

    pub(super) fn profile_into(
        &self,
        game: &mut GameUi,
        profile: Profile,
        big_root: &Path,
    ) -> Option<ssx_assets::sfx::settings::AudioSettings> {
        let stored_audio = self.extras.audio_settings();
        if let Some(fe) = game.fe.as_mut() {
            fe.profile = profile;
            fe.profile.adopt_mod_state(&fe.career);
            for p in &fe.profile.made_problems {
                warn!("save: a run-time item's entry is not read: {p}");
            }
            let folder = ssx_content::item::copies::folder_of(&self.path);
            let n =
                ssx_assets::content::GameContent::of(big_root).set_item_textures(&folder, fe.profile.made_textures());
            if !fe.profile.made.is_empty() {
                info!(
                    "save: {} run-time items, {n} of their textures' copies in {}",
                    fe.profile.made.len(),
                    folder.display()
                );
            }
            fe.friends.load_hidden(&self.extras.activity.hidden_friends);
            fe.counters = ssx_ui::game::activity::Counters::from_words(self.extras.activity.while_out);
            let chunk6 =
                ssx_ui::game::challenges::save::load(&self.extras.recommend, ssx_ui::game::signin::glue::hub_clock());
            (fe.recommend.likes.drops, fe.recommend.likes.gear) = (chunk6.ring, chunk6.map);
            fe.recommend.since = chunk6.since;
            fe.playtime.watch = ssx_ui::game::fe::playtime::Stopwatch::loaded(self.extras.flow_time);
            fe.music.set_flags(&self.extras.song_flags());
            Self::music_switches_from(fe);
            fe.profile.campaign_globe.merge_start(&fe.campaign_start);
            fe.profile.own_campaign_riders(&fe.rules);
            ssx_ui::game::stats::register(&mut fe.profile, fe.executable);
            if let Some(a) = &stored_audio {
                fe.audio_store = ssx_ui::game::fe::settings::audio_values(a);
            }
        }
        self.front_end_into(&mut game.values);
        if let Some(a) = &stored_audio {
            for (id, v) in a.ui_values() {
                game.values.set_int(id as u16, v);
            }
        }
        stored_audio
    }

    fn music_switches_from(fe: &mut ssx_ui::game::fe::FrontEnd) {
        let keys = fe.music.package_keys();
        let listed: std::collections::BTreeSet<&ssx_content::ContentId> = keys.iter().collect();
        let (switches, reasons) = fe.profile.music_switches(&keys);
        fe.music.set_package_switches(&switches);
        for r in reasons {
            fe.note(format!("save: WARNING: a music switch of the mod state is not taken: {r}"));
        }
        let kept = fe
            .profile
            .mod_state
            .entries
            .iter()
            .filter(|(id, f)| id.kind() == ssx_content::Kind::Music && f.contains_key("on") && !listed.contains(id))
            .count();
        let off = switches.iter().filter(|(_, on)| !on).count();
        if !keys.is_empty() || kept > 0 {
            fe.note(format!(
                "save: music switches: {} package songs listed, {off} off; {kept} switches of songs not mounted kept",
                keys.len()
            ));
        }
    }

    pub(super) fn music_switches_into(&self, fe: &mut ssx_ui::game::fe::FrontEnd) {
        for key in fe.profile.set_music_switches(&fe.music.package_switches()) {
            warn!(
                "save ({}): the switch of {key} is not kept: the mod state holds {} entries already",
                self.path.display(),
                ssx_content::profile_state::MAX_ENTRIES
            );
        }
    }

    pub(super) fn front_end_from(&mut self, values: &ssx_ui::game::values::UiValues) {
        let c = &mut self.extras.front_end;
        c.controller_scheme = values.int(0x1F0) as u32;
        c.low_survive_never_show = u8::from(values.bool(0x9E));
        c.restart_never_show = u8::from(values.bool(0x9D));
    }

    fn front_end_into(&self, values: &mut ssx_ui::game::values::UiValues) {
        let c = &self.extras.front_end;
        values.set_int(0x1F0, c.controller_scheme as i32);
        values.set_bool(0x9E, c.low_survive_never_show != 0);
        values.set_bool(0x9D, c.restart_never_show != 0);
    }

    pub(super) fn write(&mut self, profile: &Profile, why: &str) -> Option<u64> {
        if self.damaged {
            warn!("save ({why}) not written: {} is damaged and the dialog is not answered", self.path.display());
            return None;
        }
        let asked = Instant::now();
        let file = match profile.to_save(&self.schema, &self.extras) {
            Ok(file) => file,
            Err(e) => {
                error!("save ({why}) failed: {} — {e:#}", self.path.display());
                return None;
            }
        };
        let bytes = if self.headed { file.write_headed() } else { file.write() };
        let credits = Entry::of(profile, &bytes);
        let state = profile.state_to_write();
        self.written_state = state.clone();
        self.tickets += 1;
        writer::ask(
            &self.writer,
            writer::Job {
                why: why.to_string(),
                path: self.path.clone(),
                bytes,
                state,
                released: profile.released_copies.clone(),
                summary: summary(profile),
                asked,
                made: asked.elapsed(),
                ticket: self.tickets,
                packages: writer::Packages { record: profile.package_record.clone(), wrote: profile.package_wrote },
                credits,
            },
        );
        Some(self.tickets)
    }

    // PORT(choice): a ride's opener marks are written to the mod state file beside the save when the song starts, alone
    // and on the last save's state, so that a ride without results (a free ride, a quit) keeps them when the game is
    // closed before its next save; the console's MusicBox has no opener and writes nothing of its picks.
    pub(super) fn write_marks(&mut self, started: &[Opener], no_saving: bool) -> Option<String> {
        let what = "a ride's opener marks";
        if no_saving {
            return Some(format!("save ({what}): not written (continue without saving)"));
        }
        if self.damaged {
            return Some(format!(
                "save ({what}): not written: {} is damaged and the dialog is not answered",
                self.path.display()
            ));
        }
        if !self.found && self.tickets == 0 {
            return Some(format!("save ({what}): the profile's first save writes them"));
        }
        let mut state = self.written_state.clone();
        for o in started {
            mark(&mut state, &o.key, o.rule, o.day);
        }
        if state == self.written_state {
            return None;
        }
        self.written_state = state.clone();
        writer::ask_state(&self.writer, writer::StateJob { why: what.into(), path: self.path.clone(), state });
        None
    }

    pub(super) fn outcome(&self, ticket: u64) -> Option<bool> {
        let (done, ok) = *self.asides.finished.lock().unwrap_or_else(PoisonError::into_inner);
        (done >= ticket).then_some(ok)
    }

    pub(super) fn achievements_into(&mut self, fe: &mut ssx_ui::game::fe::FrontEnd) {
        if let Some(record) = self.achievements.take_loaded() {
            fe.achievements.unlocked = record;
        }
    }

    pub(super) fn write_achievements(&self, fe: &mut ssx_ui::game::fe::FrontEnd) {
        if fe.take_achievements_changed() {
            self.achievements.write(&self.path, &fe.achievements.unlocked);
        }
    }

    pub(super) fn writing(&self) -> bool {
        self.writer.writing()
    }

    pub(super) fn achievements_writing(&self) -> bool {
        self.achievements.writing()
    }

    pub(super) fn settle(&self) {
        self.writer.settle();
        self.achievements.settle();
    }
}

impl Drop for SaveSlot {
    fn drop(&mut self) {
        if !self.writer.finish() {
            error!("save: the save writer stopped with a panic");
        }
        if !self.achievements.finish() {
            error!("save: the achievements' writer stopped with a panic");
        }
    }
}

#[cfg(test)]
mod tests;
