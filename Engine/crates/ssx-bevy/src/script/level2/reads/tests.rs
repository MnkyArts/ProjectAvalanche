use std::any::TypeId;

use bevy::ecs::system::IntoSystem;
use bevy::prelude::*;
use ssx_script::host::game::reads::{
    HIDDEN_FIELDS, HUD_OBJECTS, MAX_ENTRIES, MAX_TEXT, NEVER_NAMES, NEVER_OBJECTS, RunningTrick,
};
use ssx_script::value::NetValue;
use ssx_ui::game::plain::Plain;
use ssx_ui::game::value_names::UI_VALUE_NAMES;
use ssx_ui::game::values::{UiValue, UiValues};

use super::hud::{net, view_of};
use crate::script::{ScriptPlugin, level2};

fn type_of<M>(s: impl IntoSystem<(), (), M>) -> TypeId {
    IntoSystem::into_system(s).system_type()
}

#[test]
fn the_reads_are_observed_after_the_frame_copy_a_frame_behind() {
    let dir = std::env::temp_dir().join(format!("ssx-reads-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(ScriptPlugin {
        big_root: dir.join("no-disc"),
        packages: Vec::new(),
        dev: None,
        storage: dir.join("storage"),
        monitor: false,
        maps: true,
        sessions: false,
        server_packages: Vec::new(),
        server_storage: dir.join("server-storage"),
        settings_pages: Vec::new(),
    });
    app.finish();
    app.cleanup();
    let world = app.world_mut();
    let mut schedules = world.remove_resource::<Schedules>().expect("the app's schedules");
    let update = schedules.get_mut(Update).expect("Update");
    update.initialize(world).unwrap();
    let order: Vec<TypeId> = update.systems().unwrap().map(|(_, s)| s.system_type()).collect();
    world.insert_resource(schedules);
    let at = |t: TypeId, what: &str| order.iter().position(|&x| x == t).unwrap_or_else(|| panic!("{what} scheduled"));
    let frame = at(type_of(crate::script::frame), "frame");
    let game = at(type_of(level2::observe), "level2::observe");
    let reads = at(type_of(level2::reads::observe), "reads::observe");
    assert!(frame < game && game < reads, "frame {frame}, level2::observe {game}, reads::observe {reads}");
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_objects_read_are_the_huds_and_the_results() {
    let published: Vec<&str> =
        ssx_ui::game::hud::HUD_DATA.iter().chain(ssx_ui::game::hud::results::RESULTS_DATA).map(|o| o.name).collect();
    for n in NEVER_OBJECTS {
        assert!(published.contains(n), "{n}");
    }
    let read: Vec<&str> = published.into_iter().filter(|n| !NEVER_OBJECTS.contains(n)).collect();
    assert_eq!(read, HUD_OBJECTS);
}

#[test]
fn the_view_leaves_the_never_read_objects_out() {
    let board = Plain::Record(vec![("leaderboardGamertagList", Plain::Str("Someone".into()))]);
    let results = Plain::Record(vec![("isEnabled", Plain::Bool(true))]);
    let objects =
        [("dp_race_results_liveevent_data", &board), ("not_a_hud_object", &board), ("dp_race_results_data", &results)];
    let v = view_of(&UiValues::new(), &[], objects.into_iter());
    assert_eq!(v.objects.keys().copied().collect::<Vec<_>>(), ["dp_race_results_data"]);
}

#[test]
fn every_never_read_name_is_a_registered_one() {
    for n in NEVER_NAMES {
        assert!(UI_VALUE_NAMES.iter().any(|&(_, r)| r == *n), "{n}");
    }
}

fn field<'a>(v: &'a NetValue, k: &str) -> Option<&'a NetValue> {
    let NetValue::Table(t) = v else { return None };
    t.iter().find(|(key, _)| *key == NetValue::String(k.as_bytes().to_vec())).map(|(_, v)| v)
}

#[test]
fn a_copy_hides_the_players_fields_and_is_bounded() {
    let row = Plain::Record(vec![
        ("strGamertag", Plain::str("Someone")),
        ("strScore", Plain::str("1 200")),
        ("iRank", Plain::Num(f64::NAN)),
    ]);
    let v = net(&row);
    for f in HIDDEN_FIELDS {
        assert_eq!(field(&v, f), None, "{f}");
    }
    assert_eq!(field(&v, "strScore"), Some(&NetValue::String(b"1 200".to_vec())));
    assert_eq!(field(&v, "iRank"), Some(&NetValue::Number(0.0)));
    let long = "é".repeat(MAX_TEXT);
    let NetValue::String(cut) = net(&Plain::Str(long)) else { panic!("a string") };
    assert!(cut.len() <= MAX_TEXT && std::str::from_utf8(&cut).is_ok(), "{}", cut.len());
    let NetValue::Table(t) = net(&Plain::List(vec![Plain::Bool(true); MAX_ENTRIES + 5])) else { panic!("a list") };
    assert_eq!(t.len(), MAX_ENTRIES);
}

#[test]
fn the_view_leaves_the_never_read_slots_out() {
    let mut values = UiValues::new();
    let id = |n: &str| values.id(n).unwrap_or_else(|| panic!("{n}"));
    let (trick, tag, leader) = (id("HUD_TrickGrabName"), id("USER_gamertag"), id("HUD_LeaderName"));
    values.set(trick, UiValue::Str("Method".into()));
    values.set(tag, UiValue::Str("typed".into()));
    values.set(leader, UiValue::Str("Someone".into()));
    let v = view_of(&values, &[], std::iter::empty());
    assert_eq!(v.values.get(&trick), Some(&NetValue::String(b"Method".to_vec())));
    assert!(!v.values.contains_key(&tag) && !v.values.contains_key(&leader));
}

#[test]
fn a_slot_the_hud_examples_lent_is_read_as_it_was() {
    let mut values = UiValues::new();
    let id = |n: &str| values.id(n).unwrap_or_else(|| panic!("{n}"));
    let (trick, level) = (id("HUD_TrickGrabName"), id("HUD_ComboLevel"));
    values.set(trick, UiValue::Str("Indy".into()));
    let before = UiValue::Str("Method".into());
    values.set(level, UiValue::Int(6));
    let v = view_of(&values, &[(trick, Some(&before)), (level, None)], std::iter::empty());
    assert_eq!(v.values.get(&trick), Some(&NetValue::String(b"Method".to_vec())));
    assert!(!v.values.contains_key(&level), "never set before the example");
    let running = RunningTrick::of(&v);
    assert_eq!((running.name.as_str(), running.combo), ("Method", 0), "the trick before the example");
}
