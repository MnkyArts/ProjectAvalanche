#[cfg(feature = "pipeline")]
pub mod actors;
#[cfg(feature = "pipeline")]
mod anim;
pub mod app_folder;
#[cfg(feature = "pipeline")]
mod audio;
#[cfg(feature = "pipeline")]
pub mod career;
#[cfg(feature = "pipeline")]
pub mod content;
pub use ssx_rules::data_roots;
#[cfg(test)]
pub(crate) static OVERLAY_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
mod disc;
pub use ssx_config::{display, port_options, settings_file};
#[cfg(feature = "pipeline")]
pub use ssx_config::{mod_menus, mods_told};
#[cfg(feature = "pipeline")]
mod effects;
#[cfg(feature = "pipeline")]
mod landscape;
#[cfg(feature = "pipeline")]
pub mod profiles;
#[cfg(feature = "pipeline")]
mod soundtrack;
#[cfg(feature = "pipeline")]
pub mod track;
#[cfg(feature = "pipeline")]
mod vaults;

#[cfg(feature = "pipeline")]
pub use actors::{character, ghosts, helicopter, nis};
#[cfg(feature = "pipeline")]
pub use anim::{
    anim_clip, anim_db, anim_eval, anim_graph, anim_leaf, anim_pose, anim_rigops, anim_space, face_poser, rig_anim,
    rigamate, tags,
};
#[cfg(feature = "pipeline")]
pub use audio::{
    sfx, sfx_aems, sfx_avalanche, sfx_bus, sfx_dsp, sfx_dsp_remix, sfx_game, sfx_mixer, sfx_override, sfx_queue,
    sfx_stream, sfx_tuna,
};
#[cfg(feature = "pipeline")]
pub use disc::{copy, folder, owned};
pub use disc::{exe, setup, subset};
#[cfg(feature = "pipeline")]
pub use effects::{
    light_script, particle_script, particles, postfx, postfx_overlay, postfx_state, postfx_topogrid, shaders,
    texture_slots, track_particles,
};
#[cfg(feature = "pipeline")]
pub use landscape::{lod, subdiv, terrain, terrain_material, terrain_vertex};
#[cfg(feature = "pipeline")]
pub use soundtrack::{
    music, music_script, musicbox, pathfinder, pathfinder_events, remix, remix_runtime, score, track_override,
};
#[cfg(feature = "pipeline")]
pub use track::{
    avalanche_entities, object_collision, object_mesh, texture, track_lighting, track_lights, track_objects,
};
#[cfg(feature = "pipeline")]
pub use vaults::{vault, vault_db};
