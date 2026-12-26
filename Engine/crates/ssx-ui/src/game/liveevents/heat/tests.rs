use ssx_assets::career::Profile;
use ssx_physics::executable::Executable;
use ssx_ridernet_proto::heat::{HeatMember, HeatState, HeatUpdate, PlayerState, RequestPlayerHeatState};
use ssx_ridernet_proto::liveevents::{EventData, EventId, EventSetting, EventSettings, Network, ScoreId, SortOrder};
use ssx_ridernet_proto::session::SessionUser;
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{AccountName, DropKey, EntityId};

use super::super::cache::Entry;
use super::super::{LiveEvents, Message, Parts, ui};
use crate::game::loc::{Language, Localization};
use crate::game::notifications::Notifications;
use crate::game::values::UiValues;

struct World {
    online: Scripted,
    values: UiValues,
    profile: Profile,
    notes: Notifications,
    me: SessionUser,
    loc: Localization,
    now: u32,
    friends: crate::game::friends::Friends,
    drops: super::super::drops::Records,
    wall: crate::game::activity::wall::Wall,
}

impl World {
    fn new() -> Self {
        let me = SessionUser {
            id: EntityId::new(7).expect("an id"),
            name: AccountName::try_from("me".to_owned()).expect("a name"),
        };
        World {
            online: Scripted::new(),
            values: UiValues::new(),
            profile: Profile::new(),
            notes: Notifications::default(),
            me,
            loc: Localization::empty(Language::English),
            now: 1000,
            friends: crate::game::friends::Friends::default(),
            drops: super::super::drops::Records::explore(1..=0x10),
            wall: crate::game::activity::wall::Wall::default(),
        }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Parts<'_>) -> R) -> R {
        let mut p = Parts {
            online: &mut self.online,
            values: &mut self.values,
            profile: &mut self.profile,
            notifications: &self.notes,
            me: Some(&self.me),
            now: self.now,
            drops: &mut self.drops,
            loc: &mut self.loc,
            event_mode: true,
            friends: &self.friends,
            wall: &mut self.wall,
        };
        f(&mut p)
    }

    fn sent(&self) -> Vec<(PlayerState, u32, u32)> {
        let n = self.online.sent().len();
        let sent = (0..n).filter_map(|i| self.online.sent_request::<RequestPlayerHeatState>(i));
        sent.map(|r| r.expect("a request the service reads")).map(|r| (r.state, r.heat, r.data)).collect()
    }
}

fn manager(executable: Executable, fee: i32) -> LiveEvents {
    let d = EventData {
        event: EventId::new(9).expect("an id"),
        name: String::new(),
        settings: EventSettings::from_bits(EventSetting::HeadToHead.bit() | 0x80).expect("bits"),
        win: ssx_ridernet_proto::liveevents::WinCondition { score: ScoreId::Time, sort: SortOrder::Ascending },
        track: DropKey(3),
        duration_ms: 3_600_000,
        ride_cost: 0,
        entry_fee: fee,
        unk_matt: 0,
        presentation: "p".into(),
        max_gear_level: 0,
        network: Network::Everyone,
        pool: 0,
        players: 2,
        ends_at: 9_000,
        countdown_speed: None,
        h2h_members: None,
    };
    LiveEvents { executable, shown: true, record: Some(Entry::from_record(&d)), ..LiveEvents::default() }
}

fn member(id: u64, state: PlayerState, score: Option<u32>, payout: u32) -> HeatMember {
    HeatMember {
        id: EntityId::new(id).expect("an id"),
        name: AccountName::try_from(format!("r{id}")).expect("a name"),
        state,
        payout,
        score,
        stream_id: Some(id as u32 + 100),
    }
}

fn update(state: HeatState, heat: u32, time: u32, members: Vec<HeatMember>, pot: u32) -> HeatUpdate {
    HeatUpdate { event: EventId::new(9).expect("an id"), heat, members, pot, state, time }
}

fn stat_of(p: &Profile, name: &str) -> u32 {
    p.stats.records.get(&ssx_formats::attrib::fnv1(name.as_bytes())).map_or(0, |r| r.value)
}

fn id(n: u64) -> EntityId {
    EntityId::new(n).expect("an id")
}

#[test]
fn each_heat_state_goes_where_the_handler_puts_it() {
    let mut w = World::new();
    let mut m = manager(Executable::TITLE_UPDATE_3_02, 500);
    let riders = vec![
        member(7, PlayerState::ReadyToStart, None, 0),
        member(8, PlayerState::ReadyToStart, None, 0),
        member(9, PlayerState::WaitingToStart, None, 0),
    ];
    w.with(|p| m.heat_update(p, &update(HeatState::Starting, 4, 1010, riders, 1000)));
    assert_eq!((m.heat.server_state, m.heat.heat, m.heat.local, m.heat.countdown), (1, 4, 2, 1010));
    assert!(m.messages.contains(&Message::HeatGhosts(vec![(id(8), 108)])));
    assert_eq!(w.values.heat_rows(ui::IN_GAME_LEADERBOARD_BRACKETS).len(), 3);
    w.with(|p| m.heat_update(p, &update(HeatState::FinishAt, 99, 1200, Vec::new(), 0)));
    assert_eq!((m.heat.finish_at, m.heat.heat, m.heat.server_state), (1200, 4, 1));
    w.values.set_bool(ui::IS_HEAD_TO_HEAD_HEAT_FINISHED, true);
    let others = vec![member(8, PlayerState::WaitingToStart, None, 0)];
    w.with(|p| m.heat_update(p, &update(HeatState::WaitingToStart, 5, 0, others, 0)));
    let finished = w.values.bool(ui::IS_HEAD_TO_HEAD_HEAT_FINISHED);
    assert_eq!((m.heat.countdown, m.heat.local, m.heat.heat, finished), (u32::MAX, 5, 5, false));
    let before = w.profile.credits();
    let results =
        vec![member(8, PlayerState::Finished, Some(30_000), 700), member(7, PlayerState::Finished, Some(31_000), 200)];
    w.with(|p| m.heat_update(p, &update(HeatState::Results, 77, 0, results, 1000)));
    assert_eq!(w.profile.credits(), before + 200);
    assert_eq!(stat_of(&w.profile, crate::game::activity::stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS), 200);
    assert_eq!(m.heat.xp_awards, [40_000]);
    assert!(w.values.bool(ui::IS_HEAD_TO_HEAD_HEAT_FINISHED));
    assert_eq!((m.heat.heat, m.heat.local, m.heat.server_state), (5, 5, 0));
    let placed: Vec<(u32, u32, i32)> =
        w.values.bracket_rows(ui::BRACKET_PLAYER_SCORE).iter().map(|r| (r.score, r.pot, r.bracket)).collect();
    assert_eq!(placed, [(30_000, 700, 0), (31_000, 200, 1)]);
    m.heat.xp_awards.clear();
    let quit = vec![member(7, PlayerState::Quit, Some(5), 0)];
    w.with(|p| m.heat_update(p, &update(HeatState::Results, 77, 0, quit, 0)));
    assert_eq!(m.heat.xp_awards, [10_000]);
}

#[test]
fn the_join_waits_for_the_nis_and_the_countdown_s_end_releases_a_riding_rider() {
    let mut w = World::new();
    let mut m = manager(Executable::TITLE_UPDATE_3_02, 0);
    w.with(|p| m.heat_setup(p));
    assert!(m.messages.contains(&Message::HeatHold));
    assert!(m.heat.join_due);
    w.with(|p| m.heat_frame(p));
    assert!(w.sent().is_empty(), "no join before the NIS's ready loop");
    m.nis_ready_loop = true;
    w.with(|p| m.heat_frame(p));
    w.with(|p| m.heat_frame(p));
    assert_eq!(w.sent(), [(PlayerState::Join, u32::MAX, 0)], "once, with the constructor's HID -1");
    let ready = vec![member(7, PlayerState::ReadyToStart, None, 0)];
    w.with(|p| m.heat_update(p, &update(HeatState::Starting, 4, 1005, ready, 0)));
    let riding = vec![member(7, PlayerState::Competing, None, 0)];
    w.with(|p| m.heat_update(p, &update(HeatState::Running, 4, 0, riding, 0)));
    m.messages.clear();
    w.now = 1004;
    w.with(|p| m.heat_frame(p));
    assert!(!m.messages.contains(&Message::HeatRelease));
    w.now = 1005;
    w.with(|p| m.heat_frame(p));
    assert!(m.messages.contains(&Message::HeatRelease));
    assert_eq!(m.heat.countdown, u32::MAX);
}

#[test]
fn the_buy_in_goes_with_the_ready_up_and_comes_back_with_its_toggle_or_the_quit() {
    let mut w = World::new();
    let mut m = manager(Executable::TITLE_UPDATE_3_02, 300);
    m.heat.join_due = false;
    let start = w.profile.credits();
    w.with(|p| {
        m.heat_update(
            p,
            &update(HeatState::WaitingToStart, 4, 0, vec![member(7, PlayerState::WaitingToStart, None, 0)], 0),
        )
    });
    w.with(|p| m.heat_ready_toggle(p));
    assert_eq!(w.profile.credits(), start - 300);
    w.with(|p| m.heat_ready_toggle(p));
    assert_eq!(w.profile.credits(), start);
    w.with(|p| m.heat_ready_toggle(p));
    w.with(|p| m.heat_mode_slot(p, true));
    assert_eq!(w.profile.credits(), start, "the quit from 2 gives it back");
    let sent: Vec<PlayerState> = w.sent().into_iter().map(|s| s.0).collect();
    use PlayerState::{Quit, ReadyToStart, WaitingToStart};
    assert_eq!(sent, [ReadyToStart, WaitingToStart, ReadyToStart, Quit]);
    w.with(|p| {
        m.heat_update(p, &update(HeatState::Running, 4, 0, vec![member(7, PlayerState::WaitingToStart, None, 0)], 0))
    });
    w.with(|p| m.heat_ready_toggle(p));
    assert_eq!(w.sent().len(), 4);
}

#[test]
fn without_3_02_the_heat_does_nothing() {
    for executable in [Executable::DISC, Executable::TITLE_UPDATE_1_02] {
        let mut w = World::new();
        let mut m = manager(executable, 300);
        assert!(!m.head_to_head());
        w.with(|p| m.heat_setup(p));
        m.nis_ready_loop = true;
        w.with(|p| m.heat_frame(p));
        w.with(|p| m.heat_ready_toggle(p));
        w.with(|p| m.heat_mode_slot(p, true));
        assert!(w.sent().is_empty() && w.online.sent().is_empty());
        assert!(m.messages.is_empty());
        assert_eq!(w.profile.credits(), Profile::new().credits());
    }
}

fn competing() -> ssx_ridernet_proto::liveevents::CompetingState {
    use ssx_ridernet_proto::liveevents::{BracketInfo, BracketPlayer, CompetingState, EventUserData};
    let leader = BracketPlayer {
        name: Some(AccountName::try_from("ann".to_owned()).expect("a name")),
        ghost: ssx_ridernet_proto::locker::ContentId::new(77),
        score: Some(40_000),
        account: ssx_ridernet_proto::EntityId::new(7),
    };
    let none = BracketPlayer { name: None, ghost: None, score: None, account: None };
    CompetingState {
        pool: 0,
        players: 3,
        brackets: vec![BracketInfo { pot: 0, top: none.clone(), bottom: leader }],
        ends_at: 9_000,
        user: EventUserData { best_score: None, share: 0, bracket: None, joined: true, unk_natt: 0 },
        h2h_members: Some(2),
    }
}

fn started(executable: Executable, charge: bool) -> (World, LiveEvents) {
    use ssx_ridernet_proto::liveevents::StartCompeting;
    let mut w = World::new();
    let mut m = manager(executable, 0);
    if let Some(r) = m.record.as_mut() {
        r.ride_cost = 300;
    }
    m.charge = charge;
    w.online.answer::<StartCompeting>(&competing(), 0).expect("scripted");
    w.with(|p| m.start_ride(p));
    w.with(|p| m.frame(p, 1.0 / 30.0));
    (w, m)
}

fn pinged(w: &World) -> bool {
    use ssx_ridernet_proto::Endpoint;
    w.online.sent().iter().any(|s| s.path == ssx_ridernet_proto::liveevents::TimingPing::PATH)
}

#[test]
fn a_heat_s_start_answer_charges_no_cost_and_loads_no_leader_ghost() {
    let bank = Profile::new().credits();
    for (executable, heat) in
        [(Executable::TITLE_UPDATE_3_02, true), (Executable::DISC, false), (Executable::TITLE_UPDATE_1_02, false)]
    {
        let (w, m) = started(executable, true);
        assert_eq!(w.profile.credits(), if heat { bank } else { bank - 300 }, "{executable:?}");
        assert!(m.messages.contains(&Message::Save));
        assert!(!pinged(&w) && !m.messages.iter().any(|x| matches!(x, Message::LeaderGhost { .. })));
        let (mut w, mut m) = started(executable, false);
        assert_eq!(w.profile.credits(), bank);
        let ghost = m.messages.iter().any(|x| matches!(x, Message::LeaderGhost { .. }));
        assert_eq!((ghost, pinged(&w)), (!heat, heat), "{executable:?}");
        w.with(|p| m.race_start(p));
        assert_eq!(w.values.int(super::super::ui::NUM_USERS), if heat { 2 } else { 3 });
    }
}

#[test]
fn a_head_to_head_event_s_projection_leaves_the_heat_s_rows() {
    use super::super::heat::HeatRow;
    use crate::game::values::UiValue;
    for (executable, kept) in [(Executable::TITLE_UPDATE_3_02, true), (Executable::DISC, false)] {
        let mut w = World::new();
        let mut m = manager(executable, 0);
        let mut r = m.record.take().expect("the record");
        w.values.set(ui::IN_GAME_LEADERBOARD_BRACKETS, UiValue::HeatRows(vec![HeatRow::default()]));
        m.project(&mut w.values, &mut r, &[], "me");
        assert_eq!(w.values.heat_rows(ui::IN_GAME_LEADERBOARD_BRACKETS).len(), usize::from(kept), "kept {kept}");
        assert_eq!(w.values.get(ui::BRACKET_PLAYER_SCORE).is_some(), !kept, "kept {kept}");
    }
}

fn waiting(fee: i32) -> (World, LiveEvents) {
    let mut m = manager(Executable::TITLE_UPDATE_3_02, fee);
    m.heat.join_due = false;
    m.heat.heat = 4;
    (World::new(), m)
}

fn toggled(change: impl FnOnce(&mut LiveEvents)) -> Vec<PlayerState> {
    let (mut w, mut m) = waiting(0);
    change(&mut m);
    w.with(|p| m.heat_ready_toggle(p));
    w.sent().into_iter().map(|s| s.0).collect()
}

#[test]
fn the_ready_up_toggle_takes_each_of_its_five_conditions() {
    use PlayerState::{ReadyToStart, WaitingToStart};
    assert_eq!(toggled(|_| {}), [ReadyToStart]);
    assert_eq!(toggled(|m| m.heat.local = 2), [WaitingToStart]);
    assert_eq!(toggled(|m| m.shown = false), []);
    let plain = EventSettings::from_bits(0x80).expect("bits");
    assert_eq!(toggled(|m| m.record.as_mut().expect("the record").settings = plain), []);
    assert_eq!(toggled(|m| m.heat.join_due = true), []);
    assert_eq!(toggled(|m| m.charge_latch = true), []);
    assert_eq!(toggled(|m| m.heat.server_state = 1), [ReadyToStart]);
    for state in [2, 3, 4, 5, u32::MAX] {
        assert_eq!(toggled(|m| m.heat.server_state = state), [], "heat state {state}");
    }
    for local in [0, 3, 4, 5, u32::MAX] {
        assert_eq!(toggled(|m| m.heat.local = local), [], "local state {local}");
    }
}

#[test]
fn the_ready_up_s_request_carries_eid_hid_its_new_state_and_0() {
    let (mut w, mut m) = waiting(0);
    w.with(|p| m.heat_ready_toggle(p));
    w.with(|p| m.heat_ready_toggle(p));
    let sent: Vec<_> = (0..2)
        .map(|i| w.online.sent_request::<RequestPlayerHeatState>(i).expect("a heat request").expect("readable"))
        .collect();
    for (r, state) in sent.iter().zip([PlayerState::ReadyToStart, PlayerState::WaitingToStart]) {
        assert_eq!((r.event, r.heat, r.state, r.data), (EventId::new(9).expect("an id"), 4, state, 0));
    }
    assert!(w.online.sent().iter().all(|s| s.timeout_ms == 10_000));
    assert_eq!(m.heat.local, PlayerState::WaitingToStart.value());
}

#[test]
fn the_ready_up_moves_the_bank_amount_both_ways_and_disables_the_pause_menu_while_ready() {
    use crate::game::activity::ui::BANK_ADJUSTMENT;
    let pause = super::disc_ui::PAUSE_MENU_DISABLE;
    let (mut w, mut m) = waiting(300);
    let bank = w.profile.credits();
    w.with(|p| m.heat_ready_toggle(p));
    assert_eq!((w.profile.credits(), w.values.long(BANK_ADJUSTMENT)), (bank - 300, -300));
    assert!(w.values.bool(pause));
    w.with(|p| m.heat_ready_toggle(p));
    assert_eq!((w.profile.credits(), w.values.long(BANK_ADJUSTMENT)), (bank, 0));
    assert!(!w.values.bool(pause));
    for fee in [0, -5] {
        let (mut w, mut m) = waiting(fee);
        w.with(|p| m.heat_ready_toggle(p));
        assert_eq!((w.profile.credits(), w.values.get(BANK_ADJUSTMENT).is_some()), (bank, false), "fee {fee}");
        assert!(w.values.bool(pause), "fee {fee}");
        w.with(|p| m.heat_ready_toggle(p));
        assert!(!w.values.bool(pause), "fee {fee}");
    }
    let (mut w, mut m) = waiting(300);
    w.with(|p| m.heat_mode_slot(p, false));
    assert_eq!((w.profile.credits(), w.values.get(BANK_ADJUSTMENT).is_some()), (bank, false));
    assert!(w.values.get(pause).is_none());
    assert_eq!(w.sent(), [(PlayerState::Quit, 4, 0)]);
}
