use std::collections::BTreeMap;

use serde_json::{Map, Value as Json};

use crate::geom::RectF;

pub const MEMBER: &str = "hud_layout";
pub const GRID: f32 = 8.0;
pub const STAGE: (f32, f32) = (1280.0, 720.0);
pub const OPACITY_STEP: u8 = 5;
pub const SIZE_STEP: u16 = 5;
pub const SIZES: (u16, u16) = (50, 200);
// PORT(choice): an offset is kept within 4 096 stage pixels each way (a 32:9 window shows 2 560 across, the stage's 1 280
// and 640 on each side; a larger number in a hand-edited file is clamped with a message); the console has no layout.
pub const MAX_OFFSET: f32 = 4096.0;
pub const MAX_PROBLEMS: usize = 16;
const MAX_NAME_CHARS: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Element {
    pub id: &'static str,
    pub binding: &'static str,
    pub label: &'static str,
}

const fn el(id: &'static str, binding: &'static str, label: &'static str) -> Element {
    Element { id, binding, label }
}

// PORT(choice): the parts the player can place are thirteen clips the HUD's components bind (the frame, the time panel,
// the score, the trick combo, the grab's name, the wingsuit timer, the rewind, the gear meters, the boost notice, the
// race leaderboard, the finish message, the hints and the cutscene prompt): each is drawn moved by the player's offset,
// sized about its box's centre and faded by their opacity; the console's HUD has fixed places and sizes and no opacity
// setting.
pub const ELEMENTS: [Element; 13] = [
    el("frame", "db_hud_frame", "TXT_AVA_HUD_FRAME"),
    el("time", "db_hud_time_panel", "TXT_AVA_HUD_TIME"),
    el("score", "db_hud_scoring_component", "TXT_AVA_HUD_SCORE"),
    el("trick", "db_hud_trick_combo", "TXT_AVA_HUD_TRICK"),
    el("grab", "db_hud_trick_grabindicator", "TXT_AVA_HUD_GRAB"),
    el("wingsuit", "db_hud_trick_wingsuit_timer", "TXT_AVA_HUD_WINGSUIT"),
    el("rewind", "db_hud_rewindindicator", "TXT_AVA_HUD_REWIND"),
    el("meters", "db_hud_meters", "TXT_AVA_HUD_METERS"),
    el("boost", "db_hud_boostnotification", "TXT_AVA_HUD_BOOST"),
    el("leaderboard", "db_hud_dynamic_leaderboard", "TXT_AVA_HUD_LEADERBOARD"),
    el("finish", "db_hud_finishmessage_container", "TXT_AVA_HUD_FINISH"),
    el("hint", "db_hud_hint_container", "TXT_AVA_HUD_HINT"),
    el("nis", "db_hud_nisprompt_container", "TXT_AVA_HUD_NIS"),
];

pub fn element(id: &str) -> Option<usize> {
    ELEMENTS.iter().position(|e| e.id == id)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rest(pub [f32; 4]);

pub const MAX_BOX: f32 = 8192.0;

impl Rest {
    pub fn new(r: RectF) -> Option<Rest> {
        let [x0, y0, x1, y1] = [r.x0.floor(), r.y0.floor(), r.x1.ceil(), r.y1.ceil()];
        let fits = [x0, y0, x1, y1].iter().all(|v| v.is_finite() && v.abs() <= MAX_BOX);
        (fits && x1 - x0 >= 1.0 && y1 - y0 >= 1.0).then_some(Rest([x0, y0, x1, y1]))
    }

    pub fn rect(&self) -> RectF {
        let [x0, y0, x1, y1] = self.0;
        RectF::new(x0, y0, x1, y1)
    }

    pub fn at_window(&self, moves: SideMoves) -> RectF {
        let [x0, y0, x1, y1] = self.0;
        RectF::new(x0 - moves.left, y0, x1 + moves.right, y1)
    }

    pub fn kept(r: RectF, moves: SideMoves) -> Option<Rest> {
        Rest::new(RectF::new(r.x0 + moves.left, r.y0, r.x1 - moves.right, r.y1))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SideMoves {
    pub left: f32,
    pub right: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub opacity: u8,
    pub size: u16,
    pub rest: Option<Rest>,
    /// The stage point it is sized about, as Enhanced Menus' own layout editor kept it (`px`, `py`, no box): drawn
    /// just so, not limited to the stage, until the part is edited again.
    pub pivot: Option<[f32; 2]>,
}

impl Default for Placement {
    fn default() -> Self {
        Placement { x: 0.0, y: 0.0, opacity: 100, size: 100, rest: None, pivot: None }
    }
}

impl Placement {
    pub fn is_default(&self) -> bool {
        Placement { rest: None, pivot: None, ..*self } == Placement::default()
    }

    pub fn alpha(&self) -> f32 {
        f32::from(self.opacity.min(100)) / 100.0
    }

    pub fn scale(&self) -> f32 {
        f32::from(self.size.clamp(SIZES.0, SIZES.1)) / 100.0
    }

    pub fn clamped(self) -> Placement {
        let offset = |v: f32| if v.is_finite() { v.round().clamp(-MAX_OFFSET, MAX_OFFSET) } else { 0.0 };
        Placement {
            x: offset(self.x),
            y: offset(self.y),
            opacity: self.opacity.min(100),
            size: self.size.clamp(SIZES.0, SIZES.1),
            rest: self.rest.and_then(|r| Rest::new(r.rect())),
            pivot: self.pivot.filter(|c| self.rest.is_none() && c.iter().all(|v| v.is_finite() && v.abs() <= MAX_BOX)),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudLayout {
    placed: BTreeMap<&'static str, Placement>,
}

impl HudLayout {
    pub fn get(&self, id: &str) -> Placement {
        self.placed.get(id).copied().unwrap_or_default()
    }

    pub fn set(&mut self, id: &str, p: Placement) {
        let Some(k) = element(id) else { return };
        let id = ELEMENTS[k].id;
        let p = p.clamped();
        if p.is_default() {
            self.placed.remove(id);
        } else {
            self.placed.insert(id, p);
        }
    }

    pub fn is_default(&self) -> bool {
        self.placed.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&'static str, Placement)> + '_ {
        self.placed.iter().map(|(k, p)| (*k, *p))
    }
}

const FIELDS: [&str; 7] = ["x", "y", "opacity", "size", "box", "px", "py"];

struct Problems<'a> {
    out: &'a mut Vec<String>,
    told: usize,
    more: usize,
}

impl Problems<'_> {
    fn push(&mut self, line: String) {
        if self.told < MAX_PROBLEMS {
            self.out.push(format!("settings.json: `{MEMBER}`{line}"));
            self.told += 1;
        } else {
            self.more += 1;
        }
    }

    fn end(self) {
        if self.more > 0 {
            self.out.push(format!("settings.json: `{MEMBER}`: {} more problems not listed", self.more));
        }
    }
}

fn shown(name: &str) -> String {
    ssx_core::text::shown_max(name, MAX_NAME_CHARS).to_string()
}

impl HudLayout {
    pub fn from_json(v: Option<&Json>, problems: &mut Vec<String>) -> HudLayout {
        let mut out = HudLayout::default();
        let Some(v) = v else { return out };
        let mut problems = Problems { out: problems, told: 0, more: 0 };
        let Some(m) = v.as_object() else {
            problems.push(" is not an object of HUD parts: the HUD's own places kept".into());
            problems.end();
            return out;
        };
        for (name, part) in m {
            let Some(k) = element(name) else {
                problems.push(format!(" names no HUD part `{}`: left out", shown(name)));
                continue;
            };
            let id = ELEMENTS[k].id;
            let Some(part) = part.as_object() else {
                problems.push(format!(".{id} is not an object: left out"));
                continue;
            };
            let extra: Vec<String> = part.keys().filter(|f| !FIELDS.contains(&f.as_str())).map(|f| shown(f)).collect();
            if !extra.is_empty() {
                problems.push(format!(".{id}: no field {}: left out", extra.join(", ")));
            }
            let mut number = |field: &str, default: f64, range: (f64, f64)| -> f64 {
                match part.get(field) {
                    None => {
                        problems.push(format!(".{id}.{field} is missing: {default} taken"));
                        default
                    }
                    Some(v) => match v.as_f64().filter(|f| f.is_finite()) {
                        None => {
                            problems.push(format!(".{id}.{field} is not a number: {default} taken"));
                            default
                        }
                        Some(f) if f < range.0 || f > range.1 => {
                            let c = f.clamp(range.0, range.1);
                            problems.push(format!(".{id}.{field} {f} is out of {} … {}: {c} taken", range.0, range.1));
                            c
                        }
                        Some(f) => f,
                    },
                }
            };
            let span = (-f64::from(MAX_OFFSET), f64::from(MAX_OFFSET));
            let x = number("x", 0.0, span);
            let y = number("y", 0.0, span);
            let opacity = number("opacity", 100.0, (0.0, 100.0));
            let size = number("size", 100.0, (f64::from(SIZES.0), f64::from(SIZES.1)));
            let point = |field: &str| part.get(field).and_then(Json::as_f64).map(|v| v as f32);
            let pivot = point("px").zip(point("py")).map(|(x, y)| [x, y]);
            let rest = match part.get("box") {
                None if pivot.is_some() => None,
                None => {
                    problems.push(format!(".{id} has no box: sized about its clip's origin"));
                    None
                }
                Some(b) => {
                    let n: Option<Vec<f32>> = b
                        .as_array()
                        .filter(|a| a.len() == 4)
                        .and_then(|a| a.iter().map(|v| v.as_f64().map(|f| f as f32)).collect());
                    let r = n.and_then(|n| Rest::new(RectF::new(n[0], n[1], n[2], n[3])));
                    if r.is_none() {
                        problems.push(format!(
                            ".{id}.box is not four numbers x0, y0, x1, y1 within ±{MAX_BOX} with x0 < x1 and y0 < y1: \
                             sized about its clip's origin"
                        ));
                    }
                    r
                }
            };
            let (opacity, size) = (opacity.round() as u8, size.round() as u16);
            let p = Placement { x: x as f32, y: y as f32, opacity, size, rest, pivot };
            out.set(id, p);
        }
        problems.end();
        out
    }

    pub fn to_json(&self) -> Json {
        let mut m = Map::new();
        for (id, p) in &self.placed {
            let mut o = Map::new();
            o.insert("x".into(), Json::from(p.x as i32));
            o.insert("y".into(), Json::from(p.y as i32));
            o.insert("opacity".into(), Json::from(p.opacity));
            o.insert("size".into(), Json::from(p.size));
            if let Some(r) = p.rest {
                o.insert("box".into(), Json::from(r.0.map(|v| v as i32).to_vec()));
            }
            if let Some([px, py]) = p.pivot {
                o.insert("px".into(), Json::from(f64::from(px)));
                o.insert("py".into(), Json::from(f64::from(py)));
            }
            m.insert((*id).to_string(), Json::Object(o));
        }
        Json::Object(m)
    }
}

pub fn snap(v: f32) -> f32 {
    (v / GRID).round() * GRID
}

pub fn visible(ratio: f64) -> RectF {
    let ratio = if ratio.is_finite() && ratio > 0.0 { ratio.clamp(0.25, 8.0) } else { 16.0 / 9.0 };
    let half = (360.0 * ratio) as f32;
    RectF::new(STAGE.0 / 2.0 - half, 0.0, STAGE.0 / 2.0 + half, STAGE.1)
}

pub fn placed_box(rest: RectF, pivot: [f32; 2], scale: f32, offset: [f32; 2]) -> RectF {
    let at = |v: f32, p: f32, d: f32| p + (v - p) * scale + d;
    RectF::new(
        at(rest.x0, pivot[0], offset[0]),
        at(rest.y0, pivot[1], offset[1]),
        at(rest.x1, pivot[0], offset[0]),
        at(rest.y1, pivot[1], offset[1]),
    )
}

// PORT(choice): a part's size and offset are limited at the time it is drawn so that its box stays whole on the stage
// the window shows (a 16:9 window shows the 1 280 × 720 stage, a 21:9 or 32:9 one 1 680 or 2 560 across, a 16:10 or 4:3
// one its middle 1 152 or 960; `display_class` moves the HUD's side panels with the window), so a part put at the edge
// of a 32:9 window stays on a 4:3 screen and back; the console's HUD has fixed places and sizes.
pub fn limited(rest: RectF, pivot: [f32; 2], scale: f32, offset: [f32; 2], visible: RectF) -> (f32, [f32; 2]) {
    let finite = [rest.x0, rest.y0, rest.x1, rest.y1, pivot[0], pivot[1], scale].iter().all(|v| v.is_finite());
    let offset = offset.map(|d| if d.is_finite() { d } else { 0.0 });
    if !finite || rest.x0 > rest.x1 || rest.y0 > rest.y1 || scale <= 0.0 {
        return (if scale.is_finite() && scale > 0.0 { scale } else { 1.0 }, offset);
    }
    let (w, h) = (rest.x1 - rest.x0, rest.y1 - rest.y0);
    let fit = |room: f32, size: f32| if size > 0.0 { room / size } else { f32::INFINITY };
    let fits = fit(visible.x1 - visible.x0, w).min(fit(visible.y1 - visible.y0, h));
    let scale = scale.min(fits).max(scale.min(1.0));
    let placed = placed_box(rest, pivot, scale, [0.0, 0.0]);
    let axis = |lo: f32, hi: f32, v0: f32, v1: f32, d: f32| -> f32 {
        let (min, max) = (v0 - lo, v1 - hi);
        if min > max { (min + max) / 2.0 } else { d.clamp(min, max) }
    };
    let offset = [
        axis(placed.x0, placed.x1, visible.x0, visible.x1, offset[0]),
        axis(placed.y0, placed.y1, visible.y0, visible.y1, offset[1]),
    ];
    (scale, offset)
}

#[cfg(test)]
mod tests;
