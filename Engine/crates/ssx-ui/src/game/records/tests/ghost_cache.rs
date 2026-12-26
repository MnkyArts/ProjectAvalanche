use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ssx_ridernet_proto::ghost::{IMAGE_BYTES, LOAD_BUFFER_BYTES};
use ssx_ridernet_proto::locker::{ContentId, ContentInfo, GetContentInfo, GhostCategory};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{BytesMethod, BytesPath, Endpoint};

use super::super::Failure;
use super::super::ghost_cache::{FOLDER, GhostCache, Lookup, MAX_FILES, Pruned, parse_name};
use super::super::ghost_fetch::{Cached, GhostFetch, Source, cache_name};

mod faults;

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ssx-ui-ghostcache-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("made");
        Self(dir)
    }

    fn cache(&self) -> GhostCache {
        GhostCache::in_app_dir(&self.0).expect("an absolute path")
    }

    fn cached(&self) -> Cached {
        Cached { cache: self.cache(), accept: loads }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn id(value: i32) -> ContentId {
    ContentId::new(value).expect("an id")
}

fn ghost_file(tag: u8) -> Vec<u8> {
    let mut file = u32::try_from(IMAGE_BYTES).expect("fits").to_be_bytes().to_vec();
    file.extend_from_slice(b"GCMP");
    file.extend_from_slice(&[0x78, 0xDA, 1, 2, 3, 4, tag]);
    file
}

fn any(_: &[u8]) -> Result<(), String> {
    Ok(())
}

fn loads(bytes: &[u8]) -> Result<(), String> {
    if bytes.last() == Some(&0xEE) { Err("does not load".into()) } else { Ok(()) }
}

fn serve(online: &mut Scripted, content: i32, file: &[u8]) {
    let size = u32::try_from(file.len()).expect("fits");
    let info = ContentInfo { content: id(content), category: GhostCategory::Explore, size };
    online.answer::<GetContentInfo>(&info, 0).expect("scripted");
    online.reply_bytes(BytesMethod::Get, &BytesPath::locker_content(id(content)), file.to_vec(), 0);
}

fn start(s: &Scratch, online: &mut Scripted, content: i32) -> GhostFetch {
    GhostFetch::start_cached(online, s.cached(), 1, id(content)).expect("a Locker type").expect("started")
}

fn end(fetch: &mut GhostFetch, online: &mut Scripted) -> Result<Vec<u8>, Failure> {
    for _ in 0..5000 {
        if let Some(end) = fetch.update(online) {
            return end;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("the fetch did not end");
}

fn files_below(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("listed").flatten() {
            let kind = entry.file_type().expect("a type");
            if kind.is_dir() {
                dirs.push(entry.path());
            } else {
                let rel = entry.path().strip_prefix(root).expect("below").to_string_lossy().replace('\\', "/");
                out.push(rel);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn a_hit_sends_no_request() {
    let s = Scratch::new("hit");
    let file = ghost_file(1);
    assert_eq!(s.cache().write(1, id(9), &file), Ok(Pruned { removed: 0, kept: 1 }));
    let mut online = Scripted::new();
    let mut fetch = start(&s, &mut online, 9);
    assert_eq!(end(&mut fetch, &mut online), Ok(file));
    assert_eq!(fetch.source(), Some(&Source::Cache));
    assert!(online.sent().is_empty() && online.sent_bytes().is_empty(), "nothing asked of the service");
    assert!(fetch.settle_cache().is_none(), "a hit writes nothing");
    let mut online = Scripted::new();
    start(&s, &mut online, 9).cancel(&mut online);
    assert!(online.sent().is_empty());
}

#[test]
fn a_miss_fetches_then_writes_then_hits() {
    let s = Scratch::new("miss");
    let file = ghost_file(2);
    let mut online = Scripted::new();
    serve(&mut online, 9, &file);
    let mut fetch = start(&s, &mut online, 9);
    assert_eq!(end(&mut fetch, &mut online), Ok(file.clone()));
    assert_eq!(fetch.source(), Some(&Source::Service { refused: None }));
    assert_eq!((online.sent().len(), online.sent_bytes().len()), (1, 1));
    assert_eq!(fetch.settle_cache(), Some(Ok(Pruned { removed: 0, kept: 1 })));
    let path = s.0.join(FOLDER).join("ghostcache_locker_1_9.bin");
    assert_eq!(std::fs::read(&path).expect("written"), file);
    assert_eq!(s.cache().path(1, id(9)), Some(path));
    let mut online = Scripted::new();
    let mut again = start(&s, &mut online, 9);
    assert_eq!(end(&mut again, &mut online), Ok(file));
    assert!(online.sent().is_empty() && online.sent_bytes().is_empty());
    assert_eq!(s.cache().read(2, id(9), any), Lookup::Miss);
}

#[test]
fn a_bad_file_is_a_miss_and_is_replaced() {
    let good = ghost_file(3);
    let mut too_long = ghost_file(3);
    too_long.resize(LOAD_BUFFER_BYTES + 1, 0);
    for (n, bad) in [b"not a ghost".to_vec(), too_long, ghost_file(0xEE)].into_iter().enumerate() {
        let s = Scratch::new(&format!("bad{n}"));
        let path = s.cache().path(1, id(9)).expect("a Locker type");
        std::fs::create_dir_all(s.cache().dir()).expect("made");
        std::fs::write(&path, &bad).expect("written");
        let mut online = Scripted::new();
        serve(&mut online, 9, &good);
        let mut fetch = start(&s, &mut online, 9);
        assert_eq!(end(&mut fetch, &mut online), Ok(good.clone()), "file {n}");
        let Some(Source::Service { refused: Some(why) }) = fetch.source() else { panic!("{:?}", fetch.source()) };
        assert!(why.starts_with("ghostcache_locker_1_9.bin: ") && why.ends_with("; deleted"), "{why}");
        assert_eq!(online.sent().len(), 1, "the service asked");
        assert_eq!(fetch.settle_cache(), Some(Ok(Pruned { removed: 0, kept: 1 })));
        assert_eq!(std::fs::read(&path).expect("replaced"), good, "file {n}");
    }
}

#[test]
fn a_file_as_large_as_the_loaders_buffer_is_taken_and_one_byte_more_is_not() {
    let mut largest = ghost_file(5);
    largest.resize(LOAD_BUFFER_BYTES, 5);
    let s = Scratch::new("largest");
    let mut online = Scripted::new();
    serve(&mut online, 11, &largest);
    let mut fetch = start(&s, &mut online, 11);
    assert_eq!(end(&mut fetch, &mut online), Ok(largest.clone()));
    assert_eq!(fetch.settle_cache(), Some(Ok(Pruned { removed: 0, kept: 1 })));
    assert_eq!(s.cache().read(1, id(11), loads), Lookup::Hit(largest.clone()), "the cache file is a hit");
    let s = Scratch::new("oversize");
    let mut online = Scripted::new();
    let size = u32::try_from(LOAD_BUFFER_BYTES + 1).expect("fits");
    let info = ContentInfo { content: id(12), category: GhostCategory::Explore, size };
    assert!(online.answer::<GetContentInfo>(&info, 0).is_err(), "the service writes no such answer");
    online.answer_bytes(GetContentInfo::PATH, serde_json::to_vec(&info).expect("written"), 0);
    let mut fetch = start(&s, &mut online, 12);
    assert!(matches!(end(&mut fetch, &mut online), Err(Failure::Online(_))), "an answer outside the protocol");
    assert!(online.sent_bytes().is_empty(), "no bytes asked");
    let path = s.cache().path(1, id(13)).expect("a Locker type");
    let mut over = largest;
    over.push(5);
    std::fs::create_dir_all(s.cache().dir()).expect("made");
    std::fs::write(&path, &over).expect("written");
    assert!(matches!(s.cache().read(1, id(13), loads), Lookup::Refused(_)));
}

#[test]
fn a_download_that_does_not_load_is_not_kept() {
    let s = Scratch::new("notkept");
    let bytes = ghost_file(0xEE);
    let mut online = Scripted::new();
    serve(&mut online, 9, &bytes);
    let mut fetch = start(&s, &mut online, 9);
    assert_eq!(end(&mut fetch, &mut online), Ok(bytes));
    assert_eq!(fetch.settle_cache(), Some(Err("not kept: does not load".into())));
    assert_eq!(files_below(&s.0), Vec::<String>::new());
}

#[test]
fn the_folder_keeps_the_most_recently_used_files_up_to_the_bound() {
    assert_eq!(MAX_FILES * LOAD_BUFFER_BYTES, 74_240_000, "the bytes in all at most");
    let s = Scratch::new("bound");
    let cache = s.cache();
    let dir = cache.dir().to_path_buf();
    std::fs::create_dir_all(&dir).expect("made");
    let old = SystemTime::now() - Duration::from_secs(1_000_000);
    let aged = |path: &Path, secs: u64| {
        assert!(ssx_files::set_modified_plain(path, old + Duration::from_secs(secs)).expect("set"));
    };
    for n in 1..=MAX_FILES as i32 {
        let path = cache.path(1, id(n)).expect("a Locker type");
        std::fs::write(&path, ghost_file(1)).expect("written");
        aged(&path, 10 + u64::from(n.unsigned_abs()) * 10);
    }
    let partial = dir.join("ghostcache_locker_2_5.bin.partial");
    std::fs::write(&partial, b"half").expect("written");
    aged(&partial, 1);
    std::fs::write(dir.join("notes.txt"), b"mine").expect("written");
    aged(&dir.join("notes.txt"), 0);
    std::fs::create_dir(dir.join("ghostcache_locker_3_7.bin")).expect("made");
    assert!(matches!(cache.read(1, id(1), any), Lookup::Hit(_)));
    assert_eq!(cache.write(1, id(1000), &ghost_file(3)), Ok(Pruned { removed: 2, kept: MAX_FILES }));
    assert!(!partial.exists() && !cache.path(1, id(2)).expect("a type").exists());
    for n in [1, 3, MAX_FILES as i32, 1000] {
        assert!(cache.path(1, id(n)).expect("a type").exists(), "file {n} kept");
    }
    assert!(dir.join("notes.txt").is_file() && dir.join("ghostcache_locker_3_7.bin").is_dir());
    let ours = files_below(&dir).iter().filter(|n| parse_name(n).is_some()).count();
    assert_eq!(ours, MAX_FILES);
    let newest = cache.path(1, id(2000)).expect("a type");
    std::fs::write(&newest, ghost_file(4)).expect("written");
    aged(&newest, 0);
    assert_eq!(cache.prune(Some("ghostcache_locker_1_2000.bin")), Pruned { removed: 1, kept: MAX_FILES });
    assert!(newest.exists() && !cache.path(1, id(3)).expect("a type").exists());
}

#[test]
fn a_hostile_id_names_a_file_only_through_cache_name() {
    let s = Scratch::new("ids");
    let cache = s.cache();
    let top = id(i32::MAX);
    assert_eq!(cache_name(1, top), "ghostcache_locker_1_2147483647.bin");
    assert_eq!(cache.path(3, top), Some(cache.dir().join("ghostcache_locker_3_2147483647.bin")));
    for kind in [i32::MIN, -1, 0, 4, 5, i32::MAX] {
        assert_eq!(cache.path(kind, top), None);
        assert_eq!(cache.read(kind, top, any), Lookup::Miss);
        assert!(cache.write(kind, top, &ghost_file(1)).is_err());
        assert!(GhostFetch::start_cached(&mut Scripted::new(), s.cached(), kind, top).is_none());
    }
    assert!([0, -1, i32::MIN].iter().all(|&v| ContentId::new(v).is_none()));
    let file = ghost_file(5);
    let mut online = Scripted::new();
    serve(&mut online, i32::MAX, &file);
    let mut fetch = start(&s, &mut online, i32::MAX);
    assert_eq!(end(&mut fetch, &mut online), Ok(file));
    assert_eq!(fetch.settle_cache(), Some(Ok(Pruned { removed: 0, kept: 1 })));
    assert_eq!(files_below(&s.0), ["Cache/Ghosts/ghostcache_locker_1_2147483647.bin"]);
    for name in [
        "ghostcache_locker_1_-5.bin",
        "ghostcache_locker_1_05.bin",
        "ghostcache_locker_1_+5.bin",
        "ghostcache_locker_1_0.bin",
        "ghostcache_locker_4_5.bin",
        "ghostcache_locker_01_5.bin",
        "ghostcache_locker_1_2147483648.bin",
        "ghostcache_locker_1_5.bin.partial",
        "ghostcache_locker_1_5_6.bin",
        "ghostcache_locker__5.bin",
        "../ghostcache_locker_1_5.bin",
        "ghostcache_locker_1_5.BIN",
    ] {
        assert_eq!(parse_name(name), None, "{name}");
    }
    assert_eq!(parse_name("ghostcache_locker_2_2147483647.bin"), Some((2, top)));
    assert_eq!(GhostCache::in_app_dir(Path::new("relative/app")), None);
    assert_eq!(GhostCache::in_app_dir(Path::new("")), None);
}

#[test]
fn an_interrupted_write_leaves_no_file_read_as_a_hit() {
    let s = Scratch::new("cut");
    let cache = s.cache();
    let file = ghost_file(6);
    let path = cache.path(1, id(9)).expect("a Locker type");
    let partial = cache.dir().join("ghostcache_locker_1_9.bin.partial");
    std::fs::create_dir_all(cache.dir()).expect("made");
    std::fs::write(&partial, &file[..file.len() / 2]).expect("written");
    assert_eq!(cache.read(1, id(9), any), Lookup::Miss);
    std::fs::write(&path, &file[..file.len() / 2]).expect("written");
    assert!(matches!(cache.read(1, id(9), any), Lookup::Refused(why) if why.ends_with("; deleted")));
    assert!(!path.exists());
    let mut online = Scripted::new();
    serve(&mut online, 9, &file);
    let mut fetch = start(&s, &mut online, 9);
    assert_eq!(end(&mut fetch, &mut online), Ok(file.clone()));
    assert_eq!(fetch.settle_cache(), Some(Ok(Pruned { removed: 0, kept: 1 })));
    assert_eq!(std::fs::read(&path).expect("written"), file);
    assert!(!partial.exists());
}

#[cfg(unix)]
#[test]
fn a_link_in_a_files_place_is_not_read_through() {
    let s = Scratch::new("link");
    let cache = s.cache();
    let outside = s.0.join("outside.bin");
    std::fs::write(&outside, ghost_file(7)).expect("written");
    let path = cache.path(1, id(9)).expect("a Locker type");
    std::fs::create_dir_all(cache.dir()).expect("made");
    std::os::unix::fs::symlink(&outside, &path).expect("linked");
    assert_eq!(cache.read(1, id(9), any), Lookup::Miss);
    let file = ghost_file(8);
    let mut online = Scripted::new();
    serve(&mut online, 9, &file);
    let mut fetch = start(&s, &mut online, 9);
    assert_eq!(end(&mut fetch, &mut online), Ok(file.clone()));
    assert_eq!(fetch.settle_cache(), Some(Ok(Pruned { removed: 0, kept: 1 })));
    assert!(std::fs::symlink_metadata(&path).expect("there").file_type().is_file());
    assert_eq!((std::fs::read(&path).expect("read"), std::fs::read(&outside).expect("read")), (file, ghost_file(7)));
}
