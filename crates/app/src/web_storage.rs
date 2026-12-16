//! The web app's own storage (design/network-access, "The browser", and decision 13 B): the
//! page's `localStorage` holds what the desktop app keeps in files (`storage.rs`) and the
//! device token each paired machine gave this browser, by the machine's address. agent.1lc.uz
//! keeps nothing; a browser's data stays in it.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, anyhow};
use serde::{Deserialize, Serialize};
use wasm_bindgen::JsValue;

/// Where the tokens are kept, by address.
const TOKENS_KEY: &str = "agentZ:device-tokens";

fn local_storage() -> Result<web_sys::Storage> {
    web_sys::window()
        .context("no window")?
        .local_storage()
        .map_err(js_error)?
        .context("this browser keeps no local storage")
}

fn js_error(error: JsValue) -> anyhow::Error {
    anyhow!(
        "{}",
        error.as_string().unwrap_or_else(|| format!("{error:?}"))
    )
}

pub fn get(key: &str) -> Result<Option<String>> {
    local_storage()?.get_item(key).map_err(js_error)
}

pub fn set(key: &str, value: &str) -> Result<()> {
    local_storage()?.set_item(key, value).map_err(js_error)
}

pub fn remove(key: &str) -> Result<()> {
    local_storage()?.remove_item(key).map_err(js_error)
}

/// What a paired machine let this browser in with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceToken {
    pub device: String,
    pub token: String,
    /// When the machine issued it, in seconds since the epoch (0 before this was kept), so
    /// account sync keeps the newest token for a machine.
    #[serde(default)]
    pub issued_at: i64,
}

fn tokens() -> Result<BTreeMap<String, DeviceToken>> {
    match get(TOKENS_KEY)? {
        Some(text) => serde_json::from_str(&text).context("reading the device tokens"),
        None => Ok(BTreeMap::new()),
    }
}

fn save_tokens(tokens: &BTreeMap<String, DeviceToken>) -> Result<()> {
    set(TOKENS_KEY, &serde_json::to_string(tokens)?)
}

/// All tokens kept by this browser, keyed by machine address.
pub fn all_tokens() -> Result<BTreeMap<String, DeviceToken>> {
    tokens()
}

/// Replaces all kept tokens (used by cloud vault sync).
pub fn replace_tokens(next: &BTreeMap<String, DeviceToken>) -> Result<()> {
    save_tokens(next)
}

/// The token the machine at `address` gave this browser.
pub fn token_for(address: &str) -> Option<DeviceToken> {
    match tokens() {
        Ok(mut tokens) => tokens.remove(address),
        Err(error) => {
            log::error!("{error:#}");
            None
        }
    }
}

pub fn keep_token(address: &str, token: DeviceToken) -> Result<()> {
    let mut tokens = tokens()?;
    tokens.insert(address.to_string(), token);
    save_tokens(&tokens)
}

/// Drops the token for a machine removed from this browser.
pub fn forget_token(address: &str) -> Result<()> {
    let mut tokens = tokens()?;
    if tokens.remove(address).is_some() {
        save_tokens(&tokens)?;
    }
    Ok(())
}

/// What this browser is called in a machine's devices, "Chrome on macOS", from its user
/// agent.
pub fn browser_name() -> String {
    let agent = web_sys::window()
        .and_then(|window| window.navigator().user_agent().ok())
        .unwrap_or_default();
    crate::pairing::browser_name(&agent)
}
