//! A port addition for mods: the menus' 3-D rider showcase (the 3D Rider Select mod). On the equipment screen's
//! rider step the highlighted rider stands in 3-D, in its suit and gear, doing its idle, in its card in the list (the
//! one showing its portrait pictures, not faded) in place of its portrait; the others keep their portraits. A script switches it on
//! (`setRiderShowcase`); the game does the rest.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);
/// The highlighted rider's portrait pictures' name (`mac`): its card in the list is the one with those pictures.
static PORTRAIT: Mutex<String> = Mutex::new(String::new());
static PORTRAIT_HIDDEN: AtomicBool = AtomicBool::new(false);
/// The highlighted card's portrait on the screen (fractions of the drawing's width and height: x0, y0, x1, y1): as
/// found while the menus were last drawn, and as being found in the drawing under way (with its size in pixels).
static SLOT: Mutex<Option<[f32; 4]>> = Mutex::new(None);
/// A slot found in the drawing under way, and the drawing's size in pixels.
type Found = (Option<[f32; 4]>, (f32, f32));
static FOUND: Mutex<Found> = Mutex::new((None, (1.0, 1.0)));

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_highlight_portrait(name: &str) {
    if let Ok(mut p) = PORTRAIT.lock()
        && *p != name
    {
        *p = name.to_string();
    }
}

pub fn highlight_portrait() -> String {
    PORTRAIT.lock().map(|p| p.clone()).unwrap_or_default()
}

/// While its 3-D rider shows: the highlighted card's portrait isn't drawn.
pub fn set_portrait_hidden(on: bool) {
    PORTRAIT_HIDDEN.store(on, Ordering::Relaxed);
}

pub fn portrait_hidden() -> bool {
    PORTRAIT_HIDDEN.load(Ordering::Relaxed)
}

/// The menus' drawing starts (nothing found yet), `width` x `height` pixels.
pub fn begin_frame(width: u32, height: u32) {
    if let Ok(mut f) = FOUND.lock() {
        *f = (None, (width.max(1) as f32, height.max(1) as f32));
    }
    if let Ok(mut c) = CARDS_FOUND.lock() {
        *c = Cards::default();
    }
    if let Ok(mut c) = CLIP_FOUND.lock() {
        *c = None;
    }
}

/// The part of the rider's view to show (fractions of the screen; none: all of it): found while drawing, kept once the
/// drawing's done.
static CLIP_FOUND: Mutex<Option<[f32; 4]>> = Mutex::new(None);
static CLIP: Mutex<Option<[f32; 4]>> = Mutex::new(None);

/// The rider's view shown only within this (in the drawing's pixels: the highlighted card's inner frame).
pub fn found_clip(rect: [f32; 4]) {
    let (w, h) = FOUND.lock().map_or((1.0, 1.0), |f| f.1);
    if let Ok(mut c) = CLIP_FOUND.lock() {
        *c = Some([rect[0] / w, rect[1] / h, rect[2] / w, rect[3] / h]);
    }
}

/// Where the rider's view is shown, if not all of it (fractions of the screen).
pub fn clip() -> Option<[f32; 4]> {
    CLIP.lock().ok().and_then(|c| *c)
}

/// The rider step's cards as drawn (fractions of the screen): the highlighted one, the others, and the level for
/// sale's X prompt and price (for the mouse).
#[derive(Clone, Debug, Default)]
struct Cards {
    highlighted: Option<[f32; 4]>,
    others: Vec<[f32; 4]>,
    /// Each other card's rider (its portrait's name; empty when not known), as `others`.
    names: Vec<String>,
    prompt: Option<[f32; 4]>,
}
static CARDS_FOUND: Mutex<Cards> =
    Mutex::new(Cards { highlighted: None, others: Vec::new(), names: Vec::new(), prompt: None });
static CARDS_SHOWN: Mutex<Cards> =
    Mutex::new(Cards { highlighted: None, others: Vec::new(), names: Vec::new(), prompt: None });

fn fraction(rect: [f32; 4]) -> [f32; 4] {
    let (w, h) = FOUND.lock().map(|f| f.1).unwrap_or((1.0, 1.0));
    [rect[0] / w, rect[1] / h, rect[2] / w, rect[3] / h]
}

/// A card of the rider list drawn (in the drawing's pixels): the highlighted one or another.
pub fn found_card(rect: [f32; 4], highlighted: bool) {
    let r = fraction(rect);
    if let Ok(mut c) = CARDS_FOUND.lock() {
        if highlighted {
            c.highlighted = Some(r);
        } else if c.others.len() < 64 {
            c.others.push(r);
            c.names.push(String::new());
        }
    }
}

/// How many of the list's other cards were found so far in the drawing under way.
pub fn cards_found() -> usize {
    CARDS_FOUND.lock().map_or(0, |c| c.others.len())
}

/// The last of the list's other cards found in the drawing under way (fractions of the screen).
pub fn last_card_found() -> Option<[f32; 4]> {
    CARDS_FOUND.lock().ok().and_then(|c| c.others.last().copied())
}

/// The rider of the last of the list's other cards found (its portrait's name).
pub fn name_last_card(name: &str) {
    if let Ok(mut c) = CARDS_FOUND.lock()
        && let Some(n) = c.names.last_mut()
    {
        *n = name.to_string();
    }
}

/// The rider of the list's card (not the highlighted one) under the mouse pointer, when it's known.
pub fn hovered_rider() -> Option<String> {
    let (x, y) = POINTER.lock().ok().and_then(|p| *p)?;
    rider_at(x, y)
}

/// Whether a point of the screen (fractions) is on the highlighted card.
pub fn on_highlighted(x: f32, y: f32) -> bool {
    CARDS_SHOWN.lock().ok().and_then(|c| c.highlighted).is_some_and(|h| inside(&h, x, y))
}

/// The rider of the list's other card at a point of the screen (fractions), when it's known.
pub fn rider_at(x: f32, y: f32) -> Option<String> {
    let c = CARDS_SHOWN.lock().ok()?.clone();
    if c.highlighted.is_some_and(|h| inside(&h, x, y)) {
        return None;
    }
    let mid = |r: &[f32; 4]| (r[0] + r[2]) * 0.5;
    c.others
        .iter()
        .zip(&c.names)
        .filter(|(r, n)| inside(r, x, y) && !n.is_empty())
        .min_by(|a, b| (mid(a.0) - x).abs().total_cmp(&(mid(b.0) - x).abs()))
        .map(|(_, n)| n.clone())
}

/// Where `rider`'s card is drawn, from the highlighted one: 0 when it's the highlighted one, then how many cards to the
/// right (or, below 0, to the left), as the list shows them. `None` when its card isn't drawn.
pub fn rider_offset(rider: &str) -> Option<i32> {
    if highlight_portrait() == rider {
        return Some(0);
    }
    let c = CARDS_SHOWN.lock().ok()?.clone();
    let h = c.highlighted?;
    let mid = |r: &[f32; 4]| (r[0] + r[2]) * 0.5;
    let hx = mid(&h);
    let r = c.others.iter().zip(&c.names).find(|(_, n)| *n == rider).map(|(r, _)| *r)?;
    let at = mid(&r);
    let mut xs: Vec<f32> = c.others.iter().map(mid).collect();
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    Some(if at > hx {
        xs.iter().filter(|&&m| m > hx && m <= at + 1e-4).count() as i32
    } else {
        -(xs.iter().filter(|&&m| m < hx && m >= at - 1e-4).count() as i32)
    })
}

/// How many cards the list must move to bring `rider` to the highlighted place, the shorter way round: right of 0
/// (the cards coming in from the right), left below it. `None` when it's not in the list.
pub fn steps_to(rider: &str) -> Option<i32> {
    let order = list_order();
    let n = order.len() as i32;
    let at = order.iter().position(|r| r == rider)? as i32;
    let from = order.iter().position(|r| *r == highlight_portrait())? as i32;
    let forward = (at - from).rem_euclid(n.max(1));
    Some(if forward <= n / 2 { forward } else { forward - n })
}

/// A suit's perk highlighted or picked in the shop's drop-down: whether it makes the head and the hands big, shown on the
/// 3-D rider meanwhile (none: no suit's drop-down up, the rider as its own suit has it).
static BIG_PREVIEW: Mutex<Option<(bool, bool)>> = Mutex::new(None);

pub fn set_big_preview(big: Option<(bool, bool)>) {
    if let Ok(mut b) = BIG_PREVIEW.lock() {
        *b = big;
    }
}

pub fn big_preview() -> Option<(bool, bool)> {
    BIG_PREVIEW.lock().ok().and_then(|b| *b)
}

/// The level for sale's X prompt and price drawn (in the drawing's pixels).
pub fn found_prompt(rect: [f32; 4]) {
    let r = fraction(rect);
    if let Ok(mut c) = CARDS_FOUND.lock() {
        c.prompt = Some(r);
    }
}

fn inside(r: &[f32; 4], x: f32, y: f32) -> bool {
    (r[0]..=r[2]).contains(&x) && (r[1]..=r[3]).contains(&y)
}

/// The rider list's card at a point of the screen (fractions): 0 the highlighted one, then how many cards to its right
/// (or, below 0, to its left) as the list shows them.
pub fn card_at(x: f32, y: f32) -> Option<i32> {
    let c = CARDS_SHOWN.lock().ok()?.clone();
    let h = c.highlighted?;
    if inside(&h, x, y) {
        return Some(0);
    }
    let mid = |r: &[f32; 4]| (r[0] + r[2]) * 0.5;
    let hx = mid(&h);
    let mut xs: Vec<f32> = c.others.iter().map(mid).collect();
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    let hit =
        c.others.iter().filter(|r| inside(r, x, y)).min_by(|a, b| (mid(a) - x).abs().total_cmp(&(mid(b) - x).abs()));
    let n = match hit {
        // (a card drawn there: how many cards it is from the highlighted one)
        Some(r) => {
            let at = mid(r);
            if at > hx {
                xs.iter().filter(|&&m| m > hx && m <= at + 1e-4).count() as i32
            } else {
                -(xs.iter().filter(|&&m| m < hx && m >= at - 1e-4).count() as i32)
            }
        }
        // (none found there, but level with the cards: as many card spacings as it is from the highlighted one)
        None => {
            let band = h[1]..=(h[1] + (h[3] - h[1]) * 0.8);
            if !band.contains(&y) {
                return None;
            }
            let spacing = xs
                .windows(2)
                .map(|w| w[1] - w[0])
                .filter(|d| *d > 1e-3)
                .min_by(f32::total_cmp)
                .unwrap_or((h[2] - h[0]) * 0.8)
                .max(1e-3);
            let from = if x > h[2] { x - h[2] } else { x - h[0] };
            let k = (from.abs() / spacing).floor() as i32 + 1;
            if x > h[2] { k } else { -k }
        }
    };
    (n != 0).then_some(n)
}

/// The mouse pointer on the rider step (fractions of the screen), while it's shown there.
static POINTER: Mutex<Option<(f32, f32)>> = Mutex::new(None);

/// The mouse pointer on the rider step (fractions of the screen), while it's shown there.
pub fn pointer() -> Option<(f32, f32)> {
    POINTER.lock().ok().and_then(|p| *p)
}

pub fn set_pointer(at: Option<(f32, f32)>) {
    if let Ok(mut p) = POINTER.lock() {
        *p = at;
    }
}

/// The rider list's card (not the highlighted one) under the mouse pointer, as last drawn (fractions of the screen):
/// it's drawn a little larger, edged in a blue glow.
pub fn hovered_card() -> Option<[f32; 4]> {
    let (x, y) = POINTER.lock().ok().and_then(|p| *p)?;
    let c = CARDS_SHOWN.lock().ok()?.clone();
    if c.highlighted.is_some_and(|h| inside(&h, x, y)) {
        return None;
    }
    let mid = |r: &[f32; 4]| (r[0] + r[2]) * 0.5;
    c.others.into_iter().filter(|r| inside(r, x, y)).min_by(|a, b| (mid(a) - x).abs().total_cmp(&(mid(b) - x).abs()))
}

/// Whether a point of the screen (fractions) is on the level for sale's X prompt and price.
pub fn on_prompt(x: f32, y: f32) -> bool {
    level_offer() && CARDS_SHOWN.lock().ok().and_then(|c| c.prompt).is_some_and(|r| inside(&r, x, y))
}

/// Whether the highlighted card was found yet in the drawing under way.
pub fn slot_found() -> bool {
    FOUND.lock().is_ok_and(|f| f.0.is_some())
}

/// The highlighted card's portrait, found while drawing (in the drawing's pixels); the first one counts.
pub fn found_slot(rect: [f32; 4]) {
    if let Ok(mut f) = FOUND.lock()
        && f.0.is_none()
    {
        let (w, h) = f.1;
        f.0 = Some([rect[0] / w, rect[1] / h, rect[2] / w, rect[3] / h]);
    }
}

/// The menus' drawing ends: what it found is the slot.
pub fn end_frame() {
    let found = FOUND.lock().ok().and_then(|f| f.0);
    if let Ok(mut s) = SLOT.lock() {
        *s = found;
    }
    let clip = CLIP_FOUND.lock().ok().and_then(|c| *c);
    if let Ok(mut c) = CLIP.lock() {
        *c = clip;
    }
    let cards = CARDS_FOUND.lock().map(|c| c.clone()).unwrap_or_default();
    if let Ok(mut c) = CARDS_SHOWN.lock() {
        *c = cards;
    }
}

/// Where the highlighted card's portrait is (fractions of the screen), when the menus show it.
pub fn slot() -> Option<[f32; 4]> {
    SLOT.lock().ok().and_then(|s| *s)
}

static DRAGGED: AtomicBool = AtomicBool::new(false);

/// Whether a point of the screen (fractions of its width and height) is on the 3-D rider (its card's view).
pub fn over_model(x: f32, y: f32) -> bool {
    (portrait_hidden() || gear_view())
        && slot().is_some_and(|[x0, y0, x1, y1]| (x0..=x1).contains(&x) && (y0..=y1).contains(&y))
}

/// A press on the 3-D rider turned it (a drag), rather than being a click: the menus then don't get it.
pub fn set_dragged(on: bool) {
    DRAGGED.store(on, Ordering::Relaxed);
}

pub fn dragged() -> bool {
    DRAGGED.load(Ordering::Relaxed)
}

/// The list's riders in the game's order (their portraits' names): the rider step lays its cards out by it.
static ORDER: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn set_list_order(names: Vec<String>) {
    if let Ok(mut o) = ORDER.lock()
        && *o != names
    {
        *o = names;
    }
}

pub fn list_order() -> Vec<String> {
    ORDER.lock().map(|o| o.clone()).unwrap_or_default()
}

/// The equipment screen's gear steps (past the rider step): the chosen rider stands in 3-D in a view of its own on the
/// left (in place of its card), the screen's options in a column to its right.
static GEAR_VIEW: AtomicBool = AtomicBool::new(false);

pub fn set_gear_view(on: bool) {
    GEAR_VIEW.store(on, Ordering::Relaxed);
}

pub fn gear_view() -> bool {
    GEAR_VIEW.load(Ordering::Relaxed)
}

/// The equipment screen opened straight on its gear steps, with no rider step (a World Tour event's: its one rider):
/// the rider's view isn't grown out of a card as it opens, nor shrunk back into one as it closes.
static NO_RIDER_STEP: AtomicBool = AtomicBool::new(false);

pub fn set_no_rider_step(on: bool) {
    NO_RIDER_STEP.store(on, Ordering::Relaxed);
}

pub fn no_rider_step() -> bool {
    NO_RIDER_STEP.load(Ordering::Relaxed)
}

/// The favourite suits' items (the 3D Rider Select mod), by their cells: the gear list's and the full list's (as
/// shown now). Their items show a star.
/// (the full list's: each of its items, and the highlighted one's place in it: its scrolling grid's cells are known by
/// where they are from the highlight)
static FAVOURITE_CELLS: Mutex<(Vec<bool>, Vec<bool>, Option<usize>)> = Mutex::new((Vec::new(), Vec::new(), None));

pub fn set_favourite_cells(gear: Vec<bool>, full: Vec<bool>, highlighted: Option<usize>) {
    if let Ok(mut f) = FAVOURITE_CELLS.lock()
        && (f.0 != gear || f.1 != full || f.2 != highlighted)
    {
        *f = (gear, full, highlighted);
    }
}

pub fn favourite_cells() -> (Vec<bool>, Vec<bool>, Option<usize>) {
    FAVOURITE_CELLS.lock().map(|f| f.clone()).unwrap_or_default()
}

/// The equipment's full list (View More) is up, on the gear steps: the chosen rider stands in its view there too, the
/// list moved right of it.
static FULL_LIST_VIEW: AtomicBool = AtomicBool::new(false);

pub fn set_full_list_view(on: bool) {
    FULL_LIST_VIEW.store(on, Ordering::Relaxed);
}

pub fn full_list_view() -> bool {
    FULL_LIST_VIEW.load(Ordering::Relaxed)
}

/// The rider's view's (and its frame's) long moves (from the list's card to the gear view's place, and back): this
/// long, eased in and out.
pub const VIEW_MOVE_SECS: f32 = 0.5;

/// How far along a long move is (0 to 1) this far into it (0 to 1): starting and stopping gently.
pub fn view_move_ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// A rectangle moving to where it should be: a long way (more than `far` on any side) in one eased move of
/// `VIEW_MOVE_SECS`, a short way (the place nudged) as before. `mv` the move under way: where from, and how long it's
/// been going.
pub fn view_step(
    cur: [f32; 4],
    to: [f32; 4],
    dt: f32,
    far: f32,
    rate: f32,
    mv: &mut Option<([f32; 4], f32)>,
) -> [f32; 4] {
    let away = |a: [f32; 4], b: [f32; 4]| a.iter().zip(&b).any(|(x, y)| (x - y).abs() > far);
    if mv.is_none() && away(cur, to) {
        *mv = Some((cur, 0.0));
    }
    if let Some((from, t)) = mv.as_mut() {
        *t += dt;
        let p = view_move_ease(*t / VIEW_MOVE_SECS);
        let (from, done) = (*from, *t >= VIEW_MOVE_SECS);
        if done {
            *mv = None;
            return to;
        }
        return std::array::from_fn(|i| from[i] + (to[i] - from[i]) * p);
    }
    let k = 1.0 - (-dt * rate).exp();
    std::array::from_fn(|i| cur[i] + (to[i] - cur[i]) * k)
}

/// The rider step's highlighted rider has a level for sale (the equipment screen's X "Purchase Level" prompt and price
/// show): drawn at the highlighted card's bottom right, the rider's description under them.
static LEVEL_OFFER: AtomicBool = AtomicBool::new(false);

pub fn set_level_offer(on: bool) {
    LEVEL_OFFER.store(on, Ordering::Relaxed);
}

pub fn level_offer() -> bool {
    LEVEL_OFFER.load(Ordering::Relaxed)
}

/// The rider list being moved several cards by the mouse: its slides made quicker meanwhile.
static QUICK_SCROLL: AtomicBool = AtomicBool::new(false);
/// The rider list's menu is sliding its cards (it takes no other move till it's done).
static MENU_ANIMATING: AtomicBool = AtomicBool::new(false);

pub fn set_quick_scroll(on: bool) {
    QUICK_SCROLL.store(on, Ordering::Relaxed);
}

pub fn quick_scroll() -> bool {
    QUICK_SCROLL.load(Ordering::Relaxed)
}

pub fn set_menu_animating(on: bool) {
    MENU_ANIMATING.store(on, Ordering::Relaxed);
}

pub fn menu_animating() -> bool {
    MENU_ANIMATING.load(Ordering::Relaxed)
}

/// The rider step's highlighted rider is loaded and could be shown (its gear, its snow): the menus coming from the drop's
/// screen hold that screen till it is, so the rider step comes in with it all there.
static CARD_READY: AtomicBool = AtomicBool::new(false);

pub fn set_card_ready(on: bool) {
    CARD_READY.store(on, Ordering::Relaxed);
}

pub fn card_ready() -> bool {
    CARD_READY.load(Ordering::Relaxed)
}

/// The rider's view has reached where the menus have it (it isn't on its way there).
static VIEW_ARRIVED: AtomicBool = AtomicBool::new(false);

pub fn set_view_arrived(on: bool) {
    VIEW_ARRIVED.store(on, Ordering::Relaxed);
}

pub fn view_arrived() -> bool {
    VIEW_ARRIVED.load(Ordering::Relaxed)
}

/// A test of the showcase (`SSX_SHOWCASE_STILL=turn,tilt,zoom,across,up`): the rider held in its loop's first pose, so
/// two builds' pictures can be compared, seen so on the gear steps (radians, a share of the distance, metres).
pub fn still() -> Option<[f32; 5]> {
    static STILL: std::sync::OnceLock<Option<[f32; 5]>> = std::sync::OnceLock::new();
    *STILL.get_or_init(|| {
        let v = std::env::var("SSX_SHOWCASE_STILL").ok()?;
        let v: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        v.try_into().ok()
    })
}
