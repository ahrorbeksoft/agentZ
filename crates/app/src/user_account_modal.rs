//! Signing in to agentZ, creating an account and changing its password, one column with one
//! button (`design/december-29`, topic 1 A), and the first sign-in's question of how to combine
//! this device's setup with the account's (`design/user-account`, topic 5 B).

use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyBinding, MouseButton, Subscription, Task, img,
};
use text_input::{TextInput, TextInputEvent};
use ui::{Checkbox, ToggleState, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::controls::{ActionButton, ActionSize, ActionStyle, error_line, field_label};
use crate::dialog_layout::{
    DialogFrame, SHEET_TITLE_SIZE, dialog_body, dialog_input, dialog_surface, in_sheet,
};
use crate::user_account::{
    ApiError, FirstSyncChoice, PendingFirstSync, UserAccountStore, WrongVaultKey,
};

const KEY_CONTEXT: &str = "UserAccountModal";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserAccountModalMode {
    SignIn,
    CreateAccount,
    ChangePassword,
}

/// A field of the dialog, for a mistake to show under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    InviteCode,
    Username,
    CurrentPassword,
    Password,
    ConfirmPassword,
}

/// What went wrong: with a field, or with none when it's the connection or the server.
struct Mistake {
    field: Option<Field>,
    text: SharedString,
}

impl Mistake {
    fn in_field(field: Field, text: impl Into<SharedString>) -> Self {
        Self {
            field: Some(field),
            text: text.into(),
        }
    }

    /// What the account server or the way there said, under the field it's about.
    fn of(error: &anyhow::Error, mode: UserAccountModalMode) -> Self {
        let not_current =
            || Self::in_field(Field::CurrentPassword, "Current password is incorrect.");
        if mode == UserAccountModalMode::ChangePassword && error.is::<WrongVaultKey>() {
            return not_current();
        }
        let Some(answer) = error.downcast_ref::<ApiError>() else {
            return Self {
                field: None,
                text: format!("{error:#}").into(),
            };
        };
        let said = answer.message.to_lowercase();
        let is_refused = answer.status.as_u16() == 401;
        match mode {
            UserAccountModalMode::SignIn if is_refused => {
                Self::in_field(Field::Password, "Wrong username or password.")
            }
            UserAccountModalMode::ChangePassword
                if is_refused && said.contains("password is incorrect") =>
            {
                not_current()
            }
            UserAccountModalMode::CreateAccount if said.contains("invite code") => {
                Self::in_field(Field::InviteCode, answer.message.clone())
            }
            UserAccountModalMode::SignIn | UserAccountModalMode::CreateAccount
                if said.contains("username") =>
            {
                Self::in_field(Field::Username, answer.message.clone())
            }
            _ => Self {
                field: None,
                text: answer.message.clone().into(),
            },
        }
    }
}

pub struct UserAccountModal {
    mode: UserAccountModalMode,
    invite_code_input: Entity<TextInput>,
    username_input: Entity<TextInput>,
    current_password_input: Entity<TextInput>,
    password_input: Entity<TextInput>,
    confirm_password_input: Entity<TextInput>,
    mistake: Option<Mistake>,
    submitting: Option<Task<()>>,
    first_sync: Option<PendingFirstSync>,
    /// The card's own, for the first sync's question, which has no field.
    focus_handle: FocusHandle,
    /// Whether signing in offers Remember me: on the web only (the user's decision of
    /// December 16, 2026); the desktop app always stays signed in.
    offers_remember: bool,
    /// Remember me, unticked to start with: a browser may be a public computer's, and then
    /// nothing of the account outlives the tab (`browser_data.rs`).
    remember: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for UserAccountModal {}

impl Focusable for UserAccountModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.first_sync.is_some() {
            return self.focus_handle.clone();
        }
        match self.mode {
            UserAccountModalMode::ChangePassword => self.current_password_input.focus_handle(cx),
            UserAccountModalMode::SignIn => self.username_input.focus_handle(cx),
            UserAccountModalMode::CreateAccount => self.invite_code_input.focus_handle(cx),
        }
    }
}

impl UserAccountModal {
    pub fn new(mode: UserAccountModalMode, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Their labels say what goes in them.
        let invite_code_input = cx.new(|cx| TextInput::new("", cx));
        let username_input = cx.new(|cx| TextInput::new("", cx));
        let current_password_input = cx.new(|cx| TextInput::new("", cx).masked());
        let password_input = cx.new(|cx| TextInput::new("", cx).masked());
        let confirm_password_input = cx.new(|cx| TextInput::new("", cx).masked());
        let mut subscriptions: Vec<Subscription> = [
            &invite_code_input,
            &username_input,
            &current_password_input,
            &password_input,
            &confirm_password_input,
        ]
        .map(|input| {
            cx.subscribe(input, |this, _, event: &TextInputEvent, cx| {
                // It's being put right.
                if matches!(event, TextInputEvent::Changed) {
                    this.mistake = None;
                }
                cx.notify();
            })
        })
        .into();
        // It doesn't close while a change is on its way.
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

        let this = Self {
            mode,
            invite_code_input,
            username_input,
            current_password_input,
            password_input,
            confirm_password_input,
            mistake: None,
            submitting: None,
            // Settings asks again what was put off: signed in, there's nothing else to ask.
            first_sync: UserAccountStore::try_global(cx)
                .filter(|_| mode == UserAccountModalMode::SignIn)
                .and_then(|store| store.read(cx).pending_first_sync().cloned()),
            focus_handle: cx.focus_handle(),
            offers_remember: cfg!(target_family = "wasm"),
            remember: false,
            _subscriptions: subscriptions,
        };
        window.focus(&this.focus_handle(cx), cx);
        this
    }

    /// Whether a new password or account is on its way, which the server may have taken already.
    fn is_committing(&self, cx: &App) -> bool {
        self.submitting.is_some()
            && UserAccountStore::try_global(cx).is_some_and(|store| store.read(cx).is_committing())
    }

    /// Escape and the ×: not while a change is being made.
    fn dismiss(&mut self, cx: &mut Context<Self>) {
        if !self.is_committing(cx) {
            cx.emit(DismissEvent);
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
        self.mistake = None;
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    /// Whether something typed in it would be lost with it.
    pub(crate) fn holds_draft(&self, cx: &App) -> bool {
        // Signed in, the fields are done with.
        if self.first_sync.is_some() {
            return false;
        }
        [
            &self.invite_code_input,
            &self.username_input,
            &self.current_password_input,
            &self.password_input,
            &self.confirm_password_input,
        ]
        .iter()
        .any(|input| !input.read(cx).text().is_empty())
    }

    fn input(&self, field: Field) -> &Entity<TextInput> {
        match field {
            Field::InviteCode => &self.invite_code_input,
            Field::Username => &self.username_input,
            Field::CurrentPassword => &self.current_password_input,
            Field::Password => &self.password_input,
            Field::ConfirmPassword => &self.confirm_password_input,
        }
    }

    /// The fields the dialog shows, in their order, with their labels and what's asked of them.
    fn fields(&self) -> &'static [(Field, &'static str, Option<&'static str>)] {
        const EIGHT: Option<&str> = Some("At least 8 characters");
        match self.mode {
            UserAccountModalMode::SignIn => &[
                (Field::Username, "Username", None),
                (Field::Password, "Password", None),
            ],
            UserAccountModalMode::CreateAccount => &[
                (Field::InviteCode, "Invite code", None),
                (
                    Field::Username,
                    "Username",
                    Some("3 to 32 letters, numbers, dots, dashes or underscores"),
                ),
                (Field::Password, "Password", EIGHT),
                (Field::ConfirmPassword, "Confirm password", None),
            ],
            UserAccountModalMode::ChangePassword => &[
                (Field::CurrentPassword, "Current password", None),
                (Field::Password, "New password", EIGHT),
                (Field::ConfirmPassword, "Confirm new password", None),
            ],
        }
    }

    /// The first field with something wrong in it, before anything is sent.
    fn find_mistake(&self, cx: &App) -> Option<Mistake> {
        let text = |field| self.input(field).read(cx).text();
        let is_new = self.mode != UserAccountModalMode::SignIn;
        self.fields().iter().find_map(|(field, _, _)| {
            let wrong = match field {
                Field::InviteCode if text(*field).trim().is_empty() => "Enter your invite code.",
                Field::Username if text(*field).trim().is_empty() => "Enter your username.",
                Field::Username if is_new && text(*field).trim().chars().count() < 3 => {
                    "It takes at least 3 characters."
                }
                Field::CurrentPassword if text(*field).is_empty() => "Enter your current password.",
                Field::Password if text(*field).is_empty() => "Enter a password.",
                Field::Password if is_new && text(*field).len() < 8 => {
                    "It takes at least 8 characters."
                }
                Field::ConfirmPassword if text(*field) != text(Field::Password) => {
                    "The passwords don't match."
                }
                _ => return None,
            };
            Some(Mistake::in_field(*field, wrong))
        })
    }

    /// Shows what's wrong, with the cursor in the field to put right.
    fn show_mistake(&mut self, mistake: Mistake, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = mistake.field {
            window.focus(&self.input(field).focus_handle(cx), cx);
        }
        self.mistake = Some(mistake);
        cx.notify();
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.first_sync.is_some() {
            self.choose_first_sync(FirstSyncChoice::Merge, cx);
            return;
        }
        if self.submitting.is_some() {
            return;
        }
        if let Some(mistake) = self.find_mistake(cx) {
            self.show_mistake(mistake, window, cx);
            return;
        }
        let Some(store) = UserAccountStore::try_global(cx) else {
            log::error!("the account store isn't there");
            return;
        };
        self.mistake = None;
        let text = |field| self.input(field).read(cx).text().to_string();
        let username = text(Field::Username).trim().to_string();
        let password = text(Field::Password);
        let invite_code = text(Field::InviteCode).trim().to_string();
        let current = text(Field::CurrentPassword);
        let remember = self.remembers();
        let mode = self.mode;
        // Whether the first sync's question follows.
        let task: Task<anyhow::Result<bool>> = store.update(cx, |store, cx| match mode {
            UserAccountModalMode::SignIn => store.login(username, password, remember, cx),
            UserAccountModalMode::CreateAccount => {
                let created = store.register(username, password, invite_code, remember, cx);
                cx.spawn(async move |_, _| created.await.map(|()| false))
            }
            UserAccountModalMode::ChangePassword => {
                let changed = store.change_password(current, password, cx);
                cx.spawn(async move |_, _| changed.await.map(|()| false))
            }
        });
        self.submitting = Some(cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.submitting = None;
                match result {
                    Ok(true) => {
                        this.first_sync = UserAccountStore::try_global(cx)
                            .and_then(|store| store.read(cx).pending_first_sync().cloned());
                        window.focus(&this.focus_handle(cx), cx);
                        cx.notify();
                    }
                    Ok(false) => cx.emit(DismissEvent),
                    Err(error) => {
                        log::warn!("the account: {error:#}");
                        this.show_mistake(Mistake::of(&error, mode), window, cx);
                    }
                }
            })
            .log_err();
        }));
        cx.notify();
    }

    /// The agentZ icon, the title and what an account is for, down the middle.
    fn render_head(
        title: &'static str,
        line: impl Into<SharedString>,
        window: &Window,
        cx: &App,
    ) -> impl IntoElement {
        v_flex()
            .items_center()
            .child(img("images/app_icon.png").size(px(40.)).flex_none())
            .child(
                div()
                    .debug_selector(|| "user-account-title".into())
                    .mt(px(10.))
                    .line_height(rems_from_px(20_f32))
                    .text_size(if in_sheet(window) {
                        SHEET_TITLE_SIZE.into()
                    } else {
                        gpui::AbsoluteLength::from(rems_from_px(16_f32))
                    })
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().colors().text)
                    .child(title),
            )
            .child(div().mt(px(6.)).text_center().child(muted(line)))
    }

    fn render_field(
        &self,
        field: Field,
        label: &'static str,
        rule: Option<&'static str>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let input = self.input(field);
        let mistake = self
            .mistake
            .as_ref()
            .filter(|mistake| mistake.field == Some(field))
            .map(|mistake| mistake.text.clone());
        let sheet = in_sheet(window);
        let is_password = !matches!(field, Field::InviteCode | Field::Username);
        let eye = is_password.then(|| {
            let is_masked = input.read(cx).is_masked();
            let input = input.clone();
            // Tab goes on to the next field, past it.
            div()
                .id(SharedString::from(format!("user-account-show-{label}")))
                .debug_selector(move || format!("user-account-show-{label}"))
                .flex_none()
                .map(|eye| {
                    if sheet {
                        eye.p(px(12.)).mr(px(-8.))
                    } else {
                        eye.p(px(4.)).mr(px(-4.))
                    }
                })
                .rounded_sm()
                .cursor_pointer()
                .skip_tab_scope()
                // The field keeps the keyboard.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .hover(|style| style.bg(cx.theme().colors().ghost_element_hover))
                .tooltip(Tooltip::text(if is_masked {
                    "Show Password"
                } else {
                    "Hide Password"
                }))
                .on_click(move |_, _, cx| {
                    input.update(cx, |input, cx| input.set_masked(!is_masked, cx))
                })
                .child(
                    Icon::new(if is_masked {
                        IconName::Eye
                    } else {
                        IconName::EyeOff
                    })
                    .size(IconSize::Small)
                    .color(Color::Muted),
                )
        });
        let under = match (mistake.clone(), rule) {
            (Some(text), _) => Some(
                error_line(text)
                    .debug_selector(move || format!("user-account-mistake-{label}"))
                    .into_any_element(),
            ),
            (None, Some(rule)) => Some(muted(rule).into_any_element()),
            (None, None) => None,
        };
        v_flex()
            .child(field_label(label).when(sheet, |label| label.size(LabelSize::Default)))
            .child(
                dialog_input(input, mistake.is_some(), window, cx)
                    .mt(px(3.))
                    // Taller than a form's, as the button under them is.
                    .when(!sheet, |frame| frame.h(px(34.)).px(px(10.)))
                    .children(eye),
            )
            .children(under.map(|under| div().mt(px(5.)).child(under)))
    }

    /// "New here? Create an account", the other way in.
    fn render_other_way(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (question, label, mode) = match self.mode {
            UserAccountModalMode::SignIn => (
                "New here?",
                "Create an account",
                UserAccountModalMode::CreateAccount,
            ),
            UserAccountModalMode::CreateAccount => {
                ("Have an account?", "Sign in", UserAccountModalMode::SignIn)
            }
            UserAccountModalMode::ChangePassword => return None,
        };
        let accent = cx.theme().colors().text_accent;
        Some(
            h_flex()
                .justify_center()
                .gap_1()
                .child(muted(question))
                .child(
                    div()
                        .id("user-account-other-way")
                        .debug_selector(|| "user-account-other-way".into())
                        // Room for the focus ring around the words.
                        .px_1()
                        .mx(px(-4.))
                        .rounded_sm()
                        .cursor_pointer()
                        .text_size(rems_from_px(NOTE_SIZE))
                        .text_color(accent)
                        .hover(|style| style.underline())
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.set_mode(mode, window, cx)),
                        )
                        .child(label),
                ),
        )
    }

    fn choose_first_sync(&mut self, choice: FirstSyncChoice, cx: &mut Context<Self>) {
        if let Some(store) = UserAccountStore::try_global(cx) {
            store.update(cx, |store, cx| store.resolve_first_sync(choice, cx));
        }
        cx.emit(DismissEvent);
    }

    /// How to combine this device's setup with the account's, each way saying what it does to
    /// both (`design/user-account`, topic 5 B).
    fn render_first_sync(
        &self,
        pending: &PendingFirstSync,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let (device, device_first) = THIS_DEVICE;
        let summary = setups_differ(pending);
        let choice_card = |id: &'static str,
                           title: String,
                           is_recommended: bool,
                           description: String,
                           choice: FirstSyncChoice| {
            v_flex()
                .id(id)
                .debug_selector(move || id.into())
                .w_full()
                .gap_0p5()
                .px_3()
                .py(px(10.))
                .rounded_lg()
                .border_1()
                .border_color(if is_recommended {
                    colors.border_focused
                } else {
                    colors.border
                })
                .hover(|style| style.bg(colors.element_hover))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.choose_first_sync(choice.clone(), cx);
                }))
                .child(
                    h_flex()
                        .justify_between()
                        .gap_2()
                        .child(Label::new(title))
                        .when(is_recommended, |row| {
                            row.child(
                                Label::new("Recommended")
                                    .size(LabelSize::XSmall)
                                    .color(Color::Accent),
                            )
                        }),
                )
                .child(muted(description))
        };
        // A browser keeps none of the settings it had: the account's come first there.
        let merged_settings = if cfg!(target_family = "wasm") {
            "becomes the account's"
        } else {
            "stays as it is here"
        };
        let choices = v_flex()
            .gap_2()
            .child(choice_card(
                "first-sync-merge",
                "Merge".into(),
                true,
                format!(
                    "Keeps the machines and shared skills of both. A setting made on both sides {merged_settings}."
                ),
                FirstSyncChoice::Merge,
            ))
            .child(choice_card(
                "first-sync-use-cloud",
                "Use the account's".into(),
                false,
                format!(
                    "{} becomes a copy of your account. Its own machines and settings go.",
                    device_first
                ),
                FirstSyncChoice::UseCloud,
            ))
            .child(choice_card(
                "first-sync-push-local",
                "Keep this device".into(),
                false,
                format!(
                    "Your account becomes a copy of {device}. The machine lists and shared \
                     skills of your other computers go from the account too."
                ),
                FirstSyncChoice::PushLocal,
            ));

        self.render_card(window, cx)
            .child(
                Self::card_body(window)
                    .child(Self::render_head(
                        "Combine local and cloud setup",
                        summary,
                        window,
                        cx,
                    ))
                    .child(choices.mt_4())
                    .child(
                        h_flex().mt(px(12.)).justify_center().child(
                            div()
                                .id("first-sync-later")
                                .debug_selector(|| "first-sync-later".into())
                                .px_1()
                                .rounded_sm()
                                .cursor_pointer()
                                .text_size(rems_from_px(NOTE_SIZE))
                                .text_color(colors.text_accent)
                                .hover(|style| style.underline())
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
                                .child("Decide later in Settings"),
                        ),
                    ),
            )
            .child(self.render_close(window, cx))
    }

    /// The narrow card, or the sheet, that every question of the account is in.
    fn render_card(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        dialog_surface(DialogFrame::Card, rems_from_px(360_f32), window, cx)
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .debug_selector(|| "user-account-modal".into())
            .group(CARD_GROUP)
            .relative()
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.dismiss(cx)))
    }

    fn card_body(window: &Window) -> gpui::Stateful<Div> {
        dialog_body(window).gap_0().when(!in_sheet(window), |body| {
            body.px(px(26.)).pt(px(26.)).pb(px(20.))
        })
    }

    /// Escape and a press outside close it too, so on a desktop the × shows only under the
    /// mouse, and Tab passes it by.
    fn render_close(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("user-account-close")
            .debug_selector(|| "user-account-close".into())
            .absolute()
            .top(px(8.))
            .right(px(8.))
            .p(px(5.))
            .rounded_md()
            .cursor_pointer()
            .skip_tab_scope()
            .when(!crate::responsive::is_touch_layout(window), |close| {
                close.visible_on_hover(CARD_GROUP)
            })
            .hover(|style| style.bg(cx.theme().colors().ghost_element_hover))
            .tooltip(Tooltip::text("Close"))
            .on_click(cx.listener(|this, _, _, cx| this.dismiss(cx)))
            .child(
                Icon::new(IconName::Close)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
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
        let is_submitting = self.submitting.is_some();
        let (title, line, label, busy_label) = match self.mode {
            UserAccountModalMode::SignIn => (
                "Sign in to agentZ",
                "Your machines and settings, on every device.",
                "Sign In",
                "Signing in…",
            ),
            UserAccountModalMode::CreateAccount => (
                "Create your account",
                "Your machines and settings, on every device.",
                "Create Account",
                "Creating your account…",
            ),
            UserAccountModalMode::ChangePassword => (
                "Change password",
                "Your other devices are signed out, and your connected apps disconnected.",
                "Change Password",
                "Changing your password…",
            ),
        };
        let fields: Vec<_> = self
            .fields()
            .iter()
            .map(|(field, label, rule)| {
                self.render_field(*field, label, *rule, window, cx)
                    .into_any_element()
            })
            .collect();
        let remember = (self.offers_remember && self.mode != UserAccountModalMode::ChangePassword)
            .then(|| self.render_remember(cx).into_any_element());
        // No connection, the server down: nothing in a field is wrong.
        let elsewhere = self
            .mistake
            .as_ref()
            .filter(|mistake| mistake.field.is_none())
            .map(|mistake| {
                error_line(mistake.text.clone()).debug_selector(|| "dialog-error".into())
            });
        let submit = div().debug_selector(|| "user-account-submit".into()).child(
            ActionButton::new(
                "user-account-submit",
                if is_submitting { busy_label } else { label },
            )
            .style(ActionStyle::Primary)
            .size(if sheet {
                ActionSize::Sheet
            } else {
                ActionSize::Wide
            })
            .disabled(is_submitting)
            .on_click(cx.listener(|this, _, window, cx| this.confirm(&menu::Confirm, window, cx))),
        );
        self.render_card(window, cx)
            .child(
                Self::card_body(window)
                    .child(Self::render_head(title, line, window, cx))
                    .child(
                        v_flex()
                            .mt(px(13.))
                            .gap(px(12.))
                            .children(fields)
                            .children(remember),
                    )
                    .child(v_flex().mt_4().gap_2().child(submit).children(elsewhere))
                    .children(
                        self.render_other_way(cx)
                            .map(|other_way| div().mt(px(12.)).child(other_way)),
                    ),
            )
            .child(
                h_flex()
                    .debug_selector(|| "dialog-foot".into())
                    .flex_none()
                    .justify_center()
                    .gap_1p5()
                    .px_4()
                    .py(px(10.))
                    .border_t_1()
                    .border_color(cx.theme().colors().border)
                    .child(
                        Icon::new(IconName::Lock)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(muted("Only your password opens it. It can't be reset.")),
            )
            .child(self.render_close(window, cx))
            .into_any_element()
    }
}

/// What the first sync's question is about, in its dialog and in Settings: both sides' machines,
/// or only their settings.
pub(crate) fn setups_differ(pending: &PendingFirstSync) -> String {
    let machines = |count: usize| match count {
        0 => "no machines".to_string(),
        1 => "1 machine".to_string(),
        count => format!("{count} machines"),
    };
    match (pending.local_machines, pending.cloud_machines) {
        (0, 0) => "This device and your account have different settings.".to_string(),
        (here, there) => format!(
            "This device has {}, and your account has {}.",
            machines(here),
            machines(there)
        ),
    }
}

/// This device, as the question of the first sync names it, and at a sentence's start.
const THIS_DEVICE: (&str, &str) = if cfg!(target_family = "wasm") {
    ("this browser", "This browser")
} else {
    ("this computer", "This computer")
};

/// What the card's × shows under the mouse of.
const CARD_GROUP: &str = "user-account-card";

/// The size of the card's small lines and links.
const NOTE_SIZE: f32 = 12.5;

fn muted(text: impl Into<SharedString>) -> Label {
    Label::new(text)
        .size(LabelSize::Custom(rems_from_px(NOTE_SIZE)))
        .color(Color::Muted)
}

#[cfg(test)]
mod tests;
