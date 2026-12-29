//! What went wrong in a turn that failed, and the two words that say so wherever the thread's
//! state shows (`design/small-and-wide`, topic 36 D).

use serde::{Deserialize, Serialize};

/// Why a thread's last turn failed ([`Thread::failure`](crate::Thread::failure)). A turn the
/// user stopped didn't fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TurnFailure {
    /// The agent gave up on its vendor's servers, or the network was down.
    ConnectionLost,
    /// A limit of the account ran out.
    LimitReached,
    /// The agent asked for a login.
    LoginNeeded,
    /// Google wants the account verified before it goes on.
    VerificationNeeded,
    /// The vendor's servers turned the agent away for now.
    ServiceBusy,
    /// The agent's process ended in the middle of the turn.
    AgentStopped,
    /// The agent didn't start, or didn't open its session, for the message waiting on it.
    CouldNotStart,
    /// The message waits for the user: its session has lost the conversation.
    NotSent,
    /// The thread couldn't go to another machine, and is still here.
    CouldNotMove,
    /// An error agentZ has no words for.
    Other,
}

impl TurnFailure {
    /// The state's name: the one place that names a failure, for every view.
    pub fn words(self) -> &'static str {
        match self {
            Self::ConnectionLost => "Connection lost",
            Self::LimitReached => "Limit reached",
            Self::LoginNeeded => "Login needed",
            Self::VerificationNeeded => "Verification needed",
            Self::ServiceBusy => "Service busy",
            Self::AgentStopped => "Agent stopped",
            Self::CouldNotStart => "Couldn't start",
            Self::NotSent => "Not sent",
            Self::CouldNotMove => "Couldn't move",
            Self::Other => "Turn failed",
        }
    }
}
