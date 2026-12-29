//! Moving a thread to another machine with its conversation, its branch and its unsaved
//! changes (t3code's thread hand-off; design/december-29/move-thread.md).
//!
//! The app passes everything between its connections to the two servers, which may not reach
//! each other. The thread's own server (the source) packs it and lets it go only once the other
//! one (the target) has it, or before the target was asked to take it; the target decides once
//! and for good, by [`MoveId`], and gives the same answer whenever it's asked again. So
//! whatever fails halfway, one of them has the whole thread and one alone takes its messages.

use std::time::SystemTime;

use projects::ThreadId;
pub use projects::{
    BranchTaken, LeftFolder, MoveId, MoveNote, MoveState, MovedFrom, MovedMachine, ThreadMove,
};
use serde::{Deserialize, Serialize};

/// [`crate::Request::MoveThread`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MoveRequest {
    /// On the source: whether the thread can go, and what stays and stops. Changes nothing.
    Check { thread_id: ThreadId },
    /// On the source: shuts the thread, pauses its agent and packs it.
    Pack {
        id: MoveId,
        thread_id: ThreadId,
        /// The source, as this app names it.
        from: MovedMachine,
        to: MovedMachine,
    },
    /// On the source: from here only the target's answer ends the move.
    Confirm { id: MoveId },
    /// On the source: the target has it, as `thread_id` there. The thread here stays as a copy
    /// that only reads, and what ran in it ends.
    Finish { id: MoveId, thread_id: ThreadId },
    /// On the source: the thread goes on here.
    Release { id: MoveId, why: Release },
}

/// Why a thread goes on where it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Release {
    /// The user cancelled it. Refused once the target was asked to take it.
    Cancelled,
    /// It couldn't be sent, or the target answered that it can't take it.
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
    Packed,
    Confirmed { changed: Vec<String> },
    Done,
}

/// What the user is told before a thread moves.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MoveCheck {
    /// Why it can't move now.
    pub refusal: Option<String>,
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
