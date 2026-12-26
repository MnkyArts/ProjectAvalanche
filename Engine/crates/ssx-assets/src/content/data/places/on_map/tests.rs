use std::collections::BTreeSet;

use ssx_content::ContentId;
use ssx_content::data::schema::{Class, FieldSchema, FieldType, RecordSchema, Scalar};

use super::*;

fn id(s: &str) -> ContentId {
    s.parse().unwrap()
}

fn disc_row() -> RecordSchema {
    let mut row = RecordSchema::new("ghostdb row");
    for c in ef::RIVAL_COLUMNS {
        let fs = FieldSchema {
            ty: FieldType::Scalar(Scalar::IntOf(vec![0, 1])),
            class: Class::Simulation,
            source: String::new(),
            note: String::new(),
            optional: false,
        };
        row.fields.insert(c.to_string(), fs);
    }
    row
}

fn ty(row: &RecordSchema, col: &str) -> Scalar {
    match &row.fields[col].ty {
        FieldType::Scalar(s) => s.clone(),
        t => panic!("{col}: {t:?}"),
    }
}

#[test]
fn a_maps_and_a_replays_keys_are_their_ids_fnv1() {
    let m = id("pkg:map/slope");
    assert_eq!(map_drop_key(&m), fnv1(b"pkg:map/slope"));
    assert_eq!(ghost_key(&id("pkg:ghost/run1")), fnv1(b"pkg:ghost/run1"));
    assert_ne!(ghost_key(&id("pkg:ghost/run1")), ghost_key(&id("other:ghost/run1")));
}

#[test]
fn a_map_rows_schema_takes_the_maps_starts_and_the_named_replays() {
    let ghosts: BTreeSet<i64> = [7, 3_000_000_000].into_iter().collect();
    let row = map_row_schema(disc_row(), 3, &ghosts);
    assert_eq!(ty(&row, "startingidx"), Scalar::IntOf(vec![0, 1, 2]));
    assert_eq!(ty(&row, "ghostid"), Scalar::IntOf(vec![7, 3_000_000_000]));
    for c in ["split1", "split2", "split3"] {
        assert_eq!(ty(&row, c), Scalar::Int { min: 0, max: u32::MAX.into() });
    }
    for c in ["score", "characterid", "catchup", "split0", "split4", "split8"] {
        assert_eq!(ty(&row, c), Scalar::IntOf(vec![0, 1]), "{c}");
    }
    let field = rivals_field(row.clone(), 2);
    assert!(field.optional);
    assert_eq!(disc_row_of(&field), Some(row));
}

fn disc_row_of(f: &FieldSchema) -> Option<RecordSchema> {
    super::disc_row(f.clone())
}

#[test]
fn a_rows_end_is_a_finite_point_in_the_world() {
    let row = |x: f32, y: f32, z: f32| {
        let mut r = vec![0i64; ef::RIVAL_COLUMNS.len()];
        r[7..10].copy_from_slice(&[x, y, z].map(|v| i64::from(v.to_bits())));
        r
    };
    assert!(end_position_ok(&row(-885.1, -1280.0, 747.7)));
    assert!(end_position_ok(&[0; 15]));
    assert!(!end_position_ok(&row(f32::NAN, 0.0, 0.0)));
    assert!(!end_position_ok(&row(0.0, f32::INFINITY, 0.0)));
    assert!(!end_position_ok(&row(0.0, 0.0, ssx_content::map::MAX_COORDINATE * 2.0)));
    let mut neg = row(0.0, 0.0, 0.0);
    neg[8] = -1;
    assert!(!end_position_ok(&neg), "a word below 0 is none");
    neg[8] = i64::from(u32::MAX) + 1;
    assert!(!end_position_ok(&neg), "a word past 32 bits is none");
}

#[test]
fn replay_names_become_keys() {
    let mut event: toml::Table = r#"
[rivals.0]
ghostid = "pkg:ghost/run1"
[rivals.1]
ghostid = 1952382303
[rivals.2]
ghostid = "pkg:map/slope"
[rivals.3]
ghostid = "pkg:ghost/missing"
"#
    .parse()
    .unwrap();
    assert_eq!(named_ghosts(&event), [id("pkg:ghost/run1"), id("pkg:ghost/missing")]);
    let mut resolve = |g: &ContentId| match g.path() {
        "run1" => Ok(ghost_key(g)),
        _ => Err("not mounted".to_string()),
    };
    let why = resolve_ghost_names(&mut event, &mut resolve);
    let paths: Vec<&str> = why.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(paths, ["rivals.2.ghostid", "rivals.3.ghostid"]);
    let ghost = |k: &str| event["rivals"][k]["ghostid"].clone();
    assert_eq!(ghost("0"), toml::Value::Integer(ghost_key(&id("pkg:ghost/run1")).into()));
    assert_eq!(ghost("1"), toml::Value::Integer(1_952_382_303));
}

#[test]
fn a_start_slot_the_map_lacks_is_refused_with_its_count() {
    let event: toml::Table = r#"
[rivals.0]
startingidx = 0
[rivals.1]
startingidx = 2
[rivals.2]
startingidx = -1
[rivals.3]
startingidx = "1"
"#
    .parse()
    .unwrap();
    let map = format!("the map {}", id("pkg:map/slope"));
    let why = start_slots_refused(&event, 2, &map);
    let paths: Vec<&str> = why.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(paths, ["rivals.1.startingidx", "rivals.2.startingidx"]);
    assert_eq!(why[0].1, "2: the map pkg:map/slope has 2 start slots (0…1)");
    assert!(start_slots_refused(&event, 3, &map).iter().all(|(p, _)| p == "rivals.2.startingidx"));
    assert_eq!(
        start_slots_refused(&event, 1, &map)[0].1,
        "2: the map pkg:map/slope has 1 start slot (0), so its rivals start in slot 0"
    );
    assert_eq!(start_slots_refused(&event, 0, &map).len(), 3, "no spawn: every integer slot");
    assert!(start_slots_refused(&toml::Table::new(), 0, &map).is_empty(), "no rows");
}

#[test]
fn a_replays_key_is_refused_where_it_would_be_ambiguous() {
    let g = id("pkg:ghost/run1");
    let ok = Ok(GhostFacts { hash: ssx_content::ContentHash::of(b"image"), first: [0.0; 3] });
    let none = BTreeSet::new();
    let free = |_: u32| None;
    assert_eq!(replay_key(&g, "pkg", Some(&ok), &none, &free), Ok(ghost_key(&g)));
    let e = replay_key(&g, "other", Some(&ok), &none, &free).unwrap_err();
    assert!(e.contains("its own package's replays (other:ghost/…)"), "{e}");
    let e = replay_key(&g, "pkg", None, &none, &free).unwrap_err();
    assert!(e.contains("no replay of that id is mounted"), "{e}");
    let bad = Err("ghosts/run1.bin: not a ghost replay the game reads: …".to_string());
    let e = replay_key(&g, "pkg", Some(&bad), &none, &free).unwrap_err();
    assert!(e.contains("not a ghost replay the game reads"), "{e}");
    let disc: BTreeSet<u32> = [ghost_key(&g)].into();
    let e = replay_key(&g, "pkg", Some(&ok), &disc, &free).unwrap_err();
    assert!(e.contains("is a disc replay's"), "{e}");
    let other = id("pkg:ghost/run2");
    let e = replay_key(&g, "pkg", Some(&ok), &none, &|_| Some(other.clone())).unwrap_err();
    assert!(e.contains("is also pkg:ghost/run2's"), "{e}");
    assert!(replay_key(&g, "pkg", Some(&ok), &none, &|_| Some(g.clone())).is_ok());
}

#[test]
fn a_replays_run_starts_at_its_first_trajectory_point() {
    use ssx_formats::ghost::{GhostFile, POSE_BLOCK_SIZE, PoseBlock, RECORDER_BUILD, RECORDER_STREAMS, UserHeader};
    let file = |trajectory: [f32; 3]| {
        let header = UserHeader { gamertag: "Probe".into(), gear_flags: 0, score: 1, build: RECORDER_BUILD };
        let mut f = GhostFile::empty(header, &RECORDER_STREAMS).unwrap();
        for k in 0..3u8 {
            let mut b = PoseBlock::parse(&[0; POSE_BLOCK_SIZE]).unwrap();
            let t = [trajectory[0], trajectory[1], trajectory[2] + f32::from(k)];
            (b.trajectory_rotation, b.trajectory_position, b.pose_weight) = ([0.0, 0.0, 0.0, 1.0], t, 1.0);
            let posi: Vec<u8> = [40.0f32, 0.0, f32::from(k)].iter().flat_map(|c| c.to_be_bytes()).collect();
            let time = f32::from(k) / 3.0;
            assert!(f.streams[0].push(time, &posi));
            assert!(f.streams[1].push(time, &b.to_bytes()));
            assert!(f.streams[2].push(time, &0.0f32.to_be_bytes()));
        }
        f
    };
    assert_eq!(ghost_facts_of(&file([0.0, 5.0, 0.0])).unwrap().first, [0.0, 5.0, 0.0]);
    let e = ghost_facts_of(&file([f32::NAN, 5.0, 0.0])).unwrap_err();
    assert!(e.contains("a pose block's trajectory is"), "{e}");
}
