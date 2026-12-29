//! Requests that change the server's settings.

use agentz_protocol::{Request, Response};
use anyhow::{Result, anyhow};

use crate::machine_kind;
use crate::server::{ClientId, Server};

impl Server {
    pub(super) fn settings_request(
        &mut self,
        client: ClientId,
        request: Request,
    ) -> Result<Response> {
        match request {
            Request::SetInstructions(settings) => {
                self.set_instructions(settings)?;
                Ok(Response::Ok)
            }
            Request::SetCleanupRules(rules) => {
                self.set_cleanup_rules(rules)?;
                Ok(Response::Ok)
            }
            Request::SetTerminalShell(shell) => {
                Ok(Response::TerminalShells(self.set_terminal_shell(shell)?))
            }
            Request::SetMachineIcon(icon) => {
                machine_kind::save_choice(&self.data_dir.join("machine.json"), icon.clone())?;
                self.machine_icon.chosen = icon;
                Ok(Response::Ok)
            }
            Request::SetTitleGeneration(settings) => self.set_title_generation(settings),
            Request::SetPageTheme(theme) => {
                self.set_page_theme(theme);
                Ok(Response::Ok)
            }
            Request::SetAutoArchive(days) => {
                self.set_auto_archive(days)?;
                Ok(Response::Ok)
            }
            Request::SetSubthreadLimit(limit) => {
                self.set_subthread_limit(limit)?;
                Ok(Response::Ok)
            }
            // What may change without asking is the user's to say, never an agent's.
            Request::SetAlwaysAllowedTools(tools) => {
                anyhow::ensure!(
                    self.client_is_app(client),
                    "only the app sets what changes without asking"
                );
                self.set_always_allowed_tools(tools)?;
                Ok(Response::Ok)
            }
            Request::SetModelPreferences(preferences) => {
                self.set_model_preferences(preferences)?;
                Ok(Response::Ok)
            }
            Request::SetAcpV2(acp_v2) => {
                self.set_acp_v2(acp_v2)?;
                Ok(Response::Ok)
            }
            Request::SetPromptSuggestions(prompt_suggestions) => {
                self.set_prompt_suggestions(prompt_suggestions)?;
                Ok(Response::Ok)
            }
            Request::SetNativeSubagents(native_subagents) => {
                self.set_native_subagents(native_subagents)?;
                Ok(Response::Ok)
            }
            Request::SetContinueAfterRestarts(enabled) => {
                self.set_continue_after_restarts(enabled)?;
                Ok(Response::Ok)
            }
            Request::SetApproveInBypass(approve) => {
                self.set_approve_in_bypass(approve)?;
                Ok(Response::Ok)
            }
            Request::SetDesignDefaults(settings) => {
                self.set_design_defaults(settings)?;
                Ok(Response::Ok)
            }
            request => Err(anyhow!("not a settings request: {request:?}")),
        }
    }
}
