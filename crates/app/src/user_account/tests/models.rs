//! The account's model preferences, which this computer's machine and new ones have
//! (`store/model_defaults.rs`), as the app syncs by itself.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use agentz_protocol::Request;
use agentz_protocol::agents::AgentId;
use agentz_protocol::models::ModelPreferences;
use gpui::{Entity, TestAppContext};

use crate::machines::MachineId;
use crate::server_client::ServerClient;
use crate::user_account::fake::FakeAccount;

type AgentModels = BTreeMap<AgentId, ModelPreferences>;

fn models(agents: &[(&str, &str)]) -> AgentModels {
    agents
        .iter()
        .map(|(agent, hidden)| {
            let preferences = ModelPreferences {
                hidden: BTreeSet::from([hidden.to_string()]),
                ..Default::default()
            };
            (AgentId((*agent).into()), preferences)
        })
        .collect()
}

/// The models a machine's session says that it has.
fn set(client: &Entity<ServerClient>, models: AgentModels, cx: &mut TestAppContext) {
    client.update(cx, |client, cx| {
        client.set_model_preferences_for_test(models, cx);
        client.set_session_loaded_for_test(cx);
    });
    cx.run_until_parked();
}

/// The account's go up from this computer's machine as they change there, also when a sync
/// comes first, and a start of the app, before the vault is read, takes none away. A machine
/// reached for the first time is given them once its session says that it has none, never over
/// its own.
#[gpui::test]
async fn the_accounts_models_follow_this_computer_and_new_machines_get_them(
    cx: &mut TestAppContext,
) {
    let account = FakeAccount::default();
    cx.update(crate::init_for_test);
    let clients = cx.update(|cx| {
        let clients = [
            (MachineId::Local, "mac"),
            (MachineId::Remote(1), "devbox"),
            (MachineId::Remote(2), "studio"),
        ]
        .map(|(id, name)| {
            let client = ServerClient::new_for_test(id, name.into(), cx);
            client.update(cx, |client, _| client.set_machine_id(Some(name.into())));
            client
        });
        crate::machines::init_for_test(clients.to_vec(), cx);
        clients
    });
    let [mac, devbox, studio] = clients;
    let store = account.connect(cx);
    store
        .update(cx, |store, cx| {
            store.register("alice".into(), "password".into(), "invite".into(), true, cx)
        })
        .await
        .expect("an account");
    cx.run_until_parked();
    let accounts = |cx: &TestAppContext| {
        store.read_with(cx, |store, _| {
            store
                .held_vault_for_test()
                .expect("the account's vault")
                .agent_defaults
                .as_ref()
                .map(|defaults| defaults.model_preferences.clone())
                .unwrap_or_default()
        })
    };
    // Sooner than the minute's look.
    let debounce = Duration::from_secs(3);
    let ours = models(&[("claude", "haiku")]);
    set(&mac, ours.clone(), cx);
    cx.executor().advance_clock(debounce);
    cx.run_until_parked();
    assert_eq!(accounts(cx), ours);

    let ours = models(&[("claude", "haiku"), ("codex", "mini")]);
    set(&mac, ours.clone(), cx);
    store.update(cx, |store, cx| store.sync_now(cx));
    cx.run_until_parked();
    cx.executor().advance_clock(debounce);
    cx.run_until_parked();
    assert_eq!(accounts(cx), ours);

    // Another device synced since, as this app wasn't running.
    account.lock().revision += 1;
    let session = store.read_with(cx, |store, _| store.kept_session_for_test());
    store.update(cx, |store, cx| store.start_with_for_test(session, cx));
    store.update(cx, |store, cx| store.sync_now(cx));
    cx.run_until_parked();
    assert_eq!(accounts(cx), ours);

    let given = |client: &Entity<ServerClient>, cx: &TestAppContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter_map(|request| match request {
                    Request::SetModelPreferences(models) => Some(models),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    };
    devbox.update(cx, |client, cx| client.set_online_for_test(cx));
    cx.run_until_parked();
    set(&devbox, models(&[("claude", "opus")]), cx);
    assert_eq!(given(&devbox, cx), []);
    set(&studio, models(&[]), cx);
    assert_eq!(given(&studio, cx), [ours]);

    // In a browser another machine may come first: its models are no change to these.
    cx.update(|cx| crate::machines::init_for_test(vec![studio.clone()], cx));
    set(&studio, models(&[("devin", "swe")]), cx);
    store.update(cx, |store, cx| store.sync_now(cx));
    cx.run_until_parked();
    cx.executor().advance_clock(debounce);
    cx.run_until_parked();
    assert_eq!(
        accounts(cx),
        models(&[("claude", "haiku"), ("codex", "mini"), ("devin", "swe")])
    );
}
