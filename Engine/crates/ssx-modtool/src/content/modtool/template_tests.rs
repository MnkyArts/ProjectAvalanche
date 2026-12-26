use std::path::{Path, PathBuf};

use super::{Template, new_package};

fn foreign(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for needle in ["Docs/", "§", "content.md", "scripting.md", "modding.md", "cargo run", "--example", "phase M"] {
        if text.contains(needle) {
            found.push(needle.to_string());
        }
    }
    let bytes = text.as_bytes();
    for (i, w) in bytes.windows(4).enumerate() {
        if w == b"0x82" && bytes.get(i + 4..i + 10).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) {
            found.push(text[i..i + 10].to_string());
        }
    }
    found
}

fn texts(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(text) = std::fs::read_to_string(&p) {
                out.push((p, text));
            }
        }
    }
    out
}

#[test]
fn templates_point_to_the_wiki_and_carry_no_development_notes() {
    let out = std::env::temp_dir().join(format!("ssx-template-texts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let made: Vec<Template> = super::TEMPLATES
        .iter()
        .filter(|t| !t.needs.data && !t.needs.drop && t.needs.programs.is_empty())
        .map(|t| t.template)
        .collect();
    let mut bad = Vec::new();
    for t in made {
        let root = new_package(&format!("t-{}", t.name()), t, &out, Path::new("")).unwrap();
        for (path, text) in texts(&root) {
            let f = foreign(&text);
            if !f.is_empty() {
                bad.push(format!("{}: {f:?}", path.display()));
            }
        }
    }
    let riders =
        [super::m3_templates::character_texts, super::m3_templates::gear_texts, super::m3_templates::board_texts];
    for texts in riders {
        for (path, text) in texts("t-rider") {
            let f = foreign(&text);
            if !f.is_empty() {
                bad.push(format!("{path}: {f:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn the_rider_templates_carry_the_strings_their_records_name() {
    let riders =
        [super::m3_templates::character_texts, super::m3_templates::gear_texts, super::m3_templates::board_texts];
    for texts in riders {
        let files = texts("t-rider");
        let strings = files.iter().find(|(p, _)| p == "strings/en.toml").map(|(_, t)| t.as_str()).unwrap();
        let table: toml::Table = toml::from_str(strings).unwrap();
        for (path, text) in &files {
            for line in text.lines().filter(|l| !l.starts_with('#')) {
                if let Some(at) = line.find("\"t-rider:string/") {
                    let key = line[at + 16..].split('"').next().unwrap();
                    assert!(table.contains_key(key), "{path}: {key} not in strings/en.toml");
                }
            }
        }
    }
}

#[test]
fn the_menu_template_is_level_two_and_passes_the_package_check() {
    let out = std::env::temp_dir().join(format!("ssx-menu-template-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let root = new_package("my-menu", Template::Menu, &out, Path::new("")).unwrap();
    let c = ssx_content::check::check_package(&root, &ssx_content::texture::Limits::default());
    let errors: Vec<String> = c.findings.iter().map(ToString::to_string).filter(|f| f.contains("error")).collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let m = c.manifest.as_ref().unwrap();
    assert_eq!(m.resource.api, 2);
    assert_eq!(m.scripts.client, ["client/init.luau"]);
    assert!(m.settings.contains_key("show_speed") && m.settings.contains_key("size"));
    assert_eq!(m.actions.len(), 1);
    assert_eq!((m.actions[0].id.as_str(), m.actions[0].key.as_deref()), ("reset_top", Some("num_0")));
    let defs = std::fs::read_to_string(root.join("types/ssx-api2-client.d.luau")).unwrap();
    assert!(defs.contains("declare ui: {") && defs.contains("declare extern type View with"));
    assert!(defs.contains("declare input: {") && defs.contains("\"onClientAction\""));
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn the_hook_templates_pass_the_package_check() {
    let out = std::env::temp_dir().join(format!("ssx-hook-templates-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let hooks = [
        (Template::TerrainShader, "shaders/ice.wgsl"),
        (Template::MidgroundShader, "shaders/dusk.wgsl"),
        (Template::ParticlesShader, "shaders/warm.wgsl"),
        (Template::PostShader, "shaders/grade.wgsl"),
        (Template::UiShader, "shaders/ice_ui.wgsl"),
        (Template::GhostShader, "shaders/ember.wgsl"),
        (Template::GeotagShader, "shaders/gold.wgsl"),
        (Template::RibbonShader, "shaders/pulse_trail.wgsl"),
        (Template::GlobeShader, "shaders/city_lights.wgsl"),
    ];
    for (t, hook) in hooks {
        let root = new_package(&format!("t-{}", t.name()), t, &out, Path::new("")).unwrap();
        let c = ssx_content::check::check_package(&root, &ssx_content::texture::Limits::default());
        let errors: Vec<String> = c.findings.iter().map(ToString::to_string).filter(|f| f.contains("error")).collect();
        assert!(errors.is_empty(), "{}: {errors:#?}", t.name());
        let m = c.manifest.as_ref().unwrap();
        assert_eq!(m.shaders.files, ["shaders/*.wgsl"], "{}: [shaders] declared", t.name());
        assert_eq!(m.shaders.ui.is_some(), t == Template::UiShader, "{}: [shaders] ui", t.name());
        assert_eq!(m.shaders.ribbon.is_some(), t == Template::RibbonShader, "{}: [shaders] ribbon", t.name());
        assert!(root.join(hook).is_file(), "{}: {hook}", t.name());
    }
    let _ = std::fs::remove_dir_all(&out);
}
