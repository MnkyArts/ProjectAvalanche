use ssx_formats::ghost::{GhostFile, POSE_BLOCK_SIZE, RECORDER_BUILD, RECORDER_INTERVAL, RECORDER_STREAMS, UserHeader};

use super::*;
use crate::session::bots::{GENERIC_TINT, GHOST_TYPE_DISC, OWN_GHOST_CHARACTER};

fn replay(id: u32, samples: u32) -> ssx_assets::ghosts::GhostReplay {
    let header = UserHeader { gamertag: "lead".into(), gear_flags: 0, score: 1, build: RECORDER_BUILD };
    let mut file = GhostFile::empty(header, &RECORDER_STREAMS).expect("the recorder's layout");
    for k in 0..samples {
        let t = k as f32 * RECORDER_INTERVAL;
        let posi: Vec<u8> = [k as f32, 0.0, 1.0].iter().flat_map(|v| v.to_be_bytes()).collect();
        let mut pose = [0u8; POSE_BLOCK_SIZE];
        pose[12..16].copy_from_slice(&1.0f32.to_be_bytes());
        pose[0x10..0x1C].copy_from_slice(&posi);
        let scor = 0.0f32.to_be_bytes();
        for (stream, element) in file.streams.iter_mut().zip([&posi[..], &pose[..], &scor[..]]) {
            assert!(stream.push(t, element), "a sample fits");
        }
    }
    ssx_assets::ghosts::GhostReplay::from_file(id, &file).expect("a replay")
}

fn race() -> BotRace {
    let request = BotRequest { ghost_id: 7, ghost_type: GHOST_TYPE_DISC, start_slot: 1, ..own_ghost_request(0) };
    BotRace { bots: vec![Bot::new(request, None, replay(7, 3), None, None)], ..BotRace::default() }
}

#[test]
fn the_leaders_request_is_the_own_rows_with_type_2() {
    let r = leader_ghost_request(41, "lead".into());
    assert_eq!((r.ghost_type, r.ghost_id, r.start_slot), (2, 41, 0));
    assert_eq!(
        (r.character, r.tint, r.catchup, r.racer_type, r.racer_kind),
        (OWN_GHOST_CHARACTER, GENERIC_TINT, 0, 0, 0)
    );
    assert!(!r.collision);
    assert_eq!(r.name, RacerName::Player("lead".into()));
}

#[test]
fn the_leaders_racer_takes_its_reserved_place() {
    let mut race = race();
    race.reserve_leader_ghost();
    let ids = |r: &BotRace| r.requests().iter().map(|q| (q.ghost_type, q.ghost_id)).collect::<Vec<_>>();
    assert_eq!(ids(&race), [(5, 7), (2, -1)]);
    assert!(race.request_racer(1).is_none(), "the place has no racer yet");
    race.add_leader_ghost(leader_ghost_request(41, "lead".into()), replay(41, 4)).expect("a race without idles");
    assert_eq!(ids(&race), [(5, 7), (2, 41)]);
    assert_eq!(race.request_racer(1).map(|(i, b)| (i, b.replay.id)), Some((1, 41)));
    race.add_leader_ghost(leader_ghost_request(42, "next".into()), replay(42, 4)).expect("a race without idles");
    assert_eq!(ids(&race), [(5, 7), (2, 42)]);
    assert!(race.remove_leader_ghost());
    assert_eq!(race.requests().len(), 2, "the place stays");
    assert!(race.request_racer(1).is_none());
    assert!(!race.remove_leader_ghost());
}
