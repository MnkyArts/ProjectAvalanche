use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest as _, Sha256};
use zeroize::Zeroizing;

use crate::error::AuthError;

const SECRET_BYTES: usize = 32;

pub(crate) struct Secrets {
    verifier: Zeroizing<String>,
    pub state: String,
    pub nonce: String,
}

fn random_text() -> Result<String, AuthError> {
    let mut bytes = Zeroizing::new([0u8; SECRET_BYTES]);
    getrandom::fill(&mut bytes[..])
        .map_err(|e| AuthError::Loopback(format!("the system gave no random numbers: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(&bytes[..]))
}

impl Secrets {
    pub fn new() -> Result<Secrets, AuthError> {
        Ok(Secrets { verifier: Zeroizing::new(random_text()?), state: random_text()?, nonce: random_text()? })
    }

    pub fn verifier(&self) -> &str {
        &self.verifier
    }

    pub fn challenge(&self) -> String {
        challenge_of(&self.verifier)
    }
}

pub(crate) fn challenge_of(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s256_is_rfc_7636s_example() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(challenge_of(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn the_secrets_are_43_unreserved_characters_and_differ() {
        let a = Secrets::new().expect("random numbers");
        let b = Secrets::new().expect("random numbers");
        for s in [a.verifier(), &a.state, &a.nonce, b.verifier()] {
            assert_eq!(s.len(), 43);
            assert!(s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'), "{s}");
        }
        assert_ne!(a.verifier(), b.verifier());
        assert_ne!(a.state, a.nonce);
        assert_eq!(a.challenge().len(), 43);
    }
}
