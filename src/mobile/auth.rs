//! Access key, login challenge and sessions for mobile access.
//!
//! - The access key is 100 random bits shown once on the desktop. The server keeps
//!   only `SHA-256(salt ‖ key)`; the key itself never crosses the network.
//! - Login is a challenge–response: the phone asks for a single-use nonce and sends
//!   `HMAC-SHA-256(SHA-256(salt ‖ key), nonce)`. A captured proof cannot be replayed.
//! - A successful login gets a random session token in an HttpOnly cookie; the
//!   server keeps only its SHA-256.
//! - Failed proofs are limited per client and globally; past the global limit the
//!   login closes until a new key is generated.

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Crockford base32: no I, L, O or U, so the key is easy to read and type.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const KEY_CHARS: usize = 20;
const NONCE_TTL: Duration = Duration::from_secs(90);
const MAX_NONCES: usize = 64;
const SESSION_IDLE: Duration = Duration::from_secs(2 * 60 * 60);
const SESSION_MAX: Duration = Duration::from_secs(12 * 60 * 60);
const MAX_SESSIONS: usize = 6;
const CLIENT_FAILURES: u32 = 5;
const CLIENT_WINDOW: Duration = Duration::from_secs(15 * 60);
const GLOBAL_FAILURES: u32 = 30;

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("the operating system random generator is unavailable");
    bytes
}

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 15) as usize] as char);
    }
    out
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || text.len() > 256 {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

pub fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

/// HMAC-SHA-256 (RFC 2104) for a 32-byte key.
pub fn hmac_sha256(key: &[u8; 32], message: &[u8]) -> [u8; 32] {
    let mut inner = [0x36u8; 64];
    let mut outer = [0x5cu8; 64];
    for (i, byte) in key.iter().enumerate() {
        inner[i] ^= byte;
        outer[i] ^= byte;
    }
    let inner_hash = sha256(&[&inner, message]);
    sha256(&[&outer, &inner_hash])
}

/// Compare without leaking where the first difference is.
pub fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// A new key: 20 Crockford characters (100 bits), shown as `XXXXX-XXXXX-XXXXX-XXXXX`.
pub fn new_key() -> String {
    // One random byte per character, reduced to 5 bits without bias (256 is a multiple of 32).
    let bytes = random_bytes::<KEY_CHARS>();
    let mut key = String::with_capacity(KEY_CHARS + 3);
    for (i, byte) in bytes.iter().enumerate() {
        if i > 0 && i % 5 == 0 {
            key.push('-');
        }
        key.push(ALPHABET[(byte & 31) as usize] as char);
    }
    key
}

/// The key as the server hashes it: upper case, no separators, with the usual
/// Crockford look-alikes folded (O→0, I/L→1).
pub fn normalize_key(key: &str) -> String {
    key.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect()
}

pub enum LoginError {
    /// Wrong proof or unknown nonce; this many tries are left before the client waits.
    Denied(u32),
    /// Too many failures from this client; retry after this many seconds.
    Slow(u64),
    /// Too many failures overall: the login is closed until a new key is made.
    Locked,
}

/// Something the desktop should tell the person about.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A phone signed in; its browser and system, as far as they can be told.
    SignedIn(String),
    /// A wrong key; this many tries are left for that client.
    Failed(u32),
    /// Too many wrong keys: sign-in is closed until a new key is made.
    Locked,
}

/// A signed-in phone, as the desktop lists it.
#[derive(Clone, Debug)]
pub struct Device {
    /// A short handle to sign this one out. Not the cookie, and not derivable into it.
    pub id: String,
    pub label: String,
    pub since: Instant,
    pub seen: Instant,
}

struct Session {
    created: Instant,
    seen: Instant,
    device: String,
    /// End-to-end key for this session (see `e2e`).
    key: [u8; 32],
    replay: super::e2e::Replay,
}

struct Failures {
    count: u32,
    first: Instant,
}

pub struct Auth {
    salt: [u8; 16],
    /// `SHA-256(salt ‖ normalized key)`. The plain key is not kept here.
    verifier: [u8; 32],
    nonces: HashMap<[u8; 16], Instant>,
    sessions: HashMap<[u8; 32], Session>,
    failures: HashMap<String, Failures>,
    global_failures: u32,
    events: Vec<Event>,
    /// When a signed-in phone last asked for anything.
    active: Instant,
}

impl Auth {
    pub fn new(key: &str) -> Self {
        let salt = random_bytes::<16>();
        Self {
            verifier: sha256(&[&salt, normalize_key(key).as_bytes()]),
            salt,
            nonces: HashMap::new(),
            sessions: HashMap::new(),
            failures: HashMap::new(),
            global_failures: 0,
            events: Vec::new(),
            active: Instant::now(),
        }
    }

    pub fn locked(&self) -> bool {
        self.global_failures >= GLOBAL_FAILURES
    }

    fn prune(&mut self) {
        let now = Instant::now();
        self.nonces.retain(|_, issued| now.duration_since(*issued) < NONCE_TTL);
        self.sessions
            .retain(|_, s| now.duration_since(s.seen) < SESSION_IDLE && now.duration_since(s.created) < SESSION_MAX);
        self.failures.retain(|_, f| now.duration_since(f.first) < CLIENT_WINDOW);
    }

    fn client_wait(&self, client: &str) -> Option<u64> {
        let f = self.failures.get(client)?;
        (f.count >= CLIENT_FAILURES).then(|| CLIENT_WINDOW.saturating_sub(f.first.elapsed()).as_secs().max(1))
    }

    /// A single-use challenge: `(salt, nonce)` in hex.
    pub fn challenge(&mut self, client: &str) -> Result<(String, String), LoginError> {
        self.prune();
        if self.locked() {
            return Err(LoginError::Locked);
        }
        if let Some(wait) = self.client_wait(client) {
            return Err(LoginError::Slow(wait));
        }
        if self.nonces.len() >= MAX_NONCES {
            // Drop the oldest so a flood cannot block real logins for long.
            if let Some(oldest) = self.nonces.iter().min_by_key(|(_, t)| **t).map(|(n, _)| *n) {
                self.nonces.remove(&oldest);
            }
        }
        let nonce = random_bytes::<16>();
        self.nonces.insert(nonce, Instant::now());
        Ok((hex(&self.salt), hex(&nonce)))
    }

    /// Check a proof. On success returns a new session token (hex) for the cookie.
    pub fn login(&mut self, client: &str, nonce: &str, proof: &str, device: &str) -> Result<String, LoginError> {
        self.prune();
        if self.locked() {
            return Err(LoginError::Locked);
        }
        if let Some(wait) = self.client_wait(client) {
            return Err(LoginError::Slow(wait));
        }
        let nonce: Option<[u8; 16]> = unhex(nonce).and_then(|n| n.try_into().ok());
        // The nonce is spent whether or not the proof is right.
        let known = nonce.is_some_and(|n| self.nonces.remove(&n).is_some());
        let expected = nonce.map(|n| hmac_sha256(&self.verifier, &n));
        let given = unhex(&proof.to_ascii_lowercase());
        let ok = known
            && matches!((&expected, &given), (Some(e), Some(g)) if constant_eq(e, g));
        if !ok {
            self.global_failures += 1;
            let entry = self.failures.entry(client.to_owned()).or_insert(Failures { count: 0, first: Instant::now() });
            entry.count += 1;
            let left = CLIENT_FAILURES.saturating_sub(entry.count);
            if self.locked() {
                self.events.push(Event::Locked);
                return Err(LoginError::Locked);
            }
            self.events.push(Event::Failed(left));
            return Err(LoginError::Denied(left));
        }
        self.failures.remove(client);
        if self.sessions.len() >= MAX_SESSIONS
            && let Some(oldest) = self.sessions.iter().min_by_key(|(_, s)| s.seen).map(|(k, _)| *k)
        {
            self.sessions.remove(&oldest);
        }
        let token = random_bytes::<32>();
        let now = Instant::now();
        let key = super::e2e::session_key(&self.verifier, &nonce.unwrap_or_default());
        let device = if device.is_empty() { "Navegador".to_owned() } else { device.to_owned() };
        self.sessions.insert(sha256(&[&token]), Session { created: now, seen: now, device: device.clone(), key, replay: Default::default() });
        self.events.push(Event::SignedIn(device));
        self.active = now;
        Ok(hex(&token))
    }

    /// What happened since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// When a signed-in phone last asked for anything (or the server started).
    pub fn last_active(&self) -> Instant {
        self.active
    }

    /// The phones signed in now, oldest first.
    pub fn devices(&mut self) -> Vec<Device> {
        self.prune();
        let mut list: Vec<Device> = self
            .sessions
            .iter()
            .map(|(hash, s)| Device { id: hex(&hash[..6]), label: s.device.clone(), since: s.created, seen: s.seen })
            .collect();
        list.sort_by_key(|d| d.since);
        list
    }

    /// Sign one phone out by its [`Device::id`]. It has to enter the key again.
    pub fn expel(&mut self, id: &str) -> bool {
        let before = self.sessions.len();
        self.sessions.retain(|hash, _| hex(&hash[..6]) != id);
        self.sessions.len() != before
    }

    /// Sign every phone out; the key stays the same.
    pub fn expel_all(&mut self) {
        self.sessions.clear();
    }

    /// The end-to-end key of a live session, if `seq` is new for it. `None` both
    /// for an unknown session and for a repeated request.
    pub fn sealed_request(&mut self, token: &str, seq: u64) -> Option<[u8; 32]> {
        let raw = unhex(token).filter(|t| t.len() == 32)?;
        let session = self.sessions.get_mut(&sha256(&[&raw]))?;
        session.replay.accept(seq).then_some(session.key)
    }

    /// The end-to-end key of a live session, to open its request.
    pub fn session_key(&mut self, token: &str) -> Option<[u8; 32]> {
        let raw = unhex(token).filter(|t| t.len() == 32)?;
        self.sessions.get(&sha256(&[&raw])).map(|s| s.key)
    }

    /// Whether a cookie token belongs to a live session (and mark it as seen).
    pub fn check(&mut self, token: &str) -> bool {
        let Some(raw) = unhex(token).filter(|t| t.len() == 32) else { return false };
        let now = Instant::now();
        let key = sha256(&[&raw]);
        match self.sessions.get_mut(&key) {
            Some(s) if now.duration_since(s.seen) < SESSION_IDLE && now.duration_since(s.created) < SESSION_MAX => {
                s.seen = now;
                self.active = now;
                true
            }
            Some(_) => {
                self.sessions.remove(&key);
                false
            }
            None => false,
        }
    }

    pub fn logout(&mut self, token: &str) {
        if let Some(raw) = unhex(token) {
            self.sessions.remove(&sha256(&[&raw]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prove(auth: &mut Auth, key: &str, client: &str) -> Result<String, LoginError> {
        let (salt, nonce) = auth.challenge(client).ok().unwrap();
        let verifier = sha256(&[&unhex(&salt).unwrap(), normalize_key(key).as_bytes()]);
        let proof = hmac_sha256(&verifier, &unhex(&nonce).unwrap());
        auth.login(client, &nonce, &hex(&proof), "Android · Chrome")
    }

    #[test]
    fn hmac_matches_reference_vector() {
        // HMAC-SHA-256 with a 32-byte key of 0x0b and "Hi There" (checked against Python hmac).
        let key = [0x0bu8; 32];
        assert_eq!(
            hex(&hmac_sha256(&key, b"Hi There")),
            "198a607eb44bfbc69903a0f1cf2bbdc5ba0aa3f3d9ae3c1c7a3b1696a0b68cf7"
        );
    }

    #[test]
    fn keys_are_long_readable_and_normalized() {
        let key = new_key();
        assert_eq!(key.len(), 23);
        assert_eq!(normalize_key(&key).len(), 20);
        assert_eq!(normalize_key("ab0o-1il"), "AB00111");
        assert_ne!(new_key(), new_key());
    }

    #[test]
    fn right_key_logs_in_and_session_checks() {
        let key = new_key();
        let mut auth = Auth::new(&key);
        let token = prove(&mut auth, &key.to_lowercase(), "phone").ok().expect("login");
        assert!(auth.check(&token));
        assert!(!auth.check(&hex(&[0u8; 32])));
        auth.logout(&token);
        assert!(!auth.check(&token));
    }

    #[test]
    fn devices_are_listed_and_can_be_signed_out() {
        let key = new_key();
        let mut auth = Auth::new(&key);
        let first = prove(&mut auth, &key, "a").ok().unwrap();
        let second = prove(&mut auth, &key, "b").ok().unwrap();
        assert_eq!(auth.take_events(), vec![Event::SignedIn("Android · Chrome".into()), Event::SignedIn("Android · Chrome".into())]);
        let devices = auth.devices();
        assert_eq!(devices.len(), 2);
        assert!(!devices[0].id.is_empty() && !first.contains(&devices[0].id), "the handle is not the cookie");
        assert!(auth.expel(&devices[0].id));
        assert_eq!(auth.devices().len(), 1);
        assert!(auth.check(&first) != auth.check(&second), "exactly one of them is signed out");
        auth.expel_all();
        assert!(!auth.check(&first) && !auth.check(&second));
        // Wrong keys are reported to the desktop with the tries left.
        let _ = prove(&mut auth, "WRONG-WRONG-WRONG-WRONG", "c");
        assert_eq!(auth.take_events(), vec![Event::Failed(CLIENT_FAILURES - 1)]);
    }

    #[test]
    fn nonce_is_single_use() {
        let key = new_key();
        let mut auth = Auth::new(&key);
        let (salt, nonce) = auth.challenge("a").ok().unwrap();
        let verifier = sha256(&[&unhex(&salt).unwrap(), normalize_key(&key).as_bytes()]);
        let proof = hex(&hmac_sha256(&verifier, &unhex(&nonce).unwrap()));
        assert!(auth.login("a", &nonce, &proof, "").is_ok());
        assert!(matches!(auth.login("a", &nonce, &proof, ""), Err(LoginError::Denied(_))));
    }

    #[test]
    fn wrong_keys_slow_the_client_then_lock_everything() {
        let key = new_key();
        let mut auth = Auth::new(&key);
        for _ in 0..CLIENT_FAILURES {
            assert!(matches!(prove(&mut auth, "WRONG-WRONG-WRONG-WRONG", "x"), Err(LoginError::Denied(_))));
        }
        assert!(matches!(auth.challenge("x"), Err(LoginError::Slow(_))));
        // Other clients still can, until the global limit closes the login.
        assert!(prove(&mut auth, &key, "y").is_ok());
        let mut client = 0;
        while !auth.locked() {
            client += 1;
            let _ = prove(&mut auth, "WRONG", &format!("c{client}"));
        }
        assert!(matches!(auth.challenge("z"), Err(LoginError::Locked)));
    }
}
