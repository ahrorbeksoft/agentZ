//! A terminal thread (herdr's panes): a toolbar like an agent thread's over its terminal.

use std::time::SystemTime;

use agentz_protocol::CAPABILITY_THREAD_DIFF;
use agentz_protocol::terminal::{TerminalCommand, TerminalKey};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, KeyBinding, Subscription, Task,
    Window, actions,
};
use projects::ThreadId;
use ui::{ContextMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::agent_view::{ChangeStat, TOOLBAR_HEIGHT, load_change_stat, render_changes_button};
use crate::server_client::ServerClient;
use crate::terminal_element::TerminalMode;
use crate::terminal_entity::Terminal;
use crate::terminal_view::TerminalView;
use crate::thread_terminals::{ask_to_close, ask_to_restart, render_pane};

pub const KEY_CONTEXT: &str = "TerminalThread";

actions!(
    terminal_thread,
    [
        /// Closes the terminal thread, ending its shell.
        CloseTerminal,
    ]
);

/// Cmd-W (Ctrl-Shift-W on Linux) closes a terminal thread, as it closes a terminal in Zed. An
/// agent thread's own terminals aren't in this context, so it leaves them alone.
pub fn init(cx: &mut App) {
    let keystroke = if cx.platform_info().is_mac() {
        "cmd-w"
    } else {
        "ctrl-shift-w"
    };
    cx.bind_keys([KeyBinding::new(keystroke, CloseTerminal, Some(KEY_CONTEXT))]);
}

pub struct TerminalThreadView {
    title: SharedString,
    command: TerminalCommand,
    /// An agent CLI runs in it, whose session a restart would end.
    has_agent: bool,
    is_diff_open: bool,
    /// A tab of its own panel, which has its name: it has no toolbar.
    is_own_tab: bool,
    client: Entity<ServerClient>,
    thread_id: ThreadId,
    /// What its agent CLIs changed, for the changes button, as an agent thread's header shows.
    changes: ChangeStat,
    /// The turn the changes were last asked for after, by when it finished.
    changes_asked_for: Option<Option<SystemTime>>,
    _changes_load: Task<()>,
    terminal: Entity<Terminal>,
    view: Entity<TerminalView>,
    _subscriptions: Vec<Subscription>,
}

impl TerminalThreadView {
    pub fn new(
        client: &Entity<ServerClient>,
        thread_id: ThreadId,
        title: SharedString,
        command: TerminalCommand,
        cx: &mut Context<Self>,
    ) -> Self {
        let terminal = Terminal::shared(client, TerminalKey::Thread(thread_id), cx);
        let view = cx.new(|cx| {
            let mut view = TerminalView::new(terminal.clone(), TerminalMode::Scrollable, cx);
            view.set_on_panel(true, cx);
            view
        });
        let store = client.read(cx).projects().clone();
        // Those last read, so the header's button isn't an icon that turns into their counts.
        let changes = store.read(cx).last_changes(thread_id).unwrap_or_default();
        let subscriptions = vec![
            cx.observe(&terminal, |_, _, cx| cx.notify()),
            cx.observe(&store, |this, _, cx| this.load_changes(cx)),
        ];
        let mut this = Self {
            title,
            command,
            has_agent: false,
            is_diff_open: false,
            is_own_tab: false,
            client: client.clone(),
            thread_id,
            changes,
            changes_asked_for: None,
            _changes_load: Task::ready(()),
            terminal,
            view,
            _subscriptions: subscriptions,
        };
        this.load_changes(cx);
        this
    }

    /// Asks again what the thread changed whenever one of its turns finishes.
    fn load_changes(&mut self, cx: &mut Context<Self>) {
        let completed_at = self
            .client
            .read(cx)
            .projects()
            .read(cx)
            .thread(self.thread_id)
            .and_then(|thread| thread.completed_at);
        if self.changes_asked_for == Some(completed_at) {
            return;
        }
        let client = self.client.read(cx);
        if client.connection().is_none() || !client.has_capability(CAPABILITY_THREAD_DIFF) {
            return;
        }
        self.changes_asked_for = Some(completed_at);
        let request = load_change_stat(client, self.thread_id);
        self._changes_load = cx.spawn(async move |this, cx| {
            let Some(changes) = request.await else {
                return;
            };
            this.update(cx, |this, cx| {
                let store = this.client.read(cx).projects().clone();
                store.update(cx, |store, _| store.keep_changes(this.thread_id, changes));
                if this.changes != changes {
                    this.changes = changes;
                    cx.notify();
                }
            })
            .ok();
        });
    }

    /// Its owner shows or hides it: its terminal stops streaming while it's hidden.
    pub fn set_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        self.view.update(cx, |view, cx| view.set_hidden(hidden, cx));
    }

    pub fn set_title(&mut self, title: SharedString, cx: &mut Context<Self>) {
        if self.title != title {
            self.title = title;
            cx.notify();
        }
    }

    pub fn set_has_agent(&mut self, has_agent: bool, cx: &mut Context<Self>) {
        if self.has_agent != has_agent {
            self.has_agent = has_agent;
            cx.notify();
        }
    }

    pub fn set_diff_open(&mut self, is_diff_open: bool, cx: &mut Context<Self>) {
        if self.is_diff_open != is_diff_open {
            self.is_diff_open = is_diff_open;
            cx.notify();
        }
    }

    pub fn set_own_tab(&mut self, is_own_tab: bool, cx: &mut Context<Self>) {
        if self.is_own_tab != is_own_tab {
            self.is_own_tab = is_own_tab;
            cx.notify();
        }
    }

    /// What its toolbar has that its own tab doesn't, for the end of the tabs.
    pub fn render_tab_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .debug_selector(|| "own-tab-tools".into())
            .flex_none()
            .gap_1p5()
            .children(self.render_exit(cx))
            .children(self.render_restart(cx))
            .into_any_element()
    }

    /// Adds the toolbar's × to its own tab's menu, where one by the tabs would look like
    /// theirs.
    pub fn add_title_items(view: &Entity<Self>, menu: ContextMenu) -> ContextMenu {
        let view = view.downgrade();
        menu.entry(
            "Close Terminal",
            Some(Box::new(CloseTerminal)),
            move |window, cx| {
                view.update(cx, |view, cx| view.close(&CloseTerminal, window, cx))
                    .log_err();
            },
        )
        .separator()
    }

    /// Deletes the thread, which ends its shell. As Ghostty does, it asks first while a program
    /// runs in front of the shell.
    fn close(&mut self, _: &CloseTerminal, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.client.read(cx).projects().clone();
        let thread_id = self.thread_id;
        let running = {
            let store = store.read(cx);
            store
                .terminal_agent(thread_id)
                .or_else(|| store.terminal_command(thread_id))
                .map(str::to_string)
        };
        let Some(program) = running else {
            store.update(cx, |store, cx| store.delete_thread(thread_id, cx));
            return;
        };
        let answer = ask_to_close(&program, window, cx);
        cx.spawn(async move |_, cx| {
            if answer.await == Ok(0) {
                store.update(cx, |store, cx| store.delete_thread(thread_id, cx));
            }
        })
        .detach();
    }

    /// Runs the shell or the command again. What the user started in a plain shell would be lost
    /// with it, so that asks first; a command only runs again.
    fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let running = if self.command.command.is_none() && !self.terminal.read(cx).has_exited() {
            let store = self.client.read(cx).projects().read(cx);
            store
                .terminal_command(self.thread_id)
                .map(ToString::to_string)
        } else {
            None
        };
        window.focus(&self.view.focus_handle(cx), cx);
        let Some(program) = running else {
            self.terminal
                .update(cx, |terminal, cx| terminal.restart(cx));
            return;
        };
        let answer = ask_to_restart(&program, window, cx);
        let terminal = self.terminal.clone();
        cx.spawn(async move |_, cx| {
            if answer.await == Ok(0) {
                terminal.update(cx, |terminal, cx| terminal.restart(cx));
            }
        })
        .detach();
    }

    /// How its shell ended.
    fn render_exit(&self, cx: &App) -> Option<impl IntoElement> {
        let exit = self.terminal.read(cx).frame()?.exited.clone()?;
        let status = match (exit.code, exit.signal) {
            (_, Some(signal)) => format!("Ended by {signal}"),
            (Some(0), None) => "Exited".to_string(),
            (Some(code), None) => format!("Exited with code {code}"),
            (None, None) => "Exited".to_string(),
        };
        Some(
            Label::new(status)
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
    }

    /// Not while an agent CLI runs: one click would end its session.
    fn render_restart(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if self.has_agent {
            return None;
        }
        let has_exited = self
            .terminal
            .read(cx)
            .frame()
            .is_some_and(|frame| frame.exited.is_some());
        Some(
            Button::new("restart-terminal", "Restart")
                .label_size(LabelSize::Small)
                .start_icon(Icon::new(IconName::RotateCw).size(IconSize::XSmall))
                .style(if has_exited {
                    ButtonStyle::Outlined
                } else {
                    ButtonStyle::Subtle
                })
                .tooltip(Tooltip::text("Run the command again"))
                .on_click(cx.listener(|this, _, window, cx| this.restart(window, cx))),
        )
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let focus_handle = self.view.focus_handle(cx);
        let terminal = self.terminal.read(cx);
        let window_title = terminal
            .frame()
            .and_then(|frame| frame.title.clone())
            .filter(|title| !title.is_empty() && *title != *self.title);
        let command = self
            .command
            .command
            .clone()
            .unwrap_or_else(|| "login shell".to_string());
        h_flex()
            .h(TOOLBAR_HEIGHT)
            .flex_none()
            .px_2()
            .gap_1p5()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            // As an agent thread's header: the top bar's color.
            .bg(cx.theme().colors().title_bar_background)
            .child(
                Icon::new(IconName::Terminal)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(
                Label::new(self.title.clone())
                    .size(LabelSize::Small)
                    .truncate(),
            )
            .child(
                Label::new(window_title.unwrap_or(command))
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate(),
            )
            .child(div().flex_1())
            .children(self.render_exit(cx))
            .children(self.render_restart(cx))
            .child(render_changes_button(self.changes, self.is_diff_open))
            .child(
                div().debug_selector(|| "close-terminal".into()).child(
                    IconButton::new("close-terminal", IconName::Close)
                        .icon_size(IconSize::Small)
                        .tooltip(Tooltip::for_action_title_in(
                            "Close Terminal",
                            &CloseTerminal,
                            &focus_handle,
                        ))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close(&CloseTerminal, window, cx)
                        })),
                ),
            )
    }
}

impl Focusable for TerminalThreadView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.focus_handle(cx)
    }
}

impl Render for TerminalThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(Self::close))
            .size_full()
            .when(!self.is_own_tab, |this| this.child(self.render_toolbar(cx)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(render_pane(Some(&self.view), None, window, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::Request;
    use gpui::TestAppContext;
    use projects::ProjectsSnapshot;

    use super::*;
    use crate::machines::MachineId;

    /// A terminal thread opened again starts with the changes last read: its header's button
    /// was drawn as an icon, then grew to their counts and moved its neighbours.
    #[gpui::test]
    fn opens_with_the_changes_last_read(cx: &mut TestAppContext) {
        let client = cx.update(|cx| {
            crate::init_for_test(cx);
            ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx)
        });
        let read = ChangeStat::of_task(projects::TaskChanges {
            files: 1,
            additions: 12,
            deletions: 3,
        });
        let open = |cx: &mut TestAppContext| {
            cx.new(|cx| {
                let command = TerminalCommand::default();
                TerminalThreadView::new(&client, ThreadId(1), "demo".into(), command, cx)
            })
            .read_with(cx, |view, _| view.changes)
        };
        assert_eq!(open(cx), ChangeStat::default());
        let store = client.read_with(cx, |client, _| client.projects().clone());
        store.update(cx, |store, _| store.keep_changes(ThreadId(1), read));
        assert_eq!(open(cx), read);
    }

    /// Cmd-W ends an idle shell at once, and asks first while a program runs in it.
    #[gpui::test]
    fn cmd_w_closes_the_terminal_thread(cx: &mut TestAppContext) {
        let client = cx.update(|cx| {
            crate::init_for_test(cx);
            ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx)
        });
        let thread: projects::Thread = serde_json::from_value(serde_json::json!({
            "id": 1,
            "project_id": 1,
            "title": "demo",
            "terminal": {},
        }))
        .expect("a terminal thread");
        let set_running = |running: Option<&str>, cx: &mut App| {
            let projects = client.read(cx).projects().clone();
            projects.update(cx, |store, cx| {
                store.set_snapshot(
                    ProjectsSnapshot {
                        threads: vec![thread.clone()],
                        terminal_commands: running
                            .map(|program| (ThreadId(1), program.to_string()))
                            .into_iter()
                            .collect(),
                        ..Default::default()
                    },
                    cx,
                )
            });
        };
        cx.update(|cx| set_running(None, cx));
        let (view, cx) = cx.add_window_view(|_, cx| {
            TerminalThreadView::new(
                &client,
                ThreadId(1),
                "demo".into(),
                TerminalCommand::default(),
                cx,
            )
        });
        cx.update(|window, cx| window.focus(&view.focus_handle(cx), cx));
        let deletes = |cx: &mut gpui::VisualTestContext| {
            client.read_with(cx, |client, _| {
                client
                    .sent_for_test()
                    .into_iter()
                    .filter(|request| matches!(request, Request::DeleteThread(_)))
                    .count()
            })
        };

        cx.simulate_keystrokes(crate::platform_keys("cmd-w", "ctrl-shift-w"));
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        assert_eq!(deletes(cx), 1);

        cx.update(|_, cx| set_running(Some("npm"), cx));
        cx.simulate_keystrokes(crate::platform_keys("cmd-w", "ctrl-shift-w"));
        assert_eq!(
            cx.pending_prompt(),
            Some((
                "Close “npm”?".to_string(),
                "It's still running, and closing the terminal ends it.".to_string()
            ))
        );
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert_eq!(deletes(cx), 1);
        cx.simulate_keystrokes(crate::platform_keys("cmd-w", "ctrl-shift-w"));
        cx.simulate_prompt_answer("Close");
        cx.run_until_parked();
        assert_eq!(deletes(cx), 2);

        // The header's close button does the same: it asks while the program runs.
        let close = cx.debug_bounds("close-terminal").expect("a close button");
        cx.simulate_click(close.center(), gpui::Modifiers::none());
        assert_eq!(
            cx.pending_prompt().map(|(title, _)| title),
            Some("Close “npm”?".to_string())
        );
        cx.simulate_prompt_answer("Close");
        cx.run_until_parked();
        assert_eq!(deletes(cx), 3);
        cx.update(|_, cx| set_running(None, cx));
        cx.simulate_click(close.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        assert_eq!(deletes(cx), 4);

        // Restart ends the program as well: an idle shell starts anew at once, one that runs
        // something asks, and a command that's the thread's own just runs again.
        let restarts = |cx: &mut gpui::VisualTestContext| {
            client.read_with(cx, |client, _| {
                client
                    .sent_for_test()
                    .into_iter()
                    .filter(|request| matches!(request, Request::RestartTerminal(_)))
                    .count()
            })
        };
        view.update_in(cx, |view, window, cx| view.restart(window, cx));
        assert_eq!(restarts(cx), 1);
        cx.update(|_, cx| set_running(Some("vim"), cx));
        view.update_in(cx, |view, window, cx| view.restart(window, cx));
        assert_eq!(
            cx.pending_prompt().map(|(title, _)| title),
            Some("Restart “vim”?".to_string())
        );
        assert_eq!(restarts(cx), 1);
        cx.simulate_prompt_answer("Restart");
        cx.run_until_parked();
        assert_eq!(restarts(cx), 2);
        view.update_in(cx, |view, window, cx| {
            view.command.command = Some("npm run dev".into());
            view.restart(window, cx)
        });
        assert!(!cx.has_pending_prompt());
        assert_eq!(restarts(cx), 3);
    }
}
