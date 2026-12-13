//! `file://` links name paths on the machine a thread runs on, which is never the browser's,
//! so the web app decodes them itself: `url` turns them into paths only where there are files.

use std::path::PathBuf;

#[cfg(not(target_family = "wasm"))]
use util::paths::UrlExt as _;

/// The path a `file://` URL names, as `Url::to_file_path` gives it.
pub fn to_path(url: &url::Url) -> Option<PathBuf> {
    #[cfg(not(target_family = "wasm"))]
    return url.to_file_path_with_unix_fallback().ok();
    #[cfg(target_family = "wasm")]
    {
        if url.scheme() != "file" || url.host_str().is_some_and(|host| host != "localhost") {
            return None;
        }
        let path = percent_encoding::percent_decode_str(url.path())
            .decode_utf8()
            .ok()?;
        Some(PathBuf::from(path.into_owned()))
    }
}
