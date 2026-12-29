//! A stand-in for the account's server in the tests of connected apps' screens: it lists and
//! removes apps for a signed-in device, and knows nothing else.

use std::sync::{Arc, Mutex};

use gpui::{App, Entity};
use http_client::{AsyncBody, FakeHttpClient, Method, StatusCode};
use serde_json::{Value, json};

use super::{AccountApi, UserAccountStore, init_with_client};

pub(crate) const ADDRESS: &str = "https://agent.example/mcp";

#[derive(Default)]
pub(crate) struct AppsServer {
    /// Whether it lets any apps in.
    pub(crate) offers: bool,
    pub(crate) machines: usize,
    pub(crate) apps: Vec<Value>,
    pub(crate) list_fails: bool,
    /// Answers a removal with this in place of removing the app.
    pub(crate) fails_with: Option<&'static str>,
}

pub(crate) fn app(id: &str, name: &str, goes_to: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "goes_to": goes_to,
        "access": "Full access",
        "allowed_on": "Safari on macOS",
        "created_at": 1,
        "last_used_at": 2,
        "last_machine": "devbox1",
    })
}

/// An account store on that server, which tests change as they go.
pub(crate) fn start(
    server: AppsServer,
    cx: &mut App,
) -> (Arc<Mutex<AppsServer>>, Entity<UserAccountStore>) {
    let server = Arc::new(Mutex::new(server));
    let http = FakeHttpClient::create({
        let server = server.clone();
        move |request| {
            let server = server.clone();
            async move {
                let path = request.uri().path().to_string();
                let is_signed_in = request
                    .headers()
                    .get("Authorization")
                    .is_some_and(|bearer| bearer == "Bearer session-of-alex");
                let mut server = server.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
                let (status, answer) = if !is_signed_in {
                    (StatusCode::UNAUTHORIZED, json!({ "error": "Sign in." }))
                } else if path == "/api/auth/sessions" {
                    (StatusCode::OK, json!({ "sessions": [] }))
                } else if !server.offers {
                    (StatusCode::NOT_FOUND, json!({ "error": "Not found" }))
                } else if let Some(id) = path.strip_prefix("/api/apps/")
                    && request.method() == Method::DELETE
                {
                    match server.fails_with {
                        Some(error) => {
                            (StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": error }))
                        }
                        None => {
                            server.apps.retain(|app| app["id"] != id);
                            (StatusCode::OK, json!({ "ok": true }))
                        }
                    }
                } else if server.list_fails {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "error": "Try again." }),
                    )
                } else if path == "/api/apps" {
                    (
                        StatusCode::OK,
                        json!({
                            "address": ADDRESS,
                            "machines": server.machines,
                            "apps": server.apps,
                        }),
                    )
                } else {
                    (StatusCode::NOT_FOUND, json!({ "error": "Not found" }))
                };
                Ok(http_client::Response::builder()
                    .status(status)
                    .body(AsyncBody::from(serde_json::to_vec(&answer)?))?)
            }
        }
    });
    init_with_client(AccountApi::with_base_url(http, "https://agent.example"), cx);
    let store = UserAccountStore::try_global(cx).expect("the account store");
    (server, store)
}
