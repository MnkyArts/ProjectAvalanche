use super::*;

fn s(t: &str) -> NetValue {
    NetValue::String(t.as_bytes().to_vec())
}

fn n(x: f64) -> NetValue {
    NetValue::Number(x)
}

#[test]
fn host_values_reach_a_movie_as_arrays_and_objects() {
    let list = NetValue::Table(vec![(n(2.0), s("b")), (n(1.0), s("a"))]);
    let want = BridgeValue::List(vec![BridgeValue::String("a".into()), BridgeValue::String("b".into())]);
    assert_eq!(to_bridge(&list, 0), Ok(want));
    assert_eq!(to_bridge(&NetValue::Table(vec![]), 0), Ok(BridgeValue::List(vec![])));
    let map = NetValue::Table(vec![(s("k"), NetValue::Bool(true))]);
    assert_eq!(to_bridge(&map, 0), Ok(BridgeValue::Map(vec![("k".into(), BridgeValue::Bool(true))])));
    for bad in [
        NetValue::Table(vec![(n(1.0), s("a")), (n(3.0), s("c"))]),
        NetValue::Table(vec![(n(1.0), s("a")), (s("k"), s("v"))]),
        NetValue::Table(vec![(n(0.5), s("a"))]),
        NetValue::String(vec![0xFF, 0xFE]),
        NetValue::Element(ssx_script::value::ElementId(7)),
    ] {
        assert!(to_bridge(&bad, 0).is_err(), "{bad:?}");
    }
    let mut deep = n(1.0);
    for _ in 0..=ssx_ui::avm1::bridge::caps::DEPTH + 1 {
        deep = NetValue::Table(vec![(n(1.0), deep)]);
    }
    assert!(to_bridge(&deep, 0).unwrap_err().contains("nested"));
}

#[test]
fn a_movies_values_reach_the_host_without_nils() {
    let v = BridgeValue::List(vec![
        BridgeValue::Number(1.0),
        BridgeValue::Nil,
        BridgeValue::Map(vec![("a".into(), BridgeValue::Nil), ("b".into(), BridgeValue::String("x".into()))]),
    ]);
    let want = NetValue::Table(vec![(n(1.0), n(1.0)), (n(3.0), NetValue::Table(vec![(s("b"), s("x"))]))]);
    assert_eq!(to_net(v), want);
    let NetValue::Number(nan) = to_net(BridgeValue::Number(-f64::NAN)) else { panic!() };
    assert_eq!(nan.to_bits(), f64::NAN.to_bits());
}

#[test]
fn a_placement_follows_its_anchor() {
    let d = Draw::Rect { x: 10.0, y: 5.0, w: 100.0, h: 50.0, colour: 0xFF00_0000 };
    assert_eq!(
        placed(&d, [200.0, 300.0], [2.0, 0.5]),
        Draw::Rect { x: 220.0, y: 302.5, w: 200.0, h: 25.0, colour: 0xFF00_0000 }
    );
    let t = Draw::Text {
        text: "Hi".into(),
        x: 0.0,
        y: 0.0,
        colour: 0xFFFF_FFFF,
        size: 20.0,
        align: ssx_script::host::game::Align::Left,
        shadow: false,
        clip: None,
    };
    let Draw::Text { size, .. } = placed(&t, [0.0, 0.0], [1.0, 1.5]) else { panic!() };
    assert_eq!(size, 30.0);
    let r = OverlayDraw::Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0, color: [1.0, 1.0, 1.0, 0.8] };
    let OverlayDraw::Rect { color, .. } = faded(r, 0.5) else { panic!() };
    assert!((color[3] - 0.4).abs() < 1e-6);
    assert_eq!(faded(OverlayDraw::Unclip, 0.0), OverlayDraw::Unclip);
    let OverlayDraw::Fill { color } = faded(OverlayDraw::Fill { color: [1.0; 4] }, f32::NAN) else { panic!() };
    assert_eq!(color[3], 0.0);
}

#[test]
fn orders_are_kept_within_their_caps() {
    let mut sc = Screens::default();
    let order = |id| CallOrder { package: "p".into(), id, movie: "p:ui/m".into(), name: "f".into(), args: vec![] };
    let mut o = ScreenOrders {
        read: vec![("p:ui/m".into(), "a".into())],
        calls: (1..=MAX_WAITING as u64 + 3).map(order).collect(),
        placed: vec![],
    };
    sc.take(&mut o);
    assert_eq!((sc.calls.len(), sc.dropped, sc.read.len()), (MAX_WAITING, 3, 1));
    sc.take(&mut ScreenOrders::default());
    assert!(sc.read.is_empty());
    sc.clear();
    assert_eq!((sc.calls.len(), sc.dropped), (0, 3));
}
