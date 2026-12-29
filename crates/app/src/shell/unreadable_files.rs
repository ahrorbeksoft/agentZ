//! Files of agentZ's that couldn't be read whole, this app's or a machine's server's: the user
//! is told once, in a prompt, what was left out and where the file is kept as it was
//! ([`projects::load_state`]).

use std::time::Duration;

use gpui::{App, Context, PromptLevel, SharedString, Task, Window};
use projects::{Unreadable, UnreadableFile};

use super::Shell;
use crate::machines::MachineId;

/// How often, and how many times at most, it's checked that the app has landed in its draft.
const LANDING_CHECK: Duration = Duration::from_millis(100);
const LANDING_CHECKS: usize = 20;
/// How many of the values left out of a file are named: a field another version of agentZ
/// changed can be in every item of a long list, and the prompt has to fit the window.
const PARTS_NAMED: usize = 5;

/// What's still to tell, and the prompt open now.
#[derive(Default)]
pub(super) struct UnreadableFiles {
    /// Each with the machine it's on, unless that's this one.
    untold: Vec<(Option<SharedString>, Vec<UnreadableFile>)>,
    telling: Option<Task<()>>,
}

impl Shell {
    /// Tells of this app's own: its settings, read before there was a window, and what's read
    /// as a machine is added.
    pub(super) fn tell_of_own_unreadable_files(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let files = projects::take_unreadable(paths::data_dir());
        self.tell_of_unreadable_files(None, files, window, cx);
    }

    /// One prompt at a time: another would close the one that's open.
    pub(super) fn tell_of_unreadable_files(
        &mut self,
        machine: Option<SharedString>,
        files: Vec<UnreadableFile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if files.is_empty() {
            return;
        }
        self.unreadable_files.untold.push((machine, files));
        if self.unreadable_files.telling.is_some() {
            return;
        }
        self.unreadable_files.telling = Some(cx.spawn_in(window, async move |this, cx| {
            // The draft the app starts in takes the keys as it opens, which would leave Enter
            // to it with the prompt still there.
            for _ in 0..LANDING_CHECKS {
                let has_landed = this.read_with(cx, |this, _| {
                    this.pending_draft.is_none() && this._starting_draft.is_none()
                });
                if has_landed.unwrap_or(true) {
                    break;
                }
                cx.background_executor().timer(LANDING_CHECK).await;
            }
            while let Ok(Some(answer)) = this.update_in(cx, |this, window, cx| {
                let untold = &mut this.unreadable_files.untold;
                if untold.is_empty() {
                    this.unreadable_files.telling = None;
                    return None;
                }
                let (machine, files) = untold.remove(0);
                let (title, detail) = prompt_text(machine.as_deref(), &files);
                Some(window.prompt(PromptLevel::Info, &title, Some(&detail), &["OK"], cx))
            }) {
                answer.await.ok();
            }
        }));
    }

    /// The machine's name, unless it's the one the app runs on.
    pub(super) fn machine_label_elsewhere(
        &self,
        machine: MachineId,
        cx: &App,
    ) -> Option<SharedString> {
        (machine != MachineId::Local).then(|| self.machines.read(cx).label(machine, cx))
    }
}

fn prompt_text(machine: Option<&str>, files: &[UnreadableFile]) -> (String, String) {
    let on_machine = machine.map_or(String::new(), |machine| format!(" on {machine}"));
    let name = |file: &UnreadableFile| {
        file.file.file_name().map_or_else(
            || file.file.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    };
    let title = match files {
        [file] => match file.what {
            Unreadable::Whole(_) => format!("{} couldn't be read{on_machine}", name(file)),
            Unreadable::Parts(_) => format!("Part of {} couldn't be read{on_machine}", name(file)),
        },
        _ => format!("Some of agentZ's files couldn't be read{on_machine}"),
    };
    let detail: Vec<String> = files
        .iter()
        .map(|file| {
            let what = match &file.what {
                Unreadable::Whole(reason) => {
                    format!("agentZ went on without {}: {reason}.", name(file))
                }
                Unreadable::Parts(parts) => {
                    let named = &parts[..parts.len().min(PARTS_NAMED)];
                    let more = match parts.len() - named.len() {
                        0 => String::new(),
                        more => format!(" and {more} more"),
                    };
                    format!(
                        "agentZ left this out of {}: {}{more}.",
                        name(file),
                        named.join(", ")
                    )
                }
            };
            let kept = match &file.kept_as {
                Some(kept_as) => {
                    format!("The file as it was is kept as {}.", kept_as.display())
                }
                None => "The file as it was couldn't be kept.".to_string(),
            };
            format!("{what} {kept}")
        })
        .collect();
    (title, detail.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;
    use crate::server_client::ServerClient;

    fn file(name: &str, what: Unreadable) -> UnreadableFile {
        UnreadableFile {
            file: format!("/data/{name}").into(),
            kept_as: Some(format!("/data/{name}.unreadable").into()),
            what,
        }
    }

    /// However much of a file couldn't be read, the prompt says where the file is.
    #[test]
    fn a_long_list_of_values_is_cut_short() {
        let parts = |count: usize| {
            let parts = (0..count).map(|index| format!("env.V{index}")).collect();
            prompt_text(None, &[file("settings.json", Unreadable::Parts(parts))]).1
        };
        assert!(parts(5).starts_with(
            "agentZ left this out of settings.json: env.V0, env.V1, env.V2, env.V3, env.V4. The"
        ));
        assert!(parts(150).starts_with(
            "agentZ left this out of settings.json: env.V0, env.V1, env.V2, env.V3, env.V4 and \
             145 more. The"
        ));
    }

    /// Two at once show one after the other, neither lost under the other.
    #[gpui::test]
    fn each_is_told_of_in_turn(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
            crate::machines::init_for_test(vec![client], cx);
        });
        let (shell, cx): (_, &mut VisualTestContext) = cx.add_window_view(Shell::new);
        let settings = file(
            "settings.json",
            Unreadable::Parts(vec!["accent_color".into()]),
        );
        let accounts = file(
            "accounts.json",
            Unreadable::Whole("expected value at line 1 column 2".into()),
        );
        shell.update_in(cx, |shell, window, cx| {
            shell.tell_of_unreadable_files(None, vec![settings], window, cx);
            shell.tell_of_unreadable_files(Some("devbox1".into()), vec![accounts], window, cx);
        });
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt(), "not before the draft it lands in");
        for _ in 0..LANDING_CHECKS {
            cx.executor().advance_clock(LANDING_CHECK);
            cx.run_until_parked();
        }
        assert_eq!(
            cx.pending_prompt(),
            Some((
                "Part of settings.json couldn't be read".into(),
                "agentZ left this out of settings.json: accent_color. The file as it was is kept \
                 as /data/settings.json.unreadable."
                    .into()
            ))
        );
        cx.simulate_prompt_answer("OK");
        cx.run_until_parked();
        assert_eq!(
            cx.pending_prompt().map(|(title, _)| title),
            Some("accounts.json couldn't be read on devbox1".into())
        );
        cx.simulate_prompt_answer("OK");
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
    }
}
