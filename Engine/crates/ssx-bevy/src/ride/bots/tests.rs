use super::*;

#[test]
fn the_own_ghost_fades_out_on_the_player() {
    let mut f = HoloFade::activated(true);
    let far = f.update(HOLOGRAM_RACER_TYPE, 1.0, 100.0, false, |max| max);
    assert_eq!((f.alpha, far.x, far.y), (1.0, 0.0, 0.0));
    let on = f.update(HOLOGRAM_RACER_TYPE, 1.0, 0.5, false, |max| max);
    assert_eq!((f.alpha, on.x), (0.0, 1.0));
    assert!((on.y - 0.7).abs() < 1e-6);
    f.update(HOLOGRAM_RACER_TYPE, 1.0, 1.05, false, |_| 0.0);
    assert!((f.alpha - 0.5).abs() < 1e-6, "{}", f.alpha);
    f.update(HOLOGRAM_RACER_TYPE, 0.5, 100.0, false, |_| 0.0);
    assert_eq!(f.alpha, 0.5, "the entry's fade");
    let mid = f.update(HOLOGRAM_RACER_TYPE, 1.0, 10.0, false, |_| 0.0);
    assert!((mid.x - 0.5).abs() < 1e-6, "{}", mid.x);
    let near = f.update(2, 1.0, 0.5, false, |_| 0.0);
    assert_eq!((f.alpha, near.y), (1.0, 0.0), "an explore ghost is not faded on the player");
    let half = f.update(2, 0.25, 0.5, false, |_| 0.0);
    assert_eq!(half.y, 0.75, "its glitch's y at least 1 − its alpha");
}

#[test]
fn an_outnumbered_explore_ghost_fades_far_away_and_off_screen() {
    let mut f = HoloFade::activated(true);
    f.update(2, 1.0, 9025.0 + 487.5, true, |_| 0.0);
    assert!((f.alpha - 0.5).abs() < 1e-6, "{}", f.alpha);
    f.update(2, 1.0, 9025.0 + 487.5, false, |_| 0.0);
    assert_eq!(f.alpha, 1.0, "four racers or fewer: no far fade");
    f.update(2, 1.0, 9025.0, true, |_| 0.0);
    assert_eq!(f.alpha, 1.0, "within 95 m");
    f.screen(false, 0.25);
    assert_eq!((f.on_screen, f.off_screen_s), (false, 0.0), "left the screen: restarted");
    f.screen(false, 0.25);
    f.screen(false, 0.25);
    assert_eq!(f.off_screen_s, 0.5);
    f.update(2, 1.0, 4.0, true, |_| 0.0);
    assert!((f.alpha - 0.75).abs() < 1e-6, "{}", f.alpha);
    f.update(2, 0.5, 4.0, true, |_| 0.0);
    assert_eq!(f.alpha, 0.5, "never above the entry's fade");
    f.screen(true, 0.25);
    assert_eq!((f.on_screen, f.off_screen_s), (true, 0.5), "held on screen");
    f.update(2, 1.0, 4.0, true, |_| 0.0);
    assert_eq!(f.alpha, 1.0);
    for _ in 0..10 {
        f.screen(false, 0.25);
    }
    assert_eq!(f.off_screen_s, 2.25);
    f.update(2, 1.0, 4.0, true, |_| 0.0);
    assert_eq!(f.alpha, 0.0, "past 2 s off screen: clamped");
}

#[test]
fn the_fades_follow_the_simulation_not_the_frames() {
    let mut c = FadeClock { steps: 0, paused: 7 };
    assert_eq!(c.advance(0, 7), 0, "a held frame before the first step");
    assert_eq!(c.advance(1, 7), 1);
    assert_eq!(c.advance(1, 7), 0, "a second frame on the same step");
    assert_eq!(c.advance(1, 9), 2, "two paused frames");
    assert_eq!(c.advance(3, 9), 2, "a catch-up batch's two steps");
    assert_eq!(c.advance(1, 9), 1, "restarted: the new ride's step 1");
    assert_eq!(c, FadeClock { steps: 1, paused: 9 });
}

#[test]
fn a_racer_that_does_not_load_skips_only_its_own_visual() {
    let built: Vec<Result<u32>> =
        vec![Ok(10), Err(anyhow::anyhow!("character x: no game object")), Ok(12), Err(anyhow::anyhow!("hologram"))];
    let asked = std::cell::RefCell::new(Vec::new());
    let kept = kept_visuals(built, |k| {
        asked.borrow_mut().push(k);
        format!("racer {k}")
    });
    assert_eq!(kept, [Some(10), None, Some(12), None]);
    assert_eq!(asked.into_inner(), [1, 3], "each failure named by its own request");
    let none: Vec<Result<u32>> = vec![Err(anyhow::anyhow!("a")), Err(anyhow::anyhow!("b"))];
    assert_eq!(kept_visuals(none, |_| String::new()), [None, None], "every racer failing still loads the level's");
}

#[test]
fn a_racer_at_hostile_places_crashes_no_reader_of_the_frame() {
    use ssx_ui::game::hud::billboards::{Camera as HudCamera, Ghost, ghost_list};
    let (eye, player) = (Vec3::new(0.0, 12.0, -10.0), Vec3::ZERO);
    let forward = (player - eye).normalize();
    let view = RacersView::of_camera(eye, forward, Vec3::Y, 16.0 / 9.0);
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward);
    let (sy, near, far) = (1.0 / 0.6f32.tan(), 0.5, 1000.0);
    let (sx, s) = (sy * 9.0 / 16.0, far / (far - near));
    let column = |a: Vec3, b: f32| [a.x, a.y, a.z, b];
    let (x, y, w) = (
        column(right * sx, -eye.dot(right) * sx),
        column(up * sy, -eye.dot(up) * sy),
        column(forward, -eye.dot(forward)),
    );
    let row = |i: usize| [x[i], y[i], (w[i] - if i == 3 { near } else { 0.0 }) * s, w[i]];
    let hud = HudCamera { view_proj: [row(0), row(1), row(2), row(3)], screen: [1280.0, 720.0] };
    let places = [
        Vec3::NAN,
        Vec3::INFINITY,
        Vec3::NEG_INFINITY,
        Vec3::splat(1.1e36),
        Vec3::splat(-1.1e36),
        Vec3::new(f32::NAN, f32::NAN, f32::NEG_INFINITY),
    ];
    assert!(view.sees(Vec3::new(0.0, 0.0, 5.0), RACER_SPHERE_RADIUS));
    let ghost = |position: Vec3| Ghost { id: 1, name: "Tane".into(), colour: 0xFF00_FFFF, position: position.into() };
    assert_eq!(ghost_list(&hud, &[ghost(Vec3::new(0.0, 0.0, 5.0))]).len(), 1);
    for p in places {
        assert!(!view.sees(p, RACER_SPHERE_RADIUS), "{p}: seen");
        let mut f = HoloFade::activated(false);
        let d2 = p.distance_squared(player);
        f.update(HOLOGRAM_RACER_TYPE, 1.0, d2, false, |max| max);
        f.update(2, 1.0, d2, true, |max| max);
        let metric = crate::render::objects::size_metric(p, 1.5, (eye, 0.6));
        assert_eq!(crate::render::objects::select_lod(&[0.5, 0.1, 0.02], metric), None, "{p}: a LOD");
        let markers = ghost_list(&hud, &[ghost(p)]);
        assert!(markers.iter().all(|m| !(m.x.is_finite() && m.y.is_finite())), "{p}: on screen: {markers:?}");
        assert!(!p.is_nan() || markers.len() == 1, "{p}: {markers:?}");
    }
}
