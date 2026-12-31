//! The composer's @-mentions (Zed's, with t3code's menu as picked in `design/composer/`): what @
//! finds as it's typed, artifacts, files and threads in groups, and what each mention sends.

use std::cell::Cell;
use std::path::PathBuf;

use agentz_protocol::artifacts::{Artifact, ArtifactId, ArtifactKind};
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::{FileListing, PromptPart};
use gpui::{AnyElement, App, Rems, ScrollHandle, SharedString, deferred};
use projects::{Mentioned, Project, ThreadId};
use serde::{Deserialize, Serialize};
use ui::{ListItem, ListItemSpacing, prelude::*};
use util::ResultExt as _;

use crate::artifacts_list::artifact_icon;
use crate::controls::picker_note;
use crate::machines::MachineId;
use crate::project_info::render_project_icon;
use crate::quick_loading::{loading_line, shown_once_slow};
use search_folding::{SearchQuery, rank_files};

/// About Zed's completion menu at its tallest, 12 rows; a longer list scrolls.
const MENU_MAX_HEIGHT: Rems = rems(18.);

/// Where a composer menu is scrolled, and the row it last scrolled to: moving the selection
/// scrolls the row into view, while the wheel stays free to scroll elsewhere.
#[derive(Default)]
pub(crate) struct MenuScroll {
    handle: ScrollHandle,
    revealed: Cell<Option<usize>>,
}

impl MenuScroll {
    /// A menu that closed, or whose rows changed, opens again at its top.
    pub fn reset(&self) {
        if self.revealed.take().is_some() {
            self.handle.set_offset(Default::default());
        }
    }

    /// How far it's scrolled.
    #[cfg(test)]
    pub fn offset(&self) -> gpui::Point<gpui::Pixels> {
        self.handle.offset()
    }

    fn reveal(&self, child: usize) {
        if self.revealed.replace(Some(child)) != Some(child) {
            self.handle.scroll_to_item(child);
        }
    }
}

/// The menu @ and / open above the composer: t3code's width, but no wider than the composer
/// in a narrow pane, at most [`MENU_MAX_HEIGHT`] tall, scrolled to its `selected` row (an
/// index of `items`). It's drawn over what's around the composer, which would otherwise cover
/// or clip it, and takes the mouse from what's under it.
pub(crate) fn render_composer_menu_frame(
    name: &'static str,
    items: Vec<AnyElement>,
    selected: Option<usize>,
    scroll: &MenuScroll,
    cx: &App,
) -> AnyElement {
    if let Some(selected) = selected {
        scroll.reveal(selected);
    }
    deferred(
        v_flex()
            .id(name)
            .debug_selector(move || name.into())
            .absolute()
            .bottom_full()
            .left_0()
            .mb_1()
            .w(rems(26.))
            .max_w_full()
            .max_h(MENU_MAX_HEIGHT)
            .overflow_y_scroll()
            .track_scroll(&scroll.handle)
            .p_1()
            .elevation_2(cx)
            .occlude()
            .children(items),
    )
    .into_any_element()
}

/// The longest `@query` searched for, in bytes: longer than files' names are.
const MAX_QUERY: usize = 256;
/// The most of each group the menu lists.
const MAX_FILES: usize = 8;
const MAX_THREADS: usize = 5;
const MAX_PROJECTS: usize = 5;
const MAX_ARTIFACTS: usize = 8;

/// What a chip in the composer stands for.
#[derive(Clone)]
pub(crate) enum Mention {
    /// A file or folder on the thread's machine.
    Path(PathBuf),
    Thread(ThreadId),
    /// An image kept by the thread's server.
    Image(AttachmentId),
    /// A thread on another machine, as the app read its conversation there.
    Conversation {
        uri: String,
        title: String,
        text: String,
    },
    /// A project on another machine, in words: the agent reaches it with agentZ's tools.
    Text(String),
    /// A secret added to the message: its name and the private file its value went to on the
    /// thread's machine (`design/upstream-features`, topic 5 A).
    Secret {
        name: String,
        path: PathBuf,
    },
}

impl Mention {
    pub(crate) fn prompt_part(&self) -> PromptPart {
        match self {
            Mention::Path(path) => PromptPart::Path(path.clone()),
            Mention::Thread(thread_id) => PromptPart::Thread(*thread_id),
            Mention::Image(id) => PromptPart::Image(id.clone()),
            Mention::Conversation { uri, title, text } => PromptPart::Conversation {
                uri: uri.clone(),
                title: title.clone(),
                text: text.clone(),
            },
            Mention::Text(text) => PromptPart::Text(text.clone()),
            Mention::Secret { name, path } => PromptPart::Secret {
                name: name.clone(),
                path: path.clone(),
            },
        }
    }

    /// How a composer draft keeps it ([`projects::Thread::unsent_mentions`]). Another
    /// machine's thread or project, and a secret, stay in the draft as their names.
    pub(crate) fn target(&self) -> Option<Mentioned> {
        Some(match self {
            Mention::Path(path) => Mentioned::Path(path.clone()),
            Mention::Thread(thread_id) => Mentioned::Thread(*thread_id),
            Mention::Image(id) => Mentioned::Image(id.as_str().to_string()),
            Mention::Conversation { .. } | Mention::Text(_) | Mention::Secret { .. } => {
                return None;
            }
        })
    }

    pub(crate) fn from_target(target: &Mentioned) -> Option<Self> {
        Some(match target {
            Mentioned::Path(path) => Mention::Path(path.clone()),
            Mentioned::Thread(thread_id) => Mention::Thread(*thread_id),
            Mentioned::Image(id) => Mention::Image(AttachmentId::parse(id)?),
        })
    }

    /// What copying its chip carries to bring it back where it's pasted
    /// ([`text_input::CopiedChip`]), for a mention copied in `thread_id` on `machine`. A project
    /// on another machine, in words, copies as the words.
    pub(crate) fn copied(&self, machine: MachineId, thread_id: ThreadId) -> Option<String> {
        let part = match self {
            Mention::Text(_) => return None,
            mention => mention.prompt_part(),
        };
        serde_json::to_string(&CopiedMention {
            part,
            machine,
            thread: thread_id,
        })
        .log_err()
    }
}

/// A mention copied from a composer or a sent message.
#[derive(Serialize, Deserialize)]
pub(crate) struct CopiedMention {
    pub part: PromptPart,
    /// Where it was copied: an image is kept for its thread, and a file or thread is on its
    /// machine.
    pub machine: MachineId,
    pub thread: ThreadId,
}

/// What the + button's menu narrowed @ to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum MentionKind {
    #[default]
    Any,
    Files,
    Threads,
    Artifacts,
}

/// The `@query` the cursor is at the end of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MentionQuery {
    /// Where its `@` is.
    pub at: usize,
    pub query: String,
}

impl MentionQuery {
    /// Past a space it's a name with spaces in it, or prose after an `@word`: what it finds
    /// tells ([`MentionMatch::is_named`]).
    pub(crate) fn may_be_prose(&self) -> bool {
        self.query.contains(char::is_whitespace)
    }
}

/// An `@` at the start or after whitespace, then what's typed after it on its line. A space
/// right after the `@` is prose, as in "meet @ 5pm".
pub(crate) fn mention_query(text: &str, cursor: usize) -> Option<MentionQuery> {
    let before = text.get(..cursor)?;
    let at = before.rfind('@')?;
    let query = &before[at + 1..];
    if query.starts_with(char::is_whitespace)
        || query.contains(['\n', '\r', '\t'])
        || query.len() > MAX_QUERY
    {
        return None;
    }
    let starts_word = before[..at]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    starts_word.then(|| MentionQuery {
        at,
        query: query.to_string(),
    })
}

/// A thread @ can mention.
pub(crate) struct MentionableThread {
    pub machine: MachineId,
    pub id: ThreadId,
    pub title: SharedString,
    /// When it last did something, or in a chat its project, as the menu shows it.
    pub detail: SharedString,
}

/// A project a chat's @ can mention, on any machine.
pub(crate) struct MentionableProject {
    pub machine: MachineId,
    pub project: Project,
    pub name: SharedString,
    /// The machine it's on, when that's not the chat's.
    pub detail: SharedString,
}

/// An artifact @ can mention (`design/artifacts-2`, topic 20), on any machine.
pub(crate) struct MentionableArtifact {
    pub machine: MachineId,
    pub id: ArtifactId,
    pub kind: ArtifactKind,
    pub title: SharedString,
    /// Where it's from, as the menu shows it.
    pub detail: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MentionTarget {
    /// Relative to the file listing's root.
    Path { path: String, is_dir: bool },
    Thread {
        machine: MachineId,
        id: ThreadId,
        title: SharedString,
    },
    Project {
        machine: MachineId,
        project: Project,
    },
    Artifact {
        machine: MachineId,
        id: ArtifactId,
        kind: ArtifactKind,
    },
}

/// What the agent gets for a mentioned artifact: what it is and where it's from, to read with
/// its tools, from whichever machine it's on (`machine`, when not the thread's own).
pub(crate) fn artifact_reference(
    artifact: &Artifact,
    place: &str,
    machine: Option<&str>,
) -> String {
    let version = artifact.latest();
    let what = match &artifact.design {
        Some(design) => {
            let size = if design.topics == 1 {
                format!("1 topic, {}", design.size())
            } else {
                design.size()
            };
            let state = if design.submitted_at.is_some() {
                "submitted".to_string()
            } else if design.decided > 0 {
                format!("{} of {} decided", design.decided, design.topics)
            } else {
                "nothing picked yet".to_string()
            };
            format!("a design ({size}, v{version}, {state})")
        }
        None => format!("a document (v{version})"),
    };
    let mut arguments = serde_json::json!({
        "artifactId": artifact.id.0,
        "version": version,
    });
    let mut on = String::new();
    if let Some(machine) = machine {
        arguments["machine"] = machine.into();
        on = format!(", on {machine}");
    }
    format!(
        "{}: {what}, from {place}{on}.\nRead it with agentz_artifact_read {arguments}.",
        artifact.title
    )
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MentionMatch {
    pub target: MentionTarget,
    pub label: SharedString,
    pub detail: SharedString,
}

impl MentionMatch {
    /// Whether its name, or a file's path, has all that's typed, spaces too. The search takes
    /// letters scattered through a name as well, which nearly any sentence finds somewhere.
    pub(crate) fn is_named(&self, typed: &str) -> bool {
        let typed = SearchQuery::new(typed);
        typed.is_in(&self.label)
            || matches!(&self.target, MentionTarget::Path { path, .. } if typed.is_in(path))
    }
}

/// What the menu says when there's nothing of its kind to mention.
pub(crate) fn nothing_to_mention(kind: MentionKind) -> &'static str {
    match kind {
        MentionKind::Any => "Nothing to mention yet",
        MentionKind::Files => "No files yet",
        MentionKind::Threads => "No threads yet",
        MentionKind::Artifacts => "No artifacts yet",
    }
}

/// What a query finds, the closest of each kind: artifacts, those as close in the order given;
/// files, as [`rank_files`] ranks them; then threads, those as close the latest first. A chat's
/// (with `projects`) lists projects first, then artifacts, threads, and the files in its own
/// folder.
pub(crate) fn find_mentions(
    query: &str,
    kind: MentionKind,
    files: Option<&FileListing>,
    threads: &[MentionableThread],
    projects: Option<&[MentionableProject]>,
    artifacts: &[MentionableArtifact],
) -> Vec<MentionMatch> {
    let typed = query;
    let query = SearchQuery::new(query);
    let mut found = Vec::new();
    if kind == MentionKind::Any
        && let Some(projects) = projects
    {
        found.extend(
            query
                .closest(projects, |project| &project.name)
                .into_iter()
                .take(MAX_PROJECTS)
                .map(|project| MentionMatch {
                    target: MentionTarget::Project {
                        machine: project.machine,
                        project: project.project.clone(),
                    },
                    label: project.name.clone(),
                    detail: project.detail.clone(),
                }),
        );
    }
    if matches!(kind, MentionKind::Any | MentionKind::Artifacts) {
        found.extend(
            query
                .closest(artifacts, |artifact| &artifact.title)
                .into_iter()
                .take(MAX_ARTIFACTS)
                .map(|artifact| MentionMatch {
                    target: MentionTarget::Artifact {
                        machine: artifact.machine,
                        id: artifact.id.clone(),
                        kind: artifact.kind,
                    },
                    label: artifact.title.clone(),
                    detail: artifact.detail.clone(),
                }),
        );
    }
    let mut files_found = Vec::new();
    if matches!(kind, MentionKind::Any | MentionKind::Files)
        && let Some(files) = files
    {
        let paths = files.entries.iter().map(|entry| entry.path.as_str());
        for entry in rank_files(typed, paths, MAX_FILES)
            .into_iter()
            .filter_map(|file| files.entries.get(file.index))
        {
            let (folder, name) = match entry.path.rsplit_once('/') {
                Some((folder, name)) => (folder.to_string(), name.to_string()),
                None => (String::new(), entry.path.clone()),
            };
            files_found.push(MentionMatch {
                target: MentionTarget::Path {
                    path: entry.path.clone(),
                    is_dir: entry.is_dir,
                },
                label: name.into(),
                detail: folder.into(),
            });
        }
    }
    if projects.is_none() {
        found.append(&mut files_found);
    }
    if matches!(kind, MentionKind::Any | MentionKind::Threads) {
        found.extend(
            query
                .closest(threads, |thread| &thread.title)
                .into_iter()
                .take(MAX_THREADS)
                .map(|thread| MentionMatch {
                    target: MentionTarget::Thread {
                        machine: thread.machine,
                        id: thread.id,
                        title: thread.title.clone(),
                    },
                    label: thread.title.clone(),
                    detail: thread.detail.clone(),
                }),
        );
    }
    found.append(&mut files_found);
    found
}

pub(crate) fn target_icon(target: &MentionTarget) -> IconName {
    match target {
        MentionTarget::Path { is_dir: true, .. } | MentionTarget::Project { .. } => {
            IconName::Folder
        }
        MentionTarget::Path { .. } => IconName::File,
        MentionTarget::Thread { .. } => IconName::Thread,
        MentionTarget::Artifact { kind, .. } => artifact_icon(*kind),
    }
}

/// t3code's grouped menu, in the slash-command menu's place above the composer.
pub(crate) fn render_mention_menu(
    matches: &[MentionMatch],
    selected: usize,
    loading_files: bool,
    nothing_listed: &'static str,
    scroll: &MenuScroll,
    on_click: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> AnyElement {
    let header = |label: &'static str| {
        div().px_2().pt_1p5().pb_0p5().child(
            Label::new(label)
                .size(LabelSize::XSmall)
                .color(Color::Muted),
        )
    };
    let mut items: Vec<AnyElement> = Vec::new();
    let mut selected_item = None;
    let mut last_group = None;
    for (index, found) in matches.iter().enumerate() {
        let group = match found.target {
            MentionTarget::Path { .. } => "Files",
            MentionTarget::Thread { .. } => "Threads",
            MentionTarget::Project { .. } => "Projects",
            MentionTarget::Artifact { .. } => "Artifacts",
        };
        if last_group != Some(group) {
            items.push(header(group).into_any_element());
            last_group = Some(group);
        }
        let on_click = on_click.clone();
        if index == selected {
            selected_item = Some(items.len());
        }
        let icon = match &found.target {
            MentionTarget::Project { machine, project } => {
                render_project_icon(*machine, project, px(14.), cx)
            }
            target => Icon::new(target_icon(target))
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element(),
        };
        items.push(
            ListItem::new(("mention", index))
                .inset(true)
                .spacing(ListItemSpacing::Dense)
                .toggle_state(index == selected)
                .start_slot(icon)
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .child(Label::new(found.label.clone()).truncate())
                        .child(
                            div().ml_auto().min_w_0().child(
                                Label::new(found.detail.clone())
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate(),
                            ),
                        ),
                )
                .on_click(move |_, window, cx| on_click(index, window, cx))
                .into_any_element(),
        );
    }
    if matches.is_empty() {
        items.push(if loading_files {
            let selector = "mention-menu-loading";
            let looking = shown_once_slow(selector, selector, loading_line("Looking for files…"));
            div().px_2().py_1().child(looking).into_any_element()
        } else {
            picker_note(nothing_listed).into_any_element()
        });
    }
    render_composer_menu_frame("mention-menu", items, selected_item, scroll, cx)
}

#[cfg(test)]
mod tests {
    use agentz_protocol::FileEntry;

    use super::*;

    #[test]
    fn a_mention_starts_at_an_at_sign_that_starts_a_word() {
        assert_eq!(
            mention_query("look at @tot", 12),
            Some(MentionQuery {
                at: 8,
                query: "tot".into()
            })
        );
        assert_eq!(mention_query("@", 1).map(|found| found.at), Some(0));
        assert_eq!(mention_query("mail me@home", 12), None);
        // A name can have spaces, on one line, but not start with one.
        let spaced = mention_query("@tot al", 7).expect("a query");
        assert_eq!((spaced.at, spaced.query.as_str()), (0, "tot al"));
        assert!(spaced.may_be_prose());
        assert_eq!(mention_query("meet @ 5pm", 10), None);
        assert_eq!(mention_query("@tot\nal", 7), None);
    }

    /// Past a space only what's named so is meant: the rest of a sentence isn't.
    #[test]
    fn a_name_with_spaces_is_found_whole() {
        let file = |path: &str| MentionMatch {
            target: MentionTarget::Path {
                path: path.into(),
                is_dir: false,
            },
            label: path.rsplit('/').next().unwrap_or(path).to_string().into(),
            detail: "".into(),
        };
        let notes = file("docs/Meeting notes 2.md");
        for typed in ["meeting ", "meeting notes", "docs/meeting n"] {
            assert!(notes.is_named(typed), "{typed:?}");
        }
        for prose in ["meeting is at", "notes  2", "meeting md"] {
            assert!(!notes.is_named(prose), "{prose:?}");
        }
    }

    #[test]
    fn names_match_before_paths() {
        let files = FileListing {
            root: "/repo".into(),
            entries: [
                "src/total.ts",
                "src/cart/item.ts",
                "totals",
                "docs/totally/readme.md",
            ]
            .into_iter()
            .map(|path| FileEntry {
                path: path.into(),
                is_dir: path == "totals",
            })
            .collect(),
        };
        let threads = [MentionableThread {
            machine: MachineId::Local,
            id: ThreadId(4),
            title: "Order totals report".into(),
            detail: "2d".into(),
        }];
        let artifacts = [MentionableArtifact {
            machine: MachineId::Local,
            id: ArtifactId("t1".into()),
            kind: ArtifactKind::Document,
            title: "Totals research".into(),
            detail: "This thread".into(),
        }];
        let found = find_mentions(
            "tot",
            MentionKind::Any,
            Some(&files),
            &threads,
            None,
            &artifacts,
        );
        let labels: Vec<&str> = found.iter().map(|found| found.label.as_ref()).collect();
        assert_eq!(
            labels,
            [
                "Totals research",
                "totals",
                "total.ts",
                "readme.md",
                "Order totals report"
            ]
        );
        let only_threads = find_mentions(
            "tot",
            MentionKind::Threads,
            Some(&files),
            &threads,
            None,
            &artifacts,
        );
        assert_eq!(only_threads.len(), 1);
        let only_artifacts = find_mentions(
            "tot",
            MentionKind::Artifacts,
            Some(&files),
            &threads,
            None,
            &artifacts,
        );
        let labels: Vec<&str> = only_artifacts
            .iter()
            .map(|found| found.label.as_ref())
            .collect();
        assert_eq!(labels, ["Totals research"]);
        let only_files = find_mentions(
            "tot",
            MentionKind::Files,
            Some(&files),
            &threads,
            None,
            &artifacts,
        );
        assert!(
            only_files
                .iter()
                .all(|found| matches!(found.target, MentionTarget::Path { .. }))
        );
    }

    /// Ten newer titles with the letters scattered in them don't push the thread named so out
    /// of the few listed. With nothing typed the latest are, in order.
    #[test]
    fn a_thread_named_as_typed_comes_before_newer_loose_matches() {
        let titles = (0..10)
            .map(|index| format!("Try each stage {index} twice"))
            .chain(["Tests".to_string()]);
        let threads: Vec<MentionableThread> = titles
            .enumerate()
            .map(|(index, title)| MentionableThread {
                machine: MachineId::Local,
                id: ThreadId(index as u64),
                title: title.into(),
                detail: "2d".into(),
            })
            .collect();
        let labels = |query: &str| -> Vec<String> {
            find_mentions(query, MentionKind::Threads, None, &threads, None, &[])
                .iter()
                .map(|found| found.label.to_string())
                .collect()
        };
        let found = labels("test");
        assert_eq!(found.len(), MAX_THREADS);
        assert_eq!(found[0], "Tests");
        assert_eq!(labels("")[0], "Try each stage 0 twice");
    }

    #[test]
    fn mentions_match_without_accents() {
        let files = FileListing {
            root: "/repo".into(),
            entries: vec![FileEntry {
                path: "docs/Résumé.md".into(),
                is_dir: false,
            }],
        };
        let threads = [MentionableThread {
            machine: MachineId::Local,
            id: ThreadId(4),
            title: "Tìm kiếm".into(),
            detail: "2d".into(),
        }];
        let labels = |query: &str| -> Vec<String> {
            find_mentions(query, MentionKind::Any, Some(&files), &threads, None, &[])
                .iter()
                .map(|found| found.label.to_string())
                .collect()
        };
        assert_eq!(labels("resume"), ["Résumé.md"]);
        assert_eq!(labels("tim"), ["Tìm kiếm"]);
    }

    #[test]
    fn an_artifacts_reference_says_what_it_is_and_how_to_read_it() {
        let design = Artifact {
            id: ArtifactId("5d1c9e".into()),
            title: "Plans page".into(),
            kind: ArtifactKind::Design,
            versions: vec![agentz_protocol::artifacts::ArtifactVersion {
                published_at: 0,
                bytes: 10,
                files: Vec::new(),
            }],
            thread_id: Some(ThreadId(3)),
            project_id: Some(projects::ProjectId(1)),
            agent_id: None,
            preview: String::new(),
            design: Some(agentz_protocol::artifacts::DesignState {
                topics: 1,
                variants: 5,
                decided: 1,
                ..Default::default()
            }),
            frame_key: "key".into(),
        };
        assert_eq!(
            artifact_reference(&design, "storefront › Design the plans page", None),
            "Plans page: a design (1 topic, 5 variants, v1, 1 of 1 decided), from storefront › \
             Design the plans page.\nRead it with agentz_artifact_read \
             {\"artifactId\":\"5d1c9e\",\"version\":1}."
        );
        let document = Artifact {
            kind: ArtifactKind::Document,
            design: None,
            ..design
        };
        assert_eq!(
            artifact_reference(&document, "this thread", Some("Devbox 1")),
            "Plans page: a document (v1), from this thread, on Devbox 1.\nRead it with \
             agentz_artifact_read {\"artifactId\":\"5d1c9e\",\"version\":1,\
             \"machine\":\"Devbox 1\"}."
        );
    }

    #[test]
    fn a_chat_lists_projects_then_threads_then_its_files() {
        let files = FileListing {
            root: "/chats/a".into(),
            entries: vec![FileEntry {
                path: "store-notes.md".into(),
                is_dir: false,
            }],
        };
        let threads = [MentionableThread {
            machine: MachineId::Remote(1),
            id: ThreadId(4),
            title: "Stock levels".into(),
            detail: "api · Devbox 1".into(),
        }];
        let projects = [MentionableProject {
            machine: MachineId::Local,
            project: Project {
                share_project_skills: false,
                kept_off_skills: Vec::new(),
                id: projects::ProjectId(1),
                path: "/code/storefront".into(),
                custom_name: None,
                icon: None,
                workspaces: Vec::new(),
                repository: None,
            },
            name: "storefront".into(),
            detail: "".into(),
        }];
        let artifacts = [MentionableArtifact {
            machine: MachineId::Local,
            id: ArtifactId("s1".into()),
            kind: ArtifactKind::Design,
            title: "Storefront plans".into(),
            detail: "storefront › Design the plans page".into(),
        }];
        let found = find_mentions(
            "st",
            MentionKind::Any,
            Some(&files),
            &threads,
            Some(&projects),
            &artifacts,
        );
        let labels: Vec<&str> = found.iter().map(|found| found.label.as_ref()).collect();
        assert_eq!(
            labels,
            [
                "storefront",
                "Storefront plans",
                "Stock levels",
                "store-notes.md"
            ]
        );
    }
}
