use serde::{Deserialize, Serialize};

use crate::common::{AccountName, Empty, EntityId, Invalid, Validate};

pub const PATH: &str = "/v1/session";

// PORT(choice): one port endpoint answers the signed-in account's entity id and shown name, asked by the online
// managers once a connection; the console's Blaze login (lane r11) put the local user, its entity id at +0x20, into
// the hub when the session began, and the port's sign-in and HTTPS replace Blaze's session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session;

impl crate::Endpoint for Session {
    const PATH: &'static str = PATH;
    const MAX_REQUEST_BYTES: usize = 64;
    const MAX_RESPONSE_BYTES: usize = 256;
    // PORT(choice): 10 000 ms, the timeout the game passes with every RiderNet command (0x2710 at its send sites); the
    // endpoint is the port's and has no timeout in the game.
    const TIMEOUT_MS: u32 = 10_000;
    type Request = Empty;
    type Response = SessionUser;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionUser {
    pub id: EntityId,
    pub name: AccountName,
}

impl Validate for SessionUser {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decode_response, encode_response};

    #[test]
    fn the_answer_is_read_strictly() {
        let user = SessionUser {
            id: EntityId::new(7).expect("an id"),
            name: AccountName::try_from("rider".to_owned()).expect("a name"),
        };
        let bytes = encode_response::<Session>(&user).expect("encoded");
        assert_eq!(decode_response::<Session>(&bytes).expect("decoded"), user);
        assert!(decode_response::<Session>(br#"{"id":0,"name":"x"}"#).is_err(), "entity id 0 is no account");
        assert!(decode_response::<Session>(br#"{"id":1,"name":"x","extra":1}"#).is_err());
        let long = format!(r#"{{"id":1,"name":"{}"}}"#, "n".repeat(300));
        assert!(decode_response::<Session>(long.as_bytes()).is_err(), "over the byte limit");
    }
}
