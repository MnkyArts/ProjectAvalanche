use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use ssx_content::hash::ContentHash;
use ssx_files::newer::Syntax;

use crate::career::profile::{ATTRIB_CREDITS, ATTRIB_EARNED, Profile, SAVE_FIELD_MAX};

pub const FORMAT: i64 = 1;
pub const MAX_FILE_BYTES: u64 = 4 * 1024;
pub const MAX_ENTRIES: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub save: ContentHash,
    pub credits: i64,
    pub earned: i64,
}

fn field(v: i64) -> i64 {
    v.min(SAVE_FIELD_MAX)
}

impl Entry {
    pub fn of(profile: &Profile, bytes: &[u8]) -> Self {
        Entry { save: ContentHash::of(bytes), credits: profile.credits().max(0), earned: profile.earned().max(0) }
    }

    pub fn beyond_fields(&self) -> bool {
        self.credits > SAVE_FIELD_MAX || self.earned > SAVE_FIELD_MAX
    }

    fn agrees(&self, profile: &Profile) -> bool {
        field(self.credits) == profile.credits() && field(self.earned) == profile.earned()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreditsRecord {
    saves: Vec<Entry>,
    kept: Option<Entry>,
}

fn beside(save: &Path, suffix: &str) -> PathBuf {
    let mut name = save.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(suffix);
    save.with_file_name(name)
}

// PORT(choice): the credits past the save's 32-bit fields are kept in a file of the port's beside the save (`BILL` and
// `EARN` whole, for the save file of a hash: the one written, the one on disk, so a write cut between the two files
// leaves a pair that loads, and the packages' kept copy), so the save stays the console's format; the console has no
// such values, it clamps both to 0x7FFFFFFF (`Profile_AddCredits` 0x824A9DF8).
pub fn record_path(save: &Path) -> PathBuf {
    beside(save, ".credits.toml")
}

impl CreditsRecord {
    pub fn for_write(new: Entry, on_disk: Option<Entry>, kept: Option<Entry>) -> Self {
        let mut saves = vec![new];
        saves.extend(on_disk.filter(|e| e.save != new.save));
        CreditsRecord { saves, kept }
    }

    pub fn saves(&self) -> &[Entry] {
        &self.saves
    }

    pub fn kept(&self) -> Option<Entry> {
        self.kept
    }

    pub fn for_save(&self, hash: &ContentHash) -> Option<&Entry> {
        self.saves.iter().chain(&self.kept).find(|e| e.save == *hash)
    }

    pub fn write(&self) -> String {
        let mut out = format!(
            "format = {FORMAT}\n\n# a save's balance (BILL) and lifetime earnings (EARN) whole, by the BLAKE3 hash of the \
             save file\n"
        );
        let entry = |e: &Entry| format!("hash = \"{}\"\ncredits = {}\nearned = {}\n", e.save, e.credits, e.earned);
        for e in &self.saves {
            out.push_str(&format!("\n[[save]]\n{}", entry(e)));
        }
        if let Some(e) = &self.kept {
            out.push_str(&format!("\n[kept]\n{}", entry(e)));
        }
        out
    }

    pub fn parse(text: &str) -> Result<CreditsRecord, String> {
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(format!("{} bytes (at most {MAX_FILE_BYTES})", text.len()));
        }
        Syntax::Toml.check(text.as_bytes(), FORMAT).map_err(|newer| newer.to_string())?;
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
        if let Some(k) = table.keys().find(|k| !matches!(k.as_str(), "format" | "save" | "kept")) {
            return Err(format!("unknown key {}", ssx_core::text::quoted(k)));
        }
        match table.get("format").and_then(toml::Value::as_integer) {
            Some(FORMAT) => {}
            Some(f) => return Err(format!("format {f} (this game reads {FORMAT})")),
            None => return Err("no integer `format`".into()),
        }
        let saves = match table.get("save") {
            Some(toml::Value::Array(a)) => a.as_slice(),
            Some(_) => return Err("`save` is no array of tables".into()),
            None => &[],
        };
        if saves.len() > MAX_ENTRIES {
            return Err(format!("{} saves (at most {MAX_ENTRIES})", saves.len()));
        }
        let mut out = CreditsRecord::default();
        for (i, s) in saves.iter().enumerate() {
            let entry = parse_entry(s).map_err(|e| format!("save {i}: {e}"))?;
            if out.saves.iter().any(|e| e.save == entry.save) {
                return Err(format!("save {i}: the hash {} is named twice", entry.save));
            }
            out.saves.push(entry);
        }
        out.kept = table.get("kept").map(parse_entry).transpose().map_err(|e| format!("kept: {e}"))?;
        Ok(out)
    }

    pub fn read_file(save: &Path) -> Result<Option<CreditsRecord>> {
        let path = record_path(save);
        let file = match ssx_files::open_plain(&path) {
            Ok(Some(f)) => f,
            Ok(None) => anyhow::bail!("{}: not a plain file", path.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(anyhow::anyhow!("{}: {}", path.display(), e.io())),
        };
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(file, MAX_FILE_BYTES + 1), &mut bytes)
            .with_context(|| path.display().to_string())?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            anyhow::bail!("{}: more than {MAX_FILE_BYTES} bytes", path.display());
        }
        let text = std::str::from_utf8(&bytes).with_context(|| format!("{}: not UTF-8", path.display()))?;
        CreditsRecord::parse(text).map(Some).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))
    }

    pub fn apply(&self, hash: &ContentHash, profile: &mut Profile) -> Applied {
        let Some(&entry) = self.for_save(hash) else { return Applied::NotForThisSave };
        if !entry.agrees(profile) {
            return Applied::Disagrees(entry);
        }
        if entry.credits > SAVE_FIELD_MAX {
            profile.attribs.insert(ATTRIB_CREDITS, entry.credits);
        }
        if entry.earned > SAVE_FIELD_MAX {
            profile.attribs.insert(ATTRIB_EARNED, entry.earned);
        }
        Applied::Taken(entry)
    }
}

fn parse_entry(v: &toml::Value) -> Result<Entry, String> {
    let Some(t) = v.as_table() else { return Err("no table".into()) };
    if let Some(k) = t.keys().find(|k| !matches!(k.as_str(), "hash" | "credits" | "earned")) {
        return Err(format!("unknown key {}", ssx_core::text::quoted(k)));
    }
    let save = t
        .get("hash")
        .and_then(toml::Value::as_str)
        .ok_or("no string `hash`")?
        .parse::<ContentHash>()
        .map_err(|e| e.to_string())?;
    let amount = |name: &str| match t.get(name).and_then(toml::Value::as_integer) {
        Some(v) if v >= 0 => Ok(v),
        _ => Err(format!("`{name}` is no integer of 0 or more")),
    };
    Ok(Entry { save, credits: amount("credits")?, earned: amount("earned")? })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Applied {
    NoRecord,
    Taken(Entry),
    NotForThisSave,
    Disagrees(Entry),
    Unread(String),
}

pub fn apply_record(save: &Path, hash: &ContentHash, profile: &mut Profile) -> (Applied, Option<Entry>) {
    match CreditsRecord::read_file(save) {
        Ok(Some(r)) => (r.apply(hash, profile), r.kept),
        Ok(None) => (Applied::NoRecord, None),
        Err(e) => (Applied::Unread(format!("{e:#}")), None),
    }
}

pub fn needed(save: &Path, new: &Entry, on_disk: Option<&Entry>, kept: Option<&Entry>) -> bool {
    new.beyond_fields()
        || on_disk.is_some_and(Entry::beyond_fields)
        || kept.is_some_and(Entry::beyond_fields)
        || std::fs::symlink_metadata(record_path(save)).is_ok()
}

pub fn write_record(save: &Path, record: &CreditsRecord, unread: bool) -> Result<Option<PathBuf>> {
    let path = record_path(save);
    Syntax::Toml.check_file(&path, FORMAT).map_err(|newer| anyhow::anyhow!("{}: {newer}", path.display()))?;
    let mut aside = None;
    if unread && std::fs::symlink_metadata(&path).is_ok() {
        let names = (1..100).map(|n| beside(save, &format!(".credits.unread{n}")));
        let moved =
            ssx_files::move_aside(&path, names).map_err(|e| anyhow::anyhow!("{}: {}", path.display(), e.io()))?;
        aside = Some(moved.with_context(|| format!("{}: a hundred unread records are kept already", path.display()))?);
    }
    ssx_files::replace(&path, record.write().as_bytes(), &ssx_files::Options::new())
        .map_err(|e| anyhow::anyhow!("{}: {}", path.display(), e.io()))?;
    Ok(aside)
}

#[cfg(test)]
mod tests;
