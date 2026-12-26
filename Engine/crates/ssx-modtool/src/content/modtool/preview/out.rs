use std::path::{Path, PathBuf};

use cap_fs_ext::DirExt;
use cap_std::ambient_authority;
use cap_std::fs::Dir;

fn shown(path: &Path) -> String {
    ssx_core::text::shown_max(&path.to_string_lossy(), ssx_core::text::PATH_CHARS).to_string()
}

pub struct OutDir {
    path: PathBuf,
    dir: Dir,
}

impl OutDir {
    pub fn open(path: &Path) -> Result<OutDir, String> {
        let abs = std::path::absolute(path).map_err(|e| format!("{}: {e}", shown(path)))?;
        if abs.to_str().is_none() {
            return Err(format!("{}: the path is not Unicode, which a JSON reply cannot carry", shown(path)));
        }
        let m = std::fs::symlink_metadata(&abs).map_err(|e| format!("{}: {e}", shown(&abs)))?;
        if m.file_type().is_symlink() {
            return Err(format!("{}: is a link; --out-dir names a folder, not a link", shown(&abs)));
        }
        if !m.is_dir() {
            return Err(format!("{}: is not a folder", shown(&abs)));
        }
        let dir = Dir::open_ambient_dir(&abs, ambient_authority()).map_err(|e| format!("{}: {e}", shown(&abs)))?;
        Ok(OutDir { path: abs, dir })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn write(&self, rel: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        ssx_content::path::check_package_path(rel, false).map_err(|e| format!("out: {e}"))?;
        let mut parts: Vec<&str> = rel.split('/').collect();
        let name = parts.pop().ok_or("out: no file name")?;
        let mut dir = self.dir.try_clone().map_err(|e| format!("{}: {e}", shown(&self.path)))?;
        let mut at = self.path.clone();
        for folder in parts {
            at.push(folder);
            match dir.symlink_metadata(folder) {
                Ok(m) if m.file_type().is_symlink() => {
                    return Err(format!("{}: is a link; a picture is written below --out-dir only", shown(&at)));
                }
                Ok(m) if !m.is_dir() => return Err(format!("{}: is not a folder", shown(&at))),
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    dir.create_dir(folder).map_err(|e| format!("{}: {e}", shown(&at)))?;
                }
                Err(e) => return Err(format!("{}: {e}", shown(&at))),
            }
            dir = dir.open_dir_nofollow(folder).map_err(|e| format!("{}: {e}", shown(&at)))?;
        }
        at.push(name);
        match dir.symlink_metadata(name) {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(format!("{}: is a link; a picture replaces a file, never a link", shown(&at)));
            }
            Ok(m) if !m.is_file() => return Err(format!("{}: is not a file", shown(&at))),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", shown(&at))),
        }
        ssx_files::replace_in(&dir, name, bytes, &ssx_files::Options::new())
            .map_err(|e| format!("{}: {e}", shown(&at)))?;
        Ok(at)
    }
}

pub fn png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let need = u64::from(width) * u64::from(height) * 4;
    if rgba.len() as u64 != need {
        return Err(format!("the picture has {} bytes, {need} wanted for {width} × {height}", rgba.len()));
    }
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, width, height);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let mut w = e.write_header().map_err(|e| format!("PNG: {e}"))?;
    w.write_image_data(rgba).map_err(|e| format!("PNG: {e}"))?;
    w.finish().map_err(|e| format!("PNG: {e}"))?;
    Ok(out)
}
