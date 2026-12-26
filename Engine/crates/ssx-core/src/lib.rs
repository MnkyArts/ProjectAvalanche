pub mod build;
pub mod eastl;
pub mod install;
pub mod layout;
pub mod master;
pub mod mods;
pub mod name;
pub mod output;
pub mod print;
pub mod ridernet;
pub mod self_check;
pub mod text;

pub use master::OFFICIAL_MASTER;
pub use mods::{MODS_INDEX_PUBLIC_KEY, MODS_INDEX_SIGNATURE_URL, MODS_INDEX_URL, MODS_MEDIA_BASE};

pub const WORLD_UP: [f32; 3] = [0.0, 1.0, 0.0];

// PORT(choice): 2^17 m, the bound of the port's maps and session samples, from the 8 mm collision grid in f32; every
// coordinate of the disc's worlds lies within (the farthest 73 044 m); the console had no maps and no bound.
pub const WORLD_EXTENT_M: f32 = 131_072.0;

// PORT(choice): 2^18 m, the bound `ssx_gameplay::pose_rules::MAX_COORDINATE_M` holds a session's samples to: a ghost's
// samples are the same rider's (the recorder's `GMPY` element is the rider's pose block, `PoseBlock::record`; `POSI`
// its position), and a ride reaches past its world's edge (the map's points lie within 2^17 m) by no measured length.
// The disc's 727 ghosts reach 3 338.3 m (329 230 samples, `POSI` and `GMPY` alike). Beyond about 1.7e38 the
// playback's lerp `a + (b − a)·u` overflows to ±∞ (rnhostile10, finding 4). The console has no bound.
pub const MAX_GHOST_COORDINATE: f32 = 2.0 * WORLD_EXTENT_M;
