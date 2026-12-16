//! Sign In, Create Account, Change Password, and first-sign-in Merge/Replace modal
//! (`design/user-account`, topics 5 B & 8 A). Uses the same compact dialog frame as `PairModal`.

use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, Task,
};
use text_input::TextInput;
use ui::{
    Checkbox, ToggleButtonGroup, ToggleButtonGroupStyle, ToggleButtonSimple, ToggleState,
    prelude::*,
};

use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_field, dialog_footer, dialog_surface, footer_button, in_sheet,
    sheet_title,
};
use crate::form_fields::{self, FocusNextField, FocusPreviousField};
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
}

pub struct UserAccountModal {
    mode: UserAccountModalMode,
    invite_code_input: Entity<TextInput>,
    username_input: Entity<TextInput>,
    current_password_input: Entity<TextInput>,
    password_input: Entity<TextInput>,
    confirm_password_input: Entity<TextInput>,
    error: Option<SharedString>,
    submitting: Option<Task<()>>,
    first_sync: Option<PendingFirstSync>,
    /// Whether signing in offers Remember me: on the web only (the user's decision of
    /// December 16, 2026); the desktop app always stays signed in.
    offers_remember: bool,
    /// Remember me, unticked to start with: a browser may be a public computer's, and then
    /// nothing of the account outlives the tab (`browser_data.rs`).
    remember: bool,
}

impl EventEmitter<DismissEvent> for UserAccountModal {}

impl Focusable for UserAccountModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.mode {
            UserAccountModalMode::ChangePassword => self.current_password_input.focus_handle(cx),
            UserAccountModalMode::SignIn => self.username_input.focus_handle(cx),
            UserAccountModalMode::CreateAccount => self.invite_code_input.focus_handle(cx),
        }
    }
}

impl UserAccountModal {
    pub fn new(mode: UserAccountModalMode, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let invite_code_input = cx.new(|cx| TextInput::new("Invite code", cx));
        let username_input = cx.new(|cx| TextInput::new("username", cx));
        let current_password_input = cx.new(|cx| TextInput::new("Current password", cx).masked());
        let password_input = cx.new(|cx| TextInput::new("Password", cx).masked());
        let confirm_password_input = cx.new(|cx| TextInput::new("Confirm password", cx).masked());

        match mode {
            UserAccountModalMode::ChangePassword => {
                window.focus(&current_password_input.focus_handle(cx), cx);
            }
            UserAccountModalMode::SignIn => {
                window.focus(&username_input.focus_handle(cx), cx);
            }
            UserAccountModalMode::CreateAccount => {
                window.focus(&invite_code_input.focus_handle(cx), cx);
            }
        }

        Self {
            mode,
            invite_code_input,
            username_input,
            current_password_input,
            password_input,
            confirm_password_input,
            error: None,
            submitting: None,
            first_sync: None,
            offers_remember: cfg!(target_family = "wasm"),
            remember: false,
        }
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
        div()
            .debug_selector(|| "user-account-remember".into())
            .child(
                Checkbox::new(
                    "user-account-remember",
                    if self.remember {
                        ToggleState::Selected
                    } else {
                        ToggleState::Unselected
                    },
                )
                .label("Remember me")
                .label_size(LabelSize::Small)
                .disabled(self.submitting.is_some())
                .on_click(cx.listener(|this, state: &ToggleState, _, cx| {
                    this.remember = *state == ToggleState::Selected;
                    cx.notify();
                })),
            )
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

    fn fields(&self, cx: &App) -> Vec<FocusHandle> {
        match self.mode {
            UserAccountModalMode::SignIn => vec![
                self.username_input.focus_handle(cx),
                self.password_input.focus_handle(cx),
            ],
            UserAccountModalMode::CreateAccount => vec![
                self.invite_code_input.focus_handle(cx),
                self.username_input.focus_handle(cx),
                self.password_input.focus_handle(cx),
                self.confirm_password_input.focus_handle(cx),
            ],
            UserAccountModalMode::ChangePassword => vec![
                self.current_password_input.focus_handle(cx),
                self.password_input.focus_handle(cx),
                self.confirm_password_input.focus_handle(cx),
            ],
        }
    }

    fn focus_next_field(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.fields(cx);
        form_fields::focus_next_field(&fields, forward, window, cx);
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
                    && self.password_input.read(cx).text().len() >= 8
                    && !self.confirm_password_input.read(cx).text().is_empty()
            }
            UserAccountModalMode::ChangePassword => {
                !self.current_password_input.read(cx).text().is_empty()
                    && self.password_input.read(cx).text().len() >= 8
                    && !self.confirm_password_input.read(cx).text().is_empty()
            }
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        if self.first_sync.is_some() {
            self.choose_first_sync(FirstSyncChoice::Merge, cx);
            return;
        }
        if self.submitting.is_some() {
            return;
        }
        let Some(store) = UserAccountStore::try_global(cx) else {
            self.error = Some("Account service is not initialized.".into());
            cx.notify();
            return;
        };

        let invite_code = self.invite_code_input.read(cx).text().trim().to_string();
        let username = self.username_input.read(cx).text().trim().to_string();
        let password = self.password_input.read(cx).text().to_string();
        let confirm = self.confirm_password_input.read(cx).text().to_string();
        let current = self.current_password_input.read(cx).text().to_string();

        match self.mode {
            UserAccountModalMode::SignIn => {
                if username.is_empty() || password.is_empty() {
                    self.error = Some("Enter both username and password.".into());
                    cx.notify();
                    return;
                }
                self.error = None;
                let remember = self.remembers();
                let task = store.update(cx, |store, cx| {
                    store.login(username, password, remember, cx)
                });
                self.submitting = Some(cx.spawn(async move |this, cx| {
                    let result = task.await;
                    let _ = this.update(cx, |this, cx| {
                        this.submitting = None;
                        match result {
                            Ok(true) => {
                                this.first_sync = UserAccountStore::try_global(cx)
                                    .and_then(|s| s.read(cx).pending_first_sync().cloned());
                                cx.notify();
                            }
                            Ok(false) => {
                                cx.emit(DismissEvent);
                            }
                            Err(err) => {
                                this.error = Some(format!("{err:#}").into());
                                cx.notify();
                            }
                        }
                    });
                }));
                cx.notify();
            }
            UserAccountModalMode::CreateAccount => {
                if invite_code.is_empty() {
                    self.error = Some("An invite code is required to create an account.".into());
                    cx.notify();
                    return;
                }
                if username.len() < 3 {
                    self.error = Some("Username must be at least 3 characters.".into());
                    cx.notify();
                    return;
                }
                if password.len() < 8 {
                    self.error = Some("Password must be at least 8 characters.".into());
                    cx.notify();
                    return;
                }
                if password != confirm {
                    self.error = Some("Passwords do not match.".into());
                    cx.notify();
                    return;
                }
                self.error = None;
                let remember = self.remembers();
                let task = store.update(cx, |store, cx| {
                    store.register(username, password, invite_code, remember, cx)
                });
                self.submitting = Some(cx.spawn(async move |this, cx| {
                    let result = task.await;
                    let _ = this.update(cx, |this, cx| {
                        this.submitting = None;
                        match result {
                            Ok(()) => cx.emit(DismissEvent),
                            Err(err) => {
                                this.error = Some(format!("{err:#}").into());
                                cx.notify();
                            }
                        }
                    });
                }));
                cx.notify();
            }
            UserAccountModalMode::ChangePassword => {
                if current.is_empty() {
                    self.error = Some("Enter your current password.".into());
                    cx.notify();
                    return;
                }
                if password.len() < 8 {
                    self.error = Some("New password must be at least 8 characters.".into());
                    cx.notify();
                    return;
                }
                if password != confirm {
                    self.error = Some("New passwords do not match.".into());
                    cx.notify();
                    return;
                }
                self.error = None;
                let task =
                    store.update(cx, |store, cx| store.change_password(current, password, cx));
                self.submitting = Some(cx.spawn(async move |this, cx| {
                    let result = task.await;
                    let _ = this.update(cx, |this, cx| {
                        this.submitting = None;
                        match result {
                            Ok(()) => cx.emit(DismissEvent),
                            Err(err) => {
                                this.error = Some(format!("{err:#}").into());
                                cx.notify();
                            }
                        }
                    });
                }));
                cx.notify();
            }
        }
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
            "This device has {} saved machine(s), and your cloud vault has {}. Choose how to combine them:",
            pending.local_machines, pending.cloud_machines
        );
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
            div()
                .id(id)
                .w_full()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(border)
                .bg(colors.surface_background)
                .hover(|s| s.bg(colors.element_hover))
                .cursor_pointer()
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

        dialog_surface(DialogFrame::Picker, rems(32.), window, cx)
            .key_context(KEY_CONTEXT)
            .debug_selector(|| "user-account-modal".into())
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .child(
                v_flex()
                    .px_4()
                    .pt_3()
                    .pb_2()
                    .gap_1()
                    .child(Label::new("Combine Local & Cloud Setup"))
                    .child(
                        Label::new(summary)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
            )
            .child(
                v_flex()
                    .px_4()
                    .py_2()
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
                        "Replace this device's saved machines and settings with your cloud vault.",
                        FirstSyncChoice::UseCloud,
                    ))
                    .child(choice_card(
                        "first-sync-push-local",
                        "Keep this device",
                        None,
                        "Upload this device's setup and overwrite the existing cloud vault.",
                        FirstSyncChoice::PushLocal,
                    )),
            )
            .map(|this| {
                if in_sheet(window) {
                    this.child(dialog_footer(
                        None,
                        vec![footer_button(
                            "first-sync-later",
                            "Decide later",
                            FooterRole::Cancel,
                            false,
                            cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                            window,
                        )],
                        window,
                        cx,
                    ))
                } else {
                    this.child(
                        h_flex()
                            .mt_1()
                            .px_4()
                            .py_2()
                            .justify_end()
                            .border_t_1()
                            .border_color(colors.border)
                            .child(
                                Button::new("first-sync-later", "Decide later")
                                    .style(ButtonStyle::Subtle)
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                            ),
                    )
                }
            })
    }
}

impl Render for UserAccountModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(pending) = &self.first_sync {
            return self
                .render_first_sync(pending, window, cx)
                .into_any_element();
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
        };

        let (note, note_color): (SharedString, Color) = match &self.error {
            Some(err) => (err.clone(), Color::Error),
            None if is_submitting => (busy_label.into(), Color::Muted),
            None => (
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
                .when(sheet, |group| group.full_width())
                .selected_index(selected),
            )
        });

        let field = |label: &'static str, input: &Entity<TextInput>| {
            dialog_field(label, None, input.clone(), window, cx)
        };
        let mut fields = v_flex().px_4().py_2().gap_3();
        match self.mode {
            UserAccountModalMode::SignIn => {
                fields = fields
                    .child(field("Username", &self.username_input))
                    .child(field("Password", &self.password_input));
            }
            UserAccountModalMode::CreateAccount => {
                fields = fields
                    .child(field("Invite Code", &self.invite_code_input))
                    .child(field("Username", &self.username_input))
                    .child(field("Password", &self.password_input))
                    .child(field("Confirm Password", &self.confirm_password_input));
            }
            UserAccountModalMode::ChangePassword => {
                fields = fields
                    .child(field("Current Password", &self.current_password_input))
                    .child(field("New Password", &self.password_input))
                    .child(field("Confirm New Password", &self.confirm_password_input));
            }
        }

        if self.offers_remember && self.mode != UserAccountModalMode::ChangePassword {
            fields = fields.child(self.render_remember(cx));
        }

        dialog_surface(DialogFrame::Picker, rems(32.), window, cx)
            .key_context(KEY_CONTEXT)
            .debug_selector(|| "user-account-modal".into())
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(|this, _: &FocusNextField, window, cx| {
                this.focus_next_field(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusPreviousField, window, cx| {
                this.focus_next_field(false, window, cx)
            }))
            .child(v_flex().px_4().pt_3().pb_2().gap_2().map(|header| {
                let title_label: AnyElement = if sheet {
                    sheet_title(title, cx).into_any_element()
                } else {
                    Label::new(title).into_any_element()
                };
                if sheet {
                    // The toggle goes on its own row: beside the title it pushed it
                    // off the sheet.
                    header
                        .child(title_label)
                        .child(
                            Label::new(subtitle)
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                        .children(mode_toggle)
                } else {
                    header
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(title_label)
                                .children(mode_toggle),
                        )
                        .child(
                            Label::new(subtitle)
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                }
            }))
            .child(fields)
            .child(dialog_footer(
                Some(
                    Label::new(note)
                        .size(LabelSize::Small)
                        .color(note_color)
                        .into_any_element(),
                ),
                vec![
                    div()
                        .debug_selector(|| "user-account-cancel".into())
                        .child(footer_button(
                            "user-account-cancel",
                            "Cancel",
                            FooterRole::Cancel,
                            false,
                            cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                            window,
                        ))
                        .into_any_element(),
                    div()
                        .debug_selector(|| "user-account-submit".into())
                        .child(footer_button(
                            "user-account-submit",
                            submit_label,
                            FooterRole::Primary,
                            !can_submit,
                            cx.listener(|this, _, window, cx| {
                                this.confirm(&menu::Confirm, window, cx)
                            }),
                            window,
                        ))
                        .into_any_element(),
                ],
                window,
                cx,
            ))
            .into_any_element()
    }
}
