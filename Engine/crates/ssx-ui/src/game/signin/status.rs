use crate::game::fe::FrontEnd;
use crate::game::fe::notify::{self, GENERIC_ICON, MESSAGE_MAX, Notification, Record, TITLE_MAX};
use crate::game::liveevents::LiveEvents;
use crate::game::loc::Localization;
use crate::game::ridernet::Link;
use crate::game::value_names::ui_key;
use crate::game::values::UiValues;

pub const ONLINE_ENABLED: u16 = ui_key("USER_isonlinenabled");
pub const ONLINE_PRIVILEGE: u16 = ui_key("USER_hasonlineprivilege");
pub const ONLINE_STATUS: u16 = ui_key("USER_onlinestatus");
pub const KIND_DISCONNECT: u32 = 6;

// PORT(choice): the user's Xbox Live sign-in state (0 none, 1 local, 2 Live, which 0x8287CBF8 gives only with
// 0x830492B0('plug') == 1) is 2 while the port holds a RiderNet session, connected or not, and 1 otherwise (the port's
// profile is local once the front end's sign-in ran). The session stands for the Xbox Live account's sign-in; whether
// the service answers stands for EA's servers, which the online sign-in's check asks through its configuration fetch
// (`glue::step_check`: the service's check `FetchClientConfig`, sent again when it failed before). The console had
// Xbox Live's own sign-in.
pub fn xam_state(link: Link) -> u32 {
    if super::glue::live_bit(link) { 2 } else { 1 }
}

// PORT(choice): 'onln' is the port's link connected (the service answered its check: as the save manager reads it,
// `fe::savemgr::update`); 'plug' is a RiderNet session held, which the sign-in state 2 needs (0x8287CBF8,
// [`xam_state`]). The console asked its network layer for both; the PC port has none.
pub fn platform_tags(link: Link) -> (bool, bool) {
    (link == Link::Connected, super::glue::live_bit(link))
}

pub fn online_status_value(status: i32) -> i32 {
    match status {
        5 => 1,
        6 => 2,
        _ => 0,
    }
}

pub fn refresh_user(fe: &FrontEnd, values: &mut UiValues, link: Link) {
    let signed_in = fe.pads.active.is_some();
    let enabled = signed_in && super::glue::live_bit(link);
    // PORT(choice): every RiderNet account holds the privilege 0xFE: the port has no Xbox Live privileges or parental
    // controls, so the check answers as for a Live account that holds it, which the console's 0x8287CC00 gave only to
    // a user signed in to Xbox Live (the port's sign-in state 2, [`xam_state`]). `enter_online_mode` (0x8259CC38)
    // therefore never raises `fe_online_privilege_required_gate`.
    let privilege = signed_in && xam_state(link) == 2;
    values.set_bool(ONLINE_ENABLED, enabled);
    values.set_bool(ONLINE_PRIVILEGE, privilege);
}

pub fn disconnect_record(loc: &mut Localization, servers_down: bool, in_level: bool) -> Record {
    let (title, message) = match servers_down {
        true => ("TXT_DISCONNECT_TITLE_EA", "TXT_EA_SERVERS_DOWN"),
        false => ("TXT_DISCONNECT_TITLE", "TXT_DISCONNECT_DESC"),
    };
    let n = Notification {
        kind: KIND_DISCONNECT + u32::from(in_level),
        id: 0,
        title: notify::record_text(&loc.text(title), TITLE_MAX),
        message: notify::record_text(&loc.text(message), MESSAGE_MAX),
        icon: GENERIC_ICON.into(),
    };
    Record::keyed(n, 0)
}

fn post_disconnect(fe: &mut FrontEnd, loc: &mut Localization, link: Link, in_level: bool) {
    let (onln, plug) = platform_tags(link);
    let r = disconnect_record(loc, onln && plug, in_level);
    fe.note(format!("notification: the connection ended (0x82455550, type {})", r.head.kind));
    notify::add(fe, r);
}

pub struct Change<'a> {
    pub status: i32,
    pub previous: i32,
    pub link: Link,
    pub values: &'a mut UiValues,
    pub loc: &'a mut Localization,
}

pub fn state_changed(fe: &mut FrontEnd, live: &mut LiveEvents, c: Change<'_>) {
    live.state_changed(c.status, c.previous);
    let left = c.status < 6 && c.previous == 6;
    if left {
        live.cache.reset(&mut crate::game::liveevents::drops::FeDrops::of(fe));
        fe.boards.clear();
        fe.note("the online data cache reset (0x82413608): the live events' lists and the boards emptied");
    }
    match fe.game_mode {
        -1 if left => post_disconnect(fe, c.loc, c.link, false),
        -1 => {}
        0..=2 if left => {
            let in_level = fe.level_start.set_up;
            post_disconnect(fe, c.loc, c.link, in_level);
        }
        3 => live.state_changed(c.status, c.previous),
        _ => {}
    }
    let value = online_status_value(c.status);
    c.values.set_int(ONLINE_STATUS, value);
    if value == 2 {
        fe.hub_logged_in_once = true;
        // PORT(choice): the port sends no telemetry: the console's 0x82365320 (called here at status 6) built, once a
        // run, EA's start-up record (0x82364750: the product `ea.eac.ssxv.12.x360` and the region) and posted message
        // 0x9D0A0690, whose handler 0x828A2528 sends the telemetry event `BOOT` / `SESS` / `STRT` (version, edition
        // "Standard Edition", the country) to EA's service, which the PC port does not use.
    }
    if (c.previous < 2) != (c.status < 2) {
        refresh_user(fe, c.values, c.link);
    }
    fe.note(format!(
        "the hub's status {} → {} (0x82393E30): 0x22F {value}, 0x22D {}, 0x22E {}",
        c.previous,
        c.status,
        c.values.bool(ONLINE_ENABLED),
        c.values.bool(ONLINE_PRIVILEGE)
    ));
}
