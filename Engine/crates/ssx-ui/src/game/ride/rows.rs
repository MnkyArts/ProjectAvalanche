use std::path::Path;

use anyhow::Context;
use ssx_physics::Vec3;
use ssx_physics::event::EventDef;

const MEDAL_NAMES: [&str; 3] =
    ["TXT_EXPLORE_GHOST_MEDAL_GOLD", "TXT_EXPLORE_GHOST_MEDAL_SILVER", "TXT_EXPLORE_GHOST_MEDAL_BRONZE"];

#[derive(Clone, Debug, Default)]
pub struct DropRivals {
    pub rivals: Vec<(String, u32)>,
    pub replays: Vec<(usize, ssx_assets::ghosts::GhostReplay)>,
    pub rider_titles: std::collections::BTreeMap<u32, String>,
    pub problems: Vec<String>,
}

pub fn drop_rivals(big_root: &Path, def: Option<&EventDef>) -> DropRivals {
    let career = ssx_assets::career::CareerDb::load(big_root).ok();
    let rider_titles = career.iter().flat_map(|c| c.riders.iter().map(|r| (r.key, r.title.clone()))).collect();
    board_rivals(def, rider_titles, |id| ssx_assets::ghosts::GhostReplay::load(big_root, id))
}

pub fn board_rivals(
    def: Option<&EventDef>,
    rider_titles: std::collections::BTreeMap<u32, String>,
    mut load: impl FnMut(u32) -> anyhow::Result<ssx_assets::ghosts::GhostReplay>,
) -> DropRivals {
    let mut out = DropRivals { rider_titles, ..Default::default() };
    let Some(def) = def else { return out };
    for (slot, g) in def.ghost_board().into_iter().enumerate() {
        out.rivals.push((out.rider_titles.get(&g.character).cloned().unwrap_or_default(), g.value));
        let Some(row) = g.row.and_then(|i| def.rivals.get(i)) else { continue };
        match load(row.ghost_id as u32) {
            Ok(replay) => out.replays.push((slot, replay)),
            Err(e) => out.problems.push(format!("ghost {} (row {slot} of the board): {e:#}", row.ghost_id)),
        }
    }
    out
}

pub fn rival_idles(
    big_root: &Path,
    level: ssx_physics::session::bots::RacerLevel,
    def: Option<&EventDef>,
    rivals: &mut DropRivals,
    idles: Option<&ssx_physics::session::bots::StartIdles>,
) -> Vec<ssx_physics::session::bots::StartIdle> {
    use ssx_physics::session::bots::{StartIdles, explore_requests};
    let reqs = def.map(explore_requests).unwrap_or_default();
    let build = |idles: &StartIdles, replays: &[(usize, ssx_assets::ghosts::GhostReplay)]| -> Vec<_> {
        let idle = |slot: usize| reqs.get(slot).context("no explore request").and_then(|r| idles.racer_idle(r));
        replays.iter().map(|(slot, _)| idle(*slot)).collect()
    };
    let mut built = idles.map(|i| build(i, &rivals.replays));
    if built.as_ref().is_none_or(|b| b.iter().any(Result::is_err)) && !rivals.replays.is_empty() {
        match StartIdles::load_alone(big_root, level, &reqs) {
            Ok((own, problems)) => {
                rivals.problems.extend(problems);
                built = Some(build(&own, &rivals.replays));
            }
            Err(e) => rivals.problems.push(format!("the rival ghosts' idles: {e:#}")),
        }
    }
    let built = built.unwrap_or_default();
    let mut out = Vec::new();
    let mut kept = Vec::new();
    for (k, (slot, replay)) in std::mem::take(&mut rivals.replays).into_iter().enumerate() {
        match built.get(k) {
            Some(Ok(idle)) => {
                out.push(idle.clone());
                kept.push((slot, replay));
            }
            Some(Err(e)) => rivals.problems.push(format!("ghost {} (row {slot} of the board): {e:#}", replay.id)),
            None => rivals.problems.push(format!("ghost {} (row {slot} of the board): no idle", replay.id)),
        }
    }
    rivals.replays = kept;
    out
}

#[derive(Clone, Debug, Default)]
pub struct RivalGhosts {
    pub replays: Vec<(usize, ssx_assets::ghosts::GhostReplay)>,
    names: Vec<String>,
    finish: Vec<Option<u32>>,
    plays: Vec<ssx_assets::ghosts::GhostPlayback>,
    idles: Vec<Option<ssx_physics::session::bots::StartIdle>>,
    started: bool,
    pins: Vec<Option<Option<[f32; 3]>>>,
    last: f32,
    feed: f32,
    targets: Vec<(String, u32)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RivalStep {
    pub feed: f32,
    pub seconds: f32,
    pub ms: u32,
    pub dt_ticks: f32,
    pub race_start: bool,
}

impl RivalGhosts {
    pub fn new(replays: Vec<(usize, ssx_assets::ghosts::GhostReplay)>, rivals: &[(String, u32)]) -> Self {
        let names =
            replays.iter().map(|(slot, _)| rivals.get(*slot).map_or_else(String::new, |r| r.0.clone())).collect();
        let (finish, pins) = (vec![None; replays.len()], vec![None; replays.len()]);
        let plays = replays.iter().map(|(_, g)| ssx_assets::ghosts::GhostPlayback::running(g)).collect();
        let (idles, started) = (vec![None; replays.len()], false);
        RivalGhosts { finish, plays, idles, started, pins, replays, names, last: 0.0, feed: 0.0, targets: Vec::new() }
    }

    pub fn with_idles(mut self, idles: Vec<ssx_physics::session::bots::StartIdle>) -> Self {
        self.idles = idles.into_iter().map(Some).collect();
        self.idles.resize(self.replays.len(), None);
        self
    }

    pub fn idle_position(&self, id: u64) -> Option<[f32; 3]> {
        let k = self.replays.iter().position(|(_, r)| u64::from(r.id) == id)?;
        self.idles.get(k)?.as_ref().map(|i| i.position().to_array())
    }

    pub fn playback(
        &self,
        id: u64,
    ) -> Option<(usize, &ssx_assets::ghosts::GhostReplay, &ssx_assets::ghosts::GhostPlayback)> {
        let k = self.replays.iter().position(|(_, r)| u64::from(r.id) == id)?;
        let (slot, replay) = self.replays.get(k)?;
        Some((*slot, replay, self.plays.get(k)?))
    }

    pub fn with_targets(mut self, targets: Vec<(String, u32)>) -> Self {
        self.targets = targets;
        self
    }

    pub fn step(
        &mut self,
        clock: RivalStep,
        set: &ssx_physics::triggers::TriggerSet,
        loc: &mut crate::game::loc::Localization,
    ) -> (Vec<crate::game::hud::billboards::Ghost>, Vec<crate::game::leaderboard::RaceEntrant>) {
        let RivalStep { feed, seconds, ms, dt_ticks, race_start } = clock;
        let mut ghosts = Vec::new();
        let mut racers = Vec::new();
        if seconds < self.last {
            (self.last, self.pins, self.feed) = (0.0, vec![None; self.replays.len()], feed);
            self.plays = self.replays.iter().map(|(_, g)| ssx_assets::ghosts::GhostPlayback::running(g)).collect();
            self.idles.iter_mut().flatten().for_each(ssx_physics::session::bots::StartIdle::reset);
            self.started = false;
        }
        if !self.started {
            for idle in self.idles.iter_mut().flatten() {
                let _position_and_warp = idle.update(dt_ticks);
            }
        }
        self.started |= race_start;
        let dt = feed - self.feed;
        self.feed = feed;
        for (k, (slot, g)) in self.replays.iter().enumerate() {
            let key = MEDAL_NAMES.get(*slot).copied().unwrap_or_default();
            let name = loc.text(key);
            let (pin, play) = (&mut self.pins[k], &mut self.plays[k]);
            let entity = |play: &ssx_assets::ghosts::GhostPlayback| play.pose(g).map(|p| p.trajectory_position);
            let (present, drawn) = (play.fed(), entity(play));
            let idle = self.idles[k].as_ref().map(|i| i.position().to_array());
            if play.advance(g, 1.0, dt) == ssx_assets::ghosts::Feed::Ended && pin.is_none() {
                *pin = Some(drawn.or(idle));
            }
            let active = pin.is_none();
            let position = match *pin {
                Some(kept) => kept,
                None => entity(play).or(idle),
            };
            if let Some(p) = position.map(Vec3::from_array)
                && active
                && self.finish[k].is_none()
                && set
                    .touching(p, ssx_physics::triggers::PLAYER_TOUCH_RADIUS, ssx_physics::triggers::IG_GHOST)
                    .any(|i| set.volumes[i].name == "end")
            {
                self.finish[k] = Some(ms);
            }
            let racer = loc.text(self.names.get(k).map_or("", String::as_str));
            racers.push(crate::game::leaderboard::RaceEntrant {
                picture: crate::game::feed::character_picture(&racer),
                name: racer,
                active: present,
                finish_ms: self.finish[k],
                y: position.map(|p| p[1]),
            });
            if let Some(position) = position {
                ghosts.push(crate::game::hud::billboards::Ghost {
                    id: u64::from(g.id),
                    name,
                    colour: ssx_assets::ghosts::EXPLORE_GHOST_TINT,
                    position,
                });
            }
        }
        self.last = seconds;
        for (key, value) in &self.targets {
            racers.push(crate::game::leaderboard::RaceEntrant {
                name: loc.text(key),
                picture: String::new(),
                active: true,
                finish_ms: Some(*value),
                y: None,
            });
        }
        (ghosts, racers)
    }
}

// PORT(choice): a map's targets stand where a drop's medal ghosts stand (the Explore leaderboard's rows for the
// trick-ghost and survive-to-death types, 0x824833E8; the race leaderboard's entrants for the race types, 0x824CC8B8,
// as finished at their value from the start, no replay to follow: no height, so no split callout against them,
// 0x824CB7C0 measuring from a racer's height); the ghost recorder (`GhostRecorder_Init` 0x824BE0D8) and writer
// (`GhostFile_WriteHeader` 0x8253DC98) ported would let a gamemode ship replays; the game has no maps.
pub fn target_rows(values: &[u32]) -> Vec<(String, u32)> {
    MEDAL_NAMES.iter().zip(values).map(|(k, &v)| (k.to_string(), v)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx_physics::event::{EventManager, EventResult, EventSetup, EventType, Rival};

    fn row(ghost_id: i32, character: u32, score: u32) -> Rival {
        let end_bits = [0; 3];
        Rival { starting_idx: 0, ghost_id, character, catchup: 0, score, tuned_score: u32::MAX, lap: 0, end_bits }
    }

    fn event(t: EventType, rivals: Vec<Rival>) -> EventDef {
        EventDef {
            name: "exp_test".into(),
            key: 7,
            drop_key: 0,
            event_type: Some(t),
            scripts: Vec::new(),
            rivals,
            required_equipment: Vec::new(),
            avalanche_scripts: Vec::new(),
            forced_rider: 0,
            forced_items: [0; 5],
            loadout: None,
            objectives: None,
            message: Default::default(),
            places: None,
            goal: None,
            quick_select: false,
            generated: None,
        }
    }

    fn replay(id: u32) -> ssx_assets::ghosts::GhostReplay {
        let header = ssx_formats::ghost::UserHeader { gamertag: String::new(), gear_flags: 0, score: 0, build: 0 };
        let times = || vec![0.0, 1.0];
        let posi = ssx_assets::ghosts::Track { times: times(), samples: vec![[0.0; 3]; 2] };
        let scor = ssx_assets::ghosts::Track { times: times(), samples: vec![0.0; 2] };
        let gmpy = ssx_assets::ghosts::Track { times: times(), samples: vec![block([0.0; 3]); 2] };
        ssx_assets::ghosts::GhostReplay { id, header, posi, gmpy, scor }
    }

    fn block(p: [f32; 3]) -> ssx_assets::ghosts::GhostPose {
        ssx_assets::ghosts::GhostPose {
            trajectory_rotation: [0.0, 0.0, 0.0, 1.0],
            trajectory_position: p,
            rotations: [[0.0, 0.0, 0.0, 1.0]; 29],
            translations: [[0.0; 3]; 12],
            flags: 0,
            classic_rig: false,
            velocity: [0.0; 3],
            snow_spray_carving: [0.0; 3],
            snow_spray_speed: 0.0,
            landing_impact: 0.0,
            snow_coverage: 0.0,
            snow_coverage_code: 0,
            velocity_code: 0,
            ground_normal: [0.0; 3],
        }
    }

    fn titles() -> std::collections::BTreeMap<u32, String> {
        [(1, "A"), (2, "B"), (3, "C"), (ssx_physics::event::PADDING_CHARACTER, "MAC")]
            .map(|(k, t)| (k, t.to_string()))
            .into()
    }

    #[test]
    fn the_replays_keep_their_rows_when_one_does_not_load() {
        let def = event(EventType::RaceGhosts, vec![row(11, 1, 120_965), row(22, 2, 92_631), row(33, 3, 77_532)]);
        let load = |id: u32| if id == 33 { anyhow::bail!("missing") } else { Ok(replay(id)) };
        let r = board_rivals(Some(&def), titles(), load);
        let by_slot: Vec<(usize, u32)> = r.replays.iter().map(|(k, g)| (*k, g.id)).collect();
        assert_eq!(by_slot, [(1, 22), (2, 11)]);
        assert_eq!(r.rivals, [("C".into(), 77_532), ("B".into(), 92_631), ("A".into(), 120_965)]);
        assert_eq!(r.problems.len(), 1);
        let ghosts = RivalGhosts::new(r.replays, &r.rivals);
        let names: Vec<&str> = ghosts.replays.iter().map(|(k, _)| MEDAL_NAMES[*k]).collect();
        assert_eq!(names, ["TXT_EXPLORE_GHOST_MEDAL_SILVER", "TXT_EXPLORE_GHOST_MEDAL_BRONZE"]);
    }

    #[test]
    fn padding_rows_are_macs_without_a_replay() {
        let def = event(EventType::RaceGhosts, vec![row(11, 1, 200_000)]);
        let r = board_rivals(Some(&def), titles(), |id| Ok(replay(id)));
        assert_eq!(r.rivals, [("MAC".into(), 180_000), ("A".into(), 200_000), ("MAC".into(), 240_000)]);
        assert_eq!(r.replays.iter().map(|(k, g)| (*k, g.id)).collect::<Vec<_>>(), [(1, 11)]);
    }

    #[test]
    fn the_ghosts_entrants_are_their_rows_characters() {
        let def = event(EventType::RaceGhosts, vec![row(11, 1, 120_965), row(22, 2, 92_631), row(33, 3, 77_532)]);
        let r = board_rivals(Some(&def), titles(), |id| Ok(replay(id)));
        let mut ghosts = RivalGhosts::new(r.replays, &r.rivals);
        let mut loc = crate::game::loc::Localization::empty(crate::game::loc::Language::English);
        let set = ssx_physics::triggers::TriggerSet::default();
        let (billboards, racers) = ghosts.step(RivalStep::default(), &set, &mut loc);
        assert!(billboards.is_empty(), "made without idles, before a block the racers stand nowhere");
        let names: Vec<(&str, &str)> = racers.iter().map(|e| (e.name.as_str(), e.picture.as_str())).collect();
        assert_eq!(
            names,
            [
                ("C", "assets\\gamertagIcons\\c.dds"),
                ("B", "assets\\gamertagIcons\\b.dds"),
                ("A", "assets\\gamertagIcons\\a.dds")
            ]
        );
        let (billboards, _) = ghosts.step(RivalStep { feed: 0.5, ..RivalStep::default() }, &set, &mut loc);
        let labels: Vec<&str> = billboards.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(labels, MEDAL_NAMES, "fed to two blocks: each racer stands at its block, under its medal's name");
    }

    #[test]
    fn a_ghost_runs_on_the_feed_clock_and_is_kept_at_its_end() {
        let header = ssx_formats::ghost::UserHeader { gamertag: String::new(), gear_flags: 0, score: 0, build: 0 };
        let times = vec![0.0, 1.0];
        let pose = block;
        let g = ssx_assets::ghosts::GhostReplay {
            id: 7,
            header,
            posi: ssx_assets::ghosts::Track { times: times.clone(), samples: vec![[100.0, 0.0, 0.0]; 2] },
            gmpy: ssx_assets::ghosts::Track {
                times: times.clone(),
                samples: vec![pose([0.0, 10.0, 0.0]), pose([30.0, 0.0, 0.0])],
            },
            scor: ssx_assets::ghosts::Track { times, samples: vec![0.0; 2] },
        };
        let mut ghosts = RivalGhosts::new(vec![(0, g)], &[("A".into(), 1)]);
        let mut loc = crate::game::loc::Localization::empty(crate::game::loc::Language::English);
        let set = ssx_physics::triggers::TriggerSet::default();
        let mut step = |feed: f32, s: f32| {
            let clock = RivalStep { feed, seconds: s, ms: (s * 1000.0) as u32, ..RivalStep::default() };
            let (b, r) = ghosts.step(clock, &set, &mut loc);
            (r[0].active, b.first().map(|g| g.position))
        };
        let dt = 1.0 / ssx_physics::SIM_HZ;
        let before = None;
        assert_eq!(step(0.0, 0.0), (false, before), "before the race start: no block");
        assert_eq!(step(0.0, dt), (false, before), "the race start's update: the feed's clock was 0, one sample");
        assert_eq!(step(0.5, 2.0 * dt), (false, Some([15.0, 5.0, 0.0])), "fed to two samples in this update");
        assert_eq!(step(0.5, 3.0 * dt), (true, Some([15.0, 5.0, 0.0])), "no feed change: the clock holds");
        assert_eq!(step(1.5, 0.5), (true, Some([15.0, 5.0, 0.0])), "ended: kept where it was last drawn");
        assert_eq!(step(2.0, 1.0), (true, Some([15.0, 5.0, 0.0])));
        assert_eq!(step(2.0, 0.0), (false, before), "the race clock started over: it plays again");
    }

    fn rules() -> ssx_assets::career::Rules {
        use ssx_assets::career::{DropType, EventRule};
        let mut r =
            ssx_assets::career::Rules { explore_rewards: vec![[5000, 10000, 20000, 2500]; 2], ..Default::default() };
        let rule = EventRule {
            key: 7,
            name: "exp".into(),
            drop_type: DropType::Explore,
            event_type: EventType::RaceGhosts as i64,
            reward: 1,
            places: None,
            goal: None,
            cost: 0,
            peak: 0,
            range: 0,
            ghost_drop: false,
            deadly_descent: false,
            rivals: Vec::new(),
        };
        r.events.insert(7, rule);
        r
    }

    #[test]
    fn the_session_the_results_and_run_end_give_one_medal() {
        let def = event(EventType::RaceGhosts, vec![row(11, 1, 120_965), row(22, 2, 92_631), row(33, 3, 77_532)]);
        let setup = EventSetup::new(Some(&def), None);
        for (ms, code) in [(77_532, 1), (92_631, 2), (93_000, 3), (101_598, 3), (121_000, 4)] {
            let s = setup.rank(ms, false, vec![77_532, 95_012, 100_755]);
            let r = EventResult {
                event_type: def.event_type,
                points: 0,
                time_ms: ms,
                descent_mm: 0,
                heat_ms: 0,
                rewinds: 0,
                loops: 0,
                failed: false,
                value: ms,
                rivals: s.rivals,
                rank: s.rank,
                medal: s.medal,
                place: s.place,
                geotag_credits: 0,
                geotag_count: 0,
            };
            let ctx = super::super::ResultsContext { drop_key: 7, event_type: 6, ..Default::default() };
            let mut profile = ssx_assets::career::Profile::new();
            let screen = super::super::career_results(&ctx, &r, &mut profile, &rules()).medal;
            let session = r.medal.map(|m| m as i32);
            assert_eq!(screen.map(|m| 2 - m as i32), session, "{ms} ms");
            let run_end = r.run_end(&EventManager::new(setup.clone()).setup, &[]).expect("an Explore drop");
            assert_eq!(run_end.code, code, "{ms} ms");
        }
    }
}
