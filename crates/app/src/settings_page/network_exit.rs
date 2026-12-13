//! An account's Network exit (design/account-sync, topics 4 A, 6 B and 11 A): a row on every
//! account's card, a dropdown of Direct (this machine) and each of your other machines, those
//! whose Agent HTTPS exit is off marked "Exit off". Picking one asks that machine's server for
//! a credential for this machine ([`NetworkRequest::GrantExit`]) and gives it to this
//! machine's server with the account ([`Request::SetNetworkExit`]): servers don't talk to each
//! other, the app talks to both. A machine whose exit is off asks first, and Turn On turns it
//! on there. While the exit can't be reached, the row says so in red.

use agentz_protocol::Request;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::https_exit::NetworkExit;
use agentz_protocol::network::{NetworkRequest, NetworkResponse};
use anyhow::{Context as _, anyhow};
use gpui::{AnyElement, Context, Entity, Window};
use ui::{ContextMenu, DropdownMenu, prelude::*};
use util::ResultExt as _;

use super::account_entries::account_selector;
use super::rows::on_page;
use super::{AVATAR_SIZE, SettingsPage, SettingsPageEvent};
use crate::confirm_dialog::ConfirmRequest;
use crate::machines::MachineId;
use crate::server_client::ServerClient;
use crate::settings_page::rows::SettingsSelect as _;

/// A machine the account could exit through, as the menu lists it.
struct ExitChoice {
    machine: MachineId,
    label: SharedString,
    machine_id: Option<String>,
    exit_on: bool,
    online: bool,
}

impl SettingsPage {
    /// The card's Network exit row, under its limits.
    pub(super) fn render_network_exit(
        &self,
        account: AccountId,
        current: Option<&NetworkExit>,
        exit_error: Option<&str>,
        agent_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selector = account_selector(Some(account));
        let here = self.machines.read(cx).label(self.agents_machine, cx);
        let choices = self.exit_choices(cx);
        let current_machine = current.and_then(|exit| {
            choices
                .iter()
                .find(|choice| choice.machine_id.as_deref() == Some(exit.machine_id.as_str()))
        });
        let label: SharedString = match (current, current_machine) {
            (None, _) => format!("Direct ({here})").into(),
            (Some(_), Some(choice)) => choice.label.clone(),
            (Some(exit), None) => exit.machine_name.clone().into(),
        };
        let current_id = current.map(|exit| exit.machine_id.clone());
        let page = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, {
            let selector = selector.clone();
            move |mut menu, _, _| {
                let direct_selector = format!("network-exit-{selector}-direct");
                let direct_name: SharedString = format!("Direct ({here})").into();
                let is_direct = current_id.is_none();
                menu = menu.custom_entry(
                    move |_, _| {
                        let selector = direct_selector.clone();
                        div()
                            .w(px(250.))
                            .debug_selector(move || selector)
                            .child(render_exit_entry(
                                IconName::Public,
                                direct_name.clone(),
                                is_direct,
                                None,
                            ))
                            .into_any_element()
                    },
                    on_page(&page, move |page, _, cx| {
                        page.set_network_exit(account, None, cx)
                    }),
                );
                for choice in choices {
                    let entry_selector =
                        format!("network-exit-{selector}-{}", choice.machine.slug());
                    let checked = choice.machine_id.is_some() && choice.machine_id == current_id;
                    let hint = if !choice.online {
                        Some("Offline")
                    } else if !choice.exit_on {
                        Some("Exit off")
                    } else {
                        None
                    };
                    let usable = choice.online && choice.machine_id.is_some();
                    let machine = choice.machine;
                    let entry = move |_: &mut Window, _: &mut App| {
                        let selector = entry_selector.clone();
                        div()
                            .w(px(250.))
                            .debug_selector(move || selector)
                            .child(render_exit_entry(
                                IconName::Server,
                                choice.label.clone(),
                                checked,
                                hint,
                            ))
                            .into_any_element()
                    };
                    menu = if usable {
                        menu.custom_entry(
                            entry,
                            on_page(&page, move |page, _, cx| {
                                page.pick_network_exit(account, machine, cx)
                            }),
                        )
                    } else {
                        menu.custom_row(entry)
                    };
                }
                menu.separator().custom_row(|_, _| {
                    div()
                        .w(px(250.))
                        .px_1()
                        .child(
                            Label::new("Machines with Agent HTTPS Exit on in their Sharing.")
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        )
                        .into_any_element()
                })
            }
        });
        let id = format!("network-exit-{selector}");
        let icon = if current.is_some() {
            IconName::Server
        } else {
            IconName::Public
        };
        let description = format!(
            "Where {agent_name}’s requests leave from. git, npm and the rest always go direct."
        );
        h_flex()
            .pl(px(16.) + AVATAR_SIZE + px(12.))
            .pr_4()
            .py(px(4.))
            .gap_6()
            .justify_between()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new("Network exit").size(LabelSize::Small))
                    .child(
                        Label::new(description)
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                    .children(exit_error.map(|error| {
                        div()
                            .debug_selector({
                                let selector = selector.clone();
                                move || format!("network-exit-error-{selector}")
                            })
                            .child(
                                Label::new(error.to_string())
                                    .size(LabelSize::XSmall)
                                    .color(Color::Error),
                            )
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .debug_selector({
                        let id = id.clone();
                        move || id
                    })
                    .child(
                        DropdownMenu::new_with_element(
                            SharedString::from(id),
                            h_flex()
                                .gap_1p5()
                                .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
                                .child(Label::new(label))
                                .into_any_element(),
                            menu,
                        )
                        .settings_select(),
                    ),
            )
            .into_any_element()
    }

    /// The exit's machine as the app names it, else as its server did.
    pub(super) fn exit_machine_label(&self, exit: &NetworkExit, cx: &App) -> SharedString {
        self.exit_choices(cx)
            .into_iter()
            .find(|choice| choice.machine_id.as_deref() == Some(exit.machine_id.as_str()))
            .map_or_else(|| exit.machine_name.clone().into(), |choice| choice.label)
    }

    /// Your other machines, in the order they're listed.
    fn exit_choices(&self, cx: &App) -> Vec<ExitChoice> {
        let machines = self.machines.read(cx);
        machines
            .clients()
            .iter()
            .map(|client| client.read(cx))
            .filter(|client| client.machine() != self.agents_machine)
            .map(|client| ExitChoice {
                machine: client.machine(),
                label: client.label().clone(),
                machine_id: client.machine_id(),
                exit_on: client.https_exit(),
                online: client.is_online(),
            })
            .collect()
    }

    /// A machine picked: through it at once if its exit is on, else after asking.
    fn pick_network_exit(
        &mut self,
        account: AccountId,
        machine: MachineId,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.machines.read(cx).client(machine, cx) else {
            return;
        };
        if source.read(cx).https_exit() {
            self.set_network_exit(account, Some(source), cx);
            return;
        }
        let name = source.read(cx).label().to_string();
        let page = cx.weak_entity();
        let request = ConfirmRequest::turn_on_https_exit(&name, move |_, cx| {
            let source = source.clone();
            page.update(cx, |page, cx| {
                page.turn_on_exit_then_set(account, source, cx)
            })
            .log_err();
        });
        cx.emit(SettingsPageEvent::Confirm(request));
    }

    /// Turn On: the exit's switch on that machine, then the account through it.
    fn turn_on_exit_then_set(
        &mut self,
        account: AccountId,
        source: Entity<ServerClient>,
        cx: &mut Context<Self>,
    ) {
        let status = source.read(cx).network_request(NetworkRequest::Status, cx);
        let name = source.read(cx).label().clone();
        cx.spawn(async move |this, cx| {
            let turned_on = async {
                let NetworkResponse::Status(status) = status.await? else {
                    return Err(anyhow!("{name} didn't say how it's reached"));
                };
                let mut settings = status.settings;
                settings.https_exit = true;
                let set = cx.update(|cx| {
                    source
                        .read(cx)
                        .network_request(NetworkRequest::Set(settings), cx)
                });
                let NetworkResponse::Status(status) = set.await? else {
                    return Err(anyhow!("{name} didn't say how it's reached"));
                };
                anyhow::ensure!(
                    !status.exit.listening.is_empty(),
                    "{}",
                    status.exit.error.unwrap_or_else(|| format!(
                        "Turn on This network or Tailscale in {name}’s Sharing first."
                    ))
                );
                Ok(())
            }
            .await;
            this.update(cx, |this, cx| match turned_on {
                Ok(()) => this.set_network_exit(account, Some(source), cx),
                Err(error) => this.show_network_exit_error(&error, cx),
            })
            .log_err();
        })
        .detach();
    }

    /// Sets the account's exit: Direct with `None`, else through `source`, with the credential
    /// its server grants this machine.
    fn set_network_exit(
        &mut self,
        account: AccountId,
        source: Option<Entity<ServerClient>>,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let agent_id = panel.agent_id.clone();
        let Some(source) = source else {
            let request = Request::SetNetworkExit {
                agent_id,
                account,
                exit: None,
            };
            self.send_account_request(request, "Couldn't change the Network exit", cx);
            return;
        };
        let target = self.agents_client(cx);
        let (machine_id, name) = {
            let target = target.read(cx);
            (target.machine_id(), target.label().to_string())
        };
        let Some(machine_id) = machine_id else {
            self.show_network_exit_error(&anyhow!("{name} isn't connected."), cx);
            return;
        };
        let granted = source
            .read(cx)
            .network_request(NetworkRequest::GrantExit { machine_id, name }, cx);
        cx.spawn(async move |this, cx| {
            let set = async {
                let NetworkResponse::ExitGrant(grant) = granted.await? else {
                    return Err(anyhow!("expected the exit's credential"));
                };
                let response = cx.update(|cx| {
                    target.read(cx).request(Request::SetNetworkExit {
                        agent_id,
                        account,
                        exit: Some(grant),
                    })
                });
                response.await.context("setting the account's exit")?;
                anyhow::Ok(())
            }
            .await;
            if let Err(error) = set {
                this.update(cx, |this, cx| this.show_network_exit_error(&error, cx))
                    .log_err();
            }
        })
        .detach();
    }

    fn show_network_exit_error(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        if let Some(panel) = self.agent_panel_mut() {
            panel.account_error =
                Some(format!("Couldn't change the Network exit: {error:#}").into());
            cx.notify();
        }
    }
}

fn render_exit_entry(
    icon: IconName,
    name: SharedString,
    checked: bool,
    hint: Option<&'static str>,
) -> AnyElement {
    h_flex()
        .gap_1p5()
        .child(div().w(px(14.)).flex_none().when(checked, |slot| {
            slot.child(Icon::new(IconName::Check).size(IconSize::XSmall))
        }))
        .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Label::new(name).color(if hint.is_some() {
                    Color::Muted
                } else {
                    Color::Default
                })),
        )
        .children(hint.map(|hint| {
            Label::new(hint)
                .size(LabelSize::XSmall)
                .color(Color::Placeholder)
        }))
        .into_any_element()
}
