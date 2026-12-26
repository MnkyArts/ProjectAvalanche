use ssx_assets::career::profile::Profile;
use ssx_ridernet_proto::activityfeed::{PeekWhileOut, WhileOut, Withdraw};
use ssx_ridernet_proto::online::{self, Pending};
use ssx_ridernet_proto::{Empty, Online, OnlineError, Status};

use ssx_physics::executable::Executable;

use super::{Counters, stat, ui};
use crate::game::values::UiValues;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Read,
    Write,
}

pub type JobResult = u32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Wait,
    Save,
    End(JobResult),
}

pub struct Ctx<'a> {
    pub online: &'a mut dyn Online,
    pub values: &'a mut UiValues,
    pub counters: &'a mut Counters,
    pub profile: &'a mut Profile,
    pub pass: bool,
    pub executable: Executable,
}

#[derive(Clone, Debug)]
pub struct WhileOutJob {
    mode: Mode,
    state: u32,
    result: JobResult,
    peeked: bool,
    asked: WhileOut,
    executable: Executable,
    peek: WhileOut,
    peek_request: Option<Pending<PeekWhileOut>>,
    withdraw_request: Option<Pending<Withdraw>>,
    notes: Vec<String>,
}

impl WhileOutJob {
    pub fn new(mode: Mode, values: &UiValues, counters: &Counters, pass: bool, executable: Executable) -> Self {
        let (events, ghost, geocache) = if executable.books_global_event_earnings_at_the_withdraw() {
            (counters.events, counters.ghost, counters.geocache)
        } else {
            let word = |id: u16| values.int(id) as u32;
            (word(ui::EVENTS), word(ui::GHOST), word(ui::GEOCACHE))
        };
        let asked = WhileOut {
            unk_leea: if pass { events } else { 0 },
            unk_gern: ghost,
            unk_gcea: geocache,
            ..WhileOut::default()
        };
        Self {
            mode,
            state: 0,
            result: 0,
            peeked: false,
            asked,
            executable,
            peek: WhileOut::default(),
            peek_request: None,
            withdraw_request: None,
            notes: Vec::new(),
        }
    }

    pub fn state(&self) -> u32 {
        self.state
    }

    pub fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    pub fn idle(&mut self, cx: &mut Ctx) {
        match self.state {
            1 => {
                if let Some(pending) = self.peek_request
                    && let Status::Ready(answer) = pending.poll(cx.online)
                {
                    self.peek_request = None;
                    match answer {
                        Ok(totals) => self.peek_answered(cx, totals),
                        Err(e) => self.peek_failed(&e),
                    }
                }
            }
            3 => {
                if let Some(pending) = self.withdraw_request
                    && let Status::Ready(answer) = pending.poll(cx.online)
                {
                    self.withdraw_request = None;
                    match answer {
                        Ok(took) => self.withdrawn(cx, took),
                        Err(e) => {
                            self.note_failure("withdraw (0x8250BDE8)", &e);
                            self.state = 7;
                            self.result = 3;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub fn step(&mut self, cx: &mut Ctx) -> Step {
        match self.state {
            0 => {
                self.peeked = false;
                match online::send::<PeekWhileOut>(cx.online, &Empty {}) {
                    Ok(pending) => self.peek_request = Some(pending),
                    Err(e) => self.peek_failed(&OnlineError::InvalidAnswer(e.to_string())),
                }
                if self.state == 0 {
                    self.state = 1;
                }
                Step::Wait
            }
            2 => match self.mode {
                Mode::Read => {
                    self.state = 7;
                    Step::Wait
                }
                Mode::Write => {
                    if self.result == 0 {
                        if cx.pass && !self.executable.books_global_event_earnings_at_the_withdraw() {
                            let paid = cx.values.int(ui::EVENTS) as u32;
                            cx.profile.add_persistent_stat(stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS, paid);
                        }
                        *cx.counters = Counters::default();
                    }
                    self.state = 5;
                    Step::Save
                }
            },
            4 => {
                self.state = 7;
                Step::Wait
            }
            6 => {
                if self.mode == Mode::Write && self.peeked && self.result == 0 {
                    self.state = 3;
                    self.send_withdraw(cx.online);
                } else {
                    self.state = 7;
                    if self.mode == Mode::Write {
                        self.result = 2;
                    }
                }
                Step::Wait
            }
            7 => self.end(),
            _ => Step::Wait,
        }
    }

    pub fn saved(&mut self, ok: bool) {
        if self.state != 5 {
            return;
        }
        if ok {
            self.state = 6;
        } else {
            self.state = 7;
            self.result = 1;
        }
    }

    pub fn cancel(self, online: &mut dyn Online) {
        if let Some(p) = self.peek_request {
            p.cancel(online);
        }
        if let Some(p) = self.withdraw_request {
            p.cancel(online);
        }
    }

    fn end(&mut self) -> Step {
        self.state = 7;
        Step::End(self.result)
    }

    fn note_failure(&mut self, what: &str, e: &OnlineError) {
        if !matches!(e, OnlineError::Offline) {
            self.notes.push(format!("{what}: failed ({e})"));
        }
    }

    fn peek_failed(&mut self, e: &OnlineError) {
        self.note_failure("peekWhileOut (0x8250B748)", e);
        self.state = 2;
        self.peeked = false;
        self.result = 2;
    }

    fn peek_answered(&mut self, cx: &mut Ctx, totals: WhileOut) {
        let wins = totals.unk_gwin.div_ceil(100);
        let v = &mut *cx.values;
        for (id, word) in [
            (ui::GHOST_WINS, wins),
            (ui::GEOCACHE, totals.unk_gcea),
            (ui::GHOST, totals.unk_gern),
            (ui::GHOST_CHALLENGES, totals.unk_gchl),
            (ui::EVENTS, totals.unk_leea),
            (ui::EVENTS_PAID, cx.counters.get(2)),
            (ui::GEOCACHE_PAID, cx.counters.get(1)),
            (ui::GHOST_PAID, cx.counters.get(0)),
        ] {
            v.set_int(id, word as i32);
        }
        self.peeked = true;
        self.peek = totals;
        self.state = 2;
        self.result = 0;
        cx.profile.add_persistent_stat(stat::GHOST_NUM_WINS, wins);
        cx.profile.add_persistent_stat(stat::GHOST_NUM_EARNINGS, totals.unk_gern);
        self.notes.push(format!("peekWhileOut (0x8250B748): {totals:?}"));
    }

    fn send_withdraw(&mut self, online: &mut dyn Online) {
        let request = WhileOut {
            unk_leea: self.peek.unk_leea.min(self.asked.unk_leea),
            unk_gern: self.peek.unk_gern.min(self.asked.unk_gern),
            unk_gcea: self.peek.unk_gcea.min(self.asked.unk_gcea),
            ..self.peek
        };
        match online::send::<Withdraw>(online, &request) {
            Ok(pending) => self.withdraw_request = Some(pending),
            Err(e) => {
                self.notes.push(format!("withdraw (0x8250BE90): not sent ({e})"));
                self.state = 7;
                self.result = 3;
            }
        }
    }

    // PORT(choice): ECONWOUTEARN goes to the game's log, not to a telemetry service: the port sends no telemetry. The
    // console submitted it through 0x8304FF90.
    fn withdrawn(&mut self, cx: &mut Ctx, took: WhileOut) {
        self.state = 4;
        self.result = 0;
        if self.executable.books_global_event_earnings_at_the_withdraw() {
            cx.profile.add_persistent_stat(stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS, took.unk_leea);
        }
        if took.unk_leea != 0 || took.unk_gern != 0 || took.unk_gcea != 0 {
            self.notes.push(format!(
                "ECONWOUTEARN live={} ghost={} geoc={} gwin={} gchl={}",
                took.unk_leea, took.unk_gern, took.unk_gcea, took.unk_gwin, took.unk_gchl
            ));
        }
    }
}
