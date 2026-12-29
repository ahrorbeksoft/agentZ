//! Files an agent names in backticks, which is how agents mostly name them: `src/cart.ts:12`
//! opens as a file's chip does, once the thread's machine says the file is there (Zed asks its
//! local worktree). Everything a message names is asked for at once, and what isn't there
//! again after each turn, since the agent may have written it by then. Until it's known, and
//! for anything else in backticks, it stays plain code.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use agentz_protocol::{Request, Response};
use collections::HashSet;
use gpui::{Context, Task};
use util::ResultExt as _;

use super::AgentView;
use crate::open_in_editor::FileLink;

/// A reply streams in, so what it names is asked for a few at a time.
const ASK_AFTER: Duration = Duration::from_millis(250);
/// The longest a path is taken for one.
const MAX_PATH: usize = 400;

#[derive(Default)]
pub(super) struct NamedFiles {
    /// Shared with the messages as they're drawn.
    there: Rc<HashSet<PathBuf>>,
    missing: HashSet<PathBuf>,
    waiting: HashSet<PathBuf>,
    asking: Option<Task<()>>,
    was_working: bool,
}

impl NamedFiles {
    /// Whether what's in backticks names a file that's there.
    pub(super) fn link(&self, folder: Option<PathBuf>) -> impl Fn(&str) -> bool + use<> {
        let there = self.there.clone();
        move |span| {
            named_file(span, folder.as_deref()).is_some_and(|path| there.contains(path.as_path()))
        }
    }
}

/// The file `span` names, if it looks like one's path.
fn named_file(span: &str, folder: Option<&Path>) -> Option<PathBuf> {
    let looks_like_a_path = span.len() <= MAX_PATH
        && span.contains(['/', '.'])
        && !span.ends_with(['/', '.'])
        && !span.contains("://")
        && !span.contains(|character: char| {
            character.is_whitespace() || "<>|*?\"'`$={};,&!".contains(character)
        })
        && !span.contains("()");
    if !looks_like_a_path {
        return None;
    }
    Some(FileLink::parse(span, folder)?.path)
}

/// What's in single backticks in a message, outside its code blocks.
fn code_spans(markdown: &str) -> impl Iterator<Item = &str> {
    let mut in_block = false;
    markdown
        .lines()
        .filter(move |line| {
            let is_fence = line.trim_start().starts_with("```");
            if is_fence {
                in_block = !in_block;
            }
            !is_fence && !in_block && line.contains('`')
        })
        .flat_map(|line| line.split('`').skip(1).step_by(2))
}

impl AgentView {
    /// Asks about the files a message names that aren't known yet.
    pub(super) fn note_named_files(&mut self, markdown: &str, cx: &mut Context<Self>) {
        if !markdown.contains('`') {
            return;
        }
        let folder = self.store.read(cx).thread_folder(self.thread_id);
        let files = &mut self.named_files;
        for path in code_spans(markdown).filter_map(|span| named_file(span, folder.as_deref())) {
            if !files.there.contains(&path) && !files.missing.contains(&path) {
                files.waiting.insert(path);
            }
        }
        self.ask_for_named_files(cx);
    }

    /// Once a turn ends, what wasn't there is asked for again.
    pub(super) fn recheck_named_files(&mut self, cx: &mut Context<Self>) {
        let is_working = self.thread.read(cx).is_working();
        if std::mem::replace(&mut self.named_files.was_working, is_working) && !is_working {
            let missing = std::mem::take(&mut self.named_files.missing);
            self.named_files.waiting.extend(missing);
            self.ask_for_named_files(cx);
        }
    }

    /// Asks for what's waiting, once the machine is there to answer.
    pub(super) fn ask_for_named_files(&mut self, cx: &mut Context<Self>) {
        if self.named_files.waiting.is_empty()
            || self.named_files.asking.is_some()
            || !self.client.read(cx).is_online()
        {
            return;
        }
        self.named_files.asking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ASK_AFTER).await;
            let asked = this.update(cx, |this, cx| {
                let paths: Vec<PathBuf> = std::mem::take(&mut this.named_files.waiting)
                    .into_iter()
                    .collect();
                let request = Request::ExistingFiles(paths.clone());
                (paths, this.client.read(cx).request(request))
            });
            let Ok((paths, response)) = asked else {
                return;
            };
            let there = match response.await {
                Ok(Response::ExistingFiles(there)) => there,
                Ok(response) => {
                    log::error!("unexpected answer to which files are there: {response:?}");
                    Vec::new()
                }
                // Asked again after the next turn, as those that aren't there are, or once the
                // machine is back.
                Err(error) => {
                    log::warn!("couldn't ask which files are there: {error:#}");
                    let is_gone = this
                        .update(cx, |this, cx| {
                            let is_gone = !this.client.read(cx).is_online();
                            if is_gone {
                                this.named_files.asking = None;
                                this.named_files.waiting.extend(paths.iter().cloned());
                            }
                            is_gone
                        })
                        .unwrap_or(true);
                    if is_gone {
                        return;
                    }
                    Vec::new()
                }
            };
            this.update(cx, |this, cx| {
                let files = &mut this.named_files;
                files.asking = None;
                files.missing.extend(paths);
                if !there.is_empty() {
                    files.missing.retain(|path| !there.contains(path));
                    Rc::make_mut(&mut files.there).extend(there);
                    cx.notify();
                }
                this.ask_for_named_files(cx);
            })
            .log_err();
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_that_reads_as_a_path_names_a_file() {
        let folder = Some(Path::new("/demo"));
        let named = |span: &str| named_file(span, folder);
        assert_eq!(named("src/cart.ts"), Some("/demo/src/cart.ts".into()));
        assert_eq!(named("src/cart.ts:12"), Some("/demo/src/cart.ts".into()));
        assert_eq!(
            named("app/[id]/page.tsx"),
            Some("/demo/app/[id]/page.tsx".into())
        );
        assert_eq!(named("/etc/hosts"), Some("/etc/hosts".into()));
        for other in [
            "cart",
            "npm test",
            "cart.total()",
            "https://a.dev/x.ts",
            "src/",
            "a = b.c",
        ] {
            assert_eq!(named(other), None, "{other}");
        }
        let text = "See `a.ts` and `b/c.rs`.\n```sh\nrun `x.sh`\n```\nThen `d.md`.";
        assert_eq!(
            code_spans(text).collect::<Vec<_>>(),
            ["a.ts", "b/c.rs", "d.md"]
        );
    }
}
