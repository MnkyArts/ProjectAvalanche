use std::collections::BTreeMap;
use std::process::ExitCode;

use bevy::asset::AssetId;
use bevy::asset::uuid::Uuid;
use bevy::shader::Shader;
use ssx_bevy::hooks::compose::{self, Composer, DeviceCaps, Scope, variant_modules};
use ssx_bevy::hooks::sets::CRATE;
use ssx_content::shader::{HookFamily, Limits, check_hook};
use ssx_core::print::row;

const REQUIRED: wgpu::Features = wgpu::Features::ADDRESS_MODE_CLAMP_TO_BORDER;

const PROGRESS_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

fn device_classes() -> Result<Vec<DeviceCaps>, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::NOOP,
        flags: wgpu::InstanceFlags::default(),
        memory_budget_thresholds: Default::default(),
        display: None,
        backend_options: wgpu::BackendOptions {
            noop: wgpu::NoopBackendOptions { enable: true, ..Default::default() },
            ..Default::default()
        },
    });
    let adapter = bevy::tasks::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .map_err(|e| format!("no noop adapter: {e}"))?;
    let downlevel = adapter.get_downlevel_capabilities().flags;
    let all = adapter.features() - wgpu::Features::all_experimental_mask();
    Ok(vec![
        DeviceCaps::of("all features", all, &adapter.limits(), downlevel),
        DeviceCaps::of("required features, downlevel limits", REQUIRED, &wgpu::Limits::downlevel_defaults(), downlevel),
    ])
}

fn run() -> Result<bool, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (family, file) = match args.as_slice() {
        [flag, f, file] if flag == "--family" => {
            (HookFamily::parse(f).ok_or_else(|| format!("--family {f}: one of {}", families()))?, file.clone())
        }
        _ => return Err(format!("usage: ssx-shader-check --family {} <hook.wgsl>", families().replace(", ", "|"))),
    };
    let limits = Limits::default();
    let bytes = {
        use std::io::Read;
        let f = std::fs::File::open(&file).map_err(|e| format!("{file}: {e}"))?;
        let mut b = Vec::new();
        f.take(limits.max_bytes as u64 + 1).read_to_end(&mut b).map_err(|e| format!("{file}: {e}"))?;
        b
    };
    let accepted = match check_hook(family, &bytes, &limits) {
        Ok(a) => a,
        Err(problems) => {
            for (l, c, m) in problems {
                row(&[&"refused", &l, &c, &one_line(&m)]);
            }
            return Ok(false);
        }
    };
    row(&[&"accepted", &accepted.summary()]);
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    let hash = ssx_bevy::hooks::runtime::hook_hash(family, &text);
    let mut shaders = ssx_bevy::hooks::headless::loaded_shaders().map_err(|e| format!("the game's shaders: {e}"))?;
    let source_of = |entry: &str| {
        let path = format!("{CRATE}/{entry}");
        shaders.iter().find(|(p, _, _)| *p == path).map(|(_, _, s)| s.source.as_str().to_string())
    };
    let modules =
        variant_modules(family, hash, &text, &source_of).ok_or("the family's entry modules are not loaded")?;
    for (k, (path, src)) in modules.into_iter().enumerate() {
        let id = AssetId::Uuid { uuid: Uuid::from_u128(0x5ead_e7c4_0000_0000_0000_0000_0000_0000 + k as u128) };
        shaders.push((path.trim_start_matches("embedded://").to_string(), id, Shader::from_wesl(src, path)));
    }
    let sources: BTreeMap<String, String> = shaders
        .iter()
        .filter(|(p, _, _)| p.starts_with(CRATE))
        .map(|(p, _, s)| (p.clone(), s.source.as_str().to_string()))
        .collect();
    let mut ok = true;
    for caps in device_classes()? {
        let mut composer = Composer::new(&shaders, &caps.globals);
        let mut reported = std::time::Instant::now();
        let mut progress = |sets: usize| {
            if reported.elapsed() >= PROGRESS_EVERY {
                row(&[&"progress", &caps.name, &sets]);
                reported = std::time::Instant::now();
            }
        };
        match compose::check_variant(&mut composer, hash, &accepted, &sources, &caps, &Scope::Full, &mut progress) {
            Ok(stats) => {
                row(&[&"composed", &caps.name, &stats.sets, &stats.validated, &stats.bevy_too]);
                let worst = stats.analysed.as_ref().map_or_else(|| "none".to_string(), |a| a.summary());
                row(&[&"analysed", &caps.name, &stats.entry_frame, &worst]);
                row(&[&"family", &caps.name, &stats.entry_work]);
            }
            Err(failure) => {
                ok = false;
                for f in failure.messages {
                    row(&[&"refused", &0, &0, &format!("does not compose with its family: {}", one_line(&f))]);
                }
            }
        }
    }
    Ok(ok)
}

fn families() -> String {
    ssx_content::shader::HOOK_FAMILIES.iter().map(|f| f.as_str()).collect::<Vec<_>>().join(", ")
}

fn one_line(text: &str) -> String {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" | ")
}

fn main() -> ExitCode {
    ssx_core::program_build!();
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            row(&[&"error", &one_line(&e.to_string())]);
            ExitCode::from(2)
        }
    }
}
