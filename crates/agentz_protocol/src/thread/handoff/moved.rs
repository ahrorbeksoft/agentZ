//! The handoff for a thread that moved here from another machine: the conversation, where its
//! files are now, and what stayed behind.

use super::super::ThreadView;
use super::{
    HANDOFF_CLOSING, HANDOFF_OPENING, HandoffSource, PendingHandoff, attribute, conversation_count,
    handoff_body, handoff_guidance, handoff_items,
};

/// What the agent is told of the move.
#[derive(Clone, Debug, Default)]
pub struct MovedThread<'a> {
    /// The machine it came from, as agents name it.
    pub machine: &'a str,
    pub folder: &'a str,
    /// The folder it worked in there.
    pub old_folder: &'a str,
    /// The branch it's on here, when that isn't the one it had.
    pub new_branch: Option<&'a str>,
    /// It had asked for secrets, whose files stayed.
    pub had_secrets: bool,
    /// The repositories inside its folder that stayed.
    pub repositories: &'a [String],
    /// Its subthreads, which stayed: `“Fix tests” (completed, branch agentz/fix-tests)`.
    pub subthreads: &'a [String],
    /// Files that changed there after they were sent.
    pub changed: &'a [String],
}

/// The whole conversation of a thread that came here, for its agent's first session on this
/// machine. Always one: an agent also has to hear where it is.
pub fn moved_handoff(
    view: &ThreadView,
    thread: projects::ThreadId,
    title: &str,
    agent_name: &str,
    moved: &MovedThread,
    budget: usize,
) -> PendingHandoff {
    let items = handoff_items(view, 0, agent_name);
    let body = handoff_body(view, &items, title, budget);
    let id = thread.0;
    let MovedThread {
        machine,
        folder,
        old_folder,
        ..
    } = moved;
    let mut facts = format!(
        "Its files are in {folder}; before, they were in {old_folder} there. Files git ignores, \
         such as .env and installed dependencies, stayed there, and nothing that ran there runs \
         here."
    );
    if let Some(branch) = moved.new_branch {
        facts.push_str(&format!(" It's on a branch of its own here, {branch}."));
    }
    if moved.had_secrets {
        facts.push_str(
            " The secrets it was given stayed there too: ask for them again with request_secret \
             when you need them.",
        );
    }
    if !moved.repositories.is_empty() {
        facts.push_str(&format!(
            " Repositories inside the folder stayed there; clone them again if you need them: {}.",
            moved.repositories.join(", ")
        ));
    }
    if !moved.changed.is_empty() {
        facts.push_str(&format!(
            " These files changed there after they were sent, and those changes aren't here: {}.",
            moved.changed.join(", ")
        ));
    }
    if !moved.subthreads.is_empty() {
        facts.push_str(&format!(
            " Its subthreads stayed on {machine}, with their results in the conversation: {}.",
            moved.subthreads.join("; ")
        ));
    }
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{agent}\">\n\
         Context handoff: agentZ thread {id}, “{title}”, moved here from {machine}, another \
         machine. {facts} This is its conversation so far, oldest first ({told}). {}\n\n{}\n\
         {HANDOFF_CLOSING}",
        handoff_guidance(thread, body.left_out),
        body.text,
        told = body.told,
        agent = attribute(agent_name),
    );
    PendingHandoff {
        source: HandoffSource::Moved {
            machine: machine.to_string(),
        },
        text,
        messages: conversation_count(&items),
        made_at: projects::clock::now(),
    }
}
