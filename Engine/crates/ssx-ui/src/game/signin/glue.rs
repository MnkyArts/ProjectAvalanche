//! inputs, each a `PORT(choice)` at its site.

use std::collections::VecDeque;

use ssx_assets::career::profile::Profile;
use ssx_ridernet_proto::{DropKey, EntityId, Online};

use super::check::{self, Check};
use super::login::{self, Controller, Ctx, EntitlementJob, Event, Hub};
use super::online::{Received, StateChanged};
use super::{Flags, Inputs, LOGGED_IN, Request, SignInOp};
use crate::game::activity::push::ServerActivity;
use crate::game::activity::sync::SyncOp;
use crate::game::activity::wall::{Reader, Wall};
use crate::game::friends::Friends;
use crate::game::liveevents::cache::EventCache;
use crate::game::notifications::Notifications;
use crate::game::records::board::Boards;
use crate::game::records::fetch::BoardFetch;
use crate::game::records::rows::board_entities;
use crate::game::ridernet::Link;
use crate::game::values::UiValues;

const TRANSITION_STATE: u16 = 0x2E;
const EA_SERVER_NOT_AVAILABLE: u16 = 0x230;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeadToHeadByte(pub u8);

impl HeadToHeadByte {
    pub const ONLINE_FILL: u8 = 0xCD;

    pub fn answer(&mut self, h2h_enabled: Option<bool>) {
        if let Some(enabled) = h2h_enabled {
            self.0 = u8::from(enabled);
        }
    }
}

impl Default for HeadToHeadByte {
    fn default() -> Self {
        HeadToHeadByte(Self::ONLINE_FILL)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Creator {
    Boot,
    StartSignIn,
    Results,
    Repost,
    Feed,
}

impl Creator {
    fn keeps_each_end(self) -> bool {
        self == Creator::Feed
    }
}

pub struct Parts<'a> {
    pub online: &'a mut dyn Online,
    pub link: Link,
    pub pass: bool,
    pub head_to_head: bool,
    pub h2h_enabled: Option<bool>,
    pub locale: u32,
    pub friends: &'a mut Friends,
    pub boards: &'a mut Boards,
    pub wall: &'a mut Wall,
    pub events: &'a mut EventCache,
    pub notifications: &'a Notifications,
    pub server_activity: &'a mut Option<ServerActivity>,
    pub explore_drops: &'a [DropKey],
    pub own: Option<EntityId>,
    pub account: crate::game::ridernet::Account,
    pub port_popup: bool,
    pub profile: &'a mut Profile,
    pub known_drop: &'a dyn Fn(DropKey) -> bool,
    pub timed_drop: &'a dyn Fn(DropKey) -> bool,
    pub values: &'a mut UiValues,
    pub store: crate::game::activity::equipment::Store<'a>,
}

enum Wait {
    None,
    Check(Check),
    Login(Controller),
    ShortLogin(EntitlementJob),
    Lists,
    Boards(BoardFetch),
    Sync(Box<SyncOp>),
}

struct Running {
    creator: Creator,
    op: SignInOp,
    wait: Wait,
}

#[derive(Default)]
pub struct SignIn {
    checks: u32,
    pub hub: Hub,
    posted: VecDeque<(StateChanged, Received)>,
    ops: Vec<Running>,
    boards_running: Option<BoardFetch>,
    boot_check: Option<Check>,
    boot_check_end: Option<u32>,
    ended: VecDeque<(Creator, End)>,
    connect: bool,
    drop_db: bool,
    store: Vec<check::Store>,
    session: Option<bool>,
    pub licensed: bool,
    pub h2h_byte: HeadToHeadByte,
    h2h_copy: Option<u8>,
    busy: Option<bool>,
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    pub result: u32,
    pub text: Option<&'static str>,
}

impl std::fmt::Debug for SignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignIn")
            .field("checks", &self.checks)
            .field("hub", &self.hub.state())
            .field("state", &self.hub.manager.state())
            .field("ops", &self.ops.iter().map(|r| (r.creator, r.op.state, r.op.result)).collect::<Vec<_>>())
            .field("ended", &self.ended)
            .finish_non_exhaustive()
    }
}

impl SignIn {
    pub fn reset_checks(&mut self) {
        self.checks = 0;
    }

    pub fn start_boot_check(&mut self, user: u32, live: bool) {
        self.checks = self.checks.saturating_add(1);
        let flags = check::Flags { user, skip_dime: false, config: !live, apply_tuning: true };
        self.boot_check = Some(Check::new(flags, self.checks == 1));
        self.notes.push(format!("the sign-in job's check (0x824AECB0, first since the reset: {})", self.checks == 1));
    }

    pub fn take_boot_check(&mut self) -> Option<u32> {
        self.boot_check_end.take()
    }

    pub fn start(&mut self, creator: Creator, flags: Flags, values: &mut UiValues) {
        values.set_int(TRANSITION_STATE, 1);
        self.busy = Some(true);
        if !creator.keeps_each_end() {
            self.ended.retain(|(c, _)| *c != creator);
        }
        self.notes.push(format!("the online sign-in op 0x824B21B0 made by {creator:?}: {flags:?}"));
        self.hub.component.slot_b0(false);
        self.ops.push(Running { creator, op: SignInOp::new(flags), wait: Wait::None });
    }

    pub fn start_sign_in_message(&mut self, values: &mut UiValues) {
        values.set_int(TRANSITION_STATE, 1);
        self.reset_checks();
        let user = values.int(crate::game::fe::pads::USER_CONTROLLER_ID) as u32;
        self.start(Creator::StartSignIn, Flags::start_sign_in(user), values);
    }

    pub fn start_results(&mut self, user: u32, new_friends: i32, repost: bool, values: &mut UiValues) {
        self.reset_checks();
        let creator = if repost { Creator::Repost } else { Creator::Results };
        self.start(creator, Flags::results(user, new_friends > 0, !repost), values);
    }

    pub fn start_feed(&mut self, values: &mut UiValues) {
        self.reset_checks();
        let user = values.int(crate::game::fe::pads::USER_CONTROLLER_ID) as u32;
        self.start(Creator::Feed, Flags::feed(user), values);
    }

    pub fn take_end(&mut self, creator: Creator) -> Option<End> {
        let at = self.ended.iter().position(|(c, _)| *c == creator)?;
        self.ended.remove(at).map(|(_, end)| end)
    }

    pub fn take_connect(&mut self) -> bool {
        std::mem::take(&mut self.connect)
    }

    pub fn take_drop_db(&mut self) -> bool {
        std::mem::take(&mut self.drop_db)
    }

    pub fn take_store(&mut self) -> Vec<check::Store> {
        std::mem::take(&mut self.store)
    }

    pub fn session_changed(&mut self, link: Link) -> bool {
        let held = live_bit(link);
        self.session.replace(held).is_some_and(|before| before != held)
    }

    pub fn running(&self) -> bool {
        !self.ops.is_empty()
    }

    pub fn state(&self) -> Option<u32> {
        self.ops.first().map(|r| r.op.state)
    }

    pub fn logged_in(&self) -> bool {
        self.hub.manager.state() == LOGGED_IN
    }

    pub fn status(&self) -> i32 {
        self.hub.manager.state()
    }

    pub fn post(&mut self) -> Vec<(StateChanged, Received)> {
        self.post_ring();
        self.posted.drain(..).collect()
    }

    fn post_ring(&mut self) {
        for posted in self.hub.manager.post() {
            if self.posted.len() == super::online::RING_SLOTS - 1 {
                self.posted.pop_front();
            }
            self.posted.push_back(posted);
        }
    }

    fn inputs(&self, p: &Parts<'_>) -> Inputs {
        // PORT(choice): the op's Xbox Live queries read the port's RiderNet: `FUN_824ACB28` is `status::xam_state` (2
        // while the port holds a RiderNet session); `FUN_824ACBD8` (bit 0, Live-enabled, of XamUserGetSigninInfo
        // 0x8287D1D8's flags) is set while the port holds a RiderNet session, connected or not. The store manager's
        // byte +0x2DC is clear: its only writer, 0x82563808, runs from the notification handler 0x8252B6B8 on
        // notification 0xD1C02001, which the PC never receives.
        Inputs {
            xam: super::status::xam_state(p.link),
            live: live_bit(p.link),
            status: self.status(),
            events_answered: p.events.answered,
            store_flag: false,
            pass: self.licensed || p.pass,
        }
    }
}

fn step_check(
    check: &mut Check,
    p: &mut Parts<'_>,
    hub: &mut Hub,
    connect: &mut bool,
    drop_db: &mut bool,
    store: &mut Vec<check::Store>,
    notes: &mut Vec<String>,
) -> Option<u32> {
    match check.step(hub.manager.state()) {
        Some(check::Request::Config { byte }) => {
            let (job, cursor, start) = login::start_connect(hub);
            *connect |= start != login::Start::Wait;
            check.job = Some((job, cursor));
            notes.push(format!(
                "the check's connect job (0x824AE878, byte {byte}): {start:?} at hub state {}",
                hub.state()
            ));
        }
        // PORT(choice): the catalogue load (0x824AEA48 → 0x8249BE40) runs whole within this step: the loader's read of
        // `dimecfg.xml`, DIME's pass and its store events reach the store's handler 0x8249DC30 before the check's next
        // step (the caller applies [`check::Store::Load`] after this frame's steps), and the loader's completion
        // 0x824AE800 takes the state on at once; so the first 0xDEA15001 of a session always finds store+0x50 clear
        // (the DLC task's callback sets it two steps later) and posts only 0xEAE4E621. The drop database is rebuilt
        // after the sign-in all the same: by the check's own state 8 (0x823F4470) and by the meta update's +0x1FD8
        // post (X26, `fe::flow::rebuild_post`). The PC port is single-threaded. The console ran the pass on the DIME
        // thread (the pump 0x82906C68 at 0x829128B8, one machine message per pump and a 50 ms sleep after each) and
        // handed its events over the EAStore listener's queue, one per store pump (0x831366F8 at 0x8249DE78, in the
        // meta update at 0x823994E4), while the loader and the check went on in the meta update's queue tick
        // (0x8241B960 at 0x823994C4): both orders occur there, and a first 0xDEA15001 after the DLC task's answer also
        // queues the DLC task (0x8249C000) and rebuilds the drop database (0xE8A4902F).
        Some(check::Request::Dime) => {
            store.push(check::Store::Load);
            check.on_answer();
        }
        // PORT(choice): the tuning download (0x824AE998) fetches a file from EA's servers, which the port does not run;
        // its callback 0x824AE7F0 takes the state on whatever the answer, so the check goes on at once.
        Some(check::Request::Tuning) => check.on_answer(),
        Some(check::Request::DimeSkipped) => {
            store.push(check::Store::LoadDue);
            notes.push("the check skips DIME (+0x14): store +0x52 set".into());
        }
        Some(check::Request::Dlc) => {
            check.on_dlc(crate::game::economy::dlc_task());
            store.push(check::Store::DlcArmed);
        }
        Some(check::Request::DropDb) => {
            *drop_db = true;
            notes.push("the check's drop database step (+0x68, 0x823F4470)".into());
        }
        Some(check::Request::End { result }) => return Some(result),
        None => {}
    }
    if check.state == 1
        && let Some((job, cursor)) = check.job.as_mut()
    {
        for t in hub.notifies(cursor) {
            job.notify(t);
        }
        job.poll(p.link);
        if let Some(reason) = job.end() {
            check.job = None;
            check.on_config(reason);
            notes.push(format!("the check's connect job ended: {reason}"));
        }
    }
    None
}

impl SignIn {
    pub fn frame(&mut self, p: &mut Parts<'_>) {
        if p.head_to_head {
            self.h2h_byte.answer(p.h2h_enabled);
        }
        self.post_ring();
        let events = self.hub.component.take_published();
        self.hub.component.poll_logouts(p.online);
        self.hub.pump(p.link);
        if p.link == Link::SignedOut && p.wall.in_flight() {
            p.wall.cancel(p.online);
        }
        if let Some(check) = self.boot_check.as_mut()
            && let Some(result) = step_check(
                check,
                p,
                &mut self.hub,
                &mut self.connect,
                &mut self.drop_db,
                &mut self.store,
                &mut self.notes,
            )
        {
            self.notes.push(format!("the sign-in job's check ended: {result} (0x824ACDD8: the job's state on)"));
            self.boot_check = None;
            self.boot_check_end = Some(result);
        }
        if let Some(fetch) = self.boards_running.as_mut()
            && fetch.update(p.online, p.boards).is_some()
        {
            self.boards_running = None;
        }
        let mut ops = std::mem::take(&mut self.ops);
        for run in &mut ops {
            let requests = self.poll(run, p, &events);
            self.perform(run, requests, p);
            if run.op.done {
                p.values.set_int(TRANSITION_STATE, 3);
                self.busy = Some(false);
                if p.head_to_head {
                    self.h2h_destroyed();
                }
            }
        }
        ops.retain(|r| !r.op.done);
        self.ops = ops;
        p.wall.poll(p.online);
        self.notes.append(&mut self.hub.component.notes);
    }

    fn ctx<'a>(hub: &'a mut Hub, p: &'a mut Parts<'_>) -> Ctx<'a> {
        Ctx {
            online: &mut *p.online,
            hub,
            link: p.link,
            account_known: p.own.is_some(),
            account_not_answered: p.account == crate::game::ridernet::Account::NotAnswered,
            account_suspended: p.account == crate::game::ridernet::Account::Suspended,
            port_popup: p.port_popup,
            privilege: live_bit(p.link),
        }
    }

    fn h2h_destroyed(&mut self) {
        let HeadToHeadByte(byte) = self.h2h_byte;
        self.h2h_copy = Some(byte);
        self.notes.push(format!("TU2 0x82478F88: UI 0x1A8 = {byte:#04x} (OnlineManager+0x66A)"));
    }

    pub fn account_popup_wanted(&self) -> bool {
        self.hub.component.account_popup == super::login::AccountPopup::Wanted
    }

    pub fn take_account_popup(&mut self) -> bool {
        let popup = &mut self.hub.component.account_popup;
        if *popup == super::login::AccountPopup::Wanted {
            *popup = super::login::AccountPopup::Up;
            return true;
        }
        false
    }

    pub fn close_account_popup(&mut self) {
        let popup = &mut self.hub.component.account_popup;
        if *popup == super::login::AccountPopup::Up {
            *popup = super::login::AccountPopup::Closed;
        }
    }

    pub fn take_h2h_copy(&mut self) -> Option<u8> {
        self.h2h_copy.take()
    }

    pub fn take_busy(&mut self) -> Option<bool> {
        self.busy.take()
    }

    fn poll(&mut self, run: &mut Running, p: &mut Parts<'_>, events: &[Event]) -> Vec<Request> {
        let i = self.inputs(p);
        let requests = match &mut run.wait {
            Wait::None => return run.op.update(&i),
            Wait::Check(check) => {
                let (connect, drop_db, store) = (&mut self.connect, &mut self.drop_db, &mut self.store);
                match step_check(check, p, &mut self.hub, connect, drop_db, store, &mut self.notes) {
                    Some(result) => run.op.on_check(result, &i),
                    None => return Vec::new(),
                }
            }
            Wait::Login(controller) => {
                let mut cx = Self::ctx(&mut self.hub, p);
                match controller.update(&mut cx, events) {
                    None => return Vec::new(),
                    // PORT(choice): the controller's login done (its `XboxLogin` and the persona steps are the port's
                    // session and its account's ask, `login::Ctx::login_answer`) ends with status 0 and its word +0x880
                    // at the start value 1 (0x8252CDBC), as the port's login runs none of the controller's handlers
                    // that write 2, 3 or 4 (0x825364B4, 0x825316AC, 0x82531FE8, 0x82535874, 0x82536708).
                    Some(0) => run.op.on_login(0, 1, &i),
                    Some(status) => run.op.on_login(status, 0, &i),
                }
            }
            Wait::ShortLogin(job) => {
                let mut cx = Self::ctx(&mut self.hub, p);
                let (end, asks) = job.update(&mut cx, events);
                self.connect |= asks.connect;
                match end {
                    None => return Vec::new(),
                    Some(result) => run.op.on_short_login(result, &i),
                }
            }
            Wait::Lists if p.friends.sign_in_ended() || p.link == Link::SignedOut => run.op.on_lists(&i),
            Wait::Lists => return Vec::new(),
            Wait::Boards(fetch) => match fetch.update(p.online, p.boards) {
                Some(end) => {
                    self.notes.push(format!("the op's board read ended: {}", end.is_ok()));
                    run.op.on_boards(&i)
                }
                None => return Vec::new(),
            },
            Wait::Sync(sync) => {
                let mut reader = Reader {
                    online: &mut *p.online,
                    own: p.own,
                    drops: p.known_drop,
                    profile: &mut *p.profile,
                    friends: &mut *p.friends,
                    boards: &mut *p.boards,
                    timed: p.timed_drop,
                    events: &mut *p.events,
                    store: crate::game::activity::equipment::Store {
                        inventory: &mut *p.store.inventory,
                        career: p.store.career,
                        now_ms: p.store.now_ms,
                    },
                    now: hub_clock(),
                };
                let end = sync.update(p.wall, &mut reader);
                self.notes.append(&mut sync.notes);
                match end {
                    Some(result) => {
                        self.notes.push(format!("the op's sync ended: {result:#x}"));
                        run.op.on_sync(&i)
                    }
                    None => return Vec::new(),
                }
            }
        };
        run.wait = Wait::None;
        requests
    }
}

impl SignIn {
    fn perform(&mut self, run: &mut Running, requests: Vec<Request>, p: &mut Parts<'_>) {
        let mut queue: VecDeque<Request> = requests.into();
        while let Some(request) = queue.pop_front() {
            let i = self.inputs(p);
            let next = match request {
                // PORT(choice): step 1's save-manager job (service 0xC03070CC, job 0x825077C0) shows Xbox Live's
                // sign-in UI (`XamShowSigninUI(1, 0)` at 0x825072C8 through 0x8287CF58); the port has a session there
                // (the Live bit) and only its connection is missing, which no sign-in UI mends, so the job ends as
                // when the UI does not open: status 1 (+0x2C, 0x825072C8), and 0x824AF2F8 makes the result 2.
                Request::SaveJob => run.op.on_save_job(1, &i),
                Request::Check(flags) => {
                    self.checks = self.checks.saturating_add(1);
                    run.wait = Wait::Check(Check::new(flags, self.checks == 1));
                    Vec::new()
                }
                Request::Login => {
                    run.wait = Wait::Login(Controller::default());
                    Vec::new()
                }
                Request::ShortLogin => {
                    run.wait = Wait::ShortLogin(EntitlementJob::default());
                    Vec::new()
                }
                Request::Entitlements => {
                    self.licensed |= p.pass;
                    self.notes.push(format!("0x824B3428: the online pass byte {}", self.licensed));
                    Vec::new()
                }
                Request::Lists => {
                    p.friends.start_sign_in(p.online);
                    run.wait = Wait::Lists;
                    Vec::new()
                }
                Request::ListsTaken => {
                    self.notes.push("the cache's names rebuilt, the own name, the new-friend count cleared".into());
                    Vec::new()
                }
                Request::Boards { wait } => {
                    let entities = board_entities(&p.friends.lists, p.own);
                    match BoardFetch::start(p.online, p.explore_drops, &entities) {
                        Ok(fetch) if wait => {
                            run.wait = Wait::Boards(fetch);
                            Vec::new()
                        }
                        Ok(fetch) => {
                            if let Some(old) = self.boards_running.replace(fetch) {
                                old.cancel(p.online);
                            }
                            Vec::new()
                        }
                        Err(_) if wait => run.op.on_boards(&i),
                        Err(_) => Vec::new(),
                    }
                }
                Request::Events => {
                    p.events.presentations.ask(p.online, crate::game::liveevents::cache::presentation::DEFAULT);
                    p.events.want(p.explore_drops.iter().copied());
                    self.notes.push(format!("0x82414A48: {} drops want a public event", p.explore_drops.len()));
                    Vec::new()
                }
                Request::Sync => {
                    run.wait = Wait::Sync(Box::new(SyncOp::start(p.wall)));
                    if p.head_to_head {
                        p.wall.request_game_updates(p.online, p.locale);
                    }
                    Vec::new()
                }
                Request::End { result } => {
                    if p.server_activity.is_none() {
                        *p.server_activity = Some(ServerActivity::subscribe(p.notifications));
                        self.notes.push("0x82460850(+0x2C, 1): the feed manager's functor installed".into());
                    }
                    self.notes.push(format!("the online sign-in op ended ({:?}): result {result}", run.creator));
                    let text = (result != 0 && run.creator != Creator::Feed)
                        .then(|| super::failure_text(result, i.xam, p.values.bool(EA_SERVER_NOT_AVAILABLE)));
                    if !run.creator.keeps_each_end() {
                        self.ended.retain(|(c, _)| *c != run.creator);
                    }
                    self.ended.push_back((run.creator, End { result, text }));
                    Vec::new()
                }
                Request::StoreMessage | Request::PassMessage => {
                    self.notes.push(format!("the online sign-in op asked for {request:?}"));
                    Vec::new()
                }
            };
            queue.extend(next);
        }
    }
}

pub fn game_frame(
    live: &mut crate::game::liveevents::LiveEvents,
    fe: Option<&mut crate::game::fe::FrontEnd>,
    ridernet: &mut dyn crate::game::ridernet::RiderNet,
    values: &mut UiValues,
    loc: &mut crate::game::loc::Localization,
    dt: f32,
) {
    let Some(fe) = fe else { return };
    let frame = live_frame(live, fe, ridernet, values, loc, dt);
    let changed = live.messages.iter().filter(|m| **m == crate::game::liveevents::Message::DataChanged).count();
    if changed > 0 {
        let text = loc.text("TXT_MAINMENU_SPONSOREDEVENT");
        for _ in 0..changed {
            fe.feed.sponsored.data_changed(&live.cache, &text);
        }
    }
    online_frame(live, fe, ridernet, values, loc, frame);
}

pub struct Frame {
    log: Vec<String>,
    explore_drops: Vec<DropKey>,
    link: Link,
    account: crate::game::ridernet::Account,
    pass: bool,
    h2h_enabled: Option<bool>,
    me: Option<ssx_ridernet_proto::session::SessionUser>,
    notifications: Notifications,
}

pub fn live_frame(
    live: &mut crate::game::liveevents::LiveEvents,
    fe: &mut crate::game::fe::FrontEnd,
    ridernet: &mut dyn crate::game::ridernet::RiderNet,
    values: &mut UiValues,
    loc: &mut crate::game::loc::Localization,
    dt: f32,
) -> Frame {
    let mut log = Vec::new();
    let mut explore_drops: Vec<DropKey> = fe
        .career
        .events
        .iter()
        .filter(|e| e.drop_type == ssx_assets::career::DropType::Explore && e.drop != 0)
        .map(|e| DropKey(e.key))
        .collect();
    explore_drops.sort();
    explore_drops.dedup();
    let link = ridernet.link();
    let account = ridernet.account();
    let pass = crate::game::activity::online_pass(ridernet.client_config());
    let h2h_enabled = ridernet.client_config().and_then(|c| c.h2h_enabled);
    live.bigworld_enabled = ridernet.client_config().and_then(|c| c.bigworld_enabled).unwrap_or(false);
    live.bigworld.gear = fe.launch.as_ref().map_or(0, |l| crate::game::liveevents::bigworld::gear_bits(&l.setup));
    let told = std::mem::take(&mut fe.friends.told);
    live.bigworld.frame(ridernet, &fe.friends, &told, dt);
    log.append(&mut live.bigworld.notes);
    let me = ridernet.me().cloned();
    let notifications = ridernet.notifications().clone();
    let level_messages = std::mem::take(&mut fe.level_messages);
    {
        let mut parts = crate::game::liveevents::Parts {
            online: ridernet.online(),
            values: &mut *values,
            profile: &mut fe.profile,
            notifications: &notifications,
            me: me.as_ref(),
            now: hub_clock(),
            drops: &mut crate::game::liveevents::drops::FeDrops {
                career: &mut fe.career,
                rules: &mut fe.rules,
                counter: &mut fe.quick_track.counter,
                quick: &fe.quick_track.made,
                class: &fe.ui_drops,
            },
            loc: &mut *loc,
            event_mode: fe.game_mode == 3,
            friends: &fe.friends,
            wall: &mut fe.feed,
        };
        for state in level_messages {
            live.gameplay_state(&mut parts, state);
        }
        live.frame(&mut parts, dt);
    }
    fe.locker.retain_mut(|group| {
        group.update(ridernet.online());
        group.failed().is_none()
    });
    fe.record_posts.retain_mut(|post| {
        post.update(ridernet.online());
        let Some(end) = post.end() else { return true };
        log.push(format!("0x824534E8: the record's wall post ended: {end:?}"));
        false
    });
    if let Some(run) = fe.results_run.as_mut()
        && let Some(outcome) = run.update(ridernet.online(), &notifications, live_bit(link), fe.signin.status(), dt)
    {
        log.append(&mut run.notes);
        let (_, status, result) = run.ended.unwrap_or_default();
        fe.locker.extend(run.locker.take());
        if let Some(result) = result {
            let parts = crate::game::records::posts::Parts {
                online: ridernet.online(),
                me: me.as_ref().map(|u| u.id),
                now: hub_clock(),
                feed: &mut fe.feed,
                boards: &mut fe.boards,
                profile: &mut fe.profile,
                friends: &fe.friends,
            };
            if let Some(post) = crate::game::records::posts::on_result(result, &run.report, &run.passed, parts) {
                log.push(format!("0x8251AA48: the record posted ({} passed row(s))", run.passed.len()));
                fe.record_posts.push(post);
            }
        }
        log.push(format!(
            "the results object ended: outcome {outcome}, the task's status {status}, the report's result {result:?}"
        ));
        let mode = run.mode;
        fe.results_run = None;
        let once = fe.hub_logged_in_once;
        log.push(crate::game::fe::flow::upload_ended(values, outcome, live_bit(link), once));
        crate::game::records::restart::results_ended(fe, mode, outcome);
    } else if let Some(run) = fe.results_run.as_mut() {
        log.append(&mut run.notes);
    }
    let state = fe.signin.status();
    crate::game::records::restart::frame(fe, ridernet.online(), state, &mut log);
    crate::game::liveevents::front::answers(live, fe, ridernet, values, loc);
    Frame { log, explore_drops, link, account, pass, h2h_enabled, me, notifications }
}

pub fn online_frame(
    live: &mut crate::game::liveevents::LiveEvents,
    fe: &mut crate::game::fe::FrontEnd,
    ridernet: &mut dyn crate::game::ridernet::RiderNet,
    values: &mut UiValues,
    loc: &mut crate::game::loc::Localization,
    frame: Frame,
) {
    let Frame { mut log, explore_drops, link, account, pass, h2h_enabled, me, notifications } = frame;
    fe.live_request = live.request_state();
    let mut brackets = Vec::new();
    for message in live.messages.drain(..) {
        if matches!(message, crate::game::liveevents::Message::Save) {
            fe.live_event_saves = fe.live_event_saves.saturating_add(1);
        }
        if crate::game::drop_db::live_message(fe, &live.cache, &message) {
            log.push("0x7DEE556B → 0x824F16F8: the drop database rebuilt (0x824A0C98), 0x82578260".into());
        }
        if let crate::game::liveevents::Message::BracketFell { event, to, .. } = message {
            brackets.push((event.get(), to));
        }
        log.push(format!("live events: {message:?}"));
        if message.reaches_ride() {
            fe.live_ride.push(message);
        }
    }
    log.append(&mut live.notes);
    let posted = fe.signin.post();
    deliver(live, fe, ridernet, values, loc, link, posted);
    let career = &fe.career;
    let known_drop = |d: DropKey| career.event(d.0).is_some_and(|e| e.drop != 0);
    let timed_drop = |d: DropKey| career.event(d.0).is_some_and(|e| matches!(e.event_type, 5..=7));
    let port_popup = fe.ava.hub.on;
    let mut parts = Parts {
        online: ridernet.online(),
        link,
        pass,
        head_to_head: live.executable.runs_head_to_head(),
        h2h_enabled,
        locale: crate::game::locale::online_locale(loc.language),
        friends: &mut fe.friends,
        boards: &mut fe.boards,
        wall: &mut fe.feed,
        events: &mut live.cache,
        notifications: &notifications,
        server_activity: &mut fe.server_activity,
        explore_drops: &explore_drops,
        own: me.as_ref().map(|u| u.id),
        account,
        port_popup,
        profile: &mut fe.profile,
        known_drop: &known_drop,
        timed_drop: &timed_drop,
        values: &mut *values,
        store: crate::game::activity::equipment::Store {
            inventory: &mut fe.equipment.inv,
            career,
            now_ms: (fe.time * 1000.0) as i64,
        },
    };
    fe.signin.frame(&mut parts);
    if let Some(byte) = fe.signin.take_h2h_copy() {
        values.set_int(crate::game::liveevents::ui::IS_HEAD_TO_HEAD_ENABLED, i32::from(byte));
    }
    if let Some(on) = fe.signin.take_busy() {
        fe.busy.set_signing_in(values, loc, on);
    }
    if fe.signin.take_connect() {
        ridernet.connect();
    }
    if fe.signin.take_drop_db() {
        crate::game::drop_db::check_rebuild(fe, &live.cache);
    }
    let changed = fe.signin.session_changed(link);
    if changed {
        // PORT(choice): the port's session starting or ending (a sign-in from the game, the launcher's sign-out, another
        // account) runs 0x82393A18 for UI 0x229's user, as the user's Xbox Live sign-in information changed; on the
        // console a profile's sign-out was the system's, which restarted the game.
        super::status::refresh_user(fe, values, link);
    }
    let mut store = crate::game::economy::Cx::of(values, &*ridernet, loc);
    crate::game::economy::session(fe, &live.cache, &mut store, link, changed);
    for write in fe.signin.take_store() {
        match write {
            check::Store::Load => crate::game::economy::load(fe, &live.cache, &mut store, live_bit(link)),
            check::Store::LoadDue => fe.economy.load_due = true,
            check::Store::DlcArmed => {
                fe.economy.dlc_armed = true;
                fe.note("the check's DLC callback 0x824AE7D0: store +0x50 set (0x824AE7DC)");
            }
        }
    }
    for (event, bracket) in brackets {
        crate::game::fe::notify::post_bracket(fe, loc, event, bracket);
    }
    log.append(&mut fe.signin.notes);
    log.append(&mut fe.feed.notes);
    for note in log {
        fe.note(note);
    }
}

fn deliver(
    live: &mut crate::game::liveevents::LiveEvents,
    fe: &mut crate::game::fe::FrontEnd,
    ridernet: &mut dyn crate::game::ridernet::RiderNet,
    values: &mut UiValues,
    loc: &mut crate::game::loc::Localization,
    link: Link,
    posted: Vec<(StateChanged, Received)>,
) {
    for (message, received) in posted {
        fe.note(format!("StateChangedMsg@Online {message:?}"));
        let (status, previous) = (message.new, message.previous);
        fe.hub_status = status;
        let change = super::status::Change { status, previous, link, values: &mut *values, loc: &mut *loc };
        super::status::state_changed(fe, live, change);
        fe.feed.state_changed(status);
        fe.economy.state_changed(status);
        if received.reset_config {
            ridernet.reset_client_config();
        }
        if received.crossed_2 {
            fe.note("0x8289BED0: the state crossed 2 (0x8289A1B0: no content requests in the port)");
        }
    }
}

pub fn live_bit(link: Link) -> bool {
    link != Link::SignedOut
}

// PORT(choice): the hub's clock is the PC's clock in UNIX seconds (saturated to the word), the base the port's
// service writes its times in (an event's `ENDT`, a post's `TIME`); the console's hub kept Blaze's server time.
pub fn hub_clock() -> u32 {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    u32::try_from(secs).unwrap_or(u32::MAX)
}
