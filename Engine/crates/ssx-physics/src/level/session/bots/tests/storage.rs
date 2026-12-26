use super::super::storage::{BUFFERS, Full, GHOST_BUFFERS, GhostStorage, RECORDER_BUFFERS, enter_list};
use super::*;

fn disc(id: i32) -> BotRequest {
    BotRequest { ghost_id: id, ghost_type: GHOST_TYPE_DISC, start_slot: 1, ..own_ghost_request(0) }
}

fn ids(race: &BotRace) -> Vec<i32> {
    race.bots.iter().map(|b| b.request.ghost_id).collect()
}

fn stored_race(ids: &[i32]) -> BotRace {
    let mut race = BotRace { bots: ids.iter().map(|&id| medal_bot(id)).collect(), ..BotRace::default() };
    race.ghosts_module_reloaded();
    race
}

#[test]
fn the_request_list_passes_over_padding_type_zero_and_a_pair_listed() {
    let mut list = Vec::new();
    assert!(enter_list(&mut list, disc(11)));
    assert!(!enter_list(&mut list, disc(-1)), "id -1 (0x8247C25C)");
    assert!(!enter_list(&mut list, BotRequest { ghost_type: 0, ..disc(12) }), "type 0 (0x8247C268)");
    assert!(!enter_list(&mut list, disc(11)), "the pair {{5, 11}} is listed");
    assert!(enter_list(&mut list, BotRequest { ghost_type: GHOST_TYPE_FRIEND, ..disc(11) }), "another type");
    assert!(enter_list(&mut list, disc(22)));
    let keys: Vec<(u32, i32)> = list.iter().map(|r| (r.ghost_type, r.ghost_id)).collect();
    assert_eq!(keys, [(GHOST_TYPE_DISC, 11), (GHOST_TYPE_FRIEND, 11), (GHOST_TYPE_DISC, 22)]);
}

#[test]
fn four_buffers_hold_loaded_ghosts_and_a_fifth_is_dropped() {
    assert_eq!((BUFFERS, RECORDER_BUFFERS, GHOST_BUFFERS), (6, 2, 4), "GhostManager_Config +0xC, the recorder's two");
    let mut storage = GhostStorage::default();
    for id in 1..=4 {
        assert_eq!(storage.take(&disc(id), &own_replay(0, 0)), Ok(()));
    }
    assert_eq!(storage.take(&disc(5), &own_replay(0, 0)), Err(Full), "no free buffer (0x824B74C8)");
    assert_eq!(storage.len(), 4);
    assert_eq!(storage.find(&disc(3)).map(|r| r.header.score), Some(0));
    assert_eq!(storage.take(&disc(3), &own_replay(0, 9)), Ok(()), "shared");
    assert_eq!(storage.len(), 4);
    let mut own = GhostStorage::default();
    assert_eq!(own.take(&own_ghost_request(2), &own_replay(2, 7)), Ok(()));
    assert!(own.find(&own_ghost_request(2)).is_none(), "a type-4 request loads from its file each time");
    storage.release();
    assert!(storage.is_empty() && storage.find(&disc(3)).is_none());
}

#[test]
fn a_ghost_past_the_four_buffers_has_no_racer() {
    let mut race = stored_race(&[11, 22, 33, 44]);
    assert_eq!(race.storage.len(), 4);
    let e = race.add_own_ghost(own_ghost_request(3), own_replay(3, 1)).expect_err("no buffer");
    assert!(e.downcast_ref::<Full>().is_some(), "{e:#}");
    assert_eq!(race.own_ghost_slot(), Some(3), "the request stands");
    assert_eq!(race.requests().iter().map(|r| r.ghost_id).collect::<Vec<_>>(), [3, 11, 22, 33, 44]);
    assert_eq!(ids(&race), [11, 22, 33, 44]);
    race.ghosts_module_reloaded();
    assert!(race.reload_own_ghost(Some(own_replay(3, 1))).is_err());
    assert_eq!(ids(&race), [11, 22, 33, 44]);
    let mut race = stored_race(&[11, 22, 33]);
    race.add_own_ghost(own_ghost_request(3), own_replay(3, 1)).expect("the fourth buffer");
    for _ in 0..3 {
        race.ghosts_module_reloaded();
        race.reload_own_ghost(Some(own_replay(3, 2))).expect("the fourth buffer again");
        assert_eq!((ids(&race), race.storage.len()), (vec![3, 11, 22, 33], 4));
    }
}

#[test]
fn the_leaders_ghost_holds_a_buffer_until_the_modules_reload() {
    let mut race = stored_race(&[11, 22]);
    race.reserve_leader_ghost();
    race.add_leader_ghost(leader_ghost_request(501, "lead".into()), own_replay(501, 9)).expect("a buffer");
    assert_eq!((race.storage.len(), ids(&race)), (3, vec![11, 22, 501]));
    race.add_leader_ghost(leader_ghost_request(502, "next".into()), own_replay(502, 8)).expect("a buffer");
    assert_eq!((race.storage.len(), ids(&race)), (4, vec![11, 22, 502]), "the first leader's buffer stays taken");
    assert!(race.storage.find(&leader_ghost_request(501, String::new())).is_some(), "state 1 finds it");
    race.add_leader_ghost(leader_ghost_request(501, "lead".into()), own_replay(501, 9)).expect("shared");
    assert_eq!((race.storage.len(), ids(&race)), (4, vec![11, 22, 501]));
    assert!(race.ghosts_module_reloaded(), "the leader's racer went");
    assert_eq!((race.storage.len(), ids(&race)), (2, vec![11, 22]));
    assert!(race.storage.find(&leader_ghost_request(501, String::new())).is_none(), "fetched again");
}
