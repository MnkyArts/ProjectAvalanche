use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::{Draw, GameState};
use crate::host::events::Callback;
use crate::value::NetValue;

// PORT(choice): a package watches at most 32 anchors and places on at most 16, reads `screen.anchor` 64 times and
// makes 64 `screen.call`s a frame; a frame raises at most 256 movie calls and 256 call outcomes (more wait for the next
// frame, 4 096 at most; past that the newest are dropped and counted). A disc screen names at most 441 clips
// (`explorepostmenu`; 6 212 on 70 screens, the `screen_clips` example) but has at most 4 lists and grids (the
// equipment: its riders, categories, gear and store), the cells a placement follows; the console had no packages.
pub const MAX_WATCHES: usize = 32;
pub const MAX_PLACES: usize = 16;
pub const READS_PER_FRAME: usize = 64;
pub const CALLS_PER_FRAME: usize = 64;
pub const RAISED_PER_FRAME: usize = 256;
pub const MAX_WAITING: usize = 4096;
pub const MAX_MOVIE: usize = 256;
pub const MAX_PATH: usize = ssx_content::ui::anchor::MAX_PATH_BYTES;
pub const MAX_NAME: usize = 128;
pub const MAX_REASON: usize = 256;

// PORT(choice): a package makes one `screen.open` a frame (an open changes the screen, and the game refuses the next
// until the screens are still: `ssx_ui::game::fe::revived::plan`); the event and back names are the flow files'
// (`ssx_content::ui::flow::caps::NAME`, 128 bytes), the error text at most 1 024 bytes (the game keeps 256 characters
// of it); the console opened none of these screens.
pub const OPENS_PER_FRAME: usize = 1;
pub const MAX_EVENT: usize = ssx_content::ui::flow::caps::NAME;
pub const MAX_MESSAGE: usize = 1024;

// PORT(choice): a package has at most 4 placements that take the pointer (`screen.place`'s `input`; of its 16), the
// pointer is taken by one placement at a time (the topmost drawn under it), and each such placement gets at most one
// `onClientPlacementInput` a frame (a frame's notches or drag movement summed, within ±`MAX_INPUT_DELTA`); the
// console had no pointer and no packages.
pub const MAX_INPUT_PLACES: usize = 4;
pub const MAX_INPUT_DELTA: f64 = 1.0e4;

pub type AnchorKey = (String, String);

#[derive(Clone, Debug, PartialEq)]
pub struct AnchorView {
    pub stage: [f32; 4],
    pub window: Option<[f32; 4]>,
    pub visible: bool,
    pub alpha: f32,
    pub kind: &'static str,
    pub transition: &'static str,
    pub focus: Option<(i32, [f32; 4])>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MovieCallView {
    pub movie: String,
    pub package: String,
    pub name: String,
    pub args: Vec<NetValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CallDone {
    pub package: String,
    pub id: u64,
    pub ok: bool,
    pub value: NetValue,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenOrder {
    pub package: String,
    pub id: u64,
    pub event: String,
    pub back: Option<String>,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenDone {
    pub package: String,
    pub id: u64,
    pub ok: bool,
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    Wheel,
    Drag,
}

impl InputKind {
    pub const NAMES: &[&str] = &["wheel", "drag"];

    pub fn name(self) -> &'static str {
        match self {
            InputKind::Wheel => "wheel",
            InputKind::Drag => "drag",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Right,
    Middle,
}

impl PointerButton {
    pub const NAMES: &[&str] = &["left", "right", "middle"];

    pub fn name(self) -> &'static str {
        match self {
            PointerButton::Left => "left",
            PointerButton::Right => "right",
            PointerButton::Middle => "middle",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacementInput {
    pub package: String,
    pub id: u64,
    pub kind: InputKind,
    pub dx: f64,
    pub dy: f64,
    pub button: Option<PointerButton>,
}

#[derive(Clone, Debug, Default)]
pub struct ScreenFrame {
    pub movies: Vec<(String, String)>,
    pub anchors: Vec<(AnchorKey, Result<AnchorView, String>)>,
    pub calls: Vec<MovieCallView>,
    pub results: Vec<CallDone>,
    pub opened: Vec<OpenDone>,
    pub inputs: Vec<PlacementInput>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CallOrder {
    pub package: String,
    pub id: u64,
    pub movie: String,
    pub name: String,
    pub args: Vec<NetValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedDraws {
    pub package: String,
    pub id: u64,
    pub input: bool,
    pub anchor: AnchorKey,
    pub size: [f32; 2],
    pub draws: Vec<Draw>,
}

#[derive(Clone, Debug, Default)]
pub struct ScreenOrders {
    pub read: Vec<AnchorKey>,
    pub calls: Vec<CallOrder>,
    pub placed: Vec<PlacedDraws>,
    pub opens: Vec<OpenOrder>,
}

#[derive(Clone)]
pub(crate) struct Place {
    pub package: String,
    pub anchor: AnchorKey,
    pub draw: Callback,
    pub input: bool,
}

#[derive(Default)]
pub struct ScreenState {
    next_id: u64,
    pub(crate) watches: BTreeMap<String, BTreeSet<AnchorKey>>,
    pub(crate) places: BTreeMap<u64, Place>,
    reads: BTreeMap<String, usize>,
    calls: BTreeMap<String, usize>,
    opens: BTreeMap<String, usize>,
    pub(crate) last: BTreeMap<AnchorKey, Result<AnchorView, String>>,
    waiting_calls: VecDeque<MovieCallView>,
    waiting_results: VecDeque<CallDone>,
    pub(crate) dropped: u64,
}

fn text(s: &str) -> NetValue {
    NetValue::String(crate::env::cap(s, MAX_REASON).into_bytes())
}

fn field(k: &str, v: NetValue) -> (NetValue, NetValue) {
    (NetValue::String(k.as_bytes().to_vec()), v)
}

pub const MAX_COORD: f64 = 1.0e7;

fn coord(v: f32) -> f64 {
    if v.is_finite() { f64::from(v).clamp(-MAX_COORD, MAX_COORD) } else { 0.0 }
}

fn rect(r: [f32; 4]) -> NetValue {
    let names = ["x", "y", "width", "height"];
    NetValue::Table(names.iter().zip(r).map(|(k, v)| field(k, NetValue::Number(coord(v)))).collect())
}

pub(crate) fn anchor_value(a: &AnchorView) -> NetValue {
    let mut t = vec![
        field("stage", rect(a.stage)),
        field("visible", NetValue::Bool(a.visible)),
        field("alpha", NetValue::Number(if a.alpha.is_finite() { f64::from(a.alpha).clamp(0.0, 1.0) } else { 0.0 })),
        field("kind", text(a.kind)),
        field("transition", text(a.transition)),
    ];
    if let Some(w) = a.window {
        t.push(field("window", rect(w)));
    }
    if let Some((item, cell)) = a.focus {
        t.push(field("item", NetValue::Number(f64::from(item))));
        t.push(field("cell", rect(cell)));
    }
    NetValue::Table(t)
}

impl ScreenState {
    fn next(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub(crate) fn count_read(&mut self, package: &str) -> Result<(), String> {
        let n = self.reads.entry(package.to_string()).or_default();
        *n += 1;
        if *n > READS_PER_FRAME {
            return Err(format!("more than {READS_PER_FRAME} anchor reads in one frame"));
        }
        Ok(())
    }

    pub(crate) fn watch(
        &mut self,
        package: &str,
        key: AnchorKey,
    ) -> Result<Option<&Result<AnchorView, String>>, String> {
        let set = self.watches.entry(package.to_string()).or_default();
        if !set.contains(&key) && set.len() >= MAX_WATCHES {
            return Err(format!("more than {MAX_WATCHES} anchors watched by one package"));
        }
        set.insert(key.clone());
        Ok(self.last.get(&key))
    }

    pub(crate) fn forget(&mut self, package: &str, key: &AnchorKey) -> bool {
        self.watches.get_mut(package).is_some_and(|s| s.remove(key))
    }

    pub(crate) fn place(
        &mut self,
        package: &str,
        anchor: AnchorKey,
        draw: Callback,
        input: bool,
    ) -> Result<u64, String> {
        let own: Vec<&Place> = self.places.values().filter(|p| p.package == package).collect();
        if own.len() >= MAX_PLACES {
            return Err(format!("more than {MAX_PLACES} placements of one package"));
        }
        if input && own.iter().filter(|p| p.input).count() >= MAX_INPUT_PLACES {
            return Err(format!("more than {MAX_INPUT_PLACES} placements that take the pointer of one package"));
        }
        let id = self.next();
        self.places.insert(id, Place { package: package.to_string(), anchor, draw, input });
        Ok(id)
    }

    pub(crate) fn unplace(&mut self, package: &str, id: u64) -> bool {
        match self.places.get(&id) {
            Some(p) if p.package == package => self.places.remove(&id).is_some(),
            _ => false,
        }
    }

    pub(crate) fn call(
        &mut self,
        orders: &mut ScreenOrders,
        movies: &[(String, String)],
        package: &str,
        movie: &str,
        name: &str,
        args: Vec<NetValue>,
    ) -> Result<u64, String> {
        if !movies.iter().any(|(m, p)| m == movie && p == package) {
            return Err(format!("{movie} is no movie of this package on the screen"));
        }
        let n = self.calls.entry(package.to_string()).or_default();
        *n += 1;
        if *n > CALLS_PER_FRAME {
            return Err(format!("more than {CALLS_PER_FRAME} movie calls in one frame"));
        }
        let id = self.next();
        let order = CallOrder { package: package.into(), id, movie: movie.into(), name: name.into(), args };
        orders.calls.push(order);
        Ok(id)
    }

    pub(crate) fn open(
        &mut self,
        orders: &mut ScreenOrders,
        package: &str,
        event: &str,
        back: Option<&str>,
        message: Option<&str>,
    ) -> Result<u64, String> {
        let n = self.opens.entry(package.to_string()).or_default();
        *n += 1;
        if *n > OPENS_PER_FRAME {
            return Err(format!("more than {OPENS_PER_FRAME} screen opens in one frame"));
        }
        let id = self.next();
        orders.opens.push(OpenOrder {
            package: package.into(),
            id,
            event: event.into(),
            back: back.map(str::to_string),
            message: message.map(str::to_string),
        });
        Ok(id)
    }

    fn wanted(&self) -> Vec<AnchorKey> {
        let watched = self.watches.values().flatten().cloned();
        let placed = self.places.values().map(|p| p.anchor.clone());
        watched.chain(placed).collect::<BTreeSet<_>>().into_iter().collect()
    }
}

pub(crate) fn package_stopped(g: &mut GameState, name: &str) {
    ssx_core::screen_look::give_back(name);
    let s = &mut g.screen_ui;
    s.watches.remove(name);
    s.places.retain(|_, p| p.package != name);
    s.waiting_calls.retain(|c| c.package != name);
    s.waiting_results.retain(|c| c.package != name);
    g.orders.screen_ui.calls.retain(|c| c.package != name);
    g.orders.screen_ui.placed.retain(|c| c.package != name);
    g.orders.screen_ui.opens.retain(|c| c.package != name);
}

fn placement_inputs(s: &ScreenState, got: Vec<PlacementInput>) -> Vec<PlacementInput> {
    let mut seen = BTreeSet::new();
    let bound = |v: f64| if v.is_finite() { v.clamp(-MAX_INPUT_DELTA, MAX_INPUT_DELTA) } else { 0.0 };
    got.into_iter()
        .filter(|i| s.places.get(&i.id).is_some_and(|p| p.input && p.package == i.package))
        .filter(|i| seen.insert(i.id))
        .map(|i| PlacementInput { dx: bound(i.dx), dy: bound(i.dy), ..i })
        .collect()
}

type Change = (Vec<String>, AnchorKey, Result<AnchorView, String>);

impl crate::host::ScriptHost {
    fn screen_over_bound(&self) -> bool {
        let w = self.shared.lock();
        w.game.bound.is_some_and(|b| w.calls.is_empty() && w.side_tick_time >= b)
    }

    fn screen_raise(&self, package: &str, name: &'static str, args: &[NetValue]) {
        use crate::host::call::{Dispatch, dispatch};
        let Some(root) = self.shared.lock().running(package).map(|p| p.root) else { return };
        let d = Dispatch { name, source: root, args, only: Some(package), client: None };
        let _ = dispatch(&self.shared, &d);
        self.settle();
    }

    pub(crate) fn screen_events(&self) {
        let (calls, results, changes, opened, inputs) = {
            let mut w = self.shared.lock();
            let got = std::mem::take(&mut w.game.frame.screen_ui.inputs);
            let inputs = placement_inputs(&w.game.screen_ui, got);
            let opened = std::mem::take(&mut w.game.frame.screen_ui.opened);
            let f = std::mem::take(&mut w.game.frame.screen_ui.calls);
            let r = std::mem::take(&mut w.game.frame.screen_ui.results);
            let anchors = std::mem::take(&mut w.game.frame.screen_ui.anchors);
            let s = &mut w.game.screen_ui;
            for c in f {
                if s.waiting_calls.len() >= MAX_WAITING {
                    s.dropped += 1;
                    continue;
                }
                s.waiting_calls.push_back(c);
            }
            for c in r {
                if s.waiting_results.len() >= MAX_WAITING {
                    s.dropped += 1;
                    continue;
                }
                s.waiting_results.push_back(c);
            }
            let mut changes: Vec<Change> = Vec::new();
            let read: BTreeSet<AnchorKey> = anchors.iter().map(|(k, _)| k.clone()).collect();
            for (key, state) in anchors {
                if s.last.get(&key) == Some(&state) {
                    continue;
                }
                s.last.insert(key.clone(), state.clone());
                let who: Vec<String> =
                    s.watches.iter().filter(|(_, keys)| keys.contains(&key)).map(|(p, _)| p.clone()).collect();
                if !who.is_empty() {
                    changes.push((who, key, state));
                }
            }
            let wanted: BTreeSet<AnchorKey> = s.wanted().into_iter().collect();
            s.last.retain(|k, _| wanted.contains(k) || read.contains(k));
            let n = s.waiting_calls.len().min(RAISED_PER_FRAME);
            let calls: Vec<MovieCallView> = s.waiting_calls.drain(..n).collect();
            let n = s.waiting_results.len().min(RAISED_PER_FRAME);
            let results: Vec<CallDone> = s.waiting_results.drain(..n).collect();
            (calls, results, changes, opened, inputs)
        };
        for o in opened {
            let reason = o.reason.as_deref().map_or(NetValue::Nil, text);
            self.screen_raise(
                &o.package,
                "onClientScreenOpened",
                &[NetValue::Number(o.id as f64), NetValue::Bool(o.ok), reason],
            );
        }
        for c in calls {
            let mut args = vec![text(&c.movie), text(&c.name)];
            args.extend(c.args);
            self.screen_raise(&c.package, "onClientMovieCall", &args);
        }
        for r in results {
            let reason = r.reason.as_deref().map_or(NetValue::Nil, text);
            let args = [NetValue::Number(r.id as f64), NetValue::Bool(r.ok), r.value, reason];
            self.screen_raise(&r.package, "onClientMovieResult", &args);
        }
        for i in inputs {
            let button = i.button.map_or(NetValue::Nil, |b| text(b.name()));
            let args = [
                NetValue::Number(i.id as f64),
                NetValue::Number(i.dx),
                NetValue::Number(i.dy),
                text(i.kind.name()),
                button,
            ];
            self.screen_raise(&i.package, "onClientPlacementInput", &args);
        }
        for (who, (movie, path), state) in changes {
            let (value, reason) = match &state {
                Ok(a) => (anchor_value(a), NetValue::Nil),
                Err(why) => (NetValue::Nil, text(why)),
            };
            let args = [text(&movie), text(&path), value, reason];
            for p in who {
                self.screen_raise(&p, "onClientAnchorChange", &args);
            }
        }
    }

    pub(crate) fn screen_step(&self) {
        self.screen_places();
        let mut w = self.shared.lock();
        let read = w.game.screen_ui.wanted();
        w.game.orders.screen_ui.read = read;
        w.game.screen_ui.reads.clear();
        w.game.screen_ui.calls.clear();
        w.game.screen_ui.opens.clear();
    }

    fn screen_places(&self) {
        let places: Vec<(u64, Place, AnchorView)> = {
            let w = self.shared.lock();
            let s = &w.game.screen_ui;
            let shown = |p: &Place| match s.last.get(&p.anchor) {
                Some(Ok(a)) if a.visible && a.stage[2] > 0.0 && a.stage[3] > 0.0 => Some(a.clone()),
                _ => None,
            };
            s.places.iter().filter_map(|(id, p)| shown(p).map(|a| (*id, p.clone(), a))).collect()
        };
        for (id, p, a) in places {
            if self.screen_over_bound() {
                self.shared.lock().game.skipped += 1;
                continue;
            }
            let Some(start) = self.shared.lock().game.drawing.as_ref().map(|d| d.items.len()) else { return };
            let during = format!("the placement on {} {} ({})", p.anchor.0, p.anchor.1, p.draw.at);
            let size = [a.stage[2], a.stage[3]];
            let args = [NetValue::Number(f64::from(size[0])), NetValue::Number(f64::from(size[1])), anchor_value(&a)];
            let _ =
                crate::host::call::enter(&self.shared, &p.package, &during, crate::host::call::Errors::Note, |vm| {
                    crate::host::call::call_function(vm, &p.draw.key, None, &args)
                });
            self.settle();
            let mut w = self.shared.lock();
            let Some(d) = w.game.drawing.as_mut() else { return };
            let made = d.items.split_off(start.min(d.items.len()));
            let (own, others): (Vec<_>, Vec<_>) = made.into_iter().partition(|(pk, _)| *pk == p.package);
            d.items.extend(others);
            let draws = own.into_iter().map(|(_, draw)| draw).collect();
            let placed = PlacedDraws { package: p.package, id, input: p.input, anchor: p.anchor, size, draws };
            w.game.orders.screen_ui.placed.push(placed);
        }
    }
}

#[cfg(test)]
mod tests;
