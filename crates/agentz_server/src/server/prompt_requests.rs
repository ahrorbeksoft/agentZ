//! Messages to agents with what the user mentioned in them (Zed's mentions): files and folders
//! of the thread's machine, other threads' conversations (read here, or by the app on another
//! machine) and pasted images, and the files @ can mention.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use agent_thread::{Attachments, MessagePart, QueuedMessage};
use agentz_protocol::agents::AgentId;
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::mentioned_thread;
use agentz_protocol::{
    ConnectionId, FileEntry, FileListing, FileStatus, FilesOf, GitFileStatus, PromptPart, Response,
};
use anyhow::{Context as _, Result, anyhow};
use collections::HashSet;
use projects::{ThreadCreator, ThreadId};
use util::ResultExt as _;

use super::{ClientId, Server, kept_conversations};

/// How long a message waits for the threads it mentions to load their conversations.
const MENTIONED_THREADS_TIMEOUT: Duration = Duration::from_secs(30);
/// A mentioned file bigger than this goes as a link rather than its contents.
const MENTIONED_FILE_LIMIT: u64 = 1024 * 1024;
/// What a message says in place of an image that's gone or can't be read.
const MISSING_IMAGE: &str = "(An image here couldn't be read.)";

/// A message waiting for the threads it mentions.
pub(super) struct PendingPrompt {
    connection: ConnectionId,
    prompt: Vec<PromptPart>,
    /// The queued message it is when it goes into the turn the agent is working on
    /// ([`agentz_protocol::Request::SteerQueuedMessage`]).
    steer: Option<u64>,
    /// The id its client gave it ([`agentz_protocol::thread::MessageMark`]).
    message_id: Option<u64>,
    deadline: Instant,
}

/// A [`agentz_protocol::Request::MentionedThread`] waiting for the thread to load its
/// conversation.
pub(super) struct PendingMentionRead {
    client: ClientId,
    id: u64,
    thread_id: ThreadId,
    deadline: Instant,
}

impl Server {
    /// Sends a message to a thread's agent ([`agentz_protocol::Request::Prompt`]), or, as the
    /// queued message `steer`, into the turn it's working on. `message_id` is the id its
    /// client gave it.
    pub(super) fn prompt(
        &mut self,
        connection: ConnectionId,
        prompt: Vec<PromptPart>,
        steer: Option<u64>,
        message_id: Option<u64>,
    ) -> Result<Response> {
        self.prompt_from(connection, prompt, steer, message_id, None)
    }

    /// [`Server::prompt`], marked as coming from the agent that wrote it, if one did. An
    /// agent's is plain text.
    pub(super) fn prompt_from(
        &mut self,
        connection: ConnectionId,
        prompt: Vec<PromptPart>,
        steer: Option<u64>,
        message_id: Option<u64>,
        from: Option<ThreadCreator>,
    ) -> Result<Response> {
        if let ConnectionId::Thread(thread_id) = connection {
            self.ensure_takes_messages(thread_id)?;
        }
        let prompt = match connection {
            ConnectionId::Thread(thread_id) => {
                self.refuse_during_setup(thread_id)?;
                // As t3code's turn start does: a message to a snoozed thread brings it back,
                // unless the user's leave it snoozed.
                if !self.projects.is_snooze_kept(thread_id, SystemTime::now()) {
                    self.projects.wake_thread(thread_id);
                }
                self.give_chat_its_folder(thread_id, &prompt)?;
                let plan = self
                    .projects
                    .thread(thread_id)
                    .and_then(|thread| thread.planned_workspace.clone());
                if let Some(plan) = plan {
                    self.set_up_workspace(thread_id, plan, prompt, message_id)?;
                    return Ok(Response::Ok);
                }
                match self.remake_workspace(thread_id, prompt, message_id, from)? {
                    Some(prompt) => prompt,
                    None => return Ok(Response::Ok),
                }
            }
            ConnectionId::LoginSession(_) => prompt,
        };
        if let (ConnectionId::Thread(thread_id), None) = (connection, steer) {
            self.leave_dead_connection(thread_id);
            self.start_agent_for_message(thread_id)?;
        }
        let steering = steer.map(|id| QueuedMessage {
            id,
            prompt: prompt.clone(),
            message_id,
        });
        if prompt
            .iter()
            .all(|part| matches!(part, PromptPart::Text(_)))
        {
            let text = prompt
                .into_iter()
                .map(|part| match part {
                    PromptPart::Text(text) => text,
                    _ => String::new(),
                })
                .collect();
            self.update_thread(connection, |thread| match steering {
                Some(message) => {
                    let id = message.id;
                    thread.show_steering(message);
                    thread.steer(id, text)
                }
                None => match from {
                    Some(from) => thread.send_from(text, from),
                    None => thread.send_as(text, message_id),
                },
            })?;
        } else {
            // Starts the thread's agent first, as plain text does.
            self.update_thread(connection, |_| ())?;
            self.queue_prompt(connection, prompt, steer, message_id)?;
            // It shows as steering while what it mentions is read, and otherwise as held.
            match steering {
                Some(message) => {
                    self.update_thread(connection, |thread| thread.show_steering(message))?
                }
                None => self.update_thread(connection, |thread| thread.hold_message(message_id))?,
            }
        }
        Ok(Response::Ok)
    }

    /// Has the conversation of a thread being mentioned ready: its running agent's, or what's
    /// kept of it, or without that its agent's, which is started.
    fn load_mentioned(&mut self, thread_id: ThreadId) -> Result<()> {
        if self.threads.contains_key(&thread_id)
            || self.mentioned_conversations.contains_key(&thread_id)
        {
            return Ok(());
        }
        let Some(kept) = self.read_kept_conversation(thread_id) else {
            let thread = self.start_thread(thread_id)?;
            self.threads.insert(thread_id, thread);
            return Ok(());
        };
        self.mentioned_conversations.insert(thread_id, None);
        self.spawn_then(kept, move |server, kept| {
            if kept.is_some() {
                server.mentioned_conversations.insert(thread_id, kept);
            } else {
                server.mentioned_conversations.remove(&thread_id);
                server
                    .update_thread(ConnectionId::Thread(thread_id), |_| ())
                    .log_err();
            }
        });
        Ok(())
    }

    fn is_mentioned_loading(&self, thread_id: ThreadId) -> bool {
        match self.mentioned_conversations.get(&thread_id) {
            Some(kept) => kept.is_none(),
            None => self
                .threads
                .get(&thread_id)
                .is_some_and(kept_conversations::is_loading),
        }
    }

    /// Sends a message once the threads it mentions have their conversations.
    pub(super) fn queue_prompt(
        &mut self,
        connection: ConnectionId,
        prompt: Vec<PromptPart>,
        steer: Option<u64>,
        message_id: Option<u64>,
    ) -> Result<()> {
        for part in &prompt {
            if let PromptPart::Thread(thread_id) = part {
                let is_agent_thread = self
                    .projects
                    .thread(*thread_id)
                    .is_some_and(|thread| thread.terminal.is_none());
                anyhow::ensure!(is_agent_thread, "the mentioned thread is gone");
                self.load_mentioned(*thread_id)?;
            }
        }
        let deadline = Instant::now() + MENTIONED_THREADS_TIMEOUT;
        self.pending_prompts.push(PendingPrompt {
            connection,
            prompt,
            steer,
            message_id,
            deadline,
        });
        self.wake_at(deadline);
        self.send_waiting_prompts();
        Ok(())
    }

    /// Whether a message to the thread waits for the threads it mentions, for its files and
    /// images to be read, or for the thread's new workspace.
    pub(super) fn has_waiting_prompt(&self, thread_id: ThreadId) -> bool {
        let connection = ConnectionId::Thread(thread_id);
        self.pending_prompts
            .iter()
            .any(|pending| pending.connection == connection)
            || self.reading_prompts.contains(&connection)
            || self.has_workspace_setup(thread_id)
    }

    /// Answers with a thread's conversation once it has loaded, for a message on another
    /// machine.
    pub(super) fn read_mentioned_thread(&mut self, client: ClientId, id: u64, thread_id: ThreadId) {
        let is_agent_thread = self
            .projects
            .thread(thread_id)
            .is_some_and(|thread| thread.terminal.is_none());
        if !is_agent_thread {
            return self.respond(client, id, Err(anyhow!("the mentioned thread is gone")));
        }
        if let Err(error) = self.load_mentioned(thread_id) {
            return self.respond(client, id, Err(error));
        }
        let deadline = Instant::now() + MENTIONED_THREADS_TIMEOUT;
        self.pending_mention_reads.push(PendingMentionRead {
            client,
            id,
            thread_id,
            deadline,
        });
        self.wake_at(deadline);
        self.send_changes();
    }

    /// Sends the waiting messages whose mentioned threads have loaded, or that waited long
    /// enough, and the conversations read for other machines.
    pub(super) fn send_waiting_prompts(&mut self) {
        let now = Instant::now();
        for pending in std::mem::take(&mut self.pending_mention_reads) {
            if self.is_mentioned_loading(pending.thread_id) && now < pending.deadline {
                self.pending_mention_reads.push(pending);
                continue;
            }
            let result = match self.mentioned_thread(pending.thread_id) {
                MessagePart::Thread { title, text, .. } => {
                    Ok(Response::Conversation { title, text })
                }
                _ => Err(anyhow!("the mentioned thread is gone")),
            };
            let result = result.map_err(|error| agentz_protocol::ErrorResponse {
                message: format!("{error:#}"),
            });
            self.send(
                pending.client,
                agentz_protocol::ServerMessage::Response {
                    id: pending.id,
                    result,
                },
            );
        }
        for pending in std::mem::take(&mut self.pending_prompts) {
            if let ConnectionId::Thread(thread_id) = pending.connection
                && self.projects.thread(thread_id).is_none()
            {
                continue;
            }
            let is_loading = pending.prompt.iter().any(|part| match part {
                PromptPart::Thread(thread_id) => self.is_mentioned_loading(*thread_id),
                _ => false,
            });
            if is_loading && now < pending.deadline {
                self.pending_prompts.push(pending);
            } else {
                self.send_prompt(
                    pending.connection,
                    pending.prompt,
                    pending.steer,
                    pending.message_id,
                );
            }
        }
        if !self.mentioned_conversations.is_empty() {
            let prompts = self
                .pending_prompts
                .iter()
                .flat_map(|pending| &pending.prompt);
            let mentioned: HashSet<ThreadId> = prompts
                .filter_map(|part| match part {
                    PromptPart::Thread(thread_id) => Some(*thread_id),
                    _ => None,
                })
                .chain(self.pending_mention_reads.iter().map(|read| read.thread_id))
                .collect();
            self.mentioned_conversations
                .retain(|thread_id, _| mentioned.contains(thread_id));
        }
    }

    /// Takes the mentioned threads' conversations now, reads the mentioned files and the
    /// images off the server's task, then sends.
    fn send_prompt(
        &mut self,
        connection: ConnectionId,
        prompt: Vec<PromptPart>,
        steer: Option<u64>,
        message_id: Option<u64>,
    ) {
        let attachments = match connection {
            ConnectionId::Thread(thread_id) => Some(self.attachments_for_thread(thread_id)),
            ConnectionId::LoginSession(_) => None,
        };
        let parts: Vec<UnreadPart> = prompt
            .into_iter()
            .map(|part| match part {
                PromptPart::Text(text) => UnreadPart::Read(MessagePart::Text(text)),
                PromptPart::Thread(thread_id) => UnreadPart::Read(self.mentioned_thread(thread_id)),
                PromptPart::Image(id) => UnreadPart::Image(id),
                PromptPart::Path(path) => UnreadPart::Path(path),
                PromptPart::Conversation { uri, title, text } => {
                    UnreadPart::Read(MessagePart::Thread { uri, title, text })
                }
                // The name goes into the message's markdown and its link, so only a plain
                // one does.
                PromptPart::Secret { name, path } => UnreadPart::Read(MessagePart::Secret {
                    name: if agentz_protocol::is_secret_name(&name) {
                        name
                    } else {
                        "SECRET".to_string()
                    },
                    path,
                }),
            })
            .collect();
        self.reading_prompts.push(connection);
        self.spawn_then(
            async move {
                let mut resolved = Vec::with_capacity(parts.len());
                for part in parts {
                    match part {
                        UnreadPart::Read(part) => resolved.push(part),
                        UnreadPart::Path(path) => resolved.push(mentioned_path(path).await),
                        UnreadPart::Image(id) => {
                            match attached_image(attachments.clone(), id).await {
                                Ok(part) => resolved.push(part),
                                // The message says so: it would look sent whole otherwise.
                                Err(error) => {
                                    log::error!("failed to send an image: {error:#}");
                                    resolved.push(MessagePart::Text(MISSING_IMAGE.to_string()));
                                }
                            }
                        }
                    }
                }
                resolved
            },
            move |server, parts| {
                if let Some(index) = server
                    .reading_prompts
                    .iter()
                    .position(|reading| *reading == connection)
                {
                    server.reading_prompts.remove(index);
                }
                server.send_read_prompt(connection, parts, steer, message_id);
            },
        );
    }

    /// Sends a message once what it mentions is read. In the meantime its thread may have
    /// started another turn, lost its agent or become the next server's: then it waits in the
    /// queue ([`Self::return_to_queue`]).
    fn send_read_prompt(
        &mut self,
        connection: ConnectionId,
        parts: Vec<MessagePart>,
        steer: Option<u64>,
        message_id: Option<u64>,
    ) {
        // A setup showed its message until now, when its entry or the queue does.
        if steer.is_none()
            && let ConnectionId::Thread(thread_id) = connection
            && let Some(thread) = self.threads.get_mut(&thread_id)
        {
            thread.set_workspace_setup(None);
        }
        let waits = match connection {
            ConnectionId::Thread(thread_id) => self.threads.get(&thread_id).is_some_and(|thread| {
                thread.is_paused()
                    || match steer {
                        Some(_) => thread.has_failed(),
                        None => thread.is_working(),
                    }
            }),
            ConnectionId::LoginSession(_) => false,
        };
        let sent = !waits
            && self
                .update_thread(connection, |thread| match steer {
                    Some(id) => thread.steer_message(id, parts),
                    None => thread.send_message_as(parts, message_id),
                })
                .log_err()
                .is_some();
        if sent {
            return;
        }
        let ConnectionId::Thread(thread_id) = connection else {
            return;
        };
        let steering: Vec<u64> = self
            .threads
            .get_mut(&thread_id)
            .map(|thread| {
                if let Some(id) = steer {
                    thread.stop_showing_steering(id);
                }
                let steering = &thread.state.steering_messages;
                steering.iter().map(|message| message.id).collect()
            })
            .unwrap_or_default();
        self.return_to_queue(thread_id, |sending| match steer {
            Some(id) => sending.id == id,
            None => !steering.contains(&sending.id),
        });
    }

    fn mentioned_thread(&self, thread_id: ThreadId) -> MessagePart {
        let title = self
            .projects
            .thread(thread_id)
            .map(|thread| thread.title.clone())
            .unwrap_or_default();
        let running = self.threads.get(&thread_id);
        let conversation = match self.mentioned_conversations.get(&thread_id) {
            Some(Some(kept)) => Some(kept),
            _ => running.map(|thread| &**thread),
        };
        let text = match conversation {
            Some(conversation) => {
                let agent_name = self
                    .projects
                    .thread(thread_id)
                    .and_then(|thread| thread.agent_id.clone())
                    .map(|agent_id| self.agent_name(&AgentId::new(agent_id)))
                    .or_else(|| running.map(|thread| thread.agent_name().clone()))
                    .unwrap_or_else(|| "Agent".into());
                mentioned_thread(conversation, &agent_name, &title)
            }
            None => format!("(The conversation of \"{title}\" couldn't be loaded.)"),
        };
        MessagePart::Thread {
            uri: format!("agentz://thread/{}", thread_id.0),
            title,
            text,
        }
    }

    fn files_root(&self, of: &FilesOf) -> Result<PathBuf> {
        match of {
            FilesOf::Thread(thread_id) => self
                .projects
                .thread_folder(*thread_id)
                .context("no such thread"),
            FilesOf::Folder(folder) => {
                anyhow::ensure!(folder.is_dir(), "{} isn't a folder here", folder.display());
                Ok(folder.clone())
            }
        }
    }

    /// Which of the files a message names are there. Off the server's task: a folder can be on
    /// a disk that takes its time.
    pub(super) fn existing_files(&mut self, client: ClientId, id: u64, paths: Vec<PathBuf>) {
        self.spawn_then(
            async move {
                tokio::task::spawn_blocking(move || {
                    let there = paths.into_iter().filter(|path| path.is_file());
                    there.collect()
                })
                .await
                .context("looking for the files")
            },
            move |server, there| server.respond(client, id, there.map(Response::ExistingFiles)),
        );
    }

    /// The files and folders @ can mention, in the folder the thread works in, or a folder's.
    pub(super) fn list_files(&mut self, client: ClientId, id: u64, of: FilesOf) {
        let root = match self.files_root(&of) {
            Ok(root) => root,
            Err(error) => return self.respond(client, id, Err(error)),
        };
        // Until its first message, a chat has no folder of its own: the one it would list holds
        // every chat's.
        let is_chat_without_folder = match of {
            FilesOf::Thread(thread_id) => self
                .projects
                .thread(thread_id)
                .is_some_and(|thread| thread.is_chat() && thread.workspace.is_none()),
            FilesOf::Folder(_) => false,
        };
        if is_chat_without_folder {
            return self.respond(client, id, Ok(Response::Files(FileListing::default())));
        }
        self.spawn_then(
            async move {
                tokio::task::spawn_blocking(move || list_files(root, |_| true))
                    .await
                    .context("listing the files")?
            },
            move |server, listing| server.respond(client, id, listing.map(Response::Files)),
        );
    }
}

impl Server {
    /// What git says changed in the thread's folder or another (`git status`), for its file
    /// explorer. Outside git, nothing.
    pub(super) fn file_statuses(&mut self, client: ClientId, id: u64, of: FilesOf) {
        let root = match self.files_root(&of) {
            Ok(root) => root,
            Err(error) => return self.respond(client, id, Err(error)),
        };
        self.spawn_then(
            async move {
                let status = crate::git::git(
                    &root,
                    &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
                    &crate::folder_git::NO_LOCKS,
                )
                .await;
                Ok(status
                    .map(|status| parse_statuses(&status))
                    .unwrap_or_default())
            },
            move |server, statuses| {
                server.respond(client, id, statuses.map(Response::FileStatuses))
            },
        );
    }
}

/// `git status --porcelain=v1 -z`: `XY path`, each ended by a NUL, a rename's or copy's old
/// path after it as one more.
fn parse_statuses(output: &str) -> Vec<FileStatus> {
    let mut statuses = Vec::new();
    let mut fields = output.split('\0');
    while let Some(field) = fields.next() {
        let (Some(code), Some(path)) = (field.get(..2), field.get(3..)) else {
            continue;
        };
        let (index, worktree) = (code.as_bytes()[0], code.as_bytes()[1]);
        if matches!(index, b'R' | b'C') {
            // The old path.
            fields.next();
        }
        let status = match (index, worktree) {
            (b'?', b'?') => GitFileStatus::Untracked,
            (b'!', b'!') => continue,
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => GitFileStatus::Conflicted,
            (b'A', _) => GitFileStatus::Added,
            (b'D', _) | (_, b'D') => GitFileStatus::Deleted,
            _ => GitFileStatus::Modified,
        };
        statuses.push(FileStatus {
            path: path.to_string(),
            status,
        });
    }
    statuses
}

/// A part of a message, before what it names is read.
enum UnreadPart {
    Read(MessagePart),
    Path(PathBuf),
    Image(AttachmentId),
}

/// An image kept for the thread, with its bytes.
async fn attached_image(attachments: Option<Attachments>, id: AttachmentId) -> Result<MessagePart> {
    let attachments = attachments.context("only threads take images")?;
    let read = {
        let id = id.clone();
        tokio::task::spawn_blocking(move || attachments.read_base64(&id))
    };
    let data = read.await.context("reading the image")??;
    Ok(MessagePart::Image { id, data })
}

/// A mentioned path: a folder, or a file with its contents when they're text and not too big.
async fn mentioned_path(path: PathBuf) -> MessagePart {
    let Ok(metadata) = tokio::fs::metadata(&path).await else {
        return MessagePart::File {
            path,
            contents: None,
        };
    };
    if metadata.is_dir() {
        return MessagePart::Folder(path);
    }
    let contents = if metadata.len() <= MENTIONED_FILE_LIMIT {
        tokio::fs::read(&path)
            .await
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
    } else {
        None
    };
    MessagePart::File { path, contents }
}

/// The folder's files and folders that `keep` keeps, as git would show them: gitignored ones
/// and `.git` left out.
pub(super) fn list_files(root: PathBuf, keep: impl Fn(&FileEntry) -> bool) -> Result<FileListing> {
    let mut entries = Vec::new();
    let walker = ignore::WalkBuilder::new(&root)
        .hidden(false)
        .filter_entry(|entry| entry.file_name() != ".git")
        .build();
    for entry in walker {
        let Ok(entry) = entry else {
            continue;
        };
        let Some(path) = relative_path(&root, entry.path()) else {
            continue;
        };
        let entry = FileEntry {
            path,
            is_dir: entry.file_type().is_some_and(|kind| kind.is_dir()),
        };
        if !keep(&entry) {
            continue;
        }
        entries.push(entry);
        if entries.len() >= FileListing::LIMIT {
            break;
        }
    }
    Ok(FileListing { root, entries })
}

fn relative_path(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    if relative.as_os_str().is_empty() {
        return None;
    }
    let names: Vec<String> = relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(names.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_listed_without_ignored_ones() {
        let root = tempfile::tempdir().expect("temp dir");
        std::fs::create_dir_all(root.path().join("src/cart")).expect("folders");
        std::fs::create_dir_all(root.path().join(".git")).expect("folders");
        std::fs::write(root.path().join("src/cart/total.ts"), "").expect("a file");
        std::fs::write(root.path().join("debug.log"), "").expect("a file");
        std::fs::write(root.path().join(".gitignore"), "*.log\n").expect("a file");
        let listing = list_files(root.path().to_path_buf(), |_| true).expect("a listing");
        let mut paths: Vec<(&str, bool)> = listing
            .entries
            .iter()
            .map(|entry| (entry.path.as_str(), entry.is_dir))
            .collect();
        paths.sort();
        assert_eq!(
            paths,
            vec![
                (".gitignore", false),
                ("src", true),
                ("src/cart", true),
                ("src/cart/total.ts", false),
            ]
        );
    }

    #[test]
    fn git_statuses_name_each_changed_file() {
        let output = " M src/cart.ts\0A  src/new.ts\0?? notes.md\0R  src/to.ts\0src/from.ts\0 D old.ts\0UU both.ts\0";
        let statuses: Vec<(String, GitFileStatus)> = parse_statuses(output)
            .into_iter()
            .map(|status| (status.path, status.status))
            .collect();
        assert_eq!(
            statuses,
            [
                ("src/cart.ts".to_string(), GitFileStatus::Modified),
                ("src/new.ts".to_string(), GitFileStatus::Added),
                ("notes.md".to_string(), GitFileStatus::Untracked),
                ("src/to.ts".to_string(), GitFileStatus::Modified),
                ("old.ts".to_string(), GitFileStatus::Deleted),
                ("both.ts".to_string(), GitFileStatus::Conflicted),
            ]
        );
    }
}
