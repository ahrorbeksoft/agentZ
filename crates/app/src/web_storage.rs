//! The web app's own storage (design/network-access, "The browser", and decision 13 B): the
//! page's `localStorage` holds what the desktop app keeps in files (`storage.rs`) and the
//! device token each paired machine gave this browser, by the machine's address. agent.1lc.uz
//! keeps nothing; a browser's data stays in it. Signed in without Remember me, the tab keeps
//! all of it in memory instead (`browser_data.rs`, which also decides what Delete local data
//! removes).

use std::cell::RefCell;
use std::collections::BTreeMap;

use anyhow::{Context as _, Result, anyhow};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;
use wasm_bindgen::JsValue;

use crate::browser_data::{BrowserData, StorageArea};

/// Where the tokens are kept, by address.
const TOKENS_KEY: &str = "agentZ:device-tokens";

/// The page's `localStorage` or `sessionStorage`.
#[derive(Clone, Copy)]
enum PageArea {
    Local,
    Session,
}

impl PageArea {
    fn storage(self) -> Result<web_sys::Storage> {
        let window = web_sys::window().context("no window")?;
        let storage = match self {
            Self::Local => window.local_storage(),
            Self::Session => window.session_storage(),
        };
        storage
            .map_err(js_error)?
            .context("this browser keeps no local storage")
    }
}

impl StorageArea for PageArea {
    fn get(&self, key: &str) -> Result<Option<String>> {
        self.storage()?.get_item(key).map_err(js_error)
    }

    fn set(&self, key: &str, value: &str) -> Result<()> {
        self.storage()?.set_item(key, value).map_err(js_error)
    }

    fn remove(&self, key: &str) -> Result<()> {
        self.storage()?.remove_item(key).map_err(js_error)
    }

    fn keys(&self) -> Result<Vec<String>> {
        let storage = self.storage()?;
        let length = storage.length().map_err(js_error)?;
        let mut keys = Vec::new();
        for index in 0..length {
            if let Some(key) = storage.key(index).map_err(js_error)? {
                keys.push(key);
            }
        }
        Ok(keys)
    }
}

thread_local! {
    static DATA: RefCell<BrowserData<PageArea>> =
        RefCell::new(BrowserData::new(PageArea::Local, PageArea::Session));
}

/// What a browser's call failed with, for every module of the web app.
pub(crate) fn js_error(error: JsValue) -> anyhow::Error {
    anyhow!(
        "{}",
        error.as_string().unwrap_or_else(|| format!("{error:?}"))
    )
}

pub fn get(key: &str) -> Result<Option<String>> {
    DATA.with_borrow(|data| data.get(key))
}

pub fn set(key: &str, value: &str) -> Result<()> {
    DATA.with_borrow_mut(|data| data.set(key, value))
}

pub fn remove(key: &str) -> Result<()> {
    DATA.with_borrow_mut(|data| data.remove(key))
}

/// The keys kept.
pub fn keys() -> Result<Vec<String>> {
    DATA.with_borrow(|data| data.keys())
}

/// Signing in without Remember me: nothing written from now on outlives the tab.
pub fn keep_in_memory() -> Result<()> {
    DATA.with_borrow_mut(|data| data.keep_in_memory())
}

/// Whether what's written now outlives the tab.
pub fn is_remembered() -> bool {
    DATA.with_borrow(|data| data.is_remembered())
}

/// Delete local data: every agentZ key in `localStorage` and `sessionStorage` and the
/// machines' copies in IndexedDB (`server_client/local_copy.rs`), then a reload to a clean
/// start. `announce` has the app's other tabs do the same. Cache Storage stays on purpose: it
/// holds only the app's code (the service worker's content-hashed assets, the unpacked module)
/// and dictation's downloaded models, nothing of the user's, and the app is downloaded once.
/// Threads and drafts live on the machines, and the messages that didn't reach them yet
/// (`thread_entity/unsent.rs`) are among agentZ's keys, so nothing else in the browser holds the
/// account's data.
pub fn delete_local_data_and_reload(announce: bool) {
    DATA.with_borrow_mut(|data| data.delete_all(announce))
        .context("deleting agentZ's browser storage")
        .log_err();
    // Nothing is written from here on (`is_remembered` is false), so the copies stay gone.
    wasm_bindgen_futures::spawn_local(async {
        crate::server_client::local_copy::indexed_db::delete_all()
            .await
            .log_err();
        if let Some(window) = web_sys::window() {
            // To the app's start, not the thread or page it showed, which needs what's gone.
            window.location().replace("/").map_err(js_error).log_err();
        }
    });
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

/// Drops every token, as the account whose machines they're for signs out.
pub fn forget_all_tokens() -> Result<()> {
    save_tokens(&BTreeMap::new())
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
