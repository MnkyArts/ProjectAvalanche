use std::sync::Arc;

use ssx_formats::ghost::GhostFile;

use super::PackageSource;
use crate::id::ContentId;
use crate::limits::MAX_GHOST_BYTES;
use crate::manifest::Entry;
use crate::path::PackageTree;
use crate::registry::{Asset, LoadError};

pub use ssx_core::MAX_GHOST_COORDINATE;
pub use ssx_formats::ghost::check_ghost_values;

pub fn read_ghost(tree: &PackageTree, f: &str) -> Result<GhostFile, String> {
    if !f.to_ascii_lowercase().ends_with(".bin") {
        return Err(format!("{f}: a ghost is the game's replay file (.bin, a GCMP container)"));
    }
    let bytes = tree.read(f, MAX_GHOST_BYTES).map_err(|e| e.to_string())?;
    let file = GhostFile::from_container(&bytes).map_err(|e| format!("{f}: not a ghost replay the game reads: {e}"))?;
    check_ghost_values(&file).map_err(|e| format!("{f}: not a ghost replay the game plays: {e}"))?;
    Ok(file)
}

impl PackageSource {
    pub(super) fn load_ghost(&self, id: &ContentId, entry: &Entry) -> Result<Asset, LoadError> {
        let failed = |message: String| LoadError::Failed { id: id.clone(), message };
        let Entry::File(f) = entry else { return Err(failed("a ghost is one file (.bin)".into())) };
        let file = read_ghost(&self.tree, f).map_err(failed)?;
        Ok(Asset::Value(Arc::new(file)))
    }
}

#[cfg(test)]
mod tests;
