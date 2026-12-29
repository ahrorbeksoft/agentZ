//! Sign In, Create Account, Change Password, and first-sign-in Merge/Replace modal
//! (`design/user-account`, topics 5 B & 8 A).

use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    MouseButton, Subscription, Task,
};
use text_input::{TextInput, TextInputEvent};
use ui::{
    Checkbox, ToggleButtonGroup, ToggleButtonGroupStyle, ToggleButtonSimple, ToggleState,
    prelude::*,
};
use util::ResultExt as _;

use crate::controls::{field_label, reveal_button};
use crate::dialog_layout::{
    DialogFrame, FooterRole, SHEET_TEXT_SIZE, dialog_body, dialog_footer, dialog_heading,
    dialog_input, dialog_line, dialog_surface, dialog_title, footer_button, footer_note, in_sheet,
    toggle_height,
};
use crate::form_fields::{self, tabs_within};
use crate::user_account::{FirstSyncChoice, PendingFirstSync, UserAccountStore};

const KEY_CONTEXT: &str = "UserAccountModal";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
    form_fields::bind_keys(KEY_CONTEXT, cx);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserAccountModalMode {
    SignIn,
    CreateAccount,
    ChangePassword,
    /// The question a first sign-in asks, again: how to combine this device's setup with the
    /// account's.
    FirstSync,
}

/// A field of the form, for what's wrong with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AccountField {
    InviteCode,
    Username,
    CurrentPassword,
    Password,
    ConfirmPassword,
}

/// Why the form can't be sent, or wasn't taken.
struct FormError {
    /// The field it's about, which has it under it; the account server names none.
    field: Option<AccountField>,
    message: SharedString,
}

/// The shortest password an account takes.
const MIN_PASSWORD_LENGTH: usize = 8;

pub struct UserAccountModal {
    mode: UserAccountModalMode,
    invite_code_input: Entity<TextInput>,
    username_input: Entity<TextInput>,
    current_password_input: Entity<TextInput>,
    password_input: Entity<TextInput>,
    confirm_password_input: Entity<TextInput>,
    error: Option<FormError>,
    submitting: Option<Task<()>>,
    first_sync: Option<PendingFirstSync>,
    /// Whether signing in offers Remember me: on the web only (the user's decision of
    /// December 16, 2026); the desktop app always stays signed in.
    offers_remember: bool,
    /// Remember me, unticked to start with: a browser may be a public computer's, and then
    /// nothing of the account outlives the tab (`browser_data.rs`).
    remember: bool,
    /// The dialog's own, for when no field has the keys.
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for UserAccountModal {}

impl Focusable for UserAccountModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.first_sync.is_some() {
            return self.focus_handle.clone();
        }
        match self.mode {
            UserAccountModalMode::FirstSync => self.focus_handle.clone(),
            UserAccountModalMode::ChangePassword => self.current_password_input.focus_handle(cx),
            UserAccountModalMode::SignIn => self.username_input.focus_handle(cx),
            UserAccountModalMode::CreateAccount => self.invite_code_input.focus_handle(cx),
        }
    }
}

impl UserAccountModal {
    pub fn new(mode: UserAccountModalMode, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = |placeholder: &'static str, is_password: bool, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let input = TextInput::new(placeholder, cx).tab_stop();
                if is_password { input.masked() } else { input }
            })
        };
        let invite_code_input = input("Invite code", false, cx);
        let username_input = input("username", false, cx);
        let current_password_input = input("Current password", true, cx);
        let password_input = input("Password", true, cx);
        let confirm_password_input = input("Confirm password", true, cx);
        let mut subscriptions: Vec<Subscription> = [
            &invite_code_input,
            &username_input,
            &current_password_input,
            &password_input,
            &confirm_password_input,
        ]
        .into_iter()
        .map(|input| {
            // What was wrong is being put right.
            cx.subscribe(input, |this, _, event: &TextInputEvent, cx| {
                if matches!(event, TextInputEvent::Changed) {
                    this.error = None;
                    cx.notify();
                }
            })
        })
        .collect();
        // Its Cancel waits while a change is on its way.
        if let Some(store) = UserAccountStore::try_global(cx) {
            subscriptions.push(cx.observe(&store, |_, _, cx| cx.notify()));
        }
        // Another dialog can take its place meanwhile: the change is seen through without it.
        subscriptions.push(cx.on_release(|this, cx| {
            if this.is_committing(cx)
                && let Some(submitting) = this.submitting.take()
            {
                submitting.detach();
            }
        }));
        // The form goes with its field as the question about the first sync takes its place.
        subscriptions.push(cx.on_focus_lost(window, |this, window, cx| {
            window.focus(&this.focus_handle(cx), cx)
        }));
        let first_sync = (mode == UserAccountModalMode::FirstSync)
            .then(|| {
                let store = UserAccountStore::try_global(cx)?;
                store.read(cx).pending_first_sync().cloned()
            })
            .flatten();

        let this = Self {
            mode,
            invite_code_input,
            username_input,
            current_password_input,
            password_input,
            confirm_password_input,
            error: None,
            submitting: None,
            first_sync,
            offers_remember: cfg!(target_family = "wasm"),
            remember: false,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        window.focus(&this.focus_handle(cx), cx);
        this
    }

    /// Cancel and Escape: not while a new password or account is on its way, which the server
    /// may have taken already.
    fn dismiss(&mut self, cx: &mut Context<Self>) {
        if !self.is_committing(cx) {
            cx.emit(DismissEvent);
        }
    }

    fn is_committing(&self, cx: &App) -> bool {
        self.submitting.is_some()
            && UserAccountStore::try_global(cx).is_some_and(|store| store.read(cx).is_committing())
    }

    /// What signing in asks the account to do: the desktop app always remembers it.
    fn remembers(&self) -> bool {
        self.remember || !self.offers_remember
    }

    #[cfg(test)]
    pub(crate) fn offering_remember(mut self) -> Self {
        self.offers_remember = true;
        self
    }

    fn render_remember(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ring = ui::utils::focus_ring(cx);
        let state = if self.remember {
            ToggleState::Selected
        } else {
            ToggleState::Unselected
        };
        h_flex()
            .id("user-account-remember")
            .debug_selector(|| "user-account-remember".into())
            .gap_1p5()
            .px_1()
            .mx(px(-4.))
            .rounded_sm()
            .child(Checkbox::new("user-account-remember-check", state))
            .child(Label::new("Remember me").size(LabelSize::Small))
            .when(self.submitting.is_none(), |row| {
                row.cursor_pointer()
                    .tab_index(0)
                    .focus_visible(move |row| row.shadow(ring))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.remember = !this.remember;
                        cx.notify();
                    }))
            })
    }

    fn set_mode(
        &mut self,
        mode: UserAccountModalMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mode == mode || self.submitting.is_some() {
            return;
        }
        self.mode = mode;
        self.error = None;
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    fn input(&self, field: AccountField) -> &Entity<TextInput> {
        match field {
            AccountField::InviteCode => &self.invite_code_input,
            AccountField::Username => &self.username_input,
            AccountField::CurrentPassword => &self.current_password_input,
            AccountField::Password => &self.password_input,
            AccountField::ConfirmPassword => &self.confirm_password_input,
        }
    }

    /// The form's fields, in the order they show.
    fn fields(&self) -> &'static [AccountField] {
        match self.mode {
            UserAccountModalMode::SignIn => &[AccountField::Username, AccountField::Password],
            UserAccountModalMode::CreateAccount => &[
                AccountField::InviteCode,
                AccountField::Username,
                AccountField::Password,
                AccountField::ConfirmPassword,
            ],
            UserAccountModalMode::ChangePassword => &[
                AccountField::CurrentPassword,
                AccountField::Password,
                AccountField::ConfirmPassword,
            ],
            UserAccountModalMode::FirstSync => &[],
        }
    }

    /// Whether the password is a new one, to be made up and typed twice.
    fn makes_password(&self) -> bool {
        self.fields().contains(&AccountField::ConfirmPassword)
    }

    /// What's wrong with the form as it's filled in, by the first field it's wrong in.
    fn problem(&self, cx: &App) -> Option<(AccountField, &'static str)> {
        self.fields().iter().find_map(|&field| {
            let text = self.input(field).read(cx).text().clone();
            let problem = match field {
                AccountField::InviteCode if text.trim().is_empty() => {
                    "An invite code is required to create an account."
                }
                AccountField::Username if text.trim().is_empty() => "Enter your username.",
                AccountField::Username
                    if self.mode == UserAccountModalMode::CreateAccount
                        && text.trim().len() < 3 =>
                {
                    "Username must be at least 3 characters."
                }
                AccountField::CurrentPassword if text.is_empty() => "Enter your current password.",
                AccountField::Password if self.makes_password() => {
                    if text.len() >= MIN_PASSWORD_LENGTH {
                        return None;
                    }
                    "Password must be at least 8 characters."
                }
                AccountField::Password if text.is_empty() => "Enter your password.",
                AccountField::ConfirmPassword if text != *self.password_input.read(cx).text() => {
                    "Passwords do not match."
                }
                _ => return None,
            };
            Some((field, problem))
        })
    }

    fn can_submit(&self, cx: &App) -> bool {
        if self.submitting.is_some() {
            return false;
        }
        match self.mode {
            UserAccountModalMode::SignIn => {
                !self.username_input.read(cx).text().trim().is_empty()
                    && !self.password_input.read(cx).text().is_empty()
            }
            UserAccountModalMode::CreateAccount => {
                !self.invite_code_input.read(cx).text().trim().is_empty()
                    && !self.username_input.read(cx).text().trim().is_empty()
                    && self.password_input.read(cx).text().len() >= MIN_PASSWORD_LENGTH
                    && !self.confirm_password_input.read(cx).text().is_empty()
            }
            UserAccountModalMode::ChangePassword => {
                !self.current_password_input.read(cx).text().is_empty()
                    && self.password_input.read(cx).text().len() >= MIN_PASSWORD_LENGTH
                    && !self.confirm_password_input.read(cx).text().is_empty()
            }
            UserAccountModalMode::FirstSync => false,
        }
    }

    /// Enter: in a field or the dialog itself it's the main button. A switch or Remember me
    /// with the keys is pressed itself.
    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let is_typing = self
            .fields()
            .iter()
            .any(|&field| self.input(field).focus_handle(cx).is_focused(window));
        if is_typing || self.focus_handle.is_focused(window) {
            self.submit(window, cx);
        } else {
            cx.propagate();
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.first_sync.is_some() {
            self.choose_first_sync(FirstSyncChoice::Merge, cx);
            return;
        }
        if self.submitting.is_some() {
            return;
        }
        if let Some((field, problem)) = self.problem(cx) {
            self.error = Some(FormError {
                field: Some(field),
                message: problem.into(),
            });
            window.focus(&self.input(field).focus_handle(cx), cx);
            cx.notify();
            return;
        }
        let Some(store) = UserAccountStore::try_global(cx) else {
            self.failed("Account service is not initialized.", cx);
            return;
        };

        let invite_code = self.invite_code_input.read(cx).text().trim().to_string();
        let username = self.username_input.read(cx).text().trim().to_string();
        let password = self.password_input.read(cx).text().to_string();
        let current = self.current_password_input.read(cx).text().to_string();
        let remember = self.remembers();

        // True once the first sync has a question to ask.
        let task = match self.mode {
            UserAccountModalMode::SignIn => store.update(cx, |store, cx| {
                store.login(username, password, remember, cx)
            }),
            UserAccountModalMode::CreateAccount => {
                let task = store.update(cx, |store, cx| {
                    store.register(username, password, invite_code, remember, cx)
                });
                cx.spawn(async move |_, _| task.await.map(|()| false))
            }
            UserAccountModalMode::ChangePassword => {
                let task =
                    store.update(cx, |store, cx| store.change_password(current, password, cx));
                cx.spawn(async move |_, _| task.await.map(|()| false))
            }
            UserAccountModalMode::FirstSync => return,
        };
        self.error = None;
        self.submitting = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.submitting = None;
                match result {
                    Ok(true) => {
                        this.first_sync = UserAccountStore::try_global(cx)
                            .and_then(|store| store.read(cx).pending_first_sync().cloned());
                        cx.notify();
                    }
                    Ok(false) => cx.emit(DismissEvent),
                    Err(error) => this.failed(format!("{error:#}"), cx),
                }
            })
            .log_err();
        }));
        cx.notify();
    }

    /// What failed that no field is to blame for.
    fn failed(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.error = Some(FormError {
            field: None,
            message: message.into(),
        });
        cx.notify();
    }

    /// A field with its label over it, an eye to check a password by, and under it what it
    /// takes or what's wrong with it.
    fn render_field(&self, field: AccountField, window: &Window, cx: &App) -> AnyElement {
        let makes_password = self.makes_password();
        let label = match field {
            AccountField::InviteCode => "Invite Code",
            AccountField::Username => "Username",
            AccountField::CurrentPassword => "Current Password",
            AccountField::Password if self.mode == UserAccountModalMode::ChangePassword => {
                "New Password"
            }
            AccountField::Password => "Password",
            AccountField::ConfirmPassword if self.mode == UserAccountModalMode::ChangePassword => {
                "Confirm New Password"
            }
            AccountField::ConfirmPassword => "Confirm Password",
        };
        let error = self
            .error
            .as_ref()
            .filter(|error| error.field == Some(field))
            .map(|error| error.message.clone());
        // A new password's one eye shows both of its fields.
        let eye = match field {
            AccountField::CurrentPassword => Some(reveal_button(
                "user-account-reveal-current",
                std::slice::from_ref(&self.current_password_input),
                cx,
            )),
            AccountField::Password => Some(reveal_button(
                "user-account-reveal",
                &[
                    self.password_input.clone(),
                    self.confirm_password_input.clone(),
                ],
                cx,
            )),
            _ => None,
        };
        let note = (field == AccountField::Password && makes_password)
            .then(|| dialog_line("At least 8 characters."));
        v_flex()
            .gap_1()
            .child(
                field_label(label).when(in_sheet(window), |label| label.size(LabelSize::Default)),
            )
            .child(
                dialog_input(self.input(field), error.is_some(), window, cx)
                    .when(eye.is_some(), |frame| frame.pr_1())
                    .children(eye),
            )
            .map(|column| match error {
                Some(error) => column.child(
                    div()
                        .debug_selector(|| "user-account-field-error".into())
                        .child(dialog_line(error).color(Color::Error)),
                ),
                None => column.children(note),
            })
            .into_any_element()
    }

    fn choose_first_sync(&mut self, choice: FirstSyncChoice, cx: &mut Context<Self>) {
        if let Some(store) = UserAccountStore::try_global(cx) {
            store.update(cx, |store, cx| store.resolve_first_sync(choice, cx));
        }
        cx.emit(DismissEvent);
    }

    fn render_first_sync(
        &self,
        pending: &PendingFirstSync,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors();
        let summary = format!(
            "This device has {}, and your cloud vault has {}. Choose how to combine them:",
            saved_machines(pending.local_machines),
            pending.cloud_machines
        );
        let ring = ui::utils::focus_ring(cx);
        let choice_card = |id: &'static str,
                           title: &'static str,
                           badge: Option<&'static str>,
                           desc: &'static str,
                           choice: FirstSyncChoice| {
            let border = if badge.is_some() {
                colors.border_focused
            } else {
                colors.border
            };
            let ring = ring.clone();
            let picked = choice.clone();
            div()
                .id(id)
                .debug_selector(move || id.into())
                .w_full()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(border)
                .bg(colors.surface_background)
                .hover(|s| s.bg(colors.element_hover))
                .cursor_pointer()
                .tab_index(0)
                .focus_visible(move |card| card.shadow(ring))
                .on_action(cx.listener(move |this, _: &menu::Confirm, _, cx| {
                    this.choose_first_sync(picked.clone(), cx);
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.choose_first_sync(choice.clone(), cx);
                }))
                .child(
                    v_flex()
                        .gap_0p5()
                        .child(h_flex().gap_2().child(Label::new(title)).when_some(
                            badge,
                            |row, text| {
                                row.child(
                                    Label::new(text)
                                        .size(LabelSize::XSmall)
                                        .color(Color::Accent),
                                )
                            },
                        ))
                        .child(Label::new(desc).size(LabelSize::Small).color(Color::Muted)),
                )
        };

        tabs_within(
            dialog_surface(DialogFrame::Card, rems(32.), window, cx),
            &self.focus_handle,
        )
        .track_focus(&self.focus_handle)
        .key_context(KEY_CONTEXT)
        .debug_selector(|| "user-account-modal".into())
        .on_action(cx.listener(Self::confirm))
        .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
        .child(
            dialog_body(window)
                .child(dialog_heading(
                    "Combine Local & Cloud Setup",
                    summary,
                    window,
                    cx,
                ))
                .child(
                    v_flex()
                        .gap_2()
                        .child(choice_card(
                            "first-sync-merge",
                            "Merge with cloud",
                            Some("Recommended"),
                            "Combine machines from both sides and keep the newest preferences.",
                            FirstSyncChoice::Merge,
                        ))
                        .child(choice_card(
                            "first-sync-use-cloud",
                            "Use cloud only",
                            None,
                            "Replace this device's saved machines and settings with your \
                                 cloud vault.",
                            FirstSyncChoice::UseCloud,
                        ))
                        .child(choice_card(
                            "first-sync-push-local",
                            "Keep this device",
                            None,
                            "Upload this device's setup and overwrite the existing cloud vault.",
                            FirstSyncChoice::PushLocal,
                        )),
                ),
        )
        .child(dialog_footer(
            None,
            vec![footer_button(
                "first-sync-later",
                "Decide Later",
                FooterRole::Cancel,
                false,
                cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                window,
            )],
            window,
            cx,
        ))
    }
}

impl Render for UserAccountModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(pending) = &self.first_sync {
            return self
                .render_first_sync(pending, window, cx)
                .into_any_element();
        }
        if self.mode == UserAccountModalMode::FirstSync {
            // Answered meanwhile, on another device or in another window.
            let modal = cx.weak_entity();
            cx.defer(move |cx| {
                modal.update(cx, |_, cx| cx.emit(DismissEvent)).log_err();
            });
            return div().into_any_element();
        }
        let sheet = in_sheet(window);

        let colors = cx.theme().colors();
        let divider = colors.border;
        let is_submitting = self.submitting.is_some();
        let can_submit = self.can_submit(cx);

        let (title, subtitle, submit_label, busy_label) = match self.mode {
            UserAccountModalMode::SignIn => (
                "Sign In to agentZ",
                "Sync your encrypted machines, device tokens, and preferences across devices.",
                "Sign In",
                "Signing in…",
            ),
            UserAccountModalMode::CreateAccount => (
                "Create agentZ Account",
                "Invite-only for now. Your password encrypts your vault on this device before syncing to agent.1lc.uz.",
                "Create Account",
                "Creating account…",
            ),
            UserAccountModalMode::ChangePassword => (
                "Change Password",
                "Re-encrypts your cloud vault with your new password and signs out other devices.",
                "Update Password",
                "Re-encrypting vault…",
            ),
            UserAccountModalMode::FirstSync => ("", "", "", ""),
        };

        let (note, note_color): (SharedString, Color) = match &self.error {
            Some(error) if error.field.is_none() => (error.message.clone(), Color::Error),
            _ if is_submitting => (busy_label.into(), Color::Muted),
            _ => (
                "End-to-end encrypted. Forgotten passwords cannot be recovered.".into(),
                Color::Muted,
            ),
        };

        let show_mode_toggle = self.mode != UserAccountModalMode::ChangePassword;
        let mode_toggle = show_mode_toggle.then(|| {
            let entity = cx.entity().downgrade();
            let sign_in_entity = entity.clone();
            let create_entity = entity;
            let selected = if self.mode == UserAccountModalMode::SignIn {
                0
            } else {
                1
            };
            div().rounded_md().border_1().border_color(divider).child(
                ToggleButtonGroup::single_row(
                    "user-account-mode",
                    [
                        ToggleButtonSimple::new("Sign In", move |_, window, cx| {
                            let _ = sign_in_entity.update(cx, |this, cx| {
                                this.set_mode(UserAccountModalMode::SignIn, window, cx)
                            });
                        }),
                        ToggleButtonSimple::new("Create Account", move |_, window, cx| {
                            let _ = create_entity.update(cx, |this, cx| {
                                this.set_mode(UserAccountModalMode::CreateAccount, window, cx)
                            });
                        }),
                    ],
                )
                .style(ToggleButtonGroupStyle::Filled)
                // Before the fields, as it shows.
                .tab_index(&mut -2)
                .when(sheet, |group| {
                    group
                        .full_width()
                        .size(toggle_height())
                        .label_size(SHEET_TEXT_SIZE)
                })
                .selected_index(selected),
            )
        });

        let mut fields = v_flex().gap_3().children(
            self.fields()
                .iter()
                .map(|&field| self.render_field(field, window, cx)),
        );

        if self.offers_remember && self.mode != UserAccountModalMode::ChangePassword {
            fields = fields.child(self.render_remember(cx));
        }

        tabs_within(
            dialog_surface(DialogFrame::Card, rems(32.), window, cx),
            &self.focus_handle,
        )
        .track_focus(&self.focus_handle)
        .key_context(KEY_CONTEXT)
        .debug_selector(|| "user-account-modal".into())
        .on_action(cx.listener(Self::confirm))
        .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.dismiss(cx)))
        .child(
            dialog_body(window)
                .child(if sheet {
                    // The toggle goes on its own row: beside the title it pushed it
                    // off the sheet.
                    v_flex()
                        .gap_2()
                        .child(dialog_heading(title, subtitle, window, cx))
                        .children(mode_toggle)
                } else {
                    v_flex()
                        .gap_1()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(dialog_title(title, window, cx))
                                .children(mode_toggle),
                        )
                        .child(dialog_line(subtitle))
                })
                .child(fields),
        )
        .child(dialog_footer(
            Some(footer_note(note, note_color)),
            vec![
                footer_button(
                    "user-account-cancel",
                    "Cancel",
                    FooterRole::Cancel,
                    self.is_committing(cx),
                    cx.listener(|this, _, _, cx| this.dismiss(cx)),
                    window,
                ),
                footer_button(
                    "user-account-submit",
                    submit_label,
                    FooterRole::Primary,
                    !can_submit,
                    cx.listener(|this, _, window, cx| this.submit(window, cx)),
                    window,
                ),
            ],
            window,
            cx,
        ))
        .into_any_element()
    }
}

/// "1 saved machine", "3 saved machines".
pub(crate) fn saved_machines(count: usize) -> String {
    if count == 1 {
        "1 saved machine".into()
    } else {
        format!("{count} saved machines")
    }
}

#[cfg(test)]
pub(crate) mod tests;
