use super::*;

const A: u32 = 0xA1;
const B: u32 = 0xB2;
const C: u32 = 0xC3;
fn objects() -> std::collections::BTreeMap<u32, u32> {
    [(A, 0x1000_00A1), (B, 0x1000_00B2), (C, 0x1000_00C3)].into_iter().collect()
}

fn pose_at(at: [f32; 3]) -> GhostPose {
    GhostPose {
        trajectory_rotation: [0.0, 0.0, 0.0, 1.0],
        trajectory_position: at,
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

fn view() -> RacersView {
    RacersView::of_camera(Vec3::ZERO, Vec3::Z, Vec3::Y, 16.0 / 9.0)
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

fn roster_spawner(records: Vec<NetRecord>) -> Spawner {
    let mut sp = Spawner::new();
    sp.game_objects = objects();
    let o = objects();
    let row = |c: u32| Row { style: o[&c], style_flag: 1, unk_08: 0, character: c };
    sp.install_rows(&[Row::ghost(), row(A), row(B), row(C)]);
    sp.copy_rows();
    sp.spawn_entities();
    sp.records = records;
    sp.view = Some(view());
    sp
}

#[test]
fn a_new_spawner_has_four_free_entries_of_no_style() {
    let sp = Spawner::new();
    assert_eq!(sp.free(), &[0, 1, 2, 3]);
    assert!(sp.entries.iter().all(|e| e.style == 0x811C_9DC5 && e.entity.is_none()));
    assert_eq!(sp.entries[2].name, "ghost2");
    assert_eq!(ghost_gameobject(), ssx_formats::attrib::fnv1(b"ghost_gameobject"));
}

#[test]
fn the_rows_go_into_the_entries_in_the_pools_order() {
    let sp = roster_spawner(Vec::new());
    assert_eq!(sp.rows.len(), 4);
    assert_eq!(sp.entries[0].style, ghost_gameobject());
    assert_eq!(sp.entries[0].entity, Some(Template::Ghost));
    assert_eq!((sp.entries[1].style, sp.entries[1].character), (objects()[&A], A));
    assert_eq!(sp.entries[3].entity, Some(Template::Bot { character: C }));
    let mut short = Spawner::new();
    short.install_rows(&[Row { style: 7, style_flag: 1, unk_08: 0, character: A }]);
    short.copy_rows();
    assert_eq!(short.rows.len(), 4, "filled with the hologram's row");
    assert_eq!(
        short.entries.iter().map(|e| e.style).collect::<Vec<_>>(),
        [7, ghost_gameobject(), ghost_gameobject(), ghost_gameobject()]
    );
}

#[test]
fn the_copy_with_bound_entries_writes_the_storage_past_the_end() {
    let mut sp = roster_spawner(vec![record(1, A), record(2, B)]);
    assert!(sp.bind_record(1) && sp.bind_record(2));
    assert_eq!(sp.free(), &[0, 3]);
    let row = |s: u32| Row { style: s, style_flag: 1, unk_08: 0, character: 0 };
    sp.install_rows(&[row(10), row(11), row(12), row(13)]);
    sp.copy_rows();
    assert_eq!(sp.entries[0].style, 10);
    assert_eq!(sp.entries[3].style, 13, "slots 1…3 name entry 3: rows 11, 12, 13 in turn");
    assert_eq!(sp.entries[1].style, objects()[&A], "a bound entry is not in the storage");
}

#[test]
fn a_streamed_player_never_takes_the_holograms_entry() {
    let mut sp = roster_spawner(vec![record(1, 0xEE)]);
    assert!(sp.bind_record(1));
    assert_eq!(sp.entry_of(Holder::Record(1)), Some(1), "loop 2: the first non-hologram entry");
    let mut ghosts = Spawner::new();
    ghosts.game_objects = objects();
    ghosts.copy_rows();
    ghosts.spawn_entities();
    ghosts.records = vec![record(1, A)];
    assert!(!ghosts.bind_record(1));
    let mut sp = roster_spawner(vec![record(1, C)]);
    assert!(sp.bind_record(1));
    assert_eq!(sp.entry_of(Holder::Record(1)), Some(3));
    assert_eq!(sp.free(), &[0, 1, 2]);
    assert_eq!(sp.records[0].flags & (FLAG_BOUND | FLAG_CANDIDATE), FLAG_BOUND);
    assert_eq!(sp.take_effects(), [Effect::Bound { key: 1, entry: 3 }]);
}

#[test]
fn no_bind_before_the_entities_are_made() {
    let mut sp = Spawner::new();
    sp.game_objects = objects();
    sp.records = vec![record(1, A)];
    assert!(!sp.bind_record(1));
    assert_eq!(sp.free().len(), 4);
    sp.spawn_entities();
    assert!(sp.bind_record(1), "the entries' styles are \"\"'s, not the hologram's");
}

#[test]
fn the_choice_binds_one_per_pass_in_priority_then_record_order() {
    let mut sp = roster_spawner(vec![record(3, A), record(5, B), record(9, C)]);
    let racer = [RacerCandidate { index: 0, slot: 0x4000_0001, racer_type: 0, character: 0 }];
    assert_eq!(sp.choose(&racer), vec![0], "the racer first");
    assert_eq!(sp.entry_of(Holder::Racer(0x4000_0001)), Some(0), "a type-0 racer takes the hologram's entry (loop 1)");
    assert!(sp.records.iter().all(|r| r.flags & FLAG_CANDIDATE != 0 && r.flags & FLAG_IN_VIEW != 0));
    for (pass, key) in [(2, 3u32), (3, 5), (4, 9)] {
        assert!(sp.choose(&[]).is_empty());
        assert!(sp.entry_of(Holder::Record(key)).is_some(), "pass {pass}: record {key}");
    }
    assert_eq!(sp.bound().count(), 4);
    assert!(sp.free().is_empty());
    let keys: Vec<Holder> = sp.bound().map(|(h, _)| h).collect();
    let racer = Holder::Racer(0x4000_0001);
    assert_eq!(keys, [Holder::Record(3), Holder::Record(5), Holder::Record(9), racer], "the map's order");
}

#[test]
fn a_player_out_of_view_is_not_chosen() {
    let mut far = record(1, A);
    far.position = Vec3::new(0.0, 0.0, -30.0);
    let mut sp = roster_spawner(vec![far]);
    assert!(sp.choose(&[]).is_empty());
    assert_eq!(sp.records[0].flags & (FLAG_IN_VIEW | FLAG_CANDIDATE | FLAG_BOUND), 0);
}

#[test]
fn a_bound_player_stays_until_the_release_of_all() {
    let mut sp = roster_spawner(vec![record(2, A), record(4, B)]);
    let pose = pose_at([0.0, 0.0, 30.0]);
    for pass in 1..=400 {
        sp.fade_records(super::super::FADE_STEP_S);
        sp.choose(&[]);
        for key in [2, 4] {
            sp.push_pose(key, PoseEntry { time: pass as f32 / 60.0, pose });
        }
        sp.clock = pass as f32 / 60.0;
        sp.set_ring_times();
    }
    assert_eq!(sp.bound().count(), 2);
    let e = &sp.entries[sp.entry_of(Holder::Record(2)).unwrap()];
    assert_eq!(e.fade.fade, 1.0);
    assert!(e.pose().is_some());
    sp.release_all();
    assert_eq!(sp.bound().count(), 0);
    assert_eq!(sp.free(), &[0, 3, 1, 2], "the free ones, then 2's entry, then 4's");
    assert!(sp.records.iter().all(|r| r.flags & FLAG_BOUND == 0));
}

#[test]
fn a_player_without_samples_fades_out_and_is_released() {
    let mut sp = roster_spawner(vec![record(2, A)]);
    assert!(sp.bind_record(2));
    for _ in 0..200 {
        sp.fade_records(super::super::FADE_STEP_S);
    }
    assert_eq!(sp.entries[1].fade.fade, 1.0);
    sp.records[0].flags &= !FLAG_GMPY_HELD;
    let mut passes = 0;
    while sp.entry_of(Holder::Record(2)).is_some() && passes < 500 {
        sp.fade_records(super::super::FADE_STEP_S);
        passes += 1;
    }
    assert_eq!(passes, 46, "1.5 s of fading at 30 steps a second");
    assert_eq!(sp.free(), &[0, 2, 3, 1]);
}

#[test]
fn a_full_map_evicts_a_player_off_screen() {
    let o = objects();
    let mut sp = Spawner::new();
    sp.game_objects = o.clone();
    let row = |c: u32| Row { style: o[&c], style_flag: 1, unk_08: 0, character: c };
    sp.install_rows(&[row(A), row(B), row(C), row(A)]);
    sp.copy_rows();
    sp.spawn_entities();
    sp.records = (1..=5).map(|k| record(k, A)).collect();
    sp.view = Some(view());
    for _ in 1..=4 {
        sp.choose(&[]);
    }
    assert_eq!(sp.bound().count(), 4);
    assert_eq!(sp.records[4].flags & FLAG_BOUND, 0);
    for _ in 0..150 {
        sp.fade_records(super::super::FADE_STEP_S);
    }
    assert!(sp.entries.iter().all(|e| e.off_screen_s > EVICT_OFF_SCREEN_S && e.fade.updates > EVICT_AFTER));
    assert!(sp.choose(&[]).is_empty());
    assert!(sp.entry_of(Holder::Record(5)).is_some(), "the fifth bound");
    assert!(sp.entry_of(Holder::Record(4)).is_none(), "the last marked (the map's last record) evicted");
    assert_eq!(sp.records[3].flags & (FLAG_BOUND | FLAG_EVICTING), 0);
}

#[test]
fn the_masks_keep_eight_near_players_streamed() {
    let near = |k: u32| NetRecord { position: Vec3::new(0.0, 0.0, 50.0), ..record(k, A) };
    let mut sp = roster_spawner((1..=9).map(near).collect());
    sp.session = true;
    sp.update_masks();
    let threes = sp.records.iter().filter(|r| r.mask == 3).count();
    assert_eq!(threes, STREAMED_POSES);
    assert_eq!(sp.records[8].mask, 1, "the ninth by the stable order waits");
    let effects = sp.take_effects();
    let Some(Effect::Streams(pairs)) = effects.last() else { panic!("{effects:?}") };
    assert_eq!(pairs.len(), 8);
    assert_eq!(pairs[0], (0x101, 3));
    sp.records[0].position = Vec3::new(0.0, 0.0, 120.0);
    sp.records[8].priority = 2;
    sp.update_masks();
    assert_eq!((sp.records[0].mask, sp.records[8].mask), (1, 3));
    let effects = sp.take_effects();
    assert!(effects.contains(&Effect::ResetGmpy { key: 1 }));
    assert_eq!(sp.records[0].flags & (FLAG_FED | FLAG_GMPY_HELD), 0);
    sp.records[1].position = Vec3::new(0.0, 0.0, 180.0);
    sp.update_masks();
    assert_eq!(sp.records[1].mask, 1);
}

#[test]
fn a_far_player_is_dropped_outside_a_heat() {
    let mut far = record(7, A);
    far.position = Vec3::new(0.0, 0.0, 230.0);
    let mut sp = roster_spawner(vec![far, record(8, B)]);
    sp.far_drop();
    assert_eq!(sp.take_effects(), [Effect::Silent { key: 7 }]);
    sp.head_to_head = true;
    sp.far_drop();
    assert!(sp.take_effects().is_empty());
}

#[test]
fn a_racer_holds_and_gives_back_its_entry() {
    let mut sp = roster_spawner(Vec::new());
    assert!(sp.bind_racer(0x4000_0002, 1, B));
    assert_eq!(sp.entry_of(Holder::Racer(0x4000_0002)), Some(2));
    sp.release_racer(0x4000_0002);
    assert_eq!(sp.free(), &[0, 1, 3, 2]);
    assert!(!sp.push_pose(1, PoseEntry { time: 1.0, pose: pose_at([0.0; 3]) }));
}

#[test]
fn the_teardown_releases_everything_and_destroys_the_entities_by_their_styles() {
    let mut sp = roster_spawner(vec![record(2, A)]);
    assert!(sp.bind_record(2));
    for pass in 0..3 {
        assert!(sp.push_pose(2, PoseEntry { time: pass as f32, pose: pose_at([pass as f32; 3]) }));
    }
    assert!(sp.bind_racer(0x4000_0001, 1, B));
    let styles: Vec<(u32, u32)> = sp.entries.iter().map(|e| (e.style, e.character)).collect();
    let templates: Vec<Option<Template>> = sp.entries.iter().map(|e| e.entity).collect();
    assert!(sp.entries.iter().all(|e| e.entity_serial == 1));
    sp.teardown();
    assert_eq!(sp.bound().count(), 0);
    assert!(sp.records.iter().all(|r| r.flags & FLAG_BOUND == 0));
    assert!(
        sp.entries.iter().all(|e| e.entity.is_none() && (e.fade.fade, e.fade.target, e.fade.rate) == (0.0, 0.0, 0.0))
    );
    assert!(sp.entries.iter().all(|e| e.ring.is_empty() && e.pose().is_none()), "the rings went with the entities");
    assert_eq!(sp.entries.iter().map(|e| (e.style, e.character)).collect::<Vec<_>>(), styles);
    assert!(!sp.bind_record(2), "no bind before the entities are made again");
    sp.spawn_entities();
    assert_eq!(sp.entries.iter().map(|e| e.entity).collect::<Vec<_>>(), templates);
    assert!(sp.entries.iter().all(|e| e.entity_serial == 2), "each a new entity");
    sp.spawn_entities();
    assert!(sp.entries.iter().all(|e| e.entity_serial == 2), "an entry with an entity keeps it");
}

#[test]
fn a_global_event_rides_racers_bind_at_their_slots_and_again_after_a_restart() {
    use super::super::{Bot, BotRace, BotRequest, own_ghost_request};
    let replay = || ssx_assets::ghosts::GhostReplay {
        id: 1,
        header: ssx_formats::ghost::UserHeader { gamertag: "R".into(), gear_flags: 0, score: 0, build: 0 },
        posi: ssx_assets::ghosts::Track { times: vec![0.0], samples: vec![[0.0; 3]] },
        gmpy: ssx_assets::ghosts::Track { times: vec![0.0], samples: vec![pose_at([0.0; 3])] },
        scor: ssx_assets::ghosts::Track { times: vec![0.0], samples: vec![0.0] },
    };
    let bot = |racer_type: u32, character: u32| {
        Bot::new(BotRequest { racer_type, character, ..own_ghost_request(0) }, None, replay(), None, None)
    };
    let held = |race: &BotRace, k: u32| race.spawner.as_ref().and_then(|sp| sp.entry_of(Holder::Racer(k)));
    let o = objects();
    let row = |c: u32| Row { style: o[&c], style_flag: 1, unk_08: 0, character: c };

    let mut race = BotRace { bots: vec![bot(1, A), bot(1, C)], ..BotRace::default() };
    race.attach_spawner(objects());
    let sp = race.spawner.as_mut().expect("spawner");
    sp.install_rows(&[Row::ghost(), row(A), row(B), row(C)]);
    sp.copy_rows();
    race.slot_made(0);
    race.slot_made(1);
    assert_eq!((held(&race, 0x4000_0001), held(&race, 0x4000_0002)), (Some(1), Some(3)));
    race.reset();
    assert_eq!(race.slots_made, 2);
    assert_eq!((held(&race, 0x4000_0001), held(&race, 0x4000_0002)), (Some(1), Some(3)));
    assert!(race.bots.iter().all(|b| b.entry.is_some()));

    let mut late = BotRace { bots: vec![bot(1, A), bot(1, C)], ..BotRace::default() };
    late.slot_made(0);
    late.slot_made(1);
    late.attach_spawner(objects());
    assert_eq!((held(&late, 0x4000_0001), held(&late, 0x4000_0002)), (Some(0), Some(1)));
}
