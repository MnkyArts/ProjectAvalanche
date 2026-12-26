use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ssx_assets::content::GameContent;
use ssx_content::manifest::Manifest;
use ssx_content::{ContentId, PackageSource};
use ssx_physics::character::DEFAULT_GEAR_MIX;
use ssx_physics::map::{ResolvedMap, StartDeaths, load_map_level, server_load, start_deaths, start_rider};
use ssx_rules::subset::TuningLimits;

const MAX_OTHERS: usize = 1024;

struct Args {
    package: PathBuf,
    data: PathBuf,
    map_id: String,
    with: Vec<PathBuf>,
}

fn args() -> Result<Args, String> {
    let mut it = std::env::args_os().skip(1);
    let package = PathBuf::from(it.next().ok_or("usage: ssx-map-check <package dir> --data <big root> --map-id <id>")?);
    let (mut data, mut map_id, mut with) = (None, None, Vec::new());
    while let Some(flag) = it.next() {
        let value = it.next().ok_or_else(|| format!("{}: a value", flag.to_string_lossy()))?;
        match flag.to_str() {
            Some("--data") => data = Some(PathBuf::from(value)),
            Some("--map-id") => map_id = Some(value.to_string_lossy().into_owned()),
            Some("--with") if with.len() < MAX_OTHERS => with.push(PathBuf::from(value)),
            Some("--with") => return Err(format!("more than {MAX_OTHERS} --with folders")),
            _ => return Err(format!("{}: not an option", flag.to_string_lossy())),
        }
    }
    Ok(Args { package, data: data.ok_or("--data <big root>")?, map_id: map_id.ok_or("--map-id <id>")?, with })
}

fn mount_order(manifest: &Manifest, others: &[Manifest]) -> Result<Vec<Option<usize>>, String> {
    let mut picked: Vec<usize> = Vec::new();
    let mut named = BTreeSet::from([manifest.resource.name.clone()]);
    let mut queue = vec![manifest];
    while let Some(m) = queue.pop() {
        for dep in &m.dependencies.require {
            if !named.insert(dep.name.clone()) {
                continue;
            }
            let i = others
                .iter()
                .position(|o| o.resource.name == dep.name && dep.req.matches(o.resource.version))
                .ok_or_else(|| format!("{} requires {} {}, which is not found", m.resource.name, dep.name, dep.req))?;
            picked.push(i);
            queue.push(&others[i]);
        }
    }
    let set: Vec<Manifest> = picked.iter().map(|&i| others[i].clone()).chain([manifest.clone()]).collect();
    let order = ssx_content::deps::start_order(&set)
        .map_err(|errors| errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))?;
    Ok(order.into_iter().map(|k| picked.get(k).copied()).collect())
}

fn finding(severity: &str, file: &str, message: &str) -> String {
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    format!("{severity}\t{}\t0\t0\t{}", clean(file), clean(message))
}

fn run(a: &Args) -> Result<(), String> {
    let source = PackageSource::open(&a.package).map_err(|e| format!("{}: {e}", a.package.display()))?;
    let id: ContentId = a.map_id.parse().map_err(|e| format!("--map-id {}: {e}", ssx_core::text::quoted(&a.map_id)))?;
    let file = source
        .manifest
        .add
        .get(&id)
        .or_else(|| source.manifest.overrides.get(&id))
        .and_then(|e| e.files().first().map(|f| f.to_string()))
        .ok_or_else(|| format!("the package has no map {id}"))?;
    let others: Vec<(PathBuf, Manifest)> =
        a.with.iter().filter_map(|d| PackageSource::open(d).ok().map(|p| (d.clone(), p.manifest))).collect();
    let manifests: Vec<Manifest> = others.iter().map(|(_, m)| m.clone()).collect();
    let content = GameContent::of(&a.data);
    let mut mounted = Vec::new();
    for i in mount_order(&source.manifest, &manifests)? {
        let dir = i.map_or(a.package.as_path(), |i| others[i].0.as_path());
        let (name, version, _) = content.mount_folder(dir, &mounted).map_err(|e| format!("{e:#}"))?;
        mounted.push((name, version));
    }
    let bundle = ssx_physics::tuning::load(&a.data).map_err(|e| format!("the tuning: {e:#}"))?;
    let tuning = TuningLimits::from_bundle(&bundle).map_err(|e| format!("the tuning's limits: {e:#}"))?;
    let resolved =
        ResolvedMap::resolve(&content, &id).map_err(|e| ssx_core::text::message(&format!("{e:#}")).to_string())?;
    let map = &resolved.map.value;
    let spawn = match map.definition.spawns.iter().find(|s| s.slot == 0) {
        Some(s) => format!(
            "spawn slot 0 is the node {} of {}",
            ssx_core::text::quoted(&s.node),
            ssx_core::text::quoted(&map.toml.scene)
        ),
        None => "spawn slot 0 is its base drop's start slot".to_string(),
    };
    let mut refused = false;
    for mode in map.toml.modes.clone() {
        let name = mode.name();
        let line = match server_load::load_resolved(
            &a.data,
            &content,
            &a.map_id,
            (mode.event_type() as u8, None),
            &resolved,
            &tuning,
        ) {
            Ok(l) => {
                let rounds = if l.limits.is_some() { "its rounds validated" } else { "no rounds" };
                finding(
                    "note",
                    &file,
                    &format!("under {name} as a server loads it ({rounds}): {}", l.describe(&a.map_id)),
                )
            }
            Err(why) => {
                refused = true;
                finding("error", &file, &format!("under {name} ({spawn}), a ride and a server refuse it: {why}"))
            }
        };
        println!("{line}");
    }
    match deaths_at_start(&a.data, &resolved) {
        Ok(d) if d.is_empty() => {}
        Ok(d) => println!("{}", finding("warning", &file, &deaths_message(&d, &spawn))),
        Err(_) if refused => {}
        Err(e) => {
            println!("{}", finding("error", &file, &format!("the death volumes at its start are not checked: {e}")))
        }
    }
    Ok(())
}

fn deaths_at_start(data: &Path, resolved: &ResolvedMap) -> Result<StartDeaths, String> {
    let text = |e: anyhow::Error| ssx_core::text::message(&format!("{e:#}")).to_string();
    let mut level = load_map_level(data, resolved, DEFAULT_GEAR_MIX).map_err(text)?;
    level.prepare_start_intro(data, server_load::START_RIDER).map_err(text)?;
    let (_, _, rider) = start_rider(&level).map_err(text)?;
    Ok(start_deaths(&level, &resolved.map.value.definition.deaths, &rider))
}

fn deaths_message(d: &StartDeaths, spawn: &str) -> String {
    let mut named: Vec<String> =
        d.nodes.iter().map(|n| format!("the death volume {}", ssx_core::text::quoted(n))).collect();
    if d.base > 0 {
        named.push(format!("{} death volume(s) of its base drop", d.base));
    }
    format!(
        "the ride starts inside {} ({spawn}; the start's point {:.2}): the game and a server accept it, and the ride \
         dies and restarts at once",
        named.join(" and "),
        d.at
    )
}

fn main() -> ExitCode {
    ssx_core::program_build!();
    let a = match args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("ssx-map-check: {e}");
            return ExitCode::from(2);
        }
    };
    match run(&a) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let why = format!("the map's start is not checked: {}", ssx_core::text::message(&e));
            println!("{}", finding("error", "", &why));
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ssx_content::manifest::Manifest;

    use super::{finding, mount_order};

    fn manifest(name: &str, requires: &[&str]) -> Manifest {
        let require = requires.iter().map(|r| format!("{r:?}")).collect::<Vec<_>>().join(", ");
        let text = format!(
            "[resource]\nname = \"{name}\"\nversion = \"1.0.0\"\ntitle = \"{name}\"\napi = 1\ntype = \"mod\"\n\n\
             [dependencies]\nrequire = [{require}]\n"
        );
        Manifest::parse(&text, Path::new("resource.toml")).expect("a manifest")
    }

    #[test]
    fn a_finding_is_one_line_of_five_fields() {
        let line = finding("error", "maps/a\tb.toml", "one\ntwo\tthree\r");
        assert_eq!(line.split('\t').collect::<Vec<_>>(), ["error", "maps/a b.toml", "0", "0", "one two three "]);
    }

    #[test]
    fn requirements_mount_before_the_packages_that_need_them() {
        let others = [manifest("c", &[]), manifest("b", &["c >= 1"]), manifest("d", &[])];
        let order = mount_order(&manifest("a", &["b >= 1", "c >= 1"]), &others).expect("found");
        assert_eq!(order, [Some(0), Some(1), None]);
        assert_eq!(mount_order(&manifest("a", &[]), &others).expect("nothing needed"), [None]);
    }

    #[test]
    fn a_cycle_or_a_missing_package_is_refused() {
        let cycle = mount_order(&manifest("a", &["b >= 1"]), &[manifest("b", &["a >= 1"])]).expect_err("a cycle");
        assert!(cycle.contains("cycle"), "{cycle}");
        let missing = mount_order(&manifest("a", &["x >= 2"]), &[manifest("x", &[])]).expect_err("x 1.0.0 is too old");
        assert!(missing.contains("requires x >= 2.0.0"), "{missing}");
    }
}
