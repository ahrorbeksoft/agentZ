//! The agent's permission requests and elicitations (forms and URLs to open), and the user's
//! answers to them. Apart because each holds a responder the agent waits on.

use agent_client_protocol::v1::Responder;
use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Elicitation, Entry, SessionNotice, ToolAnswer, form_answer};

use crate::modes::{ANTIGRAVITY_QUESTION_PREFIX, CLAUDES_BYPASS_MODE, yolo_approval};
use crate::tool_calls::tool_name;
use crate::{AgentThread, ElicitationResponder, Incoming};

/// Set on the process of a Claude Agent whose Claude Code runs behind agentZ's proxy, which
/// refuses the deletes Claude Code finds dangerous while
/// [`AgentThread::set_approves_in_bypass`] is on: to the file with that setting.
pub const REMOVAL_CHECK_VARIABLE: &str = "AGENTZ_APPROVE_IN_BYPASS";

impl AgentThread {
    /// Whether to allow by itself what the agent still asks for in a mode that approves
    /// everything (`Request::SetApproveInBypass`), as Claude Code does in Bypass permissions
    /// for the user's own "ask" rules and its safety checks.
    pub fn set_approves_in_bypass(&mut self, approves: bool) {
        self.approves_in_bypass = approves;
    }

    /// The option that answers a permission request without the user: agentZ's YOLO allows
    /// what `agy acp` asks, and [`Self::set_approves_in_bypass`] what an agent asks while the
    /// thread is in a mode that approves everything. A subagent's request comes in its
    /// parent's thread and runs in its mode. Questions and plans are the user's to answer, and
    /// so is what they were shown already.
    pub(crate) fn approval_without_asking(
        &self,
        request: &acp::RequestPermissionRequest,
    ) -> Option<acp::PermissionOptionId> {
        if self.synthetic_yolo {
            let id = &request.tool_call.tool_call_id.0;
            return (!id.starts_with(ANTIGRAVITY_QUESTION_PREFIX))
                .then(|| yolo_approval(&request.options))
                .flatten();
        }
        if !self.approves_in_bypass
            || !self.is_bypassing()
            || self
                .shown_requests
                .contains(&request.tool_call.tool_call_id)
            || self.needs_the_user(request)
        {
            return None;
        }
        // Never "always", which leaves the agent a rule that outlasts the mode and the setting.
        request
            .options
            .iter()
            .find(|option| option.kind == acp::PermissionOptionKind::AllowOnce)
            .map(|option| option.option_id.clone())
    }

    /// Whether a permission request asks for more than an approval: a plan to approve or
    /// another change of mode, Claude Code's AskUserQuestion, a choice with no way to refuse it,
    /// whose options are answers, or a call the agent neither names nor gives a kind, as
    /// Codex's adapter asks an MCP server's question ("Question from MCP server"). A command of
    /// Claude's too, where nothing refuses the dangerous deletes among them.
    fn needs_the_user(&self, request: &acp::RequestPermissionRequest) -> bool {
        // The request may leave out what the tool call said before it.
        let known = self
            .view
            .entries
            .iter()
            .rev()
            .find_map(|entry| match entry {
                Entry::ToolCall(tool_call) if tool_call.id == request.tool_call.tool_call_id => {
                    Some(tool_call)
                }
                _ => None,
            });
        let kind = request
            .tool_call
            .fields
            .kind
            .or(known.map(|tool_call| tool_call.kind));
        let name = request
            .tool_call
            .meta
            .as_ref()
            .and_then(tool_name)
            .or(known.and_then(|tool_call| tool_call.tool_name.as_deref()));
        let refusable = request.options.iter().any(|option| {
            matches!(
                option.kind,
                acp::PermissionOptionKind::RejectOnce | acp::PermissionOptionKind::RejectAlways
            )
        });
        match (kind, name) {
            (Some(acp::ToolKind::SwitchMode), _)
            | (_, Some("AskUserQuestion" | "ExitPlanMode" | "EnterPlanMode"))
            | (None | Some(acp::ToolKind::Other), None) => true,
            (Some(acp::ToolKind::Execute), _) => !refusable || self.lacks_removal_check(),
            _ => !refusable,
        }
    }

    /// Whether Claude Code runs without agentZ's proxy to refuse the deletes it finds dangerous:
    /// where it has none, or with the one of an agentZ from before it did that, whose agents
    /// went on through the update. ACP doesn't say which commands those are.
    fn lacks_removal_check(&self) -> bool {
        self.confirmed_mode.as_deref() == Some(CLAUDES_BYPASS_MODE)
            && !self
                .view
                .state
                .command
                .as_ref()
                .is_some_and(|command| command.env.contains_key(REMOVAL_CHECK_VARIABLE))
    }

    pub fn respond_to_permission(
        &mut self,
        tool_call_id: &acp::ToolCallId,
        option_id: acp::PermissionOptionId,
    ) {
        // A subagent's tool call is in its subthread, which has no answer to show.
        let chosen = self
            .view
            .permission_request(tool_call_id)
            .filter(|request| request.subagent_card.is_none())
            .and_then(|request| request.options.iter().find(|option| option.id == option_id))
            .cloned();
        if let Some(option) = chosen
            && let Some(tool_call) = self.tool_call_mut(tool_call_id)
        {
            tool_call.answer = Some(ToolAnswer::Chose(option));
        }
        self.view
            .state
            .permission_requests
            .retain(|request| &request.tool_call_id != tool_call_id);
        let Some(index) = self
            .permission_responders
            .iter()
            .position(|(id, _)| id == tool_call_id)
        else {
            return;
        };
        let (_, responder) = self.permission_responders.remove(index);
        if let Err(error) = responder.respond(acp::RequestPermissionResponse::new(
            acp::RequestPermissionOutcome::Selected(acp::SelectedPermissionOutcome::new(option_id)),
        )) {
            log::error!("failed to answer the agent's permission request: {error:?}");
        }
    }

    pub(crate) fn cancel_permission_requests(&mut self) {
        self.view.state.permission_requests.clear();
        for (_, responder) in self.permission_responders.drain(..) {
            cancel_permission(responder);
        }
        self.cancel_waiting_requests(|request| matches!(request, Incoming::Permission(..)));
    }

    /// The turn is over: no one waits for an answer to what it asked any more, and an agent that
    /// never cancels its request would leave it shown.
    pub(crate) fn cancel_turn_requests(&mut self) {
        self.cancel_permission_requests();
        self.cancel_elicitations(|elicitation| {
            !elicitation.opened
                && matches!(
                    elicitation.request.scope(),
                    acp::ElicitationScope::Session(_)
                )
        });
        self.cancel_waiting_requests(|_| true);
    }

    /// Answers an elicitation. Accepting a URL keeps it shown, opened, until the agent says
    /// it's done (`elicitation/complete`), as in Zed.
    pub fn respond_to_elicitation(&mut self, id: u64, action: acp::ElicitationAction) {
        let Some(index) = self
            .elicitation_responders
            .iter()
            .position(|responder| responder.id == id)
        else {
            return;
        };
        let ElicitationResponder { responder, .. } = self.elicitation_responders.remove(index);
        let accepted = matches!(action, acp::ElicitationAction::Accept(_));
        let answered = self
            .view
            .state
            .elicitations
            .iter()
            .find(|elicitation| elicitation.id == id)
            .and_then(|elicitation| {
                let acp::ElicitationMode::Form(form) = &elicitation.request.mode else {
                    return None;
                };
                Some((
                    elicitation.tool_call_id()?.clone(),
                    form_answer(&form.requested_schema, &action)?,
                ))
            });
        if let Some((tool_call_id, answer)) = answered
            && let Some(tool_call) = self.tool_call_mut(&tool_call_id)
        {
            tool_call.answer = Some(answer);
        }
        self.view.state.elicitations.retain_mut(|elicitation| {
            if elicitation.id != id {
                return true;
            }
            elicitation.opened = accepted && elicitation.url().is_some();
            elicitation.opened
        });
        if let Err(error) = responder.respond(acp::CreateElicitationResponse::new(action)) {
            log::error!("failed to answer the agent's elicitation: {error:?}");
        }
    }

    /// Hides an opened URL elicitation, which was answered when it was opened.
    pub fn dismiss_elicitation(&mut self, id: u64) {
        self.view
            .state
            .elicitations
            .retain(|elicitation| !(elicitation.id == id && elicitation.opened));
    }

    /// Shows a notice over the composer until it's dismissed, and returns its id.
    pub fn add_notice(
        &mut self,
        severity: acp::NoticeSeverity,
        title: String,
        description: Option<String>,
    ) -> u64 {
        let id = self.next_notice_id;
        self.next_notice_id += 1;
        self.view.state.notices.push(SessionNotice {
            id,
            severity,
            title,
            description,
        });
        id
    }

    pub fn dismiss_notice(&mut self, id: u64) {
        self.view.state.notices.retain(|notice| notice.id != id);
    }

    /// Cancels the elicitations that match, and hides them.
    pub(crate) fn cancel_elicitations(&mut self, matches: impl Fn(&Elicitation) -> bool) {
        let mut cancelled = Vec::new();
        self.view.state.elicitations.retain(|elicitation| {
            let keep = !matches(elicitation);
            if !keep {
                cancelled.push(elicitation.id);
            }
            keep
        });
        let (cancel, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.elicitation_responders)
            .into_iter()
            .partition(|responder| cancelled.contains(&responder.id));
        self.elicitation_responders = keep;
        for ElicitationResponder { responder, .. } in cancel {
            cancel_elicitation(responder);
        }
    }
}

pub(crate) fn cancel_permission(responder: Responder<acp::RequestPermissionResponse>) {
    responder
        .respond(acp::RequestPermissionResponse::new(
            acp::RequestPermissionOutcome::Cancelled,
        ))
        .ok();
}

pub(crate) fn cancel_elicitation(responder: Responder<acp::CreateElicitationResponse>) {
    responder
        .respond(acp::CreateElicitationResponse::new(
            acp::ElicitationAction::Cancel,
        ))
        .ok();
}

/// Zed's checks: a URL must be web address with a host, and the mode one ACP defines.
pub(crate) fn validate_elicitation(
    request: &acp::CreateElicitationRequest,
) -> std::result::Result<(), String> {
    match &request.mode {
        acp::ElicitationMode::Url(mode) => {
            let url = url::Url::parse(&mode.url)
                .map_err(|error| format!("invalid elicitation URL: {error}"))?;
            if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
                return Err("elicitation URL must use HTTP or HTTPS and include a host".into());
            }
            Ok(())
        }
        acp::ElicitationMode::Form(_) => Ok(()),
        _ => Err("unsupported elicitation mode".into()),
    }
}
