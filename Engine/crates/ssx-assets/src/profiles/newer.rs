use std::path::{Path, PathBuf};

use ssx_content::{profile_state, succession};
use ssx_files::newer::Syntax;

use super::ProfileError;
use crate::career::save::{achievements, credits, ghosts::added, packages};

fn files(save: &Path) -> [(PathBuf, Syntax, i64); 6] {
    [
        (profile_state::state_path(save), Syntax::Toml, profile_state::FORMAT),
        (packages::record_path(save), Syntax::Toml, packages::FORMAT),
        (achievements::record_path(save), Syntax::Toml, achievements::FORMAT),
        (credits::record_path(save), Syntax::Toml, credits::FORMAT),
        (succession::profile_pending(save), Syntax::Toml, i64::from(succession::PENDING_FORMAT)),
        (added::ghosts_path(save), Syntax::Binary(added::MAGIC), i64::from(added::VERSION)),
    ]
}

pub fn check(save: &Path) -> Result<(), ProfileError> {
    for (path, syntax, reads) in files(save) {
        syntax.check_file(&path, reads).map_err(|newer| ProfileError::Newer(path, newer))?;
    }
    Ok(())
}
