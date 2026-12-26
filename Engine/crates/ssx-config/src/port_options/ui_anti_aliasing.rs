use std::fmt;
use std::str::FromStr;

// PORT(choice): multisampling of the Scaleform player's shapes for smooth edges, the player's setting; the console drew
// them with one sample: the game turns Scaleform's edge anti-aliasing off (0x82593A74) and its frame buffer has
// MultiSampleType 0 (0x82FB57A0). Its own FXAA runs on the scene before them and does not reach them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UiAntiAliasing {
    #[default]
    Off,
    X2,
    X4,
    X8,
}

impl UiAntiAliasing {
    pub const ALL: [UiAntiAliasing; 4] =
        [UiAntiAliasing::Off, UiAntiAliasing::X2, UiAntiAliasing::X4, UiAntiAliasing::X8];
    pub const MEMBER: &str = "ui_anti_aliasing";
    pub const FLAG: &str = "--ui-anti-aliasing";

    pub fn name(self) -> &'static str {
        match self {
            UiAntiAliasing::Off => "Off",
            UiAntiAliasing::X2 => "2x",
            UiAntiAliasing::X4 => "4x",
            UiAntiAliasing::X8 => "8x",
        }
    }

    pub fn from_name(name: &str) -> Option<UiAntiAliasing> {
        UiAntiAliasing::ALL.into_iter().find(|a| a.name() == name)
    }

    pub fn arg(self) -> &'static str {
        match self {
            UiAntiAliasing::Off => "off",
            a => a.name(),
        }
    }

    pub fn samples(self) -> u32 {
        match self {
            UiAntiAliasing::Off => 1,
            UiAntiAliasing::X2 => 2,
            UiAntiAliasing::X4 => 4,
            UiAntiAliasing::X8 => 8,
        }
    }
}

impl fmt::Display for UiAntiAliasing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.arg())
    }
}

impl FromStr for UiAntiAliasing {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        UiAntiAliasing::ALL.into_iter().find(|a| a.arg() == s).ok_or_else(|| {
            let values: Vec<&str> = UiAntiAliasing::ALL.iter().map(|a| a.arg()).collect();
            format!("{}: one of {}", ssx_core::text::quoted_max(s, 64), values.join(", "))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiLevels {
    pub x2: bool,
    pub x4: bool,
    pub x8: bool,
}

impl UiLevels {
    pub const ALL: UiLevels = UiLevels { x2: true, x4: true, x8: true };
    pub const NONE: UiLevels = UiLevels { x2: false, x4: false, x8: false };

    pub fn offers(self, level: UiAntiAliasing) -> bool {
        match level {
            UiAntiAliasing::Off => true,
            UiAntiAliasing::X2 => self.x2,
            UiAntiAliasing::X4 => self.x4,
            UiAntiAliasing::X8 => self.x8,
        }
    }

    // PORT(choice): a level the card does not offer is drawn at the next lower one it has, or, where that would be Off,
    // at the lowest one it has: a card that offers only 4 samples (all WebGPU promises) draws 2x and 8x at 4x. The
    // console had no levels.
    pub fn drawn(self, asked: UiAntiAliasing) -> UiAntiAliasing {
        let offered = || UiAntiAliasing::ALL[1..].iter().copied().filter(|&l| self.offers(l));
        if asked == UiAntiAliasing::Off {
            return asked;
        }
        let at_most = offered().rfind(|l| l.samples() <= asked.samples());
        at_most.or_else(|| offered().next()).unwrap_or(UiAntiAliasing::Off)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_levels_read_back_by_name_and_flag_value_and_nothing_else() {
        assert_eq!(UiAntiAliasing::default(), UiAntiAliasing::Off);
        for a in UiAntiAliasing::ALL {
            assert_eq!(UiAntiAliasing::from_name(a.name()), Some(a));
            assert_eq!(a.arg().parse::<UiAntiAliasing>(), Ok(a));
            assert_eq!(a.to_string(), a.arg());
        }
        assert_eq!(UiAntiAliasing::ALL.map(UiAntiAliasing::samples), [1, 2, 4, 8]);
        for bad in ["", "Off", "16x", "4X", "4", "on", " 2x"] {
            assert!(bad.parse::<UiAntiAliasing>().is_err(), "{bad:?}");
        }
        for bad in ["", "off", "16x", "4X", "4x ", "4"] {
            assert_eq!(UiAntiAliasing::from_name(bad), None, "{bad:?}");
        }
        let e = "x\u{1b}[2J".repeat(100).parse::<UiAntiAliasing>().unwrap_err();
        assert!(!e.contains('\u{1b}') && e.len() < 200 && e.ends_with("off, 2x, 4x, 8x"), "{e}");
    }

    #[test]
    fn a_level_the_card_has_not_is_drawn_at_the_nearest_it_has() {
        use UiAntiAliasing::{Off, X2, X4, X8};
        let drawn = |l: UiLevels| UiAntiAliasing::ALL.map(|a| l.drawn(a));
        assert_eq!(drawn(UiLevels::ALL), [Off, X2, X4, X8]);
        assert_eq!(drawn(UiLevels::NONE), [Off; 4]);
        assert_eq!(drawn(UiLevels { x4: true, ..UiLevels::NONE }), [Off, X4, X4, X4]);
        assert_eq!(drawn(UiLevels { x8: false, ..UiLevels::ALL }), [Off, X2, X4, X4]);
        for bits in 0..8 {
            let l = UiLevels { x2: bits & 1 != 0, x4: bits & 2 != 0, x8: bits & 4 != 0 };
            for a in UiAntiAliasing::ALL {
                assert!(l.offers(l.drawn(a)), "{l:?} {a}");
            }
        }
    }
}
