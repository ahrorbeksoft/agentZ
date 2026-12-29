//! Moving a thread to another machine with its conversation, its branch and its unsaved
//! changes (t3code's thread hand-off; design/december-29/move-thread.md).
//!
//! The app passes everything between its connections to the two servers, which may not reach
//! each other. The thread's own server (the source) packs it and lets it go only once the other
//! one (the target) has it, or before the target was asked to take it; the target decides once
//! and for good, by [`MoveId`], and gives the same answer whenever it's asked again. So
//! whatever fails halfway, one of them has the whole thread and one alone takes its messages.

use std::time::SystemTime;

pub use projects::{
    AskedMove, BranchTaken, LeftFolder, MoveId, MoveNote, MoveState, MovedFrom, MovedMachine,
    ThreadMove,
};
use projects::{ProjectId, ThreadId};
use serde::{Deserialize, Serialize};

use crate::accounts::AccountChoice;
use crate::agents::AgentId;

/// [`crate::Request::MoveThread`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MoveRequest {
    /// On the source: whether the thread can go, and what stays and stops. Changes nothing.
    Check { thread_id: ThreadId },
    /// On the source: the user's yes to an agent's card ([`crate::thread::SetupKind::Move`]).
    /// [`Self::Pack`] with this id follows once [`MoveCheck::working`] is over.
    Accept {
        id: MoveId,
        thread_id: ThreadId,
        card: u64,
        to: MovedMachine,
    },
    /// On the source: shuts the thread, pauses its agent and packs it.
    Pack {
        id: MoveId,
        thread_id: ThreadId,
        /// The source, as this app names it.
        from: MovedMachine,
        to: MovedMachine,
        /// The commits the target has ([`MoveResponse::Prepared`]), which aren't sent.
        have: Vec<String>,
    },
    /// On the source: `length` bytes of a packed file.
    ReadPart {
        id: MoveId,
        file: u32,
        offset: u64,
        length: u32,
    },
    /// On the source: from here only the target's answer ends the move.
    Confirm { id: MoveId },
    /// On the source: the target has it, as `thread_id` there. The thread here stays as a copy
    /// that only reads, and what ran in it ends.
    Finish { id: MoveId, thread_id: ThreadId },
    /// On the source: the thread goes on here.
    Release { id: MoveId, why: Release },
    /// On the target: which of `commits` its project has, asking the project's remote when it
    /// has none of the newest. `None` for a chat, which has no project.
    Prepare {
        project_id: Option<ProjectId>,
        commits: Vec<String>,
    },
    /// On the target: makes room for the files, for a thread in the project (a chat without
    /// one) on the agent and account.
    Receive {
        id: MoveId,
        project_id: Option<ProjectId>,
        agent_id: AgentId,
        account: AccountChoice,
        /// The account has the login the thread ran on, so what waited for its limit to reset
        /// waits here too.
        same_login: bool,
        files: Vec<PackedFile>,
    },
    /// On the target: the next bytes of a file, in base64. Each file's come in order.
    WritePart {
        id: MoveId,
        file: u32,
        offset: u64,
        data: String,
    },
    /// On the target: makes the thread of what arrived, telling it of the files that changed on
    /// the source meanwhile. Whoever asks, and however often, hears the one decision about the
    /// move: also once the thread was deleted there.
    Import { id: MoveId, changed: Vec<String> },
    /// On the target: forgets what arrived. Asked to import it later, it refuses.
    Drop { id: MoveId },
}

/// The bytes a part carries at most: small, so that on a slow connection what else is on the
/// screen waits a moment at worst.
pub const MOVE_PART_SIZE: u32 = 64 * 1024;

/// A file of a packed thread. What it holds, the first one says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackedFile {
    pub bytes: u64,
    /// In lowercase hexadecimal.
    pub sha256: String,
}

/// Why a thread goes on where it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Release {
    /// The user cancelled it. Refused once the target was asked to take it.
    Cancelled,
    /// It couldn't be sent. Refused, too, once the target was asked to take it.
    Failed(String),
    /// The target was asked, and answered that it won't have it.
    Refused(String),
    /// Keep It Here: the user gave up on the target's answer. It may have the thread too.
    KeptHere,
    /// Go On Here: the copy that stayed becomes a thread again. Its queued messages come back
    /// unsent, since the agent there may have had them.
    GoesOnHere,
    /// The user has seen why it failed.
    Dismissed,
}

/// [`MoveRequest`]'s answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MoveResponse {
    Check(MoveCheck),
    Packed {
        files: Vec<PackedFile>,
    },
    /// In base64.
    Part {
        data: String,
    },
    Confirmed {
        changed: Vec<String>,
    },
    /// The commits the target has.
    Prepared {
        have: Vec<String>,
    },
    /// How many bytes of the move the target has.
    Written {
        received: u64,
    },
    /// The thread is on the target, as this one.
    Imported {
        thread_id: ThreadId,
    },
    /// The target won't have the thread, and has nothing of it.
    Refused(String),
    Done,
}

/// A repository's URL without the login in it (`https://token@github.com/…`), which stays on the
/// machine that has it. ssh's user stays, as it names no one: `ssh://git@github.com/…`.
pub fn without_login(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let Some((login, host)) = authority.rsplit_once('@') else {
        return url.to_string();
    };
    let is_ssh = scheme.eq_ignore_ascii_case("ssh");
    match login
        .split(':')
        .next()
        .filter(|user| is_ssh && !user.is_empty())
    {
        Some(user) => format!("{scheme}://{user}@{host}{path}"),
        None => format!("{scheme}://{host}{path}"),
    }
}

/// What the user is told before a thread moves.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MoveCheck {
    /// Why it can't move, whatever its agent does.
    pub refusal: Option<String>,
    /// Why it has to wait: its agent or a subthread works, or waits for an answer. A move the
    /// user accepted in a card goes on once that's over.
    pub working: Option<String>,
    /// Commits of its work the other machine may have, the newest first.
    pub commits: Vec<String>,
    /// What stays on its machine, besides the files git ignores: "1 stash".
    pub stays: Vec<String>,
    /// What still runs and ends once the thread is on the other machine.
    pub stops: Vec<StopsHere>,
    /// Continue at reset, which only goes along to the same login.
    pub continues_at: Option<SystemTime>,
}

/// Something running that belongs to the thread.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopsHere {
    /// `pnpm dev`.
    pub name: String,
    /// In one of the thread's terminals, rather than left running by its agent.
    pub in_terminal: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_goes_without_its_login() {
        for (url, expected) in [
            (
                "https://token@github.com/sam/shop.git",
                "https://github.com/sam/shop.git",
            ),
            (
                "https://sam:p@ss@example.com:8443/shop",
                "https://example.com:8443/shop",
            ),
            (
                "https://github.com/sam/shop@2",
                "https://github.com/sam/shop@2",
            ),
            (
                "ssh://git:secret@github.com/sam/shop",
                "ssh://git@github.com/sam/shop",
            ),
            ("git@github.com:sam/shop.git", "git@github.com:sam/shop.git"),
        ] {
            assert_eq!(without_login(url), expected);
        }
    }
}
