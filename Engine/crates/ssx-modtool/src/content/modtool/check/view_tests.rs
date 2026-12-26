use std::path::PathBuf;

use ssx_content::check::Severity;

use super::{CheckOptions, check};

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn notes(name: &str, hook: &str) -> Vec<String> {
    let t = Dir(std::env::temp_dir().join(format!("ssx check view {name}-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&t.0);
    let (data, app, pkg) = (t.0.join("data"), t.0.join("app"), t.0.join(name));
    for d in [&data, &app, &pkg.join("materials"), &pkg.join("shaders")] {
        std::fs::create_dir_all(d).unwrap();
    }
    let manifest = format!(
        "[resource]\nname = \"{name}\"\nversion = \"1.0.0\"\napi = 1\n[shaders]\nfiles = [\"shaders/*.wgsl\"]\n\
         [add]\n\"material/suit\" = \"materials/suit.toml\"\n"
    );
    std::fs::write(pkg.join("resource.toml"), manifest).unwrap();
    let material = "family = \"character\"\neffect = \"player_apparel\"\nshader = \"shaders/suit.wgsl\"\n";
    std::fs::write(pkg.join("materials/suit.toml"), material).unwrap();
    std::fs::write(pkg.join("shaders/suit.wgsl"), hook).unwrap();
    let opts = CheckOptions {
        data: &data,
        app_dir: &app,
        with: &[],
        texture_limits: ssx_content::texture::Limits::default(),
        shader_check: None,
        script_check: None,
        map_check: None,
        dlc: None,
    };
    let report = check(&pkg, &opts).unwrap();
    report
        .checked
        .findings
        .iter()
        .filter(|f| f.severity == Severity::Note && f.file == "materials/suit.toml")
        .map(|f| f.message.as_str().to_string())
        .collect()
}

#[test]
fn a_character_hook_that_moves_the_vertices_is_noted_as_view() {
    let shell = ssx_content::shader::CHARACTER_IDENTITY;
    let tint = shell.split("fn vertex_offset").next().unwrap();
    let moved = notes("shell", shell);
    #[cfg(feature = "shader")]
    assert!(
        moved.len() == 1 && moved[0].starts_with("names a shader hook that moves the rider's vertices"),
        "{moved:?}"
    );
    #[cfg(not(feature = "shader"))]
    assert!(moved.is_empty(), "{moved:?}");
    let coloured = notes("tint", tint);
    assert!(coloured.is_empty(), "a surface hook alone is presentation: {coloured:?}");
}
