use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use ssx_content::texture::{Level, Limits, Shape, Texture, TextureKind};

use super::decode::{self, DecodedTexture, Origin, Source};
use super::out::{OutDir, Plan};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("ssx-texture-tool-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn png_file(path: &Path, w: u32, h: u32) {
    let rgba: Vec<u8> = (0..w * h).flat_map(|i| [(i % 251) as u8, 7, 200, 128]).collect();
    std::fs::write(path, decode::png_rgba8(w, h, &rgba).unwrap()).unwrap();
}

fn chunks(png: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 8;
    while at + 8 <= png.len() {
        let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        out.push(String::from_utf8_lossy(&png[at + 4..at + 8]).into_owned());
        at += 12 + len;
    }
    out
}

fn run(source: &Path, out: &Path, kind: Option<TextureKind>) -> (serde_json::Value, bool) {
    decode::run(&Source::File(source.to_path_buf()), out, Path::new("/nonexistent-big-root"), kind)
}

#[test]
fn a_png_decodes_to_its_levels_with_every_document_field() {
    let dir = scratch("fields");
    let file = dir.join("snow.png");
    png_file(&file, 8, 4);
    let out = dir.join("out");
    let (doc, refused) = run(&file, &out, None);
    assert!(!refused, "{doc}");
    assert_eq!(doc["format"], "ssx-texture-decode/1");
    assert_eq!(doc["source"]["type"], "file");
    assert_eq!(doc["source"]["value"], file.to_string_lossy().as_ref());
    assert_eq!(doc["source"]["format"], "png");
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(doc["source"]["blake3"], ssx_content::ContentHash::of(&bytes).to_string());
    assert!(doc["source"].get("file").is_none());
    assert_eq!(doc["kind"], serde_json::Value::Null);
    assert_eq!(doc["kind_source"], "undeclared");
    assert_eq!(doc["shape"], "plane");
    assert_eq!(doc["depth"], 1);
    assert_eq!(doc["faces"], serde_json::json!(["plane"]));
    assert_eq!(doc["gpu_format"], serde_json::Value::Null);
    assert_eq!(doc["errors"], serde_json::json!([]));
    let levels = doc["levels"].as_array().unwrap();
    let sizes: Vec<(u64, u64)> =
        levels.iter().map(|l| (l["width"].as_u64().unwrap(), l["height"].as_u64().unwrap())).collect();
    assert_eq!(sizes, [(8, 4), (4, 2), (2, 1), (1, 1)]);
    assert_eq!(levels[0]["origin"], "file");
    assert!(levels[1..].iter().all(|l| l["origin"] == "mip"));
    assert_eq!(levels[2]["png"], "plane/0002.png");
    assert_eq!(levels[2]["face"], "plane");
    assert_eq!(levels[2]["level"], 2);
    for l in levels {
        let png = std::fs::read(out.join(l["png"].as_str().unwrap())).unwrap();
        assert_eq!(&png[24..29], &[8, 6, 0, 0, 0], "bit depth, colour type, compression, filter, interlace");
        let types = chunks(&png);
        assert!(types.iter().all(|t| !["iCCP", "sRGB", "gAMA", "cHRM"].contains(&t.as_str())), "{types:?}");
    }
    let first = std::fs::read(out.join("plane/0000.png")).unwrap();
    assert_eq!(first, bytes, "level 0 written as the same RGBA8 PNG");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_folder_s_kind_and_the_flag_decide_the_channels() {
    let dir = scratch("kind");
    let file = dir.join("n.png");
    png_file(&file, 4, 4);
    std::fs::write(dir.join("textures.toml"), "[\"n.png\"]\nkind = \"normal\"\n").unwrap();
    let (doc, refused) = run(&file, &dir.join("a"), None);
    assert!(!refused, "{doc}");
    assert_eq!(doc["kind"], "normal");
    let source = doc["kind_source"].as_str().unwrap();
    assert!(source.starts_with("textures.toml: ") && source.contains("textures.toml:1:"), "{source}");
    let t = decode::decode_file_source(&file, None, &Limits::default()).unwrap();
    let texel = &t.texture.levels[0].images[0][..4];
    assert_eq!((texel[2], texel[3]), (0, 255), "a normal map's B and A as the loader sets them");
    let (doc, _) = run(&file, &dir.join("b"), Some(TextureKind::Data));
    assert_eq!(doc["kind"], "data");
    assert_eq!(doc["kind_source"], "flag --kind");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_refused_file_leaves_no_picture_and_no_folder() {
    let dir = scratch("refused");
    let file = dir.join("bad.png");
    std::fs::write(&file, b"\x89PNG\r\n\x1a\nnot a png at all").unwrap();
    let out = dir.join("out");
    let (doc, refused) = run(&file, &out, None);
    assert!(refused);
    assert_eq!(doc["levels"], serde_json::json!([]));
    assert_eq!(doc["shape"], serde_json::Value::Null);
    assert!(!doc["errors"].as_array().unwrap().is_empty());
    assert!(doc["source"]["blake3"].is_string(), "the file was read: its hash is known");
    assert!(!out.exists(), "--out made only after a decode");
    png_file(&file, 4, 4);
    std::fs::write(dir.join("textures.toml"), "[\"bad.png\"]\nkind = \"shiny\"\n").unwrap();
    let (doc, refused) = run(&file, &out, None);
    assert!(refused, "{doc}");
    assert!(!out.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hostile_files_stop_at_each_cap() {
    let dir = scratch("caps");
    let file = dir.join("big.png");
    png_file(&file, 64, 32);
    let len = std::fs::metadata(&file).unwrap().len();
    let small = Limits { max_file_bytes: len - 1, ..Limits::default() };
    let e = decode::decode_file_source(&file, None, &small).unwrap_err();
    assert!(e.errors[0].contains("over the texture file cap"), "{:?}", e.errors);
    let side = Limits { max_side: 32, ..Limits::default() };
    assert!(decode::decode_file_source(&file, None, &side).is_err(), "level 0 over the side cap");
    let decoded = Limits { max_decoded_bytes: 64 * 32 * 4 - 1, ..Limits::default() };
    assert!(decode::decode_file_source(&file, None, &decoded).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn out_is_new_or_empty_and_never_a_link() {
    let dir = scratch("out");
    let file = dir.join("t.png");
    png_file(&file, 4, 4);
    let full = dir.join("full");
    std::fs::create_dir(&full).unwrap();
    std::fs::write(full.join("x"), b"x").unwrap();
    let (doc, refused) = run(&file, &full, None);
    assert!(refused);
    assert!(doc["errors"][0]["message"].as_str().unwrap().contains("not empty"));
    assert_eq!(std::fs::read_dir(&full).unwrap().count(), 1, "nothing added");
    let (_, refused) = run(&file, &file, None);
    assert!(refused, "a file is no folder");
    let (_, refused) = run(&file, &dir.join("no/such/folder"), None);
    assert!(refused, "only the last name is made");
    let empty = dir.join("empty");
    std::fs::create_dir(&empty).unwrap();
    let (doc, refused) = run(&file, &empty, None);
    assert!(!refused, "{doc}");
    assert!(empty.join("plane/0000.png").is_file());
    #[cfg(unix)]
    {
        let target = dir.join("target");
        std::fs::create_dir(&target).unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let (doc, refused) = run(&file, &link, None);
        assert!(refused);
        assert!(doc["errors"][0]["message"].as_str().unwrap().contains("is a link"));
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0, "nothing written through the link");
        let linked = dir.join("linked.png");
        std::os::unix::fs::symlink(&file, &linked).unwrap();
        let (doc, refused) = run(&linked, &dir.join("l1"), None);
        assert!(refused);
        assert!(doc["errors"][0]["message"].as_str().unwrap().contains("is a link"));
        let sub = dir.join("sub");
        std::fs::create_dir(&sub).unwrap();
        png_file(&sub.join("t.png"), 4, 4);
        std::fs::write(dir.join("elsewhere.toml"), "[\"t.png\"]\nkind = \"normal\"\n").unwrap();
        std::os::unix::fs::symlink(dir.join("elsewhere.toml"), sub.join("textures.toml")).unwrap();
        let (_, refused) = run(&sub.join("t.png"), &dir.join("l2"), None);
        assert!(refused, "a linked textures.toml");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_write_removes_everything_it_made() {
    let dir = scratch("undo");
    let out = dir.join("out");
    let plan = Plan::of(&out).unwrap();
    assert_eq!(plan, Plan::Make(out.clone()));
    let mut o = OutDir::open(&plan).unwrap();
    o.write("plane", "0000.png", b"a").unwrap();
    o.write("plane", "0001.png", b"b").unwrap();
    assert!(o.write("plane", "0000.png", b"c").is_err(), "never over an existing name");
    assert!(o.write("..", "x", b"c").is_err() && o.write("a/b", "x", b"c").is_err(), "one plain name each");
    o.remove_made();
    assert!(!out.exists(), "the folder it made is gone");
    std::fs::create_dir(&out).unwrap();
    let mut o = OutDir::open(&Plan::of(&out).unwrap()).unwrap();
    o.write("px", "0000.png", b"a").unwrap();
    o.remove_made();
    assert!(out.is_dir() && std::fs::read_dir(&out).unwrap().count() == 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_volume_is_its_slices_and_a_cube_its_faces() {
    let slices = 32;
    let level = Level { width: 2, height: 2, images: vec![vec![9; 16]; slices] };
    let texture = Texture { shape: Shape::Volume, levels: vec![level], blocks: None, kind: None, source: None };
    let origin = Origin {
        kind: "id",
        value: "ssx:texture/x".into(),
        format: "xpr".into(),
        blake3: None,
        file: Some("a".into()),
    };
    let t = DecodedTexture {
        origin,
        texture,
        kind: Some(TextureKind::Color),
        kind_source: "disc: k_8_8_8_8".into(),
        file_levels: 1,
        stored: None,
    };
    let pictures = decode::pictures(&t);
    assert_eq!(pictures.len(), 32);
    assert_eq!((pictures[31].folder.as_str(), pictures[31].name.as_str()), ("slice31", "0000.png"));
    let doc = decode::document(&t, &pictures);
    assert_eq!(doc["shape"], "volume");
    assert_eq!(doc["depth"], 32);
    assert_eq!(doc["faces"].as_array().unwrap().len(), 32);
    assert_eq!(doc["levels"][5]["png"], "slice05/0000.png");
    assert_eq!(doc["source"]["type"], "id");
    assert_eq!(doc["source"]["file"], "a");
    assert_eq!(decode::face_names(Shape::Cube, 6), ["px", "nx", "py", "ny", "pz", "nz"]);
}

#[test]
fn an_undecodable_file_is_checked_to_an_error_and_no_use() {
    let dir = scratch("check");
    let file = dir.join("bad.dds");
    std::fs::write(&file, b"DDS not really").unwrap();
    let (doc, failed) = super::check::run(&file, "ssx:texture/worlds/textures/x", Path::new("/nonexistent-big-root"));
    assert!(failed);
    assert_eq!(doc["format"], "ssx-texture-check/1");
    assert_eq!(doc["as"], "ssx:texture/worlds/textures/x");
    assert_eq!(doc["uses"], serde_json::json!([]));
    assert_eq!(doc["source"]["format"], "dds");
    let findings = doc["findings"].as_array().unwrap();
    assert!(findings.iter().all(|f| f["severity"] == "error" && f["line"] == 0 && f["column"] == 0));
    assert_eq!(doc["counts"]["error"].as_u64().unwrap() as usize, findings.len());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_package_file_is_judged_against_every_use() {
    use super::check::package_findings;
    use super::uses::{Stack, Upload, Use, Uses};
    use ssx_content::check::Severity;
    let content = crate::content::GameContent::of(Path::new("/nonexistent-big-root"));
    let id: ssx_content::ContentId = "ssx:texture/worlds/textures/x".parse().unwrap();
    let levels = [(4, 4), (2, 2), (1, 1)];
    let of = |list: Vec<Use>| {
        let mut u = Uses::default();
        for (n, x) in list.into_iter().enumerate() {
            u.uses.entry(x).or_default().insert(format!("record {n}"));
        }
        u
    };
    let plane = Use::of("plane", "objects and riders", Upload::Gpu);
    let normal = Use::of("normal", "objects and riders", Upload::Gpu);
    let check = |u: &Uses, shape, kind| package_findings(&content, &id, shape, kind, &levels, u);

    let some = check(&of(vec![plane.clone(), normal.clone()]), Shape::Plane, Some(TextureKind::Normal));
    assert_eq!(some.len(), 1, "{some:?}");
    assert_eq!(some[0].0, Severity::Warning);
    assert!(some[0].1.starts_with("ssx:texture/worlds/textures/x as plane (objects and riders): kind = \"normal\""));

    let every = check(&of(vec![plane.clone()]), Shape::Plane, Some(TextureKind::Normal));
    assert_eq!(every.iter().map(|f| f.0).collect::<Vec<_>>(), [Severity::Error]);
    let cube = check(&of(vec![plane.clone(), normal.clone()]), Shape::Cube, None);
    assert_eq!(cube.iter().map(|f| f.0).collect::<Vec<_>>(), [Severity::Error, Severity::Error]);
    assert!(cube[0].1.contains("the game samples this texture as a Plane, the file is a Cube"), "{cube:?}");
    assert!(check(&of(vec![plane.clone(), normal]), Shape::Plane, None).is_empty());

    let none = check(&Uses::default(), Shape::Plane, None);
    assert_eq!(none.len(), 1);
    assert_eq!(none[0].0, Severity::Warning);
    assert!(none[0].1.contains("no reader of the port asks for it") && none[0].1.contains("known at run time only"));

    let mut logo = Use::of("plane", "launcher logo", Upload::Rgba8);
    logo.base_only = true;
    let base = check(&of(vec![logo, plane.clone()]), Shape::Plane, None);
    assert_eq!(base.len(), 1, "{base:?}");
    assert_eq!(base[0].0, Severity::Warning);
    assert!(base[0].1.contains("reads the base game's file alone"));

    let mut light = Use::of("plane", "local lights (projected texture array)", Upload::Array);
    light.stack = Stack::Level;
    let level = check(&of(vec![light]), Shape::Plane, None);
    assert_eq!(level.len(), 1);
    assert_eq!(level[0].0, Severity::Note);
    assert!(level[0].1.contains("accepted; ") && level[0].1.contains("known when the level loads"), "{level:?}");
}
