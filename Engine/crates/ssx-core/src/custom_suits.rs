//! A port addition (the Custom Event Menus mod): suits of the player's own. The shop's suits list (its jackets) starts
//! with a "+" tile, which asks what to make:
//! - "Create Suit": the rider's default suit, each piece of it (hat, goggles, jacket, pants, gloves, boots,
//!   backpack) in a colour picked on a colour wheel (its brightness on a slider), or left as it is; its glowing parts'
//!   glow in a colour picked too.
//! - "Import Suit": a picture for its jacket, picked in the rider's own folder in
//!   %LOCALAPPDATA%\Project Avalanche\CustomSuits ("Mac", "Retro Mac": made if it isn't there, with a note on how; a
//!   picture picked elsewhere copied in). Each picture there is a suit the shop lists for that rider (the newest first,
//!   after the "+"; one in CustomSuits itself, as before, for every rider), its pieces' colours picked as it's bought;
//!   a picture beside it named `<name>_pants.png` draws its pants. The rider's pieces' own pictures are written in its
//!   folder's Templates folder as templates (`_template_<rider>_jacket.png`, `..._pants.png`, ...) once the rider's
//!   shown in a custom suit.
//!
//! A bought suit's look (its pieces' colours, its picture) is kept with its item's key and source in custom_suits.txt.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A suit's pieces, as the shop names them.
/// (kept in this order: a look's kept so; the shop shows them in `SHOWN_ORDER`)
pub const PIECES: [&str; 9] = ["Hat", "Goggles", "Jacket", "Pants", "Gloves", "Boots", "Backpack", "Pads", "Helmet"];
/// The pieces as the shop lists them (a helmet after the hat, the pads between the gloves and the boots).
pub const SHOWN_ORDER: [usize; 9] = [0, 8, 1, 2, 3, 4, 7, 5, 6];
pub const HAT: usize = 0;
pub const GOGGLES: usize = 1;
pub const JACKET: usize = 2;
pub const PANTS: usize = 3;
pub const PADS: usize = 7;
/// A rider's helmet (their headlamp gear: a helmet or hat with a lamp on it), worn over their hair or hat.
pub const HELMET: usize = 8;

/// Parts of one piece's design that are another's (a rider's default suit's): coloured (and finished) with it, not
/// listed with their own piece. Each: the rider, the piece and its part (0 the first), and the piece and part it's
/// coloured with. (Eddie's pants' pads: his pants' second and third colours, his Pads' first and second (he has no pads
/// of his own: his Pads row made of them, `set_regions`). Mac's black hat under his hood: his jacket's fourth colour,
/// his Hat. Elise's knee pads' strap, drawn on her pants: her pants' third colour, her Pads' second.)
pub const LINKS: [(&str, usize, usize, usize, usize); 5] = [
    ("eddie", PANTS, 1, PADS, 0),
    ("eddie", PANTS, 2, PADS, 1),
    ("mac", JACKET, 4, HAT, 0),
    ("elise", PANTS, 2, PADS, 1),
    ("mac", JACKET, 3, PADS, 1),
];

/// The parts coloured with a piece's part (its own first), for a rider.
pub fn linked(rider: &str, piece: usize, part: usize) -> Vec<(usize, usize)> {
    let mut out = vec![(piece, part)];
    out.extend(
        LINKS.iter().filter(|l| l.0.eq_ignore_ascii_case(rider) && (l.3, l.4) == (piece, part)).map(|l| (l.1, l.2)),
    );
    out
}

/// Whether a piece's part is coloured with another's (not listed with its own piece), for a rider.
pub fn is_linked(rider: &str, piece: usize, part: usize) -> bool {
    LINKS.iter().any(|l| l.0.eq_ignore_ascii_case(rider) && (l.1, l.2) == (piece, part))
}

/// A rider's model's part (its boarder slot's name) as a suit's piece, if it's one.
pub fn piece_of(slot: &str) -> Option<usize> {
    Some(match slot {
        // (a hat: its headgear, or its hair (a rider's hat is often their hair's model: a beanie over it))
        "headgear" | "hair" => 0,
        "goggles" => 1,
        "jackets" => 2,
        "pants" => 3,
        "gloves" => 4,
        "boots" => 5,
        "oxygentank" | "thermal" => 6,
        "protection" => 7,
        "headlamp" => 8,
        _ => return None,
    })
}

/// How many colours (its design's parts, each its own colour: a jacket's green, its white pattern, its orange zip) a
/// piece is told apart into, at most: a known design's (Retro Kaori's jacket: its cloth, its panels, their lines,
/// the shirt under it and its words); `FOUND_REGIONS` worked out from its colours alone.
pub const REGIONS: usize = 5;
pub const FOUND_REGIONS: usize = 4;

/// A suit's look: each piece's colours, one for each part of its design (its first, its second, ...; none, as it
/// is), its glowing parts' glow's colour (none, as they are), and the picture its jacket's drawn in (its file in the
/// folder), if it's an imported suit.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Look {
    pub colours: [[Option<[u8; 3]>; REGIONS]; 9],
    /// Each piece's parts' finish: how glossy (-100, glossy, to 100, matte; 0 as it is) and how metallic (0 to 100).
    pub finish: [[(i8, u8); REGIONS]; 9],
    pub glow: Option<[u8; 3]>,
    /// Each piece's parts that glow (in its glow's colour, `glow`, if it has one) as well as any glowing places of
    /// their own.
    pub glows: [[bool; REGIONS]; 9],
    pub picture: Option<String>,
}

/// A colour as `rrggbb`.
pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("{r:02x}{g:02x}{b:02x}")
}

fn parse_rgb(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// A look as kept: each piece's colours (each `rrggbb`, or `-`, a `/` between them), its glow's (`g=rrggbb`), then
/// its picture's file after a `|`.
pub fn encode(look: &Look) -> String {
    let one = |c: &Option<[u8; 3]>| c.map_or_else(|| "-".to_string(), hex);
    // (the helmet's only if it has colours: a look without one kept as it was before there were helmets)
    let pieces = if look.colours[HELMET].iter().all(Option::is_none) { HELMET } else { PIECES.len() };
    // (a piece's parts past `FOUND_REGIONS` only if it has them: a look without kept as it was before)
    let parts = |n: usize, extra: bool| if extra { n } else { n.min(FOUND_REGIONS) };
    let colours: Vec<String> = look.colours[..pieces]
        .iter()
        .map(|p| {
            p[..parts(REGIONS, p[FOUND_REGIONS..].iter().any(Option::is_some))]
                .iter()
                .map(one)
                .collect::<Vec<_>>()
                .join("/")
        })
        .chain(std::iter::once(format!("g={}", one(&look.glow))))
        .collect();
    let mut colours = colours.join(",");
    // (its finish, if it has one: `f=` each piece's parts' `gloss.metal` (a `/` between them, a `;` between pieces))
    if look.finish.iter().flatten().any(|f| *f != (0, 0)) {
        let pieces = if look.finish[HELMET].iter().all(|f| *f == (0, 0)) { HELMET } else { PIECES.len() };
        let f: Vec<String> = look.finish[..pieces]
            .iter()
            .map(|p| {
                p[..parts(REGIONS, p[FOUND_REGIONS..].iter().any(|f| *f != (0, 0)))]
                    .iter()
                    .map(|(g, m)| format!("{g}.{m}"))
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .collect();
        colours.push_str(&format!(",f={}", f.join(";")));
    }
    // (its glowing parts, if any: `e=` each piece's parts as a hex digit (its first part 1, its second 2, ...))
    if look.glows.iter().flatten().any(|g| *g) {
        let e: Vec<String> = look
            .glows
            .iter()
            .map(|p| format!("{:x}", p.iter().enumerate().fold(0u8, |b, (k, g)| b | (u8::from(*g) << k))))
            .collect();
        colours.push_str(&format!(",e={}", e.join(";")));
    }
    match &look.picture {
        Some(p) => format!("{colours}|{p}"),
        None => colours,
    }
}

pub fn decode(s: &str) -> Option<Look> {
    let (colours, picture) = match s.split_once('|') {
        Some((c, p)) => (c, Some(p.trim().to_string()).filter(|p| !p.is_empty())),
        None => (s, None),
    };
    let mut look = Look { picture, ..Look::default() };
    let mut tokens: Vec<&str> = colours.split(',').collect();
    if let Some(at) = tokens.iter().position(|t| t.starts_with("f=")) {
        let f = tokens.remove(at).trim_start_matches("f=");
        for (i, piece) in f.split(';').enumerate().take(PIECES.len()) {
            for (r, part) in piece.split('/').enumerate().take(REGIONS) {
                if let Some((g, m)) = part.split_once('.') {
                    look.finish[i][r] = (g.parse().unwrap_or(0), m.parse().unwrap_or(0));
                }
            }
        }
    }
    if let Some(at) = tokens.iter().position(|t| t.starts_with("e=")) {
        let e = tokens.remove(at).trim_start_matches("e=");
        for (i, piece) in e.split(';').enumerate().take(PIECES.len()) {
            let bits = u8::from_str_radix(piece, 16).unwrap_or(0);
            for (k, glow) in look.glows[i].iter_mut().enumerate().take(REGIONS) {
                *glow = bits & (1 << k) != 0;
            }
        }
    }
    // (an older look's: seven pieces, then its glow, no `g=`)
    let old = tokens.len() == 8 && !tokens.iter().any(|t| t.starts_with("g="));
    for (i, c) in tokens.into_iter().enumerate() {
        if let Some(g) = c.strip_prefix("g=") {
            look.glow = parse_rgb(g);
            continue;
        }
        if old && i == 7 {
            look.glow = parse_rgb(c);
            continue;
        }
        match i {
            // (an older look's piece one colour (no `/`): every part of it that colour)
            i if i < PIECES.len() && !c.contains('/') => look.colours[i] = [parse_rgb(c); REGIONS],
            i if i < PIECES.len() => {
                for (r, one) in c.split('/').enumerate().take(REGIONS) {
                    look.colours[i][r] = parse_rgb(one);
                }
            }
            _ => {}
        }
    }
    Some(look)
}

/// A colour's hue (0 to 1, round), saturation and brightness (0 to 1).
pub fn to_hsv([r, g, b]: [u8; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= f32::EPSILON {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let s = if max <= f32::EPSILON { 0.0 } else { d / max };
    (h, s, max)
}

/// The icons' names' looks, by their tags' numbers (an icon's name carries a short tag, not the whole look).
static TAGGED: Mutex<BTreeMap<String, Look>> = Mutex::new(BTreeMap::new());

/// An icon's name's tag for a suit in a look of the player's (`~suit-<its look's number>`: its picture's version in
/// it, so a new picture under an old name isn't taken for the old one).
pub fn tag(look: &Look) -> String {
    let version = look.picture.as_deref().map(version).unwrap_or_default();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in encode(look).bytes().chain(version.bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let id = format!("{h:016x}");
    if let Ok(mut t) = TAGGED.lock() {
        t.insert(id.clone(), look.clone());
    }
    format!("~suit-{id}")
}

/// A tag of an icon's name (without its `~`): the look, if it's a suit's (`suit-<number>`) and its look is known.
pub fn parse_tag(t: &str) -> Option<Look> {
    let id = t.strip_prefix("suit-")?;
    TAGGED.lock().ok()?.get(id).cloned()
}

static OWNED: Mutex<Option<BTreeMap<(u32, u8), Look>>> = Mutex::new(None);
static PLAYER: Mutex<Option<Look>> = Mutex::new(None);
static PREVIEW: Mutex<Option<Look>> = Mutex::new(None);
static SHOP: Mutex<Vec<(u32, Look)>> = Mutex::new(Vec::new());

fn owned_path() -> Option<PathBuf> {
    Some(crate::app_dir()?.join("custom_suits.txt"))
}

fn with_owned<R>(f: impl FnOnce(&mut BTreeMap<(u32, u8), Look>) -> R) -> R {
    let mut g = OWNED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let m = g.get_or_insert_with(|| {
        let mut m = BTreeMap::new();
        let Some(text) = owned_path().and_then(|p| std::fs::read_to_string(p).ok()) else { return m };
        for line in text.lines() {
            let Some((head, look)) = line.split_once('\t') else { continue };
            let mut w = head.split_whitespace();
            let key = w.next().and_then(|k| u32::from_str_radix(k.trim_start_matches("0x"), 16).ok());
            let src = w.next().and_then(|s| s.parse::<u8>().ok());
            if let (Some(key), Some(src), Some(look)) = (key, src, decode(look)) {
                m.insert((key, src), look);
            }
        }
        m
    });
    f(m)
}

fn save_owned(m: &BTreeMap<(u32, u8), Look>) {
    let Some(p) = owned_path() else { return };
    let text: String = m.iter().map(|((k, s), l)| format!("{k:08x} {s}\t{}\n", encode(l))).collect();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(p, text);
}

/// A bought suit's look, if it's one of the player's (its picture left out if it's gone from the folder).
pub fn owned(key: u32, src: u8) -> Option<Look> {
    let mut look = with_owned(|m| m.get(&(key, src)).cloned())?;
    if look.picture.as_deref().is_some_and(|p| !exists(p)) {
        look.picture = None;
    }
    Some(look)
}

pub fn set_owned(key: u32, src: u8, look: &Look) {
    with_owned(|m| {
        m.insert((key, src), look.clone());
        save_owned(m);
    });
}

/// A bought item no longer a suit of the player's (sold, or its key given to a new item).
pub fn clear_owned(key: u32, src: u8) {
    with_owned(|m| {
        if m.remove(&(key, src)).is_some() {
            save_owned(m);
        }
    });
}

/// The suit the player rides in this run: its look, if it's one of theirs.
pub fn set_player(look: Option<Look>) {
    if let Ok(mut p) = PLAYER.lock() {
        *p = look;
    }
}

pub fn player() -> Option<Look> {
    PLAYER.lock().ok().and_then(|p| p.clone())
}

/// How many parts of its design a piece has at least: goggles two (their lens, and the rest of them), however near
/// their colours are; others one.
pub fn least_parts(piece: usize) -> usize {
    if piece == GOGGLES { 2 } else { 1 }
}

/// Whether a piece's design has thin lines on it of a part of their own (pants: Mac's pants' lines, a colour or a
/// lighter shade of the cloth's, washed out with it in a bright colour unless coloured on their own)
/// (`suit_colours::regions_and_weights_lines`).
pub fn line_parts(piece: usize) -> bool {
    piece == PANTS
}

/// Whether a piece's design may be a rider's own known one (`suit_designs`: worked out from all its colours where it
/// has several (jackets, pants, oxygen tanks), else from its one picture): every piece (goggles only Griff's (his lens's
/// many colours not told apart from his frame's by their colours): others' found as solid areas of their picture).
pub fn known_designs(piece: usize) -> bool {
    piece < PIECES.len()
}

/// A rider's part's piece (`piece_of`), its others' slots known: a rider with no hair or headgear has their hat drawn
/// on their head (Mac's black hat under his hood, Travis' beanie): its head the Hat (only its hat coloured, as its
/// known design has it: its face never).
pub fn piece_in(slot: &str, slots: &[String]) -> Option<usize> {
    piece_of(slot).or_else(|| (slot == "head" && !slots.iter().any(|s| piece_of(s) == Some(HAT))).then_some(HAT))
}

/// A rider's head drawn in a look as well as their hair (`piece_in` its piece none: their hair the Hat): their hair
/// painted on it too, under its strands (Zoe's), coloured as their hair (only its places, as its known design has
/// them; a head not known, as it is).
pub fn hair_head(slot: &str, slots: &[String]) -> Option<usize> {
    (slot == "head" && slots.iter().any(|s| s == "hair")).then_some(HAT)
}

/// Whether a piece's design's parts are solid areas of its picture (goggles: their lens, their frame): thin lines and
/// specks of one part's colour within another (a frame's light bevels, the colour of a light lens) are that other's
/// (`suit_colours::solidify`).
pub fn solid_parts(piece: usize) -> bool {
    piece == GOGGLES
}

/// The hat's and the helmet's rows' names for the rider shown (`head_names`).
static HEAD_NAMES: Mutex<(&str, &str)> = Mutex::new(("Hat", "Helmet"));

pub fn set_head_names(names: (&'static str, &'static str)) {
    if let Ok(mut n) = HEAD_NAMES.lock() {
        *n = names;
    }
}

/// The jacket's and the goggles' rows' names for the rider shown (`jacket_name`, `goggles_name`).
static WORN_NAMES: Mutex<(&str, &str)> = Mutex::new(("Jacket", "Goggles"));

pub fn set_worn_names(names: (&'static str, &'static str)) {
    if let Ok(mut n) = WORN_NAMES.lock() {
        *n = names;
    }
}

/// Jackets that are shirts (Retro Zoe's, Retro Elise's), by their known designs.
const SHIRT_JACKETS: [&str; 2] = ["dlczoe_jacket", "dlcelise_jacket"];
/// Goggles that are glasses (Retro Elise's), by their known designs.
const GLASSES_GOGGLES: [&str; 1] = ["dlcelise_goggles"];

/// A rider's jacket's row's name: Shirt if its known design `jacket_design` is a shirt's, else Jacket.
pub fn jacket_name(jacket_design: Option<&str>) -> &'static str {
    if jacket_design.is_some_and(|d| SHIRT_JACKETS.iter().any(|s| d.starts_with(s))) { "Shirt" } else { "Jacket" }
}

/// A rider's goggles' row's name: Glasses if its known design `goggles_design` is glasses', else Goggles.
pub fn goggles_name(goggles_design: Option<&str>) -> &'static str {
    if goggles_design.is_some_and(|d| GLASSES_GOGGLES.iter().any(|s| d.starts_with(s))) { "Glasses" } else { "Goggles" }
}

/// Hair that's a hat (its model a beanie over the hair: Moby's), by its known design.
const HAIR_HATS: [&str; 1] = ["moby_hair"];
/// Headlamps that are hats (a cap or beanie with the lamp on it), by their known designs (Alex's drawn with her
/// headgear's picture: its design alex_headlamp_hat; Retro Eddie's cap; others: a helmet, or the lamp on its strap
/// round the head, a Helmet).
const HEADLAMP_HATS: [&str; 6] =
    ["alex_headlamp", "travis_headlamp", "tyler_headlamp", "elise_headlamp", "dlcmoby_headlamp", "dlceddie_headlamp"];
/// Headlamps that are headphones (Kaori's, with the lamp on them), by their known designs.
const HEADLAMP_HEADPHONES: [&str; 1] = ["kaori_headlamp"];

/// A rider's hat's and helmet's rows' names: its hat's (its headgear's or its hair's (`hat_slot`), its known design
/// `hat_design`) Hair if it's hair, else Hat (a headgear, or hair that's a hat: Moby's beanie); its headlamp's (known
/// design `helmet_design`) Hat if it's a hat or cap (and the rider's other row isn't a Hat already), Headphones if it's
/// headphones, else Helmet.
pub fn head_names(
    hat_slot: Option<&str>,
    hat_design: Option<&str>,
    helmet_design: Option<&str>,
) -> (&'static str, &'static str) {
    let starts = |d: Option<&str>, list: &[&str]| d.is_some_and(|d| list.iter().any(|l| d.starts_with(l)));
    let hat = if hat_slot == Some("hair") && !starts(hat_design, &HAIR_HATS) { "Hair" } else { "Hat" };
    let hat_row = hat_slot.is_some() && hat == "Hat";
    let helmet = if starts(helmet_design, &HEADLAMP_HATS) && !hat_row {
        "Hat"
    } else if starts(helmet_design, &HEADLAMP_HEADPHONES) {
        "Headphones"
    } else {
        "Helmet"
    };
    (hat, helmet)
}

/// A piece's name as the shop shows it (the hat's and the helmet's as the rider shown has them: `head_names`).
/// Whether a piece's parts can be set to glow (its colour wheel's glow toggle) for the rider shown: hair can't.
pub fn can_glow(piece: usize) -> bool {
    has_finish(piece)
}

/// A piece's parts that glow in a look: those set to, if it has a glow's colour.
pub fn glowing_parts(look: Option<&Look>, piece: usize) -> [bool; REGIONS] {
    look.filter(|l| l.glow.is_some()).and_then(|l| l.glows.get(piece).copied()).unwrap_or_default()
}

/// Whether a piece's colours have a finish (its gloss's and metal's sliders) for the rider shown: hair none.
pub fn has_finish(piece: usize) -> bool {
    !(piece == HAT && piece_name(HAT) == "Hair")
}

pub fn piece_name(piece: usize) -> &'static str {
    let names = HEAD_NAMES.lock().map(|n| *n).unwrap_or(("Hat", "Helmet"));
    match piece {
        HAT => names.0,
        HELMET => names.1,
        JACKET => WORN_NAMES.lock().map(|n| n.0).unwrap_or("Jacket"),
        GOGGLES => WORN_NAMES.lock().map(|n| n.1).unwrap_or("Goggles"),
        _ => PIECES.get(piece).copied().unwrap_or(""),
    }
}

/// Whether the suit the player rides in this run glows (a glowing suit, or one of theirs with a glow of its own).
static PLAYER_GLOWING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_player_glowing(on: bool) {
    PLAYER_GLOWING.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn player_glowing() -> bool {
    PLAYER_GLOWING.load(std::sync::atomic::Ordering::Relaxed)
}

/// The parts (each its piece and its part) a highlighted swatch colours, pulsed white on the 3-D rider to show where
/// they are; and whether only once (the keys gone on to another swatch's wheel), not for as long as it's highlighted.
pub type Flash = (Vec<(usize, usize)>, bool);
static FLASH: Mutex<Option<Flash>> = Mutex::new(None);

pub fn set_flash(flash: Option<Flash>) {
    if let Ok(mut f) = FLASH.lock() {
        *f = flash;
    }
}

pub fn flash() -> Option<Flash> {
    FLASH.lock().ok().and_then(|f| f.clone())
}

/// A suit being made in the shop (its look as picked so far), shown on the 3-D rider meanwhile.
pub fn set_preview(look: Option<Look>) {
    if look.is_none() {
        set_flash(None);
    }
    if let Ok(mut p) = PREVIEW.lock() {
        *p = look;
    }
}

pub fn preview() -> Option<Look> {
    PREVIEW.lock().ok().and_then(|p| p.clone())
}

/// The shop's custom suits as listed (each one's item key there, and its look: the "+" tile's the default suit).
pub fn set_shop(list: Vec<(u32, Look)>) {
    if let Ok(mut s) = SHOP.lock() {
        *s = list;
    }
}

pub fn shop(key: u32) -> Option<Look> {
    SHOP.lock().ok()?.iter().find(|s| s.0 == key).map(|s| s.1.clone())
}

/// The 3-D rider's suit's pieces' colours as it's shown (each piece's design's parts' own colours, the most of it
/// first; none for a piece it hasn't): told by the showcase, for the shop's custom suit's rows.
static SHOWN_REGIONS: Mutex<(String, Vec<Vec<[u8; 3]>>)> = Mutex::new((String::new(), Vec::new()));

/// The 3-D rider's (its name's) suit's pieces' colours, as shown.
pub fn set_regions(rider: &str, mut regions: Vec<Vec<[u8; 3]>>) {
    // (a piece the rider hasn't of their own, made of the parts of another coloured with it (`LINKS`): Eddie's Pads,
    // his pants' pads)
    for &(who, from, part, to, to_part) in &LINKS {
        if !who.eq_ignore_ascii_case(rider) || regions.get(to).is_none_or(|t| t.len() > to_part) {
            continue;
        }
        let Some(c) = regions.get(from).and_then(|f| f.get(part)).copied() else { continue };
        if regions[to].len() == to_part {
            regions[to].push(c);
        }
    }
    if let Ok(mut r) = SHOWN_REGIONS.lock()
        && (r.0 != rider || r.1 != regions)
    {
        *r = (rider.to_string(), regions);
    }
}

pub fn regions() -> Vec<Vec<[u8; 3]>> {
    SHOWN_REGIONS.lock().map(|r| r.1.clone()).unwrap_or_default()
}

/// The 3-D rider whose suit's colours those are.
pub fn regions_rider() -> String {
    SHOWN_REGIONS.lock().map(|r| r.0.clone()).unwrap_or_default()
}

/// The folder changed by the game itself (a picture deleted): looked at again at once.
static CHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn take_changed() -> bool {
    CHANGED.swap(false, std::sync::atomic::Ordering::SeqCst)
}

/// A suit's picture deleted from the folder (to the Recycle Bin, so it can be got back), its pants' picture with it,
/// on a thread of its own. False if it isn't there.
pub fn recycle(name: &str) -> bool {
    let Some(p) = path(name).filter(|p| p.is_file()) else { return false };
    if let Some(pants) = pants_of(name).and_then(|n| path(&n)) {
        crate::custom_boards::recycle_path(pants, &CHANGED);
    }
    crate::custom_boards::recycle_path(p, &CHANGED)
}

// The folder of pictures.

const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "bmp", "tga", "webp"];
/// A picture's pants' picture's name ends so (`<name>_pants.png`).
const PANTS_SUFFIX: &str = "_pants";

pub fn dir() -> Option<PathBuf> {
    Some(crate::app_dir()?.join("CustomSuits"))
}

/// A rider's folder's name in the folder ("mac" "Mac", "dlcmac" "Retro Mac": the rider as the game names them).
pub fn rider_folder(rider: &str) -> String {
    let clean: String = rider.chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_').collect();
    let clean = clean.trim().to_lowercase();
    let (retro, base) = match clean.strip_prefix("dlc") {
        Some(b) if !b.is_empty() => (true, b.to_string()),
        _ => (false, clean),
    };
    let mut c = base.chars();
    let name = c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect());
    let name = if name.is_empty() { "Rider".to_string() } else { name };
    if retro { format!("Retro {name}") } else { name }
}

/// A rider's own folder (its templates, its suits' pictures), made if it isn't there (the folder too, with its note).
pub fn ensure_rider_dir(rider: &str) -> Option<PathBuf> {
    let d = ensure_dir()?.join(rider_folder(rider));
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

/// The folder, made if it isn't there (with a note on what to put in it).
pub fn ensure_dir() -> Option<PathBuf> {
    let d = dir()?;
    std::fs::create_dir_all(&d).ok()?;
    let note = d.join("README.txt");
    let text = "Custom suits for the SSX shop (the Custom Event Menus mod).\r\n\r\n\
             Each rider has a folder of their own here (Mac, Retro Mac, ...): their imported suits' pictures, and\r\n\
             a Templates folder in it with their default suit's templates.\r\n\r\n\
             In the shop's suits list, choose the + tile, then \"Import Suit\": the picker opens in that rider's\r\n\
             folder. Pick a PNG: it's copied there (if it isn't there already) and its suit shows up first in the\r\n\
             rider's list, its pieces' colours to pick and to buy. Pictures put in a rider's folder (PNG, JPG, BMP,\r\n\
             TGA or WebP) show up in that rider's list; pictures put here, outside the riders' folders, in every\r\n\
             rider's. The picture's name (without its extension) is the suit's name. Delete a picture and its suits\r\n\
             go back to the rider's own jacket.\r\n\r\n\
             The picture draws the suit's jacket. A picture beside it named <name>_pants.png draws its pants.\r\n\r\n\
             _template_<rider>_<piece>.png in a rider's Templates folder: the rider's default suit's own pictures\r\n\
             (jacket, pants, gloves, ...). Paint over a copy of one (same size: the parts sit where they are in it)\r\n\
             and save it in the rider's folder under a name of its own (picking a template itself copies it there\r\n\
             as \"Custom Suit\").\r\n\
             _template_<rider>_<piece>_coverage.png: white where that picture's seen on the rider.\r\n\r\n\
             \"Create Suit\" needs no picture: it's the rider's default suit with each piece (hat, goggles,\r\n\
             jacket, pants, gloves, boots, backpack) in a colour you pick.\r\n";
    if std::fs::read_to_string(&note).ok().as_deref() != Some(text) {
        let _ = std::fs::write(&note, text);
    }
    move_templates_in(&d);
    Some(d)
}

/// A rider's folder's folder of its templates.
const TEMPLATES: &str = "Templates";

/// The templates written from before, in the folder itself or in a rider's own folder
/// (`_template_<rider>_<piece>.png`), moved into their riders' Templates folders (once: none left there after).
fn move_templates_in(d: &Path) {
    let mut places = vec![d.to_path_buf()];
    if let Ok(read) = std::fs::read_dir(d) {
        places.extend(read.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()));
    }
    for at in places {
        let Ok(read) = std::fs::read_dir(&at) else { continue };
        for e in read.flatten() {
            if !e.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let Some(rider) =
                name.strip_prefix("_template_").and_then(|r| r.split('_').next()).filter(|r| !r.is_empty())
            else {
                continue;
            };
            let to = d.join(rider_folder(rider)).join(TEMPLATES);
            if std::fs::create_dir_all(&to).is_ok() && !to.join(&name).exists() {
                let _ = std::fs::rename(e.path(), to.join(&name));
            }
        }
    }
}

static PICKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PICKED: Mutex<Option<Option<String>>> = Mutex::new(None);

/// A picture asked for: a file picker opened in the rider's folder (made first if it isn't there), over the game.
/// False if it couldn't be (or already is).
pub fn pick_picture(rider: &str) -> bool {
    use std::sync::atomic::Ordering::SeqCst;
    if PICKING.swap(true, SeqCst) {
        return false;
    }
    let Some(d) = ensure_rider_dir(rider) else {
        PICKING.store(false, SeqCst);
        return false;
    };
    let folder = rider_folder(rider);
    let spawned = std::thread::Builder::new().name("custom-suit-picker".into()).spawn(move || {
        // (its name as the shop knows it: in the rider's folder)
        let got = crate::custom_boards::run_picker(&d, "Pick a picture for your suit's jacket")
            .and_then(|p| crate::custom_boards::import_into(&d, &p, "Custom Suit"))
            .map(|f| format!("{folder}/{f}"));
        if let Ok(mut p) = PICKED.lock() {
            *p = Some(got);
        }
        PICKING.store(false, SeqCst);
    });
    if spawned.is_err() {
        PICKING.store(false, SeqCst);
    }
    spawned.is_ok()
}

/// The file picker's answer, once it's closed: `Some(Some(file))` a picture picked (in the folder now), `Some(None)`
/// cancelled.
pub fn take_picked() -> Option<Option<String>> {
    PICKED.lock().ok()?.take()
}

/// A rider's suits' pictures (their names in the folder: in the rider's own folder `<folder>/<file>`, and the
/// folder's own (every rider's)), the newest first: not the templates, nor a picture's pants'.
pub fn list(rider: &str) -> Vec<String> {
    let Some(d) = dir() else { return Vec::new() };
    move_templates_in(&d);
    let folder = rider_folder(rider);
    let mut found: Vec<(std::time::SystemTime, String)> = Vec::new();
    for (at, prefix) in [(d.join(&folder), format!("{folder}/")), (d.clone(), String::new())] {
        let Ok(read) = std::fs::read_dir(&at) else { continue };
        found.extend(read.flatten().filter_map(|e| {
            if !e.file_type().is_ok_and(|t| t.is_file()) {
                return None;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let ext = Path::new(&name).extension()?.to_string_lossy().to_lowercase();
            if name.starts_with("_template")
                || !EXTENSIONS.contains(&ext.as_str())
                || stem(&name).to_lowercase().ends_with(PANTS_SUFFIX)
            {
                return None;
            }
            let when = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            Some((when, format!("{prefix}{name}")))
        }));
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|f| f.1).collect()
}

/// A picture's full path.
pub fn path(name: &str) -> Option<PathBuf> {
    Some(dir()?.join(name))
}

pub fn exists(name: &str) -> bool {
    path(name).is_some_and(|p| p.is_file())
}

/// A picture's name without its extension.
pub fn stem(name: &str) -> String {
    crate::custom_boards::stem(name)
}

/// The picture drawing a picture's suit's pants (`<its name>_pants.<any picture's extension>`), if there's one.
pub fn pants_of(name: &str) -> Option<String> {
    let s = stem(name);
    // (beside it: in its rider's folder if it's in one)
    let folder = name.rfind(['/', '\\']).map_or("", |at| &name[..=at]);
    EXTENSIONS.iter().map(|e| format!("{folder}{s}{PANTS_SUFFIX}.{e}")).find(|n| exists(n))
}

/// Which picture a name's file is now (its last change and size).
pub fn version(name: &str) -> String {
    let meta = path(name).and_then(|p| std::fs::metadata(p).ok());
    let changed =
        meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    let stamp = changed.map_or(0, |d| d.as_millis() as u64) ^ meta.map_or(0, |m| m.len()).rotate_left(40);
    format!("{stamp:x}")
}

/// A rider's template of a piece ("jacket", "pants"): its path in the rider's Templates folder (made if it isn't there;
/// one from before, in the folder itself or the rider's own, moved in).
pub fn template_path(rider: &str, part: &str) -> Option<PathBuf> {
    let file: String = rider.chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-').collect();
    let file = format!("_template_{}_{part}.png", file.trim().replace(' ', "_"));
    let d = dir()?;
    let own = d.join(rider_folder(rider));
    let templates = own.join(TEMPLATES);
    let to = templates.join(&file);
    if !to.exists() && std::fs::create_dir_all(&templates).is_ok() {
        for old in [own.join(&file), d.join(&file)] {
            if old.is_file() {
                let _ = std::fs::rename(&old, &to);
                break;
            }
        }
    }
    Some(to)
}

/// A suit's name from its picture's: "Suit" after it, unless it already says "suit"; "Glowing" before that, if it's
/// a glowing suit.
pub fn suit_name(stem: &str, glowing: bool) -> String {
    let head = match stem.rfind(" (") {
        Some(at) if stem.ends_with(')') => &stem[..at],
        _ => stem,
    };
    let has = |w: &str| head.split_whitespace().any(|x| x.eq_ignore_ascii_case(w));
    match (has("suit"), glowing && !has("glowing")) {
        (true, _) => stem.to_string(),
        (false, true) => format!("{stem} Glowing Suit"),
        (false, false) => format!("{stem} Suit"),
    }
}

/// A bought custom suit's name: the game's name for it with "Custom" before its "Suit" (and before "Glowing", if it
/// glows: "Mac's Legendary Custom Glowing Suit (#95)"); "Glowing" put in if its look has a glow of its own.
pub fn custom_name(name: &str, glowing: bool) -> String {
    let mut words: Vec<String> = name.split(' ').map(str::to_string).collect();
    if words.iter().any(|w| w.eq_ignore_ascii_case("custom")) {
        return name.to_string();
    }
    let Some(suit) = words.iter().rposition(|w| w.eq_ignore_ascii_case("suit")) else {
        return format!("Custom {name}");
    };
    let glow_at = suit.checked_sub(1).filter(|&i| words[i].eq_ignore_ascii_case("glowing"));
    match glow_at {
        Some(g) => words.insert(g, "Custom".into()),
        None if glowing => {
            words.insert(suit, "Glowing".into());
            words.insert(suit, "Custom".into());
        }
        None => words.insert(suit, "Custom".into()),
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn kaoris_headlamp_is_headphones() {
        assert_eq!(head_names(Some("hair"), Some("kaori_hair"), Some("kaori_headlamp")), ("Hair", "Headphones"));
        let zoe = ["head".to_string(), "hair".to_string(), "jackets".to_string()];
        assert_eq!((piece_in("head", &zoe), hair_head("head", &zoe), hair_head("hair", &zoe)), (None, Some(HAT), None));
        assert_eq!(head_names(Some("hair"), Some("dlckaori_hair"), None), ("Hair", "Helmet"));
        assert_eq!(head_names(Some("hair"), Some("dlcmoby_hair"), Some("dlcmoby_headlamp_05")), ("Hair", "Hat"));
        assert_eq!(head_names(None, None, Some("travis_headlamp")), ("Hat", "Hat"));
        assert_eq!(jacket_name(Some("dlczoe_jacket")), "Shirt");
        assert_eq!(jacket_name(Some("zoe_jacket")), "Jacket");
        assert_eq!(jacket_name(None), "Jacket");
        assert_eq!(jacket_name(Some("dlcelise_jacket")), "Shirt");
        assert_eq!(goggles_name(Some("dlcelise_goggles")), "Glasses");
        assert_eq!(goggles_name(Some("elise_goggles_00")), "Goggles");
        assert_eq!(head_names(Some("hair"), Some("alex_hair"), Some("alex_headlamp_hat")), ("Hair", "Hat"));
        assert_eq!(head_names(Some("hair"), Some("dlceddie_hair"), Some("dlceddie_headlamp_05")), ("Hair", "Hat"));
    }

    use super::*;

    #[test]
    fn looks_kept_and_read_back() {
        let mut l = Look::default();
        l.colours[2][0] = Some([0x12, 0xab, 0xff]);
        l.colours[2][3] = Some([0x10, 0xab, 0xff]);
        l.colours[6][1] = Some([0, 0, 0]);
        l.finish[2][1] = (-40, 70);
        l.finish[7][3] = (100, 0);
        assert_eq!(decode(&encode(&l)), Some(l.clone()));
        l.glow = Some([1, 2, 3]);
        l.glows[2][1] = true;
        l.glows[5] = [true, false, true, false, true];
        l.colours[2][4] = Some([9, 8, 7]);
        assert_eq!(decode(&encode(&l)), Some(l.clone()));
        l.picture = Some("My Suit.png".into());
        assert_eq!(decode(&encode(&l)), Some(l.clone()));
        // (a look with no fifth parts kept as before them: four a piece)
        let mut four = Look::default();
        four.colours[2][0] = Some([1, 2, 3]);
        assert!(encode(&four).starts_with("-/-/-/-,-/-/-/-,010203/-/-/-,"), "{}", encode(&four));
        assert_eq!(decode(&encode(&Look::default())), Some(Look::default()));
        let t = tag(&l);
        assert_eq!(parse_tag(&t[1..]), Some(l));
    }

    #[test]
    fn custom_names() {
        assert_eq!(
            custom_name("Mac's Legendary Glowing Suit (#95)", false),
            "Mac's Legendary Custom Glowing Suit (#95)"
        );
        assert_eq!(custom_name("Mac's Rare Suit (#12)", false), "Mac's Rare Custom Suit (#12)");
        assert_eq!(custom_name("Mac's Rare Suit (#12)", true), "Mac's Rare Custom Glowing Suit (#12)");
        assert_eq!(custom_name("Mac's Rare Custom Suit (#12)", true), "Mac's Rare Custom Suit (#12)");
    }

    #[test]
    fn names() {
        assert_eq!(suit_name("Tiger", false), "Tiger Suit");
        assert_eq!(suit_name("Tiger", true), "Tiger Glowing Suit");
        assert_eq!(suit_name("Custom Suit (2)", false), "Custom Suit (2)");
    }

    #[test]
    fn hsv_round() {
        let (h, s, v) = to_hsv([255, 0, 0]);
        assert!(h.abs() < 1e-4 && (s - 1.0).abs() < 1e-4 && (v - 1.0).abs() < 1e-4);
        for c in [[0x14, 0x14, 0x16], [0xc8, 0x1e, 0x1e], [0x6e, 0xc6, 0xff], [0xd4, 0xa0, 0x17]] {
            let (h, s, v) = to_hsv(c);
            let back = crate::board_glow::from_hsv(h, s, v);
            for k in 0..3 {
                assert!((i32::from(back[k]) - i32::from(c[k])).abs() <= 1, "{c:?} {back:?}");
            }
        }
    }
}
