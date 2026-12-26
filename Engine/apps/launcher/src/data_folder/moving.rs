use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ssx_assets::app_folder::dev;
use ssx_assets::copy::{self, COPY_OF};
use ssx_assets::folder::{self, State};
use ssx_assets::owned::{NoList, Owned};
use ssx_assets::settings_file;
use ssx_assets::setup::{self, Progress};
use ssx_content::hash::ContentHash;
use ssx_install::machine::{self, Machine};
use ssx_install::place::{self, Asked, Kind, Refusal, Warning};
use ssx_update::disk::{Files, Patient};
use ssx_update::types::Platform;

// PORT(choice): a move of the unpacked game data (12 928 files, 4 744 531 892 bytes on the one disc measured) is a
// rename when the new folder is on the same volume and the old one holds only the setup's own files, else a copy
// that is checked against the setup's rows and read back, then the settings switched, then the old files deleted by
// their list; this journal carries it over a cut (power, a kill) to the next start. The console read its disc and
// had no unpacked copy to move.
pub const JOURNAL: &str = "game-data-move.json";
const FORMAT: u64 = 1;
const MAX_JOURNAL: u64 = 64 << 10;
const SETTINGS: &str = "settings.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    pub format: u64,
    pub from: PathBuf,
    pub to: PathBuf,
    pub index: String,
    pub settings: Vec<Named>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Named {
    pub app: PathBuf,
    pub was: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Rename,
    Copy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub from: PathBuf,
    pub to: PathBuf,
    pub way: Way,
    pub bytes: u64,
    pub free: u64,
    pub others: bool,
    pub warnings: Vec<Warning>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    Move(Planned),
    Use(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    Refused(Refusal),
    NotWhole(String),
    Same,
    Inside,
    NotText,
    OtherData(PathBuf),
    Pending,
    Failed(String),
}

impl Why {
    pub fn words(&self) -> String {
        match self {
            Why::Refused(refusal) => crate::folder_words::refusal(refusal, Kind::GameData),
            Why::NotWhole(state) => {
                format!("The game data are not whole ({state}): repair them first, then move them.")
            }
            Why::Same => "The game data are in this folder already.".into(),
            Why::Inside => "The new folder cannot be inside the old one, nor the old one inside the new one.".into(),
            Why::NotText => {
                "A folder whose name has characters this system cannot write as text cannot be used.".into()
            }
            Why::OtherData(path) => format!(
                "{} holds other game data that are not whole. Repair them there, or choose another folder.",
                path.display()
            ),
            Why::Pending => "A move of the game data is under way: go on with it, or undo it, first.".into(),
            Why::Failed(why) => why.clone(),
        }
    }
}

pub const LONGEST_PATH: usize = 91 + ".partial-7".len();
pub const DISC_BYTES: u64 = 4_744_531_892;
pub const LARGEST_FILE: u64 = 237_079_092;

pub fn base(app: &Path) -> PathBuf {
    match app.parent() {
        Some(above) if dev::is_copy(app) => above.to_path_buf(),
        _ => app.to_path_buf(),
    }
}

fn apps(base: &Path) -> Vec<PathBuf> {
    let copy = dev::of(base);
    if copy != base && dev::is_copy(&copy) { vec![base.to_path_buf(), copy] } else { vec![base.to_path_buf()] }
}

pub fn pending(app: &Path) -> Result<Option<Journal>, String> {
    let base = base(app);
    let path = base.join(JOURNAL);
    let bytes = match ssx_update::disk::bytes(&path, MAX_JOURNAL) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let unusable = |why: String| format!("{}: {why}", path.display());
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| unusable(e.to_string()))?;
    match value.get("format").and_then(Value::as_u64) {
        Some(FORMAT) => {}
        Some(n) if n > FORMAT => {
            return Err(unusable(format!("a later version's move (format {n}): use that version")));
        }
        _ => return Err(unusable("no known format".into())),
    }
    let journal: Journal = serde_json::from_value(value).map_err(|e| unusable(e.to_string()))?;
    let ours = apps(&base);
    let fits = journal.from.is_absolute()
        && journal.to.is_absolute()
        && !place::is_below(&journal.to, &journal.from)
        && !place::is_below(&journal.from, &journal.to)
        && journal.settings.iter().all(|named| ours.contains(&named.app));
    if !fits {
        return Err(unusable("not a move of this folder's game data".into()));
    }
    Ok(Some(journal))
}

fn is_whole(dir: &Path, index: &str) -> bool {
    matches!(folder::state(dir), State::Complete { marked: true, .. } | State::NoExecutable { .. })
        && digest(dir).as_deref() == Some(index)
}

fn digest(dir: &Path) -> Option<String> {
    let text = folder::read_index(dir).ok()??;
    Some(ContentHash::of(text.as_bytes()).to_string())
}

fn no_game_plays(base: &Path) -> Result<(), String> {
    for app in apps(base) {
        if app.join(ssx_assets::profiles::PROFILES_DIR).is_dir() {
            let store = ssx_assets::profiles::Store::new(&app);
            drop(
                store
                    .hold_still()
                    .map_err(|e| format!("the game is running ({e}): close it, then move the game data"))?,
            );
        }
    }
    Ok(())
}

pub fn plan(app: &Path, from: &Path, picked: &Path, machine: &dyn Machine) -> Result<Plan, Why> {
    let base = base(app);
    if pending(&base).map_err(Why::Failed)?.is_some() {
        return Err(Why::Pending);
    }
    let state = folder::state(from);
    let owned = match (&state, Owned::of(from)) {
        (State::Complete { marked: true, .. } | State::NoExecutable { .. }, Ok(owned)) => owned,
        (_, Err(NoList::Unreadable(why))) => return Err(Why::NotWhole(why)),
        _ => return Err(Why::NotWhole(state.to_string())),
    };
    let asked = Asked {
        kind: Kind::GameData,
        platform: Platform::this().ok_or_else(|| Why::Failed("no build of this system".into()))?,
        bytes: 0,
        largest_file: owned.files.values().copied().max().unwrap_or(0),
        longest_path: LONGEST_PATH,
        player_folder: Some(&base),
    };
    let place = place::judge(picked, &asked, machine).map_err(Why::Refused)?;
    let to = place.folder;
    let from = place::without_mark(owned.folder.clone());
    if place::is_below(&to, &from) && place::is_below(&from, &to) {
        return Err(Why::Same);
    }
    if place::is_below(&to, &from) || place::is_below(&from, &to) {
        return Err(Why::Inside);
    }
    if to.to_str().is_none() {
        return Err(Why::NotText);
    }
    if place.holds == ssx_install::found::Contents::GameDataOnly {
        return match folder::state(&to) {
            State::Complete { .. } | State::NoExecutable { .. } => Ok(Plan::Use(to)),
            _ => Err(Why::OtherData(to)),
        };
    }
    let there = to.ancestors().find(|dir| dir.is_dir()).unwrap_or(&to);
    let alone = owned.is_alone().map_err(|e| Why::Failed(format!("{}: {e}", owned.folder.display())))?;
    let same = machine::same_volume(&from, there).unwrap_or(false);
    let (way, bytes) = (if alone && same { Way::Rename } else { Way::Copy }, owned.bytes());
    if way == Way::Copy && place.free < bytes {
        return Err(Why::Refused(Refusal::NoSpace { needed: bytes, free: place.free }));
    }
    Ok(Plan::Move(Planned { from, to, way, bytes, free: place.free, others: !alone, warnings: place.warnings }))
}

#[derive(Clone, Debug, Default)]
pub struct Now {
    pub step: String,
    pub done: u64,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub to: PathBuf,
    pub way: Way,
    pub left: Option<String>,
}

pub fn start(
    app: &Path,
    planned: &Planned,
    files: &dyn Files,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&Now),
) -> Result<Moved, String> {
    let base = base(app);
    no_game_plays(&base)?;
    let index = digest(&planned.from).ok_or("the game data's content index cannot be read")?;
    let mut settings = Vec::new();
    for app in apps(&base) {
        let named = setup::data_dir_of(&app);
        let real = real(&named);
        if place::is_below(&real, &planned.from) && place::is_below(&planned.from, &real) {
            let path = app.join(SETTINGS);
            let members = settings_file::read_object(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let was = members.get("game_data").and_then(Value::as_str).map(str::to_owned);
            settings.push(Named { app, was });
        }
    }
    let journal = Journal { format: FORMAT, from: planned.from.clone(), to: planned.to.clone(), index, settings };
    let bytes = serde_json::to_vec_pretty(&journal).map_err(|e| e.to_string())?;
    match ssx_files::create(&base.join(JOURNAL), &bytes, &ssx_files::Options::new()) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(Why::Pending.words()),
        Err(e) => return Err(e.to_string()),
    }
    go_on(app, files, cancel, progress)
}

pub fn go_on(
    app: &Path,
    files: &dyn Files,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&Now),
) -> Result<Moved, String> {
    let base = base(app);
    let journal = pending(&base)?.ok_or("no move of the game data is under way")?;
    let (from, to) = (&journal.from, &journal.to);
    let mut way = Way::Copy;
    if !is_whole(to, &journal.index) {
        if !is_whole(from, &journal.index) {
            return Err(format!(
                "The game data in {} are not whole any more, and their copy in {} is not finished: undo the move, \
                 then repair them.",
                from.display(),
                to.display()
            ));
        }
        no_game_plays(&base)?;
        if renamed(&journal, files)? {
            way = Way::Rename;
        } else {
            let mut told =
                |p: &Progress| progress(&Now { step: p.archive.clone(), done: p.bytes_done, total: p.bytes_total });
            copy::copy(from, to, cancel, &mut told).map_err(|e| match e.is::<setup::Cancelled>() {
                true => "The move was stopped. Go on with it, or undo it.".to_owned(),
                false => format!("{e:#}"),
            })?;
        }
        if !is_whole(to, &journal.index) {
            return Err(format!("{}: the game data there are not whole after the move", to.display()));
        }
    }
    switch(&journal)?;
    let left = old_files(&base, &journal, files, progress).err();
    if left.is_none() {
        remove_journal(&base, files)?;
    }
    Ok(Moved { to: to.clone(), way, left })
}

fn renamed(journal: &Journal, files: &dyn Files) -> Result<bool, String> {
    use ssx_update::disk::{Found, look};
    let (from, to) = (&journal.from, &journal.to);
    if !Owned::of(from).is_ok_and(|owned| owned.is_alone().unwrap_or(false)) {
        return Ok(false);
    }
    let Some(there) = to.ancestors().find(|dir| dir.is_dir()) else { return Ok(false) };
    if !machine::same_volume(from, there).unwrap_or(false) {
        return Ok(false);
    }
    let disk = Patient::new(files);
    match look(to) {
        Ok(Found::Nothing) => {}
        Ok(Found::Folder) if disk.run(|files| files.remove_folder(to)).unwrap_or(false) => {}
        _ => return Ok(false),
    }
    if let Some(above) = to.parent() {
        disk.run(|files| files.make_folder(above)).map_err(|e| format!("{}: {e}", above.display()))?;
    }
    drop(setup::hold_folder(from).map_err(|e| format!("{e:#}"))?);
    Ok(disk.run(|files| files.move_new(from, to)).is_ok())
}

fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).map(place::without_mark).unwrap_or_else(|_| path.to_path_buf())
}

fn switch(journal: &Journal) -> Result<(), String> {
    let to = journal.to.to_str().ok_or_else(|| Why::NotText.words())?;
    for named in &journal.settings {
        let path = named.app.join(SETTINGS);
        let app = real(&named.app);
        let default = app.join(ssx_install::GAME_DATA);
        let is_default = place::is_below(&journal.to, &default) && place::is_below(&default, &journal.to);
        let switched = settings_file::update_object(&path, |members| {
            let now = members.get("game_data").and_then(Value::as_str).map(str::to_owned);
            if now == named.was {
                if is_default {
                    members.remove("game_data");
                } else {
                    members.insert("game_data".into(), Value::from(to));
                }
            }
            Ok(())
        });
        switched.map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

fn old_files(base: &Path, journal: &Journal, files: &dyn Files, progress: &mut dyn FnMut(&Now)) -> Result<(), String> {
    let from = &journal.from;
    if matches!(ssx_update::disk::look(from), Ok(ssx_update::disk::Found::Nothing)) {
        return Ok(());
    }
    if digest(from).is_some_and(|index| index != journal.index) {
        return Ok(());
    }
    no_game_plays(base)?;
    progress(&Now { step: "deleting the old files".into(), ..Now::default() });
    super::delete(from, files).map_err(|why| {
        format!(
            "The game data are in {} now, but their old files in {} are not all deleted: {why}",
            journal.to.display(),
            from.display()
        )
    })
}

fn remove_journal(base: &Path, files: &dyn Files) -> Result<(), String> {
    let path = base.join(JOURNAL);
    Patient::new(files).run(|files| files.remove(&path)).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn undo(app: &Path, files: &dyn Files) -> Result<(), String> {
    let base = base(app);
    let Some(journal) = pending(&base)? else { return Ok(()) };
    let to = &journal.to;
    if is_whole(to, &journal.index) {
        return Err("The copy is whole already: the move is finished instead.".into());
    }
    let copying = setup::marker(to)
        .ok()
        .flatten()
        .is_some_and(|marker| marker[COPY_OF] == journal.index.as_str() && marker["complete"] == Value::Bool(false));
    if copying || super::leftover(to) {
        super::delete(to, files)?;
    }
    remove_journal(&base, files)
}

pub fn forget(app: &Path, files: &dyn Files) -> Result<(), String> {
    let base = base(app);
    let Some(journal) = pending(&base)? else { return Ok(()) };
    if !is_whole(&journal.to, &journal.index) {
        return Err("The move is not finished: go on with it, or undo it.".into());
    }
    switch(&journal)?;
    remove_journal(&base, files)
}

#[cfg(test)]
mod tests;
