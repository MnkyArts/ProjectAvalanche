use std::ffi::OsStr;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use bevy::log::info;
use ssx_content::user::{FileKind, UserFolder, extensions};

pub(super) fn cap(kind: FileKind) -> u64 {
    match kind {
        FileKind::Image => ssx_content::texture::Limits::default().max_file_bytes,
        FileKind::Audio => ssx_content::audio::Limits::music().max_file_bytes,
        FileKind::Movie => ssx_content::movie::Limits::default().max_file_bytes,
    }
}

/// The extensions a picker offers: a kind's own, and for a movie the other videos, converted.
pub(super) fn picked_extensions(kind: FileKind) -> Vec<&'static str> {
    let mut all = extensions(kind).to_vec();
    if kind == FileKind::Movie {
        all.extend_from_slice(super::convert::OTHER_VIDEOS);
    }
    all
}

pub(super) fn take(root: &Path, package: &str, kind: FileKind, path: &Path) -> Result<(FileKind, String), String> {
    let ext = path.extension().and_then(OsStr::to_str).map(str::to_ascii_lowercase).unwrap_or_default();
    let stem = path.file_stem().and_then(OsStr::to_str).unwrap_or(kind.name()).to_string();
    // (a video the game can't play as it is (an MP4, a VP9 WebM...) converted first)
    if kind == FileKind::Movie && (ext == "webm" || super::convert::OTHER_VIDEOS.contains(&ext.as_str())) {
        if ext == "webm" {
            match take_as(root, package, kind, path, "webm", stem.clone()) {
                Ok(taken) => return Ok(taken),
                Err(why) => info!("scripts: {package}: the picked video doesn't play as it is ({why}): converting it"),
            }
        }
        let converted = super::convert::to_webm(path)?;
        let taken = take_as(root, package, kind, &converted, "webm", stem);
        let _ = std::fs::remove_file(&converted);
        return taken;
    }
    take_as(root, package, kind, path, &ext, stem)
}

fn take_as(
    root: &Path,
    package: &str,
    kind: FileKind,
    path: &Path,
    ext: &str,
    stem: String,
) -> Result<(FileKind, String), String> {
    if !extensions(kind).contains(&ext) {
        return Err(format!("not a file of the kind {} (.{})", kind.name(), extensions(kind).join(", .")));
    }
    let max = cap(kind);
    let mut source = open_source(path, max)?;
    let folder = UserFolder::open(root, package)?;
    let staged = folder.stage(kind, &mut source, max)?;
    drop(source);
    let checked = folder.open_staged(&staged, max).and_then(|(file, len)| check(kind, ext, file, len));
    let (what, staged, ext) = match checked {
        Ok(Checked { what, scaled: None }) => (what, staged, ext),
        Ok(Checked { what, scaled: Some(png) }) => {
            folder.drop_staged(staged);
            (what, folder.stage(kind, &mut png.as_slice(), max)?, "png")
        }
        Err(why) => {
            folder.drop_staged(staged);
            return Err(why);
        }
    };
    let name = match folder.free_name(kind, &stem) {
        Ok(name) => name,
        Err(why) => {
            folder.drop_staged(staged);
            return Err(why);
        }
    };
    folder.take_staged(staged, &name, ext)?;
    folder.set_title(kind, &name, &stem);
    info!("scripts: {package}: a picked {} taken as {name} ({what})", kind.name());
    Ok((kind, name))
}

fn open_source(path: &Path, max: u64) -> Result<std::fs::File, String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NONBLOCK);
    let file = options.open(path).map_err(|e| format!("the file cannot be read ({})", e.kind()))?;
    let meta = file.metadata().map_err(|e| format!("the file cannot be read ({})", e.kind()))?;
    if !meta.is_file() {
        return Err("not a regular file".into());
    }
    if meta.len() > max {
        return Err(format!("{} bytes, over the cap of {max}", meta.len()));
    }
    Ok(file)
}

struct Checked {
    what: String,
    scaled: Option<Vec<u8>>,
}

impl From<String> for Checked {
    fn from(what: String) -> Self {
        Checked { what, scaled: None }
    }
}

fn check(kind: FileKind, ext: &str, mut file: std::fs::File, len: u64) -> Result<Checked, String> {
    use ssx_content::user::picture::{self, Taken};
    let name = format!("picked.{ext}");
    match kind {
        FileKind::Image => match picture::take(&name, &read_all(&mut file, len)?)? {
            Taken::AsItIs { width, height } => Ok(format!("{width} × {height}").into()),
            Taken::Scaled { png, width, height, from: (w, h) } => {
                let limits = ssx_content::texture::Limits::default();
                let settings = ssx_content::texture::TextureSettings::default();
                let t = ssx_content::texture::decode_file("scaled.png", &png, &settings, &limits)
                    .map_err(|e| format!("the scaled copy: {}", e.message))?;
                if (t.width(), t.height()) != (width, height) {
                    return Err(format!("the scaled copy decodes to {} × {}", t.width(), t.height()));
                }
                let what = format!("{w} × {h}, scaled to {width} × {height} as PNG ({} bytes)", png.len());
                Ok(Checked { what, scaled: Some(png) })
            }
        },
        FileKind::Audio => {
            let bytes: Arc<[u8]> = read_all(&mut file, len)?.into();
            let limits = ssx_content::audio::Limits::music();
            let mut d = ssx_content::audio::Decoder::open(&name, bytes, &limits).map_err(|e| e.message)?;
            let (channels, rate) = (d.info().channels, d.info().rate);
            let (mut samples, mut total) = (Vec::new(), 0u64);
            while d.next(&mut samples).map_err(|e| e.message)? {
                total += samples.len() as u64;
                samples.clear();
            }
            total += samples.len() as u64;
            let seconds = total as f64 / f64::from(channels.max(1)) / f64::from(rate.max(1));
            Ok(format!("{channels} ch {rate} Hz, {seconds:.1} s decoded").into())
        }
        FileKind::Movie => {
            let limits = ssx_content::movie::Limits::default();
            let walked = ssx_content::movie::walk(&mut file, len, &limits).map_err(|e| e.to_string())?;
            file.seek(SeekFrom::Start(0)).map_err(|e| format!("the copy cannot be read ({})", e.kind()))?;
            let seconds = walked.info.duration_seconds();
            let open = move || Ok((file, len));
            let threads = ssx_movie::Threads { threads: 0, frame_delay: 0 };
            let r = ssx_movie::check::full_decode(open, &limits, threads, ssx_movie::check::budget(seconds))?;
            Ok(format!("{} pictures, {:.1} s, decoded in {:.1} s", r.pictures, seconds, r.seconds).into())
        }
    }
}

fn read_all(file: &mut std::fs::File, len: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(usize::try_from(len).map_err(|_| "too large for this machine")?);
    file.take(len).read_to_end(&mut bytes).map_err(|e| format!("the copy cannot be read ({})", e.kind()))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests;
