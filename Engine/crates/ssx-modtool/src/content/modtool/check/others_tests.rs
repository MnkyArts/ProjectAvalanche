use std::path::{Path, PathBuf};

use ssx_content::install::{CHECK_PREFIX, REPLACED_PREFIX, STAGING_PREFIX};

use super::{CheckOptions, check, other_packages};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("ssx check others {name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn package(dir: &Path, name: &str, version: &str, extra: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let manifest = format!("[resource]\nname = \"{name}\"\nversion = \"{version}\"\napi = 1\n{extra}");
    std::fs::write(dir.join("resource.toml"), manifest).unwrap();
}

#[test]
fn requirements_are_not_met_by_the_installers_hidden_folders() {
    let t = Dir::new("staging");
    let (data, app) = (t.0.join("data"), t.0.join("app"));
    std::fs::create_dir_all(&data).unwrap();
    let mods = app.join("Mods");
    package(&mods.join("dep"), "dep", "1.0.0", "");
    package(&mods.join(format!("{STAGING_PREFIX}41")), "staged", "1.0.0", "");
    package(&mods.join(format!("{REPLACED_PREFIX}old-{STAGING_PREFIX}40")), "old", "1.0.0", "");
    package(&mods.join(format!("{CHECK_PREFIX}39")), "checked", "1.0.0", "");
    let with = [t.0.join("dev")];
    package(&with[0], "dev", "1.0.0", "");
    let opts = CheckOptions {
        data: &data,
        app_dir: &app,
        with: &with,
        texture_limits: ssx_content::texture::Limits::default(),
        shader_check: None,
        script_check: None,
        map_check: None,
        dlc: None,
    };

    let mut c = ssx_content::check::Checked::default();
    let found: Vec<String> = other_packages(&mut c, &opts).into_keys().collect();
    assert_eq!(found, ["dep", "dev"]);
    assert!(c.findings.is_empty(), "{:?}", c.findings);
    assert_eq!(super::super::tricks::other_dirs(&app, &with), [mods.join("dep"), with[0].clone()]);

    let requires = "[dependencies]\nrequire = [\"dep\", \"dev\", \"staged\", \"old\", \"checked\"]\n";
    package(&t.0.join("my-pack"), "my-pack", "0.1.0", requires);
    let report = check(&t.0.join("my-pack"), &opts).unwrap();
    let unmet: Vec<(&str, usize, usize, &str)> = report
        .checked
        .findings
        .iter()
        .filter(|f| f.message.as_str().starts_with("requires "))
        .map(|f| (f.file.as_str(), f.line, f.column, f.message.as_str()))
        .collect();
    let line = |name: &str| format!("requires {name}, which is neither installed nor given with --with");
    let want = [(line("staged"), 26), (line("old"), 36), (line("checked"), 43)];
    assert_eq!(
        unmet,
        want.iter().map(|(m, col)| ("resource.toml", 6, *col, m.as_str())).collect::<Vec<_>>(),
        "{:?}",
        report.checked.findings
    );
}
