use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use ssx_content::PackageSource;

use super::scripts::{Wait, helper_path, run_helper};

const HELPER_WAIT: Duration = Duration::from_secs(60);
pub const TYPES_DIR: &str = "types";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Client,
    Server,
}

impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Side::Client => "client",
            Side::Server => "server",
        }
    }
}

pub fn file_name(side: Side, api: u32) -> String {
    format!("ssx-api{api}-{}.d.luau", side.name())
}

fn sides_of(source: &PackageSource) -> Vec<Side> {
    let s = &source.manifest.scripts;
    let mut out = Vec::new();
    if !s.client.is_empty() || !s.shared.is_empty() {
        out.push(Side::Client);
    }
    if !s.server.is_empty() || !s.shared.is_empty() {
        out.push(Side::Server);
    }
    out
}

pub fn write_defs(dir: &Path, sides: &[Side], helper: Option<&Path>) -> Result<Vec<PathBuf>> {
    let source = PackageSource::open(dir).map_err(|e| anyhow::anyhow!("{}: {e}", dir.display()))?;
    let named = if sides.is_empty() { sides_of(&source) } else { sides.to_vec() };
    let sides: Vec<Side> = [Side::Client, Side::Server].into_iter().filter(|s| named.contains(s)).collect();
    ensure!(!sides.is_empty(), "the package names no [scripts]: name a side with --side client or --side server");
    let api = source.manifest.resource.api;
    let exe = helper_path(helper);
    let out = dir.join(TYPES_DIR);
    let mut written = Vec::new();
    for side in sides {
        let args = ["--defs".as_ref(), side.name().as_ref(), dir.as_os_str()];
        let (text, status) = run_helper(&exe, &args, Wait::Total(HELPER_WAIT)).map_err(|e| {
            anyhow::anyhow!(
                "the definitions come from {} ({e}): it ships beside ssx-assets; name another with --script-check",
                exe.display()
            )
        })?;
        if !status.success() {
            let reason = text.lines().find_map(|l| l.splitn(5, '\t').nth(4)).unwrap_or("no reason given");
            bail!("{} side: {reason} ({status})", side.name());
        }
        ensure!(
            text.starts_with("declare extern type Element with"),
            "{} did not print definitions (is it this build's ssx-script-check?)",
            exe.display()
        );
        std::fs::create_dir_all(&out).with_context(|| out.display().to_string())?;
        let path = out.join(file_name(side, api));
        std::fs::write(&path, text).with_context(|| path.display().to_string())?;
        written.push(path);
    }
    Ok(written)
}
