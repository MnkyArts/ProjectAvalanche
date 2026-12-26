// PORT(choice): the port's transport carries the build identity as a request header with PreAuth's CINF.CVER (the one
// of the three strings that is a number and tells the three builds apart), on every request, so a service answers each
// request for the build that sent it; a request without it is the disc's build (no title update applied), whose
// requests stay as they were. The console sent it once per connection: the redirector's ServerInstanceRequest BTIM
// and PreAuthRequest's CINF (CVER, BTIM), which the port does not send (its sign-in replaces Blaze's session).
pub const HEADER: &str = "ridernet-build";

pub const CLNT: &str = "SSX";
pub const BSDK: &str = "3.15.6.0";
pub const DSDK: &str = "8.14.7.1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ClientBuild {
    #[default]
    Disc,
    Tu102,
    Tu302,
}

impl ClientBuild {
    pub const ALL: [Self; 3] = [Self::Disc, Self::Tu102, Self::Tu302];

    pub const fn cver(self) -> u32 {
        match self {
            Self::Disc => 449_053,
            Self::Tu102 => 449_386,
            Self::Tu302 => 450_994,
        }
    }

    pub const fn preauth_btim(self) -> &'static str {
        match self {
            Self::Disc => "Jan 20 2012 18:58:03",
            Self::Tu102 => "Jan 31 2012 19:24:36",
            Self::Tu302 => "Jul  9 2012 11:02:10",
        }
    }

    pub const fn redirector_btim(self) -> &'static str {
        match self {
            Self::Disc => "Jan 20 2012 18:58:45",
            Self::Tu102 => "Jan 31 2012 19:25:19",
            Self::Tu302 => "Jul  9 2012 11:02:49",
        }
    }

    pub const fn of_cver(cver: u32) -> Option<Self> {
        match cver {
            449_053 => Some(Self::Disc),
            449_386 => Some(Self::Tu102),
            450_994 => Some(Self::Tu302),
            _ => None,
        }
    }

    pub fn header(self) -> Option<String> {
        (self != Self::Disc).then(|| self.cver().to_string())
    }

    pub fn from_header(values: &[&[u8]]) -> Result<Self, &'static str> {
        match values {
            [] => Ok(Self::Disc),
            [value] => {
                let text = std::str::from_utf8(value).map_err(|_| "not a build number")?;
                if text.is_empty()
                    || text.len() > 6
                    || !text.bytes().all(|b| b.is_ascii_digit())
                    || text.starts_with('0')
                {
                    return Err("not a build number");
                }
                let cver: u32 = text.parse().map_err(|_| "not a build number")?;
                Self::of_cver(cver).ok_or("no such build")
            }
            _ => Err("more than one build header"),
        }
    }

    pub const fn has_head_to_head(self) -> bool {
        matches!(self, Self::Tu302)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_build_round_trips_its_header() {
        assert_eq!(ClientBuild::Disc.header(), None);
        for build in ClientBuild::ALL {
            let value = build.header().unwrap_or_default();
            let values: Vec<&[u8]> = if value.is_empty() { vec![] } else { vec![value.as_bytes()] };
            assert_eq!(ClientBuild::from_header(&values), Ok(build));
        }
        assert_eq!(ClientBuild::from_header(&[b"449053"]), Ok(ClientBuild::Disc));
    }

    #[test]
    fn a_hostile_header_is_refused() {
        for bad in [&b""[..], b" 450994", b"450994 ", b"+450994", b"0450994", b"450995", b"4509940", b"\xff", b"-1"] {
            assert!(ClientBuild::from_header(&[bad]).is_err(), "{bad:?}");
        }
        assert!(ClientBuild::from_header(&[b"450994", b"450994"]).is_err());
    }

    #[test]
    fn the_numbers_are_the_ghost_build_numbers() {
        assert_eq!(ClientBuild::Disc.cver(), 0x6DA1D);
        assert_eq!(ClientBuild::Tu102.cver(), 0x6DB6A);
        assert_eq!(ClientBuild::Tu302.cver(), 0x6E1B2);
        assert!(ClientBuild::Tu302.has_head_to_head() && !ClientBuild::Tu102.has_head_to_head());
    }
}
