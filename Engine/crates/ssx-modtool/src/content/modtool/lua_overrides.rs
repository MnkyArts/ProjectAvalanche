use std::path::Path;

use ssx_content::check::{Checked, Severity};
use ssx_content::manifest::{MANIFEST_FILE, Manifest};
use ssx_content::path::PackageTree;
use ssx_content::{ContentId, Kind};
use ssx_lua::game::Binder;
use ssx_lua::game::batch::{NoThread, on_script_thread};
use ssx_lua::limits::{Limit, Limits};

use super::check::{push, push_for};
use crate::content::script_overrides::{ScriptRoot, disc_file, frontend};

fn binder_of(root: ScriptRoot, path: &str) -> Binder {
    match (root, path) {
        (ScriptRoot::GameExplorer, _) | (_, "scripts/world_entity_controllers_default") => Binder::StateSets,
        (_, "scripts/world_entity_schemas_default") => Binder::Schemas,
        (_, "scripts/init_badges") => Binder::Badges,
        (_, "scripts/default_scene") => Binder::Scene,
        _ => Binder::Objectives,
    }
}

fn disc_script(big: &Path, id: &ContentId) -> Option<(ScriptRoot, Vec<u8>)> {
    let (root, file) = disc_file(big, id)?;
    Some((root, std::fs::read(file).ok()?))
}

enum Run {
    Clean,
    Error(String),
    Breach(Limit),
}

enum Outcome {
    NoCompile(String),
    Ran(Run),
}

fn outcome(binder: Binder, name: &str, src: &[u8], disc: &[u8]) -> Result<Outcome, NoThread> {
    on_script_thread(|| {
        if let Err(e) = ssx_lua::Lua::new().load(src, &format!("@{name}")) {
            return Outcome::NoCompile(e.message());
        }
        Outcome::Ran(match dry_run(binder, name, src) {
            Run::Error(_) if matches!(dry_run(binder, name, disc), Run::Error(_)) => Run::Clean,
            run => run,
        })
    })
}

fn dry_run(binder: Binder, name: &str, src: &[u8]) -> Run {
    let list = [(name.to_string(), src.to_vec())];
    let (breach, error) = match binder {
        Binder::Objectives => {
            let (_, _, report) = ssx_lua::game::objectives::binder::load_batch(
                ssx_lua::game::objectives::Runner::default(),
                ssx_lua::game::objectives::SetId::Level,
                &list,
                ssx_lua::game::objectives::NoWorld,
                None,
            );
            (report.breach, report.scripts.into_iter().next().and_then(|s| s.1))
        }
        b => {
            let g = ssx_lua::game::graph::run_batch(b, &list, None);
            (g.breach, g.scripts.into_iter().next().and_then(|s| s.1))
        }
    };
    match (breach, error) {
        (Some((_, k)), _) => Run::Breach(k),
        (None, Some(e)) => Run::Error(e),
        (None, None) => Run::Clean,
    }
}

pub(super) fn check(c: &mut Checked, m: &Manifest, dir: &Path, big: &Path) {
    let overrides: Vec<(&ContentId, &str)> = m
        .overrides
        .iter()
        .filter(|(id, _)| id.kind() == Kind::Script && id.is_disc_script())
        .filter_map(|(id, e)| e.files().first().map(|f| (id, *f)))
        .collect();
    if overrides.is_empty() {
        return;
    }
    let tree = match PackageTree::open(dir) {
        Ok(t) => t,
        Err(e) => return push(c, Severity::Error, MANIFEST_FILE, (0, 0), e.to_string()),
    };
    let max = Limits::SANDBOX.source;
    let mut front = Vec::new();
    for (id, file) in overrides {
        let at = m.positions.entries.get(id).copied().unwrap_or((0, 0));
        let Some((root, disc)) = disc_script(big, id) else {
            push_for(
                c,
                id,
                Severity::Error,
                MANIFEST_FILE,
                at,
                format!("{id}: the disc has no such script to override"),
            );
            continue;
        };
        let src = match tree.file_size(file) {
            Ok(n) if n > max as u64 => {
                let message = format!("{n} bytes: a script override is at most {max} bytes");
                push_for(c, id, Severity::Error, file, (0, 0), message);
                continue;
            }
            Ok(_) => tree.read(file, max as u64),
            Err(e) => Err(e),
        };
        let src = match src {
            Ok(b) => b,
            Err(e) => {
                push_for(c, id, Severity::Error, file, (0, 0), e.to_string());
                continue;
            }
        };
        if std::str::from_utf8(&src).is_err() {
            push_for(c, id, Severity::Error, file, (0, 0), "a script override must be UTF-8 text".into());
            continue;
        }
        if let Some(part) = frontend(id) {
            front.push(super::lua_frontend::Front { id, file, part, src });
            continue;
        }
        let name = format!("{}.lua", id.path());
        let binder = binder_of(root, id.path());
        let run = match outcome(binder, &name, &src, &disc) {
            Ok(Outcome::Ran(run)) => run,
            Ok(Outcome::NoCompile(e)) => {
                push_for(c, id, Severity::Error, file, (0, 0), format!("it does not compile: {e}"));
                continue;
            }
            Err(NoThread) => {
                let message = "it could not be checked: no thread for its run could be had (check it again)".into();
                push_for(c, id, Severity::Error, file, (0, 0), message);
                continue;
            }
        };
        match run {
            Run::Breach(k) => {
                let message = format!(
                    "run alone (as the game's {binder:?} batch runs it) it breaks its {} limit: the game refuses it \
                     and runs the disc's script",
                    k.text()
                );
                push_for(c, id, Severity::Error, file, (0, 0), message);
            }
            Run::Error(e) => {
                let message = format!("run alone (as the game's {binder:?} batch runs it) it stops with an error: {e}");
                push_for(c, id, Severity::Warning, file, (0, 0), message);
            }
            Run::Clean => {}
        }
    }
    super::lua_frontend::check(c, m, big, &front);
}
