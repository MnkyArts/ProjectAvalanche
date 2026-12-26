use std::path::{Path, PathBuf};

use serde_json::Value;
use ssx_content::check::check_package;

use super::super::{Template, new_package};
use super::{Request, Use, run};

struct Temp(PathBuf);

impl Temp {
    fn new(tag: &str) -> Temp {
        let p = std::env::temp_dir().join(format!("ssx-model-info-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Temp(p)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn request(file: &Path, use_: Use) -> Request {
    Request { file: file.to_path_buf(), use_, big_root: PathBuf::from("/nonexistent"), face: None, gear_type: None }
}

fn checked(root: &Path, files: &[&str]) -> Vec<(String, String, u64, u64, String)> {
    let c = check_package(root, &ssx_content::texture::Limits::default());
    c.findings
        .iter()
        .filter(|f| files.contains(&f.file.as_str()))
        .map(|f| (f.severity.word().into(), f.file.clone(), f.line as u64, f.column as u64, f.message.to_string()))
        .collect()
}

fn found(doc: &Value, files: &[&str]) -> Vec<(String, String, u64, u64, String)> {
    let list = doc["findings"].as_array().unwrap();
    list.iter()
        .filter(|f| files.contains(&f["file"].as_str().unwrap()))
        .map(|f| {
            let s = |k: &str| f[k].as_str().unwrap().to_string();
            (s("severity"), s("file"), f["line"].as_u64().unwrap(), f["column"].as_u64().unwrap(), s("message"))
        })
        .collect()
}

fn prop_package(t: &Temp, object: Option<&str>) -> PathBuf {
    let root = new_package("my-props", Template::Prop, &t.0, Path::new("")).unwrap();
    if let Some(o) = object {
        std::fs::write(root.join("objects/prop.toml"), o).unwrap();
    }
    root
}

#[test]
fn the_static_use_gives_mod_checks_findings() {
    let t = Temp::new("static");
    let root = prop_package(&t, None);
    let file = root.join("models/prop.glb");
    let (doc, failed) = run(&request(&file, Use::Static));
    let files = ["models/prop.glb"];
    let want = checked(&root, &files);
    assert!(!want.is_empty() && !failed);
    assert_eq!(found(&doc, &files), want);
    assert_eq!(
        (doc["read"].as_bool(), doc["file"].as_str(), doc["manifest"].as_bool()),
        (Some(true), Some(files[0]), Some(true))
    );
    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(&file, &bytes[..bytes.len() - 40]).unwrap();
    let (doc, failed) = run(&request(&file, Use::Static));
    let want = checked(&root, &files);
    assert!(failed && want.iter().any(|f| f.0 == "error"));
    assert_eq!(found(&doc, &files), want);
    assert_eq!(doc["read"].as_bool(), Some(false));
}

#[test]
fn the_object_use_gives_mod_checks_fit() {
    let t = Temp::new("object");
    let object = "model = \"my-props:model/prop\"\nlod_thresholds = [0.02, 0.01]\n\n[materials]\n\
                  \"prop\" = \"my-props:material/prop\"\n\"ghost\" = \"my-props:material/prop\"\n";
    let root = prop_package(&t, Some(object));
    let (doc, failed) = run(&request(&root.join("models/prop.glb"), Use::Object));
    let files = ["models/prop.glb", "objects/prop.toml"];
    let want = checked(&root, &files);
    assert_eq!(want.iter().filter(|f| f.0 == "warning").count(), 2, "{want:#?}");
    assert_eq!(found(&doc, &files), want);
    assert!(!failed);
    assert_eq!(doc["objects"][0]["id"].as_str(), Some("my-props:object/prop"));
    assert_eq!(doc["materials"][0]["material"].as_str(), Some("my-props:material/prop"));
    std::fs::write(root.join("objects/prop.toml"), "lod_thresholds = []\n").unwrap();
    let (doc, failed) = run(&request(&root.join("models/prop.glb"), Use::Object));
    assert!(failed);
    let errors = found(&doc, &["resource.toml"]);
    assert!(errors[0].4.contains("no object.toml of the package names this file's model"), "{errors:#?}");
}

#[test]
fn the_map_use_gives_mod_checks_findings() {
    let t = Temp::new("map");
    let root = new_package("my-map", Template::Map, &t.0, Path::new("")).unwrap();
    let scene = root.join("maps/course.gltf");
    let files = ["maps/course.gltf", "maps/course.toml"];
    let (doc, failed) = run(&request(&scene, Use::Map));
    let want = checked(&root, &files);
    assert!(!failed && !want.is_empty(), "{want:#?}");
    assert_eq!(found(&doc, &files), want);
    let kinds: Vec<&str> = doc["nodes"].as_array().unwrap().iter().map(|n| n["kind"].as_str().unwrap()).collect();
    for k in ["terrain", "rail", "spawn", "checkpoint", "finish", "heli_path", "prop"] {
        assert!(kinds.contains(&k), "{k} in {kinds:?}");
    }
    assert_eq!(doc["maps"][0]["id"].as_str(), Some("my-map:map/course"));
    assert_eq!(doc["caps"]["spawns"]["value"].as_u64(), Some(1));
    let text = std::fs::read_to_string(&scene).unwrap().replacen("\"ava_type\":\"rail\"", "\"ava_type\":\"lava\"", 1);
    std::fs::write(&scene, text).unwrap();
    let (doc, failed) = run(&request(&scene, Use::Map));
    let want = checked(&root, &files);
    assert!(failed && want.iter().any(|f| f.0 == "error" && f.4.contains("node \"course/rail\"")), "{want:#?}");
    assert_eq!(found(&doc, &files), want);
    assert_eq!(doc["read"].as_bool(), Some(false));
}

#[test]
fn uses_the_port_has_and_has_not() {
    for u in Use::ALL {
        assert_eq!(Use::parse(u.name()), Ok(u));
    }
    assert!(Use::parse("rider").unwrap_err().contains("`character`"));
    assert!(Use::parse("prop").unwrap_err().contains("a map's prop is a node of its map's scene"));
    assert!(Use::parse("terrain").unwrap_err().contains("static, object, character, gear, board, map"));
}

#[test]
fn a_model_with_lods_and_collision_reads_node_by_node() {
    use ssx_content::model::Mesh;
    use ssx_content::model::collision::{CollisionTriangle, build};
    use ssx_content::model::write::{WriteModel, glb};
    let t = Temp::new("lods");
    let quad = |s: f32| Mesh {
        name: "q".into(),
        positions: vec![[0.0, 0.0, 0.0], [s, 0.0, 0.0], [s, s, 0.0], [0.0, s, 0.0]],
        indices: vec![0, 1, 2, 0, 2, 3],
        ..Mesh::default()
    };
    let (a, b) = (quad(1.0), quad(2.0));
    let tri = |z: f32, surface_id| CollisionTriangle {
        corners: [[0.0, 0.0, z], [1.0, 0.0, z], [0.0, 1.0, z]],
        surface_id,
        group: 0,
    };
    let (collision, _) = build(&[tri(0.0, 10), tri(1.0, 30)]);
    let w = WriteModel {
        name: "rock",
        lods: vec![vec![(&a, None)], vec![(&b, None)]],
        materials: vec![],
        collision: Some(&collision),
    };
    std::fs::write(t.0.join("rock.glb"), glb(&w).unwrap()).unwrap();
    let (doc, failed) = run(&request(&t.0.join("rock.glb"), Use::Static));
    assert!(!failed, "{:#?}", doc["findings"]);
    assert_eq!((doc["manifest"].as_bool(), doc["file"].as_str()), (Some(false), Some("rock.glb")));
    let nodes = doc["nodes"].as_array().unwrap();
    let row = |n: &Value| {
        (n["path"].as_str().unwrap().to_string(), n["kind"].as_str().unwrap().to_string(), n["lod"].as_u64())
    };
    let rows: Vec<_> = nodes.iter().map(row).collect();
    assert_eq!(rows[0], ("rock".into(), "mesh".into(), Some(0)));
    assert_eq!(rows[1], ("rock_lod1".into(), "mesh".into(), Some(1)));
    assert_eq!(rows[2], ("collision".into(), "collision".into(), None));
    assert!(rows[3].0.starts_with("collision/collision_rock_0") && rows[4].0.starts_with("collision/collision_wood_0"));
    assert_eq!(nodes[3]["surface"].as_str(), Some("rock"));
    assert_eq!(doc["lod"].as_array().unwrap().len(), 2);
    assert_eq!(doc["lod"][1]["nodes"][0].as_str(), Some("rock_lod1"));
    let col = doc["collision"].as_array().unwrap();
    assert_eq!(col.len(), 2);
    assert_eq!((col[0]["clusters"][0].as_u64(), col[1]["clusters"][0].as_u64()), (Some(0), Some(1)));
    assert_eq!(doc["clusters"][1]["surface"].as_str(), Some("wood"));
    for (name, c) in doc["caps"].as_object().unwrap() {
        let want = if c["value"].is_null() { None } else { Some(true) };
        assert_eq!(c["ok"].as_bool(), want, "{name}: {c}");
    }
    assert!(doc["caps"]["data_uri_bytes"]["value"].is_null());
    let held: u64 = doc["primitives"].as_array().unwrap().iter().map(|p| p["vertices"].as_u64().unwrap()).sum();
    assert_eq!((doc["lod"][0]["vertices"].as_u64(), doc["caps"]["vertices"]["value"].as_u64()), (Some(6), Some(held)));
    assert_eq!(held, 6 + 6 + 3 + 3);
}

#[test]
fn a_collision_primitive_lists_its_triangles_as_cluster_runs() {
    use ssx_content::model::Mesh;
    use ssx_content::model::collision::{CollisionTriangle, build};
    use ssx_content::model::write::{WriteModel, glb};
    let t = Temp::new("runs");
    let lod = Mesh {
        name: "q".into(),
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
        indices: vec![0, 1, 2],
        ..Mesh::default()
    };
    let tris: Vec<CollisionTriangle> = (0..300u16)
        .map(|k| {
            let z = f32::from(k);
            CollisionTriangle { corners: [[0.0, 0.0, z], [1.0, 0.0, z], [0.0, 1.0, z]], surface_id: 10, group: 0 }
        })
        .collect();
    let (mut collision, left_out) = build(&tris);
    assert_eq!(left_out, 0);
    let sizes: Vec<usize> = collision.clusters.iter().map(|c| c.triangles.len()).collect();
    assert_eq!(sizes, [85, 85, 85, 45]);
    let first = &mut collision.clusters[0];
    let edges = first.edges[0];
    first.triangles.insert(1, [0, 0, 1]);
    first.edges.insert(1, edges);
    let w = WriteModel { name: "rock", lods: vec![vec![(&lod, None)]], materials: vec![], collision: Some(&collision) };
    std::fs::write(t.0.join("rock.glb"), glb(&w).unwrap()).unwrap();
    let (doc, failed) = run(&request(&t.0.join("rock.glb"), Use::Static));
    assert!(!failed, "{:#?}", doc["findings"]);
    let col = doc["collision"].as_array().unwrap();
    assert_eq!(col.len(), 1);
    assert_eq!((col[0]["triangles"].as_u64(), col[0]["degenerate"].as_u64()), (Some(301), Some(1)));
    assert_eq!(col[0]["clusters"], serde_json::json!([0, 1, 2, 3]));
    assert_eq!(col[0]["runs"], serde_json::json!([[0, 1], [null, 1], [0, 84], [1, 85], [2, 85], [3, 45]]));
    for (k, c) in doc["clusters"].as_array().unwrap().iter().enumerate() {
        let of_k: u64 = col[0]["runs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r[0].as_u64() == Some(k as u64))
            .map(|r| r[1].as_u64().unwrap())
            .sum();
        assert_eq!(c["triangles"].as_u64(), Some(of_k), "cluster {k}");
    }
}

fn same_length(bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let at = bytes.windows(from.len()).position(|w| w == from.as_bytes()).expect("the text in the file");
    let mut out = bytes.to_vec();
    out[at..at + to.len()].copy_from_slice(to.as_bytes());
    out
}

#[test]
fn hostile_files_are_refused_with_the_readers_words() {
    use ssx_content::model::Mesh;
    use ssx_content::model::write::{WriteModel, glb};
    let t = Temp::new("hostile");
    let m = Mesh {
        name: "q".into(),
        positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        indices: vec![0, 1, 2],
        ..Mesh::default()
    };
    let good =
        glb(&WriteModel { name: "a", lods: vec![vec![(&m, None)]], materials: vec![], collision: None }).unwrap();
    let two = glb(&WriteModel {
        name: "a",
        lods: vec![vec![(&m, None)], vec![(&m, None)]],
        materials: vec![],
        collision: None,
    })
    .unwrap();
    std::fs::write(t.0.join("gap.glb"), same_length(&two, "\"a_lod1\"", "\"a_lod2\"")).unwrap();
    let (doc, failed) = run(&request(&t.0.join("gap.glb"), Use::Static));
    assert!(
        failed && doc["findings"][0]["message"].as_str().unwrap().contains("LOD 1 has no mesh while LOD 2 has"),
        "{doc}"
    );
    assert_eq!((doc["read"].as_bool(), doc["nodes"].as_array().unwrap().len()), (Some(false), 2));
    let wood = ssx_content::model::collision::CollisionTriangle {
        corners: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        surface_id: 30,
        group: 0,
    };
    let (collision, _) = ssx_content::model::collision::build(&[wood]);
    let with =
        glb(&WriteModel { name: "a", lods: vec![vec![(&m, None)]], materials: vec![], collision: Some(&collision) })
            .unwrap();
    let lava = same_length(&with, "\"ava_surface\":\"wood\"", "\"ava_surface\":\"lava\"");
    std::fs::write(t.0.join("lava.glb"), lava).unwrap();
    let (doc, failed) = run(&request(&t.0.join("lava.glb"), Use::Static));
    assert!(
        failed && doc["findings"][0]["message"].as_str().unwrap().contains("ava_surface \"lava\": not one of"),
        "{doc}"
    );
    assert_eq!(doc["read"].as_bool(), Some(false));
    std::fs::write(t.0.join("good.glb"), &good).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(t.0.join("good.glb"), t.0.join("link.glb")).unwrap();
        let (doc, failed) = run(&request(&t.0.join("link.glb"), Use::Static));
        assert!(failed, "{doc}");
        assert_eq!(doc["read"].as_bool(), Some(false));
    }
    std::fs::write(t.0.join("cut.glb"), &good[..good.len() / 2]).unwrap();
    let (doc, failed) = run(&request(&t.0.join("cut.glb"), Use::Static));
    assert!(failed && doc["nodes"].as_array().unwrap().is_empty(), "{doc}");
    let (doc, failed) = run(&request(&t.0.join("good.glb"), Use::Gear));
    assert!(
        failed
            && doc["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["message"].as_str().unwrap().contains("--gear-type"))
    );
    let mut req = request(&t.0.join("good.glb"), Use::Gear);
    req.gear_type = Some("board".into());
    assert!(run(&req).1);
}

#[test]
fn a_rider_file_is_bound_with_the_entries_that_name_it() {
    let text = r#"[resource]
name = "pkg"
version = "0.1.0"
api = 1

[add]
"board/neon" = { model = "models/neon.glb", data = "data/neon.toml" }
"board/alone" = "models/neon.glb"
"board/record" = "data/record.toml"
"board/other" = { model = "models/other.glb" }
"gear/neon_scarf" = { model = "models/neon.glb", data = "data/scarf.toml" }

[override]
"ssx:board/board_elise_default" = { model = "models/neon.glb" }
"#;
    let m = ssx_content::manifest::Manifest::parse(text, Path::new("resource.toml")).unwrap();
    let ids = |kind, rel| -> Vec<String> {
        super::uses::entries_naming(&m, kind, rel).iter().map(|i| i.as_str().to_string()).collect()
    };
    assert_eq!(
        ids(ssx_content::Kind::Board, "models/neon.glb"),
        ["pkg:board/alone", "pkg:board/neon", "ssx:board/board_elise_default"]
    );
    assert_eq!(ids(ssx_content::Kind::Gear, "models/neon.glb"), ["pkg:gear/neon_scarf"]);
    assert_eq!(ids(ssx_content::Kind::Board, "models/other.glb"), ["pkg:board/other"]);
    assert!(ids(ssx_content::Kind::Board, "data/record.toml").is_empty());
    assert!(ids(ssx_content::Kind::Character, "models/neon.glb").is_empty());
}
