use std::process::ExitCode;

use ssx_content::PackageSource;
use ssx_core::print::row;
use ssx_script::host::Side;

const USAGE: &str =
    "usage: ssx-script-check <package folder>\n       ssx-script-check --defs <client|server> <package folder>";

fn main() -> ExitCode {
    ssx_core::program_build!();
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [flag, side, dir] if flag == "--defs" => defs(side, dir),
        [dir] if dir != "--defs" => check(dir),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn check(dir: &std::ffi::OsStr) -> ExitCode {
    let src = match PackageSource::open(std::path::Path::new(dir)) {
        Ok(s) => s,
        Err(e) => {
            row(&[&"error", &"", &0, &0, &e]);
            return ExitCode::from(2);
        }
    };
    let findings = ssx_script::check::check_package(&src);
    let mut errors = 0;
    for f in &findings {
        errors += usize::from(f.severity == "error");
        row(&[&f.severity, &f.file, &f.line, &f.column, &f.message]);
    }
    if errors > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn defs(side: &std::ffi::OsStr, dir: &std::ffi::OsStr) -> ExitCode {
    let side = match side.to_str() {
        Some("client") => Side::Client,
        Some("server") => Side::Server,
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let src = match PackageSource::open(std::path::Path::new(dir)) {
        Ok(s) => s,
        Err(e) => {
            row(&[&"error", &"", &0, &0, &e]);
            return ExitCode::from(2);
        }
    };
    let (api, level) = (src.manifest.resource.api, ssx_script::api::API_LEVEL);
    if api > level {
        row(&[&"error", &"", &0, &0, &format!("the package needs API level {api}; this build has {level}")]);
        return ExitCode::from(2);
    }
    let grants = src.manifest.permissions.declarations();
    print!("{}", ssx_script::api::defs::generate_for(side, api, &grants));
    ExitCode::SUCCESS
}
