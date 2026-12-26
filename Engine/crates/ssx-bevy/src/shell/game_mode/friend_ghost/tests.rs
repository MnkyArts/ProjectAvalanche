use ssx_formats::ghost::{GhostFile, POSE_BLOCK_SIZE, RECORDER_BUILD, RECORDER_INTERVAL, RECORDER_STREAMS, UserHeader};
use ssx_physics::session::bots::{BotRace, BotRequest, GHOST_TYPE_DISC, friend_ghost_request, own_ghost_request};
use ssx_ridernet_proto::locker::{ContentId, ContentInfo, GetContentInfo, GhostCategory};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{BytesMethod, BytesPath, Endpoint, OnlineError};
use ssx_ui::game::records::ghost_cache::GhostCache;

use super::FriendFetch;

const DROP: u32 = 0xAE9C_36C8;
const GHOST: i32 = 41;

fn ghost_file(samples: u32, score: u32) -> Vec<u8> {
    let header = UserHeader { gamertag: "anna".into(), gear_flags: 1, score, build: RECORDER_BUILD };
    let mut file = GhostFile::empty(header, &RECORDER_STREAMS).expect("the recorder's layout");
    for k in 0..samples {
        let t = k as f32 * RECORDER_INTERVAL;
        let p = [k as f32, -(k as f32), 2.0];
        let posi: Vec<u8> = p.iter().flat_map(|v| v.to_be_bytes()).collect();
        let mut pose = [0u8; POSE_BLOCK_SIZE];
        pose[12..16].copy_from_slice(&1.0f32.to_be_bytes());
        pose[0x10..0x1C].copy_from_slice(&posi);
        let scor = (k as f32 * 10.0).to_be_bytes();
        for (stream, element) in file.streams.iter_mut().zip([&posi[..], &pose[..], &scor[..]]) {
            assert!(stream.push(t, element), "a sample fits");
        }
    }
    ssx_formats::ghost::compress(&file.write().expect("written")).expect("deflated")
}

fn info(size: usize) -> ContentInfo {
    let size = u32::try_from(size).expect("fits");
    ContentInfo { content: ContentId::new(GHOST).expect("an id"), category: GhostCategory::Explore, size }
}

fn end(fetch: &mut FriendFetch, online: &mut Scripted) -> Result<ssx_assets::ghosts::GhostReplay, String> {
    (0..100).find_map(|_| fetch.poll(online)).expect("the fetch ended")
}

fn medal_race() -> BotRace {
    let request = BotRequest { ghost_id: 7, ghost_type: GHOST_TYPE_DISC, start_slot: 1, ..own_ghost_request(0) };
    let file = ssx_formats::ghost::read_any(&ghost_file(3, 0)).expect("read");
    let replay = ssx_assets::ghosts::GhostReplay::from_file(7, &file).expect("a replay");
    BotRace {
        bots: vec![ssx_physics::session::bots::Bot::new(request, None, replay, None, None)],
        ..BotRace::default()
    }
}

#[test]
fn a_picked_friends_ghost_is_fetched_and_races_first() {
    let file = ghost_file(12, 61_000);
    let mut online = Scripted::new();
    online.answer::<GetContentInfo>(&info(file.len()), 1).expect("scripted");
    let content = ContentId::new(GHOST).expect("an id");
    online.reply_bytes(BytesMethod::Get, &BytesPath::locker_content(content), file, 1);
    let mut fetch = FriendFetch::start(&mut online, None, DROP, GHOST).expect("sent");
    assert_eq!((fetch.drop, fetch.id), (DROP, GHOST));
    assert!(fetch.poll(&mut online).is_none(), "the launch waits while the fetch runs");
    let replay = end(&mut fetch, &mut online).expect("a ghost");
    assert_eq!((replay.id, replay.header.score, replay.posi.times.len()), (41, 61_000, 12));
    let mut race = medal_race();
    race.add_friend_ghost(friend_ghost_request(GHOST, "anna".into()), replay)
        .expect("a race without idles takes its racers");
    let ids: Vec<(u32, i32)> = race.requests().iter().map(|r| (r.ghost_type, r.ghost_id)).collect();
    assert_eq!(ids, [(1, GHOST), (5, 7)]);
    assert_eq!(race.bots[0].replay.header.score, 61_000);
}

#[test]
fn a_failed_fetch_launches_without_the_ghost() {
    let mut online = Scripted::new();
    online.fail(GetContentInfo::PATH, OnlineError::TimedOut, 0);
    let mut fetch = FriendFetch::start(&mut online, None, DROP, GHOST).expect("sent");
    assert!(end(&mut fetch, &mut online).is_err());
    let mut bad = ghost_file(4, 1);
    let at = bad.len() - 8;
    bad[at..].fill(0);
    let mut online = Scripted::new();
    online.answer::<GetContentInfo>(&info(bad.len()), 0).expect("scripted");
    let content = ContentId::new(GHOST).expect("an id");
    online.reply_bytes(BytesMethod::Get, &BytesPath::locker_content(content), bad, 0);
    let mut fetch = FriendFetch::start(&mut online, None, DROP, GHOST).expect("sent");
    assert!(end(&mut fetch, &mut online).is_err(), "a damaged ghost is not drawn");
    assert!(FriendFetch::start(&mut online, None, DROP, 0).is_err(), "no Locker content id");
    let mut race = medal_race();
    race.request_own_ghost(friend_ghost_request(GHOST, "anna".into()));
    assert_eq!(race.requests().len(), 2);
    assert_eq!(race.bots.len(), 1, "no racer for the missed request");
    assert_eq!(race.friend_ghost(), Some(GHOST));
    assert_eq!(race.own_ghost_slot(), None);
}

/// (the PORT(choice) at `replay`), so the request stands without a racer.
#[test]
fn a_friends_ghost_with_a_non_finite_time_or_position_is_refused() {
    let upload = |times: &[f32], positions: &[[f32; 3]]| {
        let header = UserHeader { gamertag: "anna".into(), gear_flags: 1, score: 1, build: RECORDER_BUILD };
        let mut file = GhostFile::empty(header, &RECORDER_STREAMS).expect("the recorder's layout");
        for (k, (&t, p)) in times.iter().zip(positions).enumerate() {
            let posi: Vec<u8> = p.iter().flat_map(|v| v.to_be_bytes()).collect();
            assert!(file.streams[0].push(t, &posi));
            assert!(file.streams[1].push(t, &[0; POSE_BLOCK_SIZE]));
            assert!(file.streams[2].push(t, &(k as f32).to_be_bytes()));
        }
        ssx_formats::ghost::compress(&file.write().expect("written")).expect("deflated")
    };
    let fetched = |file: Vec<u8>| {
        let mut online = Scripted::new();
        online.answer::<GetContentInfo>(&info(file.len()), 0).expect("scripted");
        let content = ContentId::new(GHOST).expect("an id");
        online.reply_bytes(BytesMethod::Get, &BytesPath::locker_content(content), file, 0);
        let mut fetch = FriendFetch::start(&mut online, None, DROP, GHOST).expect("sent");
        end(&mut fetch, &mut online)
    };
    let p = [[0.0, 100.0, 0.0], [1.0, 99.0, 0.0], [2.0, 98.0, 0.0]];
    assert!(fetched(upload(&[0.0, 0.5, 1.0], &p)).is_ok());
    for times in [[0.0, 0.5, f32::NAN], [f32::NAN, 0.5, 1.0], [0.0, f32::INFINITY, 1.0]] {
        let e = fetched(upload(&times, &p)).expect_err("refused");
        assert!(e.contains("a sample time is"), "{e}");
    }
    for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        let e = fetched(upload(&[0.0, 0.5, 1.0], &[p[0], [1.0, bad, 0.0], p[2]])).expect_err("refused");
        assert!(e.contains("a sample position is"), "{e}");
    }
}

#[test]
fn a_trickling_fetch_holds_the_launch_no_longer_than_the_limit_in_all() {
    use ssx_ui::game::records::upload::BYTES_DEADLINE_MS;
    use std::time::{Duration, Instant};
    let mut online = Scripted::new();
    online.answer::<GetContentInfo>(&info(ghost_file(12, 1).len()), 0).expect("scripted");
    let mut fetch = FriendFetch::start(&mut online, None, DROP, GHOST).expect("sent");
    let t0 = Instant::now();
    assert!(fetch.poll_at(&mut online, t0).is_none(), "the bytes asked for");
    let limit = Duration::from_millis(BYTES_DEADLINE_MS.into());
    for s in [1, 29, 59, 119] {
        assert!(fetch.poll_at(&mut online, t0 + Duration::from_secs(s)).is_none(), "the launch waits at {s} s");
    }
    assert!(fetch.poll_at(&mut online, t0 + limit - Duration::from_millis(1)).is_none());
    let e = fetch.poll_at(&mut online, t0 + limit).expect("ended").expect_err("no ghost");
    assert!(e.contains("its fetch failed: no answer within the timeout"), "{e}");
    assert_eq!(online.in_flight(), 0, "the transfer dropped");
}

struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ssx-bevy-friendghost-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("made");
        Self(dir)
    }

    fn cache(&self) -> GhostCache {
        GhostCache::in_app_dir(&self.0).expect("an absolute path")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn serve(online: &mut Scripted, file: &[u8]) {
    online.answer::<GetContentInfo>(&info(file.len()), 0).expect("scripted");
    let content = ContentId::new(GHOST).expect("an id");
    online.reply_bytes(BytesMethod::Get, &BytesPath::locker_content(content), file.to_vec(), 0);
}

fn end_cached(fetch: &mut FriendFetch, online: &mut Scripted) -> Result<ssx_assets::ghosts::GhostReplay, String> {
    for _ in 0..5000 {
        if let Some(end) = fetch.poll(online) {
            return end;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("the fetch did not end");
}

#[test]
fn a_kept_friends_ghost_is_raced_from_the_cache_without_a_request() {
    let s = Scratch::new("kept");
    let file = ghost_file(12, 61_000);
    let mut online = Scripted::new();
    serve(&mut online, &file);
    let mut fetch = FriendFetch::start(&mut online, Some(s.cache()), DROP, GHOST).expect("started");
    let first = end_cached(&mut fetch, &mut online).expect("a ghost");
    assert_eq!(fetch.source(), "downloaded");
    assert!(matches!(fetch.settle_cache(), Some(Ok(_))), "kept");
    let path = s.cache().path(1, ContentId::new(GHOST).expect("an id")).expect("type 1");
    assert_eq!(std::fs::read(&path).expect("kept"), file);
    let mut online = Scripted::new();
    let mut again = FriendFetch::start(&mut online, Some(s.cache()), DROP, GHOST).expect("started");
    let second = end_cached(&mut again, &mut online).expect("a ghost");
    assert_eq!(again.source(), "from the ghost cache");
    assert!(online.sent().is_empty() && online.sent_bytes().is_empty(), "nothing asked");
    assert_eq!((second.id, second.header.score, second.posi), (first.id, first.header.score, first.posi));
}

#[test]
fn a_cache_file_that_does_not_load_is_fetched_again_and_replaced() {
    let s = Scratch::new("damaged");
    let path = s.cache().path(1, ContentId::new(GHOST).expect("an id")).expect("type 1");
    let mut bad = ghost_file(4, 1);
    let at = bad.len() - 8;
    bad[at..].fill(0);
    std::fs::create_dir_all(s.cache().dir()).expect("made");
    std::fs::write(&path, &bad).expect("written");
    let good = ghost_file(12, 61_000);
    let mut online = Scripted::new();
    serve(&mut online, &good);
    let mut fetch = FriendFetch::start(&mut online, Some(s.cache()), DROP, GHOST).expect("started");
    assert_eq!(end_cached(&mut fetch, &mut online).expect("a ghost").header.score, 61_000);
    let source = fetch.source();
    assert!(source.starts_with("downloaded (the ghost cache's ghostcache_locker_1_41.bin: "), "{source}");
    assert_eq!(online.sent().len(), 1, "the service asked");
    assert!(matches!(fetch.settle_cache(), Some(Ok(_))), "kept");
    assert_eq!(std::fs::read(&path).expect("replaced"), good);
}

fn hostile_file(trajectory: [f32; 3], time: f32) -> Vec<u8> {
    use ssx_formats::ghost::PoseBlock;
    let header = UserHeader { gamertag: "anna".into(), gear_flags: 1, score: 61_000, build: RECORDER_BUILD };
    let mut file = GhostFile::empty(header, &RECORDER_STREAMS).expect("the recorder's layout");
    for k in 0..12u8 {
        let p = [f32::from(k), -f32::from(k), 2.0];
        let mut b = PoseBlock::parse(&[0; POSE_BLOCK_SIZE]).expect("a block");
        (b.trajectory_rotation, b.trajectory_position, b.pose_weight) = ([0.0, 0.0, 0.0, 1.0], p, 1.0);
        let t = f32::from(k) * RECORDER_INTERVAL;
        if k == 6 {
            b.trajectory_position = trajectory;
        }
        let posi: Vec<u8> = p.iter().flat_map(|v| v.to_be_bytes()).collect();
        assert!(file.streams[0].push(t, &posi));
        assert!(file.streams[1].push(if k == 6 { time } else { t }, &b.to_bytes()));
        assert!(file.streams[2].push(t, &0.0f32.to_be_bytes()));
    }
    ssx_formats::ghost::compress(&file.write().expect("written")).expect("deflated")
}

#[test]
fn a_friends_ghost_with_a_hostile_trajectory_or_gmpy_time_is_refused() {
    let t6 = 6.0 * RECORDER_INTERVAL;
    let cases = [
        ([f32::NAN; 3], t6, "a pose block's trajectory is"),
        ([3e38, -3e38, 3e38], t6, "a pose block's trajectory is"),
        ([6.0, -6.0, 2.0], f32::INFINITY, "a sample time is inf (\"GMPY\" sample 6)"),
    ];
    for (trajectory, time, why) in cases {
        let mut online = Scripted::new();
        serve(&mut online, &hostile_file(trajectory, time));
        let mut fetch = FriendFetch::start(&mut online, None, DROP, GHOST).expect("sent");
        let e = end(&mut fetch, &mut online).expect_err("refused");
        assert!(e.contains(why), "{e}");
        let mut race = medal_race();
        race.request_own_ghost(friend_ghost_request(GHOST, "anna".into()));
        assert_eq!(race.bots.len(), 1, "no racer for the refused ghost");
    }
    let mut online = Scripted::new();
    serve(&mut online, &hostile_file([6.0, -6.0, 2.0], t6));
    let mut fetch = FriendFetch::start(&mut online, None, DROP, GHOST).expect("sent");
    assert!(end(&mut fetch, &mut online).is_ok(), "the same file with finite values races");
}

#[test]
fn a_hostile_cache_file_is_fetched_again_and_replaced() {
    let s = Scratch::new("hostile");
    let path = s.cache().path(1, ContentId::new(GHOST).expect("an id")).expect("type 1");
    std::fs::create_dir_all(s.cache().dir()).expect("made");
    std::fs::write(&path, hostile_file([f32::NAN; 3], 6.0 * RECORDER_INTERVAL)).expect("written");
    let good = ghost_file(12, 61_000);
    let mut online = Scripted::new();
    serve(&mut online, &good);
    let mut fetch = FriendFetch::start(&mut online, Some(s.cache()), DROP, GHOST).expect("started");
    assert_eq!(end_cached(&mut fetch, &mut online).expect("a ghost").header.score, 61_000);
    let source = fetch.source();
    assert!(source.starts_with("downloaded (the ghost cache's ghostcache_locker_1_41.bin: "), "{source}");
    assert!(source.contains("a pose block's trajectory is"), "{source}");
    assert!(matches!(fetch.settle_cache(), Some(Ok(_))), "kept");
    assert_eq!(std::fs::read(&path).expect("replaced"), good);
}

#[test]
fn a_leaders_ghost_is_fetched_as_a_live_event_ghost() {
    use ssx_physics::session::bots::{GHOST_TYPE_LIVE_EVENT, GHOST_TYPE_SAVED};
    let file = ghost_file(9, 900);
    let mut online = Scripted::new();
    let live = ContentInfo { category: GhostCategory::LiveEvent, ..info(file.len()) };
    online.answer::<GetContentInfo>(&live, 1).expect("scripted");
    let content = ContentId::new(GHOST).expect("an id");
    online.reply_bytes(BytesMethod::Get, &BytesPath::locker_content(content), file.clone(), 1);
    let mut fetch = FriendFetch::start_kind(&mut online, None, GHOST_TYPE_LIVE_EVENT, DROP, GHOST).expect("sent");
    let replay = end(&mut fetch, &mut online).expect("a ghost");
    assert_eq!((replay.header.score, replay.posi.times.len()), (900, 9));
    let mut online = Scripted::new();
    online.answer::<GetContentInfo>(&info(file.len()), 0).expect("scripted");
    let mut fetch = FriendFetch::start_kind(&mut online, None, GHOST_TYPE_LIVE_EVENT, DROP, GHOST).expect("sent");
    assert!(end(&mut fetch, &mut online).is_err(), "another category's content");
    let refused = FriendFetch::start_kind(&mut online, None, GHOST_TYPE_SAVED, DROP, GHOST);
    assert!(refused.is_err(), "a saved ghost is no Locker ghost");
}
