mod browser;
mod models;
mod sync;

use crate::app_settings::{AppSettings, MachineProfile, ThemeMode};

use super::crypto::{
    DEFAULT_KDF_ITERATIONS, decrypt_vault, derive_keys, encrypt_vault, random_salt_b64,
};
use super::fake::FakeAccount;
use super::vault::{SyncedMachines, SyncedPreferences, VaultPayload, needs_first_sync_choice};
use super::{SyncStatus, UserAccountStore};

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

/// The page that lets a connected app in derives the login key by itself
/// (`site/web/oauth/derive.js`, tested with the same values in `derive.test.mjs`).
#[test]
fn derived_keys_match_the_sign_in_pages() {
    smol::block_on(async {
        let keys = derive_keys(
            "correct horse ünï".into(),
            "AAECAwQFBgcICQoLDA0ODw==".into(),
            DEFAULT_KDF_ITERATIONS,
        )
        .await
        .unwrap();
        assert_eq!(
            keys.auth_key_b64,
            "fpwZkh7HTW6zCn/m8W/n8LPZMcekwjqv+Md8XfAukhg="
        );
    });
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

    // Any setting made here that the cloud would replace is asked about, whichever it is; one
    // the cloud has too isn't, nor what only the cloud changed, nor what the app notes by
    // itself.
    let mut elsewhere = matching_remote.clone();
    let preferences = elsewhere.preferences.as_mut().expect("its preferences");
    preferences.text_size = 18.;
    preferences.last_combined_grouping = crate::machines::ProjectGroupingMode::RepositoryPath;
    assert!(!needs_first_sync_choice(&settings, &elsewhere, None));
    settings.text_size = 18.;
    assert!(!needs_first_sync_choice(&settings, &elsewhere, None));
    settings.text_size = 20.;
    assert!(needs_first_sync_choice(&settings, &elsewhere, None));
    settings.text_size = AppSettings::default().text_size;
    settings.notify_when_unfocused = !settings.notify_when_unfocused;
    assert!(needs_first_sync_choice(&settings, &matching_remote, None));
    settings.notify_when_unfocused = !settings.notify_when_unfocused;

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

/// What goes up is encrypted, and a session the account ended, from another device or with a
/// password change, signs the app out, while a failure of the service only pauses the sync.
#[gpui::test]
async fn a_session_ends_with_the_account_and_not_with_a_failure(cx: &mut gpui::TestAppContext) {
    let account = FakeAccount::default();
    let store = account.device(cx);
    cx.update(|cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.machines.push(MachineProfile {
                        id: 1,
                        label: "devbox1".into(),
                        target: "me@devbox1".into(),
                        ..MachineProfile::default()
                    });
                },
                cx,
            );
        });
    });
    let password = "supersecret123";
    store
        .update(cx, |store, cx| {
            store.register("alice".into(), password.into(), "invite-1".into(), true, cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();
    {
        let account = account.lock();
        assert_eq!(account.revision, 1);
        assert!(!account.ciphertext.as_deref().unwrap().contains("devbox1"));
    }

    account.lock().vault_fails = Some((
        http_client::StatusCode::INTERNAL_SERVER_ERROR,
        r#"{"error":"temporary D1 outage"}"#.into(),
    ));
    store.update(cx, |store, cx| store.sync_now(cx));
    cx.run_until_parked();
    store.read_with(cx, |store, _| {
        assert!(store.is_signed_in());
        assert_eq!(
            store.status(),
            &SyncStatus::Error("temporary D1 outage".into())
        );
    });
    account.lock().vault_fails = None;

    // A sync hears of the end, and so does the list of devices.
    let asks: [fn(&mut UserAccountStore, &mut gpui::Context<UserAccountStore>); 2] = [
        UserAccountStore::sync_now,
        UserAccountStore::refresh_sessions,
    ];
    for ask in asks {
        account.lock().sessions_ended = true;
        store.update(cx, ask);
        cx.run_until_parked();
        store.read_with(cx, |store, _| {
            assert!(!store.is_signed_in());
            assert!(store.sessions().is_empty());
            assert_eq!(
                store.status(),
                &SyncStatus::SessionExpired("Session expired or signed out.".into())
            );
        });
        // Signed out, there's nothing to ask for.
        let reads = account.lock().vault_reads;
        store.update(cx, |store, cx| store.sync_now(cx));
        cx.run_until_parked();
        assert_eq!(account.lock().vault_reads, reads);

        account.lock().sessions_ended = false;
        store
            .update(cx, |store, cx| {
                store.login("alice".into(), password.into(), true, cx)
            })
            .await
            .unwrap();
        cx.run_until_parked();
    }

    // Signed out in another tab: this one is too, with nothing to tell the account.
    store.update(cx, |store, cx| store.simulate_external_sign_out(cx));
    store.read_with(cx, |store, _| {
        assert!(!store.is_signed_in());
        assert_eq!(store.status(), &SyncStatus::SignedOut);
    });
    assert_eq!(account.lock().logouts, 0);
}

/// Cloudflare's check for bots is a page, which no one should be shown the source of, nor take
/// for a wrong password.
#[gpui::test]
async fn a_page_in_place_of_an_answer_reads_as_what_it_is(_: &mut gpui::TestAppContext) {
    use super::api::{AccountApi, is_unauthorized};
    use http_client::{AsyncBody, FakeHttpClient, Response, StatusCode};

    for (status, said) in [
        (StatusCode::FORBIDDEN, "turned this connection away"),
        (
            StatusCode::BAD_GATEWAY,
            "agentZ's servers have a problem (HTTP 502)",
        ),
    ] {
        let http = FakeHttpClient::create(move |_| async move {
            Ok(Response::builder()
                .status(status)
                .body(AsyncBody::from(
                    "<!DOCTYPE html><title>Just a moment...</title>",
                ))
                .unwrap())
        });
        let api = AccountApi::with_base_url(http, "https://agent.1lc.uz");
        let error = api.prelogin("alice").await.expect_err("no answer");
        let shown = format!("{error:#}");
        assert!(shown.contains(said) && !shown.contains('<'), "{shown}");
        assert!(!is_unauthorized(&error));
    }
}
