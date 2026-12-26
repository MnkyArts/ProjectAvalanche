use super::placing::{HIDDEN_AT, Item, Link, PREVIEW_SCALE, Ui};
use super::tests::{data, row};
use super::*;

const DT: f32 = 1.0 / 30.0;

fn at(x: f32) -> Vec3 {
    Vec3::new(x, 0.0, 0.0)
}

fn link() -> Link {
    let item = Item { key: 0x00C0_FFEE, level: 3, rarity: 1, sponsor: 0 };
    Link { connected: true, can_send: true, suppressed: false, item, level_ok: true, max_flags: 20 }
}

fn ride() -> GeotagRun {
    let own = OnlineSpawn { schema: SELF_SCHEMA, kind: 0, key: 41, position: at(-50.0) };
    let other = OnlineSpawn { schema: online_tier(0, 7, 0), kind: 0, key: 42, position: at(500.0) };
    let disc = records(&[row(3, 900.0, 8)], 7, |_| false).remove(0);
    let online = OnlineRide {
        own: vec![own],
        preview_levels: vec![9, 3],
        sources: vec![GeotagSource::Online(other), GeotagSource::Disc(disc)],
        link: link(),
        ..OnlineRide::default()
    };
    GeotagRun::spawn_online(data(vec![]), online)
}

#[test]
fn the_spawn_takes_its_own_tags_then_the_previews_then_the_drop_list() {
    assert_eq!((online_tier(0, 7, 0), online_tier(1, 0, 9), online_tier(2, 9, 9), online_tier(0, 6, 9)), (1, 2, 0, 0));
    let run = ride();
    let objects: Vec<_> = run.entities.iter().map(|e| (e.source.object(), e.set, e.scale)).collect();
    let (o, p, g) = (GeotagObject::Online, GeotagSet::Placeable, GeotagSet::Geocache);
    assert_eq!(
        objects,
        [
            (o(3), p, 1.0),
            (o(6), p, PREVIEW_SCALE),
            (o(4), p, PREVIEW_SCALE),
            (o(1), g, 1.0),
            (GeotagObject::Offline(2), g, 1.0)
        ]
    );
    assert_eq!((run.entities[1].position, run.entities[3].position), (HIDDEN_AT, at(500.0)));
    assert!(run.entities.iter().all(|e| !e.visible));
    let p = run.placing.as_ref().expect("a connected ride's placing");
    assert_eq!((p.previews.as_slice(), p.preview, p.transform), (&[1, 2][..], Some(1), Some(1)));
}

fn trail_and_rewind(run: &mut GeotagRun, rewind_steps: usize) {
    for i in 0..30 {
        run.manager_update(DT, at(0.3 * i as f32));
        run.rewind_seen(false, 0.0);
    }
    let p = run.placing.as_ref().expect("placing");
    assert_eq!((p.state.trail.len(), p.state.cursor, p.state.ahead), (10, 9, 10));
    assert_eq!(p.ui, Some(Ui::Set(false)));
    for i in 0..rewind_steps {
        run.rewind_seen(true, -1.0);
        run.manager_update(DT, at(8.7 - 0.3 * i as f32));
    }
}

#[test]
fn a_backward_rewind_brings_the_preview_up_two_metres_ahead() {
    let mut run = ride();
    trail_and_rewind(&mut run, 12);
    let p = run.placing.as_ref().expect("placing");
    let s = &p.state;
    assert!(s.valid, "the preview is up after 2 m of trail behind the cursor");
    assert_eq!(p.ui, Some(Ui::Set(true)));
    assert_eq!(s.cursor, 6);
    assert_eq!(s.target, s.trail.point(s.ahead - 1).expect("a point"));
    assert!(s.target.x - 5.1 >= 2.0 - 1e-4, "{}", s.target);
    assert_eq!(run.entities[1].position, s.target);
}

#[test]
fn held_a_places_once_and_the_preview_grows_where_it_was() {
    let mut run = ride();
    trail_and_rewind(&mut run, 12);
    let target = run.placing.as_ref().map(|p| p.state.target).expect("placing");
    run.placing.as_mut().expect("placing").a_held = true;
    for _ in 0..3 {
        run.rewind_seen(true, -1.0);
        run.manager_update(DT, at(5.1));
    }
    let p = run.placing.as_mut().expect("placing");
    assert_eq!((p.requests.len(), p.placed), (1, 1), "the latch holds the rest of the playback");
    let r = &p.requests[0];
    assert_eq!((r.sponsored, r.option_1, r.option_2, r.item), (false, 3, 1, 0x00C0_FFEE));
    assert_eq!(r.flags.len(), p.state.ahead.min(20));
    assert_eq!(r.flags.last(), p.state.trail.point(p.state.ahead - 1).as_ref());
    assert!(p.state.latched && p.state.joining && !p.state.valid);
    assert_eq!((p.preview, p.transform, p.state.ahead), (Some(2), Some(1), p.state.trail.len()));
    assert_eq!(run.entities[1].position, target);
    assert_eq!(run.entities[2].position, HIDDEN_AT);
    for _ in 0..10 {
        run.manager_update(DT, at(5.1));
    }
    let p = run.placing.as_ref().expect("placing");
    assert!(run.entities[1].scale > 1.0 && run.entities[1].scale < 1.06, "{}", run.entities[1].scale);
    assert_eq!((p.state.growing, p.state.scale, p.transform), (false, PREVIEW_SCALE, Some(2)));
    run.rewind_seen(false, 0.0);
    run.manager_update(DT, at(5.1));
    assert!(!run.placing.as_ref().expect("placing").state.latched);
}

#[test]
fn a_suppressed_or_low_level_press_and_one_without_the_preview_place_nothing() {
    let changes: [fn(&mut Link); 2] = [|l| l.suppressed = true, |l| l.level_ok = false];
    for change in changes {
        let mut run = ride();
        trail_and_rewind(&mut run, 12);
        let p = run.placing.as_mut().expect("placing");
        change(&mut p.link);
        p.a_held = true;
        run.manager_update(DT, at(5.1));
        assert_eq!(run.placing.as_ref().map(|p| p.placed), Some(0));
    }
    let mut run = ride();
    run.placing.as_mut().expect("placing").a_held = true;
    run.manager_update(DT, at(0.0));
    assert_eq!(run.placing.as_ref().map(|p| p.placed), Some(0));
}

#[test]
fn the_walk_skips_collected_online_keys_and_the_teardown_moves_the_online_entities() {
    let mut run = ride();
    run.online_collected.insert(42);
    run.update(DT, at(5_000.0), false);
    let shown: Vec<bool> = run.entities.iter().map(|e| e.visible).collect();
    assert_eq!(shown, [true, true, true, false, true]);
    run.set_link(Link { connected: false, ..link() });
    let moved: Vec<bool> = run.entities.iter().map(|e| e.position == HIDDEN_AT && !e.visible).collect();
    assert_eq!(moved, [true, true, true, true, false], "the disc's record stays");
    run.manager_update(DT, at(0.0));
    assert_eq!(run.placing.as_ref().and_then(|p| p.ui), Some(Ui::ClearIfSet));
}
