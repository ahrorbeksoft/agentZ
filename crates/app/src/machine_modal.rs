//! Settings › Machines' Add Machine and Edit… dialog (t3code's Add Environment dialog, SSH
//! only): the target ssh is given and the name shown for it, and when editing, Keep running at
//! boot (`design/standalone-server` topic 9 A), which installs the machine's boot service over
//! SSH. Found's Add opens it for a server found on the network, asking for its code
//! ([`pairing`]).

mod pairing;

use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding,
};
use text_input::{TextInput, TextInputEvent};
use ui::{Switch, prelude::*};

use crate::app_settings::{AppSettingsStore, MachineProfile};
use crate::boot_service::{self, KeepRunning, ServiceHost};
use crate::form_fields::{self, FocusNextField, FocusPreviousField};

const KEY_CONTEXT: &str = "MachineModal";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
    form_fields::bind_keys(KEY_CONTEXT, cx);
}

pub struct MachineModal {
    /// The machine being edited; none adds one.
    editing: Option<u64>,
    app_settings: Entity<AppSettingsStore>,
    target_input: Entity<TextInput>,
    label_input: Entity<TextInput>,
    error: Option<SharedString>,
    /// The edited machine's name and SSH target as saved, for its boot service.
    machine: Option<(SharedString, String)>,
    keep_running: KeepRunning,
    /// Adding a server found on the network: the code goes in `target_input`.
    pairing: Option<pairing::Pairing>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl EventEmitter<DismissEvent> for MachineModal {}

impl Focusable for MachineModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.target_input.focus_handle(cx)
    }
}

impl MachineModal {
    pub fn new(
        editing: Option<&MachineProfile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let target_input =
            cx.new(|cx| TextInput::new("user@host, or a Host from ~/.ssh/config", cx));
        let label_input = cx.new(|cx| TextInput::new("Name (optional)", cx));
        if let Some(profile) = editing {
            target_input.update(cx, |input, cx| input.set_text(profile.target.clone(), cx));
            label_input.update(cx, |input, cx| input.set_text(profile.label.clone(), cx));
        }
        let subscriptions = vec![
            cx.subscribe(&target_input, |this, _, _: &TextInputEvent, cx| {
                this.error = None;
                cx.notify();
            }),
            cx.subscribe(&label_input, |_, _, _: &TextInputEvent, cx| cx.notify()),
        ];
        window.focus(&target_input.focus_handle(cx), cx);
        let mut modal = Self {
            editing: editing.map(|profile| profile.id),
            app_settings: AppSettingsStore::global(cx),
            target_input,
            label_input,
            error: None,
            machine: editing
                .map(|profile| (profile.display_label().into(), profile.target.clone())),
            keep_running: KeepRunning::default(),
            pairing: None,
            _subscriptions: subscriptions,
        };
        modal.change_keep_running(None, cx);
        modal
    }

    /// Adds `found`, pairing with the code it shows.
    pub fn for_found(
        found: crate::discovery::FoundMachine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut modal = Self::new(None, window, cx);
        modal
            .target_input
            .update(cx, |input, cx| input.set_placeholder("482 913", cx));
        modal.pairing = Some(pairing::Pairing { found, task: None });
        modal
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

    fn render_keep_running(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (name, _) = self.machine.as_ref()?;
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
                                "Starts {name}’s server at boot and again if it stops, with or \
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
                            this.change_keep_running(Some(*state == ToggleState::Selected), cx)
                        })),
                )
                .into_any_element(),
        )
    }

    /// Tab and Shift-Tab go between the dialog's two fields.
    fn focus_next_field(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fields = [&self.target_input, &self.label_input].map(|input| input.focus_handle(cx));
        form_fields::focus_next_field(&fields, forward, window, cx);
    }

    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.target_input.read(cx).text().trim().to_string();
        if self.pairing.is_some() {
            self.pair(target, cx);
            return;
        }
        let label = self.label_input.read(cx).text().trim().to_string();
        // A machine added from Found is reached over the network, and needs no SSH target.
        let network_only = target.is_empty()
            && self
                .machine
                .as_ref()
                .is_some_and(|(_, saved)| saved.is_empty());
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

impl Render for MachineModal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pairing.is_some() {
            return self.render_pairing(cx).into_any_element();
        }
        let keep_running = self.render_keep_running(cx);
        let divider = cx.theme().colors().border;
        let is_editing = self.editing.is_some();
        let has_target = !self.target_input.read(cx).text().trim().is_empty();
        let (note, note_color): (SharedString, Color) = match &self.error {
            Some(error) => (error.clone(), Color::Error),
            None => (
                "agentZ installs its server in ~/.agentz there, and nothing else.".into(),
                Color::Muted,
            ),
        };
        v_flex()
            .key_context(KEY_CONTEXT)
            .w(rems(32.))
            .elevation_3(cx)
            .overflow_hidden()
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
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
                    .child(Label::new(if is_editing {
                        "Edit Machine"
                    } else {
                        "Add Machine"
                    }))
                    .child(
                        Label::new("Connect to another machine over SSH.")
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
                        "SSH target",
                        "What you'd give ssh. Your keys, agent and ~/.ssh/config are used; \
                         password prompts aren't.",
                        self.target_input.clone(),
                        cx,
                    ))
                    .child(self.render_field(
                        "Name",
                        "Shown in the sidebar. Leave it empty for the target.",
                        self.label_input.clone(),
                        cx,
                    ))
                    .children(keep_running),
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
                        Button::new("machine-modal-cancel", "Cancel")
                            .style(ButtonStyle::Subtle)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                    )
                    .child(
                        Button::new(
                            "machine-modal-save",
                            if is_editing { "Save" } else { "Add Machine" },
                        )
                        .style(ButtonStyle::Filled)
                        .disabled(!has_target)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.confirm(&menu::Confirm, window, cx)
                        })),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    /// Tab and Shift-Tab go between the dialog's two fields, round, never leaving it.
    #[gpui::test]
    fn tab_goes_round_the_dialogs_fields(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
        });
        let (modal, cx) = cx.add_window_view(|window, cx| MachineModal::new(None, window, cx));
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
        cx.simulate_keystrokes("tab");
        assert_eq!(focused(cx), Some(0));
        cx.simulate_keystrokes("shift-tab");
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
    }
}
