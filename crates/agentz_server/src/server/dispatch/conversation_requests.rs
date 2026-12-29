//! Requests to a conversation: its messages, what its agent asks, its settings, and logging the
//! agent in and out.

use agentz_protocol::{ConnectionId, Request, Response};
use anyhow::{Result, anyhow};

use crate::server::{ClientId, Server};

impl Server {
    pub(super) fn conversation_request(
        &mut self,
        client: ClientId,
        request: Request,
    ) -> Result<Response> {
        match request {
            Request::DropHandoff {
                connection,
                made_at,
            } => {
                self.update_thread(connection, |thread| thread.drop_handoff(made_at))?;
                Ok(Response::Ok)
            }
            Request::Prompt {
                connection,
                prompt,
                message_id,
            } => self.user_prompt(connection, prompt, message_id, false),
            Request::Cancel(connection) => {
                let is_stopped = match connection {
                    ConnectionId::Thread(thread_id) => {
                        self.stop_requested(thread_id);
                        self.stop_workspace_setup(thread_id)
                            || self.stop_subagent(thread_id)
                            || self.stop_waiting_task(thread_id)
                    }
                    ConnectionId::LoginSession(_) => false,
                };
                if !is_stopped {
                    if let ConnectionId::Thread(thread_id) = connection {
                        self.close_stopped_turns_secrets(thread_id);
                    }
                    self.update_thread(connection, |thread| thread.cancel())?;
                }
                Ok(Response::Ok)
            }
            Request::CancelWithSubthreads(connection) => {
                if let ConnectionId::Thread(thread_id) = connection {
                    self.cancel_subthreads(thread_id);
                    self.stop_workspace_setup(thread_id);
                    self.close_stopped_turns_secrets(thread_id);
                }
                self.update_thread(connection, |thread| thread.cancel())?;
                Ok(Response::Ok)
            }
            Request::RespondToPermission {
                connection,
                tool_call_id,
                option_id,
            } => {
                self.update_thread(connection, |thread| {
                    thread.respond_to_permission(&tool_call_id, option_id)
                })?;
                Ok(Response::Ok)
            }
            Request::CancelToolCall {
                connection,
                tool_call_id,
            } => {
                self.update_thread(connection, |thread| thread.cancel_tool_call(&tool_call_id))?;
                Ok(Response::Ok)
            }
            Request::SetConfigOption {
                connection,
                config_id,
                value,
            } => {
                self.choose_config_option(connection, config_id, value, false)?;
                Ok(Response::Ok)
            }
            Request::SetMode {
                connection,
                mode_id,
            } => {
                self.update_thread(connection, |thread| thread.set_mode(mode_id))?;
                Ok(Response::Ok)
            }
            Request::ClearPlan(connection) => {
                self.update_thread(connection, |thread| thread.clear_plan())?;
                Ok(Response::Ok)
            }
            Request::CancelAuthentication(connection) => {
                self.update_thread(connection, |thread| thread.cancel_authentication())?;
                Ok(Response::Ok)
            }
            Request::RespondToElicitation {
                connection,
                elicitation,
                action,
            } => {
                self.update_thread(connection, |thread| {
                    thread.respond_to_elicitation(elicitation, action)
                })?;
                Ok(Response::Ok)
            }
            Request::SaveMessageSecret { connection, value } => {
                self.save_message_secret(connection, &value)
            }
            Request::DeleteSecretFiles {
                connection,
                request,
            } => {
                self.delete_secret_files(connection, request);
                Ok(Response::Ok)
            }
            Request::DismissElicitation {
                connection,
                elicitation,
            } => {
                self.update_thread(connection, |thread| thread.dismiss_elicitation(elicitation))?;
                Ok(Response::Ok)
            }
            Request::DismissNotice { connection, notice } => {
                self.update_thread(connection, |thread| thread.dismiss_notice(notice))?;
                Ok(Response::Ok)
            }
            Request::TerminalLogin {
                connection,
                method_id,
            } => {
                self.client(client)?;
                self.note_login_start(connection, client);
                self.start_terminal_login(connection, method_id)?;
                Ok(Response::Ok)
            }
            Request::OpenLoginPage { connection, url } => {
                let in_terminal_login = self.terminal_login_runs(connection);
                let for_clients = self.login_pages_to_clients(connection);
                // Only a connection that's running: this mustn't start a thread's agent.
                let runs = match connection {
                    ConnectionId::Thread(thread_id) => self.threads.contains_key(&thread_id),
                    ConnectionId::LoginSession(login_session_id) => {
                        self.login_sessions.contains_key(&login_session_id)
                    }
                };
                if !runs {
                    return Err(anyhow!("the agent isn't running"));
                }
                self.update_thread(connection, |thread| {
                    thread.open_login_page(url.into(), in_terminal_login, for_clients)
                })?
                .map_err(|error| anyhow!(error))?;
                Ok(Response::Ok)
            }
            Request::Reauthenticate(connection) => {
                self.update_thread(connection, |thread| thread.reauthenticate())?;
                Ok(Response::Ok)
            }
            Request::Logout(connection) => {
                self.logout(connection)?;
                Ok(Response::Ok)
            }
            Request::RetrySession(connection) => {
                self.update_thread(connection, |thread| thread.retry_session())?;
                Ok(Response::Ok)
            }
            Request::RetryMessage(connection) => {
                self.retry_message(connection)?;
                if let ConnectionId::Thread(thread_id) = connection {
                    self.projects.unarchive_thread(thread_id);
                }
                Ok(Response::Ok)
            }
            Request::Reload(connection) => {
                self.reload(connection)?;
                if let ConnectionId::LoginSession(login_session_id) = connection {
                    self.check_login_session_with_command(login_session_id);
                }
                Ok(Response::Ok)
            }
            _ => Err(anyhow!("not a conversation request")),
        }
    }
}
