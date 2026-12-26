use std::fmt;
use std::str::FromStr;

// PORT(choice): levels up to 16 samples for a sharper picture, the player's setting; the console filtered every
// texture trilinearly or less: none of the disc's 1,946 sampler states names the anisotropic filter, MAXANISOTROPY is 1
// in all of them, and no texture fetch of the shaders sets a ratio of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AnisotropicFiltering {
    #[default]
    Off,
    X2,
    X4,
    X8,
    X16,
}

impl AnisotropicFiltering {
    pub const ALL: [AnisotropicFiltering; 5] = [
        AnisotropicFiltering::Off,
        AnisotropicFiltering::X2,
        AnisotropicFiltering::X4,
        AnisotropicFiltering::X8,
        AnisotropicFiltering::X16,
    ];
    pub const MEMBER: &str = "anisotropic_filtering";
    pub const FLAG: &str = "--anisotropic-filtering";

    pub fn name(self) -> &'static str {
        match self {
            AnisotropicFiltering::Off => "Off",
            AnisotropicFiltering::X2 => "2x",
            AnisotropicFiltering::X4 => "4x",
            AnisotropicFiltering::X8 => "8x",
            AnisotropicFiltering::X16 => "16x",
        }
    }

    pub fn from_name(name: &str) -> Option<AnisotropicFiltering> {
        AnisotropicFiltering::ALL.into_iter().find(|a| a.name() == name)
    }

    pub fn arg(self) -> &'static str {
        match self {
            AnisotropicFiltering::Off => "off",
            a => a.name(),
        }
    }

    pub fn samples(self) -> u16 {
        match self {
            AnisotropicFiltering::Off => 1,
            AnisotropicFiltering::X2 => 2,
            AnisotropicFiltering::X4 => 4,
            AnisotropicFiltering::X8 => 8,
            AnisotropicFiltering::X16 => 16,
        }
    }
}

impl fmt::Display for AnisotropicFiltering {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.arg())
    }
}

impl FromStr for AnisotropicFiltering {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        AnisotropicFiltering::ALL.into_iter().find(|a| a.arg() == s).ok_or_else(|| {
            let values: Vec<&str> = AnisotropicFiltering::ALL.iter().map(|a| a.arg()).collect();
            format!("{}: one of {}", ssx_core::text::quoted_max(s, 64), values.join(", "))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphicsSupport {
    pub anisotropic_filtering: bool,
    pub ui_anti_aliasing: super::UiLevels,
    pub supersampling: [bool; 2],
}

impl GraphicsSupport {
    pub fn holds(&self, scale: super::ResolutionScale) -> bool {
        match scale {
            super::ResolutionScale::Supersampling200 => self.supersampling[0],
            super::ResolutionScale::Supersampling133 => self.supersampling[1],
            _ => true,
        }
    }
}

impl Default for GraphicsSupport {
    fn default() -> Self {
        GraphicsSupport {
            anisotropic_filtering: true,
            ui_anti_aliasing: super::UiLevels::ALL,
            supersampling: [true; 2],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_levels_read_back_by_name_and_flag_value_and_nothing_else() {
        assert_eq!(AnisotropicFiltering::default(), AnisotropicFiltering::Off);
        for a in AnisotropicFiltering::ALL {
            assert_eq!(AnisotropicFiltering::from_name(a.name()), Some(a));
            assert_eq!(a.arg().parse::<AnisotropicFiltering>(), Ok(a));
            assert_eq!(a.to_string(), a.arg());
        }
        assert_eq!(AnisotropicFiltering::ALL.map(AnisotropicFiltering::samples), [1, 2, 4, 8, 16]);
        for bad in ["", "Off", "32x", "16X", "16", "on", " 2x"] {
            assert!(bad.parse::<AnisotropicFiltering>().is_err(), "{bad:?}");
        }
        for bad in ["", "off", "32x", "4X", "4x ", "16"] {
            assert_eq!(AnisotropicFiltering::from_name(bad), None, "{bad:?}");
        }
        let e = "x\u{1b}[2J".repeat(100).parse::<AnisotropicFiltering>().unwrap_err();
        assert!(!e.contains('\u{1b}') && e.len() < 200 && e.ends_with("off, 2x, 4x, 8x, 16x"), "{e}");
    }
}
