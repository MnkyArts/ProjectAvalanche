use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::hud::{DataField, DataObject};
use crate::game::value_names::ui_key;
use crate::game::values::UiValues;

pub const DP_ENABLED: &str = "dp_online_pass_enabled";
const ONLINE_STATUS: u16 = ui_key("USER_onlinestatus");

pub const DATA: DataObject = DataObject {
    name: "dp_online_pass_data",
    literals: &[],
    statics: &[
        ("earningsLabel", "TXT_ONLINE_PASS_LE_EARNINGS_LABEL"),
        ("getPassLabel", "TXT_ONLINE_PASS_GET_PASS"),
        ("redeemCodeLabel", "TXT_ONLINE_PASS_REDEEM_CODE"),
        // PORT(choice): the main menu's X while the player is not online reads "CONNECT TO RIDERNET"
        // (`TXT_AVA_RIDERNET_CONNECT`), as it opens RiderNet's sign-in (`menu::action`, `A_MenuConnectEAServer`); the
        // console's constant was `TXT_CONNECT_EA_SERVER` ("CONNECT TO EA SERVER", 0x825D3E2C), whose button opened
        // screen 0x45 and EA's account sign-in.
        ("connectToServerLabel", "TXT_AVA_RIDERNET_CONNECT"),
    ],
    fields: &[DataField { value: 0x3, kind: 1, name: "globalEventEarnings", fmt: 2 }],
};

pub const FE_DATA: &[DataObject] = &[DATA];

// PORT(choice): every player holds the online pass, by the user's decision of 2026-12-23 (the disc's Online Pass screen
// and its purchase are not built): the provider's pass byte, which its update 0x825D3710 copies to +0x9C from the pass
// manager's +0x0C (FE manager vtable +0x10, then vtable 0x8202C21C +4 = 0x824B2DA0), is taken as 1 at every publish,
// so `showOnlinePassButton` (UI 0x22F == 2 and +0x9C == 0, 0x825D3900…0x825D392C) is never set; the service sends
// `onlinepass_enabled` clear (`features/util.rs`), so the port's pass manager byte (`activity::online_pass`) is 1 for
// every player signed in as well. The console checked the pass against EA's entitlements (0x824B3428 set +0x0C from the
// Xbox profile's records and the server's `onlinepass_enabled`); without it the main menu's Y (`A_MenuOnlinePass`) and
// the welcome hub's Y (`go_to_getonlinepass`) opened the Online Pass screen (screen 0x1B).
pub const HELD: bool = true;

#[derive(Clone, Debug, Default)]
pub struct OnlinePass {
    pub live: bool,
    pub held: bool,
}

pub fn construct(fe: &mut FrontEnd) {
    fe.online_pass = OnlinePass { live: true, held: false };
}

pub fn destroy(fe: &mut FrontEnd) {
    fe.online_pass.live = false;
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    if !fe.online_pass.live {
        return;
    }
    if env.values.is_dirty(ONLINE_STATUS) || HELD != fe.online_pass.held {
        fe.online_pass.held = HELD;
        fe.publish.push(DP_ENABLED.into());
    }
}

pub fn build(cx: &mut Ctx, values: &UiValues) -> Value {
    let online = values.int(ONLINE_STATUS) == 2;
    let pass_button = online && !HELD;
    // PORT(choice): the main menu's and the welcome hub's X "Redeem Code" (`showRedeemCodeButton`) is never shown:
    // redeeming a code belongs to the online pass's purchase, which is not built (the user's decision of 2026-12-23).
    // The console showed it to every player online (UI 0x22F == 2, r30 passed at 0x825D3944), and its
    // `A_OnlinePassRedeemCode` (0x825D4870) locked the main menu's input (UI 0x1B4) and asked the pass manager for the
    // redemption (vtable 0x8202C21C +8 = 0x824B3CF8: its state 1, then 0x8249BFA8).
    let redeem_button = false;
    let o = Value::Object(cx.new_object());
    for (k, v) in [
        ("showOnlinePassButton", pass_button),
        ("showRedeemCodeButton", redeem_button),
        ("showConnectToServerButton", !online),
    ] {
        let _ = cx.set_member(&o, k, Value::Bool(v));
    }
    o
}

// PORT(choice): none of them does anything: the Online Pass screen, the code's redemption and the pass's purchase are
// not built (the user's decision of 2026-12-23). The console's `A_OnlinePassRedeemCode` set UI 0x1B4 and called the
// pass manager's vtable +8 (0x824B3CF8), `A_OnlinePassPurchaseOnlinePass` its +0xC (0x824B3EB0: state 3, then
// 0x8249BEF8, the marketplace), and `A_OnlinePassSkipOnlinePass` posted the message 0xCA33FF03.
pub fn action(fe: &mut FrontEnd, action: &str) {
    fe.note(format!("onlinepass: {action} opens nothing (the Online Pass is not built)"));
}

#[cfg(test)]
mod tests;
