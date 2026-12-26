use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use ssx_content::check::{UNNAMEABLE, UNNAMED};
use ssx_content::hash::{ContentHash, ContentIndex};
use ssx_content::zip::{INDEX_FILE, PackFile, ZipLimits, write_zip};

use super::super::check::CheckOptions;
use super::{State, human_lines, json_document, tree};

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const MANIFEST: &str = "[resource]\nname = \"my-pack\"\nversion = \"0.1.0\"\napi = 1\n[add]\n\
                        \"texture/a\" = \"textures/a.png\"\n\"anim/clip\" = \"anims/clip.toml\"\n\
                        [files]\ninclude = [\"extra/*.bin\"]\n";

fn package(root: &Path) -> Vec<(String, Vec<u8>)> {
    let files: Vec<(&str, &[u8])> = vec![
        ("resource.toml", MANIFEST.as_bytes()),
        ("textures/a.png", &b"not a PNG: \"quoted\", with: colons\nand a line break"[..]),
        ("textures/textures.toml", &b"# no settings\n"[..]),
        ("anims/clip.toml", &b"[anim]\ngltf = \"anims/clip.gltf\"\n"[..]),
        ("anims/clip.gltf", &b"{}"[..]),
        ("extra/data.bin", &b"\x00\x01"[..]),
        ("strings/en.toml", &b"hello = \"a string\"\n"[..]),
        ("README.md", &b"# my pack\n"[..]),
        ("types/api.d.luau", &b"-- definitions\n"[..]),
        ("notes/stray.txt", &b"named by nothing\n"[..]),
        ("bad name \u{fc}.txt", &b"a name packages cannot use\n"[..]),
    ];
    let mut out = Vec::new();
    for (name, bytes) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        out.push((name.to_string(), bytes.to_vec()));
    }
    out
}

fn options<'a>(data: &'a Path, app: &'a Path) -> CheckOptions<'a> {
    CheckOptions {
        data,
        app_dir: app,
        with: &[],
        texture_limits: ssx_content::texture::Limits::default(),
        shader_check: None,
        script_check: None,
        map_check: None,
        dlc: None,
    }
}

fn entry<'a>(doc: &'a Value, path: &str) -> &'a Value {
    doc["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"] == path)
        .unwrap_or_else(|| panic!("no {path}: {doc:#}"))
}

fn fields(doc: &Value, path: &str, want: &Value) -> Value {
    let e = entry(doc, path);
    let keys = want.as_object().unwrap().keys();
    Value::Object(keys.map(|k| (k.clone(), e[k.as_str()].clone())).collect())
}

#[test]
fn every_entry_is_listed_as_the_check_reads_it() {
    let t = Dir(std::env::temp_dir().join(format!("ssx tree \u{fc}-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&t.0);
    let (root, data, app) = (t.0.join("my pack"), t.0.join("data"), t.0.join("app"));
    std::fs::create_dir_all(&data).unwrap();
    let files = package(&root);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/etc/passwd", root.join("textures/link.png")).unwrap();
        std::fs::write(root.join("we\"ird:\nname.txt"), b"x").unwrap();
    }
    let opts = options(&data, &app);
    let tr = tree(&root, &opts).unwrap();
    let doc: Value = serde_json::from_str(&json_document(&root, &tr).unwrap()).unwrap();
    assert_eq!(doc["version"], 1);
    assert_eq!(doc["package"].as_str(), root.to_str());
    assert_eq!(doc["namespace"], "my-pack");
    assert!(doc["archive"].is_null());
    assert!(doc["counts"]["error"].as_u64().unwrap() >= 1, "{doc:#}");
    assert_eq!(doc["counts"]["error"].as_u64(), Some(tr.report.checked.errors() as u64));

    let want = json!({"kind": "texture", "id": "my-pack:texture/a", "id_source": "resource.toml:6", "role": "entry",
                      "part_of": null, "state": "file", "problem": null, "bytes": files[1].1.len()});
    assert_eq!(fields(&doc, "textures/a.png", &want), want);
    assert_eq!(entry(&doc, "textures/a.png")["named_by"].as_array().map(Vec::len), Some(1));
    let want = json!({"kind": "anim", "id": null, "id_source": "anims/clip.toml:2", "role": "part",
                      "part_of": "my-pack:anim/clip", "state": "file", "problem": null});
    assert_eq!(fields(&doc, "anims/clip.gltf", &want), want);
    let want = json!({"kind": "anim", "id": "my-pack:anim/clip", "id_source": "resource.toml:7", "role": "entry"});
    assert_eq!(fields(&doc, "anims/clip.toml", &want), want);
    let want = json!({"kind": "files.include", "id": null, "role": "pattern", "part_of": null, "problem": null});
    assert_eq!(fields(&doc, "extra/data.bin", &want), want);
    assert!(entry(&doc, "extra/data.bin")["id_source"].as_str().unwrap().starts_with("resource.toml:"));
    for (path, kind) in [
        ("resource.toml", "manifest"),
        ("textures/textures.toml", "texture-settings"),
        ("strings/en.toml", "string-table"),
        ("README.md", "document"),
        ("types/api.d.luau", "definitions"),
    ] {
        let want = json!({"kind": kind, "id": null, "id_source": "rule", "role": "rule", "problem": null});
        assert_eq!(fields(&doc, path, &want), want);
    }
    let want = json!({"kind": null, "id": null, "id_source": null, "role": null, "part_of": null, "state": "file",
                      "problem": UNNAMED, "named_by": []});
    assert_eq!(fields(&doc, "notes/stray.txt", &want), want);
    let want = json!({"kind": null, "state": "folder", "problem": null, "bytes": null});
    assert_eq!(fields(&doc, "textures", &want), want);
    let want = json!({"kind": null, "state": "refused", "problem": UNNAMEABLE, "bytes": null});
    assert_eq!(fields(&doc, "bad name \u{fc}.txt", &want), want);
    #[cfg(unix)]
    {
        let link = entry(&doc, "textures/link.png");
        assert_eq!(link["state"], "link");
        assert_eq!(link["problem"], "a link (packages hold files and folders only)");
        let want = json!({"state": "refused", "problem": UNNAMEABLE});
        assert_eq!(fields(&doc, "we\"ird:\nname.txt", &want), want);
    }
    assert_eq!(doc["more_refused"], 0);
    let lines = human_lines(&tr);
    let a_line = "textures/a.png [file] texture my-pack:texture/a (entry resource.toml:6)";
    assert!(lines.iter().any(|l| l.starts_with(a_line)), "{lines:#?}");
    assert!(lines.iter().any(|l| l == "README.md [file] document (rule), 10 bytes"), "{lines:#?}");
    #[cfg(unix)]
    assert!(lines.iter().any(|l| l.starts_with("we\"ird:\\nname.txt [refused]: a name packages")), "{lines:#?}");
    assert!(lines.last().unwrap().starts_with("check: "));
    assert_eq!(tr.entries.iter().filter(|e| e.state == State::Refused).count(), if cfg!(unix) { 2 } else { 1 });

    let packed: Vec<(String, Vec<u8>)> = files.iter().filter(|(n, _)| !n.contains(' ')).cloned().collect();
    let mut index = ContentIndex::default();
    for (n, b) in &packed {
        index.entries.insert(n.clone(), (b.len() as u64, ContentHash::of(b)));
    }
    let mut rows: Vec<(String, Vec<u8>)> = packed.iter().map(|(n, b)| (format!("my-pack/{n}"), b.clone())).collect();
    rows.push((format!("my-pack/{INDEX_FILE}"), index.to_tsv().into_bytes()));
    rows.sort();
    let mut zip = Vec::new();
    write_zip(&mut zip, rows.into_iter().map(|(name, bytes)| Ok(PackFile { name, bytes })), &ZipLimits::default())
        .unwrap();
    let zip_path = t.0.join("my pack \u{fc}.zip");
    std::fs::write(&zip_path, zip).unwrap();
    let tz = tree(&zip_path, &opts).unwrap();
    let doc: Value = serde_json::from_str(&json_document(&zip_path, &tz).unwrap()).unwrap();
    assert_eq!(doc["package"].as_str(), zip_path.to_str());
    assert_eq!(doc["archive"]["index"], "matches");
    let want = json!({"id": "my-pack:texture/a", "id_source": "my-pack/resource.toml:6", "state": "file"});
    assert_eq!(fields(&doc, "my-pack/textures/a.png", &want), want);
    assert_eq!(entry(&doc, "my-pack/anims/clip.gltf")["id_source"], "my-pack/anims/clip.toml:2");
    let want = json!({"kind": "index", "id_source": "rule", "state": "file", "problem": null});
    assert_eq!(fields(&doc, &format!("my-pack/{INDEX_FILE}"), &want), want);
    assert!(doc["entries"].as_array().unwrap().iter().all(|e| e["path"].as_str().unwrap().starts_with("my-pack/")));
    assert!(tz.report.checked.tree.is_none());
}
