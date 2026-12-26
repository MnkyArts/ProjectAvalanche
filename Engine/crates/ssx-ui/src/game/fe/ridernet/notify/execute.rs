use std::collections::BTreeSet;

use ssx_ridernet_proto::liveevents::EventId;

use super::{Data, KIND_PORT, Record};
use crate::game::fe::flow::{DropScreen, drop_message};
use crate::game::fe::savemgr::{self, Listener};
use crate::game::fe::{FeEnv, FrontEnd, screens};
use crate::game::liveevents::cache::EventCache;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Executed {
    Refused,
    Nothing,
    Screen { screen: u32, drop: u32 },
    CloseFeed,
    FeedOp,
    Nav(&'static str),
    Boundary(&'static str),
}

pub struct Gate<'a> {
    pub ground_done: bool,
    pub pass: bool,
    pub hub_status: i32,
    pub front_end: bool,
    pub named_flags: &'a mut BTreeSet<u32>,
    pub events: (&'a EventCache, u32),
}

pub fn gate_inputs(fe: &FrontEnd) -> (bool, bool) {
    let ground_done = fe.profile.drop_state(crate::game::fe::menu::GROUND_TUTORIAL)
        == ssx_assets::career::profile::DropState::Completed;
    (ground_done, fe.signin.licensed)
}

pub fn execute(fe: &mut FrontEnd, env: &mut FeEnv, r: &Record) -> Executed {
    let (ground_done, pass) = gate_inputs(fe);
    let mut gate = Gate {
        ground_done,
        pass,
        hub_status: fe.hub_status,
        front_end: fe.frame_state == crate::game::fe::frame_state::FrameState::FrontEnd,
        named_flags: &mut fe.profile.named_flags,
        events: (&*env.live_events.0, env.live_events.1),
    };
    let done = match passes(r, &mut gate) {
        Ok(true) => switch(r, &*env.live_events.0),
        Ok(false) => Executed::Refused,
        Err(why) => Executed::Boundary(why),
    };
    let (id, kind) = (r.head.id, r.head.kind);
    if let Executed::Screen { screen, drop } = &done {
        let to = match *screen {
            screens::id::EXPLORE_DROP => Some(DropScreen::Explore),
            screens::id::GLOBAL_DROP => Some(DropScreen::GlobalEvents),
            _ => None,
        };
        if let Some(to) = to {
            fe.note(format!("notification {id}: message 0x8983A20F {{{screen:#x}, {drop:#010x}}}"));
            drop_message(fe, env, to, *drop);
        }
    }
    match &done {
        Executed::Nav(event) => env.nav_events.push((*event).into()),
        Executed::FeedOp => crate::game::signin::feed::start(fe, env),
        Executed::CloseFeed => close_feed(fe, env),
        _ => {}
    }
    fe.note(format!("notification {id} executed (type {kind:#x}): {done:?}"));
    done
}

pub fn passes(r: &Record, g: &mut Gate) -> Result<bool, &'static str> {
    let kind = r.head.kind;
    if kind == KIND_PORT {
        return Ok(true);
    }
    if !g.ground_done && !matches!(kind, 0 | 6 | 7 | 0x12 | 0x14 | 0x15 | 0x18) {
        return Ok(false);
    }
    match (kind, &r.data) {
        (0xA, Data::LiveEvent { event }) => {
            let (cache, now) = g.events;
            let entry = EventId::new(*event).and_then(|e| cache.get(e));
            Ok(live_event_kept(kind, entry.map(|e| e.ends_at), now))
        }
        (9, Data::Joined { event, .. }) => {
            let (cache, now) = g.events;
            Ok(live_event_kept(kind, cache.get(*event).map(|e| e.ends_at), now))
        }
        (9 | 0xA, _) => Err("types 9 / 0xA without the live event's +0x348 (only 0x8245B1C0 / 0x824541E8 make them)"),
        (0xF, Data::GeotagPlaced { .. }) => Ok(true),
        (6 | 7, _) => Ok(g.hub_status < 6),
        (0x18, Data::Hint { flag }) => {
            if !g.front_end {
                g.named_flags.remove(flag);
            }
            Ok(g.front_end)
        }
        (0x18, _) => Err("type 0x18 without the hint's flag +0x348 (only `post_hint` builds the type)"),
        (0xD, _) => Ok(!g.pass),
        _ => Ok(true),
    }
}

pub fn live_event_kept(kind: u32, ends_at: Option<u32>, now: u32) -> bool {
    let Some(ends_at) = ends_at else { return false };
    let left = crate::game::liveevents::clock::remaining_ms(ends_at, now);
    if kind == 9 { left > 20_000 } else { left >= 20_000 }
}

fn entry_read(events: &EventCache, event: u32) -> Option<&crate::game::liveevents::cache::Entry> {
    events.entries.iter().find(|e| e.event.get() == event).or(events.entries.last())
}

fn generated_drop(events: &EventCache, event: u32) -> Executed {
    // PORT(choice): with no entry at all 0x824128A8 returns before its store (`0x824128BC` `beqlr cr6`) and the branch
    // reads the stack word r1+0x60 whatever earlier code left there; the port posts nothing then.
    match entry_read(events, event) {
        Some(e) if e.drop.valid() => Executed::Screen { screen: screens::id::GLOBAL_DROP, drop: e.drop.key() },
        _ => Executed::Nothing,
    }
}

pub fn switch(r: &Record, events: &EventCache) -> Executed {
    match (r.head.kind, &r.data) {
        (2 | 3, Data::Drop { drop, mode: 0 }) => Executed::Screen { screen: screens::id::EXPLORE_DROP, drop: *drop },
        (2 | 3, Data::Drop { drop, mode: 3 }) => generated_drop(events, *drop),
        (2 | 3, _) => Executed::Nothing,
        (4, _) => Executed::FeedOp,
        (6 | 0xC | 0xD, _) => Executed::CloseFeed,
        (8, Data::ExploreRecord { drop, .. }) => Executed::Screen { screen: screens::id::EXPLORE_DROP, drop: *drop },
        (9, Data::Joined { event, .. }) => generated_drop(events, event.get()),
        (0xA, Data::LiveEvent { event }) => generated_drop(events, *event),
        (9 | 0xA, _) => Executed::Nothing,
        (0xF, Data::GeotagPlaced { drop }) => Executed::Screen { screen: screens::id::EXPLORE_DROP, drop: *drop },
        (0x13, _) => Executed::Nav("go_to_activity_feed_friends"),
        (0x15, _) => Executed::Nav("go_to_activity_feed_badges"),
        _ => Executed::Nothing,
    }
}

pub fn close_feed(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.savemgr.listening(Listener::Flow) {
        fe.note("message 0x9B1E5795: the flow's map holds only 0x5989A7BA (its save runs), not taken");
        return;
    }
    fe.note("message 0x9B1E5795 (0x8259BBD8): close_activity_feed");
    env.nav_events.push("close_activity_feed".into());
    if fe.screen == screens::id::EQUIPMENT {
        fe.savemgr.listen(Listener::Flow);
        savemgr::fe_manager_save(fe, env);
    } else {
        to_main_menu(fe, env);
    }
}

pub fn flow_saved(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.note("the flow's save end (0x8259F638)");
    to_main_menu(fe, env);
    fe.savemgr.unlisten(Listener::Flow);
}

fn to_main_menu(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.note("FEGlobeUiTransRequestMessage {2, 0}");
    if fe.ava.hub.on {
        fe.go_to_screen_by(env, screens::id::MAIN_MENU, crate::game::fe::ava::hub::OPEN);
    } else {
        fe.go_to_screen(env, screens::id::MAIN_MENU);
    }
}
