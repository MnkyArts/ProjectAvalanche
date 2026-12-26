use std::path::Path;

use anyhow::Result;

fn manifest(name: &str, family: &str, shaders: &str, entries: &str) -> String {
    format!(
        r#"# The manifest of the package "{name}" (Project Avalanche). Every key: https://github.com/MnkyArts/ProjectAvalanche/wiki/Resource-Packages
# Its shaders: https://github.com/MnkyArts/ProjectAvalanche/wiki/Skies-Lighting-and-Shaders
# Check it with `ssx-assets mod check <folder>`, pack it with `ssx-assets mod pack <folder>`.

[resource]
name = "{name}"
version = "0.1.0"
title = "{name}"
authors = []
description = ""
api = 1
type = "mod"
priority = 0

# GPU code: a shader hook of the {family} family (WGSL). Declared here, so the Mods page says "contains GPU code";
# a server refuses a package with shader code (client mods only).
[shaders]
{shaders}
{entries}"#
    )
}

const FILES: &str = r#"files = ["shaders/*.wgsl"]"#;

fn write(root: &Path, manifest: String, files: &[(&str, &str)]) -> Result<()> {
    std::fs::write(root.join(ssx_content::manifest::MANIFEST_FILE), manifest)?;
    for (path, text) in files {
        let path = root.join(path);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, text)?;
    }
    Ok(())
}

pub(super) fn terrain(root: &Path, name: &str) -> Result<()> {
    let entries = r#"
# Draw the disc's terrain material through the hook (the Rockies' slopes): the terrain family names a hook only, its
# textures and numbers stay the disc material's.
[override]
"ssx:material/terrain_rock_rockies_mat" = "materials/ice_rock.toml"
"#;
    let material = r#"# A terrain material with a shader hook (https://github.com/MnkyArts/ProjectAvalanche/wiki/Skies-Lighting-and-Shaders).
family = "terrain"
effect = "terrain_default"
# the hook module: its `surface` runs inside the terrain's shader, before its lighting and fog
shader = "shaders/ice.wgsl"
"#;
    let files = [("materials/ice_rock.toml", material), ("shaders/ice.wgsl", ssx_content::shader::TERRAIN_TEMPLATE)];
    write(root, manifest(name, "terrain", FILES, entries), &files)
}

pub(super) fn midground(root: &Path, name: &str) -> Result<()> {
    let entries = r#"
# Draw the Rockies' mountains through the hook: a mid-ground material gives all six textures, the tiles and snowBias.
[override]
"ssx:material/mg_mt_rockies_mat" = "materials/dusk_mountains.toml"
"#;
    let material = r#"# A mid-ground material with a shader hook (https://github.com/MnkyArts/ProjectAvalanche/wiki/Skies-Lighting-and-Shaders).
# The textures and numbers are the game's own for the Rockies (`ssx-assets content export ssx:material/mg_mt_rockies_mat`).
family = "midground"
effect = "terrain_midground"
# the hook module: its `surface` and `vertex_offset` (both optional) run inside the mid-ground's shader
shader = "shaders/dusk.wgsl"

[textures]
# the mask's red, green and blue pick the red, green and snow channels over the base channel
maskTexture = "ssx:texture/worlds/textures/mg_mt_rockies_diff"
baseChannelTexture = "ssx:texture/worlds/textures/mg_mt_rocksnow02_diff"
redChannelTexture = "ssx:texture/worlds/textures/mg_mt_trees"
greenChannelTexture = "ssx:texture/worlds/textures/fg_mt_snow_a_diff"
ambOcclusionTexture = "ssx:texture/worlds/textures/default_white"
normalTexture = "ssx:texture/worlds/textures/mg_mt_rockies_norm"

[parameters]
baseChannelTile = [20.0, 20.0]
redChannelTile = [60.0, 60.0]
greenChannelTile = [20.0, 20.0]
aoTile = [1.0, 1.0]
snowBias = 0.0
"#;
    let files =
        [("materials/dusk_mountains.toml", material), ("shaders/dusk.wgsl", ssx_content::shader::MIDGROUND_TEMPLATE)];
    write(root, manifest(name, "mid-ground", FILES, entries), &files)
}

pub(super) fn particles(root: &Path, name: &str) -> Result<()> {
    let entries = r#"
# The board's carve spray on packed snow drawn through the hook: a patch that names only the hook leaves the system
# as it is.
[patch]
"ssx:particles/fx/lynx/fx_spray_carve_packed" = "particles/spray_carve.toml"
"#;
    let patch = r#"# A patch of a particle system that names its shader hook (https://github.com/MnkyArts/ProjectAvalanche/wiki/Skies-Lighting-and-Shaders).
shader = "shaders/warm.wgsl"
"#;
    let files = [("particles/spray_carve.toml", patch), ("shaders/warm.wgsl", ssx_content::shader::PARTICLES_TEMPLATE)];
    write(root, manifest(name, "particles", FILES, entries), &files)
}

pub(super) fn post(root: &Path, name: &str) -> Result<()> {
    let entries = r#"
# The sunny day's picture through the hook: the drop's post-FX preset names it, each preset its own.
[patch]
"ssx:postfx/day_sunny_postfx" = "postfx/day_sunny.toml"
"#;
    let patch = r#"# A patch of a post-FX preset that names its shader hook (https://github.com/MnkyArts/ProjectAvalanche/wiki/Skies-Lighting-and-Shaders).
shader = "shaders/grade.wgsl"
"#;
    let files = [("postfx/day_sunny.toml", patch), ("shaders/grade.wgsl", ssx_content::shader::POST_TEMPLATE)];
    write(root, manifest(name, "post", FILES, entries), &files)
}

pub(super) fn ui(root: &Path, name: &str) -> Result<()> {
    let shaders = r#"files = ["shaders/*.wgsl"]
# the UI's hook: the menus' and the HUD's fills draw through it (one package's: the strongest client mod's)
ui = "shaders/ice_ui.wgsl""#;
    let files = [("shaders/ice_ui.wgsl", ssx_content::shader::UI_TEMPLATE)];
    write(root, manifest(name, "UI", shaders, ""), &files)
}

pub(super) fn ghost(root: &Path, name: &str) -> Result<()> {
    let entries = r#"
# Draw the rival ghosts' hologram through the hook: the ghost family names a hook only, its textures and numbers stay
# the disc material's.
[override]
"ssx:material/ghost_character_mat" = "materials/ember_ghost.toml"
"#;
    let material = r#"# A ghost material with a shader hook (https://github.com/MnkyArts/ProjectAvalanche/wiki/Skies-Lighting-and-Shaders).
family = "ghost"
effect = "player_ghost"
# the hook module: its `surface` runs inside the hologram's shader, before the glitch and the racer's tint and fade
shader = "shaders/ember.wgsl"
"#;
    let files = [("materials/ember_ghost.toml", material), ("shaders/ember.wgsl", ssx_content::shader::GHOST_TEMPLATE)];
    write(root, manifest(name, "ghost", FILES, entries), &files)
}

pub(super) fn geotag(root: &Path, name: &str) -> Result<()> {
    let entries = r#"
# Draw the geotags of the three tiers through the hook: the geotag family names a hook only, each tier's textures and
# numbers stay its disc material's.
[override]
"ssx:material/geotag_tier1_sphere_mat" = "materials/gold_geotag.toml"
"ssx:material/geotag_tier2_sphere_mat" = "materials/gold_geotag.toml"
"ssx:material/geotag_tier3_sphere_mat" = "materials/gold_geotag.toml"
"#;
    let material = r#"# A geotag material with a shader hook (https://github.com/MnkyArts/ProjectAvalanche/wiki/Skies-Lighting-and-Shaders).
family = "geotag"
effect = "object_geotag"
# the hook module: its `surface` runs inside the geotags' shader, before the colour is added to the frame
shader = "shaders/gold.wgsl"
"#;
    let files = [("materials/gold_geotag.toml", material), ("shaders/gold.wgsl", ssx_content::shader::GEOTAG_TEMPLATE)];
    write(root, manifest(name, "geotag", FILES, entries), &files)
}

pub(super) fn ribbon(root: &Path, name: &str) -> Result<()> {
    let shaders = r#"files = ["shaders/*.wgsl"]
# the trails' hook: every racer's trail draws through it (one package's: the strongest client mod's)
ribbon = "shaders/pulse_trail.wgsl""#;
    let files = [("shaders/pulse_trail.wgsl", ssx_content::shader::RIBBON_TEMPLATE)];
    write(root, manifest(name, "ribbon", shaders, ""), &files)
}

pub(super) fn globe(root: &Path, name: &str) -> Result<()> {
    let entries = r#"
# Draw the front end's earth through the hook: the globe family names a hook only, its textures and numbers stay the
# disc material's (the halo's material, fe_globe_halo_mat, may name one too).
[override]
"ssx:material/fe_globe_earth_mat" = "materials/city_lights.toml"
"#;
    let material = r#"# A globe material with a shader hook (https://github.com/MnkyArts/ProjectAvalanche/wiki/Skies-Lighting-and-Shaders).
family = "globe"
effect = "globe_default"
# the hook module: its `surface` runs inside the earth's shader, before its light and its atmosphere
shader = "shaders/city_lights.wgsl"
"#;
    let files =
        [("materials/city_lights.toml", material), ("shaders/city_lights.wgsl", ssx_content::shader::GLOBE_TEMPLATE)];
    write(root, manifest(name, "globe", FILES, entries), &files)
}
