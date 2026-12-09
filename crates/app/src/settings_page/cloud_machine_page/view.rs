//! What a cloud machine's page draws: the way back, its heading with its state and changes,
//! its tabs, Overview (with when it stops when idle) and SSH Keys. Apart from the page's state
//! and the requests that change it.

use std::time::{Duration, SystemTime};

use agentz_protocol::cloud::{
    CloudMachine, MachineAction, MachineDetails, Provider, ProviderState,
};
use gpui::{AnyElement, Context, FontWeight, SharedString, Window};
use ui::{
    ContextMenu, ContextMenuEntry, DropdownMenu, IconPosition, PopoverMenu, Tooltip, prelude::*,
};

use super::super::cloud_providers::lifecycle_icon;
use super::super::new_cloud_machine::minutes_label;
use super::super::{SettingsPage, on_page, render_row, render_rows, render_section};
use super::{MachinePage, MachineTab};
use crate::cloud_machines::{
    MainAction, balance_left, change_label, dollars, duration_label, lifecycle_label, main_action,
    other_changes, provider_icon, size_summary, state_color, state_label, time_label,
};
use crate::controls::{ActionButton, icon_tile, status_badge};
use crate::machines::Machines;
use crate::settings_page::rows::SettingsSelect as _;

/// "When idle"'s choices, in minutes; zero never stops.
const IDLE_STOPS: [u64; 4] = [30, 60, 240, 0];

impl SettingsPage {
    /// The way back to Machines, as an agent's page has to Agents.
    pub(in super::super) fn render_machine_page_header(
        &self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        h_flex()
            .h(px(28.))
            .child(
                h_flex()
                    .id("machines-back")
                    .debug_selector(|| "machines-back".into())
                    .ml_neg_1p5()
                    .px_1p5()
                    .py_0p5()
                    .gap_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.ghost_element_hover))
                    .on_click(cx.listener(|this, _, _, cx| this.close_machine_page(cx)))
                    .child(
                        Icon::new(IconName::ArrowLeft)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(
                        Label::new("Machines")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
            )
            .into_any_element()
    }

    /// The machine's heading and tabs, what couldn't be read or done, then the open tab.
    pub(in super::super) fn render_machine_page(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(page) = &self.machine_page else {
            return Vec::new();
        };
        let provider = page.provider;
        let name = provider.description().name;
        let cloud = Machines::local(cx).read(cx).cloud().clone();
        let state = cloud.provider(provider);
        let Some(machine) = cloud.machine(provider, &page.machine) else {
            return vec![render_rows(
                vec![render_message(
                    format!("{name} doesn't list it anymore."),
                    Color::Muted,
                )],
                cx,
            )];
        };
        let is_changing = state.is_some_and(|state| {
            state
                .changing
                .iter()
                .any(|changing| changing.machine == machine.id)
        });
        let can_act = !is_changing && state.is_some_and(|state| state.status.is_signed_in());
        let mut sections = vec![
            v_flex()
                .gap(px(22.))
                .child(self.render_machine_heading(page, state, machine, can_act, cx))
                .child(self.render_machine_tabs(page, cx))
                .into_any_element(),
        ];
        if let Some(error) = page.error.clone() {
            sections.push(
                div()
                    .debug_selector(|| "machine-page-errors".into())
                    .child(Label::new(error).size(LabelSize::Small).color(Color::Error))
                    .into_any_element(),
            );
        }
        let details = match &page.details {
            None => {
                sections.push(render_rows(
                    vec![render_message(
                        format!("Reading it from {name}…"),
                        Color::Muted,
                    )],
                    cx,
                ));
                return sections;
            }
            Some(Err(error)) => {
                let retry = Button::new("machine-page-retry", "Try Again")
                    .style(ButtonStyle::Subtle)
                    .label_size(LabelSize::Small)
                    .on_click(cx.listener(|this, _, _, cx| this.read_machine_details(cx)));
                sections.push(render_rows(
                    vec![
                        h_flex()
                            .pr_2()
                            .justify_between()
                            .child(render_message(
                                format!("Couldn't read it from {name}: {error}"),
                                Color::Error,
                            ))
                            .child(retry)
                            .into_any_element(),
                    ],
                    cx,
                ));
                return sections;
            }
            Some(Ok(details)) => details,
        };
        sections.extend(match page.tab {
            MachineTab::Overview => {
                self.render_overview(provider, state, machine, details, can_act, window, cx)
            }
            MachineTab::SshKeys => self.render_ssh_keys(provider, machine, can_act, cx),
        });
        sections
    }

    /// Its mark, its name beside its state, "Proton · 3f1c9a52… · ssh.proton.computer:22021",
    /// the change it most likely needs, and a menu with the other changes and Remove….
    fn render_machine_heading(
        &self,
        page: &MachinePage,
        state: Option<&ProviderState>,
        machine: &CloudMachine,
        can_act: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let provider = page.provider;
        let description = provider.description();
        let label = self.machine_label(provider, &machine.id, cx);
        let changing = state
            .and_then(|state| {
                state
                    .changing
                    .iter()
                    .find(|changing| changing.machine == machine.id)
            })
            .map(|changing| changing.change);
        let badge = match changing {
            Some(change) => status_badge(change_label(change), Color::Accent.color(cx)),
            None => status_badge(
                state_label(&machine.state).to_string(),
                state_color(&machine.state).color(cx),
            ),
        };
        let line = [
            Some(description.name.to_string()),
            (machine.id != machine.name).then(|| machine.id.clone()),
            machine
                .ssh_address
                .as_ref()
                .map(|address| format!("{}:{}", address.host, address.port)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");

        let main = main_action(provider, &machine.state)
            .filter(|_| can_act)
            .map(|action| match action {
                MainAction::Change(change) => {
                    let machine_id = machine.id.clone();
                    let label = label.clone();
                    ActionButton::new("machine-page-main", lifecycle_label(change))
                        .start_icon(Icon::new(lifecycle_icon(change)).size(IconSize::XSmall))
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
                MainAction::AddCredit(url) => ActionButton::new("machine-page-main", "Add Credit")
                    .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
                    .on_click(move |_, _, cx| cx.open_url(url)),
            })
            .map(|button| {
                div()
                    .debug_selector(|| "machine-page-main".into())
                    .child(button)
            });
        let changes = if can_act {
            other_changes(provider, &machine.state)
        } else {
            Vec::new()
        };
        let removable = self
            .app_settings
            .read(cx)
            .settings()
            .cloud_machine(provider, &machine.id)
            .map(|profile| {
                // Deleting it needs the provider to list it, by the name it has there.
                let deletable = can_act.then(|| (machine.id.clone(), machine.name.clone()));
                (profile.id, label.clone(), deletable)
            });
        let menu = (!changes.is_empty() || removable.is_some()).then(|| {
            let page = cx.weak_entity();
            let machine_id = machine.id.clone();
            let label = label.clone();
            PopoverMenu::new("machine-page-menu")
                .menu(move |window, cx| {
                    let page = page.clone();
                    let changes = changes.clone();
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
                        if let Some((id, name, deletable)) = removable {
                            if has_changes {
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
                    IconButton::new("machine-page-menu-trigger", IconName::Ellipsis)
                        .style(ButtonStyle::Outlined)
                        .size(ButtonSize::Medium)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted),
                    Tooltip::text("More"),
                )
                .anchor(gpui::Anchor::TopRight)
                .offset(gpui::point(px(0.), px(4.)))
        });

        h_flex()
            .debug_selector(|| "machine-page-heading".into())
            .gap_4()
            .child(icon_tile(
                Icon::new(provider_icon(provider)).color(Color::Default),
                px(52.),
                cx,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(rems_from_px(18_f32))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label),
                            )
                            .child(badge),
                    )
                    .child(
                        Label::new(line)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
            )
            .child(h_flex().flex_none().gap_2().children(main).children(menu))
            .into_any_element()
    }

    /// Overview and the provider's tabs, underlined when chosen, as an agent's page's.
    fn render_machine_tabs(&self, page: &MachinePage, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors().clone();
        h_flex()
            .gap_5()
            .border_b_1()
            .border_color(colors.border)
            .children(MachineTab::of(page.provider).into_iter().map(|tab| {
                let is_current = tab == page.tab;
                let selector = format!(
                    "machine-tab-{}",
                    tab.label().to_lowercase().replace(' ', "-")
                );
                div()
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector)
                    .pb(px(10.))
                    // Over the strip's border, so the underline replaces it.
                    .mb(px(-1.))
                    .border_b_2()
                    .border_color(if is_current {
                        colors.text_accent
                    } else {
                        gpui::transparent_black()
                    })
                    .text_size(rems_from_px(13_f32))
                    .text_color(if is_current {
                        colors.text
                    } else {
                        colors.text_muted
                    })
                    .when(!is_current, |this| {
                        this.cursor_pointer()
                            .hover(|style| style.text_color(colors.text))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.select_machine_tab(tab, cx)),
                            )
                    })
                    .child(tab.label())
            }))
            .into_any_element()
    }

    /// What it is and does: its size, how long it's run and what that cost, its last activity,
    /// then Lifecycle: when it's stopped for being idle.
    #[allow(clippy::too_many_arguments)]
    fn render_overview(
        &self,
        provider: Provider,
        state: Option<&ProviderState>,
        machine: &CloudMachine,
        details: &MachineDetails,
        can_act: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let description = provider.description();
        let now = SystemTime::now();
        let size = size_summary(&machine.size);
        let mut rows = vec![render_value_row(
            "Size",
            render_value_text(if size.is_empty() {
                "Not given".to_string()
            } else {
                size
            }),
            None,
        )];
        if let Some(started_at) = details.started_at.filter(|_| machine.state.is_running()) {
            let elapsed = now.duration_since(started_at).unwrap_or_default().as_secs();
            let cost = description.hourly_micro_usd.map(|hourly| {
                let micro_usd = u128::from(hourly) * u128::from(elapsed) / 3600;
                format!(
                    "{} so far",
                    dollars(i64::try_from(micro_usd).unwrap_or(i64::MAX))
                )
            });
            let value = [
                Some(format!("Since {}", time_label(started_at, now))),
                Some(duration_label(elapsed)),
                cost,
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            rows.push(render_value_row("Running", render_value_text(value), None));
        }
        if let Some(charge) = description.charge {
            let balance = state
                .and_then(|state| state.usage.as_ref())
                .and_then(balance_left);
            let value = [Some(charge.to_string()), balance]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            rows.push(render_value_row("Cost", render_value_text(value), None));
        }
        if let Some(at) = details.last_activity {
            rows.push(render_value_row(
                "Last activity",
                render_value_text(time_label(at, now)),
                None,
            ));
        }
        let mut sections = vec![render_rows(rows, cx)];

        let mut lifecycle = Vec::new();
        if description.capabilities.idle_stop {
            lifecycle.push(self.render_stop_when_idle_row(
                provider,
                &machine.id,
                state,
                can_act,
                window,
                cx,
            ));
        }
        if !lifecycle.is_empty() {
            sections.push(render_section("Lifecycle", lifecycle, cx));
        }
        sections
    }

    /// "When idle" for a machine this Mac's server stops (topic 12 B): how long it may run with
    /// no agent working on it and nothing of it open before it's stopped.
    fn render_stop_when_idle_row(
        &self,
        provider: Provider,
        machine: &str,
        state: Option<&ProviderState>,
        can_act: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let minutes = state
            .and_then(|state| state.stop_when_idle.get(machine))
            .map_or(0, |after| after.as_secs() / 60);
        let (value, short) = match minutes {
            0 => ("Never stops".to_string(), "Never".to_string()),
            minutes => (
                format!("Stops after {} idle", minutes_label(minutes)),
                minutes_label(minutes),
            ),
        };
        let setting = self.is_doing(provider, machine, |action| {
            matches!(action, MachineAction::StopWhenIdle(_))
        });
        let page = cx.weak_entity();
        let machine_id = machine.to_string();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for choice in IDLE_STOPS {
                let machine = machine_id.clone();
                let label = match choice {
                    0 => "Never stop".to_string(),
                    choice => format!("Stop after {}", minutes_label(choice)),
                };
                menu = menu.toggleable_entry(
                    label,
                    choice == minutes,
                    IconPosition::End,
                    None,
                    on_page(&page, move |page, _, cx| {
                        let after = (choice > 0).then(|| Duration::from_secs(choice * 60));
                        page.send_machine_action(
                            provider,
                            machine.clone(),
                            MachineAction::StopWhenIdle(after),
                            cx,
                        )
                    }),
                );
            }
            menu
        });
        let dropdown = div()
            .debug_selector(|| "machine-stop-when-idle".into())
            .child(
                DropdownMenu::new("machine-stop-when-idle", short, menu)
                    .settings_select()
                    .disabled(!can_act || setting),
            );
        render_value_row(
            "When idle",
            v_flex()
                .gap_0p5()
                .child(render_value_text(value))
                .child(
                    Label::new("Idle is no agent working on it and nothing of it open in agentZ.")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
            Some(dropdown.into_any_element()),
        )
    }

    /// Proton's SSH Keys: Replace Keys…, from public key files on this Mac.
    fn render_ssh_keys(
        &self,
        provider: Provider,
        machine: &CloudMachine,
        can_act: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let replacing = self.is_doing(provider, &machine.id, |action| {
            matches!(action, MachineAction::ReplaceSshKeys(_))
        });
        let machine_id = machine.id.clone();
        let replace = div()
            .debug_selector(|| "machine-ssh-keys-replace".into())
            .child(
                ActionButton::new(
                    "machine-ssh-keys-replace",
                    if replacing {
                        "Replacing…"
                    } else {
                        "Replace Keys…"
                    },
                )
                .disabled(!can_act || replacing)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.pick_ssh_keys(provider, machine_id.clone(), cx)
                })),
            )
            .into_any_element();
        vec![render_rows(
            vec![render_row(
                "SSH Keys",
                format!(
                    "{} lets in only the public keys it's given. agentZ's own key, which it \
                     reaches the computer with, always stays among them.",
                    provider.description().name
                ),
                replace,
                cx,
            )],
            cx,
        )]
    }
}

/// A line inside a group of rows.
fn render_message(message: impl Into<SharedString>, color: Color) -> AnyElement {
    h_flex()
        .px_4()
        .py_3()
        .child(Label::new(message).size(LabelSize::Small).color(color))
        .into_any_element()
}

/// A name on the left, what it is beside it, and a control at the right.
fn render_value_row(
    label: impl Into<SharedString>,
    value: AnyElement,
    control: Option<AnyElement>,
) -> AnyElement {
    h_flex()
        .px_4()
        .py(px(11.))
        .gap_3()
        .child(
            div()
                .w(px(150.))
                .flex_none()
                .child(Label::new(label).size(LabelSize::Small).color(Color::Muted)),
        )
        .child(div().flex_1().min_w_0().child(value))
        .children(control.map(|control| div().flex_none().child(control)))
        .into_any_element()
}

fn render_value_text(text: impl Into<SharedString>) -> AnyElement {
    Label::new(text).size(LabelSize::Small).into_any_element()
}
