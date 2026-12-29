//! The account's Worker for the tests: one account, whose vault is a real row with a revision,
//! a write on top of any other revision refused with the latest (`site/web/worker/index.ts`).
//! Several apps can sign in to it at once, each its own device.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures::AsyncReadExt as _;
use gpui::{Entity, TestAppContext};
use http_client::{AsyncBody, FakeHttpClient, HttpClient, Response, StatusCode};
use serde_json::{Value, json};

use super::store::UserAccountStore;
use super::{AccountApi, init_with_client};

/// What the Worker keeps, and what it heard.
#[derive(Default)]
pub(crate) struct Account {
    salt: String,
    kdf_iterations: u32,
    auth_key: String,
    sign_ins: usize,
    pub(crate) revision: u64,
    pub(crate) nonce: Option<String>,
    pub(crate) ciphertext: Option<String>,
    /// Each sign-in's and sign-up's `remember`, in order.
    pub(crate) remember: Vec<Option<bool>>,
    pub(crate) logouts: usize,
    /// How often the vault was asked for, and how often it was sent whole.
    pub(crate) vault_reads: usize,
    pub(crate) vault_downloads: usize,
    /// How often it was written.
    pub(crate) vault_writes: usize,
    /// The network is down.
    pub(crate) unreachable: bool,
    /// Every session is refused.
    pub(crate) sessions_ended: bool,
    /// The vault is answered with this instead.
    pub(crate) vault_fails: Option<(StatusCode, String)>,
    /// Holds the answer to a new password, which it has taken, until the sender is dropped.
    pub(crate) holds_password: Option<futures::channel::oneshot::Receiver<()>>,
    /// Holds the next write of the vault on its way here, until the sender is dropped.
    pub(crate) holds_write: Option<futures::channel::oneshot::Receiver<()>>,
}

#[derive(Clone, Default)]
pub(crate) struct FakeAccount(Arc<Mutex<Account>>);

impl FakeAccount {
    pub(crate) fn lock(&self) -> MutexGuard<'_, Account> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn http(&self) -> Arc<dyn HttpClient> {
        let account = self.clone();
        FakeHttpClient::create(move |request| {
            let account = account.clone();
            async move {
                if account.lock().unreachable {
                    anyhow::bail!("dns error: https://agent.1lc.uz didn't resolve");
                }
                let method = request.method().as_str().to_string();
                let path = request.uri().path().to_string();
                let query = request.uri().query().unwrap_or_default().to_string();
                let mut body = Vec::new();
                request.into_body().read_to_end(&mut body).await?;
                let body: Value = serde_json::from_slice(&body).unwrap_or_default();
                let held = (method == "PUT")
                    .then(|| account.lock().holds_write.take())
                    .flatten();
                if let Some(held) = held {
                    held.await.ok();
                }
                let (status, answer) = account.lock().answer(&method, &path, &query, &body);
                let held = (path == "/api/auth/password" && status == StatusCode::OK)
                    .then(|| account.lock().holds_password.take())
                    .flatten();
                if let Some(held) = held {
                    held.await.ok();
                }
                Ok(Response::builder()
                    .status(status)
                    .body(AsyncBody::from(match answer {
                        Value::String(page) => page.into_bytes(),
                        answer => serde_json::to_vec(&answer)?,
                    }))?)
            }
        })
    }

    /// An app that uses this account, not signed in yet.
    pub(crate) fn device(&self, cx: &mut TestAppContext) -> Entity<UserAccountStore> {
        cx.update(|cx| {
            crate::init_for_test(cx);
            crate::user_account_modal::init(cx);
            crate::confirm_dialog::init(cx);
        });
        self.connect(cx)
    }

    /// The account's store for an app that's set up already, as each start of it makes one.
    pub(crate) fn connect(&self, cx: &mut TestAppContext) -> Entity<UserAccountStore> {
        cx.update(|cx| {
            init_with_client(
                AccountApi::with_base_url(self.http(), "https://agent.1lc.uz"),
                cx,
            );
            UserAccountStore::try_global(cx).expect("the account store")
        })
    }
}

impl Account {
    fn answer(
        &mut self,
        method: &str,
        path: &str,
        query: &str,
        body: &Value,
    ) -> (StatusCode, Value) {
        let text = |name: &str| body[name].as_str().unwrap_or_default().to_string();
        let ended = (
            StatusCode::UNAUTHORIZED,
            json!({ "error": "Session expired or signed out." }),
        );
        match (method, path) {
            ("POST", "/api/auth/register") => {
                self.salt = text("client_salt");
                self.kdf_iterations = body["kdf_iterations"].as_u64().unwrap_or_default() as u32;
                self.auth_key = text("auth_key");
                (StatusCode::CREATED, self.signed_in(body))
            }
            ("POST", "/api/auth/prelogin") => (
                StatusCode::OK,
                json!({
                    "client_salt": self.salt,
                    "kdf_iterations": self.kdf_iterations,
                }),
            ),
            ("POST", "/api/auth/login") if text("auth_key") != self.auth_key => (
                StatusCode::UNAUTHORIZED,
                json!({ "error": "Invalid username or password." }),
            ),
            ("POST", "/api/auth/login") => (StatusCode::OK, self.signed_in(body)),
            ("POST", "/api/auth/logout") => {
                self.logouts += 1;
                (StatusCode::OK, json!({ "ok": true }))
            }
            _ if self.sessions_ended => ended,
            ("GET", "/api/auth/sessions") => (
                StatusCode::OK,
                json!({
                    "sessions": [{
                        "id": "s1",
                        "device_name": "Test Mac",
                        "device_kind": "desktop",
                        "created_at": 100,
                        "last_seen_at": 100,
                        "current": true,
                    }]
                }),
            ),
            ("POST", "/api/auth/password") => {
                if text("current_auth_key") != self.auth_key {
                    return (
                        StatusCode::UNAUTHORIZED,
                        json!({ "error": "Current password is incorrect." }),
                    );
                }
                let vault = &body["vault"];
                if vault["expected_revision"].as_u64() != Some(self.revision) {
                    return (StatusCode::CONFLICT, self.vault());
                }
                self.salt = text("new_client_salt");
                self.kdf_iterations =
                    body["new_kdf_iterations"].as_u64().unwrap_or_default() as u32;
                self.auth_key = text("new_auth_key");
                self.revision += 1;
                self.nonce = vault["nonce"].as_str().map(Into::into);
                self.ciphertext = vault["ciphertext"].as_str().map(Into::into);
                (StatusCode::OK, json!({ "vault_revision": self.revision }))
            }
            (_, "/api/sync/vault") if self.vault_fails.is_some() => {
                let (status, page) = self.vault_fails.clone().expect("what it answers");
                (status, Value::String(page))
            }
            ("GET", "/api/sync/vault") => {
                self.vault_reads += 1;
                if query == format!("known={}", self.revision) {
                    return (
                        StatusCode::OK,
                        json!({
                            "revision": self.revision,
                            "nonce": null,
                            "ciphertext": null,
                            "updated_at": self.updated_at(),
                        }),
                    );
                }
                self.vault_downloads += 1;
                (StatusCode::OK, self.vault())
            }
            ("PUT", "/api/sync/vault") => {
                if body["expected_revision"].as_u64() != Some(self.revision) {
                    return (StatusCode::CONFLICT, self.vault());
                }
                self.vault_writes += 1;
                self.revision += 1;
                self.nonce = Some(text("nonce"));
                self.ciphertext = Some(text("ciphertext"));
                (
                    StatusCode::OK,
                    json!({ "revision": self.revision, "updated_at": self.updated_at() }),
                )
            }
            _ => (StatusCode::NOT_FOUND, json!({ "error": "not found" })),
        }
    }

    fn signed_in(&mut self, body: &Value) -> Value {
        self.remember.push(body["remember"].as_bool());
        self.sign_ins += 1;
        json!({
            "user": { "id": "u1", "username": "alice" },
            "session_id": format!("s{}", self.sign_ins),
            "session_token": format!("token-{}", self.sign_ins),
            "vault_revision": self.revision,
        })
    }

    fn vault(&self) -> Value {
        json!({
            "revision": self.revision,
            "nonce": self.nonce,
            "ciphertext": self.ciphertext,
            "updated_at": (self.revision > 0).then(|| self.updated_at()),
        })
    }

    fn updated_at(&self) -> u64 {
        1000 + self.revision
    }
}
