//! Changes to what's kept in the data directory, after t3code's `persistence/Migrations.ts`:
//! numbered steps, each run once as the server starts and noted in `migrations.json`, so the
//! rest of the code knows only the newest form. One that was cut short runs again at the next
//! start, so a step has to be repeatable; those before it don't.
//!
//! A step is never changed once it's released: what comes after is a step of its own.

mod rename_tools;

use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};

#[cfg(unix)]
pub(crate) use rename_tools::in_entries as rename_tools_in;

struct Step {
    id: u32,
    name: &'static str,
    run: fn(&Path) -> Result<()>,
}

/// In order, their ids going up by one from 1.
const STEPS: [Step; 2] = [
    Step {
        id: 1,
        name: "rename tools",
        run: rename_tools::run,
    },
    Step {
        id: 2,
        name: "drop the ACP v2 switch",
        run: |data_dir| match std::fs::remove_file(data_dir.join("acp-v2.json")) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        },
    },
];

/// The last step that's done.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct Done {
    latest: u32,
}

/// Runs the steps this data directory hasn't had. Data from a newer agentZ isn't touched: what
/// it means isn't known here, so the server doesn't start on it.
pub(crate) fn run(data_dir: &Path) -> Result<()> {
    run_steps(data_dir, &STEPS)
}

fn run_steps(data_dir: &Path, steps: &[Step]) -> Result<()> {
    let path = data_dir.join("migrations.json");
    let head = steps.last().map_or(0, |step| step.id);
    let Done { latest } = projects::read_state(&path)
        .context("which changes the data had isn't known")?
        .unwrap_or_default();
    ensure!(
        latest <= head,
        "the data in {} is from a newer agentZ: update this one",
        data_dir.display()
    );
    // A new one starts in the newest form.
    if latest == 0 && !data_dir.join("state.json").exists() {
        return projects::write_state(&path, &Done { latest: head });
    }
    for step in steps.iter().filter(|step| step.id > latest) {
        log::info!("changing the kept data, step {}: {}", step.id, step.name);
        (step.run)(data_dir).with_context(|| format!("changing the kept data: {}", step.name))?;
        projects::write_state(&path, &Done { latest: step.id })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[test]
    fn a_step_runs_once_and_again_only_when_it_failed() {
        static RUNS: AtomicU32 = AtomicU32::new(0);
        let steps = |second: fn(&Path) -> Result<()>| {
            [
                Step {
                    id: 1,
                    name: "first",
                    run: |_| {
                        RUNS.fetch_add(1, Ordering::Relaxed);
                        Ok(())
                    },
                },
                Step {
                    id: 2,
                    name: "second",
                    run: second,
                },
            ]
        };
        let data_dir = tempfile::tempdir().expect("temp dir");
        let folder = data_dir.path();
        std::fs::write(folder.join("state.json"), "{}").expect("write");
        let failed = run_steps(folder, &steps(|_| anyhow::bail!("the disk is full")));
        assert!(failed.is_err());
        run_steps(folder, &steps(|_| Ok(()))).expect("the second one now");
        run_steps(folder, &steps(|_| anyhow::bail!("not again"))).expect("both are done");
        assert_eq!(RUNS.load(Ordering::Relaxed), 1);

        // An older server, which knows only the first.
        let older = &steps(|_| Ok(()))[..1];
        let refused = run_steps(folder, older)
            .expect_err("newer data")
            .to_string();
        assert!(refused.contains("from a newer agentZ"), "{refused}");
    }

    #[test]
    fn new_data_needs_no_step() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        run(data_dir.path()).expect("runs");
        let done: Done = projects::read_state(&data_dir.path().join("migrations.json"))
            .expect("read")
            .expect("noted");
        assert_eq!(done.latest, STEPS.len() as u32);
        for (step, id) in STEPS.iter().zip(1..) {
            assert_eq!(step.id, id, "{}", step.name);
        }
    }
}
