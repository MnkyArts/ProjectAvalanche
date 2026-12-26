use super::super::*;
use super::*;

fn pose(p: [f32; 3], angle: f32) -> ssx_assets::ghosts::GhostPose {
    ssx_assets::ghosts::GhostPose {
        trajectory_rotation: glam::Quat::from_rotation_y(angle).to_array(),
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

fn racer(kind: u32) -> Bot {
    let header = ssx_formats::ghost::UserHeader { gamertag: "Rider".into(), gear_flags: 0, score: 0, build: 0 };
    let times = vec![0.0, 1.0, 2.0];
    let positions = vec![[0.0; 3], [10.0, 0.0, 0.0], [20.0, 0.0, 0.0]];
    let poses = positions.iter().zip([0.0, 0.5, 1.0]).map(|(&p, a)| pose(p, a)).collect();
    let track = |samples| ssx_assets::ghosts::Track { times: times.clone(), samples };
    let replay = ssx_assets::ghosts::GhostReplay {
        id: 1,
        header,
        posi: track(positions),
        gmpy: ssx_assets::ghosts::Track { times: times.clone(), samples: poses },
        scor: ssx_assets::ghosts::Track { times: times.clone(), samples: vec![0.0; 3] },
    };
    let request = BotRequest { racer_kind: kind, ..own_ghost_request(0) };
    Bot::new(request, None, replay, None, None)
}

fn play(b: &mut Bot, t: f32) {
    b.playback.update_at(&b.replay, t);
    if let Some(p) = b.playback.pose(&b.replay) {
        b.pose = Some(p);
    }
}

fn active(race: &BotRace) -> Vec<bool> {
    race.bots.iter().map(|b| b.entry.is_some()).collect()
}

fn race_of(bots: Vec<Bot>) -> BotRace {
    let mut race = BotRace { bots, ..BotRace::default() };
    for i in 0..race.bots.len() {
        race.slot_made(i);
    }
    race
}

#[test]
fn each_slot_binds_its_racer_at_its_creation_while_the_pool_has_room() {
    let mut race = BotRace { bots: (0..6).map(|_| racer(1)).collect(), ..BotRace::default() };
    race.update_racers(FADE_STEP_S, &[]);
    assert_eq!(active(&race), [false; 6], "no slot: no candidate");
    for i in 0..5 {
        race.slot_made(i);
    }
    assert_eq!(race.slots_made, 5);
    let keys: Vec<u32> = race.bots.iter().map(|b| b.slot).collect();
    assert_eq!(keys, [0x4000_0001, 0x4000_0002, 0x4000_0003, 0x4000_0004, 0x4000_0005, 0]);
    assert_eq!(active(&race), [true, true, true, true, false, false]);
    assert!(race.bots[..4].iter().all(|b| b.entry == Some(RacerEntry::activated())));
    race.update_racers(FADE_STEP_S, &[]);
    assert_eq!(active(&race), [true, true, true, true, false, false], "the pool is full");
    assert_eq!(race.bots[0].entry.map(|e| e.updates), Some(1), "the first fade update in the first racers update");
}

#[test]
fn a_racers_update_binds_at_most_one_waiting_racer() {
    let mut race = race_of((0..6).map(|_| racer(0)).collect());
    assert_eq!(active(&race), [true, true, true, true, false, false]);
    for b in &mut race.bots[..2] {
        (b.removed, b.entry) = (true, None);
    }
    race.update_racers(FADE_STEP_S, &[]);
    assert_eq!(active(&race), [false, false, true, true, true, false]);
    race.update_racers(FADE_STEP_S, &[]);
    assert_eq!(active(&race), [false, false, true, true, true, true]);
}

#[test]
fn the_fade_rises_after_four_updates_and_a_removed_racer_fades_out_and_leaves() {
    let mut e = RacerEntry::activated();
    for _ in 0..4 {
        assert!(!e.update(FADE_STEP_S, false));
    }
    assert_eq!(e.fade, 0.0);
    e.update(FADE_STEP_S, false);
    assert!((e.fade - FADE_IN_RATE * FADE_STEP_S).abs() < 1e-7, "{}", e.fade);
    for _ in 0..95 {
        assert!(!e.update(FADE_STEP_S, false));
    }
    assert_eq!((e.fade, e.target, e.rate), (1.0, 1.0, 0.0));

    let mut race = race_of((0..5).map(|_| racer(0)).collect());
    for _ in 0..100 {
        race.update_racers(FADE_STEP_S, &[]);
    }
    assert_eq!(active(&race), [true, true, true, true, false]);
    race.bots[0].end_playback(1.5);
    assert!(race.bots[0].removed && race.bots[0].kept.is_none());
    let mut updates = 0;
    while race.bots[0].entry.is_some() {
        race.update_racers(FADE_STEP_S, &[]);
        updates += 1;
        assert!(updates < 200);
    }
    let steps = (1.5 / FADE_STEP_S).round() as u32;
    assert!((steps..=steps + 2).contains(&updates), "{updates}");
    assert_eq!(active(&race), [false, true, true, true, true]);
    race.update_racers(FADE_STEP_S, &[]);
    assert!(race.bots[0].entry.is_none(), "a removed racer is no candidate");
}

#[test]
fn a_kind_one_racer_is_kept_at_its_last_trajectory_and_any_other_removed() {
    let mut race = race_of(vec![racer(1), racer(0), racer(1), racer(1)]);
    race.update_racers(FADE_STEP_S, &[]);
    race.on_race_start();
    for b in &mut race.bots[..3] {
        play(b, 1.5);
    }
    race.bots[2].entry = None;
    for b in &mut race.bots {
        b.end_playback(1.5);
    }
    let [kept, own, waiting, unposed] = &race.bots[..] else { unreachable!() };
    assert_eq!(unposed.kept, Some(None), "never posed: kept where it was spawned");
    let pin = kept.kept.expect("kept").expect("posed");
    assert_eq!(pin.position, Vec3::new(15.0, 0.0, 0.0));
    let q = glam::Quat::from_array(pin.rotation);
    assert!(q.angle_between(glam::Quat::from_rotation_y(0.75)) < 1e-3, "{q:?}");
    assert!(!kept.removed && !kept.playing() && kept.entry.is_some());
    assert!(own.removed && own.kept.is_none(), "kind 0: removed");
    assert!(waiting.removed && waiting.kept.is_none(), "no entity: removed");
    assert!(race.bots.iter().all(|b| b.ended == Some(1.5)));
}

#[test]
fn the_presence_follows_the_feed_while_active_and_a_restart_clears_it() {
    let mut race = race_of(vec![racer(1), racer(1), racer(1)]);
    race.update_racers(FADE_STEP_S, &[]);
    race.bots[2].entry = None;
    race.on_race_start();
    for b in &mut race.bots {
        play(b, 0.5);
    }
    race.update_racers(FADE_STEP_S, &[]);
    assert_eq!(race.bots.iter().map(|b| b.present).collect::<Vec<_>>(), [true, true, false]);
    assert!(race.bots[2].entry.is_some());
    race.update_racers(FADE_STEP_S, &[]);
    assert!(race.bots[2].present);
    for b in &mut race.bots {
        play(b, 5.0);
        assert!(!b.playback.playing() && b.playback.fed());
    }
    race.on_race_start();
    race.update_racers(FADE_STEP_S, &[]);
    assert!(race.bots.iter().all(|b| !b.present), "the race start's update");
    play(&mut race.bots[0], 0.5);
    race.bots[0].end_playback(1.0);
    race.update_racers(FADE_STEP_S, &[]);
    assert!(race.bots[0].present, "a kept racer stays fed");
    race.reset();
    let cleared = |b: &Bot| !b.present && !b.playback.fed() && b.kept.is_none();
    assert!(race.bots.iter().all(cleared));
    assert!(race.bots.iter().all(|b| b.ended.is_none() && !b.removed && b.playing()));
    assert_eq!(race.slots_made, 3);
    assert_eq!(race.bots.iter().map(|b| b.slot).collect::<Vec<_>>(), [0x4000_0001, 0x4000_0002, 0x4000_0003]);
    assert!(race.bots.iter().all(|b| b.entry == Some(RacerEntry::activated())), "bound again at their slots");
}

#[test]
fn the_racers_view_sees_ahead_of_the_eye_behind_the_camera() {
    let v = RacersView::of_camera(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y, 1280.0 / 720.0);
    assert_eq!(v.eye, Vec3::new(0.0, 0.0, 10.0));
    assert_eq!(v.aspect, 1.7777);
    assert!((v.tan_half_v - (0.375 * std::f32::consts::FRAC_PI_3 / 1.7777).tan()).abs() < 1e-6);
    let sees = |x: f32, y: f32, z: f32| v.sees(Vec3::new(x, y, z), RACER_SPHERE_RADIUS);
    assert!(sees(0.0, 0.0, 0.0), "at the camera");
    assert!(sees(0.0, 0.0, 8.0), "between the eye and the camera, beyond the near plane");
    assert!(!sees(0.0, 0.0, 11.0), "behind the eye");
    assert!(sees(0.0, 0.0, -101.0) && !sees(0.0, 0.0, -101.5), "the far plane at 110 m from the eye");
    let half_w = 60.0 * v.tan_half_v * v.aspect;
    let slant = (1.0 + (v.tan_half_v * v.aspect).powi(2)).sqrt();
    assert!(sees(half_w + 0.9 * slant, 0.0, -50.0));
    assert!(!sees(half_w + 1.1 * slant, 0.0, -50.0));
    let half_h = 60.0 * v.tan_half_v;
    let slant = (1.0 + v.tan_half_v.powi(2)).sqrt();
    assert!(sees(0.0, -(half_h + 0.9 * slant), -50.0));
    assert!(!sees(0.0, half_h + 1.1 * slant, -50.0));
}

#[test]
fn the_race_starts_execution_hides_an_explore_racer_and_the_next_shows_it() {
    use crate::event::{Course, EventInputs, EventManager, EventSetup, EventType, RacerInput, ResultsFlow};
    let mut event = EventManager::new(EventSetup {
        event_type: Some(EventType::RaceGhosts),
        delayed_finish: false,
        rivals: vec![59_000],
        results: Some(ResultsFlow::Explore),
        places: None,
        goal: None,
        course: Some(Course { start_y: 0.0, end_y: -900.0 }),
        start_y: 0.0,
        force_descent_in_air: false,
        objectives: None,
        message: Default::default(),
        time_up_result: false,
        free_ride: false,
        global_event: false,
        head_to_head: false,
    });
    let mut timer = crate::death::DeathTimer::default();
    let mut inputs = EventInputs { dt_s: 1.0 / 30.0, player_y: -10.0, health: 1.0, ..Default::default() };
    inputs.racers[0] =
        Some(RacerInput { y: Some(-1.0), touching_end: false, points: 0.0, trigger_wipeout: false, in_air: false });
    let mut race = race_of(vec![racer(2)]);
    (race.ready_gate, race.explore_mode) = (true, true);
    let alpha = |race: &BotRace| {
        let clock_ms = race.bots[0].entry.map_or(0, |e| e.race_clock_ms);
        let explore = RacerAlphaInputs { explore: true, ..RacerAlphaInputs::default() };
        racer_alpha(EXPLORE_RACER_TYPE, 1.0, race.ready_gate, explore, false, clock_ms)
    };
    for _ in 0..2 {
        race.update_racers(FADE_STEP_S, &event.racers);
        event.update(&mut timer, &inputs);
    }
    assert!(race.bots[0].entry.is_some() && event.racers[0].clock_ms == 0, "before the start: no clock");
    assert_eq!(alpha(&race), 0.0);
    event.on_trigger_race_start(&mut timer);
    race.on_race_start();
    race.update_racers(FADE_STEP_S, &event.racers);
    event.update(&mut timer, &inputs);
    assert!(event.racers[0].clock_ms > 0, "its score manager wrote the first clock");
    assert_eq!(alpha(&race), 0.0, "drawn with the clock read before the score manager");
    race.update_racers(FADE_STEP_S, &event.racers);
    assert_eq!(race.bots[0].entry.map(|e| e.race_clock_ms), Some(event.racers[0].clock_ms));
    assert_eq!(alpha(&race), 1.0);
}
