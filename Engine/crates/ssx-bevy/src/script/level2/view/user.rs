use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::log::{info, warn};
use ssx_content::texture::{Limits, TextureSettings, decode_file};
use ssx_content::user::{FileKind, Listing, UserFile, UserFolder};
use ssx_script::host::game::view::UserImageReport;
use ssx_ui::image::ImageData;

// PORT(choice): a package's user image is drawn from its largest level within 2 048 a side (the side of the images the
// scripts draw, `script::draw`'s MAX_SIDE; a picked picture may be 4 096, a movie's picture at most 1 920 × 1 080),
// made when first asked for and let go 5 s after it was last asked for; a package holds at most 32 of them and 64 MiB
// of their texels (pictures and movies' first pictures together; the least recently asked let go for a new one), two
// are made at a time, and a package's folder of a kind is listed again at most once a second while it has one (the
// host's listing rate). The console had no player files.
pub(super) const MAX_SIDE: u32 = 2048;
pub(super) const IDLE: Duration = Duration::from_secs(5);
const MAX_HELD: usize = 32;
const MAX_HELD_BYTES: u64 = 64 << 20;
const MAX_LOADING: usize = 2;
const LIST_EVERY: Duration = Duration::from_secs(1);

type Key = (String, FileKind, String);
type Folder = (String, FileKind);
type Made = Result<(UserFile, ImageData), (Option<UserFile>, String)>;

enum Done {
    Made(Key, Made),
    Listed(Folder, Result<Listing, String>),
}

struct Held {
    picture: Arc<ImageData>,
    file: UserFile,
    asked: Duration,
}

struct Failed {
    file: Option<UserFile>,
    why: String,
    asked: Duration,
    full: bool,
}

const FULL: &str = "the package's user images hold";

pub(super) struct UserImages {
    root: Option<PathBuf>,
    asked: Mutex<BTreeSet<Key>>,
    held: BTreeMap<Key, Held>,
    loading: BTreeMap<Key, Duration>,
    failed: BTreeMap<Key, Failed>,
    listed: BTreeMap<Folder, Duration>,
    listing: BTreeSet<Folder>,
    tx: Sender<Done>,
    rx: Mutex<Receiver<Done>>,
    report: BTreeMap<Key, UserImageReport>,
    logged: (usize, u64),
}

impl Default for UserImages {
    fn default() -> Self {
        let (tx, rx) = channel();
        UserImages {
            root: None,
            asked: Mutex::new(BTreeSet::new()),
            held: BTreeMap::new(),
            loading: BTreeMap::new(),
            failed: BTreeMap::new(),
            listed: BTreeMap::new(),
            listing: BTreeSet::new(),
            tx,
            rx: Mutex::new(rx),
            report: BTreeMap::new(),
            logged: (0, 0),
        }
    }
}

impl UserImages {
    #[cfg(test)]
    pub(super) fn set_root(&mut self, root: PathBuf) {
        self.root = Some(root);
    }

    #[cfg(test)]
    pub(super) fn busy(&self) -> bool {
        !self.loading.is_empty() || !self.listing.is_empty()
    }

    pub(super) fn resolve(&self, package: &str, kind: FileKind, name: &str) -> Option<Arc<ImageData>> {
        let key = (package.to_string(), kind, name.to_string());
        let picture = self.held.get(&key).map(|h| h.picture.clone());
        if let Ok(mut asked) = self.asked.lock() {
            asked.insert(key);
        }
        picture
    }

    pub(super) fn clear(&mut self) {
        self.held.clear();
        self.failed.clear();
        self.listed.clear();
        self.report.clear();
        if let Ok(mut asked) = self.asked.lock() {
            asked.clear();
        }
    }

    pub(super) fn report(&self) -> &BTreeMap<Key, UserImageReport> {
        &self.report
    }

    pub(super) fn run(&mut self, readers: &[String], now: Duration) {
        let may = |p: &str| readers.iter().any(|r| r == p);
        let asked = self.asked.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default();
        let mut new = Vec::new();
        for key in asked {
            if !may(&key.0) {
                continue;
            }
            if let Some(h) = self.held.get_mut(&key) {
                h.asked = now;
            } else if let Some(f) = self.failed.get_mut(&key) {
                f.asked = now;
            } else if let Some(at) = self.loading.get_mut(&key) {
                *at = now;
            } else {
                new.push(key);
            }
        }
        let mut gone = self.receive(now, &may);
        for key in new {
            if self.loading.len() < MAX_LOADING {
                self.start(key, now);
            }
        }
        let before = self.held.len();
        self.held.retain(|(p, _, _), h| may(p) && now.saturating_sub(h.asked) < IDLE);
        self.failed.retain(|(p, _, _), f| may(p) && now.saturating_sub(f.asked) < IDLE);
        gone += before - self.held.len();
        if gone > 0 {
            self.failed.retain(|_, f| !f.full);
        }
        self.listed.retain(|(p, _), _| may(p));
        let due: BTreeSet<Folder> = (self.held.keys().chain(self.failed.keys()))
            .map(|(p, k, _)| (p.clone(), *k))
            .filter(|f| !self.listing.contains(f))
            .filter(|f| self.listed.get(f).is_none_or(|t| now.saturating_sub(*t) >= LIST_EVERY))
            .collect();
        for folder in due {
            self.list(folder, now);
        }
        let held =
            self.held.iter().map(|(k, h)| (k.clone(), UserImageReport::Ready([h.picture.width, h.picture.height])));
        let loading = self.loading.keys().filter(|(p, _, _)| may(p)).map(|k| (k.clone(), UserImageReport::Loading));
        let failed = self.failed.iter().map(|(k, f)| (k.clone(), UserImageReport::Failed(f.why.clone())));
        self.report = held.chain(loading).chain(failed).collect();
        let now_held = (self.held.len(), self.held.values().map(|h| h.picture.rgba.len() as u64).sum());
        if now_held != self.logged {
            self.logged = now_held;
            info!("scripts' user images: {} held ({} bytes)", now_held.0, now_held.1);
        }
    }

    fn receive(&mut self, now: Duration, may: &impl Fn(&str) -> bool) -> usize {
        let mut gone = 0;
        let done: Vec<Done> = self.rx.lock().map(|rx| rx.try_iter().collect()).unwrap_or_default();
        for d in done {
            match d {
                Done::Made(key, made) => {
                    let Some(asked) = self.loading.remove(&key) else { continue };
                    if !may(&key.0) {
                        continue;
                    }
                    self.listed.entry((key.0.clone(), key.1)).or_insert(now);
                    let made = made.and_then(|(file, picture)| match self.make_room(&key.0, &picture, now) {
                        Ok(()) => Ok((file, picture)),
                        Err(why) => Err((Some(file), why)),
                    });
                    match made {
                        Ok((file, picture)) => {
                            self.failed.remove(&key);
                            self.held.insert(key, Held { picture: Arc::new(picture), file, asked });
                        }
                        Err((file, why)) => {
                            let (p, k, n) = (&key.0, key.1.name(), &key.2);
                            warn!("scripts: the user image {p}:user/{k}/{n} cannot be drawn: {why}");
                            let full = why.starts_with(FULL);
                            self.failed.insert(key, Failed { file, why, asked, full });
                        }
                    }
                }
                Done::Listed(folder, listing) => {
                    self.listing.remove(&folder);
                    self.listed.insert(folder.clone(), now);
                    let find = |name: &str| listing.as_ref().ok().and_then(|l| l.find(name)).cloned();
                    let theirs = |p: &String, k: &FileKind| *p == folder.0 && *k == folder.1;
                    let before = self.held.len();
                    self.held.retain(|(p, k, n), h| !theirs(p, k) || find(n).as_ref() == Some(&h.file));
                    gone += before - self.held.len();
                    self.failed.retain(|(p, k, n), f| !theirs(p, k) || listing.is_err() || find(n) == f.file);
                }
            }
        }
        gone
    }

    fn make_room(&mut self, package: &str, picture: &ImageData, now: Duration) -> Result<(), String> {
        let bytes = picture.rgba.len() as u64;
        loop {
            let mine = self.held.iter().filter(|((p, _, _), _)| p == package);
            let (count, total) = mine.fold((0, 0), |(n, b), (_, h)| (n + 1, b + h.picture.rgba.len() as u64));
            if count < MAX_HELD && total + bytes <= MAX_HELD_BYTES {
                return Ok(());
            }
            let oldest = (self.held.iter())
                .filter(|((p, _, _), h)| p == package && h.asked < now)
                .min_by_key(|(_, h)| h.asked)
                .map(|(k, _)| k.clone());
            let Some(key) = oldest else {
                return Err(format!(
                    "{FULL} {count} pictures of {total} bytes, all drawn now ({MAX_HELD} and {MAX_HELD_BYTES} the most)"
                ));
            };
            self.held.remove(&key);
        }
    }

    fn root(&mut self) -> Option<PathBuf> {
        if self.root.is_none() {
            self.root = super::super::files::roots(None).user;
        }
        self.root.clone()
    }

    fn start(&mut self, key: Key, now: Duration) {
        let Some(root) = self.root() else {
            let why = "the game keeps no player files here".to_string();
            self.failed.insert(key, Failed { file: None, why, asked: now, full: false });
            return;
        };
        let (tx, k) = (self.tx.clone(), key.clone());
        let spawned = std::thread::Builder::new().name("user-image".into()).spawn(move || {
            let made = make(&root, &k.0, k.1, &k.2);
            let _ = tx.send(Done::Made(k, made));
        });
        match spawned {
            Ok(_) => _ = self.loading.insert(key, now),
            Err(e) => {
                let why = format!("no loader thread ({e})");
                self.failed.insert(key, Failed { file: None, why, asked: now, full: false });
            }
        }
    }

    fn list(&mut self, folder: Folder, now: Duration) {
        let Some(root) = self.root() else { return };
        let (tx, f) = (self.tx.clone(), folder.clone());
        let spawned = std::thread::Builder::new().name("user-images-list".into()).spawn(move || {
            let listing = UserFolder::open(&root, &f.0).and_then(|u| u.list(f.1));
            let _ = tx.send(Done::Listed(f, listing));
        });
        if spawned.is_ok() {
            self.listing.insert(folder);
        } else {
            self.listed.insert(folder, now);
        }
    }
}

fn make(root: &Path, package: &str, kind: FileKind, name: &str) -> Made {
    let id = format!("{package}:user/{}/{name}", kind.name());
    if kind == FileKind::Audio {
        return Err((None, format!("{id}: a sound is not a picture")));
    }
    let folder = UserFolder::open(root, package).map_err(|e| (None, e))?;
    let listing = folder.list(kind).map_err(|e| (None, e))?;
    let file = listing.find(name).cloned().ok_or_else(|| (None, format!("{id}: no such file")))?;
    let fail = |why: String| (Some(file.clone()), why);
    let (width, height, rgba) = match kind {
        FileKind::Movie => {
            let (w, h, rgba) = super::super::files::still::first_picture(&folder, &file.file).map_err(fail)?;
            if w.max(h) > MAX_SIDE {
                return Err(fail(format!("{}: its first picture is {w} × {h}, over {MAX_SIDE} a side", file.file)));
            }
            (w, h, rgba)
        }
        FileKind::Image | FileKind::Audio => {
            let limits = Limits::default();
            let bytes = folder.read(FileKind::Image, &file.file, limits.max_file_bytes).map_err(fail)?;
            let settings = TextureSettings::default();
            let texture = decode_file(&file.file, &bytes, &settings, &limits).map_err(|e| fail(e.to_string()))?;
            let level = (texture.levels.iter().find(|l| l.width.max(l.height) <= MAX_SIDE))
                .ok_or_else(|| fail(format!("{}: no level within {MAX_SIDE} a side", file.file)))?;
            let rgba = level.images.first().cloned().unwrap_or_default();
            if rgba.len() as u64 != u64::from(level.width) * u64::from(level.height) * 4 {
                return Err(fail(format!("{}: not decoded to 8-bit RGBA texels", file.file)));
            }
            (level.width, level.height, rgba)
        }
    };
    let picture = ImageData { width, height, rgba, source: id };
    Ok((file, picture))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(side: u32) -> ImageData {
        ImageData { width: side, height: side, rgba: vec![0; (side * side * 4) as usize], source: String::new() }
    }

    fn held(u: &mut UserImages, package: &str, name: &str, side: u32, asked: u64) {
        let file = UserFile { name: name.into(), file: format!("{name}.png"), size: 1, modified: None, title: None };
        let h = Held { picture: Arc::new(picture(side)), file, asked: Duration::from_secs(asked) };
        u.held.insert((package.into(), FileKind::Image, name.into()), h);
    }

    #[test]
    fn room_is_made_from_the_least_recently_asked() {
        let mut u = UserImages::default();
        let now = Duration::from_secs(10);
        for (name, asked) in [("a", 7), ("b", 9), ("c", 10), ("d", 8)] {
            held(&mut u, "shop", name, 2048, asked);
        }
        held(&mut u, "other", "x", 2048, 1);
        assert!(u.make_room("shop", &picture(2048), now).is_ok(), "64 MiB: one 16 MiB picture let go");
        let names = |u: &UserImages| u.held.keys().filter(|k| k.0 == "shop").map(|k| k.2.clone()).collect::<Vec<_>>();
        assert_eq!(names(&u), ["b", "c", "d"], "the least recently asked (a, 7 s) went");
        assert!(u.make_room("shop", &picture(1), now).is_ok(), "48 MiB held: room without letting go");
        for name in ["b", "d"] {
            u.held.get_mut(&("shop".into(), FileKind::Image, name.into())).unwrap().asked = now;
        }
        held(&mut u, "shop", "e", 2048, 10);
        let why = u.make_room("shop", &picture(2048), now).unwrap_err();
        assert!(why.starts_with(FULL) && why.contains("all drawn now"), "{why}");
        assert_eq!(names(&u), ["b", "c", "d", "e"], "nothing asked this frame let go");
        assert!(u.held.contains_key(&("other".into(), FileKind::Image, "x".into())), "another package's untouched");
    }
}
