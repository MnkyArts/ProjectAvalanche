use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui;
use ssx_assets::content::GameContent;
use ssx_assets::content::mods::{self, EnabledEntry, EnabledList, ModFolder, ModsReport};
use ssx_content::install::InstallError;
use ssx_content::{ContentId, Layer, Registry};
use ssx_files::newer::Syntax;
use ssx_modtool::content::modtool;

use crate::jobs::Background;

pub struct Snapshot {
    pub list: Result<EnabledList, String>,
    pub newer: bool,
    pub rows: Vec<ModFolder>,
    pub report: Option<ModsReport>,
    pub unknown: Vec<(String, ContentId)>,
    pub base: bool,
    pub records: crate::mods_record::Records,
    pub record_note: Option<String>,
    pub seconds: f64,
}

pub enum Confirm {
    Remove { folder: String, title: String, owner: Option<ssx_assets::profiles::reset::Owner>, reset: bool },
    Reset(Box<crate::mods_reset::ResetAsk>),
    Delete { folder: String, why: String },
    Replace { package: PathBuf, name: String, installed: String },
}

pub enum InstallEnd {
    Done(Vec<String>, Remarks),
    Exists { package: PathBuf, name: String, installed: String },
    Failed(String),
}

pub const INLINE_REMARKS: usize = 3;
pub const KEPT_REMARKS: usize = 40;

#[derive(Default)]
pub struct Remarks {
    pub kept: Vec<String>,
    pub count: usize,
}

impl Remarks {
    fn of(findings: &[ssx_content::check::Finding]) -> Self {
        let mut out = Self::default();
        for f in findings.iter().filter(|f| f.severity != ssx_content::check::Severity::Error) {
            out.count += 1;
            if out.kept.len() < KEPT_REMARKS {
                out.kept.push(f.to_string());
            }
        }
        out
    }
}

#[derive(Default)]
pub struct ModsPage {
    pub snapshot: Option<Snapshot>,
    job: Option<Background<Snapshot>>,
    stale: bool,
    pub install: Option<Background<InstallEnd>>,
    pub message: Option<(bool, String)>,
    pub remarks: Remarks,
    pub confirm: Option<Confirm>,
    base: Option<Option<PathBuf>>,
}

fn snapshot(app_dir: &Path, big_root: Option<PathBuf>) -> Snapshot {
    let start = Instant::now();
    let (list, rows) = mods::scan(app_dir);
    let empty = rows.is_empty() && list.as_ref().is_ok_and(|l| l.entries.is_empty());
    let (mut report, mut unknown, base) = (None, Vec::new(), big_root.is_some());
    if !empty {
        let inspect = |r: &ModsReport, reg: &Registry| {
            let mut out = Vec::new();
            for row in &rows {
                let Ok(m) = &row.package else { continue };
                if !r.mounted.iter().any(|x| x.name == m.resource.name) {
                    continue;
                }
                for id in m.overrides.keys().filter(|id| id.read_from_packages()) {
                    if !reg.providers(id).any(|(at, _)| at.layer < Layer::ClientMods) {
                        out.push((m.resource.name.clone(), id.clone()));
                    }
                }
            }
            out
        };
        let (r, found) = match &big_root {
            Some(big) => GameContent::of(big).preview_client_mods(app_dir, inspect),
            None => {
                let mut registry = Registry::new();
                let r = mods::mount_enabled(&mut registry, app_dir);
                let found = inspect(&r, &registry);
                (r, found)
            }
        };
        unknown = found;
        report = Some(r);
    }
    let (records, record_note) = crate::mods_record::Records::read(app_dir);
    let newer = Syntax::Toml.check_file(&app_dir.join(mods::ENABLED_FILE), i64::from(mods::ENABLED_FORMAT)).is_err();
    Snapshot { list, newer, rows, report, unknown, base, records, record_note, seconds: start.elapsed().as_secs_f64() }
}

impl ModsPage {
    pub fn busy(&self) -> bool {
        self.job.is_some() || self.install.is_some()
    }

    pub fn installed(&self) -> crate::mods_plan::Installed {
        let mut installed = crate::mods_plan::Installed::default();
        for row in self.snapshot.as_ref().map(|s| s.rows.as_slice()).unwrap_or_default() {
            if let Ok(m) = &row.package {
                installed.insert(&m.resource.name, m.resource.version);
            }
        }
        installed
    }

    pub fn records(&self) -> Option<&crate::mods_record::Records> {
        self.snapshot.as_ref().map(|s| &s.records)
    }

    pub fn refresh(&mut self, ctx: &egui::Context, app_dir: PathBuf, big_root: Option<PathBuf>) {
        self.base = Some(big_root.clone());
        if self.job.is_some() {
            self.stale = true;
            return;
        }
        self.job = Some(Background::spawn(ctx, move || snapshot(&app_dir, big_root)));
    }

    pub fn base_changed(&self, big_root: &Option<PathBuf>) -> bool {
        self.base.as_ref() != Some(big_root)
    }

    pub fn poll(&mut self) -> bool {
        let mut due = false;
        if let Some(s) = self.job.as_ref().and_then(Background::take) {
            self.snapshot = Some(s);
            self.job = None;
            due = std::mem::take(&mut self.stale);
        }
        if let Some(end) = self.install.as_ref().and_then(Background::take) {
            self.install = None;
            due = true;
            match end {
                InstallEnd::Done(lines, remarks) => {
                    self.message = Some((true, lines.join("\n")));
                    self.remarks = remarks;
                }
                InstallEnd::Failed(e) => {
                    self.message = Some((false, e));
                    self.remarks = Remarks::default();
                }
                InstallEnd::Exists { package, name, installed } => {
                    self.confirm = Some(Confirm::Replace { package, name, installed });
                }
            }
        }
        due
    }

    fn list_of(rows: &[ModFolder], mods: &Path) -> EnabledList {
        let nameable = |f: &str| ssx_content::path::check_package_path(f, false).is_ok() && mods.join(f).is_dir();
        let entries = rows
            .iter()
            .filter(|r| r.listed || nameable(&r.folder))
            .map(|r| EnabledEntry { folder: r.folder.clone(), enabled: r.enabled })
            .collect();
        EnabledList { entries }
    }

    fn write(&mut self, app_dir: &Path) -> bool {
        let Some(s) = &mut self.snapshot else { return false };
        let list = Self::list_of(&s.rows, &app_dir.join(mods::MODS_DIR));
        match list.write(app_dir) {
            Ok(()) => {
                for r in &mut s.rows {
                    r.listed = list.entries.iter().any(|e| e.folder == r.folder);
                }
                s.list = Ok(list);
                true
            }
            Err(e) => {
                self.message = Some((false, format!("mods.toml not written: {e}")));
                false
            }
        }
    }

    pub fn set_enabled(&mut self, app_dir: &Path, i: usize, on: bool) -> bool {
        match self.snapshot.as_mut().and_then(|s| s.rows.get_mut(i)) {
            Some(r) => r.enabled = on,
            None => return false,
        }
        self.write(app_dir)
    }

    pub fn move_row(&mut self, app_dir: &Path, i: usize, step: isize) -> bool {
        let Some(s) = self.snapshot.as_mut() else { return false };
        let j = i as isize + step;
        if j < 0 || j as usize >= s.rows.len() {
            return false;
        }
        s.rows.swap(i, j as usize);
        self.write(app_dir)
    }

    pub fn forget(&mut self, app_dir: &Path, folder: &str) -> bool {
        if let Some(s) = self.snapshot.as_mut() {
            s.rows.retain(|r| r.folder != folder);
        }
        self.drop_record(app_dir, folder);
        self.write(app_dir)
    }

    fn drop_record(&mut self, app_dir: &Path, folder: &str) {
        let had = self.snapshot.as_ref().is_some_and(|s| s.records.get(folder).is_some());
        if !had {
            return;
        }
        if let Some(s) = self.snapshot.as_mut() {
            s.records.remove(folder);
        }
        if let Err(e) = crate::mods_record::forget(app_dir, folder) {
            self.message = Some((false, format!("where the mods came from was not written: {e}")));
        }
    }

    pub fn remove(&mut self, app_dir: &Path, folder: &str, permanently: bool) -> bool {
        let path = app_dir.join(mods::MODS_DIR).join(folder);
        let done = if permanently {
            std::fs::remove_dir_all(&path).map_err(|e| e.to_string())
        } else {
            crate::system_trash::delete(&path)
        };
        match done {
            Ok(()) => {
                let how = if permanently { "deleted" } else { "moved to the trash" };
                self.message = Some((true, format!("{folder}: {how}")));
                self.forget(app_dir, folder)
            }
            Err(why) if !permanently => {
                self.confirm = Some(Confirm::Delete { folder: folder.to_string(), why });
                false
            }
            Err(e) => {
                self.message = Some((false, format!("{folder}: not deleted: {e}")));
                false
            }
        }
    }

    pub fn remove_resetting(
        &mut self,
        app_dir: &Path,
        folder: &str,
        owner: &ssx_assets::profiles::reset::Owner,
    ) -> bool {
        let path = app_dir.join(mods::MODS_DIR).join(folder);
        match crate::mods_reset::reset_then_trash(app_dir, owner, &path) {
            Err(why) => {
                self.message = Some((false, format!("{folder}: not removed: {why}")));
                false
            }
            Ok((lines, Ok(()))) => {
                self.message = Some((true, format!("{folder}: moved to the trash; {lines}")));
                self.forget(app_dir, folder)
            }
            Ok((lines, Err(why))) => {
                self.message = Some((true, format!("{folder}: {lines}")));
                self.confirm = Some(Confirm::Delete { folder: folder.to_string(), why });
                false
            }
        }
    }

    pub fn start_install(&mut self, ctx: &egui::Context, app_dir: PathBuf, package: PathBuf, replace: bool) {
        self.message = None;
        self.remarks = Remarks::default();
        self.install = Some(Background::spawn(ctx, move || match install_now(&package, &app_dir, replace) {
            Ok(done) => {
                let mut lines = done.lines;
                if let Err(e) = crate::mods_record::forget(&app_dir, &done.folder) {
                    lines.push(format!("(where the mod came from is not forgotten: {e})"));
                }
                InstallEnd::Done(lines, done.remarks)
            }
            Err(InstallFail::Exists { package, name, installed }) => InstallEnd::Exists { package, name, installed },
            Err(InstallFail::Failed(e)) => InstallEnd::Failed(e),
        }));
    }
}

pub struct InstalledNow {
    pub lines: Vec<String>,
    pub remarks: Remarks,
    pub folder: String,
}

#[derive(Debug)]
pub enum InstallFail {
    Exists { package: PathBuf, name: String, installed: String },
    Failed(String),
}

pub fn install_now(package: &Path, app_dir: &Path, replace: bool) -> Result<InstalledNow, InstallFail> {
    let done = match modtool::install(package, app_dir, replace, false) {
        Ok(done) => done,
        Err(e) => {
            return Err(match e.downcast_ref::<InstallError>() {
                Some(InstallError::Exists { name, version, .. }) => InstallFail::Exists {
                    package: package.to_path_buf(),
                    name: name.clone(),
                    installed: version.map_or_else(|| "(unreadable)".to_string(), |v| v.to_string()),
                },
                _ => InstallFail::Failed(format!("{e:#}")),
            });
        }
    };
    let r = &done.manifest.resource;
    let title = if r.title.is_empty() { r.name.clone() } else { r.title.clone() };
    let index = if done.indexed { "; its content index matched" } else { "" };
    let mut lines = vec![format!("Installed {title} {} ({} files{index}) and switched it on.", r.version, done.files)];
    if let (Some(told), Some(key)) = (done.manifest.told(), done.manifest.told_key()) {
        lines.push(format!("What it can do: {told}"));
        let settings = app_dir.join("settings.json");
        if let Err(e) = ssx_assets::mods_told::record(&settings, &r.name, &key) {
            lines.push(format!("(the game will tell it again: {e})"));
        }
    }
    let notes = Remarks::of(&done.findings);
    lines.extend(notes.kept.iter().take(INLINE_REMARKS).cloned());
    if notes.count > INLINE_REMARKS {
        lines.push(format!(
            "… and {} more remarks (listed under \"Remarks of the install\" below)",
            notes.count - INLINE_REMARKS
        ));
    }
    if let Some((_, aside)) = &done.previous {
        if let Err(e) = crate::system_trash::delete(aside) {
            match std::fs::remove_dir_all(aside) {
                Ok(()) => lines.push(format!("the replaced version was deleted (no trash: {e})")),
                Err(e2) => lines.push(format!("the replaced version stays in {}: {e2}", aside.display())),
            }
        } else {
            lines.push("the replaced version is in the trash".into());
        }
    }
    Ok(InstalledNow { lines, remarks: notes, folder: done.folder.clone() })
}

#[cfg(test)]
mod remarks_tests {
    use ssx_content::check::{Finding, Severity};
    use ssx_core::text::Text;

    use super::{KEPT_REMARKS, Remarks};

    #[test]
    fn the_remarks_kept_are_bounded_and_the_rest_counted() {
        let finding = |severity, n: usize| Finding {
            severity,
            file: format!("f{n}.png"),
            line: 0,
            column: 0,
            message: Text::new(format!("remark {n}")),
            id: None,
        };
        let mut findings: Vec<Finding> = (0..100).map(|n| finding(Severity::Note, n)).collect();
        findings.insert(5, finding(Severity::Error, 1000));
        findings.push(finding(Severity::Warning, 100));
        let r = Remarks::of(&findings);
        assert_eq!(r.count, 101);
        assert_eq!(r.kept.len(), KEPT_REMARKS);
        assert!(
            r.kept[0].contains("remark 0")
                && r.kept[KEPT_REMARKS - 1].contains(&format!("remark {}", KEPT_REMARKS - 1))
        );
        assert!(!r.kept.iter().any(|k| k.contains("remark 1000")), "errors are not remarks");
        let few = Remarks::of(&findings[..3]);
        assert_eq!((few.count, few.kept.len()), (3, 3));
    }
}

#[cfg(test)]
mod install_tests {
    use std::path::Path;

    use ssx_content::check::Severity;
    use ssx_modtool::content::modtool::{self, Template, new_package};

    #[test]
    fn a_manual_install_over_an_index_folder_drops_its_record() {
        use ssx_modtool::content::modtool::{Template, new_package};

        use super::ModsPage;
        use crate::mods_record::{Record, Records};
        let root = std::env::temp_dir().join(format!("avalanche-launcher-record-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let package = new_package("glow", Template::Shader, &root.join("src"), Path::new("")).expect("the template");
        let app = root.join("app");
        std::fs::create_dir_all(&app).unwrap();
        let mut records = Records::default();
        records.insert(Record {
            folder: "glow".into(),
            name: "glow".into(),
            repo_id: 7,
            repo: "someone/glow".into(),
            version: "0.1.0".into(),
            sha256: "ab".repeat(32),
            channel: "release".into(),
        });
        records.write(&app).unwrap();
        let ctx = eframe::egui::Context::default();
        let mut page = ModsPage::default();
        page.start_install(&ctx, app.clone(), package, true);
        let since = std::time::Instant::now();
        while page.install.is_some() {
            assert!(since.elapsed() < std::time::Duration::from_secs(120), "the install did not end");
            std::thread::sleep(std::time::Duration::from_millis(50));
            page.poll();
        }
        assert!(Records::read(&app).0.get("glow").is_none(), "a hand install is not the index's");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_shader_mod_installs_with_its_hook_checked() {
        let root = std::env::temp_dir().join(format!("avalanche-launcher-shader-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let package = new_package("glow", Template::Shader, &root.join("src"), Path::new("")).expect("the template");
        let app = root.join("app");
        let done = modtool::install(&package, &app, false, false).expect("installed");
        let accepted = done.findings.iter().any(|f| {
            f.severity == Severity::Note
                && f.file == "shaders/glow.wgsl"
                && f.message.starts_with("accepted: object family hooks, surface: at most")
        });
        assert!(accepted, "{:#?}", done.findings);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
