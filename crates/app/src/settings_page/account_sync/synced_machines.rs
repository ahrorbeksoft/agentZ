//! Settings › Sharing's “Your machines using this Mac” (design/account-sync, topic 5 A), its
//! synced-accounts part: each machine the shown machine's accounts are synced to, with those
//! accounts and when it last synced, and Revoke, which stops syncing them there and deletes
//! their login on that machine. (The machines going through its HTTPS exit join this list
//! from the exit's side.)

use std::collections::BTreeMap;
use std::time::SystemTime;

use agentz_protocol::Request;
use agentz_protocol::account_sync::AccountSyncRequest;
use gpui::{AnyElement, Context, Entity};
use ui::prelude::*;

use super::{connected_client, machine_label};
use crate::server_client::ServerClient;
use crate::settings_page::{SettingsPage, render_section};
use crate::sidebar::format_relative_time;

/// A machine the accounts are synced to.
struct SyncedMachine {
    label: SharedString,
    /// “Claude Agent dana@northwind.dev (synced)”, one per account.
    accounts: Vec<String>,
    last_synced: Option<SystemTime>,
}

impl SettingsPage {
    /// `None` while no account of the machine is synced anywhere.
    pub(in crate::settings_page) fn render_synced_machines(
        &self,
        client: &Entity<ServerClient>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let mut machines: BTreeMap<String, SyncedMachine> = BTreeMap::new();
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
                    let machine = machines
                        .entry(target.machine_id.clone())
                        .or_insert_with(|| SyncedMachine {
                            label: machine_label(&target.machine_id, &target.machine_name, cx),
                            accounts: Vec::new(),
                            last_synced: None,
                        });
                    machine
                        .accounts
                        .push(format!("{agent_name} {name} (synced)"));
                    machine.last_synced = machine.last_synced.max(target.last_synced);
                }
            }
        }
        if machines.is_empty() {
            return None;
        }
        let now = crate::clock::now();
        let rows = machines
            .into_iter()
            .enumerate()
            .map(|(index, (machine_id, machine))| {
                let mut line = machine.accounts.join(" · ");
                if let Some(at) = machine.last_synced {
                    line.push_str(&match format_relative_time(at, now).as_str() {
                        "now" => " · synced just now".to_string(),
                        ago => format!(" · synced {ago} ago"),
                    });
                }
                let client = client.clone();
                h_flex()
                    .debug_selector(move || format!("sharing-synced-machine-{index}"))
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
                                    .child(Label::new(machine.label)),
                            )
                            .child(Label::new(line).size(LabelSize::Small).color(Color::Muted)),
                    )
                    .child(
                        div()
                            .debug_selector(move || format!("sharing-synced-revoke-{index}"))
                            .child(
                                Button::new(("sharing-synced-revoke", index), "Revoke")
                                    .style(ButtonStyle::Subtle)
                                    .label_size(LabelSize::Small)
                                    .on_click(move |_, _, cx| {
                                        revoke_machine(&client, &machine_id, cx)
                                    }),
                            ),
                    )
                    .into_any_element()
            })
            .collect();
        // “this Mac” on its own page, else the machine's name.
        let label = self.machines.read(cx).label(self.agents_machine, cx);
        let title = format!(
            "Your machines using {}",
            label.replacen("This ", "this ", 1)
        );
        Some(render_section(title, rows, cx))
    }
}

/// Stops syncing every account to the machine, which deletes their logins there: at once
/// while the app has that machine, else at its next pull, which is refused.
fn revoke_machine(source: &Entity<ServerClient>, machine_id: &str, cx: &mut gpui::App) {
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
    source.read(cx).send(
        Request::AccountSync(AccountSyncRequest::RevokeMachine {
            machine_id: machine_id.to_string(),
        }),
        cx,
    );
}
