use std::sync::mpsc::TryRecvError;
use std::time::Instant;

use anyhow::{Context, Result};
use bevy::prelude::{Assets, Camera, Commands, Image, Query, Sprite, Vec2, Visibility, default, error, info, warn};
use ssx_ui::game::GameUi;

use super::world::speech_block;
use super::{LoadedLevel, Shell, Stage, WorldOp, ride_shot_path, screenshot};
use crate::audio::music::frontend::FrontEndAudio;
use crate::ride::Ride;
use crate::shell::game_level;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DeviceWrite {
    Profile(u64),
    Ghosts(u64),
    Done(bool),
}
use crate::shell::level::{self, LevelData, LevelSpec, TerrainShading};
use crate::ui;

impl Shell {
    pub(super) fn fade_shot(&mut self, commands: &mut Commands, alpha: f32, fe_time: f64) {
        if self.fade_shots == 0 {
            return;
        }
        let ended = alpha <= 0.0 && self.fade_last > 0.0;
        self.fade_last = alpha;
        if alpha <= 0.0 && !ended {
            self.fade_frames = 0;
            return;
        }
        if ended || self.fade_frames.is_multiple_of(3) {
            self.fade_shots -= 1;
            let name = format!("fade_{fe_time:07.2}_{alpha:.3}.png");
            screenshot(commands, self.shot_dir.join(name), false);
        }
        self.fade_frames += 1;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn play_movie(
        &mut self,
        ui: &mut GameUi,
        dt: f64,
        window: Vec2,
        images: &mut Assets<Image>,
        sprites: &mut Query<(&mut Sprite, &mut Visibility)>,
        cameras: &mut Query<&mut Camera>,
        audio: Option<&mut FrontEndAudio>,
    ) {
        let wanted = ui.fe.as_ref().and_then(|x| x.movie.as_ref().map(|m| m.name.clone()));
        let serial = ui.fe.as_ref().map_or(0, |x| x.movie_serial);
        match (&mut self.movie, wanted) {
            (None, Some(_)) if self.movie_ended == Some(serial) => {}
            (None, Some(name)) => {
                let content = ssx_assets::content::GameContent::of(&self.big_root);
                let lang = ui::movie::movie_language(&self.lang);
                let fmv = ssx_assets::content::fmv::movie_id(&name)
                    .ok_or_else(|| anyhow::anyhow!("movie {name}: not a movie id"))
                    .and_then(|id| content.fmv(&id).ok_or_else(|| anyhow::anyhow!("movie {id} not found")));
                match fmv.and_then(|f| ui::movie::MoviePlayback::open_fmv(&name, &f, &content, images, lang)) {
                    Ok(m) => {
                        info!("shell: movie {name} ({})", m.describe());
                        if let Ok((mut sprite, mut v)) = sprites.get_mut(self.movie_sprite) {
                            sprite.image = m.image.clone();
                            *v = Visibility::Visible;
                        }
                        if let Some(a) = audio {
                            a.movie_started();
                            a.movie_audio(m.audio());
                        }
                        self.movie = Some(m);
                    }
                    Err(e) => {
                        error!("{e:#}");
                        self.movie_ended = Some(serial);
                        self.host.finish_movie(ui);
                    }
                }
            }
            (Some(m), Some(name)) if m.name == name => {
                let stopped = ui.fe.as_ref().is_some_and(|fe| fe.movie_stop);
                if m.advance(dt, images) || m.time >= self.movie_cap || stopped {
                    if let Some((id, source, why)) = m.failure() {
                        error!("shell: movie {name} ({id} of {source}) stopped at {:.2} s: {why}", m.time);
                        ssx_assets::content::GameContent::of(&self.big_root).refuse_fmv(id, source, why);
                    }
                    if let Some(counts) = m.picture_counts() {
                        info!("shell: movie {name}: {counts}");
                    }
                    self.movie = None;
                    self.movie_ended = Some(serial);
                    self.host.finish_movie(ui);
                }
            }
            (Some(_), _) => self.movie = None,
            (None, None) => {}
        }
        if self.movie.is_none()
            && let Ok((_, mut v)) = sprites.get_mut(self.movie_sprite)
        {
            *v = Visibility::Hidden;
        }
        if let Some(m) = &self.movie
            && let Some(size) = images.get(&m.image).map(Image::size_f32).filter(|s| s.x > 0.0 && s.y > 0.0)
            && let Ok((mut sprite, _)) = sprites.get_mut(self.movie_sprite)
        {
            let whole = size * (window.x / size.x).min(window.y / size.y);
            if sprite.custom_size != Some(whole) {
                sprite.custom_size = Some(whole);
            }
        }
        if let Ok(mut c) = cameras.get_mut(self.movie_camera) {
            c.is_active = self.movie.is_some();
            c.clear_color = bevy::prelude::ClearColorConfig::Custom(bevy::prelude::Color::BLACK);
        }
        self.host.viewer_movie_frame = self.movie.as_ref().map(ui::movie::MoviePlayback::frame);
    }

    pub(super) fn stage_step(
        &mut self,
        ui: &mut GameUi,
        level: Option<&game_level::LevelGame>,
        ride: Option<&Ride>,
        mut live: Option<&mut crate::shell::live::LiveSession>,
    ) {
        match self.stage {
            Stage::Menus => {
                let Some(launch) = ui.fe.as_ref().and_then(|f| f.launch.clone()) else { return };
                if self.max_rides.is_some_and(|n| self.rides >= n) {
                    return;
                }
                let _ = self.host.frame(ui, 0.0);
                let rules = live.as_deref().filter(|l| !l.ending()).and_then(|l| l.rules);
                if let (Some(l), Some(fe)) = (live.as_deref_mut(), ui.fe.as_mut()) {
                    if l.ending() {
                        return;
                    }
                    l.level = crate::shell::live::LiveLevel::Loading;
                    self.live_away = None;
                    self.live_profile.get_or_insert_with(|| fe.profile.clone());
                    self.live_playtime.get_or_insert(fe.playtime.watch);
                    fe.network_session = true;
                }
                let started = match launch.map.clone() {
                    Some(map) => self.start_map_load(ui, &launch, &map, rules, None),
                    None => {
                        let Some(friend_ghost) = self.friend_ghost_load(ui, &launch, rules.is_some()) else { return };
                        let own_ghost = match friend_ghost {
                            Some(_) => None,
                            None => {
                                let Some(own_ghost) = self.own_ghost_load(ui, &launch, rules.is_some()) else { return };
                                own_ghost
                            }
                        };
                        match self.map_event_launch(&launch) {
                            Some(map) => {
                                let event = super::maps::MapEvent { own_ghost, friend_ghost };
                                self.start_map_load(ui, &launch, &map, rules, Some(event))
                            }
                            None => self.start_load(ui, &launch, rules, own_ghost, friend_ghost),
                        }
                    }
                };
                match started {
                    Ok(()) => {
                        self.launch = Some(launch);
                        self.stage = Stage::Loading;
                        self.segment_started = false;
                    }
                    Err(e) => {
                        error!("shell: the level did not start: {e:#}");
                        let why = format!("{e:#}");
                        self.level_lost(ui, Some(&launch), &why, live);
                    }
                }
            }
            Stage::Loading => {
                let Some((rx, since)) = self.loading.as_mut() else { return };
                let received = match rx.get_mut() {
                    Ok(rx) => rx.try_recv(),
                    Err(_) => Err(TryRecvError::Disconnected),
                };
                match received {
                    Ok(Ok(loaded)) => {
                        info!("shell: the level's data arrived after {:.2} s", since.elapsed().as_secs_f32());
                        self.loading = None;
                        self.set_op(WorldOp::Spawn(Box::new(loaded)));
                        self.stage = Stage::Level;
                        #[cfg(feature = "scripts")]
                        {
                            self.relaunched = false;
                        }
                    }
                    Ok(Err(e)) => {
                        error!("shell: the level did not load: {e:#}");
                        self.loading = None;
                        let launch = self.launch.clone();
                        let why = format!("{e:#}");
                        self.level_lost(ui, launch.as_ref(), &why, live);
                    }
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => {
                        error!("shell: the level's loader ended without a level");
                        self.loading = None;
                        let launch = self.launch.clone();
                        let why = "the level's loader ended without a level";
                        self.level_lost(ui, launch.as_ref(), why, live);
                    }
                }
            }
            Stage::Level => {
                if ui.fe.as_ref().is_some_and(|f| !f.in_drop) {
                    if let Some(l) = level {
                        info!("shell: level {} ends: {}", self.rides, l.summary());
                    }
                    let change_gear = ui.fe.as_ref().is_some_and(|f| f.change_gear);
                    let live_level = live.is_some();
                    if let Some(l) = live
                        && !l.ending()
                    {
                        if l.relaunch.is_some() {
                            info!("shell: the network session's level was left for the next round's drop");
                            l.level = crate::shell::live::LiveLevel::Next;
                        } else if change_gear {
                            info!("shell: the network session's level was left for the equipment: the session stays");
                            l.level = crate::shell::live::LiveLevel::Away;
                            self.live_away = Some(super::live::Away::default());
                        } else {
                            info!("shell: the network session's level was left: the server is left");
                            l.level = crate::shell::live::LiveLevel::Left;
                            l.end = Some(crate::shell::live::LiveEnd {
                                reason: None,
                                #[cfg(feature = "net")]
                                refusal: None,
                            });
                        }
                    }
                    let map_level = self.launch.as_ref().is_some_and(|l| l.map.is_some());
                    match ride {
                        Some(_) if map_level => {
                            info!("shell: a map's ride: no stats and no badge progress to the career")
                        }
                        Some(r) if !live_level => {
                            game_level::stats_from_ride(ui, r);
                            let n = ui.fe.as_ref().map_or(0, |f| f.badge_progress.len());
                            info!("shell: the badge manager has the progress of {n} badges");
                        }
                        Some(_) => {
                            info!("shell: a network session's ride: no stats and no badge progress to the career")
                        }
                        None => {}
                    }
                    if let Some(fe) = ui.fe.as_mut() {
                        ssx_ui::game::stats::level_end(fe);
                    }
                    self.set_op(WorldOp::Teardown);
                    self.stats_in = Some(120);
                    self.back_to_menus(ui);
                }
            }
        }
    }

    fn set_op(&mut self, op: WorldOp) {
        if let Ok(o) = self.op.get_mut() {
            *o = Some(op);
        }
    }

    fn level_lost(
        &mut self,
        ui: &mut GameUi,
        launch: Option<&ssx_ui::game::fe::Launch>,
        why: &str,
        live: Option<&mut crate::shell::live::LiveSession>,
    ) {
        error!("shell: the level did not come up: back to the front end (no result is posted)");
        match live {
            // PORT(choice): a network session's level that did not come up ends the session as the player's own leave
            // does (`LiveLevel::Left`, the session's end with the reason: the network session closes the connection
            // with netcode's disconnect packets, the server logs "the client left" and takes the rider out of its
            // instance, `Instance::leave`, and off the other players' rosters); the reason is shown on the menu the
            // session came from. Kept connected, the rider stayed `Joined` on the server (status Joining on every
            // roster: it never sent its look) and was counted present in a round mode's lobby, every round's loading
            // waiting `load_timeout` for its `Loaded`, while this game sat on the menus with its level `Loading`. The
            // console has no such state: its file error leaves the title for the dashboard (0x8287CFE0 →
            // XamLoaderLaunchTitle), nothing of the title stays behind.
            Some(l) => {
                if l.level_lost(ssx_ui::game::fe::level_lost::session_reason(why)) {
                    warn!("shell: the network session's level did not come up: the server is left");
                }
            }
            None => self.map_refused(ui, launch, why),
        }
        #[cfg(feature = "scripts")]
        if std::mem::take(&mut self.relaunched) {
            self.relaunch_lost = Some(why.to_string());
        }
        ui.fe_call(|fe, env| ssx_ui::game::fe::level_lost::lost(fe, env, why));
        let _ = ui.take_requests();
        self.back_to_menus(ui);
    }

    fn back_to_menus(&mut self, ui: &mut GameUi) {
        ui.fe_call(ssx_ui::game::fe::flow::front_end_entered);
        self.stage = Stage::Menus;
        self.launch = None;
        self.rides_done += 1;
        self.next_segment();
    }

    pub(super) fn next_segment(&mut self) {
        if std::mem::replace(&mut self.segment_started, true) {
            return;
        }
        if let Some(seg) = self.segments.pop_front() {
            let t0 = self.host.time;
            self.host.script.extend(seg.into_iter().map(|(t, s)| (t0 + t, s)));
        }
    }

    pub(super) fn write_save(
        &mut self,
        ui: &mut GameUi,
        why: &str,
        audio: Option<&FrontEndAudio>,
        ride: Option<&Ride>,
    ) -> DeviceWrite {
        if self.live_profile.is_some() {
            info!("shell: {why}: not saved (a network session's level)");
            return DeviceWrite::Done(true);
        }
        if let Some(mut a) = audio.and_then(FrontEndAudio::settings) {
            for (id, v) in super::audio_values(&super::settings_values(&ui.values)) {
                a.set_ui(id, v);
            }
            self.save.extras.store_audio(&self.save.schema, &a);
        }
        if let Some(fe) = ui.fe.as_mut() {
            self.save.extras.set_song_flags(&self.save.schema, &fe.music.flags());
            self.save.music_switches_into(fe);
            self.save.extras.activity.hidden_friends = fe.friends.save_hidden();
            self.save.extras.activity.while_out = fe.counters.words();
            let likes = &fe.recommend.likes;
            let skipped = self.save.extras.recommend.unk_skipped;
            let now = ssx_ui::game::signin::glue::hub_clock();
            self.save.extras.recommend = ssx_ui::game::challenges::save::save(now, &likes.drops, &likes.gear, skipped);
            self.save.extras.flow_time = fe.playtime.watch.saved(ssx_ui::game::fe::playtime::time_base());
        }
        if let Some(r) = ride {
            game_level::stats_from_ride(ui, r);
        }
        let ticket = ui.fe.as_ref().and_then(|fe| self.save.write(&fe.profile, why));
        ticket.map_or(DeviceWrite::Done(false), DeviceWrite::Profile)
    }

    pub(super) fn device_frame(&mut self, ui: &mut GameUi, audio: Option<&FrontEndAudio>, ride: Option<&Ride>) {
        use ssx_ui::game::fe::savemgr::Group;
        if let Some(group) = ui.fe.as_mut().and_then(|fe| fe.savemgr.take_write()) {
            self.device = Some(match group {
                Group::Profile => self.write_save(ui, "the save library's profile write", audio, ride),
                Group::Ghosts => self.ghosts.write_pending().map_or(DeviceWrite::Done(true), DeviceWrite::Ghosts),
            });
        }
        let ended = match self.device {
            Some(DeviceWrite::Done(ok)) => Some(ok),
            Some(DeviceWrite::Profile(t)) => self.save.outcome(t),
            Some(DeviceWrite::Ghosts(t)) => self.ghosts.outcome(t),
            None => None,
        };
        if let Some(ok) = ended {
            self.device = None;
            if let Some(fe) = ui.fe.as_mut() {
                fe.savemgr.written(ok);
            }
        }
    }

    // PORT(choice): the exit's wait (the PC port's own Exit) shows the save icon; the console has no exit.
    pub(super) fn update_save_icon(&mut self, ui: &mut GameUi) {
        if self.exit_writing != self.save_icon {
            self.save_icon = self.exit_writing;
            let on = self.exit_writing;
            ui.fe_call(|fe, env| {
                if on || !fe.savemgr.busy() {
                    fe.busy.set_saving(env, on);
                }
            });
        }
    }

    pub(super) fn keep_ghost(&mut self, g: game_level::KeptGhost, ui: &mut GameUi) -> bool {
        if self.live_profile.is_some() {
            info!("ghosts: not kept (a network session's level)");
            return false;
        }
        if let Some(fe) = ui.fe.as_mut() {
            fe.savemgr.request_ghosts(false);
        }
        if ui.fe.as_ref().is_some_and(|fe| fe.savemgr.no_saving) {
            let added = ui.fe.as_ref().and_then(|fe| fe.profile.added_event_id(g.drop).cloned());
            return match self.ghosts.keep_in_memory(g.drop, g.score, added.as_ref(), g.new_slot) {
                Ok(Some(slot)) => {
                    info!(
                        "ghosts: drop {:#010x}'s run (best {}) kept in slot {slot} in memory: the player continues \
                     without saving, the file is not written",
                        g.drop, g.score
                    );
                    true
                }
                Ok(None) => {
                    info!(
                        "ghosts: drop {:#010x}'s best {} kept in memory without a ghost: every one of the 256 slots holds \
                     another drop's ghost (GHOSTID -1); the player continues without saving",
                        g.drop, g.score
                    );
                    true
                }
                Err(e) => {
                    error!("ghosts: drop {:#010x}'s run is not kept: {e:#}", g.drop);
                    false
                }
            };
        }
        if self.save.damaged {
            warn!("ghosts: not kept: the profile file is damaged and its dialog is not answered");
            return false;
        }
        let Some(file) = g.file else {
            warn!("ghosts: drop {:#010x}'s run is not kept: a pose sample of its recording had no block", g.drop);
            return false;
        };
        let added = ui.fe.as_ref().and_then(|fe| fe.profile.added_event_id(g.drop).cloned());
        match self.ghosts.keep(g.drop, g.score, &file, added.as_ref(), g.new_slot) {
            Ok(Some(slot)) => {
                info!(
                    "ghosts: drop {:#010x}'s run (best {}, {} samples) kept in slot {slot}",
                    g.drop,
                    g.score,
                    file.streams.first().map_or(0, |s| s.count)
                );
                true
            }
            Ok(None) => {
                info!(
                    "ghosts: drop {:#010x}'s best {} kept without a ghost: every one of the 256 slots holds another drop's \
                 ghost (GHOSTID -1, the common region saved alone)",
                    g.drop, g.score
                );
                true
            }
            Err(e) => {
                error!("ghosts: drop {:#010x}'s run is not kept: {e:#}", g.drop);
                false
            }
        }
    }

    pub(super) fn new_ghosts(&mut self) {
        match self.ghosts.write_new() {
            Ok(()) => {
                info!("ghosts: the sign-in's load failed: the ghosts group is saved anew (the library writes it)")
            }
            Err(e) => error!("ghosts: the ghosts group is not saved: {e:#}"),
        }
    }

    fn own_ghost_load(
        &mut self,
        ui: &mut GameUi,
        l: &ssx_ui::game::fe::Launch,
        live: bool,
    ) -> Option<Option<(usize, Option<ssx_assets::ghosts::GhostReplay>)>> {
        let fe = ui.fe.as_ref()?;
        // PORT(choice): a network session's ride shows no own ghost; the console has no such session (the port's
        // online play rides the server's rules).
        let best = fe.profile.explore_scores.get(&l.drop).map(|e| e.score).filter(|&s| s != u32::MAX);
        let start_drop = ssx_physics::session::bots::start_drop_runs(l.game_mode);
        let slot = match best {
            Some(best) if !live && !l.free_ride && start_drop => {
                self.ghosts.own_slot(l.drop, best, fe.profile.added_event_id(l.drop))
            }
            _ => None,
        };
        let Some(slot) = slot else { return Some(None) };
        Some(Some((slot, self.own_slot_load(ui, l.drop, slot)?)))
    }

    pub(super) fn own_slot_load(
        &mut self,
        ui: &mut GameUi,
        drop: u32,
        slot: usize,
    ) -> Option<Option<ssx_assets::ghosts::GhostReplay>> {
        let fe = ui.fe.as_ref()?;
        if fe.saveload.dialog == Some(0xB) {
            return None;
        }
        if std::mem::take(&mut self.own_ghost_cancelled) {
            return Some(None);
        }
        let added = fe.profile.added_event_id(drop).cloned();
        match self.ghosts.load_slot(slot, &self.save.schema, added.as_ref()) {
            super::ghosts::SlotLoad::Loaded(g) => {
                info!("shell: drop {drop:#010x}'s own ghost: slot {slot}, score {}", g.header.score);
                Some(Some(g))
            }
            super::ghosts::SlotLoad::Missing => {
                info!("shell: drop {drop:#010x}'s own ghost (slot {slot}): no ghosts file, none shown");
                Some(None)
            }
            super::ghosts::SlotLoad::Refused(why) => {
                warn!("shell: drop {drop:#010x}'s own ghost is not shown: {why}");
                Some(None)
            }
            super::ghosts::SlotLoad::Damaged(why) => {
                warn!("shell: drop {drop:#010x}'s own ghost (slot {slot}) failed its load ({why}): dialog 0xB");
                ui.fe_call(ssx_ui::game::fe::saveload::own_ghost_damaged);
                None
            }
        }
    }

    fn friend_ghost_load(
        &mut self,
        ui: &mut GameUi,
        l: &ssx_ui::game::fe::Launch,
        live: bool,
    ) -> Option<Option<crate::ride::FriendGhost>> {
        let fe = ui.fe.as_ref()?;
        // PORT(choice): a network session's ride shows no friend's ghost, as it shows no own ghost; the console has no
        // such session (the port's online play rides the server's rules).
        let start_drop = ssx_physics::session::bots::start_drop_runs(l.game_mode);
        let requested = !live && !l.free_ride && start_drop && matches!(l.event_type, 2 | 6);
        let row = fe.explore_list.friend(l.drop).filter(|_| requested);
        let picked =
            row.and_then(|r| ssx_ui::game::records::rows::ghost_request(r).map(|(_, id)| (id, r.name.clone())));
        let Some((id, name)) = picked else {
            self.cancel_friend_fetch(ui);
            return Some(None);
        };
        let replay = self.friend_fetch(ui, l.drop, id)?;
        Some(Some(crate::ride::FriendGhost { id, name, replay }))
    }

    pub(super) fn friend_fetch(
        &mut self,
        ui: &mut GameUi,
        drop: u32,
        id: i32,
    ) -> Option<Option<ssx_assets::ghosts::GhostReplay>> {
        if self.friend_fetch.as_ref().is_some_and(|f| (f.drop, f.id) != (drop, id)) {
            self.cancel_friend_fetch(ui);
        }
        if self.friend_fetch.is_none() {
            let cache = ssx_ui::game::records::ghost_cache::GhostCache::in_app_dir(&ssx_assets::setup::app_dir())
                .map(|c| c.with_log(ghost_cache_log));
            match super::friend_ghost::FriendFetch::start(ui.online(), cache, drop, id) {
                Ok(fetch) => {
                    info!("shell: drop {drop:#010x}'s friend's ghost: Locker content {id} looked for");
                    self.friend_fetch = Some(fetch);
                }
                Err(why) => {
                    warn!("shell: drop {drop:#010x}'s friend's ghost {id} is not shown: {why}");
                    return Some(None);
                }
            }
        }
        let fetch = self.friend_fetch.as_mut()?;
        let ended = fetch.poll(ui.online())?;
        let source = fetch.source();
        self.friend_fetch = None;
        match ended {
            Ok(g) => {
                info!(
                    "shell: drop {drop:#010x}'s friend's ghost {id} ({source}): {} samples, score {}",
                    g.posi.times.len(),
                    g.header.score
                );
                Some(Some(g))
            }
            Err(why) => {
                warn!("shell: drop {drop:#010x}'s friend's ghost {id} is not shown: {why}");
                Some(None)
            }
        }
    }

    fn cancel_friend_fetch(&mut self, ui: &mut GameUi) {
        if let Some(f) = self.friend_fetch.take() {
            f.cancel(ui.online());
        }
    }

    pub(super) fn leader_fetch(
        &mut self,
        ui: &mut GameUi,
        drop: u32,
        id: i32,
    ) -> Option<Option<ssx_assets::ghosts::GhostReplay>> {
        use ssx_physics::session::bots::GHOST_TYPE_LIVE_EVENT;
        if let Some(f) = self.leader_fetch.take_if(|f| (f.drop, f.id) != (drop, id)) {
            f.cancel(ui.online());
        }
        if self.leader_fetch.is_none() {
            let cache = ssx_ui::game::records::ghost_cache::GhostCache::in_app_dir(&ssx_assets::setup::app_dir())
                .map(|c| c.with_log(ghost_cache_log));
            let started =
                super::friend_ghost::FriendFetch::start_kind(ui.online(), cache, GHOST_TYPE_LIVE_EVENT, drop, id);
            match started {
                Ok(fetch) => {
                    info!("shell: drop {drop:#010x}'s Global Event leader's ghost: Locker content {id} looked for");
                    self.leader_fetch = Some(fetch);
                }
                Err(why) => {
                    warn!("shell: drop {drop:#010x}'s Global Event leader's ghost {id} is not shown: {why}");
                    return Some(None);
                }
            }
        }
        let fetch = self.leader_fetch.as_mut()?;
        let ended = fetch.poll(ui.online())?;
        let source = fetch.source();
        self.leader_fetch = None;
        match ended {
            Ok(g) => {
                info!(
                    "shell: drop {drop:#010x}'s Global Event leader's ghost {id} ({source}): {} samples, score {}",
                    g.posi.times.len(),
                    g.header.score
                );
                Some(Some(g))
            }
            Err(why) => {
                warn!("shell: drop {drop:#010x}'s Global Event leader's ghost {id} is not shown: {why}");
                Some(None)
            }
        }
    }

    fn start_load(
        &mut self,
        ui: &mut GameUi,
        l: &ssx_ui::game::fe::Launch,
        live: Option<crate::ride::live::LiveRules>,
        own_ghost: Option<(usize, Option<ssx_assets::ghosts::GhostReplay>)>,
        friend_ghost: Option<crate::ride::FriendGhost>,
    ) -> Result<()> {
        let visits = ui.fe.as_mut().and_then(|fe| ssx_ui::game::fe::flow::count_range_visit(fe, l));
        info!("shell: {} counts visit {visits:?} of its range by {} (the intro's path)", l.event, l.rider);
        let online_geotags = ui.geotag_online_ride();
        if let Some(o) = &online_geotags {
            info!(
                "shell: the online geotags: {} of the drop's list, {} own, {} previews",
                o.sources.len(),
                o.own.len(),
                o.preview_levels.len()
            );
        }
        let fe = ui.fe.as_ref().context("no front end")?;
        let ge_drop = fe.career.event(l.drop).map(|e| e.drop).context("the launched drop has no event")?;
        info!("shell: game setup (0x82498BA0): {}", l.setup.describe(&fe.career));
        let n = self.rides + 1;
        let track_dir = ssx_assets::data_roots::track_dir(&self.big_root, &l.track)
            .with_context(|| format!("{}: no track folder (the disc's data0 or a mounted package)", l.track))?;
        let spec = LevelSpec {
            track_dir,
            big_root: Some(self.big_root.clone()),
            subdivide: self.subdivide.unwrap_or(ssx_assets::subdiv::GAME_LEVELS as u32),
            shading: TerrainShading::Game,
            objects: !self.no_objects,
            // PORT(choice): the launch's drop is found among the track's drops by its `ge_drop` key on the level's
            // loading thread, where the lighting reads the drops anyway; read here first, the track's vaults took
            // 52-60 ms of the game thread in the frame the level's load starts, now 0.2-0.6 ms (alps0101, the heli
            // drop, Mount Eddie; development laptop, `trace_chrome`). The same drop is chosen; a track without it fails
            // the load instead of its start, with the same message to the front end. The console's loading is not
            // decoded.
            drop: crate::render::lighting::DropSelect::Key(ge_drop),
            drop_explicit: true,
            camera: None,
            look_at: None,
            aspect: self.aspect,
            ride: Some(level::RideOptions {
                event_key: Some(l.drop),
                free_ride: l.free_ride,
                collected_geotags: fe.profile.collected_geotags.iter().copied().collect(),
                game: true,
                classic: ui.values.int(ssx_ui::game::values::id::SETTINGS_GAMEPLAY_CONTROLLER_SCHEME) != 0,
                autoplay: self.autoplay,
                setup: Some(ssx_ui::game::ride::game_setup(&l.setup)),
                setup_presentation: l.setup.presentation.as_deref().map(ssx_ui::game::ride::game_setup),
                looks: l.setup.looks.clone(),
                intro_visits: visits,
                own_tombstone: ssx_ui::game::ride::own_tombstone_for(ui, l.drop),
                online_geotags,
                online_collected_geotags: fe.profile.online_geotags.keys(),
                own_ghost,
                friend_ghost,
                live,
                event_name: Some(l.event.clone()),
                game_mode: Some(l.game_mode),
                quick_select: l.quick_select,
                generated: l.generated.clone(),
                ..default()
            }),
            character: l.rider.clone(),
            screenshot: false,
            colour_cubes: crate::render::post::ColourCubes::Game,
            map: None,
        };
        let shots = self.ride_shots.iter().map(|&t| (t, ride_shot_path(&self.shot_dir, n, t))).collect();
        let opts = game_level::LevelOptions {
            launch: l.clone(),
            stat_names: self.stat_names.clone(),
            big_root: self.big_root.clone(),
            shots,
            stop_after: self.ride_limits.get(n as usize - 1).copied().filter(|&s| s > 0.0),
            script: self.level_scripts.get(n as usize - 1).cloned().unwrap_or_default(),
            shot_dir: self.shot_dir.clone(),
            debug_hud: self.debug_hud,
            autoplay: self.autoplay,
            follow_prompts: self.follow_prompts,
            win_after: self.ride_win,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let big_root = self.big_root.clone();
        let speech_lang = self.speech_lang;
        let song_flags = fe.music.switches();
        let openers = Some(crate::audio::music::opener::marks(&fe.profile.mod_state));
        let block_in = fe.career.event(l.drop).map(|e| {
            use ssx_assets::sfx::speech::launch;
            let words = launch::campaign_words(&fe.profile, l.drop, e.deadly_descent);
            let required = launch::required_gear(&e.required, e.forced.len());
            let descriptions = l.setup.gear.map(|g| (!g.is_cleared()).then_some(g.description));
            (words, required, descriptions)
        });
        std::thread::Builder::new()
            .name(format!("level {n} loader"))
            .spawn(move || {
                let r = (|| -> Result<LoadedLevel> {
                    let data = LevelData::load(&spec)?;
                    let root = Some(big_root.as_path());
                    let drop_key = data.lighting.as_ref().map(|l| l.drop_key);
                    let event = spec.ride.as_ref().and_then(|r| r.event_key);
                    let quick_select = spec.ride.as_ref().and_then(|r| r.quick_select);
                    let generated = spec.ride.as_ref().and_then(|r| r.generated.clone());
                    let track = data.name.clone();
                    // PORT(choice): the level's music loads on a thread of its own beside its sounds, its game and its
                    // speech block, not after them (alps0101: the music 0.16 s after the sounds' 0.15 s and the game's
                    // 0.07 s, development laptop, `trace_chrome`). It reads the same files and draws from no generator
                    // they draw from (the sounds' riding banks draw from the game's global one, the music's picks from
                    // the MusicBox's own later); the console's loader threads are not decoded.
                    let music = || {
                        let launched = crate::audio::music::Launched { event_key: event, quick_select, generated };
                        crate::audio::music::load_level_event(
                            root,
                            &track,
                            drop_key,
                            launched,
                            &song_flags,
                            openers,
                            false,
                        )
                    };
                    let (rest, music) = crate::load_pool::join(
                        "level music",
                        || -> Result<_> {
                            let speech_block = block_in.map(|(words, required, descriptions)| {
                                speech_block(&big_root, &data.name, &spec.character, words, required, descriptions)
                            });
                            let launch =
                                crate::audio::sfx::SfxLaunch { event_key: event, block: speech_block.as_ref() };
                            let sfx = crate::audio::sfx::load_level_event(
                                root,
                                &data.name,
                                &spec.character,
                                launch,
                                speech_lang,
                                false,
                            );
                            let game = game_level::LevelLoad::load(opts, &data)?;
                            Ok((sfx, game, speech_block))
                        },
                        music,
                    );
                    let (sfx, game, speech_block) = rest?;
                    Ok(LoadedLevel { data, music, sfx, game, speech_block })
                })();
                let _ = tx.send(r);
            })
            .context("starting the level's loader")?;
        info!("shell: level {n}: {} on {} (ge_drop {ge_drop:#010x}), rider {}: loading", l.event, l.track, l.rider);
        self.loading = Some((std::sync::Mutex::new(rx), Instant::now()));
        self.rides = n;
        Ok(())
    }

    pub(super) fn print_logs(&mut self, ui: &GameUi) {
        if let Some(fe) = ui.fe.as_ref() {
            for l in &fe.log[self.log_seen.0.min(fe.log.len())..] {
                info!("fe {l}");
            }
            self.log_seen.0 = fe.log.len();
        }
        for l in &self.host.log[self.log_seen.1.min(self.host.log.len())..] {
            info!("{l}");
        }
        self.log_seen.1 = self.host.log.len();
    }
}

fn ghost_cache_log(line: ssx_ui::game::records::ghost_cache::Line<'_>) {
    use ssx_ui::game::records::ghost_cache::Line;
    match line {
        Line::Info(l) => info!("shell: {l}"),
        Line::Warning(l) => warn!("shell: {l}"),
    }
}
