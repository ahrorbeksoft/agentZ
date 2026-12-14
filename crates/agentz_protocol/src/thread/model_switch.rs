//! A model or effort change: between two of an agent's turns, or within one while it runs.

use serde::{Deserialize, Serialize};

use super::{Entry, ThreadView, TurnTime};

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

/// The user's change of the model or effort while a turn ran (`design/composer-subthreads`,
/// topic 5 A): t3code's small divider in the turn, before the entry at `entry`, which is where
/// the conversation was when it was made. Whether the running turn takes it is up to the agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnModelChange {
    pub entry: usize,
    pub from: ModelChoice,
    pub to: ModelChoice,
}

/// Notes a change from `from` to `to` at `entry` in `changes`: several made at one place are
/// one, from the first's `from`, and one that comes back to where it was is none.
pub fn note_model_change(
    changes: &mut Vec<TurnModelChange>,
    entry: usize,
    from: ModelChoice,
    to: ModelChoice,
) {
    if from == to {
        return;
    }
    let from = match changes.last() {
        Some(last) if last.entry == entry => {
            let Some(last) = changes.pop() else {
                return;
            };
            last.from
        }
        _ => from,
    };
    if from != to {
        changes.push(TurnModelChange { entry, from, to });
    }
}

impl TurnTime {
    /// The model and effort it started on.
    pub fn started_on(&self) -> ModelChoice {
        ModelChoice {
            model: self.model.clone(),
            effort: self.effort.clone(),
        }
    }

    /// The model and effort it ended on.
    pub fn ended_on(&self) -> ModelChoice {
        self.model_changes
            .last()
            .map(|change| change.to.clone())
            .unwrap_or_else(|| self.started_on())
    }
}

impl ThreadView {
    /// The model or effort change the turn of the user message at `index` brought, measured
    /// from what the latest turn before it ended on, as t3code's `modelSwitchSince` measures
    /// it from the latest run the timeline shows. A turn still running is measured with what
    /// it started on, and one not yet started with the thread's current model and effort.
    /// `None` for the first turn, one after a handoff (whose divider shows the switch), one
    /// whose agent or account changed, and when either turn's model isn't known.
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
        // The thread went on with another agent or account since that turn: the switch's
        // divider shows it, and a message after it, steered into the new agent's running
        // turn, isn't measured against the old agent's model.
        if (previous.entries_end..index).any(|entry| {
            self.handoff_marks(entry)
                .any(|mark| matches!(mark.source, super::HandoffSource::Agent { .. }))
        }) {
            return None;
        }
        let turn = self
            .state
            .finished_turns
            .iter()
            .find(|turn| turn.entries_end > index && turn.entries_start <= index + 1);
        let (agent, to) = match turn {
            Some(turn) => (turn.agent.as_ref(), turn.started_on()),
            // The latest message's turn, still running or not yet started.
            _ if !self.entries[index + 1..]
                .iter()
                .any(|entry| matches!(entry, Entry::UserMessage(_))) =>
            {
                let current = ModelChoice {
                    model: self.model_name(),
                    effort: self.effort_name(),
                };
                let to = if self.is_working() {
                    self.state.turn_started_on.clone().unwrap_or(current)
                } else {
                    current
                };
                (None, to)
            }
            _ => return None,
        };
        if let (Some(agent), Some(previous_agent)) = (agent, previous.agent.as_ref())
            && !agent.is(previous_agent)
        {
            return None;
        }
        let from = previous.ended_on();
        (from.model.is_some() && to.model.is_some() && from != to)
            .then_some(ModelSwitch { from, to })
    }

    /// The change of the model or effort the user made while a turn ran, before the entry at
    /// `entry`: in the turn running now, or in one that ended.
    pub fn model_change_at(&self, entry: usize) -> Option<&TurnModelChange> {
        self.state
            .turn_model_changes
            .iter()
            .chain(
                self.state
                    .finished_turns
                    .iter()
                    .flat_map(|turn| &turn.model_changes),
            )
            .find(|change| change.entry == entry)
    }

    /// Where the user changed the model or effort while a turn ran, by entry, in order.
    pub fn model_change_entries(&self) -> Vec<usize> {
        let mut entries: Vec<usize> = self
            .state
            .finished_turns
            .iter()
            .flat_map(|turn| &turn.model_changes)
            .chain(&self.state.turn_model_changes)
            .map(|change| change.entry)
            .collect();
        entries.sort_unstable();
        entries.dedup();
        entries
    }

    /// The model and effort the turn that `index` belongs to started and ended on: the
    /// running turn's, while it runs, or a finished one's.
    pub fn turn_models(&self, index: usize) -> Option<(ModelChoice, ModelChoice)> {
        if let Some(turn) = self.turn_record(index) {
            return Some((turn.started_on(), turn.ended_on()));
        }
        if !self.is_working() || index + 1 < self.state.turn_started_entries {
            return None;
        }
        let started_on = self.state.turn_started_on.clone()?;
        let ended_on = self
            .state
            .turn_model_changes
            .last()
            .map(|change| change.to.clone())
            .unwrap_or_else(|| started_on.clone());
        Some((started_on, ended_on))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(model: &str, effort: &str) -> ModelChoice {
        ModelChoice {
            model: Some(model.into()),
            effort: Some(effort.into()),
        }
    }

    #[test]
    fn changes_at_one_place_are_one() {
        let mut changes = Vec::new();
        note_model_change(
            &mut changes,
            3,
            choice("Sonnet", "High"),
            choice("Opus", "High"),
        );
        note_model_change(
            &mut changes,
            3,
            choice("Opus", "High"),
            choice("Opus", "Low"),
        );
        assert_eq!(
            changes,
            [TurnModelChange {
                entry: 3,
                from: choice("Sonnet", "High"),
                to: choice("Opus", "Low"),
            }]
        );
        note_model_change(
            &mut changes,
            3,
            choice("Opus", "Low"),
            choice("Sonnet", "High"),
        );
        assert!(changes.is_empty(), "back where it was");
        note_model_change(
            &mut changes,
            3,
            choice("Sonnet", "High"),
            choice("Opus", "High"),
        );
        note_model_change(
            &mut changes,
            5,
            choice("Opus", "High"),
            choice("Haiku", "High"),
        );
        assert_eq!(changes.len(), 2);
    }
}
