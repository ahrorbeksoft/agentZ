//! A paused account (design/upstream-features topic 10) in a thread: the composer's gauge and
//! the panel's usage leave it out, and the agent picker offers it only to a thread already on
//! it.

use agentz_protocol::accounts::{AccountChange, AccountStatus, StatusRead};

use super::*;
use crate::agent_view::agent_picker::PickerFor;

#[gpui::test]
fn a_paused_account_is_left_out_of_the_gauge_and_the_picker(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let mock = AgentId::new("mock");
    let now = crate::clock::now();
    let hour = Duration::from_secs(60 * 60);
    let read = StatusRead {
        status: AccountStatus {
            windows: vec![LimitWindow {
                label: "5-hour".into(),
                used_percent: 40.,
                resets_at: Some(now + 2 * hour),
                length: Some(5 * hour),
            }],
            ..AccountStatus::default()
        },
        read_at: now,
    };
    let mut accounts = first_account(Some(read.clone()));
    let side = accounts.add();
    let spare = accounts.add();
    for id in [side, spare] {
        if let Some(account) = accounts.account_mut(id) {
            account.logged_in = Some(true);
            account.status = Some(read.clone());
        }
    }
    accounts
        .change(Some(side), AccountChange::SetPaused(true))
        .expect("pause");
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock")], cx));
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), accounts.clone())].into(), cx)
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx)
    });
    cx.run_until_parked();

    let picked_accounts = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.model_picker_targets(PickerFor::SentThread, cx)
                .into_iter()
                .filter(|target| target.agent_id == mock)
                .map(|target| target.account)
                .collect::<Vec<_>>()
        })
    };
    let gauged = |cx: &mut VisualTestContext| view.read_with(cx, |view, cx| view.gauged_window(cx));

    // On an account that's on, the paused one isn't offered.
    assert!(gauged(cx).is_some());
    assert!(cx.debug_bounds("panel-usage").is_some());
    assert_eq!(picked_accounts(cx), vec![Some(AccountId(1)), Some(spare)]);

    // A thread already on it keeps it, and its row, but its usage isn't shown.
    let store = view.read_with(cx, |view, _| view.store.clone());
    let mut on_side = snapshot(None);
    on_side.threads[1].account = Some(side);
    store.update(cx, |store, cx| store.set_snapshot(on_side, cx));
    cx.run_until_parked();
    assert_eq!(gauged(cx), None);
    assert!(cx.debug_bounds("panel-usage").is_none());
    assert_eq!(
        picked_accounts(cx),
        vec![Some(AccountId(1)), Some(side), Some(spare)]
    );
}
