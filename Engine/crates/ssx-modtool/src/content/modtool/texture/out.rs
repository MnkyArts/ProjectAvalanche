use std::io::Write;
use std::path::{Path, PathBuf};

use cap_fs_ext::DirExt;
use cap_std::ambient_authority;
use cap_std::fs::Dir;

fn shown(path: &Path) -> String {
    ssx_core::text::shown_max(&path.to_string_lossy(), ssx_core::text::PATH_CHARS).to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    Make(PathBuf),
    Empty(PathBuf),
}

impl Plan {
    pub fn of(path: &Path) -> Result<Plan, String> {
        match std::fs::symlink_metadata(path) {
            Ok(m) if m.file_type().is_symlink() => {
                Err(format!("{}: is a link; --out must be a new or an empty folder, not a link", shown(path)))
            }
            Ok(m) if !m.is_dir() => Err(format!("{}: is not a folder", shown(path))),
            Ok(_) => {
                let mut entries = std::fs::read_dir(path).map_err(|e| format!("{}: {e}", shown(path)))?;
                match entries.next() {
                    None => Ok(Plan::Empty(path.to_path_buf())),
                    Some(_) => Err(format!("{}: is not empty; --out must be a new or an empty folder", shown(path))),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
                if parent.is_dir() {
                    Ok(Plan::Make(path.to_path_buf()))
                } else {
                    Err(format!("{}: its folder does not exist", shown(path)))
                }
            }
            Err(e) => Err(format!("{}: {e}", shown(path))),
        }
    }
}

pub struct OutDir {
    path: PathBuf,
    dir: Dir,
    made_root: bool,
    made: Vec<(String, bool)>,
}

impl OutDir {
    pub fn open(plan: &Plan) -> Result<OutDir, String> {
        let (path, made_root) = match plan {
            Plan::Make(p) => {
                std::fs::create_dir(p).map_err(|e| format!("{}: {e}", shown(p)))?;
                (p.clone(), true)
            }
            Plan::Empty(p) => (p.clone(), false),
        };
        let opened = (|| {
            let m = std::fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", shown(&path)))?;
            if m.file_type().is_symlink() || !m.is_dir() {
                return Err(format!("{}: changed into a link or a file while it was opened", shown(&path)));
            }
            let dir =
                Dir::open_ambient_dir(&path, ambient_authority()).map_err(|e| format!("{}: {e}", shown(&path)))?;
            let mut entries = dir.entries().map_err(|e| format!("{}: {e}", shown(&path)))?;
            if entries.next().is_some() {
                return Err(format!("{}: is not empty; --out must be a new or an empty folder", shown(&path)));
            }
            Ok(dir)
        })();
        match opened {
            Ok(dir) => Ok(OutDir { path, dir, made_root, made: Vec::new() }),
            Err(e) => {
                if made_root {
                    let _ = std::fs::remove_dir(&path);
                }
                Err(e)
            }
        }
    }

    pub fn write(&mut self, folder: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
        for part in [folder, name] {
            if part.is_empty() || part == "." || part == ".." || part.contains(['/', '\\']) {
                return Err(format!("{part:?}: not one name"));
            }
        }
        let shown_at = |rel: &str| shown(&self.path.join(rel));
        if !self.made.iter().any(|(n, file)| !file && n == folder) {
            self.dir.create_dir(folder).map_err(|e| format!("{}: {e}", shown_at(folder)))?;
            self.made.push((folder.to_string(), false));
        }
        let sub = self.dir.open_dir_nofollow(folder).map_err(|e| format!("{}: {e}", shown_at(folder)))?;
        let rel = format!("{folder}/{name}");
        ssx_files::create_in(&sub, name, &ssx_files::Options::new(), |f| f.write_all(bytes))
            .map_err(|e: std::io::Error| format!("{}: {e}", shown_at(&rel)))?;
        self.made.push((rel, true));
        Ok(())
    }

    pub fn remove_made(self) {
        for (rel, file) in self.made.iter().rev() {
            let _ = if *file { self.dir.remove_file(rel) } else { self.dir.remove_dir(rel) };
        }
        drop(self.dir);
        if self.made_root {
            let _ = std::fs::remove_dir(&self.path);
        }
    }
}
