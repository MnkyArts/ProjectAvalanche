use ssx_ridernet_proto::DropKey;
use ssx_ridernet_proto::heat::CountdownSpeed;
use ssx_ridernet_proto::liveevents::{
    CreateEvent, CreateEventRequest, CreateEventResponse, EventSetting, EventSettings, Network, ScoreId, SortOrder,
    WinCondition,
};
use ssx_ridernet_proto::online::{self, OnlineError};

use super::run::{fe_credit, stat, status};
use super::{LiveEvents, Message, Parts};
use crate::game::value_names::ui_key;
use crate::game::values::UiValues;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Definition {
    pub entry_fee: i32,
    pub duration_ms: u32,
    pub track: DropKey,
    pub kind: u8,
    pub max_gear_level: u8,
    pub network: Network,
    pub hide_leaderboard: bool,
    pub show_leader_ghost: bool,
    pub winner_takes_all: bool,
    pub disallow_wingsuit: bool,
    pub disallow_rewind: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeadToHeadCreate {
    pub head_to_head: bool,
    pub heat_timer: u8,
    pub disallow_gear: bool,
}

impl HeadToHeadCreate {
    pub fn read(values: &UiValues) -> Self {
        const H2H: u16 = ui_key("LIVEEVENT_CreateH2HEvent");
        const HEAT_TIMER: u16 = ui_key("LIVEEVENT_CreateHeatTimer");
        const DISALLOW_GEAR: u16 = ui_key("LIVEEVENT_CreateDisallowGear");
        let byte = |key: u16| values.int(key) as u8;
        HeadToHeadCreate {
            head_to_head: byte(H2H) != 0,
            heat_timer: byte(HEAT_TIMER),
            disallow_gear: byte(DISALLOW_GEAR) != 0,
        }
    }
}

const NORMAL_SPEED: u8 = CountdownSpeed::Normal.value() as u8;

const DISALLOWED_GEAR: [EventSetting; 6] = [
    EventSetting::DisallowIceAxe,
    EventSetting::DisallowArmour,
    EventSetting::DisallowThermal,
    EventSetting::DisallowOxygen,
    EventSetting::DisallowHeadLamp,
    EventSetting::DisallowPulseGoggles,
];

fn kind(kind: u8) -> Option<(WinCondition, EventSetting)> {
    match kind {
        0 => Some((WinCondition { score: ScoreId::Time, sort: SortOrder::Ascending }, EventSetting::Unk0100)),
        1 => Some((WinCondition { score: ScoreId::Views, sort: SortOrder::Descending }, EventSetting::Unk0100)),
        2 => Some((WinCondition { score: ScoreId::Descended, sort: SortOrder::Descending }, EventSetting::Unk0200)),
        _ => None,
    }
}

// PORT(choice): a definition whose kind is not 0, 1 or 2 makes no request: the protocol's request carries a win
// condition, which such a kind does not give (the service refuses one without). The console sent WINC with its
// defaults and neither 0x100 nor 0x200; its create screen offers only the three kinds (UI 0x197).
pub fn request(d: &Definition, h2h: Option<HeadToHeadCreate>) -> Result<CreateEventRequest, String> {
    let (win, kind_bit) = kind(d.kind).ok_or_else(|| format!("liveevents: no create for the kind {}", d.kind))?;
    let mut bits = vec![EventSetting::Unk0080];
    for (on, bit) in [
        (d.hide_leaderboard, EventSetting::HideLeaderboard),
        (!d.show_leader_ghost, EventSetting::HideLeaderGhost),
        (d.disallow_wingsuit, EventSetting::DisallowWingsuit),
        (d.disallow_rewind, EventSetting::DisallowRewind),
        (d.winner_takes_all, EventSetting::WinnerTakeAll),
    ] {
        if on {
            bits.push(bit);
        }
    }
    let countdown_speed = match h2h {
        None => None,
        Some(h) => {
            if h.head_to_head {
                bits.push(EventSetting::HeadToHead);
            }
            if h.disallow_gear {
                bits.extend(DISALLOWED_GEAR);
            }
            Some(if h.head_to_head { h.heat_timer } else { NORMAL_SPEED })
        }
    };
    bits.push(kind_bit);
    Ok(CreateEventRequest {
        settings: EventSettings(bits),
        win,
        track: d.track,
        duration_ms: d.duration_ms,
        entry_fee: d.entry_fee,
        max_gear_level: d.max_gear_level,
        network: d.network,
        countdown_speed,
    })
}

impl LiveEvents {
    pub fn create(&mut self, p: &mut Parts<'_>, d: &Definition) {
        let own = p.me.map(|m| m.name.as_str().to_owned()).unwrap_or_default();
        let owned = |e: &&super::cache::Entry| e.name == own;
        if self.cache.entries.iter().filter(owned).count() >= 3 {
            self.messages.push(Message::CreateResult(2));
            return;
        }
        if self.cache.entries.iter().filter(owned).any(|e| e.track == d.track) {
            self.messages.push(Message::CreateResult(3));
            return;
        }
        let h2h = self.executable.runs_head_to_head().then(|| HeadToHeadCreate::read(p.values));
        let request = match request(d, h2h) {
            Ok(request) => request,
            Err(note) => {
                self.notes.push(note);
                return;
            }
        };
        match online::send::<CreateEvent>(p.online, &request) {
            Ok(pending) => self.requests.create = Some(pending),
            Err(e) => self.notes.push(format!("liveevents: create not sent: {e}")),
        }
        self.create_state = 1;
    }

    pub(super) fn create_answer(&mut self, p: &mut Parts<'_>, end: Result<CreateEventResponse, OnlineError>) {
        let answer = match end {
            Ok(answer) => answer,
            Err(e) => {
                let code = if status(&e) == 0x000E_0800 { 1 } else { 4 };
                self.messages.push(Message::CreateResult(code));
                return;
            }
        };
        let d = &answer.event;
        if answer.joined {
            let mut posted = super::cache::Entry::new(d.event);
            posted.track = d.track;
            posted.ends_at = d.ends_at;
            posted.entry_fee = d.entry_fee;
            posted.unk_sprt = 0;
            self.post_joined(p, &posted, None, super::brackets::NONE);
            p.profile.add_persistent_stat(stat::COMPETED_CUSTOM, 1);
            self.count_joined();
            match d.win.score {
                ScoreId::Time => p.profile.add_persistent_stat(stat::COMPETED_RACE, 1),
                ScoreId::Views => p.profile.add_persistent_stat(stat::COMPETED_TRICK, 1),
                ScoreId::Descended => p.profile.add_persistent_stat(stat::COMPETED_SURVIVE, 1),
            }
        }
        let mut f = super::cache::Frame {
            online: &mut *p.online,
            now: p.now,
            dt: 0.0,
            clock_ms: self.clock_ms,
            messages: &mut self.messages,
            notifications: p.notifications,
            drops: &mut *p.drops,
        };
        self.cache.insert_created(&mut f, d, answer.joined);
        self.messages.push(Message::SelectedGlobeNode { event: d.event });
        let fee = self.record.as_ref().map_or(0, |r| r.entry_fee);
        if fee > 0 {
            fe_credit(p, fee.wrapping_neg(), true, true);
        }
        self.messages.push(Message::CreateResult(0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::value_names::Registry;

    fn def() -> Definition {
        Definition {
            entry_fee: 2000,
            duration_ms: 3_600_000,
            track: DropKey(80),
            kind: 2,
            max_gear_level: 3,
            network: Network::Friends,
            hide_leaderboard: true,
            show_leader_ghost: false,
            winner_takes_all: true,
            disallow_wingsuit: true,
            disallow_rewind: true,
        }
    }

    #[test]
    fn a_3_02_create_carries_spd_and_its_own_bits() {
        use EventSetting as E;
        let disc = request(&def(), None).expect("a request");
        assert_eq!(disc.countdown_speed, None);
        let base = [E::Unk0080, E::HideLeaderboard, E::HideLeaderGhost, E::DisallowWingsuit, E::DisallowRewind];
        let with = |extra: &[E]| [&base[..], &[E::WinnerTakeAll], extra, &[E::Unk0200]].concat();
        assert_eq!(disc.settings.0, with(&[]));
        let plain = request(&def(), Some(HeadToHeadCreate::default())).expect("a request");
        assert_eq!(plain.countdown_speed, Some(1));
        assert_eq!(plain.settings.0, disc.settings.0);
        let timer_only = HeadToHeadCreate { heat_timer: 2, ..HeadToHeadCreate::default() };
        assert_eq!(request(&def(), Some(timer_only)).expect("a request").countdown_speed, Some(1));
        let h2h = HeadToHeadCreate { head_to_head: true, heat_timer: 2, disallow_gear: true };
        let r = request(&def(), Some(h2h)).expect("a request");
        assert_eq!(r.countdown_speed, Some(2));
        let gear = [E::DisallowIceAxe, E::DisallowArmour, E::DisallowThermal, E::DisallowOxygen, E::DisallowHeadLamp];
        assert_eq!(r.settings.0, with(&[&[E::HeadToHead][..], &gear, &[E::DisallowPulseGoggles]].concat()));
        let slow = HeadToHeadCreate { head_to_head: true, ..HeadToHeadCreate::default() };
        assert_eq!(request(&def(), Some(slow)).expect("a request").countdown_speed, Some(0));
        for byte in [3, 0x80, u8::MAX] {
            let odd = HeadToHeadCreate { head_to_head: true, heat_timer: byte, disallow_gear: false };
            let r = request(&def(), Some(odd)).expect("a request");
            assert_eq!(r.countdown_speed, Some(byte));
            assert_eq!(ssx_ridernet_proto::Validate::validate(&r), Ok(()), "the request's checks pass {byte}");
        }
        assert!(request(&Definition { kind: 3, ..def() }, None).is_err());
    }

    #[test]
    fn the_3_02_inputs_come_from_its_own_slots() {
        let mut v = UiValues::with_registry(Registry::Tu302);
        assert_eq!(HeadToHeadCreate::read(&v), HeadToHeadCreate::default(), "never written: 0");
        v.set_bool(v.id("LIVEEVENT_CreateH2HEvent").expect("3.02's name"), true);
        v.set_int(v.id("LIVEEVENT_CreateHeatTimer").expect("3.02's name"), 0x100);
        v.set_int(v.id("LIVEEVENT_CreateDisallowGear").expect("3.02's name"), 2);
        let read = HeadToHeadCreate::read(&v);
        assert_eq!(read, HeadToHeadCreate { head_to_head: true, heat_timer: 0, disallow_gear: true }, "bytes");
    }
}
