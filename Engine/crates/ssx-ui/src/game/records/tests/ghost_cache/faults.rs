use std::io::Read;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use ssx_ridernet_proto::testkit::Scripted;

use super::super::super::ghost_cache::{GhostCache, Line, Lookup, Pruned, ReadTurn};
use super::super::super::ghost_fetch::{CACHE_READ_MS, Cached, GhostFetch, Source};
use super::super::super::upload::BYTES_IDLE_MS;
use super::{Scratch, any, end, ghost_file, id, loads, serve};

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn log(line: Line<'_>) {
    let line = match line {
        Line::Info(l) => format!("info: {l}"),
        Line::Warning(l) => format!("warning: {l}"),
    };
    LINES.lock().unwrap_or_else(PoisonError::into_inner).push(line);
}

fn said(name: &str) -> Vec<String> {
    let lines = LINES.lock().unwrap_or_else(PoisonError::into_inner);
    lines.iter().filter(|l| l.contains(name)).cloned().collect()
}

static LET_GO: (Mutex<Vec<u8>>, Condvar) = (Mutex::new(Vec::new()), Condvar::new());

static ENTERED: (Mutex<Vec<u8>>, Condvar) = (Mutex::new(Vec::new()), Condvar::new());

fn stalls(bytes: &[u8]) -> Result<(), String> {
    let Some(&tag @ 0xA0..=0xAF) = bytes.last() else { return Ok(()) };
    ENTERED.0.lock().unwrap_or_else(PoisonError::into_inner).push(tag);
    ENTERED.1.notify_all();
    let (gone, changed) = &LET_GO;
    let held = gone.lock().unwrap_or_else(PoisonError::into_inner);
    let (_held, waited) = changed
        .wait_timeout_while(held, Duration::from_secs(60), |gone| !gone.contains(&tag))
        .unwrap_or_else(PoisonError::into_inner);
    Err(if waited.timed_out() { "never let go".into() } else { "stalled, then did not load".into() })
}

fn entered(tag: u8) -> bool {
    let (began, changed) = &ENTERED;
    let held = began.lock().unwrap_or_else(PoisonError::into_inner);
    let (_held, waited) = changed
        .wait_timeout_while(held, Duration::from_secs(60), |began| !began.contains(&tag))
        .unwrap_or_else(PoisonError::into_inner);
    !waited.timed_out()
}

fn let_go(tag: u8) {
    LET_GO.0.lock().unwrap_or_else(PoisonError::into_inner).push(tag);
    LET_GO.1.notify_all();
}

fn panics(_: &[u8]) -> Result<(), String> {
    panic!("the load panicked")
}

#[test]
fn a_read_that_does_not_end_is_left_at_its_limit_and_the_service_asked() {
    assert_eq!((CACHE_READ_MS, BYTES_IDLE_MS), (30_000, 30_000), "the byte client's limit without a byte moving");
    let s = Scratch::new("stall");
    let cache = s.cache().with_log(log);
    let path = cache.path(1, id(7101)).expect("a Locker type");
    std::fs::create_dir_all(cache.dir()).expect("made");
    std::fs::write(&path, ghost_file(0xA1)).expect("written");
    let good = ghost_file(0x11);
    let mut online = Scripted::new();
    serve(&mut online, 7101, &good);
    let t0 = Instant::now();
    let cached = Cached { cache, accept: stalls };
    let mut fetch =
        GhostFetch::start_cached_at(&mut online, cached, 1, id(7101), t0).expect("a type").expect("started");
    assert!(entered(0xA1), "the read of the old file began");
    let limit = Duration::from_millis(CACHE_READ_MS.into());
    for at in [Duration::ZERO, Duration::from_secs(1), Duration::from_secs(29), limit - Duration::from_millis(1)] {
        assert!(fetch.update_at(&mut online, t0 + at).is_none(), "the launch waits at {at:?}");
    }
    assert!(online.sent().is_empty(), "nothing asked while the read may still end");
    let turn = fetch.read_turn().expect("a cached fetch");
    assert!(!turn.is_left());
    assert!(fetch.update_at(&mut online, t0 + limit).is_none());
    assert_eq!((online.sent().len(), turn.is_left()), (1, true), "getContentInfo sent, the read left");
    let mut held = ssx_files::open_plain(&path).expect("opened").expect("a plain file");
    assert_eq!(end(&mut fetch, &mut online), Ok(good.clone()));
    let refused = Some("read did not end within 30000 ms".to_owned());
    assert_eq!(fetch.source(), Some(&Source::Service { refused }));
    assert_eq!(fetch.settle_cache(), Some(Ok(Pruned { removed: 0, kept: 1 })));
    assert_eq!(std::fs::read(&path).expect("written"), good);
    let mut old = Vec::new();
    held.read_to_end(&mut old).expect("read through the old handle");
    assert_eq!(old, ghost_file(0xA1), "the handle keeps the file it opened");
    let_go(0xA1);
    let left = fetch.settle_left_read().expect("left behind").expect("no panic");
    let Lookup::Refused(why) = &left else { panic!("{left:?}") };
    assert!(why.ends_with("; not deleted: its fetch no longer waits for this read"), "{why}");
    assert_eq!(std::fs::read(&path).expect("kept"), good);
    assert_eq!(
        said("ghostcache_locker_1_7101.bin"),
        [
            "warning: ghost cache: the read of ghostcache_locker_1_7101.bin did not end within 30000 ms: left behind",
            "info: ghost cache: ghostcache_locker_1_7101.bin written; cache files 1, deleted by the bound 0",
        ]
    );
}

#[test]
fn a_fetch_that_goes_leaves_its_read_and_a_left_read_changes_nothing() {
    let s = Scratch::new("left");
    let cache = s.cache();
    std::fs::create_dir_all(cache.dir()).expect("made");
    std::fs::write(cache.path(1, id(7102)).expect("a type"), ghost_file(0xA2)).expect("written");
    let cached = Cached { cache: cache.clone(), accept: stalls };
    let mut online = Scripted::new();
    let fetch = GhostFetch::start_cached(&mut online, cached.clone(), 1, id(7102)).expect("a type").expect("started");
    let cancelled = fetch.read_turn().expect("a cached fetch");
    fetch.cancel(&mut online);
    let fetch = GhostFetch::start_cached(&mut online, cached, 1, id(7102)).expect("a type").expect("started");
    let dropped = fetch.read_turn().expect("a cached fetch");
    drop(fetch);
    assert_eq!((cancelled.is_left(), dropped.is_left()), (true, true));
    assert!(online.sent().is_empty());
    let_go(0xA2);
    let turn = ReadTurn::default();
    turn.leave();
    let bad = cache.path(1, id(7108)).expect("a type");
    std::fs::write(&bad, b"not a ghost").expect("written");
    let Lookup::Refused(why) = cache.read_in_turn(1, id(7108), any, &turn) else { panic!("refused") };
    assert!(why.ends_with("; not deleted: its fetch no longer waits for this read"), "{why}");
    assert!(bad.exists());
    let good = cache.path(1, id(7109)).expect("a type");
    std::fs::write(&good, ghost_file(9)).expect("written");
    let old = SystemTime::now() - Duration::from_secs(1_000_000);
    assert!(ssx_files::set_modified_plain(&good, old).expect("set"));
    assert_eq!(cache.read_in_turn(1, id(7109), any, &turn), Lookup::Hit(ghost_file(9)));
    assert_eq!(std::fs::metadata(&good).and_then(|m| m.modified()).expect("a time"), old, "not marked as used");
    assert!(matches!(cache.read(1, id(7108), any), Lookup::Refused(w) if w.ends_with("; deleted")));
    assert!(!bad.exists());
    assert_eq!(cache.read(1, id(7109), any), Lookup::Hit(ghost_file(9)));
    assert!(std::fs::metadata(&good).and_then(|m| m.modified()).expect("a time") > old, "marked as used");
}

#[test]
fn the_writes_end_is_said_in_the_callers_log() {
    let s = Scratch::new("said");
    let cases: [(i32, u8, super::super::super::ghost_cache::Accept, Result<Pruned, String>); 3] = [
        (7104, 0x14, loads, Ok(Pruned { removed: 0, kept: 1 })),
        (7105, 0xEE, loads, Err("not kept: does not load".into())),
        (7106, 0x16, panics, Err("the cache's write panicked".into())),
    ];
    for (content, tag, accept, write) in cases {
        let file = ghost_file(tag);
        let mut online = Scripted::new();
        serve(&mut online, content, &file);
        let cached = Cached { cache: s.cache().with_log(log), accept };
        let mut fetch = GhostFetch::start_cached(&mut online, cached, 1, id(content)).expect("a type").expect("began");
        assert_eq!(end(&mut fetch, &mut online), Ok(file), "{content}");
        assert_eq!(fetch.settle_cache(), Some(write), "{content}");
    }
    assert_eq!(
        said("ghostcache_locker_1_7104.bin"),
        ["info: ghost cache: ghostcache_locker_1_7104.bin written; cache files 1, deleted by the bound 0"]
    );
    assert_eq!(
        said("ghostcache_locker_1_7105.bin"),
        ["warning: ghost cache: ghostcache_locker_1_7105.bin not written: not kept: does not load"]
    );
    assert_eq!(
        said("ghostcache_locker_1_7106.bin"),
        ["warning: ghost cache: ghostcache_locker_1_7106.bin not written: the cache's write panicked"]
    );
    let mut online = Scripted::new();
    serve(&mut online, 7107, &ghost_file(0x17));
    let mut fetch = GhostFetch::start_cached(&mut online, s.cached(), 1, id(7107)).expect("a type").expect("began");
    assert_eq!(end(&mut fetch, &mut online), Ok(ghost_file(0x17)));
    assert_eq!(fetch.settle_cache(), Some(Ok(Pruned { removed: 0, kept: 2 })));
    assert!(said("ghostcache_locker_1_7107.bin").is_empty());
    assert_eq!(s.cache().with_log(log), s.cache(), "one folder, one cache");
    assert_ne!(s.cache(), GhostCache::in_app_dir(&s.0.join("other")).expect("absolute"));
}

#[cfg(unix)]
#[test]
fn a_read_only_folder_is_said_in_the_log() {
    use std::os::unix::fs::PermissionsExt;
    let s = Scratch::new("readonly");
    let cache = s.cache().with_log(log);
    let dir = cache.dir().to_path_buf();
    let path = cache.path(1, id(7103)).expect("a Locker type");
    std::fs::create_dir_all(&dir).expect("made");
    std::fs::write(&path, ghost_file(0xEE)).expect("written");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).expect("read-only");
    let writable = std::fs::write(dir.join("probe"), b"").is_ok();
    let _ = std::fs::remove_file(dir.join("probe"));
    let good = ghost_file(0x13);
    let mut online = Scripted::new();
    serve(&mut online, 7103, &good);
    let cached = Cached { cache: cache.clone(), accept: loads };
    let mut fetch = GhostFetch::start_cached(&mut online, cached, 1, id(7103)).expect("a type").expect("started");
    let fetched = end(&mut fetch, &mut online);
    let written = fetch.settle_cache();
    let again = cache.read(1, id(7103), loads);
    let left = std::fs::read(&path);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).expect("back");
    assert_eq!(fetched, Ok(good.clone()));
    let lines = said("ghostcache_locker_1_7103.bin");
    if writable {
        assert_eq!(written, Some(Ok(Pruned { removed: 0, kept: 1 })));
        assert_eq!(left.expect("kept"), good);
        assert_eq!(lines.len(), 2, "{lines:?}");
        return;
    }
    let denied = "Permission denied (os error 13)";
    let Some(Source::Service { refused: Some(why) }) = fetch.source() else { panic!("{:?}", fetch.source()) };
    assert_eq!(why, &format!("ghostcache_locker_1_7103.bin: does not load; not deleted: {denied}"));
    let Some(Err(failed)) = &written else { panic!("{written:?}") };
    assert!(failed.ends_with(&format!("ghostcache_locker_1_7103.bin.partial: {denied}")), "{failed}");
    assert_eq!(again, Lookup::Refused(why.clone()), "refused again, and said so again");
    assert_eq!(left.expect("left"), ghost_file(0xEE), "the refused file stays");
    assert_eq!(
        lines,
        [
            format!("warning: ghost cache: refused {why}"),
            format!("warning: ghost cache: ghostcache_locker_1_7103.bin not written: {failed}"),
        ]
    );
}
