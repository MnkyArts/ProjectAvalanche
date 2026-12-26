use super::super::spawner::{
    FLAG_FED, FLAG_GMPY_HELD, FLAG_STREAMED, NOTIFIED_KIND, NOTIFIED_PRIORITY, NOTIFIED_RACER_TYPE, NetRecord, Row,
};
use super::*;
use ssx_assets::ghosts::GhostPose;
use ssx_assets::ghosts::playback::PoseEntry;

const A: u32 = 0xA1;
const B: u32 = 0xB2;
const C: u32 = 0xC3;

fn pose_at(at: [f32; 3], in_air: bool) -> GhostPose {
    GhostPose {
        trajectory_rotation: [0.0, 0.0, 0.0, 1.0],
        trajectory_position: at,
        rotations: [[0.0, 0.0, 0.0, 1.0]; 29],
        translations: [[0.0; 3]; 12],
        flags: if in_air { ssx_formats::ghost::FLAG_IN_AIR } else { 0 },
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

fn record(key: u32, character: u32) -> NetRecord {
    NetRecord {
        key,
        sender: 0x100 + key,
        flags: FLAG_STREAMED | FLAG_FED | FLAG_GMPY_HELD,
        priority: NOTIFIED_PRIORITY,
        racer_type: NOTIFIED_RACER_TYPE,
        kind: NOTIFIED_KIND,
        character,
        position: Vec3::new(0.0, 0.0, 30.0),
        mask: 1,
    }
}

fn spawner(records: Vec<NetRecord>) -> Spawner {
    let objects: std::collections::BTreeMap<u32, u32> =
        [(A, 0x1000_00A1), (B, 0x1000_00B2), (C, 0x1000_00C3)].into_iter().collect();
    let mut sp = Spawner::new();
    sp.game_objects = objects.clone();
    let row = |c: u32| Row { style: objects[&c], style_flag: 1, unk_08: 0, character: c };
    sp.install_rows(&[Row::ghost(), row(A), row(B), row(C)]);
    sp.copy_rows();
    sp.spawn_entities();
    sp.records = records;
    sp
}

fn feed(sp: &mut Spawner, key: u32, y: f32, in_air: bool) {
    for t in [0.0, 1.0] {
        assert!(sp.push_pose(key, PoseEntry { time: t, pose: pose_at([0.0, y, 30.0], in_air) }));
    }
    sp.set_ring_times();
}

#[test]
fn the_group_appends_the_binds_and_swap_removes_a_release() {
    let mut sp = spawner(vec![record(1, A), record(2, B), record(3, C), record(4, A)]);
    for key in 1..=3 {
        assert!(sp.bind_record(key));
    }
    let e = |sp: &Spawner, key| sp.entry_of(Holder::Record(key)).expect("bound");
    let (e1, e2, e3) = (e(&sp, 1), e(&sp, 2), e(&sp, 3));
    assert_eq!(sp.group(), &[e1, e2, e3]);
    sp.release_record(1);
    assert_eq!(sp.group(), &[e3, e2], "the last into the released one's place");
    assert!(sp.bind_record(4));
    assert_eq!(sp.group(), &[e3, e2, e(&sp, 4)]);
    sp.release_all();
    assert!(sp.group().is_empty());
}

#[test]
fn the_presence_is_the_records_fed_flag_and_outlives_the_release() {
    let mut sp = spawner(vec![record(1, A)]);
    assert!(sp.bind_record(1));
    let entry = sp.entry_of(Holder::Record(1)).expect("bound");
    assert!(!sp.present(entry), "nothing written before the first pass");
    sp.record_presence();
    assert!(sp.present(entry));
    sp.records[0].flags &= !FLAG_FED;
    sp.record_presence();
    assert!(!sp.present(entry));
    sp.records[0].flags |= FLAG_FED;
    sp.record_presence();
    sp.release_record(1);
    sp.records[0].flags &= !FLAG_FED;
    sp.record_presence();
    assert!(sp.present(entry), "no holder: the entity keeps its last presence");
}

#[test]
fn a_notified_players_entity_is_a_rival_only_in_a_head_to_head_event() {
    assert_eq!([0, 1, 2, 3].map(record_identity_kind), [2, 1, 3, 2]);
    assert!(is_rival_kind(1, false) && is_rival_kind(2, false) && !is_rival_kind(3, false));
    assert!(is_rival_kind(3, true) && !is_rival_kind(0, true) && !is_rival_kind(4, true));
    let mut sp = spawner(vec![record(1, A), record(2, B)]);
    assert!(sp.bind_record(2) && sp.bind_record(1));
    let group = sp.group().to_vec();
    let mut race = BotRace { spawner: Some(sp), ..BotRace::default() };
    race.collect_streamed_rivals(false);
    assert!(race.streamed_rivals.entries.is_empty(), "the disc's and 1.02's test");
    race.collect_streamed_rivals(true);
    assert_eq!(race.streamed_rivals.entries, group, "the group's order, record 2 first");
    if let Some(sp) = race.spawner.as_mut() {
        sp.release_record(2);
    }
    race.collect_streamed_rivals(true);
    assert_eq!(race.streamed_rivals.entries.len(), 1);
    let mut none = BotRace::default();
    none.collect_streamed_rivals(true);
    assert!(none.streamed_rivals.entries.is_empty());
}

#[test]
fn a_streamed_rivals_inputs_follow_its_entitys_pose() {
    let mut sp = spawner(vec![record(1, A), record(2, B)]);
    assert!(sp.bind_record(1) && sp.bind_record(2));
    feed(&mut sp, 1, 40.0, true);
    feed(&mut sp, 2, -5.0, false);
    let mut race = BotRace { spawner: Some(sp), ..BotRace::default() };
    race.track_pooled_entities();
    race.collect_streamed_rivals(true);
    let slots: Vec<(usize, usize)> = race.streamed_rival_slots().collect();
    assert_eq!(slots.iter().map(|&(k, _)| k).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(race.first_free_racer_slot(), 0);
    let near_end = |p: Vec3| p.y < 0.0;
    let a = race.streamed_rivals.input(slots[0].1, near_end);
    assert_eq!(
        a,
        crate::event::RacerInput {
            y: Some(40.0),
            touching_end: false,
            points: 0.0,
            trigger_wipeout: false,
            in_air: true
        }
    );
    let b = race.streamed_rivals.input(slots[1].1, near_end);
    assert_eq!((b.y, b.touching_end, b.in_air), (Some(-5.0), true, false));
    if let Some(sp) = race.spawner.as_mut() {
        sp.release_record(1);
    }
    race.track_pooled_entities();
    assert_eq!(race.streamed_rivals.input(slots[0].1, near_end).y, Some(40.0));
    if let Some(sp) = race.spawner.as_mut() {
        sp.clear_ring(2);
        for t in [2.0, 3.0] {
            assert!(sp.push_pose(2, PoseEntry { time: t, pose: pose_at([0.0, f32::NAN, 30.0], false) }));
        }
    }
    race.track_pooled_entities();
    assert_eq!(race.streamed_rivals.input(slots[1].1, near_end).y, Some(-5.0));
    assert_eq!(race.streamed_rivals.input(3, near_end).y, None);
}

#[test]
fn the_score_manager_collects_in_state_0_and_keeps_the_vector_in_the_race() {
    use crate::event::{Course, EventManager, EventSetup, EventState, EventType};
    use crate::rewind::RewindPad;
    use crate::rider::{Input, RiderState, TrickInput};
    use crate::session::Session;
    use crate::testutil::{plane, world};
    let w = world(plane(400.0, 0.3));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let setup = EventSetup {
        event_type: Some(EventType::RaceGhosts),
        course: Some(Course { start_y: 100.0, end_y: -100.0 }),
        start_y: 100.0,
        global_event: true,
        head_to_head: true,
        ..EventSetup::default()
    };
    let mut sp = spawner(vec![record(1, A), record(2, B), record(3, C)]);
    assert!(sp.bind_record(2) && sp.bind_record(1));
    feed(&mut sp, 1, 60.0, false);
    feed(&mut sp, 2, 20.0, false);
    let mut x = Session {
        event: EventManager::new(setup),
        bots: Some(BotRace { spawner: Some(sp), ..BotRace::default() }),
        ..Session::default()
    };
    let step = |x: &mut Session, s: &mut RiderState| {
        x.execute(s, &w, &Input::default(), &TrickInput::default(), 0.0, &RewindPad::default(), None);
    };
    let rivals = |x: &Session| x.bots.as_ref().map(|b| b.streamed_rivals.entries.clone()).unwrap_or_default();
    step(&mut x, &mut s);
    assert_eq!(x.event.state, EventState::Idle);
    let collected = rivals(&x);
    assert_eq!(collected.len(), 2);
    assert_eq!(x.event.racers.len(), 2, "a race interface per rival");
    if let Some(sp) = x.bots.as_mut().and_then(|b| b.spawner.as_mut()) {
        assert!(sp.bind_record(3));
        feed(sp, 3, 90.0, false);
    }
    step(&mut x, &mut s);
    assert_eq!(rivals(&x).len(), 3);
    x.event.on_trigger_race_start(&mut x.timer);
    if let Some(sp) = x.bots.as_mut().and_then(|b| b.spawner.as_mut()) {
        sp.release_record(3);
    }
    for _ in 0..3 {
        step(&mut x, &mut s);
    }
    assert_eq!(x.event.state, EventState::Running);
    assert_eq!(rivals(&x).len(), 3, "frozen from state 1");
    let c = Course { start_y: 100.0, end_y: -100.0 };
    let progress: Vec<f32> = x.event.racers.iter().map(|r| r.progress).collect();
    assert_eq!(progress, [c.progress(20.0), c.progress(60.0), c.progress(90.0)], "record 2's entity first");
    assert!(x.event.racers.iter().all(|r| r.points == 0.0 && r.finish_ms.is_none()));
    assert!(x.event.split >= 1, "the player passed a split from index 1");
    assert_eq!(x.event.split_gap, 0.0, "0x824CB7C0 leaves in game mode 3: the reset's 0 stands");
}
