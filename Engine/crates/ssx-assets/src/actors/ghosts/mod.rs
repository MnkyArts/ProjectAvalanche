mod animation;
mod idle;
mod model;
pub mod playback;
mod trail;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use ssx_formats::ant::Value as AntValue;
use ssx_formats::attrib::Value;
use ssx_formats::crsf::{CrsfFile, SceneGraph};
use ssx_formats::ghost::{
    self, FLAG_BOARD_PARTICLE, FLAG_GROUND_RAY, GhostFile, PoseBlock, ROTATION_CHANNELS, TRANSLATION_CHANNELS,
    UserHeader,
};

use crate::anim_db::AssetDb;
use crate::anim_eval::Animator;
use crate::anim_rigops::LegRigOps;
use crate::character::{PaletteJoint, Skin, Srt};
use crate::object_mesh::ObjectMesh;
use crate::rig_anim::RigPose;
use crate::rigamate::RigamateRig;
use crate::track_objects::asset_file;
use crate::vault_db::{Db, Material, fnv1, refs, single, single_text};

pub use animation::*;
pub use idle::{GhostIdle, place_trajectory};
pub use model::*;
pub use playback::{Feed, GhostPlayback};
pub use trail::PlayedBlocks;

pub const GHOST_DIR: &str = "data/common/ghosts";
pub const MEDAL_LABELS: [&str; 3] =
    ["TXT_EXPLORE_GHOST_MEDAL_GOLD", "TXT_EXPLORE_GHOST_MEDAL_SILVER", "TXT_EXPLORE_GHOST_MEDAL_BRONZE"];
pub const EXPLORE_GHOST_TINT: u32 = 0xFF05_B8F3;
pub const SPAWN_TINT: u32 = 0xFF0C_0A28;

pub fn tint_rgba(word: u32) -> [f32; 4] {
    let b = word.to_be_bytes();
    [b[3], b[2], b[1], b[0]].map(|x| f32::from(x) / 255.0)
}

pub fn replay_file(big_root: &Path, id: u32) -> Option<PathBuf> {
    crate::data_roots::find(big_root, &format!("{GHOST_DIR}/{id}.bin"))
}

pub fn disc_replay_ids(big_root: &Path) -> std::collections::BTreeSet<u32> {
    let files = crate::data_roots::files_in(big_root, GHOST_DIR, "bin");
    files.iter().filter_map(|p| p.file_stem()?.to_str()?.parse().ok()).collect()
}

pub fn read_replay(path: &Path) -> Result<GhostFile> {
    let data = ssx_rules::read::read_file_at_most(path, ssx_formats::ghost::REPLAY_BUFFER_SIZE as u64)?;
    GhostFile::from_container(&data).with_context(|| format!("parsing {}", path.display()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GhostPose {
    pub trajectory_rotation: [f32; 4],
    pub trajectory_position: [f32; 3],
    pub rotations: [[f32; 4]; 29],
    pub translations: [[f32; 3]; 12],
    pub flags: u8,
    pub classic_rig: bool,
    pub velocity: [f32; 3],
    pub velocity_code: u32,
    pub ground_normal: [f32; 3],
    pub snow_spray_carving: [f32; 3],
    pub snow_spray_speed: f32,
    pub landing_impact: f32,
    pub snow_coverage: f32,
    pub snow_coverage_code: u8,
}

impl GhostPose {
    pub fn of(b: &PoseBlock) -> Self {
        Self {
            trajectory_rotation: normalized(b.trajectory_rotation),
            trajectory_position: b.trajectory_position,
            rotations: std::array::from_fn(|i| b.rotation(i)),
            translations: std::array::from_fn(|i| b.translation(i)),
            flags: b.flags,
            classic_rig: b.classic_rig(),
            velocity: b.velocity(),
            velocity_code: b.velocity,
            ground_normal: b.ground_normal(),
            snow_spray_carving: b.snow_spray_carving(),
            snow_spray_speed: ghost::unpack_half(b.snow_spray_speed),
            landing_impact: ghost::unpack_half(b.landing_impact),
            snow_coverage: blend_coverage(b.snow_coverage, b.snow_coverage, 0.0),
            snow_coverage_code: b.snow_coverage,
        }
    }

    pub fn blend(a: &Self, b: &Self, u: f32) -> Self {
        Self::blend_with_speed(a, b, u).0
    }

    fn blend_with_speed(a: &Self, b: &Self, u: f32) -> (Self, f32) {
        let near = if u < 0.5 { a.flags } else { b.flags };
        let repack = |v: [f32; 3], range: f32| ghost::unpack_vector(ghost::pack_vector(v, [range; 3]), [range; 3]);
        let (velocity_code, speed) = blend_velocity(a, b, u);
        let pose = Self {
            trajectory_rotation: ghost::blend_rotation(a.trajectory_rotation, b.trajectory_rotation, u),
            trajectory_position: lerp3(a.trajectory_position, b.trajectory_position, u),
            rotations: std::array::from_fn(|i| {
                ghost::unpack_quaternion(ghost::pack_quaternion(ghost::blend_rotation(
                    a.rotations[i],
                    b.rotations[i],
                    u,
                )))
            }),
            translations: std::array::from_fn(|i| {
                repack(ghost::blend_lerp(a.translations[i], b.translations[i], u), ghost::CHANNEL_RANGE)
            }),
            flags: (near & !FLAG_GROUND_RAY) | (a.flags & b.flags & FLAG_GROUND_RAY),
            classic_rig: a.classic_rig,
            velocity: velocity_of(velocity_code, speed),
            velocity_code,
            ground_normal: repack(ghost::blend_lerp(a.ground_normal, b.ground_normal, u), ghost::CHANNEL_RANGE),
            snow_spray_carving: repack(
                ghost::blend_lerp(a.snow_spray_carving, b.snow_spray_carving, u),
                ghost::CARVING_RANGE,
            ),
            snow_spray_speed: requantize_half((b.snow_spray_speed - a.snow_spray_speed).mul_add(u, a.snow_spray_speed)),
            landing_impact: requantize_half((b.landing_impact - a.landing_impact).mul_add(u, a.landing_impact)),
            snow_coverage: blend_coverage(a.snow_coverage_code, b.snow_coverage_code, u),
            snow_coverage_code: 0,
        };
        (pose, speed)
    }

    pub fn board_particle(&self) -> bool {
        self.flags & FLAG_BOARD_PARTICLE != 0
    }
}

const COVERAGE_SCALE: f32 = f32::from_bits(0x3B80_8081);

fn blend_coverage(a: u8, b: u8, u: f32) -> f32 {
    let (a, b) = (f32::from(a), f32::from(b));
    (b - a).mul_add(u, a) * COVERAGE_SCALE
}

fn requantize_half(value: f32) -> f32 {
    ghost::unpack_half(ghost::pack_half(value))
}

fn blend_velocity(a: &GhostPose, b: &GhostPose, u: f32) -> (u32, f32) {
    let v = ghost::blend_lerp(a.velocity, b.velocity, u);
    let range = ssx_formats::vmx::mul(ghost::vector_length(v), f32::from_bits(0x3F80_20C5));
    let flags = (a.velocity_code | b.velocity_code) & 0xC000_0000;
    (ghost::pack_vector(v, [range; 3]) | flags, requantize_half(range))
}

fn velocity_of(code: u32, speed: f32) -> [f32; 3] {
    ghost::unpack_vector(code & 0x3FFF_FFFF, [speed; 3])
}

fn normalized(q: [f32; 4]) -> [f32; 4] {
    let n = q.iter().map(|c| c * c).sum::<f32>().sqrt();
    if n > 0.0 { q.map(|c| c / n) } else { [0.0, 0.0, 0.0, 1.0] }
}

fn lerp3(a: [f32; 3], b: [f32; 3], u: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * u)
}

fn nlerp(a: [f32; 4], b: [f32; 4], u: f32) -> [f32; 4] {
    let dot: f32 = (0..4).map(|i| a[i] * b[i]).sum();
    let s = if dot > 0.0 { 1.0 } else { -1.0 };
    normalized(std::array::from_fn(|i| a[i] + (s * b[i] - a[i]) * u))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track<T> {
    pub times: Vec<f32>,
    pub samples: Vec<T>,
}

impl<T> Track<T> {
    pub fn end_time(&self) -> f32 {
        self.times.iter().try_fold(f32::NEG_INFINITY, |m, &t| (!t.is_nan()).then(|| m.max(t))).unwrap_or(f32::INFINITY)
    }
}

#[derive(Clone, Debug)]
pub struct GhostReplay {
    pub id: u32,
    pub header: UserHeader,
    pub posi: Track<[f32; 3]>,
    pub gmpy: Track<GhostPose>,
    pub scor: Track<f32>,
}

impl GhostReplay {
    pub fn load(big_root: &Path, id: u32) -> Result<Self> {
        if let Some(file) = crate::content::GameContent::of(big_root).rival_replay(id) {
            let file = file.map_err(|e| anyhow::anyhow!("the package replay {id}: {e}"))?;
            return Self::from_file(id, &file);
        }
        let path = replay_file(big_root, id).with_context(|| format!("{GHOST_DIR}/{id}.bin not found"))?;
        Self::from_file(id, &read_replay(&path)?)
    }

    pub fn from_file(id: u32, file: &GhostFile) -> Result<Self> {
        // PORT(choice): a replay is taken only with the recorder's three streams (`POSI` of 12-byte, `GMPY` of 240-byte
        // and `SCOR` of 4-byte elements: `GhostManager_Config` 0x824BB948 at 0x824BB9F8 / 0x824BBA38 / 0x824BBA58), each
        // with a sample, and with no element larger than a window entry's 0x124-byte payload; any other file is
        // refused at load. The console makes a channel for every stream whatever its tag and size (`CreateGhostSlot`
        // 0x824B71D4 → 0x8253A050): `Replication_ReceiveSample` copies an element into the 0x124-byte payload with an
        // unchecked `memcpy` (0x825396D4…0x825396DC), so a larger one overruns the entry and what follows it; without
        // `POSI` the position E+0x1850 stays at its zero (0x8253A0FC), without `GMPY` the racer is never posed, and an
        // empty stream ends the playback at its first feed (0x824B6008…0x824B6010).
        if let Some(s) = file.streams.iter().find(|s| s.element_size as usize > playback::PAYLOAD_SIZE) {
            let tag = String::from_utf8_lossy(&s.tag);
            bail!("ghost {id}: {tag} elements of {} bytes, past the window's 0x124", s.element_size);
        }
        ssx_content::package::check_ghost_values(file).map_err(|e| anyhow::anyhow!("ghost {id}: {e}"))?;
        let times = |tag| file.stream(tag).map(|s| s.times.clone()).unwrap_or_default();
        let out = Self {
            id,
            header: file.header.clone(),
            posi: Track { times: times(ghost::POSI), samples: file.positions()? },
            gmpy: Track { times: times(ghost::GMPY), samples: file.poses()?.iter().map(GhostPose::of).collect() },
            scor: Track { times: times(ghost::SCOR), samples: file.scores()? },
        };
        if out.posi.times.is_empty() || out.gmpy.times.is_empty() || out.scor.times.is_empty() {
            bail!("ghost {id}: a stream without samples");
        }
        Ok(out)
    }

    pub fn duration(&self) -> f32 {
        self.posi.end_time().min(self.gmpy.end_time()).min(self.scor.end_time())
    }

    pub fn first_position(&self) -> [f32; 3] {
        self.posi.samples.first().copied().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replay_file_past_the_buffer_is_refused() {
        use ssx_formats::ghost::{RECORDER_BUILD, RECORDER_STREAMS, REPLAY_BUFFER_SIZE, UserHeader, compress};
        let dir = std::env::temp_dir().join(format!("ssx-ghost-replay-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let header = UserHeader { gamertag: "Probe".into(), gear_flags: 0, score: 1, build: RECORDER_BUILD };
        let gcmp = compress(&GhostFile::empty(header, &RECORDER_STREAMS).unwrap().write().unwrap()).unwrap();
        let ok = dir.join("ok.bin");
        std::fs::write(&ok, &gcmp).unwrap();
        assert_eq!(read_replay(&ok).unwrap().header.score, 1);
        let big = dir.join("big.bin");
        let mut long = gcmp.clone();
        long.resize(REPLAY_BUFFER_SIZE + 1, 0);
        std::fs::write(&big, &long).unwrap();
        let e = format!("{:#}", read_replay(&big).unwrap_err());
        assert!(e.contains("larger than 290000 bytes"), "{e}");
        long.resize(4 << 20, 0);
        std::fs::write(&big, &long).unwrap();
        assert!(read_replay(&big).is_err());
        assert!(read_replay(&dir.join("missing.bin")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn auxiliary_pose() -> GhostPose {
        GhostPose {
            trajectory_rotation: [0.0, 0.0, 0.0, 1.0],
            trajectory_position: [0.0; 3],
            rotations: [[0.0, 0.0, 0.0, 1.0]; 29],
            translations: [[0.0; 3]; 12],
            flags: 0,
            classic_rig: false,
            velocity: [0.0; 3],
            velocity_code: 0,
            ground_normal: [0.0; 3],
            snow_spray_carving: [0.0; 3],
            snow_spray_speed: 0.0,
            landing_impact: 0.0,
            snow_coverage: 0.0,
            snow_coverage_code: 0,
        }
    }

    #[test]
    fn auxiliary_halves_truncate_and_flush() {
        assert_eq!(requantize_half(1.0009), 1.0);
        assert_eq!(requantize_half(-1.0009), -1.0);
        assert_eq!(requantize_half(2f32.powi(-15)), 0.0);
        assert_eq!(requantize_half(-2f32.powi(-15)).to_bits(), (-0.0f32).to_bits());
        assert_eq!(requantize_half(2f32.powi(-14)), 2f32.powi(-14));
        assert_eq!(requantize_half(65536.0), 65536.0);
        let (mut a, mut b) = (auxiliary_pose(), auxiliary_pose());
        a.snow_spray_speed = 1.0;
        b.snow_spray_speed = 1.001_953_1;
        a.landing_impact = 2f32.powi(-14);
        assert_eq!(GhostPose::blend(&a, &b, 0.375).snow_spray_speed, 1.0);
        assert_eq!(GhostPose::blend(&a, &b, 0.5).landing_impact, 0.0);
    }

    #[test]
    fn auxiliary_carving_requantizes() {
        let (mut a, mut b) = (auxiliary_pose(), auxiliary_pose());
        let step = 1.5 / 512.0;
        b.snow_spray_carving = [step, -step, 2.0 * step];
        assert_eq!(GhostPose::blend(&a, &b, 0.5).snow_spray_carving, [0.0, -step, step]);
        a.snow_spray_carving = [0.75, -0.75, 0.0];
        assert_eq!(GhostPose::blend(&a, &a, 0.0).snow_spray_carving, a.snow_spray_carving);
    }

    #[test]
    fn auxiliary_coverage_stays_continuous() {
        let (a, mut b) = (auxiliary_pose(), auxiliary_pose());
        b.snow_coverage_code = 1;
        let half = GhostPose::blend(&a, &b, 0.5);
        assert_eq!(half.snow_coverage.to_bits(), 0x3B00_8081, "0.5 × the float 1/255: no byte in between");
        assert_eq!(half.snow_coverage_code, 0, "the output's +0x21 stays as the callers zeroed it");
    }

    #[test]
    fn coverage_is_the_lerp_of_the_bytes_times_the_float_1_over_255() {
        let coverage = |a: u8, b: u8, u: f32| {
            let (mut pa, mut pb) = (auxiliary_pose(), auxiliary_pose());
            (pa.snow_coverage_code, pb.snow_coverage_code) = (a, b);
            GhostPose::blend(&pa, &pb, u).snow_coverage.to_bits()
        };
        for (code, bits) in [(0, 0), (1, 0x3B80_8081), (127, 0x3EFE_FF00), (254, 0x3F7E_FF00), (255, 0x3F80_0000)] {
            assert_eq!(coverage(code, 200, 0.0), bits, "{code} as a at u = 0");
            assert_eq!(coverage(200, code, 1.0), bits, "{code} as b at u = 1");
        }
        assert_ne!(coverage(254, 254, 0.0), (254.0f32 / 255.0).to_bits());
        assert_eq!(coverage(1, 254, 0.25), 0x3E81_0102);
        assert_eq!(coverage(3, 7, 0.1), 0x3C5A_740F);
        assert_eq!(coverage(254, 255, 0.5), 0x3F7F_7F80);
        assert_eq!(coverage(0, 255, 0.5), 0x3F00_0000);
        assert_eq!(coverage(255, 0, 0.75), 0x3E80_0000);
        let mut block = PoseBlock::parse(&[0; ssx_formats::ghost::POSE_BLOCK_SIZE]).unwrap();
        block.snow_coverage = 254;
        let pose = GhostPose::of(&block);
        assert_eq!((pose.snow_coverage.to_bits(), pose.snow_coverage_code), (0x3F7E_FF00, 254));
    }

    #[test]
    fn joint_translations_requantize_all_channels_in_biased_code_space() {
        let (a, mut b) = (auxiliary_pose(), auxiliary_pose());
        let step = 2.0 / 512.0;
        b.translations.fill([step, -step, 3.0 * step]);
        let pose = GhostPose::blend(&a, &b, 0.5);
        assert!(pose.translations.iter().all(|p| *p == [0.0, -step, step]));
        b.trajectory_position = [step, -step, 3.0 * step];
        assert_eq!(GhostPose::blend(&a, &b, 0.5).trajectory_position, [step / 2.0, -step / 2.0, 1.5 * step]);
    }

    #[test]
    fn joint_translation_grid_endpoints_and_vector_wrap() {
        let (mut a, mut b) = (auxiliary_pose(), auxiliary_pose());
        a.translations.fill([-2.0, 0.0, 511.0 / 256.0]);
        b.translations.fill([0.75, -0.75, 0.5]);
        assert_eq!(GhostPose::blend(&a, &b, 0.0).translations, a.translations);
        assert_eq!(GhostPose::blend(&a, &b, 1.0).translations, b.translations);
        let wrapped = ghost::unpack_vector(ghost::pack_vector([-2.0, 0.0, 2.0], [2.0; 3]), [2.0; 3]);
        assert_eq!(wrapped, [-2.0, 0.0, -2.0]);
    }

    #[test]
    fn auxiliary_velocity_repacks_blended_direction_and_length() {
        let velocity = |a: [f32; 3], b: [f32; 3], u: f32| {
            let (mut pa, mut pb) = (auxiliary_pose(), auxiliary_pose());
            (pa.velocity, pb.velocity) = (a, b);
            GhostPose::blend(&pa, &pb, u).velocity
        };
        assert_eq!(velocity([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], 0.5), [0.0; 3]);
        let out = velocity([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 0.5);
        assert!(out[0] > 0.498 && out[0] < 0.5);
        assert_eq!(out[0], out[1]);
        assert_eq!(out[2], 0.0);
        let range = ghost::unpack_half(0x3c01);
        assert_eq!(velocity([1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.0), [511.0 * range / 512.0, 0.0, 0.0]);
        let (mut a, mut b) = (auxiliary_pose(), auxiliary_pose());
        a.classic_rig = true;
        b.classic_rig = false;
        assert!(GhostPose::blend(&a, &b, 1.0).classic_rig);
    }

    #[test]
    fn the_blended_velocity_word_and_ground_normal() {
        let (mut a, mut b) = (auxiliary_pose(), auxiliary_pose());
        (a.velocity_code, b.velocity_code) = (0x4000_0000, 0x8000_0000);
        let word = GhostPose::blend(&a, &b, 0.25).velocity_code;
        assert_eq!(word, 0xC000_0000 | ghost::pack_vector([0.0; 3], [0.0; 3]));
        b.velocity_code = 0;
        assert_eq!(GhostPose::blend(&a, &b, 0.75).velocity_code & 0xC000_0000, 0x4000_0000);
        let step = 2.0 / 512.0;
        (a.ground_normal, b.ground_normal) = ([0.0, 1.0, 0.0], [2.0 * step, 1.0 - 2.0 * step, -step]);
        assert_eq!(GhostPose::blend(&a, &b, 0.5).ground_normal, [step, 1.0 - step, -step]);
        let mut block = PoseBlock::parse(&[0; ssx_formats::ghost::POSE_BLOCK_SIZE]).unwrap();
        (block.ground_normal, block.velocity) = ((512 << 20) | (768 << 10) | 512, 0xC000_0000 | (600 << 20));
        let pose = GhostPose::of(&block);
        assert_eq!((pose.ground_normal, pose.velocity_code), ([0.0, 1.0, 0.0], 0xC000_0000 | (600 << 20)));
    }

    #[test]
    fn tints() {
        let gold = tint_rgba(EXPLORE_GHOST_TINT);
        assert!((gold[0] - 243.0 / 255.0).abs() < 1e-6 && (gold[1] - 184.0 / 255.0).abs() < 1e-6);
        assert!((gold[2] - 5.0 / 255.0).abs() < 1e-6 && gold[3] == 1.0);
        assert_eq!(tint_rgba(SPAWN_TINT)[0], 40.0 / 255.0);
    }

    #[test]
    fn blend_takes_the_short_way() {
        let a = [0.0, 0.0, 0.0, 1.0];
        let b = [0.0, -0.382_683_43, 0.0, -0.923_879_5];
        let q = ghost::blend_rotation(a, b, 1.0);
        assert!((q[1] - 0.382_683_43).abs() < 1e-6 && (q[3] - 0.923_879_5).abs() < 1e-6);
    }

    #[test]
    fn blended_flags() {
        let pose = |flags| GhostPose {
            trajectory_rotation: [0.0, 0.0, 0.0, 1.0],
            trajectory_position: [0.0; 3],
            rotations: [[0.0, 0.0, 0.0, 1.0]; 29],
            translations: [[0.0; 3]; 12],
            flags,
            classic_rig: false,
            velocity: [0.0; 3],
            velocity_code: 0,
            ground_normal: [0.0; 3],
            snow_spray_carving: [0.0; 3],
            snow_spray_speed: 0.0,
            landing_impact: 0.0,
            snow_coverage: 0.0,
            snow_coverage_code: 0,
        };
        let (a, b) = (pose(FLAG_GROUND_RAY), pose(FLAG_GROUND_RAY | FLAG_BOARD_PARTICLE));
        assert_eq!(GhostPose::blend(&a, &b, 0.49).flags, FLAG_GROUND_RAY);
        assert!(GhostPose::blend(&a, &b, 0.5).board_particle());
        assert_eq!(GhostPose::blend(&a, &pose(FLAG_BOARD_PARTICLE), 0.9).flags, FLAG_BOARD_PARTICLE);
    }

    pub(super) fn recording(times: &[f32], positions: &[[f32; 3]]) -> GhostFile {
        use ssx_formats::ghost::{POSE_BLOCK_SIZE, RECORDER_BUILD, RECORDER_STREAMS};
        let header = UserHeader { gamertag: "Probe".into(), gear_flags: 0, score: 1, build: RECORDER_BUILD };
        let mut file = GhostFile::empty(header, &RECORDER_STREAMS).unwrap();
        for (k, (&t, p)) in times.iter().zip(positions).enumerate() {
            let posi: Vec<u8> = p.iter().flat_map(|c| c.to_be_bytes()).collect();
            assert!(file.streams[0].push(t, &posi));
            assert!(file.streams[1].push(t, &[0; POSE_BLOCK_SIZE]));
            assert!(file.streams[2].push(t, &(k as f32).to_be_bytes()));
        }
        file
    }

    #[test]
    fn the_load_keeps_every_sample() {
        let p: Vec<[f32; 3]> = (0..5).map(|k| [k as f32, 100.0 - k as f32, 0.0]).collect();
        let r = GhostReplay::from_file(7, &recording(&[0.0, 2.0, 3.0, 1.0, 0.5], &p)).unwrap();
        assert_eq!((r.posi.samples.as_slice(), r.scor.samples.as_slice()), (&p[..], &[0.0, 1.0, 2.0, 3.0, 4.0][..]));
        assert!(r.posi.times[3] == 1.0 && r.gmpy.samples.len() == 5);
        assert_eq!((r.duration(), r.first_position()), (3.0, p[0]));
        let nan = Track { times: vec![0.0, f32::NAN, 1.0], samples: vec![0.0; 3] };
        assert_eq!(nan.end_time(), f32::INFINITY);
    }

    #[test]
    fn a_hostile_replay_is_refused_at_load() {
        let p: Vec<[f32; 3]> = (0..5).map(|k| [k as f32, 100.0 - k as f32, 0.0]).collect();
        let times = [0.0, 0.5, 1.0, 1.5, 2.0];
        assert!(GhostReplay::from_file(7, &recording(&times, &p)).is_ok());
        let pose = |trajectory: [f32; 3]| {
            let mut b = PoseBlock::parse(&[0; ssx_formats::ghost::POSE_BLOCK_SIZE]).unwrap();
            (b.trajectory_rotation, b.trajectory_position, b.pose_weight) = ([0.0, 0.0, 0.0, 1.0], trajectory, 1.0);
            b.to_bytes()
        };
        let with_block = |trajectory: [f32; 3]| {
            let mut f = recording(&times, &p);
            let at = 2 * ssx_formats::ghost::POSE_BLOCK_SIZE;
            f.streams[1].data[at..at + ssx_formats::ghost::POSE_BLOCK_SIZE].copy_from_slice(&pose(trajectory));
            f
        };
        let mut infinite_time = recording(&times, &p);
        infinite_time.streams[1].times[3] = f32::INFINITY;
        let cases = [
            ("a NaN trajectory", with_block([f32::NAN; 3]), "a pose block's trajectory is"),
            ("a huge trajectory", with_block([3e38, -3e38, 3e38]), "a pose block's trajectory is"),
            ("a +inf GMPY time", infinite_time, "a sample time is inf"),
            ("a NaN POSI time", recording(&[0.0, 0.5, f32::NAN, 1.5, 2.0], &p), "a sample time is NaN"),
            ("a negative time", recording(&[-0.5, 0.5, 1.0, 1.5, 2.0], &p), "a sample time is -0.5"),
        ];
        let dir = std::env::temp_dir().join(format!("ssx-ghost-hostile-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, file, why) in cases {
            let e = format!("{:#}", GhostReplay::from_file(9, &file).expect_err(name));
            assert!(e.starts_with("ghost 9: ") && e.contains(why), "{name}: {e}");
            let path = dir.join("9.bin");
            std::fs::write(&path, ssx_formats::ghost::compress(&file.write().unwrap()).unwrap()).unwrap();
            assert!(GhostReplay::from_file(9, &read_replay(&path).unwrap()).is_err(), "{name}: from its file");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_load_refuses_what_the_window_cannot_hold() {
        let p = [[0.0; 3]; 2];
        let mut file = recording(&[0.0, 1.0], &p);
        let s = &mut file.streams[2];
        (s.element_size, s.data) = (0x125, vec![0; 2 * 0x125]);
        let e = format!("{:#}", GhostReplay::from_file(7, &file).unwrap_err());
        assert!(e.contains("SCOR elements of 293 bytes"), "{e}");
        file.streams[2].element_size = 0x124;
        assert!(GhostReplay::from_file(7, &file).is_err(), "SCOR's elements are 4 bytes");
        let mut file = recording(&[0.0, 1.0], &p);
        file.streams.remove(1);
        assert!(GhostReplay::from_file(7, &file).is_err(), "no GMPY");
        let e = format!("{:#}", GhostReplay::from_file(7, &recording(&[], &[])).unwrap_err());
        assert!(e.contains("without samples"), "{e}");
    }
}
