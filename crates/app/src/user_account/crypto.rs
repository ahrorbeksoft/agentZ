//! Client-side key derivation and AES-256-GCM vault encryption (`design/user-account`, topic 1 A).
//!
//! Uses `ring` on native platforms and the browser's Web Crypto API (`SubtleCrypto`) on wasm32.
//! Both derive identical keys (PBKDF2-HMAC-SHA256 -> SHA-256 domain-separated `auth_key` and
//! `vault_key`) and produce identical AES-256-GCM `(12-byte nonce, ciphertext || 16-byte tag)`
//! payloads, so a vault encrypted on desktop decrypts seamlessly in browsers and vice versa.

use anyhow::{Context as _, Result, anyhow};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use sha2::{Digest as _, Sha256};

pub(crate) const DEFAULT_KDF_ITERATIONS: u32 = 200_000;
/// The rounds an account's password may be protected with, as the Worker's
/// `MIN_CLIENT_KDF_ITERATIONS` and `MAX_CLIENT_KDF_ITERATIONS` (`site/web/worker/index.ts`).
pub(crate) const KDF_ITERATIONS: std::ops::RangeInclusive<u32> = 100_000..=1_000_000;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DerivedKeys {
    /// Sent to the Cloudflare Worker (which re-hashes it with PBKDF2 + server salt).
    pub auth_key_b64: String,
    /// Kept on the client only; encrypts/decrypts the cloud sync vault.
    pub vault_key: [u8; KEY_LEN],
}

/// Derives the password's keys on a thread of its own: its 200,000 rounds take the UI's long
/// enough to see. A browser derives them outside the page's thread itself.
pub(crate) async fn derive_keys_aside(
    password: String,
    client_salt: String,
    iterations: u32,
    #[cfg_attr(target_family = "wasm", allow(unused_variables))] cx: &gpui::AsyncApp,
) -> Result<DerivedKeys> {
    #[cfg(not(target_family = "wasm"))]
    {
        use gpui::AppContext as _;
        cx.background_spawn(derive_keys(password, client_salt, iterations))
            .await
    }
    #[cfg(target_family = "wasm")]
    {
        derive_keys(password, client_salt, iterations).await
    }
}

fn split_master_key(master_key: &[u8; KEY_LEN]) -> DerivedKeys {
    let mut auth = Sha256::new();
    auth.update(b"agentz-auth-v1:");
    auth.update(master_key);
    let auth_bytes: [u8; KEY_LEN] = auth.finalize().into();

    let mut vault = Sha256::new();
    vault.update(b"agentz-vault-v1:");
    vault.update(master_key);
    let vault_key: [u8; KEY_LEN] = vault.finalize().into();

    DerivedKeys {
        auth_key_b64: BASE64.encode(auth_bytes),
        vault_key,
    }
}

pub(crate) fn encode_vault_key(key: &[u8; KEY_LEN]) -> String {
    BASE64.encode(key)
}

pub(crate) fn decode_vault_key(encoded: &str) -> Result<[u8; KEY_LEN]> {
    let bytes = BASE64
        .decode(encoded)
        .context("decoding stored vault key")?;
    bytes
        .try_into()
        .map_err(|_| anyhow!("stored vault key has unexpected length"))
}

/// The key doesn't open the vault: a mistyped password, or one changed on another device since.
/// A damaged vault looks the same.
#[derive(Debug)]
pub(crate) struct WrongVaultKey;

impl std::fmt::Display for WrongVaultKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("couldn't decrypt vault (wrong password or corrupted data)")
    }
}

impl std::error::Error for WrongVaultKey {}

#[cfg(not(target_family = "wasm"))]
mod platform {
    use std::num::NonZeroU32;

    use anyhow::{Context as _, Result, anyhow};
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD as BASE64;
    use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
    use ring::pbkdf2;
    use ring::rand::{SecureRandom as _, SystemRandom};

    use super::{DerivedKeys, KEY_LEN, NONCE_LEN, SALT_LEN, split_master_key};

    pub(crate) fn random_salt_b64() -> Result<String> {
        let mut salt = [0u8; SALT_LEN];
        SystemRandom::new()
            .fill(&mut salt)
            .map_err(|_| anyhow!("failed to generate random salt"))?;
        Ok(BASE64.encode(salt))
    }

    pub(crate) async fn derive_keys(
        password: String,
        client_salt_b64: String,
        iterations: u32,
    ) -> Result<DerivedKeys> {
        let salt = BASE64
            .decode(&client_salt_b64)
            .context("decoding client salt")?;
        let iterations = NonZeroU32::new(iterations).context("KDF iterations must be non-zero")?;
        let mut master_key = [0u8; KEY_LEN];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            iterations,
            &salt,
            password.as_bytes(),
            &mut master_key,
        );
        Ok(split_master_key(&master_key))
    }

    pub(crate) async fn encrypt_vault(
        vault_key: [u8; KEY_LEN],
        plaintext: Vec<u8>,
    ) -> Result<(String, String)> {
        let mut nonce_bytes = [0u8; NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce_bytes)
            .map_err(|_| anyhow!("failed to generate vault nonce"))?;
        let unbound =
            UnboundKey::new(&AES_256_GCM, &vault_key).map_err(|_| anyhow!("invalid vault key"))?;
        let key = LessSafeKey::new(unbound);
        let mut buf = plaintext;
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::empty(),
            &mut buf,
        )
        .map_err(|_| anyhow!("vault encryption failed"))?;
        Ok((BASE64.encode(nonce_bytes), BASE64.encode(buf)))
    }

    pub(crate) async fn decrypt_vault(
        vault_key: [u8; KEY_LEN],
        nonce_b64: String,
        ciphertext_b64: String,
    ) -> Result<Vec<u8>> {
        let nonce_vec = BASE64.decode(&nonce_b64).context("decoding vault nonce")?;
        let nonce_bytes: [u8; NONCE_LEN] = nonce_vec
            .try_into()
            .map_err(|_| anyhow!("vault nonce must be 12 bytes"))?;
        let mut buf = BASE64
            .decode(&ciphertext_b64)
            .context("decoding vault ciphertext")?;
        let unbound =
            UnboundKey::new(&AES_256_GCM, &vault_key).map_err(|_| anyhow!("invalid vault key"))?;
        let key = LessSafeKey::new(unbound);
        let plaintext = key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::empty(),
                &mut buf,
            )
            .map_err(|_| super::WrongVaultKey)?;
        Ok(plaintext.to_vec())
    }
}

#[cfg(target_family = "wasm")]
mod platform {
    use anyhow::{Context as _, Result, anyhow};
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD as BASE64;
    use js_sys::{Array, Object, Reflect, Uint8Array};
    use wasm_bindgen::{JsCast as _, JsValue};
    use wasm_bindgen_futures::JsFuture;

    use super::{DerivedKeys, KEY_LEN, NONCE_LEN, SALT_LEN, split_master_key};

    fn js_err(err: JsValue) -> anyhow::Error {
        anyhow!("{}", err.as_string().unwrap_or_else(|| format!("{err:?}")))
    }

    fn web_crypto() -> Result<web_sys::Crypto> {
        web_sys::window()
            .context("no browser window")?
            .crypto()
            .map_err(js_err)
    }

    fn subtle() -> Result<web_sys::SubtleCrypto> {
        Ok(web_crypto()?.subtle())
    }

    fn obj_set(obj: &Object, key: &str, value: JsValue) -> Result<()> {
        Reflect::set(obj, &JsValue::from_str(key), &value).map_err(js_err)?;
        Ok(())
    }

    pub(crate) fn random_salt_b64() -> Result<String> {
        let mut salt = [0u8; SALT_LEN];
        web_crypto()?
            .get_random_values_with_u8_array(&mut salt)
            .map_err(js_err)?;
        Ok(BASE64.encode(salt))
    }

    pub(crate) async fn derive_keys(
        password: String,
        client_salt_b64: String,
        iterations: u32,
    ) -> Result<DerivedKeys> {
        let salt = BASE64
            .decode(&client_salt_b64)
            .context("decoding client salt")?;
        let subtle = subtle()?;
        let usages = Array::of1(&JsValue::from_str("deriveBits"));
        let pw_bytes = Uint8Array::from(password.as_bytes());
        let base_key = JsFuture::from(
            subtle
                .import_key_with_str("raw", &pw_bytes, "PBKDF2", false, &usages)
                .map_err(js_err)?,
        )
        .await
        .map_err(js_err)?;

        let params = Object::new();
        obj_set(&params, "name", JsValue::from_str("PBKDF2"))?;
        obj_set(&params, "hash", JsValue::from_str("SHA-256"))?;
        obj_set(&params, "salt", Uint8Array::from(salt.as_slice()).into())?;
        obj_set(&params, "iterations", JsValue::from_f64(iterations as f64))?;

        let bits = JsFuture::from(
            subtle
                .derive_bits_with_object(&params, base_key.unchecked_ref(), (KEY_LEN * 8) as u32)
                .map_err(js_err)?,
        )
        .await
        .map_err(js_err)?;
        let derived = Uint8Array::new(&bits).to_vec();
        let master_key: [u8; KEY_LEN] = derived
            .try_into()
            .map_err(|_| anyhow!("derived key has unexpected length"))?;
        Ok(split_master_key(&master_key))
    }

    async fn import_aes_key(vault_key: &[u8; KEY_LEN], usage: &str) -> Result<JsValue> {
        let subtle = subtle()?;
        let algo = Object::new();
        obj_set(&algo, "name", JsValue::from_str("AES-GCM"))?;
        let usages = Array::of1(&JsValue::from_str(usage));
        let key_bytes = Uint8Array::from(vault_key.as_slice());
        JsFuture::from(
            subtle
                .import_key_with_object("raw", &key_bytes, &algo, false, &usages)
                .map_err(js_err)?,
        )
        .await
        .map_err(js_err)
    }

    pub(crate) async fn encrypt_vault(
        vault_key: [u8; KEY_LEN],
        plaintext: Vec<u8>,
    ) -> Result<(String, String)> {
        let mut nonce_bytes = [0u8; NONCE_LEN];
        web_crypto()?
            .get_random_values_with_u8_array(&mut nonce_bytes)
            .map_err(js_err)?;
        let key = import_aes_key(&vault_key, "encrypt").await?;
        let params = Object::new();
        obj_set(&params, "name", JsValue::from_str("AES-GCM"))?;
        obj_set(
            &params,
            "iv",
            Uint8Array::from(nonce_bytes.as_slice()).into(),
        )?;
        let data = Uint8Array::from(plaintext.as_slice());
        let encrypted = JsFuture::from(
            subtle()?
                .encrypt_with_object_and_buffer_source(&params, key.unchecked_ref(), &data)
                .map_err(js_err)?,
        )
        .await
        .map_err(js_err)?;
        let bytes = Uint8Array::new(&encrypted).to_vec();
        Ok((BASE64.encode(nonce_bytes), BASE64.encode(bytes)))
    }

    pub(crate) async fn decrypt_vault(
        vault_key: [u8; KEY_LEN],
        nonce_b64: String,
        ciphertext_b64: String,
    ) -> Result<Vec<u8>> {
        let nonce_vec = BASE64.decode(&nonce_b64).context("decoding vault nonce")?;
        if nonce_vec.len() != NONCE_LEN {
            return Err(anyhow!("vault nonce must be 12 bytes"));
        }
        let ciphertext = BASE64
            .decode(&ciphertext_b64)
            .context("decoding vault ciphertext")?;
        let key = import_aes_key(&vault_key, "decrypt").await?;
        let params = Object::new();
        obj_set(&params, "name", JsValue::from_str("AES-GCM"))?;
        obj_set(&params, "iv", Uint8Array::from(nonce_vec.as_slice()).into())?;
        let data = Uint8Array::from(ciphertext.as_slice());
        let decrypted = JsFuture::from(
            subtle()?
                .decrypt_with_object_and_buffer_source(&params, key.unchecked_ref(), &data)
                .map_err(js_err)?,
        )
        .await
        .map_err(|_| super::WrongVaultKey)?;
        Ok(Uint8Array::new(&decrypted).to_vec())
    }
}

pub(crate) use platform::{decrypt_vault, derive_keys, encrypt_vault, random_salt_b64};
