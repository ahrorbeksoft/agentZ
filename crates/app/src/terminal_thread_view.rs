//! A terminal thread (herdr's panes): the header every thread has, its project and its name with
//! its menu, over its terminal.

use std::time::SystemTime;

use agentz_protocol::terminal::{TerminalCommand, TerminalKey};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    Subscription, Task, WeakEntity, Window, actions, container_query,
};
use projects::{ProjectId, ThreadId};
use text_input::{TextInput, TextInputEvent};
use ui::{ContextMenu, ContextMenuEntry, PopoverMenu, PopoverMenuHandle, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::ToggleDiff;
use crate::agent_view::header::{
    TitleButton, fits_project_name, home_project, min_title_width, once_menu_has_closed,
    render_home_crumb, render_rename_field,
};
use crate::agent_view::{ChangeStat, TOOLBAR_HEIGHT, load_change_stat, render_changes_button};
use crate::machines::MachineId;
use crate::project_store::RenameStart;
use crate::project_switcher::compact_path;
use crate::server_client::ServerClient;
use crate::sidebar::{add_project, terminal_project_to_add};
use crate::terminal_element::TerminalMode;
use crate::terminal_entity::Terminal;
use crate::terminal_view::TerminalView;
use crate::thread_terminals::{ask_to_close, ask_to_restart, render_pane};
use crate::top_row::{TopRow, render_panel_icon, thread_header};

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

pub enum TerminalThreadEvent {
    /// Its project in the header was clicked.
    NewThreadInProject(ProjectId),
    /// Its name turned into a field, which has to show.
    Renaming,
    /// The count of its changes was clicked, which is of all its turns.
    OpenAllChanges,
}

impl EventEmitter<TerminalThreadEvent> for TerminalThreadView {}

pub struct TerminalThreadView {
    title: SharedString,
    title_menu: PopoverMenuHandle<ContextMenu>,
    rename_input: Entity<TextInput>,
    is_renaming: bool,
    /// The title as the rename started, which Escape goes back to.
    rename_start: Option<RenameStart>,
    _rename_blur: Option<Subscription>,
    command: TerminalCommand,
    /// An agent CLI runs in it, whose session a restart would end.
    has_agent: bool,
    is_diff_open: bool,
    /// A tab of its own panel, which has its name: it has no header.
    is_own_tab: bool,
    /// A tab of another thread's panel, whose keys close that tab, with the shell running on.
    is_panel_tab: bool,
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
        let rename_input = cx.new(|cx| TextInput::new("Thread title", cx));
        // Those last read, so the header's button isn't an icon that turns into their counts.
        let changes = store.read(cx).last_changes(thread_id).unwrap_or_default();
        let subscriptions = vec![
            cx.observe(&terminal, |_, _, cx| cx.notify()),
            // Its header says where the terminal is and what it's called, too.
            cx.observe(&store, |this, _, cx| {
                this.load_changes(cx);
                cx.notify();
            }),
            cx.subscribe(&rename_input, |this, _, _: &TextInputEvent, cx| {
                this.apply_rename(cx)
            }),
        ];
        let mut this = Self {
            title,
            title_menu: PopoverMenuHandle::default(),
            rename_input,
            is_renaming: false,
            rename_start: None,
            _rename_blur: None,
            command,
            has_agent: false,
            is_diff_open: false,
            is_own_tab: false,
            is_panel_tab: false,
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
        if !client.is_online() {
            return;
        }
        self.changes_asked_for = Some(completed_at);
        let request = load_change_stat(client, self.thread_id);
        self._changes_load = cx.spawn(async move |this, cx| {
            let changes = request.await;
            this.update(cx, |this, cx| {
                let Some(changes) = changes else {
                    // Lost with the connection, they're asked for again once it's back.
                    if !this.client.read(cx).is_online() {
                        this.changes_asked_for = None;
                    }
                    return;
                };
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

    pub fn set_panel_tab(&mut self, is_panel_tab: bool, cx: &mut Context<Self>) {
        if self.is_panel_tab != is_panel_tab {
            self.is_panel_tab = is_panel_tab;
            cx.notify();
        }
    }

    /// What its toolbar has beside its name, for the end of the tabs while it's its own.
    pub fn render_tab_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .debug_selector(|| "own-tab-tools".into())
            .flex_none()
            .gap_1()
            .children(self.render_tools(cx))
            .into_any_element()
    }

    /// Adds the terminal's menu to its own tab's, where its name is.
    pub fn add_title_items(view: &Entity<Self>, menu: ContextMenu, cx: &App) -> ContextMenu {
        view.read(cx)
            .title_items(view.downgrade(), menu, cx)
            .separator()
    }

    /// The terminal's menu, on its name in the header and on its own tab.
    fn title_items(&self, view: WeakEntity<Self>, menu: ContextMenu, cx: &App) -> ContextMenu {
        let act = |act: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let view = view.clone();
            move |window: &mut Window, cx: &mut App| {
                view.update(cx, |view, cx| act(view, window, cx)).log_err();
            }
        };
        let item = |label: &'static str, icon: IconName| {
            ContextMenuEntry::new(label)
                .icon(icon)
                .icon_color(Color::Muted)
        };
        let store = self.client.read(cx).projects().clone();
        let new_project = terminal_project_to_add(store.read(cx), self.thread_id);
        menu.item(item("Rename", IconName::Pencil).handler(act(Self::start_rename)))
            // Not while an agent CLI runs: one click would end its session.
            .when(!self.has_agent, |menu| {
                menu.item(item("Restart", IconName::RotateCw).handler(act(Self::restart)))
            })
            // In another thread's tab it would open that thread's.
            .when(!self.is_panel_tab, |menu| {
                menu.item(
                    item("Changes", IconName::Diff)
                        // Elsewhere the shell takes its key, Ctrl-D, which ends it.
                        .when(cx.platform_info().is_mac(), |item| {
                            item.action(Box::new(ToggleDiff))
                        })
                        .handler(|window, cx| window.dispatch_action(Box::new(ToggleDiff), cx)),
                )
            })
            .when_some(new_project, |menu, path| {
                menu.item(
                    item("Add Project", IconName::Plus)
                        .handler(move |window, cx| add_project(&store, path.clone(), window, cx)),
                )
            })
            .separator()
            .item(
                item("Close Terminal", IconName::Close)
                    // In another's panel its keys close the tab.
                    .when(!self.is_panel_tab, |item| {
                        item.action(Box::new(CloseTerminal))
                    })
                    .handler(act(Self::close_terminal)),
            )
    }

    fn close(&mut self, _: &CloseTerminal, window: &mut Window, cx: &mut Context<Self>) {
        self.close_terminal(window, cx);
    }

    /// Deletes the thread, which ends its shell. As Ghostty does, it asks first while a program
    /// runs in front of the shell.
    fn close_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    /// The header's name becomes a field, with the thread's own title in it.
    fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The double-click's first click opened the menu.
        self.title_menu.hide(cx);
        let store = self.client.read(cx).projects().clone();
        if !store.update(cx, |store, cx| store.take_change(cx)) {
            return;
        }
        // Cleared while the text is set, so that change doesn't count as a rename.
        self.is_renaming = false;
        let title = self.title.clone();
        self.rename_input.update(cx, |input, cx| {
            input.set_text(title, cx);
            input.select_all_text(cx);
        });
        self.is_renaming = true;
        self.rename_start = store.read(cx).thread(self.thread_id).map(RenameStart::new);
        cx.emit(TerminalThreadEvent::Renaming);
        cx.notify();
        let view = cx.weak_entity();
        once_menu_has_closed(window, move |window, cx| {
            view.update(cx, |view, cx| view.focus_rename(window, cx))
                .log_err();
        });
    }

    fn focus_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_renaming {
            return;
        }
        let focus_handle = self.rename_input.focus_handle(cx);
        window.focus(&focus_handle, cx);
        // Clicking elsewhere ends it, as in the sidebar.
        self._rename_blur = Some(cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.stop_renaming(cx);
        }));
    }

    /// Renames as you type, as the sidebar does; an empty title goes back to the automatic one.
    fn apply_rename(&mut self, cx: &mut Context<Self>) {
        if !self.is_renaming {
            return;
        }
        let title = self.rename_input.read(cx).text().trim().to_string();
        let thread_id = self.thread_id;
        let store = self.client.read(cx).projects().clone();
        if let Some(start) = &mut self.rename_start {
            start.rename(title, &store, thread_id, cx);
        }
    }

    /// Enter keeps the title as typed, Escape takes it back; typing goes back to the terminal.
    fn end_rename(&mut self, keeps: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(start) = self.rename_start.take().filter(|_| !keeps) {
            let store = self.client.read(cx).projects().clone();
            start.restore(&store, self.thread_id, cx);
        }
        self.stop_renaming(cx);
        window.focus(&self.view.focus_handle(cx), cx);
    }

    fn stop_renaming(&mut self, cx: &mut Context<Self>) {
        self.is_renaming = false;
        self.rename_start = None;
        self._rename_blur = None;
        cx.notify();
    }

    /// The name in the header. A shell in the folder the header starts with is called after it,
    /// which would say the same twice.
    fn shown_title(&self, cx: &App) -> SharedString {
        let store = self.client.read(cx).projects().read(cx);
        let Some(thread) = store.thread(self.thread_id) else {
            return self.title.clone();
        };
        if thread.has_custom_title || self.command.command.is_some() || self.has_agent {
            return self.title.clone();
        }
        let folder = store.terminal_folder(self.thread_id);
        let is_named_after_home = match home_project(store, thread) {
            Some(project) => {
                self.title == project.name()
                    || self.title == project.folder_name()
                    // The home folder's name is `~`.
                    || self.title.as_ref() == "~"
                        && folder.is_some_and(|folder| folder.path == project.path)
            }
            // The folder it's in stands in for a project.
            None => folder.is_some() || store.thread_folder(self.thread_id).is_some(),
        };
        if is_named_after_home {
            "Terminal".into()
        } else {
            self.title.clone()
        }
    }

    /// What the name leaves out: the command, the title a program gave its window, and where
    /// the terminal is.
    fn title_tooltip(&self, cx: &App) -> Option<SharedString> {
        let window_title = self
            .terminal
            .read(cx)
            .frame()
            .and_then(|frame| frame.title.clone())
            .filter(|title| !title.is_empty());
        let client = self.client.read(cx);
        let store = client.projects().read(cx);
        let folder = match store.terminal_folder(self.thread_id) {
            Some(folder) => folder
                .display_path
                .clone()
                .or_else(|| Some(folder.path.display().to_string())),
            None => store
                .thread_folder(self.thread_id)
                .map(|path| match client.machine() {
                    MachineId::Local => compact_path(&path),
                    MachineId::Remote(_) => path.display().to_string(),
                }),
        };
        let parts: Vec<String> = [self.command.command.clone(), window_title, folder]
            .into_iter()
            .flatten()
            .filter(|part| part.as_str() != self.title.as_ref())
            .collect();
        (!parts.is_empty()).then(|| parts.join(" · ").into())
    }

    /// The name as the trigger of the terminal's menu, or the field while it's renamed.
    fn render_title(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.is_renaming {
            return self.render_rename_input(cx);
        }
        let view = cx.weak_entity();
        let menu_view = view.clone();
        PopoverMenu::new("terminal-title-menu")
            .with_handle(self.title_menu.clone())
            .full_width(true)
            .menu(move |window, cx| {
                let view = menu_view.upgrade()?;
                Some(ContextMenu::build(window, cx, move |menu, _, cx| {
                    view.read(cx).title_items(view.downgrade(), menu, cx)
                }))
            })
            .trigger(
                TitleButton::new(self.shown_title(cx), move |window, cx| {
                    view.update(cx, |view, cx| view.start_rename(window, cx))
                        .log_err();
                })
                .icon(IconName::Terminal)
                .tooltip(self.title_tooltip(cx)),
            )
            .anchor(gpui::Anchor::TopLeft)
            .offset(gpui::point(px(0.), px(4.)))
            .into_any_element()
    }

    fn render_rename_input(&self, cx: &mut Context<Self>) -> AnyElement {
        render_rename_field(
            &self.rename_input,
            false,
            cx.listener(|this, _: &menu::Confirm, window, cx| this.end_rename(true, window, cx)),
            cx.listener(|this, _: &menu::Cancel, window, cx| this.end_rename(false, window, cx)),
            cx,
        )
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
            div().min_w_0().child(
                Label::new(status)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate(),
            ),
        )
    }

    /// Beside its name, only what applies: how its shell ended or that it couldn't
    /// start, with Restart, and what its agent CLIs changed.
    fn render_tools(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let terminal = self.terminal.read(cx);
        // While its machine is away it isn't known, and couldn't restart.
        let could_not_start = terminal.frame().is_none()
            && terminal.error().is_some()
            && self.client.read(cx).is_online();
        let has_ended = terminal.has_exited() || could_not_start;
        let restart = (!self.has_agent && has_ended).then(|| {
            div()
                .debug_selector(|| "restart-terminal".into())
                .flex_none()
                .child(
                    Button::new("restart-terminal", "Restart")
                        .label_size(LabelSize::Small)
                        .start_icon(Icon::new(IconName::RotateCw).size(IconSize::XSmall))
                        .style(ButtonStyle::Outlined)
                        .tooltip(Tooltip::text("Run Again"))
                        .on_click(cx.listener(|this, _, window, cx| this.restart(window, cx))),
                )
                .into_any_element()
        });
        let view = cx.weak_entity();
        self.render_exit(cx)
            .map(IntoElement::into_any_element)
            .into_iter()
            .chain(restart)
            .chain(render_changes_button(
                self.changes,
                self.is_diff_open && !self.is_panel_tab,
                move |_, cx| {
                    view.update(cx, |_, cx| cx.emit(TerminalThreadEvent::OpenAllChanges))
                        .ok();
                },
            ))
            .collect()
    }

    fn render_toolbar(&self, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let store = self.client.read(cx).projects().clone();
        let room = if self.is_panel_tab {
            width
        } else {
            width - TopRow::get(cx).left
        };
        let home = render_home_crumb(
            &store,
            self.thread_id,
            fits_project_name(room),
            move |project, _, cx| {
                view.update(cx, |_, cx| {
                    cx.emit(TerminalThreadEvent::NewThreadInProject(project))
                })
                .ok();
            },
            cx,
        );
        let is_header = !self.is_panel_tab;
        h_flex()
            .map(|header| match is_header {
                true => thread_header(header, "terminal-thread-header", cx),
                false => header.px_2().id("terminal-thread-header"),
            })
            .debug_selector(|| "terminal-thread-header".into())
            .size_full()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            // As an agent thread's header: the top bar's color.
            .bg(cx.theme().colors().title_bar_background)
            .children(home)
            .child(
                h_flex()
                    .flex_auto()
                    .min_w(min_title_width(room))
                    .child(self.render_title(cx)),
            )
            .children(self.render_tools(cx))
            .when(is_header, |header| header.children(render_panel_icon(cx)))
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
            .when(!self.is_panel_tab, |this| this.key_context(KEY_CONTEXT))
            .on_action(cx.listener(Self::close))
            .size_full()
            .when(!self.is_own_tab, |this| {
                let view = cx.entity();
                // What the header shows depends on the room it has.
                this.child(
                    div()
                        .w_full()
                        .h(TOOLBAR_HEIGHT)
                        .flex_none()
                        .child(container_query(move |size, _, cx| {
                            view.update(cx, |view, cx| view.render_toolbar(size.width, cx))
                        })),
                )
            })
            // Its name is on its tab, which has no room to rename in.
            .when(self.is_own_tab && self.is_renaming, |this| {
                this.child(
                    h_flex()
                        .h(TOOLBAR_HEIGHT)
                        .flex_none()
                        .px_2()
                        .border_b_1()
                        .border_color(cx.theme().colors().border)
                        .child(self.render_rename_input(cx)),
                )
            })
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
            let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
            client.update(cx, |client, cx| client.set_online_for_test(cx));
            client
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

        // Close Terminal in the menu on its name does the same: it asks while the program runs.
        let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
            let bounds = cx
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("{selector} is shown"));
            cx.simulate_click(bounds.center(), gpui::Modifiers::none());
            cx.run_until_parked();
        };
        click("thread-header-title", cx);
        click("MENU_ITEM-Close Terminal", cx);
        assert_eq!(
            cx.pending_prompt().map(|(title, _)| title),
            Some("Close “npm”?".to_string())
        );
        cx.simulate_prompt_answer("Close");
        cx.run_until_parked();
        assert_eq!(deletes(cx), 3);
        cx.update(|_, cx| set_running(None, cx));
        click("thread-header-title", cx);
        click("MENU_ITEM-Close Terminal", cx);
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

    /// A shell in its project's folder, named after it, is "Terminal" beside the project's name.
    /// One in a folder below it, and one the user named, keep their names. Renaming starts from
    /// the thread's own title, and Escape puts it back.
    #[gpui::test]
    fn the_header_names_the_project_once(cx: &mut TestAppContext) {
        let client = cx.update(|cx| {
            crate::init_for_test(cx);
            let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
            crate::machines::init_for_test(vec![client.clone()], cx);
            client
        });
        let show = |title: &str, folder: &str, is_custom: bool, cx: &mut App| {
            let thread = serde_json::from_value(serde_json::json!({
                "id": 1,
                "project_id": 1,
                "title": title,
                "has_custom_title": is_custom,
                "terminal": {},
            }))
            .expect("a terminal thread");
            let folder = projects::TerminalFolder {
                path: folder.into(),
                branch: None,
                is_repository: false,
                repository: None,
                display_path: None,
            };
            let project = projects::Project {
                share_project_skills: false,
                kept_off_skills: Vec::new(),
                id: ProjectId(1),
                path: "/work/storefront".into(),
                custom_name: None,
                icon: None,
                workspaces: Vec::new(),
                repository: None,
            };
            let store = client.read(cx).projects().clone();
            store.update(cx, |store, cx| {
                store.set_snapshot(
                    ProjectsSnapshot {
                        projects: vec![project],
                        threads: vec![thread],
                        terminal_folders: vec![(ThreadId(1), folder)],
                        ..Default::default()
                    },
                    cx,
                )
            });
        };
        cx.update(|cx| show("storefront", "/work/storefront", false, cx));
        let (view, cx) = cx.add_window_view(|_, cx| {
            let command = TerminalCommand::default();
            TerminalThreadView::new(&client, ThreadId(1), "storefront".into(), command, cx)
        });
        cx.run_until_parked();
        let title = |cx: &mut gpui::VisualTestContext| {
            view.read_with(cx, |view, cx| view.shown_title(cx).to_string())
        };
        assert_eq!(title(cx), "Terminal");
        assert!(cx.debug_bounds("thread-header-project").is_some());
        // Nothing has changed or ended.
        assert!(cx.debug_bounds("header-changes").is_none());
        assert!(cx.debug_bounds("restart-terminal").is_none());
        // Only a machine that's there can rename it.
        client.update(cx, |client, cx| client.set_online_for_test(cx));

        view.update_in(cx, |view, window, cx| {
            view.start_rename(window, cx);
            assert_eq!(view.rename_input.read(cx).text(), "storefront");
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("header-rename").is_some());
        view.update_in(cx, |view, window, cx| view.end_rename(false, window, cx));
        cx.run_until_parked();
        assert_eq!(title(cx), "Terminal");

        cx.update(|_, cx| show("storefront", "/work/storefront", true, cx));
        assert_eq!(title(cx), "storefront");
        cx.update(|_, cx| show("src", "/work/storefront/src", false, cx));
        view.update(cx, |view, cx| view.set_title("src".into(), cx));
        assert_eq!(title(cx), "src");
    }
}
