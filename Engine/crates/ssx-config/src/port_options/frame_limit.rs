use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use serde_json::Value as Json;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Fps(u16);

impl Fps {
    pub const MIN: u32 = 10;
    pub const MAX: u32 = 1000;

    pub const fn new(n: u32) -> Option<Fps> {
        if n >= Self::MIN && n <= Self::MAX { Some(Fps(n as u16)) } else { None }
    }

    pub fn get(self) -> u32 {
        u32::from(self.0)
    }

    pub fn period(self) -> Duration {
        Duration::from_nanos(1_000_000_000 / u64::from(self.0))
    }

    pub fn from_json(v: &Json) -> Option<Fps> {
        v.as_u64().and_then(|n| u32::try_from(n).ok()).and_then(Fps::new)
    }
}

pub const REFRESH_CAP_MHZ: std::ops::RangeInclusive<u32> = Fps::MIN * 1000..=Fps::MAX * 1000;

pub fn refresh_period(mhz: u32) -> Option<Duration> {
    REFRESH_CAP_MHZ.contains(&mhz).then(|| {
        let mhz = u64::from(mhz);
        Duration::from_nanos((1_000_000_000_000 + mhz / 2) / mhz)
    })
}

// PORT(choice): the frame limiter (the player's setting: off, the refresh rate of the monitor the window is on, 30,
// 60, 120 or 144, or any whole value from 10 to 1000 frames a second); the Xbox 360's game had one display at 60 Hz and
// no such setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FrameLimit {
    #[default]
    Off,
    RefreshRate,
    Fps(Fps),
}

impl FrameLimit {
    pub const PRESETS: [u32; 4] = [30, 60, 120, 144];
    pub const MEMBER: &str = "frame_limit";
    pub const CUSTOM_MEMBER: &str = "frame_limit_custom";
    pub const FLAG: &str = "--frame-limit";
    pub const REFRESH_NAME: &str = "RefreshRate";
    pub const REFRESH_ARG: &str = "refresh";

    pub fn at(n: u32) -> Option<FrameLimit> {
        Fps::new(n).map(FrameLimit::Fps)
    }

    pub fn standard() -> impl Iterator<Item = FrameLimit> {
        [FrameLimit::Off, FrameLimit::RefreshRate].into_iter().chain(Self::PRESETS.into_iter().filter_map(Self::at))
    }

    pub fn cap(self) -> Option<Fps> {
        match self {
            FrameLimit::Fps(f) => Some(f),
            FrameLimit::Off | FrameLimit::RefreshRate => None,
        }
    }

    pub fn is_custom(self) -> bool {
        self.cap().is_some_and(|f| !Self::PRESETS.contains(&f.get()))
    }

    pub fn period(self, refresh_mhz: Option<u32>) -> Option<Duration> {
        match self {
            FrameLimit::Off => None,
            FrameLimit::RefreshRate => refresh_mhz.and_then(refresh_period),
            FrameLimit::Fps(f) => Some(f.period()),
        }
    }

    pub fn from_json(v: &Json) -> Option<FrameLimit> {
        match v {
            Json::Number(_) if v.as_u64() == Some(0) => Some(FrameLimit::Off),
            Json::Number(_) => Fps::from_json(v).map(FrameLimit::Fps),
            Json::String(s) if s == Self::REFRESH_NAME => Some(FrameLimit::RefreshRate),
            _ => None,
        }
    }

    pub fn to_json(self) -> Json {
        match self {
            FrameLimit::Off => Json::from(0),
            FrameLimit::RefreshRate => Json::String(Self::REFRESH_NAME.into()),
            FrameLimit::Fps(f) => Json::from(f.get()),
        }
    }

    pub fn arg(self) -> String {
        match self {
            FrameLimit::Off => "off".into(),
            FrameLimit::RefreshRate => Self::REFRESH_ARG.into(),
            FrameLimit::Fps(f) => f.get().to_string(),
        }
    }
}

impl fmt::Display for FrameLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.arg())
    }
}

impl FromStr for FrameLimit {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let plain = !s.is_empty() && s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit()) && !s.starts_with('0');
        let number = plain.then(|| s.parse::<u32>().ok()).flatten().and_then(FrameLimit::at);
        match s {
            "off" => Ok(FrameLimit::Off),
            _ if s == Self::REFRESH_ARG => Ok(FrameLimit::RefreshRate),
            _ => number.ok_or_else(|| {
                format!(
                    "{}: off, {}, or a whole number of frames a second from {} to {}",
                    ssx_core::text::quoted_max(s, 64),
                    Self::REFRESH_ARG,
                    Fps::MIN,
                    Fps::MAX
                )
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_frame_limit_reads_back_by_flag_value_and_from_the_file() {
        assert_eq!(FrameLimit::default(), FrameLimit::Off);
        let standard: Vec<String> = FrameLimit::standard().map(FrameLimit::arg).collect();
        assert_eq!(standard, ["off", "refresh", "30", "60", "120", "144"]);
        for l in FrameLimit::standard().chain([10, 75, 165, 240, 999, 1000].map(|n| FrameLimit::at(n).unwrap())) {
            assert_eq!(l.arg().parse::<FrameLimit>(), Ok(l));
            assert_eq!(FrameLimit::from_json(&l.to_json()), Some(l));
            assert_eq!(l.to_string(), l.arg());
        }
        for (old, l) in [(0, FrameLimit::Off), (30, FrameLimit::at(30).unwrap()), (144, FrameLimit::at(144).unwrap())] {
            assert_eq!(FrameLimit::from_json(&json!(old)), Some(l));
        }
        assert_eq!(FrameLimit::from_json(&json!("RefreshRate")), Some(FrameLimit::RefreshRate));
        assert!(FrameLimit::at(165).unwrap().is_custom() && !FrameLimit::at(144).unwrap().is_custom());
        assert!(!FrameLimit::RefreshRate.is_custom() && !FrameLimit::Off.is_custom());
    }

    #[test]
    fn a_bad_flag_value_is_refused() {
        for bad in [
            "",
            "Off",
            "OFF",
            "0",
            "9",
            "1001",
            "60fps",
            " 60",
            "60 ",
            "+60",
            "-30",
            "060",
            "60.0",
            "6e1",
            "1e2",
            "NaN",
            "inf",
            "refresh_rate",
            "Refresh",
            "RefreshRate",
            "99999999999",
            "٣٠",
        ] {
            assert!(bad.parse::<FrameLimit>().is_err(), "{bad:?}");
        }
        let e = "x\u{1b}[2J".repeat(100).parse::<FrameLimit>().unwrap_err();
        assert!(!e.contains('\u{1b}') && e.len() < 200, "{e}");
        assert!(e.ends_with("off, refresh, or a whole number of frames a second from 10 to 1000"), "{e}");
    }

    #[test]
    fn a_bad_file_value_is_none() {
        for bad in [
            json!(-1),
            json!(-30),
            json!(9),
            json!(1001),
            json!(60.5),
            json!(60.0),
            json!(1e99),
            json!(u64::MAX),
            json!(i64::MIN),
            json!("60"),
            json!("NaN"),
            json!("refresh"),
            json!("refreshrate"),
            json!(true),
            json!(null),
            json!([60]),
            json!({"fps": 60}),
        ] {
            assert_eq!(FrameLimit::from_json(&bad), None, "{bad}");
        }
        for bad in [json!(0), json!(-60), json!(5), json!(2000), json!(165.5), json!("165"), json!(false), json!(null)]
        {
            assert_eq!(Fps::from_json(&bad), None, "{bad}");
        }
        assert_eq!(Fps::from_json(&json!(165)).map(Fps::get), Some(165));
    }

    #[test]
    fn the_periods_of_the_caps_and_of_refresh_rates() {
        let ns = |d: Option<Duration>| d.map(|d| d.as_nanos());
        assert_eq!(ns(FrameLimit::at(60).unwrap().period(Some(144_000))), Some(16_666_666));
        assert_eq!(ns(FrameLimit::Off.period(Some(60_000))), None);
        let refresh = |mhz| ns(FrameLimit::RefreshRate.period(mhz));
        assert_eq!(refresh(Some(59_940)), Some(16_683_350));
        assert_eq!(refresh(Some(143_860)), Some(6_951_203));
        assert_eq!(refresh(Some(180_000)), Some(5_555_556));
        assert_eq!(refresh(Some(60_000)), Some(16_666_667));
        assert_eq!(refresh(None), None);
        for out in [0, 1_000, 9_999, 1_000_001, u32::MAX] {
            assert_eq!(refresh(Some(out)), None, "{out}");
        }
        assert_eq!(refresh(Some(10_000)), Some(100_000_000));
        assert_eq!(refresh(Some(1_000_000)), Some(1_000_000));
    }
}
