use bevy::prelude::*;
use ssx_physics::event::EventResult;
use ssx_ui::game::GameUi;
use ssx_ui::game::fe::Launch;

use super::LevelGame;
use crate::ride::Ride;

pub(super) fn results_message(ui: &mut GameUi, session: &ssx_physics::session::Session, r: &EventResult) {
    let course = session.event.setup.course;
    if !ssx_ui::game::liveevents::front::makes_results_object(ui.fe.as_ref()) {
        let ride = ssx_ui::game::liveevents::ride_end::RideEnd {
            progress: session.event.progress,
            racer_loops: session.racer_loops,
        };
        ui.live_results(ride, r);
        if r.failed {
            ssx_ui::game::ride::post_death_body(ui, course, r);
        } else if let Some(f) = ui.fe.as_mut() {
            ssx_ui::game::fe::flow::store_camera_type(f);
        }
        return;
    }
    if r.failed {
        ssx_ui::game::ride::post_death_body(ui, course, r);
    } else if let Some(f) = ui.fe.as_mut() {
        ssx_ui::game::fe::flow::store_camera_type(f);
    }
    let death = r.failed;
    ui.fe_call(|fe, env| ssx_ui::game::fe::flow::results_posted(fe, env, death));
}

pub(super) fn post_results(
    ui: &mut GameUi,
    l: &Launch,
    r: &EventResult,
    o: RideOutcome,
    stats: &mut ssx_physics::stats::StatsStore,
) -> (ssx_ui::game::ride::Posted, Vec<ssx_ui::game::records::posts::PassedRow>) {
    let RideOutcome { track_bonuses, bot_scores, splits, sim_content_id, executable, results_time, leaderboard_live } =
        o;
    let ctx = ssx_ui::game::ride::ResultsContext {
        drop_key: l.drop,
        event_type: r.event_type.map_or(-1, |t| t as i32),
        event_name: l.event.clone(),
        character: l.rider.clone(),
        track_bonuses,
        bot_scores,
        event_id: ssx_assets::content::data::events::event_id(&l.event),
        sim_content_id,
        executable,
        results_time,
        leaderboard_live,
        places_passed: 0,
    };
    let none = || {
        let posted = ssx_ui::game::ride::Posted { won: false, best_not_kept: None, medal: None, keep_ghost: false };
        (posted, Vec::new())
    };
    let Some(rules) = ui.fe.as_ref().map(|f| f.rules.clone()) else { return none() };
    let Some(p) = ssx_ui::game::ride::process_results(ui, &ctx, r, splits, l.drop, &rules, stats) else {
        return none();
    };
    info!("level: the results' stats (0x8251B008): {}", p.stats_line);
    if leaderboard_live {
        info!("level: 0x8251C048: {} row(s) passed", p.passed.len());
    }
    log_badges(&p.badges);
    (p.posted, p.passed)
}

pub(super) struct RideOutcome {
    pub track_bonuses: Vec<String>,
    pub bot_scores: Vec<u32>,
    pub splits: [u32; 4],
    pub sim_content_id: Option<String>,
    pub executable: ssx_physics::executable::Executable,
    pub results_time: Option<u32>,
    pub leaderboard_live: bool,
}

pub(super) fn sync_named_flags(l: &mut LevelGame, ride: &mut Ride, ui: &mut GameUi) {
    let Some(fe) = ui.fe.as_mut() else { return };
    let scripts: std::collections::BTreeSet<u32> = ride.session.permanent_named_flags().into_iter().collect();
    if scripts == l.flags && fe.profile.named_flags == l.flags {
        return;
    }
    let changes = |now: &std::collections::BTreeSet<u32>| -> Vec<(u32, bool)> {
        let set = now.difference(&l.flags).map(|&k| (k, true));
        set.chain(l.flags.difference(now).map(|&k| (k, false))).collect()
    };
    let (by_scripts, by_front_end) = (changes(&scripts), changes(&fe.profile.named_flags));
    for &(k, on) in &by_scripts {
        if on {
            fe.profile.named_flags.insert(k);
        } else {
            fe.profile.named_flags.remove(&k);
        }
    }
    for &(k, on) in &by_front_end {
        ride.session.set_named_flag(k, on);
    }
    if !by_scripts.is_empty() {
        let list: Vec<String> =
            by_scripts.iter().map(|(k, on)| format!("{k:#010x} {}", if *on { "set" } else { "cleared" })).collect();
        info!("level: permanent named flags by the scripts at ride time {:.2} s: {}", ride.seconds(), list.join(", "));
    }
    l.flags = fe.profile.named_flags.clone();
}

pub fn stats_from_ride(ui: &mut GameUi, ride: &Ride) {
    log_badges(&ssx_ui::game::stats::level_take(ui, &ride.session.stats));
}

pub(super) fn exchange_stats(ui: &mut GameUi, stats: &mut ssx_physics::stats::StatsStore) {
    log_badges(&ssx_ui::game::stats::level_exchange(ui, stats));
}

fn log_badges(new: &[ssx_assets::career::profile::BadgeText]) {
    for b in new {
        info!("level: badge {} awarded ({})", b.name, b.title);
    }
}
