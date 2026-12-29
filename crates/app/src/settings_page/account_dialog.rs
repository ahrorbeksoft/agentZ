//! An agent's account dialog, in the shell's modal layer: an account's whole card, or Add
//! Account from the login to its result. The settings page keeps what it shows.

use agentz_protocol::accounts::{AccountId, AccountSupport, AgentAccounts, SettingsSource};
use agentz_protocol::thread::ConnectionStatus;
use agentz_protocol::{Request, Response};
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    Subscription, WeakEntity, Window,
};
use ui::prelude::*;
use util::ResultExt as _;

use super::account_entries::{account_entry, render_entry_avatar};
use super::agent_panel::{AccountState, AgentPanel};
use super::{
    ACCOUNT_DIALOG_KEY_CONTEXT, ACCOUNT_DIALOG_WIDTH, ADD_ACCOUNT_DIALOG_WIDTH, SettingsPage,
    SettingsPageEvent,
};
use crate::agent_login::{AgentLogin, LoginLayout, LoginStep};
use crate::controls::{ActionButton, ActionSize};
use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_footer, dialog_surface, dialog_title,
    footer_button, in_sheet,
};
use crate::form_fields::tabs_within;
use crate::quick_loading::loading_line;
use crate::status_marks::render_failed_icon;
use crate::usage_limits::render_limit_windows;

/// An agent's account dialog: an account's whole card, opened from its line, or Add Account
/// from picking how to log in to the account added. The settings page draws it and keeps what
/// it shows; closing it, however it closes, tells the page.
pub struct AccountDialog {
    page: WeakEntity<SettingsPage>,
    focus_handle: FocusHandle,
    /// What had the keys can go with its step.
    _focus_lost: Subscription,
}

impl EventEmitter<DismissEvent> for AccountDialog {}

impl Focusable for AccountDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for AccountDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self
            .page
            .upgrade()
            .and_then(|page| page.update(cx, |page, cx| page.render_account_dialog(window, cx)));
        if content.is_none() {
            // The agent's page closed under it.
            let dialog = cx.weak_entity();
            cx.defer(move |cx| {
                dialog.update(cx, |_, cx| cx.emit(DismissEvent)).log_err();
            });
        }
        tabs_within(div(), &self.focus_handle)
            .key_context(ACCOUNT_DIALOG_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| {
                this.page
                    .update(cx, |page, cx| page.confirm_account_dialog(cx))
                    .log_err();
            }))
            .children(content)
    }
}

impl SettingsPage {
    /// Add Account opens its dialog, and the server makes the account's folder. The account
    /// arrives with the agent's accounts, which opens its login session, and the dialog logs
    /// it in.
    pub(super) fn add_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        if panel.adding_account.is_some() || panel.dialog.is_some() {
            return;
        }
        let agent_id = panel.agent_id.clone();
        let client = panel.external.connection.read(cx).client().clone();
        let request = client
            .read(cx)
            .request(Request::AddAccount(agent_id.clone()));
        let task = cx.spawn(async move |this, cx| {
            let added = request.await;
            this.update(cx, |this, cx| {
                let Some(panel) = this
                    .agent_panel_mut()
                    .filter(|panel| panel.agent_id == agent_id)
                else {
                    return;
                };
                panel.adding_account = None;
                let id = match added {
                    Ok(Response::AccountAdded(id)) => id,
                    Ok(response) => {
                        log::error!("unexpected answer to Add Account: {response:?}");
                        return;
                    }
                    Err(error) => {
                        panel.account_error =
                            Some(format!("Couldn't add an account: {error:#}").into());
                        this.close_account_dialog(cx);
                        cx.notify();
                        return;
                    }
                };
                match panel.adding_mut() {
                    Some(adding) => adding.account = Some(id),
                    // The dialog closed before the account was made.
                    None => {
                        this.remove_account(id, cx);
                        return;
                    }
                }
                this.sync_adding_login(cx);
                cx.notify();
            })
            .log_err();
        });
        if let Some(panel) = self.agent_panel_mut() {
            panel.adding_account = Some(task);
            panel.account_error = None;
        }
        self.open_account_dialog(
            DialogContent::Adding(AddingAccount {
                account: None,
                login: None,
                has_logged_in: false,
            }),
            window,
            cx,
        );
    }

    /// Opens the account dialog over the page, unless one is open.
    pub(super) fn open_account_dialog(
        &mut self,
        content: DialogContent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .agent_panel()
            .is_none_or(|panel| panel.dialog.is_some())
        {
            return;
        }
        let page = cx.weak_entity();
        let dialog = cx.new(|cx| AccountDialog {
            page,
            focus_handle: cx.focus_handle(),
            _focus_lost: cx.on_focus_lost(window, |this: &mut AccountDialog, window, cx| {
                window.focus(&this.focus_handle, cx)
            }),
        });
        window.focus(&dialog.focus_handle(cx), cx);
        let released = cx.observe_release(&dialog, |this, _, cx| this.account_dialog_closed(cx));
        if let Some(panel) = self.agent_panel_mut() {
            // The dialog says what fails while it's open; what failed before is over.
            panel.account_error = None;
            panel.dialog = Some(AccountDialogState {
                view: dialog.downgrade(),
                content,
                _released: released,
            });
        }
        cx.emit(SettingsPageEvent::OpenDialog(dialog));
        cx.notify();
    }

    /// Done, Cancel and the dialog's ×: the shell closes it, which tells the page.
    pub(super) fn close_account_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self
            .agent_panel()
            .and_then(|panel| panel.dialog.as_ref())
            .and_then(|dialog| dialog.view.upgrade())
        {
            view.update(cx, |_, cx| cx.emit(DismissEvent));
        }
    }

    /// Enter presses Add Account's main button: Done, or Log In for a key or a gateway. An
    /// account's card has none.
    fn confirm_account_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let Some(adding) = panel.adding() else {
            return;
        };
        let Some(id) = adding.account else {
            return;
        };
        let accounts = panel.client(cx).read(cx).accounts(&panel.agent_id);
        let is_duplicate = accounts
            .duplicate
            .as_ref()
            .is_some_and(|duplicate| duplicate.account == id);
        let is_logged_in = panel.session(Some(id)).is_some_and(|session| {
            AccountState::of(session.connection.read(cx)) == AccountState::LoggedIn
        });
        if is_duplicate || is_logged_in {
            self.close_account_dialog(cx);
        } else if let Some(login) = adding.login.clone() {
            login.update(cx, |login, cx| login.submit(cx));
        }
    }

    /// An account added for a login that didn't finish is empty, so it goes with the dialog.
    /// One that logged in stays, whatever its session says now: that ends with the machine's
    /// connection, and says nothing of the login until the agent's own check answers.
    fn account_dialog_closed(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        let Some(dialog) = panel.dialog.take() else {
            return;
        };
        cx.notify();
        let DialogContent::Adding(AddingAccount {
            account: Some(id),
            has_logged_in,
            ..
        }) = dialog.content
        else {
            return;
        };
        let accounts = panel.client(cx).read(cx).accounts(&panel.agent_id);
        let is_logged_in = panel.session(Some(id)).is_some_and(|session| {
            AccountState::of(session.connection.read(cx)) == AccountState::LoggedIn
        });
        let is_known_logged_in =
            accounts.logged_in(Some(id)) == Some(true) || accounts.status(Some(id)).is_some();
        if accounts.account(id).is_some() && !is_logged_in && !has_logged_in && !is_known_logged_in
        {
            self.remove_account(id, cx);
        }
    }

    /// Gives Add Account's dialog the new account's login, once both the account and its
    /// session are there.
    pub(super) fn sync_adding_login(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        let agent_id = panel.agent_id.clone();
        let Some(id) = panel
            .adding_mut()
            .filter(|adding| adding.login.is_none())
            .and_then(|adding| adding.account)
        else {
            return;
        };
        let Some(connection) = panel
            .accounts
            .get(&id)
            .map(|session| session.connection.clone())
        else {
            return;
        };
        let login =
            cx.new(|cx| AgentLogin::new(connection, LoginLayout::Dialog, Some(agent_id), cx));
        if let Some(adding) = self.agent_panel_mut().and_then(AgentPanel::adding_mut) {
            adding.login = Some(login);
        }
        cx.notify();
    }

    /// Starts the account's agent again, in a new login session: after Copy settings from, or
    /// to try again once it failed to start.
    pub(super) fn restart_account_session(&mut self, account: AccountId, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        panel.accounts.remove(&account);
        if let Some(adding) = panel
            .adding_mut()
            .filter(|adding| adding.account == Some(account))
        {
            adding.login = None;
        }
        self.sync_account_sessions(cx);
    }

    /// The account dialog's content, `None` once there's nothing for it to show.
    fn render_account_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let panel = self.agent_panel()?;
        let dialog = panel.dialog.as_ref()?;
        let support = self
            .registry(cx)
            .read(cx)
            .agent(&panel.agent_id)?
            .accounts
            .clone()?;
        let accounts = panel.client(cx).read(cx).accounts(&panel.agent_id);
        let elicitation_cards = |account: Option<AccountId>| -> Vec<AnyElement> {
            panel
                .session(account)
                .map(|session| {
                    session
                        .elicitation_cards
                        .iter()
                        .map(|card| card.clone().into_any_element())
                        .collect()
                })
                .unwrap_or_default()
        };
        match &dialog.content {
            DialogContent::Account(account) => {
                let account = *account;
                let listed = accounts.listed();
                if !listed.contains(&account) {
                    return None;
                }
                let card = self.render_account_card(
                    account,
                    &accounts,
                    &support,
                    listed.len(),
                    CardPlace::Dialog,
                    window,
                    cx,
                );
                Some(
                    dialog_surface(DialogFrame::Card, ACCOUNT_DIALOG_WIDTH, window, cx)
                        .debug_selector(|| "account-dialog".into())
                        .child(
                            // Scrolls where the window is too short for it; a sheet scrolls
                            // whole.
                            v_flex()
                                .id("account-dialog-scroll")
                                .py_1()
                                .when(!in_sheet(window), |content| {
                                    content.min_h_0().overflow_y_scroll()
                                })
                                .child(card)
                                .children(
                                    elicitation_cards(account)
                                        .into_iter()
                                        .map(|card| div().px_4().pb_3().child(card)),
                                ),
                        )
                        .into_any_element(),
                )
            }
            DialogContent::Adding(adding) => {
                let (title, body, buttons) =
                    self.render_adding_account(adding, &accounts, &support, window, cx);
                let elicitations = adding
                    .account
                    .map(|id| elicitation_cards(Some(id)))
                    .unwrap_or_default();
                Some(
                    dialog_surface(DialogFrame::Card, ADD_ACCOUNT_DIALOG_WIDTH, window, cx)
                        .debug_selector(|| "add-account-dialog".into())
                        .child(
                            dialog_body(window)
                                .gap_1()
                                .child(dialog_title(title, window, cx))
                                .child(body)
                                .children(elicitations)
                                .children(panel.account_error.clone().map(|error| {
                                    div()
                                        .debug_selector(|| "add-account-error".into())
                                        .pt_2()
                                        .child(render_account_error(error))
                                })),
                        )
                        .child(dialog_footer(None, buttons, window, cx))
                        .into_any_element(),
                )
            }
        }
    }

    /// Add Account's dialog by its step: the agent starting, how to log in with Copy settings
    /// from, the login in progress or why it failed, the account's first read or why it failed,
    /// then the account added, or the account it turned out to be already.
    fn render_adding_account(
        &self,
        adding: &AddingAccount,
        accounts: &AgentAccounts,
        support: &AccountSupport,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (SharedString, AnyElement, Vec<AnyElement>) {
        let Some(panel) = self.agent_panel() else {
            return ("".into(), div().into_any_element(), Vec::new());
        };
        let agent_name = panel.external.connection.read(cx).agent_name().clone();
        let adding_title: SharedString = format!("Add a {agent_name} account").into();
        let sheet = in_sheet(window);
        // Retry, in the dialog's middle under what failed.
        let retry = move |id: &'static str| {
            ActionButton::new(id, "Retry").when(sheet, |button| button.size(ActionSize::Sheet))
        };
        let wrap = move |id: &'static str, button: ActionButton| {
            div()
                .debug_selector(move || id.into())
                .when(sheet, |cell| cell.flex_1())
                .child(button)
                .into_any_element()
        };
        let done = |window: &Window, cx: &Context<Self>| {
            footer_button(
                "add-account-done",
                "Done",
                FooterRole::Primary,
                false,
                cx.listener(|this, _, _, cx| this.close_account_dialog(cx)),
                window,
            )
        };
        let cancel = |window: &Window, cx: &Context<Self>| {
            footer_button(
                "add-account-cancel",
                "Cancel",
                FooterRole::Cancel,
                false,
                cx.listener(|this, _, _, cx| this.close_account_dialog(cx)),
                window,
            )
        };
        let centered = |children: Vec<AnyElement>| {
            v_flex()
                .py_4()
                .items_center()
                .gap_2p5()
                .text_center()
                .children(children)
                .into_any_element()
        };

        let loading = |words: String| {
            div()
                .py_4()
                .child(loading_line(words).label_size(LabelSize::Default))
                .into_any_element()
        };

        let Some(id) = adding.account else {
            let body = loading(format!("Starting {agent_name}…"));
            return (adding_title, body, vec![cancel(window, cx)]);
        };
        if let Some(duplicate) = accounts
            .duplicate
            .as_ref()
            .filter(|duplicate| duplicate.account == id)
        {
            let body = div()
                .debug_selector(|| "add-account-duplicate".into())
                .child(crate::privacy::blur_emails_in_text(
                    &format!("add-account-duplicate-{id}"),
                    format!(
                        "{} is already one of {agent_name}'s accounts here, so nothing was added.",
                        duplicate.email
                    ),
                    |part| Label::new(part).size(LabelSize::Small).color(Color::Muted),
                    cx,
                ))
                .into_any_element();
            return ("Account already added".into(), body, vec![done(window, cx)]);
        }
        let session = panel.session(Some(id));
        let state = session.map(|session| AccountState::of(session.connection.read(cx)));
        match state {
            // It's added once its first read names it: the read also finds a login that's an
            // account already listed.
            Some(AccountState::LoggedIn)
                if support.reads_usage
                    && accounts
                        .account(id)
                        .is_some_and(|account| account.status.is_none()) =>
            {
                let read_error = accounts
                    .account(id)
                    .and_then(|account| account.read_error.clone());
                let body = match read_error {
                    Some(error) => div()
                        .debug_selector(|| "add-account-read-failed".into())
                        .child(centered(vec![
                            render_failed_icon()
                                .size(IconSize::Medium)
                                .into_any_element(),
                            Label::new("Couldn't read the account").into_any_element(),
                            Label::new(error)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .into_any_element(),
                            wrap(
                                "add-account-read-retry",
                                retry("add-account-read-retry").on_click(cx.listener(
                                    move |this, _, _, cx| this.refresh_usage(Some(id), cx),
                                )),
                            ),
                        ]))
                        .into_any_element(),
                    None => div()
                        .debug_selector(|| "add-account-reading".into())
                        .child(loading("Reading the account…".into()))
                        .into_any_element(),
                };
                return (adding_title, body, vec![done(window, cx)]);
            }
            Some(AccountState::LoggedIn) => {
                let body = self.render_account_added(id, accounts, cx);
                return ("Account added".into(), body, vec![done(window, cx)]);
            }
            Some(AccountState::Failed) => {
                let error = session
                    .and_then(|session| match session.connection.read(cx).status() {
                        ConnectionStatus::Failed(error) => Some(error.clone()),
                        _ => None,
                    })
                    .unwrap_or_else(|| format!("Couldn't start {agent_name}").into());
                let body = centered(vec![
                    render_failed_icon()
                        .size(IconSize::Medium)
                        .into_any_element(),
                    Label::new(format!("Couldn't start {agent_name}")).into_any_element(),
                    Label::new(error)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                    wrap(
                        "add-account-retry",
                        retry("add-account-retry").on_click(
                            cx.listener(move |this, _, _, cx| this.restart_account_session(id, cx)),
                        ),
                    ),
                ]);
                return (adding_title, body, vec![cancel(window, cx)]);
            }
            _ => {}
        }
        let login = adding
            .login
            .as_ref()
            .filter(|_| state.is_some_and(|state| state != AccountState::Connecting));
        let Some(login) = login else {
            let body = loading(format!("Starting {agent_name}…"));
            return (adding_title, body, vec![cancel(window, cx)]);
        };
        let step = login.read(cx).step(cx);
        let mut body = v_flex();
        if step == LoginStep::Choosing {
            body = body.child(
                div().mb_2p5().child(
                    Label::new(
                        "Each account has its own login, sessions and history. Choose how to \
                         log in.",
                    )
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                ),
            );
        }
        body = body.child(login.clone());
        let has_others = accounts.listed().iter().any(|&account| account != Some(id));
        if step == LoginStep::Choosing && has_others {
            body = body.child(self.render_copy_settings(
                id,
                accounts,
                support,
                CardPlace::Dialog,
                window,
                cx,
            ));
        }
        let back = |window: &Window| {
            let login = login.clone();
            footer_button(
                "add-account-back",
                "Back",
                FooterRole::Cancel,
                false,
                move |_, _, cx| login.update(cx, |login, cx| login.back(cx)),
                window,
            )
        };
        let buttons = match step {
            LoginStep::Choosing => vec![cancel(window, cx)],
            LoginStep::InProgress | LoginStep::Failed => {
                vec![back(window), cancel(window, cx)]
            }
            LoginStep::Entering { can_submit } => {
                let login = login.clone();
                vec![
                    back(window),
                    cancel(window, cx),
                    footer_button(
                        "add-account-log-in",
                        "Log In",
                        FooterRole::Primary,
                        !can_submit,
                        move |_, _, cx| login.update(cx, |login, cx| login.submit(cx)),
                        window,
                    ),
                ]
            }
        };
        (adding_title, body.into_any_element(), buttons)
    }

    /// Add Account's result: the account named by its email, its plan and limits, and where
    /// its settings came from.
    fn render_account_added(
        &self,
        id: AccountId,
        accounts: &AgentAccounts,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let entry = account_entry(accounts, Some(id));
        let detail = entry
            .email
            .iter()
            .filter(|&email| *email != entry.name.as_ref())
            .chain(&entry.plan)
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ");
        let key = format!("added-{id}");
        let windows = (!entry.windows.is_empty())
            .then(|| render_limit_windows(&key, &entry.windows, crate::clock::now(), cx));
        let copied_from = accounts
            .account(id)
            .and_then(|account| match account.settings_from {
                SettingsSource::Nothing => None,
                SettingsSource::Account(from) => Some(Some(from)),
            })
            .map(|from| account_entry(accounts, from).name);
        let note = match copied_from {
            Some(from) => {
                format!("Its settings were copied from {from}. You can rename it from its ⋯ menu.")
            }
            None => "You can rename it from its ⋯ menu.".to_string(),
        };
        v_flex()
            .debug_selector(|| "add-account-added".into())
            .pt_1p5()
            .gap_3()
            .child(
                v_flex()
                    .rounded_lg()
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.panel_background)
                    .child(
                        h_flex()
                            .px_3()
                            .py_2p5()
                            .gap_3()
                            .child(render_entry_avatar(&entry, px(24.), cx))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_px()
                                    .child(crate::privacy::blur_if_email(
                                        format!("add-account-name-{id}"),
                                        &entry.name,
                                        Label::new(entry.name.clone()).truncate(),
                                        cx,
                                    ))
                                    .when(!detail.is_empty(), |column| {
                                        column.child(crate::privacy::blur_emails_in_text(
                                            &format!("add-account-detail-{id}"),
                                            detail,
                                            |part| {
                                                Label::new(part)
                                                    .size(LabelSize::XSmall)
                                                    .color(Color::Muted)
                                                    .truncate()
                                            },
                                            cx,
                                        ))
                                    }),
                            ),
                    )
                    .children(windows.map(|windows| {
                        div()
                            .px_3()
                            .py_2p5()
                            .border_t_1()
                            .border_color(colors.border)
                            .child(windows)
                    })),
            )
            .child(Label::new(note).size(LabelSize::Small).color(Color::Muted))
            .into_any_element()
    }
}

pub(super) struct AccountDialogState {
    pub(super) view: WeakEntity<AccountDialog>,
    pub(super) content: DialogContent,
    _released: Subscription,
}

/// What an agent's account dialog shows.
pub(super) enum DialogContent {
    /// An account's whole card, `None` being the External account.
    Account(Option<AccountId>),
    Adding(AddingAccount),
}

/// Add Account's dialog, from the request for the account to its result.
pub(super) struct AddingAccount {
    /// The account the server made for the login, once it answers.
    pub(super) account: Option<AccountId>,
    /// The account's login in the dialog, once its session opens.
    pub(super) login: Option<Entity<AgentLogin>>,
    /// Whether a login made here went through, before anything has checked it.
    pub(super) has_logged_in: bool,
}

impl SettingsPage {
    /// Says what a change to an account failed with, by its card or in its dialog.
    pub(super) fn show_account_error(
        &mut self,
        failure: &str,
        error: &anyhow::Error,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = self.agent_panel_mut() {
            panel.account_error = Some(format!("{failure}: {error:#}").into());
            cx.notify();
        }
    }
}

/// Why the last change to an account failed.
pub(super) fn render_account_error(error: SharedString) -> Label {
    Label::new(error).size(LabelSize::Small).color(Color::Error)
}

/// Where an account's card is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CardPlace {
    Page,
    Dialog,
}
