//! Shared OAuth helpers for loopback authorization-code logins.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Time since the Unix epoch for credential expiry. Unlike the compaction
/// `SystemClock`, a clock before the epoch is an error rather than zero.
pub fn unix_time() -> anyhow::Result<Duration> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?)
}

/// A PKCE verifier with its S256 challenge and an independent CSRF state.
pub struct Pkce {
    pub verifier: String,
    pub state: String,
    pub challenge: String,
}

impl Pkce {
    /// Draws 64 secure random bytes: 32 for the verifier and 32 for the state.
    /// Callers map the error so each login keeps its own message.
    pub fn generate() -> Result<Self, ring::error::Unspecified> {
        let mut nonce = [0u8; 64];
        SystemRandom::new().fill(&mut nonce)?;
        let verifier = URL_SAFE_NO_PAD.encode(&nonce[..32]);
        let state = URL_SAFE_NO_PAD.encode(&nonce[32..]);
        let challenge =
            URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));
        Ok(Self {
            verifier,
            state,
            challenge,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_uses_s256_over_independent_base64url_values() {
        let pkce = Pkce::generate().unwrap();
        for value in [&pkce.verifier, &pkce.state] {
            assert_eq!(value.len(), 43);
            assert_eq!(URL_SAFE_NO_PAD.decode(value).unwrap().len(), 32);
        }
        assert_ne!(pkce.verifier, pkce.state);
        assert_eq!(
            URL_SAFE_NO_PAD.decode(&pkce.challenge).unwrap(),
            digest::digest(&digest::SHA256, pkce.verifier.as_bytes()).as_ref()
        );
    }
}
