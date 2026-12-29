use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use zeroize::Zeroize;

use crate::error::{AppError, AppResult};

const ENVELOPE_VERSION: u32 = 3;
const LEGACY_ENVELOPE_VERSION: u32 = 2;
const KDF_NAME: &str = "argon2id";
const CIPHER_NAME: &str = "aes-256-gcm";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const MAX_VAULT_BYTES: usize = 32 * 1024 * 1024;
const MIN_MASTER_PASSWORD_CHARS: usize = 8;

#[derive(Clone, Copy)]
struct KdfParams {
    m_cost_kib: u32,
    t_cost: u32,
    p_cost: u32,
}

// v2 envelopes used the old minimum-strength parameters. v3 raises the work
// factor while keeping old vaults decryptable. Parameters are tied to the
// authenticated envelope version, so an attacker cannot silently downgrade.
const LEGACY_KDF: KdfParams = KdfParams {
    m_cost_kib: 19 * 1024,
    t_cost: 2,
    p_cost: 1,
};
const CURRENT_KDF: KdfParams = KdfParams {
    m_cost_kib: 64 * 1024,
    t_cost: 3,
    p_cost: 1,
};

pub fn validate_new_master_password(password: &str) -> AppResult<()> {
    if password.chars().count() < MIN_MASTER_PASSWORD_CHARS {
        return Err(AppError::Message(format!(
            "用于加密上传的主密码至少需要 {MIN_MASTER_PASSWORD_CHARS} 个字符"
        )));
    }
    if password.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::Message(
            "主密码不能是纯数字，请使用更长的随机口令或密码短语".into(),
        ));
    }
    if password.chars().collect::<HashSet<_>>().len() < 6 {
        return Err(AppError::Message(
            "主密码重复字符过多，请增加随机性".into(),
        ));
    }
    Ok(())
}

/// Zero-knowledge encrypted vault envelope safe to store on WebDAV / Git / S3 / cloud drives.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedEnvelope {
    pub v: u32,
    pub kdf: String,
    pub cipher: String,
    pub salt: String,
    pub nonce: String,
    pub ciphertext: String,
}

fn header_aad(v: u32, kdf: &str, cipher: &str) -> Vec<u8> {
    format!("sshys|v={v}|kdf={kdf}|cipher={cipher}").into_bytes()
}

fn kdf_params_for_version(version: u32) -> AppResult<KdfParams> {
    match version {
        LEGACY_ENVELOPE_VERSION => Ok(LEGACY_KDF),
        ENVELOPE_VERSION => Ok(CURRENT_KDF),
        _ => Err(AppError::Message("不支持或已被篡改的加密信封版本".into())),
    }
}

fn derive_key(master_password: &str, salt: &[u8], params: KdfParams) -> AppResult<[u8; 32]> {
    if master_password.is_empty() {
        return Err(AppError::Message("主密码不能为空".to_string()));
    }
    let argon2_params = Params::new(
        params.m_cost_kib,
        params.t_cost,
        params.p_cost,
        Some(32),
    )
        .map_err(|e| AppError::Message(format!("密钥派生参数无效: {e}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, argon2_params);
    let mut key = [0u8; 32];
    argon2
        .hash_password_into(master_password.as_bytes(), salt, &mut key)
        .map_err(|e| AppError::Message(format!("密钥派生失败: {e}")))?;
    Ok(key)
}

fn encrypt_with_params<T: Serialize>(
    value: &T,
    master_password: &str,
    version: u32,
    kdf: KdfParams,
) -> AppResult<Vec<u8>> {
    let mut plaintext = serde_json::to_vec(value)?;
    if plaintext.len() > MAX_VAULT_BYTES {
        plaintext.zeroize();
        return Err(AppError::Message("加密数据超出大小上限 (32 MB)".into()));
    }
    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce_bytes);

    let mut key = derive_key(master_password, &salt, kdf)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| {
        key.zeroize();
        plaintext.zeroize();
        AppError::Crypto
    })?;
    let aad = header_aad(version, KDF_NAME, CIPHER_NAME);
    let result = cipher.encrypt(
        Nonce::from_slice(&nonce_bytes),
        Payload {
            msg: plaintext.as_ref(),
            aad: &aad,
        },
    );
    key.zeroize();
    plaintext.zeroize();
    let ciphertext = result.map_err(|_| AppError::Crypto)?;

    let env = EncryptedEnvelope {
        v: version,
        kdf: KDF_NAME.to_string(),
        cipher: CIPHER_NAME.to_string(),
        salt: B64.encode(salt),
        nonce: B64.encode(nonce_bytes),
        ciphertext: B64.encode(ciphertext),
    };
    Ok(serde_json::to_vec_pretty(&env)?)
}

pub fn encrypt_json<T: Serialize>(value: &T, master_password: &str) -> AppResult<Vec<u8>> {
    encrypt_with_params(value, master_password, ENVELOPE_VERSION, CURRENT_KDF)
}

pub fn decrypt_json<T: for<'de> Deserialize<'de>>(bytes: &[u8], master_password: &str) -> AppResult<T> {
    if bytes.len() > MAX_VAULT_BYTES * 2 {
        return Err(AppError::Message("加密文件超出大小上限".into()));
    }
    let env: EncryptedEnvelope = serde_json::from_slice(bytes).map_err(|_| AppError::Crypto)?;
    let kdf = kdf_params_for_version(env.v)?;
    if env.kdf != KDF_NAME || env.cipher != CIPHER_NAME {
        return Err(AppError::Message("不支持或已被篡改的加密信封格式".into()));
    }
    let salt = B64.decode(&env.salt).map_err(|_| AppError::Crypto)?;
    let nonce_bytes = B64.decode(&env.nonce).map_err(|_| AppError::Crypto)?;
    let ciphertext = B64.decode(&env.ciphertext).map_err(|_| AppError::Crypto)?;
    if salt.len() != SALT_LEN || nonce_bytes.len() != NONCE_LEN || ciphertext.len() > MAX_VAULT_BYTES {
        return Err(AppError::Crypto);
    }

    let mut key = derive_key(master_password, &salt, kdf)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| {
        key.zeroize();
        AppError::Crypto
    })?;
    let aad = header_aad(env.v, &env.kdf, &env.cipher);
    let result = cipher.decrypt(
        Nonce::from_slice(&nonce_bytes),
        Payload {
            msg: ciphertext.as_ref(),
            aad: &aad,
        },
    );
    key.zeroize();
    let mut plaintext = result.map_err(|_| AppError::Crypto)?;
    let parsed = serde_json::from_slice(&plaintext);
    plaintext.zeroize();
    Ok(parsed?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AuthMethod, HostEntry, VaultData};

    #[test]
    fn round_trip_encrypt_decrypt() {
        let mut vault = VaultData::default();
        vault.hosts.push(HostEntry::new(
            "prod-01".into(),
            "prod".into(),
            "10.0.0.1".into(),
            22,
            "deploy".into(),
            AuthMethod::Password,
        ));
        let encrypted = encrypt_json(&vault, "strong-passphrase").unwrap();
        let decrypted: VaultData = decrypt_json(&encrypted, "strong-passphrase").unwrap();
        assert_eq!(decrypted.hosts.len(), 1);
        assert_eq!(decrypted.hosts[0].name, "prod-01");
        assert!(decrypt_json::<VaultData>(&encrypted, "wrong-password").is_err());
        let envelope: EncryptedEnvelope = serde_json::from_slice(&encrypted).unwrap();
        assert_eq!(envelope.v, ENVELOPE_VERSION);
    }

    #[test]
    fn rejects_tampered_envelope_header() {
        let vault = VaultData::default();
        let encrypted = encrypt_json(&vault, "pw").unwrap();
        let mut env: EncryptedEnvelope = serde_json::from_slice(&encrypted).unwrap();
        env.kdf = "pbkdf2".into();
        let tampered = serde_json::to_vec(&env).unwrap();
        assert!(decrypt_json::<VaultData>(&tampered, "pw").is_err());
    }

    #[test]
    fn decrypts_legacy_v2_envelopes_with_legacy_kdf() {
        let vault = VaultData::default();
        let legacy = encrypt_with_params(
            &vault,
            "legacy-passphrase",
            LEGACY_ENVELOPE_VERSION,
            LEGACY_KDF,
        )
        .unwrap();
        let envelope: EncryptedEnvelope = serde_json::from_slice(&legacy).unwrap();
        assert_eq!(envelope.v, LEGACY_ENVELOPE_VERSION);
        let decrypted: VaultData =
            decrypt_json(&legacy, "legacy-passphrase").unwrap();
        assert_eq!(decrypted.hosts.len(), 0);
    }

    #[test]
    fn rejects_version_downgrade() {
        let vault = VaultData::default();
        let encrypted = encrypt_json(&vault, "correct horse battery staple").unwrap();
        let mut envelope: EncryptedEnvelope = serde_json::from_slice(&encrypted).unwrap();
        envelope.v = LEGACY_ENVELOPE_VERSION;
        let tampered = serde_json::to_vec(&envelope).unwrap();
        assert!(decrypt_json::<VaultData>(&tampered, "correct horse battery staple").is_err());
    }

    #[test]
    fn validates_new_master_password_strength() {
        assert!(validate_new_master_password("short").is_err());
        assert!(validate_new_master_password("abcde12").is_err());
        assert!(validate_new_master_password("12345678").is_err());
        assert!(validate_new_master_password("aaaaaaaa").is_err());
        assert!(validate_new_master_password("abcde123").is_ok());
        assert!(validate_new_master_password("correct horse battery staple").is_ok());
    }
}
