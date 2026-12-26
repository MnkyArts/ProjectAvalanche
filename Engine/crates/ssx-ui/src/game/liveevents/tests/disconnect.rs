use ssx_assets::career::CareerDb;
use ssx_ridernet_proto::liveevents::EventId;

use super::super::LiveEvents;
use super::super::cache::EventCache;
use super::super::disconnect::{self, FeNotification};
use super::super::front::{self, Call};
use crate::game::fe::pause::reason;
use crate::game::fe::popup::POPUP_BODY;
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::loc::{Language, Localization};
use crate::game::ridernet::NoRiderNet;
use crate::game::values::UiValues;

const RESERVED: u16 = crate::game::fe::globe::live::RESERVED_DROP_COST;
const BANK: u16 = crate::game::activity::ui::BANK_ADJUSTMENT;

struct World {
    fe: FrontEnd,
    live: LiveEvents,
    rn: NoRiderNet,
    values: UiValues,
    loc: Localization,
    cache: EventCache,
}

impl World {
    fn new() -> Self {
        World {
            fe: FrontEnd::without_data(CareerDb::default()),
            live: LiveEvents::default(),
            rn: NoRiderNet::default(),
            values: UiValues::new(),
            loc: Localization::empty(Language::English),
            cache: EventCache::default(),
        }
    }

    fn calls(&mut self) {
        front::calls(&mut self.live, &mut self.fe, &mut self.rn, &mut self.values, &mut self.loc);
    }

    fn env<R>(&mut self, f: impl FnOnce(&mut FrontEnd, &mut FeEnv) -> R) -> (R, Vec<String>) {
        let mut nav = Vec::new();
        let geocache = crate::game::geocache::GeoCache::new(0);
        let mut env = FeEnv {
            values: &mut self.values,
            loc: &mut self.loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut self.rn,
            live_events: (&mut self.cache, 0),
            geocache: &geocache,
        };
        let r = f(&mut self.fe, &mut env);
        (r, nav)
    }
}

#[test]
fn the_notice_reaches_the_game_actions_and_the_pause_manager() {
    for simulation in [true, false] {
        let mut w = World::new();
        (w.fe.game_mode, w.fe.simulation) = (3, simulation);
        (w.live.ending_notice, w.live.notice) = (true, true);
        w.fe.live_calls.push(Call::MetaUpdate);
        w.calls();
        assert_eq!(w.values.str(POPUP_BODY), "TXT_FAILED_SIGN_IN_TO_FIRST_PARTY_NETWORK");
        let actions: Vec<&str> = w.fe.game_actions.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(actions, ["A_LiveEventOnlineDisconnected", "A_GameTutorialOnlineDisconnected"]);
        assert_eq!(w.fe.game_pause.requests[reason::R2], simulation);
        assert_eq!((w.live.ending_notice, w.live.notice), (false, true));
        w.fe.game_actions.clear();
        w.fe.live_calls.push(Call::MetaUpdate);
        w.calls();
        assert!(w.fe.game_actions.is_empty(), "once: +0x3FE cleared");
    }
}

#[test]
fn a_post_takes_the_mode_of_its_moment_and_a_queued_one_the_drain_s() {
    let mut w = World::new();
    w.fe.game_mode = 3;
    w.live.notice = true;
    disconnect::post(&mut w.fe, FeNotification::EndGameplay);
    disconnect::queue(&mut w.fe, FeNotification::EnterGameplay);
    w.fe.game_mode = 0;
    w.calls();
    assert!(!w.live.notice, "the end's handler ran in game mode 3, the enter's in game mode 0");
}

#[test]
fn the_disconnect_action_refunds_the_reserved_fee_and_saves() {
    for (fee, back) in [(500, 500), (0, 0), (-3, 0)] {
        let mut w = World::new();
        w.values.set_int(RESERVED, fee);
        w.values.set_int(BANK, 10);
        let before = w.fe.profile.credits();
        let ((), nav) = w.env(disconnect::online_disconnected);
        assert_eq!(nav, ["close_activity_feed", "globalevent_disconnect"]);
        assert_eq!(w.fe.profile.credits(), before + back, "fee {fee}");
        assert_eq!(crate::game::bank::adjustment(&w.values), 10 + back, "fee {fee}");
        assert_eq!(w.values.int(RESERVED), 0, "fee {fee}");
        assert_eq!(w.fe.input_lock, 1, "the FE manager's save locks the input");
        assert!(w.fe.savemgr.busy(), "the save asked for");
    }
}

#[test]
fn the_disconnect_action_takes_the_money_pack_s_wait_down() {
    let mut w = World::new();
    let kind = crate::game::economy::moneypack::BUSY_KIND;
    (w.fe.economy.packs.wait_shown, w.fe.economy.packs.count, w.fe.input_lock) = (true, 2, 1);
    w.env(|fe, env| fe.busy.add(env, kind));
    let busy = w.fe.busy.counts;
    w.env(disconnect::online_disconnected);
    assert!(!w.fe.economy.packs.wait_shown);
    assert_eq!(w.fe.economy.packs.count, 0);
    assert_eq!(w.fe.input_lock, 1, "the popup's lock given back, the save's taken");
    assert_eq!(w.fe.busy.counts[kind], busy[kind] - 1);
}

#[test]
fn leaving_game_mode_3_reaches_the_cache() {
    let event = EventId::new(51).expect("an id");
    for (from, to, left) in [(3, 0, true), (3, -1, true), (3, 3, false), (0, 3, false), (2, -1, false)] {
        let mut w = World::new();
        w.fe.game_mode = from;
        w.cache.active = vec![event];
        w.env(|fe, env| fe.set_game_mode(env, to));
        assert_eq!(w.fe.game_mode, to);
        assert_eq!(w.cache.active.is_empty(), left, "{from} → {to}");
    }
}

#[test]
fn reason_2_keeps_the_loop_step_scaled() {
    let mut pm = crate::game::fe::pause::PauseManager::default();
    assert!(!pm.holds_without_reason_2(), "not paused");
    pm.set(reason::R2, true);
    assert!(!pm.holds_without_reason_2(), "asked, not yet active: the update makes it so");
    pm.update();
    assert!(pm.paused && !pm.holds_without_reason_2());
    pm.set(7, true);
    pm.update();
    assert!(!pm.holds_without_reason_2(), "reason 2 still active");
    pm.set(reason::R2, false);
    pm.update();
    assert!(pm.paused && pm.holds_without_reason_2());
}
