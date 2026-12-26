use ssx_formats::ghost::{RECORDER_BUILD, RECORDER_STREAMS, REPLAY_BUFFER_SIZE, UserHeader, compress};

use super::*;
use crate::check::{Severity, check_package};
use crate::test_dir::TestDir;

fn replay(score: u32) -> Vec<u8> {
    let header = UserHeader { gamertag: "Probe".into(), gear_flags: 0, score, build: RECORDER_BUILD };
    compress(&GhostFile::empty(header, &RECORDER_STREAMS).unwrap().write().unwrap()).unwrap()
}

#[test]
fn a_package_replay_is_read_under_the_buffers_cap_by_the_games_reader() {
    let d = TestDir::new("ghost-read");
    d.write_bytes("ghosts/ok.bin", &replay(41_250));
    let mut long = replay(1);
    long.resize(REPLAY_BUFFER_SIZE + 1, 0);
    d.write_bytes("ghosts/long.bin", &long);
    d.write_bytes("ghosts/bad.bin", b"\x00\x00\x00\x10GCMP not a zlib stream");
    d.write_bytes("ghosts/ok.ghst", &replay(1));
    let tree = PackageTree::open(&d.0).unwrap();
    assert_eq!(read_ghost(&tree, "ghosts/ok.bin").unwrap().header.score, 41_250);
    let e = read_ghost(&tree, "ghosts/long.bin").unwrap_err();
    assert!(e.contains(&format!("{}", REPLAY_BUFFER_SIZE)), "{e}");
    let e = read_ghost(&tree, "ghosts/bad.bin").unwrap_err();
    assert!(e.contains("not a ghost replay the game reads"), "{e}");
    let e = read_ghost(&tree, "ghosts/ok.ghst").unwrap_err();
    assert!(e.contains("a ghost is the game's replay file (.bin"), "{e}");
    assert!(read_ghost(&tree, "ghosts/none.bin").is_err());
}

#[test]
fn mod_check_reports_each_replay() {
    let d = TestDir::new("ghost-check");
    let head = "[resource]\nname = \"pack\"\nversion = \"1.0.0\"\napi = 1\n";
    let add = "[add]\n\"ghost/ok\" = \"ghosts/ok.bin\"\n\"ghost/bad\" = \"ghosts/bad.bin\"\n\"ghost/long\" = \"ghosts/long.bin\"\n";
    d.write("resource.toml", &format!("{head}{add}"));
    d.write_bytes("ghosts/ok.bin", &replay(7));
    d.write_bytes("ghosts/bad.bin", &replay(7)[..20]);
    d.write_bytes("ghosts/long.bin", &vec![0; REPLAY_BUFFER_SIZE + 1]);
    let c = check_package(&d.0, &crate::texture::Limits::default());
    let of = |s: Severity| -> Vec<String> {
        c.findings.iter().filter(|f| f.severity == s).map(|f| format!("{}:{}: {}", f.file, f.line, f.message)).collect()
    };
    let notes = of(Severity::Note);
    assert!(
        notes.iter().any(|n| n.starts_with("resource.toml:6: pack:ghost/ok: a ghost replay of \"Probe\", score 7")),
        "{notes:#?}"
    );
    let errors = of(Severity::Error);
    assert_eq!(errors.len(), 2, "{errors:#?}");
    assert!(errors.iter().any(|e| e.starts_with("resource.toml:7: pack:ghost/bad: ")), "{errors:#?}");
    assert!(errors.iter().any(|e| e.starts_with("resource.toml:8: pack:ghost/long: ")), "{errors:#?}");
}

#[derive(Clone, Copy)]
pub(crate) struct Sample {
    pub time: f32,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub trajectory: [f32; 3],
    pub points: f32,
}

pub(crate) fn samples() -> Vec<Sample> {
    (0..10u8)
        .map(|k| {
            let p = [1.0, 2.0, f32::from(k)];
            Sample { time: f32::from(k) / 3.0, position: p, rotation: [0.0, 0.0, 0.0, 1.0], trajectory: p, points: 0.0 }
        })
        .collect()
}

pub(crate) fn recording(samples: &[Sample]) -> GhostFile {
    use ssx_formats::ghost::PoseBlock;
    let header = UserHeader { gamertag: "Probe".into(), gear_flags: 0, score: 1, build: RECORDER_BUILD };
    let mut f = GhostFile::empty(header, &RECORDER_STREAMS).unwrap();
    for s in samples {
        let mut b = PoseBlock::parse(&[0; ssx_formats::ghost::POSE_BLOCK_SIZE]).unwrap();
        (b.trajectory_rotation, b.trajectory_position, b.pose_weight) = (s.rotation, s.trajectory, 1.0);
        let posi: Vec<u8> = s.position.iter().flat_map(|c| c.to_be_bytes()).collect();
        assert!(f.streams[0].push(s.time, &posi));
        assert!(f.streams[1].push(s.time, &b.to_bytes()));
        assert!(f.streams[2].push(s.time, &s.points.to_be_bytes()));
    }
    f
}

pub(crate) fn hostile() -> Vec<(&'static str, GhostFile)> {
    let edit = |change: &dyn Fn(&mut Vec<Sample>)| {
        let mut s = samples();
        change(&mut s);
        recording(&s)
    };
    let beyond = f32::from_bits(MAX_GHOST_COORDINATE.to_bits() + 1);
    let mut one_time = recording(&samples());
    one_time.streams[1].times[6] = f32::INFINITY;
    vec![
        ("a sample time is NaN", edit(&|s| s[3].time = f32::NAN)),
        ("a sample time is inf (\"GMPY\" sample 6)", one_time),
        ("a sample time is -1", edit(&|s| s[0].time = -1.0)),
        ("a sample position is", edit(&|s| s[4].position[1] = f32::INFINITY)),
        ("a sample position is", edit(&|s| s[4].position[2] = -beyond)),
        ("a sample's points are NaN", edit(&|s| s[2].points = f32::NAN)),
        ("a pose block's trajectory is", edit(&|s| s[6].trajectory = [f32::NAN; 3])),
        ("a pose block's trajectory is", edit(&|s| s[6].trajectory = [3e38, -3e38, 3e38])),
        ("a pose block's trajectory is", edit(&|s| s[6].trajectory[0] = beyond)),
        ("a pose block's trajectory is", edit(&|s| s[1].rotation = [f32::INFINITY, 0.0, 0.0, 1.0])),
    ]
}

#[test]
fn a_replay_with_values_the_recorder_never_writes_is_refused() {
    assert_eq!(MAX_GHOST_COORDINATE, 262_144.0);
    assert_eq!(check_ghost_values(&recording(&samples())), Ok(()));
    let mut edge = samples();
    edge[0].time = -0.0;
    (edge[1].position, edge[1].trajectory) = ([MAX_GHOST_COORDINATE; 3], [-MAX_GHOST_COORDINATE; 3]);
    edge[2].rotation = [f32::MAX; 4];
    assert_eq!(check_ghost_values(&recording(&edge)), Ok(()));
    for (why, file) in hostile() {
        let e = check_ghost_values(&file).expect_err(why);
        assert!(e.contains(why), "{why}: {e}");
    }
}

#[test]
fn a_hostile_package_replay_is_refused_at_load_and_in_mod_check() {
    let d = TestDir::new("ghost-hostile");
    let head = "[resource]\nname = \"pack\"\nversion = \"1.0.0\"\napi = 1\n";
    d.write("resource.toml", &format!("{head}[add]\n\"ghost/nan\" = \"ghosts/nan.bin\"\n"));
    let (why, file) = hostile().swap_remove(6);
    d.write_bytes("ghosts/nan.bin", &compress(&file.write().unwrap()).unwrap());
    let tree = PackageTree::open(&d.0).unwrap();
    let e = read_ghost(&tree, "ghosts/nan.bin").unwrap_err();
    assert!(e.contains("not a ghost replay the game plays") && e.contains(why), "{e}");
    let c = check_package(&d.0, &crate::texture::Limits::default());
    let errors: Vec<&str> =
        c.findings.iter().filter(|f| f.severity == Severity::Error).map(|f| f.message.as_str()).collect();
    assert!(errors.len() == 1 && errors[0].contains(why), "{errors:#?}");
}
