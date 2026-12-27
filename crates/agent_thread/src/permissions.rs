//! The agent's permission requests and elicitations (forms and URLs to open), and the user's
//! answers to them. Apart because each holds a responder the agent waits on.

use agent_client_protocol::v1::Responder;
use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Elicitation, ToolAnswer, form_answer};

use crate::{AgentThread, ElicitationResponder, Incoming};

impl AgentThread {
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
