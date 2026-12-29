//! An account's card, on the agent's page or in its dialog: its avatar and name, status, login,
//! limits, Copy settings, and its ⋯ menu.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::Request;
use agentz_protocol::accounts::{
    AccountChange, AccountChoices, AccountId, AccountStatus, AccountSupport, AgentAccounts,
    SettingsSource,
};
use agentz_protocol::thread::{AuthStatus, ConnectionStatus};
use gpui::{AnyElement, App, Context, Focusable, WeakEntity, Window};
use ui::{ContextMenu, ContextMenuEntry, DropdownMenu, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use super::account_dialog::{CardPlace, render_account_error};
use super::account_entries::{
    AccountEntry, account_entries, account_selector, account_tag, render_account_entry,
    render_entry_avatar,
};
use super::account_pause::{PAUSED_OPACITY, paused_tag, render_paused_limits};
use super::accounts_tab::{account_details, logged_in_title};
use super::agent_panel::AccountState;
use super::rows::{on_page, render_row};
use super::{ACCOUNT_RENAME_KEY_CONTEXT, AVATAR_SIZE, MENU_AVATAR_SIZE, SettingsPage};
use crate::controls::{
    ACCOUNT_COLORS, ActionButton, ActionStyle, account_badge, account_color, avatar, color_hex,
};
use crate::machines::MachineId;
use crate::settings_page::rows::SettingsSelect as _;
use crate::times::format_ago;
use crate::usage_limits::{render_extra_usage, render_limit_resets};

/// Where a card's text starts, past its avatar.
pub(super) const TEXT_INDENT: Pixels = px(16. + 32. + 12.);

impl SettingsPage {
    /// An account as today's Account card shows the agent's login: its avatar in its color,
    /// its name with its tags, its plan, its limits, and its ⋯ menu. Logged out, its login
    /// rows follow; before its first login, it's the "New account" card. In its dialog, it's
    /// the dialog's whole content, with × to close it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_account_card(
        &self,
        account: Option<AccountId>,
        accounts: &AgentAccounts,
        support: &AccountSupport,
        listed_count: usize,
        place: CardPlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(panel) = self.agent_panel() else {
            return div().into_any_element();
        };
        // Its session opens as soon as the page learns of the account.
        let Some(session) = panel.session(account) else {
            return div().into_any_element();
        };
        let colors = cx.theme().colors().clone();
        let selector = account.map_or_else(|| "external".to_string(), |id| id.to_string());
        let connection = session.connection.read(cx);
        let agent_name = connection.agent_name().clone();
        let state = AccountState::of(connection);
        let has_auth_methods = !connection.auth_methods().is_empty();
        let auth_status = connection
            .auth_status()
            .filter(|status| status.is_logged_in())
            .cloned();
        let auth_error = connection.auth_error().cloned();
        let failure = match connection.status() {
            ConnectionStatus::Failed(error) => Some(error.clone()),
            _ => None,
        };
        let can_log_out = connection.supports_logout() || accounts.logs_in_with_key(account);
        let login_method = match account {
            None => {
                connection
                    .client()
                    .read(cx)
                    .agent_settings(&panel.agent_id.0)
                    .login_method
            }
            Some(id) => accounts
                .account(id)
                .and_then(|account| account.settings.login_method.clone()),
        };
        let read = accounts.status(account);
        let choices = accounts.choices(account).cloned().unwrap_or_default();
        let paused = choices.paused;
        let color = choices
            .color
            .as_deref()
            .and_then(|hex| account_color(hex, cx));
        let reported_email = auth_status
            .as_ref()
            .and_then(|status| status.account.as_ref())
            .and_then(|account| account.email.clone());
        let email = read
            .and_then(|read| read.status.email.clone())
            .or(reported_email);
        let name = accounts.name(account).or_else(|| email.clone());
        let card = v_flex()
            .id(SharedString::from(format!("account-card-{selector}")))
            .debug_selector({
                let selector = selector.clone();
                move || format!("account-card-{selector}")
            })
            .when(place == CardPlace::Page, |card| {
                card.rounded_lg()
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.panel_background)
                    .overflow_hidden()
            });
        let close = (place == CardPlace::Dialog).then(|| {
            div()
                .debug_selector(|| "account-dialog-close".into())
                .child(
                    IconButton::new("account-dialog-close", IconName::Close)
                        .icon_size(IconSize::Small)
                        .tooltip(Tooltip::text("Close"))
                        .on_click(cx.listener(|this, _, _, cx| this.close_account_dialog(cx))),
                )
                .into_any_element()
        });

        let is_new = state != AccountState::LoggedIn
            && name.is_none()
            && read.is_none()
            && login_method.is_none();
        if let Some(id) = account.filter(|_| is_new) {
            let subtitle = match (failure.clone(), auth_error) {
                (Some(error), _) | (None, Some(error)) => (error, Color::Error),
                (None, None) if state == AccountState::Connecting => {
                    (format!("Starting {agent_name}…").into(), Color::Muted)
                }
                (None, None) => (
                    format!(
                        "Choose how {agent_name} logs in. The account takes its email once \
                         it's logged in."
                    )
                    .into(),
                    Color::Muted,
                ),
            };
            let new_avatar = div()
                .size(AVATAR_SIZE)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_dashed()
                .border_color(colors.border)
                .child(
                    Icon::new(IconName::Plus)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                );
            let mut actions = Vec::new();
            if failure.is_some() {
                actions.push(
                    ActionButton::new(SharedString::from(format!("account-retry-{id}")), "Retry")
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.restart_account_session(id, cx)),
                        )
                        .into_any_element(),
                );
            }
            actions.push(
                div()
                    .debug_selector(move || format!("account-cancel-{id}"))
                    .child(
                        ActionButton::new(
                            SharedString::from(format!("account-cancel-{id}")),
                            "Cancel",
                        )
                        .style(ActionStyle::Ghost)
                        // Nothing is in its folder yet, so it goes without asking.
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_account(id, cx))),
                    )
                    .into_any_element(),
            );
            actions.extend(close);
            return card
                .child(
                    h_flex()
                        .px_4()
                        .py_3()
                        .gap_3()
                        .child(new_avatar)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_0p5()
                                .child(Label::new("New account"))
                                .child(
                                    Label::new(subtitle.0)
                                        .size(LabelSize::Small)
                                        .color(subtitle.1),
                                ),
                        )
                        .children(actions),
                )
                .when(listed_count > 1, |card| {
                    card.child(self.render_copy_settings(
                        id,
                        accounts,
                        support,
                        CardPlace::Page,
                        window,
                        cx,
                    ))
                })
                .when(has_auth_methods && failure.is_none(), |card| {
                    card.child(session.login.clone())
                })
                .into_any_element();
        }

        let title: SharedString = match &name {
            Some(name) => name.clone().into(),
            None if state == AccountState::LoggedOut => "Not logged in".into(),
            None => logged_in_title(auth_status.as_ref(), login_method.as_deref()),
        };
        let detail: Option<(SharedString, Color)> = match state {
            AccountState::Failed => Some((
                failure.unwrap_or_else(|| format!("Couldn't start {agent_name}").into()),
                Color::Error,
            )),
            AccountState::LoggedOut => match auth_error {
                Some(error) => Some((error, Color::Error)),
                None => name
                    .is_some()
                    .then(|| ("Not logged in".into(), Color::Warning)),
            },
            AccountState::Connecting if read.is_none() && auth_status.is_none() => Some((
                format!("Checking whether {agent_name} is logged in…").into(),
                Color::Muted,
            )),
            _ => {
                let details = account_card_details(
                    &choices,
                    email.as_deref(),
                    read.map(|read| &read.status),
                    auth_status.as_ref(),
                );
                (!details.is_empty()).then(|| (details.join(" · ").into(), Color::Muted))
            }
        };

        let mut tags: Vec<AnyElement> = Vec::new();
        if account.is_none() {
            let machine = self.machines.read(cx).label(self.agents_machine, cx);
            let explanation = format!(
                "{agent_name}'s own login on {machine}, from its CLI. Threads on it go into the \
                 CLI's history{}",
                if can_log_out {
                    ", and logging out here logs out the CLI too."
                } else {
                    "."
                }
            );
            tags.push(
                account_tag("External", Color::Muted, cx)
                    .id("account-tag-external")
                    .debug_selector(|| "account-tag-external".into())
                    .tooltip(Tooltip::element(move |_, _| {
                        div()
                            .w(px(320.))
                            .child(Label::new(explanation.clone()).size(LabelSize::Small))
                            .into_any_element()
                    }))
                    .into_any_element(),
            );
        }
        let is_default = listed_count > 1 && accounts.new_thread_account() == account;
        if is_default {
            let selector = selector.clone();
            tags.push(
                account_tag("Default", Color::Accent, cx)
                    .debug_selector(move || format!("account-tag-default-{selector}"))
                    .into_any_element(),
            );
        }
        let kept = account.and_then(|id| accounts.account(id));
        let network_exit = kept.and_then(|kept| kept.choices.network_exit.clone());
        let exit_error = kept.and_then(|kept| kept.exit_error.clone());
        if let Some(exit) = &network_exit {
            let selector = selector.clone();
            let machine = self.exit_machine_label(exit, cx);
            tags.push(
                account_tag(format!("via {machine} IP"), Color::Muted, cx)
                    .debug_selector(move || format!("account-tag-exit-{selector}"))
                    .into_any_element(),
            );
        }
        tags.extend(super::account_sync::synced_tags(kept, cx));
        if paused {
            tags.push(paused_tag(&selector, cx));
        }
        // A synced account's login is its source's: it's removed from here, not logged out.
        let synced_here = kept
            .filter(|found| found.synced_from.is_some())
            .map(|_| self.machines.read(cx).label(self.agents_machine, cx));

        let is_renaming = panel
            .renaming
            .as_ref()
            .filter(|rename| rename.account == account);
        let title_element = match is_renaming {
            Some(rename) => div()
                .w(px(240.))
                .key_context(ACCOUNT_RENAME_KEY_CONTEXT)
                .on_action(cx.listener(|this, _: &menu::Confirm, window, cx| {
                    this.finish_account_rename(true, cx);
                    this.focus_after_rename(window, cx);
                }))
                .on_action(cx.listener(|this, _: &menu::Cancel, window, cx| {
                    this.finish_account_rename(false, cx);
                    this.focus_after_rename(window, cx);
                }))
                .px_1()
                .rounded_sm()
                .border_1()
                .border_color(colors.border_focused)
                .child(rename.input.clone())
                .into_any_element(),
            None => div()
                .min_w_0()
                .child(crate::privacy::blur_emails_in_text(
                    &format!("account-card-title-{selector}"),
                    title.clone(),
                    |part| Label::new(part).truncate(),
                    cx,
                ))
                .into_any_element(),
        };
        let avatar = match &name {
            Some(name) => avatar(name, color, AVATAR_SIZE, cx),
            None => account_badge(AVATAR_SIZE, cx),
        };
        let avatar = div()
            .flex_none()
            .when(paused, |avatar| avatar.opacity(PAUSED_OPACITY))
            .child(avatar);

        let mut actions: Vec<AnyElement> = Vec::new();
        if let Some(id) = account.filter(|_| state == AccountState::Failed) {
            actions.push(
                div()
                    .debug_selector(move || format!("account-retry-{id}"))
                    .child(
                        ActionButton::new(
                            SharedString::from(format!("account-retry-{id}")),
                            "Retry",
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.restart_account_session(id, cx)),
                        ),
                    )
                    .into_any_element(),
            );
        }
        // A paused account's read is old and isn't read again, so it isn't shown.
        let shows_read =
            !paused && matches!(state, AccountState::LoggedIn | AccountState::Connecting);
        if let Some(read) = read.filter(|_| shows_read) {
            let read_selector = format!("account-read-{selector}");
            actions.push(
                div()
                    .debug_selector(move || read_selector)
                    .flex_none()
                    .child(
                        Label::new(read_ago(read.read_at, crate::clock::now()))
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder),
                    )
                    .into_any_element(),
            );
        }
        let is_local = crate::machine_files::can_reveal(self.agents_machine, cx);
        let menu = AccountMenu {
            account,
            name: name.map_or_else(|| title.clone(), Into::into),
            can_make_default: listed_count > 1
                && accounts.new_thread_account() != account
                && !paused,
            color: choices.color,
            can_refresh: support.reads_usage && state == AccountState::LoggedIn && !paused,
            read_at: read.map(|read| read.read_at),
            usage_page: support.usage_page.clone(),
            folder: account
                .filter(|_| is_local)
                .map(|account| (self.agents_machine, support.home(account))),
            can_log_out: can_log_out && state == AccountState::LoggedIn && synced_here.is_none(),
            synced_here,
        };
        actions.push(render_account_menu(&selector, menu, cx));
        actions.extend(close);

        let status = read
            .map(|read| read.status.clone())
            .filter(|_| !paused)
            .filter(|_| matches!(state, AccountState::LoggedIn | AccountState::Connecting));
        let limits = status
            .as_ref()
            .filter(|status| !status.windows.is_empty())
            .map(|status| {
                let tab = panel.limit_tabs.get(&account).copied().unwrap_or_default();
                self.render_limits(&selector, account, status, tab, cx)
            });
        let limit_resets = status.as_ref().and_then(|status| {
            let resets = status.limit_resets?;
            let (name, agent_name, status) = (title.clone(), agent_name.clone(), status.clone());
            Some(render_limit_resets(
                &selector,
                IconName::RotateCcw,
                resets,
                panel.using_limit_reset.contains(&account),
                crate::clock::now(),
                cx.listener(move |this, _, _, cx| {
                    this.confirm_limit_reset(account, &name, &agent_name, &status, cx)
                }),
            ))
        });
        let extra_usage = status.as_ref().and_then(|status| {
            Some(render_extra_usage(
                &selector,
                status.extra_usage.as_ref()?,
                support.usage_page.clone(),
            ))
        });
        let sync_rows =
            self.render_account_sync_rows(account, accounts, support, &agent_name, window, cx);
        let shows_login = account.is_some()
            && kept.is_none_or(|found| found.synced_from.is_none())
            && has_auth_methods
            && matches!(state, AccountState::LoggedOut | AccountState::LoggingIn);
        // Every account picks where its vendor traffic leaves from (topic 4 A).
        let network_exit_row = account.map(|id| {
            self.render_network_exit(
                id,
                network_exit.as_ref(),
                exit_error.as_deref(),
                &agent_name,
                window,
                cx,
            )
        });
        let enabled_row = account.map(|id| self.render_enabled(id, paused, cx));
        // Continuing at the reset needs the reset, from the account's limits.
        let at_limit = support.reads_usage.then(|| {
            self.render_at_limit(
                account,
                choices.at_limit,
                "When a limit is reached".to_string(),
                window,
                cx,
            )
        });

        card.child(
            h_flex()
                .px_4()
                .py_3()
                .gap_3()
                .child(avatar)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            h_flex()
                                .min_w_0()
                                .gap_2()
                                .child(title_element)
                                .children(tags),
                        )
                        .children(detail.map(|(detail, color)| {
                            crate::privacy::blur_emails_in_text(
                                &format!("account-card-detail-{selector}"),
                                detail,
                                move |part| {
                                    Label::new(part)
                                        .size(LabelSize::Small)
                                        .color(color)
                                        .truncate()
                                },
                                cx,
                            )
                        })),
                )
                .children(actions),
        )
        .when(
            limits.is_some() || limit_resets.is_some() || extra_usage.is_some(),
            |card| {
                // Under the name, past the avatar.
                card.child(
                    v_flex()
                        .pl(TEXT_INDENT)
                        .pr_4()
                        .pb(px(14.))
                        .gap_3()
                        .children(limits)
                        .children(limit_resets)
                        .children(extra_usage),
                )
            },
        )
        .when(paused, |card| card.child(render_paused_limits(&selector)))
        // In its dialog, which hides the page's own line.
        .children(
            panel
                .account_error
                .clone()
                .filter(|_| place == CardPlace::Dialog)
                .map(|error| {
                    div()
                        .debug_selector(|| "account-dialog-error".into())
                        .pl(TEXT_INDENT)
                        .pr_4()
                        .pb_3()
                        .child(render_account_error(error))
                }),
        )
        // Right under what says it isn't logged in, not among the account's settings.
        .when(shows_login, |card| card.child(session.login.clone()))
        .when(
            enabled_row.is_some()
                || network_exit_row.is_some()
                || at_limit.is_some()
                || !sync_rows.is_empty(),
            |card| {
                card.child(
                    v_flex()
                        .py(px(6.))
                        .border_t_1()
                        .border_color(colors.border)
                        .children(enabled_row)
                        .children(sync_rows)
                        .children(network_exit_row)
                        .children(at_limit),
                )
            },
        )
        .into_any_element()
    }

    /// After a rename, focus goes back where the card is: its dialog, or the page.
    fn focus_after_rename(&self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = self
            .agent_panel()
            .and_then(|panel| panel.dialog.as_ref())
            .and_then(|dialog| dialog.view.upgrade());
        match dialog {
            Some(dialog) => window.focus(&dialog.focus_handle(cx), cx),
            None => window.focus(&self.focus_handle, cx),
        }
    }

    /// A new account's "Copy settings from": the other accounts, the default one first, then
    /// Nothing. In Add Account's dialog, it's under the login methods, in the dialog's margins.
    pub(super) fn render_copy_settings(
        &self,
        account: AccountId,
        accounts: &AgentAccounts,
        support: &AccountSupport,
        place: CardPlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agent_name = self
            .agent_panel()
            .map(|panel| panel.external.connection.read(cx).agent_name().clone())
            .unwrap_or_default();
        let current = accounts
            .account(account)
            .map(|account| account.settings_from)
            .unwrap_or_default();
        let default = accounts.new_thread_account();
        let mut entries: Vec<AccountEntry> = account_entries(accounts)
            .into_iter()
            .filter(|entry| entry.account != Some(account))
            .collect();
        entries.sort_by_key(|entry| entry.account != default);
        let source = |entry: &AccountEntry| {
            entry
                .account
                .map_or(SettingsSource::Nothing, SettingsSource::Account)
        };
        let label = match entries.iter().find(|entry| source(entry) == current) {
            Some(entry) => h_flex()
                .gap_1p5()
                .child(render_entry_avatar(entry, MENU_AVATAR_SIZE, cx))
                .child(Label::new(entry.name.clone()))
                .into_any_element(),
            None => Label::new("Nothing").into_any_element(),
        };
        let page = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for entry in entries {
                let from = source(&entry);
                let selector = account_selector(entry.account);
                menu = menu.custom_entry(
                    move |_, cx| {
                        let selector = selector.clone();
                        div()
                            .w_full()
                            .debug_selector(move || format!("copy-settings-from-{selector}"))
                            .child(render_account_entry(&entry, from == current, cx))
                            .into_any_element()
                    },
                    on_page(&page, move |page, _, cx| {
                        page.copy_account_settings(account, from, cx)
                    }),
                );
            }
            menu.separator().custom_entry(
                move |_, _| {
                    div()
                        .w_full()
                        .debug_selector(|| "copy-settings-from-nothing".into())
                        .child(render_check_entry(
                            "Nothing",
                            current == SettingsSource::Nothing,
                        ))
                        .into_any_element()
                },
                on_page(&page, move |page, _, cx| {
                    page.copy_account_settings(account, SettingsSource::Nothing, cx)
                }),
            )
        });
        let what = if support.copies_settings_files {
            format!(
                "Its defaults, environment variables and {agent_name}'s own settings, but not \
                 its login."
            )
        } else {
            "Its defaults and environment variables.".to_string()
        };
        let mut description = what;
        if accounts.shared.is_some() {
            description.push_str(
                " Where it uses shared settings, this account does too, as it does with Nothing.",
            );
        }
        description.push_str(" Defaults this account doesn't offer are dropped.");
        let control = div()
            .debug_selector(move || format!("copy-settings-{account}"))
            .child(
                DropdownMenu::new_with_element(
                    SharedString::from(format!("copy-settings-{account}")),
                    label,
                    menu,
                )
                .settings_select(),
            )
            .into_any_element();
        let border = cx.theme().colors().border;
        match place {
            CardPlace::Page => div()
                .border_t_1()
                .border_color(border)
                .child(render_row("Copy settings from", description, control, cx))
                .into_any_element(),
            CardPlace::Dialog => h_flex()
                .mt_2()
                .pt_2p5()
                .gap_4()
                .border_t_1()
                .border_color(border)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_px()
                        .child(Label::new("Copy settings from").size(LabelSize::Small))
                        .child(
                            Label::new(description)
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        ),
                )
                .child(div().flex_none().child(control))
                .into_any_element(),
        }
    }

    /// Copy settings from, then the account's agent starts again with them, to log in with its
    /// variables.
    fn copy_account_settings(
        &mut self,
        account: AccountId,
        from: SettingsSource,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        panel.account_error = None;
        let agent_id = panel.agent_id.clone();
        let response = panel
            .client(cx)
            .read(cx)
            .request(Request::CopyAccountSettings {
                agent_id: agent_id.clone(),
                account,
                from,
            });
        cx.spawn(async move |this, cx| {
            let copied = response.await;
            this.update(cx, |this, cx| {
                let Some(panel) = this
                    .agent_panel_mut()
                    .filter(|panel| panel.agent_id == agent_id)
                else {
                    return;
                };
                match copied {
                    Ok(_) => this.restart_account_session(account, cx),
                    Err(error) => {
                        panel.account_error =
                            Some(format!("Couldn't copy the settings: {error:#}").into());
                    }
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }
}

/// What an account's ⋯ menu offers.
struct AccountMenu {
    account: Option<AccountId>,
    /// For the confirms.
    name: SharedString,
    can_make_default: bool,
    color: Option<String>,
    can_refresh: bool,
    read_at: Option<SystemTime>,
    usage_page: Option<String>,
    /// Show in Finder's (or the file manager's), on the machine the user is at.
    folder: Option<(MachineId, PathBuf)>,
    can_log_out: bool,
    /// This machine's name, for a synced account: Remove from <machine>….
    synced_here: Option<SharedString>,
}

/// An account card's line under its name: the email when Rename gave it another name, and the
/// plan, from the last read or else from what the agent reported.
fn account_card_details(
    choices: &AccountChoices,
    email: Option<&str>,
    status: Option<&AccountStatus>,
    auth_status: Option<&AuthStatus>,
) -> Vec<String> {
    let mut details = Vec::new();
    if choices.label.is_some() {
        details.extend(email.map(str::to_string));
    }
    match status {
        Some(status) => details.extend(status.plan.clone()),
        None => details.extend(auth_status.map(account_details).unwrap_or_default()),
    }
    details.retain(|detail| !detail.trim().is_empty());
    details
}

/// An account's ⋯ menu, with the sidebar's muted icons.
fn render_account_menu(
    selector: &str,
    menu: AccountMenu,
    cx: &mut Context<SettingsPage>,
) -> AnyElement {
    let page = cx.weak_entity();
    let menu = Rc::new(menu);
    let debug_selector = format!("account-menu-{selector}");
    div()
        .debug_selector(move || debug_selector)
        .child(
            PopoverMenu::new(SharedString::from(format!("account-menu-{selector}")))
                .menu(move |window, cx| {
                    let page = page.clone();
                    let menu = menu.clone();
                    Some(ContextMenu::build(
                        window,
                        cx,
                        move |context_menu, _, cx| {
                            build_account_menu(context_menu, &menu, &page, cx)
                        },
                    ))
                })
                .trigger_with_tooltip(
                    IconButton::new(
                        SharedString::from(format!("account-menu-trigger-{selector}")),
                        IconName::Ellipsis,
                    )
                    .icon_size(IconSize::Small),
                    Tooltip::text("More"),
                )
                .anchor(gpui::Anchor::TopRight)
                .offset(gpui::point(px(0.), px(4.))),
        )
        .into_any_element()
}

fn build_account_menu(
    mut context_menu: ContextMenu,
    menu: &AccountMenu,
    page: &WeakEntity<SettingsPage>,
    cx: &App,
) -> ContextMenu {
    let account = menu.account;
    context_menu = context_menu.item(
        ContextMenuEntry::new("Rename…")
            .icon(IconName::Pencil)
            .icon_color(Color::Muted)
            .handler(on_page(page, move |page, window, cx| {
                page.start_account_rename(account, window, cx)
            })),
    );
    if menu.can_make_default {
        context_menu = context_menu.item(
            ContextMenuEntry::new("Use for New Threads")
                .icon(IconName::Star)
                .icon_color(Color::Muted)
                .handler(on_page(page, move |page, _, cx| {
                    page.update_account(account, AccountChange::MakeDefault, cx)
                })),
        );
    }
    let swatch = menu
        .color
        .as_deref()
        .and_then(|hex| account_color(hex, cx))
        .map_or(Color::Muted, Color::Custom);
    let color = menu.color.clone();
    let color_page = page.clone();
    context_menu = context_menu.submenu_with_colored_icon(
        "Color",
        IconName::Circle,
        swatch,
        move |submenu, _, _| {
            build_account_color_menu(submenu, account, color.as_deref(), &color_page)
        },
    );
    if menu.can_refresh {
        let read = menu
            .read_at
            .map(|read_at| read_ago(read_at, crate::clock::now()));
        context_menu =
            context_menu.custom_entry(
                move |_, _| {
                    h_flex()
                        .debug_selector(|| "account-menu-refresh".into())
                        .w_full()
                        .gap_1p5()
                        .child(
                            Icon::new(IconName::RotateCw)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(Label::new("Refresh Usage"))
                        .child(div().flex_1().min_w(px(16.)))
                        .children(read.clone().map(|read| {
                            Label::new(read).size(LabelSize::Small).color(Color::Muted)
                        }))
                        .into_any_element()
                },
                on_page(page, move |page, _, cx| page.refresh_usage(account, cx)),
            );
    }
    if let Some(url) = menu.usage_page.clone() {
        context_menu = context_menu.item(
            ContextMenuEntry::new("Open Usage Page")
                .icon(IconName::ArrowUpRight)
                .icon_color(Color::Muted)
                .handler(move |_, cx| cx.open_url(&url)),
        );
    }
    if let Some((machine, folder)) = menu.folder.clone() {
        context_menu = context_menu.item(
            ContextMenuEntry::new(match cx.platform_info().os {
                gpui::OperatingSystem::Mac => "Show in Finder",
                gpui::OperatingSystem::Windows => "Show in File Explorer",
                _ => "Show in File Manager",
            })
            .icon(IconName::Folder)
            .icon_color(Color::Muted)
            .handler(move |_, cx| crate::machine_files::reveal(machine, &folder, cx)),
        );
    }
    if menu.can_log_out || account.is_some() {
        context_menu = context_menu.separator();
    }
    if menu.can_log_out {
        let name = menu.name.clone();
        context_menu = context_menu.item(
            ContextMenuEntry::new("Log Out…")
                .icon(IconName::Exit)
                .icon_color(Color::Muted)
                .handler(on_page(page, move |page, _, cx| {
                    page.confirm_logout(account, Some(name.clone()), cx)
                })),
        );
    }
    // The External account is the agent's own login, which agentZ never removes.
    if let (Some(id), Some(machine)) = (account, &menu.synced_here) {
        let name = menu.name.clone();
        return context_menu.item(
            ContextMenuEntry::new(format!("Remove from {machine}…"))
                .icon(IconName::Trash)
                .icon_color(Color::Muted)
                .handler(on_page(page, move |page, _, cx| {
                    page.confirm_remove_synced(id, name.clone(), cx)
                })),
        );
    }
    if let Some(id) = account {
        let name = menu.name.clone();
        context_menu = context_menu.item(
            ContextMenuEntry::new("Remove Account…")
                .icon(IconName::Trash)
                .icon_color(Color::Muted)
                .handler(on_page(page, move |page, _, cx| {
                    page.confirm_remove_account(id, name.clone(), cx)
                })),
        );
    }
    context_menu
}

/// The account's color (§13), as t3code's accent colors: a swatch each, then No Color.
fn build_account_color_menu(
    mut submenu: ContextMenu,
    account: Option<AccountId>,
    current: Option<&str>,
    page: &WeakEntity<SettingsPage>,
) -> ContextMenu {
    for (name, shade, _) in ACCOUNT_COLORS {
        let hex = color_hex(shade);
        let is_current = current.is_some_and(|current| current.eq_ignore_ascii_case(&hex));
        let swatch = hex.clone();
        submenu = submenu.custom_entry(
            move |_, cx| render_color_entry(name, account_color(&swatch, cx), is_current, cx),
            on_page(page, move |page, _, cx| {
                page.update_account(account, AccountChange::SetColor(Some(hex.clone())), cx)
            }),
        );
    }
    let has_none = current.is_none();
    submenu.separator().custom_entry(
        move |_, cx| render_color_entry("No Color", None, has_none, cx),
        on_page(page, move |page, _, cx| {
            page.update_account(account, AccountChange::SetColor(None), cx)
        }),
    )
}

fn render_color_entry(
    name: &'static str,
    swatch: Option<gpui::Hsla>,
    is_current: bool,
    cx: &App,
) -> AnyElement {
    let dot = div().size(px(10.)).m(px(2.)).flex_none().rounded_full();
    let dot = match swatch {
        Some(color) => dot.bg(color),
        None => dot.border_1().border_color(cx.theme().colors().border),
    };
    h_flex()
        .w_full()
        .gap_1p5()
        .child(dot)
        .child(Label::new(name))
        .child(div().flex_1().min_w(px(16.)))
        .when(is_current, |row| {
            row.child(
                Icon::new(IconName::Check)
                    .size(IconSize::Small)
                    .color(Color::Accent),
            )
        })
        .into_any_element()
}

pub(super) fn render_check_entry(name: &'static str, is_current: bool) -> AnyElement {
    h_flex()
        .w_full()
        .gap_1p5()
        .child(Label::new(name))
        .child(div().flex_1().min_w(px(16.)))
        .when(is_current, |row| {
            row.child(
                Icon::new(IconName::Check)
                    .size(IconSize::Small)
                    .color(Color::Accent),
            )
        })
        .into_any_element()
}

/// When an account's limits were read: "read just now", "read 5m ago".
pub(crate) fn read_ago(read_at: SystemTime, now: SystemTime) -> String {
    format!("read {}", format_ago(read_at, now))
}
