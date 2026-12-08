//! A model or effort change between two of an agent's turns.

use serde::{Deserialize, Serialize};

use super::{Entry, ThreadView};

/// A model or effort the thread went on with between two of its agent's turns, without a
/// handoff: t3code's model switch divider, over the user message whose turn it starts
/// ([`ThreadView::model_switch`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSwitch {
    pub from: ModelChoice,
    pub to: ModelChoice,
}

/// A model and effort, as the agent names them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelChoice {
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl ThreadView {
    /// The model or effort change the turn of the user message at `index` brought, measured
    /// from the latest turn before it, as t3code's `modelSwitchSince` measures it from the
    /// latest run the timeline shows. A turn still running is measured with the thread's
    /// current model and effort. `None` for the first turn, one after a handoff (whose divider
    /// shows the switch), one whose agent or account changed, and when either turn's model
    /// isn't known.
    pub fn model_switch(&self, index: usize) -> Option<ModelSwitch> {
        if !matches!(self.entries.get(index), Some(Entry::UserMessage(_)))
            || self.handoff_mark(index).is_some()
        {
            return None;
        }
        let previous = self
            .state
            .finished_turns
            .iter()
            .filter(|turn| turn.entries_end <= index)
            .max_by_key(|turn| turn.entries_end)?;
        let turn = self
            .state
            .finished_turns
            .iter()
            .find(|turn| turn.entries_end > index && turn.entries_start <= index + 1);
        let (agent, to) = match turn {
            Some(turn) => (
                turn.agent.as_ref(),
                ModelChoice {
                    model: turn.model.clone(),
                    effort: turn.effort.clone(),
                },
            ),
            // The latest message's turn, still running or not yet started.
            _ if !self.entries[index + 1..]
                .iter()
                .any(|entry| matches!(entry, Entry::UserMessage(_))) =>
            {
                (
                    None,
                    ModelChoice {
                        model: self.model_name(),
                        effort: self.effort_name(),
                    },
                )
            }
            _ => return None,
        };
        if let (Some(agent), Some(previous_agent)) = (agent, previous.agent.as_ref())
            && !agent.is(previous_agent)
        {
            return None;
        }
        let from = ModelChoice {
            model: previous.model.clone(),
            effort: previous.effort.clone(),
        };
        (from.model.is_some() && to.model.is_some() && from != to)
            .then_some(ModelSwitch { from, to })
    }
}
