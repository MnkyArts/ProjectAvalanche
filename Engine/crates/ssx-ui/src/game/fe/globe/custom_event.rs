use super::*;
use crate::game::fe::ActionParam;
use crate::game::liveevents::create::Definition;
use crate::game::liveevents::front::Call;
use crate::game::liveevents::screen::{DropRecords, FeRecords};
use crate::game::liveevents::ui;
use crate::game::value_names::ui_key;
use ssx_ridernet_proto::DropKey;
use ssx_ridernet_proto::liveevents::Network;

pub const PROVIDER: &str = "customevent";
pub const DP_ENTRY_FEE: &str = "dp_custom_event_entry_fee";
pub const DP_SCREEN_CONTROL: &str = "dp_custom_event_screen_control";

const FEE_STEP: i32 = 100;
const FEE_CEILING: i32 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Write {
    Byte,
    Int,
    Bool,
}

struct Spec {
    dp: &'static str,
    title: &'static str,
    ui: u16,
    write: Write,
    options: &'static [(&'static str, i32)],
    initial: usize,
}

const SPECS: [Spec; 9] = [
    Spec {
        dp: "dp_custom_event_win_condition",
        title: "TXT_LIVEEVENT_EVENT_EVENT_TYPE",
        ui: 0x197,
        write: Write::Byte,
        options: &[("TXT_RACE", 0), ("TXT_TRICK", 1)],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_duration",
        title: "TXT_LIVEEVENT_EVENT_DURATION",
        ui: 0x195,
        write: Write::Int,
        options: &[
            ("TXT_10_MIN", 600_000),
            ("TXT_20_MIN", 1_200_000),
            ("TXT_30_MIN", 1_800_000),
            ("TXT_1_HOUR", 3_600_000),
            ("TXT_3_HOUR", 10_800_000),
            ("TXT_12_HOUR", 43_200_000),
            ("TXT_1_DAY", 86_400_000),
            ("TXT_3_DAY", 259_200_000),
            ("TXT_1_WEEK", 604_800_000),
        ],
        initial: 3,
    },
    Spec {
        dp: "dp_custom_event_hide_leaderboard",
        title: "TXT_LIVEEVENT_EVENT_LEADERBOARD_HIDE",
        ui: 0x198,
        write: Write::Bool,
        options: &[("TXT_NO", 0), ("TXT_YES", 1)],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_ghost_leader",
        title: "TXT_LIVEEVENT_EVENT_GHOST_LEADER_VISIBLE",
        ui: 0x199,
        write: Write::Bool,
        options: &[("TXT_YES", 1), ("TXT_NO", 0)],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_payout",
        title: "TXT_LIVEEVENT_EVENT_PAYOUT",
        ui: 0x19A,
        write: Write::Bool,
        options: &[("TXT_STANDARD_BRACKET", 0), ("TXT_WINNER_TAKES_ALL", 1)],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_entry_qualification",
        title: "TXT_LIVEEVENT_EVENT_OPEN_TO",
        ui: 0x19B,
        write: Write::Byte,
        options: &[("TXT_FRIENDS_ONLY", 0), ("TXT_FRIENDS_OF_FRIENDS", 1), ("TXT_EVERYONE", 2)],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_gear_level",
        title: "TXT_LIVEEVENT_EVENT_GEAR_LEVEL",
        ui: 0x196,
        write: Write::Byte,
        options: &[
            ("TXT_ANY", 0),
            ("TXT_1", 1),
            ("TXT_2", 2),
            ("TXT_3", 3),
            ("TXT_4", 4),
            ("TXT_5", 5),
            ("TXT_6", 6),
            ("TXT_7", 7),
            ("TXT_8", 8),
            ("TXT_9", 9),
            ("TXT_10", 10),
        ],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_wing_suit",
        title: "TXT_LIVEEVENT_EVENT_WINGSUIT_ALLOWED",
        ui: 0x19C,
        write: Write::Bool,
        options: &[("TXT_YES", 0), ("TXT_NO", 1)],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_rewind",
        title: "TXT_LIVEEVENT_EVENT_REWIND_ENABLED",
        ui: 0x19D,
        write: Write::Bool,
        options: &[("TXT_YES", 0), ("TXT_NO", 1)],
        initial: 0,
    },
];

const SURVIVE: (&str, i32) = ("TXT_SURVIVE", 2);

const SPECS_302: [Spec; 10] = [
    Spec {
        dp: "dp_custom_event_win_condition",
        title: "TXT_LIVEEVENT_EVENT_EVENT_TYPE",
        ui: ui_key("LIVEEVENT_CreateType"),
        write: Write::Byte,
        options: &[("TXT_RACE", 0), ("TXT_TRICK", 1)],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_duration",
        title: "TXT_LIVEEVENT_EVENT_DURATION",
        ui: ui_key("LIVEEVENT_CreateDuration"),
        write: Write::Int,
        options: SPECS[1].options,
        initial: 3,
    },
    Spec {
        dp: "dp_custom_event_ghost_leader",
        title: "TXT_LIVEEVENT_EVENT_GHOST_LEADER_VISIBLE",
        ui: ui_key("LIVEEVENT_CreateShowLeaderGhost"),
        write: Write::Byte,
        options: &[("TXT_YES", 1), ("TXT_NO", 0)],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_payout",
        title: "TXT_LIVEEVENT_EVENT_PAYOUT",
        ui: ui_key("LIVEEVENT_CreateWinnerTakeAll"),
        write: Write::Byte,
        options: &[("TXT_STANDARD_BRACKET", 0), ("TXT_WINNER_TAKES_ALL", 1)],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_entry_qualification",
        title: "TXT_LIVEEVENT_EVENT_OPEN_TO",
        ui: ui_key("LIVEEVENT_CreateNetworkSize"),
        write: Write::Byte,
        options: &[("TXT_FRIENDS_ONLY", 0), ("TXT_FRIENDS_OF_FRIENDS", 1), ("TXT_EVERYONE", 2)],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_heat_timer",
        title: "TXT_LIVEEVENT_EVENT_HEAT_TIMER",
        ui: ui_key("LIVEEVENT_CreateHeatTimer"),
        write: Write::Byte,
        options: &[("TXT_RELAXED", 0), ("TXT_STANDARD", 1), ("TXT_HYPER", 2)],
        initial: 1,
    },
    Spec {
        dp: "dp_custom_event_gear_level",
        title: "TXT_LIVEEVENT_EVENT_GEAR_LEVEL",
        ui: ui_key("LIVEEVENT_CreateMaxGearLevel"),
        write: Write::Byte,
        options: SPECS[6].options,
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_gear",
        title: "TXT_LIVEEVENT_EVENT_GEAR_ALLOWED",
        ui: ui_key("LIVEEVENT_CreateDisallowGear"),
        write: Write::Byte,
        options: &[("TXT_YES", 0), ("TXT_NO", 1)],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_wing_suit",
        title: "TXT_LIVEEVENT_EVENT_WINGSUIT_ALLOWED",
        ui: ui_key("LIVEEVENT_CreateDisallowWingsuit"),
        write: Write::Byte,
        options: &[("TXT_YES", 0), ("TXT_NO", 1)],
        initial: 0,
    },
    Spec {
        dp: "dp_custom_event_rewind",
        title: "TXT_LIVEEVENT_EVENT_REWIND_ENABLED",
        ui: ui_key("LIVEEVENT_CreateDisallowRewind"),
        write: Write::Byte,
        options: &[("TXT_YES", 0), ("TXT_NO", 1)],
        initial: 0,
    },
];

const DURATIONS_H2H: [(&str, i32); 7] = [
    ("TXT_10_MIN", 600_000),
    ("TXT_15_MIN", 900_000),
    ("TXT_20_MIN", 1_200_000),
    ("TXT_25_MIN", 1_500_000),
    ("TXT_30_MIN", 1_800_000),
    ("TXT_45_MIN", 2_700_000),
    ("TXT_1_HOUR", 3_600_000),
];
const DURATION_H2H_INITIAL: usize = 2;

const FEE_RUNGS_302: [(i32, i32); 4] =
    [(50_000, 25_000), (100_000, 50_000), (1_000_000, 100_000), (10_000_000, 1_000_000)];
const FEE_TOP_STEP_302: i32 = 10_000_000;
const FEE_CEILING_302: i32 = 100_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    pub index: usize,
    pub options: Vec<(&'static str, i32)>,
}

impl Control {
    pub fn value(&self) -> i32 {
        self.options.get(self.index).map_or(0, |o| o.1)
    }

    fn step(&mut self, step: i32) {
        let len = self.options.len();
        let moved = i64::try_from(self.index).unwrap_or(i64::MAX).saturating_add(i64::from(step));
        self.index = match usize::try_from(moved) {
            Err(_) => len.saturating_sub(1),
            Ok(i) if i >= len => 0,
            Ok(i) => i,
        };
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomEvent {
    pub controls: Vec<Control>,
    pub fee: i32,
    pub title_update_302: bool,
    pub head_to_head: bool,
}

impl CustomEvent {
    pub fn construct(event_type: Option<i64>) -> Self {
        let survive = matches!(event_type, Some(3 | 4));
        let controls = SPECS
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let mut options = s.options.to_vec();
                if i == 0 && survive {
                    options.push(SURVIVE);
                }
                Control { index: s.initial, options }
            })
            .collect();
        CustomEvent { controls, fee: 0, title_update_302: false, head_to_head: false }
    }

    pub fn construct_302(event_type: Option<i64>, head_to_head: bool) -> Self {
        let survive = matches!(event_type, Some(3 | 4)) && !head_to_head;
        let controls = SPECS_302
            .iter()
            .enumerate()
            .map(|(i, s)| match i {
                0 if survive => Control { index: s.initial, options: [s.options, &[SURVIVE][..]].concat() },
                1 if head_to_head => Control { index: DURATION_H2H_INITIAL, options: DURATIONS_H2H.to_vec() },
                _ => Control { index: s.initial, options: s.options.to_vec() },
            })
            .collect();
        CustomEvent { controls, fee: 0, title_update_302: true, head_to_head }
    }

    fn specs(&self) -> &'static [Spec] {
        if self.title_update_302 { &SPECS_302 } else { &SPECS }
    }

    pub fn step_fee(&mut self, next: bool, steps: i32, bank: i32) {
        if self.title_update_302 {
            self.step_fee_302(next, bank);
            return;
        }
        let ceiling = bank.min(FEE_CEILING);
        let by = steps.wrapping_mul(FEE_STEP);
        let fee = if next { self.fee.wrapping_add(by) } else { self.fee.wrapping_sub(by) };
        self.fee = if fee < 0 {
            ceiling
        } else if fee > ceiling {
            0
        } else {
            fee
        };
    }

    pub fn step_fee_302(&mut self, next: bool, bank: i32) {
        let ceiling = match FEE_RUNGS_302.iter().find(|&&(bound, _)| bank < bound) {
            Some(&(_, step)) => (bank / step) * step,
            None if bank < FEE_CEILING_302 => (bank / FEE_TOP_STEP_302) * FEE_TOP_STEP_302,
            None => FEE_CEILING_302,
        };
        let fee = self.fee;
        let fee = if next {
            let step = FEE_RUNGS_302.iter().find(|&&(bound, _)| fee < bound).map_or(FEE_TOP_STEP_302, |r| r.1);
            fee.wrapping_add(step)
        } else {
            let step = FEE_RUNGS_302.iter().find(|&&(bound, _)| fee <= bound).map_or(FEE_TOP_STEP_302, |r| r.1);
            fee.wrapping_sub(step)
        };
        self.fee = if fee < 0 {
            ceiling
        } else if fee > ceiling {
            0
        } else {
            fee
        };
    }
}

fn records(fe: &FrontEnd) -> FeRecords<'_> {
    FeRecords { career: &fe.career, quick: &fe.quick_track.made, class: &fe.ui_drops }
}

pub fn construct(fe: &mut FrontEnd, values: &UiValues) {
    let event_type = records(fe).record(fe.globe.drop).map(|e| e.event_type);
    fe.globe.custom_event = Some(if fe.executable.runs_head_to_head() {
        CustomEvent::construct_302(event_type, values.int(ui::CREATE_H2H_EVENT) as u8 != 0)
    } else {
        CustomEvent::construct(event_type)
    });
}

pub fn destroy(fe: &mut FrontEnd) {
    fe.globe.custom_event = None;
}

pub fn build(fe: &FrontEnd, cx: &mut Ctx, loc: &mut Localization, dp: &str) -> Option<Value> {
    let p = fe.globe.custom_event.as_ref()?;
    if dp == DP_SCREEN_CONTROL {
        return p.title_update_302.then(|| Value::Number(f64::from(u8::from(p.head_to_head))));
    }
    let (title, label) = if dp == DP_ENTRY_FEE {
        let label = if p.fee == 0 { loc.text("TXT_FREE") } else { loc.currency32(p.fee, true) };
        let title = if p.head_to_head { "TXT_LIVEEVENT_EVENT_HEAT_COST" } else { "TXT_LIVEEVENT_EVENT_DROP_COST" };
        (loc.text(title), label)
    } else {
        let (i, spec) = p.specs().iter().enumerate().find(|(_, s)| s.dp == dp)?;
        let c = p.controls.get(i)?;
        let key = c.options.get(c.index).map_or("", |o| o.0);
        (loc.text(spec.title), loc.text(key))
    };
    let o = Value::Object(cx.new_object());
    let _ = cx.set_member(&o, "title", Value::str(&title));
    let _ = cx.set_member(&o, "label", Value::str(&label));
    let _ = cx.set_member(&o, "bEnabled", Value::Bool(true));
    Some(o)
}

fn fctiwz(v: f64) -> i32 {
    if v.is_nan() { i32::MIN } else { v as i32 }
}

pub fn data_action(fe: &mut FrontEnd, env: &mut FeEnv, dp: &str, action: &str, param: &ActionParam) {
    match action {
        "A_GamePreviousScreen" => {
            env.nav_events.push("previous".into());
            fe.note("customevent: previous");
        }
        "A_GameAdvanceScreen" => advance(fe, env),
        "A_TogglePreviousItem" | "A_ToggleNextItem" => {
            let next = action == "A_ToggleNextItem";
            let bank = crate::game::bank::balance_word(env.values);
            let Some(p) = fe.globe.custom_event.as_mut() else { return };
            if dp == DP_ENTRY_FEE {
                p.step_fee(next, fctiwz(param.number), bank);
            } else if let Some(i) = p.specs().iter().position(|s| s.dp == dp) {
                if let Some(c) = p.controls.get_mut(i) {
                    c.step(if next { 1 } else { -1 });
                }
            } else {
                return;
            }
            fe.publish.push(dp.to_string());
        }
        _ => {}
    }
}

fn advance(fe: &mut FrontEnd, env: &mut FeEnv) {
    let Some(p) = fe.globe.custom_event.as_ref() else { return };
    for (s, c) in p.specs().iter().zip(&p.controls) {
        let v = c.value();
        match s.write {
            Write::Byte => env.values.set_int(s.ui, i32::from(v as u8)),
            Write::Int => env.values.set_int(s.ui, v),
            Write::Bool => env.values.set_bool(s.ui, v as u8 != 0),
        }
    }
    env.values.set_int(ui_key("LIVEEVENT_CreateCost"), p.fee);
    if p.title_update_302 {
        fe.note("customevent: the settings to 3.02's LIVEEVENT_Create… values; FE manager event 4 (TU2 0x823E0000)");
    } else {
        fe.note("customevent: the settings to UI 0x194 … 0x19D; FE manager event 4 (0x82406AA0)");
    }
    match definition(env.values, fe.globe.drop) {
        Some(d) => fe.live_calls.push(Call::Create(d)),
        None => fe.note("customevent: LIVEEVENT_CreateNetworkSize is not 0, 1 or 2: no creation asked"),
    }
}

pub fn definition(values: &UiValues, drop: u32) -> Option<Definition> {
    // PORT(choice): a `LIVEEVENT_CreateNetworkSize` (UI 0x19B) other than 0, 1 or 2 asks for no creation: the port's
    // protocol carries `DEGS` as the three sizes it names. The console copied the byte into `DEGS`; its create screen
    // writes only 0, 1 and 2 there (the control at provider +0x14C, 0x82607500…0x82607508).
    let network = match values.int(0x19B) as u8 {
        0 => Network::Friends,
        1 => Network::FriendsOfFriends,
        2 => Network::Everyone,
        _ => return None,
    };
    Some(Definition {
        entry_fee: values.int(0x194),
        duration_ms: values.int(0x195) as u32,
        track: DropKey(drop),
        kind: values.int(0x197) as u8,
        max_gear_level: values.int(0x196) as u8,
        network,
        hide_leaderboard: values.bool(0x198),
        show_leader_ghost: values.bool(0x199),
        winner_takes_all: values.bool(0x19A),
        disallow_wingsuit: values.bool(0x19C),
        disallow_rewind: values.bool(0x19D),
    })
}

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str, param: &ActionParam) {
    if action == "A_LiveEventCreateResult" {
        create_result(fe, env, param.number != 0.0);
    }
}

fn create_result(fe: &mut FrontEnd, env: &mut FeEnv, created: bool) {
    if created {
        let key = records(fe).lookup(fe.globe.drop).key();
        fe.equipment.drop = key;
        fe.current_drop = key;
        fe.note(format!("customevent: created; the drop {key:#010x} current; globalevent_creation_success"));
        env.nav_events.push("globalevent_creation_success".into());
    } else {
        fe.note("customevent: not created; globalevent_creation_failure");
        env.nav_events.push("globalevent_creation_failure".into());
    }
}
