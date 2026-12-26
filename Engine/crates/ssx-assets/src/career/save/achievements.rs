use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use ssx_files::newer::Syntax;

pub const FORMAT: i64 = 1;
pub const MAX_FILE_BYTES: u64 = 16 * 1024;
pub const MAX_UNLOCKED: usize = 256;
pub const MAX_TIME: i64 = 253_402_300_799;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unlocked {
    times: BTreeMap<u16, i64>,
}

fn beside(save: &Path, suffix: &str) -> PathBuf {
    let mut name = save.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(suffix);
    save.with_file_name(name)
}

// PORT(choice): a profile's unlocked achievements are kept in a file of the port's beside the save (each id and the
// time of its first unlock, at most 256 rows, 16 KiB), so the save stays the console's format; the console's unlocks
// went to the signed-in Xbox profile (the achievement manager's XAM write, `XMsgStartIORequest` app 0xFB message
// 0xB0008 at 0x8287CAE0), which kept them and their times.
pub fn record_path(save: &Path) -> PathBuf {
    beside(save, ".achievements.toml")
}

fn time_ok(time: i64) -> bool {
    (1..=MAX_TIME).contains(&time)
}

impl Unlocked {
    pub fn len(&self) -> usize {
        self.times.len()
    }

    pub fn is_empty(&self) -> bool {
        self.times.is_empty()
    }

    pub fn contains(&self, id: u16) -> bool {
        self.times.contains_key(&id)
    }

    pub fn time(&self, id: u16) -> Option<i64> {
        self.times.get(&id).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = (u16, i64)> + '_ {
        self.times.iter().map(|(&id, &t)| (id, t))
    }

    pub fn unlock(&mut self, id: u16, time: i64) -> bool {
        if self.times.contains_key(&id) || self.times.len() >= MAX_UNLOCKED {
            return false;
        }
        self.times.insert(id, time.clamp(1, MAX_TIME));
        true
    }

    pub fn merge(&mut self, other: impl IntoIterator<Item = (u16, i64)>) -> (Vec<u16>, bool) {
        let (mut added, mut changed) = (Vec::new(), false);
        for (id, time) in other {
            let time = time.clamp(1, MAX_TIME);
            let room = self.times.len() < MAX_UNLOCKED;
            match self.times.get_mut(&id) {
                Some(held) if time < *held => (*held, changed) = (time, true),
                Some(_) => {}
                None if room => {
                    self.times.insert(id, time);
                    added.push(id);
                }
                None => {}
            }
        }
        let changed = changed || !added.is_empty();
        (added, changed)
    }

    pub fn write(&self) -> String {
        let mut out =
            format!("format = {FORMAT}\n\n# achievement id = first unlock (seconds since 1970, UTC)\n[unlocked]\n");
        for (id, time) in &self.times {
            out.push_str(&format!("{id} = {time}\n"));
        }
        out
    }

    pub fn parse(text: &str, known: impl Fn(u16) -> bool) -> Result<Unlocked, String> {
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(format!("{} bytes (at most {MAX_FILE_BYTES})", text.len()));
        }
        Syntax::Toml.check(text.as_bytes(), FORMAT).map_err(|newer| newer.to_string())?;
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
        if let Some(k) = table.keys().find(|k| *k != "format" && *k != "unlocked") {
            return Err(format!("unknown key {}", ssx_core::text::quoted(k)));
        }
        match table.get("format").and_then(toml::Value::as_integer) {
            Some(FORMAT) => {}
            Some(f) => return Err(format!("format {f} (this game reads {FORMAT})")),
            None => return Err("no integer `format`".into()),
        }
        let rows = match table.get("unlocked") {
            Some(toml::Value::Table(t)) => t,
            Some(_) => return Err("`unlocked` is no table".into()),
            None => return Ok(Unlocked::default()),
        };
        if rows.len() > MAX_UNLOCKED {
            return Err(format!("{} achievements (at most {MAX_UNLOCKED})", rows.len()));
        }
        let mut out = Unlocked::default();
        for (key, v) in rows {
            let canonical = key.bytes().all(|b| b.is_ascii_digit()) && (key == "0" || !key.starts_with('0'));
            let id = key.parse::<u16>().ok().filter(|&id| canonical && known(id));
            let Some(id) = id else {
                return Err(format!("{} is no achievement id of the game", ssx_core::text::quoted(key)));
            };
            match v.as_integer() {
                Some(t) if time_ok(t) => out.times.insert(id, t),
                _ => return Err(format!("achievement {id}: the time is no integer in 1 ..= {MAX_TIME}")),
            };
        }
        Ok(out)
    }

    pub fn read_file(save: &Path, known: impl Fn(u16) -> bool) -> Result<Option<Unlocked>> {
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
        Unlocked::parse(text, known).map(Some).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))
    }
}

pub fn write_record(save: &Path, record: &Unlocked, unread: bool) -> Result<Option<PathBuf>> {
    let path = record_path(save);
    Syntax::Toml.check_file(&path, FORMAT).map_err(|newer| anyhow::anyhow!("{}: {newer}", path.display()))?;
    let mut aside = None;
    if unread && std::fs::symlink_metadata(&path).is_ok() {
        let names = (1..100).map(|n| beside(save, &format!(".achievements.unread{n}")));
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
