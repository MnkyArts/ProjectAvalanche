use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use ssx_content::hash::ContentHash;

use super::super::folder::{self, INDEX_FILE, State, read_index};
use super::super::rows;
use super::super::setup::{
    Cancelled, MARKER, MARKER_FORMAT, Progress, hold_folder, marker, not_newer, safe_relative, write_marker,
};
use super::{Buffers, COMMIT_THREADS, Outcome, Progressing, place_stream, real_folders, sync_folders};

// PORT(choice): a copy is whole only when the marker no longer names `copy_of`; until then the folder is a copy under
// way that the next call goes on with (files already in place and matching their row are kept) and that nothing
// reads as game data. The console had no unpacked game data and so no copy of it.
pub const COPY_OF: &str = "copy_of";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Copied {
    pub files: usize,
    pub bytes: u64,
    pub kept: usize,
}

pub fn copy(from: &Path, to: &Path, cancel: &AtomicBool, progress: &mut dyn FnMut(&Progress)) -> Result<Copied> {
    let _from = hold_folder(from)?;
    let source = folder::check(from);
    let whole = matches!(source.state, State::Complete { marked: true, .. } | State::NoExecutable { .. });
    let (Some(index), true) = (source.index, whole) else {
        bail!("{}: the game data there are not whole ({}): repair them first", from.display(), source.state);
    };
    let text = read_index(from).map_err(anyhow::Error::msg)?.context("the index vanished")?;
    let mut finished = marker(from).map_err(anyhow::Error::msg)?.context("the marker vanished")?;
    let digest = ContentHash::of(text.as_bytes()).to_string();
    ssx_files::create_dir_all(to).with_context(|| format!("creating {}", to.display()))?;
    let _to = hold_folder(to)?;
    not_newer(to, MARKER, MARKER_FORMAT)?;
    match marker(to).map_err(anyhow::Error::msg)? {
        Some(m) if m["complete"] == json!(true) && m["content_index"]["blake3"] == json!(digest) => {
            if folder::state(to).is_complete() {
                return Ok(Copied { files: index.entries.len(), bytes: 0, kept: index.entries.len() });
            }
            bail!("{}: holds game data of the same disc that are not whole: repair them there instead", to.display());
        }
        Some(m) if m[COPY_OF] == json!(digest) && m["complete"] == json!(false) => {}
        Some(_) => bail!("{}: holds other game data", to.display()),
        None => only_the_lock(to)?,
    }
    let copying = json!({ "format": MARKER_FORMAT, "complete": false, "finished": {}, COPY_OF: digest });
    write_marker(to, &copying)?;
    rows::write(to, &index)?;

    let total: u64 = index.entries.values().map(|(size, _)| size).sum();
    let mut p = Progress {
        archive: "copying".into(),
        archive_count: 2,
        files_total: index.entries.len(),
        bytes_total: total,
        ..Default::default()
    };
    let mut copied = Copied { files: index.entries.len(), ..Default::default() };
    let mut folders = BTreeSet::new();
    let mut checked = BTreeSet::new();
    let mut bufs = Buffers::new();
    ssx_files::committing(COMMIT_THREADS, |commits| -> Result<()> {
        for (path, (size, hash)) in &index.entries {
            if cancel.load(Ordering::Relaxed) {
                return Err(Cancelled.into());
            }
            let rel = safe_relative(path).with_context(|| format!("unusable path {path:?} in the index"))?;
            let (source, dest) = (from.join(&rel), to.join(&rel));
            let dir = dest.parent().context("an index path has a folder")?;
            real_folders(to, dir, &mut checked)?;
            let mut reader =
                ssx_files::open_plain(&source)?.with_context(|| format!("{}: not a plain file", source.display()))?;
            let mut job = Progressing { cancel, p: &mut p, progress: &mut *progress };
            let base = job.p.bytes_done;
            let placed = place_stream(&mut reader, 0, *size, &dest, &mut bufs, &mut job, commits)?;
            if placed.hash != *hash || placed.size != *size {
                bail!("{}: not the file its index lists (repair the game data, then move them)", source.display());
            }
            if placed.outcome == Outcome::Kept {
                copied.kept += 1;
            } else {
                folders.insert(dir.to_path_buf());
                copied.bytes += size;
            }
            p.files_done += 1;
            p.bytes_done = base + size;
            progress(&p);
        }
        Ok(())
    })?;
    sync_folders(to, &folders)?;

    p = Progress { archive: "checking".into(), archive_index: 1, ..p };
    p.files_done = 0;
    p.bytes_done = 0;
    for (path, (size, hash)) in &index.entries {
        if cancel.load(Ordering::Relaxed) {
            return Err(Cancelled.into());
        }
        let dest = to.join(safe_relative(path).context("checked above")?);
        if read_hash(&dest, &mut bufs.file)? != (*size, *hash) {
            bail!(
                "{}: the copy differs from the file it was copied from (the drive?): start the move again",
                dest.display()
            );
        }
        p.files_done += 1;
        p.bytes_done += size;
        progress(&p);
    }
    ssx_files::replace(&to.join(INDEX_FILE), text.as_bytes(), &ssx_files::Options::new())
        .with_context(|| format!("writing {}", to.join(INDEX_FILE).display()))?;
    if let Value::Object(members) = &mut finished {
        members.remove(COPY_OF);
    }
    write_marker(to, &finished)?;
    rows::remove(to)?;
    match folder::state(to) {
        State::Complete { marked: true, .. } | State::NoExecutable { .. } => Ok(copied),
        other => bail!("{}: the copy is not whole after all ({other})", to.display()),
    }
}

fn read_hash(path: &Path, buf: &mut [u8]) -> Result<(u64, ContentHash)> {
    let mut file = ssx_files::open_plain(path)?.with_context(|| format!("{}: not a plain file", path.display()))?;
    let (mut h, mut size) = (blake3::Hasher::new(), 0u64);
    loop {
        let n = file.read(buf).with_context(|| format!("reading {}", path.display()))?;
        if n == 0 {
            return Ok((size, ContentHash(*h.finalize().as_bytes())));
        }
        h.update(&buf[..n]);
        size += n as u64;
    }
}

fn only_the_lock(to: &Path) -> Result<()> {
    for entry in fs::read_dir(to).with_context(|| format!("reading {}", to.display()))? {
        let name = entry?.file_name();
        if name != super::super::setup::SETUP_LOCK {
            bail!(
                "{}: not empty ({}): the game data are copied into an empty folder",
                to.display(),
                Path::new(&name).display()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
