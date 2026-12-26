use super::drops::FeDrops;
use super::screen::{FeRecords, Screen, Selection};
use super::{LiveEvents, Message, Parts};
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::loc::Localization;
use crate::game::ridernet::RiderNet;
use crate::game::values::UiValues;

pub fn makes_results_object(fe: Option<&FrontEnd>) -> bool {
    fe.is_none_or(|f| f.game_mode != 3)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Select(Selection),
    Join,
    Enter,
    Create(super::create::Definition),
    MetaUpdate,
    Post(super::disconnect::FeNotification, bool),
    Queued(super::disconnect::FeNotification),
    ModeSlot { leaving: bool },
    ReadyUpToggle,
    Repost(u32),
    Listener { event: ssx_ridernet_proto::liveevents::EventId, drop: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Post {
    EntryFilled(ssx_ridernet_proto::DropKey),
    EntryChanged(u32),
    Info { event: ssx_ridernet_proto::liveevents::EventId, drop: u32 },
    Node(u32),
    CreateResult(i32),
    JoinResult(i32),
}

pub fn with_screen<R>(
    fe: &mut FrontEnd,
    rn: &mut dyn RiderNet,
    values: &mut UiValues,
    loc: &mut Localization,
    f: impl FnOnce(&mut Screen<'_>) -> R,
) -> R {
    let notifications = rn.notifications().clone();
    let mut inv =
        fe.equipment.inv.take().unwrap_or_else(|| Box::new(crate::game::fe::inventory::Inventory::new(&fe.career)));
    let out = {
        let (career, quick, class) = (&fe.career, &fe.quick_track.made, &fe.ui_drops);
        let records = FeRecords { career, quick, class };
        let mut s = Screen {
            values,
            loc,
            drops: &records,
            career,
            online: rn.online(),
            notifications: &notifications,
            names: &fe.friends.names,
            gear_mask: &mut inv.gear_mask,
            level_limit: &mut inv.level_limit,
        };
        f(&mut s)
    };
    fe.equipment.inv = Some(inv);
    out
}

pub fn with_parts<R>(
    fe: &mut FrontEnd,
    rn: &mut dyn RiderNet,
    values: &mut UiValues,
    loc: &mut Localization,
    f: impl FnOnce(&mut Parts<'_>) -> R,
) -> R {
    let notifications = rn.notifications().clone();
    let me = rn.me().cloned();
    let event_mode = fe.game_mode == 3;
    let mut drops = FeDrops {
        career: &mut fe.career,
        rules: &mut fe.rules,
        counter: &mut fe.quick_track.counter,
        quick: &fe.quick_track.made,
        class: &fe.ui_drops,
    };
    let mut p = Parts {
        online: rn.online(),
        values,
        profile: &mut fe.profile,
        notifications: &notifications,
        me: me.as_ref(),
        now: crate::game::signin::glue::hub_clock(),
        drops: &mut drops,
        loc,
        event_mode,
        friends: &fe.friends,
        wall: &mut fe.feed,
    };
    f(&mut p)
}

impl LiveEvents {
    pub fn listener(
        &mut self,
        s: &mut Screen<'_>,
        event: ssx_ridernet_proto::liveevents::EventId,
        key: u32,
        at: Selection,
    ) {
        if self.in_event_level {
            if self.event() == Some(event) {
                self.show_drop(s, key);
            }
            return;
        }
        match at {
            Selection::Drop(drop) => self.show_drop(s, drop),
            Selection::Range(range) => self.show_range(s, range),
            Selection::Peak(peak) => self.show_peak(s, peak),
            Selection::Other(_) => {}
        }
    }
}

pub fn join_current_event(fe: &mut FrontEnd) {
    fe.note("FEJoinCurrentEventMessage (0x430CBFC1) → 0x82383B60");
    if fe.game_mode == 3 {
        fe.live_calls.push(Call::Join);
    }
}

pub fn calls(
    live: &mut LiveEvents,
    fe: &mut FrontEnd,
    rn: &mut dyn RiderNet,
    values: &mut UiValues,
    loc: &mut Localization,
) {
    for call in std::mem::take(&mut fe.live_calls) {
        match call {
            Call::Select(selection) => {
                fe.note(format!("live events: slot +0x24 (0x82429400) with {selection:?}"));
                with_screen(fe, rn, values, loc, |s| live.select_node(s, selection));
            }
            Call::Join => {
                fe.note("live events: 0x8242B580, the join");
                with_parts(fe, rn, values, loc, |p| live.join(p));
            }
            Call::Enter => {
                let state = live.enter();
                fe.note(format!("live events: slot +0x38 (0x82425898): the request state +0x3F0 {state}"));
                if state == super::enter::request::READY {
                    live.build_roster(&fe.career);
                    fe.note(format!("live events: the roster 0x82425150: {:?}", live.roster_rows));
                }
            }
            Call::Create(definition) => {
                fe.note("live events: 0x5DCDE280 → 0x8242B098, the create");
                with_parts(fe, rn, values, loc, |p| live.create(p, &definition));
            }
            Call::MetaUpdate => {
                let xam = crate::game::signin::status::xam_state(rn.link());
                if with_parts(fe, rn, values, loc, |p| live.meta_update(p, xam)) {
                    super::disconnect::notice_posted(fe);
                }
            }
            Call::Post(n, event_mode) => {
                fe.note(format!("live events: message {:#010x} → its handler (game mode 3: {event_mode})", n.id()));
                live.fe_notification(n, event_mode);
            }
            Call::Repost(drop) => {
                fe.note(format!("live events: 0x824291F0 again with {drop:#010x} (the results' repost)"));
                with_parts(fe, rn, values, loc, |p| live.repost(p, drop));
            }
            Call::Listener { event, drop } => {
                fe.note(format!("live events: 0x82428790 {{{}, {drop:#010x}}} behind a post", u32::from(event)));
                listen(live, fe, rn, values, loc, event, drop);
            }
            Call::Queued(n) => {
                let event_mode = fe.game_mode == 3;
                fe.note(format!(
                    "live events: queued message {:#010x} → map +0x430 (game mode 3: {event_mode})",
                    n.id()
                ));
                live.fe_notification(n, event_mode);
            }
            Call::ModeSlot { leaving } if live.executable.runs_head_to_head() => {
                fe.note(format!("live events: slot {} (3.02's heat quit)", if leaving { "+0x14" } else { "+0x10" }));
                with_parts(fe, rn, values, loc, |p| live.heat_mode_slot(p, leaving));
            }
            Call::ReadyUpToggle if live.executable.runs_head_to_head() => {
                fe.note("live events: message 0x7BB4A1D7 → TU2 0x823F5EA0, the heat's ready-up toggle");
                with_parts(fe, rn, values, loc, |p| live.heat_ready_toggle(p));
            }
            Call::ModeSlot { .. } | Call::ReadyUpToggle => {}
        }
    }
    fe.live_request = live.request_state();
}

pub fn answers(
    live: &mut LiveEvents,
    fe: &mut FrontEnd,
    rn: &mut dyn RiderNet,
    values: &mut UiValues,
    loc: &mut Localization,
) {
    let count = live.messages.len();
    let posted = fe.live_posts.len();
    for i in 0..count {
        let Some(m) = live.messages.get(i) else { break };
        match *m {
            Message::JoinResult(code) => fe.live_posts.push(Post::JoinResult(code)),
            Message::CreateResult(code) => fe.live_posts.push(Post::CreateResult(code)),
            Message::EntryFilled { track, .. } => fe.live_posts.push(Post::EntryFilled(track)),
            Message::EntryChanged { drop, .. } => fe.live_posts.push(Post::EntryChanged(drop)),
            Message::SelectedGlobeNode { event } => {
                let drop = live.cache.entries.iter().rev().find(|e| e.event == event).map_or(0, |e| e.drop.key());
                fe.live_posts.push(Post::Node(drop));
            }
            Message::InfoUpdated { event, drop } if fe.live_posts.len() == posted => {
                listen(live, fe, rn, values, loc, event, drop);
            }
            Message::InfoUpdated { event, drop } => fe.live_posts.push(Post::Info { event, drop }),
            _ => {}
        }
    }
}

fn listen(
    live: &mut LiveEvents,
    fe: &mut FrontEnd,
    rn: &mut dyn RiderNet,
    values: &mut UiValues,
    loc: &mut Localization,
    event: ssx_ridernet_proto::liveevents::EventId,
    drop: u32,
) {
    let at = fe.globe_selection;
    with_screen(fe, rn, values, loc, |s| live.listener(s, event, drop, at));
}

pub fn deliver(fe: &mut FrontEnd, env: &mut FeEnv, post: Post) {
    match post {
        Post::EntryFilled(track) => {
            fe.note(format!(
                "live events: 0x481D9669 {{{:#010x}}} → 0x82407CE8: A_TrackGlobalEventInfoChanged",
                track.0
            ));
            let param = crate::game::fe::ActionParam::number(f64::from(track.0));
            fe.game_actions.push(("A_TrackGlobalEventInfoChanged".into(), param));
        }
        Post::EntryChanged(drop) => {
            fe.note(format!("live events: 0xA053F399 {{{drop:#010x}}} → 0x82407D50: A_TrackGlobalEventInfoChanged"));
            let param = crate::game::fe::ActionParam::number(f64::from(drop));
            fe.game_actions.push(("A_TrackGlobalEventInfoChanged".into(), param));
        }
        Post::Info { event, drop } => fe.live_calls.push(Call::Listener { event, drop }),
        Post::Node(drop) => {
            fe.note(format!("live events: 0xDB93F5D1 {{3, {drop:#010x}}} (0x8242A300) → 0x8238B320"));
            crate::game::fe::globe::custom_list::node_message(fe, env, Selection::Drop(drop));
        }
        Post::CreateResult(code) => create_result(fe, env.values, env.loc, code),
        Post::JoinResult(code) => join_result(fe, code),
    }
}

fn join_result(fe: &mut FrontEnd, code: i32) {
    fe.note(format!("live events: 0xBA9B5B6D {{{code}}} → 0x82407B50: A_LiveEventJoinResult"));
    let param = crate::game::fe::ActionParam::number(f64::from(code));
    fe.game_actions.push(("A_LiveEventJoinResult".into(), param));
}

pub fn create_result_text(code: i32) -> &'static str {
    match code {
        0 => "TXT_GLOBAL_EVENT_CREATE_SUCCESS",
        1 => "TXT_GLOBAL_EVENT_CREATE_FAILURE_MAX_EVENTS_ON_SERVER",
        2 => "TXT_GLOBAL_EVENT_CREATE_FAILURE_MAX_EVENTS_CREATED",
        3 => "TXT_GLOBAL_EVENT_CREATE_FAILURE_MAX_EVENTS_CREATED_ON_DROP",
        _ => "TXT_GLOBAL_EVENT_CREATE_FAILURE_GENERIC",
    }
}

fn create_result(fe: &mut FrontEnd, values: &mut UiValues, loc: &mut Localization, code: i32) {
    let text = loc.text(create_result_text(code));
    values.set_str(crate::game::fe::popup::POPUP_BODY, text);
    fe.note(format!("live events: 0x5D5875E2 {{{code}}} → 0x824079F0: UI 0x99, A_LiveEventCreateResult"));
    let param = crate::game::fe::ActionParam::number(if code == 0 { 1.0 } else { 0.0 });
    fe.game_actions.push(("A_LiveEventCreateResult".into(), param));
}

impl crate::game::GameUi {
    pub fn live_posts(&mut self) {
        let Some(fe) = self.fe.as_mut() else { return };
        for post in std::mem::take(&mut fe.live_posts) {
            self.fe_call(|fe, env| deliver(fe, env, post));
            if let Some(fe) = self.fe.as_mut()
                && !fe.live_calls.is_empty()
            {
                calls(&mut self.live_events, fe, self.ridernet.get(), &mut self.values, &mut self.loc);
            }
        }
    }

    pub fn live_race_start(&mut self) {
        let Some(fe) = self.fe.as_mut().filter(|f| f.game_mode == 3) else { return };
        fe.note("MsgTriggerRaceStart (0x82399DA8): slot +0x0C (0x8241D4B0)");
        let live = &mut self.live_events;
        with_parts(fe, self.ridernet.get(), &mut self.values, &mut self.loc, |p| live.race_start(p));
    }

    pub fn live_level_start(&mut self, spawner: Option<&mut ssx_physics::session::bots::spawner::Spawner>) -> bool {
        let Some(fe) = self.fe.as_mut().filter(|f| f.game_mode == 3) else { return true };
        if !fe.drop_start_done {
            fe.drop_start_done = true;
            fe.note("level start (0x8239A550): slot +0x2C (0x8242F050), the online ride's start");
            let live = &mut self.live_events;
            with_parts(fe, self.ridernet.get(), &mut self.values, &mut self.loc, |p| live.start_ride(p));
        }
        self.live_events.level_start_poll(spawner)
    }

    pub fn live_results(&mut self, ride: super::ride_end::RideEnd, r: &ssx_physics::event::EventResult) {
        let bounds = super::ride_end::XpBounds::of(self.ridernet.get().client_config());
        let drop_type = u32::try_from(self.event_type).unwrap_or(u32::MAX);
        let Some(fe) = self.fe.as_mut().filter(|f| f.game_mode == 3) else { return };
        let from = self.live_events.messages.len();
        let live = &mut self.live_events;
        let failed = r.failed;
        fe.note(if failed {
            "the failed results (0x8E48348C → 0x82396070): vt+0x20 (0x8242EE98)"
        } else {
            "the results (0xD157D318 → 0x82399C80): vt+0x18 (0x8242EB80)"
        });
        let xp = with_parts(fe, self.ridernet.get(), &mut self.values, &mut self.loc, |p| {
            if failed { live.ended(p, r, ride, bounds) } else { live.finished(p, r, drop_type, ride, bounds) }
        });
        if self.live_events.messages[from..].contains(&Message::ShowResultsScreen) {
            self.fe_call(|fe, _| crate::game::fe::hud_provider::results_message(fe, 1));
        }
        if let Some(xp) = xp {
            self.award_rider_xp(xp);
        }
    }

    pub fn live_simulation_begin(&mut self) {
        let Some(fe) = self.fe.as_mut().filter(|f| f.game_mode == 3) else { return };
        if !self.live_events.head_to_head() {
            return;
        }
        fe.note("0x679CD6E4: slot +0x08 (TU2 0x82400398), the heat's set-up");
        let live = &mut self.live_events;
        with_parts(fe, self.ridernet.get(), &mut self.values, &mut self.loc, |p| live.heat_setup(p));
    }

    pub fn head_to_head_event(&self) -> bool {
        self.live_events.executable.runs_head_to_head()
            && self.fe.as_ref().is_some_and(|f| f.game_mode == 3)
            && self.values.bool(super::ui::IS_HEAD_TO_HEAD_EVENT)
    }

    pub fn live_heat_xp(&mut self) {
        for xp in std::mem::take(&mut self.live_events.heat.xp_awards) {
            self.award_rider_xp(xp);
        }
    }

    fn award_rider_xp(&mut self, xp: i32) {
        let Some(fe) = self.fe.as_mut() else { return };
        let levels = crate::game::hud::results::add_rider_xp(fe, &mut self.values, &mut self.loc, xp);
        let mut profile = std::mem::take(&mut fe.profile);
        let grant = crate::game::geocache::grant::Grant {
            fe: &mut *fe,
            profile: &mut profile,
            geocache: &mut self.geocache,
            ridernet: self.ridernet.get(),
            values: &mut self.values,
            loc: &mut self.loc,
        };
        grant.level_up(levels);
        fe.profile = profile;
    }

    pub fn live_level_started(&mut self) {
        if let Some(fe) = self.fe.as_mut()
            && std::mem::take(&mut fe.drop_start_done)
        {
            fe.note("level start (0x8239A550): slot +0x30 (0x82420D18) answered: the level start ends");
        }
    }
}

impl crate::game::GameUi {
    pub fn take_live_ride(&mut self) -> Vec<Message> {
        self.fe.as_mut().map(|fe| std::mem::take(&mut fe.live_ride)).unwrap_or_default()
    }

    pub fn live_leader_ghost_loaded(&mut self) {
        let Some(fe) = self.fe.as_mut() else { return };
        let live = &mut self.live_events;
        with_parts(fe, self.ridernet.get(), &mut self.values, &mut self.loc, |p| live.ping(p));
    }

    pub fn live_awaits_ghost_recording(&self) -> bool {
        self.live_events.awaits_ghost_recording()
    }

    pub fn live_ghost_recording(&mut self, file: Option<Vec<u8>>) {
        let Some(fe) = self.fe.as_mut() else { return };
        let live = &mut self.live_events;
        with_parts(fe, self.ridernet.get(), &mut self.values, &mut self.loc, |p| live.ghost_recording(p, file));
    }
}
