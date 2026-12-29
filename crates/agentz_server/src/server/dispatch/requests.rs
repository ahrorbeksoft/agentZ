//! Requests answered once their work is done, off the server's task or after an answer from
//! elsewhere: each goes to its feature's code with the call to answer. The others are answered
//! at once ([`Server::handle_request`]).

use agentz_protocol::{ErrorResponse, Request, Response, ServerMessage};
use anyhow::anyhow;

use crate::server::{ClientId, Server};

impl Server {
    pub(super) fn request(&mut self, client: ClientId, id: u64, request: Request) {
        match request {
            Request::CallTool {
                caller,
                name,
                arguments,
            } => self.call_tool(client, id, caller, name, arguments),
            Request::ThreadDiff {
                thread_id,
                scope,
                known,
            } => self.thread_diff(client, id, thread_id, scope, known),
            Request::ThreadChanges { thread_id, scope } => {
                self.thread_changes(client, id, thread_id, scope)
            }
            Request::SubscribeThread(connection) => self.subscribe_thread(client, id, connection),
            Request::ResumeThread {
                connection,
                copy,
                revision,
            } => self.resume_thread(client, id, connection, copy, revision),
            Request::HandOff {
                stop_running_turns,
                executable,
            } => self.update_server(client, id, stop_running_turns, executable),
            Request::RestoreCheckpoint { thread_id, scope } => {
                self.restore_checkpoint(client, id, thread_id, scope)
            }
            Request::UndoRevert {
                thread_id,
                scope,
                discard_changes,
            } => self.undo_revert(client, id, thread_id, scope, discard_changes),
            Request::EditMessage {
                thread_id,
                entry,
                prompt,
                put_files_back,
            } => self.edit_message(client, id, thread_id, entry, prompt, put_files_back, None),
            Request::ChangesSinceMessage { thread_id, entry } => {
                self.changes_since_message(client, id, thread_id, entry)
            }
            request @ (Request::ListBranches { .. }
            | Request::SwitchBranch { .. }
            | Request::GitCommit { .. }
            | Request::GitPush { .. }
            | Request::StopGitPush { .. }) => self.git_request(client, id, request),
            Request::ListAgentSessions { agent_id, account } => {
                self.list_agent_sessions(client, id, agent_id, account)
            }
            Request::UseLimitReset { agent_id, account } => {
                self.use_limit_reset(client, id, agent_id, account)
            }
            Request::Authenticate {
                connection,
                method_id,
                meta,
            } => self.authenticate(client, id, connection, method_id, meta),
            Request::ListFiles(of) => self.list_files(client, id, of),
            Request::ExistingFiles(paths) => self.existing_files(client, id, paths),
            Request::FileChanges { thread_id, path } => {
                self.file_changes(client, id, thread_id, path)
            }
            Request::FileStatuses(of) => self.file_statuses(client, id, of),
            Request::MentionedThread(thread_id) => {
                self.read_mentioned_thread(client, id, thread_id)
            }
            Request::ThreadMarkdown(thread_id) => self.read_thread_markdown(client, id, thread_id),
            Request::ProjectFavicon(project_id) => self.project_favicon(client, id, project_id),
            Request::RegenerateTitle(thread_id) => self.regenerate_title(client, id, thread_id),
            Request::CleanUpDictation {
                text,
                instructions,
                generation,
            } => self.clean_up_dictation(client, id, text, instructions, generation),
            Request::ProjectImageFiles(project_id) => {
                self.project_image_files(client, id, project_id)
            }
            Request::SaveCustomAgent(change) => self.save_custom_agent(client, id, change),
            Request::ClearStorage(cache) => self.clear_storage(client, id, cache),
            Request::CleanUpNow => self.clean_up_now(client, id),
            Request::CleanBuildOutput(path) => self.clean_build_output(client, id, path),
            request @ (Request::AddAttachment { .. }
            | Request::CopyAttachment { .. }
            | Request::Attachment { .. }
            | Request::ImageFile { .. }
            | Request::UploadFile { .. }
            | Request::ReadUploadedFile { .. }) => self.attachment_request(client, id, request),
            Request::SubscribeTerminal(key) => self.subscribe_terminal(client, id, key),
            Request::StopLocalServer { pid } => self.stop_local_server(client, id, pid),
            request @ (Request::UsageStats(_) | Request::SetModelPrice { .. }) => {
                self.usage_stats_request(client, id, request)
            }
            Request::ReplacedEntries { thread_id, made_at } => {
                self.replaced_entries(client, id, thread_id, made_at)
            }
            Request::SearchMessages(search) => self.search_messages(client, id, search),
            Request::Artifact(request) => {
                self.answer_artifact_request(request, move |server, reply| {
                    let reply = reply
                        .map(Response::Artifact)
                        .map_err(|error| anyhow!(error));
                    server.respond(client, id, reply)
                })
            }
            Request::Network(request) => self.network_request(client, id, request),
            Request::BrowserFiles(request) => self.browser_files_request(client, id, request),
            Request::AccountSync(request) => self.account_sync_request(client, id, request),
            Request::MoveThread(request) => self.move_thread_request(client, id, request),
            Request::CloneProject { url, path } => self.clone_project(client, id, url, path),
            Request::McpSignIn(request) => self.mcp_sign_in_request(client, id, request),
            request @ (Request::CreateThread { .. }
            | Request::CreateTerminalThread { .. }
            | Request::CreateWorkspacesThread { .. }
            | Request::ProjectGit(_)
            | Request::FolderGit(_)
            | Request::FetchOrigin(_)
            | Request::RemoveWorkspace { .. }
            | Request::SyncWorkspace { .. }
            | Request::BringBackWorkspace { .. }) => self.workspace_request(client, id, request),
            Request::CompleteSetupLogin {
                thread_id,
                id: card_id,
                address,
            } => self.complete_setup_login(client, id, thread_id, card_id, address),
            Request::CompleteLoginPage {
                connection,
                address,
            } => self.complete_login_page(client, id, connection, address),
            Request::RunApprovedTool { name, arguments } => {
                self.run_approved_tool(client, id, name, arguments)
            }
            Request::AnswerSecretRequest {
                connection,
                request,
                answer,
            } => self.take_secret_answer(client, id, connection, request, answer),
            Request::RepoSkills { action } => self.repo_skill_request(client, id, action),
            Request::ProjectSkills(project_id) => {
                self.project_skills_request(client, id, project_id)
            }
            Request::BrowseDirectories { partial_path } => self.spawn_then(
                async move {
                    tokio::task::spawn_blocking(move || crate::directories::browse(&partial_path))
                        .await
                        .map_err(anyhow::Error::from)
                        .and_then(|listing| listing)
                },
                move |server, listing| {
                    server.respond(client, id, listing.map(Response::Directories))
                },
            ),
            request => {
                let result = self
                    .handle_request(client, request)
                    .map_err(|error| ErrorResponse {
                        message: format!("{error:#}"),
                    });
                // What the request changed goes first, so a client that hears back from, say,
                // `CreateThread` already has the thread.
                self.send_changes();
                self.send(client, ServerMessage::Response { id, result });
            }
        }
    }
}
