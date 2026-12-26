use std::fmt;
use std::str::FromStr;

// PORT(choice): a performance overlay of four levels (off, the frames a second, with the frame time, detailed: the 1 %
// low and the worst frame, the GPU's frame time, the process's CPU and memory, the frame limit and VSync), the
// player's setting and the Home key's; the console had no such overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PerfOverlay {
    #[default]
    Off,
    Fps,
    FrameTime,
    Detailed,
}

impl PerfOverlay {
    pub const ALL: [PerfOverlay; 4] =
        [PerfOverlay::Off, PerfOverlay::Fps, PerfOverlay::FrameTime, PerfOverlay::Detailed];
    pub const MEMBER: &str = "perf_overlay";
    pub const FLAG: &str = "--perf-overlay";

    pub fn name(self) -> &'static str {
        match self {
            PerfOverlay::Off => "Off",
            PerfOverlay::Fps => "Fps",
            PerfOverlay::FrameTime => "FrameTime",
            PerfOverlay::Detailed => "Detailed",
        }
    }

    pub fn from_name(name: &str) -> Option<PerfOverlay> {
        PerfOverlay::ALL.into_iter().find(|p| p.name() == name)
    }

    pub fn arg(self) -> &'static str {
        match self {
            PerfOverlay::Off => "off",
            PerfOverlay::Fps => "fps",
            PerfOverlay::FrameTime => "frame-time",
            PerfOverlay::Detailed => "detailed",
        }
    }

    pub fn next(self) -> PerfOverlay {
        let i = PerfOverlay::ALL.iter().position(|p| *p == self).unwrap_or(0);
        PerfOverlay::ALL[(i + 1) % PerfOverlay::ALL.len()]
    }
}

impl fmt::Display for PerfOverlay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.arg())
    }
}

impl FromStr for PerfOverlay {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        PerfOverlay::ALL.into_iter().find(|p| p.arg() == s).ok_or_else(|| {
            let values: Vec<&str> = PerfOverlay::ALL.iter().map(|p| p.arg()).collect();
            format!("{}: one of {}", ssx_core::text::quoted_max(s, 64), values.join(", "))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overlay_level_reads_back_by_name_and_flag_value_and_nothing_else() {
        assert_eq!(PerfOverlay::default(), PerfOverlay::Off);
        for p in PerfOverlay::ALL {
            assert_eq!(PerfOverlay::from_name(p.name()), Some(p));
            assert_eq!(p.arg().parse::<PerfOverlay>(), Ok(p));
            assert_eq!(p.to_string(), p.arg());
        }
        let cycle: Vec<PerfOverlay> =
            std::iter::successors(Some(PerfOverlay::Off), |p| Some(p.next())).take(5).collect();
        assert_eq!(
            cycle,
            [PerfOverlay::Off, PerfOverlay::Fps, PerfOverlay::FrameTime, PerfOverlay::Detailed, PerfOverlay::Off]
        );
        for bad in ["", "Off", "FPS", "frametime", "frame_time", "2", " fps", "detailed ", "\u{1b}[2J"] {
            assert!(bad.parse::<PerfOverlay>().is_err(), "{bad:?}");
        }
        for bad in ["off", "fps", "Frame Time", "detailed", ""] {
            assert_eq!(PerfOverlay::from_name(bad), None, "{bad:?}");
        }
        let e = "x\u{1b}".repeat(200).parse::<PerfOverlay>().unwrap_err();
        assert!(!e.contains('\u{1b}') && e.len() < 160, "{e}");
    }
}
