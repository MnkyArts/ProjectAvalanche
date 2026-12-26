use std::fmt;
use std::str::FromStr;

use serde_json::Value as Json;

// PORT(choice): the player picks the scene's anti-aliasing: none, the game's FXAA, or SMAA 1x (Jimenez et al., 2012:
// Bevy 0.20's port of it, its shader and its two lookup tables) at its four presets in the FXAA's place, on the same
// tone-mapped frame. The console always drew FXAA 3.11 (fxaa.fxo "Default", forced on by FUN_82FD08B0) at 1280 x 720
// and had no other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AntiAliasing {
    Off,
    #[default]
    Fxaa,
    SmaaLow,
    SmaaMedium,
    SmaaHigh,
    SmaaUltra,
}

impl AntiAliasing {
    pub const ALL: [AntiAliasing; 6] = [
        AntiAliasing::Off,
        AntiAliasing::Fxaa,
        AntiAliasing::SmaaLow,
        AntiAliasing::SmaaMedium,
        AntiAliasing::SmaaHigh,
        AntiAliasing::SmaaUltra,
    ];
    pub const MEMBER: &str = "anti_aliasing";
    pub const OLD_MEMBER: &str = "fxaa";
    pub const FLAG: &str = "--anti-aliasing";

    pub fn name(self) -> &'static str {
        match self {
            AntiAliasing::Off => "Off",
            AntiAliasing::Fxaa => "Fxaa",
            AntiAliasing::SmaaLow => "SmaaLow",
            AntiAliasing::SmaaMedium => "SmaaMedium",
            AntiAliasing::SmaaHigh => "SmaaHigh",
            AntiAliasing::SmaaUltra => "SmaaUltra",
        }
    }

    pub fn from_name(name: &str) -> Option<AntiAliasing> {
        AntiAliasing::ALL.into_iter().find(|a| a.name() == name)
    }

    pub fn arg(self) -> &'static str {
        match self {
            AntiAliasing::Off => "off",
            AntiAliasing::Fxaa => "fxaa",
            AntiAliasing::SmaaLow => "smaa-low",
            AntiAliasing::SmaaMedium => "smaa-medium",
            AntiAliasing::SmaaHigh => "smaa-high",
            AntiAliasing::SmaaUltra => "smaa-ultra",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AntiAliasing::Off => "Off",
            AntiAliasing::Fxaa => "FXAA",
            AntiAliasing::SmaaLow => "SMAA Low",
            AntiAliasing::SmaaMedium => "SMAA Medium",
            AntiAliasing::SmaaHigh => "SMAA High",
            AntiAliasing::SmaaUltra => "SMAA Ultra",
        }
    }

    pub fn smaa(self) -> bool {
        matches!(
            self,
            AntiAliasing::SmaaLow | AntiAliasing::SmaaMedium | AntiAliasing::SmaaHigh | AntiAliasing::SmaaUltra
        )
    }

    pub fn of_old_switch(on: bool) -> AntiAliasing {
        if on { AntiAliasing::Fxaa } else { AntiAliasing::Off }
    }

    pub fn old_switch(self) -> bool {
        self != AntiAliasing::Off
    }

    pub fn from_members(name: Option<&Json>, switch: Option<&Json>) -> (AntiAliasing, Vec<&'static str>) {
        let named = name.map(|v| v.as_str().and_then(AntiAliasing::from_name));
        let on = switch.map(Json::as_bool);
        let mut bad = Vec::new();
        if named == Some(None) {
            bad.push(AntiAliasing::MEMBER);
        }
        if on == Some(None) {
            bad.push(AntiAliasing::OLD_MEMBER);
        }
        let chosen = match (named, on) {
            (Some(Some(a)), _) => a,
            (None, Some(Some(on))) => AntiAliasing::of_old_switch(on),
            _ => AntiAliasing::default(),
        };
        (chosen, bad)
    }
}

impl fmt::Display for AntiAliasing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.arg())
    }
}

impl FromStr for AntiAliasing {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        AntiAliasing::ALL.into_iter().find(|a| a.arg() == s).ok_or_else(|| {
            let values: Vec<&str> = AntiAliasing::ALL.iter().map(|a| a.arg()).collect();
            format!("{}: one of {}", ssx_core::text::quoted_max(s, 64), values.join(", "))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choices_read_back_by_name_and_flag_value_and_fxaa_is_the_games() {
        assert_eq!(AntiAliasing::default(), AntiAliasing::Fxaa);
        for a in AntiAliasing::ALL {
            assert_eq!(AntiAliasing::from_name(a.name()), Some(a));
            assert_eq!(a.arg().parse::<AntiAliasing>(), Ok(a));
            assert_eq!(a.to_string(), a.arg());
        }
        assert_eq!(AntiAliasing::ALL.iter().filter(|a| a.smaa()).count(), 4);
        assert!(!AntiAliasing::Off.smaa() && !AntiAliasing::Fxaa.smaa());
        for bad in ["", "Fxaa", "FXAA", "smaa", "smaa_high", "on", "true", " fxaa"] {
            assert!(bad.parse::<AntiAliasing>().is_err(), "{bad:?}");
        }
        for bad in ["", "fxaa", "FXAA", "SMAA High", "smaa-high", "true", "Fxaa "] {
            assert_eq!(AntiAliasing::from_name(bad), None, "{bad:?}");
        }
        let e = "x\u{1b}[2J".repeat(100).parse::<AntiAliasing>().unwrap_err();
        assert!(!e.contains('\u{1b}') && e.len() < 200 && e.ends_with("smaa-high, smaa-ultra"), "{e}");
    }

    #[test]
    fn a_file_of_before_reads_as_it_drew_and_the_name_wins() {
        let read = |text: &str| {
            let v: Json = serde_json::from_str(text).unwrap();
            AntiAliasing::from_members(v.get(AntiAliasing::MEMBER), v.get(AntiAliasing::OLD_MEMBER))
        };
        let none: Vec<&str> = Vec::new();
        assert_eq!(read(r#"{}"#), (AntiAliasing::Fxaa, none.clone()));
        assert_eq!(read(r#"{"fxaa": true}"#), (AntiAliasing::Fxaa, none.clone()));
        assert_eq!(read(r#"{"fxaa": false}"#), (AntiAliasing::Off, none.clone()));
        for a in AntiAliasing::ALL {
            let v = serde_json::json!({"anti_aliasing": a.name(), "fxaa": a.old_switch()});
            assert_eq!(AntiAliasing::from_members(v.get("anti_aliasing"), v.get("fxaa")), (a, none.clone()));
        }
        assert_eq!(read(r#"{"anti_aliasing": "SmaaLow"}"#), (AntiAliasing::SmaaLow, none.clone()));
        assert_eq!(read(r#"{"fxaa": false, "anti_aliasing": "SmaaHigh"}"#), (AntiAliasing::SmaaHigh, none.clone()));
        assert_eq!(read(r#"{"fxaa": true, "anti_aliasing": "Off"}"#), (AntiAliasing::Off, none));
        assert_eq!(read(r#"{"anti_aliasing": "Taa", "fxaa": false}"#), (AntiAliasing::Fxaa, vec!["anti_aliasing"]));
        assert_eq!(read(r#"{"anti_aliasing": true}"#), (AntiAliasing::Fxaa, vec!["anti_aliasing"]));
        assert_eq!(read(r#"{"fxaa": "off"}"#), (AntiAliasing::Fxaa, vec!["fxaa"]));
        assert_eq!(read(r#"{"fxaa": 0, "anti_aliasing": "SmaaUltra"}"#), (AntiAliasing::SmaaUltra, vec!["fxaa"]));
        assert_eq!(read(r#"{"fxaa": null, "anti_aliasing": null}"#).1, vec!["anti_aliasing", "fxaa"]);
    }

    #[test]
    fn the_switch_of_before_is_off_only_without_anti_aliasing() {
        assert_eq!(AntiAliasing::ALL.map(AntiAliasing::old_switch), [false, true, true, true, true, true]);
        for a in AntiAliasing::ALL {
            let back = AntiAliasing::of_old_switch(a.old_switch());
            assert_eq!(back, if a == AntiAliasing::Off { AntiAliasing::Off } else { AntiAliasing::Fxaa }, "{a:?}");
        }
    }
}
