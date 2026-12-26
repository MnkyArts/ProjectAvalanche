use super::*;

fn f(s: &StatsStore, n: &str, sc: usize) -> f32 {
    match s.value(n, sc) {
        Some(StatValue::Float(x)) => x,
        v => panic!("{n}: {v:?}"),
    }
}

#[test]
fn the_tracker_keeps_the_longest_streak_and_counts_edges() {
    let mut s = StatsStore::default();
    s.level_start(&[false; 15], Some(6));
    let dt = 0.1;
    let fast = PlayerStats { speed: 30.0, boosting: true, ..Default::default() };
    let slow = PlayerStats { speed: 20.0, ..Default::default() };
    for _ in 0..5 {
        s.update(dt, 0, false, Some(6), &fast);
    }
    s.update(dt, 0, false, Some(6), &slow);
    for _ in 0..3 {
        s.update(dt, 1000, false, Some(6), &fast);
    }
    assert!((f(&s, "TimeExceedingTargetSpeed1", TRACK) - 0.5).abs() < 1e-5);
    assert!((f(&s, "MaxSpeed_Track", TRACK) - 30.0).abs() < 1e-6);
    assert_eq!(s.value("NumTimesUsedBoost_Track", TRACK), Some(StatValue::Int(2)));
    assert_eq!(s.value("NumTimesCompetedRace_Track", TRACK), Some(StatValue::Int(1)));
    assert!((f(&s, "Time_Track", TRACK) - 1.0).abs() < 1e-6);
    s.update(dt, 1100, true, Some(6), &fast);
    s.update(dt, 1200, true, Some(6), &fast);
    assert_eq!(s.value("NumRewindsUsed_Track", TRACK), Some(StatValue::Int(1)));
    assert!((f(&s, "NumTimeBoosting_Track", TRACK) - 0.8).abs() < 1e-5, "paused while rewinding");
}

#[test]
fn a_trick_sets_its_scope_and_the_awards_follow_the_track() {
    let mut s = StatsStore::default();
    let m = BanksFlushed { air_time: 90.0, flip_total: 7.0, spin_total: 6.4, ..Default::default() };
    let r = TrickRecord::default();
    s.banks_flushed(&m, &r);
    s.banks_flushed(&BanksFlushed { air_time: 30.0, ..Default::default() }, &r);
    assert!((f(&s, "NumAirTime_Trick", TRICK) - 0.5).abs() < 1e-6);
    assert!((f(&s, "NumAirTime_Track", TRACK) - 2.0).abs() < 1e-6);
    assert_eq!(s.value("NumFlips_Track", TRACK), Some(StatValue::Int(1)));
    assert!((f(&s, "NumFlipDegrees_Track", TRACK) - 360.0).abs() < 1e-6);
    s.award_track_bonus("TrackBonus_8", true);
    assert!(s.awarded(fnv1(b"TrackBonus_8"), 0) && s.track_bonuses() == ["TrackBonus_8"]);
    s.writeable = false;
    s.banks_flushed(&m, &r);
    assert!((f(&s, "NumAirTime_Track", TRACK) - 2.0).abs() < 1e-6);
    s.writeable = true;
    s.level_start(&[false; 15], None);
    assert!(s.track_bonuses().is_empty() && f(&s, "NumAirTime_Track", TRACK) == 0.0);
    assert!(f(&s, "NumAirTime", PERSISTENT) > 0.0, "the persistent scope stays");
}

#[test]
fn every_trick_family_is_registered_and_a_grind_counts() {
    use crate::tricks::TrickType;
    use ssx_lua::game::Binder;
    use ssx_lua::game::bindings::CONSTANTS;
    for (i, name) in TRICK_NAMES.iter().enumerate() {
        let v = CONSTANTS.iter().find(|(b, n, _)| *b == Binder::Objectives && n == name).map(|c| c.2);
        assert_eq!(v, Some(i as f64), "{name}");
    }
    assert_eq!(
        (trick_name(TrickType::Grind1), trick_name(TrickType::Grind6SUber)),
        (Some("Grind_1"), Some("Grind_6_SUber"))
    );
    assert_eq!(trick_name(TrickType::None), Some("None"));
    let mut s = StatsStore::default();
    for family in TRICK_FAMILIES {
        for trick in TRICK_NAMES {
            let n = format!("{family}{trick}");
            assert_eq!(s.value(&n, PERSISTENT), Some(StatValue::Int(0)), "{n}");
            assert_eq!((s.value(&n, TRACK), s.value(&n, TRICK)), (None, None), "{n}");
        }
    }
    let flush = |s: &mut StatsStore, kind, trick_id, awesome, super_awesome| {
        let r = TrickRecord { kind, trick_id, awesome, super_awesome, ..Default::default() };
        s.banks_flushed(&BanksFlushed::default(), &r);
    };
    flush(&mut s, RecordKind::Grind, TrickType::Grind1, false, false);
    flush(&mut s, RecordKind::Grind, TrickType::Grind2Uber, true, false);
    flush(&mut s, RecordKind::Grind, TrickType::Grind3SUber, false, true);
    flush(&mut s, RecordKind::Air, TrickType::Indy, false, false);
    flush(&mut s, RecordKind::Air, TrickType::Indy, true, false);
    flush(&mut s, RecordKind::Air, TrickType::Mute, false, true);
    flush(&mut s, RecordKind::Interaction, TrickType::None, false, false);
    for (n, v) in [
        ("TrickNumPerformed_Grind_1", 1),
        ("TrickNumPerformed_Grind_2_Uber", 1),
        ("TrickNumPerformed_Grind_3_SUber", 1),
        ("TrickNumUberPerformed_Grind_2_Uber", 0),
        ("TrickNumSuperUberPerformed_Grind_3_SUber", 0),
        ("TrickNumPerformed_Grab_Indy", 1),
        ("TrickNumUberPerformed_Grab_Indy", 1),
        ("TrickNumSuperUberPerformed_Grab_Mute", 1),
        ("TrickNumPerformed_None", 1),
    ] {
        assert_eq!(s.value(n, PERSISTENT), Some(StatValue::Int(v)), "{n}");
    }
    assert_eq!(s.value("NumUberTricksPerformed_Track", TRACK), Some(StatValue::Int(1)));
    assert_eq!(s.value("NumSuperUberTricksPerformed_Track", TRACK), Some(StatValue::Int(1)));
}

#[test]
fn the_message_writers() {
    use ssx_lua::game::objectives::{Name, StatKey};
    let mut s = StatsStore::default();
    s.level_start(&[false; 15], Some(1));
    s.track_ended(&crate::scoring::TrackEnded { tricky: true, uber_tricky: false, wingsuit: true, boosting: false });
    assert_eq!(s.value("CompletedTrackWhileTricky_Track", TRACK), Some(StatValue::Int(1)));
    assert_eq!(s.value("CompletedTrackWhileUberTricky_Track", TRACK), Some(StatValue::Int(0)));
    assert_eq!(s.value("CompletedTrackWhileWingsuitDeployed_Track", TRACK), Some(StatValue::Int(1)));
    s.base_points_awarded(250.0, Some(1));
    s.base_points_awarded(250.0, Some(6));
    assert!((f(&s, "ComboScoreTrickEvent_Track", TRACK) - 250.0).abs() < 1e-6);
    assert!((f(&s, "ComboScoreTrickEvent", PERSISTENT) - 250.0).abs() < 1e-6);
    let racer = |w, a| Some(RacerStats { trigger_wipeout: w, in_air: a });
    let mut p = PlayerStats { avalanche_mass: 60.0, ..Default::default() };
    for (w, a) in [(true, true), (true, false), (true, false), (false, false), (true, false)] {
        p.racers[0] = racer(w, a);
        s.update(0.1, 0, false, Some(1), &p);
        p.avalanche_mass = 10.0;
    }
    assert_eq!(s.value("NumCharactersTakenDown_Track", TRACK), Some(StatValue::Int(2)));
    assert!((f(&s, "MaxAvalancheMass_Track", TRACK) - 60.0).abs() < 1e-6);
    s.rewound_out_of_death();
    assert_eq!(s.value("NumRewindsOutOfDeath", PERSISTENT), Some(StatValue::Int(1)));
    s.rider = Some("Alex".into());
    let sig =
        TrickRecord { kind: RecordKind::Air, trick_id: crate::tricks::TrickType::Signature, ..Default::default() };
    s.banks_flushed(&BanksFlushed::default(), &sig);
    s.banks_flushed(&BanksFlushed::default(), &sig);
    assert_eq!(s.value("NumUniqueSignatureTricksPerformed", PERSISTENT), Some(StatValue::Int(1)));
    assert_eq!(s.value("TrickSignaturePerformed_Alex", PERSISTENT), Some(StatValue::Int(2)));
    assert_eq!(s.value("NumSignatureTricksPerformed_Track", TRACK), Some(StatValue::Int(2)));
    let key = StatKey {
        name: Name::new("MedalBronzeNumEarned_"),
        scope: PERSISTENT as i32,
        location: Some(Name::new("exp_alps_vorassay_drop_3")),
    };
    let h = fnv1(format!("MedalBronzeNumEarned_{}", fnv1(b"exp_alps_vorassay_drop_3")).as_bytes());
    assert_eq!(key.key(), h);
    assert_eq!(s.get(&key), None);
    s.add_int_key(h, PERSISTENT, 1, true);
    assert_eq!(s.get(&key), Some(StatValue::Int(1)));
}

#[test]
fn an_added_tricks_records_are_counted_by_its_id() {
    let mut s = StatsStore::default();
    let id: std::sync::Arc<str> = "p:trick/air_walk".into();
    let air =
        |awesome, super_awesome| TrickRecord { kind: RecordKind::Air, awesome, super_awesome, ..Default::default() };
    for r in [air(false, false), air(false, false), air(true, false), air(true, true), air(false, true)] {
        s.added_trick_flushed(&r, &id);
    }
    s.added_trick_flushed(&TrickRecord { kind: RecordKind::Grind, ..Default::default() }, &id);
    assert_eq!(s.added_tricks[&id], [2, 1, 2]);
    s.added_tricks.insert(id.clone(), [u32::MAX, 0, 0]);
    s.added_trick_flushed(&air(false, false), &id);
    assert_eq!(s.added_tricks[&id], [u32::MAX, 0, 0], "saturating");
    s.writeable = false;
    s.added_trick_flushed(&air(true, false), &id);
    assert_eq!(s.added_tricks[&id], [u32::MAX, 0, 0], "a read-only store counts nothing");
}

#[test]
fn the_results_write_the_riders_level_and_the_drops_counts() {
    use ssx_lua::game::objectives::{Name, StatKey};
    let mut s = StatsStore::default();
    for (i, name) in [
        (id::MAX_CHARACTER_LEVEL, "MaxCharacterLevel"),
        (id::NUM_COMPLETED_EXPLORE_DROPS_TRACK, "NumCompletedExploreDrops_Track"),
        (id::NUM_COMPLETED_RACE_EVENT_TRACK, "NumCompletedRaceEvent_Track"),
        (id::NUM_COMPLETED_SURVIVE_EVENT_TRACK, "NumCompletedSurviveEvent_Track"),
        (id::NUM_COMPLETED_TRICK_EVENT_TRACK, "NumCompletedTrickEvent_Track"),
        (id::NUM_DEATHS_TRACK, "NumDeaths_Track"),
    ] {
        assert_eq!(STATS[i].0, name);
    }
    let int = |s: &StatsStore, n: &str, sc| s.value(n, sc);
    let drop = fnv1(b"exp_alps_vorassay_drop_3");
    let run = |level, t, failed| CareerResultsStats {
        rider: Some(("Zoe", level)),
        explore: true,
        drop: Some((drop, Some(t))),
        failed,
    };
    s.career_results(&run(1, 6, false));
    assert_eq!(int(&s, "CharacterLevel_Zoe", PERSISTENT), Some(StatValue::Int(1)));
    assert_eq!(int(&s, "MaxCharacterLevel", PERSISTENT), Some(StatValue::Int(1)));
    assert_eq!(int(&s, "NumTimesUsedCharacter_Zoe", PERSISTENT), Some(StatValue::Int(1)));
    assert_eq!(int(&s, "NumTimesUsedCharacter_Track_Zoe", TRACK), Some(StatValue::Int(1)));
    assert_eq!(int(&s, "NumCompletedExploreDrops_Track", TRACK), Some(StatValue::Int(1)));
    assert_eq!(int(&s, "NumCompletedRaceEvent_Track", TRACK), Some(StatValue::Int(1)));
    assert_eq!(int(&s, "NumDeaths_Track", TRACK), Some(StatValue::Int(0)));
    let completed = StatKey {
        name: Name::new("CompletedDrop_Track"),
        scope: TRACK as i32,
        location: Some(Name::new("exp_alps_vorassay_drop_3")),
    };
    assert_eq!(s.get(&completed), Some(StatValue::Int(1)), "the key `WAIT_IsLocationUniqueStat` reads");
    assert_eq!(int(&s, &format!("NumTimesCompletedDrop{drop}"), PERSISTENT), Some(StatValue::Int(1)));
    s.career_results(&run(0, 3, true));
    assert_eq!(int(&s, "CharacterLevel_Zoe", PERSISTENT), Some(StatValue::Int(1)));
    assert_eq!(int(&s, "MaxCharacterLevel", PERSISTENT), Some(StatValue::Int(1)));
    assert_eq!(int(&s, "NumCompletedSurviveEvent_Track", TRACK), Some(StatValue::Int(1)));
    assert_eq!(int(&s, "NumDeaths_Track", TRACK), Some(StatValue::Int(1)));
    s.career_results(&CareerResultsStats {
        rider: Some(("Elise", 4)),
        drop: Some((drop, Some(8))),
        ..run(0, 0, false)
    });
    assert_eq!(int(&s, "CharacterLevel_Elise", PERSISTENT), Some(StatValue::Int(4)));
    assert_eq!(int(&s, "MaxCharacterLevel", PERSISTENT), Some(StatValue::Int(4)));
    assert_eq!(int(&s, "NumCompletedTrickEvent_Track", TRACK), Some(StatValue::Int(0)));
    s.writeable = false;
    s.career_results(&run(9, 6, true));
    assert_eq!(int(&s, "CharacterLevel_Zoe", PERSISTENT), Some(StatValue::Int(1)));
    assert_eq!(int(&s, "NumDeaths_Track", TRACK), Some(StatValue::Int(1)));
    assert_eq!(s.get(&completed), Some(StatValue::Int(4)));
    assert_eq!(int(&s, &format!("NumTimesCompletedDrop{drop}"), PERSISTENT), Some(StatValue::Int(4)));
    assert!(!s.writeable);
    s.writeable = true;
    s.career_results(&CareerResultsStats { rider: None, ..run(0, 6, true) });
    assert_eq!(int(&s, "NumDeaths_Track", TRACK), Some(StatValue::Int(2)));
    assert_eq!(int(&s, "NumCompletedRaceEvent_Track", TRACK), Some(StatValue::Int(1)));
    assert_eq!(int(&s, "NumTimesUsedCharacter_Zoe", PERSISTENT), Some(StatValue::Int(2)));
}

fn defining(names: &[&str]) -> StatsStore {
    let defs = names.iter().map(|n| fnv1(n.as_bytes())).collect();
    StatsStore { badge_definitions: Arc::new(defs), ..Default::default() }
}

#[test]
fn the_badge_awards_are_counted_while_writeable() {
    let mut s = defining(&["Badge_1", "Badge_2"]);
    s.award_badge("Badge_1");
    s.award_badge("Badge_1");
    s.award_badge("Undefined");
    s.award_track_bonus("TrackBonus_8", true);
    assert_eq!(s.badge_awards, 3, "held already, not defined: counted");
    s.writeable = false;
    s.award_badge("Badge_2");
    assert_eq!(s.badge_awards, 3);
    assert!(!s.awarded(fnv1(b"Badge_2"), 2));
    s.writeable = true;
    s.badge_awards = u32::MAX;
    s.award_badge("Badge_2");
    assert_eq!(s.badge_awards, 0, "wrapping");
}

#[test]
fn the_awards_are_logged_in_their_order() {
    let mut s = defining(&["Badge_b", "Badge_a", "TrackBonus_1"]);
    let start = s.badge_log.end();
    for n in ["Badge_b", "Undefined", "Badge_a", "Badge_b", "TrackBonus_1"] {
        s.award_badge(n);
    }
    assert!(!s.awarded(fnv1(b"Undefined"), 2), "no definition: no write");
    let log: Vec<u32> = s.badge_log.since(start).collect();
    assert_eq!(log, [fnv1(b"Badge_b"), fnv1(b"Badge_a"), fnv1(b"TrackBonus_1")]);
    assert_eq!(s.badge_log.since(s.badge_log.end()).count(), 0);
    s.badge_progress_report(fnv1(b"Undefined"), 0.5);
    s.badge_progress_report(fnv1(b"Badge_a"), 0.5);
    assert_eq!(s.badge_progress.len(), 1, "0x82488738 writes a defined badge's progress only");
}

#[test]
fn a_false_track_bonus_flag_writes_0() {
    let mut s = StatsStore::default();
    s.award_track_bonus("TrackBonus_3", false);
    assert_eq!((s.awards[0].len(), s.award_value(fnv1(b"TrackBonus_3"), 0)), (1, 0));
    assert!(!s.awarded(fnv1(b"TrackBonus_3"), 0) && s.track_bonuses().is_empty());
    s.award_track_bonus("TrackBonus_3", true);
    assert!(s.awarded(fnv1(b"TrackBonus_3"), 0) && s.track_bonuses() == ["TrackBonus_3"]);
    s.award_track_bonus("TrackBonus_3", false);
    assert!(!s.awarded(fnv1(b"TrackBonus_3"), 0), "a record there takes the new byte (0x8258C304)");
}

#[test]
fn an_award_map_takes_no_new_record_past_0x400() {
    let mut names: Vec<String> = (0..=ssx_formats::save::chunks::MAX_AWARDS).map(|i| format!("Badge_{i}")).collect();
    names.push("Badge_new".into());
    let mut s = defining(&names.iter().map(String::as_str).collect::<Vec<_>>());
    for n in &names[..ssx_formats::save::chunks::MAX_AWARDS] {
        s.award_badge(n);
    }
    assert_eq!(s.awards[2].len(), 0x400);
    let before = s.badge_log.end();
    s.award_badge("Badge_new");
    assert!(!s.awarded(fnv1(b"Badge_new"), 2), "the map is full");
    assert_eq!(s.badge_log.since(before).collect::<Vec<_>>(), [fnv1(b"Badge_new")]);
    s.award_track_bonus("TrackBonus_1", true);
    assert!(s.awarded(fnv1(b"TrackBonus_1"), 0), "the other map has room");
    assert_eq!(s.award_value(fnv1(b"Badge_7"), 1), 0, "kind 1 names no map");
}

#[test]
fn the_badge_log_keeps_its_last_awards() {
    let names: Vec<String> = (0..BADGE_LOG_KEPT + 3).map(|i| format!("B{i}")).collect();
    let mut s = defining(&names.iter().map(String::as_str).collect::<Vec<_>>());
    s.awards[2].clear();
    for n in &names {
        s.award_badge(n);
        s.awards[2].clear();
    }
    assert_eq!(s.badge_log.end(), (BADGE_LOG_KEPT + 3) as u64);
    let kept: Vec<u32> = s.badge_log.since(0).collect();
    assert_eq!((kept.len(), kept[0]), (BADGE_LOG_KEPT, fnv1(b"B3")));
}

#[test]
fn the_3_02_registration_inserts_the_game_update_time_stamp() {
    use crate::executable::Executable;
    assert_eq!(stats(Executable::DISC).count(), 123);
    assert_eq!(stats(Executable::TITLE_UPDATE_1_02).count(), 123);
    assert_eq!(stats(Executable::TITLE_UPDATE_3_02).count(), 124);
    assert_eq!(stats(Executable::TITLE_UPDATE_3_02).nth(11), Some(GAME_UPDATE_TIME_STAMP));
    for (name, disc, tu) in [
        ("EquippedSpeedBoard_Track", 0x0A, 0x0A),
        ("GeoCacheCollectedByPlayerEarnings", 0x0B, 0x0C),
        ("GhostNumEarnings", 0x14, 0x15),
        ("GhostNumWins", 0x16, 0x17),
        ("NumEarningsFromGlobalEvents", 0x2A, 0x2B),
        ("TutorialComplete", 0x76, 0x77),
        ("TimeExceedingTargetSpeed4", 122, 123),
    ] {
        assert_eq!(stat_id(Executable::DISC, name), Some(disc), "{name}");
        assert_eq!(stat_id(Executable::TITLE_UPDATE_1_02, name), Some(disc), "{name}");
        assert_eq!(stat_id(Executable::TITLE_UPDATE_3_02, name), Some(tu), "{name}");
        assert_eq!(image_id(Executable::TITLE_UPDATE_3_02, disc), tu, "{name}");
        assert_eq!(image_id(Executable::DISC, disc), disc, "{name}");
    }
    assert_eq!(stat_id(Executable::DISC, "GameUpdateTimeStamp"), None);
    let disc = StatsStore::default();
    let tu = StatsStore::registered(Executable::TITLE_UPDATE_3_02);
    assert_eq!((disc.maps[PERSISTENT].len(), tu.maps[PERSISTENT].len()), (163, 164));
    assert_eq!(tu.value("GameUpdateTimeStamp", PERSISTENT), Some(StatValue::Int(0)));
    assert_eq!(disc.value("GameUpdateTimeStamp", PERSISTENT), None);
    assert_eq!(tu.names.get(&0xABEB_316C).map(String::as_str), Some("GameUpdateTimeStamp"));
}

#[test]
fn the_ride_s_writers_hit_the_same_stats_under_3_02() {
    use crate::executable::Executable;
    for exe in [Executable::DISC, Executable::TITLE_UPDATE_3_02] {
        let mut s = StatsStore::registered(exe);
        s.career_results(&CareerResultsStats { rider: Some(("Zoe", 3)), ..Default::default() });
        assert_eq!(s.value("MaxCharacterLevel", PERSISTENT), Some(StatValue::Int(3)), "{exe:?}");
        s.add_int(id::NUM_CHARACTERS_TAKEN_DOWN, PERSISTENT, 2);
        assert_eq!(s.value("NumCharactersTakenDown", PERSISTENT), Some(StatValue::Int(2)), "{exe:?}");
        s.add_float(id::TIME_EXCEEDING_TARGET_SPEED1, PERSISTENT, 1.5);
        assert_eq!(s.value("TimeExceedingTargetSpeed1", PERSISTENT), Some(StatValue::Float(1.5)), "{exe:?}");
        assert_eq!(s.value("GameUpdateTimeStamp", PERSISTENT).is_some(), exe == Executable::TITLE_UPDATE_3_02);
        assert_eq!(s.key(id::COMBO_SCORE_TRICK_COMBO), fnv1(b"ComboScore_TrickCombo"), "below the insert: {exe:?}");
    }
}
