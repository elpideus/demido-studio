//! The vault's locked file (DECISIONS U41, U42; research note 05, section 4.6): the values Demido keeps in a file,
//! sealed so that the file alone gives nothing away.
//!
//! `vault-keys.locked` is JSON. The values (an object, name to value) are sealed with AES-256-GCM under a key of their
//! own, made at random when the lock is set up. That key is sealed again once for each way of unlocking the file:
//! with a key Argon2id makes from the person's passphrase (64 MiB, three passes, a salt of its own), and, when the
//! person turns it on, with a key that systemd keeps for the server, sealed to this computer (its TPM, and its own
//! secret, by `systemd-creds`). Changing the passphrase seals the key again and leaves the values as they are. Each
//! seal has a nonce of its own, made at random, and says what it is (its associated data), so that no seal can be
//! passed off as another.

use std::collections::HashMap;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use base64::Engine;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{Error, Result};

pub(super) const FORMAT: &str = "demido-vault-1";
/// A key, wiped from memory when it is let go.
pub(super) type Key = Zeroizing<[u8; 32]>;

/// The file.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Sealed {
    /// What this is: `demido-vault-1`.
    pub format: String,
    /// The values' key, sealed for each way of unlocking.
    pub locks: Vec<Lock>,
    pub nonce: String,
    /// The values, sealed with their key.
    pub values: String,
}

/// The values' key, sealed for one way of unlocking.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Lock {
    /// `passphrase` or `systemd`.
    pub by: String,
    /// How the passphrase is made into a key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argon2: Option<Stretch>,
    pub nonce: String,
    pub key: String,
}

/// Argon2id's settings for a passphrase, and its salt.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Stretch {
    pub memory_kib: u32,
    pub passes: u32,
    pub lanes: u32,
    pub salt: String,
}

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    aws_lc_rs::rand::fill(&mut bytes).map_err(|_| Error::Other("This system gave no randomness.".into()))?;
    Ok(bytes)
}

/// A key made at random.
pub(super) fn random_key() -> Result<Key> {
    Ok(Zeroizing::new(random::<32>()?))
}

fn aead(key: &[u8; 32]) -> Result<LessSafeKey> {
    Ok(LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).map_err(|_| Error::Other("A key could not be used.".into()))?))
}

/// Seals `plain` under `key`, saying it is `what`: its nonce, and what was sealed, in base64.
fn seal(key: &[u8; 32], what: &str, plain: &[u8]) -> Result<(String, String)> {
    let nonce = random::<NONCE_LEN>()?;
    let mut sealed = plain.to_vec();
    aead(key)?.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(what.as_bytes()), &mut sealed).map_err(|_| Error::Other("It could not be sealed.".into()))?;
    Ok((b64().encode(nonce), b64().encode(sealed)))
}

/// Opens what `seal` made, if `key` is the one and it is `what`; nothing otherwise.
fn open(key: &[u8; 32], what: &str, nonce: &str, sealed: &str) -> Option<Zeroizing<Vec<u8>>> {
    let nonce: [u8; NONCE_LEN] = b64().decode(nonce).ok()?.try_into().ok()?;
    let mut buffer = Zeroizing::new(b64().decode(sealed).ok()?);
    let length = aead(key).ok()?.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(what.as_bytes()), &mut buffer).ok()?.len();
    buffer.truncate(length);
    Some(buffer)
}

fn key_from(bytes: &[u8]) -> Option<Key> {
    let array: [u8; 32] = bytes.try_into().ok()?;
    Some(Zeroizing::new(array))
}

impl Stretch {
    fn new() -> Result<Self> {
        Ok(Self { memory_kib: 64 * 1024, passes: 3, lanes: 1, salt: b64().encode(random::<16>()?) })
    }

    /// The passphrase made into a key.
    fn key(&self, passphrase: &str) -> Result<Key> {
        let params = argon2::Params::new(self.memory_kib, self.passes, self.lanes, Some(32)).map_err(|e| Error::Other(format!("The passphrase's settings cannot be used ({e}).")))?;
        let salt = b64().decode(&self.salt).map_err(|_| Error::Other("The passphrase's salt cannot be read.".into()))?;
        let mut key = Zeroizing::new([0u8; 32]);
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
            .hash_password_into(passphrase.as_bytes(), &salt, key.as_mut())
            .map_err(|e| Error::Other(format!("The passphrase could not be made into a key ({e}).")))?;
        Ok(key)
    }
}

impl Lock {
    /// The values' key, sealed with the passphrase.
    pub fn passphrase(data: &Key, passphrase: &str) -> Result<Self> {
        let stretch = Stretch::new()?;
        let (nonce, key) = seal(&*stretch.key(passphrase)?, "demido-vault-1 key passphrase", data.as_ref())?;
        Ok(Self { by: "passphrase".into(), argon2: Some(stretch), nonce, key })
    }

    /// The values' key, sealed with the key systemd keeps.
    pub fn systemd(data: &Key, unlock: &Key) -> Result<Self> {
        let (nonce, key) = seal(unlock, "demido-vault-1 key systemd", data.as_ref())?;
        Ok(Self { by: "systemd".into(), argon2: None, nonce, key })
    }

    /// The values' key, if this is the passphrase.
    pub fn open_with_passphrase(&self, passphrase: &str) -> Result<Option<Key>> {
        let Some(stretch) = &self.argon2 else { return Ok(None) };
        Ok(open(&*stretch.key(passphrase)?, "demido-vault-1 key passphrase", &self.nonce, &self.key).and_then(|k| key_from(&k)))
    }

    /// The values' key, if this is systemd's key.
    pub fn open_with(&self, unlock: &Key) -> Option<Key> {
        open(unlock, "demido-vault-1 key systemd", &self.nonce, &self.key).and_then(|k| key_from(&k))
    }
}

impl Sealed {
    /// The values sealed with `data`, which these locks unlock.
    pub fn new(data: &Key, locks: Vec<Lock>, values: &HashMap<String, String>) -> Result<Self> {
        let plain = Zeroizing::new(serde_json::to_vec(values)?);
        let (nonce, values) = seal(data, "demido-vault-1 values", &plain)?;
        Ok(Self { format: FORMAT.into(), locks, nonce, values })
    }

    /// The values, opened with their key.
    pub fn values(&self, data: &Key) -> Result<HashMap<String, String>> {
        let plain = open(data, "demido-vault-1 values", &self.nonce, &self.values)
            .ok_or_else(|| Error::Other("The vault's locked file does not open with its own key: it was changed, or is damaged.".into()))?;
        Ok(serde_json::from_slice(&plain)?)
    }

    pub fn lock(&self, by: &str) -> Option<&Lock> {
        self.locks.iter().find(|l| l.by == by)
    }

    /// The same locks, over other values.
    pub fn with_values(&self, data: &Key, values: &HashMap<String, String>) -> Result<Self> {
        Self::new(data, self.locks.clone(), values)
    }
}

/// What a systemd credential holds: the key, in base64, as text.
pub(super) fn credential_text(key: &Key) -> Zeroizing<String> {
    Zeroizing::new(b64().encode(key.as_slice()))
}

pub(super) fn key_of_credential(text: &str) -> Option<Key> {
    key_from(&Zeroizing::new(b64().decode(text.trim()).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_values_open_with_their_key_through_either_lock_and_nothing_else() {
        let data = random_key().unwrap();
        let unlock = random_key().unwrap();
        let values = HashMap::from([("gemini.a1".to_string(), "AIzaSy-a-test-key".to_string())]);
        let sealed = Sealed::new(&data, vec![Lock::passphrase(&data, "grey herons wade at dawn").unwrap(), Lock::systemd(&data, &unlock).unwrap()], &values).unwrap();
        let text = serde_json::to_string(&sealed).unwrap();
        assert!(!text.contains("AIzaSy") && !text.contains("grey herons"), "{text}");
        let sealed: Sealed = serde_json::from_str(&text).unwrap();
        let by_passphrase = sealed.lock("passphrase").unwrap().open_with_passphrase("grey herons wade at dawn").unwrap().unwrap();
        assert_eq!(sealed.values(&by_passphrase).unwrap(), values);
        let by_systemd = sealed.lock("systemd").unwrap().open_with(&key_of_credential(&credential_text(&unlock)).unwrap()).unwrap();
        assert_eq!(sealed.values(&by_systemd).unwrap(), values);
        // A wrong passphrase, another key, or one lock's seal passed off as the other's: nothing.
        assert!(sealed.lock("passphrase").unwrap().open_with_passphrase("grey herons wade at dusk").unwrap().is_none());
        assert!(sealed.lock("systemd").unwrap().open_with(&random_key().unwrap()).is_none());
        let mut swapped = sealed.lock("systemd").unwrap().clone();
        swapped.by = "passphrase".into();
        assert!(open(&unlock, "demido-vault-1 key passphrase", &swapped.nonce, &swapped.key).is_none());
        // Values changed by a byte do not open.
        let mut changed = sealed.clone();
        let mut raw = b64().decode(&changed.values).unwrap();
        raw[0] ^= 1;
        changed.values = b64().encode(raw);
        assert!(changed.values(&data).is_err());
    }
}
