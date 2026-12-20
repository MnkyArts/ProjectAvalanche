use super::markers::{MarkerView, hit};
use super::state::Engaged;
use super::{DrawList, GameFrame, Orders, RideEvent, SoundOrder};
use crate::host::call::{Dispatch, Errors, call_function, dispatch, dispatch_from, enter};
use crate::host::elements::{Creator, ROOT};
use crate::host::{ScriptHost, Side, ops};
use crate::value::{ElementId, NetValue};

#[derive(Clone, Debug, Default)]
pub struct FrameReport {
    pub orders: Orders,
    pub markers: Option<Vec<MarkerView>>,
    pub skipped: u64,
}

fn s(v: &str) -> NetValue {
    NetValue::String(v.as_bytes().to_vec())
}

fn level_marker_id(node: &str) -> &str {
    let mut end = node.len().min(super::MAX_LEVEL_MARKER_ID);
    while !node.is_char_boundary(end) {
        end -= 1;
    }
    &node[..end]
}

fn is_session(key: u64) -> bool {
    key == 0 || (super::SESSION_KEYS..super::SESSION_KEYS + 0x1_0000).contains(&key)
}

fn session_rider(w: &crate::host::world::World, key: u64) -> Option<ElementId> {
    if key == 0 {
        let me = w.local_player?;
        return w.game.session.values().find(|(_, p)| *p == me).map(|(r, _)| *r);
    }
    let n = u16::try_from(key - super::SESSION_KEYS).ok()?;
    w.game.session.get(&n).map(|(r, _)| *r)
}

fn in_front(drawn: Vec<(String, super::Draw)>, front: Option<&str>) -> Vec<(String, super::Draw)> {
    let Some(front) = front else { return drawn };
    let (top, mut rest): (Vec<_>, Vec<_>) = drawn.into_iter().partition(|(p, _)| p == front);
    rest.extend(top);
    rest
}

impl ScriptHost {
    pub fn frame(&self, mut f: GameFrame) -> Result<FrameReport, String> {
        if self.shared.side != Side::Client {
            return Err("the game's frame is a client's".into());
        }
        let events = std::mem::take(&mut f.events);
        let mut keys = std::mem::take(&mut f.keys);
        let menu = f.menu_keys;
        let riding = menu.riding;
        keys.retain(|k| {
            super::keys::bindable_at(k.key, crate::api::API_LEVEL).is_some()
                && !(riding && k.down && super::keys::ride_reads(k.key))
        });
        let actions = std::mem::take(&mut f.actions.events);
        let typing = f.typing;
        let now = f.now;
        let generation_before;
        let mut hits: Vec<(ElementId, bool)> = Vec::new();
        let local_rider;
        let state_change;
        let song_end;
        let trick;
        let placed_events;
        {
            let mut w = self.shared.lock();
            generation_before = w.game.markers.generation;
            w.game.reads.new_frame();
            let l2 = &mut w.game.level2;
            if menu.released != l2.menu_frame.released || !menu.open {
                l2.menu_keys.clear();
            }
            l2.menu_frame = menu;
            l2.engaged = Engaged::None;
            let level = f.level.as_ref().map(|l| l.id);
            if w.game.markers.level != level {
                let old: Vec<ElementId> = w
                    .game
                    .markers
                    .by_element
                    .keys()
                    .copied()
                    .filter(|e| w.tree.get(*e).is_none_or(|el| el.creator != Creator::Server))
                    .collect();
                for e in old {
                    ops::destroy(&mut w, Side::Client, e);
                }
                w.game.markers.level = level;
                w.game.markers.touch();
                w.game.last_position = None;
                if level.is_some() {
                    let own = f.level_markers.as_deref().map_or(&[][..], Vec::as_slice);
                    for lm in own.iter().take(super::MAX_LEVEL_MARKERS) {
                        let e =
                            w.tree.create("marker", ROOT, Creator::Host, None, true, self.shared.limits.tree_depth)?;
                        w.tree.set_name(e, level_marker_id(&lm.node));
                        w.game.markers.insert(MarkerView::of_level(e, lm));
                    }
                }
            }
            let session = w.local_player.is_some();
            let keys_now: Vec<u64> = f.riders.iter().map(|r| r.key).filter(|k| !(session && is_session(*k))).collect();
            let gone: Vec<(u64, ElementId)> =
                w.game.made.iter().filter(|(k, _)| !keys_now.contains(k)).map(|(k, e)| (*k, *e)).collect();
            for (k, e) in gone {
                w.game.made.remove(&k);
                ops::destroy(&mut w, Side::Client, e);
            }
            let depth = self.shared.limits.tree_depth;
            let mut resolved = std::collections::BTreeMap::new();
            for r in &f.riders {
                if session && is_session(r.key) {
                    if let Some(e) = session_rider(&w, r.key) {
                        resolved.insert(r.key, e);
                    }
                    continue;
                }
                let e = match w.game.made.get(&r.key) {
                    Some(e) => *e,
                    None => {
                        let e = w.tree.create("rider", ROOT, Creator::Host, None, true, depth)?;
                        w.game.made.insert(r.key, e);
                        e
                    }
                };
                if w.tree.get(e).is_some_and(|el| el.name != r.name) {
                    w.tree.set_name(e, &r.name);
                }
                resolved.insert(r.key, e);
            }
            w.game.riders = resolved;
            let here = ScriptHost::local_instance(&w);
            let mut moved = false;
            for m in w.game.markers.by_element.values_mut() {
                let elsewhere = m.instance.is_some_and(|i| Some(i) != here);
                moved |= m.elsewhere != elsewhere;
                m.elsewhere = elsewhere;
            }
            if moved {
                w.game.markers.touch();
            }
            let local = f.riders.iter().find(|r| r.local.is_some()).map(|r| (r.key, r.position));
            local_rider = local.and_then(|(k, _)| w.game.riders.get(&k).copied());
            if let Some((_, p1)) = local {
                if let Some(p0) = w.game.last_position {
                    let mut sounds = Vec::new();
                    for m in w.game.markers.by_element.values_mut().filter(|m| m.visible && !m.elsewhere) {
                        if let Some(forward) = hit(m, p0, p1) {
                            hits.push((m.element, forward));
                            if let Some(id) = &m.sound {
                                let order = SoundOrder {
                                    package: m.package.clone(),
                                    id: id.clone(),
                                    position: Some(m.position),
                                };
                                sounds.push(order);
                            }
                        }
                    }
                    w.game.orders.sounds.extend(sounds);
                }
                w.game.last_position = Some(p1);
            } else {
                w.game.last_position = None;
            }
            w.game.frame = f;
            let hud = w.game.frame.hud.clone();
            trick = w.game.reads.trick_changed(hud.as_deref());
            let placed = w.game.frame.placed.clone();
            let p = &mut w.game.places;
            let mut closed = p.level(level);
            closed.extend(p.hints_closed(&placed));
            placed_events = (closed, p.movies_over(&placed));
            w.game.bound = Some(self.shared.limits.game.frame_bound);
            let shell = w.game.frame.shell.clone();
            state_change = match w.game.level2.last_shell.replace(shell.clone()) {
                Some(old) if old.state != shell.state || old.view != shell.view => Some((shell.state, old.state)),
                _ => None,
            };
            song_end = match w.game.frame.song_ended.take() {
                Some((package, id)) if w.game.level2.music_owner.as_deref() == Some(package.as_str()) => {
                    w.game.level2.music_owner = None;
                    w.running(&package).map(|p| (package.clone(), p.root, id))
                }
                _ => None,
            };
        }
        if !typing {
            for k in &keys {
                let state = if k.down { "down" } else { "up" };
                let answers = k.released == menu.released && super::keys::answers(k.key, k.down);
                let engaged = if answers { Engaged::Every } else { Engaged::None };
                self.shared.lock().game.level2.engaged = engaged;
                let binds: Vec<_> = {
                    let w = self.shared.lock();
                    w.game
                        .binds
                        .iter()
                        .filter(|b| b.key == k.key && (b.state == "both" || b.state == state))
                        .map(|b| (b.package.clone(), b.callback.clone()))
                        .collect()
                };
                for (package, cb) in binds {
                    if self.over_frame_bound() {
                        break;
                    }
                    let during = format!("the bind of {} ({})", k.key, cb.at);
                    let args = [s(k.key), s(state)];
                    let _ = enter(&self.shared, &package, &during, Errors::Note, |vm| {
                        call_function(vm, &cb.key, None, &args)
                    });
                }
                let level = super::keys::level_of(k.key).unwrap_or(crate::api::API_LEVEL);
                self.raise_engine_from("onClientKey", ROOT, &[s(k.key), NetValue::Bool(k.down)], level);
            }
            self.shared.lock().game.level2.engaged = Engaged::None;
        }
        for a in &actions {
            let Some(root) = self.shared.lock().running(&a.package).map(|p| p.root) else { continue };
            let args = [s(&a.action), NetValue::Bool(a.down)];
            let d =
                Dispatch { name: "onClientAction", source: root, args: &args, only: Some(&a.package), client: None };
            if a.down && a.engages && a.released == menu.released {
                self.shared.lock().game.level2.engaged = Engaged::Package(a.package.clone());
            }
            let _ = dispatch(&self.shared, &d);
            self.shared.lock().game.level2.engaged = Engaged::None;
            self.settle();
        }
        if let Some((new, old)) = state_change {
            self.raise_engine("onClientStateChange", ROOT, &[s(new), s(old)]);
        }
        if let Some((package, root, id)) = song_end {
            let d = Dispatch {
                name: "onClientSongEnd",
                source: root,
                args: &[s(id.as_str())],
                only: Some(&package),
                client: None,
            };
            let _ = dispatch(&self.shared, &d);
            self.settle();
        }
        self.career_results();
        self.placed_events(placed_events);
        if let Some(rider) = local_rider {
            for e in &events {
                match e {
                    RideEvent::Land { air_time, bail } => self.raise_engine(
                        "onClientRiderLand",
                        rider,
                        &[NetValue::Number(f64::from(*air_time)), NetValue::Bool(*bail)],
                    ),
                    RideEvent::Trick { name, points } => {
                        self.raise_engine("onClientTrick", rider, &[s(name), NetValue::Number(*points)])
                    }
                    RideEvent::ComboEnd { success, trick_points, bonus_points, total_points, combo } => {
                        let n = |v: f64| NetValue::Number(if v.is_finite() { v.clamp(-1.0e12, 1.0e12) } else { 0.0 });
                        let args = [
                            NetValue::Bool(*success),
                            n(*trick_points),
                            n(*bonus_points),
                            n(*total_points),
                            NetValue::Number(f64::from((*combo).min(1 << 20))),
                        ];
                        self.raise_engine_from("onClientComboEnd", rider, &args, 2);
                    }
                }
            }
            if let Some(t) = &trick {
                let name = crate::env::cap(&t.name, 128);
                let args = [
                    s(&name),
                    NetValue::Number(t.tier as f64),
                    NetValue::Number(t.points),
                    NetValue::Number(t.combo as f64),
                ];
                self.raise_engine_from("onClientTrickUpdate", rider, &args, 2);
            }
            for (marker, forward) in &hits {
                self.raise_engine("onClientMarkerHit", *marker, &[NetValue::Element(rider), NetValue::Bool(*forward)]);
            }
        }
        self.screen_events();
        self.shared.lock().game.drawing = Some(DrawList::default());
        self.raise_engine("onClientRender", ROOT, &[]);
        self.ui_step();
        self.screen_step();
        let drawn = {
            let mut w = self.shared.lock();
            w.game.bound = None;
            let drawn = w.game.drawing.take().map(|d| d.items).unwrap_or_default();
            in_front(drawn, w.game.level2.front.as_deref())
        };
        self.tick(now);
        let mut w = self.shared.lock();
        let mut orders = std::mem::take(&mut w.game.orders);
        orders.draws = Some(drawn);
        orders.views = Some(w.game.views.sync());
        orders.placed = Some(w.game.places.sync());
        orders.hide_song_card = !w.game.level2.song_card.is_empty();
        orders.menu_music_off = !w.game.level2.menu_music_off.is_empty();
        let gone: Vec<String> = w.game.level2.menu_keys.iter().filter(|p| w.running(p).is_none()).cloned().collect();
        for p in gone {
            w.game.level2.menu_keys.remove(&p);
        }
        let l2 = &w.game.level2;
        orders.menu_keys = (!l2.menu_keys.is_empty()).then_some(l2.menu_frame.released);
        let markers = (w.game.markers.generation != generation_before).then(|| w.game.markers.list());
        Ok(FrameReport { orders, markers, skipped: w.game.skipped })
    }

    fn placed_events(&self, (closed, over): super::place::PlacedEvents) {
        use crate::host::call::{Dispatch, dispatch};
        let raise = |package: &str, name: &'static str, args: &[NetValue]| {
            let Some(root) = self.shared.lock().running(package).map(|p| p.root) else { return };
            let d = Dispatch { name, source: root, args, only: Some(package), client: None };
            let _ = dispatch(&self.shared, &d);
            self.settle();
        };
        for (package, id) in closed {
            raise(&package, "onClientHintClosed", &[NetValue::Number(id as f64)]);
        }
        for (package, id, why) in over {
            let reason = why.map_or(NetValue::Nil, |w| s(&crate::env::cap(&w, 256)));
            raise(&package, "onClientMovieEnd", &[NetValue::Number(id as f64), reason]);
        }
    }

    fn over_frame_bound(&self) -> bool {
        let w = self.shared.lock();
        w.game.bound.is_some_and(|b| w.calls.is_empty() && w.side_tick_time >= b)
    }

    pub(crate) fn raise_engine(&self, name: &'static str, source: ElementId, args: &[NetValue]) {
        self.raise_engine_from(name, source, args, 1);
    }

    pub(crate) fn raise_engine_from(&self, name: &'static str, source: ElementId, args: &[NetValue], api: u32) {
        let d = Dispatch { name, source, args, only: None, client: None };
        let _ = dispatch_from(&self.shared, &d, api);
        self.settle();
    }
}
