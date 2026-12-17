//! Web app self-update check: compares the build hash running in the page
//! (`window.__AGENTZ_BUILD_HASH__`, injected by `tooling/build-web.sh`) against the deployed
//! `/version.json` served with `no-cache, no-store`. An outdated web app must hard-reload
//! before it can update servers, agents, or apps, so an older page never pushes machines to a
//! version it doesn't know.

use serde::Deserialize;

/// Payload written to `/version.json` by `tooling/build-web.sh`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct WebVersion {
    pub(crate) build: String,
    #[serde(default)]
    pub(crate) version: Option<String>,
}

/// Whether the running web build must reload to pick up `deployed`.
#[cfg(any(target_family = "wasm", test))]
pub(crate) fn needs_reload(
    running_build: &str,
    running_version: &str,
    deployed: &WebVersion,
) -> bool {
    if running_build.is_empty() || deployed.build.is_empty() {
        return false;
    }
    if deployed.build != running_build {
        return true;
    }
    deployed
        .version
        .as_deref()
        .is_some_and(|version| releases::is_newer(version, running_version))
}

#[cfg(target_family = "wasm")]
mod browser {
    use super::{WebVersion, needs_reload};
    use crate::server_client::VERSION;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::JsFuture;

    #[wasm_bindgen(inline_js = r#"
export function agentzRunningBuild() {
  const hash = globalThis.__AGENTZ_BUILD_HASH__;
  return typeof hash === "string" && hash !== "__BUILD_HASH__" ? hash : "";
}

export async function agentzFetchDeployedVersion() {
  const response = await fetch(`/version.json?t=${Date.now()}`, { cache: "no-store" });
  if (!response.ok) return "";
  return await response.text();
}

export async function agentzHardReload() {
  try {
    if ("serviceWorker" in navigator) {
      const reg = await navigator.serviceWorker.getRegistration();
      if (reg) {
        await reg.update().catch(() => {});
        if (reg.waiting) {
          reg.waiting.postMessage({ type: "SKIP_WAITING" });
        }
      }
    }
  } catch {}
  try {
    if ("caches" in globalThis) {
      const keys = await caches.keys();
      await Promise.all(
        keys
          .filter((key) => key.startsWith("agentz-assets-") || key.startsWith("agentz-wasm-"))
          .map((key) => caches.delete(key)),
      );
    }
  } catch {}
  globalThis.location.reload();
}

export function agentzOnFocusOrVisible(callback) {
  const onFocus = () => callback();
  const onVisibility = () => {
    if (document.visibilityState === "visible") callback();
  };
  globalThis.addEventListener("focus", onFocus);
  document.addEventListener("visibilitychange", onVisibility);
}
"#)]
    extern "C" {
        #[wasm_bindgen(js_name = agentzRunningBuild)]
        fn running_build() -> String;

        #[wasm_bindgen(js_name = agentzFetchDeployedVersion)]
        fn fetch_deployed_version() -> js_sys::Promise;

        #[wasm_bindgen(js_name = agentzHardReload)]
        fn hard_reload_promise() -> js_sys::Promise;

        #[wasm_bindgen(js_name = agentzOnFocusOrVisible)]
        fn on_focus_or_visible(callback: &Closure<dyn FnMut()>);
    }

    pub(crate) async fn check_deployed() -> Option<WebVersion> {
        let running = running_build();
        if running.is_empty() {
            return None;
        }
        let text = JsFuture::from(fetch_deployed_version())
            .await
            .ok()?
            .as_string()?;
        if text.trim().is_empty() {
            return None;
        }
        let deployed: WebVersion = serde_json::from_str(&text).ok()?;
        needs_reload(&running, VERSION, &deployed).then_some(deployed)
    }

    pub(crate) fn hard_reload() {
        wasm_bindgen_futures::spawn_local(async {
            JsFuture::from(hard_reload_promise()).await.ok();
        });
    }

    pub(crate) fn watch_visibility(on_visible: impl FnMut() + 'static) -> Closure<dyn FnMut()> {
        let closure = Closure::new(on_visible);
        on_focus_or_visible(&closure);
        closure
    }
}

#[cfg(target_family = "wasm")]
pub(crate) use browser::{check_deployed, hard_reload, watch_visibility};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reload_decision_compares_build_hash_then_version() {
        let same = WebVersion {
            build: "abc123".into(),
            version: Some("0.7.1".into()),
        };
        assert!(!needs_reload("abc123", "0.7.1", &same));

        let newer_build = WebVersion {
            build: "def456".into(),
            version: Some("0.7.1".into()),
        };
        assert!(needs_reload("abc123", "0.7.1", &newer_build));

        let newer_version = WebVersion {
            build: "abc123".into(),
            version: Some("0.7.2".into()),
        };
        assert!(needs_reload("abc123", "0.7.1", &newer_version));

        let older_version = WebVersion {
            build: "abc123".into(),
            version: Some("0.7.0".into()),
        };
        assert!(!needs_reload("abc123", "0.7.1", &older_version));

        assert!(!needs_reload("", "0.7.1", &newer_build));
        assert!(!needs_reload(
            "abc123",
            "0.7.1",
            &WebVersion {
                build: String::new(),
                version: None,
            }
        ));
    }
}
