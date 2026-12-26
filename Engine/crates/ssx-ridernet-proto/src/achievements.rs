use serde::{Deserialize, Serialize};

use crate::common::{Invalid, Reason, Validate, check_len, check_unique, invalid};

pub const PATH: &str = "/v1/achievements/sync";

pub const IDS: [u16; 50] = [
    0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19,
    0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2A, 0x2D, 0x2E,
    0x2F, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A,
];
pub const MAX_ACHIEVEMENTS: usize = IDS.len();
pub const MAX_TIME: i64 = 253_402_300_799;

pub fn is_title_id(id: u16) -> bool {
    IDS.contains(&id)
}

// PORT(choice): one port endpoint takes the profile's unlocked set and answers the account's (the union the service
// keeps), sent by the game when it is signed in and its set has something the account was not told yet; the console's
// unlocks went to the signed-in Xbox profile (XAM's write, message 0xB0008 at 0x8287CAE0) and Xbox Live synced them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sync;

impl crate::Endpoint for Sync {
    const PATH: &'static str = PATH;
    const MAX_REQUEST_BYTES: usize = 4096;
    const MAX_RESPONSE_BYTES: usize = 4096;
    // PORT(choice): 10 000 ms, the timeout the game passes with every RiderNet command (0x2710 at its send sites); the
    // endpoint is the port's and has no timeout in the game.
    const TIMEOUT_MS: u32 = 10_000;
    type Request = Unlocked;
    type Response = Unlocked;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unlock {
    pub id: u16,
    pub time: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unlocked {
    pub achievements: Vec<Unlock>,
}

impl Validate for Unlocked {
    fn validate(&self) -> Result<(), Invalid> {
        check_len("achievements", &self.achievements, MAX_ACHIEVEMENTS)?;
        for unlock in &self.achievements {
            if !is_title_id(unlock.id) {
                return Err(invalid("achievements.id", Reason::OutOfRange));
            }
            if !(1..=MAX_TIME).contains(&unlock.time) {
                return Err(invalid("achievements.time", Reason::OutOfRange));
            }
        }
        let ids: Vec<u16> = self.achievements.iter().map(|u| u.id).collect();
        check_unique("achievements.id", &ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Endpoint, decode_request, decode_response, encode_request, encode_response};

    fn all() -> Unlocked {
        Unlocked { achievements: IDS.iter().map(|&id| Unlock { id, time: MAX_TIME }).collect() }
    }

    #[test]
    fn the_largest_body_fits_both_ways() {
        let body = encode_request::<Sync>(&all()).expect("encoded");
        assert!(body.len() <= Sync::MAX_REQUEST_BYTES, "{}", body.len());
        assert_eq!(decode_request::<Sync>(&body).expect("decoded"), all());
        let body = encode_response::<Sync>(&all()).expect("encoded");
        assert!(body.len() <= Sync::MAX_RESPONSE_BYTES);
        assert_eq!(decode_response::<Sync>(&body).expect("decoded"), all());
        assert_eq!(decode_request::<Sync>(br#"{"achievements":[]}"#).expect("empty"), Unlocked::default());
    }

    #[test]
    fn hostile_bodies_are_refused() {
        let bad: [&[u8]; 9] = [
            br#"{"achievements":[{"id":6,"time":1}]}"#,
            br#"{"achievements":[{"id":43,"time":1}]}"#,
            br#"{"achievements":[{"id":65536,"time":1}]}"#,
            br#"{"achievements":[{"id":7,"time":0}]}"#,
            br#"{"achievements":[{"id":7,"time":253402300800}]}"#,
            br#"{"achievements":[{"id":7,"time":1},{"id":7,"time":2}]}"#,
            br#"{"achievements":[{"id":7,"time":1,"extra":0}]}"#,
            br#"{"achievements":[],"more":1}"#,
            br#"{"achievements":[{"id":7}]}"#,
        ];
        for body in bad {
            assert!(decode_request::<Sync>(body).is_err(), "{}", String::from_utf8_lossy(body));
            assert!(decode_response::<Sync>(body).is_err(), "{}", String::from_utf8_lossy(body));
        }
        let mut many = all();
        many.achievements.push(Unlock { id: 7, time: 1 });
        assert!(encode_request::<Sync>(&many).is_err(), "51 entries");
        let long = format!(r#"{{"achievements":[]{}}}"#, " ".repeat(Sync::MAX_REQUEST_BYTES));
        assert!(decode_request::<Sync>(long.as_bytes()).is_err(), "over the byte limit");
    }

    #[test]
    fn the_ids_are_the_titles_fifty() {
        assert_eq!(IDS.len(), 50);
        assert!(IDS.windows(2).all(|w| w[0] < w[1]));
        let expected: Vec<u16> = (7..=0x3A).filter(|id| *id != 0x2B && *id != 0x2C).collect();
        assert_eq!(IDS.to_vec(), expected);
    }
}
