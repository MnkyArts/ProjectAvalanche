mod app_dir;
pub mod board_glow;
pub mod build;
pub mod custom_boards;
pub mod custom_suits;
pub mod icon_studio;
pub mod install;
pub mod lag;
pub mod layout;
pub mod let_go;
pub mod master;
pub mod mods;
pub mod name;
pub mod output;
pub mod package_features;
pub mod pad_style;
pub mod print;
pub mod rider_showcase;
pub mod screen_look;
pub mod self_check;
pub mod suit_colours;
pub mod text;

pub use app_dir::{app_dir, set_app_dir};
pub use master::OFFICIAL_MASTER;
pub use mods::{MODS_INDEX_PUBLIC_KEY, MODS_INDEX_SIGNATURE_URL, MODS_INDEX_URL, MODS_MEDIA_BASE};

pub const WORLD_UP: [f32; 3] = [0.0, 1.0, 0.0];

// PORT(choice): 2^17 m, the bound of the port's maps and session samples, from the 8 mm collision grid in f32; every
// coordinate of the disc's worlds lies within (the farthest 73 044 m); the console had no maps and no bound.
pub const WORLD_EXTENT_M: f32 = 131_072.0;
