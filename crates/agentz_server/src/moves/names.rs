//! The names in a moved thread's conversation that would point at something else on its new
//! machine: paths under its old folder become the new ones, so its file links and tool rows
//! work, and other threads, accounts and secrets, which are named by ids that count per
//! machine, become plain words. The text of diffs and of commands' output stays as it was: that
//! is what was there.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use agent_thread::Transcript;
use agentz_protocol::PromptPart;
use agentz_protocol::thread::{
    Entry, HandoffSource, PlanContent, QueuedMessage, ToolCall, without_handoff,
};
use projects::{Mentioned, ThreadCreator, ThreadId, UnsentMention};
use regex::{Captures, Regex};

#[allow(clippy::unwrap_used, reason = "the pattern is fixed")]
static THREAD_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[((?:\\.|[^\[\]\\])*)\]\(agentz://thread/[^)\s]*\)").unwrap());
#[allow(clippy::unwrap_used, reason = "the pattern is fixed")]
static SECRET_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[(?:\\.|[^\[\]\\])*\]\(agentz://secret/([A-Za-z0-9_]+)[^)\s]*\)").unwrap()
});

/// A folder there and here.
#[derive(Clone, Debug)]
struct MovedFolder {
    /// Each way the old one is written: as it is, in JSON, in a `file://` link.
    old: Vec<(String, Written)>,
    new: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Written {
    Plain,
    /// With each `\` twice, as JSON writes a Windows path.
    Escaped,
    /// Percent-encoded, after `file://`.
    Link,
}

pub(crate) struct Names {
    folders: Vec<MovedFolder>,
    /// Artifacts' ids there and here, of those whose id was taken here.
    artifacts: Vec<(String, String)>,
    from_windows: bool,
    /// The thread's own id there and here.
    own: Option<(ThreadId, ThreadId)>,
}

impl Names {
    /// `folders` are the old ones with the new, an inner one before the one it's in.
    pub(crate) fn new(folders: Vec<(String, PathBuf)>, from_windows: bool) -> Self {
        let folders = folders
            .into_iter()
            .filter(|(old, _)| old.len() > 1)
            .map(|(old, new)| {
                let mut written = Vec::new();
                let link = link_path(&old, from_windows);
                if link != old {
                    written.push((link, Written::Link));
                }
                if from_windows {
                    written.push((old.replace('\\', "\\\\"), Written::Escaped));
                    written.push((old.replace('\\', "/"), Written::Plain));
                }
                written.push((old, Written::Plain));
                MovedFolder { old: written, new }
            })
            .collect();
        Self {
            folders,
            artifacts: Vec::new(),
            from_windows,
            own: None,
        }
    }

    pub(crate) fn with_own_thread(self, there: ThreadId, here: ThreadId) -> Self {
        Self {
            own: Some((there, here)),
            ..self
        }
    }

    pub(crate) fn with_artifacts(self, artifacts: Vec<(String, String)>) -> Self {
        Self { artifacts, ..self }
    }

    /// A path of the other machine, under the folder it's in here.
    pub(crate) fn path(&self, path: &Path) -> PathBuf {
        let text = path.to_string_lossy();
        for folder in &self.folders {
            for (old, written) in &folder.old {
                if *written != Written::Plain {
                    continue;
                }
                let Some(rest) = text.strip_prefix(old.as_str()) else {
                    continue;
                };
                if !rest.is_empty() && !rest.starts_with(['/', '\\']) {
                    continue;
                }
                let mut path = folder.new.clone();
                let separators: &[char] = if self.from_windows {
                    &['/', '\\']
                } else {
                    &['/']
                };
                path.extend(rest.split(separators).filter(|name| !name.is_empty()));
                return path;
            }
        }
        path.to_path_buf()
    }

    /// Text with the old folders' paths as they're here.
    fn paths_in(&self, text: &str) -> String {
        let mut text = text.to_string();
        for folder in &self.folders {
            for (old, written) in &folder.old {
                if text.contains(old.as_str()) {
                    text = self.replace(&text, old, *written, &folder.new);
                }
            }
        }
        text
    }

    fn replace(&self, text: &str, old: &str, written: Written, new: &Path) -> String {
        let new = match written {
            Written::Plain => new.to_string_lossy().into_owned(),
            Written::Escaped => new.to_string_lossy().replace('\\', "\\\\"),
            Written::Link => link_path(&new.to_string_lossy(), cfg!(windows)),
        };
        let mut result = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find(old) {
            let (before, found) = rest.split_at(at);
            let after = &found[old.len()..];
            result.push_str(before);
            // In a `file://` link written without encoding it is one too.
            let in_link = before.ends_with("://") || before.ends_with(":///");
            let is_whole = starts_path(before, in_link) && ends_name(after);
            if !is_whole {
                result.push_str(old);
                rest = after;
                continue;
            }
            // A Windows path has a slash more before it in a link: `file:///C:/`.
            match (before.ends_with(":///"), new.starts_with('/')) {
                (true, true) => result.push_str(&new[1..]),
                (false, false) if in_link => {
                    result.push('/');
                    result.push_str(&new);
                }
                _ => result.push_str(&new),
            }
            let end = after
                .find(|character: char| !is_path_character(character))
                .unwrap_or(after.len());
            let (inside, after) = after.split_at(end);
            result.push_str(&self.separators(inside, written));
            rest = after;
        }
        result.push_str(rest);
        result
    }

    /// The rest of a path, with this machine's separators.
    fn separators(&self, inside: &str, written: Written) -> String {
        match (self.from_windows, cfg!(windows), written) {
            (true, false, _) => inside.replace("\\\\", "/").replace('\\', "/"),
            (false, true, Written::Plain) => inside.replace('/', "\\"),
            (false, true, Written::Escaped) => inside.replace('/', "\\\\"),
            _ => inside.to_string(),
        }
    }

    /// A message, or anything else in words: its paths, and its links to threads and secrets as
    /// their names.
    pub(crate) fn text(&self, text: &str) -> String {
        let mut text = self.paths_in(text);
        for (old, new) in &self.artifacts {
            // Eight random hexadecimal digits: nothing else is written so.
            text = text.replace(old, new);
        }
        let text = if text.contains("(agentz://thread/") {
            THREAD_LINK
                .replace_all(&text, |link: &Captures| {
                    let title = link[1].replace("\\[", "[").replace("\\]", "]");
                    if title.starts_with('@') {
                        title
                    } else {
                        format!("@{title}")
                    }
                })
                .into_owned()
        } else {
            text
        };
        if text.contains("(agentz://secret/") {
            SECRET_LINK.replace_all(&text, "$1").into_owned()
        } else {
            text
        }
    }

    fn in_place(&self, text: &mut String) {
        let new = self.text(text);
        if new != *text {
            *text = new;
        }
    }

    pub(crate) fn transcript(&self, transcript: &mut Transcript) {
        self.entries(&mut transcript.entries);
        for part in &mut transcript.edits {
            self.entries(&mut part.entries);
        }
        for item in &mut transcript.plan {
            self.in_place(&mut item.content);
        }
        for plan in &mut transcript.plans {
            match &mut plan.content {
                PlanContent::Items(items) => {
                    for item in items {
                        self.in_place(&mut item.content);
                    }
                }
                PlanContent::Markdown { content, path } => {
                    self.in_place(content);
                    if let Some(path) = path {
                        *path = self.path(path);
                    }
                }
            }
        }
        for (_, sender) in &mut transcript.prompts_from_agents {
            // What it told itself stays its own.
            *sender = match self.own {
                Some((there, here)) if *sender == ThreadCreator::Thread(there) => {
                    ThreadCreator::Thread(here)
                }
                _ => creator_here(*sender),
            };
        }
        transcript.announced_tasks.clear();
        for turn in &mut transcript.finished_turns {
            if let Some(agent) = &mut turn.agent {
                agent.account = None;
            }
        }
        transcript
            .handoffs
            .retain_mut(|mark| match &mut mark.source {
                HandoffSource::Agent { from, to, .. } => {
                    // Between two accounts of one agent, which would show this machine's.
                    let keeps = from.agent_id != to.agent_id;
                    from.account = None;
                    to.account = None;
                    keeps
                }
                HandoffSource::Fork { .. }
                | HandoffSource::Merge { .. }
                | HandoffSource::Subchat { .. } => false,
                HandoffSource::NewSession | HandoffSource::Edit | HandoffSource::Moved { .. } => {
                    true
                }
            });
        transcript.mcp_sign_in_cards.clear();
        transcript.secret_requests.clear();
        // A new session's context is empty, and it's told its instructions itself.
        transcript.usage = None;
        transcript.instructions = None;
    }

    fn entries(&self, entries: &mut [Entry]) {
        for entry in entries {
            match entry {
                Entry::UserMessage(text)
                | Entry::AgentMessage(text)
                | Entry::AgentThought(text) => self.in_place(text),
                Entry::ToolCall(call) => self.tool_call(call),
                Entry::Compaction(compaction) => self.in_place(&mut compaction.summary),
                Entry::Plan | Entry::Unloaded => {}
            }
        }
    }

    fn tool_call(&self, call: &mut ToolCall) {
        self.in_place(&mut call.title);
        for location in &mut call.locations {
            *location = self.path(location);
        }
        for diff in &mut call.diffs {
            diff.path = self.path(&diff.path);
        }
        for text in [&mut call.raw_input, &mut call.folder]
            .into_iter()
            .flatten()
        {
            self.in_place(text);
        }
        for text in call
            .links
            .iter_mut()
            .map(|link| &mut link.uri)
            .chain(&mut call.sent)
        {
            self.in_place(text);
        }
        // An agent's terminals are named by ids it counts itself, and another's here would be
        // shown for them.
        call.terminals.clear();
        call.subthread = None;
    }

    pub(crate) fn queued(&self, message: &mut QueuedMessage) {
        for part in &mut message.prompt {
            match part {
                PromptPart::Text(text) => self.in_place(text),
                PromptPart::Path(path) => *path = self.path(path),
                // Its conversation goes along, and its link would name another thread.
                PromptPart::Conversation { uri, .. } => *uri = "agentz://moved-thread".into(),
                PromptPart::Thread(_) | PromptPart::Secret { .. } | PromptPart::Image(_) => {}
            }
        }
    }

    /// The mentions in what isn't sent yet; one of a thread there stays as its words.
    pub(crate) fn unsent(&self, mentions: &mut Vec<UnsentMention>) {
        mentions.retain_mut(|mention| match &mut mention.target {
            Mentioned::Path(path) => {
                *path = self.path(path);
                true
            }
            Mentioned::Thread(_) => false,
            Mentioned::Image(_) => true,
        });
    }
}

/// Who sent something, by what it's called here: a thread's or an app's id there is another's
/// here.
pub(crate) fn creator_here(creator: ThreadCreator) -> ThreadCreator {
    match creator {
        ThreadCreator::Thread(_) | ThreadCreator::App(_) => ThreadCreator::Command,
        creator => creator,
    }
}

/// The first of the user's messages, for a chat's folder's name.
pub(crate) fn first_message(transcript: &Transcript) -> Option<&str> {
    transcript.entries.iter().find_map(|entry| match entry {
        Entry::UserMessage(text) => Some(without_handoff(text).trim()),
        _ => None,
    })
}

/// A path as a `file://` link has it after its slashes.
fn link_path(path: &str, is_windows: bool) -> String {
    let path = if is_windows {
        path.replace('\\', "/")
    } else {
        path.to_string()
    };
    let mut link = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~:@!$&'()*+,;=".contains(&byte) {
            link.push(char::from(byte));
        } else {
            link.push_str(&format!("%{byte:02X}"));
        }
    }
    link
}

/// Whether a path can start here: not in the middle of a longer one.
fn starts_path(before: &str, in_link: bool) -> bool {
    in_link
        || !before
            .chars()
            .next_back()
            .is_some_and(|previous| previous.is_alphanumeric() || "/\\._-~%".contains(previous))
}

/// Whether a name ends here: `/p/shop` isn't in `/p/shop-old` nor `/p/shop.git`, and is in
/// "in /p/shop."
fn ends_name(after: &str) -> bool {
    let mut characters = after.chars();
    match characters.next() {
        None => true,
        Some('.') => !characters
            .next()
            .is_some_and(|next| next.is_alphanumeric() || next == '.' || next == '_'),
        Some(next) => !(next.is_alphanumeric() || "_-+@~%".contains(next)),
    }
}

fn is_path_character(character: char) -> bool {
    character.is_alphanumeric() || "/\\._-+@~%".contains(character)
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::schema as acp;
    use agentz_protocol::thread::{HandoffMark, ThreadAgent, TurnOutcome, TurnTime};
    use projects::{AccountId, ThreadId};

    use super::*;

    fn names() -> Names {
        Names::new(
            vec![
                (
                    "/home/sam/.agentz/attachments/3".into(),
                    "/root/.agentz/attachments/8".into(),
                ),
                ("/home/sam/my shop".into(), "/root/wt/shop".into()),
                ("/p/shop".into(), "/root/wt/shop".into()),
            ],
            false,
        )
    }

    #[test]
    fn only_whole_path_parts_are_changed() {
        let names = names();
        for (there, here) in [
            ("See /p/shop/src/a.rs:12.", "See /root/wt/shop/src/a.rs:12."),
            ("cd /p/shop && ls", "cd /root/wt/shop && ls"),
            ("It's in /p/shop.", "It's in /root/wt/shop."),
            ("`/p/shop`", "`/root/wt/shop`"),
            ("--dir=/p/shop/", "--dir=/root/wt/shop/"),
            ("/p/shop-old/a.rs", "/p/shop-old/a.rs"),
            ("/p/shop.git", "/p/shop.git"),
            ("/tmp/p/shop/a.rs", "/tmp/p/shop/a.rs"),
            ("https://a.b/p/shop", "https://a.b/p/shop"),
            (
                "[a.rs](file:///p/shop/a.rs#L3)",
                "[a.rs](file:///root/wt/shop/a.rs#L3)",
            ),
            (
                "[b](file:///home/sam/my%20shop/b.rs) in /home/sam/my shop/b.rs",
                "[b](file:///root/wt/shop/b.rs) in /root/wt/shop/b.rs",
            ),
            (
                "/home/sam/.agentz/attachments/3/files/ab/x.pdf",
                "/root/.agentz/attachments/8/files/ab/x.pdf",
            ),
        ] {
            assert_eq!(names.text(there), here);
        }
        assert_eq!(
            names.path(Path::new("/p/shop/src/a.rs")),
            Path::new("/root/wt/shop/src/a.rs")
        );
        assert_eq!(
            names.path(Path::new("/p/shopping")),
            Path::new("/p/shopping")
        );
    }

    #[cfg(unix)]
    #[test]
    fn windows_paths_get_this_machines_separators() {
        let names = Names::new(vec![(r"C:\p\shop".into(), "/wt/shop".into())], true);
        assert_eq!(
            names.text(r"Read C:\p\shop\src\a.rs"),
            "Read /wt/shop/src/a.rs"
        );
        assert_eq!(
            names.text(r#"{"path": "C:\\p\\shop\\src\\a.rs"}"#),
            r#"{"path": "/wt/shop/src/a.rs"}"#
        );
        assert_eq!(
            names.text("[a](file:///C:/p/shop/src/a.rs)"),
            "[a](file:///wt/shop/src/a.rs)"
        );
        assert_eq!(
            names.path(Path::new(r"C:\p\shop\src\a.rs")),
            Path::new("/wt/shop/src/a.rs")
        );
    }

    #[test]
    fn what_is_named_by_id_becomes_words() {
        let names = names();
        assert_eq!(
            names.text("[Other](agentz://thread/box/7), [@One](agentz://thread/7)"),
            "@Other, @One"
        );
        assert_eq!(
            names.text("As in [@Fix \\[a\\] bug](agentz://thread/5)."),
            "As in @Fix [a] bug."
        );
        assert_eq!(
            names.text("Use [API_KEY](agentz://secret/API_KEY?file=%2Fhome%2Fx) here"),
            "Use API_KEY here"
        );

        let agent = |id: &str, account: u64| ThreadAgent {
            agent_id: id.into(),
            name: id.into(),
            account: Some(AccountId(account)),
        };
        let mark = |source| HandoffMark {
            entry: 0,
            source,
            made_at: std::time::SystemTime::UNIX_EPOCH,
        };
        let mut call = ToolCall::new(
            acp::ToolCallId::new("1"),
            "Read /p/shop/a.rs".into(),
            acp::ToolKind::Read,
            acp::ToolCallStatus::Completed,
        );
        call.locations = vec!["/p/shop/a.rs".into()];
        call.text = vec!["in /p/shop".into()];
        call.subthread = Some(ThreadId(9));
        call.terminals = vec!["term-1".into()];
        let mut transcript = Transcript {
            entries: vec![Entry::ToolCall(call)],
            prompts_from_agents: vec![(0, ThreadCreator::Thread(ThreadId(5)))],
            announced_tasks: vec![(0, vec![ThreadId(9)])],
            finished_turns: vec![TurnTime {
                entries_start: 0,
                entries_end: 1,
                duration: Default::default(),
                agent: Some(agent("claude", 1)),
                model: None,
                effort: None,
                model_changes: Vec::new(),
                outcome: TurnOutcome::Completed,
                ended_at: None,
                failure: None,
            }],
            handoffs: vec![
                mark(HandoffSource::Agent {
                    from: agent("claude", 1),
                    to: agent("claude", 2),
                    since: 0,
                }),
                mark(HandoffSource::Agent {
                    from: agent("claude", 1),
                    to: agent("codex", 2),
                    since: 0,
                }),
                mark(HandoffSource::Merge {
                    fork: ThreadId(4),
                    title: "Fork".into(),
                }),
            ],
            ..Transcript::default()
        };
        names.transcript(&mut transcript);
        let Entry::ToolCall(call) = &transcript.entries[0] else {
            panic!("a tool call");
        };
        assert_eq!(call.title, "Read /root/wt/shop/a.rs");
        assert_eq!(call.locations, [Path::new("/root/wt/shop/a.rs")]);
        // What it printed was printed there.
        assert_eq!(call.text, ["in /p/shop"]);
        assert_eq!((call.subthread, call.terminals.len()), (None, 0));
        assert_eq!(
            transcript.prompts_from_agents,
            [(0, ThreadCreator::Command)]
        );
        assert!(transcript.announced_tasks.is_empty());
        let turn = transcript.finished_turns[0].agent.as_ref();
        assert_eq!(turn.map(|agent| agent.account), Some(None));
        assert!(matches!(
            transcript.handoffs.as_slice(),
            [HandoffMark {
                source: HandoffSource::Agent { from, to, .. },
                ..
            }] if from.account.is_none() && to.agent_id == "codex" && to.account.is_none()
        ));
    }
}
