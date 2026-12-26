use std::collections::VecDeque;

use super::object::{Kind, ObjId};
use super::value::Value;
use super::{Ctx, Vm};
use crate::display::hit::{Hit, HitMeshes};
use crate::display::{InstanceId, LinkEvent, Player, link_at};
use crate::library::Library;

pub const BUTTON_EVENTS: [&str; 7] =
    ["onPress", "onRelease", "onReleaseOutside", "onRollOver", "onRollOut", "onDragOver", "onDragOut"];

const MAX_QUEUED: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerEvent {
    Move { x: f32, y: f32 },
    Button { down: bool },
}

#[derive(Default)]
pub struct Pointer {
    pub position: (f32, f32),
    pub down: bool,
    pub hovered: Option<InstanceId>,
    pub pressed: Option<InstanceId>,
    pressed_inside: bool,
    queue: VecDeque<PointerEvent>,
    pub hidden: bool,
    pub link_field: Option<InstanceId>,
    pub meshes: HitMeshes,
}

impl Pointer {
    fn target(&self) -> Option<InstanceId> {
        match self.pressed {
            Some(p) if self.pressed_inside => Some(p),
            Some(_) => None,
            None => self.hovered,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinkMouse {
    Move,
    Down,
    Up,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Arrow,
    Hand,
    Hidden,
}

impl Vm {
    // TODO(guess): the port runs the queued pointer events at the start of the next advance, moves merged and at most 256 kept; Scaleform's HandleEvent (0x82646888) feeds its mouse state (0x82667938 move, 0x82667978 buttons) and the AS2 root reads it in `Advance` (0x82651308), where it was not traced; settle: the mouse state's queue and its reader in 0x82651308.
    pub fn pointer_event(&mut self, e: PointerEvent) {
        let q = &mut self.pointer.queue;
        if let (PointerEvent::Move { .. }, Some(PointerEvent::Move { .. })) = (e, q.back()) {
            q.pop_back();
        }
        if q.len() >= MAX_QUEUED {
            q.pop_front();
        }
        q.push_back(e);
    }

    pub fn pointer_cursor(&mut self, lib: &mut Library, player: &mut Player) -> Cursor {
        if self.pointer.hidden {
            return Cursor::Hidden;
        }
        let Some(t) = self.pointer.target() else { return Cursor::Arrow };
        if player.text_state(t).is_some() {
            return Cursor::Hand;
        }
        let mut cx = self.ctx(lib, player);
        let enabled = cx.clip_flag(t, "enabled");
        if enabled && cx.clip_flag(t, "useHandCursor") { Cursor::Hand } else { Cursor::Arrow }
    }
}

impl Ctx<'_> {
    pub(crate) fn run_pointer(&mut self) {
        while let Some(e) = self.vm.pointer.queue.pop_front() {
            match e {
                PointerEvent::Move { x, y } => {
                    self.vm.pointer.position = (x * 20.0, y * 20.0);
                    self.broadcast_mouse("onMouseMove", &[]);
                    let picked = self.pointer_update();
                    self.link_mouse(picked, LinkMouse::Move);
                }
                PointerEvent::Button { down: true } => {
                    if self.vm.pointer.down {
                        continue;
                    }
                    self.vm.pointer.down = true;
                    self.broadcast_mouse("onMouseDown", &[]);
                    let picked = self.pointer_update();
                    self.link_mouse(picked, LinkMouse::Down);
                    if let Some(h) = self.vm.pointer.hovered {
                        self.vm.pointer.pressed = Some(h);
                        self.vm.pointer.pressed_inside = true;
                        self.button_event(h, "onPress");
                    }
                }
                PointerEvent::Button { down: false } => {
                    if !self.vm.pointer.down {
                        continue;
                    }
                    self.vm.pointer.down = false;
                    self.broadcast_mouse("onMouseUp", &[]);
                    let picked = self.pointer_pick();
                    self.link_mouse(picked, LinkMouse::Up);
                    self.pointer_release();
                }
            }
        }
    }

    pub fn pointer_pick(&mut self) -> Option<InstanceId> {
        let mut meshes = std::mem::take(&mut self.vm.pointer.meshes);
        let position = self.vm.pointer.position;
        let vm = &*self.vm;
        let player = &*self.player;
        let picked =
            Hit { player, lib: self.lib, meshes: &mut meshes }
                .pick(position, &|id| reaches(player, id), &mut |id| button_mode(vm, player, id));
        self.vm.pointer.meshes = meshes;
        picked
    }

    fn pointer_update(&mut self) -> Option<InstanceId> {
        let picked = self.pointer_pick();
        if let Some(p) = self.vm.pointer.pressed {
            let inside = picked == Some(p);
            if inside != self.vm.pointer.pressed_inside {
                self.vm.pointer.pressed_inside = inside;
                self.button_event(p, if inside { "onDragOver" } else { "onDragOut" });
            }
            return picked;
        }
        let old = self.vm.pointer.hovered;
        if old != picked {
            self.vm.pointer.hovered = picked;
            if let Some(o) = old {
                self.button_event(o, "onRollOut");
            }
            if let Some(n) = picked {
                self.button_event(n, "onRollOver");
            }
        }
        picked
    }

    fn pointer_release(&mut self) {
        let Some(p) = self.vm.pointer.pressed.take() else { return };
        let picked = self.pointer_pick();
        if self.vm.pointer.pressed_inside && picked == Some(p) {
            self.vm.pointer.hovered = Some(p);
            self.button_event(p, "onRelease");
        } else {
            self.vm.pointer.hovered = picked;
            self.button_event(p, "onReleaseOutside");
            if let Some(n) = picked {
                self.button_event(n, "onRollOver");
            }
        }
        self.vm.pointer.pressed_inside = false;
    }

    fn link_mouse(&mut self, picked: Option<InstanceId>, ev: LinkMouse) {
        if let Some(f) = self.vm.pointer.link_field
            && picked != Some(f)
        {
            self.link_events(f, &[LinkEvent::Release, LinkEvent::Out], None);
            self.vm.pointer.link_field = None;
        }
        let Some(p) = picked.filter(|&p| self.player.text_state(p).is_some()) else { return };
        self.vm.pointer.link_field = Some(p);
        self.sync_text_sheet(p);
        let Some(t) = self.player.text_state(p) else { return };
        if t.style_sheet.is_none() || !t.html || !t.links {
            return;
        }
        let at = self.player.to_local(p, self.vm.pointer.position).and_then(|(x, y)| link_at(t, x, y)).map(|l| l.0);
        let down = self.vm.pointer.down;
        match (ev, at) {
            (LinkMouse::Move, Some(r)) => {
                let other = t.link_table.as_ref().is_some_and(|tb| {
                    tb.links
                        .iter()
                        .enumerate()
                        .any(|(i, l)| l.range.start < r.end && r.start < l.range.end && tb.current != i + 1)
                });
                if other {
                    self.link_events(p, &[LinkEvent::Release, LinkEvent::Out], None);
                }
                let e = if down { LinkEvent::Press } else { LinkEvent::Over };
                self.link_events(p, &[e], Some(r));
            }
            (LinkMouse::Move, None) => self.link_events(p, &[LinkEvent::Release, LinkEvent::Out], None),
            (LinkMouse::Down, Some(r)) if down => self.link_events(p, &[LinkEvent::Press], Some(r)),
            (LinkMouse::Up, at) => {
                if let Some(r) = at.filter(|_| !down) {
                    self.link_events(p, &[LinkEvent::Release], Some(r));
                }
                self.link_events(p, &[LinkEvent::Release], None);
            }
            _ => {}
        }
    }

    fn link_events(&mut self, id: InstanceId, evs: &[LinkEvent], at: Option<std::ops::Range<u32>>) {
        self.sync_text_sheet(id);
        for &e in evs {
            self.player.text_link_event(self.lib, id, e, at.clone());
        }
    }

    fn link_release(&mut self, id: InstanceId) {
        let Some(t) = self.player.text_state(id) else { return };
        let Some((_, url)) = self.player.to_local(id, self.vm.pointer.position).and_then(|(x, y)| link_at(t, x, y))
        else {
            return;
        };
        let Some((name, arg)) = asfunction(&url) else {
            // PORT(choice): a link to anything else (a web address, a file, `event:`) does nothing — the console's
            // release handler 0x8275AF60 returns without an action for it — and the port notes it in the movie's
            // diagnostics; no browser, file or program is ever opened.
            self.vm.diag.note("link refused", super::cut(&url, 64));
            return;
        };
        let args: Vec<Value> = arg.map(Value::str).into_iter().collect();
        let target = match self.player.get(id).and_then(|i| i.parent) {
            Some(p) => Value::Object(self.object_for(p)),
            None => Value::Object(self.vm.global),
        };
        let Ok((f, _)) = self.get_method(&target, name) else { return };
        if self.is_function(&f) {
            self.call_top(&f, target, &args);
        }
    }

    fn button_event(&mut self, clip: InstanceId, name: &str) {
        if self.player.text_state(clip).is_some() {
            match name {
                "onRelease" => self.link_release(clip),
                "onRollOut" => self.link_events(clip, &[LinkEvent::Release, LinkEvent::Out], None),
                "onReleaseOutside" => self.link_events(clip, &[LinkEvent::Release], None),
                _ => {}
            }
            return;
        }
        if self.player.get(clip).is_none() || !self.clip_flag(clip, "enabled") {
            return;
        }
        let obj = Value::Object(self.object_for(clip));
        let Ok((f, _)) = self.get_method(&obj, name) else { return };
        if self.is_function(&f) {
            self.call_top(&f, obj, &[]);
        }
    }

    fn clip_flag(&mut self, clip: InstanceId, name: &str) -> bool {
        let obj = Value::Object(self.object_for(clip));
        match self.get_member(&obj, name) {
            Ok(Value::Undefined) | Err(_) => true,
            Ok(v) => self.to_bool(&v),
        }
    }

    fn broadcast_mouse(&mut self, name: &str, args: &[Value]) {
        let global = Value::Object(self.vm.global);
        let Ok(mouse) = self.get_member(&global, "Mouse") else { return };
        let Ok(list) = self.get_member(&mouse, "_listeners") else { return };
        let listeners: Vec<Value> = match list.as_object().and_then(|o| self.vm.heap.get(o)).map(|o| &o.kind) {
            Some(Kind::Array(v)) => v.clone(),
            _ => return,
        };
        for l in listeners {
            if !listener_reached(self.vm, self.player, &l) {
                continue;
            }
            let Ok((f, _)) = self.get_method(&l, name) else { continue };
            if self.is_function(&f) {
                self.call_top(&f, l, args);
            }
        }
    }
}

// PORT(choice): only what a package made hears the PC's pointer (its button events, `Mouse` listeners and links, the
// hand cursor over it); the disc's movies hear none. The console's Scaleform root drops every pointer event: its mouse
// cursor count (+0x1204) is 0 from the constructor 0x82651D18, the setter 0x826510F0 (vtable 0x820C20F8 +0xA0,
// clamped to 4) is referenced by that slot alone, and HandleEvent 0x82646888 returns 0 for a move, button or wheel
// whose mouse index is not below the count — so the disc's 15 debug `Mouse` listeners never wrote `_xmouse, _ymouse`
// into their Arial field `mMousePos` (drawn as missing glyphs' boxes: issue #143) and the boot logo's `mcNextButton`
// never took a click; the game's screens take the pointer through the pad's presses.
pub fn reaches(player: &Player, id: InstanceId) -> bool {
    player.get(id).is_some_and(|i| i.owner.is_some())
}

fn listener_reached(vm: &Vm, player: &Player, listener: &Value) -> bool {
    let Some(o) = listener.as_object().and_then(|o| vm.heap.get(o)) else { return false };
    match &o.kind {
        Kind::Display(_) => display_target(vm, player, listener).is_some_and(|id| reaches(player, id)),
        _ => o.made_by.is_some(),
    }
}

fn button_mode(vm: &Vm, player: &Player, id: InstanceId) -> Option<Option<InstanceId>> {
    let obj = *vm.display_objs.get(&id)?;
    if !BUTTON_EVENTS.iter().any(|n| has_member(vm, obj, n)) {
        return None;
    }
    let area = member_value(vm, obj, "hitArea").and_then(|v| display_target(vm, player, &v)).filter(|a| *a != id);
    Some(area)
}

const MAX_CHAIN: usize = 256;

fn has_member(vm: &Vm, obj: ObjId, name: &str) -> bool {
    member_value(vm, obj, name).is_some()
}

fn member_value(vm: &Vm, obj: ObjId, name: &str) -> Option<Value> {
    let mut cur = Some(obj);
    for _ in 0..MAX_CHAIN {
        let o = vm.heap.get(cur?)?;
        if let Some(p) = o.props.get(name) {
            return Some(if p.accessor.is_some() { Value::Undefined } else { p.value.clone() });
        }
        cur = o.proto.as_object();
    }
    None
}

fn display_target(vm: &Vm, player: &Player, v: &Value) -> Option<InstanceId> {
    let Kind::Display(d) = &vm.heap.get(v.as_object()?)?.kind else { return None };
    if player.get(d.id).is_some() {
        return Some(d.id);
    }
    let mut parts = d.path.split('.');
    let level: i32 = parts.next()?.strip_prefix("_level")?.parse().ok()?;
    let mut cur = *player.levels.get(&level)?;
    for p in parts {
        cur = player.child_by_name(cur, p, true)?;
    }
    Some(cur)
}

pub(crate) fn asfunction(url: &str) -> Option<(&str, Option<&str>)> {
    if !url.get(..11)?.eq_ignore_ascii_case("asfunction:") {
        return None;
    }
    let rest = &url[11..];
    Some(match rest.split_once(',') {
        Some((name, arg)) => (name, Some(arg)),
        None => (rest, None),
    })
}

#[cfg(test)]
mod tests;
