//! A port addition (the Custom Event Menus mod): boards in pictures of the player's own. The shop's boards list
//! starts with a "+" tile: it asks for a PNG (a file picker opened in %LOCALAPPDATA%\Project Avalanche\CustomBoards,
//! made if it isn't there, with the mod's templates and a note on how; a picture picked elsewhere copied in). Each
//! picture there (PNG, JPG, BMP, TGA or WebP) is a board the shop sells (the newest first, after the "+"), drawn with
//! that picture; bought, it's the player's (its item's key and source kept with the picture's name in
//! custom_boards.txt). A picture taken out of the folder takes its board out of the shop and the inventory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The templates' names (in the folder, not boards themselves): a board's own picture, and its layout (the parts of
/// the picture on the board clear, the rest dark, each part's edge a line: a picture put behind it shows where it goes).
pub const TEMPLATE: &str = "_template.png";
pub const LAYOUT: &str = "_template_blank.png";
/// The layout as the mod ships it. (`TEMPLATE`, a board's own picture, is no longer made: the layout is all that's
/// needed; one left in the folder is taken away.)
const LAYOUT_FILE: &str = "shop/board_layout.png";
const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "bmp", "tga", "webp"];

pub fn dir() -> Option<PathBuf> {
    Some(crate::app_dir()?.join("CustomBoards"))
}

/// The folder, made if it isn't there (with a note on what to put in it).
pub fn ensure_dir() -> Option<PathBuf> {
    let d = dir()?;
    std::fs::create_dir_all(&d).ok()?;
    // (the layout (made from the white carbon fibre board) comes with the mod: put back if it isn't there; the old
    // board-picture template taken away)
    let at = d.join(LAYOUT);
    if !at.exists() {
        use crate::package_features as features;
        if let Some(png) = features::read(features::RIDER_SHOWCASE, LAYOUT_FILE) {
            let _ = std::fs::write(at, png);
        }
    }
    let _ = std::fs::remove_file(d.join(TEMPLATE));
    let note = d.join("README.txt");
    if std::fs::read_to_string(&note).map_or(true, |t| !t.contains("Importing is free") || t.contains("_template.png:"))
    {
        let _ = std::fs::write(
            &note,
            "Custom boards for the SSX shop (the Custom Event Menus mod).\r\n\r\n\
             In the shop's boards list, choose \"Import Board\" (the + tile) and pick a PNG: it's copied here (if it\r\n\
             isn't here already). Importing is free: its board is then in the shop, first in the list, to customize and\r\n\
             buy there for 25,000,000 credits. Pictures put here\r\n\
             (PNG, JPG, BMP, TGA or WebP) show up there too. The picture's name (without its extension) is the board's name.\r\n\
             Delete a picture and its board leaves the shop and your inventory.\r\n\r\n\
             _template_blank.png: the board's layout with no design on it (its bindings kept). Its clear parts are where the picture\r\n\
             goes on the board (its top, its base and its edges), the dark parts aren't used, a line round each part.\r\n\
             In an image editor, put your image in a layer under it (same size as the template), fit it into the\r\n\
             clear parts, hide the layout layer and save the image here under a name of its own.\r\n",
        );
    }
    Some(d)
}

/// The file picker open (its own thread: the game runs on meanwhile).
static PICKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The file picker's answer, till taken: the picture picked (its file's name in the folder), or none (cancelled).
static PICKED: Mutex<Option<Option<String>>> = Mutex::new(None);

/// A PNG asked for: a file picker opened in the folder (made first if it isn't there), over the game. False if it
/// couldn't be (or already is).
pub fn pick_picture() -> bool {
    use std::sync::atomic::Ordering::SeqCst;
    if PICKING.swap(true, SeqCst) {
        return false;
    }
    let Some(d) = ensure_dir() else {
        PICKING.store(false, SeqCst);
        return false;
    };
    let spawned = std::thread::Builder::new().name("custom-board-picker".into()).spawn(move || {
        let got = run_picker(&d, "Pick a picture for your board").and_then(|p| import(&p));
        if let Ok(mut p) = PICKED.lock() {
            *p = Some(got);
        }
        PICKING.store(false, SeqCst);
    });
    if spawned.is_err() {
        PICKING.store(false, SeqCst);
    }
    spawned.is_ok()
}

/// The file picker's answer, once it's closed: `Some(Some(file))` a picture picked (in the folder now), `Some(None)`
/// cancelled.
pub fn take_picked() -> Option<Option<String>> {
    PICKED.lock().ok()?.take()
}

/// The system's file picker (the desktop portal's, through rfd), for PNGs, opened in the folder: not on Windows.
#[cfg(not(windows))]
pub(crate) fn run_picker(dir: &Path, title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).set_directory(dir).add_filter("PNG pictures", &["png"]).pick_file()
}

/// Windows' own file picker (PowerShell's), for PNGs, opened in the folder and kept above the game (its title over it).
#[cfg(windows)]
pub(crate) fn run_picker(dir: &Path, title: &str) -> Option<PathBuf> {
    let dir = dir.to_string_lossy().replace('\'', "''");
    let title = title.replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; [Console]::OutputEncoding = [Text.Encoding]::UTF8; \
         $o = New-Object System.Windows.Forms.Form -Property @{{TopMost = $true; ShowInTaskbar = $false}}; \
         $d = New-Object System.Windows.Forms.OpenFileDialog; $d.InitialDirectory = '{dir}'; \
         $d.Filter = 'PNG pictures (*.png)|*.png'; $d.Title = '{title}'; \
         if ($d.ShowDialog($o) -eq [System.Windows.Forms.DialogResult]::OK) {{ [Console]::Out.Write($d.FileName) }}"
    );
    let mut c = std::process::Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-STA", "-Command", &script]);
    {
        use std::os::windows::process::CommandExt;
        // (CREATE_NO_WINDOW: no console flashed up; the picker's own window still shows)
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().ok()?;
    let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!picked.is_empty()).then(|| PathBuf::from(picked))
}

/// A picked picture's file's name in the folder: copied in if it's from elsewhere (under a name of its own there),
/// a template copied in as "Custom Board".
fn import(from: &Path) -> Option<String> {
    import_into(&ensure_dir()?, from, "Custom Board")
}

/// A picked picture's file's name in a folder (the custom boards' or suits'): copied in if it's from elsewhere (under a
/// name of its own there), a template copied in as `blank` ("Custom Board").
pub(crate) fn import_into(d: &Path, from: &Path, blank: &str) -> Option<String> {
    let d = d.to_path_buf();
    let name = from.file_name()?.to_string_lossy().to_string();
    let same = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()),
    };
    let inside = from.parent().is_some_and(|p| same(p, &d));
    if inside && !name.starts_with("_template") {
        return Some(name);
    }
    let base = if name.starts_with("_template") { blank.to_string() } else { stem(&name) };
    let ext = Path::new(&name).extension().map_or_else(|| "png".to_string(), |e| e.to_string_lossy().to_string());
    let to = (1..1000)
        .map(|n| if n == 1 { format!("{base}.{ext}") } else { format!("{base} ({n}).{ext}") })
        .find(|n| !d.join(n).exists())?;
    std::fs::copy(from, d.join(&to)).ok()?;
    // (as new as it's put here: first in the shop's list (a copy keeps its own file's time))
    if let Ok(f) = std::fs::File::options().write(true).open(d.join(&to)) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
    Some(to)
}

/// The folder changed by the game itself (a picture deleted): looked at again at once.
static CHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn take_changed() -> bool {
    CHANGED.swap(false, std::sync::atomic::Ordering::SeqCst)
}

/// A picture deleted from the folder (to the Recycle Bin, so it can be got back), on a thread of its own. False if it
/// isn't there.
pub fn recycle(name: &str) -> bool {
    let Some(p) = path(name).filter(|p| p.is_file()) else { return false };
    recycle_path(p, &CHANGED)
}

/// A file sent to the Recycle Bin on a thread of its own; `changed` set once it's gone.
pub(crate) fn recycle_path(p: PathBuf, changed: &'static std::sync::atomic::AtomicBool) -> bool {
    std::thread::spawn(move || {
        to_trash(&p);
        changed.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    true
}

/// To the desktop's trash (the freedesktop.org trash on Linux): not there, the picture's left as it is.
#[cfg(not(windows))]
fn to_trash(p: &Path) {
    let _ = trash::delete(p);
}

/// To the Recycle Bin (PowerShell's): not there, the picture's left as it is.
#[cfg(windows)]
fn to_trash(p: &Path) {
    use std::os::windows::process::CommandExt;
    let at = p.to_string_lossy().replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName Microsoft.VisualBasic; \
         [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('{at}', 'OnlyErrorDialogs', 'SendToRecycleBin')"
    );
    let mut c = std::process::Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    c.creation_flags(0x0800_0000);
    let _ = c.status();
}

/// Whether a picture is (still) in the folder.
pub fn exists(name: &str) -> bool {
    path(name).is_some_and(|p| p.is_file())
}

/// Whether the layout is still to be made (it isn't there: made from the white carbon fibre board's picture when it's
/// next seen).
pub fn wants_template() -> bool {
    dir().is_some_and(|d| !d.join(LAYOUT).exists())
}

/// The pictures in the folder (their file names), the newest first.
pub fn list() -> Vec<String> {
    let Some(d) = dir() else { return Vec::new() };
    // (the old board-picture template taken out of the folder, once: only the layout's kept)
    static TIDIED: std::sync::Once = std::sync::Once::new();
    TIDIED.call_once(|| {
        let _ = std::fs::remove_file(d.join(TEMPLATE));
    });
    let Ok(read) = std::fs::read_dir(&d) else { return Vec::new() };
    let mut found: Vec<(std::time::SystemTime, String)> = read
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let ext = Path::new(&name).extension()?.to_string_lossy().to_lowercase();
            if name.starts_with("_template") || !EXTENSIONS.contains(&ext.as_str()) {
                return None;
            }
            let when = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            Some((when, name))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|f| f.1).collect()
}

/// A picture's full path.
pub fn path(name: &str) -> Option<PathBuf> {
    Some(dir()?.join(name))
}

/// A picture's board's name: its file's name without its extension.
pub fn stem(name: &str) -> String {
    Path::new(name).file_stem().map_or_else(|| name.to_string(), |s| s.to_string_lossy().to_string())
}

/// An icon's name's tag for a board drawn in a picture of the player's (`~tex-<picture's file name, hex>`: as an
/// icon's name is lower-cased, its name in hex).
pub fn tag(name: &str) -> String {
    let hex: String = name.bytes().map(|b| format!("{b:02x}")).collect();
    format!("~tex-{hex}-{}", version(name))
}

/// Which picture a name's file is now (its last change and size): a new picture under an old name (one deleted, another
/// added as it) not taken for the old one (its icon, its board's look).
pub fn version(name: &str) -> String {
    let meta = path(name).and_then(|p| std::fs::metadata(p).ok());
    let changed =
        meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    let stamp = changed.map_or(0, |d| d.as_millis() as u64) ^ meta.map_or(0, |m| m.len()).rotate_left(40);
    format!("{stamp:x}")
}

/// A tag of an icon's name (without its `~`): the picture's file name, if it's a picture's (`tex-<hex>`).
pub fn parse_tag(t: &str) -> Option<String> {
    let hex = t.strip_prefix("tex-")?;
    let hex = hex.split('-').next()?;
    if hex.len() % 2 != 0 {
        return None;
    }
    let bytes: Option<Vec<u8>> =
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect();
    String::from_utf8(bytes?).ok()
}

static OWNED: Mutex<Option<BTreeMap<(u32, u8), String>>> = Mutex::new(None);
/// The board the player rides with this run: its picture, if it's one of theirs.
static PLAYER: Mutex<Option<String>> = Mutex::new(None);
/// The shop's custom boards as listed (each one's item key there, and its picture), for the 3-D rider's preview.
static SHOP: Mutex<Vec<(u32, String)>> = Mutex::new(Vec::new());

fn owned_path() -> Option<PathBuf> {
    Some(crate::app_dir()?.join("custom_boards.txt"))
}

fn with_owned<R>(f: impl FnOnce(&mut BTreeMap<(u32, u8), String>) -> R) -> R {
    let mut g = OWNED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let m = g.get_or_insert_with(|| {
        let mut m = BTreeMap::new();
        let Some(text) = owned_path().and_then(|p| std::fs::read_to_string(p).ok()) else { return m };
        for line in text.lines() {
            let Some((head, name)) = line.split_once('\t') else { continue };
            let mut w = head.split_whitespace();
            let key = w.next().and_then(|k| u32::from_str_radix(k.trim_start_matches("0x"), 16).ok());
            let src = w.next().and_then(|s| s.parse::<u8>().ok());
            if let (Some(key), Some(src)) = (key, src)
                && !name.trim().is_empty()
            {
                m.insert((key, src), name.trim().to_string());
            }
        }
        m
    });
    f(m)
}

/// A bought board's picture of the player's, if it's drawn in one.
pub fn owned(key: u32, src: u8) -> Option<String> {
    with_owned(|m| m.get(&(key, src)).cloned())
}

/// A bought board drawn in a picture of the player's.
pub fn set_owned(key: u32, src: u8, name: &str) {
    with_owned(|m| {
        m.insert((key, src), name.to_string());
        save_owned(m);
    });
}

/// A bought item no longer drawn in a picture of the player's (sold, or its key given to a new item).
pub fn clear_owned(key: u32, src: u8) {
    with_owned(|m| {
        if m.remove(&(key, src)).is_some() {
            save_owned(m);
        }
    });
}

/// The bought boards whose pictures are gone from the folder (their item's key and source): no longer kept.
pub fn take_missing() -> Vec<(u32, u8)> {
    // (the folder itself not there (or not readable): nothing taken for gone)
    if !dir().is_some_and(|d| d.is_dir()) {
        return Vec::new();
    }
    with_owned(|m| {
        let gone: Vec<(u32, u8)> = m.iter().filter(|(_, n)| !exists(n)).map(|(k, _)| *k).collect();
        if !gone.is_empty() {
            m.retain(|k, _| !gone.contains(k));
            save_owned(m);
        }
        gone
    })
}

fn save_owned(m: &BTreeMap<(u32, u8), String>) {
    let Some(p) = owned_path() else { return };
    let text: String = m.iter().map(|((k, s), n)| format!("{k:08x} {s}\t{n}\n")).collect();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(p, text);
}

pub fn set_player(name: Option<String>) {
    if let Ok(mut p) = PLAYER.lock() {
        *p = name;
    }
}

pub fn player() -> Option<String> {
    PLAYER.lock().ok().and_then(|p| p.clone())
}

pub fn set_shop(list: Vec<(u32, String)>) {
    if let Ok(mut s) = SHOP.lock() {
        *s = list;
    }
}

/// A shop's item's picture of the player's (its key as listed), if it's a custom board.
pub fn shop(key: u32) -> Option<String> {
    SHOP.lock().ok()?.iter().find(|s| s.0 == key).map(|s| s.1.clone())
}
