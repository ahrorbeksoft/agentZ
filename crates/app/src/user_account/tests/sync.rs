//! Two devices signed in to one account (`user_account/fake.rs`), syncing by themselves: the
//! push two seconds after a change, and each minute's look.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use agentz_protocol::agents::AgentId;
use agentz_protocol::models::ModelPreferences;
use agentz_protocol::network::RelayLinkGrant;
use gpui::{Entity, TestAppContext};
use serde_json::Value;

use crate::app_settings::{AppSettings, AppSettingsStore, MachineProfile, ThemeMode};
use crate::machines::MachineId;
use crate::server_client::ServerClient;
use crate::user_account::fake::FakeAccount;
use crate::user_account::{FirstSyncChoice, SyncStatus, UserAccountStore};
use crate::user_account_modal::{UserAccountModal, UserAccountModalMode};

const PASSWORD: &str = "supersecret123";

fn machine(id: u64, name: &str) -> MachineProfile {
    MachineProfile {
        id,
        label: name.into(),
        target: format!("root@{name}"),
        machine_id: Some(format!("id-{name}")),
        enabled: true,
        ..MachineProfile::default()
    }
}

fn change(cx: &mut TestAppContext, change: impl FnOnce(&mut AppSettings)) {
    cx.update(|cx| AppSettingsStore::global(cx).update(cx, |store, cx| store.update(change, cx)));
}

fn settings(cx: &mut TestAppContext) -> AppSettings {
    cx.update(|cx| AppSettingsStore::global(cx).read(cx).settings().clone())
}

fn labels(cx: &mut TestAppContext) -> Vec<(u64, String)> {
    settings(cx)
        .machines
        .iter()
        .map(|machine| (machine.id, machine.label.clone()))
        .collect()
}

/// Long enough for a change to go up from one device and be looked for by the other.
fn a_minute_later(cx: &mut TestAppContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
}

async fn sign_up(account: &Entity<UserAccountStore>, cx: &mut TestAppContext) {
    account
        .update(cx, |account, cx| {
            account.register("alice".into(), PASSWORD.into(), "invite".into(), true, cx)
        })
        .await
        .expect("signing up");
    cx.run_until_parked();
}

async fn sign_in(account: &Entity<UserAccountStore>, cx: &mut TestAppContext) -> bool {
    let asks = account
        .update(cx, |account, cx| {
            account.login("alice".into(), PASSWORD.into(), true, cx)
        })
        .await
        .expect("signing in");
    cx.run_until_parked();
    asks
}

/// Quits the app and starts it again: only what's in its files is left.
fn restart(
    account: &FakeAccount,
    store: Entity<UserAccountStore>,
    cx: &mut TestAppContext,
) -> Entity<UserAccountStore> {
    let saved = settings_file(cx).to_string();
    restart_with(account, store, &saved, cx)
}

/// What the settings' file holds.
fn settings_file(cx: &mut TestAppContext) -> Value {
    serde_json::to_value(settings(cx)).expect("the settings' file")
}

/// As [`restart`], the settings' file having become `saved`.
fn restart_with(
    account: &FakeAccount,
    store: Entity<UserAccountStore>,
    saved: &str,
    cx: &mut TestAppContext,
) -> Entity<UserAccountStore> {
    let session = store.read_with(cx, |store, _| store.kept_session_for_test());
    drop(store);
    let store = account.connect(cx);
    cx.update(|cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| store.read_for_test(saved, cx))
    });
    store.update(cx, |store, cx| store.start_with_for_test(session, cx));
    store
}

/// A preference changed on one device shows on the other, and then neither sends or fetches
/// the vault again: an app left open asks only whether it changed.
#[gpui::test]
async fn a_change_reaches_the_other_device_and_then_both_rest(
    mac: &mut TestAppContext,
    laptop: &mut TestAppContext,
) {
    let account = FakeAccount::default();
    let mac_store = account.device(mac);
    sign_up(&mac_store, mac).await;
    let laptop_store = account.device(laptop);
    assert!(!sign_in(&laptop_store, laptop).await);

    change(mac, |settings| settings.theme_mode = ThemeMode::Light);
    a_minute_later(mac);
    assert_eq!(settings(laptop).theme_mode, ThemeMode::Light);
    // Both at once: each keeps its own and gets the other's.
    change(mac, |settings| settings.text_size = 18.);
    change(laptop, |settings| settings.show_thinking = true);
    a_minute_later(mac);
    a_minute_later(mac);
    for device in [&mut *mac, &mut *laptop] {
        let settings = settings(device);
        assert_eq!(settings.text_size, 18.);
        assert!(settings.show_thinking);
    }

    let (writes, downloads) = {
        let account = account.lock();
        (account.vault_writes, account.vault_downloads)
    };
    let drawn = Rc::new(Cell::new(0));
    let _drawn = mac.update(|cx| {
        let drawn = drawn.clone();
        cx.observe(&mac_store, move |_, _| drawn.set(drawn.get() + 1))
    });
    // Nothing that isn't synced sends anything either.
    change(mac, |settings| {
        settings.is_sidebar_hidden = true;
        settings.recent_searches = vec!["sync".into()];
    });
    for _ in 0..5 {
        a_minute_later(mac);
    }
    let account = account.lock();
    assert_eq!(account.vault_writes, writes);
    assert_eq!(account.vault_downloads, downloads);
    assert!(account.vault_reads > downloads, "it did ask");
    assert_eq!(drawn.get(), 0, "nothing is drawn again for it");
}

/// Put off, the question of how to combine two setups stays, and the dialog asks it again;
/// nothing goes up until it's answered.
#[gpui::test]
async fn the_dialog_asks_how_to_combine_until_its_answered(
    mac: &mut TestAppContext,
    laptop: &mut TestAppContext,
) {
    fn open(cx: &mut TestAppContext) -> &mut gpui::VisualTestContext {
        use gpui::AppContext as _;

        let (_, cx) = cx.add_window_view(|window, cx| {
            let modal =
                cx.new(|cx| UserAccountModal::new(UserAccountModalMode::SignIn, window, cx));
            crate::form_fields::ScopeForTest(modal.into())
        });
        cx.run_until_parked();
        cx
    }

    fn press(selector: &'static str, cx: &mut TestAppContext) {
        let cx = open(cx);
        let choice = cx.debug_bounds(selector).expect("the choice is shown");
        cx.simulate_click(choice.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }

    let account = FakeAccount::default();
    let mac_store = account.device(mac);
    change(mac, |settings| {
        settings.machines = vec![machine(1, "devbox")]
    });
    sign_up(&mac_store, mac).await;
    let laptop_store = account.device(laptop);
    change(laptop, |settings| {
        settings.machines = vec![machine(1, "nas")]
    });
    assert!(sign_in(&laptop_store, laptop).await);
    let writes = account.lock().vault_writes;

    press("first-sync-later", laptop);
    laptop_store.read_with(laptop, |store, _| assert!(store.has_pending_first_sync()));
    assert_eq!(account.lock().vault_writes, writes);

    // The keyboard goes from the first choice to the last.
    let dialog = open(laptop);
    dialog.simulate_keystrokes("tab tab tab");
    crate::form_fields::press_focused(dialog);
    laptop_store.read_with(laptop, |store, _| assert!(!store.has_pending_first_sync()));
    a_minute_later(laptop);
    a_minute_later(mac);
    let names: Vec<String> = mac.read(|cx| {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .machines
            .iter()
            .map(|machine| machine.label.clone())
            .collect()
    });
    assert_eq!(names, ["nas"], "the account is a copy of the laptop");
}

/// A machine removed, renamed or switched off on one device is on the other too, and stays
/// so; each keeps its own numbers for the machines.
#[gpui::test]
async fn a_machine_changed_on_one_device_changes_on_the_other(
    mac: &mut TestAppContext,
    laptop: &mut TestAppContext,
) {
    let account = FakeAccount::default();
    let mac_store = account.device(mac);
    change(mac, |settings| {
        settings.machines = vec![machine(1, "devbox"), machine(2, "proton")]
    });
    sign_up(&mac_store, mac).await;
    let laptop_store = account.device(laptop);
    change(laptop, |settings| {
        settings.machines = vec![machine(1, "proton"), machine(2, "nas")]
    });
    assert!(
        sign_in(&laptop_store, laptop).await,
        "it asks how to combine"
    );
    laptop_store.update(laptop, |store, cx| {
        store.resolve_first_sync(FirstSyncChoice::Merge, cx)
    });
    a_minute_later(laptop);
    let named = |ids: &[(u64, &str)]| -> Vec<(u64, String)> {
        ids.iter()
            .map(|(id, name)| (*id, name.to_string()))
            .collect()
    };
    assert_eq!(
        labels(laptop),
        named(&[(1, "proton"), (2, "nas"), (3, "devbox")])
    );
    assert_eq!(
        labels(mac),
        named(&[(1, "devbox"), (2, "proton"), (3, "nas")])
    );

    change(mac, |settings| {
        settings.machines.retain(|machine| machine.label != "nas");
        settings.machines[0].label = "Build box".into();
        settings.machines[1].enabled = false;
    });
    for _ in 0..3 {
        a_minute_later(mac);
    }
    assert_eq!(labels(laptop), named(&[(1, "proton"), (3, "Build box")]));
    assert!(!settings(laptop).machines[0].enabled);
    assert_eq!(labels(mac), named(&[(1, "Build box"), (2, "proton")]));
}

/// A change made with no connection, and one the app is quit right after, go up at the next
/// start, over nothing another device changed meanwhile.
#[gpui::test]
async fn a_change_that_never_went_up_survives_a_restart(
    mac: &mut TestAppContext,
    laptop: &mut TestAppContext,
) {
    let account = FakeAccount::default();
    let mac_store = account.device(mac);
    sign_up(&mac_store, mac).await;
    let laptop_store = account.device(laptop);
    sign_in(&laptop_store, laptop).await;

    account.lock().unreachable = true;
    change(mac, |settings| {
        settings.theme_mode = ThemeMode::Light;
        settings.machines.push(machine(1, "devbox"));
    });
    a_minute_later(mac);
    mac_store.read_with(mac, |store, _| {
        assert_eq!(
            store.status(),
            &SyncStatus::Error("Can't reach agent.1lc.uz. Check your connection.".into())
        );
    });
    account.lock().unreachable = false;
    // The laptop is back first, with a change of its own, while the Mac's app is closed.
    let mac_session = mac_store.clone();
    mac_store.update(mac, |store, cx| store.close_for_test(cx));
    change(laptop, |settings| settings.text_size = 18.);
    a_minute_later(laptop);

    let mac_store = restart(&account, mac_session, mac);
    a_minute_later(mac);
    for device in [&mut *mac, &mut *laptop] {
        let settings = settings(device);
        assert_eq!(settings.theme_mode, ThemeMode::Light);
        assert_eq!(settings.text_size, 18.);
        assert_eq!(settings.machines.len(), 1);
    }

    // Quit before the two seconds are up.
    change(mac, |settings| settings.machines.clear());
    mac_store.update(mac, |store, cx| store.close_for_test(cx));
    restart(&account, mac_store, mac);
    a_minute_later(mac);
    assert!(labels(mac).is_empty());
    assert!(labels(laptop).is_empty());
}

/// Settings that couldn't be read whole, as after going back a release, start with defaults and
/// a machine missing: none of it goes up as changed or removed here, not even by an app that's
/// started again before it could sync, and the account's come back.
#[gpui::test]
async fn settings_that_couldnt_be_read_come_back_from_the_account(
    mac: &mut TestAppContext,
    laptop: &mut TestAppContext,
) {
    let account = FakeAccount::default();
    let mut mac_store = account.device(mac);
    change(mac, |settings| {
        settings.theme_mode = ThemeMode::Light;
        settings.machines = vec![machine(1, "devbox"), machine(2, "proton")];
    });
    sign_up(&mac_store, mac).await;
    let laptop_store = account.device(laptop);
    sign_in(&laptop_store, laptop).await;

    let mut expected = vec!["devbox".to_string(), "proton".into()];
    for (added, text_size, starts_again) in [("nas", 18., false), ("pi", 20., true)] {
        mac_store.update(mac, |store, cx| store.close_for_test(cx));
        // Another device goes on meanwhile, and this one's file has a machine that's only here.
        change(laptop, |settings| settings.text_size = text_size);
        a_minute_later(laptop);
        change(mac, |settings| settings.machines.push(machine(9, added)));
        expected.push(added.into());
        expected.sort();
        // What it last had from the account, beside them, is as unreadable.
        let mut saved = settings_file(mac);
        saved["theme_mode"] = "from-the-future".into();
        saved["machines"][1] = "a later build's".into();
        let base = &mut saved["account"]["base"];
        base["preferences"]["theme_mode"] = "from-the-future".into();
        base["machines"]["profiles"][1] = "a later build's".into();
        account.lock().unreachable = starts_again;
        mac_store = restart_with(&account, mac_store, &saved.to_string(), mac);
        // Something fills in for what's missing, as a machine's own settings do.
        change(mac, |settings| {
            assert_eq!(settings.theme_mode, ThemeMode::default());
            assert_eq!(settings.machines.len(), expected.len() - 1);
            settings.theme_mode = ThemeMode::Dark;
        });
        a_minute_later(mac);
        if starts_again {
            mac_store.update(mac, |store, cx| store.close_for_test(cx));
            account.lock().unreachable = false;
            mac_store = restart(&account, mac_store, mac);
        }
        for _ in 0..3 {
            a_minute_later(mac);
        }

        for device in [&mut *mac, &mut *laptop] {
            assert_eq!(settings(device).theme_mode, ThemeMode::Light);
            assert_eq!(settings(device).text_size, text_size);
            let mut names: Vec<String> = labels(device).into_iter().map(|(_, name)| name).collect();
            names.sort();
            assert_eq!(names, expected);
        }
    }
}

/// Putting off how to combine the two setups changes neither, after a restart too, which asks
/// again. Any answer then goes for both.
#[gpui::test]
async fn an_unanswered_first_sync_changes_nothing(
    mac: &mut TestAppContext,
    laptop: &mut TestAppContext,
) {
    let account = FakeAccount::default();
    let mac_store = account.device(mac);
    change(mac, |settings| {
        settings.machines = vec![machine(1, "devbox")]
    });
    sign_up(&mac_store, mac).await;

    let laptop_store = account.device(laptop);
    change(laptop, |settings| {
        settings.machines = vec![machine(1, "proton"), machine(2, "nas")]
    });
    assert!(sign_in(&laptop_store, laptop).await);
    let writes = account.lock().vault_writes;
    laptop_store.update(laptop, |store, cx| store.close_for_test(cx));
    let laptop_store = restart(&account, laptop_store, laptop);
    // Changed before it could ask again.
    change(laptop, |settings| settings.text_size = 18.);
    a_minute_later(laptop);
    laptop_store.read_with(laptop, |store, _| {
        let pending = store.pending_first_sync().expect("it asks again");
        assert_eq!((pending.local_machines, pending.cloud_machines), (2, 1));
    });
    assert_eq!(labels(laptop).len(), 2);
    assert_eq!(account.lock().vault_writes, writes);

    // Meanwhile the other changes the same thing, which keeping this one's goes over.
    change(mac, |settings| settings.text_size = 20.);
    a_minute_later(mac);
    laptop_store.update(laptop, |store, cx| {
        store.resolve_first_sync(FirstSyncChoice::PushLocal, cx)
    });
    a_minute_later(laptop);
    assert_eq!(
        labels(mac).len(),
        2,
        "this device's setup replaced the account's"
    );
    assert_eq!(settings(mac).text_size, 18.);

    // Signed in again with something here, and the cloud's picked.
    laptop_store.update(laptop, |store, cx| store.sign_out(cx));
    change(laptop, |settings| {
        settings.machines = vec![machine(1, "forgotten")]
    });
    assert!(sign_in(&laptop_store, laptop).await);
    laptop_store.update(laptop, |store, cx| {
        store.resolve_first_sync(FirstSyncChoice::UseCloud, cx)
    });
    a_minute_later(laptop);
    for device in [&mut *mac, &mut *laptop] {
        let mut names: Vec<String> = labels(device).into_iter().map(|(_, name)| name).collect();
        names.sort();
        assert_eq!(names, ["nas", "proton"]);
    }
}

/// Cloud Relay turned on for this computer gives the other devices a way to it, and off, takes
/// it from them for good. This computer never lists itself.
#[gpui::test]
async fn a_computers_relay_comes_and_goes_on_every_device(
    mac: &mut TestAppContext,
    laptop: &mut TestAppContext,
) {
    let account = FakeAccount::default();
    let mac_store = account.device(mac);
    mac.update(|cx| {
        let local = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        local.update(cx, |client, _| client.set_machine_id(Some("id-mac".into())));
        crate::machines::init_for_test(vec![local], cx);
    });
    sign_up(&mac_store, mac).await;
    let laptop_store = account.device(laptop);
    sign_in(&laptop_store, laptop).await;

    // Turned on again, it has another name.
    for hostname in ["t-1.1lc.uz", "t-2.1lc.uz"] {
        mac_store.update(mac, |store, cx| {
            store.publish_relay_machine(
                RelayLinkGrant {
                    machine_id: "id-mac".into(),
                    name: "MacBook".into(),
                    hostname: hostname.into(),
                },
                cx,
            )
        });
        a_minute_later(mac);
        let there = settings(laptop).machines;
        assert_eq!(there.len(), 1);
        assert_eq!(there[0].addresses, [hostname]);
        assert!(
            crate::user_account::vault::load_local_tokens().is_empty(),
            "each device gets in over the relay with the account's access, not a token"
        );

        mac_store.update(mac, |store, cx| {
            store.remove_relay_hostname("id-mac", Some(hostname), cx)
        });
        for _ in 0..3 {
            a_minute_later(mac);
        }
        assert!(settings(laptop).machines[0].addresses.is_empty());
        assert!(settings(mac).machines.is_empty());
    }
}

/// A skill replaced or taken out of Shared on another device leaves none of its old files
/// here: the new one's are fetched, and the name is free again. Files written since are the new
/// one's own, as a browser that keeps its skills on this computer writes them.
#[gpui::test]
async fn a_shared_skill_changed_elsewhere_leaves_no_old_files(
    mac: &mut TestAppContext,
    laptop: &mut TestAppContext,
) {
    use std::time::SystemTime;

    use crate::shared_settings::{SharedSkill, create_skill};

    let account = FakeAccount::default();
    let mac_store = account.device(mac);
    let names = ["replaced", "taken-out", "written-here"];
    let skills = |names: &[&str], revision: u64| -> Vec<SharedSkill> {
        names
            .iter()
            .map(|name| SharedSkill {
                name: name.to_string(),
                description: String::new(),
                revision,
            })
            .collect()
    };
    change(mac, |settings| settings.shared.skills = skills(&names, 1));
    sign_up(&mac_store, mac).await;
    let laptop_store = account.device(laptop);
    sign_in(&laptop_store, laptop).await;

    let folder = laptop.update(|cx| {
        AppSettingsStore::global(cx)
            .read(cx)
            .shared_skills_folder()
            .clone()
    });
    for name in names {
        create_skill(&folder, name, "A skill.", "Read it.").expect("its files");
    }
    for old in &names[..2] {
        std::fs::File::options()
            .write(true)
            .open(folder.join(old).join("SKILL.md"))
            .and_then(|file| file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1)))
            .expect("written long ago");
    }
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("a time")
        .as_millis() as u64;
    change(mac, |settings| {
        settings.shared.skills = skills(&["replaced", "written-here"], now)
    });
    a_minute_later(mac);
    assert_eq!(settings(laptop).shared.skills.len(), 2);
    let left = names.map(|name| folder.join(name).exists());
    std::fs::remove_dir_all(&folder).ok();
    assert_eq!(left, [false, false, true]);
}

/// What isn't in the app's settings can change while a sync runs too: it goes up with the next.
#[gpui::test]
async fn a_model_hidden_while_a_sync_runs_goes_up_next(cx: &mut TestAppContext) {
    let account = FakeAccount::default();
    let store = account.device(cx);
    let local = cx.update(|cx| {
        let local = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        local.update(cx, |client, cx| {
            client.set_machine_id(Some("id-mac".into()));
            client.set_session_loaded_for_test(cx);
        });
        crate::machines::init_for_test(vec![local.clone()], cx);
        local
    });
    sign_up(&store, cx).await;
    a_minute_later(cx);
    let writes = account.lock().vault_writes;

    store.update(cx, |store, cx| store.sync_now(cx));
    local.update(cx, |client, cx| {
        client.set_model_preferences_for_test(
            [(
                AgentId("mock".into()),
                ModelPreferences {
                    hidden: ["big".to_string()].into(),
                    ..ModelPreferences::default()
                },
            )]
            .into(),
            cx,
        )
    });
    a_minute_later(cx);
    assert_eq!(account.lock().vault_writes, writes + 1);
}

/// A new password takes what hasn't gone up yet along, and both this device and one that
/// signs in with it go on syncing.
#[gpui::test]
async fn a_new_password_takes_along_what_hasnt_gone_up(
    mac: &mut TestAppContext,
    laptop: &mut TestAppContext,
) {
    let account = FakeAccount::default();
    let mac_store = account.device(mac);
    sign_up(&mac_store, mac).await;
    a_minute_later(mac);

    let change_password = |current: &str, mac: &mut TestAppContext| {
        mac_store.update(mac, |store, cx| {
            store.change_password(current.into(), "another secret".into(), cx)
        })
    };
    change(mac, |settings| settings.text_size = 18.);
    let refused = change_password("wrong", mac).await.expect_err("refused");
    assert_eq!(refused.to_string(), "Current password is incorrect.");
    // A sync that starts meanwhile, still on its way with the old key once the new one is the
    // account's.
    let (arrives, held) = futures::channel::oneshot::channel();
    account.lock().holds_write = Some(held);
    let changed = change_password(PASSWORD, mac);
    mac_store.update(mac, |store, cx| store.sync_now(cx));
    changed.await.expect("changed");
    drop(arrives);
    mac.run_until_parked();
    mac_store.read_with(mac, |store, _| {
        assert!(matches!(store.status(), SyncStatus::Synced { .. }))
    });

    let laptop_store = account.device(laptop);
    laptop_store
        .update(laptop, |store, cx| {
            store.login("alice".into(), "another secret".into(), true, cx)
        })
        .await
        .expect("signing in");
    laptop.run_until_parked();
    assert_eq!(settings(laptop).text_size, 18.);
    change(laptop, |settings| settings.theme_mode = ThemeMode::Light);
    a_minute_later(laptop);
    a_minute_later(mac);
    assert_eq!(settings(mac).theme_mode, ThemeMode::Light);
    mac_store.read_with(mac, |store, _| {
        assert!(matches!(store.status(), SyncStatus::Synced { .. }))
    });
}

/// What the sign-in dialog says is a sentence, whatever answered.
#[gpui::test]
async fn failures_are_said_plainly(cx: &mut TestAppContext) {
    let account = FakeAccount::default();
    let store = account.device(cx);
    sign_up(&store, cx).await;
    store.update(cx, |store, cx| store.sign_out(cx));
    let mut says = async |password: &str| {
        let failed = store
            .update(cx, |store, cx| {
                store.login("alice".into(), password.into(), true, cx)
            })
            .await
            .expect_err("not signed in");
        format!("{failed:#}")
    };

    assert_eq!(
        says("wrong password").await,
        "Invalid username or password."
    );
    account.lock().vault_fails = Some((
        http_client::StatusCode::BAD_GATEWAY,
        "<html><title>502 Bad Gateway</title></html>".into(),
    ));
    assert_eq!(
        says(PASSWORD).await,
        "agentZ's servers have a problem (HTTP 502). Try again in a few minutes."
    );
    // A café's sign-in page answers in the account's place.
    account.lock().vault_fails = Some((
        http_client::StatusCode::OK,
        "<html>Welcome to our Wi-Fi</html>".into(),
    ));
    let unreachable = "Can't reach agent.1lc.uz. Check your connection.";
    assert_eq!(says(PASSWORD).await, unreachable);
    account.lock().unreachable = true;
    assert_eq!(says(PASSWORD).await, unreachable);
}
