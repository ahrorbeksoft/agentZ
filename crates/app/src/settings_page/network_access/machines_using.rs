//! Settings › Sharing's “Your machines using this Mac” (design/account-sync, topic 5 A): one
//! list of the machines using the shown one, each with the accounts synced to it and those
//! going out through its Agent HTTPS exit, and when it last did either. Revoke stops syncing
//! those accounts there, deletes their login on that machine, and closes the exit to it.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentz_protocol::Request;
use agentz_protocol::account_sync::AccountSyncRequest;
use agentz_protocol::network::NetworkStatus;
use gpui::{AnyElement, App, Context, Entity, WeakEntity};
use ui::prelude::*;
use util::ResultExt as _;

use crate::server_client::ServerClient;
use crate::settings_page::SettingsPage;
use crate::settings_page::account_sync::{connected_client, machine_label};
use crate::settings_page::rows::render_section;
use crate::sidebar::format_relative_time;

/// A machine using this one, as its line says.
#[derive(Debug, Default, PartialEq)]
pub(super) struct UsingMachine {
    pub label: SharedString,
    /// “Claude Agent dana@northwind.dev (synced)”, “Claude Agent · Work (exits here)”.
    pub accounts: Vec<String>,
    pub last_synced: Option<SystemTime>,
    pub last_used: Option<SystemTime>,
}

impl UsingMachine {
    fn last(&self) -> Option<SystemTime> {
        self.last_synced.max(self.last_used)
    }

    /// “Claude Agent dana (synced) · Claude Agent · Work (exits here) · used 2m ago”, with
    /// whichever it did last; “Not used yet” for a machine given the exit that never used it.
    pub(super) fn line(&self, now: SystemTime) -> String {
        let ago = |at| match format_relative_time(at, now).as_str() {
            "now" => "just now".to_string(),
            ago => format!("{ago} ago"),
        };
        let when = match (self.last_synced, self.last_used) {
            (Some(synced), Some(used)) if used > synced => format!("used {}", ago(used)),
            (Some(synced), _) => format!("synced {}", ago(synced)),
            (None, Some(used)) => format!("used {}", ago(used)),
            (None, None) if self.accounts.is_empty() => "Not used yet".to_string(),
            (None, None) => String::new(),
        };
        self.accounts
            .iter()
            .cloned()
            .chain((!when.is_empty()).then_some(when))
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// The machines the shown machine's accounts are synced to and those its exit lets out, by
/// their server's id, the most recent first.
pub(super) fn machines_using(
    client: &Entity<ServerClient>,
    status: &NetworkStatus,
    cx: &App,
) -> Vec<(String, UsingMachine)> {
    let mut machines: BTreeMap<String, UsingMachine> = BTreeMap::new();
    let registry = client.read(cx).registry().clone();
    for (agent_id, accounts) in client.read(cx).all_accounts() {
        let agent_name = registry
            .read(cx)
            .agent(agent_id)
            .map_or_else(|| agent_id.0.to_string(), |agent| agent.name().to_string());
        for account in &accounts.accounts {
            let name = accounts
                .name(Some(account.id))
                .unwrap_or_else(|| format!("account {}", account.id));
            for target in &account.sync_targets {
                let machine = machines.entry(target.machine_id.clone()).or_default();
                if machine.label.is_empty() {
                    machine.label = machine_label(&target.machine_id, &target.machine_name, cx);
                }
                machine
                    .accounts
                    .push(format!("{agent_name} {name} (synced)"));
                machine.last_synced = machine.last_synced.max(target.last_synced);
            }
        }
    }
    for exit_machine in &status.exit.machines {
        let machine = machines.entry(exit_machine.machine_id.clone()).or_default();
        if machine.label.is_empty() {
            machine.label = machine_label(&exit_machine.machine_id, &exit_machine.name, cx);
        }
        machine.accounts.extend(
            exit_machine
                .accounts
                .iter()
                .map(|account| format!("{} (exits here)", account.label)),
        );
        machine.last_used = exit_machine
            .last_used
            .map(|at| UNIX_EPOCH + Duration::from_millis(at));
    }
    let mut machines: Vec<(String, UsingMachine)> = machines.into_iter().collect();
    machines.sort_by(|(_, a), (_, b)| b.last().cmp(&a.last()).then(a.label.cmp(&b.label)));
    machines
}

impl SettingsPage {
    /// `None` while no machine uses this one and its exit is off.
    pub(super) fn render_machines_using(
        &self,
        client: &Entity<ServerClient>,
        status: &NetworkStatus,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let machines = machines_using(client, status, cx);
        if machines.is_empty() && !status.settings.https_exit {
            return None;
        }
        let rows = if machines.is_empty() {
            vec![
                h_flex()
                    .px_4()
                    .py_3()
                    .child(
                        Label::new(
                            "No machines yet. Sync an account to one, or pick this one as an \
                             account’s Network exit.",
                        )
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                    )
                    .into_any_element(),
            ]
        } else {
            let now = crate::clock::now();
            let page = cx.weak_entity();
            machines
                .into_iter()
                .enumerate()
                .map(|(index, (machine_id, machine))| {
                    render_machine(&page, client, index, machine_id, &machine, now)
                })
                .collect()
        };
        // “this Mac” on its own page, else the machine's name.
        let label = self.machines.read(cx).label(self.agents_machine, cx);
        let title = format!(
            "Your machines using {}",
            label.replacen("This ", "this ", 1)
        );
        Some(render_section(title, rows, cx))
    }
}

fn render_machine(
    page: &WeakEntity<SettingsPage>,
    client: &Entity<ServerClient>,
    index: usize,
    machine_id: String,
    machine: &UsingMachine,
    now: SystemTime,
) -> AnyElement {
    let (page, client) = (page.clone(), client.clone());
    h_flex()
        .debug_selector(move || format!("sharing-machine-{index}"))
        .px_4()
        .py(px(9.))
        .gap_6()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(
                    h_flex()
                        .gap_1p5()
                        .child(
                            Icon::new(IconName::Server)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(Label::new(machine.label.clone())),
                )
                .child(
                    Label::new(machine.line(now))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
        )
        .child(
            div()
                .debug_selector(move || format!("sharing-machine-revoke-{index}"))
                .child(
                    Button::new(("sharing-machine-revoke", index), "Revoke")
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::Small)
                        .on_click(move |_, _, cx| revoke_machine(&page, &client, &machine_id, cx)),
                ),
        )
        .into_any_element()
}

/// Revoke: the machine's synced logins go at once while the app has it (else at its next
/// pull, which is refused), and the source stops syncing to it and closes its exit to it.
fn revoke_machine(
    page: &WeakEntity<SettingsPage>,
    source: &Entity<ServerClient>,
    machine_id: &str,
    cx: &mut App,
) {
    if let Some(source_id) = source.read(cx).machine_id()
        && let Some(target) = connected_client(machine_id, cx)
    {
        target.read(cx).send(
            Request::AccountSync(AccountSyncRequest::SourceStopped {
                machine_id: source_id,
                agent_id: None,
                account: None,
            }),
            cx,
        );
    }
    let revoked =
        source
            .read(cx)
            .request(Request::AccountSync(AccountSyncRequest::RevokeMachine {
                machine_id: machine_id.to_string(),
            }));
    let page = page.clone();
    cx.spawn(async move |cx| {
        let error = revoked.await.err();
        page.update(cx, |page, cx| {
            page.sharing_page.error = error.map(|error| format!("{error:#}").into());
            cx.notify();
        })
        .log_err();
    })
    .detach();
}
