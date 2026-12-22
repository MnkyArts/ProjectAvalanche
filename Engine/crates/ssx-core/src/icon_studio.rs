//! A port addition (the HD Icons mod): the equipment's icons drawn from the 3-D models. The menus ask for an icon by
//! its picture's name (`griff_top_7`, `alex_oxygen_1`) as they load it; the game renders the piece of gear on its
//! rider (once: the picture is kept on disk), or has a picture drawn for it (the mods' and the geotags', which have no
//! model), and hands the picture back for the menus to show in the original's place. Only while the mod is on (its
//! folder mounted); the menus work the same without it (the Custom Event Menus mod's too), with the game's icons.

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);

/// The mod on or off (set once, as the mods are mounted, before any menu loads an icon).
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// A rendered icon: its name, size in pixels and its pixels (RGBA, 8 bits a channel, straight alpha).
#[derive(Clone, Debug)]
pub struct RenderedIcon {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct Studio {
    asked: HashSet<String>,
    requests: Vec<String>,
    /// Icons a list will show (asked for ahead, before the menus load them), and those asked for so.
    ahead: HashSet<String>,
    soon: Vec<String>,
    rendered: Vec<RenderedIcon>,
}

static STUDIO: Mutex<Option<Studio>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Studio) -> T) -> T {
    let mut g = STUDIO.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(|| Studio {
        asked: HashSet::new(),
        requests: Vec::new(),
        ahead: HashSet::new(),
        soon: Vec::new(),
        rendered: Vec::new(),
    });
    f(s)
}

/// The icon's name as asked for: the picture's file name, lower case, without its folder or extension.
pub fn icon_name(path: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    stem.to_ascii_lowercase()
}

/// The menus loaded this icon: rendered from its model if it has one (asked once a run of the game).
pub fn request(name: &str) {
    if name.is_empty() || !enabled() || baked_file(name).is_some() {
        return;
    }
    with(|s| {
        if s.asked.insert(name.to_string()) {
            s.requests.push(name.to_string());
        }
    });
}

/// The icons asked for since last time.
pub fn take_requests() -> Vec<String> {
    with(|s| std::mem::take(&mut s.requests))
}

/// An icon a list will show, asked for ahead (once a run of the game): read from disk or rendered after those the
/// menus have loaded, so it's ready when they do. (The menus loading it ask for it again, first.)
pub fn prefetch(name: &str) {
    if name.is_empty() || !enabled() || baked_file(name).is_some() {
        return;
    }
    with(|s| {
        if !s.asked.contains(name) && s.ahead.insert(name.to_string()) {
            s.soon.push(name.to_string());
        }
    });
}

/// The icons asked for ahead since last time.
pub fn take_prefetches() -> Vec<String> {
    with(|s| std::mem::take(&mut s.soon))
}

/// An icon rendered (or read from disk), for the menus.
pub fn deliver(icon: RenderedIcon) {
    with(|s| s.rendered.push(icon));
}

/// The icons rendered since last time.
pub fn take_rendered() -> Vec<RenderedIcon> {
    with(|s| std::mem::take(&mut s.rendered))
}

/// Every icon the menus can show (each rider's suits, boards, gear and mods), listed once a run of the game: those not
/// baked yet rendered and baked, behind those the menus ask for (all baked up front, not as they're first seen).
static BAKE_ALL: Mutex<(bool, Vec<String>)> = Mutex::new((false, Vec::new()));

/// Whether the icons are still to be listed for baking (once a run, the mod on).
pub fn bake_listing_wanted() -> bool {
    enabled() && !BAKE_ALL.lock().unwrap_or_else(|e| e.into_inner()).0
}

/// The icons' listing begun (`bake_list` follows, from its thread).
pub fn bake_listing_begun() {
    BAKE_ALL.lock().unwrap_or_else(|e| e.into_inner()).0 = true;
}

/// Every icon the menus can show, for baking (those baked already left out).
pub fn bake_list(names: Vec<String>) {
    let names: Vec<String> = names.into_iter().filter(|n| baked_file(n).is_none()).collect();
    let mut g = BAKE_ALL.lock().unwrap_or_else(|e| e.into_inner());
    g.0 = true;
    g.1.extend(names);
}

/// The icons listed for baking since last time (some at a time: each is looked for on disk).
pub fn take_bake_list() -> Vec<String> {
    let mut g = BAKE_ALL.lock().unwrap_or_else(|e| e.into_inner());
    let n = g.1.len().min(40);
    g.1.drain(..n).collect()
}

/// A PNG's (or a shipped WebP's) pixels: its width, height and RGBA (8 bits a channel), if it reads.
pub type Decode = fn(&[u8]) -> Option<(u32, u32, Vec<u8>)>;

/// The baked icons' folder (in the mod's: `hd-icons/baked`) and how a picture of it is read (the game's PNG reader).
static BAKED: Mutex<Option<(std::path::PathBuf, Decode)>> = Mutex::new(None);
/// The icons baked (their names, and whether the picture is a shipped WebP rather than a PNG baked here), as the
/// folder had them and as baked since.
static BAKED_NAMES: Mutex<Option<std::collections::HashMap<String, bool>>> = Mutex::new(None);
/// The Enhanced Menus mod's icons made beforehand (its `icons/hd-icons.pack`), if the mod's on and has them.
static PACK: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// The icons made beforehand: the pack file the mod ships (set once, as the mods are mounted).
pub fn set_pack(file: Option<std::path::PathBuf>) {
    *PACK.lock().unwrap_or_else(|e| e.into_inner()) = file;
}

pub fn pack() -> Option<std::path::PathBuf> {
    PACK.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The baked icons (the HD Icons mod): the icons rendered from the 3-D models kept in the mod's own folder, one PNG an
/// icon (by its name), loaded in the originals' places as the menus load them: never the game's picture first, never
/// rendered again.
pub fn set_baked(dir: std::path::PathBuf, decode: Decode) {
    // (a PNG baked here before a WebP shipped with the mod, when both are there)
    let mut names = std::collections::HashMap::new();
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let p = e.path();
        let Some(ext) = p.extension().and_then(|x| x.to_str()).map(str::to_ascii_lowercase) else { continue };
        let Some(name) = p.file_stem().and_then(|s| s.to_str()).map(str::to_ascii_lowercase) else { continue };
        match ext.as_str() {
            "png" => {
                names.insert(name, false);
            }
            "webp" => {
                names.entry(name).or_insert(true);
            }
            _ => {}
        }
    }
    *BAKED_NAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some(names);
    *BAKED.lock().unwrap_or_else(|e| e.into_inner()) = Some((dir, decode));
}

/// An icon baked since (its picture written to the folder).
pub fn mark_baked(name: &str) {
    if let Some(n) = BAKED_NAMES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        n.insert(name.to_ascii_lowercase(), false);
    }
}

/// An icon shipped with the mod, unpacked since (its WebP written to the folder; one baked here kept before it).
pub fn mark_shipped(name: &str) {
    if let Some(n) = BAKED_NAMES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        n.entry(name.to_ascii_lowercase()).or_insert(true);
    }
}

/// The icon's baked picture's file, if it's baked.
pub fn baked_file(name: &str) -> Option<std::path::PathBuf> {
    let webp = *BAKED_NAMES.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(name)?;
    let g = BAKED.lock().unwrap_or_else(|e| e.into_inner());
    let (dir, _) = g.as_ref()?;
    Some(dir.join(format!("{name}.{}", if webp { "webp" } else { "png" })))
}

/// The icon's baked picture, read, if it's baked (and the mod's on).
pub fn baked(name: &str) -> Option<RenderedIcon> {
    if name.is_empty() || !enabled() {
        return None;
    }
    let decode = BAKED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, d)| *d)?;
    let bytes = std::fs::read(baked_file(name)?).ok()?;
    let (width, height, rgba) = decode(&bytes)?;
    (u64::from(width) * u64::from(height) * 4 == rgba.len() as u64 && width > 0).then(|| RenderedIcon {
        name: name.to_string(),
        width,
        height,
        rgba,
    })
}
