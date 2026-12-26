use ssx_assets::career::{CareerDb, DropType};
use ssx_ridernet_proto::gamereporting::SubmitOfflineGameReport;
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{DropKey, Empty};

use crate::game::fe::{FrontEnd, Launch};
use crate::game::liveevents::drops::record;
use crate::game::liveevents::ride_end::RideEnd;
use crate::game::records::restart::{self, Request, Unsent};
use crate::game::records::rows::{self, Row};

const DROP: u32 = 0x0067_0001;
const FRIEND: u64 = 0x1234_5678_9ABC;

fn request(loops: u32, fraction: f32) -> Request {
    Request::build(Some(RideEnd { progress: fraction, racer_loops: loops }), DROP, Some(FRIEND as i64), 0x6750_0002)
}

#[test]
fn the_request_keeps_a_non_negative_loop_word_and_the_fraction() {
    assert_eq!((request(3, 0.25).loops, request(3, 0.25).fraction), (3, 0.25));
    assert_eq!(request(0x7FFF_FFFF, 0.0).loops, 0x7FFF_FFFF);
    assert_eq!(request(0x8000_0000, 0.5).loops, 0, "a word with its top bit set is negative to `cmpwi`");
    let none = Request::build(None, DROP, None, u32::MAX);
    assert_eq!((none.loops, none.fraction, none.challenge), (0, 0.0, None));
}

#[test]
fn the_gate_is_a_loop_or_ten_percent_and_a_nan_passes() {
    assert!(request(1, 0.0).passes_gate(), "one loop");
    assert!(request(0x7FFF_FFFF, -1.0).passes_gate());
    assert!(request(0, 0.1).passes_gate(), "0.1 × 100 is 10.0 in single precision");
    assert!(!request(0, 0.0999).passes_gate());
    assert!(!request(0, -0.5).passes_gate());
    assert!(request(0, f32::NAN).passes_gate(), "NaN: `fcmpu` unordered, `blt` falls through");
    assert!(!Request::build(None, DROP, Some(1), u32::MAX).passes_gate(), "no interface: 0 loops and 0.0");
}

#[test]
fn the_report_is_the_friends_challenge_at_100_percent() {
    assert_eq!(request(1, 0.0).report(5), Err(Unsent::Offline(5)));
    let mut no_friend = request(1, 0.0);
    no_friend.challenge = None;
    assert_eq!(no_friend.report(6), Err(Unsent::NoChallenge));
    assert_eq!(request(0, 0.05).report(6), Err(Unsent::Gate));
    for r in [request(2, 0.0), request(0, 0.5), request(0, f32::NAN)] {
        let report = r.report(6).expect("the gate passes");
        assert_eq!(report.track, DropKey(DROP));
        let s = report.stats;
        assert_eq!(
            (s.score, s.ghost, s.equip_wall_id, s.unk_scha, s.percent),
            (None, -1, 0x6750_0002, FRIEND as i64, 100)
        );
        assert_eq!((s.unk_flag, s.unk_tlst, s.unk_dead, s.unk_vald), (false, true, false, false));
    }
}

fn front_end(mode: &str) -> FrontEnd {
    let mut event = record(DROP, DROP, DropType::Explore, 2, 0);
    event.mode = mode.into();
    let mut fe = FrontEnd::without_data(CareerDb { events: vec![event], ..Default::default() });
    fe.launch = Some(Launch { drop: DROP, ..Default::default() });
    fe.explore_list.drop = DROP;
    fe.explore_list.friend = Some(Row { entity: FRIEND, ..Row::new(rows::KIND_FRIEND) });
    fe.race_interface = Some(RideEnd { progress: 0.5, racer_loops: 0 });
    fe
}

#[test]
fn a_restart_and_a_leaving_send_the_branch_0_report() {
    let mut online = Scripted::new();
    online.answer::<SubmitOfflineGameReport>(&Empty {}, 1).expect("scripted");
    let mut fe = front_end("ssx_explore");
    let mut log = Vec::new();
    for mode in [0, 1, 2] {
        fe.game_mode = mode;
        restart::mode_slot(&mut fe, false);
    }
    assert_eq!(fe.restart_reports.queued().len(), 3);
    assert_eq!(fe.race_interface, Some(RideEnd { progress: 0.5, racer_loops: 0 }), "a restart keeps the interface");
    restart::frame(&mut fe, &mut online, 5, &mut log);
    assert_eq!((online.sent().len(), fe.restart_reports.queued().len()), (0, 0), "state 5: nothing sent");
    restart::mode_slot(&mut fe, true);
    assert_eq!(fe.race_interface, None, "leaving takes the interface");
    restart::mode_slot(&mut fe, true);
    restart::frame(&mut fe, &mut online, 6, &mut log);
    assert_eq!((online.sent().len(), fe.restart_reports.in_flight()), (1, 1));
    let first = online.sent_request::<SubmitOfflineGameReport>(0).expect("sent").expect("decodes");
    assert_eq!((first.track, first.stats.percent, first.stats.unk_scha), (DropKey(DROP), 100, FRIEND as i64));
    assert_eq!(first.stats.score, None);
    assert!(log.iter().any(|l| l.contains("Gate")), "{log:?}");
    for _ in 0..3 {
        restart::frame(&mut fe, &mut online, 6, &mut log);
    }
    assert_eq!(fe.restart_reports.in_flight(), 0, "the ended sends are dropped");
}

#[test]
fn the_global_events_and_an_empty_gtyp_send_nothing() {
    let mut online = Scripted::new();
    let mut fe = front_end("ssx_explore");
    fe.game_mode = 3;
    restart::mode_slot(&mut fe, false);
    assert!(fe.restart_reports.queued().is_empty());
    let mut fe = front_end("");
    fe.game_mode = 1;
    restart::mode_slot(&mut fe, false);
    let mut log = Vec::new();
    restart::frame(&mut fe, &mut online, 6, &mut log);
    assert!(online.sent().is_empty());
    assert!(log.iter().any(|l| l.contains("NoBoard")), "{log:?}");
}

#[test]
fn a_finished_results_report_latches_branch_0_until_the_race_start() {
    let mut fe = front_end("ssx_explore");
    fe.game_mode = 0;
    restart::results_ended(&mut fe, Some(0), 1);
    restart::results_ended(&mut fe, Some(0), 2);
    assert_eq!(fe.restart_reports.finished, [false; 3]);
    restart::results_ended(&mut fe, Some(0), 0);
    assert_eq!(fe.restart_reports.finished, [true, false, false]);
    restart::mode_slot(&mut fe, false);
    assert!(fe.restart_reports.queued().is_empty(), "the latch keeps branch 0 quiet");
    fe.game_mode = 1;
    restart::mode_slot(&mut fe, false);
    assert_eq!(fe.restart_reports.queued().len(), 1, "another mode object's latch is its own");
    fe.game_mode = 0;
    restart::race_start(&mut fe);
    assert_eq!(fe.restart_reports.finished, [false; 3]);
    restart::mode_slot(&mut fe, false);
    assert_eq!(fe.restart_reports.queued().len(), 2);
    restart::results_ended(&mut fe, None, 0);
    restart::results_ended(&mut fe, Some(3), 0);
    assert_eq!(fe.restart_reports.finished, [false; 3], "no mode object, or the Global Events': no latch");
}
