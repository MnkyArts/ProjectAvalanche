use super::*;
use crate::game::loc::{Language, Localization};
use crate::game::plain::Plain;
use crate::game::ridernet::NoRiderNet;

struct Front {
    fe: FrontEnd,
    values: UiValues,
    loc: Localization,
    nav: Vec<String>,
}

impl Front {
    fn new() -> Self {
        let fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
        let mut loc = Localization::empty(Language::English);
        for (key, text) in crate::game::port::builtin_strings().expect("the port's strings") {
            loc.add_port_string(&key, &text).expect("a port string");
        }
        Front { fe, values: UiValues::new(), loc, nav: Vec::new() }
    }

    fn call(&mut self, f: impl FnOnce(&mut FrontEnd, &mut FeEnv)) {
        let mut ridernet = NoRiderNet::default();
        let mut cache = Default::default();
        let geocache = crate::game::geocache::GeoCache::new(0);
        let mut env = FeEnv {
            values: &mut self.values,
            loc: &mut self.loc,
            nav_events: &mut self.nav,
            nav_idle: true,
            ridernet: &mut ridernet,
            live_events: (&mut cache, 0),
            geocache: &geocache,
        };
        f(&mut self.fe, &mut env);
    }

    fn enabled(&self) -> Vec<(String, bool)> {
        let mut lib = crate::display::tests::empty_lib();
        let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
        let mut cx = vm.ctx(&mut lib, &mut player);
        let o = build(&mut cx, &self.values);
        cx.enumerate(&o)
            .iter()
            .map(|k| {
                let v = cx.get_member(&o, k).unwrap_or_default();
                (k.to_string(), matches!(v, Value::Bool(true)))
            })
            .collect()
    }

    fn update(&mut self) -> Vec<String> {
        self.fe.publish.clear();
        self.call(update);
        self.values.clear_dirty();
        std::mem::take(&mut self.fe.publish)
    }
}

#[test]
fn the_pass_is_held_and_only_the_connection_button_follows_the_status() {
    let mut front = Front::new();
    let fields = |connect| {
        vec![
            ("showOnlinePassButton".to_string(), false),
            ("showRedeemCodeButton".to_string(), false),
            ("showConnectToServerButton".to_string(), connect),
        ]
    };
    for (status, connect) in [(0, true), (1, true), (2, false), (-1, true)] {
        front.values.set_int(ONLINE_STATUS, status);
        assert_eq!(front.enabled(), fields(connect), "UI 0x22F = {status}");
    }
}

#[test]
fn the_update_publishes_at_the_first_update_and_at_a_status_change() {
    let mut front = Front::new();
    front.values.clear_dirty();
    assert!(front.update().is_empty(), "not constructed: no update");
    construct(&mut front.fe);
    assert!(front.fe.online_pass.live && !front.fe.online_pass.held, "0x825D3D74: +0x9C = 0");
    assert_eq!(front.update(), [DP_ENABLED]);
    assert!(front.fe.online_pass.held, "0x825D3788: the byte stored");
    assert!(front.update().is_empty());
    front.values.set_int(ONLINE_STATUS, 2);
    assert_eq!(front.update(), [DP_ENABLED]);
    assert!(front.update().is_empty());
    destroy(&mut front.fe);
    front.values.set_int(ONLINE_STATUS, 0);
    assert!(front.update().is_empty(), "destroyed: no update");
}

#[test]
fn the_actions_open_nothing() {
    let mut front = Front::new();
    let screen = front.fe.screen;
    for name in ["A_OnlinePassRedeemCode", "A_OnlinePassPurchaseOnlinePass", "A_OnlinePassSkipOnlinePass"] {
        let param = crate::game::fe::ActionParam::default();
        front.call(|fe, env| fe.action(env, "onlinepass", name, &param));
    }
    assert!(front.nav.is_empty());
    assert_eq!(front.fe.screen, screen);
    assert!(!front.values.bool(0x1B4));
}

#[test]
fn the_data_object_is_the_earnings_and_the_labels() {
    let mut front = Front::new();
    let obj = DATA;
    front.values.set_int(0x3, 1_234_567);
    let Plain::Record(fields) = obj.plain(&front.values, &mut front.loc) else { panic!("not a record") };
    let names: Vec<&str> = fields.iter().map(|(k, _)| *k).collect();
    assert_eq!(
        names,
        ["globalEventEarnings", "earningsLabel", "getPassLabel", "redeemCodeLabel", "connectToServerLabel"],
        "the constructor's order (0x825D3D98…0x825D3E38)"
    );
    let field = |name: &str| fields.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone());
    let text = |v: Option<Plain>| match v {
        Some(Plain::Str(s)) => s,
        other => panic!("not a text: {other:?}"),
    };
    assert_eq!(text(field("globalEventEarnings")), front.loc.currency32(1_234_567, true));
    for (name, key) in [
        ("earningsLabel", "TXT_ONLINE_PASS_LE_EARNINGS_LABEL"),
        ("getPassLabel", "TXT_ONLINE_PASS_GET_PASS"),
        ("redeemCodeLabel", "TXT_ONLINE_PASS_REDEEM_CODE"),
        ("connectToServerLabel", "TXT_AVA_RIDERNET_CONNECT"),
    ] {
        assert_eq!(text(field(name)), front.loc.text(key), "{name}");
    }
    assert_eq!(front.loc.text("TXT_AVA_RIDERNET_CONNECT"), "CONNECT TO RIDERNET");
}
