//! Agent-behavior settings owned by this machine's server: model preferences, ACP v2, prompt
//! suggestions, restart continuation, approval in Bypass permissions, native subagents, subthread
//! limit, auto-archive and design defaults. Each is read from the session snapshot and kept
//! current by server events; user edits send `Request::Set*` only to this server.

use std::collections::BTreeMap;

use agentz_protocol::Request;
use agentz_protocol::agents::AgentId;
use agentz_protocol::artifacts::{DesignDefaults, DesignSettings};
use agentz_protocol::models::ModelPreferences;
use gpui::Context;
use projects::ProjectId;

use super::ServerClient;
use crate::shared_settings::{SharedAutoArchive, SharedGeneralSettings, SharedSubthreads};

impl ServerClient {
    pub fn model_preferences(&self) -> &BTreeMap<AgentId, ModelPreferences> {
        &self.model_preferences
    }

    pub fn prompt_suggestions(&self) -> bool {
        self.prompt_suggestions
    }

    #[cfg(test)]
    pub fn subthread_limit(&self) -> Option<u32> {
        self.subthread_limit
    }

    pub fn auto_archive_days(&self) -> Option<u32> {
        self.auto_archive_days
    }

    /// The catalog tools that change without asking on this machine.
    pub fn always_allowed_tools(&self) -> &[String] {
        &self.always_allowed_tools
    }

    /// Lets `tool` change without asking on this machine, or makes it ask again.
    pub fn choose_always_allowed(&mut self, tool: &str, allowed: bool, cx: &mut Context<Self>) {
        let mut tools = self.always_allowed_tools.clone();
        tools.retain(|existing| existing != tool);
        if allowed {
            tools.push(tool.to_string());
        }
        if tools == self.always_allowed_tools {
            return;
        }
        self.send(Request::SetAlwaysAllowedTools(tools.clone()), cx);
        self.always_allowed_tools = tools;
        cx.notify();
    }

    pub fn design_settings(&self) -> &DesignSettings {
        &self.design_settings
    }

    pub(crate) fn general_settings(&self) -> SharedGeneralSettings {
        SharedGeneralSettings {
            continue_after_restarts: self.continue_after_restarts,
            approve_in_bypass: self.approve_in_bypass,
            acp_v2: self.acp_v2,
            prompt_suggestions: self.prompt_suggestions,
        }
    }

    pub(crate) fn shared_auto_archive(&self) -> SharedAutoArchive {
        SharedAutoArchive {
            days: self.auto_archive_days,
        }
    }

    pub(crate) fn shared_subthreads(&self) -> SharedSubthreads {
        SharedSubthreads {
            native_subagents: self.native_subagents,
            subthread_limit: self.subthread_limit,
        }
    }

    pub fn choose_model_preferences(
        &mut self,
        preferences: BTreeMap<AgentId, ModelPreferences>,
        cx: &mut Context<Self>,
    ) {
        if preferences == self.model_preferences {
            return;
        }
        self.send(Request::SetModelPreferences(preferences.clone()), cx);
        self.model_preferences = preferences;
        self.settings_revision += 1;
        cx.notify();
    }

    pub fn update_model_preferences(
        &mut self,
        agent_id: &AgentId,
        change: impl FnOnce(&mut ModelPreferences),
        cx: &mut Context<Self>,
    ) {
        let mut next = self.model_preferences.clone();
        let entry = next.entry(agent_id.clone()).or_default();
        change(entry);
        if *entry == ModelPreferences::default() {
            next.remove(agent_id);
        }
        self.choose_model_preferences(next, cx);
    }

    pub fn choose_acp_v2(&mut self, acp_v2: bool, cx: &mut Context<Self>) {
        if acp_v2 == self.acp_v2 {
            return;
        }
        self.send(Request::SetAcpV2(acp_v2), cx);
        self.acp_v2 = acp_v2;
        cx.notify();
    }

    pub fn choose_prompt_suggestions(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled == self.prompt_suggestions {
            return;
        }
        self.send(Request::SetPromptSuggestions(enabled), cx);
        self.prompt_suggestions = enabled;
        cx.notify();
    }

    /// Whether the turns a restart cuts short go on by themselves.
    pub fn continues_after_restarts(&self) -> bool {
        self.continue_after_restarts
    }

    pub fn choose_continue_after_restarts(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled == self.continue_after_restarts {
            return;
        }
        self.send(Request::SetContinueAfterRestarts(enabled), cx);
        self.continue_after_restarts = enabled;
        cx.notify();
    }

    pub fn choose_approve_in_bypass(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled == self.approve_in_bypass {
            return;
        }
        self.send(Request::SetApproveInBypass(enabled), cx);
        self.approve_in_bypass = enabled;
        cx.notify();
    }

    pub fn choose_native_subagents(&mut self, native_subagents: bool, cx: &mut Context<Self>) {
        if native_subagents == self.native_subagents {
            return;
        }
        self.send(Request::SetNativeSubagents(native_subagents), cx);
        self.native_subagents = native_subagents;
        cx.notify();
    }

    pub fn choose_subthread_limit(&mut self, limit: Option<u32>, cx: &mut Context<Self>) {
        let limit = limit.map(|limit| limit.max(1));
        if limit == self.subthread_limit {
            return;
        }
        self.send(Request::SetSubthreadLimit(limit), cx);
        self.subthread_limit = limit;
        cx.notify();
    }

    pub fn choose_auto_archive(&mut self, days: Option<u32>, cx: &mut Context<Self>) {
        let days = days.filter(|days| *days > 0);
        if days == self.auto_archive_days {
            return;
        }
        self.send(Request::SetAutoArchive(days), cx);
        self.auto_archive_days = days;
        cx.notify();
    }

    pub fn choose_design_settings(&mut self, settings: DesignSettings, cx: &mut Context<Self>) {
        if settings == self.design_settings {
            return;
        }
        self.send(Request::SetDesignDefaults(settings.clone()), cx);
        self.design_settings = settings;
        cx.notify();
    }

    pub fn choose_design_defaults(&mut self, general: DesignDefaults, cx: &mut Context<Self>) {
        let mut settings = self.design_settings.clone();
        settings.general = general;
        self.choose_design_settings(settings, cx);
    }

    pub fn choose_project_design_defaults(
        &mut self,
        project_id: ProjectId,
        defaults: Option<DesignDefaults>,
        cx: &mut Context<Self>,
    ) {
        let mut settings = self.design_settings.clone();
        settings.projects.retain(|(id, _)| *id != project_id);
        if let Some(defaults) = defaults {
            settings.projects.push((project_id, defaults));
        }
        self.choose_design_settings(settings, cx);
    }

    pub(crate) fn follow_shared_general(
        &mut self,
        settings: &SharedGeneralSettings,
        cx: &mut Context<Self>,
    ) {
        if self.shared_general_applied.as_ref() == Some(settings) {
            return;
        }
        self.shared_general_applied = Some(*settings);
        if self.general_settings() == *settings {
            return;
        }
        self.choose_continue_after_restarts(settings.continue_after_restarts, cx);
        self.choose_approve_in_bypass(settings.approve_in_bypass, cx);
        self.choose_acp_v2(settings.acp_v2, cx);
        self.choose_prompt_suggestions(settings.prompt_suggestions, cx);
    }

    pub(crate) fn clear_shared_general_applied(&mut self) {
        self.shared_general_applied = None;
    }

    pub(crate) fn follow_shared_auto_archive(
        &mut self,
        settings: &SharedAutoArchive,
        cx: &mut Context<Self>,
    ) {
        if self.shared_auto_archive_applied.as_ref() == Some(settings) {
            return;
        }
        self.shared_auto_archive_applied = Some(*settings);
        if self.shared_auto_archive() == *settings {
            return;
        }
        self.choose_auto_archive(settings.days, cx);
    }

    pub(crate) fn clear_shared_auto_archive_applied(&mut self) {
        self.shared_auto_archive_applied = None;
    }

    pub(crate) fn follow_shared_subthreads(
        &mut self,
        settings: &SharedSubthreads,
        cx: &mut Context<Self>,
    ) {
        if self.shared_subthreads_applied.as_ref() == Some(settings) {
            return;
        }
        self.shared_subthreads_applied = Some(*settings);
        if self.shared_subthreads() == *settings {
            return;
        }
        self.choose_native_subagents(settings.native_subagents, cx);
        self.choose_subthread_limit(settings.subthread_limit, cx);
    }

    pub(crate) fn clear_shared_subthreads_applied(&mut self) {
        self.shared_subthreads_applied = None;
    }

    pub(crate) fn follow_shared_design_defaults(
        &mut self,
        defaults: &DesignDefaults,
        cx: &mut Context<Self>,
    ) {
        if self.shared_design_defaults_applied.as_ref() == Some(defaults) {
            return;
        }
        self.shared_design_defaults_applied = Some(*defaults);
        if self.design_settings.general == *defaults {
            return;
        }
        self.choose_design_defaults(*defaults, cx);
    }

    pub(crate) fn clear_shared_design_defaults_applied(&mut self) {
        self.shared_design_defaults_applied = None;
    }

    pub(super) fn set_model_preferences_state(
        &mut self,
        preferences: BTreeMap<AgentId, ModelPreferences>,
        cx: &mut Context<Self>,
    ) {
        if preferences != self.model_preferences {
            self.model_preferences = preferences;
            self.settings_revision += 1;
            cx.notify();
        }
    }

    pub(super) fn set_acp_v2_state(&mut self, acp_v2: bool, cx: &mut Context<Self>) {
        if acp_v2 != self.acp_v2 {
            self.acp_v2 = acp_v2;
            cx.notify();
        }
    }

    pub(super) fn set_prompt_suggestions_state(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled != self.prompt_suggestions {
            self.prompt_suggestions = enabled;
            cx.notify();
        }
    }

    pub(super) fn set_continue_after_restarts_state(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if enabled != self.continue_after_restarts {
            self.continue_after_restarts = enabled;
            cx.notify();
        }
    }

    pub(super) fn set_approve_in_bypass_state(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled != self.approve_in_bypass {
            self.approve_in_bypass = enabled;
            cx.notify();
        }
    }

    pub(super) fn set_native_subagents_state(
        &mut self,
        native_subagents: bool,
        cx: &mut Context<Self>,
    ) {
        if native_subagents != self.native_subagents {
            self.native_subagents = native_subagents;
            cx.notify();
        }
    }

    pub(super) fn set_always_allowed_tools_state(
        &mut self,
        tools: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if tools != self.always_allowed_tools {
            self.always_allowed_tools = tools;
            cx.notify();
        }
    }

    pub(super) fn set_subthread_limit_state(&mut self, limit: Option<u32>, cx: &mut Context<Self>) {
        if limit != self.subthread_limit {
            self.subthread_limit = limit;
            cx.notify();
        }
    }

    pub(super) fn set_auto_archive_state(&mut self, days: Option<u32>, cx: &mut Context<Self>) {
        if days != self.auto_archive_days {
            self.auto_archive_days = days;
            cx.notify();
        }
    }

    pub(super) fn set_design_settings_state(
        &mut self,
        settings: DesignSettings,
        cx: &mut Context<Self>,
    ) {
        if settings != self.design_settings {
            self.design_settings = settings;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn set_model_preferences_for_test(
        &mut self,
        preferences: BTreeMap<AgentId, ModelPreferences>,
        cx: &mut Context<Self>,
    ) {
        self.set_model_preferences_state(preferences, cx);
    }

    #[cfg(test)]
    pub fn set_prompt_suggestions_for_test(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.set_prompt_suggestions_state(enabled, cx);
    }
}
