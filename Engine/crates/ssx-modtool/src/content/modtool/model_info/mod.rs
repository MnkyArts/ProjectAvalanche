mod document;
mod uses;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use ssx_content::check::Severity;
use ssx_content::model;
use ssx_content::path::{PackageTree, check_package_path};

pub use document::{INFO_VERSION, MapRead};
pub use uses::{Info, Mounting, ObjectUse, read_at};
pub(in crate::content::modtool) use uses::{entries_naming, ids_of_file};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Static,
    Object,
    Character,
    Gear,
    Board,
    Map,
}

impl Use {
    pub const ALL: [Use; 6] = [Use::Static, Use::Object, Use::Character, Use::Gear, Use::Board, Use::Map];

    pub fn name(self) -> &'static str {
        match self {
            Use::Static => "static",
            Use::Object => "object",
            Use::Character => "character",
            Use::Gear => "gear",
            Use::Board => "board",
            Use::Map => "map",
        }
    }

    pub fn parse(name: &str) -> Result<Use, String> {
        if let Some(u) = Use::ALL.into_iter().find(|u| u.name() == name) {
            return Ok(u);
        }
        let uses: Vec<&str> = Use::ALL.iter().map(|u| u.name()).collect();
        Err(match name {
            "rider" => "the port reads a rider's model as a character's (`character`) or a gear item's (`gear`); a \
                        board's is `board`"
                .to_string(),
            "prop" => {
                "the port reads no prop file: a map's prop is a node of its map's scene (`map`) or a game object \
                       (`object`)"
                    .to_string()
            }
            other => format!("{}: the port reads a glTF file as {}", ssx_core::text::quoted(other), uses.join(", ")),
        })
    }

    pub fn limits(self) -> model::Limits {
        match self {
            Use::Static | Use::Object => model::Limits::default(),
            Use::Character | Use::Gear | Use::Board => model::Limits::skinned(),
            Use::Map => ssx_content::map::scene_limits(),
        }
    }

    pub fn is_rider(self) -> bool {
        matches!(self, Use::Character | Use::Gear | Use::Board)
    }
}

#[derive(Clone, Debug)]
pub struct Request {
    pub file: PathBuf,
    pub use_: Use,
    pub big_root: PathBuf,
    pub face: Option<String>,
    pub gear_type: Option<String>,
}

pub struct Located {
    pub root: PathBuf,
    pub rel: String,
    pub manifest: bool,
}

fn shown(p: &Path) -> String {
    ssx_core::text::shown_max(&p.to_string_lossy(), ssx_core::text::PATH_CHARS).to_string()
}

pub fn locate(file: &Path) -> Result<Located, String> {
    let abs = std::path::absolute(file).map_err(|e| format!("{}: {e}", shown(file)))?;
    let parent = abs.parent().ok_or_else(|| format!("{}: not a file in a folder", shown(file)))?;
    let has_manifest = |d: &Path| {
        std::fs::symlink_metadata(d.join(ssx_content::manifest::MANIFEST_FILE)).is_ok_and(|m| m.file_type().is_file())
    };
    let found = parent.ancestors().find(|d| has_manifest(d));
    let root = found.unwrap_or(parent).to_path_buf();
    let mut parts = Vec::new();
    for c in abs.strip_prefix(&root).map_err(|_| format!("{}: outside its package", shown(file)))?.components() {
        match c {
            std::path::Component::Normal(s) => parts.push(
                s.to_str().ok_or_else(|| format!("{}: a name that is not Unicode (no package path)", shown(file)))?,
            ),
            _ => return Err(format!("{}: `.` or `..` inside its package path", shown(file))),
        }
    }
    let rel = parts.join("/");
    check_package_path(&rel, false).map_err(|e| format!("{}: {e}", shown(file)))?;
    Ok(Located { root, rel, manifest: found.is_some() })
}

pub fn read(at: &Located, limits: &model::Limits) -> Result<(PackageTree, Vec<u8>), String> {
    let tree = PackageTree::open(&at.root).map_err(|e| e.to_string())?;
    let bytes = tree.read(&at.rel, limits.max_file_bytes).map_err(|e| e.to_string())?;
    Ok((tree, bytes))
}

pub fn run(req: &Request) -> (serde_json::Value, bool) {
    let info = uses::read_for(req);
    let failed = info.findings.iter().any(|f| f.severity == Severity::Error);
    (document::document(req, &info), failed)
}
