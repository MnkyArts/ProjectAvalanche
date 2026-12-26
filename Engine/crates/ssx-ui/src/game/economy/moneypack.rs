use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::signin::{glue::live_bit, status::platform_tags};

use super::PACKS;
use super::dime::NEVER_SHOW;

const POPUP_IS_ACTIVE: u16 = crate::game::fe::pause::POPUP_IS_ACTIVE;
const ONLINE_STATUS: u16 = 0x22F;
use crate::game::fe::popup::POPUP_BODY;
pub const MAX_BANK: i64 = 1_000_000_000;
pub const WAIT_COUNT: i32 = 600;
pub const REQUEST_SOUND: i32 = 2;
pub const BUSY_KIND: usize = 0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MoneyPacks {
    pub live: bool,
    pub last_online: i32,
    pub count: i32,
    pub wait_queued: bool,
    pub wait_shown: bool,
    pub queued: String,
}

pub fn construct(fe: &mut FrontEnd) {
    fe.economy.packs = MoneyPacks { live: true, last_online: 3, ..Default::default() };
}

pub fn destroy(fe: &mut FrontEnd) {
    fe.economy.packs.live = false;
}

pub fn request(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.note("A_EconomyRequestMoney: FERequestMoneyMessage (0xB51717C5)");
    fe.play_sound(REQUEST_SOUND);
    if !live_bit(env.ridernet.link()) {
        return result(fe, env, 0, 4);
    }
    if fe.profile.credits() >= MAX_BANK {
        return result(fe, env, 0, 8);
    }
    if fe.economy.dime.content.category(PACKS).is_none() {
        return result(fe, env, 0, 2);
    }
    if !fe.economy.gate {
        return result(fe, env, 0, 1);
    }
    let summaries = fe.economy.dime.category_records(PACKS).iter().filter(|r| !r.name.starts_with(NEVER_SHOW)).count();
    if summaries == 0 {
        return result(fe, env, 0, 2);
    }
    fe.note(format!("0x82396250: {summaries} offer(s), but the rows' label (DIME entry +0x118) is not decoded"));
}

pub fn waiting_popup(fe: &mut FrontEnd) {
    let p = &mut fe.economy.packs;
    if !p.live {
        return;
    }
    p.wait_queued = true;
    p.queued = "moneypack_waiting_popup".into();
    fe.input_lock += 1;
    fe.note("A_EconomyMoneyPackWaitingPopup: FE manager +0xDC, FEPendDisconnectHandlingMessage (0x5F180CE2) {0}");
    crate::game::liveevents::disconnect::post(
        fe,
        crate::game::liveevents::disconnect::FeNotification::PendDisconnect(0),
    );
}

pub fn popup_of(code: i32) -> Option<&'static str> {
    Some(match code {
        1 => "moneypack_noconnection_popup",
        2 => "moneypack_nooffers_popup",
        3 => "moneypack_parental_popup",
        4 => "moneypack_nofirstpartyconn_popup",
        5 => "moneypack_addmoney_popup",
        8 => "moneypack_max_bank_popup",
        _ => return None,
    })
}

pub fn result(fe: &mut FrontEnd, env: &mut FeEnv, value: i32, code: i32) {
    fe.note(format!("FEMoneyPackAddedMessage (0x02D2377F) {{{value}, {code}}}"));
    if !fe.economy.packs.live {
        return;
    }
    let p = &mut fe.economy.packs;
    let close = if p.wait_queued || p.wait_shown {
        let shown = p.wait_shown;
        if !shown {
            p.queued.clear();
        }
        (p.count, p.wait_queued, p.wait_shown) = (0, false, false);
        fe.input_lock -= 1;
        shown
    } else {
        false
    };
    if close {
        fe.busy.release(env, BUSY_KIND);
        env.nav_events.push("moneypack_close_waiting_popup".into());
    }
    if let Some(popup) = popup_of(code) {
        if code == 1 {
            let key = if platform_tags(env.ridernet.link()).0 {
                "TXT_ADDMONEY_ERROR_POPUP_MESSAGE_NO_CONNECTION"
            } else {
                "TXT_ADDMONEY_ERROR_POPUP_MESSAGE_NO_FIRST_PARTY_CONNECTION"
            };
            let text = env.loc.text(key);
            env.values.set_str(POPUP_BODY, text);
        }
        fe.economy.packs.queued = popup.to_string();
    }
    if fe.game_mode == 3 {
        if fe.signin.hub.manager.service_connected() {
            fe.note("0x825F2820: game mode 3, 0x82401E28 answered 1: the queued popup kept");
        } else {
            fe.economy.packs.queued.clear();
            fe.note("0x825F2824: game mode 3, 0x82401E28 answered 0: the queued popup cleared");
        }
    }
    fe.note("FEResumeDisconnectHandlingMessage (0x1FF54004)");
    crate::game::liveevents::disconnect::post(
        fe,
        crate::game::liveevents::disconnect::FeNotification::ResumeDisconnect,
    );
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    if !fe.economy.packs.live {
        return;
    }
    if !fe.economy.packs.queued.is_empty() && !env.values.bool(POPUP_IS_ACTIVE) {
        let p = &mut fe.economy.packs;
        let name = std::mem::take(&mut p.queued);
        env.nav_events.push(name);
        if p.wait_queued {
            (p.count, p.wait_queued, p.wait_shown) = (WAIT_COUNT, false, true);
            fe.busy.add(env, BUSY_KIND);
        } else if p.wait_shown {
            p.count -= 1;
            if p.count <= 0 {
                result(fe, env, 0, 7);
            }
        }
    }
    let online = env.values.int(ONLINE_STATUS);
    let p = &mut fe.economy.packs;
    if online != p.last_online {
        p.last_online = online;
        if online == 0 && (p.wait_queued || p.wait_shown) {
            result(fe, env, 0, 1);
        }
    }
}
