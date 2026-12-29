//! A form left before it was saved, by Escape, a crumb, another page or closing Settings: what
//! was typed in it is kept until the app closes, and shows again as the same form next opens.
//! Its Cancel is what throws it away.

use gpui::{App, Context, Entity, Focusable as _, Global, Window};
use text_input::TextInput;

use super::custom_agent::CustomAgentForm;
use super::mcp_servers::{McpServerForm, McpServersPage};
use super::skills::{SkillForm, SkillsPage};
use super::{AgentsPage, Section, SettingsPage};
use crate::machines::MachineId;

/// One of each kind, the last left.
#[derive(Default)]
pub(super) struct KeptForms {
    pub(super) skill: Option<SkillForm>,
    pub(super) mcp_server: Option<McpServerForm>,
    /// With the machine whose agent it's for.
    pub(super) custom_agent: Option<(MachineId, CustomAgentForm)>,
}

impl Global for KeptForms {}

/// What a form's fields hold, to tell whether anything in it was changed.
pub(super) fn field_texts<'a>(
    fields: impl IntoIterator<Item = &'a Entity<TextInput>>,
    cx: &App,
) -> Vec<String> {
    fields
        .into_iter()
        .map(|field| field.read(cx).text().to_string())
        .collect()
}

impl SettingsPage {
    /// Goes back from the skill and MCP server forms to their lists, keeping what was typed.
    pub(super) fn leave_forms(&mut self, cx: &mut App) {
        if let SkillsPage::Create(mut form) =
            std::mem::replace(&mut self.skills_page, SkillsPage::List)
            && form.is_changed(cx)
        {
            form.detach();
            cx.default_global::<KeptForms>().skill = Some(form);
        }
        if let McpServersPage::Form(form) =
            std::mem::replace(&mut self.mcp_servers_page, McpServersPage::List)
            && form.is_changed(cx)
        {
            cx.default_global::<KeptForms>().mcp_server = Some(form);
        }
    }

    /// Shows another agents page, or drops this one, keeping what was typed in the custom
    /// agent form.
    pub(super) fn leave_agents_page(&mut self, page: AgentsPage, cx: &mut App) {
        if let AgentsPage::CustomAgent(form) = std::mem::replace(&mut self.agents_page, page)
            && form.is_changed(cx)
        {
            cx.default_global::<KeptForms>().custom_agent = Some((self.agents_machine, form));
        }
    }

    /// Whether the open page is a form.
    pub(super) fn shows_form(&self) -> bool {
        match self.section {
            Section::Agents => matches!(self.agents_page, AgentsPage::CustomAgent(_)),
            Section::Skills => matches!(self.skills_page, SkillsPage::Create(_)),
            Section::McpServers => matches!(self.mcp_servers_page, McpServersPage::Form(_)),
            _ => false,
        }
    }

    /// Back from the open form to what it was opened from, as its crumb goes.
    pub(super) fn leave_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.section == Section::Agents {
            self.close_custom_agent_form(window, cx);
        } else {
            self.leave_forms(cx);
            window.focus(&self.focus_handle(cx), cx);
            cx.notify();
        }
    }

    /// Enter in one of the open form's fields.
    pub(super) fn save_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.section {
            Section::Agents => self.save_custom_agent_form(window, cx),
            Section::Skills => self.save_skill_form(cx),
            Section::McpServers => self.save_mcp_server_form(cx),
            _ => {}
        }
    }
}
