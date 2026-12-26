use std::path::Path;

use anyhow::{Context, Result};
use ssx_physics::character::DEFAULT_GEAR_MIX;
use ssx_physics::event::{Course, EventDef, EventManager, EventResult, EventSetup, choose_event};
use ssx_physics::graph::RiderGraph;
use ssx_physics::rewind::RewindPad;
use ssx_physics::rider::{Input, RideState, RiderState, TrickInput, World};
use ssx_physics::session::{Execution, Session};
use ssx_physics::spawn::{level_start_pose, load_drop_starts, track_world_for_drop};
use ssx_physics::{SIM_HZ, Vec2, Vec3};

use super::GameUi;
use super::feed::HudFeed;

mod map;
mod rows;

pub use map::{MapRun, post_map_results};
pub use rows::{DropRivals, RivalGhosts, RivalStep, board_rivals, drop_rivals, rival_idles, target_rows};

#[derive(Clone, Debug)]
pub struct RideOptions {
    pub track: String,
    pub drop: usize,
    pub event: String,
    pub character: String,
    pub jump_every: f32,
    pub spin: f32,
    pub grab: Option<Vec2>,
    pub intro: bool,
    pub setup: Option<ssx_physics::gear::GameSetup>,
}

pub fn game_setup(s: &super::fe::setup::GameSetup) -> ssx_physics::gear::GameSetup {
    ssx_physics::gear::GameSetup {
        character: s.character,
        items: s.gear.map(|g| ssx_physics::gear::GearItem { stats: g.stats, slot: g.slot, description: g.description }),
    }
}

impl Default for RideOptions {
    fn default() -> Self {
        RideOptions {
            track: "alps0101".into(),
            drop: 0,
            event: "race".into(),
            character: "alex".into(),
            jump_every: 4.0,
            spin: 1.0,
            grab: Some(Vec2::new(0.0, 1.0)),
            intro: false,
            setup: None,
        }
    }
}

pub struct RideDriver {
    pub world: World,
    pub rider: RiderState,
    pub session: Session,
    graph: Option<RiderGraph>,
    pub feed: HudFeed,
    pub opts: RideOptions,
    pub step_index: usize,
    pub drop_key: u32,
    pub event_type: i32,
    pub event_name: String,
    pub results: Option<(f32, EventResult)>,
    pub processed: Option<f32>,
    pub rivals: Vec<(String, u32)>,
    pub ghosts: RivalGhosts,
    pub rules: Option<ssx_assets::career::Rules>,
    pub results_badges: Vec<String>,
}

const START_PUSH_S: f32 = 2.0;

#[derive(Clone, Debug, Default)]
pub struct ResultsContext {
    pub drop_key: u32,
    pub event_type: i32,
    pub event_name: String,
    pub character: String,
    pub track_bonuses: Vec<String>,
    pub bot_scores: Vec<u32>,
    pub event_id: Option<ssx_content::ContentId>,
    pub sim_content_id: Option<String>,
    pub executable: ssx_physics::executable::Executable,
    pub results_time: Option<u32>,
    pub leaderboard_live: bool,
    pub places_passed: u32,
}

pub fn bot_scores(_def: &EventDef, bots: Option<&ssx_physics::session::bots::BotRace>) -> Vec<u32> {
    bots.map_or_else(Vec::new, |race| race.scores.clone())
}

pub fn career_results(
    ctx: &ResultsContext,
    r: &EventResult,
    profile: &mut ssx_assets::career::Profile,
    rules: &ssx_assets::career::Rules,
) -> super::hud::results::CareerResults {
    career_results_with_splits(ctx, r, [0; 4], None, &[], profile, rules)
}

pub fn career_results_with_splits(
    ctx: &ResultsContext,
    r: &EventResult,
    splits: [u32; 4],
    rival: Option<&super::values::RivalPanel>,
    geotags: &[i64],
    profile: &mut ssx_assets::career::Profile,
    rules: &ssx_assets::career::Rules,
) -> super::hud::results::CareerResults {
    use ssx_assets::career::profile::{EventOutcome, RivalChallenge, update_rider_level};
    let (geotag_credits, geotag_count) = geotag_sum(geotags);
    let event = ctx.drop_key;
    let rider = rules.riders.get(&ctx.character).copied().unwrap_or(0);
    let first_run = !profile.explore_scores.contains_key(&event);
    let money_previous = profile.credits();
    let mut stats = profile.riders.get(&rider).cloned().unwrap_or_default();
    let level_before = update_rider_level(&mut stats, &rules.level_thresholds, &rules.level_prices);
    let outcome = EventOutcome {
        event,
        rider,
        failed: r.failed,
        value: r.value,
        leaderboard: r.rivals.clone(),
        rewinds: r.rewinds,
        place: r.place,
        geotag_credits,
        track_bonuses: ctx.track_bonuses.clone(),
        bot_scores: ctx.bot_scores.clone(),
        splits,
        event_id: ctx.event_id.clone(),
        sim_content_id: ctx.sim_content_id.clone(),
        rival: rival.map(|p| RivalChallenge { target: p.target, reward: i64::from(p.reward) }),
        results_time: ctx.results_time,
        places_passed: ctx.places_passed,
    };
    let report = profile.apply_result(rules, &outcome);
    let bonuses = super::hud::results::bonus_lines(
        first_run,
        &rules.paid_track_bonuses(&ctx.track_bonuses),
        rules.track_bonuses.is_empty(),
        r.failed,
        geotag_credits,
        geotag_count,
        rival.filter(|_| report.rival_beaten),
    );
    debug_assert_eq!(bonuses.iter().map(|b| b.credits).sum::<i64>(), report.bonus, "the lines sum to the bonus");
    super::hud::results::CareerResults {
        reward: report.reward,
        bonuses,
        money_previous,
        total: report.total,
        level_before,
        level_after: report.level,
        success: report.success,
        medal: report.medal,
        notices: report.notices,
        best_not_kept: report.best_not_kept,
        keep_ghost: report.keep_ghost,
        rival_beaten: report.rival_beaten,
    }
}

pub fn career_results_stats<'a>(
    ctx: &ResultsContext,
    failed: bool,
    game_mode: i64,
    profile: &mut ssx_assets::career::Profile,
    rules: &'a ssx_assets::career::Rules,
) -> ssx_physics::stats::CareerResultsStats<'a> {
    use ssx_assets::career::profile::update_rider_level;
    let rider = rules.riders.get(&ctx.character).and_then(|k| Some((*k, rules.rider_names.get(k)?)));
    let rider = rider.map(|(key, name)| {
        let level = match profile.riders.get_mut(&key) {
            Some(row) => update_rider_level(row, &rules.level_thresholds, &rules.level_prices).0,
            None => update_rider_level(&mut Default::default(), &rules.level_thresholds, &rules.level_prices).0,
        };
        (name.as_str(), u32::try_from(level).unwrap_or(0))
    });
    let drop = rules.event(ctx.drop_key).map(|e| (ctx.drop_key, i32::try_from(e.event_type).ok()));
    ssx_physics::stats::CareerResultsStats { rider, explore: game_mode == 0, drop, failed }
}

pub fn rival_challenge(values: &super::values::UiValues, game_mode: i32) -> Option<&super::values::RivalPanel> {
    if game_mode != 0 {
        return None;
    }
    values.rival(super::fe::globe::RIVAL_PANEL).filter(|p| p.visible)
}

pub fn results_portrait(
    career: &ssx_assets::career::CareerDb,
    rules: &ssx_assets::career::Rules,
    character: &str,
) -> String {
    rules
        .riders
        .get(character)
        .and_then(|key| career.riders.iter().find(|r| r.key == *key))
        .map_or_else(String::new, |r| r.icon.clone())
}

fn geotag_sum(geotags: &[i64]) -> (i64, u32) {
    let sum = ssx_assets::career::geotags::result_list_sum(geotags.iter().map(|&v| v as u32));
    (i64::from(sum), u32::try_from(geotags.len()).unwrap_or(u32::MAX))
}

pub fn geotag_collected(ui: &mut GameUi, track: u32, row: &ssx_formats::csvdb::Geotag, total: usize) -> Option<i64> {
    use super::values::{UiValue, id::GEOCACHE_RESULT_LIST};
    let fe = ui.fe.as_mut()?;
    let paid = fe.profile.collect_geotag(track, row)?;
    let value = ssx_assets::career::geotags::pickup_value(row.level, row.quality);
    let mut list = ui.values.ints(GEOCACHE_RESULT_LIST).to_vec();
    list.push(i64::from(value as u32));
    ui.values.set(GEOCACHE_RESULT_LIST, UiValue::Ints(list));
    crate::game::bank::set_balance(&mut ui.values, fe.profile.credits());
    let collected = fe.profile.collected_geotags.len();
    super::fe::notify::post_geotag(fe, &mut ui.loc, i64::from(value), collected, total);
    Some(paid)
}

pub fn post_event_results(
    ui: &mut GameUi,
    ctx: &ResultsContext,
    r: &EventResult,
    profile: &mut ssx_assets::career::Profile,
    rules: &ssx_assets::career::Rules,
) -> Posted {
    post_event_results_with_splits(ui, ctx, r, [0; 4], profile, rules)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Posted {
    pub won: bool,
    pub best_not_kept: Option<ssx_assets::career::profile::BestNotKept>,
    pub medal: Option<ssx_assets::career::profile::Medal>,
    pub keep_ghost: bool,
}

pub struct Processed {
    pub posted: Posted,
    pub passed: Vec<super::records::posts::PassedRow>,
    pub badges: Vec<ssx_assets::career::profile::BadgeText>,
    pub stats_line: String,
}

pub fn process_results(
    ui: &mut GameUi,
    ctx: &ResultsContext,
    r: &EventResult,
    splits: [u32; 4],
    drop: u32,
    rules: &ssx_assets::career::Rules,
    store: &mut ssx_physics::stats::StatsStore,
) -> Option<Processed> {
    use ssx_assets::career::profile::DropState;
    use ssx_physics::stats::PERSISTENT;
    let mut badges = super::stats::level_exchange(ui, store);
    let mut profile = std::mem::take(&mut ui.fe.as_mut()?.profile);
    let before = profile.drop_state(drop);
    let step = leaderboard_step(ui, ctx, r, &profile, rules);
    let places_passed = step.as_ref().map_or(0, |s| u32::try_from(s.outcome.gained).unwrap_or(0));
    let ctx = &ResultsContext { places_passed, ..ctx.clone() };
    let posted = post_event_results_with_splits(ui, ctx, r, splits, &mut profile, rules);
    let mut passed = Vec::new();
    if let Some(step) = step {
        let gamertag = ui.values.str(0x22B).to_string();
        super::hud::results::post_leaderboard(&mut ui.values, &mut ui.loc, &step, &gamertag);
        if step.outcome.friends_passed > 0 {
            profile.add_persistent_stat(ssx_physics::stats::STATS[0x15].0, step.outcome.friends_passed);
        }
        passed = step.outcome.passed_rows();
    }
    if before == DropState::Unlocked && profile.drop_state(drop) == DropState::Completed {
        super::fe::flow::campaign_drop_completed(&mut ui.values, drop);
    }
    let fe = ui.fe.as_mut()?;
    fe.profile = profile;
    fe.last_success = Some(posted.won);
    fe.last_result_drop = drop;
    let input = career_results_stats(ctx, r.failed, fe.game_mode, &mut fe.profile, rules);
    let character = input.rider.map(|(name, _)| format!("CharacterLevel_{name}"));
    let level = |s: &ssx_physics::stats::StatsStore| character.as_deref().and_then(|n| s.value(n, PERSISTENT));
    let had = level(store);
    if let Some(link) = fe.ride_stats.as_mut() {
        super::stats::results_into_session(link, store, &mut fe.profile, &input);
    }
    let stats_line = format!(
        "rider {:?}, {character:?} {had:?} → {:?}, MaxCharacterLevel {:?}, drop {:?}, Explore {}, failed {}, writeable {}",
        input.rider,
        level(store),
        store.value("MaxCharacterLevel", PERSISTENT),
        input.drop,
        input.explore,
        r.failed,
        store.writeable
    );
    badges.extend(super::stats::level_take(ui, store));
    Some(Processed { posted, passed, badges, stats_line })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaderboardStep {
    pub outcome: super::records::passed::Outcome,
    pub event_type: i64,
    pub per_place: i32,
}

pub fn leaderboard_step(
    ui: &GameUi,
    ctx: &ResultsContext,
    r: &EventResult,
    profile: &ssx_assets::career::Profile,
    rules: &ssx_assets::career::Rules,
) -> Option<LeaderboardStep> {
    use super::records::rows::{self, FriendSource, KIND_OWN, OwnBest, Row, Take};
    if !ctx.leaderboard_live || r.failed {
        return None;
    }
    let fe = ui.fe.as_ref()?;
    let e = fe.career.event(ctx.drop_key)?;
    if e.drop_type == ssx_assets::career::DropType::Campaign {
        return None;
    }
    let gamertag = ui.values.str(0x22B);
    let controller = fe.friends.controller;
    let own = profile.explore_scores.get(&ctx.drop_key).filter(|s| s.score != u32::MAX).map(|s| OwnBest {
        value: s.score,
        modified: s.score_modified,
        key: rows::own_key(gamertag),
        name: super::leaderboard::cut_16(gamertag.to_string()),
        picture: super::gamerpic::local(controller, gamertag, super::gamerpic::SMALL),
        ghost: None,
    });
    let friends = FriendSource {
        lists: &fe.friends.lists,
        names: &fe.friends.names,
        hidden: &fe.friends.hidden,
        controller,
        own: fe.friends.own,
    };
    let ascending = matches!(e.event_type, 5..=7);
    let take = Take { own: true, friends: true, all: false };
    let drop = ssx_ridernet_proto::DropKey(ctx.drop_key);
    let board = rows::build(Vec::new(), &fe.boards, drop, Some(&friends), own.as_ref(), take, ascending);
    let mut run = Row::new(KIND_OWN);
    run.value = r.value;
    run.entity = rows::own_key(gamertag);
    run.picture = super::gamerpic::local(controller, gamertag, super::gamerpic::SMALL);
    let per = rules.event(ctx.drop_key).and_then(|rule| rules.explore_rewards.get(rule.reward.clamp(0, 4) as usize));
    let per_place = per.map_or(0, |t| t[3].clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
    let outcome = super::records::passed::leaderboard_reward(e.event_type, board, run, ascending, per_place);
    Some(LeaderboardStep { outcome, event_type: e.event_type, per_place })
}

pub fn own_tombstone(
    profile: &ssx_assets::career::Profile,
    drop: u32,
    gamertag: &str,
) -> Option<ssx_physics::session::tombstones::OwnRecord> {
    let row = profile.explore_scores.get(&drop)?;
    ssx_physics::session::tombstones::OwnRecord::from_row(row.score, row.splits, gamertag)
}

pub fn own_tombstone_for(ui: &GameUi, drop: u32) -> Option<ssx_physics::session::tombstones::OwnRecord> {
    own_tombstone(&ui.fe.as_ref()?.profile, drop, ui.values.str(0x22B))
}

pub fn post_event_results_with_splits(
    ui: &mut GameUi,
    ctx: &ResultsContext,
    r: &EventResult,
    splits: [u32; 4],
    profile: &mut ssx_assets::career::Profile,
    rules: &ssx_assets::career::Rules,
) -> Posted {
    // PORT(choice): without a front end the game mode (0x825775C0) comes from the event's name (`exp_` 0, `chapter_` 1,
    // else 3), with one from the launch; in the game the front end's is the game mode.
    let game_mode = if let Some(f) = ui.fe.as_ref() {
        f.game_mode as i32
    } else if ctx.event_name.starts_with("exp_") {
        0
    } else if ctx.event_name.starts_with("chapter_") {
        1
    } else {
        3
    };
    let rival = rival_challenge(&ui.values, game_mode).cloned();
    let geotags = ui.values.ints(super::values::id::GEOCACHE_RESULT_LIST).to_vec();
    let career = career_results_with_splits(ctx, r, splits, rival.as_ref(), &geotags, profile, rules);
    if let Some(fe) = ui.fe.as_mut() {
        let levels = super::geocache::grant::Levels { before: career.level_before.0, after: career.level_after.0 };
        let grant = super::geocache::grant::Grant {
            fe,
            profile: &mut *profile,
            geocache: &mut ui.geocache,
            ridernet: ui.ridernet.get(),
            values: &mut ui.values,
            loc: &mut ui.loc,
        };
        grant.level_up(levels);
    }
    let medal = career.medal.map_or(-1, |m| m as i32);
    let input = super::hud::results::ResultsInput {
        event_type: ctx.event_type,
        game_mode,
        points: r.points,
        time_ms: r.time_ms,
        descent_mm: r.descent_mm,
        rewinds: r.rewinds,
        failed: r.failed,
        rank: r.rank,
        medal,
        career,
        tutorial: super::fe::globe::TUTORIAL_DROPS.contains(&ctx.drop_key),
        character_pic: ui.fe.as_ref().map_or_else(String::new, |f| results_portrait(&f.career, rules, &ctx.character)),
        executable: ctx.executable,
    };
    let posted = Posted {
        won: input.career.success,
        best_not_kept: input.career.best_not_kept,
        medal: input.career.medal,
        keep_ghost: input.career.keep_ghost,
    };
    if !r.failed {
        let (geotag_credits, _) = geotag_sum(&geotags);
        if geotag_credits > 0 {
            let bank = input.career.money_previous.saturating_sub(geotag_credits).max(0);
            crate::game::bank::set_balance(&mut ui.values, bank);
        }
        ui.values.set(super::values::id::GEOCACHE_RESULT_LIST, super::values::UiValue::Ints(Vec::new()));
    }
    crate::game::bank::adjust(&mut ui.values, input.career.total);
    if let Some(f) = ui.fe.as_mut() {
        super::drop_db::notices_posted(f, &ui.live_events.cache, &input.career.notices);
        for n in &input.career.notices {
            let items = super::fe::unlocks::items_of(n, &f.career, &mut ui.loc);
            f.unlocks.extend(items);
        }
        if let Some(why) = posted.best_not_kept {
            super::fe::notify::post_best_not_kept(f, &mut ui.loc, why, &input.character_pic);
        }
    }
    super::hud::results::post_results(&mut ui.values, &mut ui.loc, &input);
    posted
}

pub fn post_death_body(ui: &mut GameUi, course: Option<ssx_physics::event::Course>, r: &EventResult) {
    let course_mm = course.map_or(0, |c| ((c.start_y - c.end_y).abs() * 1000.0) as i64);
    super::hud::results::death_body(&mut ui.values, &mut ui.loc, course_mm, r.descent_mm, ui.free_ride);
}

impl RideDriver {
    fn results_context(&self, track_bonuses: Vec<String>) -> ResultsContext {
        ResultsContext {
            drop_key: self.drop_key,
            event_type: self.event_type,
            event_name: self.event_name.clone(),
            character: self.opts.character.clone(),
            track_bonuses,
            bot_scores: self.session.bots.as_ref().map_or_else(Vec::new, |r| r.scores.clone()),
            event_id: ssx_assets::content::data::events::event_id(&self.event_name),
            sim_content_id: None,
            executable: self.world.tuning.executable,
            results_time: None,
            leaderboard_live: false,
            places_passed: 0,
        }
    }

    pub fn post_results(&self, ui: &mut GameUi, r: &EventResult, track_bonuses: Vec<String>) {
        let mut profile = ssx_assets::career::Profile::new();
        let _ = self.post_results_with(ui, r, track_bonuses, &mut profile);
    }

    pub fn post_results_with(
        &self,
        ui: &mut GameUi,
        r: &EventResult,
        track_bonuses: Vec<String>,
        profile: &mut ssx_assets::career::Profile,
    ) -> bool {
        let rules = self.rules.clone().unwrap_or_default();
        let splits = self.session.event.explore_splits().unwrap_or_default();
        let ctx = self.results_context(track_bonuses);
        post_event_results_with_splits(ui, &ctx, r, splits, profile, &rules).won
    }

    fn results_process(&mut self, ui: &mut GameUi, r: &EventResult, track_bonuses: Vec<String>) {
        let Some(drop) = ui.fe.as_ref().map(|f| f.current_drop) else {
            return self.post_results(ui, r, track_bonuses);
        };
        let rules = self.rules.clone().unwrap_or_default();
        let splits = self.session.event.explore_splits().unwrap_or_default();
        let ctx = self.results_context(track_bonuses);
        if let Some(p) = process_results(ui, &ctx, r, splits, drop, &rules, &mut self.session.stats) {
            self.results_badges = p.badges.into_iter().map(|b| b.name).collect();
        }
    }

    pub fn load(big_root: &Path, opts: RideOptions) -> Result<Self> {
        let track_dir = ssx_assets::data_roots::track_dir(big_root, &opts.track)
            .with_context(|| format!("track {}: in no mounted package or disc archive", opts.track))?;
        let mut world = track_world_for_drop(big_root, &track_dir, &opts.track, DEFAULT_GEAR_MIX, true, opts.drop)?;
        let (start_pos, start_q) = level_start_pose(&world, opts.drop, None, None)?;
        let start_y = world.starts[opts.drop].slot(0).map_or(start_pos.y, |(p, _)| p.y);
        let course = world.end_locator.map(|e| Course { start_y, end_y: e.y });
        let def = if opts.event == "none" { None } else { choose_event(world.events.iter(), &opts.event).cloned() };
        world.survival.apply_event(def.as_ref());
        let gear = match opts.setup.as_ref().filter(|s| s.character != 0) {
            Some(s) => s.gear_stats(),
            None => ssx_physics::survival::event_loadout(&world.survival),
        };
        world.equip(&gear)?;
        let intro = match (&def, opts.intro) {
            (Some(d), true) => ssx_physics::nis::prepare(&mut world, big_root, d, &opts.character)?,
            _ => None,
        };
        let rider = match intro {
            Some(i) => match ssx_physics::nis::level_start(&world, start_pos, start_q, i.clone()) {
                Some(s) => Some(s),
                None => world.collision.ray_cast(start_pos, -Vec3::Y, 20_000.0).and_then(|hit| {
                    ssx_physics::nis::level_start_on(&world, hit.point + Vec3::Y, start_pos, start_q, i)
                }),
            },
            None => RiderState::level_start(&world, start_pos, start_q),
        }
        .context("no ground below the level start")?;
        let graph = RiderGraph::load(big_root, &opts.track, &opts.character).ok();
        let stats = ssx_physics::stats::StatsStore::registered(world.tuning.executable);
        let mut session =
            Session { event: EventManager::new(EventSetup::new(def.as_ref(), course)), stats, ..Session::default() };
        if def.is_some()
            && let Some(start) = world.starts.get(opts.drop)
            && let Ok(scripts) = ssx_physics::spawn::drop_objective_scripts(big_root, &opts.track, start.drop_key)
        {
            session.tutorial = ssx_physics::session::tutorial::Tutorial::for_drop(big_root, &scripts);
        }
        if let Some(d) = def.as_ref()
            && let Ok(data) = ssx_physics::session::bots::BotData::load(big_root)
        {
            let mut rng = ssx_assets::career::random::Mt19937::seeded(ssx_physics::session::bots::DEFAULT_BOT_SEED);
            let course = session.event.setup.course;
            let free_ride = session.event.setup.free_ride;
            let level = ssx_physics::session::bots::RacerLevel {
                track: Some(opts.track.as_str()),
                starts: world.starts.get(opts.drop),
                world: &world,
            };
            session.bots =
                ssx_physics::session::bots::BotRace::for_event(big_root, level, d, &data, &mut rng, course, free_ride)
                    .map(|(r, _)| r);
        }
        session.tombstones = def.as_ref().and_then(ssx_physics::session::tombstones::Tombstones::for_event);
        let drop_key = def.as_ref().map(|d| d.key).unwrap_or_else(|| {
            load_drop_starts(big_root, &opts.track).ok().and_then(|s| s.get(opts.drop).map(|d| d.drop_key)).unwrap_or(0)
        });
        let event_type = def.as_ref().and_then(|d| d.event_type).map_or(-1, |t| t as i32);
        let event_name = def.as_ref().map(|d| d.name.clone()).unwrap_or_default();
        let mut drop = drop_rivals(big_root, def.as_ref());
        let level = ssx_physics::session::bots::RacerLevel {
            track: Some(opts.track.as_str()),
            starts: world.starts.get(opts.drop),
            world: &world,
        };
        let race_idles = session.bots.as_ref().and_then(|b| b.idles.as_deref());
        let idles = rival_idles(big_root, level, def.as_ref(), &mut drop, race_idles);
        let DropRivals { rivals, replays, rider_titles, problems } = drop;
        for p in problems {
            ssx_core::eprintln!("ride: {p}");
        }
        let career = ssx_assets::career::CareerDb::load(big_root).ok();
        let tricky_warn = super::feed::tricky_warn_ticks(big_root).context("fe_trickhud")?;
        let mut feed = HudFeed::new(&opts.character, tricky_warn);
        feed.explore.rivals = rivals.clone();
        if let Some(c) = career.as_ref() {
            feed.explore.pictures = c.riders.iter().map(|r| (r.title.clone(), r.icon.clone())).collect();
        }
        feed.rider_titles = rider_titles;
        let ghosts = RivalGhosts::new(replays, &rivals).with_idles(idles);
        Ok(RideDriver {
            world,
            rider,
            session,
            graph,
            feed,
            opts,
            step_index: 0,
            drop_key,
            event_type,
            event_name,
            results: None,
            processed: None,
            rivals,
            ghosts,
            rules: career.map(|c| {
                let mut r = c.rules();
                if let Err(e) = r.load_badge_texts(big_root) {
                    ssx_core::eprintln!("ride: the badges' texts: {e:#}");
                }
                r
            }),
            results_badges: Vec::new(),
        })
    }

    pub fn time(&self) -> f32 {
        self.step_index as f32 / SIM_HZ
    }

    pub fn step(&mut self, ui: &mut GameUi) -> Execution {
        let i = self.step_index;
        let time = self.time();
        let s = &self.rider;
        let (mut jump, mut release) = (false, false);
        if self.opts.jump_every > 0.0 {
            let every = ((self.opts.jump_every * SIM_HZ).round() as usize).max(2);
            let hold = ((0.3 * SIM_HZ).round() as usize).clamp(1, every - 1);
            jump = i + hold >= every && i % every >= every - hold;
            release = i >= every && i.is_multiple_of(every);
        }
        let waiting = s.stopped || s.start.as_ref().is_some_and(|l| l.idle());
        let pushing = waiting && (START_PUSH_S..START_PUSH_S + 1.0).contains(&time);
        let get_up = s.stopped && s.landing.bail_on_landing;
        let flick = if i.is_multiple_of(2) { 1.0 } else { 0.0 };
        let (steer, tuck) = if pushing || get_up { (0.0, flick) } else { (0.0, 0.0) };
        let mut input = Input { steer, brake: 0.0, tuck, jump, ..Input::default() };
        let mut tricks = TrickInput::default();
        if s.state != RideState::Riding || release {
            (input.steer, input.tuck, input.brake) = (self.opts.spin, 0.0, 0.0);
            if s.tricks.classic {
                input.dpad = Vec2::new(self.opts.spin, 0.0);
                input.dpad_held = self.opts.spin != 0.0;
            }
        }
        if s.state != RideState::Riding && s.air.air_time < 0.5 * 60.0 {
            tricks.right_stick = self.opts.grab.unwrap_or(Vec2::ZERO);
        }
        let input = ssx_physics::harness::pad_for_intent(input);
        super::feed::score_manager_flow(ui, &mut self.session.event.setup);
        let e = self.session.execute(
            &mut self.rider,
            &self.world,
            &input,
            &tricks,
            0.0,
            &RewindPad::default(),
            self.graph.as_mut(),
        );
        self.step_index += 1;
        if let Some(done) = self.session.results_job.take_processed()
            && let Some((_, r)) = self.results.clone()
        {
            self.results_process(ui, &r, done.track_bonuses);
            self.processed = Some(self.time());
        }
        if e.event.results
            && let Some(r) = self.session.event.result.clone()
        {
            if r.failed {
                post_death_body(ui, self.session.event.setup.course, &r);
            }
            self.results = Some((self.time(), r));
        }
        let rival = RivalStep {
            feed: self.session.recorder.now(),
            seconds: self.session.event.clock.seconds,
            ms: self.session.event.clock.ms(),
            dt_ticks: e.dt,
            race_start: e.race_start,
        };
        let (ghosts, racers) = self.ghosts.step(rival, &self.world.triggers, &mut ui.loc);
        let explore = ssx_physics::event::shows_explore_ghosts(self.session.event.setup.event_type);
        let listed = self.session.ghost_manager.hud_list;
        self.feed.ghosts = listed.then(|| if explore { ghosts } else { Vec::new() });
        self.feed.ghost_racers = if explore { racers } else { Vec::new() };
        self.feed.feed(ui, &self.rider, &self.session, &self.world, Some(&e));
        let events = self.session.tutorial.as_mut().map_or_else(Vec::new, |t| t.take_events());
        let rider = self.feed.rider.clone();
        ui.tutorial_step(&self.rider, &self.session, &events, &rider);
        if std::env::var_os("SSX_RIDE_TRACE").is_some() && i.is_multiple_of(30) {
            let s = &self.rider;
            ssx_core::eprintln!(
                "{time:6.1} {:?} stopped {} speed {:.1} m/s traj {:.1} bail {} start {}",
                s.state,
                s.stopped,
                s.player_speed,
                s.traj,
                s.landing.bail_on_landing,
                s.start.is_some()
            );
        }
        e
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_front_ends_setup_is_the_rides_gear() {
        let mut s = super::super::fe::setup::GameSetup { character: 0x405D_C1D5, ..Default::default() };
        s.gear[0].set_slot(0);
        for (stat, v) in [(0, 19), (1, 27), (2, 22)] {
            s.gear[0].set_stat(stat, v);
        }
        s.gear[0].description = 0xA3FB_594D;
        s.gear[12].set_slot(12);
        s.gear[13].set_slot(13);
        let g = game_setup(&s);
        assert_eq!((g.character, g.items[0].description), (0x405D_C1D5, 0xA3FB_594D));
        assert_eq!(g.items[0].stats[..3], [(0, 19), (1, 27), (2, 22)]);
        let stats = g.gear_stats();
        assert_eq!((stats.stats[0], stats.stats[1], stats.stats[2], stats.stats[3]), (19.0, 27.0, 22.0, 0.0));
        assert!(stats.slots[0] && stats.slots[12] && stats.slots[13] && !stats.slots[1]);
        assert!(RideOptions::default().setup.is_none());
    }

    #[test]
    fn the_leaderboard_steps_own_rows_are_pictured_by_the_local_picture_of_size_0() {
        use ssx_assets::career::{CareerDb, DropType, Rules};
        const DROP: u32 = 0x0053_5D34;
        let mut event = crate::game::fe::globe::event_record(1, DropType::Explore, 0);
        event.key = DROP;
        let mut ui = GameUi::for_tests(crate::game::nav::Nav::default());
        let mut fe = crate::game::fe::FrontEnd::without_data(CareerDb { events: vec![event], ..Default::default() });
        fe.friends.controller = 2;
        ui.fe = Some(fe);
        ui.values.set_str(0x22B, "me");
        ui.values.set_str(super::super::gamerpic::USER_IMAGEURL, "img://gamerpic://2_me_1@local.dds");
        let mut profile = ssx_assets::career::Profile::new();
        let best = ssx_assets::career::profile::ExploreScore { score: 500, ..Default::default() };
        profile.explore_scores.insert(DROP, best);
        let ctx = ResultsContext { drop_key: DROP, event_type: 1, leaderboard_live: true, ..Default::default() };
        let r = EventResult {
            event_type: None,
            points: 900,
            time_ms: 0,
            descent_mm: 0,
            heat_ms: 0,
            rewinds: 0,
            loops: 0,
            failed: false,
            value: 900,
            rivals: Vec::new(),
            rank: None,
            medal: None,
            place: 0,
            geotag_credits: 0,
            geotag_count: 0,
        };
        let step = leaderboard_step(&ui, &ctx, &r, &profile, &Rules::default()).expect("the step");
        let rows = step.outcome.rows.expect("the board");
        let own: Vec<_> = rows.iter().filter(|r| r.kind == super::super::records::rows::KIND_OWN).collect();
        assert!(!own.is_empty());
        for row in own {
            assert_eq!(row.picture, "img://gamerpic://2_me_0@local.dds");
        }
    }

    #[test]
    fn the_results_portrait_is_the_launched_riders_own() {
        use ssx_assets::career::{CareerDb, Rider, RiderContent};
        let rider = |name: &str, icon: &str, content: Option<RiderContent>| Rider {
            key: ssx_formats::attrib::fnv1(name.as_bytes()),
            name: name.into(),
            title: String::new(),
            display_name: name.into(),
            cost: 0,
            locked: false,
            default: false,
            score: 0,
            stat_bonuses: Vec::new(),
            game_object: 0,
            portrait: String::new(),
            description: String::new(),
            round_icon: String::new(),
            icon: icon.into(),
            content,
        };
        let id: ssx_content::ContentId = "skins:character/sam".parse().expect("an id");
        let added = RiderContent {
            id: id.clone(),
            stand_in: ssx_formats::attrib::fnv1(b"sam"),
            portrait: None,
            round_icon: None,
            icon: None,
            added: true,
            default_board: None,
            disc_stat_bonuses: None,
        };
        let career = CareerDb {
            riders: vec![rider("sam", "disc_sam.png", None), rider(id.as_str(), "package_sam.png", Some(added))],
            ..CareerDb::default()
        };
        assert_eq!(career.riders[1].key, ssx_assets::content::characters::career::content_key(&id));
        let rules = career.rules();
        assert_eq!(results_portrait(&career, &rules, id.as_str()), "package_sam.png");
        assert_eq!(results_portrait(&career, &rules, "sam"), "disc_sam.png");
        assert_eq!(results_portrait(&career, &rules, "nobody"), "");
    }
}
