//! Settings › Machines' Add Machine and Edit… dialog: pairs over Tailscale / LAN with a
//! pairing link or address + code (reusing `pairing.rs` and decisions 9 A & 13 B), or adds an
//! SSH target, and when editing manages Keep running at boot (`design/standalone-server` topic
//! 9 A). `Found → Add` fills the same Pair fields (`pairing`).

mod pairing;

use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, Window,
};
use text_input::{TextInput, TextInputEvent};
use ui::{Switch, ToggleButtonSimple, prelude::*};

use util::ResultExt as _;

use crate::app_settings::{AppSettingsStore, MachineProfile};
use crate::boot_service::{self, KeepRunning, ServiceHost};
use crate::confirm_dialog::ConfirmRequest;
use crate::controls::wide_choice_switch;
use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_error, dialog_field, dialog_footer,
    dialog_heading, dialog_line, dialog_surface, footer_button, footer_note, in_sheet,
    sheet_header, sheet_header_action,
};
use crate::machines::{MachineId, Machines};
use crate::settings_page::{
    TURN_OFF_LABEL, TURN_OFF_MESSAGE, TURN_OFF_TITLE, restart_stops_message,
};

const KEY_CONTEXT: &str = "MachineModal";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AddMode {
    Pair,
    Ssh,
}

pub struct MachineModal {
    /// The machine being edited; none adds one.
    editing: Option<u64>,
    mode: AddMode,
    app_settings: Entity<AppSettingsStore>,
    /// Pair mode fields (decision 9 A).
    address_input: Entity<TextInput>,
    code_input: Entity<TextInput>,
    /// SSH mode / Edit fields.
    target_input: Entity<TextInput>,
    label_input: Entity<TextInput>,
    error: Option<SharedString>,
    /// The edited machine's name and SSH target as saved, for its boot service.
    machine: Option<(SharedString, String)>,
    keep_running: KeepRunning,
    pairing: pairing::PairingState,
    /// The address a found server filled in, which nobody typed.
    filled_address: String,
    _subscriptions: Vec<gpui::Subscription>,
}

impl EventEmitter<DismissEvent> for MachineModal {}

/// A question over the dialog.
impl EventEmitter<ConfirmRequest> for MachineModal {}

impl Focusable for MachineModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.mode {
            AddMode::Pair => self.address_input.focus_handle(cx),
            // Its name is what there is to change: it needs no SSH target.
            AddMode::Ssh if self.edits_paired_machine() => self.label_input.focus_handle(cx),
            AddMode::Ssh => self.target_input.focus_handle(cx),
        }
    }
}

impl MachineModal {
    pub fn new(
        editing: Option<&MachineProfile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address_input = cx
            .new(|cx| TextInput::new("devbox1.tail4c2e.ts.net:7400, or paste a pairing link", cx));
        let code_input = cx.new(|cx| TextInput::new("482 913", cx));
        let target_input =
            cx.new(|cx| TextInput::new("user@host, or a Host from ~/.ssh/config", cx));
        let label_input = cx.new(|cx| TextInput::new("Name (optional)", cx));
        if let Some(profile) = editing {
            target_input.update(cx, |input, cx| input.set_text(profile.target.clone(), cx));
            label_input.update(cx, |input, cx| input.set_text(profile.label.clone(), cx));
        }
        let mut subscriptions = vec![
            cx.subscribe_in(&address_input, window, Self::field_changed),
            cx.subscribe_in(&code_input, window, Self::field_changed),
            cx.subscribe_in(&target_input, window, Self::field_changed),
            cx.subscribe(&label_input, |_, _, _: &TextInputEvent, cx| cx.notify()),
        ];
        if let Some(machines) = Machines::try_global(cx) {
            subscriptions.push(cx.observe(&machines, |_, _, cx| cx.notify()));
        }
        let mut modal = Self {
            editing: editing.map(|profile| profile.id),
            mode: AddMode::Ssh,
            app_settings: AppSettingsStore::global(cx),
            address_input,
            code_input,
            target_input,
            label_input,
            error: None,
            machine: editing
                .map(|profile| (profile.display_label().into(), profile.target.clone())),
            keep_running: KeepRunning::default(),
            pairing: pairing::PairingState::default(),
            filled_address: String::new(),
            _subscriptions: subscriptions,
        };
        window.focus(&modal.focus_handle(cx), cx);
        modal.change_keep_running(None, cx);
        modal
    }

    fn field_changed(
        &mut self,
        input: &Entity<TextInput>,
        event: &TextInputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.error = None;
        if matches!(event, TextInputEvent::Changed) {
            self.fill_from_paste(input, window, cx);
        }
        cx.notify();
    }

    /// Whether it edits a machine added by pairing, which is reached over the network and
    /// saved with no SSH target.
    fn edits_paired_machine(&self) -> bool {
        self.machine
            .as_ref()
            .is_some_and(|(_, target)| target.is_empty())
    }

    /// Adds `found` by filling the unified Pair tab with its route and focusing Code.
    pub fn for_found(
        found: crate::discovery::FoundMachine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut modal = Self::new(None, window, cx);
        modal.mode = AddMode::Pair;
        modal.pick_found_server(found, window, cx);
        modal
    }

    fn set_mode(&mut self, mode: AddMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == mode || self.editing.is_some() {
            return;
        }
        self.mode = mode;
        self.error = None;
        let focus = match mode {
            AddMode::Pair => self.address_input.focus_handle(cx),
            AddMode::Ssh => self.target_input.focus_handle(cx),
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Reads the machine's boot service over SSH, after installing (`Some(true)`) or removing
    /// it.
    fn change_keep_running(&mut self, enabled: Option<bool>, cx: &mut Context<Self>) {
        let Some((_, target)) = self
            .machine
            .as_ref()
            .filter(|(_, target)| !target.is_empty())
        else {
            return;
        };
        let host = ServiceHost::Ssh(target.clone());
        let task = match enabled {
            Some(enabled) => boot_service::set(host, enabled, cx),
            None => boot_service::read(host, cx),
        };
        self.keep_running.changing_to = enabled;
        self.keep_running.error = None;
        self.keep_running.task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.keep_running.changing_to = None;
                match result {
                    Ok(status) => this.keep_running.status = Some(status),
                    Err(error) => {
                        log::error!("the machine's boot service: {error:#}");
                        this.keep_running.error = Some(format!("{error:#}").into());
                    }
                }
                this.keep_running.task = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The switch, which asks first when removing the service would stop something, as this
    /// computer's does in Settings.
    fn choose_keep_running(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let stops = (!enabled)
            .then(|| {
                let machine = MachineId::Remote(self.editing?);
                let client = Machines::try_global(cx)?.read(cx).client(machine, cx)?;
                restart_stops_message(client.read(cx), cx)
            })
            .flatten();
        let Some(stops) = stops else {
            self.change_keep_running(Some(enabled), cx);
            return;
        };
        let dialog = cx.weak_entity();
        cx.emit(ConfirmRequest::restart_server(
            TURN_OFF_TITLE,
            format!("{TURN_OFF_MESSAGE} {stops}"),
            TURN_OFF_LABEL,
            move |_, cx| {
                dialog
                    .update(cx, |this, cx| this.change_keep_running(Some(false), cx))
                    .log_err();
            },
        ));
    }

    fn render_keep_running(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // The switch works over SSH, so a machine paired over the network has none.
        let (name, _) = self
            .machine
            .as_ref()
            .filter(|(_, target)| !target.is_empty())?;
        let keep_running = &self.keep_running;
        let reading = keep_running.status.is_none() && keep_running.task.is_some();
        let (status, color): (Option<SharedString>, Color) = match keep_running.changing_to {
            Some(true) => (Some("Installing the service…".into()), Color::Muted),
            Some(false) => (Some("Removing the service…".into()), Color::Muted),
            None if reading => (Some("Reading the service…".into()), Color::Muted),
            None => match (&keep_running.error, keep_running.problem(Some(name))) {
                (Some(error), _) => (Some(error.clone()), Color::Error),
                (None, Some(problem)) => (Some(problem), Color::Warning),
                (None, None) => (None, Color::Muted),
            },
        };
        Some(
            h_flex()
                .items_start()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(Label::new("Keep running at boot").size(LabelSize::Small))
                        .child(
                            Label::new(format!(
                                "Starts {name}'s server at boot and again if it stops, with or \
                                 without agentZ."
                            ))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                        )
                        .children(
                            status.map(|status| {
                                Label::new(status).size(LabelSize::Small).color(color)
                            }),
                        ),
                )
                .child(
                    Switch::new("machine-keep-running", keep_running.is_on().into())
                        .disabled(keep_running.task.is_some())
                        .on_click(cx.listener(|this, state, _, cx| {
                            this.choose_keep_running(*state == ToggleState::Selected, cx)
                        })),
                )
                .into_any_element(),
        )
    }

    /// Whether something typed in it would be lost with it.
    pub(crate) fn holds_draft(&self, cx: &App) -> bool {
        let text = |input: &Entity<TextInput>| input.read(cx).text().to_string();
        match &self.machine {
            Some((label, target)) => {
                text(&self.label_input) != label.as_ref() || text(&self.target_input) != *target
            }
            None => {
                let address = text(&self.address_input);
                (!address.is_empty() && address != self.filled_address)
                    || [&self.code_input, &self.target_input, &self.label_input]
                        .into_iter()
                        .any(|input| !text(input).is_empty())
            }
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_none() && self.mode == AddMode::Pair {
            self.pair(cx);
            return;
        }
        let target = self.target_input.read(cx).text().trim().to_string();
        let label = self.label_input.read(cx).text().trim().to_string();
        // A machine added via Pair is reached over the network, and needs no SSH target.
        let network_only = target.is_empty() && self.edits_paired_machine();
        if !network_only && let Err(error) = agentz_client::ssh::validate_target(&target) {
            self.error = Some(format!("{error:#}").into());
            cx.notify();
            return;
        }
        let editing = self.editing;
        let is_taken = self
            .app_settings
            .read(cx)
            .settings()
            .machines
            .iter()
            .any(|profile| {
                !target.is_empty() && profile.target == target && Some(profile.id) != editing
            });
        if is_taken {
            self.error = Some(format!("{target} is already saved.").into());
            cx.notify();
            return;
        }
        self.app_settings.update(cx, |store, cx| {
            store.update(
                |settings| match editing {
                    Some(id) => {
                        if let Some(profile) = settings
                            .machines
                            .iter_mut()
                            .find(|profile| profile.id == id)
                        {
                            profile.label = label;
                            profile.target = target;
                        }
                    }
                    None => {
                        settings.add_machine(label, target);
                    }
                },
                cx,
            )
        });
        cx.emit(DismissEvent);
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }
}

impl Render for MachineModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let keep_running = self.render_keep_running(cx);
        let is_editing = self.editing.is_some();
        let is_paired = self.edits_paired_machine();
        let is_pair = !is_editing && self.mode == AddMode::Pair;
        let is_pairing = self.pairing.task.is_some();
        let can_submit = if is_pair {
            !is_pairing
                && !self.address_input.read(cx).text().trim().is_empty()
                && !self.code_input.read(cx).text().trim().is_empty()
        } else {
            !self.target_input.read(cx).text().trim().is_empty() || self.edits_paired_machine()
        };
        let note = if is_pair {
            Some("Run agentz-server pair --tailscale on the machine and paste the link or code.")
        } else if is_paired {
            None
        } else if is_editing {
            Some("agentZ installs its server in ~/.agentz there.")
        } else {
            Some("agentZ installs its server in ~/.agentz there, or paste a pairing link above.")
        };
        let note = note.map(footer_note);
        let error = self.error.clone().map(|error| dialog_error(error, window));

        let sheet = in_sheet(window);
        let modal_weak = cx.entity().downgrade();
        let mode_tabs = (!is_editing).then(|| {
            let tab = |label: &'static str, mode: AddMode| {
                let modal = modal_weak.clone();
                ToggleButtonSimple::new(label, move |_, window, cx| {
                    modal
                        .update(cx, |this, cx| this.set_mode(mode, window, cx))
                        .ok();
                })
            };
            wide_choice_switch(
                "machine-add-mode",
                [
                    tab("SSH", AddMode::Ssh),
                    tab("Pair (Tailscale / LAN)", AddMode::Pair),
                ],
                match self.mode {
                    AddMode::Ssh => 0,
                    AddMode::Pair => 1,
                },
                sheet,
            )
        });

        let found_list = if is_pair {
            self.render_found_list(cx)
        } else {
            None
        };
        let title = if is_editing {
            "Edit machine"
        } else {
            "Add machine"
        };
        let subtitle = if is_editing {
            "Its name and how agentZ connects to it."
        } else if is_pair {
            "Pair directly over Tailscale or your local network with a link or code."
        } else {
            "Connect over SSH, or switch to Pair for a Tailscale / LAN pairing link."
        };
        let submit_label = if is_editing {
            "Save"
        } else if is_pairing {
            "Pairing…"
        } else if is_pair {
            "Pair"
        } else {
            "Add Machine"
        };

        let fields = if is_pair {
            v_flex()
                .gap_3()
                .children(found_list)
                .child(dialog_field(
                    "Address or pairing link",
                    Some(
                        "Paste the link or line agentz-server pair --tailscale prints, or type host:port."
                            .into(),
                    ),
                    self.address_input.clone(),
                    window,
                    cx,
                ))
                .child(dialog_field(
                    "Code",
                    Some("Six digits or the link's secret; filled in automatically on paste.".into()),
                    self.code_input.clone(),
                    window,
                    cx,
                ))
        } else {
            v_flex()
                .gap_3()
                .child(dialog_field(
                    "SSH target",
                    Some(if is_paired {
                        "Optional: also reach it over SSH.".into()
                    } else {
                        "What you'd give ssh. Your keys, agent and ~/.ssh/config are used; \
                         password prompts aren't."
                            .into()
                    }),
                    self.target_input.clone(),
                    window,
                    cx,
                ))
                .child(dialog_field(
                    "Name",
                    Some("Shown in the sidebar. Leave it empty for the target.".into()),
                    self.label_input.clone(),
                    window,
                    cx,
                ))
                .children(keep_running)
        };

        dialog_surface(DialogFrame::Card, rems(32.), window, cx)
            .key_context(KEY_CONTEXT)
            .debug_selector(move || {
                if is_pair {
                    "machine-pairing".into()
                } else {
                    "machine-modal".into()
                }
            })
            // In a sheet the dialog fills the height the shell's FullSheet container gives it.
            .when(sheet, |el| el.flex_1().min_h_0())
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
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
                    .child(
                        div()
                            .debug_selector(|| "machine-modal-subtitle".into())
                            .px_4()
                            .pb_2()
                            .child(dialog_line(subtitle)),
                    )
                    .children(mode_tabs.map(|tabs| div().px_4().pb_1().child(tabs)))
                    .child(
                        div()
                            .id("machine-modal-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(fields.px_4().py_2())
                            .children(error)
                            .children(note.map(|note| div().px_4().pb_4().child(note))),
                    )
                } else {
                    root.child(
                        dialog_body(window)
                            .child(dialog_heading(title, subtitle, window, cx))
                            .children(mode_tabs)
                            .child(fields),
                    )
                    .children(error)
                    .child(dialog_footer(
                        note,
                        vec![
                            footer_button(
                                "machine-modal-cancel",
                                "Cancel",
                                FooterRole::Cancel,
                                false,
                                cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                                window,
                            ),
                            footer_button(
                                "machine-modal-save",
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
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::network::ServerIdentity;
    use gpui::TestAppContext;

    use super::*;

    /// Tab and Shift-Tab go through the dialog's fields and then its controls, round, never
    /// leaving it, and Enter presses the one they reach instead of saving.
    #[gpui::test]
    fn tab_goes_round_the_dialogs_controls(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
        });
        let mut modal = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| MachineModal::new(None, window, cx));
            modal = Some(view.clone());
            crate::form_fields::ScopeForTest(view.into())
        });
        let modal = modal.expect("the dialog");
        cx.run_until_parked();
        let focused = |cx: &mut gpui::VisualTestContext| {
            modal.update_in(cx, |modal, window, cx| {
                [&modal.target_input, &modal.label_input]
                    .iter()
                    .position(|input| input.focus_handle(cx).is_focused(window))
            })
        };
        assert_eq!(focused(cx), Some(0));
        cx.simulate_keystrokes("tab");
        assert_eq!(focused(cx), Some(1));
        // Typing goes in the field Tab moved to.
        cx.simulate_input("devbox");
        assert_eq!(
            modal.read_with(cx, |modal, cx| modal
                .label_input
                .read(cx)
                .text()
                .to_string()),
            "devbox"
        );

        let dismissed = std::rc::Rc::new(std::cell::Cell::new(0));
        cx.update(|_, cx| {
            let dismissed = dismissed.clone();
            cx.subscribe(&modal, move |_, _: &DismissEvent, _| {
                dismissed.set(dismissed.get() + 1)
            })
            .detach();
        });
        // Cancel, the only button while nothing is filled in: Enter presses it.
        cx.simulate_keystrokes("tab");
        assert_eq!(focused(cx), None);
        crate::form_fields::press_focused(cx);
        assert_eq!(dismissed.get(), 1);
        // Then round: the SSH and Pair switch at the top, and the fields again.
        cx.simulate_keystrokes("tab tab");
        assert_eq!(focused(cx), None);
        crate::form_fields::press_focused(cx);
        cx.simulate_keystrokes("shift-tab");
        assert_eq!(focused(cx), None);
    }

    /// Pasting a Tailscale pairing link into Add Machine switches to Pair mode, fills both
    /// fields, and saving stores a network-only machine with the Tailscale route and no SSH target.
    #[gpui::test]
    fn pasting_tailscale_pairing_link_fills_fields_and_saves_route(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
        });
        let (modal, cx) = cx.add_window_view(|window, cx| MachineModal::new(None, window, cx));
        cx.run_until_parked();

        let link = "https://agent.1lc.uz/pair#devbox1.tail4c2e.ts.net:7400/secret-token-42";
        modal.update_in(cx, |modal, _, cx| {
            modal
                .target_input
                .update(cx, |input, cx| input.set_text(link.to_string(), cx));
        });
        cx.run_until_parked();

        modal.read_with(cx, |modal, cx| {
            assert_eq!(modal.mode, AddMode::Pair);
            assert_eq!(
                modal.address_input.read(cx).text(),
                "devbox1.tail4c2e.ts.net:7400"
            );
            assert_eq!(modal.code_input.read(cx).text(), "secret-token-42");
        });
        // The SSH field that had the keys is gone, so a Pair field has them.
        modal.update_in(cx, |modal, window, cx| {
            assert!(modal.code_input.focus_handle(cx).is_focused(window));
        });
        let dismissed = std::rc::Rc::new(std::cell::Cell::new(false));
        let _subscription = cx.update(|_, cx| {
            let dismissed = dismissed.clone();
            cx.subscribe(&modal, move |_, _: &DismissEvent, _| dismissed.set(true))
        });
        cx.simulate_keystrokes("escape");
        assert!(dismissed.get());

        modal.update_in(cx, |modal, _, cx| {
            modal.save_paired(
                pairing::PairedServer {
                    identity: ServerIdentity {
                        machine_id: "ts-machine-1".into(),
                        name: "devbox1".into(),
                        version: "0.6.3".into(),
                    },
                    addresses: vec![pairing::normalize_desktop_address(
                        modal.address_input.read(cx).text(),
                    )],
                },
                cx,
            );
        });

        cx.update(|_, cx| {
            let store = AppSettingsStore::global(cx);
            let machines = &store.read(cx).settings().machines;
            let saved = machines
                .iter()
                .find(|m| m.machine_id.as_deref() == Some("ts-machine-1"))
                .expect("paired machine saved");
            assert_eq!(saved.label, "devbox1");
            assert!(
                saved.target.is_empty(),
                "network-only machine has no SSH target"
            );
            assert_eq!(saved.addresses, vec!["devbox1.tail4c2e.ts.net:7400"]);
        });
    }
}
