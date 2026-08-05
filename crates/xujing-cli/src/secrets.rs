//! 全局加密凭证：`~/.xujing/credentials.enc`（Argon2id + AES-256-GCM）。

use anyhow::{bail, Context, Result};
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::config::{self, LlmSection};

const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SecretsFile {
    #[serde(default)]
    pub providers: HashMap<String, ProviderSecret>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProviderSecret {
    pub api_key: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Envelope {
    version: u32,
    kdf: String,
    salt: String,
    nonce: String,
    ciphertext: String,
}

pub fn credentials_path() -> PathBuf {
    config::global_dir().join("credentials.enc")
}

fn argon2() -> Result<Argon2<'static>> {
    let params = Params::new(19_456, 2, 1, Some(KEY_LEN))
        .map_err(|e| anyhow::anyhow!("argon2 params: {e}"))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

fn derive_key(passphrase: &str, salt: &[u8]) -> Result<[u8; KEY_LEN]> {
    let mut key = [0u8; KEY_LEN];
    argon2()?
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| anyhow::anyhow!("argon2: {e}"))?;
    Ok(key)
}

pub fn encrypt_store(passphrase: &str, secrets: &SecretsFile) -> Result<()> {
    config::ensure_global_dir()?;
    let plaintext = serde_json::to_vec(secrets).context("serialize secrets")?;
    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut salt);
    rand::thread_rng().fill_bytes(&mut nonce_bytes);

    let key = derive_key(passphrase, &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key).context("aes key")?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_ref())
        .map_err(|e| anyhow::anyhow!("encrypt: {e}"))?;

    let env = Envelope {
        version: 1,
        kdf: "argon2id".into(),
        salt: B64.encode(salt),
        nonce: B64.encode(nonce_bytes),
        ciphertext: B64.encode(ciphertext),
    };
    let path = credentials_path();
    let text = serde_json::to_string_pretty(&env)?;
    fs::write(&path, text).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

pub fn decrypt_store(passphrase: &str) -> Result<SecretsFile> {
    decrypt_store_at(&credentials_path(), passphrase)
}

pub fn decrypt_store_at(path: &Path, passphrase: &str) -> Result<SecretsFile> {
    let text = fs::read_to_string(path)
        .with_context(|| format!("read {}", path.display()))?;
    let env: Envelope = serde_json::from_str(&text).context("parse credentials.enc")?;
    if env.version != 1 {
        bail!("不支持的 credentials 版本：{}", env.version);
    }
    let salt = B64.decode(&env.salt).context("decode salt")?;
    let nonce_bytes = B64.decode(&env.nonce).context("decode nonce")?;
    let ciphertext = B64.decode(&env.ciphertext).context("decode ciphertext")?;
    if salt.len() != SALT_LEN || nonce_bytes.len() != NONCE_LEN {
        bail!("credentials.enc 盐/nonce 长度异常");
    }
    let key = derive_key(passphrase, &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key).context("aes key")?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let plaintext = cipher
        .decrypt(nonce, ciphertext.as_ref())
        .map_err(|_| anyhow::anyhow!("解密失败：口令错误或文件损坏"))?;
    let secrets: SecretsFile =
        serde_json::from_slice(&plaintext).context("parse secrets plaintext")?;
    Ok(secrets)
}

pub fn clear_store() -> Result<bool> {
    let path = credentials_path();
    if path.exists() {
        fs::remove_file(&path).with_context(|| format!("remove {}", path.display()))?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// 读取解锁口令：`XUJING_SECRETS_KEY` 优先，否则交互提示。
pub fn read_passphrase(prompt: &str) -> Result<String> {
    if let Ok(key) = std::env::var("XUJING_SECRETS_KEY") {
        if !key.is_empty() {
            return Ok(key);
        }
    }
    eprint!("{prompt}");
    let _ = io::stderr().flush();
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .context("read passphrase")?;
    let pass = line.trim_end_matches(['\r', '\n']).to_string();
    if pass.is_empty() {
        bail!("口令不能为空");
    }
    Ok(pass)
}

fn read_line_prompt(prompt: &str) -> Result<String> {
    eprint!("{prompt}");
    let _ = io::stderr().flush();
    let mut line = String::new();
    io::stdin().read_line(&mut line).context("read line")?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

#[allow(dead_code)]
/// 解析 API key：① env → ② 当前 default profile 明文 → ③ credentials.enc（可选）。
pub fn resolve_api_key(llm: &LlmSection) -> Result<Option<String>> {
    if let Ok(k) = std::env::var("XUJING_API_KEY") {
        if !k.is_empty() {
            return Ok(Some(k));
        }
    }
    if let Ok(k) = std::env::var("OPENAI_API_KEY") {
        if !k.is_empty() {
            return Ok(Some(k));
        }
    }

    if let Ok(p) = llm.active_profile() {
        if !p.api_key.is_empty() {
            return Ok(Some(p.api_key.clone()));
        }
    }

    let path = credentials_path();
    if path.exists() {
        let pass = read_passphrase("解锁凭证口令（或设置 XUJING_SECRETS_KEY）：")?;
        let secrets = decrypt_store(&pass)?;
        if let Some(p) = secrets.providers.get("openai_compatible") {
            if !p.api_key.is_empty() {
                return Ok(Some(p.api_key.clone()));
            }
        }
        eprintln!("警告：credentials.enc 中无 openai_compatible.api_key");
    }

    Ok(None)
}

/// 测试用：不读 stdin，仅 env + profile 明文 + 指定路径密文。
#[cfg(test)]
pub fn resolve_api_key_with(
    llm: &LlmSection,
    enc_path: Option<&Path>,
    passphrase: Option<&str>,
) -> Result<Option<String>> {
    if let Ok(k) = std::env::var("XUJING_API_KEY") {
        if !k.is_empty() {
            return Ok(Some(k));
        }
    }
    if let Ok(k) = std::env::var("OPENAI_API_KEY") {
        if !k.is_empty() {
            return Ok(Some(k));
        }
    }
    if let Ok(p) = llm.active_profile() {
        if !p.api_key.is_empty() {
            return Ok(Some(p.api_key.clone()));
        }
    }
    if let (Some(path), Some(pass)) = (enc_path, passphrase) {
        if path.exists() {
            let secrets = decrypt_store_at(path, pass)?;
            if let Some(p) = secrets.providers.get("openai_compatible") {
                if !p.api_key.is_empty() {
                    return Ok(Some(p.api_key.clone()));
                }
            }
        }
    }
    Ok(None)
}

pub fn cmd_secrets_set(provider: &str) -> Result<()> {
    let api_key = read_line_prompt(&format!("输入 {provider} API Key："))?;
    if api_key.is_empty() {
        bail!("API Key 不能为空");
    }
    let pass = if let Ok(k) = std::env::var("XUJING_SECRETS_KEY") {
        if !k.is_empty() {
            k
        } else {
            read_passphrase("设置加密口令：")?
        }
    } else {
        read_passphrase("设置加密口令：")?
    };

    let mut secrets = if credentials_path().exists() {
        match decrypt_store(&pass) {
            Ok(s) => s,
            Err(_) => {
                eprintln!("无法用当前口令打开已有凭证，将覆盖写入新文件。");
                SecretsFile::default()
            }
        }
    } else {
        SecretsFile::default()
    };
    secrets.providers.insert(
        provider.to_string(),
        ProviderSecret {
            api_key: api_key.clone(),
        },
    );
    encrypt_store(&pass, &secrets)?;
    println!(
        "已加密写入 {}（provider={provider}）",
        credentials_path().display()
    );
    Ok(())
}

pub fn cmd_secrets_clear() -> Result<()> {
    if clear_store()? {
        println!("已删除 {}", credentials_path().display());
    } else {
        println!("无凭证文件，无需清除。");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("credentials.enc");
        let mut secrets = SecretsFile::default();
        secrets.providers.insert(
            "openai_compatible".into(),
            ProviderSecret {
                api_key: "sk-test-123".into(),
            },
        );

        // write via temp path by monkeypatching encrypt locally
        let passphrase = "test-passphrase";
        let plaintext = serde_json::to_vec(&secrets).unwrap();
        let mut salt = [0u8; SALT_LEN];
        let mut nonce_bytes = [0u8; NONCE_LEN];
        rand::thread_rng().fill_bytes(&mut salt);
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let key = derive_key(passphrase, &salt).unwrap();
        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_ref())
            .unwrap();
        let env = Envelope {
            version: 1,
            kdf: "argon2id".into(),
            salt: B64.encode(salt),
            nonce: B64.encode(nonce_bytes),
            ciphertext: B64.encode(ciphertext),
        };
        fs::write(&path, serde_json::to_string(&env).unwrap()).unwrap();

        let loaded = decrypt_store_at(&path, passphrase).unwrap();
        assert_eq!(
            loaded.providers["openai_compatible"].api_key,
            "sk-test-123"
        );
    }

    #[test]
    fn wrong_passphrase_fails() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("credentials.enc");
        let secrets = SecretsFile {
            providers: HashMap::from([(
                "openai_compatible".into(),
                ProviderSecret {
                    api_key: "sk".into(),
                },
            )]),
        };
        let plaintext = serde_json::to_vec(&secrets).unwrap();
        let mut salt = [0u8; SALT_LEN];
        let mut nonce_bytes = [0u8; NONCE_LEN];
        rand::thread_rng().fill_bytes(&mut salt);
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let key = derive_key("correct", &salt).unwrap();
        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_ref())
            .unwrap();
        let env = Envelope {
            version: 1,
            kdf: "argon2id".into(),
            salt: B64.encode(salt),
            nonce: B64.encode(nonce_bytes),
            ciphertext: B64.encode(ciphertext),
        };
        fs::write(&path, serde_json::to_string(&env).unwrap()).unwrap();
        assert!(decrypt_store_at(&path, "wrong").is_err());
    }

    #[test]
    fn resolve_prefers_env_over_toml() {
        let _g = ENV_LOCK.lock().unwrap();
        let prev_x = std::env::var("XUJING_API_KEY").ok();
        let prev_o = std::env::var("OPENAI_API_KEY").ok();
        std::env::set_var("XUJING_API_KEY", "from-env");
        std::env::remove_var("OPENAI_API_KEY");
        let mut llm = LlmSection::default();
        llm.default = "openai".into();
        if let Some(p) = llm.profiles.get_mut("openai") {
            p.api_key = "from-toml".into();
        }
        let got = resolve_api_key_with(&llm, None, None).unwrap();
        assert_eq!(got.as_deref(), Some("from-env"));
        restore_env("XUJING_API_KEY", prev_x);
        restore_env("OPENAI_API_KEY", prev_o);
    }

    #[test]
    fn resolve_falls_back_to_toml() {
        let _g = ENV_LOCK.lock().unwrap();
        let prev_x = std::env::var("XUJING_API_KEY").ok();
        let prev_o = std::env::var("OPENAI_API_KEY").ok();
        std::env::remove_var("XUJING_API_KEY");
        std::env::remove_var("OPENAI_API_KEY");
        let mut llm = LlmSection::default();
        llm.default = "openai".into();
        if let Some(p) = llm.profiles.get_mut("openai") {
            p.api_key = "from-toml".into();
        }
        let got = resolve_api_key_with(&llm, None, None).unwrap();
        assert_eq!(got.as_deref(), Some("from-toml"));
        restore_env("XUJING_API_KEY", prev_x);
        restore_env("OPENAI_API_KEY", prev_o);
    }

    fn restore_env(key: &str, prev: Option<String>) {
        match prev {
            Some(v) => std::env::set_var(key, v),
            None => std::env::remove_var(key),
        }
    }

    use std::sync::Mutex;
    static ENV_LOCK: Mutex<()> = Mutex::new(());
}
