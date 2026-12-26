use std::time::{Duration, Instant};

use ssx_ridernet_proto::ghost::check_file;
use ssx_ridernet_proto::locker::{
    ConfirmUpload, ConfirmUploadRequest, ContentId, ContentInfo, CreateContent, CreateContentRequest, GhostCategory,
    GhostRef, SetOwnerGroup, SetOwnerGroupRequest,
};
use ssx_ridernet_proto::online::{self, Pending, PendingBytes};
use ssx_ridernet_proto::{BytesMethod, BytesPath, BytesRequest, Invalid, Online, Status};

pub const BYTES_IDLE_MS: u32 = 30_000;

// PORT(choice): 120 000 ms in all for the bytes of one ghost file, beside the byte client's 30 000 ms without a byte
// moving (BYTES_IDLE_MS, 0x83053D24). A ghost file is at most 289 756 bytes (`ghost::MAX_FILE_BYTES`), so the limit
// ends a transfer slower than about 2.4 KB/s on average, and a server that moves a byte every 29 s no longer holds
// the launch (`GameMode_StartDrop`'s ready test 0x8247E0F8 waits while a request is pending) or the results for days.
// It ends the bytes as the idle limit does: the download fails (no ghost), the upload's bytes count as not all sent
// (`confirmUpload` with `STST`). The console's byte client had the idle limit alone (the poll 0x830535C0) and no limit
// in all, against EA's storage.
pub const BYTES_DEADLINE_MS: u32 = 120_000;

pub(super) fn past_deadline(since: Instant, now: Instant) -> bool {
    now.saturating_duration_since(since) >= Duration::from_millis(BYTES_DEADLINE_MS.into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UploadEnd {
    pub failed: bool,
    pub ghost: GhostRef,
}

impl UploadEnd {
    const FAILED: Self = Self { failed: true, ghost: -1 };
}

#[derive(Debug)]
pub struct GhostUpload {
    category: GhostCategory,
    file: Vec<u8>,
    stage: Stage,
    owner_group: Option<OwnerGroup>,
}

#[derive(Debug)]
enum Stage {
    Create(Pending<CreateContent>),
    Bytes(ContentInfo, PendingBytes, Instant),
    Confirm { content: ContentInfo, sent_all: bool, pending: Pending<ConfirmUpload> },
    Ended,
}

impl GhostUpload {
    pub fn start(
        online: &mut dyn Online,
        category: GhostCategory,
        expires: i32,
        file: Vec<u8>,
    ) -> Result<Self, super::Failure> {
        // PORT(choice): a file that is no ghost file (`ghost::check_file`) is not sent: the port's service refuses
        // every upload that does not parse as one. The console's task uploaded the bytes its deflate made
        // (`GhostFile_Deflate` 0x82540F50).
        check_file(&file).map_err(|why: Invalid| super::Failure::Unsendable(why.to_string()))?;
        let pending = online::send::<CreateContent>(online, &CreateContentRequest { category, expires })?;
        Ok(Self { category, file, stage: Stage::Create(pending), owner_group: None })
    }

    pub fn update(&mut self, online: &mut dyn Online) -> Option<UploadEnd> {
        self.update_at(online, Instant::now())
    }

    pub fn update_at(&mut self, online: &mut dyn Online, now: Instant) -> Option<UploadEnd> {
        if let Some(group) = &mut self.owner_group {
            group.update(online);
        }
        let end = self.step(online, now)?;
        if !end.failed
            && let Some(content) = ContentId::new(end.ghost)
        {
            self.owner_group = Some(OwnerGroup::send(online, self.category, content));
        }
        Some(end)
    }

    pub fn in_flight(&self) -> bool {
        !matches!(self.stage, Stage::Ended) || self.owner_group.as_ref().is_some_and(|group| group.failed().is_none())
    }

    pub fn owner_group(&self) -> Option<&OwnerGroup> {
        self.owner_group.as_ref()
    }

    pub fn take_owner_group(&mut self) -> Option<OwnerGroup> {
        self.owner_group.take_if(|group| group.failed().is_none())
    }

    fn step(&mut self, online: &mut dyn Online, now: Instant) -> Option<UploadEnd> {
        match std::mem::replace(&mut self.stage, Stage::Ended) {
            Stage::Create(pending) => match pending.poll(online) {
                Status::Pending => self.wait(Stage::Create(pending)),
                Status::Ready(Err(_)) => Some(UploadEnd::FAILED),
                // PORT(choice): an answer of another category than asked fails the task: the port's service is
                // checked. The console kept whatever INFO EA's Locker answered (0x828AB508 → object+0xA60).
                Status::Ready(Ok(info)) if info.category != self.category => Some(UploadEnd::FAILED),
                Status::Ready(Ok(info)) => {
                    // PORT(choice): the bytes go to the port's own path /v1/locker/content/<id> of its service. The
                    // console's worker 0x828AB090 sent them to the storage address EA's Locker answered (UURL).
                    let request = BytesRequest {
                        method: BytesMethod::Put,
                        path: BytesPath::locker_content(info.content),
                        body: Some(self.file.clone()),
                        max_answer: 0,
                        idle_ms: BYTES_IDLE_MS,
                    };
                    self.wait(Stage::Bytes(info, online::send_bytes(online, request), now))
                }
            },
            Stage::Bytes(content, pending, since) => match pending.poll(online) {
                Status::Pending if past_deadline(since, now) => {
                    pending.cancel(online);
                    self.confirm(online, content, false)
                }
                Status::Pending => self.wait(Stage::Bytes(content, pending, since)),
                // PORT(choice): the bytes count as sent when the port's service answered the `PUT` with success, and
                // `confirmUpload` says the bytes failed (`STST`) for any other end: a refusal, a lost connection, a
                // limit. The service answers a `PUT` only after it has the whole body and has checked and stored it,
                // and stores nothing it refused, so a refused `PUT` left no bytes to confirm; `STST` set lets the
                // service release the content at once. The console's worker 0x828AB090 set its success byte +0x208
                // (task+0xDB0, `stb` at 0x828AB184) when the client's `done` answered 1 with every byte counted
                // (0x828AB108…0x828AB118) or after a negative last send (0x828AB100 / 0x828AB104, 0x828AB17C /
                // 0x828AB180), whatever HTTP status EA's storage answered (no `cmpwi 0xc8` in 0x828AB090; the fetch's
                // 0x828AB274 tests 200). Against the port's service the task fails either way: `STST` 0 for a content
                // without bytes is refused ("the content has no bytes"), and with `STST` set the game takes no id
                // (0x828AB39C–0x828AB3AC).
                Status::Ready(sent) => self.confirm(online, content, sent.is_ok()),
            },
            Stage::Confirm { content, sent_all, pending } => match pending.poll(online) {
                Status::Pending => self.wait(Stage::Confirm { content, sent_all, pending }),
                Status::Ready(Err(_)) => Some(UploadEnd::FAILED),
                Status::Ready(Ok(_)) if !sent_all => Some(UploadEnd::FAILED),
                // PORT(choice): a confirmation of another content than the one created fails the task: the port's
                // service is checked. The console took INFO.CID as EA's Locker answered it (0x828AB390).
                Status::Ready(Ok(answer)) if answer.content != content.content => Some(UploadEnd::FAILED),
                Status::Ready(Ok(answer)) => Some(UploadEnd { failed: false, ghost: answer.content.get() }),
            },
            Stage::Ended => None,
        }
    }

    fn confirm(&mut self, online: &mut dyn Online, content: ContentInfo, sent_all: bool) -> Option<UploadEnd> {
        let size = u32::try_from(self.file.len()).unwrap_or(u32::MAX);
        let request =
            ConfirmUploadRequest { content: content.content, category: content.category, size, failed: !sent_all };
        match online::send::<ConfirmUpload>(online, &request) {
            Ok(pending) => self.wait(Stage::Confirm { content, sent_all, pending }),
            Err(_) => Some(UploadEnd::FAILED),
        }
    }

    fn wait(&mut self, stage: Stage) -> Option<UploadEnd> {
        self.stage = stage;
        None
    }

    pub fn cancel(mut self, online: &mut dyn Online) {
        match std::mem::replace(&mut self.stage, Stage::Ended) {
            Stage::Create(pending) => pending.cancel(online),
            Stage::Bytes(_, pending, _) => pending.cancel(online),
            Stage::Confirm { pending, .. } => pending.cancel(online),
            Stage::Ended => {}
        }
        if let Some(group) = self.owner_group.take() {
            group.cancel(online);
        }
    }
}

#[derive(Debug)]
pub struct OwnerGroup {
    pending: Option<Pending<SetOwnerGroup>>,
    failed: Option<bool>,
}

impl OwnerGroup {
    pub fn send(online: &mut dyn Online, category: GhostCategory, content: ContentId) -> Self {
        match online::send::<SetOwnerGroup>(online, &SetOwnerGroupRequest { content, category }) {
            Ok(pending) => Self { pending: Some(pending), failed: None },
            Err(_) => Self { pending: None, failed: Some(true) },
        }
    }

    pub fn update(&mut self, online: &mut dyn Online) {
        if let Some(pending) = self.pending
            && let Status::Ready(end) = pending.poll(online)
        {
            self.pending = None;
            self.failed = Some(end.is_err());
        }
    }

    pub fn failed(&self) -> Option<bool> {
        self.failed
    }

    pub fn cancel(self, online: &mut dyn Online) {
        if let Some(pending) = self.pending {
            pending.cancel(online);
        }
    }
}
