mod check;
mod convert;
pub(super) mod still;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RawHandleWrapper};
use ssx_assets::content::runtime::Generated;
use ssx_content::ContentId;
use ssx_content::runtime::OverrideFrom;
use ssx_content::texture::Texture;
use ssx_content::user::{FOLDER, FileKind, UserFolder};
use ssx_script::host::game::GameFrame;
use ssx_script::host::game::files::{FilesOrders, FilesRoots, PickOrder, Picked};
use ssx_ui::image::ImageData;

#[derive(Resource, Clone)]
pub struct PlayedSave(pub PathBuf);

impl PlayedSave {
    pub fn scripts_folder(&self) -> PathBuf {
        let mut s = self.0.clone().into_os_string();
        s.push(".scripts");
        PathBuf::from(s)
    }
}

pub(in crate::script) fn roots(save: Option<&PlayedSave>) -> FilesRoots {
    FilesRoots { user: Some(ssx_assets::setup::app_dir().join(FOLDER)), profile: save.map(PlayedSave::scripts_folder) }
}

type PickResult = Result<(FileKind, String), String>;

type Pictures = BTreeMap<String, (u64, Arc<ImageData>)>;

type Job = (String, OverridesNow, Pictures);

struct Running {
    order: PickOrder,
    rx: Mutex<Receiver<PickResult>>,
}

pub(crate) struct Files {
    root: Arc<PathBuf>,
    queued: Vec<PickOrder>,
    running: Option<Running>,
    picked: Vec<Picked>,
    refused: Vec<(String, String)>,
    opens: Vec<(String, Option<FileKind>)>,
    worker: Option<Sender<Job>>,
    answers: Option<Mutex<Receiver<(String, String)>>>,
    content: Option<Arc<ssx_assets::content::GameContent>>,
    sets: BTreeMap<String, OverridesNow>,
    dirty: BTreeSet<String>,
    sent: BTreeMap<String, BTreeMap<String, Option<u64>>>,
    paused: Option<String>,
    as_is: BTreeMap<String, BTreeSet<ContentId>>,
}

impl Default for Files {
    fn default() -> Self {
        Files {
            root: Arc::new(ssx_assets::setup::app_dir().join(FOLDER)),
            queued: Vec::new(),
            running: None,
            picked: Vec::new(),
            refused: Vec::new(),
            opens: Vec::new(),
            worker: None,
            answers: None,
            content: None,
            sets: BTreeMap::new(),
            dirty: BTreeSet::new(),
            sent: BTreeMap::new(),
            paused: None,
            as_is: BTreeMap::new(),
        }
    }
}

impl Files {
    pub(super) fn fill(&mut self, f: &mut GameFrame) {
        f.files.picked = std::mem::take(&mut self.picked);
        f.files.refused = std::mem::take(&mut self.refused);
    }

    pub(in crate::script) fn take(&mut self, o: FilesOrders, content: &Arc<ssx_assets::content::GameContent>) {
        let FilesOrders { picks, open_folder, overrides, slot_paused, slot_graded } = o;
        self.queued.extend(picks);
        self.opens.extend(open_folder);
        if self.content.is_none() {
            self.content = Some(content.clone());
        }
        for (package, now) in overrides {
            if now.is_empty() {
                self.sets.remove(&package);
                self.as_is.remove(&package);
            } else {
                self.sets.insert(package.clone(), now);
            }
            self.dirty.insert(package);
        }
        for (package, paused) in slot_paused {
            if paused {
                self.paused = Some(package);
            } else if self.paused.as_deref() == Some(package.as_str()) {
                self.paused = None;
            }
        }
        for (package, id, graded) in slot_graded {
            if graded {
                if let Some(ids) = self.as_is.get_mut(&package) {
                    ids.remove(&id);
                    if ids.is_empty() {
                        self.as_is.remove(&package);
                    }
                }
            } else if ssx_content::runtime::is_background(&id) {
                self.as_is.entry(package).or_default().insert(id);
            }
        }
    }

    fn as_is(&self, id: &str, source: &str) -> bool {
        self.as_is.iter().any(|(package, ids)| {
            ids.iter().any(|i| i.as_str() == id) && ssx_content::runtime::source_name(package) == source
        })
    }

    pub(in crate::script) fn clear(&mut self, content: &Arc<ssx_assets::content::GameContent>) {
        let held: BTreeSet<String> = std::mem::take(&mut self.sets).into_keys().collect();
        for package in held.into_iter().chain(std::mem::take(&mut self.dirty)) {
            self.send(content, package, BTreeMap::new(), BTreeMap::new());
        }
        self.sent.clear();
        self.paused = None;
        self.as_is.clear();
        self.queued.clear();
        self.opens.clear();
    }

    fn sync_overrides(&mut self, views: &super::view::Views) {
        let Some(content) = self.content.clone() else { return };
        let packages: BTreeSet<String> = self.sets.keys().chain(&self.dirty).cloned().collect();
        for package in packages {
            let set = self.sets.get(&package).cloned().unwrap_or_default();
            let (mut pictures, mut serials) = (Pictures::new(), BTreeMap::new());
            for from in set.values() {
                if let OverrideFrom::Generated { name } = from {
                    let got = views.picture(&package, name);
                    serials.insert(name.clone(), got.as_ref().map(|(serial, _)| *serial));
                    if let Some(got) = got {
                        pictures.insert(name.clone(), got);
                    }
                }
            }
            let was = self.sent.get(&package).cloned().unwrap_or_default();
            if !self.dirty.remove(&package) && was == serials {
                continue;
            }
            let ready = set
                .into_iter()
                .filter(|(_, from)| match from {
                    OverrideFrom::Generated { name } => pictures.contains_key(name),
                    _ => true,
                })
                .collect();
            if serials.is_empty() {
                self.sent.remove(&package);
            } else {
                self.sent.insert(package.clone(), serials);
            }
            self.send(&content, package, ready, pictures);
        }
    }

    fn send(
        &mut self,
        content: &Arc<ssx_assets::content::GameContent>,
        package: String,
        now: OverridesNow,
        pictures: Pictures,
    ) {
        if self.worker.is_none() {
            let (tx, rx) = std::sync::mpsc::channel::<Job>();
            let (answer, answers) = std::sync::mpsc::channel();
            let (content, root) = (content.clone(), self.root.clone());
            let spawned = std::thread::Builder::new().name("ssx_overrides".into()).spawn(move || {
                let mut made = Made::default();
                for (package, now, pictures) in rx {
                    let user = root.join(&package);
                    let applied = made
                        .textures(&package, pictures)
                        .and_then(|generated| content.set_run_time_overrides(&package, &now, Some(&user), &generated));
                    if let Err(why) = applied {
                        warn!("scripts: {package}'s run-time overrides not applied: {why}");
                        let _ = answer.send((package, why));
                    } else {
                        info!("scripts: {package}: {} run-time overrides", now.len());
                    }
                }
            });
            match spawned {
                Ok(_) => {
                    self.worker = Some(tx);
                    self.answers = Some(Mutex::new(answers));
                }
                Err(e) => {
                    self.refused.push((package, format!("no worker thread ({e})")));
                    return;
                }
            }
        }
        if let Some(tx) = &self.worker
            && tx.send((package.clone(), now, pictures)).is_err()
        {
            self.refused.push((package, "the overrides' worker ended".into()));
        }
    }
}

type OverridesNow = BTreeMap<ContentId, OverrideFrom>;

#[derive(Default)]
struct Made(BTreeMap<String, BTreeMap<String, (u64, Arc<ssx_content::texture::Texture>)>>);

impl Made {
    fn textures(&mut self, package: &str, pictures: Pictures) -> Result<BTreeMap<String, Generated>, String> {
        let mut kept = self.0.remove(package).unwrap_or_default();
        let mut now = BTreeMap::new();
        for (name, (serial, image)) in pictures {
            let texture = match kept.remove(&name) {
                Some((s, t)) if s == serial => t,
                _ => Arc::new(
                    Texture::from_rgba8(image.width, image.height, image.rgba.clone())
                        .map_err(|e| format!("{package}:generated/{name}: {e}"))?,
                ),
            };
            now.insert(name, (serial, texture));
        }
        let generated =
            now.iter().map(|(n, (serial, t))| (n.clone(), Generated { serial: *serial, texture: t.clone() }));
        let generated = generated.collect();
        if !now.is_empty() {
            self.0.insert(package.to_string(), now);
        }
        Ok(generated)
    }
}

pub(in crate::script) fn run(
    mut l2: ResMut<super::Level2>,
    windows: Query<&RawHandleWrapper, With<PrimaryWindow>>,
    globe: Option<ResMut<crate::ui::globe::GlobeView>>,
) {
    let l2 = &mut *l2;
    let files = &mut l2.files;
    files.sync_overrides(&l2.views);
    if let Some(rx) = &files.answers {
        let rx = rx.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        while let Ok(r) = rx.try_recv() {
            files.refused.push(r);
        }
    }
    if let Some(running) = &mut files.running {
        let got = running.rx.get_mut().map_or(Err(TryRecvError::Disconnected), |rx| rx.try_recv());
        let result = match got {
            Err(TryRecvError::Empty) => None,
            Ok(r) => Some(r),
            Err(TryRecvError::Disconnected) => Some(Err("the pick's thread ended without an answer".into())),
        };
        if let Some(result) = result {
            let order = &running.order;
            match &result {
                Ok((kind, name)) => info!("scripts: {}: a {} picked as {name}", order.package, kind.name()),
                Err(why) => info!("scripts: {}: no {} picked: {why}", order.package, order.kind.name()),
            }
            files.picked.push(Picked { request: order.request, package: order.package.clone(), result });
            files.running = None;
        }
    }
    if files.running.is_none() && !files.queued.is_empty() {
        let order = files.queued.remove(0);
        let window = windows.single().ok();
        match start(&files.root, order.clone(), window) {
            Ok(rx) => files.running = Some(Running { order, rx: Mutex::new(rx) }),
            Err(why) => files.picked.push(Picked { request: order.request, package: order.package, result: Err(why) }),
        }
    }
    for (package, kind) in std::mem::take(&mut files.opens) {
        let shown = UserFolder::open(&files.root, &package).and_then(|f| {
            let path = f.path(kind);
            if let Some(k) = kind {
                f.kind_dir(k, true)?;
            }
            ssx_assets::setup::open_folder(&path)
        });
        if let Err(why) = shown {
            warn!("scripts: {package}'s folder not shown: {why}");
        }
    }
    if let Some(mut globe) = globe {
        let paused = files.paused.is_some();
        if globe.backdrop_paused != paused {
            globe.backdrop_paused = paused;
        }
        let slot_id = ssx_assets::content::fmv::port::fe_background_id();
        let slot = globe.backdrop_source.as_deref().is_some_and(|s| files.as_is(slot_id.as_str(), s));
        let background = ssx_content::runtime::BACKGROUND_TEXTURE;
        let texture = globe.assets.as_ref().is_some_and(|a| files.as_is(background, &a.background_source));
        let as_is = crate::ui::globe::BackdropAsIs { slot, texture };
        if globe.backdrop_as_is != as_is {
            info!("scripts: the menus' background drawn as it is: the slot's {slot}, fe_background's {texture}");
            globe.backdrop_as_is = as_is;
        }
    }
}

fn filter_name(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Image => "Pictures (PNG, JPEG)",
        FileKind::Audio => "Sound (OGG, FLAC, WAV, MP3, M4A)",
        FileKind::Movie => "Videos (WebM; MP4, MOV, MKV and others converted with ffmpeg)",
    }
}

// PORT(choice): the operating system's own file dialog (`rfd` 0.18: the XDG desktop portal's FileChooser on Linux,
// IFileOpenDialog on Windows), parented to the game's window, run on a thread of its own so the frames go on; the
// player's choice is the only way a file enters a package's folder besides the player's own copy into it. The console
// had no file dialog.
fn start(
    root: &Arc<PathBuf>,
    order: PickOrder,
    window: Option<&RawHandleWrapper>,
) -> Result<Receiver<PickResult>, String> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(also) = order.also {
        // (the Enhanced Menus game update: one dialog for two kinds, both offered together first)
        let both: Vec<&str> =
            check::picked_extensions(order.kind).into_iter().chain(check::picked_extensions(also)).collect();
        dialog = dialog
            .add_filter(format!("{} and {}", order.kind.name(), also.name()), &both)
            .add_filter(filter_name(also), &check::picked_extensions(also));
    }
    dialog = dialog.add_filter(filter_name(order.kind), &check::picked_extensions(order.kind));
    if !order.title.is_empty() {
        dialog = dialog.set_title(format!("{}: {}", order.package, order.title));
    } else {
        dialog = dialog.set_title(format!("{}: choose a {}", order.package, order.kind.name()));
    }
    if let Some(w) = window {
        // PORT(choice): on Wayland the portal's dialog is a window of its own, not attached to the game's: rfd's
        // `wayland` feature (wayland-client, wayland-backend, wayland-protocols) is off, so rfd gives the portal an
        // empty parent there (`parent_window` "" in the proof's portal log). The feature would wrap the game's own
        // wl_display as a foreign display on a thread of rfd's (`Backend::from_foreign_display`, an unsafe call with
        // the window's raw surface and display) and export the surface through xdg-foreign v2 (`zxdg_exporter_v2`) to
        // name it `wayland:<handle>`. On X11 the parent is the window's id (`x11:<xid>`), on Windows its HWND. The
        // console had no file dialog.
        // SAFETY: Linux and Windows let any thread read a window's raw handles (Bevy's restriction is macOS's main
        // thread); rfd copies the two raw values (`FileDialog::set_parent`) and the game's window outlives the dialog
        // (the game's exit ends the process).
        let handle = unsafe { w.get_handle() };
        dialog = dialog.set_parent(&handle);
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let root = root.clone();
    std::thread::Builder::new()
        .name("ssx_file_pick".into())
        .spawn(move || {
            let result = match dialog.pick_file() {
                None => Err("the player chose no file".into()),
                Some(path) => {
                    let ext =
                        path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
                    let kind = match order.also {
                        Some(also) if check::picked_extensions(also).contains(&ext.as_str()) => also,
                        _ => order.kind,
                    };
                    check::take(&root, &order.package, kind, &path)
                }
            };
            let _ = tx.send(result);
        })
        .map_err(|e| format!("no thread for the dialog ({e})"))?;
    Ok(rx)
}
