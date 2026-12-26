use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::*;
use crate::mods_index::hex;
use crate::mods_plan::{self, Installed};
use crate::mods_record::{Record, Records};
use crate::update::download::{self, Answer, Source};
use ssx_modindex::{Asset, Changes, Checked, ExtraRef, Extras, Links, Media, Online, Owner, ProjectType, Repo};

struct MapSource(BTreeMap<String, Vec<u8>>);

impl Source for MapSource {
    fn get(&self, url: &str) -> Result<Answer, String> {
        let bytes = self.0.get(url).ok_or_else(|| format!("{url}: no answer"))?.clone();
        Ok(Answer {
            status: 200,
            final_url: url.to_string(),
            length: Some(bytes.len() as u64),
            body: Box::new(std::io::Cursor::new(bytes)),
        })
    }
}

struct OffGitHub {
    bytes: Vec<u8>,
    final_url: String,
}

impl Source for OffGitHub {
    fn get(&self, _url: &str) -> Result<Answer, String> {
        Ok(Answer {
            status: 200,
            final_url: self.final_url.clone(),
            length: Some(self.bytes.len() as u64),
            body: Box::new(std::io::Cursor::new(self.bytes.clone())),
        })
    }
}

struct NoMedia;

impl crate::mods_index::Http for NoMedia {
    fn get(&self, url: &str, _max: u64) -> Result<Vec<u8>, String> {
        Err(format!("{url}: no answer"))
    }
}

struct Missing;

impl Source for Missing {
    fn get(&self, _url: &str) -> Result<Answer, String> {
        Ok(Answer {
            status: 404,
            final_url: "https://github.com/x/y".into(),
            length: None,
            body: Box::new(std::io::empty()),
        })
    }
}

fn files(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(root: &Path, at: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for entry in std::fs::read_dir(at).expect("readable").flatten() {
            let path = entry.path();
            let rel = path.strip_prefix(root).expect("below").to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.push((rel, std::fs::read(&path).expect("read")));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn package(root: &Path, name: &str, version: &str) -> Vec<u8> {
    use ssx_modtool::content::modtool::{Template, new_package};
    let dir = new_package(name, Template::Shader, root, Path::new("")).expect("the template");
    let manifest = dir.join(ssx_content::manifest::MANIFEST_FILE);
    let text = std::fs::read_to_string(&manifest).expect("the manifest");
    let text = text.replace("version = \"0.1.0\"", &format!("version = \"{version}\""));
    std::fs::write(&manifest, text).expect("the manifest written");
    let packs = files(&dir).into_iter().map(|(name, bytes)| Ok(ssx_content::zip::PackFile { name, bytes }));
    let mut out = Vec::new();
    ssx_content::zip::write_zip(&mut out, packs, &Default::default()).expect("packed");
    out
}

fn index_version(name: &str, version: &str, zip: &[u8], requires: &[(&str, &str)]) -> ssx_modindex::Version {
    ssx_modindex::Version {
        version: version.to_string(),
        channel: Channel::Release,
        api: 1,
        date: "2026-12-01T00:00:00Z".to_string(),
        asset: Asset {
            url: format!("https://github.com/someone/{name}/releases/download/v{version}/{name}-{version}.zip"),
            size: zip.len() as u64,
            sha256: Sha256::digest(zip).into(),
        },
        contains: Vec::new(),
        online: Online::Looks,
        needs: Vec::new(),
        requires: requires
            .iter()
            .map(|(n, r)| ssx_modindex::Requires { name: n.to_string(), range: r.to_string() })
            .collect(),
        changes: Changes { replaces: 0, adds: 0, patches: 0 },
        checked: Checked { with: "0.4.0".to_string(), warnings: 0 },
        downloads: 1,
    }
}

fn project(name: &str, versions: Vec<ssx_modindex::Version>) -> ssx_modindex::Project {
    ssx_modindex::Project {
        name: name.to_string(),
        kind: ProjectType::Mod,
        title: name.to_string(),
        summary: "s".to_string(),
        description: String::new(),
        authors: vec!["a".to_string()],
        repo: Repo {
            id: 1000 + name.len() as u64,
            full_name: format!("someone/{name}"),
            default_branch: "main".to_string(),
        },
        owner: Owner { login: "someone".to_string(), id: 2 },
        categories: Vec::new(),
        licence: None,
        downloads: 1,
        published: "2026-12-01T00:00:00Z".to_string(),
        updated: "2026-12-01T00:00:00Z".to_string(),
        icon: None,
        gallery: Vec::new(),
        links: Links::default(),
        versions,
    }
}

fn loaded(projects: Vec<ssx_modindex::Project>) -> Loaded {
    Loaded {
        index: ssx_modindex::Index {
            generated: "2026-12-01T00:00:00Z".to_string(),
            checker: "0.4.0".to_string(),
            projects,
            extras: Extras {
                site: ExtraRef { file: "site-a.json".into(), sha256: [0; 32] },
                refused: ExtraRef { file: "refused-a.json".into(), sha256: [0; 32] },
            },
        },
        addresses: crate::mods_index::Addresses {
            index: "https://example.invalid/index.json".into(),
            signature: "https://example.invalid/index.json.sig".into(),
            media: "https://example.invalid/media/".into(),
            key: [0; 32],
        },
        site: None,
        site_note: None,
    }
}

fn place(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("launcher-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the test's folder");
    dir
}

#[test]
fn a_set_with_one_failing_member_installs_nothing() {
    let root = place("modbrowse-fail");
    let (core, board) =
        (package(&root.join("src"), "neon-core", "1.0.0"), package(&root.join("src"), "neon-board", "1.2.0"));
    let index = loaded(vec![
        project("neon-core", vec![index_version("neon-core", "1.0.0", &core, &[])]),
        project("neon-board", vec![index_version("neon-board", "1.2.0", &board, &[("neon-core", ">= 1.0")])]),
    ]);
    let plan = mods_plan::resolve(
        &index.index,
        index.index.project("neon-board").unwrap(),
        &index.index.project("neon-board").unwrap().versions[0],
        &Installed::default(),
    )
    .expect("resolved");
    assert_eq!(plan.items.iter().map(|i| i.project.as_str()).collect::<Vec<_>>(), ["neon-core", "neon-board"]);
    let mut answers = BTreeMap::new();
    for item in &plan.items {
        let bytes = if item.project == "neon-core" { core.clone() } else { board.clone() };
        answers.insert(item.version.asset.url.clone(), bytes);
    }
    let board_url = plan.items[1].version.asset.url.clone();
    let mut tampered = answers[&board_url].clone();
    tampered[20] ^= 0xff;
    answers.insert(board_url, tampered);
    let app = root.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let progress = std::sync::Arc::new(std::sync::Mutex::new(Progress::default()));
    let outcome =
        run_install((&MapSource(answers), &NoMedia), &app, &index, &plan, &progress, &eframe::egui::Context::default());
    match outcome {
        Outcome::Failed(e) => assert!(e.contains("neon-board") && e.contains("SHA-256"), "{e}"),
        Outcome::Done(lines) => panic!("installed a tampered file: {lines:?}"),
    }
    assert!(!app.join("Mods").exists(), "nothing was installed: {:?}", files(&app));
    assert_eq!(Records::read(&app).0, Records::default(), "and nothing was recorded");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_set_installs_in_dependency_order_and_is_recorded() {
    let root = place("modbrowse-good");
    let (core, board) =
        (package(&root.join("src"), "neon-core", "1.0.0"), package(&root.join("src"), "neon-board", "1.2.0"));
    let index = loaded(vec![
        project("neon-core", vec![index_version("neon-core", "1.0.0", &core, &[])]),
        project("neon-board", vec![index_version("neon-board", "1.2.0", &board, &[("neon-core", ">= 1.0")])]),
    ]);
    let p = index.index.project("neon-board").unwrap();
    let plan = mods_plan::resolve(&index.index, p, &p.versions[0], &Installed::default()).expect("resolved");
    let mut answers = BTreeMap::new();
    for item in &plan.items {
        let bytes = if item.project == "neon-core" { core.clone() } else { board.clone() };
        answers.insert(item.version.asset.url.clone(), bytes);
    }
    let app = root.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let progress = std::sync::Arc::new(std::sync::Mutex::new(Progress::default()));
    let outcome =
        run_install((&MapSource(answers), &NoMedia), &app, &index, &plan, &progress, &eframe::egui::Context::default());
    let lines = match outcome {
        Outcome::Done(lines) => lines,
        Outcome::Failed(e) => panic!("{e}"),
    };
    assert!(lines.iter().any(|l| l.contains("2 packages installed")), "{lines:?}");
    assert!(app.join("Mods/neon-core/resource.toml").is_file() && app.join("Mods/neon-board/resource.toml").is_file());
    let list = std::fs::read_to_string(app.join("mods.toml")).expect("the list");
    assert!(list.contains("neon-core") && list.contains("neon-board"));
    let (records, why) = Records::read(&app);
    assert_eq!(why, None);
    let board_record = records.get("neon-board").expect("the board's origin");
    assert_eq!(board_record.repo_id, index.index.project("neon-board").unwrap().repo.id);
    assert_eq!(board_record.sha256, hex(&Sha256::digest(&board)));
    assert_eq!((board_record.version.as_str(), board_record.channel.as_str()), ("1.2.0", "release"));
    assert_eq!(board_record.folder, "neon-board", "the folder the install made");
    assert!(app.join("Mods").join(&board_record.folder).is_dir());
    assert!(records.get("neon-core").is_some());
    assert!(files(&app).iter().all(|(p, _)| !p.starts_with(".mods-index-")), "{:?}", files(&app));
    let _ = std::fs::remove_dir_all(&root);
}

struct MediaMap(BTreeMap<String, Vec<u8>>);

impl crate::mods_index::Http for MediaMap {
    fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        let bytes = self.0.get(url).ok_or_else(|| format!("{url}: no answer"))?;
        if bytes.len() as u64 > max {
            return Err(format!("{url}: larger than {max} bytes"));
        }
        Ok(bytes.clone())
    }
}

#[test]
fn an_install_keeps_the_icons_of_what_it_recorded() {
    use crate::mod_icons::{self, Kept};
    let root = place("modbrowse-icons");
    let (core, board) =
        (package(&root.join("src"), "neon-core", "1.0.0"), package(&root.join("src"), "neon-board", "1.2.0"));
    let icon = crate::mod_icons::tests::webp(32, 32);
    let board_icon = crate::mod_icons::tests::media_of(&icon, 32, 32);
    let core_icon = Media { file: format!("{}.webp", "c".repeat(64)), width: 32, height: 32 };
    let mut board_project =
        project("neon-board", vec![index_version("neon-board", "1.2.0", &board, &[("neon-core", ">= 1.0")])]);
    board_project.icon = Some(board_icon.clone());
    let mut core_project = project("neon-core", vec![index_version("neon-core", "1.0.0", &core, &[])]);
    core_project.icon = Some(core_icon.clone());
    let index = loaded(vec![core_project, board_project]);
    let p = index.index.project("neon-board").unwrap();
    let plan = mods_plan::resolve(&index.index, p, &p.versions[0], &Installed::default()).expect("resolved");
    let mut answers = BTreeMap::new();
    for item in &plan.items {
        let bytes = if item.project == "neon-core" { core.clone() } else { board.clone() };
        answers.insert(item.version.asset.url.clone(), bytes);
    }
    let media = MediaMap(BTreeMap::from([(index.addresses.media_url(&board_icon.file), icon.clone())]));
    let app = root.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let progress = std::sync::Arc::new(std::sync::Mutex::new(Progress::default()));
    let ctx = eframe::egui::Context::default();
    let lines = match run_install((&MapSource(answers), &media), &app, &index, &plan, &progress, &ctx) {
        Outcome::Done(lines) => lines,
        Outcome::Failed(e) => panic!("{e}"),
    };
    assert!(lines.iter().any(|l| l.contains("2 packages installed")), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("the icon of \"neon-core\" is not kept")), "{lines:?}");
    let (kept, note) = Kept::read(&app);
    assert_eq!(note, None);
    let board_id = index.index.project("neon-board").unwrap().repo.id;
    assert_eq!(kept.get(board_id), Some(&board_icon));
    assert_eq!(kept.get(index.index.project("neon-core").unwrap().repo.id), None);
    let picture = mod_icons::load(&app, &board_icon).expect("the kept icon reads back");
    assert_eq!((picture.width, picture.height), (32, 32));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_package_that_names_itself_otherwise_installs_nothing() {
    let root = place("modbrowse-other");
    let other = package(&root.join("src"), "other-pack", "1.2.0");
    let index = loaded(vec![project("neon-board", vec![index_version("neon-board", "1.2.0", &other, &[])])]);
    let p = index.index.project("neon-board").unwrap();
    let plan = mods_plan::resolve(&index.index, p, &p.versions[0], &Installed::default()).expect("resolved");
    let mut answers = BTreeMap::new();
    answers.insert(plan.items[0].version.asset.url.clone(), other);
    let app = root.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let progress = std::sync::Arc::new(std::sync::Mutex::new(Progress::default()));
    match run_install(
        (&MapSource(answers), &NoMedia),
        &app,
        &index,
        &plan,
        &progress,
        &eframe::egui::Context::default(),
    ) {
        Outcome::Failed(e) => assert!(e.contains("other-pack") && e.contains("nothing was installed"), "{e}"),
        Outcome::Done(lines) => panic!("installed another package: {lines:?}"),
    }
    assert!(!app.join("Mods").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_download_must_have_the_indexs_size_bytes_and_sha256_and_come_from_github() {
    let dir = place("modbrowse-download");
    let bytes = b"a package's bytes".to_vec();
    let sha: [u8; 32] = Sha256::digest(&bytes).into();
    let progress = std::sync::Arc::new(std::sync::Mutex::new(Progress::default()));
    let ctx = eframe::egui::Context::default();
    let url = "https://github.com/someone/neon-board/releases/download/v1.0.0/a.zip";
    let mut answers = BTreeMap::new();
    answers.insert(url.to_string(), bytes.clone());
    let source = MapSource(answers);
    let wanted = |size: u64, sha: [u8; 32], cap: u64, file: &'static str| download::Wanted {
        url,
        size,
        sha256: sha,
        cap,
        dir: &dir,
        file,
    };
    let path =
        download::fetch_checked(&source, wanted(bytes.len() as u64, sha, MOD_MAX_BYTES, "a.zip"), &progress, &ctx)
            .expect("the file");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(
        download::fetch_checked(&source, wanted(bytes.len() as u64 + 1, sha, MOD_MAX_BYTES, "b.zip"), &progress, &ctx)
            .is_err()
    );
    let mut changed = sha;
    changed[0] ^= 1;
    let e =
        download::fetch_checked(&source, wanted(bytes.len() as u64, changed, MOD_MAX_BYTES, "c.zip"), &progress, &ctx)
            .expect_err("refused");
    assert!(e.contains("SHA-256"), "{e}");
    let off = OffGitHub { bytes: bytes.clone(), final_url: "https://example.com/a.zip".into() };
    let e = download::fetch_checked(&off, wanted(bytes.len() as u64, sha, MOD_MAX_BYTES, "d.zip"), &progress, &ctx)
        .expect_err("refused");
    assert!(e.contains("unexpected host"), "{e}");
    assert!(download::fetch_checked(&source, wanted(bytes.len() as u64, sha, 4, "e.zip"), &progress, &ctx).is_err());
    assert!(download::fetch_checked(&Missing, wanted(1, sha, MOD_MAX_BYTES, "f.zip"), &progress, &ctx).is_err());
    let left = files(&dir);
    assert_eq!(left.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["a.zip"], "{left:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_update_is_offered_only_for_the_folder_the_index_installed_on_its_channel() {
    let old = ssx_modindex::Version {
        version: "1.0.0".into(),
        channel: Channel::Release,
        asset: Asset {
            url: "https://github.com/someone/neon-board/releases/download/v1.0.0/a.zip".into(),
            size: 10,
            sha256: [1; 32],
        },
        ..index_version("neon-board", "1.0.0", b"x", &[])
    };
    let new = ssx_modindex::Version { version: "1.1.0".into(), ..old.clone() };
    let beta = ssx_modindex::Version { version: "1.2.0".into(), channel: Channel::Beta, ..old.clone() };
    let listed = project("neon-board", vec![beta.clone(), new.clone(), old.clone()]);
    let record = Record {
        folder: "neon-board".into(),
        name: "neon-board".into(),
        repo_id: listed.repo.id,
        repo: listed.repo.full_name.clone(),
        version: "1.0.0".into(),
        sha256: "ab".repeat(32),
        channel: "release".into(),
    };
    let mut browse = Browse { loaded: Some(loaded(vec![listed.clone()])), ..Browse::default() };
    let at = |v: &str| Some(("neon-board", v.parse::<ssx_content::version::Version>().expect("a version")));
    assert_eq!(browse.offer(&listed, &record, at("1.0.0")).map(|v| v.version.as_str()), Some("1.1.0"));
    browse.set_channel("neon-board", Channel::Beta);
    assert_eq!(browse.follow(&listed, Some(&record)), Channel::Beta);
    assert_eq!(browse.offer(&listed, &record, at("1.0.0")).map(|v| v.version.as_str()), Some("1.2.0"));
    assert_eq!(browse.offer(&listed, &record, at("1.1.0")), None);
    assert_eq!(browse.offer(&listed, &record, Some(("other-pack", at("1.0.0").unwrap().1))), None);
    assert_eq!(browse.offer(&listed, &record, None), None);
    let mut other = listed.clone();
    other.repo.id += 1;
    browse.loaded = Some(loaded(vec![other.clone()]));
    assert_eq!(browse.offer(&other, &record, at("1.0.0")), None);
    let mut installed_newest = record.clone();
    installed_newest.version = "1.1.0".into();
    browse.loaded = Some(loaded(vec![listed.clone()]));
    browse.set_channel("neon-board", Channel::Release);
    assert_eq!(browse.offer(&listed, &installed_newest, at("1.1.0")), None);
    let beta_only = project("neon-board", vec![beta.clone()]);
    assert_eq!(browse.offer(&beta_only, &record, at("1.0.0")), None);
    browse.channel.remove("neon-board");
    let mut beta_record = record.clone();
    beta_record.channel = "beta".into();
    assert_eq!(browse.offer(&beta_only, &beta_record, at("1.0.0")).map(|v| v.version.as_str()), Some("1.2.0"));
}

#[cfg(ssx_mods_test_registry)]
#[test]
fn the_test_registry_serves_a_release_asset_from_its_own_dl_folder() {
    let base = "http://127.0.0.1:8765/";
    let url = "https://github.com/avalancetest/neon-board/releases/download/v1.2.0/neon-board-1.2.0.zip";
    assert_eq!(
        download::test_registry_url(base, url).expect("mapped"),
        "http://127.0.0.1:8765/dl/avalancetest/neon-board/releases/download/v1.2.0/neon-board-1.2.0.zip"
    );
    assert!(download::test_registry_url(base, "http://github.com/x/y").is_err(), "not a GitHub asset");
    assert!(download::test_registry_url(base, "https://example.com/x").is_err());
    let source = download::AnySource::Test { base: base.to_string() };
    source
        .check_final("http://127.0.0.1:8765/dl/avalancetest/neon-board/releases/download/v1.2.0/a.zip")
        .expect("under the registry");
    assert!(source.check_final("http://127.0.0.1:9999/x").is_err(), "another port");
    assert!(source.check_final("https://github.com/x").is_err(), "GitHub is not this registry");
    assert!(download::Github.check_final("https://github.com/x").is_ok());
    assert!(download::Github.check_final("http://127.0.0.1:8765/x").is_err());
}

#[test]
fn sizes_and_the_number_of_packages_read_as_a_person_says_them() {
    assert_eq!(size_text(0), "0.0 kB");
    assert_eq!(size_text(22), "0.0 kB");
    assert_eq!(size_text(1_828), "1.8 kB", "a package under 0.05 MB is not 0.0 MB");
    assert_eq!(size_text(9_999), "10.0 kB", "still one decimal under 10 kB");
    assert_eq!(size_text(10_000), "10 kB");
    assert_eq!(size_text(48_600), "49 kB");
    assert_eq!(size_text(999_999), "1.0 MB", "a kB figure rounds to 1000: the MB is read instead");
    assert_eq!(size_text(1_000_000), "1.0 MB");
    assert_eq!(size_text(2_540_000), "2.5 MB");
    assert_eq!(more_packages(1), "1 more package comes with it, in dependency order.", "one package is not packages");
    assert_eq!(more_packages(2), "2 more packages come with it, in dependency order.");
    assert_eq!(more_packages(12), "12 more packages come with it, in dependency order.");
    let version = index_version("neon-board", "1.2.0", b"x", &[]);
    assert_eq!(needs_of(&version), "nothing that runs on your computer");
    let with = index_version("neon-board", "1.2.0", b"x", &[]);
    let mut with = with;
    with.needs = vec![ssx_modindex::Need::ClientScripts];
    assert_eq!(needs_of(&with), "client scripts (its own code runs in the game)");
    assert!(!needs_of(&with).contains("no scripts"), "the line never contradicts what the package contains");
}

#[test]
fn a_manifest_only_package_installs() {
    let root = place("modbrowse-manifest-only");
    let manifest = "[resource]\nname = \"neon-core\"\nversion = \"1.0.0\"\ntitle = \"Neon core\"\n\
                    authors = [\"Your Name\"]\ndescription = \"s\"\napi = 1\n";
    let packs = [Ok(ssx_content::zip::PackFile { name: "resource.toml".into(), bytes: manifest.as_bytes().to_vec() })];
    let mut zip_bytes = Vec::new();
    ssx_content::zip::write_zip(&mut zip_bytes, packs, &Default::default()).expect("packed");
    let zip = root.join("neon-core.zip");
    std::fs::write(&zip, &zip_bytes).expect("written");
    let app = root.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let done = mod_list::install_now(&zip, &app, false).map_err(|e| format!("{e:?}")).expect("installed");
    assert_eq!(done.folder, "neon-core");
    assert!(app.join("Mods/neon-core/resource.toml").is_file());
    let _ = std::fs::remove_dir_all(&root);
}
