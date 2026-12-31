use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use operit_host_api::RuntimeStorageHost;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::{Mutex, OnceCell, OwnedMutexGuard};

use crate::PreferencesDataStore::PreferencesDataStoreError;
use crate::RuntimeStorageHost::{defaultHostSecretStoreOption, storageOperation};

const ENCRYPTION_HOST_SECRET_KEY: &str = "operit.preferences.encryption_key.v1";
const ENCRYPTION_KEY_FORMAT: &str = "operit.preferences.encryption.key";
const ENCRYPTION_KEY_VERSION: u32 = 1;
const ENCRYPTED_PREFERENCES_FORMAT: &str = "operit.preferences.encrypted";
const ENCRYPTED_PREFERENCES_VERSION: u32 = 1;
const ENCRYPTION_ALGORITHM: &str = "XChaCha20Poly1305";
const KEY_LENGTH: usize = 32;
const NONCE_LENGTH: usize = 24;

// Separate Host reads and writes need one process-wide publication turn.
static KEY_INITIALIZATION_LOCK: OnceCell<Arc<Mutex<()>>> = OnceCell::const_new();

/// Acquires a publication lease that can travel with the Host storage task.
async fn lockKeyInitialization() -> OwnedMutexGuard<()> {
    KEY_INITIALIZATION_LOCK
        .get_or_init(|| async { Arc::new(Mutex::new(())) })
        .await
        .clone()
        .lock_owned()
        .await
}

#[derive(Clone)]
/// XChaCha20-Poly1305 encryption helper for encrypted preferences files.
pub struct PreferencesEncryption {
    keyId: String,
    key: [u8; KEY_LENGTH],
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredPreferencesEncryptionKey {
    format: String,
    version: u32,
    algorithm: String,
    #[serde(rename = "keyId")]
    keyId: String,
    key: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct EncryptedPreferencesEnvelope {
    format: String,
    version: u32,
    algorithm: String,
    #[serde(rename = "keyId")]
    keyId: String,
    nonce: String,
    ciphertext: String,
}

impl PreferencesEncryption {
    /// Loads or creates the preferences key on the caller's Host storage executor.
    pub async fn load_or_create(host: &dyn RuntimeStorageHost) -> Result<Self, PreferencesDataStoreError> {
        let lease = lockKeyInitialization().await;
        storageOperation(host, "preferences.key.initialize", move || {
            // A cancelled waiter must not release the lease while the Host is publishing the key.
            let _lease = lease;
            Self::loadOrCreateWithSecretStore(defaultHostSecretStoreOption().as_deref())
        }).await?
    }

    /// Reads only the existing host secret; reads never create a replacement key.
    pub fn load_existing() -> Result<Self, PreferencesDataStoreError> {
        Self::loadExistingWithSecretStore(defaultHostSecretStoreOption().as_deref())
    }

    /// Loads the existing key from the selected Host provider.
    fn loadExistingWithSecretStore(
        secretStore: Option<&dyn operit_host_api::HostSecretStore>,
    ) -> Result<Self, PreferencesDataStoreError> {
        let content = Self::readExistingKeyBytes(secretStore)?;
        Self::decodeKeyBytes(&content)
    }

    /// Reads the host key for normal access and exports, without consulting ordinary files.
    pub fn readExistingKeyBytes(
        secretStore: Option<&dyn operit_host_api::HostSecretStore>,
    ) -> Result<Vec<u8>, PreferencesDataStoreError> {
        let secretStore = Self::requireSecretStore(secretStore)?;
        Self::readHostKeyBytes(secretStore)?.ok_or_else(|| PreferencesDataStoreError::Encryption(
            "Preferences encryption key is missing from the Host secret store".into(),
        ))
    }

    /// Reads or publishes one durable key while the caller owns the initialization lease.
    fn loadOrCreateWithSecretStore(
        secretStore: Option<&dyn operit_host_api::HostSecretStore>,
    ) -> Result<Self, PreferencesDataStoreError> {
        let secretStore = Self::requireSecretStore(secretStore)?;
        if let Some(content) = Self::readHostKeyBytes(secretStore)? {
            return Self::decodeKeyBytes(&content);
        }
        let candidate = serde_json::to_vec_pretty(&Self::newStoredKey()?)?;
        let encryption = Self::decodeKeyBytes(&candidate)?;
        secretStore.writeSecret(ENCRYPTION_HOST_SECRET_KEY, &candidate)
            .map_err(|error| PreferencesDataStoreError::Encryption(error.to_string()))?;
        Ok(encryption)
    }

    /// Requires the registered secret provider before accessing encrypted preferences.
    fn requireSecretStore(
        secretStore: Option<&dyn operit_host_api::HostSecretStore>,
    ) -> Result<&dyn operit_host_api::HostSecretStore, PreferencesDataStoreError> {
        secretStore.ok_or_else(|| PreferencesDataStoreError::Encryption(
            "host secret storage is unavailable; encrypted preferences require a host secret store".into(),
        ))
    }

    /// A failed host read must never be treated as an absent key.
    fn readHostKeyBytes(
        secretStore: &dyn operit_host_api::HostSecretStore,
    ) -> Result<Option<Vec<u8>>, PreferencesDataStoreError> {
        secretStore.readSecret(ENCRYPTION_HOST_SECRET_KEY).map_err(|error| {
            PreferencesDataStoreError::Encryption(format!(
                "cannot read the existing preferences key: {error}; encrypted data was preserved"
            ))
        })
    }

    /// Decodes an existing key without creating secrets or changing storage.
    pub fn decodeKeyBytes(content: &[u8]) -> Result<Self, PreferencesDataStoreError> {
        let content = String::from_utf8(content.to_vec())
            .map_err(|error| PreferencesDataStoreError::Message(error.to_string()))?;
        let stored: StoredPreferencesEncryptionKey = serde_json::from_str(&content)?;
        if stored.format != ENCRYPTION_KEY_FORMAT {
            return Err(PreferencesDataStoreError::Encryption(format!(
                "unexpected preferences encryption key format: {}",
                stored.format
            )));
        }
        if stored.version != ENCRYPTION_KEY_VERSION {
            return Err(PreferencesDataStoreError::Encryption(format!(
                "unsupported preferences encryption key version: {}",
                stored.version
            )));
        }
        if stored.algorithm != ENCRYPTION_ALGORITHM {
            return Err(PreferencesDataStoreError::Encryption(format!(
                "unsupported preferences encryption key algorithm: {}",
                stored.algorithm
            )));
        }
        let keyBytes = STANDARD_NO_PAD
            .decode(stored.key.as_bytes())
            .map_err(|error| PreferencesDataStoreError::Encryption(error.to_string()))?;
        let key: [u8; KEY_LENGTH] = keyBytes
            .try_into()
            .map_err(|_| PreferencesDataStoreError::Encryption("invalid key length".to_string()))?;
        Ok(Self {
            keyId: stored.keyId,
            key,
        })
    }

    /// Generates a fresh private candidate before attempting publication.
    fn newStoredKey() -> Result<StoredPreferencesEncryptionKey, PreferencesDataStoreError> {
        let mut key = [0u8; KEY_LENGTH];
        getrandom::getrandom(&mut key)
            .map_err(|error| PreferencesDataStoreError::Encryption(error.to_string()))?;
        let mut keyIdBytes = [0u8; 16];
        getrandom::getrandom(&mut keyIdBytes)
            .map_err(|error| PreferencesDataStoreError::Encryption(error.to_string()))?;
        Ok(StoredPreferencesEncryptionKey {
            format: ENCRYPTION_KEY_FORMAT.to_string(),
            version: ENCRYPTION_KEY_VERSION,
            algorithm: ENCRYPTION_ALGORITHM.to_string(),
            keyId: URL_SAFE_NO_PAD.encode(keyIdBytes),
            key: STANDARD_NO_PAD.encode(key),
        })
    }

    /// Encrypts preference bytes using the storage path as authenticated data.
    pub fn encrypt(
        &self,
        storagePath: &str,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, PreferencesDataStoreError> {
        let cipher = XChaCha20Poly1305::new_from_slice(&self.key)
            .map_err(|error| PreferencesDataStoreError::Encryption(error.to_string()))?;
        let mut nonce = [0u8; NONCE_LENGTH];
        getrandom::getrandom(&mut nonce)
            .map_err(|error| PreferencesDataStoreError::Encryption(error.to_string()))?;
        let ciphertext = cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: plaintext,
                    aad: storagePath.as_bytes(),
                },
            )
            .map_err(|error| PreferencesDataStoreError::Encryption(error.to_string()))?;
        let envelope = EncryptedPreferencesEnvelope {
            format: ENCRYPTED_PREFERENCES_FORMAT.to_string(),
            version: ENCRYPTED_PREFERENCES_VERSION,
            algorithm: ENCRYPTION_ALGORITHM.to_string(),
            keyId: self.keyId.clone(),
            nonce: STANDARD_NO_PAD.encode(nonce),
            ciphertext: STANDARD_NO_PAD.encode(ciphertext),
        };
        Ok(serde_json::to_vec_pretty(&envelope)?)
    }

    /// Decrypts preference bytes and verifies the storage-path authenticated data.
    pub fn decrypt(
        &self,
        storagePath: &str,
        content: &[u8],
    ) -> Result<Vec<u8>, PreferencesDataStoreError> {
        let envelope: EncryptedPreferencesEnvelope = serde_json::from_slice(content)?;
        if envelope.format != ENCRYPTED_PREFERENCES_FORMAT {
            return Err(PreferencesDataStoreError::Encryption(format!(
                "unexpected encrypted preferences format: {}",
                envelope.format
            )));
        }
        if envelope.version != ENCRYPTED_PREFERENCES_VERSION {
            return Err(PreferencesDataStoreError::Encryption(format!(
                "unsupported encrypted preferences version: {}",
                envelope.version
            )));
        }
        if envelope.algorithm != ENCRYPTION_ALGORITHM {
            return Err(PreferencesDataStoreError::Encryption(format!(
                "unsupported encrypted preferences algorithm: {}",
                envelope.algorithm
            )));
        }
        if envelope.keyId != self.keyId {
            return Err(PreferencesDataStoreError::Encryption(
                "encrypted preferences key id mismatch".to_string(),
            ));
        }
        let nonceBytes = STANDARD_NO_PAD
            .decode(envelope.nonce.as_bytes())
            .map_err(|error| PreferencesDataStoreError::Encryption(error.to_string()))?;
        let nonce: [u8; NONCE_LENGTH] = nonceBytes.try_into().map_err(|_| {
            PreferencesDataStoreError::Encryption("invalid nonce length".to_string())
        })?;
        let ciphertext = STANDARD_NO_PAD
            .decode(envelope.ciphertext.as_bytes())
            .map_err(|error| PreferencesDataStoreError::Encryption(error.to_string()))?;
        let cipher = XChaCha20Poly1305::new_from_slice(&self.key)
            .map_err(|error| PreferencesDataStoreError::Encryption(error.to_string()))?;
        cipher
            .decrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &ciphertext,
                    aad: storagePath.as_bytes(),
                },
            )
            .map_err(|error| PreferencesDataStoreError::Encryption(error.to_string()))
    }
}

/// Decodes a stored base64 key into the fixed key byte array.
#[allow(non_snake_case)]
fn decodeStoredKey(value: &str) -> Result<[u8; KEY_LENGTH], PreferencesDataStoreError> {
    let keyBytes = STANDARD_NO_PAD
        .decode(value.as_bytes())
        .map_err(|error| PreferencesDataStoreError::Encryption(error.to_string()))?;
    keyBytes
        .try_into()
        .map_err(|_| PreferencesDataStoreError::Encryption("invalid key length".to_string()))
}

#[cfg(test)]
pub(crate) mod tests {
    pub(crate) const ENCRYPTION_HOST_SECRET_KEY_FOR_TEST: &str = super::ENCRYPTION_HOST_SECRET_KEY;

    /// Reads a key from an explicit secret store for tests.
    pub(crate) fn loadExistingWithSecretStoreForTest(
        secretStore: Option<&dyn operit_host_api::HostSecretStore>,
    ) -> Result<super::PreferencesEncryption, crate::PreferencesDataStore::PreferencesDataStoreError> {
        super::PreferencesEncryption::loadExistingWithSecretStore(secretStore)
    }

    /// Loads or creates preferences encryption with an explicit secret store for tests.
    pub(crate) async fn loadOrCreateWithSecretStoreForTest(
        secretStore: Option<&dyn operit_host_api::HostSecretStore>,
    ) -> Result<super::PreferencesEncryption, crate::PreferencesDataStore::PreferencesDataStoreError>
    {
        let _lease = super::lockKeyInitialization().await;
        super::PreferencesEncryption::loadOrCreateWithSecretStore(secretStore)
    }
}
