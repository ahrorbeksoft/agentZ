//! The refs a thread's checkpoints are: read together, and changed together, all or none. A
//! git process each would take seconds for a long thread, and one that failed in the middle
//! left some turns reverted and some not.

use anyhow::Result;

use crate::git::{NO_HOOKS, git, git_with_input};

use super::turn_starts::START_SUFFIX;
use super::{Checkpoints, DURABLE_WRITE};

pub(super) struct CheckpointRef {
    pub(super) name: String,
    pub(super) commit: String,
}

/// Refs to write and delete in one go.
#[derive(Default)]
pub(super) struct RefChanges {
    set: Vec<CheckpointRef>,
    delete: Vec<String>,
}

impl RefChanges {
    pub(super) fn set(&mut self, name: String, commit: String) {
        self.set.push(CheckpointRef { name, commit });
    }

    /// Deletes the refs, but for those it sets.
    pub(super) fn delete_all(&mut self, refs: &[&CheckpointRef]) {
        self.delete
            .extend(refs.iter().map(|reference| reference.name.clone()));
    }

    /// `git update-ref --stdin`'s commands for them.
    fn commands(&self) -> String {
        let is_set = |name: &String| self.set.iter().any(|set| set.name == *name);
        let set = self
            .set
            .iter()
            .map(|set| format!("update {} {}\n", set.name, set.commit));
        let delete = self
            .delete
            .iter()
            .filter(|name| !is_set(name))
            .map(|name| format!("delete {name}\n"));
        set.chain(delete).collect()
    }
}

/// The commit the ref named `name` is at, if it's one of `refs`.
pub(super) fn commit_of(refs: &[CheckpointRef], name: &str) -> Option<String> {
    refs.iter()
        .find(|reference| reference.name == name)
        .map(|reference| reference.commit.clone())
}

impl Checkpoints {
    /// The thread's refs under each of `prefixes`.
    pub(super) async fn refs(&self, prefixes: &[&str]) -> Result<Vec<CheckpointRef>> {
        let prefixes: Vec<String> = prefixes.iter().map(|prefix| format!("{prefix}/")).collect();
        let mut args = vec!["for-each-ref", "--format=%(objectname) %(refname)"];
        args.extend(prefixes.iter().map(String::as_str));
        let output = git(&self.cwd, &args, &[]).await?;
        Ok(output
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(commit, name)| CheckpointRef {
                name: name.to_string(),
                commit: commit.to_string(),
            })
            .collect())
    }

    pub(super) async fn update_refs(&self, changes: &RefChanges) -> Result<()> {
        let commands = changes.commands();
        if commands.is_empty() {
            return Ok(());
        }
        let mut update_ref = Vec::from(DURABLE_WRITE);
        update_ref.extend(NO_HOOKS);
        update_ref.extend(["update-ref", "--stdin"]);
        git_with_input(&self.cwd, &update_ref, &[], commands.as_bytes()).await?;
        Ok(())
    }

    /// Those of `refs` under `prefix`.
    pub(super) fn under<'a>(
        &self,
        refs: &'a [CheckpointRef],
        prefix: &str,
    ) -> Vec<&'a CheckpointRef> {
        refs.iter()
            .filter(|reference| {
                reference
                    .name
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('/'))
            })
            .collect()
    }

    /// The turn a ref is the checkpoint of, and whether it's of its start.
    pub(super) fn turn_of(&self, reference: &CheckpointRef) -> Option<(u32, bool)> {
        let turn = reference
            .name
            .strip_prefix(&self.prefix)?
            .strip_prefix('/')?;
        let start = turn.strip_suffix(START_SUFFIX);
        Some((start.unwrap_or(turn).parse().ok()?, start.is_some()))
    }

    /// The newest checkpoint's turn among `refs`.
    pub(super) fn latest_in(&self, refs: &[CheckpointRef]) -> Option<u32> {
        refs.iter()
            .filter_map(|reference| self.turn_of(reference))
            .filter(|(_, is_start)| !is_start)
            .map(|(turn, _)| turn)
            .max()
    }

    /// The checkpoints of the turns after `turn`, with their starts'.
    pub(super) fn after<'a>(&self, refs: &'a [CheckpointRef], turn: u32) -> Vec<&'a CheckpointRef> {
        refs.iter()
            .filter(|reference| self.turn_of(reference).is_some_and(|(of, _)| of > turn))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use agent_thread::TurnPoint;
    use agentz_protocol::diff::DiffScope;
    use projects::ThreadId;

    use super::super::tests::repository;
    use super::*;
    use crate::git::commands_in;

    /// Each message waits for its turn's start, and a git process for each turn made reverting
    /// a long thread take seconds.
    #[tokio::test]
    async fn turns_starts_and_reverts_take_as_many_commands_however_many_turns_there_are() {
        let mut counted = Vec::new();
        for turns in [2, 12] {
            let repository = repository().await;
            let cwd = repository.path();
            let checkpoints = Checkpoints::new(cwd.to_path_buf(), "mac", ThreadId(1));
            for turn in 0..turns {
                let message = Some(turn);
                checkpoints.on_turn(TurnPoint::Starting { message }).await;
                std::fs::write(cwd.join(format!("{turn}.txt")), "new\n").expect("a file");
                checkpoints.on_turn(TurnPoint::Ended).await;
            }
            let mut commands = Vec::new();
            let mut before = commands_in(cwd);
            let mut count = || {
                let now = commands_in(cwd);
                commands.push(now - before);
                before = now;
            };
            let message = Some(turns);
            checkpoints.on_turn(TurnPoint::Starting { message }).await;
            count();
            checkpoints.restore(DiffScope::All).await.expect("reverts");
            count();
            checkpoints.undo_restore(false).await.expect("undoes it");
            count();
            checkpoints.delete().await.expect("deletes them");
            count();
            counted.push(commands);
        }
        assert_eq!(counted[0], counted[1]);
        assert!(counted[0][0] <= 9, "a turn's start takes {}", counted[0][0]);
    }
}
