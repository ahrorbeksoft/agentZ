//! A provider's machine in its group: t3code's `EnvironmentRow`, with its state, the change it
//! most likely needs, a menu with the rest, and its switch. Apart because it's the group's
//! largest piece.

use agentz_protocol::cloud::{CloudMachine, Provider, ProviderState};
use gpui::{AnyElement, Context, SharedString};
use ui::{ContextMenu, ContextMenuEntry, PopoverMenu, Switch, ToggleState, Tooltip, prelude::*};

use super::super::cloud_machine_page::MachineTab;
use super::super::{SettingsPage, connection_line, on_page};
use super::{MARK_SIZE, lifecycle_icon};
use crate::app_settings::MachineProfile;
use crate::cloud_machines::{
    MainAction, change_label, charges, lifecycle_label, main_action, other_changes, provider_icon,
    size_summary, state_color, state_label,
};
use crate::controls::{copy_to_clipboard, icon_tile, status_badge};
use crate::machines::MachineId;

impl SettingsPage {
    /// t3code's `EnvironmentRow` for a provider's machine (topic 6 B): its provider's mark, its
    /// name over what it is and how its connection is doing, then a badge with its provider's
    /// state, the one change it most likely needs, a menu with the rest, and its switch. A
    /// machine not saved in agentZ is switched off; switching it on saves it (topic 10 B).
    pub(super) fn render_cloud_row(
        &self,
        provider: Provider,
        state: Option<&ProviderState>,
        machine: Option<&CloudMachine>,
        profile: Option<&MachineProfile>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let description = provider.description();
        let Some(machine_id) = machine.map(|machine| machine.id.clone()).or_else(|| {
            profile
                .and_then(|profile| profile.cloud.as_ref())
                .map(|link| link.machine.clone())
        }) else {
            return gpui::Empty.into_any_element();
        };
        let id_suffix = format!("{}-{machine_id}", description.program);
        let element_id = |action: &str| SharedString::from(format!("cloud-{action}-{id_suffix}"));
        let machine_name = machine.map_or(machine_id.clone(), |machine| machine.name.clone());
        let label: SharedString = profile
            .map(MachineProfile::display_label)
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| machine_name.clone())
            .into();
        let client = profile.and_then(|profile| {
            self.machines
                .read(cx)
                .client(MachineId::Remote(profile.id), cx)
        });
        let connection = client.as_ref().map(|client| connection_line(client, cx));
        let changing = state
            .and_then(|state| {
                state
                    .changing
                    .iter()
                    .find(|changing| changing.machine == machine_id)
            })
            .map(|changing| changing.change);
        let can_change =
            changing.is_none() && state.is_some_and(|state| state.status.is_signed_in());

        let summary = match machine {
            Some(machine) => {
                Some(size_summary(&machine.size)).filter(|summary| !summary.is_empty())
            }
            None => state
                .filter(|state| state.status.is_signed_in() && state.error.is_none())
                .map(|_| format!("{} doesn't list it anymore", description.name)),
        };
        let is_error = connection.as_ref().is_some_and(|line| line.is_error);
        let subtitle = [
            summary,
            connection.as_ref().and_then(|line| line.status.clone()),
            connection
                .as_ref()
                .and_then(|line| line.server_version.clone()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        let hint = connection.and_then(|line| line.hint);
        let machine_error = machine.and_then(|machine| machine.error.clone());

        let badge = match (changing, machine) {
            (Some(change), _) => Some(status_badge(change_label(change), Color::Accent.color(cx))),
            (None, Some(machine)) => Some(status_badge(
                state_label(&machine.state).to_string(),
                state_color(&machine.state).color(cx),
            )),
            (None, None) => None,
        };
        let main_button = machine
            .filter(|_| can_change)
            .and_then(|machine| main_action(provider, &machine.state))
            .map(|action| match action {
                MainAction::Change(change) => {
                    let machine_id = machine_id.clone();
                    let label = label.clone();
                    Button::new(element_id("main"), lifecycle_label(change))
                        .style(ButtonStyle::Outlined)
                        .label_size(LabelSize::Small)
                        .when_some(charges(provider, change), |button, charge| {
                            button.tooltip(Tooltip::text(format!("It costs {charge}.")))
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.change_cloud_machine(
                                provider,
                                machine_id.clone(),
                                label.clone(),
                                change,
                                window,
                                cx,
                            )
                        }))
                }
                MainAction::AddCredit(url) => Button::new(element_id("add-credit"), "Add Credit")
                    .style(ButtonStyle::Outlined)
                    .label_size(LabelSize::Small)
                    .end_icon(
                        Icon::new(IconName::ArrowUpRight)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .on_click(move |_, _, cx| cx.open_url(url)),
            });
        let update_button = client
            .filter(|client| client.read(cx).is_online() && client.read(cx).is_outdated())
            .map(|client| {
                IconButton::new(element_id("update"), IconName::CircleArrowUp)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .tooltip(Tooltip::text("Update Server"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.update_server(client.clone(), window, cx)
                    }))
            });

        let menu = {
            let page = cx.weak_entity();
            let changes = machine
                .filter(|_| can_change)
                .map(|machine| other_changes(provider, &machine.state))
                .unwrap_or_default();
            let ssh_command = match profile
                .map(|profile| profile.target.as_str())
                .filter(|target| !target.is_empty())
            {
                Some(target) => format!("ssh {target}"),
                None => format!("{} ssh {machine_name}", description.program),
            };
            let removable = profile.map(|profile| {
                // Deleting it needs the provider to list it, by the name it has there.
                let deletable = machine
                    .filter(|_| can_change)
                    .map(|machine| (machine.id.clone(), machine.name.clone()));
                (profile.id, label.clone(), deletable)
            });
            let machine_id = machine_id.clone();
            let label = label.clone();
            let capabilities = &description.capabilities;
            let is_listed = machine.is_some();
            PopoverMenu::new(element_id("menu"))
                .menu(move |window, cx| {
                    let page = page.clone();
                    let changes = changes.clone();
                    let ssh_command = ssh_command.clone();
                    let removable = removable.clone();
                    let machine_id = machine_id.clone();
                    let label = label.clone();
                    Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                        let has_changes = !changes.is_empty();
                        for change in changes {
                            let machine_id = machine_id.clone();
                            let label = label.clone();
                            menu = menu.item(
                                ContextMenuEntry::new(lifecycle_label(change))
                                    .icon(lifecycle_icon(change))
                                    .icon_color(Color::Muted)
                                    .handler(on_page(&page, move |page, window, cx| {
                                        page.change_cloud_machine(
                                            provider,
                                            machine_id.clone(),
                                            label.clone(),
                                            change,
                                            window,
                                            cx,
                                        )
                                    })),
                            );
                        }
                        if has_changes {
                            menu = menu.separator();
                        }

                        menu = menu.item(
                            ContextMenuEntry::new("Copy SSH Command")
                                .icon(IconName::Copy)
                                .icon_color(Color::Muted)
                                .handler(move |_, cx| copy_to_clipboard(&ssh_command, cx)),
                        );

                        let pages = [
                            (
                                capabilities.ssh_keys,
                                "SSH Keys…",
                                IconName::Lock,
                                MachineTab::SshKeys,
                            ),
                            (
                                true,
                                "Machine Settings…",
                                IconName::Settings,
                                MachineTab::Overview,
                            ),
                        ];
                        for (has, title, icon, tab) in pages {
                            if !has || !is_listed {
                                continue;
                            }
                            // Its settings go with Remove….
                            if tab == MachineTab::Overview {
                                menu = menu.separator();
                            }
                            let machine_id = machine_id.clone();
                            menu = menu.item(
                                ContextMenuEntry::new(title)
                                    .icon(icon)
                                    .icon_color(Color::Muted)
                                    .handler(on_page(&page, move |page, _, cx| {
                                        page.open_machine_page(
                                            provider,
                                            machine_id.clone(),
                                            tab,
                                            cx,
                                        )
                                    })),
                            );
                        }
                        if let Some((id, name, deletable)) = removable {
                            if !is_listed {
                                menu = menu.separator();
                            }
                            menu = menu.item(
                                ContextMenuEntry::new("Remove…")
                                    .icon(IconName::Trash)
                                    .icon_color(Color::Muted)
                                    .handler(on_page(&page, move |page, _, cx| {
                                        page.confirm_remove_cloud_machine(
                                            provider,
                                            id,
                                            name.clone(),
                                            deletable.clone(),
                                            cx,
                                        )
                                    })),
                            );
                        }
                        menu
                    }))
                })
                .trigger_with_tooltip(
                    IconButton::new(element_id("menu-trigger"), IconName::Ellipsis)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted),
                    Tooltip::text("More"),
                )
                .anchor(gpui::Anchor::TopRight)
                .offset(gpui::point(px(0.), px(4.)))
        };

        let open_page = machine.map(|_| {
            let machine_id = machine_id.clone();
            cx.listener(move |this, _, _, cx| {
                this.open_machine_page(provider, machine_id.clone(), MachineTab::Overview, cx)
            })
        });
        let is_enabled = profile.is_some_and(|profile| profile.enabled);
        let switch = match profile {
            Some(profile) => {
                let id = profile.id;
                Switch::new(element_id("switch"), is_enabled.into()).on_click(cx.listener(
                    move |this, state: &ToggleState, _, cx| {
                        let enabled = *state == ToggleState::Selected;
                        this.update_machine(id, |profile| profile.enabled = enabled, cx)
                    },
                ))
            }
            None => {
                let name = machine_name;
                Switch::new(element_id("switch"), ToggleState::Unselected).on_click(cx.listener(
                    move |this, state: &ToggleState, _, cx| {
                        if *state == ToggleState::Selected {
                            this.save_cloud_machine(provider, &machine_id, &name, cx);
                        }
                    },
                ))
            }
        };
        let switch = div()
            .id(element_id("switch-tooltip"))
            .debug_selector(|| format!("cloud-switch-{id_suffix}"))
            .tooltip(Tooltip::text(if is_enabled {
                "Switch Off"
            } else {
                "Switch On"
            }))
            .child(switch);

        h_flex()
            .debug_selector(|| format!("cloud-row-{id_suffix}"))
            .px_4()
            .py_2p5()
            .gap_3()
            .when(!is_enabled, |row| row.opacity(0.6))
            .child(
                // Its mark and name open its page (topic 7 A); its buttons stay theirs.
                h_flex()
                    .id(element_id("open"))
                    .debug_selector(|| format!("cloud-open-{id_suffix}"))
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .when_some(open_page, |area, open_page| {
                        area.cursor_pointer().on_click(open_page)
                    })
                    .child(icon_tile(
                        Icon::new(provider_icon(provider)).color(Color::Muted),
                        MARK_SIZE,
                        cx,
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(label).truncate())
                            .when(!subtitle.is_empty(), |column| {
                                column.child(
                                    Label::new(subtitle)
                                        .size(LabelSize::Small)
                                        .color(if is_error { Color::Error } else { Color::Muted })
                                        .truncate(),
                                )
                            })
                            .children(machine_error.map(|error| {
                                Label::new(error).size(LabelSize::Small).color(Color::Error)
                            }))
                            .children(hint.map(|hint| {
                                Label::new(hint).size(LabelSize::Small).color(Color::Muted)
                            })),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .children(badge.map(|badge| div().mr_1().child(badge)))
                    .children(main_button.map(|button| {
                        div()
                            .debug_selector(|| format!("cloud-main-{id_suffix}"))
                            .child(button)
                    }))
                    .children(update_button)
                    .child(menu)
                    .child(switch),
            )
            .into_any_element()
    }
}
