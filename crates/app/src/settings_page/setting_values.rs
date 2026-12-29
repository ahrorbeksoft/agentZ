//! The values of the variables and headers a form shows. The app has only their names
//! ([`agentz_protocol::withheld`]) until the form is opened, and then asks the machine's server
//! for that form's. Until they're here, or where they can't be had, a row shows that there's a
//! value, and saving it keeps the value the server has.

use agentz_protocol::withheld::{Values, ValuesOf};
use agentz_protocol::{Request, Response};
use gpui::{App, Context, Entity};
use util::ResultExt as _;

use super::agent_env::{EnvRow, env_of};
use super::agent_panel::AccountView;
use super::mcp_servers::McpServersPage;
use super::{AgentsPage, SettingsPage};
use crate::server_client::ServerClient;

/// In place of a value that isn't here.
pub(super) const WITHHELD_PLACEHOLDER: &str = "••••••••";

impl EnvRow {
    /// Its value as typed, or what stands for the one the server has while nothing is.
    pub(super) fn value(&self, cx: &App) -> String {
        let typed = self.value.read(cx).text();
        match &self.withheld {
            Some((_, stand_in)) if typed.is_empty() => stand_in.clone(),
            _ => typed.to_string(),
        }
    }

    /// Fills in the value among `values`, unless another was typed meanwhile.
    fn show_value(&mut self, values: &Values, cx: &mut App) {
        let Some((name, _)) = &self.withheld else {
            return;
        };
        let Some((_, value)) = values.0.iter().find(|(known, _)| known == name) else {
            return;
        };
        self.value.update(cx, |input, cx| {
            input.set_placeholder(super::agent_env::VALUE_PLACEHOLDER, cx);
            if input.text().is_empty() {
                input.set_text(value.clone(), cx);
            }
        });
        self.withheld = None;
    }
}

impl SettingsPage {
    /// Asks the machine's server for the values the rows of the open form lack, if any.
    pub(super) fn read_values(
        &mut self,
        client: &Entity<ServerClient>,
        of: ValuesOf,
        cx: &mut Context<Self>,
    ) {
        let Some(rows) = self.rows_of(&of) else {
            return;
        };
        if rows.iter().all(|row| row.withheld.is_none()) {
            return;
        }
        let values = client.read(cx).request(Request::SettingValues(of.clone()));
        self.reading_values = Some(cx.spawn(async move |this, cx| {
            let values = match values.await {
                Ok(Response::SettingValues(values)) => values,
                Ok(_) => return log::error!("the server sent no values for {of:?}"),
                Err(error) => return log::warn!("reading the values of {of:?}: {error:#}"),
            };
            this.update(cx, |this, cx| this.show_values(&of, &values, cx))
                .log_err();
        }));
    }

    /// The rows of the open form, if it's still the one `of` names.
    fn rows_of(&mut self, of: &ValuesOf) -> Option<&mut Vec<EnvRow>> {
        match of {
            ValuesOf::Account(agent_id, account) => {
                let view = AccountView::Account(*account);
                self.agent_panel_mut()
                    .filter(|panel| panel.agent_id == *agent_id && panel.env_view == view)
                    .map(|panel| &mut panel.env_rows)
            }
            ValuesOf::SharedAccounts(agent_id) => self
                .agent_panel_mut()
                .filter(|panel| {
                    panel.agent_id == *agent_id && panel.env_view == AccountView::Shared
                })
                .map(|panel| &mut panel.env_rows),
            ValuesOf::CustomAgent(agent_id) => match &mut self.agents_page {
                AgentsPage::CustomAgent(form) if form.agent_id.as_ref() == Some(agent_id) => {
                    Some(&mut form.env)
                }
                _ => None,
            },
            ValuesOf::McpServer(name) => match &mut self.mcp_servers_page {
                McpServersPage::Form(form) => form.machine_rows(name),
                McpServersPage::List => None,
            },
        }
    }

    fn show_values(&mut self, of: &ValuesOf, values: &Values, cx: &mut Context<Self>) {
        // What the server sent changes nothing in a form.
        let is_unchanged = match of {
            ValuesOf::CustomAgent(_) => matches!(
                &self.agents_page,
                AgentsPage::CustomAgent(form) if !form.is_changed(cx)
            ),
            ValuesOf::McpServer(_) => matches!(
                &self.mcp_servers_page,
                McpServersPage::Form(form) if !form.is_changed(cx)
            ),
            ValuesOf::Account(..) | ValuesOf::SharedAccounts(_) => false,
        };
        let Some(rows) = self.rows_of(of) else {
            return;
        };
        for row in rows {
            row.show_value(values, cx);
        }
        match of {
            ValuesOf::Account(..) | ValuesOf::SharedAccounts(_) => {
                // The fields tell of what they were given as of what's typed.
                if let Some(panel) = self.agent_panel_mut() {
                    panel.env_known = env_of(&panel.env_rows, cx);
                }
            }
            ValuesOf::CustomAgent(_) => {
                if let AgentsPage::CustomAgent(form) = &mut self.agents_page
                    && is_unchanged
                {
                    form.note_as_opened(cx);
                }
            }
            ValuesOf::McpServer(_) => {
                if let McpServersPage::Form(form) = &mut self.mcp_servers_page
                    && is_unchanged
                {
                    form.note_as_opened(cx);
                }
            }
        }
        cx.notify();
    }
}
