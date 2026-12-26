use std::io::Cursor;

use serde_json::{Value, json};
use ssx_content::check::Severity;

use super::lines::{Line, Lines};
use super::out::{OutDir, png};
use super::reply::{Drawn, finding, ready, reply};
use super::request::{Light, MAX_ID_CHARS, MAX_LINE_BYTES, Parsed, Request, STUDIO, parse_line};
use crate::content::modtool::model_info::Use;

fn parse(v: Value) -> Parsed {
    parse_line(v.to_string().as_bytes())
}

fn request(v: Value) -> Request {
    match parse(v) {
        Parsed::Request(r) => *r,
        other => panic!("not a request: {other:?}"),
    }
}

fn problems(v: Value) -> Vec<String> {
    match parse(v) {
        Parsed::Refused { problems, .. } => problems,
        other => panic!("not refused: {other:?}"),
    }
}

fn base() -> Value {
    json!({"id": 1, "model": "models/board.glb", "size": [960, 540], "out": "board.png"})
}

fn with(k: &str, v: Value) -> Value {
    let mut b = base();
    b[k] = v;
    b
}

#[test]
fn the_port_requests_example_reads() {
    let r = request(json!({"id": 1, "model": "models/board.glb", "use": "board", "lod": 0,
        "camera": {"yaw": 30, "pitch": 15, "distance": "fit"}, "lighting": "ssx:lighting/day_sunny_lighting",
        "size": [960, 540], "out": "previews/board.png"}));
    assert_eq!((r.use_, r.lod, r.size, r.out.as_str()), (Use::Board, 0, [960, 540], "previews/board.png"));
    assert_eq!((r.orbit.yaw, r.orbit.pitch, r.orbit.distance), (30.0, 15.0, None));
    assert_eq!(r.light, Light::Preset("ssx:lighting/day_sunny_lighting".parse().expect("an id")));
    assert_eq!(request(with("lighting", json!(STUDIO))).light, Light::Studio);
    let plain = request(base());
    assert_eq!((plain.use_, plain.light, plain.id), (Use::Static, Light::Default, json!(1)));
    assert_eq!(request(with("camera", json!({"distance": 4.5}))).orbit.distance, Some(4.5));
    assert!(problems(with("lighting", json!("pkg:lighting/own"))).iter().any(|p| p.contains("disc preset")));
}

#[test]
fn quit_goes_alone() {
    assert_eq!(parse(json!({"quit": true})), Parsed::Quit);
    assert_eq!(parse(json!({"quit": true, "id": 9})), Parsed::Quit);
    assert!(matches!(parse(json!({"quit": true, "model": "a.glb"})), Parsed::Refused { .. }));
    assert!(!problems(json!({"quit": false})).is_empty());
}

#[test]
fn a_line_that_is_no_request_is_refused_with_every_problem() {
    for bad in [&b"{"[..], b"[]", b"42", b"\xff\xfe", b"", b"null"] {
        assert!(matches!(parse_line(bad), Parsed::Refused { .. }), "{bad:?}");
    }
    let all = problems(json!({"id": [1], "model": 3, "use": "rider", "lod": -1, "camera": {"yaw": "x", "roll": 1},
        "lighting": "ssx:material/x", "size": [0, 540], "out": "/tmp/x.png", "extra": 1}));
    assert!(all.len() >= 9, "{all:#?}");
    assert!(all.iter().any(|p| p.contains("character")), "rider names what the port has: {all:#?}");
    let long = vec![b' '; MAX_LINE_BYTES + 1];
    assert!(matches!(parse_line(&long), Parsed::Refused { .. }));
}

#[test]
fn ids_are_echoed_within_their_cap() {
    assert_eq!(request(with("id", json!("ab"))).id, json!("ab"));
    assert_eq!(request(with("id", json!(1.5))).id, json!(1.5));
    let long = "x".repeat(MAX_ID_CHARS + 1);
    assert!(!problems(with("id", json!(long))).is_empty());
    assert!(!problems(with("id", json!("a\nb"))).is_empty());
    let Parsed::Refused { id, .. } = parse(json!({"id": 7})) else { panic!("refused") };
    assert_eq!(id, json!(7));
}

#[test]
fn paths_stay_inside_the_package_and_the_out_folder() {
    for out in ["../x.png", "/tmp/x.png", "a/../../x.png", "a\\x.png", "x.jpg", "", "./x.png", "CON.png", "a//x.png"] {
        assert!(!problems(with("out", json!(out))).is_empty(), "{out}");
    }
    for out in ["../x.png", "/tmp/x.png", "a/../../x.png", "./x.png", "a//x.png"] {
        let found = problems(with("out", json!(out)));
        assert!(found.iter().any(|p| p.contains("--out-dir")), "out names its folder, not the package: {found:?}");
    }
    for model in ["../m.glb", "/m.glb", "m.png", "models/m.fbx"] {
        assert!(!problems(with("model", json!(model))).is_empty(), "{model}");
    }
    assert_eq!(request(with("model", json!("models/m.GLTF"))).model, "models/m.GLTF");
}

#[test]
fn sizes_and_numbers_past_their_caps_are_refused() {
    for size in
        [json!([1921, 1080]), json!([2049, 1]), json!([0, 1]), json!([1e9, 1e9]), json!([960]), json!("960x540")]
    {
        assert!(!problems(with("size", size.clone())).is_empty(), "{size}");
    }
    assert_eq!(request(with("size", json!([2048, 1012]))).size, [2048, 1012]);
    for camera in [json!({"pitch": 90}), json!({"distance": 0}), json!({"distance": 1e6}), json!({"yaw": 1e40})] {
        assert!(!problems(with("camera", camera.clone())).is_empty(), "{camera}");
    }
    assert!(!problems(with("lod", json!(100))).is_empty());
    assert_eq!(request(with("lod", json!(99))).lod, 99);
}

#[test]
fn the_extras_go_with_their_uses() {
    let red = request(with("material", json!("pkg:material/red"))).material.map(|m| m.to_string());
    assert_eq!(red.as_deref(), Some("pkg:material/red"));
    let mut b = with("use", json!("board"));
    b["material"] = json!("pkg:material/red");
    assert!(problems(b).iter().any(|p| p.contains("material goes with use static")));
    let mut b = with("use", json!("gear"));
    b["rider"] = json!("ssx:character/elise");
    b["entry"] = json!("pkg:gear/jacket");
    let r = request(b);
    assert_eq!(r.rider.map(|r| r.to_string()), Some("ssx:character/elise".into()));
    let mut b = with("use", json!("gear"));
    b["entry"] = json!("pkg:board/x");
    assert!(!problems(b).is_empty());
    let mut b = with("use", json!("map"));
    b["node"] = json!("flare");
    assert_eq!(request(b).node.as_deref(), Some("flare"));
    assert!(!problems(with("node", json!("flare"))).is_empty());
}

#[test]
fn lines_are_read_under_the_cap() {
    let mut input = b"{\"a\":1}\r\n".to_vec();
    input.extend(vec![b'x'; MAX_LINE_BYTES + 10]);
    input.extend(b"\n\nlast");
    let mut lines = Lines::new(Cursor::new(input));
    assert_eq!(lines.next_line(), Ok(Some(Line::Text(b"{\"a\":1}".to_vec()))));
    assert_eq!(lines.next_line(), Ok(Some(Line::TooLong(MAX_LINE_BYTES as u64 + 10))));
    assert_eq!(lines.next_line(), Ok(Some(Line::Text(Vec::new()))));
    assert_eq!(lines.next_line(), Ok(Some(Line::Text(b"last".to_vec()))));
    assert_eq!(lines.next_line(), Ok(None));
    let exact = vec![b'y'; MAX_LINE_BYTES];
    let mut lines = Lines::new(Cursor::new(exact.clone()));
    assert_eq!(lines.next_line(), Ok(Some(Line::Text(exact))));
}

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("ssx-preview-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("a scratch folder");
    d
}

#[test]
fn pictures_are_written_below_the_out_folder_only() {
    let d = scratch("out");
    let out = OutDir::open(&d).expect("the folder");
    let bytes = png(2, 1, &[255, 0, 0, 255, 0, 0, 255, 128]).expect("a PNG");
    let at = out.write("a/b/x.png", &bytes).expect("written");
    assert_eq!(std::fs::read(&at).expect("read back"), bytes);
    out.write("a/b/x.png", b"again").expect("replaced");
    assert_eq!(std::fs::read(&at).expect("read back"), b"again");
    assert!(out.write("../x.png", &bytes).is_err());
    assert!(out.write("/x.png", &bytes).is_err());
    #[cfg(unix)]
    {
        let outside = scratch("outside");
        std::os::unix::fs::symlink(&outside, d.join("link")).expect("a link");
        assert!(out.write("link/x.png", &bytes).is_err());
        std::os::unix::fs::symlink(outside.join("y.png"), d.join("y.png")).expect("a file link");
        assert!(out.write("y.png", &bytes).is_err());
        assert!(!outside.join("x.png").exists() && !outside.join("y.png").exists());
        assert!(OutDir::open(&d.join("link")).is_err());
        let _ = std::fs::remove_dir_all(&outside);
    }
    std::fs::write(d.join("file"), b"").expect("a file");
    assert!(out.write("file/x.png", &bytes).is_err());
    assert!(OutDir::open(&d.join("file")).is_err());
    assert!(png(2, 2, &[0; 4]).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn replies_are_one_line_in_the_finding_shape() {
    let drawn = Drawn {
        out: "/o/x.png".into(),
        size: [960, 540],
        subject: "pkg:board/x".into(),
        lod: 0,
        lighting: "studio".into(),
        triangles: 12,
    };
    let note = finding(Severity::Note, "a\nnote");
    let line = reply(&json!(3), Some(&drawn), 140, std::slice::from_ref(&note));
    assert!(!line.contains('\n'));
    let v: Value = serde_json::from_str(&line).expect("JSON");
    assert_eq!((v["id"].clone(), v["ok"].clone(), v["out"].clone()), (json!(3), json!(true), json!("/o/x.png")));
    assert_eq!(v["findings"][0]["severity"], json!("note"));
    let error = finding(Severity::Error, "no");
    let v: Value = serde_json::from_str(&reply(&json!("a"), Some(&drawn), 1, &[error])).expect("JSON");
    assert_eq!((v["ok"].clone(), v["out"].clone(), v["drawn"].clone()), (json!(false), Value::Null, Value::Null));
    let v: Value = serde_json::from_str(&ready("p", "/o", 30, &[])).expect("JSON");
    assert_eq!((v["ready"].clone(), v["caps"]["side"].clone()), (json!(true), json!(2048)));
}
