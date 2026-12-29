//! The values clients aren't sent with the variables and headers they list
//! ([`agentz_protocol::withheld`]): read by the form of Settings that shows them, and put back
//! into a change that came with stand-ins for them.

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::{AgentId, CustomAgentChange};
use agentz_protocol::mcp_servers::McpServer;
use agentz_protocol::withheld::{Values, ValuesOf, put_back};
use agentz_protocol::{AgentSettingsChange, Response};
use anyhow::{Context as _, Result, anyhow, ensure};

use super::{ClientId, Server};

impl Server {
    pub(super) fn setting_values(&self, client: ClientId, of: ValuesOf) -> Result<Response> {
        ensure!(
            self.client_is_app(client),
            "only the app shows the values set in Settings"
        );
        let values = match of {
            ValuesOf::Account(agent_id, account) => self.environment(&agent_id, account)?,
            ValuesOf::SharedAccounts(agent_id) => self.shared_environment(&agent_id),
            ValuesOf::CustomAgent(agent_id) => self.custom_agent_environment(&agent_id)?,
            ValuesOf::McpServer(name) => {
                let server = self.mcp_servers.iter().find(|server| server.name == name);
                let server =
                    server.with_context(|| format!("There's no MCP server named \"{name}\"."))?;
                Values(server.transport.entries().to_vec())
            }
        };
        Ok(Response::SettingValues(values))
    }

    fn environment(&self, agent_id: &AgentId, account: Option<AccountId>) -> Result<Values> {
        if let Some(id) = account {
            let accounts = self.accounts.get(agent_id);
            accounts.account(id).context("there's no such account")?;
        }
        Ok(self.account_settings(agent_id, account).env.into())
    }

    fn shared_environment(&self, agent_id: &AgentId) -> Values {
        let shared = self.accounts.get(agent_id).shared;
        shared.map(|shared| shared.env).unwrap_or_default().into()
    }

    /// Its command's variables, and those an older save left in the agent's own settings.
    fn custom_agent_environment(&self, agent_id: &AgentId) -> Result<Values> {
        let agent = self.custom_agents.get(agent_id);
        let agent = agent.with_context(|| format!("there's no custom agent {agent_id}"))?;
        let mut env = agent.command.env.clone();
        env.extend(self.account_settings(agent_id, None).env);
        Ok(env.into())
    }

    /// Makes a change to an account's settings, or to those its agent's accounts share with
    /// `shared`, whole.
    pub(super) fn complete_settings_change(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        shared: bool,
        change: &mut AgentSettingsChange,
    ) -> Result<()> {
        let AgentSettingsChange::SetEnv(env) = change else {
            return Ok(());
        };
        let stored = if shared {
            self.shared_environment(agent_id)
        } else {
            self.environment(agent_id, account)?
        };
        put_back(env.iter_mut(), &stored.0).map_err(|error| anyhow!(error))
    }

    pub(super) fn complete_custom_agent(&self, change: &mut CustomAgentChange) -> Result<()> {
        let stored = match &change.agent_id {
            Some(agent_id) => self.custom_agent_environment(agent_id)?,
            None => Values::default(),
        };
        put_back(change.command.env.iter_mut(), &stored.0).map_err(|error| anyhow!(error))
    }

    pub(super) fn complete_mcp_server(
        &self,
        replacing: Option<&str>,
        server: &mut McpServer,
    ) -> Result<()> {
        let stored = self
            .mcp_servers
            .iter()
            .find(|stored| Some(stored.name.as_str()) == replacing)
            .map(|stored| stored.transport.entries())
            .unwrap_or_default();
        let entries = server.transport.entries_mut().iter_mut();
        put_back(entries.map(|(name, value)| (&*name, value)), stored)
            .map_err(|error| anyhow!(error))
    }
}
