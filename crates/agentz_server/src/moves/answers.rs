//! What this machine decided of each thread sent to it, kept for good: the other machine lets
//! its copy go by the answer, so whoever asks again, a year later too, has to hear the same.
//! `moves/answers.json` has a line's worth for each move.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use agentz_protocol::thread_move::{MoveId, MoveResponse};
use anyhow::{Context as _, Result};
use projects::{OrderedWrites, ThreadId, read_state, write_durably};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Answer {
    /// It's here, or was until it was deleted, as this thread.
    Imported(ThreadId),
    Refused(String),
}

impl From<Answer> for MoveResponse {
    fn from(answer: Answer) -> Self {
        match answer {
            Answer::Imported(thread_id) => MoveResponse::Imported { thread_id },
            Answer::Refused(reason) => MoveResponse::Refused(reason),
        }
    }
}

pub(crate) struct Answers {
    path: PathBuf,
    answers: BTreeMap<MoveId, Answer>,
    writes: OrderedWrites,
}

impl Answers {
    /// Reads them. A file that can't be read is kept beside the new one, and the threads that
    /// are here say which moves brought them ([`Self::knows_thread`]).
    pub(crate) fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("moves").join("answers.json");
        let answers = read_state::<BTreeMap<MoveId, Answer>>(&path).unwrap_or_else(|error| {
            log::error!("{error:#}");
            let kept = path.with_extension("json.unreadable");
            if let Err(error) = std::fs::rename(&path, &kept) {
                log::error!("keeping {}: {error}", kept.display());
            }
            None
        });
        Self {
            path,
            answers: answers.unwrap_or_default(),
            writes: OrderedWrites::default(),
        }
    }

    pub(crate) fn get(&self, id: &MoveId) -> Option<&Answer> {
        self.answers.get(id)
    }

    /// A thread that's here was imported, even if the server stopped before it noted so.
    pub(crate) fn knows_thread(&mut self, id: &MoveId, thread_id: ThreadId) {
        self.answers.insert(id.clone(), Answer::Imported(thread_id));
    }

    /// Decides, at once for whoever asks next. What's returned writes it to disk.
    pub(crate) fn decide(
        &mut self,
        id: MoveId,
        answer: Answer,
    ) -> impl FnOnce() -> Result<()> + Send + 'static {
        self.answers.insert(id, answer);
        let (path, answers, write) = (self.path.clone(), self.answers.clone(), self.writes.next());
        move || {
            write.write(|| {
                if let Some(folder) = path.parent() {
                    std::fs::create_dir_all(folder)
                        .with_context(|| format!("creating {}", folder.display()))?;
                }
                let json = serde_json::to_vec_pretty(&answers).context("encoding the answers")?;
                write_durably(&path, &path.with_extension("json.tmp"), |file| {
                    file.write_all(&json)
                })
            })
        }
    }
}
