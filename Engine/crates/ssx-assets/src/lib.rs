#[cfg(feature = "pipeline")]
mod actors;
#[cfg(feature = "pipeline")]
mod anim;
pub mod app_folder;
#[cfg(feature = "pipeline")]
pub mod career;
#[cfg(feature = "pipeline")]
pub mod content;
#[cfg(feature = "pipeline")]
pub mod export_index;
pub use ssx_rules::data_roots;
#[cfg(test)]
pub(crate) static OVERLAY_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
mod disc;
#[cfg(feature = "pipeline")]
mod effects;
#[cfg(feature = "pipeline")]
mod landscape;
pub mod launcher_start;
#[cfg(feature = "pipeline")]
pub mod profiles;
#[cfg(feature = "pipeline")]
pub mod sfx;
#[cfg(feature = "pipeline")]
pub mod song_info;
#[cfg(feature = "pipeline")]
mod track;
#[cfg(feature = "pipeline")]
mod vaults;
#[cfg(feature = "pipeline")]
pub mod web_drops;

#[cfg(feature = "pipeline")]
pub use actors::{character, ghosts, helicopter, nis};
#[cfg(feature = "pipeline")]
pub use anim::{
    anim_clip, anim_db, anim_eval, anim_graph, anim_leaf, anim_pose, anim_rigops, anim_space, face_poser, rig_anim,
    rigamate, tags,
};
#[cfg(feature = "pipeline")]
pub use disc::{copy, folder, owned, title_data};
pub use disc::{exe, setup, subset};
#[cfg(feature = "pipeline")]
pub use effects::{
    light_script, particle_script, particles, postfx, postfx_overlay, postfx_state, postfx_topogrid, shaders,
    texture_slots, track_particles,
};
#[cfg(feature = "pipeline")]
pub use landscape::{lod, subdiv, terrain, terrain_material, terrain_vertex};
#[cfg(feature = "pipeline")]
pub use track::{
    avalanche_entities, object_collision, object_mesh, texture, track_lighting, track_lights, track_objects,
};
#[cfg(feature = "pipeline")]
pub use vaults::{vault, vault_db};
