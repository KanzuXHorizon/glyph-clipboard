use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use argon2::Argon2;
use rand::{rngs::OsRng, RngCore};
use std::fs;
use std::path::Path;
use std::ptr;
use thiserror::Error;
use zeroize::Zeroize;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

pub const ENVELOPE_VERSION: u8 = 1;
pub const KEY_VERSION: u16 = 1;
pub const BACKUP_MAGIC: &[u8; 4] = b"GLYB";
pub const BACKUP_VERSION: u8 = 1;
const NONCE_LEN: usize = 12;
const SALT_LEN: usize = 16;
const HEADER_LEN: usize = 1 + 2 + NONCE_LEN; // version + key_version + nonce

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("DPAPI protect failed: {0}")]
    DpapiProtect(String),
    #[error("DPAPI unprotect failed: {0}")]
    DpapiUnprotect(String),
    #[error("key file invalid length: {0}")]
    InvalidKeyLength(usize),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("encryption failed")]
    Encrypt,
    #[error("decryption or authentication failed")]
    Decrypt,
    #[error("unsupported envelope version: {0}")]
    UnsupportedEnvelope(u8),
    #[error("unsupported key version: {0}")]
    UnsupportedKeyVersion(u16),
    #[error("truncated ciphertext envelope")]
    TruncatedEnvelope,
    #[error("passphrase key derivation failed")]
    KdfFailed,
    #[error("invalid backup header")]
    InvalidBackupHeader,
}

/// Independent cryptographic domain for Vault entries.
/// Raw key material is zeroized when locked or dropped.
pub struct VaultKey {
    key_version: u16,
    cipher: Aes256Gcm,
    dedup_key: [u8; 32],
}

impl VaultKey {
    pub fn from_root(vault_root: [u8; 32], key_version: u16) -> Self {
        let mut enc_key = blake3::derive_key("glyph/v1/vault/aes-256-gcm/payload", &vault_root);
        let dedup_key = blake3::derive_key("glyph/v1/vault/blake3/dedup", &vault_root);
        let cipher =
            Aes256Gcm::new_from_slice(&enc_key).expect("32-byte key is valid for AES-256-GCM");
        enc_key.zeroize();
        Self {
            key_version,
            cipher,
            dedup_key,
        }
    }

    pub fn from_passphrase(passphrase: &str, salt: &[u8; SALT_LEN]) -> Result<Self, CryptoError> {
        let mut derived = [0u8; 32];
        Argon2::default()
            .hash_password_into(passphrase.as_bytes(), salt, &mut derived)
            .map_err(|_| CryptoError::KdfFailed)?;
        let key = Self::from_root(derived, KEY_VERSION);
        derived.zeroize();
        Ok(key)
    }

    /// Creates a random 256-bit Vault root key and wraps it under an Argon2id passphrase key.
    /// Zero DPAPI fallback: wrong passphrase cannot unwrap the root key.
    pub fn generate_and_wrap_with_passphrase(
        passphrase: &str,
    ) -> Result<(Self, Vec<u8>), CryptoError> {
        let mut vault_root = [0u8; 32];
        OsRng.fill_bytes(&mut vault_root);
        let wrapped = seal_portable_backup(&vault_root, passphrase)?;
        let vk = Self::from_root(vault_root, KEY_VERSION);
        vault_root.zeroize();
        Ok((vk, wrapped))
    }

    /// Unwraps an existing Argon2id-wrapped Vault root key. Never resets data on failure.
    pub fn unwrap_with_passphrase(wrapped: &[u8], passphrase: &str) -> Result<Self, CryptoError> {
        let mut plain = open_portable_backup(wrapped, passphrase)?;
        if plain.len() != 32 {
            let len = plain.len();
            plain.zeroize();
            return Err(CryptoError::InvalidKeyLength(len));
        }
        let mut root = [0u8; 32];
        root.copy_from_slice(&plain);
        plain.zeroize();
        let vk = Self::from_root(root, KEY_VERSION);
        root.zeroize();
        Ok(vk)
    }

    pub fn key_version(&self) -> u16 {
        self.key_version
    }

    pub fn dedup_hash(&self, data: &[u8]) -> [u8; 32] {
        *blake3::keyed_hash(&self.dedup_key, data).as_bytes()
    }

    pub fn encrypt(&self, plaintext: &[u8], aad_context: &[u8]) -> Result<Vec<u8>, CryptoError> {
        encrypt_with_cipher(&self.cipher, self.key_version, plaintext, aad_context)
    }

    pub fn decrypt(&self, envelope: &[u8], aad_context: &[u8]) -> Result<Vec<u8>, CryptoError> {
        decrypt_with_cipher(&self.cipher, self.key_version, envelope, aad_context)
    }
}

impl Drop for VaultKey {
    fn drop(&mut self) {
        self.dedup_key.zeroize();
    }
}

/// Portable encrypted backup independent of Windows DPAPI.
/// Format: [magic:4 "GLYB"][ver:1][salt:16][envelope: version+key_ver+nonce+ct+tag]
pub fn seal_portable_backup(plaintext: &[u8], passphrase: &str) -> Result<Vec<u8>, CryptoError> {
    let mut salt = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    let mut key = [0u8; 32];
    Argon2::default()
        .hash_password_into(passphrase.as_bytes(), &salt, &mut key)
        .map_err(|_| CryptoError::KdfFailed)?;
    let cipher = Aes256Gcm::new_from_slice(&key).expect("32-byte key valid");
    key.zeroize();

    let mut aad = Vec::with_capacity(4 + 1 + SALT_LEN);
    aad.extend_from_slice(BACKUP_MAGIC);
    aad.push(BACKUP_VERSION);
    aad.extend_from_slice(&salt);
    let env = encrypt_with_cipher(&cipher, KEY_VERSION, plaintext, &aad)?;

    let mut out = Vec::with_capacity(4 + 1 + SALT_LEN + env.len());
    out.extend_from_slice(BACKUP_MAGIC);
    out.push(BACKUP_VERSION);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&env);
    Ok(out)
}

pub fn open_portable_backup(blob: &[u8], passphrase: &str) -> Result<Vec<u8>, CryptoError> {
    let prefix = 4 + 1 + SALT_LEN;
    if blob.len() < prefix + HEADER_LEN + 16 || &blob[..4] != BACKUP_MAGIC {
        return Err(CryptoError::InvalidBackupHeader);
    }
    if blob[4] != BACKUP_VERSION {
        return Err(CryptoError::UnsupportedEnvelope(blob[4]));
    }
    let mut salt = [0u8; SALT_LEN];
    salt.copy_from_slice(&blob[5..prefix]);

    let mut key = [0u8; 32];
    Argon2::default()
        .hash_password_into(passphrase.as_bytes(), &salt, &mut key)
        .map_err(|_| CryptoError::KdfFailed)?;
    let cipher = Aes256Gcm::new_from_slice(&key).expect("32-byte key valid");
    key.zeroize();

    let mut aad = Vec::with_capacity(prefix);
    aad.extend_from_slice(&blob[..prefix]);
    decrypt_with_cipher(&cipher, KEY_VERSION, &blob[prefix..], &aad)
}

fn encrypt_with_cipher(
    cipher: &Aes256Gcm,
    key_version: u16,
    plaintext: &[u8],
    aad_context: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let aad = build_aad(ENVELOPE_VERSION, key_version, aad_context);
    let ct = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| CryptoError::Encrypt)?;
    let mut env = Vec::with_capacity(HEADER_LEN + ct.len());
    env.push(ENVELOPE_VERSION);
    env.extend_from_slice(&key_version.to_le_bytes());
    env.extend_from_slice(&nonce_bytes);
    env.extend_from_slice(&ct);
    Ok(env)
}

fn decrypt_with_cipher(
    cipher: &Aes256Gcm,
    expected_key_version: u16,
    envelope: &[u8],
    aad_context: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if envelope.len() < HEADER_LEN + 16 {
        return Err(CryptoError::TruncatedEnvelope);
    }
    let env_ver = envelope[0];
    if env_ver != ENVELOPE_VERSION {
        return Err(CryptoError::UnsupportedEnvelope(env_ver));
    }
    let key_ver = u16::from_le_bytes([envelope[1], envelope[2]]);
    if key_ver != expected_key_version {
        return Err(CryptoError::UnsupportedKeyVersion(key_ver));
    }
    let nonce = Nonce::from_slice(&envelope[3..HEADER_LEN]);
    let ct = &envelope[HEADER_LEN..];
    let aad = build_aad(env_ver, key_ver, aad_context);
    cipher
        .decrypt(nonce, Payload { msg: ct, aad: &aad })
        .map_err(|_| CryptoError::Decrypt)
}

/// Option A key hierarchy:
/// - master_key: random 256-bit key wrapped by Windows DPAPI on disk.
/// - enc_key: domain-separated AES-256-GCM key derived via BLAKE3 KDF.
/// - dedup_key: domain-separated keyed BLAKE3 key for deduplication hashes.
pub struct KeyRing {
    key_version: u16,
    enc_cipher: Aes256Gcm,
    dedup_key: [u8; 32],
}

impl KeyRing {
    pub fn from_master_key(master_key: [u8; 32], key_version: u16) -> Self {
        let enc_key = blake3::derive_key("glyph/v1/aes-256-gcm/payload", &master_key);
        let dedup_key = blake3::derive_key("glyph/v1/blake3/dedup", &master_key);
        let enc_cipher =
            Aes256Gcm::new_from_slice(&enc_key).expect("32-byte key is valid for AES-256-GCM");
        Self {
            key_version,
            enc_cipher,
            dedup_key,
        }
    }

    pub fn generate_new() -> Result<(Self, [u8; 32]), CryptoError> {
        let mut master = [0u8; 32];
        OsRng.fill_bytes(&mut master);
        Ok((Self::from_master_key(master, KEY_VERSION), master))
    }

    pub fn load_or_create_dpapi(path: &Path) -> Result<Self, CryptoError> {
        if path.exists() {
            let wrapped = fs::read(path)?;
            let raw = dpapi_unprotect(&wrapped)?;
            if raw.len() != 32 {
                return Err(CryptoError::InvalidKeyLength(raw.len()));
            }
            let mut master = [0u8; 32];
            master.copy_from_slice(&raw);
            Ok(Self::from_master_key(master, KEY_VERSION))
        } else {
            let (ring, master) = Self::generate_new()?;
            let wrapped = dpapi_protect(&master)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let tmp = path.with_extension("tmp");
            fs::write(&tmp, &wrapped)?;
            fs::rename(&tmp, path)?;
            Ok(ring)
        }
    }

    pub fn key_version(&self) -> u16 {
        self.key_version
    }

    /// Keyed BLAKE3 deduplication hash using the dedicated dedup subkey.
    pub fn dedup_hash(&self, data: &[u8]) -> [u8; 32] {
        *blake3::keyed_hash(&self.dedup_key, data).as_bytes()
    }

    /// Encrypts plaintext into a versioned envelope bound to `aad_context`.
    pub fn encrypt(&self, plaintext: &[u8], aad_context: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let mut nonce_bytes = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let aad = build_aad(ENVELOPE_VERSION, self.key_version, aad_context);
        let ct = self
            .enc_cipher
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext,
                    aad: &aad,
                },
            )
            .map_err(|_| CryptoError::Encrypt)?;

        let mut env = Vec::with_capacity(HEADER_LEN + ct.len());
        env.push(ENVELOPE_VERSION);
        env.extend_from_slice(&self.key_version.to_le_bytes());
        env.extend_from_slice(&nonce_bytes);
        env.extend_from_slice(&ct);
        Ok(env)
    }

    /// Decrypts and authenticates a versioned envelope bound to `aad_context`.
    pub fn decrypt(&self, envelope: &[u8], aad_context: &[u8]) -> Result<Vec<u8>, CryptoError> {
        if envelope.len() < HEADER_LEN + 16 {
            return Err(CryptoError::TruncatedEnvelope);
        }
        let env_ver = envelope[0];
        if env_ver != ENVELOPE_VERSION {
            return Err(CryptoError::UnsupportedEnvelope(env_ver));
        }
        let key_ver = u16::from_le_bytes([envelope[1], envelope[2]]);
        if key_ver != self.key_version {
            return Err(CryptoError::UnsupportedKeyVersion(key_ver));
        }
        let nonce = Nonce::from_slice(&envelope[3..HEADER_LEN]);
        let ct = &envelope[HEADER_LEN..];
        let aad = build_aad(env_ver, key_ver, aad_context);

        self.enc_cipher
            .decrypt(nonce, Payload { msg: ct, aad: &aad })
            .map_err(|_| CryptoError::Decrypt)
    }
}

fn build_aad(env_ver: u8, key_ver: u16, context: &[u8]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(3 + context.len());
    aad.push(env_ver);
    aad.extend_from_slice(&key_ver.to_le_bytes());
    aad.extend_from_slice(context);
    aad
}

fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let mut input = data.to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    let res = unsafe {
        CryptProtectData(
            &in_blob,
            windows::core::w!("GLYPH_MASTER_KEY_V1"),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if let Err(e) = res {
        return Err(CryptoError::DpapiProtect(e.to_string()));
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
    let protected = slice.to_vec();
    unsafe {
        let _ = LocalFree(HLOCAL(out_blob.pbData as _));
    }
    Ok(protected)
}

fn dpapi_unprotect(protected: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let mut input = protected.to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    let res = unsafe {
        CryptUnprotectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if let Err(e) = res {
        return Err(CryptoError::DpapiUnprotect(e.to_string()));
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
    let plain = slice.to_vec();
    unsafe {
        let _ = LocalFree(HLOCAL(out_blob.pbData as _));
    }
    Ok(plain)
}
