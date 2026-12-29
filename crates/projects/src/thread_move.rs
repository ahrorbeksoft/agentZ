//! What a thread keeps of its moves between machines (t3code's thread hand-off): the one that
//! takes it away ([`Thread::moving_to`]) and the ones that brought it here ([`Thread::moves`]).
//! A thread that went on to another machine stays as a copy that only reads, so the machine it
//! went to can be lost without the conversation or the work.

use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::{Thread, ThreadId};

/// One move, named by the app that makes it: every step can be sent again by it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MoveId(pub String);

impl MoveId {
    /// 32 lowercase hexadecimal digits, as the servers name folders and git refs after it.
    pub fn is_valid(&self) -> bool {
        self.0.len() == 32
            && self
                .0
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    }
}

/// A machine a thread moved to or from. Each app has its own names for machines ("This Mac" is
/// another one in another app), so they're told apart by `id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovedMachine {
    /// Its server's machine id.
    pub id: String,
    /// What the app that moved the thread calls it to agents, for their tools' `machine`.
    pub label: String,
    /// Its host name, for an app that doesn't know it.
    pub host: String,
}

/// The move that takes the thread to another machine, or took it there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadMove {
    pub id: MoveId,
    pub machine: MovedMachine,
    pub state: MoveState,
    /// The folder as it was sent, to know it again when the thread comes back.
    #[serde(default)]
    pub left: Option<LeftFolder>,
    /// An agent asked for it in a card the user accepted. Kept when it fails, for Try Again.
    #[serde(default)]
    pub asked: Option<AskedMove>,
}

/// What the user accepted when an agent asked for a move.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedMove {
    /// The card's id.
    pub card: u64,
    /// What the agent goes on with there; without it the thread waits for the user.
    pub prompt: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveState {
    /// The user accepted what an agent asked, and the thread goes once its turn is over. Until
    /// then it's as any other.
    Accepted,
    /// Being packed and sent: it takes no messages, and goes on here if anything fails.
    Sending,
    /// The other machine was asked to take it over: only its answer ends this, since it may
    /// have the thread already. Any app connected to both may ask it again.
    Confirming {
        /// The files that changed here while the thread was sent, which it's told of there.
        #[serde(default)]
        changed: Vec<String>,
    },
    /// It goes on there, as this thread. This one is the copy that stayed.
    Moved { thread_id: ThreadId },
    /// It stayed here, for this reason, until the user has seen it.
    Failed { reason: String },
}

/// What was sent of a thread's worktree or pasture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftFolder {
    pub path: PathBuf,
    /// `None` with `HEAD` detached.
    pub branch: Option<String>,
    pub head: String,
    /// The user's index and the whole working tree, as git trees.
    pub index_tree: String,
    pub tree: String,
}

/// A move that brought the thread here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MovedFrom {
    pub id: MoveId,
    pub from: MovedMachine,
    /// The thread it was there.
    pub thread_id: ThreadId,
    /// How many entries its conversation had, which its line comes after.
    pub entries: usize,
    #[serde(with = "crate::millis")]
    pub at: SystemTime,
    /// What the user is told of it until they close the notice.
    #[serde(default)]
    pub notes: Vec<MoveNote>,
}

/// Something about how a thread arrived that the user may not expect.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveNote {
    /// It works on `branch` here, since the one it had there couldn't be used.
    OwnBranch {
        branch: String,
        had: Option<String>,
        why: BranchTaken,
    },
    /// Files that changed on the other machine while the thread was sent, which it doesn't have.
    ChangedMeanwhile { files: Vec<String> },
    /// The turns' checkpoints were too big to send, so their changes don't show here.
    NoCheckpoints,
}

/// Why a thread's branch got another name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchTaken {
    /// It's checked out in this folder.
    CheckedOut { folder: PathBuf },
    /// It's the repository's default branch, which stays free for the project's own folder.
    DefaultBranch,
    /// The branch here has commits the thread's doesn't.
    HasOtherCommits,
    /// The thread was on no branch there.
    Detached,
}

impl Thread {
    /// The move the user accepted, while the thread still works.
    pub fn accepted_move(&self) -> Option<&ThreadMove> {
        self.moving_to
            .as_ref()
            .filter(|moving| moving.state == MoveState::Accepted)
    }

    /// Its last move failed, and the user hasn't seen why yet.
    pub fn could_not_move(&self) -> bool {
        self.moving_to
            .as_ref()
            .is_some_and(|moving| matches!(moving.state, MoveState::Failed { .. }))
    }

    /// It's on its way to another machine: it takes no messages, and nothing may change it or
    /// its folder.
    pub fn is_moving(&self) -> bool {
        matches!(
            self.moving_to.as_ref().map(|moving| &moving.state),
            Some(MoveState::Sending | MoveState::Confirming { .. })
        )
    }

    /// Where it went on, for the copy that stayed: the machine, and the thread it is there.
    pub fn moved_to(&self) -> Option<(&MovedMachine, ThreadId)> {
        let moving = self.moving_to.as_ref()?;
        match moving.state {
            MoveState::Moved { thread_id } => Some((&moving.machine, thread_id)),
            _ => None,
        }
    }

    /// The copy that stayed as the thread went on another machine: it only reads.
    pub fn has_moved(&self) -> bool {
        self.moved_to().is_some()
    }
}
