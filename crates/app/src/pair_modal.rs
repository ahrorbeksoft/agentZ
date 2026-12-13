//! The web app's Add Machine dialog (decision 9 A): the machine's address and the code
//! `agentz-server pair` or Settings › Sharing shows there. Pasting the pairing link, or the
//! line `agentz-server pair` prints, into either field fills both (the user's comment on 9 A).
//! The browser connects to the address itself and the machine checks the code; agent.1lc.uz
//! never sees either.

// The desktop app adds machines over SSH (`machine_modal`); only its tests use this there.
#![cfg_attr(not(target_family = "wasm"), allow(dead_code))]

use gpui::{App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Task};
use text_input::{TextInput, TextInputEvent};
use ui::prelude::*;

use crate::form_fields::{self, FocusNextField, FocusPreviousField};
use crate::pairing;

/// The machine modal's keys (Enter, Escape, Tab) work here too.
const KEY_CONTEXT: &str = "MachineModal";

pub struct PairModal {
    address_input: Entity<TextInput>,
    code_input: Entity<TextInput>,
    error: Option<SharedString>,
    pairing: Option<Task<()>>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl EventEmitter<DismissEvent> for PairModal {}

impl Focusable for PairModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.address_input.focus_handle(cx)
    }
}

impl PairModal {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address_input = cx.new(|cx| TextInput::new("devbox1.tail4c2e.ts.net", cx));
        let code_input = cx.new(|cx| TextInput::new("482 913", cx));
        let subscriptions = [&address_input, &code_input]
            .map(|input| {
                cx.subscribe(input, |this, input, event: &TextInputEvent, cx| {
                    if matches!(event, TextInputEvent::Changed) {
                        this.fill_from_paste(&input, cx);
                    }
                })
            })
            .into();
        window.focus(&address_input.focus_handle(cx), cx);
        Self {
            address_input,
            code_input,
            error: None,
            pairing: None,
            _subscriptions: subscriptions,
        }
    }

    /// The dialog with a pairing link's address and secret filled in.
    pub fn with_pairing(self, found: pairing::Pairing, cx: &mut Context<Self>) -> Self {
        self.address_input
            .update(cx, |input, cx| input.set_text(found.address, cx));
        self.code_input
            .update(cx, |input, cx| input.set_text(found.code, cx));
        self
    }

    /// A pasted link or `agentz-server pair` line goes into both fields.
    fn fill_from_paste(&mut self, input: &Entity<TextInput>, cx: &mut Context<Self>) {
        self.error = None;
        if let Some(found) = pairing::parse(input.read(cx).text()) {
            self.address_input
                .update(cx, |input, cx| input.set_text(found.address, cx));
            self.code_input
                .update(cx, |input, cx| input.set_text(found.code, cx));
        }
        cx.notify();
    }

    fn focus_next_field(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fields = [&self.address_input, &self.code_input].map(|input| input.focus_handle(cx));
        form_fields::focus_next_field(&fields, forward, window, cx);
    }

    fn fields(&self, cx: &App) -> (String, String) {
        let address = self.address_input.read(cx).text().trim().to_string();
        let code = pairing::normalize_code(self.code_input.read(cx).text());
        (address, code)
    }

    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        let (address, code) = self.fields(cx);
        if address.is_empty() || code.is_empty() || self.pairing.is_some() {
            return;
        }
        if let Err(error) = agentz_client::web_address::connect_url(&address) {
            self.error = Some(format!("{error:#}").into());
            cx.notify();
            return;
        }
        self.error = None;
        self.pairing = Some(self.pair(address, code, cx));
        cx.notify();
    }

    #[cfg(target_family = "wasm")]
    fn pair(&self, address: String, code: String, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let paired = crate::server_client::web::pair(address.clone(), code).await;
            this.update(cx, |this, cx| {
                this.pairing = None;
                match paired {
                    Ok(paired) => {
                        add_paired_machine(address, paired.hostname, cx);
                        cx.emit(DismissEvent);
                    }
                    Err(error) => {
                        log::error!("pairing with {address}: {error:#}");
                        this.error = Some(format!("{error:#}").into());
                        cx.notify();
                    }
                }
            })
            .ok();
        })
    }

    #[cfg(not(target_family = "wasm"))]
    fn pair(&self, _address: String, _code: String, _cx: &mut Context<Self>) -> Task<()> {
        Task::ready(())
    }

    fn render_field(
        &self,
        title: &'static str,
        description: &'static str,
        input: Entity<TextInput>,
        cx: &App,
    ) -> impl IntoElement {
        let colors = cx.theme().colors();
        v_flex()
            .gap_1()
            .child(Label::new(title).size(LabelSize::Small))
            .child(
                div()
                    .h(px(28.))
                    .px_2()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .rounded_md()
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.editor_background)
                    .child(input),
            )
            .child(
                Label::new(description)
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
    }
}

/// The pairing link this page was opened from (`/pair#<address>/<secret>`), taken out of the
/// address bar so the secret isn't left in it, nor reused by a reload.
#[cfg(target_family = "wasm")]
pub fn take_pairing_link() -> Option<pairing::Pairing> {
    let window = web_sys::window()?;
    let location = window.location();
    if location.pathname().ok()? != "/pair" {
        return None;
    }
    let found = pairing::parse(&location.href().ok()?);
    match window.history() {
        Ok(history) => {
            if let Err(error) =
                history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some("/"))
            {
                log::error!("leaving the pairing link: {error:?}");
            }
        }
        Err(error) => log::error!("leaving the pairing link: {error:?}"),
    }
    found
}

/// Saves the machine just paired with, by its address, or connects to it again when it's
/// saved already (paired anew after its token was revoked).
#[cfg(target_family = "wasm")]
fn add_paired_machine(address: String, hostname: String, cx: &mut App) {
    use crate::app_settings::AppSettingsStore;
    use crate::machines::MachineId;
    use crate::machines::Machines;

    let store = AppSettingsStore::global(cx);
    let saved = store
        .read(cx)
        .settings()
        .machines
        .iter()
        .find(|profile| profile.target == address)
        .map(|profile| profile.id);
    match saved {
        Some(id) => {
            let client = Machines::global(cx)
                .read(cx)
                .client(MachineId::Remote(id), cx);
            if let Some(client) = client {
                client.update(cx, |client, _| client.retry());
            }
        }
        None => store.update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.add_machine(hostname, address);
                },
                cx,
            )
        }),
    }
}

impl Render for PairModal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let divider = cx.theme().colors().border;
        let (address, code) = self.fields(cx);
        let is_pairing = self.pairing.is_some();
        let (note, note_color): (SharedString, Color) = match &self.error {
            Some(error) => (error.clone(), Color::Error),
            None if is_pairing => (format!("Pairing with {address}…").into(), Color::Muted),
            None => (
                "Run agentz-server pair there, or open its Settings › Sharing.".into(),
                Color::Muted,
            ),
        };
        v_flex()
            .key_context(KEY_CONTEXT)
            .w(rems(32.))
            .elevation_3(cx)
            .overflow_hidden()
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(|this, _: &FocusNextField, window, cx| {
                this.focus_next_field(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusPreviousField, window, cx| {
                this.focus_next_field(false, window, cx)
            }))
            .child(
                v_flex()
                    .px_4()
                    .pt_3()
                    .pb_2()
                    .gap_0p5()
                    .child(Label::new("Add Machine"))
                    .child(
                        Label::new("Pair this browser with a machine running agentZ.")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
            )
            .child(
                v_flex()
                    .px_4()
                    .py_2()
                    .gap_3()
                    .child(self.render_field(
                        "Address",
                        "As the machine shows it. Pasting its pairing link fills both fields.",
                        self.address_input.clone(),
                        cx,
                    ))
                    .child(self.render_field(
                        "Code",
                        "The 6-digit code it shows, for a few minutes.",
                        self.code_input.clone(),
                        cx,
                    )),
            )
            .child(
                h_flex()
                    .mt_2()
                    .px_4()
                    .py_2()
                    .gap_2()
                    .border_t_1()
                    .border_color(divider)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(note).size(LabelSize::Small).color(note_color)),
                    )
                    .child(
                        Button::new("pair-modal-cancel", "Cancel")
                            .style(ButtonStyle::Subtle)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                    )
                    .child(
                        Button::new("pair-modal-pair", "Pair")
                            .style(ButtonStyle::Filled)
                            .disabled(address.is_empty() || code.is_empty() || is_pairing)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.confirm(&menu::Confirm, window, cx)
                            })),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    fn fields(modal: &Entity<PairModal>, cx: &mut gpui::VisualTestContext) -> (String, String) {
        modal.read_with(cx, |modal, cx| {
            (
                modal.address_input.read(cx).text().to_string(),
                modal.code_input.read(cx).text().to_string(),
            )
        })
    }

    /// A pairing link pasted into either field fills both; a plain address stays as typed.
    #[gpui::test]
    fn a_pasted_link_fills_both_fields(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            crate::machine_modal::init(cx);
        });
        let (modal, cx) = cx.add_window_view(PairModal::new);
        cx.run_until_parked();
        cx.simulate_input("devbox1.lan.1lc.uz");
        cx.run_until_parked();
        assert_eq!(fields(&modal, cx), ("devbox1.lan.1lc.uz".into(), "".into()));

        cx.simulate_keystrokes("tab");
        cx.simulate_input("https://agent.1lc.uz/pair#devbox1.tail4c2e.ts.net/s3cr3t");
        cx.run_until_parked();
        assert_eq!(
            fields(&modal, cx),
            ("devbox1.tail4c2e.ts.net".into(), "s3cr3t".into())
        );
    }
}
