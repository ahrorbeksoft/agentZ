//! Settings › Machines' cloud providers (design/cloud): a group per provider account, with its
//! account, usage and every machine it has (topics 1 C, 6 B, 10 B, 13 A), then the providers
//! that aren't set up, with how to set them up and Check Again (topic 2 A); and Settings ›
//! Usage's Cloud section (topic 13 C). agentZ signs no one in: the user installs each CLI and
//! signs in with it (topic 3's note).

mod machine_changes;
mod machine_row;
mod usage;

use std::time::Duration;

use agentz_protocol::Request;
use agentz_protocol::cloud::{Change, Lifecycle, Provider, ProviderState, ProviderStatus};
use gpui::{AnyElement, Context, FontWeight, SharedString};
use ui::{ContextMenu, ContextMenuEntry, IconPosition, PopoverMenu, Tooltip, prelude::*};

use super::{SettingsPage, on_page, render_rows, render_section_with_actions};
use crate::app_settings::MachineProfile;
use crate::cloud_machines::{
    change_label, noun_title, provider_icon, signed_in_account, usage_summary,
};
use crate::controls::{copy_to_clipboard, icon_tile, status_badge};
use crate::machines::Machines;

pub(super) use usage::render_cloud_usage;

/// How long a copy button says it copied.
const COPIED_FOR: Duration = Duration::from_secs(2);
/// A machine's and a provider's mark, as a machine's icon is drawn.
const MARK_SIZE: Pixels = px(28.);

impl SettingsPage {
    /// Each provider that's signed in or has saved machines as a group, then More Providers.
    pub(super) fn render_cloud_providers(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let cloud = Machines::local(cx).read(cx).cloud().clone();
        let profiles = self.app_settings.read(cx).settings().machines.clone();
        let mut sections = Vec::new();
        let mut not_set_up = Vec::new();
        for provider in Provider::ALL {
            let state = cloud.provider(provider);
            let saved: Vec<&MachineProfile> = profiles
                .iter()
                .filter(|profile| {
                    profile
                        .cloud
                        .as_ref()
                        .is_some_and(|link| link.provider == provider)
                })
                .collect();
            if state.is_some_and(|state| state.status.is_signed_in()) || !saved.is_empty() {
                sections.push(self.render_provider_group(provider, state, &saved, cx));
            } else if let Some(state) = state {
                not_set_up.push(state);
            }
        }
        if !not_set_up.is_empty() || cloud.checking {
            sections.push(self.render_more_providers(&not_set_up, cloud.checking, cx));
        }
        sections
    }

    /// The account's header over its machines: every one it has, and the saved ones it doesn't
    /// list anymore.
    fn render_provider_group(
        &self,
        provider: Provider,
        state: Option<&ProviderState>,
        saved: &[&MachineProfile],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let listed = state.map_or(&[][..], |state| state.machines.as_slice());
        let saved_as = |machine: &str| {
            saved.iter().copied().find(|profile| {
                profile
                    .cloud
                    .as_ref()
                    .is_some_and(|link| link.machine == machine)
            })
        };
        let mut rows: Vec<AnyElement> = listed
            .iter()
            .map(|machine| {
                self.render_cloud_row(provider, state, Some(machine), saved_as(&machine.id), cx)
            })
            .collect();
        for profile in saved {
            let is_listed = profile
                .cloud
                .as_ref()
                .is_some_and(|link| listed.iter().any(|machine| machine.id == link.machine));
            if !is_listed {
                rows.push(self.render_cloud_row(provider, state, None, Some(profile), cx));
            }
        }
        // Machines being made are named until they're listed.
        let creating = state.map_or(&[][..], |state| state.changing.as_slice());
        for changing in creating {
            let is_listed = listed
                .iter()
                .any(|machine| machine.name == changing.machine);
            if changing.change == Change::Create && !is_listed {
                rows.push(render_creating_row(provider, &changing.machine, cx));
            }
        }
        if rows.is_empty() {
            rows.push(
                h_flex()
                    .px_4()
                    .py_3()
                    .child(
                        Label::new("No machines in this account yet.")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .into_any_element(),
            );
        }
        let error = self.cloud_errors.get(&provider).cloned().or_else(|| {
            state
                .and_then(|state| state.error.as_ref())
                .map(|error| format!("Couldn't list its machines: {error}").into())
        });
        v_flex()
            .gap_2()
            .child(self.render_provider_header(provider, state, cx))
            .children(
                error.map(|error| Label::new(error).size(LabelSize::Small).color(Color::Error)),
            )
            .child(render_rows(rows, cx))
            .into_any_element()
    }

    /// The provider's mark and name, who its CLI is signed in as and the account's usage, its
    /// page (Add Credit, or Dashboard) and a menu.
    fn render_provider_header(
        &self,
        provider: Provider,
        state: Option<&ProviderState>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let description = provider.description();
        let slug = description.program;
        let (line, signed_out) = match state.map(|state| &state.status) {
            Some(ProviderStatus::SignedIn { account, .. }) => {
                let usage = state
                    .and_then(|state| state.usage.as_ref())
                    .map(usage_summary);
                let line = [Some(account.clone()), usage]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                (Some(line), false)
            }
            Some(ProviderStatus::SignedOut { .. }) => (
                Some(format!(
                    "Signed out. Run `{}` in a terminal.",
                    description.sign_in
                )),
                true,
            ),
            Some(ProviderStatus::NotInstalled) => (
                Some(format!("The {} CLI isn't installed.", description.program)),
                false,
            ),
            None => (None, false),
        };
        let (link_label, url) = match description.add_credit {
            Some(url) => ("Add Credit", url),
            None => ("Dashboard", description.dashboard),
        };
        let account = signed_in_account(state);
        let asks = account.as_ref().is_none_or(|account| {
            !self
                .app_settings
                .read(cx)
                .settings()
                .charges_without_asking(provider, account)
        });
        let page = cx.weak_entity();
        let menu = PopoverMenu::new(SharedString::from(format!("cloud-provider-menu-{slug}")))
            .menu(move |window, cx| {
                let page = page.clone();
                let account = account.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    if description.add_credit.is_some() {
                        menu = menu.item(
                            ContextMenuEntry::new("Open Dashboard")
                                .icon(IconName::ArrowUpRight)
                                .icon_color(Color::Muted)
                                .handler(move |_, cx| cx.open_url(description.dashboard)),
                        );
                    }
                    menu = menu.item(
                        ContextMenuEntry::new("Learn More")
                            .icon(IconName::ArrowUpRight)
                            .icon_color(Color::Muted)
                            .handler(move |_, cx| cx.open_url(description.learn_more)),
                    );
                    if let Some(account) = account.filter(|_| description.charge.is_some()) {
                        menu = menu.separator().toggleable_entry(
                            "Ask Before Charging",
                            asks,
                            IconPosition::End,
                            None,
                            on_page(&page, move |page, _, cx| {
                                page.set_asks_before_charging(provider, &account, !asks, cx)
                            }),
                        );
                    }
                    menu
                }))
            })
            .trigger_with_tooltip(
                IconButton::new(
                    SharedString::from(format!("cloud-provider-menu-trigger-{slug}")),
                    IconName::Ellipsis,
                )
                .icon_size(IconSize::Small)
                .icon_color(Color::Muted),
                Tooltip::text("More"),
            )
            .anchor(gpui::Anchor::TopRight)
            .offset(gpui::point(px(0.), px(4.)));
        let copy_sign_in = signed_out.then(|| {
            IconButton::new(
                SharedString::from(format!("cloud-copy-sign-in-{slug}")),
                if self.copied_command == Some(description.sign_in) {
                    IconName::Check
                } else {
                    IconName::Copy
                },
            )
            .icon_size(IconSize::XSmall)
            .icon_color(Color::Muted)
            .tooltip(Tooltip::text("Copy Command"))
            .on_click(cx.listener(move |this, _, _, cx| this.copy_command(description.sign_in, cx)))
        });
        let new_machine = signed_in_account(state).map(|_| {
            div()
                .debug_selector(|| format!("cloud-new-machine-{slug}"))
                .child(
                    Button::new(
                        SharedString::from(format!("cloud-new-machine-{slug}")),
                        format!("New {}", noun_title(provider)),
                    )
                    .style(ButtonStyle::Subtle)
                    .label_size(LabelSize::Small)
                    .color(Color::Muted)
                    .start_icon(
                        Icon::new(IconName::Plus)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_new_cloud_machine(provider, window, cx)
                    })),
                )
        });
        h_flex()
            .debug_selector(|| format!("cloud-provider-{slug}"))
            .min_h(px(20.))
            .gap_2()
            .child(
                Icon::new(provider_icon(provider))
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(
                Label::new(description.name)
                    .size(LabelSize::Small)
                    .weight(FontWeight::MEDIUM),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .children(line.map(|line| {
                        Label::new(line)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate()
                    }))
                    .children(copy_sign_in),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .children(new_machine)
                    .child(
                        Button::new(
                            SharedString::from(format!("cloud-provider-link-{slug}")),
                            link_label,
                        )
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::Small)
                        .color(Color::Muted)
                        .end_icon(
                            Icon::new(IconName::ArrowUpRight)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        )
                        .on_click(move |_, _, cx| cx.open_url(url)),
                    )
                    .child(menu),
            )
            .into_any_element()
    }

    /// Providers whose CLI isn't installed or isn't signed in, with how to set each up (topic
    /// 2 A), and Check Again for one set up meanwhile.
    fn render_more_providers(
        &self,
        states: &[&ProviderState],
        checking: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut rows: Vec<AnyElement> = states
            .iter()
            .map(|state| self.render_provider_setup_row(state, cx))
            .collect();
        if rows.is_empty() {
            rows.push(
                h_flex()
                    .px_4()
                    .py_3()
                    .child(
                        Label::new("Looking for the providers’ CLIs…")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .into_any_element(),
            );
        }
        let check_again = Button::new(
            "cloud-check-again",
            if checking {
                "Checking…"
            } else {
                "Check Again"
            },
        )
        .style(ButtonStyle::Subtle)
        .label_size(LabelSize::Small)
        .color(Color::Muted)
        .start_icon(
            Icon::new(IconName::RotateCw)
                .size(IconSize::XSmall)
                .color(Color::Muted),
        )
        .disabled(checking)
        .tooltip(Tooltip::text("Look for the providers’ CLIs again"))
        .on_click(cx.listener(|this, _, _, cx| this.check_cloud(cx)));
        let check_again = div()
            .debug_selector(|| "cloud-check-again".into())
            .child(check_again);
        render_section_with_actions("More Providers", rows, check_again.into_any_element(), cx)
    }

    fn render_provider_setup_row(
        &self,
        state: &ProviderState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let provider = state.provider;
        let description = provider.description();
        let slug = description.program;
        let (tag, tag_color, line, copy_label, command) = match &state.status {
            ProviderStatus::SignedOut { .. } => (
                "Signed out",
                Color::Warning,
                format!(
                    "Its CLI is installed. Run `{}` in a terminal to sign in.",
                    description.sign_in
                ),
                "Copy Command",
                description.sign_in,
            ),
            _ => (
                "Not installed",
                Color::Muted,
                format!("{} {}.", description.pitch, description.price),
                "Copy Install Command",
                description.install,
            ),
        };
        let colors = cx.theme().colors();
        let copied = self.copied_command == Some(command);
        let code = description.code.as_ref().map(|code| {
            let code_text = code.code;
            div()
                .id(SharedString::from(format!("cloud-code-{slug}")))
                .px(px(7.))
                .rounded(px(5.))
                .border_1()
                .border_dashed()
                .border_color(Color::Success.color(cx))
                .cursor_pointer()
                .tooltip(Tooltip::text("Copy Code"))
                .on_click(cx.listener(move |this, _, _, cx| this.copy_command(code_text, cx)))
                .child(
                    Label::new(code.text)
                        .size(LabelSize::XSmall)
                        .color(Color::Success),
                )
        });
        h_flex()
            .debug_selector(|| format!("cloud-setup-{slug}"))
            .px_4()
            .py_3()
            .gap_3()
            .items_start()
            .child(icon_tile(
                Icon::new(provider_icon(provider)).color(Color::Muted),
                MARK_SIZE,
                cx,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Label::new(description.name))
                            .child(
                                div()
                                    .px(px(6.))
                                    .rounded(px(4.))
                                    .bg(colors.element_hover)
                                    .child(
                                        Label::new(tag).size(LabelSize::XSmall).color(tag_color),
                                    ),
                            )
                            .children(code),
                    )
                    .child(Label::new(line).size(LabelSize::Small).color(Color::Muted)),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .child(
                        Button::new(
                            SharedString::from(format!("cloud-copy-{slug}")),
                            if copied { "Copied" } else { copy_label },
                        )
                        .style(ButtonStyle::Outlined)
                        .label_size(LabelSize::Small)
                        .start_icon(
                            Icon::new(if copied {
                                IconName::Check
                            } else {
                                IconName::Copy
                            })
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.copy_command(command, cx)),
                        ),
                    )
                    .child(
                        Button::new(
                            SharedString::from(format!("cloud-learn-more-{slug}")),
                            "Learn More",
                        )
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::Small)
                        .color(Color::Accent)
                        .end_icon(
                            Icon::new(IconName::ArrowUpRight)
                                .size(IconSize::XSmall)
                                .color(Color::Accent),
                        )
                        .on_click(move |_, _, cx| cx.open_url(description.learn_more)),
                    ),
            )
            .into_any_element()
    }

    /// Looks for the providers' CLIs again now, on this Mac's server.
    pub(super) fn check_cloud(&mut self, cx: &mut Context<Self>) {
        Machines::local(cx).read(cx).send(Request::CheckCloud, cx);
    }

    fn copy_command(&mut self, command: &'static str, cx: &mut Context<Self>) {
        copy_to_clipboard(command, cx);
        self.copied_command = Some(command);
        self.copied_reset = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            this.update(cx, |this, cx| {
                if this.copied_command == Some(command) {
                    this.copied_command = None;
                    cx.notify();
                }
            })
            .ok();
        }));
        cx.notify();
    }
}

/// A machine its provider is making, named as it was asked for, until it's listed.
fn render_creating_row(provider: Provider, name: &str, cx: &App) -> AnyElement {
    let slug = provider.description().program;
    let selector = format!("cloud-creating-{slug}-{name}");
    h_flex()
        .debug_selector(move || selector)
        .px_4()
        .py_2p5()
        .gap_3()
        .child(icon_tile(
            Icon::new(provider_icon(provider)).color(Color::Muted),
            MARK_SIZE,
            cx,
        ))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(Label::new(name.to_string()).truncate())
                .child(
                    Label::new(format!(
                        "{} is making it. agentZ connects once it's made.",
                        provider.description().name
                    ))
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate(),
                ),
        )
        .child(status_badge(
            change_label(Change::Create),
            Color::Accent.color(cx),
        ))
        .into_any_element()
}

pub(super) fn lifecycle_icon(change: Lifecycle) -> IconName {
    match change {
        Lifecycle::Start => IconName::PlayFilled,
        Lifecycle::Stop => IconName::Stop,
        Lifecycle::Restart => IconName::RotateCw,
        Lifecycle::Delete => IconName::Trash,
    }
}
