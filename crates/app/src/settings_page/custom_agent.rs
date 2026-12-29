//! Zed's Add Custom Agent form, which also changes a custom agent: its name, command, arguments
//! and variables, checked by the server as it saves.

use std::collections::BTreeMap;

use agentz_protocol::agents::{AgentCommand, AgentId, AgentListing, CustomAgentChange};
use gpui::{AnyElement, App, Context, Entity, Focusable, Task, Window};
use text_input::TextInput;
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use super::agent_env::{EnvRow, new_text_input, new_variable_row};
use super::kept_forms::{KeptForms, field_texts};
use super::rows::{render_row, render_section, render_section_with_actions};
use super::{AgentsPage, SettingsPage};
use crate::controls::{ActionButton, ActionStyle, text_field};
use crate::status_marks::render_failed_icon;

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
            window.focus(&focus, cx);
            return;
        }
        let command = agent
            .and_then(|agent| agent.custom_command.clone())
            .unwrap_or_default();
        // Its own variables, and those its Environment tab added, which win when it starts.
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
            agent_id,
            name: name.clone(),
            command: new_text_input("/path/to/agent", &path, cx),
            args: new_text_input("--flag value", &command.args.join(" "), cx),
            env: env
                .iter()
                .map(|(key, value)| new_variable_row(key, value, cx))
                .collect(),
            error: None,
            saving: None,
            opened_with: Vec::new(),
        };
        form.opened_with = field_texts(form.fields(), cx);
        self.show_agents_page(AgentsPage::CustomAgent(form), window, cx);
        window.focus(&name.focus_handle(cx), cx);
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
            form.opened_with = field_texts(form.fields(), cx);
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
            form.error = Some("Command is required.".into());
            cx.notify();
            return;
        }
        let mut env = collections::HashMap::default();
        for row in &form.env {
            let key = row.key.read(cx).text().trim().to_string();
            if key.is_empty() {
                continue;
            }
            if env
                .insert(key.clone(), row.value.read(cx).text().to_string())
                .is_some()
            {
                form.error = Some(format!("Duplicate environment variable \"{key}\".").into());
                cx.notify();
                return;
            }
        }
        let change = CustomAgentChange {
            agent_id: form.agent_id.clone(),
            name: form.name.read(cx).text().trim().to_string(),
            command: AgentCommand {
                path: path.into(),
                args: form
                    .args
                    .read(cx)
                    .text()
                    .split_whitespace()
                    .map(str::to_string)
                    .collect(),
                env,
                env_remove: Vec::new(),
            },
        };
        let save = registry.read(cx).save_custom_agent(change, cx);
        form.error = None;
        form.saving = Some(cx.spawn_in(window, async move |this, cx| {
            let saved = save.await;
            this.update_in(cx, |this, window, cx| {
                let AgentsPage::CustomAgent(form) = &mut this.agents_page else {
                    return;
                };
                form.saving = None;
                match saved {
                    Ok(_) => {
                        this.agents_page = AgentsPage::Installed;
                        this.show_agents_page(AgentsPage::Installed, window, cx);
                    }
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
            text_field(input, false, window, cx)
                .font_buffer(cx)
                .text_size(rems_from_px(12_f32))
        };
        let agent = render_section(
            "Agent",
            vec![
                render_row(
                    "Name",
                    "Optional. Left blank, it's the name the agent gives itself.",
                    div()
                        .w(px(320.))
                        .child(text_field(&form.name, false, window, cx))
                        .into_any_element(),
                    cx,
                ),
                render_row(
                    "Command",
                    "Required. Path to the executable that launches the agent.",
                    div()
                        .w(px(320.))
                        .child(field(&form.command, cx))
                        .into_any_element(),
                    cx,
                ),
                render_row(
                    "Arguments",
                    "Space-separated arguments passed to the command.",
                    div()
                        .w(px(320.))
                        .child(field(&form.args, cx))
                        .into_any_element(),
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
                h_flex()
                    .px_4()
                    .py_2()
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
                    )
                    .into_any_element()
            })
            .collect();
        if variables.is_empty() {
            variables.push(
                div()
                    .px_4()
                    .py_3()
                    .child(Label::new("No variables.").color(Color::Muted))
                    .into_any_element(),
            );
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
                "Environment Variables",
                variables,
                add_variable.into_any_element(),
                cx,
            ))
            .child(
                Label::new("Environment variables provided to the agent process.")
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .into_any_element();

        let error = form.error.clone().map(|error| {
            h_flex()
                .debug_selector(|| "custom-agent-error".into())
                .gap_2()
                .items_start()
                .child(render_failed_icon())
                .child(Label::new(error).size(LabelSize::Small).color(Color::Error))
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
    /// Split on spaces, as Zed's form does.
    pub(super) args: Entity<TextInput>,
    pub(super) env: Vec<EnvRow>,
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

    fn fields(&self) -> Vec<&Entity<TextInput>> {
        let mut fields = vec![&self.name, &self.command, &self.args];
        fields.extend(self.env.iter().flat_map(|row| [&row.key, &row.value]));
        fields
    }
}
