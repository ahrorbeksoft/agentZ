//! The machine's artifacts (design/artifacts, design/artifacts-2): each in `artifacts/<id>/`
//! in the data folder, with a `meta.json` ([`Artifact`]), one `pages/<version>.md|json` per
//! publish (a document's Markdown, or the [`Design`]), the version's files in
//! `files/<version>/` (a document's downloads, a design's pictures and pages), small copies of
//! a design's pictures in `thumbnails/<version>/`, and a design's picks in
//! `picks/<version>.json`. Deleting the thread that published one keeps it; deleting
//! the artifact removes the folder.

use std::collections::HashSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use agentz_protocol::agents::AgentId;
use agentz_protocol::artifacts::{
    Artifact, ArtifactFile, ArtifactId, ArtifactKind, ArtifactVersion, Design, DesignDefaults,
    DesignPicks, DesignSettings, MAX_ARTIFACT_SIZE, TopicPicks,
};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use futures::channel::oneshot;
use projects::{ProjectId, ThreadId};
use util::ResultExt as _;

mod design_text;
mod designs;
pub(crate) mod moves;
mod pages_config;
mod search;
#[cfg(test)]
mod tests;
mod thumbnail;
mod writes;

pub(crate) use design_text::{design_state, design_text, submit_summary};
use designs::{carry_over, check_design, clean_picks};
pub(crate) use pages_config::{PagesConfig, load_theme};
use search::{preview_of_design, preview_of_document};
use thumbnail::Thumbnail;
use writes::ArtifactWrites;

const MAX_TITLE_CHARS: usize = 256;
const MAX_FILE_NAME_CHARS: usize = 256;

/// What a publish brings.
pub(crate) struct Publish {
    /// The artifact to add a version to; `None` starts one.
    pub id: Option<ArtifactId>,
    pub title: String,
    pub content: Content,
    pub thread_id: ThreadId,
    pub project_id: ProjectId,
    pub agent_id: Option<AgentId>,
}

pub(crate) enum Content {
    /// The Markdown, and files to offer as downloads: `(name, bytes)`.
    Document {
        source: String,
        files: Vec<(String, Vec<u8>)>,
    },
    /// The design, naming its pictures and pages, which come along: `(name, bytes)`.
    Design {
        design: Design,
        files: Vec<(String, Vec<u8>)>,
    },
}

/// A version that's listed while its files are being written.
pub(crate) struct Publishing {
    pub id: ArtifactId,
    pub version: u32,
    before: Option<Artifact>,
    written: oneshot::Receiver<Result<()>>,
}

/// A publish whose writes [`ArtifactStore::published`] is to hear of.
pub(crate) struct Unwritten {
    id: ArtifactId,
    version: u32,
    /// The artifact before it; `None` when it's the first version.
    before: Option<Artifact>,
}

impl Publishing {
    /// The publish, and how its writes went once they're done.
    pub fn split(self) -> (Unwritten, impl Future<Output = Result<()>> + Send) {
        let Self {
            id,
            version,
            before,
            written,
        } = self;
        let written = async move { written.await.context("the artifacts writer stopped")? };
        let unwritten = Unwritten {
            id,
            version,
            before,
        };
        (unwritten, written)
    }
}

impl Content {
    fn kind(&self) -> ArtifactKind {
        match self {
            Content::Document { .. } => ArtifactKind::Document,
            Content::Design { .. } => ArtifactKind::Design,
        }
    }
}

pub(crate) struct ArtifactStore {
    folder: PathBuf,
    artifacts: Vec<Artifact>,
    /// The design defaults the app last sent (`design-defaults.json`), kept for agents that
    /// start while it isn't connected.
    design_settings: DesignSettings,
    /// Bumped on every change, so the server's session subscribers are sent the new list.
    revision: u64,
    writes: ArtifactWrites,
}

impl ArtifactStore {
    pub fn load(data_dir: &Path) -> Self {
        Self::load_with_writes(data_dir, ArtifactWrites::start())
    }

    fn load_with_writes(data_dir: &Path, writes: ArtifactWrites) -> Self {
        let folder = data_dir.join("artifacts");
        let artifacts = read_all(&folder);
        let design_settings = std::fs::read(folder.join("design-defaults.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let mut store = Self {
            folder,
            artifacts,
            design_settings,
            revision: 0,
            writes,
        };
        store.sort();
        store
    }

    /// Unit tests write synchronously, so a failed write is the error the call that made it
    /// returns and direct file assertions don't race the writer.
    #[cfg(test)]
    pub(crate) fn load_for_test(data_dir: &Path) -> Self {
        Self::load_with_writes(data_dir, ArtifactWrites::synchronous())
    }

    /// The theme pages opened while no app is connected use (`artifacts/theme.json`).
    pub fn save_theme(&self, theme: &agentz_protocol::artifacts::PageTheme) -> Result<()> {
        let bytes = serde_json::to_vec(theme).context("encoding the pages theme")?;
        self.writes
            .write(self.folder.clone(), "theme.json".into(), bytes)
    }

    /// Nothing published from now on is written until the closure is called
    /// ([`ArtifactWrites::held`]).
    #[cfg(test)]
    pub(crate) fn hold_writes(&mut self) -> impl FnOnce() + Send + use<> {
        let (writes, write_what_is_queued) = ArtifactWrites::held();
        self.writes = writes;
        write_what_is_queued
    }

    /// Done once what was published by now is on the disk, where agents read its files.
    pub fn landed(&self) -> impl Future<Output = ()> + Send + use<> {
        self.writes.landed()
    }

    /// Waits until every queued artifact write has landed, for a server taking over.
    pub fn flush_writes(&self) {
        self.writes.flush();
    }

    /// Stops writing, once what's queued is on the disk, for another server to own the files.
    #[cfg(unix)]
    pub fn stop_writing(&mut self) {
        self.writes.stop_writing();
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Newest publish first.
    fn sort(&mut self) {
        self.artifacts
            .sort_by_key(|artifact| std::cmp::Reverse(artifact.published_at()));
    }

    pub fn artifacts(&self) -> &[Artifact] {
        &self.artifacts
    }

    pub fn get(&self, id: &ArtifactId) -> Option<&Artifact> {
        self.artifacts.iter().find(|artifact| &artifact.id == id)
    }

    fn position(&self, id: &ArtifactId) -> Result<usize> {
        self.artifacts
            .iter()
            .position(|artifact| &artifact.id == id)
            .ok_or_else(|| anyhow!("no such artifact"))
    }

    /// Adds a version, or starts the artifact, and writes it. It shows and reads at once, and
    /// is there to stay once [`Self::published`] heard that it's written.
    pub fn publish(&mut self, publish: Publish) -> Result<Publishing> {
        let title = publish.title.trim();
        ensure!(!title.is_empty(), "a title is required");
        ensure!(
            title.chars().count() <= MAX_TITLE_CHARS,
            "the title is over {MAX_TITLE_CHARS} characters"
        );
        let kind = publish.content.kind();
        let now = millis(SystemTime::now());
        let position = match &publish.id {
            Some(id) => {
                let position = self
                    .artifacts
                    .iter()
                    .position(|artifact| &artifact.id == id)
                    .ok_or_else(|| anyhow!("there's no artifact {} to update", id.0))?;
                ensure!(
                    self.artifacts[position].kind == kind,
                    "{} is a {}; publish it again with the {} tool",
                    id.0,
                    self.artifacts[position].kind.name(),
                    self.artifacts[position].kind.name()
                );
                Some(position)
            }
            None => None,
        };
        let (source, files, design) = match publish.content {
            Content::Document { source, files } => {
                ensure!(
                    source.len() as u64 <= MAX_ARTIFACT_SIZE,
                    "the document is over 16 MiB"
                );
                (source, files, None)
            }
            Content::Design { mut design, files } => {
                check_design(&design, &files)?;
                let before = position.and_then(|position| {
                    let artifact = &self.artifacts[position];
                    let version = artifact.latest();
                    let design = self.read_design(&artifact.id, version).log_err()?;
                    let picks = self.read_picks(&artifact.id, version);
                    Some((artifact.id.clone(), version, design, picks))
                });
                let picks = match before {
                    Some((id, version, old, picks)) => {
                        // Read only when it's as long: a round's pictures are megabytes each.
                        let is_same_file = |name: &str, bytes: &[u8]| {
                            self.get(&id)
                                .and_then(|artifact| artifact.version(version))
                                .and_then(|version| {
                                    version.files.iter().find(|file| file.name == name)
                                })
                                .is_some_and(|file| file.bytes == bytes.len() as u64)
                                && self
                                    .read_file(&id, version, name)
                                    .is_ok_and(|old| old == bytes)
                        };
                        carry_over(&old, &picks, version, &mut design, &files, is_same_file)
                    }
                    None => DesignPicks::default(),
                };
                let source =
                    serde_json::to_string_pretty(&design).context("encoding the design")?;
                (source, files, Some((design, picks)))
            }
        };
        let mut entries = Vec::with_capacity(files.len());
        let mut names = HashSet::new();
        for (name, bytes) in &files {
            let name = file_name(name)?;
            // Without case, as macOS and Windows would keep only the last of the two.
            ensure!(
                names.insert(name.to_lowercase()),
                "two files are named {name}"
            );
            ensure!(
                bytes.len() as u64 <= MAX_ARTIFACT_SIZE,
                "{name} is over 16 MiB"
            );
            entries.push(ArtifactFile {
                name: name.to_string(),
                bytes: bytes.len() as u64,
            });
        }
        let before = position.map(|position| self.artifacts[position].clone());
        let position = match position {
            Some(position) => position,
            None => {
                let id = self.new_id();
                self.artifacts.push(Artifact {
                    id,
                    title: String::new(),
                    kind,
                    versions: Vec::new(),
                    thread_id: None,
                    project_id: None,
                    agent_id: None,
                    preview: String::new(),
                    design: None,
                    frame_key: key(),
                });
                self.artifacts.len() - 1
            }
        };
        let folder = self.folder.join(&self.artifacts[position].id.0);
        let version = self.artifacts[position].latest() + 1;
        let source_len = source.len() as u64;
        let preview = match &design {
            Some((design, _)) => preview_of_design(design),
            None => preview_of_document(&source, title),
        };
        // The metadata goes last, so a version is never listed without its files.
        let mut written = vec![(
            folder.join("pages"),
            page_name(version, kind),
            source.into_bytes(),
        )];
        for (entry, (_, bytes)) in entries.iter().zip(files) {
            let folder = folder.join("files").join(version.to_string());
            written.push((folder, entry.name.clone(), bytes));
        }
        let artifact = &mut self.artifacts[position];
        artifact.title = title.to_string();
        artifact.thread_id = Some(publish.thread_id);
        artifact.project_id = Some(publish.project_id);
        artifact.agent_id = publish.agent_id;
        artifact.versions.push(ArtifactVersion {
            published_at: now,
            bytes: source_len,
            files: entries,
        });
        artifact.preview = preview;
        if let Some((design, picks)) = &design {
            artifact.design = Some(design_state(design, picks));
        }
        let id = artifact.id.clone();
        let meta = serde_json::to_vec_pretty(artifact).context("encoding an artifact")?;
        if let Some((_, picks)) = &design {
            let picks = serde_json::to_vec_pretty(picks).context("encoding picks")?;
            written.push((folder.join("picks"), format!("{version}.json"), picks));
        }
        written.push((folder, "meta.json".into(), meta));
        let written = self.writes.publish(written);
        self.sort();
        self.revision += 1;
        Ok(Publishing {
            id,
            version,
            before,
            written,
        })
    }

    /// Takes in how writing a publish went: one that couldn't be written, as on a full disk,
    /// is taken back, or it would be listed for good with nothing to open.
    pub fn published(&mut self, unwritten: Unwritten, written: Result<()>) -> Result<()> {
        let Unwritten {
            id,
            version,
            before,
        } = unwritten;
        if written.is_ok() {
            return written;
        }
        // One published after it has its number, and is left.
        if let Some(position) = self
            .position(&id)
            .ok()
            .filter(|position| self.artifacts[*position].latest() == version)
        {
            // What there is of it goes: it holds room on a disk that may have none, and the
            // next version, which takes its number, would show its pictures' small copies.
            let folders = match before {
                Some(before) => {
                    self.artifacts[position] = before;
                    let copies = self.thumbnails_folder(&id).join(version.to_string());
                    vec![self.files_folder(&id, version), copies]
                }
                None => {
                    self.artifacts.remove(position);
                    vec![self.folder.join(&id.0)]
                }
            };
            for folder in folders {
                self.writes.remove_dir_all(folder).log_err();
            }
            self.sort();
            self.revision += 1;
        }
        written
    }

    /// Publishes and hears how it went, as tests' writes are done at once.
    #[cfg(test)]
    pub fn publish_now(&mut self, publish: Publish) -> Result<(ArtifactId, u32)> {
        let publishing = self.publish(publish)?;
        let (unwritten, written) = publishing.split();
        let (id, version) = (unwritten.id.clone(), unwritten.version);
        self.published(unwritten, futures::executor::block_on(written))?;
        Ok((id, version))
    }

    /// A version's source: a document's Markdown, or a design's JSON.
    pub fn read_source(&self, id: &ArtifactId, version: u32) -> Result<String> {
        let artifact = self.get(id).ok_or_else(|| anyhow!("no such artifact"))?;
        artifact
            .version(version)
            .ok_or_else(|| anyhow!("the artifact has no version {version}"))?;
        let path = self
            .folder
            .join(&id.0)
            .join("pages")
            .join(page_name(version, artifact.kind));
        let source = self
            .writes
            .read(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        String::from_utf8(source).with_context(|| format!("reading {}", path.display()))
    }

    pub fn read_design(&self, id: &ArtifactId, version: u32) -> Result<Design> {
        let artifact = self.get(id).ok_or_else(|| anyhow!("no such artifact"))?;
        ensure!(
            artifact.kind == ArtifactKind::Design,
            "{} isn't a design",
            artifact.title
        );
        let source = self.read_source(id, version)?;
        serde_json::from_str(&source).context("parsing the design")
    }

    /// A design version's picks; none yet is empty.
    pub fn read_picks(&self, id: &ArtifactId, version: u32) -> DesignPicks {
        let path = self
            .folder
            .join(&id.0)
            .join("picks")
            .join(format!("{version}.json"));
        self.writes
            .read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).log_err())
            .unwrap_or_default()
    }

    fn save_picks(&self, id: &ArtifactId, version: u32, picks: &DesignPicks) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(picks).context("encoding picks")?;
        self.writes.write(
            self.folder.join(&id.0).join("picks"),
            format!("{version}.json"),
            bytes,
        )
    }

    /// Saves a topic's picks on the latest version. Changing them takes back a Submit.
    pub fn set_picks(
        &mut self,
        id: &ArtifactId,
        version: u32,
        topic: usize,
        picks: TopicPicks,
    ) -> Result<()> {
        let position = self.position(id)?;
        ensure!(
            version == self.artifacts[position].latest(),
            "only the latest version takes picks"
        );
        let design = self.read_design(id, version)?;
        let design_topic = design
            .topics
            .get(topic)
            .ok_or_else(|| anyhow!("the design has no topic {}", topic + 1))?;
        let picks = clean_picks(design_topic, picks)?;
        let mut all = self.read_picks(id, version);
        if all.topics.len() < design.topics.len() {
            all.topics
                .resize_with(design.topics.len(), TopicPicks::default);
        }
        if all.topics[topic] == picks {
            return Ok(());
        }
        // A comment is a change too, but only a pick takes back the Submit (topic 16 A).
        let before = &all.topics[topic];
        if before.pick != picks.pick
            || before.also != picks.also
            || before.wanted != picks.wanted
            || before.none != picks.none
        {
            all.submitted_at = None;
            all.sent = false;
        }
        all.topics[topic] = picks;
        self.save_picks(id, version, &all)?;
        // The list says what's picked and nothing of a comment, which is saved at each pause
        // in typing: every client is sent the whole list again only when it changed.
        let state = Some(design_state(&design, &all));
        if self.artifacts[position].design != state {
            self.artifacts[position].design = state;
            self.save_at(position)?;
            self.revision += 1;
        }
        Ok(())
    }

    /// Marks the latest version decided (topic 16 A), `sent` when it went to the thread too.
    pub fn submit(&mut self, id: &ArtifactId, version: u32, sent: bool) -> Result<DesignPicks> {
        let position = self.position(id)?;
        ensure!(
            version == self.artifacts[position].latest(),
            "only the latest version can be submitted"
        );
        let design = self.read_design(id, version)?;
        let mut picks = self.read_picks(id, version);
        picks.submitted_at = Some(millis(SystemTime::now()));
        picks.sent = sent;
        self.save_picks(id, version, &picks)?;
        self.artifacts[position].design = Some(design_state(&design, &picks));
        self.save_at(position)?;
        self.revision += 1;
        Ok(picks)
    }

    /// A file of a version: a download, or a design's picture or page.
    pub fn read_file(&self, id: &ArtifactId, version: u32, name: &str) -> Result<Vec<u8>> {
        let path = self.file_path(id, version, name)?;
        self.writes
            .read(&path)
            .with_context(|| format!("reading {}", path.display()))
    }

    /// A small copy of a version's picture, made once ([`Thumbnail::read`]).
    pub fn thumbnail(&self, id: &ArtifactId, version: u32, name: &str) -> Result<Thumbnail> {
        let picture = self.file_path(id, version, name)?;
        Ok(Thumbnail {
            unwritten: self.writes.queued(&picture),
            picture,
            folder: self.thumbnails_folder(id),
            version,
        })
    }

    fn thumbnails_folder(&self, id: &ArtifactId) -> PathBuf {
        self.folder.join(&id.0).join("thumbnails")
    }

    /// Where a file of a version is kept.
    pub fn file_path(&self, id: &ArtifactId, version: u32, name: &str) -> Result<PathBuf> {
        let name = file_name(name)?;
        let artifact = self.get(id).ok_or_else(|| anyhow!("no such artifact"))?;
        let known = artifact
            .version(version)
            .ok_or_else(|| anyhow!("the artifact has no version {version}"))?
            .files
            .iter()
            .any(|file| file.name == name);
        ensure!(known, "the version has no file {name}");
        Ok(self.files_folder(id, version).join(name))
    }

    /// Where a version's files are kept, each by its name ([`ArtifactVersion::files`]).
    pub fn files_folder(&self, id: &ArtifactId, version: u32) -> PathBuf {
        self.folder
            .join(&id.0)
            .join("files")
            .join(version.to_string())
    }

    /// Deletes the artifact and its folder.
    pub fn delete(&mut self, id: &ArtifactId) -> Result<()> {
        let Some(position) = self
            .artifacts
            .iter()
            .position(|artifact| &artifact.id == id)
        else {
            bail!("no such artifact");
        };
        self.artifacts.remove(position);
        let folder = self.folder.join(&id.0);
        self.writes.remove_dir_all(folder)?;
        self.revision += 1;
        Ok(())
    }

    /// The design defaults for this machine and its projects (`artifacts/design-defaults.json`).
    pub fn design_settings(&self) -> &DesignSettings {
        &self.design_settings
    }

    /// The design defaults for a project's agents: its own, or Settings › Artifacts'.
    pub fn design_defaults(&self, project_id: Option<ProjectId>) -> DesignDefaults {
        self.design_settings.for_project(project_id)
    }

    pub fn set_design_settings(&mut self, settings: DesignSettings) -> Result<bool> {
        if settings == self.design_settings {
            return Ok(false);
        }
        let bytes = serde_json::to_vec_pretty(&settings).context("encoding design defaults")?;
        self.writes
            .write(self.folder.clone(), "design-defaults.json".into(), bytes)?;
        self.design_settings = settings;
        Ok(true)
    }

    fn save_at(&self, position: usize) -> Result<()> {
        let artifact = &self.artifacts[position];
        let bytes = serde_json::to_vec_pretty(artifact).context("encoding an artifact")?;
        self.writes
            .write(self.folder.join(&artifact.id.0), "meta.json".into(), bytes)
    }

    fn new_id(&self) -> ArtifactId {
        loop {
            let id: String = uuid::Uuid::new_v4()
                .simple()
                .to_string()
                .chars()
                .take(8)
                .collect();
            if !self.artifacts.iter().any(|artifact| artifact.id.0 == id) {
                return ArtifactId(id);
            }
        }
    }
}

/// Every artifact in the folder.
fn read_all(folder: &Path) -> Vec<Artifact> {
    let mut artifacts = Vec::new();
    if let Ok(entries) = std::fs::read_dir(folder) {
        for entry in entries.flatten() {
            let meta = entry.path().join("meta.json");
            let Ok(bytes) = std::fs::read(&meta) else {
                continue;
            };
            match serde_json::from_slice::<Artifact>(&bytes) {
                Ok(artifact) => artifacts.push(artifact),
                // A half-written meta, or a plain HTML page from before designs, doesn't
                // keep the rest from loading.
                Err(error) => {
                    log::warn!("skipping {}: {error:#}", meta.display());
                }
            }
        }
    }
    artifacts
}

fn page_name(version: u32, kind: ArtifactKind) -> String {
    format!("{version}.{}", kind.extension())
}

/// A file's name: no path, no tricks.
pub(crate) fn file_name(name: &str) -> Result<&str> {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    ensure!(
        !name.is_empty() && name != "." && name != "..",
        "a file needs a name"
    );
    ensure!(
        name.chars().count() <= MAX_FILE_NAME_CHARS,
        "a file name is over {MAX_FILE_NAME_CHARS} characters"
    );
    // The name goes into the HTTP header it's served with, where a line break would end it.
    ensure!(
        !name.chars().any(char::is_control),
        "a file name can't have control characters"
    );
    Ok(name)
}

fn write(folder: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    let path = folder.join(name);
    let staged = folder.join(format!(".{name}.tmp"));
    projects::write_durably(&path, &staged, |file| file.write_all(bytes))
}

fn key() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

pub(crate) fn millis(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| since.as_millis() as u64)
        .unwrap_or_default()
}
