use ssx_ridernet_proto::error::ERR_TIMEOUT;
use ssx_ridernet_proto::gamereporting::{ResultNotification, SubmitOfflineGameReport};
use ssx_ridernet_proto::ghost::IMAGE_BYTES;
use ssx_ridernet_proto::locker::{
    ConfirmUpload, ConfirmUploadAnswer, ConfirmUploadRequest, ContentId, ContentInfo, CreateContent,
    CreateContentRequest, GetContentInfo, GetContentInfoRequest, GhostCategory, SetOwnerGroup, SetOwnerGroupRequest,
};
use ssx_ridernet_proto::notifications::{Notification, Poll, PollAnswer, Queued};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{BytesMethod, BytesPath, DropKey, Empty, Endpoint, OnlineError};

use super::super::Failure;
use super::super::ghost_fetch::{GhostFetch, cache_name};
use super::super::report::{Challenge, ReportResult, ReportSend, RunReport, TIMER_SECONDS, explore_report};
use super::super::upload::{GhostUpload, UploadEnd};
use crate::game::notifications::{Notifications, Poller};

fn id(value: i32) -> ContentId {
    ContentId::new(value).expect("an id")
}

fn ghost_file() -> Vec<u8> {
    let mut file = u32::try_from(IMAGE_BYTES).expect("fits").to_be_bytes().to_vec();
    file.extend_from_slice(b"GCMP");
    file.extend_from_slice(&[0x78, 0xDA, 1, 2, 3, 4, 5]);
    file
}

fn info(content: i32, size: u32) -> ContentInfo {
    ContentInfo { content: id(content), category: GhostCategory::Explore, size }
}

fn upload_end(upload: &mut GhostUpload, online: &mut Scripted) -> UploadEnd {
    (0..100).find_map(|_| upload.update(online)).expect("the upload ended")
}

#[test]
fn an_upload_creates_sends_and_confirms_and_ends_with_the_confirmed_id() {
    let mut online = Scripted::new();
    online.answer::<CreateContent>(&info(77, 0), 1).expect("scripted");
    online.reply_bytes(BytesMethod::Put, &BytesPath::locker_content(id(77)), Vec::new(), 2);
    online.answer::<ConfirmUpload>(&ConfirmUploadAnswer { content: id(77) }, 0).expect("scripted");
    let file = ghost_file();
    let mut upload = GhostUpload::start(&mut online, GhostCategory::Explore, 0, file.clone()).expect("started");
    assert_eq!(upload_end(&mut upload, &mut online), UploadEnd { failed: false, ghost: 77 });
    let create = online.sent_request::<CreateContent>(0).expect("sent").expect("read");
    assert_eq!(create, CreateContentRequest { category: GhostCategory::Explore, expires: 0 });
    assert_eq!(online.sent_bytes()[0].request.body.as_deref(), Some(&file[..]));
    assert_eq!(online.sent_bytes()[0].request.idle_ms, 30_000);
    let confirm = online.sent_request::<ConfirmUpload>(1).expect("sent").expect("read");
    let size = u32::try_from(file.len()).expect("fits");
    assert_eq!(
        confirm,
        ConfirmUploadRequest { content: id(77), category: GhostCategory::Explore, size, failed: false }
    );
}

#[test]
fn bytes_not_all_sent_are_confirmed_as_failed_and_name_no_ghost() {
    let mut online = Scripted::new();
    online.answer::<CreateContent>(&info(5, 0), 0).expect("scripted");
    online.fail_bytes(BytesMethod::Put, &BytesPath::locker_content(id(5)), OnlineError::TimedOut, 0);
    online.answer::<ConfirmUpload>(&ConfirmUploadAnswer { content: id(5) }, 0).expect("scripted");
    let mut upload = GhostUpload::start(&mut online, GhostCategory::Explore, 0, ghost_file()).expect("started");
    assert_eq!(upload_end(&mut upload, &mut online), UploadEnd { failed: true, ghost: -1 });
    assert!(online.sent_request::<ConfirmUpload>(1).expect("sent").expect("read").failed, "STST set");
    let mut online = Scripted::new();
    online.fail(<CreateContent as Endpoint>::PATH, OnlineError::Offline, 0);
    let mut upload = GhostUpload::start(&mut online, GhostCategory::Explore, 0, ghost_file()).expect("started");
    assert_eq!(upload_end(&mut upload, &mut online), UploadEnd { failed: true, ghost: -1 });
    assert_eq!((online.sent().len(), online.sent_bytes().len()), (1, 0));
    let mut online = Scripted::new();
    online.answer::<CreateContent>(&info(5, 0), 0).expect("scripted");
    online.reply_bytes(BytesMethod::Put, &BytesPath::locker_content(id(5)), Vec::new(), 0);
    online.answer::<ConfirmUpload>(&ConfirmUploadAnswer { content: id(6) }, 0).expect("scripted");
    let mut upload = GhostUpload::start(&mut online, GhostCategory::Explore, 0, ghost_file()).expect("started");
    assert_eq!(upload_end(&mut upload, &mut online), UploadEnd { failed: true, ghost: -1 });
    let mut online = Scripted::new();
    online.answer::<CreateContent>(&info(5, 0), 0).expect("scripted");
    let mut upload = GhostUpload::start(&mut online, GhostCategory::LiveEvent, 0, ghost_file()).expect("started");
    assert_eq!(upload_end(&mut upload, &mut online), UploadEnd { failed: true, ghost: -1 });
    let refused = GhostUpload::start(&mut online, GhostCategory::Explore, 0, vec![0; 16]);
    assert!(matches!(refused, Err(Failure::Unsendable(_))));
}

fn good_upload(online: &mut Scripted, category: GhostCategory, owner_group: Result<(), OnlineError>) -> GhostUpload {
    online.answer::<CreateContent>(&ContentInfo { content: id(77), category, size: 0 }, 0).expect("scripted");
    online.reply_bytes(BytesMethod::Put, &BytesPath::locker_content(id(77)), Vec::new(), 0);
    online.answer::<ConfirmUpload>(&ConfirmUploadAnswer { content: id(77) }, 0).expect("scripted");
    match owner_group {
        Ok(()) => online.answer::<SetOwnerGroup>(&Empty {}, 2).expect("scripted"),
        Err(error) => online.fail(<SetOwnerGroup as Endpoint>::PATH, error, 2),
    }
    let mut upload = GhostUpload::start(online, category, 0, ghost_file()).expect("started");
    assert_eq!(upload_end(&mut upload, online), UploadEnd { failed: false, ghost: 77 });
    upload
}

#[test]
fn a_good_end_sends_set_owner_group_and_no_status_changes_anything() {
    for category in [GhostCategory::Explore, GhostCategory::LiveEvent] {
        let mut online = Scripted::new();
        let mut upload = good_upload(&mut online, category, Ok(()));
        let sent = online.sent_request::<SetOwnerGroup>(2).expect("sent").expect("read");
        assert_eq!(sent, SetOwnerGroupRequest { content: id(77), category });
        assert_eq!(online.sent()[2].timeout_ms, 10_000);
        assert!(upload.in_flight());
        assert_eq!(upload.owner_group().and_then(|g| g.failed()), None);
        for _ in 0..3 {
            assert_eq!(upload.update(&mut online), None, "the task's end is given once");
        }
        assert_eq!(upload.owner_group().and_then(|g| g.failed()), Some(false));
        assert!(!upload.in_flight());
        assert_eq!((online.sent().len(), online.in_flight()), (3, 0));
    }
    let mut online = Scripted::new();
    let mut upload = good_upload(&mut online, GhostCategory::Explore, Err(OnlineError::Offline));
    for _ in 0..3 {
        assert_eq!(upload.update(&mut online), None);
    }
    assert_eq!(upload.owner_group().and_then(|g| g.failed()), Some(true));
    assert_eq!((online.sent().len(), online.sent_bytes().len(), online.in_flight()), (3, 1, 0));
    let mut online = Scripted::new();
    let upload = good_upload(&mut online, GhostCategory::Explore, Ok(()));
    assert_eq!(online.in_flight(), 1);
    upload.cancel(&mut online);
    assert_eq!(online.in_flight(), 0);
}

#[test]
fn a_failed_end_sends_no_set_owner_group() {
    let mut online = Scripted::new();
    online.answer::<CreateContent>(&info(5, 0), 0).expect("scripted");
    online.fail_bytes(BytesMethod::Put, &BytesPath::locker_content(id(5)), OnlineError::TimedOut, 0);
    online.answer::<ConfirmUpload>(&ConfirmUploadAnswer { content: id(5) }, 0).expect("scripted");
    let mut upload = GhostUpload::start(&mut online, GhostCategory::Explore, 0, ghost_file()).expect("started");
    assert!(upload_end(&mut upload, &mut online).failed);
    assert!(upload.owner_group().is_none() && !upload.in_flight());
    assert!(online.sent().iter().all(|sent| sent.path != <SetOwnerGroup as Endpoint>::PATH));
    let mut online = Scripted::new();
    online.answer::<CreateContent>(&info(5, 0), 0).expect("scripted");
    online.reply_bytes(BytesMethod::Put, &BytesPath::locker_content(id(5)), Vec::new(), 0);
    online.fail(<ConfirmUpload as Endpoint>::PATH, OnlineError::TimedOut, 0);
    let mut upload = GhostUpload::start(&mut online, GhostCategory::Explore, 0, ghost_file()).expect("started");
    assert!(upload_end(&mut upload, &mut online).failed);
    assert!(upload.owner_group().is_none());
    assert_eq!(online.sent().len(), 2);
}

fn run() -> RunReport {
    RunReport {
        track: DropKey(0x0053_5D34),
        score: 51_234,
        ghost: 77,
        timed: false,
        equip_wall_id: u32::MAX,
        better: true,
        board_value: u32::MAX,
        dead: false,
        challenge: None,
        ui_1d7: false,
    }
}

#[test]
fn the_report_is_filled_as_0x82517408_fills_it() {
    let report = explore_report(&run());
    assert_eq!(report.track, DropKey(0x0053_5D34));
    let s = report.stats;
    assert_eq!((s.score, s.ghost, s.equip_wall_id, s.percent), (Some(51_234), 77, u32::MAX, 100));
    assert_eq!((s.unk_flag, s.unk_vald, s.unk_dead, s.unk_scha, s.unk_tlst), (false, true, false, 0, true));
    let challenged = RunReport { challenge: Some(Challenge { id: -9, beaten: true }), ui_1d7: false, ..run() };
    let s = explore_report(&challenged).stats;
    assert_eq!((s.unk_scha, s.unk_tlst), (-9, false));
    let s = explore_report(&RunReport { ui_1d7: true, timed: true, dead: true, ..run() }).stats;
    assert_eq!((s.unk_tlst, s.unk_flag, s.unk_dead), (false, true, true));
}

#[test]
fn the_report_waits_for_its_send_and_its_result_and_the_timer_stands_for_a_result_that_does_not_come() {
    let notifications = Notifications::default();
    let result = |error| Notification::ReportResult(ResultNotification { error });
    let mut online = Scripted::new();
    online.answer::<SubmitOfflineGameReport>(&Empty {}, 1).expect("scripted");
    let mut send = ReportSend::send(&mut online, &notifications, &explore_report(&run())).expect("sent");
    assert_eq!(online.sent()[0].timeout_ms, 10_000);
    send.update(&mut online, 1.0);
    assert_eq!(send.sent(), None);
    send.update(&mut online, 1.0);
    assert_eq!(send.sent(), Some(&Ok(())));
    assert!(!send.ended());
    send.update(&mut online, TIMER_SECONDS - 2.5);
    assert_eq!(send.result(), None);
    send.update(&mut online, 0.5);
    assert_eq!(send.result(), Some(ReportResult::TimedOut));
    assert_eq!(send.result().map(ReportResult::error), Some(ERR_TIMEOUT));
    assert!(send.ended());
    assert!(!notifications.dispatch(result(0)));
    assert_eq!(send.result(), Some(ReportResult::TimedOut));
    let mut online = Scripted::new();
    online.fail(<SubmitOfflineGameReport as Endpoint>::PATH, OnlineError::Offline, 0);
    let mut send = ReportSend::send(&mut online, &notifications, &explore_report(&run())).expect("sent");
    assert!(notifications.dispatch(result(0x4009_0000)));
    send.update(&mut online, 60.0);
    assert_eq!(send.result(), Some(ReportResult::Notified { error: 0x4009_0000 }));
    assert_eq!(send.result().map(ReportResult::error), Some(0x4009_0000));
    assert_eq!(send.sent(), Some(&Err(OnlineError::Offline)));
    assert!(!notifications.dispatch(result(0)), "given up with the result");
}

#[test]
fn a_report_whose_send_ended_well_asks_for_a_poll() {
    let notifications = Notifications::default();
    let mut online = Scripted::new();
    online.answer::<SubmitOfflineGameReport>(&Empty {}, 0).expect("scripted");
    let mut send = ReportSend::send(&mut online, &notifications, &explore_report(&run())).expect("sent");
    let mut poller = Poller::default();
    let t0 = std::time::Instant::now();
    online
        .answer::<Poll>(&PollAnswer { items: Vec::new(), next_poll_ms: 300_000, connection: 1 }, 0)
        .expect("scripted");
    poller.update(&mut online, true, t0, &notifications);
    poller.update(&mut online, true, t0, &notifications);
    assert_eq!(online.sent().len(), 2, "the report and one poll");
    send.update(&mut online, 0.1);
    let queued = Queued { seq: 4, notification: Notification::ReportResult(ResultNotification { error: 0 }) };
    online
        .answer::<Poll>(&PollAnswer { items: vec![queued], next_poll_ms: 300_000, connection: 1 }, 0)
        .expect("scripted");
    poller.update(&mut online, true, t0, &notifications);
    poller.update(&mut online, true, t0, &notifications);
    assert_eq!(online.sent().len(), 3, "polled at once, not after the 5 min");
    send.update(&mut online, 0.1);
    assert_eq!(send.result(), Some(ReportResult::Notified { error: 0 }));
}

#[test]
fn a_locker_ghost_is_fetched_by_its_info_and_bytes_and_checked() {
    assert_eq!(cache_name(1, id(1234)), "ghostcache_locker_1_1234.bin");
    let file = ghost_file();
    let size = u32::try_from(file.len()).expect("fits");
    let mut online = Scripted::new();
    online.answer::<GetContentInfo>(&info(9, size), 0).expect("scripted");
    online.reply_bytes(BytesMethod::Get, &BytesPath::locker_content(id(9)), file.clone(), 1);
    let mut fetch = GhostFetch::start(&mut online, 1, id(9)).expect("a Locker type").expect("sent");
    let end = (0..100).find_map(|_| fetch.update(&mut online)).expect("ended");
    assert_eq!(end, Ok(file.clone()));
    let asked = online.sent_request::<GetContentInfo>(0).expect("sent").expect("read");
    assert_eq!(asked, GetContentInfoRequest { content: id(9), category: GhostCategory::Explore });
    assert_eq!(
        (online.sent_bytes()[0].request.max_answer, online.sent_bytes()[0].request.idle_ms),
        (file.len(), 30_000)
    );
    assert!(GhostFetch::start(&mut online, 4, id(9)).is_none());
    for (answer, bytes) in [(info(9, 0), None), (info(8, size), None), (info(9, size), Some(file[..12].to_vec()))] {
        let mut online = Scripted::new();
        online.answer::<GetContentInfo>(&answer, 0).expect("scripted");
        if let Some(bytes) = bytes {
            online.reply_bytes(BytesMethod::Get, &BytesPath::locker_content(id(9)), bytes, 0);
        }
        let mut fetch = GhostFetch::start(&mut online, 1, id(9)).expect("a Locker type").expect("sent");
        let end = (0..100).find_map(|_| fetch.update(&mut online)).expect("ended");
        assert!(matches!(end, Err(Failure::Online(OnlineError::InvalidAnswer(_)))), "{end:?}");
    }
}
