use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const KEY_LEN: usize = 32;
pub const KEY_HEX_LEN: usize = KEY_LEN * 2;
pub const MAGIC: &[u8; 4] = b"XVP1";
pub const SESSION_ID_LEN: usize = 16;
pub const COUNTER_LEN: usize = 8;
pub const NONCE_LEN: usize = SESSION_ID_LEN + COUNTER_LEN; // 24 bytes (XChaCha20)
pub const TAG_LEN: usize = 16; // Poly1305 tag
pub const WIRE_HEADER_LEN: usize = MAGIC.len() + NONCE_LEN; // 28 bytes
pub const WIRE_OVERHEAD: usize = WIRE_HEADER_LEN + TAG_LEN; // 44 bytes

/// Packet direction bound into Poly1305 AAD to prevent reflection attacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Direction {
    ClientToServer = 0x01,
    ServerToClient = 0x02,
}

impl Direction {
    fn aad(self) -> [u8; 5] {
        [MAGIC[0], MAGIC[1], MAGIC[2], MAGIC[3], self as u8]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CryptoError {
    InvalidKeyLength,
    InvalidKeyHex,
    RngFailed(String),
    CounterExhausted,
    EncryptFailed,
    DecryptFailed,
    InvalidHeader,
    ReplayDetected,
}

impl fmt::Display for CryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CryptoError::InvalidKeyLength => {
                write!(f, "Encryption key must be exactly {} hex characters (32 bytes).", KEY_HEX_LEN)
            }
            CryptoError::InvalidKeyHex => {
                write!(f, "Encryption key contains invalid hexadecimal characters.")
            }
            CryptoError::RngFailed(e) => write!(f, "OS CSPRNG error: {}", e),
            CryptoError::CounterExhausted => write!(f, "Nonce counter exhausted; reconnect required."),
            CryptoError::EncryptFailed => write!(f, "AEAD encryption failed."),
            CryptoError::DecryptFailed => write!(f, "AEAD decryption/authentication failed."),
            CryptoError::InvalidHeader => write!(f, "Invalid encrypted packet header."),
            CryptoError::ReplayDetected => write!(f, "Replayed or stale packet rejected."),
        }
    }
}

impl std::error::Error for CryptoError {}

/// Generates a fresh 256-bit key using the OS CSPRNG.
pub fn generate_key() -> Result<[u8; KEY_LEN], CryptoError> {
    let mut key = [0u8; KEY_LEN];
    getrandom::getrandom(&mut key).map_err(|e| CryptoError::RngFailed(e.to_string()))?;
    Ok(key)
}

/// Encodes a 32-byte key as lowercase 64-character hex.
pub fn key_to_hex(key: &[u8; KEY_LEN]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(KEY_HEX_LEN);
    for &b in key {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Generates a fresh 256-bit key as a 64-character hex string.
pub fn generate_key_hex() -> Result<String, CryptoError> {
    Ok(key_to_hex(&generate_key()?))
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Parses a 64-character hex PSK into a 32-byte key (whitespace around the key is trimmed).
pub fn parse_key_hex(input: &str) -> Result<[u8; KEY_LEN], CryptoError> {
    let trimmed = input.trim();
    if trimmed.len() != KEY_HEX_LEN {
        return Err(CryptoError::InvalidKeyLength);
    }
    let bytes = trimmed.as_bytes();
    let mut key = [0u8; KEY_LEN];
    for i in 0..KEY_LEN {
        let hi = hex_nibble(bytes[i * 2]).ok_or(CryptoError::InvalidKeyHex)?;
        let lo = hex_nibble(bytes[i * 2 + 1]).ok_or(CryptoError::InvalidKeyHex)?;
        key[i] = (hi << 4) | lo;
    }
    Ok(key)
}

/// WireGuard-style 64-packet sliding anti-replay window for a single sender session.
#[derive(Debug, Clone)]
pub struct ReplayWindow {
    initialized: bool,
    highest: u64,
    bitmap: u64,
    pub last_seen: Instant,
}

impl ReplayWindow {
    pub fn new(now: Instant) -> Self {
        Self {
            initialized: false,
            highest: 0,
            bitmap: 0,
            last_seen: now,
        }
    }

    /// Returns `true` if `counter` is fresh and records it; `false` if duplicate or too old.
    pub fn check_and_record(&mut self, counter: u64, now: Instant) -> bool {
        if !self.initialized {
            self.initialized = true;
            self.highest = counter;
            self.bitmap = 1;
            self.last_seen = now;
            return true;
        }

        if counter > self.highest {
            let diff = counter - self.highest;
            if diff >= 64 {
                self.bitmap = 1;
            } else {
                self.bitmap = (self.bitmap << diff) | 1;
            }
            self.highest = counter;
            self.last_seen = now;
            return true;
        }

        let diff = self.highest - counter;
        if diff >= 64 {
            return false;
        }

        let mask = 1u64 << diff;
        if (self.bitmap & mask) != 0 {
            return false;
        }

        self.bitmap |= mask;
        self.last_seen = now;
        true
    }
}

/// Tracks anti-replay windows keyed by each sender's random 128-bit session ID.
pub struct ReplayTracker {
    windows: HashMap<[u8; SESSION_ID_LEN], ReplayWindow>,
    ttl: Duration,
    max_sessions: usize,
}

impl ReplayTracker {
    pub fn new(ttl: Duration, max_sessions: usize) -> Self {
        Self {
            windows: HashMap::new(),
            ttl,
            max_sessions: max_sessions.max(1),
        }
    }

    pub fn verify(&mut self, session_id: [u8; SESSION_ID_LEN], counter: u64, now: Instant) -> bool {
        if self.windows.len() >= self.max_sessions && !self.windows.contains_key(&session_id) {
            self.windows
                .retain(|_, w| now.duration_since(w.last_seen) <= self.ttl);
            if self.windows.len() >= self.max_sessions {
                if let Some(oldest_key) = self
                    .windows
                    .iter()
                    .min_by_key(|(_, w)| w.last_seen)
                    .map(|(k, _)| *k)
                {
                    self.windows.remove(&oldest_key);
                }
            }
        }

        let entry = self
            .windows
            .entry(session_id)
            .or_insert_with(|| ReplayWindow::new(now));
        entry.check_and_record(counter, now)
    }
}

/// Authenticated XChaCha20-Poly1305 tunnel cipher with CSPRNG session ID + monotonic counter.
pub struct TunnelCipher {
    cipher: XChaCha20Poly1305,
    session_id: [u8; SESSION_ID_LEN],
    tx_counter: AtomicU64,
}

impl TunnelCipher {
    pub fn new(key: &[u8; KEY_LEN]) -> Result<Self, CryptoError> {
        let mut session_id = [0u8; SESSION_ID_LEN];
        getrandom::getrandom(&mut session_id).map_err(|e| CryptoError::RngFailed(e.to_string()))?;
        Ok(Self {
            cipher: XChaCha20Poly1305::new(Key::from_slice(key)),
            session_id,
            tx_counter: AtomicU64::new(0),
        })
    }

    /// Encrypts `plaintext` with a unique 192-bit XChaCha20 nonce and direction-bound AAD.
    /// Frame layout: `[MAGIC(4) | session_id(16) | counter(8) | ciphertext+tag]`.
    pub fn seal(&self, direction: Direction, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let counter = self.tx_counter.fetch_add(1, Ordering::Relaxed);
        if counter == u64::MAX {
            return Err(CryptoError::CounterExhausted);
        }

        let mut nonce_bytes = [0u8; NONCE_LEN];
        nonce_bytes[..SESSION_ID_LEN].copy_from_slice(&self.session_id);
        nonce_bytes[SESSION_ID_LEN..].copy_from_slice(&counter.to_le_bytes());

        let aad = direction.aad();
        let ciphertext = self
            .cipher
            .encrypt(
                XNonce::from_slice(&nonce_bytes),
                Payload {
                    msg: plaintext,
                    aad: &aad,
                },
            )
            .map_err(|_| CryptoError::EncryptFailed)?;

        let mut frame = Vec::with_capacity(WIRE_HEADER_LEN + ciphertext.len());
        frame.extend_from_slice(MAGIC);
        frame.extend_from_slice(&nonce_bytes);
        frame.extend_from_slice(&ciphertext);
        Ok(frame)
    }

    /// Verifies header, direction AAD, and Poly1305 tag, returning `(session_id, counter, plaintext)`.
    /// Always verify `session_id` + `counter` against a `ReplayTracker` after this succeeds.
    pub fn open(
        &self,
        expected_direction: Direction,
        frame: &[u8],
    ) -> Result<([u8; SESSION_ID_LEN], u64, Vec<u8>), CryptoError> {
        if frame.len() < WIRE_OVERHEAD || &frame[..4] != MAGIC {
            return Err(CryptoError::InvalidHeader);
        }

        let nonce_bytes = &frame[4..WIRE_HEADER_LEN];
        let ciphertext = &frame[WIRE_HEADER_LEN..];
        let aad = expected_direction.aad();

        let plaintext = self
            .cipher
            .decrypt(
                XNonce::from_slice(nonce_bytes),
                Payload {
                    msg: ciphertext,
                    aad: &aad,
                },
            )
            .map_err(|_| CryptoError::DecryptFailed)?;

        let mut session_id = [0u8; SESSION_ID_LEN];
        session_id.copy_from_slice(&nonce_bytes[..SESSION_ID_LEN]);
        let mut counter_bytes = [0u8; COUNTER_LEN];
        counter_bytes.copy_from_slice(&nonce_bytes[SESSION_ID_LEN..]);
        let counter = u64::from_le_bytes(counter_bytes);

        Ok((session_id, counter, plaintext))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_hex_roundtrip_and_validation() {
        let hex = generate_key_hex().unwrap();
        assert_eq!(hex.len(), KEY_HEX_LEN);
        let parsed = parse_key_hex(&format!("  {}\n", hex.to_uppercase())).unwrap();
        assert_eq!(key_to_hex(&parsed), hex);

        assert!(parse_key_hex("deadbeef").is_err());
        assert!(parse_key_hex(&"z".repeat(KEY_HEX_LEN)).is_err());
    }

    #[test]
    fn seal_open_roundtrip_and_tamper_rejection() {
        let key = generate_key().unwrap();
        let client = TunnelCipher::new(&key).unwrap();
        let server = TunnelCipher::new(&key).unwrap();

        let msg = b"secret tunnel payload";
        let frame = client.seal(Direction::ClientToServer, msg).unwrap();
        assert_eq!(frame.len(), WIRE_OVERHEAD + msg.len());
        assert!(!frame.windows(msg.len()).any(|w| w == msg));

        let (_sid, counter, opened) = server.open(Direction::ClientToServer, &frame).unwrap();
        assert_eq!(counter, 0);
        assert_eq!(opened, msg);

        // Reflection / wrong direction must fail authentication
        assert!(client.open(Direction::ServerToClient, &frame).is_err());

        // Single-bit tamper must fail authentication
        let mut tampered = frame.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(server.open(Direction::ClientToServer, &tampered).is_err());

        // Wrong key must fail authentication
        let other = TunnelCipher::new(&generate_key().unwrap()).unwrap();
        assert!(other.open(Direction::ClientToServer, &frame).is_err());
    }

    #[test]
    fn replay_window_handles_out_of_order_and_blocks_replays() {
        let now = Instant::now();
        let mut win = ReplayWindow::new(now);

        assert!(win.check_and_record(10, now));
        assert!(!win.check_and_record(10, now)); // duplicate
        assert!(win.check_and_record(9, now)); // out-of-order OK
        assert!(!win.check_and_record(9, now)); // duplicate out-of-order
        assert!(win.check_and_record(75, now)); // jump > 64
        assert!(!win.check_and_record(10, now)); // too old now
        assert!(win.check_and_record(74, now)); // inside new window
    }
}
