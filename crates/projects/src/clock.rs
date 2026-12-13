//! The wall clock. std's `SystemTime::now` panics in a browser (the web app, which builds
//! this crate for wasm too), where the time comes from JavaScript's; times stay std's
//! `SystemTime` everywhere.

use std::time::{Duration, SystemTime};

#[cfg(not(target_family = "wasm"))]
pub fn now() -> SystemTime {
    SystemTime::now()
}

#[cfg(target_family = "wasm")]
pub fn now() -> SystemTime {
    let since_epoch = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .unwrap_or_default();
    std::time::UNIX_EPOCH + since_epoch
}

/// How long ago `time` was, or nothing if it's ahead of this clock (`SystemTime::elapsed`).
pub fn elapsed(time: SystemTime) -> Duration {
    now().duration_since(time).unwrap_or_default()
}
