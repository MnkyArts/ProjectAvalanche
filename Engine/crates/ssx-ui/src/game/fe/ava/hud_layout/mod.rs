use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::fe::{ActionParam, FeEnv, FrontEnd};
use crate::game::hud::layout::{self, ELEMENTS, GRID, HudLayout, OPACITY_STEP, Placement, Rest, SIZE_STEP, SideMoves};
use crate::geom::RectF;

mod draw;
mod focus;
pub mod input;
mod place;

pub use input::{Device, Pointer};

pub const PROVIDER: &str = "avahudlayout";
pub const DP: &str = "dp_ava_hudlayout";
pub const OPEN_PAUSE: &str = "go_to_ava_hud_layout_pause";
pub const CLOSE_PAUSE: &str = "ava_hud_layout_close_pause";
pub const POPUPS: super::settings_writer::Popups =
    super::settings_writer::Popups { broken: "ava_hud_settings_broken", newer: "ava_hud_settings_newer" };
const SOUND_STEP: i32 = 7;
const SOUND_REFUSED: i32 = 8;
const SOUND_SAVE: i32 = 1;
const GUIDE: [&str; 6] = [
    "TXT_AVA_HUD_CHOOSE",
    "TXT_AVA_HUD_NEXT",
    "TXT_AVA_HUD_EDIT",
    "TXT_AVA_HUD_RESET_ALL",
    "TXT_AVA_HUD_SAVE",
    "TXT_AVA_HUD_BACK",
];
const COARSE: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub element: usize,
    pub rest: Rest,
    pub moves: SideMoves,
    pub stage: RectF,
    pub visible: RectF,
    pub drawn: RectF,
}

#[derive(Debug, Default)]
struct Words {
    labels: Vec<String>,
    editing: String,
    opacity: String,
    size: String,
    position: String,
    ask: String,
    ask_save: String,
    ask_discard: String,
    ask_keep: String,
    guide: [String; 6],
    keys_choose: String,
    keys_edit: String,
    mouse: String,
}

#[derive(Debug, Default)]
pub struct HudEditor {
    pub saved: HudLayout,
    loaded: bool,
    pub open: bool,
    pub draft: HudLayout,
    pub focus: usize,
    pub editing: bool,
    pub asking: bool,
    pub coarse: bool,
    pub parts: Vec<Part>,
    frozen: Vec<place::Frozen>,
    words: Words,
    spot: [f32; 2],
    visible: RectF,
    pub device: Device,
    repeat: input::Repeats,
    mouse: Option<input::Drag>,
}

impl HudEditor {
    pub fn live(&self) -> &HudLayout {
        if self.open { &self.draft } else { &self.saved }
    }

    fn element(&self) -> &'static layout::Element {
        &ELEMENTS[self.focus.min(ELEMENTS.len() - 1)]
    }

    fn part(&self, element: usize) -> Option<&Part> {
        self.parts.iter().find(|p| p.element == element)
    }

    fn placement(&self) -> Placement {
        self.draft.get(self.element().id)
    }

    fn set(&mut self, p: Placement) {
        let Some(part) = self.part(self.focus).copied() else { return };
        let id = self.element().id;
        self.draft.set(id, Placement { rest: Some(part.rest), pivot: None, ..p });
    }

    fn limit_offset(&self, p: Placement) -> Placement {
        let Some(part) = self.part(self.focus) else { return p };
        let pivot = [(part.stage.x0 + part.stage.x1) / 2.0, (part.stage.y0 + part.stage.y1) / 2.0];
        let (_, [x, y]) = layout::limited(part.stage, pivot, p.scale(), [p.x, p.y], part.visible);
        Placement { x, y, ..p }
    }

    fn changed(&self) -> bool {
        self.draft != self.saved
    }

    fn step(&self) -> f32 {
        if self.coarse { GRID * COARSE } else { GRID }
    }

    fn nudge(&mut self, [dx, dy]: [f32; 2], step: f32) -> bool {
        let p = self.placement();
        let x = if dx != 0.0 { layout::snap(p.x) + dx * step } else { p.x };
        let y = if dy != 0.0 { layout::snap(p.y) + dy * step } else { p.y };
        self.set(self.limit_offset(Placement { x, y, ..p }));
        self.placement() != p
    }

    fn fade(&mut self, d: f32) -> bool {
        let p = self.placement();
        let opacity = if d > 0.0 {
            p.opacity.saturating_add(OPACITY_STEP).min(100)
        } else {
            p.opacity.saturating_sub(OPACITY_STEP)
        };
        self.set(Placement { opacity, ..p });
        self.placement().opacity != p.opacity
    }

    fn grow(&mut self, d: f32) -> bool {
        let p = self.placement();
        let size = if d > 0.0 { p.size.saturating_add(SIZE_STEP) } else { p.size.saturating_sub(SIZE_STEP) };
        self.set(Placement { size, ..p });
        self.placement().size != p.size
    }

    fn take(&mut self, k: usize) -> bool {
        let changed = self.focus != k;
        self.focus = k;
        changed
    }
}

pub fn load_once(fe: &mut FrontEnd) {
    if std::mem::replace(&mut fe.ava.hud.loaded, true) {
        return;
    }
    fe.ava.hud.saved = fe.ava.options.kept.hud_layout.clone();
    if !fe.ava.hud.saved.is_default() {
        let n = fe.ava.hud.saved.iter().count();
        fe.note(format!("hud layout: {n} parts placed (settings.json)"));
    }
}

pub fn offered(fe: &FrontEnd) -> bool {
    fe.settings.from_pause && !fe.network_session
}

pub fn open(fe: &mut FrontEnd, env: &mut FeEnv) {
    if !offered(fe) {
        fe.note("hud layout: not offered here (an online ride or no pause menu)");
        fe.play_sound(SOUND_REFUSED);
        return;
    }
    load_once(fe);
    let h = &mut fe.ava.hud;
    h.draft = h.saved.clone();
    h.open = true;
    h.focus = layout::element("time").unwrap_or(0);
    (h.editing, h.asking, h.coarse) = (false, false, false);
    h.frozen.clear();
    h.parts.clear();
    h.mouse = None;
    h.repeat = input::Repeats::default();
    h.spot = draw::SPOT_START;
    let loc = &mut *env.loc;
    h.words = Words {
        labels: ELEMENTS.iter().map(|e| loc.text(e.label)).collect(),
        editing: loc.text("TXT_AVA_HUD_EDITING"),
        opacity: loc.text("TXT_AVA_HUD_OPACITY"),
        size: loc.text("TXT_AVA_HUD_SIZE"),
        position: loc.text("TXT_AVA_HUD_POSITION"),
        ask: loc.text("TXT_AVA_HUD_ASK"),
        ask_save: loc.text("TXT_AVA_HUD_ASK_SAVE"),
        ask_discard: loc.text("TXT_AVA_HUD_ASK_DISCARD"),
        ask_keep: loc.text("TXT_AVA_HUD_ASK_KEEP"),
        guide: GUIDE.map(|k| loc.text(k)),
        keys_choose: loc.text("TXT_AVA_HUD_KEYS_CHOOSE"),
        keys_edit: loc.text("TXT_AVA_HUD_KEYS_EDIT"),
        mouse: loc.text("TXT_AVA_HUD_MOUSE"),
    };
    fe.publish.push(DP.into());
    fe.note("hud layout: opened from the pause menu's settings");
    env.nav_events.push(OPEN_PAUSE.into());
}

fn close(fe: &mut FrontEnd, env: &mut FeEnv) {
    if !std::mem::take(&mut fe.ava.hud.open) {
        return;
    }
    fe.ava.hud.parts.clear();
    fe.ava.hud.mouse = None;
    fe.ava.hud.repeat = input::Repeats::default();
    env.nav_events.push(CLOSE_PAUSE.into());
}

fn save(fe: &mut FrontEnd) {
    let layout = fe.ava.hud.draft.clone();
    fe.ava.hud.saved = layout.clone();
    if fe.ava.options.file.is_none() {
        fe.note("hud layout: ERROR no settings file named: the layout is kept until the game ends");
        return;
    }
    super::options::reload(fe);
    fe.ava.options.settings.hud_layout = layout;
    super::options::save(fe, POPUPS);
    let n = fe.ava.hud.saved.iter().count();
    fe.note(format!("hud layout: saved ({n} parts placed)"));
}

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str, param: &ActionParam) {
    if !fe.ava.hud.open {
        return;
    }
    let d = if param.number.is_finite() { param.number.signum() as f32 } else { 0.0 };
    if fe.ava.hud.asking {
        match action {
            "A_AvaHudSelect" | "A_AvaHudSave" => {
                save(fe);
                fe.play_sound(SOUND_SAVE);
                close(fe, env);
            }
            "A_AvaHudReset" => {
                fe.note("hud layout: left without saving");
                close(fe, env);
            }
            "A_AvaHudBack" => {
                fe.ava.hud.asking = false;
                fe.publish.push(DP.into());
            }
            _ => {}
        }
        return;
    }
    fe.publish.push(DP.into());
    let h = &mut fe.ava.hud;
    let step = h.step();
    let p = h.placement();
    let changed = match action {
        "A_AvaHudSave" => {
            save(fe);
            fe.play_sound(SOUND_SAVE);
            close(fe, env);
            return;
        }
        "A_AvaHudBack" if h.editing => {
            h.editing = false;
            true
        }
        "A_AvaHudBack" => {
            if h.changed() {
                h.asking = true;
                fe.play_sound(SOUND_STEP);
            } else {
                close(fe, env);
            }
            return;
        }
        "A_AvaHudSelect" => {
            let has = h.part(h.focus).is_some();
            if has {
                h.editing = !h.editing;
            }
            has
        }
        "A_AvaHudMoveX" if d != 0.0 && !h.editing => h.step_focus(d, 0.0),
        "A_AvaHudMoveY" if d != 0.0 && !h.editing => h.step_focus(0.0, d),
        "A_AvaHudOpacity" if d != 0.0 && !h.editing => h.cycle(d),
        "A_AvaHudResetAll" if !h.editing => {
            let was = !h.draft.is_default();
            h.draft = HudLayout::default();
            was
        }
        _ if !h.editing => return,
        "A_AvaHudMoveX" if d != 0.0 => h.nudge([d, 0.0], step),
        "A_AvaHudMoveY" if d != 0.0 => h.nudge([0.0, d], step),
        "A_AvaHudOpacity" if d != 0.0 => h.fade(d),
        "A_AvaHudSize" if d != 0.0 => h.grow(d),
        "A_AvaHudStep" => {
            h.coarse = !h.coarse;
            true
        }
        "A_AvaHudReset" | "A_AvaHudResetAll" => {
            h.set(Placement::default());
            !p.is_default()
        }
        _ => return,
    };
    fe.play_sound(if changed { SOUND_STEP } else { SOUND_REFUSED });
}

pub fn build(fe: &FrontEnd, cx: &mut Ctx) -> Option<Value> {
    let h = &fe.ava.hud;
    if !h.open {
        return None;
    }
    let o = Value::Object(cx.new_object());
    let p = h.placement();
    let w = &h.words;
    let name = w.labels.get(h.focus).cloned().unwrap_or_default();
    let mode = if h.editing { format!("{} · {} px", w.editing, h.step()) } else { String::new() };
    let pad = h.device == Device::Pad;
    let ask = |label: &str, key: &str| if pad { label.to_string() } else { format!("{key}: {label}") };
    let keys = match (h.device, h.editing) {
        (Device::Keyboard, false) => w.keys_choose.clone(),
        (Device::Keyboard, true) => w.keys_edit.clone(),
        (Device::Mouse, _) => w.mouse.clone(),
        (Device::Pad, _) => String::new(),
    };
    let g = &w.guide;
    let fields: [(&str, Value); 25] = [
        ("part", Value::str(&name)),
        ("mode", Value::str(&mode)),
        ("opacityLabel", Value::str(&w.opacity)),
        ("opacity", Value::str(&format!("{}%", p.opacity))),
        ("sizeLabel", Value::str(&w.size)),
        ("size", Value::str(&format!("{}%", p.size))),
        ("posLabel", Value::str(&w.position)),
        ("pos", Value::str(&format!("{:+}, {:+}", p.x.round() as i32, p.y.round() as i32))),
        ("ask", Value::str(&w.ask)),
        ("askSave", Value::str(&ask(&w.ask_save, "Space"))),
        ("askDiscard", Value::str(&ask(&w.ask_discard, "X"))),
        ("askKeep", Value::str(&ask(&w.ask_keep, "Backspace"))),
        ("bAsk", Value::Bool(h.asking)),
        ("bPad", Value::Bool(pad)),
        ("bPadGuide", Value::Bool(pad && !h.editing && !h.asking)),
        ("bPadEdit", Value::Bool(pad && h.editing && !h.asking)),
        ("bKeysGuide", Value::Bool(!pad && !h.editing && !h.asking)),
        ("bKeysEdit", Value::Bool(!pad && h.editing && !h.asking)),
        ("keys", Value::str(&keys)),
        ("guideChoose", Value::str(&g[0])),
        ("guideNext", Value::str(&g[1])),
        ("guideEdit", Value::str(&g[2])),
        ("guideResetAll", Value::str(&g[3])),
        ("guideSave", Value::str(&g[4])),
        ("guideBack", Value::str(&g[5])),
    ];
    for (k, v) in fields {
        let _ = cx.set_member(&o, k, v);
    }
    Some(o)
}

pub fn deactivate(fe: &mut FrontEnd) {
    if std::mem::take(&mut fe.ava.hud.open) {
        fe.note("hud layout: the screen closed without saving");
    }
    fe.ava.hud.parts.clear();
    fe.ava.hud.mouse = None;
    fe.ava.hud.repeat = input::Repeats::default();
}

impl crate::game::GameUi {
    pub fn hud_editor_open(&self) -> bool {
        self.fe.as_ref().is_some_and(|f| f.ava.hud.open)
    }
}

#[cfg(test)]
mod tests;
