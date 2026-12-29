//! What the pages server asks of the server actor ([`pages::PageAsk`]): this machine's
//! artifacts straight from its store, another machine's relayed through the app
//! ([`Event::RelayArtifact`]), a design's picks as the user makes them, and Submit, which can
//! tell the thread that published the design with a short message of the user's.

use agentz_protocol::artifacts::{
    Artifact, ArtifactId, ArtifactListing, ArtifactReply, ArtifactRequest, DesignSettings,
    ListingIcon,
};
use agentz_protocol::attachments::MAX_ATTACHMENT_SIZE;
use agentz_protocol::thread_move::MovedMachine;
use agentz_protocol::{
    ConnectionId, Event, PeerMachine, Peers, PromptPart, Request, ServerMessage,
};
use anyhow::Context as _;
use base64::Engine as _;
use futures::channel::oneshot;
use projects::{
    MONOGRAM_COLORS, Project, ProjectIcon, ProjectId, ThreadId, monogram, monogram_text,
};
use util::ResultExt as _;

use crate::artifacts::{design_text, submit_summary};
use crate::pages::{self, PageAsk, PageEvent};

use super::{ClientId, Server};

fn file_reply(bytes: Vec<u8>) -> ArtifactReply {
    ArtifactReply::File(base64::engine::general_purpose::STANDARD.encode(bytes))
}

impl Server {
    /// The artifacts snapshot session subscribers get.
    pub(super) fn artifacts_snapshot(&self) -> agentz_protocol::artifacts::Artifacts {
        agentz_protocol::artifacts::Artifacts {
            artifacts: self.listed_artifacts().cloned().collect(),
            pages: self.pages.as_ref().map(pages::Pages::pages),
        }
    }

    /// What the pages server asked, answered now or relayed to the machine it names.
    pub(super) fn answer_page_ask(&mut self, ask: PageAsk) {
        match ask.machine {
            None => self.answer_artifact_request(ask.request, |_, reply| {
                ask.answer.send(reply).ok();
            }),
            Some(machine) => self.relay_artifact(machine, ask.request, ask.answer),
        }
    }

    /// This machine's answer to a pages request: the app's `Request::Artifact` lands here too.
    /// A picture's small copy is made off the server's task first.
    pub(super) fn answer_artifact_request(
        &mut self,
        request: ArtifactRequest,
        answer: impl FnOnce(&mut Server, Result<ArtifactReply, String>) + Send + 'static,
    ) {
        if let ArtifactRequest::File {
            id,
            version,
            name,
            thumbnail: true,
        } = &request
            && self.artifacts.get(id).is_some()
        {
            let thumbnail = self.artifacts.thumbnail(id, *version, name);
            return self.spawn_then(
                async move {
                    let made = tokio::task::spawn_blocking(move || thumbnail?.read()).await;
                    made.context("making a small copy")?
                },
                |server, made: anyhow::Result<Vec<u8>>| {
                    answer(server, made.map(file_reply).map_err(|e| format!("{e:#}")))
                },
            );
        }
        let reply = self.artifact_request(request);
        answer(self, reply);
    }

    fn artifact_request(&mut self, request: ArtifactRequest) -> Result<ArtifactReply, String> {
        let error = |error: anyhow::Error| format!("{error:#}");
        if request
            .artifact()
            .is_some_and(|id| self.artifacts.get(id).is_none())
        {
            return Ok(ArtifactReply::Gone);
        }
        match request {
            ArtifactRequest::List => Ok(ArtifactReply::List(
                self.listed_artifacts()
                    .map(|artifact| self.listing(artifact))
                    .collect(),
            )),
            ArtifactRequest::Listing(id) => {
                let artifact = self.artifact(&id)?;
                Ok(ArtifactReply::Listing(self.listing(artifact)))
            }
            ArtifactRequest::Read { id, version } => {
                let artifact = self.artifact(&id)?;
                let version = version.unwrap_or_else(|| artifact.latest());
                let listing = self.listing(artifact);
                let source = self.artifacts.read_source(&id, version).map_err(error)?;
                Ok(ArtifactReply::Page {
                    listing,
                    version,
                    source,
                })
            }
            ArtifactRequest::File {
                id, version, name, ..
            } => self
                .artifacts
                .read_file(&id, version, &name)
                .map(file_reply)
                .map_err(error),
            ArtifactRequest::Design { id, version } => {
                let artifact = self.artifact(&id)?;
                let version = version.unwrap_or_else(|| artifact.latest());
                let listing = self.listing(artifact);
                let design = self.artifacts.read_design(&id, version).map_err(error)?;
                let picks = self.artifacts.read_picks(&id, version);
                Ok(ArtifactReply::Design {
                    listing,
                    version,
                    design,
                    picks,
                })
            }
            ArtifactRequest::SetPicks {
                id,
                version,
                topic,
                picks,
            } => {
                self.ensure_artifact_stays(&id)?;
                self.artifacts
                    .set_picks(&id, version, topic as usize, picks)
                    .map_err(error)?;
                self.artifact_changed(id);
                Ok(ArtifactReply::Saved)
            }
            ArtifactRequest::Submit {
                id,
                version,
                send,
                note,
            } => {
                self.submit_design(&id, version, send, &note)?;
                Ok(ArtifactReply::Saved)
            }
            ArtifactRequest::Text { id, version } => {
                let artifact = self.artifact(&id)?;
                let version = version.unwrap_or_else(|| artifact.latest());
                let listing = self.listing(artifact);
                let text = match artifact.kind {
                    agentz_protocol::artifacts::ArtifactKind::Document => {
                        self.artifacts.read_source(&id, version).map_err(error)?
                    }
                    agentz_protocol::artifacts::ArtifactKind::Design => {
                        let design = self.artifacts.read_design(&id, version).map_err(error)?;
                        let picks = self.artifacts.read_picks(&id, version);
                        design_text(&artifact.title, version, &listing.place, &design, &picks)
                    }
                };
                Ok(ArtifactReply::Text {
                    listing,
                    version,
                    text,
                })
            }
            ArtifactRequest::Search(query) => {
                let mut found = self.artifacts.search(&query);
                found.retain(|(id, _)| self.listed_artifacts().any(|artifact| artifact.id == *id));
                Ok(ArtifactReply::Found(found))
            }
            ArtifactRequest::ProjectIcon(project_id) => {
                let path = self
                    .projects
                    .favicon(project_id)
                    .ok_or_else(|| "the project has no icon".to_string())?;
                let size = std::fs::metadata(path)
                    .map_err(|error| format!("reading {}: {error}", path.display()))?
                    .len();
                if size > MAX_ATTACHMENT_SIZE as u64 {
                    return Err(format!("{} is too large to send", path.display()));
                }
                let bytes = std::fs::read(path)
                    .map_err(|error| format!("reading {}: {error}", path.display()))?;
                Ok(ArtifactReply::ProjectIcon {
                    name: path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    data: base64::engine::general_purpose::STANDARD.encode(bytes),
                })
            }
        }
    }

    fn artifact(&self, id: &ArtifactId) -> Result<&Artifact, String> {
        self.artifacts
            .get(id)
            .ok_or_else(|| "no such artifact".to_string())
    }

    /// The artifacts of the lists: one that went to another machine with its thread is in that
    /// machine's.
    pub(super) fn listed_artifacts(&self) -> impl Iterator<Item = &Artifact> {
        self.artifacts
            .artifacts()
            .iter()
            .filter(|artifact| self.artifact_machine(artifact).is_none())
    }

    /// The machine the artifact went to with its thread.
    fn artifact_machine(&self, artifact: &Artifact) -> Option<&MovedMachine> {
        let thread = self.projects.thread(artifact.thread_id?)?;
        Some(thread.moved_to()?.0)
    }

    /// Refuses to change an artifact that goes to another machine with its thread, or went:
    /// the change wouldn't be in the one there.
    pub(super) fn ensure_artifact_stays(&self, id: &ArtifactId) -> Result<(), String> {
        let shut = self
            .artifacts
            .get(id)
            .and_then(|artifact| artifact.thread_id)
            .and_then(|thread_id| self.shut_by_move(thread_id));
        match shut {
            Some(reason) => Err(reason),
            None => Ok(()),
        }
    }

    /// An artifact as its pages show it: where it came from and its agent's icon.
    pub(super) fn listing(&self, artifact: &Artifact) -> ArtifactListing {
        let thread = artifact
            .thread_id
            .and_then(|thread_id| self.projects.thread(thread_id));
        let project = artifact
            .project_id
            .filter(|project_id| *project_id != ProjectId::CHATS)
            .and_then(|project_id| self.projects.project(project_id));
        let project_icon = project.map(|project| self.listing_icon(project));
        let project = project.map(|project| project.name().to_string());
        let place = match thread {
            Some(thread) if thread.is_chat() => format!("Chat · {}", thread.title),
            Some(thread) => match &project {
                Some(project) => format!("{project} › {}", thread.title),
                None => thread.title.clone(),
            },
            None => "from a deleted thread".to_string(),
        };
        let agent_icon = artifact
            .agent_id
            .as_ref()
            .and_then(|agent_id| self.registry.agent(agent_id))
            .and_then(|agent| agent.icon())
            .map(|icon| icon.svg.to_string());
        let moved_to = self
            .artifact_machine(artifact)
            .map(|machine| machine.label.clone())
            .filter(|label| {
                let (_, machines) = self.relays.machines();
                machines.iter().any(|machine| machine.name == *label)
            });
        ArtifactListing {
            moved_to,
            artifact: artifact.clone(),
            place,
            project,
            chat: artifact.is_from_chat(),
            has_thread: thread.is_some(),
            thread_title: thread.map(|thread| thread.title.clone()),
            archived: thread.is_some_and(|thread| thread.archived_at.is_some()),
            agent_name: artifact
                .agent_id
                .as_ref()
                .map(|agent_id| self.agent_name(agent_id).to_string()),
            agent_icon,
            project_icon,
        }
    }

    /// The project's icon as the app's sidebar shows it (`project_info::render_project_icon`):
    /// the icon, emoji or monogram picked for it, else its icon file, else its monogram.
    fn listing_icon(&self, project: &Project) -> ListingIcon {
        let name = project.name();
        let (_, light, dark) = projects::monogram_color(&name);
        let mut icon = ListingIcon {
            emoji: None,
            file: false,
            text: monogram(&name),
            light: format!("#{light:06x}"),
            dark: format!("#{dark:06x}"),
        };
        let mut set_color = |color: &str| {
            if let Some((_, light, dark)) = MONOGRAM_COLORS.iter().find(|(name, ..)| *name == color)
            {
                icon.light = format!("#{light:06x}");
                icon.dark = format!("#{dark:06x}");
            }
        };
        match &project.icon {
            Some(ProjectIcon::Icon { color, .. }) => set_color(color),
            Some(ProjectIcon::Monogram { text, color }) => {
                set_color(color);
                icon.text = monogram_text(text);
            }
            Some(ProjectIcon::Emoji { emoji }) => icon.emoji = Some(emoji.clone()),
            Some(ProjectIcon::Image { .. }) | None => {
                icon.file = self.projects.favicon(project.id).is_some();
            }
        }
        icon
    }

    /// Submit (topic 16 A): marks the design's version decided, and with `send`, puts a short
    /// message of the user's in its thread (topic 17 B): what they picked and their note,
    /// behind a chip whose reference has the agent read the rest with `agentz_artifact_read`.
    /// Queued while the agent works, as the composer's messages are.
    fn submit_design(
        &mut self,
        id: &ArtifactId,
        version: u32,
        send: bool,
        note: &str,
    ) -> Result<(), String> {
        self.ensure_artifact_stays(id)?;
        let artifact = self.artifact(id)?;
        let thread_id = artifact
            .thread_id
            .filter(|thread_id| self.projects.thread(*thread_id).is_some());
        if send && thread_id.is_none() {
            return Err("the thread that published it was deleted".to_string());
        }
        let title = artifact.title.clone();
        let place = self.listing(artifact).place;
        let design = self
            .artifacts
            .read_design(id, version)
            .map_err(|error| format!("{error:#}"))?;
        let Some(thread_id) = thread_id.filter(|_| send) else {
            self.artifacts
                .submit(id, version, false)
                .map_err(|error| format!("{error:#}"))?;
            self.artifact_changed(id.clone());
            return Ok(());
        };
        if version != artifact.latest() {
            return Err("only the latest version can be submitted".to_string());
        }
        let picks = self.artifacts.read_picks(id, version);
        let comments = picks.comments();
        let size = match design.topics.len() {
            1 => format!(
                "1 topic, {} variant{}",
                design.topics[0].variants.len(),
                if design.topics[0].variants.len() == 1 {
                    ""
                } else {
                    "s"
                }
            ),
            topics => format!("{topics} topics"),
        };
        let reference = format!(
            "{title}: a design ({size}, v{version}), from {place}, submitted just now with \
             {comments} comment{}. Read the picks and comments with agentz_artifact_read \
             {{\"artifactId\": \"{}\", \"version\": {version}}}.",
            if comments == 1 { "" } else { "s" },
            id.0
        );
        let mut message = submit_summary(&design, &picks);
        if !note.trim().is_empty() {
            message.push(' ');
            message.push_str(note.trim());
        }
        let prompt = vec![
            PromptPart::Conversation {
                uri: format!("agentz://artifact/{}/{version}", id.0),
                title: format!("{title} · v{version}"),
                text: reference,
            },
            PromptPart::Text(format!(" {message}")),
        ];
        self.queue_request(Request::QueueMessage {
            connection: ConnectionId::Thread(thread_id),
            prompt,
            message_id: None,
        })
        .map_err(|error| format!("{error:#}"))?;
        self.artifacts
            .submit(id, version, true)
            .map_err(|error| format!("{error:#}"))?;
        self.artifact_changed(id.clone());
        Ok(())
    }

    /// Open pages hear of a change, a comment too, which isn't in the list clients are sent.
    pub(super) fn artifact_changed(&self, id: ArtifactId) {
        if let Some(pages) = &self.pages {
            pages.broadcast(PageEvent::Artifact { machine: None, id });
        }
    }

    /// The app's other machines and what it calls this one, by the client that sent them
    /// (`Request::SetPeers`). Pages of those machines' artifacts hear when one comes or goes.
    pub(super) fn set_peers(&mut self, client: ClientId, peers: Peers) {
        let before = self.relays.machines();
        self.relays.set_peers(client, peers);
        if let Some(pages) = &self.pages
            && self.relays.machines() != before
        {
            pages.broadcast(PageEvent::Machines);
        }
    }

    /// Another machine's artifacts changed (`Request::PeerArtifacts`): the pages this server
    /// serves of them hear it, as they do of its own.
    pub(super) fn peer_artifacts_changed(
        &self,
        machine: String,
        changed: Vec<ArtifactId>,
        deleted: Vec<ArtifactId>,
    ) {
        let Some(pages) = &self.pages else {
            return;
        };
        let machine = Some(machine);
        for id in changed {
            pages.broadcast(PageEvent::Artifact {
                machine: machine.clone(),
                id,
            });
        }
        for id in deleted {
            pages.broadcast(PageEvent::Deleted {
                machine: machine.clone(),
                id,
            });
        }
    }

    /// A page's link to its thread was clicked: the clients show it.
    pub(crate) fn show_thread(&self, machine: Option<String>, thread_id: ThreadId) {
        self.broadcast(Event::ShowThread { machine, thread_id });
    }

    /// The other machines the app says it reaches, for the artifacts page.
    pub(crate) fn answer_machines(&self, answer: oneshot::Sender<Vec<PeerMachine>>) {
        let (_, machines) = self.relays.machines();
        answer.send(machines).ok();
    }

    /// The app's answer to an [`Event::RelayArtifact`].
    pub(super) fn artifact_relayed(
        &mut self,
        relay_id: u64,
        result: Result<ArtifactReply, String>,
    ) {
        self.relays.finish_artifact(relay_id, result);
    }

    fn relay_artifact(
        &mut self,
        machine: String,
        request: ArtifactRequest,
        answer: oneshot::Sender<Result<ArtifactReply, String>>,
    ) {
        // The app's name for this very machine answers locally.
        if self.relays.is_this_machine(&machine) {
            return self.answer_artifact_request(request, |_, reply| {
                answer.send(reply).ok();
            });
        }
        if !self.relays.machine_online(&machine) {
            answer
                .send(Err(format!("{machine} isn't online in agentZ.")))
                .ok();
            return;
        }
        let Some(client) = self.relays.latest_client() else {
            answer
                .send(Err("agentZ isn't open to reach other machines.".to_string()))
                .ok();
            return;
        };
        let relay_id = self.relays.start_artifact_relay(client, answer);
        self.send(
            client,
            ServerMessage::Event(Event::RelayArtifact {
                relay_id,
                machine,
                request,
            }),
        );
    }

    /// Deletes an artifact (`Request::DeleteArtifact`).
    pub(super) fn delete_artifact(&mut self, id: ArtifactId) -> anyhow::Result<()> {
        self.artifacts.delete(&id)?;
        if let Some(pages) = &self.pages {
            pages.broadcast(PageEvent::Deleted {
                machine: None,
                id: id.clone(),
            });
        }
        Ok(())
    }

    /// The app's theme, for the pages this server serves (`Request::SetPageTheme`).
    pub(super) fn set_page_theme(&mut self, theme: agentz_protocol::artifacts::PageTheme) {
        // It's written durably, so the same theme again (another app, a reconnect) isn't.
        if self
            .pages
            .as_ref()
            .is_some_and(|pages| pages.theme() == theme)
        {
            return;
        }
        self.artifacts.save_theme(&theme).log_err();
        if let Some(pages) = &self.pages {
            pages.set_theme(theme);
        }
    }

    /// This machine's design defaults (`Request::SetDesignDefaults`), for agents' tool lists.
    pub(super) fn set_design_defaults(&mut self, settings: DesignSettings) -> anyhow::Result<()> {
        if self.artifacts.set_design_settings(settings.clone())? {
            self.broadcast(Event::DesignSettings(settings));
        }
        Ok(())
    }
}

#[cfg(test)]
impl Server {
    /// Publishes an artifact that isn't written until the closure is called (tests).
    pub(crate) fn publish_unwritten(
        &mut self,
        publish: crate::artifacts::Publish,
    ) -> anyhow::Result<(ArtifactId, impl FnOnce() + Send + use<>)> {
        let write_what_is_queued = self.artifacts.hold_writes();
        let id = self.artifacts.publish(publish)?.id;
        Ok((id, write_what_is_queued))
    }
}
