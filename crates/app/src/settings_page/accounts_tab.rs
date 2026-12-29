//! An agent's Account tab: its accounts' lines (or the one account's card), how each is logged
//! in, and the requests that change, refresh, rename and remove them.

use agentz_protocol::Request;
use agentz_protocol::accounts::{AccountChange, AccountId, AccountSupport, AgentAccounts};
use agentz_protocol::thread::{AuthStatus, ConnectionStatus};
use gpui::{AnyElement, Context, Focusable, Window};
use text_input::TextInput;
use ui::prelude::*;
use util::ResultExt as _;

use super::account_dialog::{CardPlace, DialogContent};
use super::account_entries::{
    AccountEntry, account_entry, account_selector, account_tag, login_method_subject,
    render_entry_avatar,
};
use super::account_pause::{PAUSED_OPACITY, paused_tag, render_paused_cells};
use super::account_sync;
use super::agent_panel::{AccountRename, AccountState};
use super::rows::{ContentRow, render_loading_row, render_section_title, render_status_row};
use super::{
    ACCOUNT_COLUMN_WIDTH, ACCOUNT_SPACING, LINE_AVATAR_SIZE, SECTION_SPACING, SettingsPage,
    SettingsPageEvent, USAGE_COLUMN_GAP, USAGE_COLUMN_MIN_WIDTH, USAGE_COLUMN_WIDTH,
};
use crate::confirm_dialog::ConfirmRequest;
use crate::controls::{error_line, status_dot};
use crate::status_marks::render_failed_icon;
use crate::usage_limits::render_limit_cell;

impl SettingsPage {
    /// The Account tab of an agent agentZ can't keep accounts for, which it doesn't run: why.
    pub(super) fn render_account_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(panel) = self.agent_panel() else {
            return div().into_any_element();
        };
        let colors = cx.theme().colors();
        let connection = panel.external.connection.read(cx);
        let agent_name = connection.agent_name();
        let row = match connection.status() {
            ConnectionStatus::Failed(error) => render_status_row(
                render_failed_icon().into_any_element(),
                format!("Couldn't start {agent_name}").into(),
                Some((error.clone(), Color::Error)),
                Vec::new(),
            ),
            _ => render_loading_row(format!("Checking whether {agent_name} is logged in…")),
        };
        div()
            .debug_selector(|| "account-card".into())
            .rounded_lg()
            .border_1()
            .border_color(colors.border)
            .bg(colors.panel_background)
            .overflow_hidden()
            .child(row)
            .into_any_element()
    }

    /// The Account tab of an agent that can have more accounts: a card per account under
    /// "Accounts" and Add Account. Each card is a row of the page's list, so a scroll lays out only the cards in view.
    pub(super) fn render_accounts_tab(
        &self,
        support: &AccountSupport,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<ContentRow> {
        let Some(panel) = self.agent_panel() else {
            return Vec::new();
        };
        let colors = cx.theme().colors().clone();
        let status_colors = cx.theme().status().clone();
        let external = panel.external.connection.read(cx);
        let agent_name = external.agent_name().clone();
        let accounts = external.client().read(cx).accounts(&panel.agent_id);
        // The account being added is in Add Account's dialog until it's done.
        let adding = panel.adding().and_then(|adding| adding.account);
        let listed: Vec<Option<AccountId>> = accounts
            .listed()
            .into_iter()
            .filter(|&account| adding.is_none_or(|id| account != Some(id)))
            .collect();
        let in_dialog = panel
            .dialog
            .as_ref()
            .and_then(|dialog| match dialog.content {
                DialogContent::Account(account) => Some(account),
                DialogContent::Adding(_) => None,
            });

        let mut cards: Vec<AnyElement> = Vec::new();
        // Lines sit against each other, as one table.
        let mut lines: Vec<AnyElement> = Vec::new();
        if listed.len() > 1 {
            lines = self.render_account_lines(&listed, &accounts, cx);
        } else {
            cards.extend(listed.iter().map(|&account| {
                self.render_account_card(
                    account,
                    &accounts,
                    support,
                    listed.len(),
                    CardPlace::Page,
                    window,
                    cx,
                )
            }));
        }
        for &account in listed.iter().filter(|&&account| in_dialog != Some(account)) {
            if let Some(session) = panel.session(account) {
                cards.extend(
                    session
                        .elicitation_cards
                        .iter()
                        .map(|card| card.clone().into_any_element()),
                );
            }
        }
        if listed.is_empty() {
            // agentZ runs the agent only on its own accounts, and it has none yet.
            let row = render_status_row(
                status_dot(status_colors.warning).into_any_element(),
                "Not logged in".into(),
                Some((
                    format!("Add an account to log {agent_name} in.").into(),
                    Color::Muted,
                )),
                Vec::new(),
            );
            cards.push(
                div()
                    .debug_selector(|| "account-card-none".into())
                    .rounded_lg()
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.panel_background)
                    .child(row)
                    .into_any_element(),
            );
        }

        let add = Button::new("account-add", "Add Account")
            .style(ButtonStyle::Subtle)
            .label_size(LabelSize::Small)
            .color(Color::Muted)
            .start_icon(
                Icon::new(IconName::Plus)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .disabled(panel.adding_account.is_some())
            .on_click(cx.listener(|this, _, window, cx| this.add_account(window, cx)));
        let header = h_flex()
            .min_h(rems(1.75))
            .justify_between()
            .child(render_section_title("Accounts"))
            .child(div().debug_selector(|| "account-add".into()).child(add))
            .into_any_element();
        // A dialog over the page says it itself.
        let error = panel
            .account_error
            .clone()
            .filter(|_| panel.dialog.is_none())
            .map(|error| error_line(error).into_any_element());
        let line_count = lines.len();
        std::iter::once(ContentRow::section(header))
            .chain(
                error
                    .into_iter()
                    .map(|row| ContentRow::new(row, ACCOUNT_SPACING)),
            )
            .chain(lines.into_iter().enumerate().map(|(index, line)| {
                let space_above = if index == 0 {
                    ACCOUNT_SPACING
                } else {
                    rems(0.)
                };
                ContentRow::new(line, space_above)
            }))
            .chain(cards.into_iter().enumerate().map(|(index, card)| {
                let space_above = if index == 0 && line_count > 0 {
                    SECTION_SPACING
                } else {
                    ACCOUNT_SPACING
                };
                ContentRow::new(card, space_above)
            }))
            .collect()
    }

    /// Several accounts as lines, the Usage page's: a head naming the windows, then a line per
    /// account with its avatar, name, tags, email and plan, and a cell per window. A line opens
    /// the account's whole card in a dialog. Each line is a row of the page's list, drawn as
    /// part of one table.
    fn render_account_lines(
        &self,
        listed: &[Option<AccountId>],
        accounts: &AgentAccounts,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(panel) = self.agent_panel() else {
            return Vec::new();
        };
        let colors = cx.theme().colors().clone();
        let agent_name = panel.external.connection.read(cx).agent_name().clone();
        let entries: Vec<AccountEntry> = listed
            .iter()
            .map(|&account| account_entry(accounts, account))
            .collect();
        let mut columns: Vec<String> = Vec::new();
        for window in entries
            .iter()
            .filter(|entry| !entry.is_logged_out && !entry.is_paused)
            .flat_map(|entry| &entry.windows)
        {
            if !columns.contains(&window.label) {
                columns.push(window.label.clone());
            }
        }
        let column = |child: Option<AnyElement>| {
            usage_cells(USAGE_COLUMN_WIDTH, USAGE_COLUMN_MIN_WIDTH).children(child)
        };
        let head = h_flex()
            .px_4()
            .py_2()
            .gap(USAGE_COLUMN_GAP)
            .child(
                account_column(div()).child(
                    Label::new("Account")
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                ),
            )
            .children(columns.iter().map(|label| {
                column(Some(
                    Label::new(label.clone())
                        .size(LabelSize::XSmall)
                        .color(Color::Muted)
                        .truncate()
                        .into_any_element(),
                ))
            }))
            .child(div().w(px(16.)).flex_none());
        let now = crate::clock::now();
        let default = accounts.new_thread_account();
        let count = entries.len();
        let lines = entries.into_iter().enumerate().map(|(index, entry)| {
            let account = entry.account;
            let selector = account_selector(account);
            let key = format!("line-{selector}");
            let state = panel
                .session(account)
                .map(|session| AccountState::of(session.connection.read(cx)));
            let detail: (SharedString, Color) = match state {
                Some(AccountState::Failed) => {
                    (format!("Couldn't start {agent_name}").into(), Color::Error)
                }
                Some(AccountState::LoggedOut) => ("Not logged in".into(), Color::Warning),
                _ if entry.is_logged_out => ("Not logged in".into(), Color::Warning),
                _ => (
                    entry
                        .email
                        .iter()
                        .filter(|&email| *email != entry.name.as_ref())
                        .chain(&entry.plan)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" · ")
                        .into(),
                    Color::Muted,
                ),
            };
            let windows = if entry.is_logged_out || state == Some(AccountState::LoggedOut) {
                &[][..]
            } else {
                &entry.windows[..]
            };
            let found = account.and_then(|id| accounts.account(id));
            let is_paused = entry.is_paused;
            // One note across the cells, since its usage isn't read.
            let paused_cells = is_paused.then(|| {
                let cells = columns.len().max(1) as f32;
                let gaps = USAGE_COLUMN_GAP * (cells - 1.);
                render_paused_cells(
                    USAGE_COLUMN_WIDTH * cells + gaps,
                    USAGE_COLUMN_MIN_WIDTH * cells + gaps,
                )
            });
            let line_selector = format!("account-line-{selector}");
            let line = h_flex()
                .id(SharedString::from(line_selector.clone()))
                .debug_selector(move || line_selector)
                .px_4()
                .py(px(10.))
                .gap(USAGE_COLUMN_GAP)
                .cursor_pointer()
                .hover(|line| line.bg(colors.element_hover))
                .child(
                    account_column(h_flex())
                        .gap_3()
                        .when(is_paused, |name| name.opacity(PAUSED_OPACITY))
                        .child(render_entry_avatar(&entry, LINE_AVATAR_SIZE, cx))
                        .child(
                            v_flex()
                                .min_w_0()
                                .gap_px()
                                .child(
                                    h_flex()
                                        .min_w_0()
                                        .gap_2()
                                        .child(div().min_w_0().child(
                                            crate::privacy::blur_if_email(
                                                format!("account-line-name-{key}"),
                                                &entry.name,
                                                Label::new(entry.name.clone()).truncate(),
                                                cx,
                                            ),
                                        ))
                                        .when(default == account, |name| {
                                            name.child(account_tag("Default", Color::Accent, cx))
                                        })
                                        .children(account_sync::target_tags(found, cx))
                                        .children(account_sync::synced_tags(found, cx))
                                        .when(is_paused, |name| {
                                            name.child(paused_tag(&selector, cx))
                                        }),
                                )
                                .when(!detail.0.is_empty(), |column| {
                                    let detail_color = detail.1;
                                    column.child(crate::privacy::blur_emails_in_text(
                                        &format!("account-line-detail-{key}"),
                                        detail.0,
                                        move |part| {
                                            Label::new(part)
                                                .size(LabelSize::XSmall)
                                                .color(detail_color)
                                                .truncate()
                                        },
                                        cx,
                                    ))
                                }),
                        ),
                )
                .children(columns.iter().enumerate().filter(|_| !is_paused).map(
                    |(index, label)| {
                        column(
                            windows
                                .iter()
                                .find(|window| window.label == *label)
                                .map(|window| render_limit_cell(&key, index, window, now, cx)),
                        )
                    },
                ))
                .children(paused_cells)
                .child(
                    div().w(px(16.)).flex_none().child(
                        Icon::new(IconName::ChevronRight)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    ),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_account_dialog(DialogContent::Account(account), window, cx)
                }));
            let is_last = index + 1 == count;
            div()
                .border_x_1()
                .border_color(colors.border)
                .bg(colors.panel_background)
                .when(is_last, |line| {
                    line.border_b_1().rounded_b_lg().overflow_hidden()
                })
                .child(div().border_t_1().border_color(colors.border).child(line))
                .into_any_element()
        });
        std::iter::once(
            div()
                .debug_selector(|| "account-lines".into())
                .border_1()
                .border_b_0()
                .border_color(colors.border)
                .rounded_t_lg()
                .bg(colors.panel_background)
                .child(head)
                .into_any_element(),
        )
        .chain(lines)
        .collect()
    }

    /// Sends a request about the agent's accounts, to say why if it fails.
    pub(super) fn send_account_request(
        &mut self,
        request: Request,
        failure: &'static str,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        panel.account_error = None;
        let agent_id = panel.agent_id.clone();
        let response = panel
            .external
            .connection
            .read(cx)
            .client()
            .read(cx)
            .request(request);
        cx.spawn(async move |this, cx| {
            let Err(error) = response.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if let Some(panel) = this
                    .agent_panel_mut()
                    .filter(|panel| panel.agent_id == agent_id)
                {
                    panel.account_error = Some(format!("{failure}: {error:#}").into());
                    cx.notify();
                }
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn update_account(
        &mut self,
        account: Option<AccountId>,
        change: AccountChange,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let request = Request::UpdateAccount {
            agent_id: panel.agent_id.clone(),
            account,
            change,
        };
        self.send_account_request(request, "Couldn't change the account", cx);
    }

    pub(super) fn refresh_usage(&mut self, account: Option<AccountId>, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let request = Request::RefreshUsage {
            agent_id: panel.agent_id.clone(),
            account,
        };
        self.send_account_request(request, "Couldn't read the usage", cx);
    }

    pub(super) fn remove_account(&mut self, account: AccountId, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let request = Request::RemoveAccount {
            agent_id: panel.agent_id.clone(),
            account,
        };
        self.send_account_request(request, "Couldn't remove the account", cx);
    }

    pub(super) fn confirm_remove_account(
        &mut self,
        account: AccountId,
        name: SharedString,
        cx: &mut Context<Self>,
    ) {
        let page = cx.weak_entity();
        let request = ConfirmRequest::remove_account(&name, move |_, cx| {
            page.update(cx, |page, cx| page.remove_account(account, cx))
                .log_err();
        });
        cx.emit(SettingsPageEvent::Confirm(request));
    }

    /// Rename…: the card's name becomes a field, with the name it shows.
    pub(super) fn start_account_rename(
        &mut self,
        account: Option<AccountId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let accounts = panel
            .external
            .connection
            .read(cx)
            .client()
            .read(cx)
            .accounts(&panel.agent_id);
        let name = accounts.name(account).unwrap_or_default();
        let input = cx.new(|cx| {
            let mut input = TextInput::new("Name", cx);
            input.set_text(name, cx);
            input.select_all_text(cx);
            input
        });
        if let Some(panel) = self.agent_panel_mut() {
            panel.renaming = Some(AccountRename {
                account,
                input,
                _blur: None,
            });
        }
        cx.notify();
        // The menu takes focus two frames after it opens, and gives it back as it closes: the
        // field takes it after both.
        let page = cx.weak_entity();
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |window, cx| {
                    page.update(cx, |page, cx| page.focus_account_rename(window, cx))
                        .log_err();
                });
            });
        });
    }

    pub(super) fn focus_account_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self
            .agent_panel_mut()
            .and_then(|panel| panel.renaming.as_mut())
        else {
            return;
        };
        let focus_handle = rename.input.focus_handle(cx);
        window.focus(&focus_handle, cx);
        rename._blur = Some(cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.finish_account_rename(true, cx)
        }));
    }

    /// Enter or clicking elsewhere keeps the name; Escape doesn't. An empty name shows the
    /// email again.
    pub(super) fn finish_account_rename(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some(rename) = self
            .agent_panel_mut()
            .and_then(|panel| panel.renaming.take())
        else {
            return;
        };
        cx.notify();
        if !keep {
            return;
        }
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let accounts = panel
            .external
            .connection
            .read(cx)
            .client()
            .read(cx)
            .accounts(&panel.agent_id);
        let name = rename.input.read(cx).text().trim().to_string();
        if accounts.name(rename.account).unwrap_or_default() == name {
            return;
        }
        let label = Some(name).filter(|name| !name.is_empty());
        self.update_account(rename.account, AccountChange::Rename(label), cx);
    }
}

/// "Logged in as …" with the account the agent reported (Claude Agent and Codex report one),
/// else the method last used from agentZ.
pub(crate) fn logged_in_title(
    status: Option<&AuthStatus>,
    login_method: Option<&str>,
) -> SharedString {
    if let Some(status) = status {
        if let Some(email) = status
            .account
            .as_ref()
            .and_then(|account| account.email.as_deref())
        {
            return format!("Logged in as {email}").into();
        }
        if let Some(label) = &status.label {
            return format!("Logged in with {label}").into();
        }
    }
    match login_method.and_then(login_method_subject) {
        Some(subject) => format!("Logged in with {subject}").into(),
        None => "Logged in".into(),
    }
}

/// The accounts table's first column, in its head and its lines alike.
fn account_column(cell: Div) -> Div {
    cell.flex_grow(1.)
        .flex_shrink(1.)
        .flex_basis(ACCOUNT_COLUMN_WIDTH)
        .min_w_0()
}

/// A window's cell in the accounts table, or one across several. In a narrow window it gives
/// way before the account's name does.
pub(super) fn usage_cells(width: Pixels, min_width: Pixels) -> Div {
    div().w(width).min_w(min_width).flex_shrink(100.)
}

/// The rest of what the agent said about the account: how it's logged in (when the title
/// shows the email), the plan, the organization, and any detail.
pub(super) fn account_details(status: &AuthStatus) -> Vec<String> {
    let account = status.account.clone().unwrap_or_default();
    let label = status.label.clone().filter(|_| account.email.is_some());
    [
        label,
        account.plan,
        account.organization,
        status.detail.clone(),
    ]
    .into_iter()
    .flatten()
    .filter(|detail| !detail.trim().is_empty())
    .collect()
}
