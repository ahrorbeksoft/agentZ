//! The web app's Add Machine dialog (decision 9 A): the machine's address and the code
//! `agentz-server pair` or Settings › Sharing shows there. Pasting the pairing link, or the
//! line `agentz-server pair` prints, into either field fills both (the user's comment on 9 A).
//! The browser connects to the address itself and the machine checks the code; agent.1lc.uz
//! never sees either. Above the fields are the servers its machines found on their tailnets
//! (`discovery/web.rs`): one picked fills its `tailscale serve` name, so only the code is left
//! (decision 13 B). A browser pairs only at such a name (decisions 11 D and 12 A), or at
//! 127.0.0.1, where it runs on the machine itself.

// The desktop app adds machines over SSH (`machine_modal`); only its tests use this there.
#![cfg_attr(not(target_family = "wasm"), allow(dead_code))]

use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, Task,
};
use text_input::{TextInput, TextInputEvent};
use ui::{ListItem, ListItemSpacing, prelude::*};

use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_error, dialog_field, dialog_footer,
    dialog_heading, dialog_line, dialog_surface, footer_button, footer_note, in_sheet,
    sheet_header, sheet_header_action,
};
use crate::discovery::FoundMachine;
use crate::machines::Machines;
use crate::pairing;
use crate::quick_loading::loading_line;

const KEY_CONTEXT: &str = "PairModal";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

pub struct PairModal {
    address_input: Entity<TextInput>,
    code_input: Entity<TextInput>,
    /// The address and code filled in by a link or a found server, which nobody typed.
    filled: [String; 2],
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
        let mut subscriptions: Vec<_> = [&address_input, &code_input]
            .map(|input| {
                cx.subscribe(input, |this, input, event: &TextInputEvent, cx| {
                    if matches!(event, TextInputEvent::Changed) {
                        this.fill_from_paste(&input, cx);
                    }
                })
            })
            .into();
        // The found servers show as the machines hear of them.
        if let Some(machines) = Machines::try_global(cx) {
            subscriptions.push(cx.observe(&machines, |_, _, cx| cx.notify()));
        }
        #[cfg(target_family = "wasm")]
        crate::discovery::Discovery::ask_again(cx);
        window.focus(&address_input.focus_handle(cx), cx);
        Self {
            address_input,
            code_input,
            filled: Default::default(),
            error: None,
            pairing: None,
            _subscriptions: subscriptions,
        }
    }

    /// The dialog with a pairing link's address and secret filled in.
    pub fn with_pairing(mut self, found: pairing::Pairing, cx: &mut Context<Self>) -> Self {
        self.filled = [found.address.clone(), found.code.clone()];
        self.address_input
            .update(cx, |input, cx| input.set_text(found.address, cx));
        self.code_input
            .update(cx, |input, cx| input.set_text(found.code, cx));
        self
    }

    /// A found server's name in the address, and the code next.
    fn pick_found(&mut self, address: String, window: &mut Window, cx: &mut Context<Self>) {
        self.filled = [address.clone(), String::new()];
        self.address_input
            .update(cx, |input, cx| input.set_text(address, cx));
        window.focus(&self.code_input.focus_handle(cx), cx);
        cx.notify();
    }

    /// The servers found on the tailnet that aren't paired yet, at their `tailscale serve`
    /// names.
    fn found(&self, cx: &App) -> Vec<(String, String)> {
        let Some(machines) = Machines::try_global(cx) else {
            return Vec::new();
        };
        machines
            .read(cx)
            .found()
            .iter()
            .filter_map(|found: &FoundMachine| {
                let route = found
                    .routes
                    .iter()
                    .find(|route| route.kind == agentz_client::routes::RouteKind::Tailscale)?;
                Some((found.name(), route.address.clone()))
            })
            .collect()
    }

    fn render_found(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let found = self.found(cx);
        if found.is_empty() {
            return None;
        }
        let picked = self.address_input.read(cx).text().trim().to_string();
        Some(
            v_flex()
                .gap_1()
                .child(Label::new("Found on your tailnet").size(LabelSize::Small))
                .children(
                    found
                        .into_iter()
                        .enumerate()
                        .map(|(index, (name, address))| {
                            let is_picked = picked == address;
                            ListItem::new(("pair-found", index))
                                .spacing(ListItemSpacing::Sparse)
                                .toggle_state(is_picked)
                                .start_slot(
                                    Icon::new(IconName::Server)
                                        .size(IconSize::Small)
                                        .color(Color::Muted),
                                )
                                .child(
                                    h_flex().gap_2().child(Label::new(name)).child(
                                        Label::new(address.clone())
                                            .size(LabelSize::Small)
                                            .color(Color::Muted),
                                    ),
                                )
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.pick_found(address.clone(), window, cx)
                                }))
                        }),
                )
                .into_any_element(),
        )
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

    fn fields(&self, cx: &App) -> (String, String) {
        let address = self.address_input.read(cx).text().trim().to_string();
        let code = pairing::normalize_code(self.code_input.read(cx).text());
        (address, code)
    }

    /// Whether something typed in it would be lost with it.
    pub(crate) fn holds_draft(&self, cx: &App) -> bool {
        [&self.address_input, &self.code_input]
            .into_iter()
            .zip(&self.filled)
            .any(|(input, filled)| {
                let text = input.read(cx).text();
                !text.is_empty() && text != filled.as_str()
            })
    }

    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        let (address, code) = self.fields(cx);
        if address.is_empty() || code.is_empty() || self.pairing.is_some() {
            return;
        }
        if let Err(error) = pairing::check_browser_address(&address)
            .and_then(|()| agentz_client::web_address::connect_url(&address).map(drop))
        {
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
                        add_paired_machine(address, paired, cx);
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

/// Saves the machine just paired with as one reached over the network alone, at the address
/// it was paired at, or connects to it again when it's saved already (paired anew after its
/// token was revoked).
#[cfg(target_family = "wasm")]
fn add_paired_machine(address: String, paired: crate::server_client::web::Paired, cx: &mut App) {
    use crate::app_settings::AppSettingsStore;
    use crate::machines::MachineId;

    let store = AppSettingsStore::global(cx);
    let saved = store
        .read(cx)
        .settings()
        .machines
        .iter()
        .find(|profile| {
            profile.addresses.contains(&address)
                || profile.machine_id.as_ref() == Some(&paired.machine_id)
        })
        .map(|profile| profile.id);
    store.update(cx, |store, cx| {
        store.update(
            |settings| {
                let id =
                    saved.unwrap_or_else(|| settings.add_machine(paired.hostname, String::new()));
                if let Some(profile) = settings
                    .machines
                    .iter_mut()
                    .find(|profile| profile.id == id)
                {
                    profile.machine_id = Some(paired.machine_id);
                    if !profile.addresses.contains(&address) {
                        profile.addresses.insert(0, address);
                    }
                }
            },
            cx,
        )
    });
    if let Some(id) = saved {
        let client = Machines::global(cx)
            .read(cx)
            .client(MachineId::Remote(id), cx);
        if let Some(client) = client {
            client.update(cx, |client, _| client.retry());
        }
    }
}

impl Render for PairModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (address, code) = self.fields(cx);
        let is_pairing = self.pairing.is_some();
        let sheet = in_sheet(window);
        let can_submit = !address.is_empty() && !code.is_empty() && !is_pairing;
        let title = "Add machine";
        let subtitle = "Pair this browser with a machine running agentZ.";
        let submit_label = "Pair";
        let error = self.error.clone().map(|error| dialog_error(error, window));
        let note = if is_pairing {
            loading_line(format!("Pairing with {address}…")).into_any_element()
        } else {
            footer_note("Run agentz-server pair there, or open its Settings \u{203a} Sharing.")
        };
        let fields = v_flex()
            .gap_3()
            .children(self.render_found(cx))
            .child(dialog_field(
                "Address",
                Some(
                    "Its Tailscale name, as Sharing shows it. Pasting its pairing link fills \
                     both fields."
                        .into(),
                ),
                self.address_input.clone(),
                window,
                cx,
            ))
            .child(dialog_field(
                "Code",
                Some("The 6-digit code it shows, for a few minutes.".into()),
                self.code_input.clone(),
                window,
                cx,
            ));

        dialog_surface(DialogFrame::Card, rems(32.), window, cx)
            .key_context(KEY_CONTEXT)
            .debug_selector(|| "pair-modal".into())
            .when(sheet, |el| el.flex_1().min_h_0())
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .map(|root| {
                if sheet {
                    root.child(sheet_header(
                        title,
                        cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                        Some(sheet_header_action(
                            submit_label,
                            !can_submit,
                            cx.listener(|this, _, window, cx| {
                                this.confirm(&menu::Confirm, window, cx)
                            }),
                        )),
                        cx,
                    ))
                    .child(div().px_4().pb_2().child(dialog_line(subtitle)))
                    .child(
                        div()
                            .id("pair-modal-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(fields.px_4().py_2())
                            .children(error)
                            .child(div().px_4().pb_4().child(note)),
                    )
                } else {
                    root.child(
                        dialog_body(window)
                            .child(dialog_heading(title, subtitle, window, cx))
                            .child(fields),
                    )
                    .children(error)
                    .child(dialog_footer(
                        Some(note),
                        vec![
                            footer_button(
                                "pair-modal-cancel",
                                "Cancel",
                                FooterRole::Cancel,
                                false,
                                cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                                window,
                            ),
                            footer_button(
                                "pair-modal-pair",
                                submit_label,
                                FooterRole::Primary,
                                !can_submit,
                                cx.listener(|this, _, window, cx| {
                                    this.confirm(&menu::Confirm, window, cx)
                                }),
                                window,
                            ),
                        ],
                        window,
                        cx,
                    ))
                }
            })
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
            init(cx);
        });
        let mut modal = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| PairModal::new(window, cx));
            modal = Some(view.clone());
            crate::form_fields::ScopeForTest(view.into())
        });
        let modal = modal.expect("the dialog");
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
