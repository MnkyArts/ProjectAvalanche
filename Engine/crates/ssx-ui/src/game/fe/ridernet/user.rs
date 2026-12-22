use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::loc::Localization;
use crate::game::values::UiValues;

#[derive(Clone, Debug, Default)]
pub struct UserData {
    pub drop_info_shown: bool,
    pub adjust: i64,
    pub endless: bool,
}

const ENDLESS: char = '\u{221E}';

fn endless_shown(fe: &FrontEnd) -> bool {
    let drawn = || fe.ava.glyphs.as_ref().is_some_and(|g| g.contains(&ENDLESS)) || crate::fallback::draws(ENDLESS);
    fe.user.endless && drawn()
}

// PORT(choice): while a package's `credits.neverSpent` is on, the bank is shown as an infinity sign where the menus'
// font or a fallback draws one; the profile's credits, the bank's value (0x228) and the price a purchase shows beside
// it stay as they are. The console has no packages.
fn bank_text(fe: &FrontEnd, loc: &mut Localization, bank: i64) -> String {
    if endless_shown(fe) {
        loc.with_currency_symbol(ENDLESS.encode_utf8(&mut [0; 4]))
    } else {
        loc.currency(bank, true)
    }
}

/// The credits gained or spent, shown beside the bank. Beside the infinity sign a gain has a plus, and after a run
/// room before it: that screen's movie centres it at a place it takes from the bank text's length, which the sign is
/// too short for, so the spaces grow with the amount and it starts at the same place (the equipment screens' movie
/// leaves enough).
fn adjustment_text(fe: &FrontEnd, loc: &mut Localization, adjust: i64, sign: bool) -> String {
    use crate::game::fe::screens::id::{EQUIPMENT, EQUIPMENT_INVENTORY};
    let text = loc.currency(adjust, true);
    match fe.screen {
        _ if !sign || adjust <= 0 => text,
        EQUIPMENT | EQUIPMENT_INVENTORY => format!("+{text}"),
        _ => format!("{}+{text}", " ".repeat((2 * text.chars().count()).saturating_sub(4))),
    }
}

pub const DP_DIMMER: &str = "dp_dimmer_state";

#[derive(Clone, Debug, Default)]
pub struct Dimmer {
    pub state: String,
    pub action: i32,
    pub queue: std::collections::VecDeque<(i32, String)>,
}

impl Dimmer {
    pub fn nav(&mut self, name: &str, arg: &str) {
        let entry = match name {
            "set_dimmer_state" => (0, arg.to_string()),
            "push_dimmer_state" => (1, arg.to_string()),
            _ => (2, String::new()),
        };
        self.queue.push_back(entry);
    }

    pub fn drain(&mut self) -> Vec<(i32, String)> {
        let out: Vec<(i32, String)> = self.queue.drain(..).collect();
        if let Some((a, s)) = out.last() {
            self.action = *a;
            self.state = s.clone();
        }
        out
    }
}

pub fn dimmer_object(cx: &mut Ctx, action: i32, state: &str) -> Value {
    let o = Value::Object(cx.new_object());
    let _ = cx.set_member(&o, "action", Value::Number(f64::from(action)));
    let _ = cx.set_member(&o, "state", Value::str(state));
    o
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    let v = &mut *env.values;
    let endless = ssx_assets::career::switches::current().credits_never_spent;
    if std::mem::replace(&mut fe.user.endless, endless) != endless {
        fe.publish.push("dp_user_data".into());
    }
    let adjust = v.int(0x93);
    if [0x228u16, 0x22B, 0x22F].iter().any(|&i| v.is_dirty(i)) || adjust != 0 {
        fe.publish.push("dp_user_data".into());
        fe.user.adjust = i64::from(adjust);
        if adjust != 0 {
            let bank = v.int(0x228);
            v.set_int(0x228, bank + adjust);
            v.set_int(0x93, 0);
        }
    }
}

pub fn activate_feed(fe: &mut FrontEnd, _env: &mut FeEnv) {
    fe.publish.push("dp_welcome_screen_data".into());
}

pub fn feed_action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str) {
    if action == "A_GameTriggerAnimation" && fe.screen == crate::game::fe::screens::id::WELCOME_HUB {
        fe.note("FEGlobeUiTransRequestMessage (0x628144DE)");
        // TODO(guess): the globe transition's end (0x824F2210) bringing up the main menu is not traced; the port does the main-menu request's (0x8259BBD8) transition and screen 2 at once; settle: that receiver.
        env.values.set_int(0x11, 1);
        fe.go_to_screen(env, crate::game::fe::screens::id::MAIN_MENU);
    }
}

pub fn build(fe: &mut FrontEnd, cx: &mut Ctx, values: &UiValues, loc: &mut Localization, dp: &str) -> Option<Value> {
    let o = Value::Object(cx.new_object());
    if dp == "dp_drop_data" {
        let shown = fe.user.drop_info_shown && fe.equipment.map.is_none();
        let _ = cx.set_member(&o, "dropSelected", Value::Bool(shown));
        if shown {
            let panel = values.panel(crate::game::fe::globe::panel::DROP_PANEL).cloned().unwrap_or_default();
            let p = crate::game::fe::globe::panel::object(cx, &panel);
            let _ = cx.set_member(&o, "dropPanel", p);
        }
        return Some(o);
    }
    let adjust = fe.user.adjust;
    let bank = i64::from(values.int(0x228)) - adjust;
    let status = values.int(0x22F);
    let sign = endless_shown(fe);
    let adjustment = adjustment_text(fe, loc, adjust, sign);
    let (balance, new_balance) = (bank_text(fe, loc, bank), bank_text(fe, loc, bank + adjust));
    for (k, v) in [
        ("imageurl", Value::str(values.str(0x22C))),
        ("username", Value::str(values.str(0x22B))),
        ("bankBalance", Value::str(&balance)),
        ("bankAdjustment", Value::str(&adjustment)),
        ("newBankBalance", Value::str(&new_balance)),
        ("isBankAdjustmentPositive", Value::Bool(adjust >= 0)),
        ("isBankAdjustmentEnabled", Value::Bool(adjust != 0)),
        ("onlinestatus", Value::str(&loc.text(&format!("TXT_ONLINE_STATUS_{status}")))),
    ] {
        let _ = cx.set_member(&o, k, v);
    }
    Some(o)
}

pub fn build_offline(_fe: &mut FrontEnd, cx: &mut Ctx, loc: &mut Localization, dp: &str) -> Option<Value> {
    match dp {
        // TODO(guess): the panel objects' fields (the builder after the list, 0x826164F8…) are not decompiled; the port sends the fields the view reads; settle: that builder.
        "dp_welcome_screen_data" => {
            let o = Value::Object(cx.new_object());
            let _ = cx.set_member(&o, "iPanelType", Value::Number(4.0));
            let _ = cx.set_member(&o, "eventAdvance", Value::str("A_GameTriggerAnimation"));
            Some(o)
        }
        // TODO(guess): `dp_online_pass_enabled`'s fields are taken from what the main menu's and the welcome hub's `Publish` read; settle: the provider's custom object.
        _ => {
            let o = Value::Object(cx.new_object());
            for k in ["showOnlinePassButton", "showRedeemCodeButton", "showConnectToServerButton"] {
                let _ = cx.set_member(&o, k, Value::Bool(false));
            }
            for (k, key) in [
                ("getPassLabel", "TXT_ONLINE_PASS_GET_PASS"),
                ("redeemCodeLabel", "TXT_ONLINE_PASS_REDEEM_CODE"),
                ("connectToServerLabel", "TXT_CONNECT_EA_SERVER"),
                ("earningsLabel", "TXT_ONLINE_PASS_LE_EARNINGS_LABEL"),
            ] {
                let _ = cx.set_member(&o, k, Value::str(&loc.text(key)));
            }
            Some(o)
        }
    }
}
