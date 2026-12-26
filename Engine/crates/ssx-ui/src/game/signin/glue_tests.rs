use ssx_assets::career::Profile;
use ssx_ridernet_proto::activityfeed::{DevWalls, GetDevWalls, GetGameUpdateDescs, GetWallPosts};
use ssx_ridernet_proto::association::GetLists;
use ssx_ridernet_proto::liveevents::QueryPublicEvents;
use ssx_ridernet_proto::stats::GetKeyScopesMap;
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{DropKey, Endpoint, EntityId, OnlineError};

use super::Flags;
use super::glue::{Creator, HeadToHeadByte, Parts, SignIn};
use crate::game::activity::push::ServerActivity;
use crate::game::activity::wall::Wall;
use crate::game::friends::Friends;
use crate::game::liveevents::cache::{EventCache, Frame};
use crate::game::notifications::Notifications;
use crate::game::records::board::Boards;
use crate::game::ridernet::{Account, Link};
use crate::game::values::UiValues;

type Phase = (usize, Option<EntityId>, Account, Link);

fn run(phases: &[Phase]) -> (Option<u32>, bool) {
    let start = |s: &mut SignIn, v: &mut UiValues| s.start(Creator::StartSignIn, Flags::start_sign_in(0), v);
    let ran = run_ops(start, 1, Creator::StartSignIn, phases);
    (ran.ends.first().copied(), ran.logged_in)
}

struct Ran {
    ends: Vec<u32>,
    logged_in: bool,
    sent: Vec<String>,
    end_frames: Vec<usize>,
    copies: Vec<(usize, u8)>,
    transitions: Vec<i32>,
    langs: Vec<u32>,
    busy: Vec<(Option<usize>, bool)>,
}

fn run_ops(start: impl FnOnce(&mut SignIn, &mut UiValues), ops: usize, creator: Creator, phases: &[Phase]) -> Ran {
    run_ops_h2h(start, ops, creator, phases, (false, None))
}

fn run_ops_h2h(
    start: impl FnOnce(&mut SignIn, &mut UiValues),
    ops: usize,
    creator: Creator,
    phases: &[Phase],
    h2h: (bool, Option<bool>),
) -> Ran {
    run_ops_on(&mut SignIn::default(), start, ops, creator, phases, h2h)
}

fn run_ops_on(
    signin: &mut SignIn,
    start: impl FnOnce(&mut SignIn, &mut UiValues),
    ops: usize,
    creator: Creator,
    phases: &[Phase],
    (head_to_head, h2h_enabled): (bool, Option<bool>),
) -> Ran {
    let mut online = Scripted::new();
    for _ in 0..ops {
        online.fail(GetLists::PATH, OnlineError::TimedOut, 0);
        online.fail(GetKeyScopesMap::PATH, OnlineError::TimedOut, 0);
        online.fail(QueryPublicEvents::PATH, OnlineError::TimedOut, 0);
        online.answer::<GetDevWalls>(&DevWalls { walls: Vec::new() }, 0).expect("scripted");
        for _ in 0..3 {
            online.fail(GetWallPosts::PATH, OnlineError::InvalidAnswer("refused".into()), 0);
        }
    }
    let notifications = Notifications::default();
    let (mut friends, mut boards, mut wall, mut events) =
        (Friends::default(), Boards::default(), Wall::default(), EventCache::default());
    let mut activity: Option<ServerActivity> = None;
    let mut profile = Profile::new();
    let mut values = UiValues::new();
    let drops = [DropKey(1)];
    let known = |_: DropKey| true;
    let mut ui_drops = crate::game::liveevents::drops::Records::explore([1]);
    let (career, mut inventory) = (ssx_assets::career::CareerDb::default(), None);
    start(signin, &mut values);
    let mut busy: Vec<(Option<usize>, bool)> = signin.take_busy().map(|b| (None, b)).into_iter().collect();
    let mut ends = Vec::new();
    let frames = phases.iter().flat_map(|&(n, own, account, link)| std::iter::repeat_n((own, account, link), n));
    let (mut end_frames, mut copies, mut transitions) = (Vec::new(), Vec::new(), Vec::new());
    for (frame, (own, account, link)) in frames.enumerate() {
        friends.step(&mut online, link == Link::Connected);
        let mut parts = Parts {
            online: &mut online,
            link,
            pass: true,
            head_to_head,
            h2h_enabled,
            locale: crate::game::locale::online_locale(crate::game::loc::Language::English),
            friends: &mut friends,
            boards: &mut boards,
            wall: &mut wall,
            events: &mut events,
            notifications: &notifications,
            server_activity: &mut activity,
            explore_drops: &drops,
            own,
            account,
            port_popup: false,
            profile: &mut profile,
            known_drop: &known,
            timed_drop: &|_| false,
            values: &mut values,
            store: crate::game::activity::equipment::Store { inventory: &mut inventory, career: &career, now_ms: 0 },
        };
        signin.frame(&mut parts);
        transitions.push(values.int(0x2E));
        busy.extend(signin.take_busy().map(|b| (Some(frame), b)));
        if let Some(byte) = signin.take_h2h_copy() {
            copies.push((frame, byte));
        }
        let mut messages = Vec::new();
        let mut f = Frame {
            online: &mut online,
            now: 0,
            dt: 1.0 / 60.0,
            clock_ms: 0,
            messages: &mut messages,
            notifications: &notifications,
            drops: &mut ui_drops,
        };
        events.tick(&mut f);
        while let Some(end) = signin.take_end(creator) {
            ends.push(end.result);
            end_frames.push(frame);
        }
        if !ends.is_empty() && !signin.running() {
            break;
        }
    }
    assert!(!ends.is_empty() || signin.running(), "no end, still running");
    let sent: Vec<String> = online.sent().iter().map(|r| r.path.to_string()).collect();
    let langs = (0..sent.len())
        .filter(|&i| sent[i] == GetGameUpdateDescs::PATH)
        .map(|i| online.sent_request::<GetGameUpdateDescs>(i).expect("sent").expect("decoded").lang)
        .collect();
    Ran { ends, logged_in: signin.logged_in(), sent, end_frames, copies, transitions, langs, busy }
}

#[test]
fn the_destructor_copies_the_head_to_head_byte_in_the_end_s_frame() {
    let id = EntityId::new(42);
    let start = |s: &mut SignIn, v: &mut UiValues| s.start(Creator::StartSignIn, Flags::start_sign_in(0), v);
    let phases = [(600, id, Account::Known, Link::Connected)];
    for (enabled, byte) in [(true, 1), (false, 0)] {
        let ran = run_ops_h2h(start, 1, Creator::StartSignIn, &phases, (true, Some(enabled)));
        assert_eq!(ran.ends, [0]);
        assert_eq!(ran.copies, [(ran.end_frames[0], byte)], "copied in the end's frame");
    }
    let failed = [(600, None, Account::NotAnswered, Link::Connected)];
    let ran = run_ops_h2h(start, 1, Creator::StartSignIn, &failed, (true, Some(true)));
    assert_eq!((ran.ends.as_slice(), ran.copies.as_slice()), (&[1][..], &[(ran.end_frames[0], 1)][..]));
    assert!(run_ops_h2h(start, 1, Creator::StartSignIn, &phases, (false, Some(true))).copies.is_empty(), "the disc");
    let ran = run_ops_h2h(start, 1, Creator::StartSignIn, &phases, (true, None));
    assert_eq!(ran.copies, [(ran.end_frames[0], 0xCD)], "no answer with h2h_enabled");
    let ran = run_ops_h2h(start, 1, Creator::StartSignIn, &failed, (true, None));
    assert_eq!(ran.copies, [(ran.end_frames[0], 0xCD)], "a failed op before any answer");
}

#[test]
fn the_head_to_head_byte_is_stored_only_by_an_answer_with_the_key() {
    let mut byte = HeadToHeadByte::default();
    assert_eq!(byte, HeadToHeadByte(0xCD));
    byte.answer(None);
    assert_eq!(byte, HeadToHeadByte(0xCD), "an answer without the key");
    byte.answer(Some(false));
    assert_eq!(byte, HeadToHeadByte(0));
    byte.answer(None);
    assert_eq!(byte, HeadToHeadByte(0), "left as the last answer with the key set it");
    byte.answer(Some(true));
    assert_eq!(byte, HeadToHeadByte(1));
    assert_eq!(SignIn::default().h2h_byte, HeadToHeadByte(0xCD), "the port's manager as made");
}

#[test]
fn the_head_to_head_byte_outlives_a_sign_out() {
    let id = EntityId::new(42);
    let start = |s: &mut SignIn, v: &mut UiValues| s.start(Creator::StartSignIn, Flags::start_sign_in(0), v);
    let mut signin = SignIn::default();
    let connected = [(600, id, Account::Known, Link::Connected)];
    let ran = run_ops_on(&mut signin, start, 1, Creator::StartSignIn, &connected, (true, Some(false)));
    assert_eq!(ran.copies, [(ran.end_frames[0], 0)]);
    let signed_out = [(10, None, Account::NotAnswered, Link::SignedOut)];
    let ran = run_ops_on(&mut signin, |s, v| s.start_feed(v), 1, Creator::Feed, &signed_out, (true, None));
    assert_eq!(ran.ends, [2], "offline: step 1's end");
    assert_eq!(ran.copies, [(ran.end_frames[0], 0)], "kept through the sign-out");
    let ran = run_ops_on(&mut signin, start, 1, Creator::StartSignIn, &connected, (true, None));
    assert_eq!(ran.copies, [(ran.end_frames[0], 0)], "kept through an answer without the key");
}

#[test]
fn the_destructor_writes_transition_state_3() {
    let id = EntityId::new(42);
    let start = |s: &mut SignIn, v: &mut UiValues| s.start(Creator::StartSignIn, Flags::start_sign_in(0), v);
    let ended = [(600, id, Account::Known, Link::Connected)];
    let failed = [(600, None, Account::NotAnswered, Link::Connected)];
    for head_to_head in [false, true] {
        for phases in [&ended[..], &failed[..]] {
            let ran = run_ops_h2h(start, 1, Creator::StartSignIn, phases, (head_to_head, None));
            let end = ran.end_frames[0];
            assert!(ran.transitions[..end].iter().all(|&t| t == 1), "the constructor's 1 until the end");
            assert_eq!(ran.transitions[end], 3, "3.02 {head_to_head}: 3 in the end's frame");
            assert_eq!(ran.busy, [(None, true), (Some(end), false)]);
        }
    }
}

#[test]
fn step_9_sends_command_18_on_3_02_only() {
    let id = EntityId::new(42);
    let start = |s: &mut SignIn, v: &mut UiValues| s.start(Creator::StartSignIn, Flags::start_sign_in(0), v);
    let phases = [(600, id, Account::Known, Link::Connected)];
    let ran = run_ops_h2h(start, 1, Creator::StartSignIn, &phases, (true, None));
    assert_eq!(ran.ends, [0], "the op ends without command 18's answer");
    assert_eq!(ran.langs, [0x656E_5553], "once, enUS: {:?}", ran.sent);
    let sync = ran.sent.iter().position(|p| p == GetDevWalls::PATH).expect("the sync");
    let updates = ran.sent.iter().position(|p| p == GetGameUpdateDescs::PATH).expect("command 18");
    assert!(updates < sync, "before the sync's first request: {:?}", ran.sent);
    assert!(run_ops_h2h(start, 1, Creator::StartSignIn, &phases, (false, None)).langs.is_empty(), "the disc");
}

#[test]
fn a_failed_account_ask_ends_the_op_with_the_login_failure() {
    let (end, logged_in) = run(&[(600, None, Account::NotAnswered, Link::Connected)]);
    assert_eq!((end, logged_in), (Some(1), false));
    let start = |s: &mut SignIn, v: &mut UiValues| s.start(Creator::StartSignIn, Flags::start_sign_in(0), v);
    let ran = run_ops(start, 1, Creator::StartSignIn, &[(600, None, Account::NotAnswered, Link::Connected)]);
    let logouts = ran.sent.iter().filter(|p| *p == ssx_ridernet_proto::authentication::Logout::PATH).count();
    assert_eq!((ran.ends.as_slice(), logouts), (&[1][..], 2), "{:?}", ran.sent);
}

#[test]
fn a_failed_short_login_sends_one_logout_and_an_offline_login_none() {
    let ran = run_ops(|s, v| s.start_feed(v), 1, Creator::Feed, &[(600, None, Account::NotAnswered, Link::Connected)]);
    let logouts = ran.sent.iter().filter(|p| *p == ssx_ridernet_proto::authentication::Logout::PATH).count();
    assert_eq!((ran.ends.as_slice(), logouts), (&[1][..], 1), "{:?}", ran.sent);
    let start = |s: &mut SignIn, v: &mut UiValues| s.start(Creator::StartSignIn, Flags::start_sign_in(0), v);
    let ran = run_ops(start, 1, Creator::StartSignIn, &[(600, None, Account::Known, Link::Unreachable)]);
    let logouts = ran.sent.iter().filter(|p| *p == ssx_ridernet_proto::authentication::Logout::PATH).count();
    assert_eq!((ran.ends.as_slice(), logouts), (&[1][..], 0), "the check failed first: no login, {:?}", ran.sent);
}

#[test]
fn the_login_waits_for_the_account_s_answer() {
    let id = EntityId::new(42);
    assert_eq!(run(&[(600, id, Account::Known, Link::Connected)]), (Some(0), true), "control");
    assert_eq!(run(&[(600, None, Account::Asking, Link::Connected)]), (None, false), "waiting, not logged in");
    let phases = [(600, None, Account::Asking, Link::Connected), (600, id, Account::Known, Link::Connected)];
    assert_eq!(run(&phases), (Some(0), true));
}

#[test]
fn the_feed_s_op_reads_without_a_friend_sync_and_keeps_each_end() {
    let id = EntityId::new(42);
    let ran = run_ops(|s, v| s.start_feed(v), 1, Creator::Feed, &[(600, id, Account::Known, Link::Connected)]);
    assert_eq!(ran.ends, [0]);
    assert!(ran.logged_in);
    assert!(!ran.sent.iter().any(|p| p == GetLists::PATH), "no friend sync: {:?}", ran.sent);
    assert!(ran.sent.iter().any(|p| p == GetWallPosts::PATH), "the wall read: {:?}", ran.sent);
    let twice = |s: &mut SignIn, v: &mut UiValues| {
        s.start_feed(v);
        s.start_feed(v);
    };
    let ran = run_ops(twice, 2, Creator::Feed, &[(1200, id, Account::Known, Link::Connected)]);
    assert_eq!(ran.ends, [0, 0], "both ops' ends");
    let ran = run_ops(twice, 2, Creator::Feed, &[(10, None, Account::NotAnswered, Link::SignedOut)]);
    assert_eq!(ran.ends, [2, 2], "offline (xam 1): step 1's end 2, for each op");
}

#[test]
fn the_feed_s_flags_are_0x82460d20_s() {
    let mut values = UiValues::new();
    values.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, 3);
    let mut signin = SignIn::default();
    signin.start_feed(&mut values);
    assert!(signin.running());
    let f = Flags::feed(3);
    assert_eq!(
        (f.user, f.go_on_logged_in, f.skip_dime, f.skip_lists, f.end_before_events),
        (3, true, false, true, false)
    );
    assert_eq!(
        (f.skip_store_check, f.short_login, f.step1_first, f.wait_boards, f.step1_word),
        (true, true, true, true, 0)
    );
}
