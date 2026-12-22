//! A port addition (the HD Icons mod): the equipment's icons rendered from the 3-D models. As the menus load
//! an icon they ask for it (`ssx_core::icon_studio`); one drawn before is read from disk at once, else its piece of gear
//! is put on its rider out of sight and photographed, once, and kept on disk (`RenderedIcons` beside the game's data):
//!
//! 1. the rider, dressed in that piece, is loaded (on a thread of its own) and stands in the idle, on a render layer
//!    of its own (no other camera sees it); only the piece shows (a suit's top or bottom: the body in it). Some pieces
//!    are staged: the pads taken off and heaped, the oxygen mask set beside its tank, a wingsuit spread;
//! 2. two flat (orthographic) shots, from the front and from the side, find the piece's box in the world;
//! 3. a close shot looks at the part of the box that's wanted from an angle of its own, the camera moved in till that
//!    part just fits, at four times the icon's size;
//! 4. the shot's background (a key colour) becomes a plain gradient, and the picture is shrunk to the icon's size
//!    (smooth edges), saved, and handed to the menus, which show it in the original's place.
//!
//! A mod's or a geotag's icon (no model) is a picture drawn for it, the package's own (`icons/drawn`); an icon whose
//! piece doesn't show keeps its original. Nothing is asked for while the mod is off (`ssx_core::icon_studio::enabled`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{Camera, Camera3d, ClearColorConfig, RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::DebandDither;
use bevy::ecs::system::SystemParam;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::storage::ShaderBuffer;
use bevy::render::texture::GpuImage;
use bevy::render::view::Tonemapping;
use bevy::render::{Render, RenderApp, RenderSystems};
use ssx_core::icon_studio::{self as studio, RenderedIcon};
use ssx_ui::game::fe::equipment::showcase as sc;

use super::{GameUiRes, Shell, Stage};
use crate::render::lighting::game::GameLightAssets;
use crate::render::objects::foreground::ForegroundMaterial;
use crate::render::objects::material::ObjectMaterial;
use crate::rider::material::CharacterMaterial;
use crate::rider::skin::{self as rider_skin, LoadedRider, RiderRig};

/// The pictures' folder (beside the game's data); a new version of the framing starts a new folder.
const CACHE_DIR: &str = "RenderedIcons";
/// The baked icons: in a folder of their own beside the mods' (`BakedIcons`; not in the mod's folder: the mods'
/// loader turns a mod away whose files' names have a `~`, as the suits' icons' do), at half the rendered size (each
/// read as its menu loads it: quick to read, shown at the game's icon size).
const BAKED_DIR: &str = "BakedIcons";
/// Where they were baked first (in the mod's folder): moved out of it.
const BAKED_OLD: &str = "baked";
const BAKED_W: u32 = OUT_W / 2;
const BAKED_H: u32 = OUT_H / 2;
const CACHE_VERSION: &str = "v43";
/// The gear framed to match Mac's (ice axes, pads, oxygen, thermal packs): its own folder in the version's.
const GEAR_VERSION: &str = "gear3";
const OXYGEN_VERSION: &str = "oxygen7";
/// The pads and the thermal packs reframed since (Elise's, Moby's; the riders with no pads given another's): theirs.
const PACK_VERSION: &str = "gear4";
/// Kaori's thermal packs, framed higher since: theirs.
const KAORI_PACK_VERSION: &str = "gear7";
/// Elise's pads and packs, framed again since: theirs.
const ELISE_VERSION: &str = "gear6";
/// The riders' packs whose solar panels are set by hand: this far up the pack's body (its middle there in the icon).
const PANEL_AT: [(&str, f32); 9] = [
    ("mac_", 0.65),
    ("kaori_", 0.68),
    ("elise_", 0.42),
    ("eddie_", 0.65),
    ("dlceddie_", 0.65),
    ("dlcmac_", 0.65),
    ("travis_", 0.65),
    ("griff_", 0.75),
    ("tyler_", 0.62),
];
/// The packs set by hand (`PANEL_AT`) framed again since: theirs.
const PANEL_VERSION: &str = "gear8";
/// The pads framed smaller since (inside the menus' icon frame, which covers the picture's edges): theirs.
const PADS_VERSION: &str = "gear11";
/// Written in the baked icons' folder once the pads' baked pictures (the old framing) are cleared for that.
const PADS_REBAKED: &str = "pads-gear11.done";
/// The Eddies' packs turned since: theirs.
const EDDIE_PACK_VERSION: &str = "gear10";
/// The Eddies' packs turned this far to the left (the camera round to their right; radians).
const EDDIE_PACK_YAW: f32 = 0.7;
/// The reference rider (Mac, as the icon of his first ice axe has him): the others' pieces are shot as his are.
const REFERENCE_ICON: &str = "mac_iceaxe_0";
const REFERENCE_JOB: &str = "~reference";
/// The thermal pack's solar panel, found by its glow (its picture's glow mask) lit far past white for a flat shot.
const PANEL_GLOW: f32 = 1000.0;
/// The oxygen tank as Mac's icon has it (every rider's tank shot alike): its body this many times the icon's height
/// thick, lying at this angle (degrees up from the right), the middle of its top end here in the icon (fractions).
const TANK_THICK: f32 = 1.06;
const TANK_ANGLE: f32 = 38.0;
const TANK_END: (f32, f32) = (0.437, 0.293);
/// Griff's tank shown this much further right (of the icon's width).
const GRIFF_TANK_RIGHT: f32 = 0.12;
/// The render layer only the studio's camera sees.
const STUDIO_LAYER: usize = 11;
/// Where the rider stands (far from anything else).
const STUDIO_AT: Vec3 = Vec3::new(600.0, 0.0, 0.0);
/// As the showcase: the rider's origin raised so its feet stand on the floor.
const LIFT: f32 = 0.95;
/// The flat shots that find the piece: centred here (above the rider's feet), this many metres across, this many
/// pixels, from this far.
const FIND_CENTRE: Vec3 = Vec3::new(0.0, 1.0, 0.0);
const FIND_VIEW: f32 = 3.2;
const FIND_SIZE: u32 = 1024;
const FIND_DISTANCE: f32 = 6.0;
/// The close shot's field of view (the camera moved in till the part wanted fits).
const CLOSE_FOV: f32 = 0.5;
/// A suit's pictures: the chest to the knees about the waist (half the height shown, metres).
const SUIT_HALF_HEIGHT: f32 = 0.2;
/// The icon: the game's (84 x 48) six times over; the close shot four times that (shrunk, the edges smooth).
const OUT_W: u32 = 504;
const OUT_H: u32 = 288;
const SHOT_SCALE: u32 = 4;
/// Frames to wait for the rider's meshes and pictures to reach the GPU (a flat shot that finds nothing is tried
/// again: `FIND_TRIES`), and after the camera changes.
const SETTLE_FRAMES: u32 = 4;
const SHOT_FRAMES: u32 = 3;
/// A flat shot that finds nothing is tried again this many times (the pictures still loading).
const FIND_TRIES: u32 = 12;
/// The key colour (the shot's background) and the gradient put in its place (top, bottom): the riders' portraits'
/// grey and white (a cool grey at the top, near white lower down).
const KEY: [u8; 3] = [255, 0, 255];
const SKY_TOP: [f32; 3] = [122.0, 128.0, 137.0];
const SKY_BOTTOM: [f32; 3] = [200.0, 212.0, 218.0];
/// The camera's order (its own picture: nothing else drawn there).
const ORDER: isize = -20;
/// The riders' frame values (ambient occlusion in the open, glow): as the showcase writes them.
const FRAME_AO: f32 = 0.6;
const FRAME_GLOW: f32 = 1.0;
const BOARD_TYPE: usize = 0;
const WINGSUIT_TYPE: usize = 1;
const ICE_AXE_TYPE: usize = 2;
const PROTECTION_TYPE: usize = 3;
const THERMAL_TYPE: usize = 4;
const OXYGEN_TYPE: usize = 5;
const HEADLAMP_TYPE: usize = 6;
const GOGGLES_TYPE: usize = 7;
const JACKET_TYPE: usize = 12;
const PANTS_TYPE: usize = 13;

#[derive(Component)]
pub(crate) struct IconStudioCamera;

/// Shots asked of the render world (each read back from its picture) and those read.
static READS: Mutex<Vec<(u64, AssetId<Image>, UVec2)>> = Mutex::new(Vec::new());
static READ_BACK: Mutex<Vec<(u64, Vec<u8>)>> = Mutex::new(Vec::new());

/// The flat shots: from the front (looking down -z) and from the side (from +x, looking down -x).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(clippy::enum_variant_names)]
enum Side {
    Front,
    Side,
    /// The front again, the thermal pack's glow turned up (its solar panel).
    Panel,
}

enum Phase {
    Loading(Mutex<Receiver<Result<LoadedRider, String>>>),
    Settling(u32),
    Aiming(Side, u32),
    Finding(Side, u64),
    Closing(u32),
    Shooting(u64),
}

struct Job {
    name: String,
    slot: usize,
    phase: Phase,
    root: Option<Entity>,
    camera: Option<Entity>,
    rig: Option<RiderRig>,
    find: Handle<Image>,
    shot: Handle<Image>,
    tries: u32,
    started: f64,
    /// A glowing suit's piece: its glowing parts lit.
    glowing: bool,
    /// A board bought with a glow round its sides: its colour.
    edge: Option<ssx_core::board_glow::Glow>,
    /// A board drawn in a picture of the player's: the picture's file.
    texture: Option<String>,
    /// A suit in a look of the player's.
    suit: Option<ssx_core::custom_suits::Look>,
    /// The piece's place as the front shot found it (x0, y0, x1, y1 in the world).
    front: Option<[f32; 4]>,
    /// The hips' place (the world): a suit's pictures are centred on the waist.
    hips: Option<Vec3>,
    /// Diagnostic: the staged part's joints, logged once.
    logged: bool,
    /// The piece's box as found; which of the oxygen's angles is being shot (0: the icon's own).
    piece: Option<(Vec3, Vec3)>,
    variant: usize,
    /// The oxygen: how many meshes its part has.
    meshes: usize,
    /// The reference rider (Mac): its joints' turns kept, nothing shot.
    reference: bool,
    /// The piece's turn from Mac's (the world): the camera turned with it.
    turn: Option<Quat>,
    /// The thermal pack: the front shot's pixels, its glow's materials (and their glow, put back), and the solar
    /// panel's height (low, high: the world).
    front_pixels: Option<Vec<u8>>,
    glows: Vec<(Handle<CharacterMaterial>, Vec4)>,
    panel: Option<(f32, f32)>,
    /// The thermal pack's body (its straps left out): in the front's flat shot (fractions), and its height (the world).
    body_frac: Option<[f32; 4]>,
    body: Option<(f32, f32)>,
    /// The oxygen: shot again, the camera turned and zoomed to its tank (tried; done).
    zoomed: bool,
    zoom_ok: bool,
    /// The Custom Event Menus mod's shop (its jackets being picked): a suit's picture with its pants faint
    /// (`~fadepants`): shot whole, then its pants alone, then its jacket alone (`fade_stage` 0, 1, 2); where the whole
    /// shot shows the pants (it matches the pants alone there, closer than the jacket alone), faint over the sky. The
    /// whole shot and the pants' kept meanwhile.
    fade_pants: bool,
    fade_stage: u8,
    full: Option<Vec<u8>>,
    pants_px: Option<Vec<u8>>,
}

/// A faint pants' opacity (`~fadepants`).
const PANTS_FADE: f32 = 0.40;

/// A rider being loaded (on a thread of its own) for an icon to render after the one rendering: loading while that
/// one's shot, not after it.
struct Ahead {
    name: String,
    slot: usize,
    glowing: bool,
    edge: Option<ssx_core::board_glow::Glow>,
    texture: Option<String>,
    suit: Option<ssx_core::custom_suits::Look>,
    rx: Mutex<Receiver<Result<LoadedRider, String>>>,
    /// Asked for by the menus (its icon shown), not ahead of them.
    urgent: bool,
    reference: bool,
}

/// How many riders are loaded ahead of the one being shot.
const AHEAD: usize = 2;

#[derive(Resource, Default)]
#[allow(clippy::type_complexity)]
pub(super) struct IconStudio {
    /// The baked icons set up (their folder told the menus, those not baked yet baked on a thread).
    baked_set: bool,
    /// The icons baked in the mod's folder at first, moved out (once).
    old_baked_moved: bool,
    /// The icons queued only to be baked (every icon, up front): not shown (unless the menus ask for one meanwhile),
    /// not kept in the rendered icons' folder, baked alone.
    bake_only: HashSet<String>,
    queue: VecDeque<String>,
    job: Option<Job>,
    ahead: VecDeque<Ahead>,
    /// The icons the menus have loaded (shown), still to render: before those asked for ahead.
    urgent: HashSet<String>,
    /// The icons asked for ahead not on disk (read on a thread of their own), to render.
    misses: Option<(Mutex<Sender<String>>, Mutex<Receiver<String>>)>,
    next_ticket: u64,
    light: Option<GameLightAssets>,
    rendered: usize,
    /// Mac's joints' turns (the reference), and whether they've been looked for.
    reference: Option<HashMap<String, Quat>>,
    /// The icons shot from another rider's piece (a rider with no pads of his own: the retro riders' their own
    /// rider's, Tane's Mac's): the icon's name, the one it's shot as.
    stand_in: HashMap<String, String>,
    reference_tried: bool,
}

#[derive(SystemParam)]
pub(super) struct StudioAssets<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    images: ResMut<'w, Assets<Image>>,
    objects: ResMut<'w, Assets<ObjectMaterial>>,
    foreground: ResMut<'w, Assets<ForegroundMaterial>>,
    characters: ResMut<'w, Assets<CharacterMaterial>>,
    bindposes: ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
    buffers: ResMut<'w, Assets<ShaderBuffer>>,
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<IconStudio>().add_systems(Update, studio_system.after(super::showcase::showcase_system));
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app.add_systems(Render, read_shots.in_set(RenderSystems::Cleanup));
    }
}

/// The icons drawn by hand (the mods' and the geotags': they have no model): the package's own (`icons/drawn/*.png`).
fn drawn() -> &'static [(String, Vec<u8>)] {
    static DRAWN: std::sync::OnceLock<Vec<(String, Vec<u8>)>> = std::sync::OnceLock::new();
    DRAWN.get_or_init(|| {
        use ssx_core::package_features as features;
        let mut out: Vec<(String, Vec<u8>)> = NAMES
            .iter()
            .filter_map(|n| {
                let bytes = features::read(features::MODEL_ICONS, &format!("icons/drawn/{n}.png"))?;
                Some((n.to_string(), bytes))
            })
            .collect();
        out.sort();
        out
    })
}
const NAMES: &[&str] = &[
    "boost_balance",
    "boost_boost",
    "boost_coldprotect",
    "boost_damage",
    "boost_darkness",
    "boost_ice",
    "boost_initialboost",
    "boost_oxygen",
    "boost_points",
    "boost_rewinds",
    "boost_rewinds2",
    "boost_rewinds3",
    "boost_speed",
    "boost_tricky",
    "boost_ubertricks",
    "boost_whiteout",
    "boost_wingsuit",
    "geotag1",
    "geotag2",
    "geotag3",
];

fn cache_dir(shell: &Shell) -> PathBuf {
    let base = shell.big_root.parent().unwrap_or(&shell.big_root);
    base.join(CACHE_DIR).join(CACHE_VERSION)
}

/// The baked icons' folder (`BakedIcons`, beside `Mods`).
fn baked_dir(shell: &Shell) -> PathBuf {
    let base = shell.big_root.parent().unwrap_or(&shell.big_root);
    base.join(BAKED_DIR)
}

/// A PNG's (or a shipped WebP's) pixels (the game's reader, for the menus' baked icons).
fn decode_png(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let img = ::image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some((w, h, img.into_raw()))
}

/// An icon baked: its picture at the baked size, written to the baked folder (by its name).
fn bake_one(dir: &std::path::Path, name: &str, img: &::image::RgbaImage) {
    let small = if img.dimensions() == (BAKED_W, BAKED_H) {
        img.clone()
    } else {
        ::image::imageops::resize(img, BAKED_W, BAKED_H, ::image::imageops::FilterType::Lanczos3)
    };
    // (written whole, then put in place: never read half written)
    let file = dir.join(format!("{name}.png"));
    let part = dir.join(format!("{name}.png.part"));
    let saved = std::fs::create_dir_all(dir)
        .map_err(|e| e.to_string())
        .and_then(|_| small.save_with_format(&part, ::image::ImageFormat::Png).map_err(|e| e.to_string()))
        .and_then(|_| std::fs::rename(&part, &file).map_err(|e| e.to_string()));
    match saved {
        Ok(()) => studio::mark_baked(name),
        Err(e) => warn!("icon studio: baking {}: {e}", file.display()),
    }
}

/// The baked icons set up: the menus told their folder; every icon rendered so far (its current picture: the one its
/// name is kept in now, not an older framing's) and every one drawn by hand baked if it isn't yet (or its picture's
/// newer), on a thread of its own.
/// The icons baked first in the mod's own folder (which turned the mod away: a `~` in their names): moved out, to
/// their own folder (the mod loads again from the next run of the game).
fn move_old_baked(shell: &Shell) {
    let dir = baked_dir(shell);
    let base = shell.big_root.parent().unwrap_or(&shell.big_root);
    let old = base.join("Mods").join("hd-icons").join(BAKED_OLD);
    if old.is_dir() {
        let moved = if dir.exists() {
            std::fs::read_dir(&old)
                .map(|rd| {
                    for e in rd.flatten() {
                        let _ = std::fs::rename(e.path(), dir.join(e.file_name()));
                    }
                })
                .and_then(|_| std::fs::remove_dir_all(&old))
        } else {
            std::fs::rename(&old, &dir)
        };
        match moved {
            Ok(()) => info!("icon studio: the baked icons moved out of the mod's folder, to {}", dir.display()),
            Err(e) => warn!("icon studio: moving {} to {}: {e}", old.display(), dir.display()),
        }
    }
}

fn bake_all(shell: &Shell) {
    let dir = baked_dir(shell);
    // (the pads' pictures of the old framing cleared once, before the baked ones are listed: they're rendered again as
    // the menus ask for them)
    if !dir.join(PADS_REBAKED).exists() {
        let mut cleared = 0;
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                if name.contains("_armor_") && name.ends_with(".png") && std::fs::remove_file(e.path()).is_ok() {
                    cleared += 1;
                }
            }
        }
        let _ = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(PADS_REBAKED), b""));
        info!("icon studio: the pads framed anew: {cleared} baked pictures cleared");
    }
    studio::set_baked(dir.clone(), decode_png);
    let cache = cache_dir(shell);
    let pack = studio::pack();
    let spawned = std::thread::Builder::new().name("icons bake".into()).spawn(move || {
        // (the icons the mod ships, first: from then on the menus show them at once, never rendered here)
        if let Some(pack) = pack {
            unpack_shipped(&dir, &pack);
        }
        // (listed here, off the game's thread: there can be tens of thousands, seconds its first picture waited for)
        // (the rendered icons' current pictures: every PNG in the cache whose name keeps its picture there)
        let mut found: Vec<(String, PathBuf)> = Vec::new();
        let mut walk = vec![cache.clone()];
        while let Some(d) = walk.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk.push(p);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("png"))
                    && let Some(name) = p.file_stem().and_then(|s| s.to_str()).map(str::to_ascii_lowercase)
                    && cache_file_in(&cache, &name) == p
                {
                    found.push((name, p));
                }
            }
        }
        info!("icon studio: baking: {} rendered icons, {} drawn, into {}", found.len(), drawn().len(), dir.display());
        let modified = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let mut baked = 0;
        for (name, src) in found {
            let out = dir.join(format!("{name}.png"));
            if modified(&out).is_some_and(|o| modified(&src).is_some_and(|s| o >= s)) {
                continue;
            }
            if let Ok(img) = ::image::open(&src) {
                bake_one(&dir, &name, &img.to_rgba8());
                baked += 1;
            }
        }
        for (name, bytes) in drawn() {
            if dir.join(format!("{name}.png")).is_file() {
                continue;
            }
            if let Ok(img) = ::image::load_from_memory(bytes) {
                bake_one(&dir, name, &img.to_rgba8());
                baked += 1;
            }
        }
        info!("icon studio: baking done: {baked} icons baked");
    });
    if let Err(e) = spawned {
        warn!("icon studio: baking: {e}");
    }
}

/// The pack's first line (the format), then each icon: its name's length (2 bytes, little-endian), its name, its
/// picture's length (4 bytes) and its picture (a WebP of the baked size).
const PACK_MAGIC: &[u8] = b"SSXICONPACK1\n";

/// The icons the Enhanced Menus mod ships made beforehand (its `icons/hd-icons.pack`, made from the icons rendered as
/// the menus render them): each one not baked here yet written to the baked folder as it is (a WebP), once a copy of
/// the pack (a mark of its size and time left beside them). One baked here is kept: it's this game's own.
fn unpack_shipped(dir: &std::path::Path, pack: &std::path::Path) {
    let Ok(meta) = std::fs::metadata(pack) else { return };
    let time =
        meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let mark = dir.join(format!("pack-{}-{time}.done", meta.len()));
    if mark.is_file() {
        return;
    }
    let bytes = match std::fs::read(pack) {
        Ok(b) => b,
        Err(e) => return warn!("icon studio: the shipped icons: reading {}: {e}", pack.display()),
    };
    let Some(mut rest) = bytes.strip_prefix(PACK_MAGIC) else {
        return warn!("icon studio: the shipped icons: {} isn't an icon pack", pack.display());
    };
    if let Err(e) = std::fs::create_dir_all(dir) {
        return warn!("icon studio: the shipped icons: {}: {e}", dir.display());
    }
    let (mut written, mut kept) = (0, 0);
    fn take<'a>(n: usize, rest: &mut &'a [u8]) -> Option<&'a [u8]> {
        let (a, b) = (rest.get(..n)?, rest.get(n..)?);
        *rest = b;
        Some(a)
    }
    while !rest.is_empty() {
        let entry = (|| {
            let len = u16::from_le_bytes(take(2, &mut rest)?.try_into().ok()?) as usize;
            let name = std::str::from_utf8(take(len, &mut rest)?).ok()?.to_ascii_lowercase();
            let len = u32::from_le_bytes(take(4, &mut rest)?.try_into().ok()?) as usize;
            Some((name, take(len, &mut rest)?))
        })();
        let Some((name, picture)) = entry else {
            return warn!("icon studio: the shipped icons: {} ends part way through an icon", pack.display());
        };
        // (a plain file name only)
        if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
            continue;
        }
        if studio::baked_file(&name).is_some() {
            kept += 1;
            continue;
        }
        // (written whole, then put in place: never read half written)
        let file = dir.join(format!("{name}.webp"));
        let part = dir.join(format!("{name}.webp.part"));
        match std::fs::write(&part, picture).and_then(|_| std::fs::rename(&part, &file)) {
            Ok(()) => {
                studio::mark_shipped(&name);
                written += 1;
            }
            Err(e) => return warn!("icon studio: the shipped icons: writing {}: {e}", file.display()),
        }
    }
    // (the mark of this pack only: an older pack's dropped)
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with("pack-") && n.ends_with(".done") {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let _ = std::fs::write(&mark, b"");
    info!("icon studio: the shipped icons: {written} unpacked, {kept} baked here already, from {}", pack.display());
}

fn cache_file(shell: &Shell, name: &str) -> PathBuf {
    cache_file_in(&cache_dir(shell), name)
}

fn cache_file_in(cache: &std::path::Path, name: &str) -> PathBuf {
    // (the ice axes, pads, oxygen tanks and thermal packs: framed anew (matched to Mac's), in a folder of their own)
    let base = name.split('~').next().unwrap_or(name);
    let regear = ["_iceaxe_", "_armor_", "_oxygen_", "_thermal_"].iter().any(|k| base.contains(k));
    // (the oxygen tanks reframed since (Kaori's): a folder of their own)
    let dir = if base.contains("_armor_") {
        cache.join(PADS_VERSION)
    } else if base.starts_with("elise_thermal_") {
        cache.join(ELISE_VERSION)
    } else if base.starts_with("eddie_thermal_") || base.starts_with("dlceddie_thermal_") {
        cache.join(EDDIE_PACK_VERSION)
    } else if base.contains("_thermal_")
        && ["mac_", "eddie_", "dlceddie_", "dlcmac_", "travis_", "griff_", "tyler_"].iter().any(|r| base.starts_with(r))
    {
        cache.join(PANEL_VERSION)
    } else if base.starts_with("kaori_thermal_") {
        cache.join(KAORI_PACK_VERSION)
    } else if base.contains("_oxygen_") {
        cache.join(OXYGEN_VERSION)
    } else if base.contains("_armor_") || base.contains("_thermal_") {
        cache.join(PACK_VERSION)
    } else if regear {
        cache.join(GEAR_VERSION)
    } else {
        cache.to_path_buf()
    };
    dir.join(format!("{name}.png"))
}

/// The pieces framed to match Mac's: how each turns with its rider (the joint it hangs on, whose turn from Mac's own
/// turns the camera with it).
fn anchor(gear: usize) -> Option<&'static str> {
    match gear {
        ICE_AXE_TYPE => Some("RightIceAxe"),
        PROTECTION_TYPE => Some("RightLeg"),
        OXYGEN_TYPE => Some("RM_PackMiddle_Jiggle"),
        _ => None,
    }
}

/// The joints whose turn is kept from Mac (the reference rider).
const ANCHORS: [&str; 3] = ["RightIceAxe", "RightLeg", "RM_PackMiddle_Jiggle"];

fn reference_file(shell: &Shell) -> PathBuf {
    cache_dir(shell).join(GEAR_VERSION).join("reference.txt")
}

fn read_reference(shell: &Shell) -> Option<HashMap<String, Quat>> {
    let text = std::fs::read_to_string(reference_file(shell)).ok()?;
    let mut out = HashMap::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let Some(name) = it.next() else { continue };
        let rest: Vec<f32> = it.filter_map(|v| v.parse().ok()).collect();
        if rest.len() == 4 {
            out.insert(name.to_string(), Quat::from_xyzw(rest[0], rest[1], rest[2], rest[3]).normalize());
        }
    }
    (!out.is_empty()).then_some(out)
}

fn write_reference(shell: &Shell, r: &HashMap<String, Quat>) {
    let file = reference_file(shell);
    let text: String = r.iter().map(|(n, q)| format!("{n} {} {} {} {}\n", q.x, q.y, q.z, q.w)).collect();
    let written = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&file, text));
    if let Err(e) = written {
        warn!("icon studio: {}: {e}", file.display());
    }
}

/// The slot names of a gear type's parts (as the rider's parts are named: `rider <slot>`).
fn item_slot(gear: usize) -> &'static str {
    match gear {
        BOARD_TYPE => "snowboard",
        WINGSUIT_TYPE => "wingsuit",
        ICE_AXE_TYPE => "iceaxe",
        PROTECTION_TYPE => "protection",
        THERMAL_TYPE => "thermal",
        OXYGEN_TYPE => "oxygentank",
        HEADLAMP_TYPE => "headlamp",
        GOGGLES_TYPE => "goggles",
        JACKET_TYPE => "jackets",
        PANTS_TYPE => "pants",
        _ => "",
    }
}

fn suit(gear: usize) -> bool {
    gear == JACKET_TYPE || gear == PANTS_TYPE
}

/// The rider turned from the camera (radians about up): the thermal pack's back (its solar panel) to the front; the
/// oxygen's tank turned round, its gauge (and the pouch) to the camera and to the light.
fn turned(gear: usize) -> f32 {
    match gear {
        THERMAL_TYPE => std::f32::consts::PI,
        // (round, and 10 degrees more: the pouch and the gauge flat to the camera)
        OXYGEN_TYPE => std::f32::consts::PI + 10f32.to_radians(),
        _ => 0.0,
    }
}

fn root_transform(gear: usize) -> Transform {
    Transform::from_translation(STUDIO_AT + Vec3::Y * LIFT).with_rotation(Quat::from_rotation_y(turned(gear)))
}

/// The riders' frame values: ambient occlusion, glow, and the wingsuit spread (1) or folded away (0).
pub(super) fn write_frame(buffers: &mut Assets<ShaderBuffer>, wings: bool) {
    if let Some(mut buffer) = buffers.get_mut(&crate::rider::material::RIDER_FRAME) {
        // (dynamic, the shadow point, the hologlitch: 48 bytes, as v0.4.2's shader reads them)
        let floats = [FRAME_AO, FRAME_GLOW, if wings { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let bytes: Vec<u8> = floats.iter().flat_map(|f| f.to_le_bytes()).collect();
        buffer.clear();
        buffer.extend_from_slice(&bytes);
    }
}

pub(super) fn target_image(w: u32, h: u32) -> Image {
    let extent = Extent3d { width: w, height: h, depth_or_array_layers: 1 };
    let mut image =
        Image::new_uninit(extent, TextureDimension::D2, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    image.texture_descriptor.usage =
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC;
    image
}

/// A flat shot's camera and projection.
fn find_camera(side: Side) -> (Transform, Projection) {
    let centre = STUDIO_AT + FIND_CENTRE;
    let from = match side {
        Side::Front | Side::Panel => Vec3::Z,
        Side::Side => Vec3::X,
    };
    let t = Transform::from_translation(centre + from * FIND_DISTANCE).looking_at(centre, Vec3::Y);
    let p = Projection::Orthographic(OrthographicProjection {
        scaling_mode: ScalingMode::Fixed { width: FIND_VIEW, height: FIND_VIEW },
        ..OrthographicProjection::default_3d()
    });
    (t, p)
}

#[allow(clippy::too_many_arguments)]
fn studio_system(
    mut st: ResMut<IconStudio>,
    shell: Res<Shell>,
    ui: Res<GameUiRes>,
    time: Res<Time<Real>>,
    mut commands: Commands,
    mut assets: StudioAssets,
    mut transforms: Query<&mut Transform>,
    mut cameras: StudioCameras,
    parts: Query<(Entity, &Name, &ChildOf)>,
    skins: Query<&SkinnedMesh>,
) {
    let _lag = ssx_core::lag::part(|| "icon studio");
    // The baked icons (once): the menus told where they are, and those rendered (or drawn by hand) not baked yet
    // baked, on a thread of their own.
    // (only with the model icons asked for: without them nothing's touched on disk)
    if !st.old_baked_moved && studio::enabled() {
        st.old_baked_moved = true;
        move_old_baked(&shell);
    }
    if !st.baked_set && studio::enabled() {
        st.baked_set = true;
        bake_all(&shell);
    }
    // (every icon the menus can show, listed once: those not rendered yet queued, behind any asked for; those
    // rendered already are baked from their pictures)
    let listed = studio::take_bake_list();
    if !listed.is_empty() {
        let mut n = 0;
        for name in listed {
            if drawn().iter().any(|(d, _)| *d == name)
                || cache_file(&shell, &name).is_file()
                || st.urgent.contains(&name)
                || st.bake_only.contains(&name)
            {
                continue;
            }
            st.bake_only.insert(name.clone());
            st.queue.push_back(name);
            n += 1;
        }
        if n > 0 {
            debug!("icon studio: baking up front: {n} icons to render (in the menus, behind those shown)");
        }
    }
    // The icons asked for: those drawn before (or drawn by hand), read from disk on a thread of their own (not here:
    // a list's worth decoded in a frame held the menus up); the others, queued to render, first.
    let mut urgent: Vec<String> = Vec::new();
    let mut reads: Vec<(String, PathBuf, bool)> = Vec::new();
    for name in studio::take_requests() {
        let file = cache_file(&shell, &name);
        if drawn().iter().any(|(n, _)| *n == name) || file.is_file() {
            st.urgent.insert(name.clone());
            reads.push((name, file, false));
            continue;
        }
        // (shown now: rendered next, before those asked for ahead)
        st.queue.retain(|q| *q != name);
        let busy = st.job.as_ref().is_some_and(|j| j.name == name);
        match st.ahead.iter_mut().find(|a| a.name == name) {
            Some(a) => a.urgent = true,
            None if !busy => urgent.push(name.clone()),
            None => {}
        }
        st.urgent.insert(name);
    }
    if !urgent.is_empty() {
        // (the riders loading for icons asked for ahead put back after them)
        let (keep, back): (Vec<Ahead>, Vec<Ahead>) = st.ahead.drain(..).partition(|a| a.urgent);
        st.ahead = keep.into();
        for a in back.into_iter().rev() {
            st.queue.push_front(a.name);
        }
        for name in urgent.into_iter().rev() {
            st.queue.push_front(name);
        }
    }
    // The icons a list will show, asked for ahead: read from disk on a thread of their own too (each handed to the
    // menus, to show as soon as its movie's loaded).
    // (at half their size: kept a while before shown, they're shown no larger than that)
    reads.extend(studio::take_prefetches().into_iter().map(|n| {
        let f = cache_file(&shell, &n);
        (n, f, true)
    }));
    if !reads.is_empty() {
        let (tx, _) = st.misses.get_or_insert_with(|| {
            let (tx, rx) = channel();
            (Mutex::new(tx), Mutex::new(rx))
        });
        if let Some(tx) = tx.get_mut().ok().map(|t| t.clone()) {
            let spawned = std::thread::Builder::new().name("icons read".into()).spawn(move || {
                for (name, file, small) in reads {
                    let bytes = drawn().iter().find(|(n, _)| *n == name).map(|(_, b)| b.as_slice());
                    let img = match bytes {
                        Some(b) => ::image::load_from_memory(b).ok(),
                        None if file.is_file() => ::image::open(&file).ok(),
                        None => None,
                    };
                    match img {
                        Some(img) => {
                            let mut img = img.to_rgba8();
                            if small && img.width() > 256 {
                                let (w, h) = (img.width() / 2, img.height() / 2);
                                img = ::image::imageops::resize(&img, w, h, ::image::imageops::FilterType::Triangle);
                            }
                            let (width, height) = img.dimensions();
                            studio::deliver(RenderedIcon { name, width, height, rgba: img.into_raw() });
                        }
                        None => {
                            if tx.send(name).is_err() {
                                return;
                            }
                        }
                    }
                }
            });
            if let Err(e) = spawned {
                warn!("icon studio: no thread to read the icons: {e}");
            }
        }
    }
    // (one that couldn't be read: rendered, if the menus show it; those asked for ahead are left to render when the
    // menus show them (rendering a whole list ahead kept the menus slow))
    let missed: Vec<String> = match st.misses.as_ref().and_then(|(_, rx)| rx.lock().ok()) {
        Some(rx) => rx.try_iter().collect(),
        None => Vec::new(),
    };
    for name in missed {
        let busy = st.job.as_ref().is_some_and(|j| j.name == name) || st.ahead.iter().any(|a| a.name == name);
        if st.urgent.contains(&name) && !busy && !st.queue.contains(&name) {
            st.queue.push_front(name);
        }
    }
    // (only in the menus, and the mod on: a run needs the GPU, and its world)
    if shell.stage != Stage::Menus || !ssx_core::icon_studio::enabled() {
        if let Some(job) = st.job.take() {
            finish(&mut commands, job, &mut assets);
        }
        return;
    }
    let now = time.elapsed_secs_f64();

    // A new job: the next icon with a model (its rider loaded ahead, if it is); and the riders of the next ones
    // loading meanwhile.
    if let Some(fe) = ui.0.fe.as_ref() {
        if st.job.is_none() {
            // (Mac's pose first, once: read from disk, else his rider loaded to take it)
            let mut reference = None;
            if !st.reference_tried && !st.queue.is_empty() {
                st.reference_tried = true;
                st.reference = read_reference(&shell);
                if st.reference.is_none() {
                    reference = start_reference(fe, &shell);
                }
            }
            let next = match reference {
                Some(a) => Some(a),
                None => match st.ahead.pop_front() {
                    Some(a) => Some(a),
                    None => start_load(&mut st, fe, &shell),
                },
            };
            if let Some(a) = next {
                let find = assets.images.add(target_image(FIND_SIZE, FIND_SIZE));
                let shot = assets.images.add(target_image(OUT_W * SHOT_SCALE, OUT_H * SHOT_SCALE));
                st.job = Some(Job {
                    fade_pants: a.name.contains("~fadepants"),
                    fade_stage: 0,
                    full: None,
                    pants_px: None,
                    name: a.name,
                    slot: a.slot,
                    phase: Phase::Loading(a.rx),
                    root: None,
                    camera: None,
                    rig: None,
                    find,
                    shot,
                    tries: 0,
                    started: now,
                    glowing: a.glowing,
                    edge: a.edge,
                    texture: a.texture,
                    suit: a.suit,
                    front: None,
                    hips: None,
                    logged: false,
                    piece: None,
                    variant: 0,
                    meshes: 0,
                    reference: a.reference,
                    turn: None,
                    front_pixels: None,
                    glows: Vec::new(),
                    panel: None,
                    body_frac: None,
                    body: None,
                    zoomed: false,
                    zoom_ok: false,
                });
            }
        }
        while st.job.is_some() && st.ahead.len() < AHEAD {
            let Some(a) = start_load(&mut st, fe, &shell) else { break };
            st.ahead.push_back(a);
        }
    }
    let Some(mut job) = st.job.take() else { return };

    // (the rider posed (and its piece staged) every frame it's in the world)
    if job.root.is_some() {
        let close = matches!(job.phase, Phase::Closing(_) | Phase::Shooting(_));
        pose(&mut job, &mut transforms, &mut commands, &parts, &skins, close, st.reference.as_ref());
    }

    let phase = std::mem::replace(&mut job.phase, Phase::Settling(0));
    job.phase = match phase {
        Phase::Loading(rx) => {
            let got = match rx.lock() {
                Ok(r) => r.try_recv(),
                Err(_) => Err(TryRecvError::Disconnected),
            };
            match got {
                Err(TryRecvError::Empty) => Phase::Loading(rx),
                Err(TryRecvError::Disconnected) => {
                    finish(&mut commands, job, &mut assets);
                    return;
                }
                Ok(Err(e)) => {
                    warn!("icon studio: {}: the rider not loaded: {e}", job.name);
                    finish(&mut commands, job, &mut assets);
                    return;
                }
                Ok(Ok(rider)) => {
                    spawn_rider(&mut st, &mut job, rider, &mut commands, &mut assets);
                    Phase::Settling(0)
                }
            }
        }
        Phase::Settling(n) if n < SETTLE_FRAMES => Phase::Settling(n + 1),
        Phase::Settling(_) if job.reference => {
            let found = reference_turns(&job, &transforms, &parts);
            if found.is_empty() {
                warn!("icon studio: the reference rider's joints not found (the pieces shot as they hang)");
            } else {
                info!("icon studio: the reference (Mac): {} joints", found.len());
                write_reference(&shell, &found);
                st.reference = Some(found);
            }
            finish(&mut commands, job, &mut assets);
            return;
        }
        Phase::Settling(_) => {
            aim(&job, Side::Front, &mut cameras, &mut transforms);
            Phase::Aiming(Side::Front, 0)
        }
        Phase::Aiming(side, n) if n < SHOT_FRAMES => Phase::Aiming(side, n + 1),
        Phase::Aiming(side, _) => {
            let ticket = st.next_ticket;
            st.next_ticket += 1;
            ask(ticket, job.find.id(), UVec2::splat(FIND_SIZE));
            Phase::Finding(side, ticket)
        }
        Phase::Finding(side, ticket) => match take(ticket) {
            None => Phase::Finding(side, ticket),
            Some(pixels) => match (found_piece(job.slot, &pixels, FIND_SIZE, FIND_SIZE), side) {
                (None, _) => {
                    glow_back(&mut job, &mut assets);
                    job.tries += 1;
                    if job.tries > FIND_TRIES {
                        // (what the rider has on, for the log: the piece's part missing, or not drawn)
                        let worn: Vec<&str> = parts
                            .iter()
                            .filter(|(_, _, p)| Some(p.parent()) == job.root)
                            .filter_map(|(_, n, _)| n.as_str().strip_prefix("rider "))
                            .collect();
                        // (pads not worn (a retro rider, Tane): shot again as another rider's)
                        // (a stand-in with none either (Retro Eddie's, Eddie's): its own stand-in's (Mac's), as its
                        // icon is)
                        let shot_as = st.stand_in.get(&job.name).cloned().unwrap_or_else(|| job.name.clone());
                        if job.slot == PROTECTION_TYPE
                            && let Some(other) = pads_stand_in(&shot_as)
                            && other != shot_as
                            && st.stand_in.get(&job.name) != Some(&other)
                        {
                            info!("icon studio: {}: no pads worn; shot as {other} instead", job.name);
                            st.stand_in.insert(job.name.clone(), other);
                            st.queue.push_front(job.name.clone());
                            finish(&mut commands, job, &mut assets);
                            return;
                        }
                        warn!(
                            "icon studio: {}: its piece doesn't show (kept the original); its parts {worn:?}",
                            job.name
                        );
                        finish(&mut commands, job, &mut assets);
                        return;
                    }
                    aim(&job, Side::Front, &mut cameras, &mut transforms);
                    Phase::Aiming(Side::Front, 0)
                }
                (Some(b), Side::Front) => {
                    // (x across, y up: the front's picture, flat)
                    let c = STUDIO_AT + FIND_CENTRE;
                    let x = |f: f32| c.x + (f - 0.5) * FIND_VIEW;
                    let y = |f: f32| c.y + (0.5 - f) * FIND_VIEW;
                    job.front = Some([x(b[0]), y(b[3]), x(b[2]), y(b[1])]);
                    // (the thermal pack: its body (its thickest, the straps hanging from it left out))
                    if job.slot == THERMAL_TYPE
                        && let Some(f) = found_bulk_of(&pixels, FIND_SIZE, FIND_SIZE, |p| !is_key(p))
                    {
                        job.body_frac = Some(f);
                        job.body = Some((y(f[3]), y(f[1])));
                        info!("icon studio: {}: its body {:.2} .. {:.2} high", job.name, y(f[3]), y(f[1]));
                    }
                    // (the thermal pack: the front again, its glow turned up, to find its solar panel)
                    if job.slot == THERMAL_TYPE && glow_up(&mut job, &mut assets) {
                        job.front_pixels = Some(pixels);
                        aim(&job, Side::Panel, &mut cameras, &mut transforms);
                        Phase::Aiming(Side::Panel, 0)
                    } else {
                        aim(&job, Side::Side, &mut cameras, &mut transforms);
                        Phase::Aiming(Side::Side, 0)
                    }
                }
                (Some(_), Side::Panel) => {
                    glow_back(&mut job, &mut assets);
                    let c = STUDIO_AT + FIND_CENTRE;
                    let y = |f: f32| c.y + (0.5 - f) * FIND_VIEW;
                    let front = job.front_pixels.take().unwrap_or_default();
                    job.panel =
                        panel_rows(&front, &pixels, FIND_SIZE, FIND_SIZE, job.body_frac).map(|(f0, f1)| (y(f1), y(f0)));
                    match job.panel {
                        Some((lo, hi)) => info!("icon studio: {}: its solar panel {lo:.2} .. {hi:.2} high", job.name),
                        None => info!("icon studio: {}: no solar panel found (framed as before)", job.name),
                    }
                    aim(&job, Side::Side, &mut cameras, &mut transforms);
                    Phase::Aiming(Side::Side, 0)
                }
                (Some(b), Side::Side) => {
                    // (from +x: the picture's right is -z)
                    let c = STUDIO_AT + FIND_CENTRE;
                    let z = |f: f32| c.z - (f - 0.5) * FIND_VIEW;
                    let y = |f: f32| c.y + (0.5 - f) * FIND_VIEW;
                    let Some([x0, fy0, x1, fy1]) = job.front else {
                        finish(&mut commands, job, &mut assets);
                        return;
                    };
                    let (y0, y1) = (fy0.max(y(b[3])), fy1.min(y(b[1])));
                    let (y0, y1) = if y1 > y0 { (y0, y1) } else { (fy0, fy1) };
                    let lo = Vec3::new(x0, y0, z(b[2]));
                    let hi = Vec3::new(x1, y1, z(b[0]));
                    info!("icon studio: {}: the piece's box {lo:.2?} .. {hi:.2?}", job.name);
                    job.piece = Some((lo, hi));
                    // (Kaori's pack: its solar panel high on it (its glow found low, on its belt); Elise's, low on it
                    // (its glow found at its top): the camera there)
                    if job.slot == THERMAL_TYPE
                        && let Some(at) = PANEL_AT.iter().find(|(r, _)| job.name.starts_with(r)).map(|(_, at)| *at)
                        && let Some((b0, b1)) = job.body
                    {
                        let mid = b0 + (b1 - b0) * at;
                        job.panel = Some((mid, mid));
                    }
                    // (Kaori's pack: across, its body in the middle (the pouch on her belt beside it left out))
                    let (mut lo, mut hi) = (lo, hi);
                    if job.slot == THERMAL_TYPE
                        && job.name.starts_with("kaori_")
                        && let Some(f) = job.body_frac
                    {
                        let mid = c.x + ((f[0] + f[2]) / 2.0 - 0.5) * FIND_VIEW;
                        let dx = mid - (lo.x + hi.x) / 2.0;
                        lo.x += dx;
                        hi.x += dx;
                    }
                    // (the Eddies' packs: turned a little to the left, the solar panel on their side in view)
                    let yaw = if job.slot == THERMAL_TYPE
                        && (job.name.starts_with("eddie_") || job.name.starts_with("dlceddie_"))
                    {
                        EDDIE_PACK_YAW
                    } else {
                        0.0
                    };
                    let (camera, fov) = framing(job.slot, lo, hi, job.hips, yaw, job.turn, job.panel, job.body);
                    if let Some(c) = job.camera
                        && let Ok((_, mut proj, mut target)) = cameras.get_mut(c)
                    {
                        // (a near plane close in: the camera may be a few centimetres off a small piece)
                        *proj = Projection::Perspective(PerspectiveProjection { fov, near: 0.003, ..default() });
                        *target = RenderTarget::Image(job.shot.clone().into());
                        if let Ok(mut t) = transforms.get_mut(c) {
                            *t = camera;
                        }
                    }
                    Phase::Closing(0)
                }
            },
        },
        Phase::Closing(n) if n < SHOT_FRAMES => Phase::Closing(n + 1),
        Phase::Closing(_) => {
            let ticket = st.next_ticket;
            st.next_ticket += 1;
            ask(ticket, job.shot.id(), UVec2::new(OUT_W * SHOT_SCALE, OUT_H * SHOT_SCALE));
            Phase::Shooting(ticket)
        }
        Phase::Shooting(ticket) => match take(ticket) {
            None => Phase::Shooting(ticket),
            // (the oxygen: its tank found in the shot, and shot again as Mac's is (the camera turned and zoomed to it))
            Some(pixels)
                if job.slot == OXYGEN_TYPE
                    && !job.zoomed
                    && zoom_to_tank(&mut job, &pixels, &mut cameras, &mut transforms) =>
            {
                Phase::Closing(0)
            }
            // (a suit's picture with its pants faint: shot whole first, then again with its pants hidden)
            Some(pixels) if job.fade_pants && job.fade_stage < 2 => {
                let mut pixels = pixels;
                if let Some(tint) = lens_tint(&job.name) {
                    tint_lenses(&mut pixels, tint);
                }
                if job.fade_stage == 0 {
                    job.full = Some(pixels);
                } else {
                    job.pants_px = Some(pixels);
                }
                job.fade_stage += 1;
                Phase::Closing(0)
            }
            Some(pixels) => {
                let (w, h) = (OUT_W * SHOT_SCALE, OUT_H * SHOT_SCALE);
                let mut pixels = pixels;
                if let Some(tint) = lens_tint(&job.name) {
                    tint_lenses(&mut pixels, tint);
                }
                // (framed by the whole shot, if there's one (the pants hidden in this one))
                let basis: &[u8] = job.full.as_deref().unwrap_or(&pixels);
                let rect = match centred_fill(job.slot) {
                    _ if job.zoom_ok => [0.0, 0.0, w as f32, h as f32],
                    Some(fill) => crop_round(job.slot, basis, w, h, fill),
                    None => [0.0, 0.0, w as f32, h as f32],
                };
                let rect = nudged(job.slot, rect);
                let rgba = match job.full.take() {
                    // (the pants: where the whole shot shows them (it matches the pants alone there, and more closely
                    // than the jacket alone: not where the jacket's in front of them), faint over the sky; elsewhere (the
                    // jacket, the boots, the background), as it is)
                    Some(full) => {
                        let pants = job.pants_px.take().unwrap_or_default();
                        let whole = compose(&full, w, h, rect);
                        let only_p =
                            if pants.len() == full.len() { compose(&pants, w, h, rect) } else { whole.clone() };
                        let only_j = compose(&pixels, w, h, rect);
                        let key: Vec<u8> = (0..w * h).flat_map(|_| [KEY[0], KEY[1], KEY[2], 255]).collect();
                        let sky = compose(&key, w, h, rect);
                        let cov_p = coverage(&pants, &sky, w, h, rect);
                        let cov_j = coverage(&pixels, &sky, w, h, rect);
                        let diff = |a: &[u8], b: &[u8], at: usize| {
                            (0..3).map(|c| (i32::from(a[at + c]) - i32::from(b[at + c])).abs()).max().unwrap_or(0)
                                as f32
                        };
                        let mut out = whole.clone();
                        for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                            let at = i * 4;
                            let cp = cov_p.get(i).copied().unwrap_or(0.0);
                            if cp < 0.05 {
                                continue;
                            }
                            let dp = diff(&whole, &only_p, at);
                            let matched = ((48.0 - dp) / 24.0).clamp(0.0, 1.0);
                            let front = if cov_j.get(i).copied().unwrap_or(0.0) < 0.05 {
                                1.0
                            } else {
                                ((diff(&whole, &only_j, at) - dp + 8.0) / 16.0).clamp(0.0, 1.0)
                            };
                            let weight = cp * matched * front;
                            if weight <= 0.0 {
                                continue;
                            }
                            for c in 0..4 {
                                let (a, b) = (f32::from(whole[at + c]), f32::from(sky[at + c]));
                                px[c] = (a + (b - a) * (1.0 - PANTS_FADE) * weight).round().clamp(0.0, 255.0) as u8;
                            }
                        }
                        out
                    }
                    None => compose(&pixels, w, h, rect),
                };
                let save = |dir: &std::path::Path, file: &std::path::Path, rgba: &[u8]| {
                    let saved = std::fs::create_dir_all(dir).map_err(|e| e.to_string()).and_then(|_| {
                        ::image::save_buffer(file, rgba, OUT_W, OUT_H, ::image::ExtendedColorType::Rgba8)
                            .map_err(|e| e.to_string())
                    });
                    if let Err(e) = saved {
                        warn!("icon studio: {}: {e}", file.display());
                    }
                };
                if job.variant == 0 {
                    // (only to be baked (up front): baked alone, not shown, not kept with the rendered icons)
                    let only = st.bake_only.remove(&job.name) && !st.urgent.contains(&job.name);
                    if !only {
                        let file = cache_file(&shell, &job.name);
                        let dir = file.parent().map_or_else(|| cache_dir(&shell), std::path::Path::to_path_buf);
                        save(&dir, &file, &rgba);
                    }
                    // (and baked: the menus load it in the original's place from now on)
                    if let Some(img) = ::image::RgbaImage::from_raw(OUT_W, OUT_H, rgba.clone()) {
                        bake_one(&baked_dir(&shell), &job.name, &img);
                    }
                    st.rendered += 1;
                    info!(
                        "icon studio: {} {} ({:.1}s; {} so far, {} waiting)",
                        job.name,
                        if only { "baked" } else { "rendered" },
                        now - job.started,
                        st.rendered,
                        st.queue.len()
                    );
                    if !only {
                        studio::deliver(RenderedIcon {
                            name: job.name.clone(),
                            width: OUT_W,
                            height: OUT_H,
                            rgba: rgba.clone(),
                        });
                    }
                }
                st.urgent.remove(&job.name);
                finish(&mut commands, job, &mut assets);
                return;
            }
        },
    };
    st.job = Some(job);
}

/// The next icon queued with a model: its rider set loading on a thread of its own. (One drawn meanwhile (asked for
/// twice) read from disk instead.)
fn start_load(st: &mut IconStudio, fe: &ssx_ui::game::fe::FrontEnd, shell: &Shell) -> Option<Ahead> {
    let mut read = 0;
    while let Some(name) = st.queue.pop_front() {
        // (one queued to bake up front that the mod's shipped icons have since: not rendered)
        if st.bake_only.contains(&name) && !st.urgent.contains(&name) && studio::baked_file(&name).is_some() {
            st.bake_only.remove(&name);
            continue;
        }
        let file = cache_file(shell, &name);
        // (a few read from disk a frame, at most)
        if read >= 4 {
            st.queue.push_front(name);
            return None;
        }
        if file.is_file()
            && let Ok(img) = ::image::open(&file)
        {
            let img = img.to_rgba8();
            let (width, height) = img.dimensions();
            st.urgent.remove(&name);
            studio::deliver(RenderedIcon { name, width, height, rgba: img.into_raw() });
            read += 1;
            continue;
        }
        let shot_as = st.stand_in.get(&name).cloned().unwrap_or_else(|| name.clone());
        let Some((rider, slot)) = sc::icon_rider(fe, &shot_as) else {
            st.urgent.remove(&name);
            continue;
        };
        if shot_as != name {
            info!("icon studio: {name}: shot as {shot_as} (no pads of its own)");
        }
        let glowing = rider.glowing;
        let edge = rider.board_glow;
        let texture = rider.board_texture.clone();
        let suit = rider.suit_look.clone();
        info!("icon studio: {name}: rendering ({} as {}, {})", rider.note, rider.name, item_slot(slot));
        let big_root = shell.big_root.clone();
        let (tx, rx) = channel();
        let thread = std::thread::Builder::new()
            .name(format!("icon {name}"))
            .spawn(move || drop(tx.send(super::showcase::load(&big_root, &rider))));
        if let Err(e) = thread {
            warn!("icon studio: no loader thread: {e}");
            st.queue.push_front(name);
            return None;
        }
        let urgent = st.urgent.contains(&name);
        return Some(Ahead { name, slot, glowing, edge, texture, suit, rx: Mutex::new(rx), urgent, reference: false });
    }
    None
}

/// The reference rider (Mac) set loading: his pose taken, nothing shot.
fn start_reference(fe: &ssx_ui::game::fe::FrontEnd, shell: &Shell) -> Option<Ahead> {
    let Some((rider, slot)) = sc::icon_rider(fe, REFERENCE_ICON) else {
        warn!("icon studio: no reference rider ({REFERENCE_ICON}): the pieces shot as they hang");
        return None;
    };
    info!("icon studio: the reference: loading {} ({})", rider.name, rider.note);
    let big_root = shell.big_root.clone();
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("icon reference".into())
        .spawn(move || drop(tx.send(super::showcase::load(&big_root, &rider))))
        .ok()?;
    Some(Ahead {
        name: REFERENCE_JOB.to_string(),
        slot,
        glowing: false,
        edge: None,
        texture: None,
        suit: None,
        rx: Mutex::new(rx),
        urgent: false,
        reference: true,
    })
}

/// The rig's joints (by name): all hang on the rig's own node.
fn rig_joints<'a>(root: Entity, parts: &'a Query<(Entity, &Name, &ChildOf)>) -> Vec<(Entity, &'a str)> {
    let rig_node = parts.iter().find(|(_, n, p)| p.parent() == root && n.as_str() == "rig").map(|(e, ..)| e);
    match rig_node {
        Some(r) => parts.iter().filter(|(_, _, p)| p.parent() == r).map(|(e, n, _)| (e, n.as_str())).collect(),
        None => Vec::new(),
    }
}

/// The reference rider's anchors' turns (in the rider's space), as posed.
fn reference_turns(
    job: &Job,
    transforms: &Query<&mut Transform>,
    parts: &Query<(Entity, &Name, &ChildOf)>,
) -> HashMap<String, Quat> {
    let Some(root) = job.root else { return HashMap::new() };
    let joints = rig_joints(root, parts);
    ANCHORS
        .iter()
        .filter_map(|&name| {
            let e = joints.iter().find(|(_, n)| *n == name)?.0;
            transforms.get(e).ok().map(|t| (name.to_string(), t.rotation))
        })
        .collect()
}

/// The thermal pack's glow turned far past white (its solar panel lit), its own kept to put back. False: nothing to
/// light.
fn glow_up(job: &mut Job, a: &mut StudioAssets) -> bool {
    if !job.glows.is_empty() {
        return true;
    }
    let Some(rig) = job.rig.as_ref() else { return false };
    let want = item_slot(job.slot);
    for (handle, slot) in rig.character_materials.iter().zip(&rig.character_slots) {
        if slot != want {
            continue;
        }
        if let Some(mut m) = a.characters.get_mut(handle) {
            let was = m.extension.params.glow;
            m.extension.params.glow = Vec4::new(0.0, PANEL_GLOW, 0.0, was.w);
            job.glows.push((handle.clone(), was));
        }
    }
    !job.glows.is_empty()
}

fn glow_back(job: &mut Job, a: &mut StudioAssets) {
    for (handle, was) in job.glows.drain(..) {
        if let Some(mut m) = a.characters.get_mut(&handle) {
            m.extension.params.glow = was;
        }
    }
}

/// The solar panel's rows in the flat front shot (fractions, top then bottom): of the pixels the glow lit (far brighter
/// than in the front's own shot) inside the pack's body, the rows most lit across (the panel's cells, wide; a strap's
/// or a trim's lit edge narrow) and those near as lit about them. None: nothing lit, or the whole body lit (a picture
/// with no glow mask).
fn panel_rows(front: &[u8], lit: &[u8], w: u32, h: u32, body: Option<[f32; 4]>) -> Option<(f32, f32)> {
    if front.len() != lit.len() {
        return None;
    }
    let (wu, hu) = (w as usize, h as usize);
    let [bx0, by0, bx1, by1] = body.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let (x0, x1) = ((bx0 * w as f32) as usize, ((bx1 * w as f32) as usize).min(wu));
    let (y0, y1) = ((by0 * h as f32) as usize, ((by1 * h as f32) as usize).min(hu));
    let mut rows = vec![0usize; hu];
    let (mut on, mut piece) = (0usize, 0usize);
    for (y, row) in rows.iter_mut().enumerate().take(y1).skip(y0) {
        for x in x0..x1 {
            let i = (y * wu + x) * 4;
            let (Some(f), Some(l)) = (front.get(i..i + 4), lit.get(i..i + 4)) else { continue };
            if is_key(f) {
                continue;
            }
            piece += 1;
            let gain = (0..3).map(|c| i32::from(l[c]) - i32::from(f[c])).max().unwrap_or(0);
            if gain > 80 {
                on += 1;
                *row += 1;
            }
        }
    }
    if piece == 0 || on < 30 || on as f32 > piece as f32 * 0.85 {
        return None;
    }
    let (top, &most) = rows.iter().enumerate().max_by_key(|(_, n)| **n)?;
    let enough = (most / 2).max(1);
    // (out from the most lit row, while the rows are lit enough (a few rows short let by: the cells' seams))
    let grow = |step: isize| {
        let (mut at, mut last, mut gap) = (top as isize, top as isize, 0);
        loop {
            at += step;
            if at < y0 as isize || at >= y1 as isize {
                break;
            }
            if rows[at as usize] >= enough {
                last = at;
                gap = 0;
            } else {
                gap += 1;
                if gap > 4 {
                    break;
                }
            }
        }
        last as usize
    };
    let (a, b) = (grow(-1), grow(1));
    Some((a as f32 / h as f32, (b + 1) as f32 / h as f32))
}

/// The pads shot for a rider wearing none: a retro rider's own rider's (dlcelise: Elise's), else Mac's.
fn pads_stand_in(name: &str) -> Option<String> {
    let base = name.split('~').next().unwrap_or(name);
    let (rider, rest) = base.split_once("_armor_")?;
    match rider.strip_prefix("dlc") {
        Some(own) if !own.is_empty() => Some(format!("{own}_armor_{rest}")),
        _ if rider != "mac" => Some("mac_armor_0".to_string()),
        _ => None,
    }
}

/// The oxygen's tank in its shot: its body (the thickest of the piece: a hose or a strap left out), the way it lies
/// and its top end; and the part of the shot (its middle, height (pixels) and turn (radians)) that shows it as Mac's
/// icon does. None: no body found.
fn tank_frame(pixels: &[u8], w: u32, h: u32) -> Option<(Vec2, f32, f32)> {
    let (wu, hu) = (w as usize, h as usize);
    if pixels.len() < wu * hu * 4 {
        return None;
    }
    // (each of the piece's pixels: how far from its edge (a chamfer distance: across 1, aslant 1.414))
    const SQ2: f32 = std::f32::consts::SQRT_2;
    let mut d: Vec<f32> =
        pixels.as_chunks::<4>().0.iter().take(wu * hu).map(|p| if is_key(p) { 0.0 } else { f32::MAX }).collect();
    let at = |d: &[f32], x: isize, y: isize| -> f32 {
        if x < 0 || y < 0 || x >= wu as isize || y >= hu as isize { 0.0 } else { d[y as usize * wu + x as usize] }
    };
    for y in 0..hu as isize {
        for x in 0..wu as isize {
            let i = y as usize * wu + x as usize;
            if d[i] == 0.0 {
                continue;
            }
            let v = d[i]
                .min(at(&d, x - 1, y) + 1.0)
                .min(at(&d, x, y - 1) + 1.0)
                .min(at(&d, x - 1, y - 1) + SQ2)
                .min(at(&d, x + 1, y - 1) + SQ2);
            d[i] = v;
        }
    }
    for y in (0..hu as isize).rev() {
        for x in (0..wu as isize).rev() {
            let i = y as usize * wu + x as usize;
            if d[i] == 0.0 {
                continue;
            }
            let v = d[i]
                .min(at(&d, x + 1, y) + 1.0)
                .min(at(&d, x, y + 1) + 1.0)
                .min(at(&d, x + 1, y + 1) + SQ2)
                .min(at(&d, x - 1, y + 1) + SQ2);
            d[i] = v;
        }
    }
    let half = d.iter().copied().fold(0.0f32, f32::max);
    if half < 3.0 {
        return None;
    }
    // (the body's core: its middle, the way it lies (its spread's main axis) and how far it runs)
    let core = half * 0.6;
    let (mut n, mut sx, mut sy) = (0.0f64, 0.0f64, 0.0f64);
    for (i, &v) in d.iter().enumerate() {
        if v >= core {
            n += 1.0;
            sx += (i % wu) as f64;
            sy += (i / wu) as f64;
        }
    }
    let (mx, my) = (sx / n, sy / n);
    let (mut a, mut b, mut c) = (0.0f64, 0.0f64, 0.0f64);
    for (i, &v) in d.iter().enumerate() {
        if v >= core {
            let (dx, dy) = ((i % wu) as f64 - mx, (i / wu) as f64 - my);
            a += dx * dx;
            b += dx * dy;
            c += dy * dy;
        }
    }
    let theta = 0.5 * (2.0 * b).atan2(a - c);
    let mut dir = Vec2::new(theta.cos() as f32, theta.sin() as f32);
    // (its top end: the end higher in the picture (y runs down))
    if dir.y > 0.0 || (dir.y.abs() < 1e-3 && dir.x < 0.0) {
        dir = -dir;
    }
    let centre = Vec2::new(mx as f32, my as f32);
    let (mut reach, mut back) = (0.0f32, 0.0f32);
    for (i, &v) in d.iter().enumerate() {
        if v >= core {
            let p = Vec2::new((i % wu) as f32, (i / wu) as f32) - centre;
            reach = reach.max(p.dot(dir));
            back = back.max(-p.dot(dir));
        }
    }
    // (its top: the end its valve and gauge stand out of (more of the piece just past it, about its axis), the tank
    // hung upside down or not (Alex's); much the same, the end higher in the picture)
    let (mut past_top, mut past_bottom) = (0usize, 0usize);
    for (i, &v) in d.iter().enumerate() {
        if v <= 0.0 {
            continue;
        }
        let p = Vec2::new((i % wu) as f32, (i / wu) as f32) - centre;
        let (along, across) = (p.dot(dir), p.perp_dot(dir).abs());
        if across > half * 1.5 {
            continue;
        }
        if along > reach + core && along < reach + core + half * 2.0 {
            past_top += 1;
        } else if -along > back + core && -along < back + core + half * 2.0 {
            past_bottom += 1;
        }
    }
    if past_bottom as f32 > past_top as f32 * 1.5 + 50.0 {
        dir = -dir;
        reach = back;
    }
    let end = centre + dir * (reach + core);
    // (the part shown: the body `TANK_THICK` of its height, turned to lie at `TANK_ANGLE`, its end at `TANK_END`)
    let ch = 2.0 * half / TANK_THICK;
    let cw = ch * OUT_W as f32 / OUT_H as f32;
    let want = (-TANK_ANGLE.to_radians()).sin_cos();
    let want = Vec2::new(want.1, want.0);
    let turn = dir.y.atan2(dir.x) - want.y.atan2(want.x);
    let off = Vec2::new((TANK_END.0 - 0.5) * cw, (TANK_END.1 - 0.5) * ch);
    let mid = end - Vec2::from_angle(turn).rotate(off);
    Some((mid, ch, turn))
}

/// The oxygen: the camera turned and zoomed to show the part of its shot `tank_frame` found (the whole shot, again).
/// False: no tank found (the shot cropped as before).
fn zoom_to_tank(
    job: &mut Job,
    pixels: &[u8],
    cameras: &mut StudioCameras,
    transforms: &mut Query<&mut Transform>,
) -> bool {
    job.zoomed = true;
    let (w, h) = (OUT_W * SHOT_SCALE, OUT_H * SHOT_SCALE);
    let Some((mid, ch, turn)) = tank_frame(pixels, w, h) else { return false };
    // (Griff's tank, larger at its end: further right, to fit)
    let right = if job.name.starts_with("griff_") { GRIFF_TANK_RIGHT } else { 0.0 };
    let cw = ch * OUT_W as f32 / OUT_H as f32;
    let mid = mid - Vec2::from_angle(turn).rotate(Vec2::new(right * cw, 0.0));
    // (a "tank" a few pixels thick (zoomed in past 25 times): a strap or a hose left, the tank itself not shown;
    // cropped as before)
    if (h as f32) / ch > 25.0 {
        warn!("icon studio: {}: no tank found (only {:.0} pixels thick)", job.name, ch * TANK_THICK);
        return false;
    }
    let Some(c) = job.camera else { return false };
    let Ok(mut t) = transforms.get_mut(c) else { return false };
    let (wf, hf) = (w as f32, h as f32);
    let ty = (CLOSE_FOV / 2.0).tan();
    let aspect = wf / hf;
    // (the ray through the part's middle, and its up (the picture's up turned), in the camera's space)
    let (nx, ny) = (mid.x / wf * 2.0 - 1.0, 1.0 - mid.y / hf * 2.0);
    let ray = Vec3::new(nx * ty * aspect, ny * ty, -1.0);
    let up = Vec3::new(turn.sin(), turn.cos(), 0.0);
    let (ray, up) = (t.rotation * ray, t.rotation * up);
    let fov = 2.0 * (ty * ch / hf).atan();
    *t = Transform::from_translation(t.translation).looking_to(ray, up);
    if let Ok((_, mut proj, _)) = cameras.get_mut(c) {
        *proj = Projection::Perspective(PerspectiveProjection { fov, near: 0.003, ..default() });
    }
    job.zoom_ok = true;
    info!("icon studio: {}: its tank, zoomed {:.1}x, turned {:.0} degrees", job.name, hf / ch, turn.to_degrees());
    true
}

type StudioCameras<'w, 's> =
    Query<'w, 's, (&'static mut Camera, &'static mut Projection, &'static mut RenderTarget), With<IconStudioCamera>>;

/// The camera turned to a flat shot (its own picture).
fn aim(job: &Job, side: Side, cameras: &mut StudioCameras, transforms: &mut Query<&mut Transform>) {
    if let Some(c) = job.camera
        && let Ok((mut cam, mut proj, mut target)) = cameras.get_mut(c)
    {
        let (t, p) = find_camera(side);
        cam.is_active = true;
        *proj = p;
        *target = RenderTarget::Image(job.find.clone().into());
        if let Ok(mut ct) = transforms.get_mut(c) {
            *ct = t;
        }
    }
}

/// The rider put in the world: out of sight, on the studio's layer; and the studio's camera.
fn spawn_rider(st: &mut IconStudio, job: &mut Job, rider: LoadedRider, commands: &mut Commands, a: &mut StudioAssets) {
    crate::render::lighting::local::ensure_empty(&mut a.buffers, &mut a.images);
    let light = st.light.get_or_insert_with(|| GameLightAssets::viewer(&mut a.images)).clone();
    let root = commands
        .spawn((
            Name::new(format!("icon studio {}", job.name)),
            root_transform(job.slot),
            Visibility::default(),
            RenderLayers::layer(STUDIO_LAYER),
        ))
        .id();
    let rig = rider_skin::spawn(
        commands,
        root,
        rider,
        None,
        &mut a.meshes,
        &mut a.images,
        &light,
        &mut a.objects,
        &mut a.foreground,
        &mut a.characters,
        &mut a.bindposes,
    );
    // (lit as the showcase's riders: a glowing suit's glowing parts glow (those whose picture marks where), the others'
    // stay dark)
    for handle in &rig.character_materials {
        let masked = a
            .characters
            .get(handle)
            .and_then(|m| m.base.base_color_texture.as_ref())
            .and_then(|t| a.images.get(t))
            .is_some_and(crate::rider::visual::glow_mask);
        if let Some(mut m) = a.characters.get_mut(handle) {
            m.extension.rider.frame.x = 1.0;
            if !(job.glowing && masked) {
                m.extension.params.glow = Vec4::ZERO;
            }
        }
    }
    // (a board bought with a glow round its sides: shot glowing so)
    crate::rider::visual::set_board_glow(&mut a.characters, &rig.character_materials, job.edge);
    crate::rider::visual::set_board_texture(
        &mut a.characters,
        &mut a.images,
        &rig.character_materials,
        job.texture.as_deref(),
    );
    // (a suit in a look of the player's: shot in it)
    crate::rider::visual::capture_suit_sources(
        &a.characters,
        &a.images,
        &rig.character_materials,
        &rig.character_slots,
    );
    crate::rider::visual::set_suit_look(
        &mut a.characters,
        &mut a.images,
        &rig.character_materials,
        &rig.character_slots,
        job.suit.as_ref(),
    );
    // (a wingsuit: spread, as when it's flown)
    let wings = job.slot == WINGSUIT_TYPE;
    write_frame(&mut a.buffers, wings);
    if wings {
        for handle in &rig.wingsuit_materials {
            if let Some(mut m) = a.characters.get_mut(handle) {
                m.extension.shadow_alpha.y = 1.0;
            }
        }
    }
    let (t, p) = find_camera(Side::Front);
    let camera = commands
        .spawn((
            Name::new("icon studio camera"),
            Camera3d::default(),
            Camera {
                order: ORDER,
                is_active: false,
                clear_color: ClearColorConfig::Custom(Color::srgb_u8(KEY[0], KEY[1], KEY[2])),
                ..default()
            },
            RenderTarget::Image(job.find.clone().into()),
            p,
            Tonemapping::None,
            DebandDither::Disabled,
            Msaa::Off,
            RenderLayers::layer(STUDIO_LAYER),
            t,
            IconStudioCamera,
        ))
        .id();
    job.root = Some(root);
    job.camera = Some(camera);
    job.rig = Some(rig);
}

/// The rider held in the idle's first pose (a wingsuit: as it's bound, arms out); its piece staged; its parts on the
/// studio's layer, only the piece showing (a suit's close shot: the body in it).
fn pose(
    job: &mut Job,
    transforms: &mut Query<&mut Transform>,
    commands: &mut Commands,
    parts: &Query<(Entity, &Name, &ChildOf)>,
    skins: &Query<&SkinnedMesh>,
    close: bool,
    reference: Option<&HashMap<String, Quat>>,
) {
    let (Some(rig), Some(root)) = (job.rig.as_mut(), job.root) else { return };
    if job.slot != WINGSUIT_TYPE {
        rider_skin::animate_idle(rig, 0.0, transforms);
    }
    let want = item_slot(job.slot);
    // (the rig's joints, by name: all of them hang on the rig's own node, each placed in the rider's space)
    let joints = rig_joints(root, parts);
    let root_t = root_transform(job.slot);
    // (the piece's turn from Mac's: its joint's turn against his, in the world; the camera turned the same, the piece
    // is seen as his is)
    if let Some(name) = anchor(job.slot)
        && let Some(mac) = reference.and_then(|r| r.get(name))
        && let Some(&(e, _)) = joints.iter().find(|(_, n)| *n == name)
        && let Ok(t) = transforms.get(e)
    {
        let r = root_t.rotation;
        job.turn = Some((r * t.rotation * mac.inverse() * r.inverse()).normalize());
    }
    job.hips = joint_at(&joints, transforms, "Hips").map(|p| root_t.transform_point(p));
    // The piece staged: the joints its part hangs on moved.
    let piece = parts.iter().find(|(_, n, p)| p.parent() == root && n.as_str() == format!("rider {want}"));
    let palette: Vec<Entity> =
        piece.and_then(|(e, ..)| skins.get(e).ok()).map(|s| s.joints.clone()).unwrap_or_default();
    if !job.logged && matches!(job.slot, PROTECTION_TYPE | OXYGEN_TYPE | ICE_AXE_TYPE) && !palette.is_empty() {
        job.logged = true;
        let names: Vec<&str> =
            palette.iter().filter_map(|&e| joints.iter().find(|(j, _)| *j == e).map(|(_, n)| *n)).collect();
        info!("icon studio: {}: its part's joints {names:?}", job.name);
    }
    match job.slot {
        // (one knee pad shown: the other pads' joints shrunk to nothing)
        // (Mac's pads hang on the thigh and the knee; the others' on the knee, the shin and the foot, or are a whole
        // suit of armour: the right leg's, below the thigh, kept)
        PROTECTION_TYPE => {
            let has = |name: &str| palette.iter().any(|&e| joints.iter().any(|(j, n)| *j == e && *n == name));
            if has("RightUpLeg") {
                let keep = ["RightUpLeg", "RM_RightLegTwist1"];
                collapse(&joints, &palette, transforms, |n| !keep.contains(&n));
            } else {
                // (the thigh's lowest twist kept: Elise's pad hangs on it and the shin's)
                let right_leg = |n: &str| {
                    n.contains("Right")
                        && (!n.contains("UpLeg") || n.contains("UpLegTwist3"))
                        && ["Leg", "Knee", "Foot", "Toe"].iter().any(|k| n.contains(k))
                };
                collapse(&joints, &palette, transforms, |n| !right_leg(n));
            }
        }
        // (one axe shown: the left hand's shrunk to nothing)
        ICE_AXE_TYPE => collapse(&joints, &palette, transforms, |n| n.contains("Left")),
        // (and its hose, on the pack's upper joint, shrunk to nothing: the tank and the gauge don't hang on it, and the
        // hose's colour would be taken for the tank's)
        // (the tank on the pack's middle (Mac's): its hose (the pack's upper joint, the arms, the chest) hidden; a tank
        // hung elsewhere (Kaori's, on the pack's upper joint): only the mask hidden, the tank (the thickest of what's
        // left) found in the shot)
        OXYGEN_TYPE => {
            let has = |name: &str| palette.iter().any(|&e| joints.iter().any(|(j, n)| *j == e && *n == name));
            if has("RM_PackMiddle_Jiggle") {
                hide_mask(&joints, transforms, &["RM_PackUpper_Jiggle"]);
                collapse(&joints, &palette, transforms, |n| {
                    n.contains("Arm") || n.contains("IceAxe") || n == "Spine1" || n == "Spine2"
                });
            } else {
                hide_mask(&joints, transforms, &[]);
            }
        }
        _ => {}
    }
    // (the oxygen: its meshes, counted (for the log))
    let mut pieces: Vec<Entity> = parts
        .iter()
        .filter(|(_, n, p)| p.parent() == root && n.as_str() == format!("rider {want}"))
        .map(|(e, ..)| e)
        .collect();
    pieces.sort();
    if job.slot == OXYGEN_TYPE && job.meshes != pieces.len() {
        job.meshes = pieces.len();
        info!("icon studio: {}: {} meshes", job.name, job.meshes);
    }
    for (e, name, parent) in parts {
        if parent.parent() != root {
            continue;
        }
        let Some(slot) = name.as_str().strip_prefix("rider ") else { continue };
        let shown = if close && suit(job.slot) {
            !matches!(slot, "snowboard" | "iceaxe" | "wingsuit" | "oxygentank")
        } else {
            slot == want
        };
        // (a suit's picture with its pants faint: its second shot, the pants hidden)
        // (a suit's picture with its pants faint: its pants alone, then its jacket alone)
        let shown = match job.fade_stage {
            1 => slot == "pants",
            2 => slot == "jackets",
            _ => shown,
        };
        commands.entity(e).insert((
            RenderLayers::layer(STUDIO_LAYER),
            if shown { Visibility::Inherited } else { Visibility::Hidden },
        ));
    }
}

fn joint_at(joints: &[(Entity, &str)], transforms: &Query<&mut Transform>, name: &str) -> Option<Vec3> {
    let e = joints.iter().find(|(_, n)| *n == name)?.0;
    transforms.get(e).ok().map(|t| t.translation)
}

/// The joints of a part named so shrunk to nothing where they are (what hangs on them alone vanishes).
fn collapse(
    joints: &[(Entity, &str)],
    palette: &[Entity],
    transforms: &mut Query<&mut Transform>,
    gone: impl Fn(&str) -> bool,
) {
    for &e in palette {
        let n = joints.iter().find(|(j, _)| *j == e).map_or("", |(_, n)| n);
        if gone(n)
            && let Ok(mut t) = transforms.get_mut(e)
        {
            t.scale = Vec3::ZERO;
        }
    }
}

/// The oxygen: its mask (on the head's joint) shrunk to nothing at the top of the tank (the pack's upper joint), as
/// the game's own icons show the tank and its valve alone.
fn hide_mask(joints: &[(Entity, &str)], transforms: &mut Query<&mut Transform>, also: &[&str]) {
    for &name in also {
        let Some(&(e, _)) = joints.iter().find(|(_, n)| *n == name) else { continue };
        if let Ok(mut t) = transforms.get_mut(e) {
            t.scale = Vec3::ZERO;
        }
    }
    let Some(at) = joint_at(joints, transforms, "RM_PackUpper_Jiggle") else { return };
    // (the mask on the head, the hose on the chest's joint: both drawn in to the tank's top, to nothing)
    for name in ["Head", "Spine3"] {
        let Some(&(e, _)) = joints.iter().find(|(_, n)| *n == name) else { continue };
        if let Ok(mut t) = transforms.get_mut(e) {
            t.translation = at;
            t.scale = Vec3::ZERO;
        }
    }
}

fn finish(commands: &mut Commands, mut job: Job, a: &mut StudioAssets) {
    glow_back(&mut job, a);
    if job.slot == WINGSUIT_TYPE {
        write_frame(&mut a.buffers, false);
    }
    if let Some(c) = job.camera {
        commands.entity(c).despawn();
    }
    if let Some(r) = job.root {
        commands.entity(r).despawn();
    }
    a.images.remove(&job.find);
    a.images.remove(&job.shot);
}

pub(super) fn ask(ticket: u64, image: AssetId<Image>, size: UVec2) {
    READS.lock().unwrap_or_else(|e| e.into_inner()).push((ticket, image, size));
}

pub(super) fn take(ticket: u64) -> Option<Vec<u8>> {
    let mut done = READ_BACK.lock().unwrap_or_else(|e| e.into_inner());
    let at = done.iter().position(|(t, _)| *t == ticket)?;
    Some(done.swap_remove(at).1)
}

/// The piece's place in a shot (pixels not the key colour): x0, y0, x1, y1 as fractions of the picture.
/// The piece in a flat shot: all it draws; the pads, their bulk if what's drawn is far larger (specks left about the
/// body where the rest of a suit of armour (Elise's) was shrunk away, the pad alone framed).
fn found_piece(slot: usize, pixels: &[u8], w: u32, h: u32) -> Option<[f32; 4]> {
    let all = found(pixels, w, h)?;
    if slot != PROTECTION_TYPE {
        return Some(all);
    }
    let area = |b: &[f32; 4]| (b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0);
    match found_bulk_of(pixels, w, h, |p| !is_key(p)) {
        Some(bulk) if area(&all) > 4.0 * area(&bulk).max(1e-6) => Some(bulk),
        _ => Some(all),
    }
}

fn found(pixels: &[u8], w: u32, h: u32) -> Option<[f32; 4]> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let p = pixels.get(i..i + 3)?;
            if !is_key(p) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    // (a few pixels: nothing really drawn)
    (x1 > x0 + 2 && y1 > y0 + 2)
        .then(|| [x0 as f32 / w as f32, y0 as f32 / h as f32, x1 as f32 / w as f32, y1 as f32 / h as f32])
}

/// `found`, leaving out thin wisps (a strap's end, a hose): rows and columns with few of the piece's pixels.
fn found_solid(pixels: &[u8], w: u32, h: u32) -> Option<[f32; 4]> {
    let (mut rows, mut cols) = (vec![0u32; h as usize], vec![0u32; w as usize]);
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if !is_key(pixels.get(i..i + 3)?) {
                rows[y as usize] += 1;
                cols[x as usize] += 1;
            }
        }
    }
    let span = |counts: &[u32]| {
        let most = *counts.iter().max()?;
        let enough = (most / 12).max(1);
        let first = counts.iter().position(|&c| c >= enough)?;
        let last = counts.iter().rposition(|&c| c >= enough)?;
        Some((first as f32, last as f32 + 1.0))
    };
    let ((x0, x1), (y0, y1)) = (span(&cols)?, span(&rows)?);
    Some([x0 / w as f32, y0 / h as f32, x1 / w as f32, y1 / h as f32])
}

/// The bulk of the piece: its thickest part (the oxygen's tank, not its hose). The largest square that fits wholly
/// inside the piece is found; then where squares nearly that big fit (the tank's body), grown back by their
/// half-width: thinner parts (a hose, its loop) leave nothing.
fn found_bulk(pixels: &[u8], w: u32, h: u32) -> Option<[f32; 4]> {
    found_bulk_of(pixels, w, h, |p| !is_key(p)).or_else(|| found_solid(pixels, w, h))
}

/// `found_bulk` of the pixels `wanted` picks out.
fn found_bulk_of(pixels: &[u8], w: u32, h: u32, wanted: impl Fn(&[u8]) -> bool) -> Option<[f32; 4]> {
    found_bulk_side(pixels, w, h, wanted).map(|(b, _)| b)
}

/// `found_bulk_of`, and the side of the largest square that fits wholly inside (pixels: how thick the bulk is).
fn found_bulk_side(pixels: &[u8], w: u32, h: u32, wanted: impl Fn(&[u8]) -> bool) -> Option<([f32; 4], f32)> {
    let (wu, hu) = (w as usize, h as usize);
    // (a summed table of the piece's pixels: any square's count at once)
    let mut sum = vec![0u32; (wu + 1) * (hu + 1)];
    for y in 0..hu {
        let mut row = 0u32;
        for x in 0..wu {
            let i = (y * wu + x) * 4;
            row += u32::from(wanted(pixels.get(i..i + 3)?));
            sum[(y + 1) * (wu + 1) + x + 1] = sum[y * (wu + 1) + x + 1] + row;
        }
    }
    // (where squares of half-width r fit: their bounds, grown back by r)
    let fits = |r: usize| -> Option<(usize, usize, usize, usize)> {
        let side = (2 * r + 1) as u32;
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for y in r..hu.saturating_sub(r) {
            let (a, b) = ((y - r) * (wu + 1), (y + r + 1) * (wu + 1));
            for x in r..wu.saturating_sub(r) {
                let n = sum[b + x + r + 1] + sum[a + x - r] - sum[a + x + r + 1] - sum[b + x - r];
                if n == side * side {
                    (x0, y0, x1, y1) = (x0.min(x - r), y0.min(y - r), x1.max(x + r + 1), y1.max(y + r + 1));
                }
            }
        }
        (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
    };
    // (the largest: halving the range each time)
    let (mut lo, mut hi) = (1usize, hu / 2);
    fits(lo)?;
    while hi > lo + 1 {
        let mid = (lo + hi) / 2;
        if fits(mid).is_some() { lo = mid } else { hi = mid }
    }
    let r = ((lo as f32) * 0.65).max(1.0) as usize;
    let (x0, y0, x1, y1) = fits(r)?;
    Some((
        [x0 as f32 / w as f32, y0 as f32 / h as f32, x1 as f32 / w as f32, y1 as f32 / h as f32],
        (2 * lo + 1) as f32,
    ))
}

/// The oxygen's close-up (x, y, width, height in the shot's pixels), found by its gauge alone (the thickest of the
/// shot's white: its face): the same on every tank, whatever its colour (the tanks are one model, shot alike). The
/// picture `GAUGE_SPAN` times the gauge's size high, the gauge at `GAUGE_AT` in it: the tank's top and the gauge, the
/// pouch off the left (as the blue tank's icon had it).
fn tank_top(pixels: &[u8], w: u32, h: u32, tank: Option<([f32; 4], f32)>) -> Option<[f32; 4]> {
    const GAUGE_SPAN: f32 = 6.4;
    const GAUGE_AT: (f32, f32) = (0.622, 0.212);
    // (the tank's colour no thicker than this of the picture's height (Mac's tanks: about a quarter); a thicker
    // one (another rider's tank, nearer) zoomed out to it)
    const TANK_MOST: f32 = 0.27;
    let gauge = found_bulk_of(pixels, w, h, |p| {
        // (bright and near grey: the gauge's face; a light tank's (the blue's) shine has colour in it)
        let (hi, lo) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
        !is_key(p) && lo > 175 && hi - lo < 25
    })?;
    let (wf, hf) = (w as f32, h as f32);
    let (gx, gy) = ((gauge[0] + gauge[2]) / 2.0 * wf, (gauge[1] + gauge[3]) / 2.0 * hf);
    let size = ((gauge[2] - gauge[0]) * wf).max((gauge[3] - gauge[1]) * hf);
    // (a gauge on the tank, its size near the tank's thickness (Mac's: about two thirds of it); else no gauge (a
    // bright, plain tank or a light bottle taken for one))
    if let Some((t, side)) = tank {
        let near = gx >= (t[0] * wf - side)
            && gx <= (t[2] * wf + side)
            && gy >= (t[1] * hf - side)
            && gy <= (t[3] * hf + side);
        if !near || size < side * 0.25 || size > side * 2.0 {
            return None;
        }
    }
    let aspect = OUT_W as f32 / OUT_H as f32;
    let mut ch = (size * GAUGE_SPAN).max(8.0);
    if let Some((_, side)) = tank {
        ch = ch.max(side / TANK_MOST);
    }
    let cw = ch * aspect;
    Some([gx - cw * GAUGE_AT.0, gy - ch * GAUGE_AT.1, cw, ch])
}

/// The oxygen's tank: the thick part of its colour (yellow, blue, olive...: its gauge, the pouch and the hose, grey,
/// left out, and anything thin).
fn found_yellow_side(pixels: &[u8], w: u32, h: u32) -> Option<([f32; 4], f32)> {
    found_bulk_side(pixels, w, h, |p| {
        // (any colour, not grey: the tanks are yellow, blue, olive...; the gauge, the pouch and the hose are grey)
        let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
        let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
        !is_key(p) && hi > 60 && hi - lo > 35
    })
}

/// How much of each pixel of a shot (framed as `compose` frames it) a piece covers (0 to 1): its pixels not the key's
/// made black, framed, and measured against the sky (`sky`: the key alone, framed).
fn coverage(pixels: &[u8], sky: &[u8], w: u32, h: u32, rect: [f32; 4]) -> Vec<f32> {
    if pixels.len() != (w * h * 4) as usize {
        return Vec::new();
    }
    let mut mask = pixels.to_vec();
    for p in mask.as_chunks_mut::<4>().0 {
        if !is_key(p) {
            p[0] = 0;
            p[1] = 0;
            p[2] = 0;
        }
    }
    let framed = compose(&mask, w, h, rect);
    framed
        .as_chunks::<4>()
        .0
        .iter()
        .zip(sky.as_chunks::<4>().0)
        .map(|(m, s)| {
            let lum = |p: &[u8]| f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2]);
            (1.0 - lum(m) / lum(s).max(1.0)).clamp(0.0, 1.0)
        })
        .collect()
}

fn is_key(p: &[u8]) -> bool {
    p[0] >= 248 && p[1] <= 10 && p[2] >= 248
}

/// How each piece is shot, after the game's own icons (each a close-up of the piece against the sky, filling the
/// picture and running off its edges): the part of its box wanted (fractions along x, y, z: low then high), the side
/// the camera looks from, the camera's up, and the room round it (under 1: the part runs off the picture's edges).
fn shot_of(slot: usize) -> ([f32; 6], Vec3, Vec3, f32) {
    let all = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    match slot {
        // (the board's nose end (it stands on its tail, its base to the camera), lying across, the nose to the right)
        BOARD_TYPE => ([0.0, 0.45, 0.0, 1.0, 1.0, 1.0], Vec3::new(0.25, 0.1, 1.0), Vec3::new(-1.0, 0.0, 0.0), 1.38),
        // (the wings, spread, from a little below and to the side; centred)
        WINGSUIT_TYPE => (all, Vec3::new(0.35, -0.15, 1.0), Vec3::Y, 1.15),
        // (the one axe lying across, its pick to the right)
        ICE_AXE_TYPE => (all, Vec3::new(0.02, 0.1, 1.0), Vec3::X, 1.15),
        // (the one knee pad, three-quarters, filling the picture)
        PROTECTION_TYPE => (all, Vec3::new(0.55, 0.25, 1.0), Vec3::Y, 1.15),
        // (the pack's back, straight on: its upper half, the solar panel)
        THERMAL_TYPE => ([0.18, 0.48, 0.5, 0.82, 0.92, 1.0], Vec3::new(0.0, 0.15, 1.0), Vec3::Y, 1.0),
        // (the tank alone (its hose and mask drawn in), lying aslant, its valve up to the right; centred, close)
        OXYGEN_TYPE => (all, Vec3::new(0.185, 0.38, 0.955), Vec3::new(-1.0, 0.45, 0.0), 1.15),
        // (the lamp on the band's front, from in front and below (the band's back, higher on the head, hidden behind
        // its front), close, centred)
        HEADLAMP_TYPE => ([0.35, 0.0, 0.6, 0.65, 0.55, 1.0], Vec3::new(0.3, -0.7, 1.0), Vec3::Y, 0.86),
        // (the lenses, from the front, a little to the left and below (the goggles tip back on the brow))
        GOGGLES_TYPE => ([0.0, 0.0, 0.6, 1.0, 1.0, 1.0], Vec3::new(-0.25, -0.35, 1.0), Vec3::Y, 1.15),
        // (a suit's top or bottom: turned a little, the camera to the left, for some of its side)
        JACKET_TYPE | PANTS_TYPE => (all, Vec3::new(-0.6, 0.0, 1.0), Vec3::Y, 1.08),
        _ => (all, Vec3::Z, Vec3::Y, 1.08),
    }
}

/// The close shot: the camera looking at the part wanted of the piece's box (`lo`..`hi`, the world) from its side,
/// moved in till all of that part fits the picture.
#[allow(clippy::too_many_arguments)]
fn framing(
    slot: usize,
    lo: Vec3,
    hi: Vec3,
    hips: Option<Vec3>,
    yaw: f32,
    piece_turn: Option<Quat>,
    panel: Option<(f32, f32)>,
    body: Option<(f32, f32)>,
) -> (Transform, f32) {
    let (part, from, up, margin) = shot_of(slot);
    // (turned about up from the piece's own side (the oxygen's other angles)); and with the piece, as it's turned from
    // Mac's (the camera where his is, from the piece)
    let turn = piece_turn.unwrap_or(Quat::IDENTITY) * Quat::from_rotation_y(yaw);
    let (from, up) = (turn * from, turn * up);
    let (lo, hi) = match (suit(slot), hips) {
        // (a suit's top or bottom: the chest to the knees about the waist, the upper body and the legs alike)
        (true, Some(h)) => {
            let w = ((hi.x - lo.x) / 2.0).min(0.35);
            (Vec3::new(h.x - w, h.y - SUIT_HALF_HEIGHT, h.z), Vec3::new(h.x + w, h.y + SUIT_HALF_HEIGHT, h.z + 0.15))
        }
        _ => {
            let size = hi - lo;
            let (a, b) =
                (lo + size * Vec3::new(part[0], part[1], part[2]), lo + size * Vec3::new(part[3], part[4], part[5]));
            if slot == THERMAL_TYPE {
                // (the thermal pack: the part shown as much of its body as before (its straps left out), the solar
                // panel in its middle; no panel found, the body's upper part, as before)
                let (b0, b1) = body.unwrap_or((lo.y, hi.y));
                let half = (b1 - b0) * (part[4] - part[1]) / 2.0;
                let mid = match panel {
                    Some((p0, p1)) => (p0 + p1) / 2.0,
                    None => b0 + (b1 - b0) * (part[1] + part[4]) / 2.0,
                };
                (Vec3::new(a.x, mid - half, a.z), Vec3::new(b.x, mid + half, b.z))
            } else {
                (a, b)
            }
        }
    };
    fit(lo, hi, from, up, margin)
}

/// A camera looking from `from` (a direction) at the box `lo`..`hi`, `up` its up, as near as it can be with every
/// corner of the box in the picture (with `margin` of room), the box centred.
fn fit(lo: Vec3, hi: Vec3, from: Vec3, up: Vec3, margin: f32) -> (Transform, f32) {
    let aspect = OUT_W as f32 / OUT_H as f32;
    let ty = (CLOSE_FOV / 2.0).tan() / margin;
    let tx = ty * aspect;
    let corners: Vec<Vec3> = (0..8)
        .map(|i| {
            Vec3::new(
                if i & 1 == 0 { lo.x } else { hi.x },
                if i & 2 == 0 { lo.y } else { hi.y },
                if i & 4 == 0 { lo.z } else { hi.z },
            )
        })
        .collect();
    let dir = from.normalize();
    let mut target = (lo + hi) / 2.0;
    let mut dist = 2.0f32;
    for _ in 0..3 {
        let look = Transform::from_translation(target + dir).looking_at(target, up);
        let (f, r, u) = (look.forward().as_vec3(), look.right().as_vec3(), look.up().as_vec3());
        // (the nearest distance with every corner inside the picture's edges)
        let fits = |d: f32| {
            let e = target + dir * d;
            corners.iter().all(|&p| {
                let v = p - e;
                let z = v.dot(f);
                z > 0.01 && v.dot(r).abs() <= z * tx && v.dot(u).abs() <= z * ty
            })
        };
        let (mut a, mut b) = (0.01f32, 50.0f32);
        for _ in 0..40 {
            let m = (a + b) / 2.0;
            if fits(m) { b = m } else { a = m }
        }
        dist = b;
        let eye = target + dir * dist;
        // (centred: the corners' spread in the picture, its middle moved to the picture's middle)
        let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for &p in &corners {
            let v = p - eye;
            let z = v.dot(f).max(0.01);
            let (sx, sy) = (v.dot(r) / z, v.dot(u) / z);
            (x0, x1, y0, y1) = (x0.min(sx), x1.max(sx), y0.min(sy), y1.max(sy));
        }
        let shift = r * ((x0 + x1) / 2.0 * b) + u * ((y0 + y1) / 2.0 * b);
        target += shift;
    }
    (Transform::from_translation(target + dir * dist).looking_at(target, up), CLOSE_FOV)
}

/// Pieces centred in the icon by what the close shot shows of them (not by their box): how much of the icon's height
/// (or width) they fill.
fn centred_fill(slot: usize) -> Option<f32> {
    match slot {
        // (the pads inside the menus' icon frame, which covers the picture's edges: close between its top and bottom)
        PROTECTION_TYPE => Some(0.84),
        ICE_AXE_TYPE => Some(0.94),
        WINGSUIT_TYPE => Some(0.96),
        // (the tank's top and its gauge filling the picture (a little of the hose beside them))
        OXYGEN_TYPE => Some(0.92),
        GOGGLES_TYPE => Some(0.95),
        _ => None,
    }
}

/// The goggles' lens colour, as the game's own icons have it (`pulsegoggles0`: blue, 1 green, 2 yellow, 3 red, 4
/// pink): the model has one lens for them all.
fn lens_tint(name: &str) -> Option<[f32; 3]> {
    let n: usize = name.strip_prefix("pulsegoggles")?.split('~').next()?.parse().ok()?;
    const TINTS: [[f32; 3]; 5] =
        [[45.0, 105.0, 215.0], [70.0, 185.0, 55.0], [235.0, 195.0, 45.0], [220.0, 45.0, 40.0], [225.0, 85.0, 185.0]];
    Some(TINTS[n % TINTS.len()])
}

/// The lenses (the shot's bluish-grey: blue above red and green; the frame and strap are grey or black) coloured
/// `tint`, their shading kept (each lens pixel's brightness against the lenses' mean).
fn tint_lenses(pixels: &mut [u8], tint: [f32; 3]) {
    let lens = |p: &[u8]| {
        let cast = f32::from(p[2]) - f32::from(p[0].max(p[1]));
        ((cast - 1.0) / 6.0).clamp(0.0, 1.0)
    };
    let luma = |p: &[u8]| 0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]);
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    for p in pixels.as_chunks::<4>().0 {
        if is_key(p) {
            continue;
        }
        let k = lens(p);
        sum += luma(p) * k;
        weight += k;
    }
    if weight < 50.0 {
        return;
    }
    let mean = (sum / weight).max(1.0);
    for p in pixels.as_chunks_mut::<4>().0 {
        if is_key(p) {
            continue;
        }
        let k = lens(p);
        if k == 0.0 {
            continue;
        }
        let shade = luma(p) / mean;
        for c in 0..3 {
            let to = (tint[c] * shade).clamp(0.0, 255.0);
            p[c] = (f32::from(p[c]) + (to - f32::from(p[c])) * k).round() as u8;
        }
    }
}

/// The piece moved a little in the icon (the part of the shot taken moved the other way): right and up, fractions of
/// the icon. A piece taken from the whole shot is taken from a slightly smaller part of it (so the shot's edges stay
/// out of the icon).
fn nudged(slot: usize, rect: [f32; 4]) -> [f32; 4] {
    let (right, up, inset) = match slot {
        HEADLAMP_TYPE => (-0.1, 0.06, 0.8),
        ICE_AXE_TYPE => (0.0, 0.06, 1.0),
        _ => return rect,
    };
    let [x, y, w, h] = rect;
    let (nw, nh) = (w * inset, h * inset);
    let (x, y) = (x + (w - nw) / 2.0, y + (h - nh) / 2.0);
    [x - right * nw, y + up * nh, nw, nh]
}

/// The part of the close shot (x, y, width, height in its pixels; the icon's shape) with the piece (what isn't the key
/// colour) in its middle, filling `fill` of it.
fn crop_round(slot: usize, pixels: &[u8], w: u32, h: u32, fill: f32) -> [f32; 4] {
    let whole = [0.0, 0.0, w as f32, h as f32];
    let bounds = if slot == OXYGEN_TYPE {
        // (the tank's top and its gauge, close: halfway from the tank's middle to the gauge, the tank's size zoomed
        // past)
        let tank = found_yellow_side(pixels, w, h);
        if let Some(rect) = tank_top(pixels, w, h, tank) {
            return rect;
        }
        tank.map(|(b, _)| b).or_else(|| found_bulk(pixels, w, h))
    } else {
        found_solid(pixels, w, h)
    };
    let Some([x0, y0, x1, y1]) = bounds else { return whole };
    let aspect = OUT_W as f32 / OUT_H as f32;
    let (pw, ph) = ((x1 - x0) * w as f32, (y1 - y0) * h as f32);
    let ch = (ph / fill).max(pw / (fill * aspect)).max(8.0);
    let cw = ch * aspect;
    let (cx, cy) = ((x0 + x1) / 2.0 * w as f32, (y0 + y1) / 2.0 * h as f32);
    [cx - cw / 2.0, cy - ch / 2.0, cw, ch]
}

/// The close shot as the icon: the part `rect` of it (x, y, width, height in its pixels; past its edges, the sky)
/// shrunk to the icon's size (each icon pixel the mean of 4 x 4 samples, so the piece's edges are smooth), the key
/// colour made a plain gradient (the portraits' grey, lighter lower down).
fn compose(pixels: &[u8], w: u32, h: u32, rect: [f32; 4]) -> Vec<u8> {
    const K: u32 = 4;
    let (ow, oh) = (OUT_W, OUT_H);
    let mut out = vec![0u8; (ow * oh * 4) as usize];
    for oy in 0..oh {
        for ox in 0..ow {
            let mut sum = [0.0f32; 3];
            for sy in 0..K {
                let fy = (oy as f32 + (sy as f32 + 0.5) / K as f32) / oh as f32;
                let sky = [0, 1, 2].map(|c| SKY_TOP[c] + (SKY_BOTTOM[c] - SKY_TOP[c]) * fy);
                let y = rect[1] + fy * rect[3];
                for sx in 0..K {
                    let fx = (ox as f32 + (sx as f32 + 0.5) / K as f32) / ow as f32;
                    let x = rect[0] + fx * rect[2];
                    let p = (x >= 0.0 && y >= 0.0 && (x as u32) < w && (y as u32) < h)
                        .then(|| {
                            let i = (((y as u32) * w + x as u32) * 4) as usize;
                            pixels.get(i..i + 3)
                        })
                        .flatten()
                        .filter(|p| !is_key(p));
                    for c in 0..3 {
                        sum[c] += p.map_or(sky[c], |p| f32::from(p[c]));
                    }
                }
            }
            let n = (K * K) as f32;
            let o = ((oy * ow + ox) * 4) as usize;
            for c in 0..3 {
                out[o + c] = (sum[c] / n).round().clamp(0.0, 255.0) as u8;
            }
            out[o + 3] = 255;
        }
    }
    out
}

/// The render world: each shot asked for, copied from its picture (as drawn this frame) and read back.
fn read_shots(images: Res<RenderAssets<GpuImage>>, device: Res<RenderDevice>, queue: Res<RenderQueue>) {
    let asked: Vec<(u64, AssetId<Image>, UVec2)> = {
        let mut reads = READS.lock().unwrap_or_else(|e| e.into_inner());
        if reads.is_empty() {
            return;
        }
        // (a picture not on the GPU yet: asked again next frame)
        let (ready, waiting): (Vec<_>, Vec<_>) = reads.drain(..).partition(|(_, id, _)| images.get(*id).is_some());
        *reads = waiting;
        ready
    };
    if asked.is_empty() {
        return;
    }
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor { label: Some("ssx_icon_studio_read") });
    let mut buffers = Vec::new();
    for (ticket, id, size) in asked {
        let Some(gpu) = images.get(id) else { continue };
        let row = (size.x * 4).next_multiple_of(256);
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("ssx_icon_studio_read"),
            size: u64::from(row * size.y),
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            TexelCopyTextureInfo {
                texture: &gpu.texture,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            TexelCopyBufferInfo {
                buffer: &buffer,
                layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
        );
        buffers.push((ticket, buffer, size, row));
    }
    queue.submit([encoder.finish()]);
    for (_, b, ..) in &buffers {
        b.slice(..).map_async(MapMode::Read, |_| {});
    }
    if let Err(e) = device.poll(PollType::wait_indefinitely()) {
        error!("icon studio: waiting for the GPU: {e}");
        return;
    }
    let mut done = READ_BACK.lock().unwrap_or_else(|e| e.into_inner());
    for (ticket, b, size, row) in buffers {
        let data = match b.slice(..).get_mapped_range() {
            Ok(d) => d,
            Err(e) => {
                error!("icon studio: reading a shot back: {e}");
                b.unmap();
                continue;
            }
        };
        let line = (size.x * 4) as usize;
        let mut out = Vec::with_capacity(line * size.y as usize);
        for y in 0..size.y as usize {
            let start = y * row as usize;
            out.extend_from_slice(&data[start..start + line]);
        }
        drop(data);
        b.unmap();
        done.push((ticket, out));
    }
}
