use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ssx_ridernet_proto::ghost::check_file;
use ssx_ridernet_proto::locker::{ContentId, ContentInfo, GetContentInfo, GetContentInfoRequest, GhostCategory};
use ssx_ridernet_proto::online::{self, Pending, PendingBytes};
use ssx_ridernet_proto::{BytesMethod, BytesPath, BytesRequest, Online, OnlineError, Status};

use super::Failure;
use super::ghost_cache::{Accept, GhostCache, Line, Lookup, Pruned, ReadTurn};
use super::upload::{BYTES_IDLE_MS, past_deadline};

// PORT(choice): 30 000 ms, the byte client's limit without a byte moving (BYTES_IDLE_MS, 0x83053D24): the read hands
// the fetch nothing until it ends, so it gets the time a transfer may go without a byte. The read takes at most
// 290 001 bytes (`ghost::LOAD_BUFFER_BYTES` + 1) of a local file; a file system that hangs (a network share, FUSE) held the
// launch without end, as `GameMode_StartDrop`'s ready test 0x8247E0F8 waits while the request is pending (polled at
// +1 h, +1 day and +1 week, round rnhostile8). Now a launch waits at most 30 s for the cache, then the download's own
// limits (BYTES_IDLE_MS, BYTES_DEADLINE_MS 120 000 ms in all from the bytes' request): the cache costs at most a quarter
// of what the download may take. The console read the file in an asynchronous task (0x82541B58, update 0x82541CD0) on
// the title's own utility drive `cache:`, with no time limit found.
pub const CACHE_READ_MS: u32 = BYTES_IDLE_MS;

pub fn category(kind: i32) -> Option<GhostCategory> {
    match kind {
        1 => Some(GhostCategory::Explore),
        2 => Some(GhostCategory::LiveEvent),
        3 => Some(GhostCategory::Developer),
        _ => None,
    }
}

pub fn cache_name(kind: i32, content: ContentId) -> String {
    format!("ghostcache_locker_{kind}_{}.bin", content.get())
}

#[derive(Clone, Debug)]
pub struct Cached {
    pub cache: GhostCache,
    pub accept: Accept,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Cache,
    Service { refused: Option<String> },
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cache => f.write_str("from the ghost cache"),
            Self::Service { refused: None } => f.write_str("downloaded"),
            Self::Service { refused: Some(why) } => write!(f, "downloaded (the ghost cache's {why})"),
        }
    }
}

#[derive(Debug)]
pub struct GhostFetch {
    kind: i32,
    category: GhostCategory,
    content: ContentId,
    stage: Stage,
    cached: Option<Cached>,
    refused: Option<String>,
    source: Option<Source>,
    writing: Option<Result<JoinHandle<Result<Pruned, String>>, String>>,
    turn: Option<Arc<ReadTurn>>,
    left_behind: Option<JoinHandle<Lookup>>,
}

#[derive(Debug)]
enum Stage {
    // PORT(choice): the cache file is read on a thread of its own and its end looked at once a frame, and the
    // download's write runs on another, which nothing waits for: the frame's thread never waits for the disk (a write
    // under another program's write-back took 0.15–45 s on btrfs, rounds boot1 and io1), and a write cut off by the
    // game's end leaves the old file (`GhostCache::write`). The console's read and write were asynchronous as well
    // (0x82FAD750, 0x82FAD578, 0x82FAD668 with callbacks), but its cache task counted the write's end before it
    // finished (0x8253E958 increments +0xBB8 and sets state 4 at the miss count), so its launch waited for the write;
    // the ghost was loaded before the write there too (0x8253F858 calls `GhostManager_LoadGhostFile` first).
    Cache(JoinHandle<Lookup>, Instant),
    Info(Pending<GetContentInfo>),
    Bytes(ContentInfo, PendingBytes, Instant),
    Ended,
}

impl GhostFetch {
    fn new(kind: i32, category: GhostCategory, content: ContentId, cached: Option<Cached>) -> Self {
        Self {
            kind,
            category,
            content,
            stage: Stage::Ended,
            cached,
            refused: None,
            source: None,
            writing: None,
            turn: None,
            left_behind: None,
        }
    }

    pub fn start(online: &mut dyn Online, kind: i32, content: ContentId) -> Option<Result<Self, Failure>> {
        let category = category(kind)?;
        let mut fetch = Self::new(kind, category, content, None);
        Some(fetch.ask(online).map(|()| fetch))
    }

    pub fn start_cached(
        online: &mut dyn Online,
        cached: Cached,
        kind: i32,
        content: ContentId,
    ) -> Option<Result<Self, Failure>> {
        Self::start_cached_at(online, cached, kind, content, Instant::now())
    }

    pub fn start_cached_at(
        online: &mut dyn Online,
        cached: Cached,
        kind: i32,
        content: ContentId,
        now: Instant,
    ) -> Option<Result<Self, Failure>> {
        let category = category(kind)?;
        let turn = Arc::new(ReadTurn::default());
        let (reader, held) = (cached.clone(), Arc::clone(&turn));
        let read = std::thread::Builder::new()
            .name("ghost-cache-read".into())
            .spawn(move || reader.cache.read_in_turn(kind, content, reader.accept, &held));
        let mut fetch = Self::new(kind, category, content, Some(cached));
        fetch.turn = Some(turn);
        match read {
            Ok(thread) => {
                fetch.stage = Stage::Cache(thread, now);
                Some(Ok(fetch))
            }
            Err(e) => {
                let log = format!("the read of {} did not start: {e}", fetch.name());
                fetch.missed(format!("read did not start: {e}"), &log);
                Some(fetch.ask(online).map(|()| fetch))
            }
        }
    }

    fn name(&self) -> String {
        cache_name(self.kind, self.content)
    }

    fn missed(&mut self, why: String, log: &str) {
        if let Some(cached) = &self.cached {
            cached.cache.say(Line::Warning(&format!("ghost cache: {log}")));
        }
        self.refused = Some(why);
    }

    fn ask(&mut self, online: &mut dyn Online) -> Result<(), Failure> {
        let request = GetContentInfoRequest { content: self.content, category: self.category };
        self.stage = Stage::Info(online::send::<GetContentInfo>(online, &request).map_err(Failure::from)?);
        Ok(())
    }

    pub fn source(&self) -> Option<&Source> {
        self.source.as_ref()
    }

    pub fn settle_cache(&mut self) -> Option<Result<Pruned, String>> {
        Some(match self.writing.take()? {
            Ok(thread) => thread.join().unwrap_or_else(|_| Err(WRITE_PANICKED.into())),
            Err(why) => Err(why),
        })
    }

    #[cfg(test)]
    pub(super) fn settle_left_read(&mut self) -> Option<std::thread::Result<Lookup>> {
        self.left_behind.take().map(JoinHandle::join)
    }

    #[cfg(test)]
    pub(super) fn read_turn(&self) -> Option<Arc<ReadTurn>> {
        self.turn.clone()
    }

    pub fn update(&mut self, online: &mut dyn Online) -> Option<Result<Vec<u8>, Failure>> {
        self.update_at(online, Instant::now())
    }

    pub fn update_at(&mut self, online: &mut dyn Online, now: Instant) -> Option<Result<Vec<u8>, Failure>> {
        match std::mem::replace(&mut self.stage, Stage::Ended) {
            Stage::Cache(read, since) => {
                if !read.is_finished() {
                    if now.saturating_duration_since(since) < Duration::from_millis(CACHE_READ_MS.into()) {
                        return self.wait(Stage::Cache(read, since));
                    }
                    if let Some(turn) = &self.turn {
                        turn.leave();
                    }
                    self.left_behind = Some(read);
                    let log = format!("the read of {} did not end within {CACHE_READ_MS} ms: left behind", self.name());
                    self.missed(format!("read did not end within {CACHE_READ_MS} ms"), &log);
                } else {
                    match read.join() {
                        Ok(Lookup::Hit(bytes)) => {
                            self.source = Some(Source::Cache);
                            return Some(Ok(bytes));
                        }
                        Ok(Lookup::Miss) => {}
                        Ok(Lookup::Refused(why)) => {
                            let log = format!("refused {why}");
                            self.missed(why, &log);
                        }
                        Err(_) => {
                            let log = format!("the read of {} panicked", self.name());
                            self.missed("read panicked".into(), &log);
                        }
                    }
                }
                match self.ask(online) {
                    Ok(()) => None,
                    Err(failure) => Some(Err(failure)),
                }
            }
            Stage::Info(pending) => match pending.poll(online) {
                Status::Pending => self.wait(Stage::Info(pending)),
                Status::Ready(Err(error)) => Some(Err(error.into())),
                Status::Ready(Ok(info)) => match self.checked(info) {
                    Err(failure) => Some(Err(failure)),
                    Ok(max_answer) => {
                        // PORT(choice): the bytes come from the port's own path /v1/locker/content/<id> of its
                        // service. The console's fetch worker 0x828AB198 read them from the address EA's Locker
                        // answered (GURL).
                        let request = BytesRequest {
                            method: BytesMethod::Get,
                            path: BytesPath::locker_content(self.content),
                            body: None,
                            max_answer,
                            idle_ms: BYTES_IDLE_MS,
                        };
                        self.wait(Stage::Bytes(info, online::send_bytes(online, request), now))
                    }
                },
            },
            Stage::Bytes(info, pending, since) => match pending.poll(online) {
                Status::Pending if past_deadline(since, now) => {
                    pending.cancel(online);
                    Some(Err(OnlineError::TimedOut.into()))
                }
                Status::Pending => self.wait(Stage::Bytes(info, pending, since)),
                Status::Ready(Err(error)) => Some(Err(error.into())),
                Status::Ready(Ok(bytes)) => {
                    let file = Self::file(&info, bytes);
                    if let Ok(bytes) = &file {
                        self.source = Some(Source::Service { refused: self.refused.take() });
                        self.keep(bytes);
                    }
                    Some(file)
                }
            },
            Stage::Ended => None,
        }
    }

    // PORT(choice): the write's end is said in the caller's log (`GhostCache::with_log`) from the write's thread, which
    // ends after the fetch has handed the ghost on: kept with what the bound left, or why not (a read-only folder, a
    // full disk, a download that does not load, a panic). The console ignored the write's result (0x82541650 sets
    // result 1, 0x8253E958 ignores it) and wrote no log.
    // PORT(choice): only a download that loads as the ride loads it is kept. The console wrote whatever the Locker
    // served: 0x8253F858 does not test `GhostManager_LoadGhostFile`'s result before 0x824B5960.
    fn keep(&mut self, bytes: &[u8]) {
        let Some(cached) = self.cached.clone() else { return };
        let (kind, content, bytes, name) = (self.kind, self.content, bytes.to_vec(), self.name());
        let turn = self.turn.clone();
        let write = std::thread::Builder::new().name("ghost-cache-write".into()).spawn(move || {
            let written = catch_unwind(AssertUnwindSafe(|| {
                (cached.accept)(&bytes).map_err(|why| format!("not kept: {why}"))?;
                if let Some(turn) = &turn {
                    turn.settle();
                }
                cached.cache.write(kind, content, &bytes)
            }))
            .unwrap_or_else(|_| Err(WRITE_PANICKED.into()));
            let line = match &written {
                Ok(p) => {
                    format!("ghost cache: {name} written; cache files {}, deleted by the bound {}", p.kept, p.removed)
                }
                Err(why) => format!("ghost cache: {name} not written: {}", ssx_core::text::message(why)),
            };
            cached.cache.say(if written.is_ok() { Line::Info(&line) } else { Line::Warning(&line) });
            written
        });
        let write = write.map_err(|e| {
            let why = format!("the cache's write did not start: {e}");
            if let Some(cached) = &self.cached {
                cached.cache.say(Line::Warning(&format!("ghost cache: {} not written: {why}", self.name())));
            }
            why
        });
        self.writing = Some(write);
    }

    // PORT(choice): the answers of the port's service are checked before the ghost is loaded: the content info names
    // the content and category asked for and a confirmed file (size above 0), the bytes are that many and a ghost file
    // (`ssx_ridernet_proto::ghost::check_file`); anything else is the fetch's failure. The console loaded what EA's
    // Locker and storage answered (0x828AB758, 0x828AB198, `GhostManager_LoadGhostFile` 0x824B7480).
    fn checked(&self, info: ContentInfo) -> Result<usize, Failure> {
        if info.content != self.content || info.category != self.category {
            return Err(Failure::answer("the content info of another content than asked"));
        }
        match usize::try_from(info.size) {
            Ok(size) if size > 0 => Ok(size),
            _ => Err(Failure::answer("the content has no confirmed file")),
        }
    }

    fn file(info: &ContentInfo, bytes: Vec<u8>) -> Result<Vec<u8>, Failure> {
        if usize::try_from(info.size).ok() != Some(bytes.len()) {
            return Err(Failure::answer(format!("{} bytes of a file of {}", bytes.len(), info.size)));
        }
        check_file(&bytes).map_err(Failure::answer)?;
        Ok(bytes)
    }

    fn wait(&mut self, stage: Stage) -> Option<Result<Vec<u8>, Failure>> {
        self.stage = stage;
        None
    }

    pub fn cancel(mut self, online: &mut dyn Online) {
        match std::mem::replace(&mut self.stage, Stage::Ended) {
            Stage::Cache(..) | Stage::Ended => {}
            Stage::Info(pending) => pending.cancel(online),
            Stage::Bytes(_, pending, _) => pending.cancel(online),
        }
    }
}

const WRITE_PANICKED: &str = "the cache's write panicked";

impl Drop for GhostFetch {
    fn drop(&mut self) {
        if let Some(turn) = &self.turn {
            turn.leave();
        }
    }
}
