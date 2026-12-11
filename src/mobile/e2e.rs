//! End-to-end encryption between the phone and this app.
//!
//! HTTPS ends at Cloudflare, so the tunnel could read plain JSON. Every API call
//! after sign-in is therefore sealed with AES-256-GCM under a key that only the
//! phone and this app can compute: `HMAC-SHA-256(verifier, "pwa-e2e-v1" ‖ login nonce)`,
//! where the verifier comes from the access key and never crosses the network.
//!
//! A request carries `{seq, args}`; its additional data names the endpoint, so a
//! sealed body cannot be replayed against another one, and `seq` must be new for
//! the session (see `Replay`). A reply is sealed with the request's endpoint and
//! `seq`, so it cannot be swapped for another reply.

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{Value, json};

use super::auth::{hmac_sha256, random_bytes};

const VERSION: &str = "pwa-e2e-v1";
/// How many recent sequence numbers a session remembers.
const WINDOW: u64 = 1024;

/// The session key both ends derive after a successful login.
pub fn session_key(verifier: &[u8; 32], login_nonce: &[u8]) -> [u8; 32] {
    hmac_sha256(verifier, &[VERSION.as_bytes(), login_nonce].concat())
}

pub fn request_aad(path: &str) -> String {
    format!("{VERSION} request {path}")
}

pub fn response_aad(path: &str, seq: u64) -> String {
    format!("{VERSION} response {path} {seq}")
}

/// Encrypt `plain` as `{"iv": base64, "ct": base64}` (the tag is the last 16 bytes of `ct`).
pub fn seal(key: &[u8; 32], aad: &str, plain: &[u8]) -> Value {
    let iv = random_bytes::<12>();
    let cipher = Aes256Gcm::new(key.into());
    let ct = cipher
        .encrypt(Nonce::from_slice(&iv), Payload { msg: plain, aad: aad.as_bytes() })
        .expect("AES-GCM encryption does not fail for in-memory buffers");
    json!({ "iv": B64.encode(iv), "ct": B64.encode(ct) })
}

/// Decrypt a sealed body. `None` when it is malformed, altered, or sealed for another endpoint.
pub fn open(key: &[u8; 32], aad: &str, body: &[u8]) -> Option<Vec<u8>> {
    let sealed: Value = serde_json::from_slice(body).ok()?;
    let iv = B64.decode(sealed["iv"].as_str()?).ok()?;
    let ct = B64.decode(sealed["ct"].as_str()?).ok()?;
    if iv.len() != 12 {
        return None;
    }
    Aes256Gcm::new(key.into()).decrypt(Nonce::from_slice(&iv), Payload { msg: &ct, aad: aad.as_bytes() }).ok()
}

/// Sequence numbers a session has used. Requests may arrive out of order (a poll
/// and a send at once), so any number newer than `WINDOW` behind the highest is
/// accepted once; an old or repeated one is refused.
#[derive(Default)]
pub struct Replay {
    highest: u64,
    seen: std::collections::HashSet<u64>,
}

impl Replay {
    pub fn accept(&mut self, seq: u64) -> bool {
        if seq == 0 || seq + WINDOW <= self.highest || !self.seen.insert(seq) {
            return false;
        }
        if seq > self.highest {
            self.highest = seq;
            let floor = self.highest.saturating_sub(WINDOW);
            self.seen.retain(|s| *s > floor);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_bodies_open_only_with_the_same_key_and_endpoint() {
        let key = session_key(&[7; 32], b"nonce");
        let body = seal(&key, &request_aad("/api/send"), br#"{"seq":1}"#).to_string();
        assert_eq!(open(&key, &request_aad("/api/send"), body.as_bytes()).as_deref(), Some(&br#"{"seq":1}"#[..]));
        // Another endpoint, another key, or a flipped byte: refused.
        assert!(open(&key, &request_aad("/api/reply"), body.as_bytes()).is_none());
        assert!(open(&session_key(&[8; 32], b"nonce"), &request_aad("/api/send"), body.as_bytes()).is_none());
        let mut sealed: Value = serde_json::from_str(&body).unwrap();
        let mut ct = B64.decode(sealed["ct"].as_str().unwrap()).unwrap();
        ct[0] ^= 1;
        sealed["ct"] = json!(B64.encode(ct));
        assert!(open(&key, &request_aad("/api/send"), sealed.to_string().as_bytes()).is_none());
        assert!(open(&key, &request_aad("/api/send"), b"not json").is_none());
    }

    #[test]
    fn ciphertext_hides_the_message() {
        let key = session_key(&[1; 32], b"n");
        let body = seal(&key, "aad", "Crea una landing page secreta".as_bytes()).to_string();
        assert!(!body.contains("landing"));
        // A fresh IV each time: the same message never looks the same twice.
        assert_ne!(body, seal(&key, "aad", "Crea una landing page secreta".as_bytes()).to_string());
    }

    #[test]
    fn web_crypto_vector_matches() {
        // Produced in the browser with the same derivation, IV and AAD as app.js.
        let key = session_key(&[0x11; 32], &[0x22; 16]);
        let sealed = json!({ "iv": "AAAAAAAAAAAAAAAA", "ct": WEB_CRYPTO_CT }).to_string();
        assert_eq!(open(&key, &request_aad("/api/state"), sealed.as_bytes()).as_deref(), Some(&br#"{"seq":1,"args":{}}"#[..]));
    }
    const WEB_CRYPTO_CT: &str = "QAJLs97jr6VtQz6qxAI3OLwPRLxn+fvw9qrIe5vAVXcV7cA=";

    #[test]
    fn sequence_numbers_are_single_use() {
        let mut replay = Replay::default();
        assert!(replay.accept(1));
        assert!(replay.accept(3));
        assert!(replay.accept(2), "out of order but new");
        assert!(!replay.accept(3), "repeated");
        assert!(!replay.accept(0));
        assert!(replay.accept(5000));
        assert!(!replay.accept(10), "older than the window");
        assert!(replay.accept(4500), "inside the window");
    }
}
