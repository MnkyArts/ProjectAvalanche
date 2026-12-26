use ssx_physics::event::EventResult;
use ssx_ridernet_proto::liveevents::ScoreId;
use ssx_ridernet_proto::util::ClientConfig;

use super::super::brackets::NONE;
use super::super::ride_end::{RideEnd, XpBounds, event_xp, event_xp_302, record_code, ride_result, ride_xp, telemetry};

fn result(points: u32, time_ms: u32, descent_mm: u32, failed: bool) -> EventResult {
    EventResult {
        event_type: None,
        points,
        time_ms,
        descent_mm,
        heat_ms: 0,
        rewinds: 2,
        loops: 3,
        failed,
        value: 0,
        rivals: Vec::new(),
        rank: Some(1),
        medal: None,
        place: 2,
        geotag_credits: 0,
        geotag_count: 0,
    }
}

#[test]
fn the_record_takes_the_score_its_type_selects() {
    let r = result(900, 61_000, 4_500, false);
    let time = ride_result(ScoreId::Time, &r, false);
    assert_eq!((time.kind, time.score), (5, 61_000));
    assert_eq!((ride_result(ScoreId::Views, &r, false).kind, ride_result(ScoreId::Views, &r, false).score), (0, 900));
    let survive = ride_result(ScoreId::Descended, &result(900, 61_000, 4_500, true), false);
    assert_eq!((survive.kind, survive.score, survive.failed), (4, 4_500, true));
    for k in [time, survive] {
        assert_eq!((k.descent_mm, k.rewinds, k.loops), (4_500, 2, 3));
        assert_eq!((k.unk_wegt, k.place), (0, 0), "not the payload's place 2: only types 1 / 7 fill +0x14");
    }
}

#[test]
fn the_bounds_are_the_config_s_words_read_signed() {
    assert_eq!(XpBounds::of(None), XpBounds { min: 50, max: 5000, scale: 50 });
    assert_eq!(XpBounds::of(Some(&ClientConfig::default())), XpBounds::default());
    let c = ClientConfig {
        min_globalevent_exp: Some(u32::MAX),
        max_globalevent_exp: Some(0x8000_0000),
        globalevent_exp_playerscale: Some(7),
        ..ClientConfig::default()
    };
    assert_eq!(XpBounds::of(Some(&c)), XpBounds { min: -1, max: i32::MIN, scale: 7 });
}

#[test]
fn the_event_xp_is_the_bracket_s_share_scaled_by_the_players() {
    let b = XpBounds::default();
    assert_eq!(event_xp(b, 1, 0), 50, "PCNT 1");
    assert_eq!([0, 1, 2, 3, 4].map(|k| event_xp(b, 4, k)), [400, 320, 240, 160, 80]);
    assert_eq!(event_xp(b, 4, 5), 50, "past bracket 4: min, which is also the floor");
    assert_eq!(event_xp(b, 4, NONE), 50, "no bracket (-1), unsigned above 4");
    assert_eq!(event_xp(b, 50, 0), 5000);
    assert_eq!(event_xp(b, 900, 2), 3000, "players past the scale count as the scale");
    assert_eq!(event_xp(b, 0, 0), 50, "no players: the floor");
    assert_eq!(event_xp(b, 2, 4), 50, "1000 / 50 · 2 = 40 below the floor");
}

#[test]
fn hostile_bounds_follow_the_selects_and_fctiwz() {
    let zero = XpBounds { scale: 0, ..XpBounds::default() };
    assert_eq!(event_xp(zero, 4, 0), 5000);
    assert_eq!(event_xp(zero, 4, 3), 2000);
    let big = XpBounds { min: 50, max: i32::MAX, scale: 50 };
    assert_eq!(event_xp(big, 50, 0), i32::MAX);
    let negative = XpBounds { min: -1, max: -5000, scale: 50 };
    assert_eq!(event_xp(negative, 1, 0), -1);
    assert_eq!(event_xp(negative, 4, 0), -5000, "the floor -1 above the share -5000: the share");
    let min_scale = XpBounds { scale: i32::MIN, ..XpBounds::default() };
    assert_eq!(event_xp(min_scale, 4, 0), 5000, "a negative scale: n = the scale, value 5000 above the floor");
}

#[test]
fn a_survive_ride_without_a_loop_restart_scales_its_xp_by_the_progress() {
    let b = XpBounds::default();
    let half = RideEnd { progress: 0.5, racer_loops: 0 };
    assert_eq!(ride_xp(b, 4, 0, Some(3), half), 200);
    assert_eq!(ride_xp(b, 4, 0, Some(4), RideEnd { progress: 0.999, racer_loops: 0 }), 396, "99 / 100");
    assert_eq!(ride_xp(b, 4, 0, Some(4), RideEnd { progress: 0.5, racer_loops: 1 }), 400, "a loop restart");
    assert_eq!(ride_xp(b, 4, 0, Some(0), half), 400);
    assert_eq!(ride_xp(b, 4, 0, Some(5), half), 400);
    assert_eq!(ride_xp(b, 4, 0, None, half), 400, "no collection: no type to scale by");
    assert_eq!(ride_xp(b, 4, 0, Some(3), RideEnd { progress: f32::NAN, racer_loops: 0 }), 0, "fctiwz(NaN) · 400");
    assert_eq!(
        ride_xp(b, 4, 0, Some(3), RideEnd { progress: 1.0e9, racer_loops: 0 }),
        -4,
        "i32::MAX · 400 wraps to -400"
    );
}

#[test]
fn the_record_code_compares_with_the_leader_then_the_best() {
    assert_eq!(record_code(0, 900, 600, 800), Some(0));
    assert_eq!(record_code(0, 700, 800, 900), Some(2));
    assert_eq!(record_code(0, 700, NONE, 900), Some(1));
    assert_eq!(record_code(0, 700, 600, 900), Some(1));
    assert_eq!(record_code(0, 700, 600, NONE), Some(0), "no leader score (-1) is beaten");
    assert_eq!(record_code(5, 30_000, NONE, 40_000), Some(0));
    assert_eq!(record_code(6, 50_000, 45_000, 40_000), Some(2));
    assert_eq!(record_code(4, 900, 600, 800), None);
}

#[test]
fn the_record_handed_on_is_logged_with_its_keys() {
    let r = ride_result(ScoreId::Views, &result(900, 0, 10, true), false);
    assert_eq!(
        telemetry(&r, 4500, 100, 0),
        "GAME.SESS.REND etyp=0 scor=900 dist=10 rwnd=2 dead=1 wegt=0 racp=0 earn=0 cmon=4500 lmon=100 pmon=0"
    );
}

#[test]
fn the_3_02_run_xp_follows_its_single_precision_steps() {
    let b = |min, max, scale| XpBounds { min, max, scale };
    assert_eq!(event_xp_302(b(50, 5000, 50), 10, 1), 800);
    assert_eq!(event_xp_302(b(50, 1234, 50), 7, 3), 69);
    assert_eq!(event_xp_302(b(50, 1234, 3), 7, 3), 493);
    assert_eq!(event_xp_302(b(50, 999, 50), 200, 4), 199);
    assert_eq!(event_xp_302(b(50, 5000, 50), 1, 0), 50);
    assert_eq!(event_xp_302(b(50, 5000, 50), 9, 7), 50);
    assert_eq!(event_xp_302(b(50, 5000, 50), 9, NONE), 50);
    assert_eq!(event_xp_302(b(10, 333, 7), 5, 2), 142);
    assert_eq!(event_xp_302(b(50, 5000, 0), 9, 0), 5000);
}
