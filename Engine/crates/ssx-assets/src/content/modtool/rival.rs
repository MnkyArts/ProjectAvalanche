use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use ssx_content::check::Severity;
use ssx_content::manifest::{MANIFEST_FILE, Manifest};
use ssx_content::{ContentId, Kind};
use ssx_formats::attrib::fnv1;
use ssx_formats::ghost::GhostFile;

use super::check::{CheckOptions, Report};
use crate::career::save::ghosts::added::{AddedGhosts, MAX_FILE_LEN, ghosts_path};
use crate::content::data::event_fields as ef;

pub const GHOSTS_DIR: &str = "ghosts";

pub struct RivalExport<'a> {
    pub dir: &'a Path,
    pub save: &'a Path,
    pub event: &'a ContentId,
    pub name: &'a str,
    pub character: &'a str,
    pub catchup: &'a str,
    pub starting_idx: u32,
    pub row: Option<usize>,
    pub force: bool,
}

enum Before {
    File(PathBuf, Option<Vec<u8>>),
    Dir(PathBuf),
}

pub struct Exported {
    pub kept: Option<String>,
    pub errors: usize,
    pub report: Report,
}

pub fn export(x: &RivalExport<'_>, opts: &CheckOptions<'_>) -> Result<Exported> {
    let mut before = Vec::new();
    let done = write(x, &mut before);
    let report = done.as_ref().ok().map(|_| super::check::check(x.dir, opts));
    let errors = match &report {
        Some(Ok(r)) => r.checked.findings.iter().filter(|f| f.severity == Severity::Error).count(),
        _ => 0,
    };
    if done.is_err() || errors > 0 || matches!(report, Some(Err(_))) {
        put_back(before)?;
    }
    let done = done?;
    let report = report.context("the check")??;
    Ok(Exported { kept: (errors == 0).then_some(done), errors, report })
}

fn put_back(before: Vec<Before>) -> Result<()> {
    for b in before.into_iter().rev() {
        match b {
            Before::File(path, Some(b)) => {
                std::fs::write(&path, b).with_context(|| format!("putting back {}", path.display()))?
            }
            Before::File(path, None) => {
                std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?
            }
            Before::Dir(path) => std::fs::remove_dir(&path).with_context(|| format!("removing {}", path.display()))?,
        }
    }
    Ok(())
}

fn write(x: &RivalExport<'_>, before: &mut Vec<Before>) -> Result<String> {
    let manifest_path = x.dir.join(MANIFEST_FILE);
    let manifest_text = std::fs::read_to_string(&manifest_path).with_context(|| manifest_path.display().to_string())?;
    let manifest = Manifest::parse(&manifest_text, &manifest_path).map_err(|e| anyhow::anyhow!("{e}"))?;
    let ns = manifest.resource.name.as_str();
    ensure!(
        x.event.kind() == Kind::Event && x.event.namespace() == ns,
        "{}: not an event of the package {ns}",
        x.event
    );
    let record = manifest.add.get(x.event).and_then(|e| e.files().first().map(|f| f.to_string()));
    let record = record.with_context(|| format!("{}: no [add] entry of the package", x.event))?;
    ensure!(!x.name.contains('/'), "{}: a replay's name is one path segment", x.name);
    let ghost = ContentId::new(ns, Kind::Ghost, x.name).map_err(|e| anyhow::anyhow!("{}: {e}", x.name))?;
    let rel = format!("{GHOSTS_DIR}/{}.bin", x.name);
    match manifest.add.get(&ghost).map(|e| e.files() == [rel.as_str()]) {
        Some(true) if x.force => {}
        Some(true) => bail!("{ghost}: the package has it already (--force replaces it)"),
        Some(false) => bail!("{ghost}: the package names another file for it"),
        None => {}
    }
    let file = x.dir.join(&rel);
    ensure!(
        x.force || std::fs::symlink_metadata(&file).is_err(),
        "{}: exists already (--force replaces it)",
        file.display()
    );
    let store = ghosts_path(x.save);
    let bytes = ssx_rules::read::read_file_at_most(&store, MAX_FILE_LEN as u64)?;
    let ghosts = AddedGhosts::parse(&bytes).with_context(|| store.display().to_string())?;
    let row = ghosts.row(x.event).with_context(|| format!("{}: no own ghost of it in {}", x.event, store.display()))?;
    let slot = row.slot.with_context(|| format!("{}: its best run was kept without a ghost", x.event))?;
    let container = ghosts.container(x.event, slot).context("the row's ghost")?.to_vec();
    let replay = GhostFile::from_container(&container).context("the own ghost")?;
    ssx_content::package::check_ghost_values(&replay).map_err(|e| anyhow::anyhow!("the own ghost: {e}"))?;
    let end = replay.positions()?.last().copied().context("the own ghost has no position")?;
    let record_path = x.dir.join(&record);
    ensure!(
        !std::fs::symlink_metadata(&record_path)?.file_type().is_symlink(),
        "{record}: a link (a package holds none)"
    );
    let record_text = std::fs::read_to_string(&record_path).with_context(|| record_path.display().to_string())?;
    let mut table: toml::Table = record_text.parse().with_context(|| record_path.display().to_string())?;
    let rows = table.get("rivals").and_then(toml::Value::as_table).map_or(0, toml::Table::len);
    let n = x.row.unwrap_or(rows);
    ensure!(n <= rows, "rivals.{n}: the event has {rows} rows (a new one is rivals.{rows})");
    ensure!(n == rows || x.force, "rivals.{n}: the event has it already (--force replaces it)");
    let cells = rival_row(x, &ghost, row.score, end);
    let record_new = match n == rows {
        true => {
            let one = toml::Table::from_iter([(n.to_string(), toml::Value::Table(cells))]);
            let rivals = toml::Table::from_iter([("rivals".to_string(), toml::Value::Table(one))]);
            let head = format!("\n# mod rival: {ghost}, the own ghost of {} (score {})\n", x.event, row.score);
            format!("{record_text}{head}{}", toml::to_string(&rivals)?)
        }
        false => {
            let rivals = table.get_mut("rivals").and_then(toml::Value::as_table_mut).context("the rivals")?;
            rivals.insert(n.to_string(), toml::Value::Table(cells));
            toml::to_string(&table)?
        }
    };
    let back: toml::Table = record_new.parse().with_context(|| format!("{record}: the row does not read back"))?;
    let back = back.get("rivals").and_then(toml::Value::as_table);
    let named = |r: &toml::Table| {
        let cell = r.get(&n.to_string()).and_then(|v| v.get(ef::RIVAL_COLUMNS[1])).and_then(toml::Value::as_str);
        cell == Some(ghost.to_string().as_str())
    };
    ensure!(back.is_some_and(|r| r.len() == rows.max(n + 1) && named(r)), "{record}: its rivals do not read back");
    let manifest_new = with_add(&manifest_text, &manifest_path, &ghost, &rel)?;
    replace(x.dir, &rel, &container, before)?;
    replace(x.dir, &record, record_new.as_bytes(), before)?;
    if let Some(m) = manifest_new {
        replace(x.dir, MANIFEST_FILE, m.as_bytes(), before)?;
    }
    Ok(format!("{rel} ({} bytes), [add] {ghost}, {record}: rivals.{n} (score {})", container.len(), row.score))
}

fn rival_row(x: &RivalExport<'_>, ghost: &ContentId, score: u32, end: [f32; 3]) -> toml::Table {
    let int = toml::Value::Integer;
    let mut t = toml::Table::new();
    t.insert("startingidx".into(), int(x.starting_idx.into()));
    t.insert("ghostid".into(), toml::Value::String(ghost.to_string()));
    t.insert("score".into(), int(score.into()));
    t.insert("tuned_score".into(), int(-1));
    t.insert("characterid".into(), int(fnv1(x.character.as_bytes()).into()));
    t.insert("catchup".into(), int(fnv1(x.catchup.as_bytes()).into()));
    for (k, c) in ef::RIVAL_COLUMNS.iter().enumerate().skip(6) {
        let v = match k - 6 {
            n @ 1..=3 => end[n - 1].to_bits().into(),
            _ => 0,
        };
        t.insert((*c).to_string(), int(v));
    }
    t
}

fn replace(dir: &Path, rel: &str, bytes: &[u8], before: &mut Vec<Before>) -> Result<()> {
    let mut at = dir.to_path_buf();
    let parts: Vec<&str> = rel.split('/').collect();
    for (k, part) in parts.iter().enumerate() {
        ensure!(!part.is_empty() && *part != "." && *part != "..", "{rel}: not a package path");
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() => bail!("{}: a link (a package holds none)", at.display()),
            Ok(m) if k + 1 < parts.len() && !m.is_dir() => bail!("{}: not a folder", at.display()),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && k + 1 < parts.len() => {
                std::fs::create_dir(&at).with_context(|| at.display().to_string())?;
                before.push(Before::Dir(at.clone()));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).with_context(|| at.display().to_string()),
        }
    }
    let file = at.as_path();
    let was = match std::fs::read(file) {
        Ok(b) => Some(b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| file.display().to_string()),
    };
    before.push(Before::File(file.to_path_buf(), was));
    let mut tmp = file.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    tmp.push(".mod-rival.tmp");
    let tmp = file.with_file_name(tmp);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, file).with_context(|| file.display().to_string())
}

fn with_add(text: &str, path: &Path, id: &ContentId, rel: &str) -> Result<Option<String>> {
    let m = Manifest::parse(text, path).map_err(|e| anyhow::anyhow!("{e}"))?;
    if m.add.contains_key(id) {
        return Ok(None);
    }
    let key = toml::Value::String(format!("{}/{}", id.kind().as_str(), id.path()));
    let line = format!("{key} = {}\n", toml::Value::String(rel.to_string()));
    let at = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .find(|&i| text[i..].split('\n').next().is_some_and(|l| l.trim_end() == "[add]"));
    let new = match at.map(|i| i + text[i..].find('\n').map_or(text.len() - i, |n| n + 1)) {
        Some(after) => format!("{}{line}{}", &text[..after], &text[after..]),
        None => format!("{text}\n[add]\n{line}"),
    };
    let m = Manifest::parse(&new, path).map_err(|e| anyhow::anyhow!("the manifest with {id}: {e}"))?;
    ensure!(m.add.get(id).is_some_and(|e| e.files() == [rel]), "the manifest with {id}: the entry does not read back");
    Ok(Some(new))
}

#[cfg(test)]
mod tests;
