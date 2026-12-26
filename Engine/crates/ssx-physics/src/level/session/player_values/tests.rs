use super::*;
use crate::objectives::LevelObjectives;

fn session() -> Session {
    Session { objectives: Some(LevelObjectives::default()), ..Session::default() }
}

#[test]
fn the_two_ids_name_the_tables_entries() {
    assert_eq!(game_state_name(REWIND_ENABLED), "BLN_RewindEnabled");
    assert_eq!(game_state_name(TRACK_END_REACTION), "INT_TrackEndReaction");
}

#[test]
fn the_start_answers_clear_refuses_a_rewind() {
    let mut x = session();
    assert!(x.manager.count.can_rewind(0.0, false));
    assert!(x.write_player_value(REWIND_ENABLED, GsValue::Bool(false)));
    assert!(!x.manager.count.enabled);
    assert!(!x.manager.count.can_rewind(0.0, false));
}

#[test]
fn the_record_code_is_the_players_track_end_reaction() {
    let mut x = session();
    assert_eq!(x.track_end_reaction(), None);
    assert!(x.write_player_value(TRACK_END_REACTION, GsValue::Int(2)));
    assert_eq!(x.track_end_reaction(), Some(2));
    x.forget_player_values();
    assert_eq!(x.track_end_reaction(), None);
}

#[test]
fn other_ids_and_types_are_not_written() {
    let mut x = session();
    assert!(!x.write_player_value(REWIND_ENABLED, GsValue::Int(0)));
    assert!(!x.write_player_value(TRACK_END_REACTION, GsValue::Bool(true)));
    assert!(!x.write_player_value(14, GsValue::Bool(true)));
    assert!(x.manager.count.enabled);
    assert_eq!(x.track_end_reaction(), None);
    let mut bare = Session::default();
    assert!(!bare.write_player_value(TRACK_END_REACTION, GsValue::Int(0)));
}

#[test]
fn a_messages_value_takes_its_entrys_setter() {
    assert_eq!(player_state_value(0x2C, 0), Some((REWIND_ENABLED, GsValue::Bool(false))));
    assert_eq!(player_state_value(0x2C, 7), Some((REWIND_ENABLED, GsValue::Bool(true))));
    assert_eq!(player_state_value(0x55, 2), Some((TRACK_END_REACTION, GsValue::Int(2))));
    assert_eq!(player_state_value(0x55, u32::MAX), Some((TRACK_END_REACTION, GsValue::Int(-1))));
    assert_eq!(player_state_value(0x1_0055, 2), None);
    assert_eq!(player_state_value(u32::from(u16::MAX), 1), None);
    let float = (0..300u16).find(|&i| game_state_name(i).starts_with("FLT_")).expect("a float entry");
    assert_eq!(player_state_value(u32::from(float), 1), None);
}
