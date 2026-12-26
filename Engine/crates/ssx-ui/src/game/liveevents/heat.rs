use ssx_ridernet_proto::EntityId;
use ssx_ridernet_proto::heat::{
    HeatMember, HeatPlayerStateRequest, HeatState, HeatUpdate, PlayerState, RequestPlayerHeatState,
};
use ssx_ridernet_proto::liveevents::EventSetting;
use ssx_ridernet_proto::online::{self, Pending, Status};

use super::{LiveEvents, Message, Parts, ui};
use crate::game::loc::{FormatArg, format_positional};
use crate::game::notifications::{Lane, Subscription};
use crate::game::values::{UiValue, UiValues};

pub const LANE: Lane = Lane { component: ssx_ridernet_proto::Component::LiveEvents, id: 204 };

pub const PLACEMENT_XP: [i32; 8] = [50_000, 40_000, 30_000, 20_000, 10_000, 0, -1, 0x7F7F_FFFF];

pub const NO_SCORE_XP: i32 = 10_000;

pub const HEAT_TIMER_SHOWN_MS: u32 = 180_000;

mod disc_ui {
    pub const EVENT_TIMER_ACTIVE: u16 = crate::game::fe::globe::live::EVENT_TIMER_ACTIVE;
    pub const FINISH_MESSAGE: u16 = crate::game::values::id::FINISH_MESSAGE;
    pub const FINISH_MESSAGE_ACTIVE: u16 = crate::game::values::id::FINISH_MESSAGE_ACTIVE;
    pub const PAUSE_MENU_DISABLE: u16 = crate::game::values::id::PAUSE_MENU_DISABLE;
    pub const USER_CONTROLLER_ID: u16 = crate::game::fe::pads::USER_CONTROLLER_ID;
    pub const USER_GAMERTAG: u16 = 0x22B;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeatRow {
    pub name: String,
    pub picture: String,
    pub score: u32,
    pub payout: u32,
    pub index: i32,
    pub ready: u32,
    pub out: bool,
    pub own_label: bool,
}

impl HeatRow {
    pub fn of_bracket(row: &super::brackets::Row) -> Self {
        HeatRow {
            name: row.name.clone(),
            score: row.score,
            payout: row.pot,
            index: row.bracket,
            ready: 2,
            ..HeatRow::default()
        }
    }
}

pub fn rows_302(values: &UiValues, key: u16) -> Vec<HeatRow> {
    match values.get(key) {
        Some(UiValue::HeatRows(rows)) => rows.clone(),
        Some(UiValue::BracketRows(rows)) => rows.iter().map(HeatRow::of_bracket).collect(),
        _ => Vec::new(),
    }
}

pub fn count_302(values: &UiValues, key: u16) -> usize {
    match values.get(key) {
        Some(UiValue::HeatRows(rows)) => rows.len(),
        Some(UiValue::BracketRows(rows)) => rows.len(),
        _ => 0,
    }
}

#[derive(Debug)]
pub struct Heat {
    pub join_due: bool,
    pub server_state: u32,
    pub local: u32,
    pub heat: u32,
    pub countdown: u32,
    pub finish_at: u32,
    pub shown_left: u32,
    pub xp_awards: Vec<i32>,
    sends: Vec<Pending<RequestPlayerHeatState>>,
    note: Option<Subscription>,
}

impl Default for Heat {
    fn default() -> Self {
        Heat {
            join_due: true,
            server_state: HeatState::WaitingToStart.value(),
            local: PlayerState::WaitingToStart.value(),
            heat: u32::MAX,
            countdown: u32::MAX,
            finish_at: u32::MAX,
            shown_left: u32::MAX,
            xp_awards: Vec::new(),
            sends: Vec::new(),
            note: None,
        }
    }
}

impl LiveEvents {
    pub fn head_to_head(&self) -> bool {
        self.record.as_ref().is_some_and(|r| self.h2h_record(r))
    }

    pub(super) fn h2h_record(&self, r: &super::cache::Entry) -> bool {
        self.executable.runs_head_to_head() && self.shown && r.settings.contains(EventSetting::HeadToHead)
    }

    pub fn run_bracket(&self, r: &super::cache::Entry, score: u32) -> u32 {
        match &self.held_brackets {
            Some((event, list)) if *event == r.event => super::brackets::bracket_of(r.ascending, list, score),
            _ => r.bracket,
        }
    }

    pub(super) fn heat_send(&mut self, p: &mut Parts<'_>, state: PlayerState, data: u32) {
        if !self.head_to_head() {
            return;
        }
        let Some((event, buy_in)) = self.record.as_ref().map(|r| (r.event, r.entry_fee)) else { return };
        let (new, old) = (state.value(), self.heat.local);
        let ready = PlayerState::ReadyToStart.value();
        if new != old && (new == ready || old == ready) {
            if buy_in > 0 {
                let amount = if new == ready { buy_in.wrapping_neg() } else { buy_in };
                super::run::fe_credit(p, amount, true, true);
            }
            p.values.set_bool(disc_ui::PAUSE_MENU_DISABLE, new == ready);
        }
        self.heat.local = new;
        let request = HeatPlayerStateRequest { event, heat: self.heat.heat, data, state };
        match online::send::<RequestPlayerHeatState>(p.online, &request) {
            Ok(pending) => self.heat.sends.push(pending),
            Err(e) => self.notes.push(format!("liveevents: heat state {state:?} not sent: {e}")),
        }
    }

    pub fn heat_ready_toggle(&mut self, p: &mut Parts<'_>) {
        if !self.head_to_head() || self.heat.join_due || self.charge_latch || self.heat.server_state > 1 {
            return;
        }
        match self.heat.local {
            1 => self.heat_send(p, PlayerState::ReadyToStart, 0),
            2 => self.heat_send(p, PlayerState::WaitingToStart, 0),
            _ => {}
        }
    }

    pub fn heat_mode_slot(&mut self, p: &mut Parts<'_>, leaving: bool) {
        if !self.executable.runs_head_to_head() {
            return;
        }
        self.heat.countdown = u32::MAX;
        self.heat.finish_at = u32::MAX;
        self.heat_send(p, PlayerState::Quit, 0);
        if leaving {
            p.values.set_bool(ui::IS_HEAD_TO_HEAD_EVENT, false);
        }
    }

    pub(super) fn heat_tick(&mut self, p: &mut Parts<'_>, left: u32, kind: i32) -> u32 {
        let shown = p.values.bool(disc_ui::EVENT_TIMER_ACTIVE);
        let (mut left, mut active) = (left, true);
        if self.head_to_head() {
            self.heat_frame(p);
            if self.heat.server_state == HeatState::Running.value() && self.heat.countdown == u32::MAX {
                if self.heat.finish_at == u32::MAX {
                    active = left <= HEAT_TIMER_SHOWN_MS;
                } else if p.now > self.heat.finish_at && self.charge_latch {
                    self.messages.push(Message::LastCall { score: kind.cast_unsigned() });
                    self.heat.finish_at = u32::MAX;
                } else {
                    left = left.min(super::clock::remaining_ms(self.heat.finish_at, p.now));
                }
            }
        }
        if shown != active {
            p.values.set_bool(disc_ui::EVENT_TIMER_ACTIVE, active);
        }
        left
    }

    pub(super) fn heat_frame(&mut self, p: &mut Parts<'_>) {
        if self.nis_ready_loop && self.heat.join_due {
            self.heat_send(p, PlayerState::Join, 0);
            self.heat.join_due = false;
        }
        if self.heat.countdown == u32::MAX {
            return;
        }
        let now = p.now;
        let left = self.heat.countdown.wrapping_sub(now);
        if left != self.heat.shown_left {
            if p.values.bool(disc_ui::FINISH_MESSAGE_ACTIVE) {
                p.values.set_bool(disc_ui::FINISH_MESSAGE_ACTIVE, false);
            } else {
                self.heat.shown_left = left;
                p.values.set_str(disc_ui::FINISH_MESSAGE, left.cast_signed().to_string());
                p.values.set_bool(disc_ui::FINISH_MESSAGE_ACTIVE, true);
            }
        }
        if now >= self.heat.countdown && self.heat.local == PlayerState::Competing.value() {
            self.heat.countdown = u32::MAX;
            self.messages.push(Message::HeatRelease);
            p.values.set_bool(disc_ui::FINISH_MESSAGE_ACTIVE, false);
        }
    }

    pub fn heat_setup(&mut self, p: &mut Parts<'_>) {
        if !self.head_to_head() {
            return;
        }
        self.messages.push(Message::HeatHold);
        self.heat.countdown = u32::MAX;
        self.heat.finish_at = u32::MAX;
        self.heat.join_due = true;
        p.values.set(ui::BRACKET_PLAYER_SCORE, UiValue::BracketRows(Vec::new()));
        p.values.set(ui::IN_GAME_LEADERBOARD_BRACKETS, UiValue::HeatRows(Vec::new()));
        let pot = pot_text(p, 0);
        p.values.set_str(ui::HEAD_TO_HEAD_SERVER_STATE, pot);
    }

    pub(super) fn heat_subscribe(&mut self, p: &mut Parts<'_>) {
        if self.executable.runs_head_to_head() {
            self.heat.note = Some(p.notifications.subscribe(LANE));
        }
    }

    pub(super) fn heat_unsubscribe(&mut self) {
        self.heat.note = None;
    }

    pub(super) fn heat_notes(&mut self, p: &mut Parts<'_>) {
        while let Some(n) = self.heat.note.as_mut().and_then(Subscription::take) {
            if let ssx_ridernet_proto::notifications::Notification::HeatServerUpdate(u) = n {
                self.heat_update(p, &u);
            }
        }
        self.heat.sends.retain(|pending| matches!(pending.poll(p.online), Status::Pending));
    }
}

fn pot_text(p: &mut Parts<'_>, pot: u32) -> String {
    let amount = p.loc.currency32(pot.cast_signed(), true);
    let text = p.loc.text("TXT_H2H_TOTAL_POT_COLON");
    format_positional(&text, &[FormatArg::Str(&amount)])
}

fn local_state(members: &[HeatMember], me: Option<EntityId>) -> u32 {
    members.iter().find(|m| Some(m.id) == me).map_or(PlayerState::Quit.value(), |m| m.state.value())
}

impl LiveEvents {
    fn heat_update(&mut self, p: &mut Parts<'_>, u: &HeatUpdate) {
        match u.state {
            HeatState::FinishAt => {
                self.heat.finish_at = u.time;
                return;
            }
            HeatState::Results => {
                self.heat_results(p, u);
                p.values.set_bool(ui::IS_HEAD_TO_HEAD_HEAT_FINISHED, true);
                return;
            }
            _ => {}
        }
        let me = p.me.map(|m| m.id);
        self.heat.server_state = u.state.value();
        self.heat.heat = u.heat;
        self.heat.local = local_state(&u.members, me);
        if matches!(u.state, HeatState::WaitingToStart | HeatState::Starting) {
            let ready = u
                .members
                .iter()
                .filter(|m| m.state == PlayerState::ReadyToStart && Some(m.id) != me)
                .map(|m| (m.id, m.stream_id.unwrap_or(0)))
                .collect();
            self.messages.push(Message::HeatGhosts(ready));
        }
        match u.state {
            HeatState::WaitingToStart => {
                self.heat.countdown = u32::MAX;
                p.values.set_bool(ui::IS_HEAD_TO_HEAD_HEAT_FINISHED, false);
            }
            HeatState::Starting => self.heat.countdown = u.time,
            _ => {}
        }
        self.heat_rows(p, u);
    }

    fn heat_rows(&mut self, p: &mut Parts<'_>, u: &HeatUpdate) {
        let me = p.me.map(|m| m.id);
        let open = self.heat.server_state <= 1;
        let buy_in = self.record.as_ref().map_or(0, |r| r.entry_fee);
        let controller = i64::from(p.values.int(disc_ui::USER_CONTROLLER_ID));
        let mut rows: Vec<HeatRow> = Vec::with_capacity(u.members.len());
        for m in &u.members {
            let own = Some(m.id) == me;
            let scre = m.score.unwrap_or(u32::MAX);
            let mut row = HeatRow { score: u32::MAX, index: -1, ready: 2, ..HeatRow::default() };
            let name = m.name.as_str();
            if !open {
                row.name = name.to_owned();
                row.out = m.state == PlayerState::Quit || (m.state == PlayerState::Finished && scre == u32::MAX);
            } else if own && m.state == PlayerState::ReadyToStart {
                row.name = name.to_owned();
                row.own_label = true;
            } else if own && buy_in > 0 {
                let amount = p.loc.currency32(buy_in, true);
                let text = p.loc.text("TXT_H2H_BUY_IN_COLON");
                row.name = format_positional(&text, &[FormatArg::Str(&amount)]);
                row.own_label = true;
            } else if own {
                row.name = p.loc.text("TXT_H2H_READY_QUESTION");
                row.own_label = true;
            } else {
                row.name = name.to_owned();
            }
            if m.state == PlayerState::Finished {
                row.score = scre;
            }
            row.ready = if open { u32::from(m.state == PlayerState::ReadyToStart) } else { 2 };
            row.picture = if own {
                crate::game::gamerpic::local(
                    controller,
                    p.values.str(disc_ui::USER_GAMERTAG),
                    crate::game::gamerpic::LARGE,
                )
            } else {
                crate::game::gamerpic::plain(controller, name, crate::game::gamerpic::LARGE)
            };
            if own {
                rows.insert(0, row);
            } else {
                rows.push(row);
            }
        }
        if self.heat.local == PlayerState::Finished.value() {
            let ascending = self.record.as_ref().is_some_and(|r| r.ascending);
            sort_rows(&mut rows, ascending);
        }
        let pot = pot_text(p, u.pot);
        p.values.set_str(ui::HEAD_TO_HEAD_SERVER_STATE, pot);
        p.values.set(ui::IN_GAME_LEADERBOARD_BRACKETS, UiValue::HeatRows(rows));
    }

    fn heat_results(&mut self, p: &mut Parts<'_>, u: &HeatUpdate) {
        let me = p.me.map(|m| m.id);
        let mut rows = Vec::with_capacity(u.members.len());
        let mut admitted = 0usize;
        for m in &u.members {
            if m.state < PlayerState::Finished {
                continue;
            }
            let score = if m.state == PlayerState::Finished { m.score.unwrap_or(u32::MAX) } else { u32::MAX };
            rows.push(super::brackets::Row {
                name: m.name.as_str().to_owned(),
                score,
                pot: m.payout,
                bracket: i32::try_from(admitted).unwrap_or(i32::MAX),
                account: (Some(m.id) != me).then_some(m.id),
            });
            if Some(m.id) == me {
                super::run::fe_credit(p, m.payout.cast_signed(), true, true);
                p.profile.add_persistent_stat(crate::game::activity::stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS, m.payout);
                let xp = if score == u32::MAX { NO_SCORE_XP } else { placement_xp(admitted) };
                self.heat.xp_awards.push(xp);
            }
            admitted += 1;
        }
        self.messages.push(Message::Save);
        p.values.set(ui::BRACKET_PLAYER_SCORE, UiValue::BracketRows(rows));
        p.values.set_bool(ui::POST_COMPLETED, true);
        p.values.set_bool(ui::POST_SUCCESSFUL, true);
        p.values.set_int(ui::POST_RESULT, 0);
        p.values.set_int(ui::NUM_USERS, i32::try_from(u.members.len()).unwrap_or(i32::MAX));
        super::run::set_pot(p.values, i64::from(u.pot));
    }
}

pub fn placement_xp(admitted: usize) -> i32 {
    PLACEMENT_XP.get(admitted).copied().unwrap_or(PLACEMENT_XP[PLACEMENT_XP.len() - 1])
}

pub fn sort_rows(rows: &mut [HeatRow], ascending: bool) {
    let less = |a: u32, b: u32| a != u32::MAX && (b == u32::MAX || if ascending { a < b } else { a > b });
    rows.sort_by(|a, b| {
        if less(a.score, b.score) {
            std::cmp::Ordering::Less
        } else if less(b.score, a.score) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
}

#[cfg(test)]
mod tests;
