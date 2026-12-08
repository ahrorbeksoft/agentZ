//! What each kind of delegated task runs on (Settings › Subthreads): t3code's six task roles
//! agents delegate by, each with the user's picks of agent, accounts, model and effort in the
//! order they were added. Agents see the picks (`orchestrator_capabilities`) and name an agent
//! or model only when a role has none, or when the user asked for other agents. Of the picks'
//! accounts, the one with the most usage to spare runs the task
//! ([`crate::accounts::spare_per_hour`]), or with [`SubthreadRoles::by_usage`] off, the first
//! in order with usage left.

use serde::{Deserialize, Serialize};

use crate::accounts::AccountId;
use crate::agents::AgentId;

/// The kind of work a delegated task is, as t3code's `OrchestratorMcpTaskRole` names it. A
/// task the parent gives no role is [`Self::General`]. The four roles agentZ had before still
/// load, as the role each became.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskRole {
    #[serde(alias = "worker")]
    Implementation,
    #[serde(alias = "researcher")]
    Research,
    #[serde(alias = "reviewer")]
    Review,
    Design,
    Test,
    #[default]
    #[serde(alias = "other")]
    General,
}

impl TaskRole {
    pub const ALL: [TaskRole; 6] = [
        TaskRole::Implementation,
        TaskRole::Research,
        TaskRole::Review,
        TaskRole::Design,
        TaskRole::Test,
        TaskRole::General,
    ];

    /// As agents pass it (`role`), and as tasks keep it.
    pub fn id(self) -> &'static str {
        match self {
            TaskRole::Implementation => "implementation",
            TaskRole::Research => "research",
            TaskRole::Review => "review",
            TaskRole::Design => "design",
            TaskRole::Test => "test",
            TaskRole::General => "general",
        }
    }

    /// The role by its id, or by the id it had before t3code's roles, which tasks saved then
    /// keep.
    pub fn from_id(id: &str) -> Option<Self> {
        let id = match id {
            "worker" => "implementation",
            "researcher" => "research",
            "reviewer" => "review",
            "other" => "general",
            id => id,
        };
        Self::ALL.into_iter().find(|role| role.id() == id)
    }
}

/// The user's picks for each role, in the order they were added. An empty list leaves the role
/// to the agent that delegates. Settings saved with agentZ's earlier roles load into the role
/// each became.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubthreadRoles {
    #[serde(alias = "worker")]
    pub implementation: Vec<RolePick>,
    #[serde(alias = "researcher")]
    pub research: Vec<RolePick>,
    #[serde(alias = "reviewer")]
    pub review: Vec<RolePick>,
    pub design: Vec<RolePick>,
    pub test: Vec<RolePick>,
    #[serde(alias = "other")]
    pub general: Vec<RolePick>,
    /// Of every account a role's picks may use, the one with the most usage to spare runs its
    /// task. Off, the picks and their accounts are tried in order, and the first with usage
    /// left runs it.
    pub by_usage: bool,
}

impl Default for SubthreadRoles {
    fn default() -> Self {
        Self {
            implementation: Vec::new(),
            research: Vec::new(),
            review: Vec::new(),
            design: Vec::new(),
            test: Vec::new(),
            general: Vec::new(),
            by_usage: true,
        }
    }
}

impl SubthreadRoles {
    pub fn picks(&self, role: TaskRole) -> &[RolePick] {
        match role {
            TaskRole::Implementation => &self.implementation,
            TaskRole::Research => &self.research,
            TaskRole::Review => &self.review,
            TaskRole::Design => &self.design,
            TaskRole::Test => &self.test,
            TaskRole::General => &self.general,
        }
    }

    pub fn picks_mut(&mut self, role: TaskRole) -> &mut Vec<RolePick> {
        match role {
            TaskRole::Implementation => &mut self.implementation,
            TaskRole::Research => &mut self.research,
            TaskRole::Review => &mut self.review,
            TaskRole::Design => &mut self.design,
            TaskRole::Test => &mut self.test,
            TaskRole::General => &mut self.general,
        }
    }
}

/// One choice for a role: an agent, which of its accounts, and the model and effort to run it
/// with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RolePick {
    pub agent: AgentId,
    /// The accounts it may run on, `None` in the list being the External account; `None` is
    /// all of them. They're tried in the order the agent lists them. Accounts are each
    /// machine's, so only This Mac's server is sent the user's choice; others use all of theirs.
    #[serde(default)]
    pub accounts: Option<Vec<Option<AccountId>>>,
    /// The model's value, as the agent's model setting names it. `None` is the account's
    /// default model.
    #[serde(default)]
    pub model: Option<String>,
    /// The effort's value, as the agent's effort setting (ACP's thought level) names it.
    /// `None` is the model's default.
    #[serde(default)]
    pub effort: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_go_by_their_ids() {
        for role in TaskRole::ALL {
            assert_eq!(TaskRole::from_id(role.id()), Some(role));
            assert_eq!(
                serde_json::to_value(role).ok(),
                Some(serde_json::json!(role.id()))
            );
        }
        assert_eq!(TaskRole::from_id("manager"), None);
    }

    #[test]
    fn earlier_roles_load_as_the_role_each_became() {
        assert_eq!(TaskRole::from_id("worker"), Some(TaskRole::Implementation));
        assert_eq!(TaskRole::from_id("researcher"), Some(TaskRole::Research));
        assert_eq!(TaskRole::from_id("reviewer"), Some(TaskRole::Review));
        assert_eq!(TaskRole::from_id("other"), Some(TaskRole::General));
        let pick = serde_json::json!({"agent": "claude"});
        let roles: SubthreadRoles = serde_json::from_value(serde_json::json!({
            "worker": [pick],
            "researcher": [],
            "reviewer": [pick],
            "other": [],
            "by_usage": false,
        }))
        .expect("earlier settings load");
        assert_eq!(roles.implementation.len(), 1);
        assert_eq!(roles.review.len(), 1);
        assert!(roles.design.is_empty() && roles.test.is_empty());
        assert!(!roles.by_usage);
        assert_eq!(
            serde_json::from_value::<TaskRole>(serde_json::json!("worker")).ok(),
            Some(TaskRole::Implementation)
        );
    }
}
