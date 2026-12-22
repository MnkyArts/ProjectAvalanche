use super::{HudEditor, Part, load_once};
use crate::avm1::Ctx;
use crate::display::hit::{Drawn, drawn_bounds_with};
use crate::display::{HudPlaced, InstanceId};
use crate::game::hud::layout::{self, ELEMENTS, Rest, SideMoves};
use crate::geom::{Mat2d, RectF};

const STILL_FRAMES: u32 = 10;
const SETTLE_MAX_FRAMES: u32 = 90;
// PORT(choice): the score's box takes in what it draws in a lightening blend (its flow bar and the lines out from it,
// drawn as light), which a box otherwise leaves out as a passing glow; the console's HUD has no layout screen.
const LIT: [&str; 1] = ["score"];

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Frozen {
    instance: Option<InstanceId>,
    rect: Option<RectF>,
    frames: u32,
    still: u32,
}

impl Frozen {
    // PORT(choice): a part's box on the layout screen follows the part until it has measured the same for ten frames
    // (or three seconds have gone by) and is then held, so the part's own animations (the score's count, the combo's
    // intro) neither move nor size its box; the console's HUD has no layout screen.
    fn take(&mut self, instance: InstanceId, now: Option<RectF>) -> Option<RectF> {
        if self.instance != Some(instance) {
            *self = Frozen { instance: Some(instance), ..Frozen::default() };
        }
        if self.still >= STILL_FRAMES || self.frames >= SETTLE_MAX_FRAMES {
            return self.rect;
        }
        self.frames += 1;
        let same = match (self.rect, now) {
            (Some(o), Some(r)) => [o.x0 - r.x0, o.y0 - r.y0, o.x1 - r.x1, o.y1 - r.y1].iter().all(|d| d.abs() < 0.5),
            (None, None) => true,
            _ => false,
        };
        self.still = if same { self.still + 1 } else { 0 };
        self.rect = now;
        now
    }
}

fn side_moves(cx: &Ctx, part: InstanceId, sd: f32) -> SideMoves {
    let natives = &cx.vm.natives;
    if natives.sd_moves.is_empty() && natives.hud_wide.is_empty() {
        return SideMoves::default();
    }
    let scale = |m: &Mat2d| m.a.hypot(m.b);
    let own = scale(&cx.player.world_matrix(part));
    let (mut left_most, mut right_most): (Option<f32>, Option<f32>) = (None, None);
    let mut seen: Vec<InstanceId> = Vec::new();
    for &c in natives.sd_moves.keys().chain(natives.hud_wide.keys()) {
        if seen.contains(&c) || c == part || !inside(cx, c, part) {
            continue;
        }
        seen.push(c);
        let left = natives.hud_wide.get(&c).map(|w| w.0).or_else(|| natives.sd_moves.get(&c).copied());
        let Some(left) = left else { continue };
        let wide = natives.hud_wide.get(&c).map_or(0.0, |w| w.1 as f32);
        let narrow = if natives.sd_moves.contains_key(&c) { sd } else { 0.0 };
        let parent = cx.player.get(c).and_then(|i| i.parent).map_or(Mat2d::IDENTITY, |p| cx.player.world_matrix(p));
        let k = if own > 0.0 { scale(&parent) / own } else { 1.0 };
        let outward = (wide - narrow) * if k.is_finite() { k } else { 1.0 };
        let side = if left { &mut left_most } else { &mut right_most };
        *side = Some(side.map_or(outward, |s| s.max(outward)));
    }
    SideMoves { left: left_most.unwrap_or(0.0), right: right_most.unwrap_or(0.0) }
}

fn inside(cx: &Ctx, id: InstanceId, part: InstanceId) -> bool {
    let mut cur = cx.player.get(id).and_then(|i| i.parent);
    for _ in 0..64 {
        match cur {
            Some(c) if c == part => return true,
            Some(c) => cur = cx.player.get(c).and_then(|i| i.parent),
            None => return false,
        }
    }
    false
}

fn on_stage(local: RectF, world: &Mat2d) -> RectF {
    let twips = RectF::new(local.x0 * 20.0, local.y0 * 20.0, local.x1 * 20.0, local.y1 * 20.0).transform(world);
    RectF::new(twips.x0 / 20.0, twips.y0 / 20.0, twips.x1 / 20.0, twips.y1 / 20.0)
}

fn centre(r: &RectF) -> [f32; 2] {
    [(r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0]
}

impl crate::game::GameUi {
    // PORT(choice): every frame the HUD parts the player placed (`hud::layout`) are told to the draw and the pointer by
    // their clips (`Player::hud_placements`): each sized about its box's centre, moved, both limited to what the window
    // shows (`layout::limited`), and faded; with no layout nothing is looked up and the map stays empty. While the HUD
    // layout screen is up every part is told (drawn even when the HUD hides it) and its box measured. The console's HUD
    // is drawn where its views place it.
    pub(in crate::game) fn place_hud(&mut self, cx: &mut Ctx) {
        let Some(fe) = self.fe.as_mut() else { return };
        load_once(fe);
        let editing = fe.ava.hud.open;
        if !editing && fe.ava.hud.saved.is_default() {
            if !cx.player.hud_placements.is_empty() {
                cx.player.hud_placements.clear();
            }
            if !cx.player.on_top.is_empty() {
                cx.player.on_top.clear();
            }
            return;
        }
        let visible = layout::visible(self.window_ratio);
        let sd = if self.display.widescreen { 0.0 } else { crate::game::display_class::sd_translation(cx) as f32 };
        cx.player.hud_placements.clear();
        let h: &mut HudEditor = &mut fe.ava.hud;
        h.frozen.resize(ELEMENTS.len(), Frozen::default());
        h.visible = visible;
        let mut parts = Vec::new();
        for (k, e) in ELEMENTS.iter().enumerate() {
            let p = h.live().get(e.id);
            if !editing && p.is_default() {
                continue;
            }
            let Some(id) = self.hud.bound_instance(cx, e.binding) else { continue };
            let world = cx.player.world_matrix(id);
            let moves = side_moves(cx, id, sd);
            let wide = crate::draw::render::wide_shift(cx.lib, cx.player, id);
            let measured = if editing {
                let rules = Drawn { as_example: true, light: LIT.contains(&e.id) };
                let b = drawn_bounds_with(cx.player, cx.lib, id, rules);
                let now = (!b.is_empty()).then(|| RectF::new(b.x0 / 20.0, b.y0 / 20.0, b.x1 / 20.0, b.y1 / 20.0));
                h.frozen[k].take(id, now).and_then(|r| Rest::kept(r, moves))
            } else {
                None
            };
            let rest = if p.is_default() { measured } else { p.rest.or(measured) };
            let vis = RectF::new(visible.x0 - wide, visible.y0, visible.x1 - wide, visible.y1);
            let kept = p.pivot.filter(|_| p.rest.is_none() && !p.is_default());
            let (pivot, scale, offset, drawn) = match rest {
                _ if let Some(pivot) = kept => {
                    let drawn = measured.map(|r| {
                        let stage = on_stage(r.at_window(moves), &world);
                        let d = layout::placed_box(stage, pivot, p.scale(), [p.x, p.y]);
                        (stage, RectF::new(d.x0 + wide, d.y0, d.x1 + wide, d.y1))
                    });
                    (pivot, p.scale(), [p.x, p.y], drawn)
                }
                Some(r) => {
                    let stage = on_stage(r.at_window(moves), &world);
                    let pivot = centre(&stage);
                    let (scale, offset) = layout::limited(stage, pivot, p.scale(), [p.x, p.y], vis);
                    let d = layout::placed_box(stage, pivot, scale, offset);
                    (pivot, scale, offset, Some((stage, RectF::new(d.x0 + wide, d.y0, d.x1 + wide, d.y1))))
                }
                None => {
                    let (x, y) = world.apply(0.0, 0.0);
                    let o = [x / 20.0, y / 20.0];
                    let point = RectF::new(o[0], o[1], o[0], o[1]);
                    let (scale, offset) = layout::limited(point, o, p.scale(), [p.x, p.y], vis);
                    (o, scale, offset, None)
                }
            };
            let placed = HudPlaced { offset, alpha: p.alpha(), scale, pivot, example: editing };
            cx.player.hud_placements.insert(id, placed);
            if let (Some(rest), Some((stage, drawn))) = (measured, drawn) {
                parts.push(Part { element: k, rest, moves, stage, visible: vis, drawn });
            }
        }
        if !editing {
            return;
        }
        h.parts = parts;
        if let Some(focused) = h.parts.iter().find(|p| p.element == h.focus).map(|p| super::focus::box4(&p.drawn)) {
            let others: Vec<[f32; 4]> = h
                .parts
                .iter()
                .filter(|p| p.element != h.focus && p.drawn.x1 - p.drawn.x0 < layout::STAGE.0 / 2.0)
                .map(|p| super::focus::box4(&p.drawn))
                .collect();
            h.spot = super::focus::spot(h.spot, focused, &others, visible);
        }
        let spot = if h.editing && !h.asking { Some(h.spot) } else { None };
        if editing {
            cx.player.on_top = view_ids(cx);
        } else if !cx.player.on_top.is_empty() {
            cx.player.on_top.clear();
        }
        put_panel(cx, spot);
    }
}

const VIEWS: [&str; 2] = ["ava_hudlayout", "ava_hudlayout_pause"];

fn find_views(cx: &Ctx) -> Vec<InstanceId> {
    let mut level: Vec<InstanceId> = cx.player.levels.values().copied().collect();
    for _ in 0..6 {
        let found: Vec<InstanceId> = level
            .iter()
            .copied()
            .filter(|&id| cx.player.get(id).is_some_and(|i| VIEWS.contains(&i.name.as_str())))
            .collect();
        if !found.is_empty() || level.is_empty() {
            return found;
        }
        level = level.iter().flat_map(|&id| cx.player.children(id)).map(|(_, c)| c).collect();
    }
    Vec::new()
}

// PORT(choice): the layout screen's view is drawn over the HUD's parts (`Player::on_top`), whose layers lie above its
// own in the pause's stack; the port's views draw in their layers' order otherwise.
fn view_ids(cx: &Ctx) -> Vec<InstanceId> {
    find_views(cx)
}

// PORT(choice): the layout screen's window sits beside the part being edited (`focus::spot`) and off the screen while
// no part is edited (kept shown, so its button guide lays itself out); the port's views place their clips where the
// view's file puts them.
fn put_panel(cx: &mut Ctx, spot: Option<[f32; 2]>) {
    const GUIDE: (f32, f32) = (12.0, 158.0);
    const AWAY: f32 = -8000.0;
    const NAMES: [&str; 2] = ["mcPanel", "mcCallouts"];
    let [x, y] = spot.unwrap_or([AWAY, super::draw::SPOT_START[1]]);
    let mut level = find_views(cx);
    let mut named: Vec<(usize, InstanceId)> = Vec::new();
    for _ in 0..3 {
        level = level.iter().flat_map(|&id| cx.player.children(id)).map(|(_, c)| c).collect();
        named = level
            .iter()
            .filter_map(|&c| {
                let name = cx.player.get(c)?.name.as_str();
                NAMES.iter().position(|n| *n == name).map(|k| (k, c))
            })
            .collect();
        if !named.is_empty() || level.is_empty() {
            break;
        }
    }
    for (k, id) in named {
        let parent = cx.player.get(id).and_then(|i| i.parent);
        let up = parent.and_then(|p| cx.player.world_matrix(p).inverse()).unwrap_or(Mat2d::IDENTITY);
        let (dx, dy) = if k == 0 { (0.0, 0.0) } else { GUIDE };
        let (tx, ty) = up.apply((x + dx) * 20.0, (y + dy) * 20.0);
        if let Some(i) = cx.player.get_mut(id) {
            i.matrix.tx = tx;
            i.matrix.ty = ty;
        }
    }
}
