//! The web app's machine copies in IndexedDB, one JSON value a machine: `localStorage` holds
//! a few megabytes in all and blocks the page as it writes. A database is opened for each
//! read or write and closed after, so Delete local data never waits on one left open.

use anyhow::{Context as _, Result, anyhow};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{IdbDatabase, IdbRequest, IdbTransactionMode};

const DATABASE: &str = "agentZ-machine-copies";
const STORE: &str = "machines";

fn js_error(error: JsValue) -> anyhow::Error {
    anyhow!(
        "{}",
        error.as_string().unwrap_or_else(|| format!("{error:?}"))
    )
}

fn factory() -> Result<web_sys::IdbFactory> {
    web_sys::window()
        .context("no window")?
        .indexed_db()
        .map_err(js_error)?
        .context("this browser has no IndexedDB")
}

/// Waits for a request's success or failure.
async fn finished(request: &IdbRequest) -> Result<JsValue> {
    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        request.set_onsuccess(Some(&resolve));
        request.set_onerror(Some(&reject));
    });
    JsFuture::from(promise).await.map_err(js_error)?;
    request.result().map_err(js_error)
}

async fn open() -> Result<IdbDatabase> {
    let request = factory()?.open_with_u32(DATABASE, 1).map_err(js_error)?;
    // The store is made the first time the database is opened.
    let upgrading = request.clone();
    let on_upgrade = Closure::<dyn FnMut(JsValue)>::new(move |_: JsValue| {
        let made = upgrading
            .result()
            .and_then(|database| database.dyn_into::<IdbDatabase>().map_err(JsValue::from))
            .and_then(|database| database.create_object_store(STORE).map(drop));
        if let Err(error) = made {
            log::error!("making the machine copies' store: {:#}", js_error(error));
        }
    });
    request.set_onupgradeneeded(Some(on_upgrade.as_ref().unchecked_ref()));
    let database = finished(&request).await;
    request.set_onupgradeneeded(None);
    drop(on_upgrade);
    database?
        .dyn_into::<IdbDatabase>()
        .map_err(|_| anyhow!("opening the machine copies' database"))
}

/// The copy kept for `key`, if any.
pub(crate) async fn read(key: &str) -> Result<Option<String>> {
    let database = open().await?;
    let value = async {
        let request = database
            .transaction_with_str(STORE)
            .and_then(|transaction| transaction.object_store(STORE))
            .and_then(|store| store.get(&JsValue::from_str(key)))
            .map_err(js_error)?;
        finished(&request).await
    }
    .await;
    database.close();
    Ok(value?.as_string())
}

/// Keeps `value` for `key`, in place of what was there.
pub(crate) async fn write(key: &str, value: String) -> Result<()> {
    let database = open().await?;
    let written = async {
        let request = database
            .transaction_with_str_and_mode(STORE, IdbTransactionMode::Readwrite)
            .and_then(|transaction| transaction.object_store(STORE))
            .and_then(|store| {
                store.put_with_key(&JsValue::from_str(&value), &JsValue::from_str(key))
            })
            .map_err(js_error)?;
        finished(&request).await.map(drop)
    }
    .await;
    database.close();
    written.context("writing a machine's copy")
}

/// Deletes the copies of any machine but `kept`'s.
pub(crate) async fn keep_only(kept: &[String]) -> Result<()> {
    let database = open().await?;
    let removed = async {
        let store = |mode| {
            database
                .transaction_with_str_and_mode(STORE, mode)
                .and_then(|transaction| transaction.object_store(STORE))
                .map_err(js_error)
        };
        let keys = store(IdbTransactionMode::Readonly)?
            .get_all_keys()
            .map_err(js_error)?;
        let keys = js_sys::Array::from(&finished(&keys).await?);
        // Its own transaction, asked for everything at once: one is over once nothing is asked
        // of it, as while waiting for the keys.
        let store = store(IdbTransactionMode::Readwrite)?;
        let mut last = None;
        for key in keys.iter() {
            let is_kept = key
                .as_string()
                .is_some_and(|key| kept.iter().any(|kept| *kept == key));
            if !is_kept {
                last = Some(store.delete(&key).map_err(js_error)?);
            }
        }
        match last {
            Some(last) => finished(&last).await.map(drop),
            None => Ok(()),
        }
    }
    .await;
    database.close();
    removed.context("deleting the removed machines' copies")
}

/// Deletes every machine's copy (Delete local data). Done when it's gone, or when the
/// browser says it can't be yet (another tab holds it open for a moment).
pub(crate) async fn delete_all() -> Result<()> {
    let request = factory()?.delete_database(DATABASE).map_err(js_error)?;
    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        request.set_onsuccess(Some(&resolve));
        request.set_onblocked(Some(&resolve));
        request.set_onerror(Some(&reject));
    });
    JsFuture::from(promise)
        .await
        .map(drop)
        .map_err(js_error)
        .context("deleting the machine copies")
}
