//! Zed's Add Custom Agent form, which also changes a custom agent: its name, command, arguments
//! and variables, checked by the server as it saves.

use std::collections::BTreeMap;

use agentz_protocol::agents::{AgentCommand, AgentId, AgentListing, CustomAgentChange};
use agentz_protocol::withheld::ValuesOf;
use gpui::{AnyElement, App, Context, Entity, Focusable, Task, Window};
use text_input::TextInput;
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use super::agent_env::{EnvRow, new_text_input, new_variable_row};
use super::kept_forms::{KeptForms, field_texts};
use super::mistakes::{Mistake, mistake_in, row_field, with_mistake};
use super::rows::{render_empty_row, render_row, render_section, render_section_with_actions};
use super::{AgentsPage, SettingsPage};
use crate::command_args;
use crate::controls::{ActionButton, ActionStyle, error_line, text_field};

impl SettingsPage {
    /// Opens Add Custom Agent, or the form for the custom agent given, filled in from it.
    pub(super) fn open_custom_agent_form(
        &mut self,
        agent: Option<&AgentListing>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agent_id = agent.map(|agent| agent.id().clone());
        let machine = self.agents_machine;
        let kept = &mut cx.default_global::<KeptForms>().custom_agent;
        if let Some((_, form)) =
            kept.take_if(|(kept_on, form)| *kept_on == machine && form.agent_id == agent_id)
        {
            let focus = form.name.focus_handle(cx);
            self.show_agents_page(AgentsPage::CustomAgent(form), window, cx);
            self.read_custom_agent_values(agent_id, cx);
            window.focus(&focus, cx);
            return;
        }
        let command = agent
            .and_then(|agent| agent.custom_command.clone())
            .unwrap_or_default();
        // Its command's variables, and those an earlier save left in the agent's own settings,
        // which reach its sessions once this form is saved.
        let mut env: BTreeMap<String, String> = command.env.into_iter().collect();
        if let Some(agent) = agent {
            env.extend(
                self.agents_client(cx)
                    .read(cx)
                    .account_settings(agent.id(), None)
                    .env,
            );
        }
        let path = command.path.to_string_lossy().into_owned();
        let name_text = agent
            .map(|agent| agent.name().to_string())
            .unwrap_or_default();
        let name = new_text_input("My Agent", &name_text, cx);
        let mut form = CustomAgentForm {
            agent_id: agent_id.clone(),
            name: name.clone(),
            command: new_text_input("/path/to/agent", &path, cx),
            args: new_text_input("--flag value", &command_args::join(&command.args), cx),
            env: env
                .iter()
                .map(|(key, value)| new_variable_row(key, value, cx))
                .collect(),
            mistake: None,
            error: None,
            saving: None,
            opened_with: Vec::new(),
        };
        form.note_as_opened(cx);
        self.show_agents_page(AgentsPage::CustomAgent(form), window, cx);
        self.read_custom_agent_values(agent_id, cx);
        window.focus(&name.focus_handle(cx), cx);
    }

    fn read_custom_agent_values(&mut self, agent_id: Option<AgentId>, cx: &mut Context<Self>) {
        if let Some(agent_id) = agent_id {
            let client = self.agents_client(cx);
            self.read_values(&client, ValuesOf::CustomAgent(agent_id), cx);
        }
    }

    /// Back to where the form was opened from: the agent's page, or the installed agents.
    pub(super) fn close_custom_agent_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let AgentsPage::CustomAgent(form) = &self.agents_page else {
            return;
        };
        let listing = form
            .agent_id
            .as_ref()
            .and_then(|id| self.registry(cx).read(cx).agent(id).cloned());
        match listing {
            Some(agent) => self.open_agent(agent.id(), agent.name(), window, cx),
            None => self.show_agents_page(AgentsPage::Installed, window, cx),
        }
    }

    /// Cancel, which throws what was changed away.
    fn cancel_custom_agent_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let AgentsPage::CustomAgent(form) = &mut self.agents_page {
            form.note_as_opened(cx);
        }
        self.close_custom_agent_form(window, cx);
    }

    /// Sends the form to the server, which starts the agent to check it before keeping it.
    pub(super) fn save_custom_agent_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let registry = self.registry(cx);
        let AgentsPage::CustomAgent(form) = &mut self.agents_page else {
            return;
        };
        if form.saving.is_some() {
            return;
        }
        let path = form.command.read(cx).text().trim().to_string();
        if path.is_empty() {
            form.mistake = Some(Mistake::new(&form.command, "Command is required.", cx));
            form.error = None;
            cx.notify();
            return;
        }
        let mut env = collections::HashMap::default();
        for row in &form.env {
            let key = row.key.read(cx).text().trim().to_string();
            if key.is_empty() {
                continue;
            }
            if env.insert(key.clone(), row.value(cx)).is_some() {
                let message = format!("Duplicate environment variable “{key}”.");
                form.mistake = Some(Mistake::new(&row.key, message, cx));
                form.error = None;
                cx.notify();
                return;
            }
        }
        let args = match command_args::split(form.args.read(cx).text()) {
            Ok(args) => args,
            Err(error) => {
                form.mistake = Some(Mistake::new(&form.args, error, cx));
                form.error = None;
                cx.notify();
                return;
            }
        };
        let change = CustomAgentChange {
            agent_id: form.agent_id.clone(),
            name: form.name.read(cx).text().trim().to_string(),
            command: AgentCommand {
                path: path.into(),
                args,
                env,
                env_remove: Vec::new(),
            },
        };
        let save = registry.read(cx).save_custom_agent(change, cx);
        form.mistake = None;
        form.error = None;
        form.saving = Some(cx.spawn_in(window, async move |this, cx| {
            let saved = save.await;
            this.update_in(cx, |this, window, cx| {
                let AgentsPage::CustomAgent(form) = &mut this.agents_page else {
                    return;
                };
                form.saving = None;
                match saved {
                    // Back where it was opened from, to see whether it works now, with nothing
                    // left to keep.
                    Ok(_) => this.cancel_custom_agent_form(window, cx),
                    Err(error) => {
                        form.error = Some(format!("{error:#}").into());
                        cx.notify();
                    }
                }
            })
            .log_err();
        }));
        cx.notify();
    }

    /// Zed's custom agent form: its name, the command that starts it with its arguments, and
    /// its environment, then Cancel and Save.
    pub(super) fn render_custom_agent_form(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let AgentsPage::CustomAgent(form) = &self.agents_page else {
            return Vec::new();
        };
        let field = |input: &Entity<TextInput>, cx: &App| {
            let is_wrong = mistake_in(form.mistake.as_ref(), input, cx).is_some();
            text_field(input, is_wrong, window, cx)
                .font_buffer(cx)
                .text_size(rems_from_px(12_f32))
        };
        let agent = render_section(
            "Agent",
            vec![
                render_row(
                    "Name",
                    "Optional. Left blank, it's the name the agent gives itself.",
                    row_field(&form.name, form.mistake.as_ref(), false, window, cx),
                    cx,
                ),
                render_row(
                    "Command",
                    "Required. The program to run.",
                    row_field(&form.command, form.mistake.as_ref(), true, window, cx),
                    cx,
                ),
                render_row(
                    "Arguments",
                    "What to pass to it, with spaces between. Quote one that has spaces.",
                    row_field(&form.args, form.mistake.as_ref(), true, window, cx),
                    cx,
                ),
            ],
            cx,
        );

        let mut variables: Vec<AnyElement> = form
            .env
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let fields = h_flex()
                    .gap_2()
                    .child(div().w(px(180.)).child(field(&row.key, cx)))
                    .child(Label::new("=").color(Color::Muted))
                    .child(div().flex_1().min_w_0().child(field(&row.value, cx)))
                    .child(
                        IconButton::new(("custom-agent-remove-env", index), IconName::Close)
                            .icon_size(IconSize::Small)
                            .tooltip(Tooltip::text("Remove Variable"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let AgentsPage::CustomAgent(form) = &mut this.agents_page
                                    && index < form.env.len()
                                {
                                    form.env.remove(index);
                                }
                                cx.notify();
                            })),
                    );
                let message = mistake_in(form.mistake.as_ref(), &row.key, cx);
                with_mistake(fields, message)
                    .px_4()
                    .py_2()
                    .into_any_element()
            })
            .collect();
        if variables.is_empty() {
            variables.push(render_empty_row("No variables."));
        }
        let add_variable = Button::new("custom-agent-add-env", "Add Variable")
            .style(ButtonStyle::Subtle)
            .label_size(LabelSize::Small)
            .color(Color::Muted)
            .start_icon(
                Icon::new(IconName::Plus)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .on_click(cx.listener(|this, _, window, cx| {
                let row = new_variable_row("", "", cx);
                // So the new name can be typed straight away.
                window.focus(&row.key.focus_handle(cx), cx);
                if let AgentsPage::CustomAgent(form) = &mut this.agents_page {
                    form.env.push(row);
                }
                cx.notify();
            }));
        let environment = v_flex()
            .gap_2()
            .child(render_section_with_actions(
                "Environment variables",
                variables,
                add_variable.into_any_element(),
                cx,
            ))
            .child(
                Label::new("Variables it gets when it starts.")
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .into_any_element();

        let error = form.error.clone().map(|error| {
            error_line(error)
                .debug_selector(|| "custom-agent-error".into())
                .into_any_element()
        });
        let is_saving = form.saving.is_some();
        let actions = h_flex()
            .justify_end()
            .gap_2()
            .child(
                div().debug_selector(|| "custom-agent-cancel".into()).child(
                    ActionButton::new("custom-agent-cancel", "Cancel")
                        .style(ActionStyle::Ghost)
                        .touch_on_phone()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.cancel_custom_agent_form(window, cx)
                        })),
                ),
            )
            .child(
                div().debug_selector(|| "custom-agent-save".into()).child(
                    // The server starts the agent to check it, which takes a moment.
                    ActionButton::new(
                        "custom-agent-save",
                        if is_saving { "Starting…" } else { "Save" },
                    )
                    .style(ActionStyle::Primary)
                    .touch_on_phone()
                    .disabled(is_saving)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.save_custom_agent_form(window, cx)),
                    ),
                ),
            )
            .into_any_element();
        [agent, environment]
            .into_iter()
            .chain(error)
            .chain([actions])
            .collect()
    }
}

pub(super) struct CustomAgentForm {
    /// The agent being changed; `None` adds one.
    pub(super) agent_id: Option<AgentId>,
    pub(super) name: Entity<TextInput>,
    pub(super) command: Entity<TextInput>,
    /// Split as `command_args` does.
    pub(super) args: Entity<TextInput>,
    pub(super) env: Vec<EnvRow>,
    /// What the form itself can tell is wrong, under its field.
    pub(super) mistake: Option<Mistake>,
    pub(super) error: Option<SharedString>,
    /// The server is starting the agent to check it.
    saving: Option<Task<()>>,
    /// Its fields' texts as it was opened.
    opened_with: Vec<String>,
}

impl CustomAgentForm {
    /// Whether anything changed in it would be lost with it.
    pub(super) fn is_changed(&self, cx: &App) -> bool {
        self.saving.is_none() && field_texts(self.fields(), cx) != self.opened_with
    }

    /// What it says now is what it was opened with.
    pub(super) fn note_as_opened(&mut self, cx: &App) {
        self.opened_with = field_texts(self.fields(), cx);
    }

    fn fields(&self) -> Vec<&Entity<TextInput>> {
        let mut fields = vec![&self.name, &self.command, &self.args];
        fields.extend(self.env.iter().flat_map(|row| [&row.key, &row.value]));
        fields
    }
}
