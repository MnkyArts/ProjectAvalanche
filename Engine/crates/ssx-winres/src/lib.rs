use std::io::Write as _;

use winresource::{VersionInfo, WindowsResource};

const PRODUCT: &str = "Project Avalanche";
const COPYRIGHT: &str = "Copyright (c) 2026 MnkyArts and the Project Avalanche contributors (GPL-3.0-or-later)";

const PRERELEASE: u64 = 0x2;
const LANGUAGE: u16 = 0x0409;

pub struct Program<'a> {
    pub bin: &'a str,
    pub file: &'a str,
    pub description: &'a str,
    pub icon: Option<&'a str>,
}

pub fn version_data(programs: &[Program]) {
    say("cargo::rerun-if-changed=build.rs");
    for icon in programs.iter().filter_map(|p| p.icon) {
        say(&format!("cargo::rerun-if-changed={icon}"));
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    say("cargo::rerun-if-env-changed=PROJECT_AVALANCHE_BUILD");
    let given = std::env::var("PROJECT_AVALANCHE_BUILD").ok();
    let number = ssx_core::build::given(given.as_deref());
    let version = Version::of(ssx_core::build::VERSION, number);
    for program in programs {
        if let Err(e) = resource(program, &version).compile_for(program.bin) {
            panic!(
                "the version data of {}: {e} (the Windows SDK's rc.exe or MinGW's windres compiles it)",
                program.file
            );
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Version {
    numbers: [u16; 4],
    shown: String,
    prerelease: bool,
}

impl Version {
    fn of(version: &str, number: Option<u16>) -> Self {
        let three = version.split('-').next().unwrap_or_default();
        let mut numbers = [0; 4];
        let mut parts = three.split('.');
        for slot in &mut numbers[..3] {
            let part = parts.next().and_then(|p| p.parse().ok());
            *slot = part.unwrap_or_else(|| panic!("{version}: a version of three numbers up to 65535"));
        }
        numbers[3] = number.unwrap_or(0);
        Self { numbers, shown: ssx_core::build::shown_as(version, number), prerelease: version.contains('-') }
    }

    fn packed(&self) -> u64 {
        self.numbers.iter().fold(0, |all, &n| all << 16 | u64::from(n))
    }

    fn dotted(&self) -> String {
        self.numbers.map(|n| n.to_string()).join(".")
    }
}

fn resource(program: &Program, version: &Version) -> WindowsResource {
    let mut r = WindowsResource::new();
    r.set_language(LANGUAGE)
        .set_version_info(VersionInfo::FILEVERSION, version.packed())
        .set_version_info(VersionInfo::PRODUCTVERSION, version.packed())
        .set_version_info(VersionInfo::FILEFLAGS, if version.prerelease { PRERELEASE } else { 0 });
    for (name, value) in texts(program, version) {
        r.set(name, &value);
    }
    if let Some(icon) = program.icon {
        r.set_icon(icon);
    }
    r
}

fn texts(program: &Program, version: &Version) -> [(&'static str, String); 8] {
    [
        ("ProductName", PRODUCT.into()),
        ("CompanyName", PRODUCT.into()),
        ("LegalCopyright", COPYRIGHT.into()),
        ("FileDescription", program.description.into()),
        ("InternalName", program.bin.into()),
        ("OriginalFilename", program.file.into()),
        ("FileVersion", version.dotted()),
        ("ProductVersion", version.shown.clone()),
    ]
}

fn say(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_version_carries_the_build_number() {
        let dev = Version::of("0.5.0-dev", Some(216));
        assert_eq!((dev.dotted().as_str(), dev.shown.as_str()), ("0.5.0.216", "0.5.0-dev.216"));
        assert_eq!((dev.packed(), dev.prerelease), (0x0000_0005_0000_00D8, true));
        let release = Version::of("0.5.0", Some(u16::MAX));
        assert_eq!((release.dotted().as_str(), release.shown.as_str()), ("0.5.0.65535", "0.5.0 (build 65535)"));
        assert!(!release.prerelease);
        let local = Version::of("1.2.3-dev", None);
        assert_eq!((local.numbers, local.shown.as_str()), ([1, 2, 3, 0], "1.2.3-dev (local)"));
    }

    #[test]
    #[should_panic(expected = "three numbers")]
    fn a_version_windows_cannot_hold_stops_the_build() {
        Version::of("0.70000.0", None);
    }

    #[test]
    fn the_texts_name_the_project() {
        let program =
            Program { bin: "avalanche-game", file: "avalanche-game.exe", description: "Project Avalanche", icon: None };
        let texts = texts(&program, &Version::of("0.5.0", Some(1)));
        let of = |name: &str| texts.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str()).unwrap_or_default();
        assert_eq!((of("ProductName"), of("CompanyName")), ("Project Avalanche", "Project Avalanche"));
        assert_eq!((of("OriginalFilename"), of("InternalName")), ("avalanche-game.exe", "avalanche-game"));
        assert_eq!((of("FileVersion"), of("ProductVersion")), ("0.5.0.1", "0.5.0 (build 1)"));
        for (_, value) in &texts {
            let lower = value.to_lowercase();
            assert!(!value.is_empty() && !lower.contains("electronic arts") && !lower.contains("ssx"), "{value}");
        }
    }
}
