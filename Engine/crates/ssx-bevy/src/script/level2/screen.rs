use std::collections::{BTreeMap, VecDeque};

use bevy::prelude::*;
use ssx_script::host::game::screen::{
    AnchorKey, AnchorView, CallDone, CallOrder, MAX_WAITING, MovieCallView, PlacedDraws, ScreenFrame, ScreenOrders,
};
use ssx_script::host::game::state::ScreenView;
use ssx_script::host::game::{Draw, GameFrame};
use ssx_script::value::NetValue;
use ssx_ui::avm1::bridge::{BridgeValue, Refusal};
use ssx_ui::render::overlay::OverlayDraw;

use super::Level2;
use crate::shell::game_mode::GameUiRes;
use crate::ui::{UiOverlay, UiScene};

const STAGE: (f32, f32) = ssx_ui::render::overlay::STAGE;

#[derive(Default)]
pub(in crate::script) struct Screens {
    read: Vec<AnchorKey>,
    calls: VecDeque<CallOrder>,
    placed: Vec<PlacedDraws>,
    last: BTreeMap<AnchorKey, AnchorView>,
    frame: ScreenFrame,
    dropped: u64,
    told: BTreeMap<Option<String>, u32>,
}

impl Screens {
    pub(in crate::script) fn take(&mut self, o: &mut ScreenOrders) {
        self.read = std::mem::take(&mut o.read);
        self.placed = std::mem::take(&mut o.placed);
        for c in o.calls.drain(..) {
            if self.calls.len() >= MAX_WAITING {
                self.dropped();
                continue;
            }
            self.calls.push_back(c);
        }
    }

    pub(in crate::script) fn clear(&mut self) {
        let dropped = self.dropped;
        *self = Screens { dropped, ..Screens::default() };
    }

    pub(in crate::script) fn fill(&mut self, f: &mut GameFrame) {
        f.screen_ui = std::mem::take(&mut self.frame);
    }

    fn dropped(&mut self) {
        self.dropped += 1;
        if self.dropped.is_power_of_two() {
            warn!("mods: {} of the screen library's calls and outcomes dropped (the host is behind)", self.dropped);
        }
    }

    fn push_call(&mut self, c: MovieCallView) {
        if self.frame.calls.len() >= MAX_WAITING {
            return self.dropped();
        }
        self.frame.calls.push(c);
    }

    fn tell(&mut self, lib: &ssx_ui::library::Library, r: Refusal) {
        let origin = r.movie.and_then(|m| lib.origin(m)).map(|o| format!("{} ({})", o.source, o.id));
        let who = origin.clone().unwrap_or_else(|| "a disc movie".to_string());
        let n = self.told.entry(origin).or_default();
        *n = n.saturating_add(1);
        if *n <= TOLD_PER_MOVIE {
            info!("mods: {who}: ExternalInterface refused {}", r.what);
        } else if *n == TOLD_PER_MOVIE + 1 {
            info!("mods: {who}: more ExternalInterface refusals are counted only");
        }
    }

    fn push_result(&mut self, r: CallDone) {
        if self.frame.results.len() >= MAX_WAITING {
            return self.dropped();
        }
        self.frame.results.push(r);
    }
}

// PORT(choice): the game reads at most 1024 anchors a frame (a package watches 32 and places on 16 at most:
// `ssx_script::host::game::screen::MAX_WATCHES`, `MAX_PLACES`); past them the rest are not read (the host asks for
// them sorted, so the same ones each frame) and their placements not drawn. A read walks at most 16 names of a path;
// the console had no packages.
const MAX_READS: usize = 1024;

// PORT(choice): the log tells a movie's first 32 bridge refusals with their reasons, then once that more are counted
// (`Bridge::refused`, the VM's diagnostics), so a movie refused each frame cannot fill the log; the console had no
// bridge to refuse anything.
const TOLD_PER_MOVIE: u32 = 32;

fn to_bridge(v: &NetValue, depth: usize) -> Result<BridgeValue, String> {
    if depth > ssx_ui::avm1::bridge::caps::DEPTH {
        return Err(format!("tables nested past {}", ssx_ui::avm1::bridge::caps::DEPTH));
    }
    let text =
        |b: &[u8]| std::str::from_utf8(b).map(str::to_string).map_err(|_| "a string that is not UTF-8".to_string());
    Ok(match v {
        NetValue::Nil => BridgeValue::Nil,
        NetValue::Bool(b) => BridgeValue::Bool(*b),
        NetValue::Number(n) => BridgeValue::Number(*n),
        NetValue::String(b) => BridgeValue::String(text(b)?),
        NetValue::Element(_) => return Err("an element (a movie has no elements)".into()),
        NetValue::Table(t) => {
            let n = t.len() as f64;
            let index = |k: &NetValue| match k {
                NetValue::Number(i) if i.fract() == 0.0 && (1.0..=n).contains(i) => Some(*i as usize),
                _ => None,
            };
            if t.iter().all(|(k, _)| index(k).is_some()) {
                let mut items: Vec<(usize, &NetValue)> = t.iter().filter_map(|(k, v)| Some((index(k)?, v))).collect();
                items.sort_unstable_by_key(|(i, _)| *i);
                BridgeValue::List(items.into_iter().map(|(_, v)| to_bridge(v, depth + 1)).collect::<Result<_, _>>()?)
            } else {
                let mut fields = Vec::with_capacity(t.len());
                for (k, v) in t {
                    let NetValue::String(k) = k else {
                        return Err("a table keyed by neither 1 … n nor strings".into());
                    };
                    fields.push((text(k)?, to_bridge(v, depth + 1)?));
                }
                BridgeValue::Map(fields)
            }
        }
    })
}

fn to_net(v: BridgeValue) -> NetValue {
    let present = |v: &BridgeValue| !matches!(v, BridgeValue::Nil);
    match v {
        BridgeValue::Nil => NetValue::Nil,
        BridgeValue::Bool(b) => NetValue::Bool(b),
        BridgeValue::Number(n) => NetValue::Number(if n.is_nan() { f64::NAN } else { n }),
        BridgeValue::String(s) => NetValue::String(s.into_bytes()),
        BridgeValue::List(l) => NetValue::Table(
            l.into_iter()
                .enumerate()
                .filter(|(_, v)| present(v))
                .map(|(i, v)| (NetValue::Number((i + 1) as f64), to_net(v)))
                .collect(),
        ),
        BridgeValue::Map(m) => NetValue::Table(
            m.into_iter()
                .filter(|(_, v)| present(v))
                .map(|(k, v)| (NetValue::String(k.into_bytes()), to_net(v)))
                .collect(),
        ),
    }
}

fn on_screen(lib: &ssx_ui::library::Library, player: &ssx_ui::display::Player) -> Vec<(String, String)> {
    (0..lib.movies().len())
        .filter(|&m| player.owned_by(m) > 0)
        .filter_map(|m| lib.origin(m).map(|o| (o.id.to_string(), o.source.clone())))
        .collect()
}

fn invoke(
    vm: &mut ssx_ui::avm1::Vm,
    lib: &mut ssx_ui::library::Library,
    player: &mut ssx_ui::display::Player,
    host: &mut ssx_ui::game::GameUi,
    o: &CallOrder,
) -> CallDone {
    let mut call = || -> Result<BridgeValue, String> {
        let id: ssx_content::ContentId = o.movie.parse().map_err(|_| format!("{} is no ui content id", o.movie))?;
        let m = ssx_ui::game::fe::screen::movie_of(lib, &id).ok_or("the movie is not loaded")?;
        if lib.origin(m).is_none_or(|origin| origin.source != o.package) {
            return Err(format!("{} is no movie of this package", o.movie));
        }
        let args = o.args.iter().map(|v| to_bridge(v, 0)).collect::<Result<Vec<_>, _>>()?;
        vm.movie_invoke(lib, player, m, &o.name, &args, Some(host))
    };
    let (ok, value, reason) = match call() {
        Ok(v) => (true, to_net(v), None),
        Err(why) => (false, NetValue::Nil, Some(why)),
    };
    CallDone { package: o.package.clone(), id: o.id, ok, value, reason }
}

fn read(
    ui: &ssx_ui::game::GameUi,
    vm: &mut ssx_ui::avm1::Vm,
    lib: &mut ssx_ui::library::Library,
    player: &mut ssx_ui::display::Player,
    (movie, path): &AnchorKey,
    window: Option<ScreenView>,
) -> Result<AnchorView, String> {
    let id: ssx_content::ContentId = movie.parse().map_err(|_| format!("{movie} is no ui content id"))?;
    let a = ui.anchor(vm, lib, player, &id, path)?;
    let in_window = |r: [f32; 4]| {
        window.map(|s| {
            let (kx, ky) = (s.stage[2] / STAGE.0, s.stage[3] / STAGE.1);
            [s.stage[0] + r[0] * kx, s.stage[1] + r[1] * ky, r[2] * kx, r[3] * ky]
        })
    };
    Ok(AnchorView {
        stage: a.stage,
        window: in_window(a.stage),
        visible: a.visible,
        alpha: a.alpha,
        kind: a.kind.as_str(),
        transition: a.transition.as_str(),
        focus: a.focus.map(|f| (f.item, f.stage)),
    })
}

fn placed(d: &Draw, at: [f32; 2], k: [f32; 2]) -> Draw {
    let (px, py) = (|x: f32| at[0] + x * k[0], |y: f32| at[1] + y * k[1]);
    match d.clone() {
        Draw::Text { text, x, y, colour, size, align, shadow, clip } => {
            let clip = clip.map(|[cx, cw]| [px(cx), cw * k[0]]);
            Draw::Text { text, x: px(x), y: py(y), colour, size: size * k[1], align, shadow, clip }
        }
        Draw::Rect { x, y, w, h, colour } => Draw::Rect { x: px(x), y: py(y), w: w * k[0], h: h * k[1], colour },
        Draw::Image { x, y, w, h, texture, colour } => {
            Draw::Image { x: px(x), y: py(y), w: w * k[0], h: h * k[1], texture, colour }
        }
    }
}

fn faded(mut d: OverlayDraw, alpha: f32) -> OverlayDraw {
    let a = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 0.0 };
    match &mut d {
        OverlayDraw::Rect { color, .. }
        | OverlayDraw::Image { color, .. }
        | OverlayDraw::Text { color, .. }
        | OverlayDraw::Fill { color } => color[3] *= a,
        OverlayDraw::Clip { .. } | OverlayDraw::Unclip => {}
    }
    d
}

pub(in crate::script) fn run(
    mut l2: ResMut<Level2>,
    mut ui: ResMut<GameUiRes>,
    mut scene: Option<ResMut<UiScene>>,
    mut pool: ResMut<crate::script::draw::DrawPool>,
    mut out: ResMut<UiOverlay>,
) {
    let Some(state) = scene.as_deref_mut().and_then(UiScene::state) else { return };
    let crate::ui::UiSceneState { lib, player, vm, .. } = state;
    let Some(vm) = vm.as_mut() else { return };
    let l2 = &mut *l2;
    vm.bridge.enabled = l2.api >= 2;
    let window = l2.screen;
    let s = &mut l2.screen_ui;
    s.frame.movies = on_screen(lib, player);
    while let Some(order) = s.calls.pop_front() {
        let done = invoke(vm, lib, player, &mut ui.0, &order);
        s.push_result(done);
    }
    for c in vm.take_movie_calls() {
        let Some(o) = lib.origin(c.movie) else { continue };
        let args = c.args.into_iter().map(to_net).collect();
        s.push_call(MovieCallView { movie: o.id.to_string(), package: o.source.clone(), name: c.name, args });
    }
    for r in vm.bridge.take_refusals() {
        s.tell(lib, r);
    }
    if !ui.0.text_focused() {
        let mut anchors = Vec::with_capacity(s.read.len().min(MAX_READS));
        for key in s.read.iter().take(MAX_READS) {
            let r = read(&ui.0, vm, lib, player, key, window);
            match &r {
                Ok(a) => _ = s.last.insert(key.clone(), a.clone()),
                Err(_) => _ = s.last.remove(key),
            }
            anchors.push((key.clone(), r));
        }
        let read: std::collections::BTreeSet<&AnchorKey> = anchors.iter().map(|(k, _)| k).collect();
        s.last.retain(|k, _| read.contains(k));
        s.frame.anchors = anchors;
    }
    if s.placed.is_empty() {
        return;
    }
    let p = &mut *pool;
    let base = p.image_count();
    let Some(shown) = out.images.get(base..) else {
        debug!("mods: the placements not drawn: the overlay holds {} images, the pool {base}", out.images.len());
        return;
    };
    let mut pictures = shown.to_vec();
    let before = pictures.len();
    let mut draws = Vec::new();
    for pl in &s.placed {
        let Some(a) = s.last.get(&pl.anchor).filter(|a| a.visible) else { continue };
        let [x, y, w, h] = a.stage;
        if !(w > 0.0 && h > 0.0 && pl.size[0] > 0.0 && pl.size[1] > 0.0) {
            continue;
        }
        let k = [w / pl.size[0], h / pl.size[1]];
        draws.push(OverlayDraw::Clip { x, y, w, h });
        for d in &pl.draws {
            if let Some(d) = crate::script::draw::overlay_draw(p, &l2.views, &mut pictures, &placed(d, [x, y], k)) {
                draws.push(faded(d, a.alpha));
            }
        }
        draws.push(OverlayDraw::Unclip);
    }
    out.draws.extend(draws);
    out.images.extend(pictures.drain(before..));
}

#[cfg(test)]
mod tests;
