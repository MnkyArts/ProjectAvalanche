use super::{LiveEvents, Parts};
use crate::game::fe::pause::reason;
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::loc::Localization;
use crate::game::values::UiValues;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeNotification {
    PendDisconnect(u32),
    ResumeDisconnect,
    EnterOnlineMode,
    LoadLatched,
    EnterGameplay,
    EndGameplay,
    CompleteUnloadingGameplay,
    RestartGameplay,
}

impl FeNotification {
    pub fn id(self) -> u32 {
        match self {
            Self::PendDisconnect(_) => 0x5F18_0CE2,
            Self::ResumeDisconnect => 0x1FF5_4004,
            Self::EnterOnlineMode => 0x361B_3C4C,
            Self::LoadLatched => 0xB5FD_CDC2,
            Self::EnterGameplay => 0x886E_E698,
            Self::EndGameplay => 0x035D_CDD3,
            Self::CompleteUnloadingGameplay => 0x0541_811E,
            Self::RestartGameplay => 0x5A5A_5C39,
        }
    }
}

pub fn post(fe: &mut FrontEnd, n: FeNotification) {
    let event_mode = fe.game_mode == 3;
    fe.live_calls.push(super::front::Call::Post(n, event_mode));
}

pub fn queue(fe: &mut FrontEnd, n: FeNotification) {
    fe.live_calls.push(super::front::Call::Queued(n));
}

impl LiveEvents {
    pub fn fe_notification(&mut self, n: FeNotification, event_mode: bool) {
        match n {
            FeNotification::PendDisconnect(word) => {
                if word == 1 {
                    self.ending_notice = false;
                }
                self.notice = false;
            }
            FeNotification::ResumeDisconnect => self.notice = true,
            _ if !event_mode => {}
            FeNotification::EnterOnlineMode => {
                if self.notice {
                    self.ending_notice = false;
                }
                self.notice = true;
            }
            FeNotification::EnterGameplay => self.notice = true,
            FeNotification::LoadLatched | FeNotification::EndGameplay | FeNotification::RestartGameplay => {
                self.notice = false;
            }
            FeNotification::CompleteUnloadingGameplay => {
                self.ending_notice = false;
                self.notice = false;
            }
        }
    }

    pub fn meta_update(&mut self, p: &mut Parts<'_>, xam_state: u32) -> bool {
        self.tick(p);
        self.online_notice(p.values, p.loc, xam_state)
    }

    fn online_notice(&mut self, values: &mut UiValues, loc: &mut Localization, xam_state: u32) -> bool {
        if !self.ending_notice || !self.notice {
            return false;
        }
        let key = if xam_state == 2 {
            "TXT_FAILED_TO_CONECT_TO_EASERVERS"
        } else {
            "TXT_FAILED_SIGN_IN_TO_FIRST_PARTY_NETWORK"
        };
        values.set_str(crate::game::fe::popup::POPUP_BODY, loc.text(key));
        self.ending_notice = false;
        self.notes.push(format!("liveevents: the online notice (0x8242C018): UI 0x99 {key}, message 0xC7F19472"));
        true
    }
}

pub fn notice_posted(fe: &mut FrontEnd) {
    fe.note("message 0xC7F19472 → 0x82407BB8: A_LiveEventOnlineDisconnected, A_GameTutorialOnlineDisconnected");
    for action in ["A_LiveEventOnlineDisconnected", "A_GameTutorialOnlineDisconnected"] {
        fe.game_actions.push((action.into(), crate::game::fe::ActionParam::default()));
    }
    if fe.simulation {
        fe.game_pause.set(reason::R2, true);
        fe.note("message 0xC7F19472 → 0x82373E88: the pause manager's reason 2 asked for");
    }
}

pub fn online_disconnected(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.note("A_LiveEventOnlineDisconnected (0x825F3134): close_activity_feed, globalevent_disconnect");
    env.nav_events.push("close_activity_feed".into());
    env.nav_events.push("globalevent_disconnect".into());
    let packs = &mut fe.economy.packs;
    if packs.wait_shown {
        (packs.wait_shown, packs.count) = (false, 0);
        fe.input_lock -= 1;
        fe.busy.release(env, crate::game::economy::moneypack::BUSY_KIND);
        fe.note("A_LiveEventOnlineDisconnected: the waiting popup's state cleared, FE manager +0xD8, busy count off");
    }
    refund_reserved_fee(fe, env);
    crate::game::fe::savemgr::fe_manager_save(fe, env);
}

pub fn refund_reserved_fee(fe: &mut FrontEnd, env: &mut FeEnv) {
    let fee = env.values.int(crate::game::fe::globe::live::RESERVED_DROP_COST);
    if fee >= 0 {
        fe.profile.add_credits(i64::from(fee), false);
        crate::game::bank::adjust(env.values, i64::from(fee));
        fe.note(format!("the refund (0x825EF450): {fee} back through the FE manager's +0xA0"));
    }
    env.values.set_int(crate::game::fe::globe::live::RESERVED_DROP_COST, 0);
}
