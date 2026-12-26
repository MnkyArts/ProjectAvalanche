use std::time::{Duration, Instant};

use ssx_ridernet_proto::ghost::IMAGE_BYTES;
use ssx_ridernet_proto::locker::{
    ConfirmUpload, ConfirmUploadAnswer, ConfirmUploadRequest, ContentId, ContentInfo, CreateContent, GetContentInfo,
    GhostCategory,
};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{BytesMethod, OnlineError};

use super::super::Failure;
use super::super::ghost_fetch::GhostFetch;
use super::super::upload::{BYTES_DEADLINE_MS, GhostUpload, UploadEnd};

fn limit() -> Duration {
    Duration::from_millis(BYTES_DEADLINE_MS.into())
}

fn info(size: u32) -> ContentInfo {
    ContentInfo { content: ContentId::new(77).expect("an id"), category: GhostCategory::Explore, size }
}

fn ghost_file() -> Vec<u8> {
    let mut file = u32::try_from(IMAGE_BYTES).expect("fits").to_be_bytes().to_vec();
    file.extend_from_slice(b"GCMP");
    file.extend_from_slice(&[0x78, 0xDA, 1, 2, 3, 4, 5]);
    file
}

#[test]
fn a_download_that_never_finishes_ends_at_the_limit_in_all() {
    assert_eq!(BYTES_DEADLINE_MS, 120_000);
    let mut online = Scripted::new();
    online.answer::<GetContentInfo>(&info(5_000), 0).expect("scripted");
    let content = ContentId::new(77).expect("an id");
    let mut fetch = GhostFetch::start(&mut online, 1, content).expect("a Locker type").expect("sent");
    let t0 = Instant::now();
    assert!(fetch.update_at(&mut online, t0).is_none(), "the info taken, the bytes asked for");
    assert_eq!(online.sent_bytes().len(), 1);
    assert_eq!(online.sent_bytes()[0].request.method, BytesMethod::Get);
    assert!(fetch.update_at(&mut online, t0 + limit() - Duration::from_millis(1)).is_none());
    let end = fetch.update_at(&mut online, t0 + limit()).expect("ended at the limit");
    assert!(matches!(end, Err(Failure::Online(OnlineError::TimedOut))), "{end:?}");
    assert_eq!(online.in_flight(), 0, "the bytes' request dropped");
    assert!(fetch.update_at(&mut online, t0 + limit() * 2).is_none(), "ended once");
}

#[test]
fn an_upload_that_never_finishes_its_bytes_confirms_them_failed_at_the_limit() {
    let mut online = Scripted::new();
    online.answer::<CreateContent>(&info(0), 0).expect("scripted");
    online
        .answer::<ConfirmUpload>(&ConfirmUploadAnswer { content: ContentId::new(77).expect("an id") }, 0)
        .expect("scripted");
    let file = ghost_file();
    let mut upload = GhostUpload::start(&mut online, GhostCategory::Explore, 0, file.clone()).expect("started");
    let t0 = Instant::now();
    assert_eq!(upload.update_at(&mut online, t0), None, "created, the bytes sent off");
    assert_eq!(online.sent_bytes().len(), 1);
    assert_eq!(upload.update_at(&mut online, t0 + limit() - Duration::from_millis(1)), None);
    let at = t0 + limit();
    let end = (0..4).find_map(|_| upload.update_at(&mut online, at)).expect("the task ended");
    assert_eq!(end, UploadEnd { failed: true, ghost: -1 }, "STST: not every byte sent (0x828AB378)");
    let confirm = online.sent_request::<ConfirmUpload>(1).expect("sent").expect("read");
    let size = u32::try_from(file.len()).expect("fits");
    let content = ContentId::new(77).expect("an id");
    assert_eq!(confirm, ConfirmUploadRequest { content, category: GhostCategory::Explore, size, failed: true });
    assert_eq!(online.in_flight(), 0);
}
