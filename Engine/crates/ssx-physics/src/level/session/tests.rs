use glam::Vec3;

use super::*;
use crate::rewind::RewindState;
use crate::testutil::{plane, world};
use crate::triggers::{IG_DEATH, TriggerScope, TriggerVolume, VolumeShape};

#[test]
fn a_death_volume_kills_and_the_timer_ends_the_event() {
    let mut w = world(plane(400.0, 0.3));
    w.triggers.volumes.push(TriggerVolume {
        name: "death".into(),
        type_text: "death".into(),
        groups: IG_DEATH,
        interacts: crate::triggers::interaction_mask(IG_DEATH),
        shape: VolumeShape::Box { half_extents: Vec3::new(50.0, 40.0, 5.0) },
        centre: Vec3::new(0.0, 0.0, 30.0),
        rotation: glam::Quat::IDENTITY,
        object: 0,
        instance: 0,
        placement: 0,
        scope: TriggerScope::Track,
    });
    let src = br#"BeginObjective("PlayerDeathVolumeTest")
            WAIT_TriggerVolumeByGroup(IG_DEATH)
            DO_SetGameStateValue("Player1", BLN_TriggerDeathByDeathPlane, true)
            DO_RestartObjective()
        EndObjective()"#;
    let mut d = crate::objectives::DropScripts { list: vec!["t.lua".into()], ..Default::default() };
    d.sources.insert("t.lua".into(), std::sync::Arc::from(&src[..]));
    w.survival.objectives = Some(std::sync::Arc::new(d));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    s.velocity = Vec3::Z * 0.4;
    let mut x = Session::default();
    x.event.on_trigger_race_start(&mut x.timer);
    let input = Input { tuck: 1.0, ..Input::default() };
    let (mut died, mut ended, mut latched) = (None, None, None);
    for i in 0..400 {
        let e = x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &RewindPad::default(), None);
        if e.rider_dead.is_some() && died.is_none() {
            assert!(e.was_alive && !s.death.is_alive() && x.timer.hint && x.timer.remaining <= 4.0);
            died = Some(i);
        }
        if latched.is_none() && s.carving.is_dead {
            latched = Some(i);
        }
        if e.timer == DeathTimerEvent::EventEnds {
            ended = Some(i);
            break;
        }
    }
    let (died, latched, ended) = (died.expect("died"), latched.expect("IsDead"), ended.expect("event end"));
    assert!(latched == died, "the carving latches IsDead in the update that read ¬IsAlive");
    assert!((119..=121).contains(&(ended - died)), "4 s of 30 Hz executions: {died} → {ended}");
    assert!(x.event_ended && s.death.dead_by_death_plane);
    let events = &x.objectives.as_ref().expect("objectives").runner.events;
    assert!(!events.global(ssx_lua::game::events::RACE_ENDED), "no RaceEnded on the death timer's end");
    assert!(x.pads_released);
    let (mut a, mut b) = ((x.clone(), s.clone()), (x.clone(), s.clone()));
    let pushed = Input { steer: 1.0, tuck: 1.0, jump: true, ..Input::default() };
    let tricks = TrickInput { y: true, tweak: true, ..TrickInput::default() };
    let rewind = RewindPad { rewind_held: true, takeover: false, flip_accel: 1.0 };
    for _ in 0..60 {
        a.0.execute(&mut a.1, &w, &pushed, &tricks, 1.0, &rewind, None);
        b.0.execute(&mut b.1, &w, &Input::default(), &TrickInput::default(), 0.0, &RewindPad::default(), None);
    }
    assert_eq!((a.1.position, a.1.traj, a.1.velocity), (b.1.position, b.1.traj, b.1.velocity));
    assert!(!a.0.rewinding() && a.0.buffer.playback().is_none(), "no rewind after the end");
    x.reset(&mut s, &w);
    assert!(!x.pads_released, "a restart releases the latch");
}

#[test]
fn a_delayed_crossing_refuses_the_rewind_until_a_restart() {
    let mut w = world(plane(400.0, 0.3));
    w.triggers.volumes.push(TriggerVolume {
        name: "end".into(),
        type_text: "gameflow".into(),
        groups: crate::triggers::IG_GAMEFLOW,
        interacts: crate::triggers::interaction_mask(crate::triggers::IG_GAMEFLOW),
        shape: VolumeShape::Box { half_extents: Vec3::new(50.0, 40.0, 5.0) },
        centre: Vec3::new(0.0, 0.0, 120.0),
        rotation: glam::Quat::IDENTITY,
        object: 0,
        instance: 0,
        placement: 0,
        scope: TriggerScope::Track,
    });
    let start = || {
        let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
        s.velocity = Vec3::Z * 0.4;
        let mut x = Session::default();
        x.event.setup.delayed_finish = true;
        x.manager.count.infinite = false;
        x.event.on_trigger_race_start(&mut x.timer);
        (x, s)
    };
    let input = Input { tuck: 1.0, ..Input::default() };
    let rewind = RewindPad { rewind_held: true, takeover: false, flip_accel: 1.0 };
    let none = RewindPad::default();
    let ride = |x: &mut Session, s: &mut RiderState, from: usize, steps: usize| {
        let mut seen = Vec::new();
        for i in 0..steps {
            let pad = if i >= from { &rewind } else { &none };
            x.execute(s, &w, &input, &TrickInput::default(), 0.0, pad, None);
            seen.push(x.manager.state);
        }
        seen
    };
    let (mut x, mut s) = start();
    let mut crossed = None;
    for i in 0..600 {
        x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &none, None);
        if x.event.state == crate::event::EventState::DelayedFinish {
            crossed = Some(i);
            break;
        }
    }
    let crossed = crossed.expect("the rider crosses the line");
    assert!(crossed > 60, "the line is far enough for a rewind before it: {crossed}");
    assert!(!x.manager.count.enabled && x.event.saved_rewind_enabled == Some(true));
    let left = x.manager.count.rewinds_left;
    let seen = ride(&mut x, &mut s, 0, 40);
    assert!(seen.contains(&RewindState::Abort) && !seen.contains(&RewindState::Enter), "refused: {seen:?}");
    assert!(!x.rewinding() && x.manager.count.rewinds_left == left);
    let (mut y, mut t) = start();
    let seen = ride(&mut y, &mut t, crossed - 30, crossed - 30 + 40);
    assert!(seen.contains(&RewindState::Enter), "granted before the line: {seen:?}");
    x.reset(&mut s, &w);
    assert!(x.manager.count.enabled && x.event.saved_rewind_enabled.is_none());
}

#[test]
fn a_trigger_entity_drives_weather_flags_and_the_boundary_force() {
    use crate::triggers::{IG_TRIGGER, TriggerEntity};
    const SCRIPT: &str = r#"
local s = CreateStateSet( "T" )
local st = s:AddState( "Wait" )
local tr = st:AddTransition( "In" )
tr:AddCondition( TriggerVolumeCondition( "", "Player1", "Touch" ) )
st = s:AddState( "In" )
st:AddUpdateTrack( PrecipitationTrack( 0.5 ) )
st:AddUpdateTrack( OutOfBoundsTrack( "Player1", 0.2, 2.0 ) )
st:AddEnterTrack( SetNamedFlagTrack( "inside", 1, TEMPORARY ) )
tr = st:AddTransition( "Wait" )
tr:AddCondition( NOT( TriggerVolumeCondition( "", "Player1", "Touch" ) ) )
"#;
    let mut w = world(plane(400.0, 0.3));
    let (object, instance) = (7, 9);
    w.triggers.volumes.push(TriggerVolume {
        name: "box".into(),
        type_text: "trigger".into(),
        groups: IG_TRIGGER,
        interacts: crate::triggers::interaction_mask(IG_TRIGGER),
        shape: VolumeShape::Box { half_extents: Vec3::new(50.0, 200.0, 4.0) },
        centre: Vec3::new(0.0, 0.0, 12.0),
        rotation: glam::Quat::IDENTITY,
        object,
        instance,
        placement: 0,
        scope: TriggerScope::Track,
    });
    let rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    w.triggers.entities.push(TriggerEntity {
        object,
        instance,
        placement: 0,
        scope: TriggerScope::Track,
        position: Vec3::new(0.0, 0.0, 12.0),
        rotation,
    });
    w.triggers.scripts.insert(object, ("scripts\\t.lua".into(), std::sync::Arc::from(SCRIPT)));
    let mut d = crate::objectives::DropScripts { list: vec!["o.lua".into()], ..Default::default() };
    d.sources.insert("o.lua".into(), std::sync::Arc::from(&b"BeginObjective(\"X\") EndObjective()"[..]));
    w.survival.objectives = Some(std::sync::Arc::new(d));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    s.velocity = Vec3::Z * 0.4;
    let mut x = Session::default();
    let input = Input { tuck: 1.0, ..Input::default() };
    let (mut inside, mut forced, mut left) = (false, false, false);
    for _ in 0..200 {
        x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &RewindPad::default(), None);
        let c = x.controllers.as_ref().expect("controllers");
        let flag = x.objectives.as_ref().is_some_and(|o| o.runner.flags.check(&crate::objectives::Name::new("inside")));
        if c.weather.targets().0 == 0.5 {
            inside = true;
            assert!(flag, "the enter track set the flag");
            let wind = s.boundary.wind.normalize_or_zero();
            forced |= s.boundary.out_of_bounds
                && s.boundary.force_strength == 0.0
                && (wind - rotation * Vec3::Z).length() < 1e-5;
        } else if inside {
            left = true;
            break;
        }
    }
    assert!(inside && forced && left, "inside {inside}, forced {forced}, left {left}");
    assert_eq!(x.controllers.as_ref().unwrap().weather.targets().0, 0.0, "popped back to the default");
}

#[test]
fn a_loop_resets_the_entities_in_place() {
    use crate::objectives::Name;
    use crate::triggers::TriggerEntity;
    const SCRIPT: &str = r#"
local s = CreateStateSet( "T" )
local st = s:AddState( "First" )
st:AddEnterTrack( SetNamedFlagTrack( "first", 1, TEMPORARY ) )
local tr = st:AddTransition( "Later" )
tr:AddCondition( StateTimeCondition( 0.2 ) )
st = s:AddState( "Later" )
st:AddExitTrack( SetNamedFlagTrack( "left", 1, TEMPORARY ) )
"#;
    let mut w = world(plane(400.0, 0.3));
    let (object, instance) = (7, 9);
    let (position, rotation) = (Vec3::new(3.0, 1.0, 12.0), glam::Quat::from_rotation_y(0.5));
    w.triggers.entities.push(TriggerEntity {
        object,
        instance,
        placement: 0,
        scope: TriggerScope::Track,
        position,
        rotation,
    });
    w.triggers.scripts.insert(object, ("scripts\\t.lua".into(), std::sync::Arc::from(SCRIPT)));
    let mut d = crate::objectives::DropScripts { list: vec!["o.lua".into()], ..Default::default() };
    d.sources.insert("o.lua".into(), std::sync::Arc::from(&b"BeginObjective(\"X\") EndObjective()"[..]));
    w.survival.objectives = Some(std::sync::Arc::new(d));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let mut x = Session::default();
    for _ in 0..12 {
        x.execute(&mut s, &w, &Input::default(), &TrickInput::default(), 0.0, &RewindPad::default(), None);
    }
    let flag = |x: &Session, n: &str| x.objectives.as_ref().is_some_and(|o| o.runner.flags.check(&Name::new(n)));
    let c = x.controllers.as_mut().expect("controllers");
    assert_eq!(c.entities[0].controller.states(), ["Later"]);
    c.entities[0].fx.world_ao = 0.25;
    let def = crate::rigid::RigidBodyDef {
        offset: Vec3::ZERO,
        axis: Vec3::X,
        half_height: 0.18,
        radius: 0.04,
        fat: 0.0,
        inv_mass: 1.0,
        inv_inertia: Vec3::splat(100.0),
        max_speed: 1e32,
        max_angular_speed: 100.0,
        linear_damping: 0.0,
        angular_damping: 0.0,
        material: [0.2, 0.2, 0.1],
    };
    let mut body = crate::rigid::Body::new(def, position + Vec3::Y * 5.0, glam::Quat::IDENTITY);
    body.motion.velocity = Vec3::X;
    body.motion.angular_velocity = Vec3::Y;
    body.frozen = false;
    c.rigid.bodies.push(body);
    c.entities[0].body = Some(c.rigid.bodies.len() - 1);
    c.entities[0].position = position + Vec3::Y * 5.0;
    c.entities[0].fx.physics.frozen = false;
    x.objectives.as_mut().expect("objectives").runner.flags.set(&Name::new("first"), false, true);
    x.reset_entities_in_place(&mut s, &w);
    assert!(flag(&x, "left") && flag(&x, "first"), "the exit, then the default state's enter");
    let c = x.controllers.as_ref().expect("controllers");
    let e = &c.entities[0];
    assert_eq!(e.controller.states(), ["First"]);
    assert_eq!((e.fx.world_ao, e.position, e.rotation), (1.0, position, rotation));
    let b = &c.rigid.bodies[e.body.unwrap()];
    assert!(b.frozen && e.fx.physics.frozen);
    assert_eq!((b.motion.position, b.motion.orientation), (position, rotation));
    assert_eq!((b.motion.velocity, b.motion.angular_velocity), (Vec3::ZERO, Vec3::ZERO));
}

#[test]
fn the_scripts_built_ahead_are_the_ones_the_first_execution_builds() {
    use crate::triggers::{IG_TRIGGER, TriggerEntity};
    use ssx_content::policy::ClientMods;
    const SCRIPT: &str = r#"
local s = CreateStateSet( "T" )
local st = s:AddState( "Wait" )
local tr = st:AddTransition( "In" )
tr:AddCondition( TriggerVolumeCondition( "", "Player1", "Touch" ) )
st = s:AddState( "In" )
st:AddUpdateTrack( PrecipitationTrack( 0.5 ) )
st:AddEnterTrack( SetNamedFlagTrack( "inside", 1, TEMPORARY ) )
"#;
    const OBJECTIVES: &[u8] = br#"
BeginObjective("A")
	WAIT_CheckNamedFlag("HintSeen")
	DO_SetPermanentNamedFlag("HintFromScript", true)
EndObjective()
"#;
    let root = std::env::temp_dir().join(format!("ssx-scripts-ahead-{}", std::process::id()));
    let make = || {
        let mut w = world(plane(400.0, 0.3));
        let (object, instance) = (7, 9);
        w.triggers.volumes.push(TriggerVolume {
            name: "box".into(),
            type_text: "trigger".into(),
            groups: IG_TRIGGER,
            interacts: crate::triggers::interaction_mask(IG_TRIGGER),
            shape: VolumeShape::Box { half_extents: Vec3::new(50.0, 200.0, 4.0) },
            centre: Vec3::new(0.0, 0.0, 12.0),
            rotation: glam::Quat::IDENTITY,
            object,
            instance,
            placement: 0,
            scope: TriggerScope::Track,
        });
        let position = Vec3::new(0.0, 0.0, 12.0);
        let (placement, scope, rotation) = (0, TriggerScope::Track, glam::Quat::IDENTITY);
        w.triggers.entities.push(TriggerEntity { object, instance, placement, scope, position, rotation });
        w.triggers.scripts.insert(object, ("scripts\\t.lua".into(), std::sync::Arc::from(SCRIPT)));
        let list = vec!["o.lua".into()];
        let mut d = crate::objectives::DropScripts { list, root: Some(root.clone()), ..Default::default() };
        d.sources.insert("o.lua".into(), std::sync::Arc::from(OBJECTIVES));
        w.survival.objectives = Some(std::sync::Arc::new(d));
        std::sync::Arc::new(w)
    };
    let seen = crate::objectives::Name::new("HintSeen").hash;
    let w = make();
    let seeded = |flag: u32| {
        let mut x = Session::default();
        x.seed_named_flags([flag]);
        x
    };
    let content = ssx_assets::content::GameContent::of(&root);
    let ride = |ahead: Option<(u32, std::sync::Arc<crate::rider::World>, ClientMods)>| {
        let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
        s.velocity = Vec3::Z * 0.4;
        let mut x = seeded(seen);
        if let Some((flag, from, policy)) = ahead {
            let inputs = ScriptsInputs::of(&seeded(flag));
            let build = std::thread::scope(|t| t.spawn(|| ScriptsBuild::ahead(inputs, from)).join().expect("built"));
            x.scripts_ahead = Some(build);
            content.set_sim_policy(policy);
        }
        let input = Input { tuck: 1.0, ..Input::default() };
        let (mut states, mut inside) = (Vec::new(), false);
        for _ in 0..60 {
            x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &RewindPad::default(), None);
            let weather = x.controllers.as_ref().expect("controllers").weather.targets();
            inside |= weather.0 == 0.5;
            states.push(format!("{s:?} {:?} {weather:?} {:?}", x.objectives, x.permanent_named_flags()));
        }
        assert!(x.scripts_ahead.is_none(), "the first execution took the build or dropped it");
        assert!(inside, "the entity's controller ran its track");
        let hint = crate::objectives::Name::new("HintFromScript").hash;
        assert!(x.permanent_named_flags().contains(&hint), "the seed let the objective pass");
        (x.scripts_built_ahead, states)
    };
    let (taken, in_line) = ride(None);
    assert!(!taken);
    let any = ClientMods::Any;
    let (taken, ahead) = ride(Some((seen, w.clone(), any)));
    assert!(taken, "the same inputs: taken");
    assert!(ahead == in_line, "the build made ahead rides as the one built in the first execution");
    let (taken, other) = ride(Some((seen ^ 1, w.clone(), any)));
    assert!(!taken, "another seed: not taken");
    assert!(other == in_line, "built in the first execution instead");
    let (taken, other) = ride(Some((seen, make(), any)));
    assert!(!taken, "another world (equal, not the same): not taken");
    assert!(other == in_line, "built in the first execution instead");
    let (taken, other) = ride(Some((seen, w.clone(), ClientMods::None)));
    assert!(!taken, "another simulation policy after the build: not taken");
    assert!(other == in_line, "built in the first execution instead");
}

#[test]
fn the_profiles_named_flags_seed_the_store_and_come_back() {
    use crate::objectives::{LevelObjectives, Name};
    let (seen, hint, temp) = (Name::new("HintSeen"), Name::new("HintFromScript"), Name::new("Temp"));
    let mut s = Session::default();
    s.seed_named_flags([seen.hash, 7]);
    s.set_named_flag(7, false);
    assert_eq!(s.permanent_named_flags(), [seen.hash]);
    let script = br#"
BeginObjective("A")
	WAIT_CheckNamedFlag("HintSeen")
	DO_SetPermanentNamedFlag("HintFromScript", true)
	DO_SetTemporaryNamedFlag("Temp", true)
EndObjective()
"#;
    let batch = [crate::objectives::BatchScript::disc("t.lua", std::sync::Arc::from(&script[..]))];
    let seed: Vec<u32> = s.named_flag_seed.iter().copied().collect();
    let mut o = LevelObjectives::load(&[], &batch, crate::objectives::LoadWorld::default(), false, None, &seed);
    assert!(o.report.problems.is_empty(), "{:?}", o.report.problems);
    let mut load = crate::objectives::LoadWorld::default();
    o.runner.update(0.1, &mut load);
    s.objectives = Some(o);
    let mut want = vec![seen.hash, hint.hash];
    want.sort_unstable();
    assert_eq!(s.permanent_named_flags(), want, "the seeded flag let the objective pass");
    let flags = &s.objectives.as_ref().expect("objectives").runner.flags;
    assert!(flags.check(&temp) && !want.contains(&temp.hash));
    s.set_named_flag(seen.hash, false);
    let (w, mut old) = old_rider();
    s.reset(&mut old, &w);
    assert_eq!(s.permanent_named_flags(), [hint.hash], "a restart keeps the store");
}

#[test]
fn badge_progress_is_kept() {
    let mut stats = crate::stats::StatsStore::default();
    stats.badge_progress.insert(42, 0.25);
    for scope in [crate::stats::TRACK, crate::stats::TRICK, crate::stats::PERSISTENT] {
        stats.reset(scope);
    }
    assert_eq!(stats.badge_progress.get(&42), Some(&0.25));
}

#[test]
fn the_actors_run_after_the_step_once_per_execution() {
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    s.velocity = Vec3::Z * 0.4;
    let mut x = Session::default();
    let input = Input { tuck: 1.0, ..Input::default() };
    for _ in 0..3 {
        let before = s.traj;
        let mut calls = Vec::new();
        let e = x.execute_with(
            &mut s,
            &w,
            &input,
            &TrickInput::default(),
            0.0,
            &RewindPad::default(),
            None,
            &mut |_, st, dt| calls.push((st.traj, dt)),
        );
        assert_eq!(calls.len(), 1);
        let (traj, dt) = calls[0];
        assert!(traj != before && traj == s.traj && dt == e.dt, "{before} → {traj} (now {}), dt {dt}", s.traj);
    }
}

#[test]
fn the_loops_fade_in_starts_after_its_heads_fader_step() {
    let w = world(plane(400.0, 0.3));
    let at = Vec3::new(0.0, 50.0, 0.0);
    let mut s = RiderState::spawn(&w, at, Vec3::Z).expect("ground");
    let mut l = survive::SurviveLoop::new(None, None, at, glam::Quat::IDENTITY);
    let mut ev = crate::event::EventManager::default();
    l.loop_message();
    assert_eq!(l.fade(), 1.0, "covered at once");
    let levels: Vec<f32> = (0..4)
        .map(|_| {
            assert_eq!(l.update(&mut s, &w, &mut ev, &[], 0.25), survive::SurviveStep::None);
            l.fade()
        })
        .collect();
    assert_eq!(levels[..3], [1.0, 1.0, 1.0], "{levels:?}");
    assert!((levels[3] - (1.0 - 0.25 / survive::LOOP_FADE_IN_S)).abs() < 1e-6, "{levels:?}");
}

#[test]
fn the_heli_pickup_keeps_the_riders_game_state_until_the_loop() {
    use crate::nis::{IntroVariant, SceneOrigin};
    use crate::objectives::{Effect, NisRequest};
    let mut w = world(plane(400.0, 0.3));
    let still = [(0, glam::Quat::IDENTITY, Vec3::ZERO), (60, glam::Quat::IDENTITY, Vec3::ZERO)];
    w.tuning.root_motion.ready_loop = Some(crate::rootmotion::RootClip::from_keys(&still, 60.0));
    let (sin, cos) = 0.3f32.sin_cos();
    w.triggers.volumes.push(TriggerVolume {
        name: crate::outro::OUTRO_LOCATOR.into(),
        type_text: "locator".into(),
        groups: 0,
        interacts: 0,
        shape: VolumeShape::Box { half_extents: Vec3::ONE },
        centre: Vec3::new(0.0, 1.0 - 100.0 * sin, 100.0 * cos),
        rotation: glam::Quat::IDENTITY,
        object: 0,
        instance: 0,
        placement: 0,
        scope: TriggerScope::Track,
    });
    let binding = "nis_binding_outro_survive_til_die";
    let outro = crate::testutil::held_nis(binding, SceneOrigin::LevelEnd, IntroVariant::Outro, 540);
    let top = Vec3::new(0.0, 50.0, 0.0);
    let mut s = RiderState::spawn(&w, top, Vec3::Z).expect("ground");
    s.level_start = top;
    (s.score.descent, s.score.score, s.score.flight_distance) = (2140.5, 47_156.0, 36.0);
    assert!(s.track_started, "the fixture's track has started");
    let mut l = survive::SurviveLoop::new(None, Some(outro), top, glam::Quat::IDENTITY);
    let mut ev = crate::event::EventManager::default();
    let request = NisRequest {
        name: binding.into(),
        for_debug: false,
        origin: 2,
        location: None,
        locator: None,
        locator_alternate: None,
        actors: Vec::new(),
    };
    let effects = vec![("Heli Pickup Outro NIS".to_string(), Effect::PlayNis(request))];
    assert_eq!(l.update(&mut s, &w, &mut ev, &effects, 1.0 / 30.0), survive::SurviveStep::Outro);
    assert!(s.start.is_some(), "the pickup's NIS plays as the level start's scenes");
    assert!(s.track_started, "no reset trigger: `BLN_IsTrackStarted` stays");
    assert_eq!((s.score.descent, s.score.score, s.score.flight_distance, s.level_start), (2140.5, 47_156.0, 36.0, top));
    ev.request_loop_to_top = true;
    assert_eq!(l.update(&mut s, &w, &mut ev, &[], 1.0 / 30.0), survive::SurviveStep::Loop);
    assert!(!s.track_started, "`TriggerLoopToTopReset` resets `BLN_IsTrackStarted`");
    assert_eq!(
        (s.score.descent, s.score.score, s.score.flight_distance),
        (0.0, 0.0, 0.0),
        "and the run's descent and score"
    );
}

#[test]
fn a_loop_binds_in_the_next_frames_head_before_its_step() {
    let mut w = world(plane(400.0, 0.3));
    let still = [(0, glam::Quat::IDENTITY, Vec3::ZERO), (60, glam::Quat::IDENTITY, Vec3::ZERO)];
    w.tuning.root_motion.ready_loop = Some(crate::rootmotion::RootClip::from_keys(&still, 60.0));
    let (at, q) = (Vec3::new(0.0, 50.0, 0.0), glam::Quat::IDENTITY);
    let mut s = RiderState::spawn(&w, at, Vec3::Z).expect("ground");
    s.velocity = Vec3::Z * 0.4;
    s.track_started = true;
    let mut x = Session { survive: Some(survive::SurviveLoop::new(None, None, at, q)), ..Session::default() };
    let pads = Pads { input: Input { tuck: 1.0, ..Input::default() }, ..Pads::default() };
    for _ in 0..3 {
        assert_eq!(x.begin_frame(&mut s, &w).survive, survive::SurviveStep::None);
        x.simulate(&mut s, &w, pads, None);
    }
    let stepped = s.clone();
    x.event.request_loop_to_top = true;
    let head = x.begin_frame(&mut s, &w);
    assert_eq!(head.survive, survive::SurviveStep::Loop);
    assert!(s.start.is_some() && s.traj != stepped.traj, "the session's rider is the level start's");
    let mut restored = s.clone();
    assert!(x.buffer.clone().rewind(&mut restored, 0.0).is_some(), "no snapshot recorded");
    assert_eq!(restored.traj, stepped.traj);
    let e = x.simulate(&mut s, &w, pads, None);
    assert_eq!(e.survive, survive::SurviveStep::Loop, "the frame's execution reports its head's loop");
    assert!(s.start.is_some(), "this frame's step stepped the level start's rider");
    assert_eq!(x.begin_frame(&mut s, &w).survive, survive::SurviveStep::None, "the request consumed");
}

#[test]
fn the_snapshot_holds_the_actors_writes() {
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    s.velocity = Vec3::Z * 0.4;
    s.track_started = true;
    let mut x = Session::default();
    let input = Input { tuck: 1.0, ..Input::default() };
    for _ in 0..3 {
        let mut written = Vec3::ZERO;
        x.execute_with(
            &mut s,
            &w,
            &input,
            &TrickInput::default(),
            0.0,
            &RewindPad::default(),
            None,
            &mut |_, st, _| {
                st.traj += Vec3::X;
                written = st.traj;
            },
        );
        let mut restored = s.clone();
        restored.traj = Vec3::ZERO;
        assert!(x.buffer.rewind(&mut restored, 0.0).is_some(), "no snapshot recorded");
        assert_eq!(restored.traj, written);
    }
}

#[test]
fn a_restart_clears_the_heli_jump_of_the_run_before() {
    use glam::Quat;
    let data = heli_jump::HeliJumpData {
        end_location: (Vec3::ZERO, Quat::IDENTITY),
        heli_start: (Vec3::new(0.0, 10.0, 0.0), Quat::IDENTITY),
        rail: (Quat::IDENTITY, Vec3::ZERO),
    };
    let mut x = Session::default();
    let mut h = heli_jump::HeliJump::new(
        std::sync::Arc::new(data),
        true,
        std::path::Path::new("root"),
        "event",
        ssx_assets::helicopter::DropRef::named("event"),
        "elise",
    );
    h.contact = true;
    h.intercept = heli_jump::Intercept { valid: true, position: Vec3::ONE, angle: 1.0, length_scale: 8.0 };
    x.heli_jump = Some(h);
    let (w, mut old) = old_rider();
    x.reset(&mut old, &w);
    let h = x.heli_jump.as_ref().expect("kept");
    assert!(!h.contact && h.outro.is_none());
    assert_eq!(h.intercept, heli_jump::Intercept::default());
}

#[test]
fn the_tutorials_presentation_type_reaches_the_session_and_survives_a_restart() {
    for (constant, want) in [("TutorialSkydrop", 1), ("TutorialGround", 2)] {
        let mut w = world(plane(400.0, 0.3));
        let src = format!("BeginObjective(\"Tutorial\")\n\tDO_AudioSetPresentationType({constant})\nEndObjective()");
        let mut d = crate::objectives::DropScripts { list: vec!["t.lua".into()], ..Default::default() };
        d.sources.insert("t.lua".into(), std::sync::Arc::from(src.as_bytes()));
        w.survival.objectives = Some(std::sync::Arc::new(d));
        let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
        let mut x = Session::default();
        assert_eq!(x.presentation, 0, "the loading screen's 0 before the scripts");
        x.execute(&mut s, &w, &Input::default(), &TrickInput::default(), 0.0, &RewindPad::default(), None);
        let o = x.objectives.as_ref().expect("objectives");
        assert!(o.report.problems.is_empty(), "{:?}", o.report.problems);
        assert_eq!(x.presentation, want, "{constant}");
        x.restart_objectives(&mut s, &w, false);
        assert_eq!(x.presentation, want, "{constant}: a restart keeps it");
    }
}

fn old_rider() -> (crate::rider::World, RiderState) {
    let w = world(plane(400.0, 0.3));
    let s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    (w, s)
}

fn ride_with_objectives(
    mut w: crate::rider::World,
    script: &str,
    n: usize,
) -> (crate::rider::World, Session, RiderState) {
    let mut d = crate::objectives::DropScripts { list: vec!["t.lua".into()], ..Default::default() };
    d.sources.insert("t.lua".into(), std::sync::Arc::from(script.as_bytes()));
    w.survival.objectives = Some(std::sync::Arc::new(d));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let mut x = Session::default();
    for _ in 0..n {
        x.execute(&mut s, &w, &Input::default(), &TrickInput::default(), 0.0, &RewindPad::default(), None);
    }
    let o = x.objectives.as_ref().expect("objectives");
    assert!(o.report.problems.is_empty(), "{:?}", o.report.problems);
    (w, x, s)
}

#[test]
fn without_the_ground_ray_query_the_spq_publishes_no_ground() {
    let script = |on: bool| {
        format!(
            "BeginObjective(\"Render NIS\")\n\tDO_SetGameStateValue(\"Player1\", BLN_GroundRayQueryEnabled, {on})\nEndObjective()"
        )
    };
    let rock = || {
        let (sn, c) = 0.3f32.sin_cos();
        let p = |x: f32, z: f32| Vec3::new(x, -z * sn, z * c);
        let mut w = crate::collision::CollisionWorld::default();
        w.push_cluster(
            &[p(-400.0, -400.0), p(-400.0, 400.0), p(400.0, 400.0), p(400.0, -400.0)],
            None,
            None,
            &[[0, 1, 2], [0, 2, 3]],
            10,
            0,
        );
        w.finish();
        world(w)
    };
    let (_, _, on) = ride_with_objectives(rock(), &script(true), 3);
    let slope = on.contact.expect("the ground with the query").normal;
    assert!(slope.y < 0.99 && on.close.is_close && on.ground_normal == slope, "{on:?}");
    let (w, mut x, off) = ride_with_objectives(rock(), &script(false), 3);
    assert!(off.contact.is_none(), "no published ray: {:?}", off.contact);
    assert_eq!(off.ground_normal, Vec3::Y);
    assert!(!off.close.is_close && !off.close.is_very_close);
    assert_eq!(off.weights, on.weights, "the weights follow the raw hit");
    assert_ne!(off.weights, crate::surface::no_contact_weights());
    let mut n = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    n.carry_game_state(&off);
    x.execute(&mut n, &w, &Input::default(), &TrickInput::default(), 0.0, &RewindPad::default(), None);
    assert!(n.contact.is_none(), "carried into the fresh level start");
}

#[test]
fn the_out_of_bounds_correction_is_off_while_the_scripts_say_so() {
    let run = |off: bool| {
        let mut w = world(plane(400.0, 0.3));
        w.collision.boundary = Some(crate::rider::boundary::BoundaryGrid {
            min: Vec3::splat(-500.0),
            max: Vec3::splat(499.99),
            cells_per_metre: Vec3::new(1.0 / 1000.0, 0.0, 1.0 / 1000.0),
            width: 1,
            height: 1,
            cells: vec![0x4000 | (31 << 8)],
        });
        let script = format!(
            "BeginObjective(\"ForceSpatialDataOutOfBoundsCorrectionOff\")\n\tDO_SetGameStateValue(\"Player1\", \
             BLN_ForceSpatialDataOutOfBoundsCorrectionOff, {off})\nEndObjective()"
        );
        ride_with_objectives(w, &script, 10).2
    };
    let on = run(false);
    assert!(
        on.boundary.out_of_bounds && on.boundary.timer > 0.0 && on.boundary.wind.length() > 0.0,
        "{:?}",
        on.boundary
    );
    let off = run(true);
    assert!(
        !off.boundary.out_of_bounds && off.boundary.timer == 0.0 && off.boundary.wind == Vec3::ZERO,
        "{:?}",
        off.boundary
    );
}

#[test]
fn a_fresh_level_start_keeps_the_heli_interaction_switch() {
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    s.heli_interaction_allowed = false;
    let mut n = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    n.carry_game_state(&s);
    assert!(!n.heli_interaction_allowed);
}

#[test]
fn the_bodies_step_by_the_rider_s_restored_ticks() {
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    s.velocity = Vec3::Z * 0.4;
    let mut x = Session::default();
    x.event.on_trigger_race_start(&mut x.timer);
    let input = Input { tuck: 1.0, ..Input::default() };
    for _ in 0..200 {
        x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &RewindPad::default(), None);
    }
    let flare = crate::rigid::RigidBodyDef {
        offset: Vec3::new(-0.19, 0.0373, 0.0),
        axis: Vec3::X,
        half_height: 0.18,
        radius: 0.04,
        fat: 0.0,
        inv_mass: 1.0,
        inv_inertia: Vec3::new(1250.0, 89.2857, 89.2857),
        max_speed: 1e32,
        max_angular_speed: 100.0,
        linear_damping: 0.0,
        angular_damping: 0.0,
        material: [0.2, 0.2, 0.1],
    };
    let mut c = crate::controllers::Controllers::offline(&w.triggers);
    let mut body = crate::rigid::Body::new(flare, Vec3::new(0.0, 2000.0, 0.0), glam::Quat::IDENTITY);
    body.push(Vec3::X * 5.0, Vec3::ZERO);
    c.rigid.bodies.push(body);
    x.controllers = Some(c);
    let rewind = RewindPad { rewind_held: true, takeover: false, flip_accel: 1.0 };
    let (mut restored, mut entered) = (0, false);
    for _ in 0..40 {
        let v = x.controllers.as_ref().unwrap().rigid.bodies[0].motion.velocity.y;
        let live = crate::DT_TICKS * x.dilation;
        let e = x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &rewind, None);
        let stepped = (x.controllers.as_ref().unwrap().rigid.bodies[0].motion.velocity.y - v) / crate::rigid::GRAVITY.y;
        let ticks = stepped * crate::TICKS_PER_SECOND;
        assert!(
            (ticks - e.rewind.delta_ticks).abs() < 2e-3,
            "stepped {ticks} ticks, the rider's {}",
            e.rewind.delta_ticks
        );
        entered |= x.manager.state == RewindState::Enter;
        if (e.rewind.delta_ticks - live).abs() > 0.1 {
            restored += 1;
        }
    }
    assert!(entered, "the rewind entered");
    assert!(restored >= 8, "the enter phase restores the pre-rewind's ticks: {restored} executions differ");
}

#[test]
fn the_playback_restores_the_shown_snapshot_s_time_dilation() {
    use super::dilation::DilationState;
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    s.velocity = Vec3::Z * 0.4;
    let mut x = Session::default();
    x.event.on_trigger_race_start(&mut x.timer);
    let input = Input { tuck: 1.0, ..Input::default() };
    for _ in 0..200 {
        x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &RewindPad::default(), None);
    }
    let rewind = RewindPad { rewind_held: true, takeover: false, flip_accel: 1.0 };
    let (mut pre, mut played) = (Vec::new(), Vec::new());
    for _ in 0..40 {
        x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &rewind, None);
        let g = x.executed_dilation;
        if x.buffer.is_active() {
            played.push(g);
        } else if played.is_empty() && g.is_dilating() {
            pre.push(g.factor);
        }
    }
    assert!(pre.len() >= 5 && pre.windows(2).all(|p| p[1] < p[0]) && pre[0] < 1.0, "{pre:?}");
    let first_plain = played.iter().position(|g| !g.is_dilating()).expect("the playback reaches the press");
    let dilated: Vec<f32> = played[..first_plain].iter().map(|g| g.factor).collect();
    assert!(!dilated.is_empty() && dilated.iter().all(|f| pre.contains(f)), "{dilated:?} not of {pre:?}");
    assert!(dilated.windows(2).all(|p| p[1] >= p[0]), "back to front: {dilated:?}");
    assert!(played[..first_plain].iter().all(|g| g.op.state == DilationState::Rewind));
    assert!(played[first_plain..].iter().all(|g| !g.is_dilating() && g.factor == 1.0), "{played:?}");
}

#[test]
fn a_restart_builds_the_levels_objectives_anew() {
    use crate::objectives::{LevelObjectives, LoadWorld, Name};
    use ssx_lua::game::objectives::{Node, Wait};
    let script = br#"
BeginObjective("Banner")
	WAIT_ObjectiveMessage("Player1")
EndObjective()
"#;
    let batch = [crate::objectives::BatchScript::disc("t.lua", std::sync::Arc::from(&script[..]))];
    let mut o = LevelObjectives::load(&[], &batch, LoadWorld::default(), false, None, &[]);
    assert!(o.report.problems.is_empty(), "{:?}", o.report.problems);
    o.runner.flags.set(&Name::new("Kept"), true, false);
    o.runner.flags.set(&Name::new("Dropped"), true, true);
    let banner = |o: &LevelObjectives| match o.runner.waiting_at("Banner") {
        Some(Node::Wait(Wait::ObjectiveMessage(m))) => (m.shown, m.time),
        other => panic!("the banner's wait: {other:?}"),
    };
    if let Some(Node::Wait(Wait::ObjectiveMessage(m))) = o.runner.sets[1][0].nodes.get_mut(0) {
        (m.shown, m.time) = (true, 3.0);
    }
    assert_eq!(banner(&o), (true, 3.0));
    let mut s = Session { objectives: Some(o), ..Session::default() };
    let (w, mut old) = old_rider();
    s.reset(&mut old, &w);
    let o = s.objectives.as_ref().expect("objectives");
    assert_eq!(banner(o), (false, 0.0), "a new node");
    assert_eq!(o.runner.sets[1].len(), 1, "the batch's objective once");
    let flags = &o.runner.flags;
    assert!(flags.check(&Name::new("Kept")) && !flags.check(&Name::new("Dropped")));
}

#[test]
fn a_restart_readies_the_hud_message() {
    use tutorial::{HudMessage, Tutorial};
    let dt = 1.0 / 30.0;
    let mut s = Session { tutorial: Some(Tutorial::default()), ..Session::default() };
    let t = s.tutorial.as_mut().expect("tutorial");
    t.message.request(HudMessage::SHOWING, 5.0);
    t.update(dt);
    assert_eq!(t.message.current, HudMessage::SHOWING, "the tip shows");
    let (w, mut old) = old_rider();
    s.reset(&mut old, &w);
    let t = s.tutorial.as_mut().expect("tutorial");
    t.update(dt);
    assert_eq!(t.message.current, HudMessage::READY, "the restart's request taken");
    t.message.request(HudMessage::SHOWING, 0.0);
    for _ in 0..600 {
        t.update(dt);
    }
    assert_eq!(t.message.current, HudMessage::SHOWING, "held after 20 s");
}

#[test]
fn the_loop_step_takes_the_factor_unless_paused_without_reason_2() {
    assert_eq!(loop_step(true), LOOP_STEP_S);
    assert_eq!(loop_step(false), LOOP_STEP_S * LOOP_TIME_SCALE);
    assert_eq!(loop_step(false).to_bits(), loop_step(true).to_bits(), "the factor 1.0 moves nothing");
    let mut x = Session::default();
    assert_eq!(x.loop_step_s, LOOP_STEP_S);
    x.set_loop_step(false);
    assert_eq!(x.loop_step_s, loop_step(false));
}

#[test]
fn a_paused_frame_runs_the_hud_messages_seconds() {
    use tutorial::{HudMessage, Tutorial};
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let mut x = Session { tutorial: Some(Tutorial::default()), ..Session::default() };
    x.tutorial.as_mut().expect("tutorial").message.request(HudMessage::SHOWING, 4.0);
    x.pause_begin();
    x.paused_frame(&mut s, &w);
    assert_eq!(x.tutorial.as_ref().expect("tutorial").message.current, HudMessage::SHOWING, "taken in the pause");
    let current = |x: &Session| x.tutorial.as_ref().expect("tutorial").message.current;
    for _ in 0..117 {
        x.paused_frame(&mut s, &w);
    }
    assert_eq!(current(&x), HudMessage::SHOWING, "up for its seconds");
    for _ in 0..6 {
        x.paused_frame(&mut s, &w);
    }
    assert_eq!(current(&x), HudMessage::READY, "run out under the pause");
}

#[test]
fn the_playback_keeps_the_surface_analysis_running() {
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    s.velocity = Vec3::Z * 0.4;
    let mut x = Session::default();
    x.event.on_trigger_race_start(&mut x.timer);
    let input = Input { tuck: 1.0, ..Input::default() };
    for _ in 0..120 {
        x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &RewindPad::default(), None);
    }
    let left = s.grind.feature;
    let hold = RewindPad { rewind_held: true, takeover: false, flip_accel: 1.0 };
    let (mut played, mut moved) = (0, false);
    for _ in 0..60 {
        let mut expected = s.grind.feature;
        expected.prepare(&crate::rider::surface_analysis_inputs(&s, &w, crate::DT_TICKS * x.dilation));
        let before = s.grind.sa.clone();
        let e = x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &hold, None);
        if !e.rewind.physics {
            played += 1;
            assert_eq!(s.grind.feature, expected, "dispatched from the rider the last execution left");
            let same = matches!((&before, &s.grind.sa), (Some(a), Some(b)) if std::sync::Arc::ptr_eq(a, b));
            assert!(!same && s.grind.sa.is_some(), "the playback's data is published");
            moved |= s.grind.feature != left;
        }
    }
    assert!(played > 10 && moved, "{played} playback executions, the feature moved: {moved}");
}

const GOGGLES_SETS: &str = r#"
currentStateSet = CreateStateSet( "Snowboarder" )
currentState = currentStateSet:AddState( "Default" )
	currentTrack = SubStateTrack( "PulseGogglesOff" )
	currentState:AddUpdateTrack( currentTrack )
currentState = currentStateSet:AddState( "PulseGogglesOff" )
	currentTransition = currentState:AddTransition( "PulseGogglesOn" )
		currentCondition = GearItemCondition( GearItem_PulseGoggles )
		currentTransition:AddCondition( currentCondition )
		currentCondition = GlobalPostedEventCondition( RaceStarted )
		currentTransition:AddCondition( currentCondition )
		currentCondition = NOT(GlobalPostedEventCondition( CrossedFinishLine ))
		currentTransition:AddCondition( currentCondition )
		currentCondition = NOT(GlobalPostedEventCondition( RaceEnded ))
		currentTransition:AddCondition( currentCondition )
currentState = currentStateSet:AddState( "PulseGogglesOn" )
	currentTrack = PulseGogglesGearTrack( 1.0, 1.0, 0.4, 0.2, 0.35 )
	currentState:AddUpdateTrack( currentTrack )
	currentTransition = currentState:AddTransition( "PulseGogglesOff" )
		currentCondition = NOT(GearItemCondition( GearItem_PulseGoggles ))
		currentTransition:AddCondition( currentCondition )
	currentTransition = currentState:AddTransition( "PulseGogglesOff" )
		currentCondition = OR(GlobalPostedEventCondition( CrossedFinishLine ), GlobalPostedEventCondition( RaceEnded ))
		currentTransition:AddCondition( currentCondition )
"#;

#[test]
fn a_restart_turns_the_pulse_goggles_on_again_at_the_next_race_start() {
    use crate::objectives::{DropScripts, SCENE_SCRIPT, SCHEMAS_SCRIPT, STATE_SETS_SCRIPT};
    use std::sync::Arc;
    let mut w = world(plane(400.0, 0.3));
    w.survival.slots[7] = true;
    let mut d = DropScripts { list: vec!["o.lua".into()], ..Default::default() };
    d.sources.insert("o.lua".into(), Arc::from(&b"BeginObjective(\"X\") EndObjective()"[..]));
    d.sources.insert(STATE_SETS_SCRIPT.into(), Arc::from(GOGGLES_SETS.as_bytes()));
    let schema = "s = CreateWorldEntitySchema( \"Snowboarder\" )\ns:SetController( \"Snowboarder\" )";
    d.sources.insert(SCHEMAS_SCRIPT.into(), Arc::from(schema.as_bytes()));
    d.sources.insert(SCENE_SCRIPT.into(), Arc::from(&b"CreateWorldEntity( \"Snowboarder\", \"Player1\" )"[..]));
    w.survival.objectives = Some(Arc::new(d));
    let rider = || RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let mut s = rider();
    let mut x = Session::default();
    let run = |x: &mut Session, s: &mut RiderState| {
        for _ in 0..3 {
            x.execute(s, &w, &Input::default(), &TrickInput::default(), 0.0, &RewindPad::default(), None);
        }
        let c = x.controllers.as_ref().expect("controllers");
        let states = c.player_states();
        let on = states.iter().any(|n| n == "PulseGogglesOn");
        assert_eq!(on, c.fx.goggles.is_some(), "the track runs in the on state: {states:?}");
        on
    };
    fn events(x: &mut Session) -> &mut ssx_lua::game::events::PostedEvents {
        &mut x.objectives.as_mut().expect("objectives").runner.events
    }
    assert!(!run(&mut x, &mut s), "off before the race start");
    events(&mut x).on_race_started();
    assert!(run(&mut x, &mut s), "on at the race start");
    events(&mut x).on_crossed_finish_line();
    events(&mut x).on_race_ended();
    assert!(!run(&mut x, &mut s), "off at the finish");
    let mut old = std::mem::replace(&mut s, rider());
    x.reset(&mut old, &w);
    assert_eq!(events(&mut x).flags, [false; 3], "the restart cleared RaceEnded with the others");
    assert!(!run(&mut x, &mut s), "off in the restart's intro");
    events(&mut x).on_race_started();
    assert!(run(&mut x, &mut s), "on again at the restarted run's race start");
    let mut old = std::mem::replace(&mut s, rider());
    x.reset(&mut old, &w);
    let c = x.controllers.as_ref().expect("controllers");
    assert!(c.fx.goggles.is_none() && c.player_states().is_empty(), "the old controller exited, the new one not begun");
    assert!(!run(&mut x, &mut s), "off until the next race start");
    events(&mut x).on_race_started();
    assert!(run(&mut x, &mut s), "on at it");
}

#[test]
fn the_cameras_script_values_reach_the_camera_actor() {
    let script = "BeginObjective(\"Cam\")\n\tDO_SetGameStateValue(\"TheCamera\", INT_CameraType, \
                  CameraType_TutorialLocal)\n\tDO_SetGameStateValue(\"TheCamera\", FLT_CameraTutorialWorldPitch, -0.2)\
                  \n\tDO_SetGameStateValue(\"TheCamera\", VEC_CameraTutorialSwayOffsetScale, 0.5, 0.6, 0.7)\n\t\
                  DO_SetGameStateValue(\"TheCamera\", BLN_CameraTutorialFixedPanEnabled, true)\n\t\
                  DO_SetGameStateValue(\"TheCamera\", FLT_CameraDistanceTutorial, 3)\nEndObjective()";
    let (w, mut x, mut s) = ride_with_objectives(world(plane(400.0, 0.3)), script, 2);
    let c = &x.camera;
    assert_eq!((c.camera_type, c.camera_type_writes), (Some(6), 1));
    assert_eq!(c.tutorial.world_pitch, -0.2);
    assert_eq!(c.tutorial.sway_offset_scale, Vec3::new(0.5, 0.6, 0.7));
    assert!(c.tutorial.fixed_pan);
    assert_eq!(c.tutorial.distance, 3.0, "an integer written to a float value");
    let o = x.objectives.as_ref().expect("objectives");
    assert!(o.unapplied.iter().all(|u| !u.starts_with("TheCamera.")), "{:?}", o.unapplied);
    use ssx_lua::game::objectives::{GsValue, game_state_name};
    let id = 0x53;
    assert_eq!(game_state_name(id), "INT_CameraType");
    assert_eq!(o.overlay.get(&(crate::objectives::Name::new("TheCamera").hash, id)), Some(&GsValue::Int(6)));
    x.camera = camera::CameraActor::with_seed(9);
    let mut model = camera::RandomValue::seeded(9);
    for _ in 0..3 {
        x.interaction_toolkit(None, &mut s, 2.0);
        assert_eq!(x.camera.random_offset, model.vector3(-1.0, 1.0));
    }
    x.camera.camera_type_writes = 4;
    x.reset(&mut s, &w);
    let c = &x.camera;
    assert_eq!((c.camera_type, c.camera_type_writes), (None, 4));
    assert_eq!(c.tutorial, camera::TutorialValues::default());
}

const CROSSING: usize = 4;

fn crossing_ride<T>(script: &str, mut look: impl FnMut(&Session, &RiderState) -> T) -> Vec<T> {
    let mut w = world(plane(400.0, 0.3));
    let mut d = crate::objectives::DropScripts { list: vec!["t.lua".into()], ..Default::default() };
    d.sources.insert("t.lua".into(), std::sync::Arc::from(script.as_bytes()));
    w.survival.objectives = Some(std::sync::Arc::new(d));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let mut x = Session { tutorial: Some(tutorial::Tutorial::default()), ..Session::default() };
    let mut out = Vec::new();
    for k in 1..=CROSSING + 3 {
        x.begin_frame(&mut s, &w);
        let mut crossing = |_: &mut Session, st: &mut RiderState, _: f32| {
            if k == CROSSING {
                st.score.flight_distance = 16.0;
            }
        };
        x.simulate_with(&mut s, &w, Pads::default(), None, &mut crossing);
        out.push(look(&x, &s));
    }
    let o = x.objectives.as_ref().expect("objectives");
    assert!(o.report.problems.is_empty(), "{:?}", o.report.problems);
    out
}

fn after_crossing(actions: &str) -> String {
    format!(
        "BeginObjective(\"Crossing\")\n\tWAIT_GameStateValue(\"Player1\", FLT_ScoringFlightDistance, GreaterThan, \
         15)\n{actions}\nEndObjective()"
    )
}

#[test]
fn the_camera_pans_in_the_frame_after_the_crossing() {
    let script = after_crossing("\tDO_SetGameStateValue(\"TheCamera\", BLN_CameraTutorialFixedPanEnabled, true)");
    let pan = crossing_ride(&script, |x, _| x.camera.tutorial.fixed_pan);
    assert_eq!(pan.iter().position(|&p| p), Some(CROSSING), "{pan:?}");
}

#[test]
fn the_hud_message_after_the_crossing_shows_one_frame_later() {
    use tutorial::HudMessage;
    let script = after_crossing("\tDO_TutorialMessage(\"TXT_T\", \"TXT_B\", 4)");
    let shown =
        crossing_ride(&script, |x, _| x.tutorial.as_ref().is_some_and(|t| t.message.current == HudMessage::SHOWING));
    assert_eq!(shown.iter().position(|&p| p), Some(CROSSING + 1), "{shown:?}");
}

#[test]
fn the_audio_post_after_the_crossing_is_the_next_frames() {
    let script = after_crossing("\tDO_AudioPostEvent(\"Player1\", \"Play_Crossing\", \"\")");
    let posts = crossing_ride(&script, |x, _| x.audio_posts.len());
    assert_eq!(posts.iter().position(|&n| n > 0), Some(CROSSING), "{posts:?}");
    assert_eq!(posts[CROSSING], 1);
    assert_eq!(posts[CROSSING + 1], 0, "cleared at the next frame's head");
}

#[test]
fn the_popup_after_the_crossing_comes_with_the_next_frames_step() {
    let script = after_crossing("\tDO_TutorialPopup(\"TXT_POPUP\")");
    let seen = crossing_ride(&script, |x, s| {
        let popup =
            x.tutorial.as_ref().is_some_and(|t| t.events.contains(&tutorial::TutorialEvent::Popup("TXT_POPUP".into())));
        (popup, s.traj)
    });
    assert_eq!(seen.iter().position(|p| p.0), Some(CROSSING), "{seen:?}");
    assert!(seen[CROSSING].1 != seen[CROSSING - 1].1, "the popup's frame stepped the rider");
}

#[test]
fn the_screen_fade_after_the_crossing_starts_in_the_next_frame() {
    let script = after_crossing("\tDO_FadeOut(1, 0)");
    let level = crossing_ride(&script, |x, _| x.screen.level);
    assert_eq!(level.iter().position(|&l| l > 0.0), Some(CROSSING + 1), "{level:?}");
}

#[test]
fn a_volume_entered_in_a_step_is_paired_and_read_in_the_next_frame() {
    use crate::triggers::{IG_TRIGGER, TriggerEntity};
    const SCRIPT: &str = r#"
local s = CreateStateSet( "T" )
local st = s:AddState( "Wait" )
local tr = st:AddTransition( "In" )
tr:AddCondition( TriggerVolumeCondition( "", "Player1", "Touch" ) )
st = s:AddState( "In" )
st:AddUpdateTrack( PrecipitationTrack( 0.5 ) )
"#;
    let mut w = world(plane(400.0, 0.3));
    let (object, instance, centre) = (7, 9, Vec3::new(0.0, 0.0, 60.0));
    w.triggers.volumes.push(TriggerVolume {
        name: "box".into(),
        type_text: "trigger".into(),
        groups: IG_TRIGGER,
        interacts: crate::triggers::interaction_mask(IG_TRIGGER),
        shape: VolumeShape::Box { half_extents: Vec3::new(50.0, 200.0, 4.0) },
        centre,
        rotation: glam::Quat::IDENTITY,
        object,
        instance,
        placement: 0,
        scope: TriggerScope::Track,
    });
    let rotation = glam::Quat::IDENTITY;
    w.triggers.entities.push(TriggerEntity {
        object,
        instance,
        placement: 0,
        scope: TriggerScope::Track,
        position: centre,
        rotation,
    });
    w.triggers.scripts.insert(object, ("scripts\\t.lua".into(), std::sync::Arc::from(SCRIPT)));
    let mut d = crate::objectives::DropScripts { list: vec!["o.lua".into()], ..Default::default() };
    d.sources.insert("o.lua".into(), std::sync::Arc::from(&b"BeginObjective(\"X\") EndObjective()"[..]));
    w.survival.objectives = Some(std::sync::Arc::new(d));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let mut x = Session::default();
    let mut seen = Vec::new();
    for k in 1..=CROSSING + 2 {
        x.begin_frame(&mut s, &w);
        let mut enter = |_: &mut Session, st: &mut RiderState, _: f32| {
            if k == CROSSING {
                let off = centre - st.traj;
                (st.traj, st.position) = (st.traj + off, st.position + off);
            }
        };
        x.simulate_with(&mut s, &w, Pads::default(), None, &mut enter);
        let weather = x.controllers.as_ref().expect("controllers").weather.targets().0;
        seen.push((x.tracker.touching_name(&w.triggers, "box"), weather));
    }
    assert_eq!(seen.iter().position(|p| p.0), Some(CROSSING), "paired by the next head: {seen:?}");
    assert_eq!(seen.iter().position(|p| p.1 == 0.5), Some(CROSSING), "its controller in the same head: {seen:?}");
}

#[test]
fn the_ui_flags_reach_the_next_frames_head_before_its_step() {
    use crate::objectives::{Effect, UI_HUD_READY};
    let mut w = world(plane(400.0, 0.3));
    let src = b"BeginObjective(\"Msg\")\n\tWAIT_ObjectiveMessage(\"Player1\")\nEndObjective()";
    let mut d = crate::objectives::DropScripts { list: vec!["t.lua".into()], ..Default::default() };
    d.sources.insert("t.lua".into(), std::sync::Arc::from(&src[..]));
    w.survival.objectives = Some(std::sync::Arc::new(d));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let mut x = Session { tutorial: Some(tutorial::Tutorial::default()), ..Session::default() };
    x.event.setup.message = crate::objectives::DropMessage {
        title: Some("TXT_TITLE".into()),
        body: Some("TXT_BODY".into()),
        parameter: 0,
        kind: 1,
    };
    let shows = |x: &Session| {
        x.objectives
            .as_ref()
            .is_some_and(|o| o.effects.iter().any(|(_, e)| matches!(e, Effect::ObjectiveMessage { .. })))
    };
    x.set_ui_flag(UI_HUD_READY, false);
    for _ in 0..3 {
        x.begin_frame(&mut s, &w);
        assert!(!shows(&x));
        x.simulate(&mut s, &w, Pads::default(), None);
    }
    x.set_ui_flag(UI_HUD_READY, true);
    x.set_ui_flag(0x121, true);
    x.begin_frame(&mut s, &w);
    assert!(shows(&x), "the next frame's head, before its step");
}

#[test]
fn the_ghost_feed_takes_the_race_start_in_the_next_frames_head() {
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let mut x = Session::default();
    let e = x.execute(&mut s, &w, &Input::default(), &TrickInput::default(), 0.0, &RewindPad::default(), None);
    assert_eq!((e.race_start, x.last_race_start), (false, false));
    assert!(!x.ghost_manager.hud_list);
    x.last_race_start = true;
    x.begin_frame(&mut s, &w);
    assert!(x.ghost_manager.hud_list, "written by the head after the race start");
    let e = x.simulate(&mut s, &w, Pads::default(), None);
    assert_eq!(x.last_race_start, e.race_start, "the next head takes this execution's");
}

#[test]
fn one_head_per_frame_and_the_simulation_after_it() {
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let mut x = Session { tutorial: Some(tutorial::Tutorial::default()), ..Session::default() };
    x.tutorial.as_mut().expect("tutorial").message.request(tutorial::HudMessage::SHOWING, 1.0);
    let mut heads = x.tutorial.as_ref().expect("tutorial").message.clone();
    let message = |x: &Session| x.tutorial.as_ref().expect("tutorial").message.clone();
    x.simulate(&mut s, &w, Pads::default(), None);
    heads.update(LOOP_STEP_S);
    assert!(x.frame.is_none());
    assert_eq!(message(&x).current, tutorial::HudMessage::SHOWING);
    assert_eq!(message(&x), heads);
    for k in 0..40 {
        if k % 2 == 0 {
            x.begin_frame(&mut s, &w);
            x.simulate(&mut s, &w, Pads::default(), None);
        } else {
            x.execute(&mut s, &w, &Input::default(), &TrickInput::default(), 0.0, &RewindPad::default(), None);
        }
        heads.update(LOOP_STEP_S);
        assert_eq!(message(&x), heads, "after {} heads", k + 2);
    }
    assert_eq!(message(&x).current, tutorial::HudMessage::READY, "a 1 s message is gone within 41 heads");
}

#[test]
fn the_ghost_recorder_takes_the_played_snapshots_block() {
    use ssx_formats::ghost::{POSE_BLOCK_SIZE, PoseBlock, pack_half, pack_vector};
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    s.velocity = Vec3::Z * 0.4;
    let mut x = Session::default();
    x.event.on_trigger_race_start(&mut x.timer);
    let input = Input { tuck: 1.0, ..Input::default() };
    let pack = |s: &RiderState| {
        let mut b = PoseBlock::parse(&[0; POSE_BLOCK_SIZE]).expect("a pose block");
        b.trajectory_position = s.traj.to_array();
        b.velocity = pack_vector(s.velocity.to_array(), [2.0; 3]) | 0x4000_0000;
        b.speed = pack_half(2.0) | 0x8000;
        Ok::<_, ()>(b)
    };
    let mut blocks = std::collections::HashMap::new();
    let (mut backwards, mut forwards) = (0, 0);
    for i in 0..300 {
        let pad = RewindPad { rewind_held: (150..190).contains(&i), takeover: false, flip_accel: 0.0 };
        let e = x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &pad, None);
        let packed = pack(&s).expect("packed");
        x.hand_rider_block(&e, || pack(&s)).expect("packed");
        let node = x.recorder.node_block().expect("the node's block").clone();
        if let Some(slot) = e.recorded {
            assert_eq!((e.played, &node), (None, &packed), "execution {i}: the packed block");
            blocks.insert(slot, packed);
        } else if let Some(slot) = e.played {
            let shown = &blocks[&slot];
            assert_eq!(node.trajectory_position, shown.trajectory_position, "execution {i}: the shown snapshot's");
            if e.rewind.speed < 0.0 {
                backwards += 1;
                assert_eq!(node, crate::rewind::reversed_velocity(shown), "execution {i}: reversed");
                let (v, r) = (shown.velocity(), node.velocity());
                assert!(v.iter().zip(r).all(|(a, b)| (a + b).abs() <= 2.0 / 512.0), "{v:?} against {r:?}");
                assert!(node.grinding());
            } else {
                forwards += 1;
                assert_eq!(&node, shown, "execution {i}: as recorded");
            }
        }
    }
    assert!(backwards > 20 && forwards > 20, "{backwards} executions backwards, {forwards} forwards");
}

#[test]
fn the_rewind_switches_size_the_rings_at_the_rides_start() {
    use ssx_assets::career::switches::{RuleSwitches, RuleValue};
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let mut game = Session::default();
    game.apply_rewind_switches(&RuleSwitches::OFF, None).expect("the game's ring");
    assert_eq!((game.buffer.snapshots(), game.manager.held_speed, game.manager.live_rule), (450, 1.0, None));
    let sw = RuleSwitches { unlimited_rewinds: true, ..RuleSwitches::OFF }
        .with_rewind_history(60)
        .and_then(|s| s.with("rewinds.heldSpeed", RuleValue::Number(4.0)))
        .expect("values the switches take");
    let mut x = Session::default();
    x.apply_rewind_switches(&sw, None).expect("the memory of 1800 snapshots");
    assert_eq!((x.buffer.snapshots(), x.manager.held_speed), (1800, 4.0));
    assert_eq!(x.manager.live_rule, Some(LiveRewindRule::Unlimited));
    let ring = x.buffer.ring_bytes();
    let mut last = None;
    for _ in 0..900 {
        let e = x.execute(&mut s, &w, &Input::default(), &TrickInput::default(), 0.0, &RewindPad::default(), None);
        assert_eq!(e.snapshots, 1800);
        last = e.recorded.or(last);
    }
    assert!(x.buffer.len() > 450, "{} readable", x.buffer.len());
    assert!(last.is_some_and(|k| k >= 450), "{last:?}");
    let (w2, mut old) = old_rider();
    x.reset(&mut old, &w2);
    assert_eq!(
        (x.buffer.snapshots(), x.buffer.len(), x.buffer.ring_bytes(), x.manager.held_speed),
        (1800, 0, ring, 4.0)
    );
    assert!(crate::rewind::RewindBuffer::with_snapshots(usize::MAX).is_err());
    assert!(crate::rewind::RewindBuffer::with_snapshots(usize::MAX / 8).is_err());
}

#[test]
fn the_rings_reserved_before_the_ride_are_taken_once() {
    use ssx_assets::career::switches::RuleSwitches;
    let sw = RuleSwitches::OFF.with_rewind_history(600).expect("a history the switch takes");
    let rings = RewindRings::reserve(sw.rewind_snapshots()).expect("the memory of 18 000 snapshots");
    let at = rings.buffer.ring_at();
    let mut x = Session::default();
    x.apply_rewind_switches(&sw, Some(rings)).expect("taken, nothing reserved");
    assert_eq!((x.buffer.snapshots(), x.buffer.ring_at()), (18_000, at), "the reserved ring, not a new one");
    let other = RewindRings::reserve(1800).expect("the memory of 1800 snapshots");
    let (other_at, mut y) = (other.buffer.ring_at(), Session::default());
    y.apply_rewind_switches(&sw, Some(other)).expect("reserved here");
    assert_eq!(y.buffer.snapshots(), 18_000);
    assert_ne!(y.buffer.ring_at(), other_at);
}

const BONUS_ON_THE_RESULTS: &str = r#"BeginObjective("TrackBonus_T")
    WAIT_IsTrackBonusSet("TrackBonus_T", false)
    WAIT_IsStat("NumDistanceDescended_Track", TRACK, GreaterThan, 0)
    DO_AwardTrackBonus("TrackBonus_T", true)
EndObjective()"#;

#[derive(Debug, PartialEq)]
struct ResultsRide {
    results: usize,
    processed: usize,
    bonuses: Vec<String>,
    at_results: Vec<String>,
    result: crate::event::EventResult,
}

fn results_ride(pacing: usize, executions_first: usize, paused: usize) -> ResultsRide {
    let mut w = world(plane(400.0, 0.3));
    w.triggers.volumes.push(TriggerVolume {
        name: "end".into(),
        type_text: "gameflow".into(),
        groups: crate::triggers::IG_GAMEFLOW,
        interacts: crate::triggers::interaction_mask(crate::triggers::IG_GAMEFLOW),
        shape: VolumeShape::Box { half_extents: Vec3::new(50.0, 40.0, 5.0) },
        centre: Vec3::new(0.0, 0.0, 120.0),
        rotation: glam::Quat::IDENTITY,
        object: 0,
        instance: 0,
        placement: 0,
        scope: TriggerScope::Track,
    });
    let mut d = crate::objectives::DropScripts { list: vec!["t.lua".into()], ..Default::default() };
    d.sources.insert("t.lua".into(), std::sync::Arc::from(BONUS_ON_THE_RESULTS.as_bytes()));
    w.survival.objectives = Some(std::sync::Arc::new(d));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    s.velocity = Vec3::Z * 0.4;
    let mut x = Session::default();
    x.event.on_trigger_race_start(&mut x.timer);
    let input = Input { tuck: 1.0, ..Input::default() };
    let (mut results, mut processed, mut at_results, mut taken) = (None, None, Vec::new(), None);
    let mut frame = 0;
    while taken.is_none() {
        assert!(frame < 900, "the run reaches its results and their processing");
        for _ in 0..pacing {
            let after = results.map(|f| frame - f);
            let pause = after.is_some_and(|a| a > executions_first && a <= executions_first + paused);
            if pause {
                if after == Some(executions_first + 1) {
                    x.pause_begin();
                }
                x.paused_frame(&mut s, &w);
            } else {
                if after == Some(executions_first + paused + 1) && paused > 0 {
                    x.pause_end();
                }
                let e = x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &RewindPad::default(), None);
                if e.event.results {
                    assert!(results.is_none() && x.results_job.pending());
                    results = Some(frame);
                    at_results = x.stats.track_bonuses();
                }
            }
            if processed.is_none() && x.results_job.done() {
                processed = Some(frame);
            }
            frame += 1;
        }
        taken = x.results_job.take_processed();
    }
    let o = x.objectives.as_ref().expect("objectives");
    assert!(o.report.problems.is_empty(), "{:?}", o.report.problems);
    let result = x.event.result.clone().expect("the result");
    ResultsRide {
        results: results.expect("results"),
        processed: processed.expect("processed"),
        bonuses: taken.expect("taken").track_bonuses,
        at_results,
        result,
    }
}

#[test]
fn the_results_read_the_track_bonuses_two_passes_later_at_any_pacing() {
    let runs = [1, 2, 3, 4].map(|pacing| results_ride(pacing, 0, 0));
    for r in &runs {
        assert!(r.at_results.is_empty(), "the bonus is the next frame's objectives': {r:?}");
        assert_eq!(r.processed, r.results + 2, "{r:?}");
        assert_eq!(r.bonuses, ["TrackBonus_T"], "{r:?}");
        assert!(r.result.descent_mm > 0);
    }
    assert!(runs.windows(2).all(|p| p[0] == p[1]), "{runs:?}");
}

#[test]
fn paused_frames_after_the_results_complete_the_job_without_objectives() {
    let one = results_ride(1, 1, 3);
    assert_eq!((one.processed - one.results, one.bonuses.as_slice()), (2, &["TrackBonus_T".to_string()][..]));
    let both = results_ride(1, 0, 3);
    assert_eq!(both.processed - both.results, 2, "{both:?}");
    assert!(both.bonuses.is_empty(), "no objectives ran before the read: {both:?}");
    assert_eq!(both.result, one.result);
}

#[test]
fn a_restart_drops_the_runs_results_job() {
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let mut x = Session::default();
    x.results_job.queue();
    x.execute(&mut s, &w, &Input::default(), &TrickInput::default(), 0.0, &RewindPad::default(), None);
    assert!(x.results_job.pending());
    x.reset(&mut s, &w);
    assert!(!x.results_job.pending() && !x.results_job.done());
}

#[test]
fn a_global_event_ride_never_queues_the_results_job() {
    let mut w = world(plane(400.0, 0.3));
    w.triggers.volumes.push(TriggerVolume {
        name: "end".into(),
        type_text: "gameflow".into(),
        groups: crate::triggers::IG_GAMEFLOW,
        interacts: crate::triggers::interaction_mask(crate::triggers::IG_GAMEFLOW),
        shape: VolumeShape::Box { half_extents: Vec3::new(50.0, 40.0, 5.0) },
        centre: Vec3::new(0.0, 0.0, 120.0),
        rotation: glam::Quat::IDENTITY,
        object: 0,
        instance: 0,
        placement: 0,
        scope: TriggerScope::Track,
    });
    let spawn = || {
        let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
        s.velocity = Vec3::Z * 0.4;
        s
    };
    let mut x = Session { results_object: false, ..Session::default() };
    let input = Input { tuck: 1.0, ..Input::default() };
    let mut s = spawn();
    for run in 0..2 {
        x.event.on_trigger_race_start(&mut x.timer);
        let mut results = None;
        for frame in 0..900 {
            let e = x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &RewindPad::default(), None);
            if e.event.results {
                results = Some(frame);
                break;
            }
        }
        assert!(results.is_some(), "run {run} reaches its results");
        for _ in 0..4 {
            x.execute(&mut s, &w, &input, &TrickInput::default(), 0.0, &RewindPad::default(), None);
            assert!(!x.results_job.pending() && !x.results_job.done(), "run {run}: no results object");
        }
        assert!(x.results_job.take_processed().is_none(), "run {run}: nothing processed");
        x.reset(&mut s, &w);
        assert!(!x.results_object, "a restart is the same level");
        s = spawn();
    }
}

#[test]
fn the_race_interface_keeps_the_loop_count_of_the_last_loop_restart() {
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let mut x = Session::default();
    x.event.setup.event_type = Some(crate::event::EventType::SurviveToDeath);
    x.score_manager_race_start();
    assert_eq!((x.event.loops, x.racer_loops), (0, 0), "the level's start is no loop restart");
    x.event.state = crate::event::EventState::LoopRestart;
    x.event.loops = 1;
    assert_eq!((x.event.loops, x.racer_loops), (1, 0), "one behind until the restart");
    x.score_manager_race_start();
    assert_eq!(x.event.state, crate::event::EventState::Running);
    assert_eq!((x.event.loops, x.racer_loops), (1, 1), "the restart hands the count over");
    x.event.state = crate::event::EventState::LoopRestart;
    x.event.loops = 2;
    x.score_manager_race_start();
    assert_eq!(x.racer_loops, 2);
    x.event.loops = 5;
    x.score_manager_race_start();
    assert_eq!(x.racer_loops, 2);
    x.reset(&mut s, &w);
    assert_eq!(x.racer_loops, 0, "a restart's new player actor: a new interface");
}

#[test]
fn the_heat_s_hold_zeroes_the_pads_and_its_release_pushes_the_stick_forward() {
    let w = world(plane(400.0, 0.3));
    let mut x = Session::default();
    let pads = Pads { input: Input { steer: 0.5, brake: 0.25, ..Input::default() }, r2: 0.75, ..Pads::default() };
    let taken = x.stepped_pads(pads);
    assert_eq!((taken.input.steer, taken.input.brake, taken.r2), (0.5, 0.25, 0.75));
    assert!(!x.pads_replaced());
    x.hold_for_heat();
    let held = x.stepped_pads(pads);
    assert_eq!((held.input.steer, held.input.brake, held.input.tuck, held.r2), (0.0, 0.0, 0.0, 0.0));
    assert!(x.pads_replaced());
    x.release_heat_hold();
    let go = x.stepped_pads(pads);
    assert_eq!((go.input.steer, go.input.tuck, go.r2), (0.0, 1.0, 0.0));
    assert!(x.pads_replaced());
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    x.reset(&mut s, &w);
    assert!(!x.pads_replaced());
    assert_eq!(x.stepped_pads(pads).input.steer, 0.5);
}
