mod browser;

use std::collections::BTreeMap;

use agentz_client::routes::RouteKind;

use crate::app_settings::{AppSettings, MachineProfile, ThemeMode};

use super::crypto::{
    DEFAULT_KDF_ITERATIONS, decrypt_vault, derive_keys, encrypt_vault, random_salt_b64,
};
use super::vault::{
    NOT_READ_WHOLE, SyncCategories, SyncedDesktopToken, SyncedMachines, SyncedPreferences,
    VaultPayload, apply_vault_to_settings, capture_local_vault, machine_sync_key, merge_vaults,
    needs_first_sync_choice, newest_tokens,
};

#[test]
fn crypto_derivation_and_vault_roundtrip() {
    smol::block_on(async {
        let salt = random_salt_b64().unwrap();
        let keys = derive_keys("correct horse battery staple".into(), salt.clone(), 1_000)
            .await
            .unwrap();
        let keys_again = derive_keys("correct horse battery staple".into(), salt.clone(), 1_000)
            .await
            .unwrap();
        assert_eq!(keys, keys_again);

        let wrong_keys = derive_keys("wrong password".into(), salt, 1_000)
            .await
            .unwrap();
        assert_ne!(keys.auth_key_b64, wrong_keys.auth_key_b64);
        assert_ne!(keys.vault_key, wrong_keys.vault_key);

        let plaintext = br#"{"version":1,"machines":{"profiles":[]}}"#.to_vec();
        let (nonce, ciphertext) = encrypt_vault(keys.vault_key, plaintext.clone())
            .await
            .unwrap();
        let decrypted = decrypt_vault(keys.vault_key, nonce.clone(), ciphertext.clone())
            .await
            .unwrap();
        assert_eq!(decrypted, plaintext);

        // Wrong vault key must fail authentication tag check.
        assert!(
            decrypt_vault(wrong_keys.vault_key, nonce, ciphertext)
                .await
                .is_err()
        );
        assert_eq!(DEFAULT_KDF_ITERATIONS, 200_000);
    });
}

#[test]
fn merge_vaults_unions_machines_respects_tombstones_and_picks_newest_preferences() {
    let devbox = MachineProfile {
        id: 1,
        label: "devbox1".into(),
        target: "ahrorbek@devbox1".into(),
        machine_id: Some("mid-devbox".into()),
        addresses: vec!["devbox1.tail123.ts.net:7400".into()],
        enabled: true,
        ..MachineProfile::default()
    };
    let proton = MachineProfile {
        id: 2,
        label: "proton".into(),
        target: "root@proton".into(),
        machine_id: Some("mid-proton".into()),
        addresses: vec!["proton.tail123.ts.net:7400".into()],
        enabled: true,
        ..MachineProfile::default()
    };
    let removed_old = MachineProfile {
        id: 3,
        label: "old-box".into(),
        target: "me@old-box".into(),
        machine_id: Some("mid-old".into()),
        addresses: vec![],
        enabled: true,
        ..MachineProfile::default()
    };

    let mut local_tokens = BTreeMap::new();
    local_tokens.insert(
        "mid-devbox".into(),
        SyncedDesktopToken {
            device: "mac".into(),
            token: "tok-devbox".into(),
            fingerprint: "fp-devbox".into(),
            issued_at: 0,
        },
    );
    let mut local_removed = BTreeMap::new();
    local_removed.insert(machine_sync_key(&removed_old), 200);

    let local = VaultPayload {
        version: 1,
        machines: Some(SyncedMachines {
            updated_at: 180,
            profiles: vec![devbox],
            removed: local_removed,
            desktop_tokens: local_tokens,
        }),
        preferences: Some(SyncedPreferences {
            updated_at: 120,
            theme_mode: ThemeMode::Light,
            ..SyncedPreferences::default()
        }),
        shared_setup: None,
        agent_defaults: None,
    };

    let mut remote_tokens = BTreeMap::new();
    remote_tokens.insert(
        "mid-proton".into(),
        SyncedDesktopToken {
            device: "linux".into(),
            token: "tok-proton".into(),
            fingerprint: "fp-proton".into(),
            issued_at: 0,
        },
    );
    let remote = VaultPayload {
        version: 1,
        machines: Some(SyncedMachines {
            updated_at: 150,
            profiles: vec![proton, removed_old],
            removed: BTreeMap::new(),
            desktop_tokens: remote_tokens,
        }),
        preferences: Some(SyncedPreferences {
            updated_at: 190,
            theme_mode: ThemeMode::Dark,
            ..SyncedPreferences::default()
        }),
        shared_setup: None,
        agent_defaults: None,
    };

    let merged = merge_vaults(&local, &remote, None);
    let machines = merged.machines.as_ref().unwrap();
    let labels: Vec<&str> = machines.profiles.iter().map(|m| m.label.as_str()).collect();
    assert!(labels.contains(&"devbox1"));
    assert!(labels.contains(&"proton"));
    assert!(!labels.contains(&"old-box"));
    assert!(machines.desktop_tokens.contains_key("mid-devbox"));
    assert!(machines.desktop_tokens.contains_key("mid-proton"));

    // Remote preferences had newer updated_at (190 > 120).
    assert_eq!(
        merged.preferences.as_ref().unwrap().theme_mode,
        ThemeMode::Dark
    );

    // Category switches control what gets applied.
    let mut settings = AppSettings::default();
    let only_machines = SyncCategories {
        machines: true,
        preferences: false,
        shared_setup: false,
        agent_defaults: false,
    };
    apply_vault_to_settings(&merged, &mut settings, &only_machines, None);
    assert_eq!(settings.machines.len(), 2);
    assert_eq!(settings.theme_mode, AppSettings::default().theme_mode);

    // Desktop excludes its own local machine_id when applying a vault, yet preserves that
    // profile in the cloud vault so browsers and other machines keep it.
    let mut mac_settings = AppSettings::default();
    apply_vault_to_settings(
        &merged,
        &mut mac_settings,
        &only_machines,
        Some("mid-devbox"),
    );
    assert_eq!(mac_settings.machines.len(), 1);
    assert_eq!(mac_settings.machines[0].label, "proton");

    let mut bogus_removed = BTreeMap::new();
    bogus_removed.insert("id:mid-devbox".to_string(), 999);
    let captured = capture_local_vault(
        &mac_settings,
        &only_machines,
        None,
        &bogus_removed,
        Some(&merged),
        Some("mid-devbox"),
        300,
    );
    let captured_machines = captured.machines.as_ref().unwrap();
    let captured_labels: Vec<&str> = captured_machines
        .profiles
        .iter()
        .map(|m| m.label.as_str())
        .collect();
    assert!(captured_labels.contains(&"devbox1"));
    assert!(captured_labels.contains(&"proton"));
    assert!(!captured_machines.removed.contains_key("id:mid-devbox"));
}

/// Settings that couldn't be read whole have defaults where they weren't: the account keeps
/// its own preferences and routes over them, and still gets a machine only they have.
#[test]
fn settings_not_read_whole_never_replace_the_accounts() {
    let machine = |label: &str, route_order| MachineProfile {
        id: 1,
        label: label.into(),
        target: label.into(),
        machine_id: Some(format!("mid-{label}")),
        enabled: true,
        route_order,
        ..MachineProfile::default()
    };
    let routes = Some(vec![RouteKind::Relay, RouteKind::Ssh]);
    let vault = |settings: &AppSettings, now| {
        let categories = SyncCategories::default();
        capture_local_vault(
            settings,
            &categories,
            None,
            &BTreeMap::new(),
            None,
            None,
            now,
        )
    };
    let remote = vault(
        &AppSettings {
            theme_mode: ThemeMode::Dark,
            machines: vec![machine("devbox1", routes.clone())],
            ..AppSettings::default()
        },
        100,
    );
    let mut unread = AppSettings {
        theme_mode: ThemeMode::Light,
        machines: vec![machine("devbox1", None), machine("proton", None)],
        ..AppSettings::default()
    };
    unread.machines[1].id = 2;

    let merged = merge_vaults(&vault(&unread, NOT_READ_WHOLE), &remote, None);
    let route_orders: BTreeMap<String, _> = merged
        .machines
        .expect("the machines")
        .profiles
        .into_iter()
        .map(|profile| (profile.label, profile.route_order))
        .collect();
    assert_eq!(
        route_orders,
        BTreeMap::from([("devbox1".into(), routes), ("proton".into(), None)])
    );
    assert_eq!(merged.preferences, remote.preferences);
    assert_eq!(merged.shared_setup, remote.shared_setup);
}

/// A machine that gives a device a new token revokes the old: a device still holding the old
/// one mustn't put it back over the vault's, and the vault's new one replaces it, while a token
/// a device got after the vault's goes up.
#[test]
fn the_newest_token_for_a_machine_wins() {
    let desktop = |token: &str, issued_at| SyncedDesktopToken {
        device: format!("device-{token}"),
        token: token.into(),
        fingerprint: "fingerprint".into(),
        issued_at,
    };
    let machine = "machine-devbox";
    let vault = BTreeMap::from([(machine.to_string(), desktop("new", 200))]);
    let stale_device = BTreeMap::from([
        (machine.to_string(), desktop("old", 0)),
        ("machine-laptop".to_string(), desktop("paired-here", 50)),
    ]);
    let pushed = newest_tokens(vault.clone(), stale_device.clone(), |token| token.issued_at);
    assert_eq!(pushed[machine].token, "new");
    assert_eq!(pushed["machine-laptop"].token, "paired-here");

    // Pulled, the vault's newer token replaces the device's.
    let pulled = newest_tokens(stale_device, vault, |token| token.issued_at);
    assert_eq!(pulled[machine].token, "new");

    // A device that got a newer token since the vault's last push keeps it and sends it up.
    let fresh = BTreeMap::from([(machine.to_string(), desktop("newer", 300))]);
    let pushed = newest_tokens(pushed, fresh, |token| token.issued_at);
    assert_eq!(pushed[machine].token, "newer");

    // Merging two vaults keeps each machine's newest token, whichever side has it.
    let machines = |token: SyncedDesktopToken| SyncedMachines {
        desktop_tokens: BTreeMap::from([(machine.to_string(), token)]),
        ..SyncedMachines::default()
    };
    let vault_with = |token| VaultPayload {
        machines: Some(machines(token)),
        ..VaultPayload::default()
    };
    let merged = merge_vaults(
        &vault_with(desktop("old", 0)),
        &vault_with(desktop("new", 200)),
        None,
    );
    assert_eq!(
        merged.machines.expect("machines").desktop_tokens[machine].token,
        "new"
    );
    let merged = merge_vaults(
        &vault_with(desktop("new", 200)),
        &vault_with(desktop("old", 0)),
        None,
    );
    assert_eq!(
        merged.machines.expect("machines").desktop_tokens[machine].token,
        "new"
    );
}

/// A route switched on here survives a sync that merges with a vault another device pushed
/// since (the desktop pushes as it learns addresses): the first click held, not the second.
/// A route switched on another device, with this one's untouched, comes in.
#[test]
fn a_route_switched_here_survives_a_merge_and_one_switched_elsewhere_comes_in() {
    let tailscale = crate::app_settings::SavedRoute {
        kind: agentz_client::routes::RouteKind::Tailscale,
        address: "mac.tail7f203f.ts.net".into(),
    };
    let profile =
        |routes_off: Vec<crate::app_settings::SavedRoute>, learned: &str| MachineProfile {
            id: 1,
            label: "mac".into(),
            machine_id: Some("mac-id".into()),
            learned_addresses: vec![learned.into()],
            routes_off,
            ..MachineProfile::default()
        };
    let vault = |updated_at, profile: MachineProfile| VaultPayload {
        machines: Some(SyncedMachines {
            updated_at,
            profiles: vec![profile],
            ..SyncedMachines::default()
        }),
        ..VaultPayload::default()
    };
    let routes_off = |vault: &VaultPayload| {
        vault.machines.as_ref().expect("machines").profiles[0]
            .routes_off
            .clone()
    };
    // Last synced with Tailscale off; the desktop then pushed a newly learned address.
    let base = vault(100, profile(vec![tailscale.clone()], "10.0.0.1:7400"));
    let remote = vault(150, profile(vec![tailscale.clone()], "10.0.0.2:7400"));
    // Switched on here.
    let local = vault(200, profile(Vec::new(), "10.0.0.1:7400"));
    assert!(routes_off(&merge_vaults(&local, &remote, Some(&base))).is_empty());
    // With no vault known yet (the page just opened), this device's switch wins too.
    assert!(routes_off(&merge_vaults(&local, &remote, None)).is_empty());

    // Switched on elsewhere, untouched here: the account's comes in.
    let remote = vault(150, profile(Vec::new(), "10.0.0.2:7400"));
    let local = vault(200, profile(vec![tailscale], "10.0.0.1:7400"));
    assert!(routes_off(&merge_vaults(&local, &remote, Some(&base))).is_empty());
}

#[test]
fn detects_meaningful_local_state_for_first_sign_in_prompt() {
    let empty_remote = VaultPayload::default();
    let mut settings = AppSettings::default();
    assert!(!needs_first_sync_choice(&settings, &empty_remote, None));
    settings.theme_mode = ThemeMode::Light;
    assert!(needs_first_sync_choice(&settings, &empty_remote, None));

    // Re-signing in when local machines and preferences already match the cloud vault
    // should not trigger the Merge / Use Cloud / Keep Local prompt.
    let mac = MachineProfile {
        id: 1,
        label: "MacBook".into(),
        target: "".into(),
        machine_id: Some("mid-mac".into()),
        addresses: vec!["mac.tail.ts.net".into()],
        enabled: true,
        ..MachineProfile::default()
    };
    settings.machines.push(mac.clone());
    let matching_remote = VaultPayload {
        version: 1,
        machines: Some(SyncedMachines {
            updated_at: 100,
            profiles: vec![mac],
            ..SyncedMachines::default()
        }),
        preferences: Some(SyncedPreferences {
            updated_at: 100,
            theme_mode: ThemeMode::Light,
            ..SyncedPreferences::default()
        }),
        shared_setup: None,
        agent_defaults: None,
    };
    assert!(!needs_first_sync_choice(&settings, &matching_remote, None));

    // Adding a local-only machine not present in cloud triggers the choice prompt.
    settings.machines.push(MachineProfile {
        id: 2,
        label: "devbox1".into(),
        target: "me@devbox1".into(),
        machine_id: Some("mid-devbox".into()),
        addresses: vec![],
        enabled: true,
        ..MachineProfile::default()
    });
    assert!(needs_first_sync_choice(&settings, &matching_remote, None));
}

#[gpui::test]
async fn account_store_register_login_and_first_sync_merge(cx: &mut gpui::TestAppContext) {
    use std::sync::{Arc, Mutex};

    use futures::AsyncReadExt as _;
    use http_client::{AsyncBody, FakeHttpClient, Response, StatusCode};

    use super::api::AccountApi;
    use super::store::{FirstSyncChoice, SyncStatus, UserAccountStore, init_with_client};

    #[derive(Default)]
    struct MockServer {
        salt: String,
        kdf_iterations: u32,
        auth_key: String,
        revision: u64,
        nonce: Option<String>,
        ciphertext: Option<String>,
    }

    let state = Arc::new(Mutex::new(MockServer::default()));
    let state_for_http = state.clone();
    let http = FakeHttpClient::create(move |req| {
        let state = state_for_http.clone();
        async move {
            let path = req.uri().path().to_string();
            let method = req.method().as_str().to_string();
            let mut body = Vec::new();
            req.into_body().read_to_end(&mut body).await.unwrap();
            let json: serde_json::Value = if body.is_empty() {
                serde_json::json!({})
            } else {
                serde_json::from_slice(&body).unwrap()
            };

            let (status, payload) = match (method.as_str(), path.as_str()) {
                ("POST", "/api/auth/register") => {
                    let mut guard = state.lock().unwrap();
                    guard.salt = json["client_salt"].as_str().unwrap().to_string();
                    guard.kdf_iterations = json["kdf_iterations"].as_u64().unwrap() as u32;
                    guard.auth_key = json["auth_key"].as_str().unwrap().to_string();
                    (
                        StatusCode::CREATED,
                        serde_json::json!({
                            "user": { "id": "u1", "username": "alice" },
                            "session_id": "s1",
                            "session_token": "tok1",
                            "vault_revision": 0,
                        }),
                    )
                }
                ("POST", "/api/auth/prelogin") => {
                    let guard = state.lock().unwrap();
                    (
                        StatusCode::OK,
                        serde_json::json!({
                            "client_salt": guard.salt,
                            "kdf_iterations": guard.kdf_iterations,
                        }),
                    )
                }
                ("POST", "/api/auth/login") => {
                    let guard = state.lock().unwrap();
                    assert_eq!(json["auth_key"].as_str().unwrap(), guard.auth_key);
                    (
                        StatusCode::OK,
                        serde_json::json!({
                            "user": { "id": "u1", "username": "alice" },
                            "session_id": "s2",
                            "session_token": "tok2",
                            "vault_revision": guard.revision,
                        }),
                    )
                }
                ("GET", "/api/auth/sessions") => (
                    StatusCode::OK,
                    serde_json::json!({
                        "sessions": [{
                            "id": "s2",
                            "device_name": "Test Mac",
                            "device_kind": "desktop",
                            "created_at": 100,
                            "last_seen_at": 100,
                            "current": true
                        }]
                    }),
                ),
                ("POST", "/api/auth/logout") => (StatusCode::OK, serde_json::json!({ "ok": true })),
                ("GET", "/api/sync/vault") => {
                    let guard = state.lock().unwrap();
                    (
                        StatusCode::OK,
                        serde_json::json!({
                            "revision": guard.revision,
                            "nonce": guard.nonce,
                            "ciphertext": guard.ciphertext,
                            "updated_at": 1000,
                        }),
                    )
                }
                ("PUT", "/api/sync/vault") => {
                    let mut guard = state.lock().unwrap();
                    let expected = json["expected_revision"].as_u64().unwrap();
                    assert_eq!(expected, guard.revision);
                    guard.revision += 1;
                    guard.nonce = Some(json["nonce"].as_str().unwrap().to_string());
                    guard.ciphertext = Some(json["ciphertext"].as_str().unwrap().to_string());
                    (
                        StatusCode::OK,
                        serde_json::json!({
                            "revision": guard.revision,
                            "updated_at": 2000,
                        }),
                    )
                }
                _ => (
                    StatusCode::NOT_FOUND,
                    serde_json::json!({ "error": "not found" }),
                ),
            };

            Ok(Response::builder()
                .status(status)
                .header("Content-Type", "application/json")
                .body(AsyncBody::from(serde_json::to_vec(&payload).unwrap()))
                .unwrap())
        }
    });

    cx.update(|cx| {
        theme::init(theme::LoadThemes::JustBase, cx);
        crate::app_settings::init_for_test(cx);
        let api = AccountApi::with_base_url(http, "https://agent.1lc.uz");
        init_with_client(api, cx);
        // Device 1 has devbox1 saved.
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |s| {
                    s.machines.push(MachineProfile {
                        id: 1,
                        label: "devbox1".into(),
                        target: "me@devbox1".into(),
                        machine_id: Some("mid-1".into()),
                        addresses: vec![],
                        enabled: true,
                        ..MachineProfile::default()
                    });
                },
                cx,
            );
        });
    });

    let store = cx.read(|cx| UserAccountStore::try_global(cx).unwrap());
    let reg = store.update(cx, |s, cx| {
        s.register(
            "alice".into(),
            "supersecret123".into(),
            "invite-1".into(),
            true,
            cx,
        )
    });
    reg.await.unwrap();
    cx.run_until_parked();

    // Server received an encrypted vault (ciphertext does not contain plaintext "devbox1").
    {
        let guard = state.lock().unwrap();
        assert_eq!(guard.revision, 1);
        let ct = guard.ciphertext.as_deref().unwrap();
        assert!(!ct.contains("devbox1"));
    }

    // Sign out and simulate Device 2 with its own local machine `proton`.
    store.update(cx, |s, cx| s.sign_out(cx));
    cx.update(|cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |s, cx| {
            s.update(
                |settings| {
                    settings.machines = vec![MachineProfile {
                        id: 1,
                        label: "proton".into(),
                        target: "root@proton".into(),
                        machine_id: Some("mid-2".into()),
                        addresses: vec![],
                        enabled: true,
                        ..MachineProfile::default()
                    }];
                },
                cx,
            );
        });
    });

    // Signing in on Device 2 detects both local & cloud data and asks Merge vs Replace.
    let login = store.update(cx, |s, cx| {
        s.login("alice".into(), "supersecret123".into(), true, cx)
    });
    let needs_choice = login.await.unwrap();
    assert!(needs_choice);
    store.read_with(cx, |s, _| {
        assert!(matches!(s.status(), SyncStatus::NeedsFirstSyncChoice(_)));
    });

    // Choosing Merge combines devbox1 + proton and pushes revision 2.
    store.update(cx, |s, cx| s.resolve_first_sync(FirstSyncChoice::Merge, cx));
    cx.run_until_parked();
    let labels: Vec<String> = cx.read(|cx| {
        crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .machines
            .iter()
            .map(|m| m.label.clone())
            .collect()
    });
    assert!(labels.contains(&"devbox1".to_string()));
    assert!(labels.contains(&"proton".to_string()));
    assert_eq!(state.lock().unwrap().revision, 2);
}

#[gpui::test]
async fn account_store_signs_out_on_401_and_external_sign_out(cx: &mut gpui::TestAppContext) {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use futures::AsyncReadExt as _;
    use http_client::{AsyncBody, FakeHttpClient, Response, StatusCode};

    use super::api::AccountApi;
    use super::store::{SyncStatus, UserAccountStore, init_with_client};

    #[derive(Default)]
    struct MockAuthState {
        salt: String,
        kdf_iterations: u32,
        auth_key: String,
        revoked: bool,
        transient_error: bool,
    }

    let state = Arc::new(Mutex::new(MockAuthState::default()));
    let logout_calls = Arc::new(AtomicUsize::new(0));
    let sync_calls = Arc::new(AtomicUsize::new(0));
    let sessions_401 = Arc::new(AtomicBool::new(false));

    let state_for_http = state.clone();
    let logout_for_http = logout_calls.clone();
    let sync_for_http = sync_calls.clone();
    let sessions_401_for_http = sessions_401.clone();
    let http = FakeHttpClient::create(move |req| {
        let state = state_for_http.clone();
        let logout_calls = logout_for_http.clone();
        let sync_calls = sync_for_http.clone();
        let sessions_401 = sessions_401_for_http.clone();
        async move {
            let path = req.uri().path().to_string();
            let method = req.method().as_str().to_string();
            let mut body = Vec::new();
            req.into_body().read_to_end(&mut body).await.unwrap();
            let json: serde_json::Value = if body.is_empty() {
                serde_json::json!({})
            } else {
                serde_json::from_slice(&body).unwrap()
            };

            let (status, payload) = match (method.as_str(), path.as_str()) {
                ("POST", "/api/auth/register") => {
                    let mut guard = state.lock().unwrap();
                    guard.salt = json["client_salt"].as_str().unwrap().to_string();
                    guard.kdf_iterations = json["kdf_iterations"].as_u64().unwrap() as u32;
                    guard.auth_key = json["auth_key"].as_str().unwrap().to_string();
                    (
                        StatusCode::CREATED,
                        serde_json::json!({
                            "user": { "id": "u1", "username": "alice" },
                            "session_id": "s1",
                            "session_token": "tok-1",
                            "vault_revision": 0,
                        }),
                    )
                }
                ("POST", "/api/auth/prelogin") => {
                    let guard = state.lock().unwrap();
                    (
                        StatusCode::OK,
                        serde_json::json!({
                            "client_salt": guard.salt,
                            "kdf_iterations": guard.kdf_iterations,
                        }),
                    )
                }
                ("POST", "/api/auth/login") => (
                    StatusCode::OK,
                    serde_json::json!({
                        "user": { "id": "u1", "username": "alice" },
                        "session_id": "s2",
                        "session_token": "tok-2",
                        "vault_revision": 0,
                    }),
                ),
                ("POST", "/api/auth/logout") => {
                    logout_calls.fetch_add(1, Ordering::SeqCst);
                    (StatusCode::OK, serde_json::json!({ "ok": true }))
                }
                ("GET", "/api/auth/sessions") => {
                    if sessions_401.load(Ordering::SeqCst) {
                        (
                            StatusCode::UNAUTHORIZED,
                            serde_json::json!({ "error": "Session expired or signed out." }),
                        )
                    } else {
                        (
                            StatusCode::OK,
                            serde_json::json!({
                                "sessions": [{
                                    "id": "s1",
                                    "device_name": "Chrome on macOS",
                                    "device_kind": "browser",
                                    "created_at": 100,
                                    "last_seen_at": 100,
                                    "current": true
                                }]
                            }),
                        )
                    }
                }
                ("GET", "/api/sync/vault") => {
                    sync_calls.fetch_add(1, Ordering::SeqCst);
                    let guard = state.lock().unwrap();
                    if guard.revoked {
                        (
                            StatusCode::UNAUTHORIZED,
                            serde_json::json!({ "error": "Session expired or signed out." }),
                        )
                    } else if guard.transient_error {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            serde_json::json!({ "error": "temporary D1 outage" }),
                        )
                    } else {
                        (
                            StatusCode::OK,
                            serde_json::json!({
                                "revision": 0,
                                "nonce": null,
                                "ciphertext": null,
                                "updated_at": null,
                            }),
                        )
                    }
                }
                ("PUT", "/api/sync/vault") => (
                    StatusCode::OK,
                    serde_json::json!({ "revision": 1, "updated_at": 2000 }),
                ),
                _ => (
                    StatusCode::NOT_FOUND,
                    serde_json::json!({ "error": "not found" }),
                ),
            };

            Ok(Response::builder()
                .status(status)
                .header("Content-Type", "application/json")
                .body(AsyncBody::from(serde_json::to_vec(&payload).unwrap()))
                .unwrap())
        }
    });

    cx.update(|cx| {
        theme::init(theme::LoadThemes::JustBase, cx);
        crate::app_settings::init_for_test(cx);
        let api = AccountApi::with_base_url(http, "https://agent.1lc.uz");
        init_with_client(api, cx);
    });

    let store = cx.read(|cx| UserAccountStore::try_global(cx).unwrap());
    let reg = store.update(cx, |s, cx| {
        s.register(
            "alice".into(),
            "supersecret123".into(),
            "invite-1".into(),
            true,
            cx,
        )
    });
    reg.await.unwrap();
    cx.run_until_parked();

    // Transient 500 keeps the session signed in and surfaces a normal sync error.
    state.lock().unwrap().transient_error = true;
    store.update(cx, |s, cx| s.sync_now(cx));
    cx.run_until_parked();
    store.read_with(cx, |s, _| {
        assert!(s.is_signed_in());
        assert_eq!(s.status(), &SyncStatus::Error("temporary D1 outage".into()));
    });

    // 401 during sync_now clears the dead session and enters SessionExpired.
    {
        let mut guard = state.lock().unwrap();
        guard.transient_error = false;
        guard.revoked = true;
    }
    store.update(cx, |s, cx| s.sync_now(cx));
    cx.run_until_parked();
    store.read_with(cx, |s, _| {
        assert!(!s.is_signed_in());
        assert!(s.sessions().is_empty());
        assert_eq!(
            s.status(),
            &SyncStatus::SessionExpired("Session expired or signed out.".into())
        );
    });

    // Subsequent sync_now calls are a no-op once signed out.
    let calls_before = sync_calls.load(Ordering::SeqCst);
    store.update(cx, |s, cx| s.sync_now(cx));
    cx.run_until_parked();
    assert_eq!(sync_calls.load(Ordering::SeqCst), calls_before);

    // Sign back in and verify 401 on refresh_sessions also clears the expired session.
    state.lock().unwrap().revoked = false;
    let login = store.update(cx, |s, cx| {
        s.login("alice".into(), "supersecret123".into(), true, cx)
    });
    login.await.unwrap();
    cx.run_until_parked();
    sessions_401.store(true, Ordering::SeqCst);
    store.update(cx, |s, cx| s.refresh_sessions(cx));
    cx.run_until_parked();
    store.read_with(cx, |s, _| {
        assert!(!s.is_signed_in());
        assert_eq!(
            s.status(),
            &SyncStatus::SessionExpired("Session expired or signed out.".into())
        );
    });

    // Sign back in and verify cross-tab sign-out signs out locally without hitting /api/auth/logout.
    sessions_401.store(false, Ordering::SeqCst);
    let login = store.update(cx, |s, cx| {
        s.login("alice".into(), "supersecret123".into(), true, cx)
    });
    login.await.unwrap();
    cx.run_until_parked();
    let logouts_before = logout_calls.load(Ordering::SeqCst);
    store.update(cx, |s, cx| s.simulate_external_sign_out(cx));
    store.read_with(cx, |s, _| {
        assert!(!s.is_signed_in());
        assert_eq!(s.status(), &SyncStatus::SignedOut);
    });
    assert_eq!(logout_calls.load(Ordering::SeqCst), logouts_before);
}
