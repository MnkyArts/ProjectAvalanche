use std::collections::VecDeque;

use super::menus::saveload;
use super::{FeEnv, FrontEnd};
use crate::game::activity::while_out::{Ctx, Mode, Step, WhileOutJob};
use crate::game::values::UiValues;

pub const POPUP_DISABLE_INPUT: u16 = 0x1C0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Profile,
    Ghosts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveEnd {
    FeManager,
    SignIn,
    Results,
    WelcomeExit,
    Ghosts,
    LeadGhosts,
    LiveEvent,
}

impl SaveEnd {
    pub fn why(self) -> &'static str {
        match self {
            SaveEnd::FeManager => "the front end's save",
            SaveEnd::SignIn => "the sign-in's",
            SaveEnd::Results => "results",
            SaveEnd::WelcomeExit => "the welcome hub's exit",
            SaveEnd::Ghosts => "the ghosts group's save",
            SaveEnd::LeadGhosts => "the sign-in's new ghosts group",
            SaveEnd::LiveEvent => "the live event's",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listener {
    Pause,
    Equipment,
    Music,
    Settings,
    Friends,
    Flow,
}

impl Listener {
    const COUNT: usize = 6;

    fn index(self) -> usize {
        self as usize
    }

    pub fn owner(self) -> &'static str {
        match self {
            Listener::Pause => "the pause menu's",
            Listener::Equipment => "the equipment screen's",
            Listener::Music => "the music menu's",
            Listener::Settings => "the settings'",
            Listener::Friends => "the friends screen's",
            Listener::Flow => "the flow manager's",
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Listeners {
    nodes: Vec<Listener>,
    owned: [bool; Listener::COUNT],
}

#[derive(Clone, Debug)]
enum Kind {
    Profile(Box<WhileOutJob>),
    Ghosts,
    Task { of: Option<u32>, group: Group },
    SignIn { device: i32, onln: bool },
}

#[derive(Clone, Debug)]
struct Job {
    id: u32,
    kind: Kind,
    end: SaveEnd,
    state: u8,
    failed: bool,
}

#[cfg(test)]
impl Job {
    fn state(&self) -> u32 {
        match &self.kind {
            Kind::Profile(job) => job.state(),
            _ => u32::from(self.state),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveState {
    Write,
    Poll,
    Written,
    Failed,
    Answer,
    NoSaving,
    Cancel,
}

#[derive(Clone, Debug)]
struct SaveFlow {
    group: Group,
    state: SaveState,
}

#[derive(Clone, Debug)]
struct Progress {
    group: Option<Group>,
    state: u8,
    skipped: bool,
    save: Option<SaveFlow>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Device {
    #[default]
    Idle,
    Asked(Group),
    Writing(Group),
    Written(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Icon(bool),
    Dialog(Group),
    End(SaveEnd, Option<crate::game::activity::while_out::JobResult>),
    Lead(bool),
    OnlineSignInFailed,
    OnlineCheck(i32),
    OnlineSignIn(i32, bool),
    SignedIn(i32),
}

#[derive(Clone, Debug, Default)]
pub struct SaveManager {
    jobs: Vec<Job>,
    next_id: u32,
    notes: Vec<String>,
    queue: VecDeque<Group>,
    flow: Option<Progress>,
    lead: Option<SaveFlow>,
    device: Device,
    pub no_saving: bool,
    answer: Option<i32>,
    listeners: Listeners,
    nav_idle: bool,
    pub online: OnlineInputs,
    events: Vec<Event>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnlineInputs {
    pub session: bool,
    pub onln: bool,
    pub check_ended: bool,
}

impl SaveManager {
    pub fn request(
        &mut self,
        end: SaveEnd,
        values: &UiValues,
        counters: &crate::game::activity::Counters,
        pass: bool,
        executable: ssx_physics::executable::Executable,
    ) {
        let mode = match end {
            SaveEnd::Ghosts => return self.request_ghosts(false),
            SaveEnd::LeadGhosts => return self.request_ghosts(true),
            SaveEnd::SignIn => Mode::Read,
            SaveEnd::FeManager | SaveEnd::Results | SaveEnd::WelcomeExit | SaveEnd::LiveEvent => Mode::Write,
        };
        self.push(Kind::Profile(Box::new(WhileOutJob::new(mode, values, counters, pass, executable))), end);
    }

    pub fn request_ghosts(&mut self, lead: bool) {
        if lead {
            self.push(Kind::Task { of: None, group: Group::Ghosts }, SaveEnd::LeadGhosts);
        } else {
            self.push(Kind::Ghosts, SaveEnd::Ghosts);
        }
    }

    pub fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn push(&mut self, kind: Kind, end: SaveEnd) {
        self.next_id = self.next_id.wrapping_add(1);
        self.jobs.push(Job { id: self.next_id, kind, end, state: 0, failed: false });
    }

    pub fn listen(&mut self, listener: Listener) {
        self.listeners.owned[listener.index()] = true;
        self.listeners.nodes.insert(0, listener);
    }

    pub fn unlisten(&mut self, listener: Listener) {
        let owned = &mut self.listeners.owned[listener.index()];
        if !std::mem::take(owned) {
            return;
        }
        if let Some(i) = self.listeners.nodes.iter().position(|&n| n == listener) {
            self.listeners.nodes.remove(i);
        }
    }

    pub fn listening(&self, listener: Listener) -> bool {
        self.listeners.owned[listener.index()]
    }

    pub fn destroyed(&mut self, listener: Listener) -> usize {
        self.unlisten(listener);
        let before = self.listeners.nodes.len();
        // PORT(choice): the nodes a listener registered again keeps are dropped with its owner. The console's
        // destructor unregisters once per message (0x8263ACE0 takes one node off and stops), so a second node stays on
        // the list pointing at the freed listener: the next 0x5989A7BA calls it, through the base class's vtable
        // 0x821879A8 (+4: `_purecall` 0x82881300, `_amsg_exit(25)`) while its memory is not reused. The port got
        // there with a second press of the button that asked for the save, delivered in the update the save ends (a
        // player's v0.4.3 log, the pause menu's Restart pressed twice 0.4 s apart): its pad events had delivered the
        // first press and its release in one update, where the console's reader (a snapshot per update, 0x82576E58,
        // skipped under the lock) last read the button down and makes no press at the first read after the lock.
        self.listeners.nodes.retain(|&n| n != listener);
        before - self.listeners.nodes.len()
    }

    fn send(&self) -> Vec<Listener> {
        self.listeners.nodes.clone()
    }

    pub fn take_write(&mut self) -> Option<Group> {
        match self.device {
            Device::Asked(g) => {
                self.device = Device::Writing(g);
                Some(g)
            }
            _ => None,
        }
    }

    pub fn written(&mut self, ok: bool) {
        if matches!(self.device, Device::Writing(_)) {
            self.device = Device::Written(ok);
        }
    }

    pub fn device(&self) -> Device {
        self.device
    }

    pub fn answer(&mut self, index: i32) {
        self.answer = Some(index);
    }

    pub fn busy(&self) -> bool {
        !self.jobs.is_empty() || !self.queue.is_empty() || self.flow.is_some() || self.lead.is_some()
    }

    pub fn asking(&self) -> bool {
        let flow = self.flow.as_ref().and_then(|f| f.save.as_ref());
        flow.into_iter().chain(self.lead.as_ref()).any(|s| s.state == SaveState::Answer)
    }

    pub fn signing_in(&self) -> bool {
        self.jobs.iter().any(|j| matches!(j.kind, Kind::SignIn { .. }))
    }

    pub fn sign_in_lead_done(&mut self, device: i32) {
        self.next_id = self.next_id.wrapping_add(1);
        self.jobs.push(Job {
            id: self.next_id,
            kind: Kind::SignIn { device, onln: false },
            end: SaveEnd::SignIn,
            state: 5,
            failed: false,
        });
    }

    pub fn online_sign_in_ended(&mut self) {
        for j in self.jobs.iter_mut().filter(|j| matches!(j.kind, Kind::SignIn { .. })) {
            j.state += 1;
        }
    }

    pub fn lead_save(&mut self) {
        self.lead = Some(SaveFlow { group: Group::Profile, state: SaveState::Write });
    }

    fn step(&mut self, nav_idle: bool, cx: &mut Ctx) -> Vec<Event> {
        self.nav_idle = nav_idle;
        for j in &mut self.jobs {
            if let Kind::Profile(job) = &mut j.kind {
                job.idle(cx);
                self.notes.append(&mut job.take_notes());
            }
        }
        self.library();
        self.op_processor(cx);
        std::mem::take(&mut self.events)
    }

    fn library(&mut self) {
        if let Some(mut s) = self.lead.take() {
            match s.update(self) {
                Some(ok) => self.events.push(Event::Lead(ok)),
                None => self.lead = Some(s),
            }
            return;
        }
        match self.flow.take() {
            Some(mut f) => match f.update(self) {
                Some(ok) => self.result(ok),
                None => self.flow = Some(f),
            },
            None => {
                if let Some(group) = self.queue.pop_front() {
                    self.flow = Some(Progress { group: Some(group), state: 0, skipped: false, save: None });
                }
            }
        }
    }

    fn result(&mut self, ok: bool) {
        self.events.push(Event::Icon(false));
        for j in self.jobs.iter_mut().filter(|j| matches!(j.kind, Kind::Task { .. }) && j.state == 1) {
            j.state = 2;
            j.failed = !ok;
        }
    }
}

impl SaveManager {
    fn op_processor(&mut self, cx: &mut Ctx) {
        let mut i = 0;
        while i < self.jobs.len() {
            if self.step_job(i, cx) {
                self.jobs.remove(i);
            } else {
                i += 1;
            }
        }
    }

    fn step_job(&mut self, i: usize, cx: &mut Ctx) -> bool {
        let (id, end, state, failed) = {
            let j = &self.jobs[i];
            (j.id, j.end, j.state, j.failed)
        };
        if let Kind::Profile(job) = &mut self.jobs[i].kind {
            let step = job.step(cx);
            self.notes.append(&mut job.take_notes());
            return match step {
                Step::Wait => false,
                Step::Save => {
                    self.push(Kind::Task { of: Some(id), group: Group::Profile }, end);
                    false
                }
                Step::End(result) => {
                    self.events.push(Event::End(end, Some(result)));
                    true
                }
            };
        }
        let set = |m: &mut Self, s: u8| m.jobs[i].state = s;
        match self.jobs[i].kind.clone() {
            Kind::Profile(_) => {}
            Kind::Ghosts => match state {
                0 => {
                    self.push(Kind::Task { of: Some(id), group: Group::Ghosts }, end);
                    set(self, 1);
                }
                2 => {
                    self.events.push(Event::End(end, None));
                    return true;
                }
                _ => {}
            },
            Kind::SignIn { device, onln } => match state {
                5 => set(self, 7),
                7 => {
                    set(self, 8);
                    self.events.push(Event::OnlineCheck(device));
                }
                8 => {
                    if !onln
                        && self.online.onln
                        && let Kind::SignIn { onln, .. } = &mut self.jobs[i].kind
                    {
                        *onln = true;
                    }
                    if self.online.check_ended {
                        set(self, 9);
                    }
                }
                9 if self.online.session => {
                    set(self, 10);
                    self.events.push(Event::OnlineSignIn(device, onln));
                }
                // PORT(choice): without the port's RiderNet session the online states 9 and 10 (the op's Xbox LIVE
                // sign-in and EA's servers: the PC port has neither) and their popup `fe_signin_failed_noretry` are not
                // run. The job waits at 9 until the nav would take that popup's event (`fe_signin_failed`, queued
                // behind the event in progress: here the save library's popup's close, `popPopup` with its view's
                // exit, then `saveload_popup_close`), and the popup's OK (`fe_signin_cancel` → `do_bootlogin_fail`,
                // [`super::flow::sign_in_online`]) runs then. The console offline: state 8 polled 10.7 s, state 10
                // waited 7.6 s for the OK (Xenia, 2026-11-30).
                9 if self.nav_idle => {
                    set(self, 10);
                    self.events.push(Event::OnlineSignInFailed);
                }
                11 => {
                    self.events.push(Event::SignedIn(device));
                    let job = WhileOutJob::new(Mode::Read, cx.values, cx.counters, cx.pass, cx.executable);
                    self.push(Kind::Profile(Box::new(job)), SaveEnd::SignIn);
                    return true;
                }
                _ => {}
            },
            Kind::Task { of, group } => match state {
                0 => {
                    self.queue.push_back(group);
                    set(self, 1);
                }
                2 => {
                    match of {
                        Some(of) => {
                            if let Some(o) = self.jobs.iter_mut().find(|j| j.id == of) {
                                match &mut o.kind {
                                    Kind::Ghosts => o.state = 2,
                                    Kind::Profile(job) => job.saved(!failed),
                                    Kind::Task { .. } | Kind::SignIn { .. } => {}
                                }
                            }
                        }
                        None => self.events.push(Event::End(end, None)),
                    }
                    return true;
                }
                _ => {}
            },
        }
        false
    }
}

impl Progress {
    fn update(&mut self, m: &mut SaveManager) -> Option<bool> {
        match self.state {
            0 => {
                return match self.group {
                    Some(_) => {
                        self.state = 1;
                        None
                    }
                    None => Some(!self.skipped),
                };
            }
            1 => {
                if m.no_saving {
                    self.skipped = true;
                    self.group = None;
                    self.state = 0;
                } else {
                    self.state = 2;
                }
            }
            2 => self.state = 7,
            _ => {
                let group = self.group?;
                let save = match self.save.as_mut() {
                    Some(s) => s,
                    None => {
                        m.events.push(Event::Icon(true));
                        self.save.insert(SaveFlow { group, state: SaveState::Write })
                    }
                };
                match save.update(m)? {
                    true => {
                        self.save = None;
                        self.group = None;
                        self.state = 0;
                    }
                    false => return Some(false),
                }
            }
        }
        None
    }
}

impl SaveFlow {
    // PORT(choice): the port's device is the PC's file system, written whole by the host's save writer: the write is
    // asked at the flow's first update and polled once an update, its end ending the operation (`OperationSave` 3 → 2,
    // then well at the next update). The console's flow first enumerates the user's content (`FlowAutoSave` 0x16 →
    // 0x18: 13 updates on Xenia, 2026-11-30), deletes the file it replaces (state 2, `OperationDelete` 0x821B7A1C) and
    // creates a new content package (`OperationSave` 0, `XContentCreate`; each save a new timestamped name, the old one
    // gone), then writes (1) and polls (3): from the icon's flag to its clear 19 updates for a profile on Xenia.
    fn update(&mut self, m: &mut SaveManager) -> Option<bool> {
        match self.state {
            SaveState::Write => {
                m.device = Device::Asked(self.group);
                self.state = SaveState::Poll;
                self.poll(m);
            }
            SaveState::Poll => self.poll(m),
            SaveState::Written => return Some(true),
            SaveState::Failed => {
                m.answer = None;
                m.events.push(Event::Dialog(self.group));
                self.state = SaveState::Answer;
            }
            SaveState::Answer => match m.answer.take() {
                None => {}
                // PORT(choice): "Retry" writes the file again (state 4) on the PC's one storage. The console goes 8
                // (0x83174A30(9): the icon's 0x10AD2001, `OperationDelete` of the file) → 9 (0x83174E48: the device
                // selection 0x83172DA8) → 0x15 (the delete again) → 4; the port deletes no player's file.
                Some(0) => self.state = SaveState::Write,
                Some(1) => self.state = SaveState::Cancel,
                Some(2) => self.state = SaveState::NoSaving,
                Some(_) => return Some(false),
            },
            SaveState::NoSaving => {
                m.no_saving = true;
                self.state = SaveState::Cancel;
            }
            SaveState::Cancel => return Some(false),
        }
        None
    }

    // PORT(choice): a write the PC's file system refused is the generic result 1 (the console's device codes map 2 → 9
    // or 5, 4 → 6, 5 → 3, 7 → 2, any other → 1; the PC has none of them).
    fn poll(&mut self, m: &mut SaveManager) {
        if let Device::Written(ok) = m.device {
            m.device = Device::Idle;
            self.state = if ok { SaveState::Written } else { SaveState::Failed };
        }
    }
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    let pass = fe.signin.licensed;
    let link = env.ridernet.link();
    // PORT(choice): the platform's online test 0x830492B0('onln') is the port's link connected; the console asked
    // its network layer, which the PC port does not have.
    fe.savemgr.online = OnlineInputs {
        session: link != crate::game::ridernet::Link::SignedOut,
        onln: link == crate::game::ridernet::Link::Connected,
        check_ended: fe.signin.take_boot_check().is_some(),
    };
    if let Some(end) = fe.signin.take_end(crate::game::signin::glue::Creator::Boot) {
        boot_sign_in_ended(fe, env, end);
    }
    let events = {
        let mut cx = Ctx {
            online: env.ridernet.online(),
            values: &mut *env.values,
            counters: &mut fe.counters,
            profile: &mut fe.profile,
            pass,
            executable: fe.executable,
        };
        fe.savemgr.step(env.nav_idle, &mut cx)
    };
    for note in fe.savemgr.take_notes() {
        fe.note(note);
    }
    for e in events {
        match e {
            Event::Icon(on) => fe.busy.set_saving(env, on),
            Event::Dialog(group) => {
                fe.note(format!("save library: {group:?}'s write failed: dialog 0x29"));
                let d = saveload::save_failed(env.loc, group);
                saveload::show(fe, env, d);
            }
            Event::End(end, result) => ended(fe, env, end, result),
            Event::Lead(ok) => saveload::lead_saved(fe, env, ok),
            Event::OnlineSignInFailed => super::flow::sign_in_online(fe, env),
            Event::OnlineCheck(device) => {
                let live = crate::game::signin::glue::live_bit(env.ridernet.link());
                fe.signin.start_boot_check(device as u32, live);
            }
            Event::OnlineSignIn(device, onln) => {
                let flags = crate::game::signin::Flags::boot(device as u32, onln);
                fe.signin.start(crate::game::signin::glue::Creator::Boot, flags, env.values);
            }
            Event::SignedIn(device) => super::flow::profile_job_done(fe, env, device),
        }
    }
}

fn boot_sign_in_ended(fe: &mut FrontEnd, env: &mut FeEnv, end: crate::game::signin::glue::End) {
    let result = end.result;
    if let Some(key) = end.text {
        let text = env.loc.text(key).to_string();
        env.values.set_str(super::popup::POPUP_BODY, text);
    }
    crate::game::signin::status::refresh_user(fe, env.values, env.ridernet.link());
    if result == 0 {
        fe.note("the online sign-in ended (0x824ADB28: result 0): message 0x7A2E5D3A {0}, the sign-in job's state 11");
        fe.savemgr.online_sign_in_ended();
        return;
    }
    fe.note(format!("the online sign-in ended (0x824ADB28: result {result}): message 0x7A2E5D3A {{1}}"));
    super::flow::sign_in_online(fe, env);
}

pub fn fe_manager_save(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.input_lock += 1;
    env.values.set_bool(POPUP_DISABLE_INPUT, true);
    request(fe, env, SaveEnd::FeManager);
    fe.note("FE manager save (+0xC4 0x82405FB0): input locked, 0x1C0 on, 0x82457FE8 {user, 1}");
}

pub fn request(fe: &mut FrontEnd, env: &mut FeEnv, end: SaveEnd) {
    let pass = fe.signin.licensed;
    fe.savemgr.request(end, env.values, &fe.counters, pass, fe.executable);
}

fn ended(
    fe: &mut FrontEnd,
    env: &mut FeEnv,
    end: SaveEnd,
    result: Option<crate::game::activity::while_out::JobResult>,
) {
    match end {
        SaveEnd::FeManager => {
            fe.input_lock -= 1;
            env.values.set_bool(POPUP_DISABLE_INPUT, false);
            let to = fe.savemgr.send();
            fe.note(format!(
                "FE manager save ended (0x82405F50): input unlocked, 0x1C0 off, message 0x5989A7BA to {} listener(s)",
                to.len()
            ));
            for l in to {
                match l {
                    Listener::Pause => super::pause::save_ended(fe, env),
                    Listener::Equipment => super::equipment::save_ended(fe, env),
                    Listener::Music => super::music::save_ended(fe, env),
                    Listener::Settings => super::settings::save_ended(fe, env),
                    Listener::Friends => super::ridernet::friends::save_ended(fe, env),
                    Listener::Flow => super::notify::flow_saved(fe, env),
                }
            }
        }
        SaveEnd::SignIn => super::flow::sign_in_save_ended(fe, env),
        SaveEnd::Results => {
            if let (Some(run), Some(result)) = (fe.results_run.as_mut(), result) {
                run.saved(result);
            }
            fe.note(format!("the results' save ended (0x8251B9A0): result {result:?}"));
        }
        SaveEnd::WelcomeExit => {
            fe.exit_save = false;
            fe.note("the welcome hub's exit save ended (0x82401CE0): FE manager +0x48 = 0");
        }
        SaveEnd::Ghosts => fe.note("the ghosts group's save ended (0x82556FB0)"),
        SaveEnd::LeadGhosts => saveload::lead_ghosts_saved(fe),
        SaveEnd::LiveEvent => fe.note("the live event's save ended (0x8241C5C0: nothing)"),
    }
}

pub fn live_event_save(fe: &mut FrontEnd, env: &mut FeEnv) {
    request(fe, env, SaveEnd::LiveEvent);
    fe.note("the live event's save (0x82422558): 0x82457FE8 {user, 1}");
}

pub fn owner_destroyed(fe: &mut FrontEnd, listener: Listener) {
    let dropped = fe.savemgr.destroyed(listener);
    if dropped > 0 {
        fe.note(format!(
            "{} listener of the FE manager's save destroyed with its owner: {dropped} more node(s) of a registration \
             again dropped (the console's would stay on the list, `_purecall` 0x82881300)",
            listener.owner()
        ));
    }
}

#[cfg(test)]
mod tests {
    use std::ops::{Deref, DerefMut};

    use ssx_assets::career::profile::Profile;
    use ssx_ridernet_proto::activityfeed::{PeekWhileOut, WhileOut, Withdraw};
    use ssx_ridernet_proto::online::{Offline, Online};
    use ssx_ridernet_proto::testkit::Scripted;

    use super::*;
    use crate::game::activity::{Counters, ui};
    use ssx_physics::executable::Executable;

    #[derive(Default)]
    struct W<O> {
        m: SaveManager,
        online: O,
        values: UiValues,
        counters: Counters,
        profile: Profile,
        pass: bool,
    }

    type M = W<Offline>;

    impl<O: Online + Default> W<O> {
        fn of(m: SaveManager) -> Self {
            Self { m, ..Default::default() }
        }

        fn step(&mut self, nav_idle: bool) -> Vec<Event> {
            let mut cx = Ctx {
                online: &mut self.online,
                values: &mut self.values,
                counters: &mut self.counters,
                profile: &mut self.profile,
                pass: self.pass,
                executable: Executable::DISC,
            };
            self.m.step(nav_idle, &mut cx)
        }

        fn request(&mut self, end: SaveEnd) {
            self.m.request(end, &self.values, &self.counters, self.pass, Executable::DISC);
        }
    }

    impl<O> Deref for W<O> {
        type Target = SaveManager;
        fn deref(&self) -> &SaveManager {
            &self.m
        }
    }

    impl<O> DerefMut for W<O> {
        fn deref_mut(&mut self) -> &mut SaveManager {
            &mut self.m
        }
    }

    fn wo(gwin: u32, gchl: u32, gern: u32, leea: u32, gcea: u32) -> WhileOut {
        WhileOut { unk_gwin: gwin, unk_gchl: gchl, unk_gern: gern, unk_leea: leea, unk_gcea: gcea }
    }

    #[test]
    fn a_signed_in_autosave_peeks_saves_and_withdraws_on_the_same_schedule() {
        let mut m = W::<Scripted> { pass: true, ..Default::default() };
        m.values.set_int(ui::EVENTS, 300);
        m.values.set_int(ui::GHOST, 40);
        m.counters = Counters { geocache: 1, ghost: 2, events: 3 };
        m.online.answer::<PeekWhileOut>(&wo(250, 7, 60, 500, 9), 0).expect("scripted");
        m.online.answer::<Withdraw>(&wo(250, 7, 40, 300, 0), 0).expect("scripted");
        m.request(SaveEnd::FeManager);
        let mut seen = Vec::new();
        for u in 1..=7 {
            seen.extend(m.step(true).into_iter().map(|e| (u, e)));
        }
        assert_eq!(seen, vec![(7, Event::Icon(true))]);
        assert_eq!(m.take_write(), Some(Group::Profile));
        assert_eq!(m.counters, Counters::default(), "booked and cleared at the save's start");
        assert_eq!(m.values.int(ui::EVENTS), 500, "UI 3 = LEEA");
        assert!(m.take_notes().iter().any(|n| n.starts_with("peekWhileOut (0x8250B748)")));
        for _ in 8..=10 {
            assert!(m.step(true).is_empty());
        }
        m.written(true);
        let seen: Vec<_> = (11..=17).flat_map(|u| m.step(true).into_iter().map(move |e| (u, e))).collect();
        assert_eq!(seen, vec![(13, Event::Icon(false)), (16, Event::End(SaveEnd::FeManager, Some(0)))]);
        let sent = m.online.sent_request::<Withdraw>(1).expect("sent").expect("reads");
        assert_eq!(sent, wo(250, 7, 40, 300, 0), "LEEA, GERN, GCEA no larger than UI 3 / 1 / 0 at the request");
        assert_eq!(m.online.unused_scripts(), 0);
        assert!(m.take_notes().iter().any(|n| n.starts_with("ECONWOUTEARN live=300")));
        assert!(!m.busy());
    }

    #[test]
    fn an_offline_save_logs_no_peek() {
        let mut m = M::default();
        m.request(SaveEnd::SignIn);
        assert_eq!(run(&mut m, 0, 5), vec![(3, Event::End(SaveEnd::SignIn, Some(2)))]);
        assert!(m.take_notes().is_empty());
    }

    fn run(m: &mut M, from: usize, n: usize) -> Vec<(usize, Event)> {
        (from + 1..=from + n).flat_map(|u| m.step(true).into_iter().map(move |e| (u, e))).collect()
    }

    fn until_asked(m: &mut M, from: usize) -> (usize, Vec<(usize, Event)>) {
        let mut seen = Vec::new();
        for u in from + 1..from + 40 {
            seen.extend(m.step(true).into_iter().map(|e| (u, e)));
            if matches!(m.device(), Device::Asked(_)) {
                return (u, seen);
            }
        }
        panic!("no write asked: {seen:?}");
    }

    #[test]
    fn an_autosave_runs_the_decoded_schedule() {
        for end in [SaveEnd::FeManager, SaveEnd::Results, SaveEnd::LiveEvent] {
            let mut m = M::default();
            m.request(end);
            assert!(m.busy());
            let (asked, seen) = until_asked(&mut m, 0);
            assert_eq!(asked, 7);
            assert_eq!(seen, vec![(7, Event::Icon(true))]);
            assert_eq!(m.take_write(), Some(Group::Profile));
            assert_eq!(m.take_write(), None, "one write asked");
            assert!(run(&mut m, 7, 3).is_empty());
            m.written(true);
            let seen = run(&mut m, 10, 6);
            assert_eq!(seen, vec![(13, Event::Icon(false)), (15, Event::End(end, Some(2)))]);
            assert!(!m.busy());
        }
    }

    #[test]
    fn the_boot_writes_through_the_online_sign_ins_end() {
        let mut m = M::default();
        m.sign_in_lead_done(3);
        assert!(m.step(false).is_empty(), "5 → 7");
        assert_eq!(m.step(false), vec![Event::OnlineCheck(3)], "7 → 8 without the session too");
        assert!(m.step(true).is_empty() && m.step(true).is_empty(), "8 waits for the check's callback");
        m.m.online.check_ended = true;
        assert!(m.step(false).is_empty(), "8 → 9");
        m.m.online.check_ended = false;
        assert!(m.step(false).is_empty() && m.step(false).is_empty(), "9 waits while the nav is busy");
        assert_eq!(m.step(true), vec![Event::OnlineSignInFailed]);
        m.online_sign_in_ended();
        m.request(SaveEnd::FeManager);
        assert_eq!(m.step(true), vec![Event::SignedIn(3)]);
        let states: Vec<_> = m.jobs.iter().map(|j| (j.end, j.state())).collect();
        assert_eq!(states, vec![(SaveEnd::FeManager, 1), (SaveEnd::SignIn, 1)], "both stepped in the callback's pass");
        let (asked, seen) = until_asked(&mut m, 3);
        assert_eq!(seen, vec![(5, Event::End(SaveEnd::SignIn, Some(2))), (asked, Event::Icon(true))]);
        assert_eq!(m.take_write(), Some(Group::Profile));
    }

    #[test]
    fn the_sign_in_job_writes_nothing() {
        let mut m = M::default();
        m.request(SaveEnd::SignIn);
        assert_eq!(run(&mut m, 0, 5), vec![(3, Event::End(SaveEnd::SignIn, Some(2)))]);
        assert_eq!(m.device(), Device::Idle);
    }

    #[test]
    fn without_saving_nothing_is_written() {
        let mut m = M::of(SaveManager { no_saving: true, ..Default::default() });
        m.request(SaveEnd::FeManager);
        let seen = run(&mut m, 0, 10);
        assert_eq!(seen, vec![(6, Event::Icon(false)), (7, Event::End(SaveEnd::FeManager, Some(1)))]);
        m.request(SaveEnd::Ghosts);
        let seen = run(&mut m, 0, 10);
        assert!(!seen.iter().any(|(_, e)| *e == Event::Icon(true)), "{seen:?}");
        assert!(seen.iter().any(|(_, e)| *e == Event::End(SaveEnd::Ghosts, None)), "{seen:?}");
        assert_eq!(m.device(), Device::Idle);
        assert!(!m.busy());
    }

    #[test]
    fn a_failing_write_asks() {
        for answer in [0, 1, 2] {
            let mut m = M::default();
            m.request(SaveEnd::FeManager);
            let (asked, _) = until_asked(&mut m, 0);
            assert_eq!(m.take_write(), Some(Group::Profile));
            m.written(false);
            assert_eq!(run(&mut m, asked, 2), vec![(asked + 2, Event::Dialog(Group::Profile))]);
            assert!(m.asking() && m.busy());
            assert!(run(&mut m, asked + 2, 5).is_empty(), "the flow waits for the answer");
            m.answer(answer);
            let seen = if answer == 0 {
                let (again, _) = until_asked(&mut m, 0);
                assert_eq!(again, 2, "the write asked again at the update after the answer's");
                m.take_write();
                m.written(true);
                run(&mut m, 0, 6)
            } else {
                run(&mut m, 0, 6)
            };
            let ends: Vec<_> = seen.iter().map(|&(_, e)| e).collect();
            let result = if answer == 0 { 2 } else { 1 };
            assert_eq!(ends, vec![Event::Icon(false), Event::End(SaveEnd::FeManager, Some(result))], "answer {answer}");
            assert_eq!(m.no_saving, answer == 2);
            assert!(!m.busy());
        }
    }

    #[test]
    fn the_first_result_wakes_every_task() {
        let mut m = M::default();
        m.request(SaveEnd::FeManager);
        m.request(SaveEnd::Results);
        let (asked, _) = until_asked(&mut m, 0);
        m.take_write();
        m.written(true);
        let seen = run(&mut m, asked, 5);
        let ends: Vec<_> = seen.iter().filter(|(_, e)| matches!(e, Event::End(..))).collect();
        assert_eq!(
            ends,
            vec![
                &(asked + 5, Event::End(SaveEnd::FeManager, Some(2))),
                &(asked + 5, Event::End(SaveEnd::Results, Some(2)))
            ]
        );
        assert!(m.busy(), "the second request's flow is still queued");
        let (_, seen) = until_asked(&mut m, 0);
        assert!(seen.iter().any(|(_, e)| *e == Event::Icon(true)));
    }

    fn save_end_reaches(m: &mut M) -> Vec<Listener> {
        m.request(SaveEnd::FeManager);
        let (asked, _) = until_asked(m, 0);
        m.take_write();
        m.written(true);
        let seen = run(m, asked, 6);
        assert_eq!(seen.last(), Some(&(asked + 5, Event::End(SaveEnd::FeManager, Some(2)))));
        m.send()
    }

    #[test]
    fn a_listener_lives_as_long_as_its_owner() {
        let mut m = M::default();
        m.listen(Listener::Pause);
        assert_eq!(save_end_reaches(&mut m), vec![Listener::Pause]);
        assert_eq!(save_end_reaches(&mut m), vec![Listener::Pause], "still registered");
        assert_eq!(m.destroyed(Listener::Pause), 0);
        assert!(save_end_reaches(&mut m).is_empty());
    }

    #[test]
    fn a_second_registration_runs_the_handler_twice() {
        let mut m = M::default();
        m.listen(Listener::Pause);
        m.listen(Listener::Pause);
        assert_eq!(save_end_reaches(&mut m), vec![Listener::Pause, Listener::Pause]);
    }

    #[test]
    fn registered_twice_the_owner_gone_before_the_second_end() {
        let mut m = M::default();
        m.listen(Listener::Pause);
        assert_eq!(save_end_reaches(&mut m), vec![Listener::Pause]);
        m.listen(Listener::Pause);
        m.request(SaveEnd::FeManager);
        assert_eq!(m.destroyed(Listener::Pause), 1);
        let (asked, _) = until_asked(&mut m, 0);
        m.take_write();
        m.written(true);
        assert!(run(&mut m, asked, 6).contains(&(asked + 5, Event::End(SaveEnd::FeManager, Some(2)))));
        assert!(m.send().is_empty(), "no handler after the owner's destruction");
    }

    #[test]
    fn the_newest_registration_is_called_first() {
        let mut m = M::default();
        m.listen(Listener::Settings);
        m.listen(Listener::Pause);
        m.listen(Listener::Pause);
        assert_eq!(m.send(), vec![Listener::Pause, Listener::Pause, Listener::Settings]);
        m.unlisten(Listener::Pause);
        assert_eq!(m.send(), vec![Listener::Pause, Listener::Settings], "one node per unregister");
        m.unlisten(Listener::Pause);
        assert_eq!(m.send(), vec![Listener::Pause, Listener::Settings], "the owner was cleared");
        assert_eq!(m.destroyed(Listener::Settings), 0);
        assert_eq!(m.send(), vec![Listener::Pause]);
    }

    #[test]
    fn the_equipment_takes_its_listener_off_at_the_end() {
        let mut m = M::default();
        for _ in 0..2 {
            m.unlisten(Listener::Equipment);
            m.listen(Listener::Equipment);
        }
        assert_eq!(save_end_reaches(&mut m), vec![Listener::Equipment]);
        m.unlisten(Listener::Equipment);
        assert!(save_end_reaches(&mut m).is_empty());
        assert_eq!(m.destroyed(Listener::Equipment), 0);
    }

    #[test]
    fn a_save_is_busy_from_its_request_to_its_end() {
        let mut m = M::default();
        assert!(!m.busy());
        m.request(SaveEnd::Results);
        let mut ended = false;
        for u in 0..40 {
            assert!(m.busy() || ended, "busy at update {u}");
            if m.take_write().is_some() {
                m.written(u > 20);
            }
            if m.asking() {
                m.answer(0);
            }
            for e in m.step(true) {
                if matches!(e, Event::End(SaveEnd::Results, Some(_))) {
                    ended = true;
                }
            }
            assert_eq!(m.busy(), !ended);
        }
        assert!(ended);
    }

    #[test]
    fn the_ghosts_group_is_written_through_the_library() {
        for end in [SaveEnd::Ghosts, SaveEnd::LeadGhosts] {
            let mut m = M::default();
            m.request(end);
            until_asked(&mut m, 0);
            assert_eq!(m.take_write(), Some(Group::Ghosts));
            m.written(true);
            let seen = run(&mut m, 0, 6);
            assert!(seen.iter().any(|(_, e)| *e == Event::End(end, None)), "{seen:?}");
        }
    }

    #[test]
    fn the_fe_managers_save_unlocks_before_its_listeners_run() {
        use crate::game::liveevents::cache::EventCache;
        use crate::game::loc::{Language, Localization};
        use crate::game::ridernet::NoRiderNet;
        let mut fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
        let (mut values, mut loc) = (UiValues::new(), Localization::empty(Language::English));
        let (mut nav, mut rn, mut cache) = (Vec::new(), NoRiderNet::default(), EventCache::default());
        let geocache = crate::game::geocache::GeoCache::new(0);
        let mut env = FeEnv {
            values: &mut values,
            loc: &mut loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut rn,
            live_events: (&mut cache, 0),
            geocache: &geocache,
        };
        fe.savemgr.listen(Listener::Settings);
        fe.savemgr.listen(Listener::Music);
        fe_manager_save(&mut fe, &mut env);
        let mut updates = 0;
        while env.nav_events.is_empty() {
            assert!(fe.input_lock == 1 && env.values.bool(POPUP_DISABLE_INPUT), "locked at update {updates}");
            update(&mut fe, &mut env);
            if fe.savemgr.take_write().is_some() {
                fe.savemgr.written(true);
            }
            updates += 1;
            assert!(updates < 60, "the save did not end");
        }
        assert!(fe.input_lock == 0 && !env.values.bool(POPUP_DISABLE_INPUT));
        assert_eq!(*env.nav_events, ["go_to_activity_feed_music_menu", "go_to_activity_feed_settings_menu"]);
        assert!(
            fe.log.iter().any(|l| l.contains("FE manager save ended (0x82405F50): input unlocked")),
            "{:#?}",
            fe.log
        );
    }

    #[test]
    fn the_load_flows_save_ends_the_load() {
        let mut m = M::default();
        m.lead_save();
        assert_eq!(run(&mut m, 0, 1), vec![]);
        assert_eq!(m.take_write(), Some(Group::Profile));
        m.written(true);
        assert_eq!(run(&mut m, 1, 3), vec![(3, Event::Lead(true))]);
        assert!(!m.busy());
    }
}
