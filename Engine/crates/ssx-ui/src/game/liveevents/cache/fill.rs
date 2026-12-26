use std::collections::BTreeMap;

use ssx_assets::career::DropType;
use ssx_ridernet_proto::liveevents::EventData;

#[cfg(test)]
mod tests;

use super::super::Message;
use super::super::drops::{self, DropHandle, GeneratedDrops, STATUS_CUSTOM, STATUS_FROM_TEMPLATE, UiDrops};
use super::{Entry, EventCache, Frame};

pub(super) struct Gen<'c> {
    pub map: &'c mut BTreeMap<u32, DropHandle>,
    pub built: &'c mut bool,
    pub generated: &'c mut GeneratedDrops,
    pub presentations: &'c mut super::presentation::Presentations,
}

impl EventCache {
    pub(super) fn split(&mut self) -> (&mut Vec<Entry>, Gen<'_>) {
        let g = Gen {
            map: &mut self.map,
            built: &mut self.built,
            generated: &mut self.generated,
            presentations: &mut self.presentations,
        };
        (&mut self.entries, g)
    }
}

pub fn kind_of(scid: u32) -> u32 {
    match scid {
        0 => 6,
        1 => 2,
        2 => 4,
        _ => 0xA,
    }
}

pub fn sprt_admits(sprt: u32, degs: u8) -> bool {
    sprt <= u32::from(degs) + 1
}

pub(super) fn fill(g: &mut Gen<'_>, e: &mut Entry, f: &mut Frame<'_>, d: &EventData) {
    if !*g.built {
        bulk_build(g, f.drops);
        *g.built = true;
    }
    e.copy(d);
    let source = f.drops.lookup(e.track.0);
    if !source.valid() {
        e.ends_at = 0;
        return;
    }
    if !e.drop.valid() {
        let kind = kind_of(e.score as u32);
        let custom = f.drops.record(source.collection).is_some_and(|r| r.custom_status == STATUS_CUSTOM);
        if custom {
            if sprt_admits(e.unk_sprt, e.degs) {
                let released = drops::make(f.drops, g.generated, &mut e.drop, drops::NAME, &source, kind);
                if let Some(key) = released {
                    g.generated.release(key, f.drops);
                }
            }
            g.presentations.ask(f.online, &d.presentation);
        } else if let Some(node) = g.map.remove(&e.track.0) {
            drops::set_event_type(f.drops, g.generated, &node, kind);
            let old = std::mem::replace(&mut e.drop, node);
            g.generated.release(old.collection, f.drops);
            g.presentations.ask(f.online, &d.presentation);
        } else {
            e.ends_at = 0;
        }
    }
    f.messages.push(Message::EntryFilled { track: e.track, event: e.event });
}

fn bulk_build(g: &mut Gen<'_>, class: &mut dyn UiDrops) {
    let keys: Vec<u32> = class
        .order()
        .into_iter()
        .filter(|&k| class.record(k).is_some_and(|r| r.drop_type == DropType::Explore))
        .collect();
    for key in keys {
        let source = class.lookup(key);
        let kind = class.record(key).map_or(0, |r| r.event_type as u32);
        let mut out = DropHandle::default();
        if let Some(old) = drops::make(class, g.generated, &mut out, drops::NAME, &source, kind) {
            g.generated.release(old, class);
        }
        if let std::collections::btree_map::Entry::Vacant(v) = g.map.entry(key) {
            g.generated.acquire(out.collection);
            v.insert(out);
        }
        g.generated.release(out.collection, class);
    }
}

pub(super) fn end_entry(g: &mut Gen<'_>, e: &Entry, class: &mut dyn UiDrops) {
    let status = class.record(e.drop.collection).map_or(0, |r| r.custom_status);
    if status != STATUS_FROM_TEMPLATE
        && e.drop.valid()
        && let std::collections::btree_map::Entry::Vacant(v) = g.map.entry(e.track.0)
    {
        g.generated.acquire(e.drop.collection);
        v.insert(e.drop);
    }
    g.generated.release(e.drop.collection, class);
}
