//! `agentz_thread_questions`: the questions a thread's agent waits on the user to answer.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::ConnectionId;
use serde_json::{Value, json};

use super::{Arguments, Caller, Outcome, Server, Step, failure, invalid};

impl Server {
    /// `agentz_thread_questions`, t3code's `t3_pending_request`: the questions a thread's agent
    /// waits on the user to answer (its forms), listed, read and answered. A permission request
    /// is the user's to answer, and isn't listed.
    pub(super) fn pending_request(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = match arguments.thread_id("threadId")? {
            Some(thread_id) => self.target(caller, Some(thread_id))?,
            None => caller
                .thread_id
                .ok_or_else(|| invalid("threadId is required."))?,
        };
        // A task on another machine asks there, where an app's call doesn't go.
        if caller.app.is_some()
            && self
                .projects
                .thread(thread_id)
                .is_some_and(|thread| thread.runs_on().is_some())
        {
            return Err(invalid(format!(
                "Thread {} is a task that runs on another machine; ask there.",
                thread_id.0
            )));
        }
        if let Some(outcome) = self.pending_request_elsewhere(thread_id, arguments) {
            return outcome;
        }
        let action = arguments
            .string("action", 16)?
            .ok_or_else(|| invalid("action is required."))?;
        let questions = self.pending_questions(thread_id);
        if action == "list" {
            return Ok(Step::Done(json!({
                "threadId": thread_id.0,
                "requestIds": questions,
            })));
        }
        let request_id = arguments
            .number("requestId")?
            .ok_or_else(|| invalid("requestId is required."))?;
        let not_pending = || {
            failure(
                "request_not_found",
                format!(
                    "Thread {} has no pending question {request_id}: it was answered or \
                     dismissed.",
                    thread_id.0
                ),
            )
        };
        if !questions.contains(&request_id) {
            return Err(not_pending());
        }
        let elicitation = self
            .threads
            .get(&thread_id)
            .and_then(|thread| {
                thread
                    .elicitations()
                    .iter()
                    .find(|elicitation| elicitation.id == request_id)
            })
            .cloned()
            .ok_or_else(not_pending)?;
        let acp::ElicitationMode::Form(form) = &elicitation.request.mode else {
            return Err(not_pending());
        };
        match action {
            "read" => {
                let schema = &form.requested_schema;
                let questions: Vec<Value> = agentz_protocol::thread::form_questions(schema)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|question| {
                        json!({
                            "field": question.field,
                            "title": agentz_protocol::thread::property_title(schema, question.field),
                            "otherField": question.other,
                        })
                    })
                    .collect();
                Ok(Step::Done(json!({
                    "threadId": thread_id.0,
                    "requestId": request_id,
                    "message": elicitation.request.message,
                    "questions": questions,
                    "schema": schema,
                    "note": "Answer with action respond and answers: an object of the schema's \
                         fields, each a string (a choice's value), a list of them for a field \
                         that takes several, a number or a boolean. A question's otherField \
                         takes an answer of your own.",
                })))
            }
            "respond" => {
                let answers = arguments
                    .0
                    .get("answers")
                    .cloned()
                    .ok_or_else(|| invalid("answers is required."))?;
                let content: std::collections::BTreeMap<String, acp::ElicitationContentValue> =
                    serde_json::from_value(answers).map_err(|error| {
                        invalid(format!(
                            "answers must be an object of strings, lists of strings, numbers \
                             and booleans: {error}"
                        ))
                    })?;
                if let Some(field) = content
                    .keys()
                    .find(|field| !form.requested_schema.properties.contains_key(*field))
                {
                    return Err(invalid(format!("The question has no field {field}.")));
                }
                let action = acp::ElicitationAction::Accept(
                    acp::ElicitationAcceptAction::new().content(content),
                );
                self.update_thread(ConnectionId::Thread(thread_id), |thread| {
                    thread.respond_to_elicitation(request_id, action)
                })
                .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
                Ok(Step::Done(json!({
                    "threadId": thread_id.0,
                    "requestId": request_id,
                    "answered": true,
                })))
            }
            action => Err(invalid(format!(
                "Unknown action {action}. Actions: list, read, respond."
            ))),
        }
    }
}
