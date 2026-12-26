use ssx_ridernet_proto::gamereporting::{ResultNotification, SubmitOfflineGameReport};
use ssx_ridernet_proto::notifications::Notification;
use ssx_ridernet_proto::stats::{BoardValues, EntityStats, StatColumn, StatGroup};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{DropKey, Empty, EntityId};

use super::super::board::{Boards, Columns, Entry};
use super::super::report::{Challenge, ReportResult};
use super::super::results::{
    self, REPORT_UNBUILT, ReportFacts, ResultsOnline, RunFacts, SAVE_LOCAL, Stages, UPLOAD_EXPLORE, UPLOAD_FAILED,
};
use crate::game::notifications::Notifications;

const DROP: u32 = 0x0053_5D34;

const BEGUN: Stages = Stages { request: 0, save: 0, ghost: u32::MAX, sent: u32::MAX, error: u32::MAX };

fn facts() -> RunFacts {
    RunFacts {
        drop: DROP,
        event_type: 0,
        score: 5_000,
        dead: false,
        board_value: 4_000,
        equip_wall_id: u32::MAX,
        challenge: None,
        ui_1d7: false,
    }
}

#[test]
fn the_run_beats_the_board_by_the_drops_order_and_a_failed_run_only_on_survive_types() {
    assert!(results::beats_board(0, 5, 4, false));
    assert!(!results::beats_board(0, 4, 4, false), "strictly");
    assert!(!results::beats_board(0, 5, 4, true), "failed");
    assert!(results::beats_board(3, 5, 4, true) && results::beats_board(4, 5, u32::MAX, true));
    assert!(results::beats_board(6, 4, 5, false) && !results::beats_board(6, 5, 4, false), "races lower");
    assert!(!results::beats_board(1, u32::MAX, 4, false) && results::beats_board(1, 0, u32::MAX, false));
    let run = results::run_report(RunFacts { event_type: 6, score: 3_000, ..facts() });
    assert!(run.timed && run.better && run.ghost == -1 && run.track == DropKey(DROP));
    let run = results::run_report(RunFacts { challenge: Some(Challenge { id: 7, beaten: true }), ..facts() });
    assert!(!run.timed && run.better);
    assert_eq!(run.challenge, Some(Challenge { id: 7, beaten: true }));
}

#[test]
fn the_mask_the_cells_and_the_time_follow_the_request_and_the_live_bit() {
    assert_eq!(results::upload_mask(true, true, true, true), UPLOAD_EXPLORE | SAVE_LOCAL);
    assert_eq!(results::upload_mask(false, true, true, true), SAVE_LOCAL, "the hub not logged in");
    assert_eq!(results::upload_mask(true, false, true, true), 0, "not a ghost drop");
    assert_eq!(results::upload_mask(true, true, false, false), 0);
    let group = StatGroup {
        columns: ["score", "score_modified_time", "equip_wall_id", "ghostid"]
            .iter()
            .map(|n| StatColumn { name: (*n).into() })
            .collect(),
    };
    let row = EntityStats {
        entity: EntityId::new(9).expect("an id"),
        values: ["4000", "1700000000", "4294967295", "12"].map(String::from).to_vec(),
    };
    let mut boards = Boards::default();
    assert_eq!(boards.keep(DropKey(DROP), &Columns::new(&group), &BoardValues { rows: vec![row] }), Ok(true));
    let entry = Entry { entity: 9, value: 4_000, modified: 1_700_000_000, wall: u32::MAX, ghost: 12 };
    assert_eq!(results::own_entry(0, true, &boards, DROP, Some(9)), Some(entry));
    assert_eq!(results::own_entry(0, true, &boards, DROP, Some(8)), None);
    assert_eq!(results::own_entry(0, true, &boards, DROP, None), None, "no id of the player's own");
    assert_eq!(results::own_entry(2, true, &boards, DROP, Some(9)), None, "the request did not end 0");
    assert_eq!(results::own_entry(0, false, &boards, DROP, Some(9)), None, "no Live bit");
    assert_eq!(results::results_time(0, true, 42), 42);
    assert_eq!(results::results_time(0, false, 42), u32::MAX);
}

#[test]
fn the_object_reports_after_its_task_and_ends_with_the_results_error() {
    let notifications = Notifications::default();
    let live = ReportFacts { live: true, board: true, state: 6 };
    let mut online = Scripted::new();
    online.answer::<SubmitOfflineGameReport>(&Empty {}, 0).expect("scripted");
    let mut run = results::run_report(facts());
    let mut object = ResultsOnline::saved(0, true, BEGUN);
    assert!(!object.awaits_recording() && !object.awaits_local_save());
    assert_eq!(object.update(&mut online, &notifications, &mut run, live, 0.1), None);
    assert_eq!(online.sent().len(), 1, "the report sent");
    assert!(notifications.dispatch(Notification::ReportResult(ResultNotification { error: 0 })));
    let mut outcome = None;
    for _ in 0..4 {
        outcome = outcome.or(object.update(&mut online, &notifications, &mut run, live, 0.1));
    }
    assert_eq!((outcome, object.result, run.ghost), (Some(0), Some(ReportResult::Notified { error: 0 }), -1));
    assert_eq!(object.stages, Stages { request: 0, save: 0, ghost: 0, sent: 0, error: 0 });
    let mut online = Scripted::new();
    let mut object = ResultsOnline::saved(0, false, BEGUN);
    let off = ReportFacts { live: false, board: true, state: 0 };
    assert_eq!(object.update(&mut online, &notifications, &mut run, off, 0.1), Some(0));
    assert!(online.sent().is_empty());
    let mut object = ResultsOnline::saved(0, false, Stages { request: 2, save: 2, ..Stages::default() });
    assert_eq!(object.update(&mut online, &notifications, &mut run, off, 0.1), Some(1));
    let mut object = ResultsOnline::saved(0, true, BEGUN);
    let connecting = ReportFacts { live: true, board: true, state: 4 };
    assert_eq!(object.update(&mut online, &notifications, &mut run, connecting, 0.1), Some(1));
    assert_eq!((object.error, object.stages.sent), (Some(REPORT_UNBUILT), REPORT_UNBUILT as u32));
    assert!(online.sent().is_empty());
    let mut online = Scripted::new();
    let mut object = ResultsOnline::saved(UPLOAD_EXPLORE | SAVE_LOCAL, true, BEGUN);
    object.deflated(&mut online, None);
    assert_eq!(object.update(&mut online, &notifications, &mut run, live, 0.1), None, "the local save runs");
    object.local_saved(false);
    assert_eq!(object.update(&mut online, &notifications, &mut run, live, 0.1), Some(1));
    assert_eq!((object.status, object.error), (6, Some(UPLOAD_FAILED)));
    assert!(online.sent().is_empty());
    let mut online = Scripted::new();
    let path = <SubmitOfflineGameReport as ssx_ridernet_proto::Endpoint>::PATH;
    online.fail(path, ssx_ridernet_proto::OnlineError::Offline, 0);
    let mut object = ResultsOnline::saved(SAVE_LOCAL, true, BEGUN);
    object.local_saved(true);
    assert_eq!(object.update(&mut online, &notifications, &mut run, live, 0.1), None);
    let mut outcome = None;
    for _ in 0..12 {
        outcome = outcome.or(object.update(&mut online, &notifications, &mut run, live, 1.0));
    }
    assert_eq!((outcome, object.result), (Some(1), Some(ReportResult::TimedOut)));
    assert_ne!(object.error, Some(REPORT_UNBUILT));
    assert_ne!(object.stages.sent, 0);
    assert_eq!(object.stages.error, ssx_ridernet_proto::error::ERR_TIMEOUT);
}

#[test]
fn the_outcome_reads_the_five_stages_as_0x82516b30() {
    let s = |request, save, ghost, sent, error| Stages { request, save, ghost, sent, error }.outcome();
    let none = u32::MAX;
    assert_eq!(Stages::default().outcome(), 1, "every stage −1: +0x1D0 is not 0");
    assert_eq!(s(2, 0, 0, 0, 0), 1, "offline request");
    assert_eq!(s(0, 0, 0, 0, 0), 0);
    assert_eq!(s(0, 0, 0, 0, 0x4005_0000), 1, "the timer's EROR");
    assert_eq!(s(0, 0, 0, 0x8006_0000, 0x8006_0000), 1, "a path that sent nothing with an error");
    assert_eq!(s(0, 0, 2, 0x4009_0000, 0x4009_0000), 1, "the upload failed");
    assert_eq!(s(0, 0, 6, 0, 0), 1, "upload and local save failed");
    assert_eq!(s(0, 0, 4, 0, 0), 2, "the local save failed");
    assert_eq!(s(0, 1, 0, 0, 0), 2, "the save job's save failed");
    assert_eq!(s(0, 2, 0, 0, 0), 2, "nothing withdrawn (the peek failed)");
    assert_eq!(s(0, 3, 0, 0, 0), 2, "the withdraw failed");
    assert_eq!(s(0, 3, 0, 0, 1), 1, "an error before the save job's");
    assert_eq!(s(0, none, 0, 0, 0), 3, "the save never ended: −1 is none of 1, 2, 3");
    assert_eq!(s(0, 1, none, 0, 0), 2, "the ghost stage −1 with the save job's 1");
    assert_eq!(s(0, 0, none, 0, 0), 3, "the ghost stage −1 alone");
}

fn ghost_file() -> Vec<u8> {
    let mut file = 0x46B70u32.to_be_bytes().to_vec();
    file.extend_from_slice(b"GCMP");
    file.extend_from_slice(&[0x78, 0xDA, 1, 2, 3]);
    file
}

fn uploading() -> ssx_ridernet_proto::Switch {
    use ssx_ridernet_proto::locker::{
        ConfirmUpload, ConfirmUploadAnswer, ContentId, ContentInfo, CreateContent, GhostCategory, SetOwnerGroup,
    };
    use ssx_ridernet_proto::{BytesMethod, BytesPath};
    let id = ContentId::new(77).expect("an id");
    let mut scripted = Scripted::new();
    let info = ContentInfo { content: id, category: GhostCategory::Explore, size: 0 };
    scripted.answer::<CreateContent>(&info, 0).expect("scripted");
    scripted.reply_bytes(BytesMethod::Put, &BytesPath::locker_content(id), Vec::new(), 0);
    scripted.answer::<ConfirmUpload>(&ConfirmUploadAnswer { content: id }, 0).expect("scripted");
    scripted.answer::<SetOwnerGroup>(&Empty {}, 0).expect("scripted");
    ssx_ridernet_proto::Switch::new(Box::new(scripted))
}

fn upload_run() -> super::super::results::ResultsRun {
    use super::super::results::ResultsRun;
    let report = results::run_report(RunFacts { board_value: u32::MAX, ..facts() });
    let facts = ReportFacts { live: true, board: false, state: 6 };
    let mut run = ResultsRun::posted(report, UPLOAD_EXPLORE, true, 0, facts);
    run.recording(Some(ghost_file()));
    run.saved(0);
    run
}

#[test]
fn the_owner_group_request_is_taken_after_the_object_s_end_or_cancelled_with_it() {
    use ssx_ridernet_proto::online::Offline;
    let notifications = Notifications::default();
    let mut online = uploading();
    let mut run = upload_run();
    let outcome = (0..50).find_map(|_| run.update(&mut online, &notifications, true, 6, 0.016));
    assert_eq!(outcome, Some(0));
    let mut group = run.locker.take().expect("the setOwnerGroup handed on");
    for _ in 0..50 {
        group.update(&mut online);
        if group.failed().is_some() {
            break;
        }
    }
    assert_eq!(group.failed(), Some(false), "status 0");
    assert_eq!(online.in_flight(), 0);
    online.replace(Box::new(Offline::default()));
    assert_eq!((online.retired(), online.in_flight()), (0, 0), "no transport kept");
    let mut online = uploading();
    let mut run = upload_run();
    assert_eq!(run.update(&mut online, &notifications, true, 6, 0.016), None);
    assert_eq!(online.in_flight(), 1, "the upload's command in flight");
    run.cancel(&mut online);
    online.replace(Box::new(Offline::default()));
    assert_eq!((online.retired(), online.in_flight()), (0, 0), "nothing left of the cancelled object");
}
