//! Workspace mode around its panes (`design/small-and-wide`, topics 18 to 22): the sidebar at
//! the left, as threads or files, the status line under everything (`status_line.rs`) and the
//! agent panel as a card over it. Threads opened here go to a pane (`spaces_view/open.rs`),
//! and the thread open in one mode is the one in focus in the next, with what was typed in it.

use gpui::{AnyElement, App, Context, Entity, Window};
use ui::prelude::*;

use super::title_bar::TITLE_BAR_HEIGHT;
use super::{MainView, Shell, ThreadView};
use crate::agent_view::{AgentView, ToggleThreadDetails};
use crate::layout_mode::LayoutMode;
use crate::machines::ThreadKey;
use crate::panel_layouts::PanelLayouts;
use crate::sidebar::ThreadsInPanes;
use crate::spaces_view::{AfterOpen, PaneItem};
use crate::thread_terminals::ThreadTerminalKey;

/// The space between the agent panel's card, the window's edge and the status line.
const CARD_GAP: Pixels = px(8.);

impl Shell {
    /// Whether threads open in panes. A phone's Workspaces page opens them on their own, as
    /// its other page does.
    pub(super) fn in_workspace(&self, cx: &App) -> bool {
        self.view(cx) == MainView::Workspaces && !self.is_phone
    }

    /// Opens a thread in a pane, or focuses the one it has.
    pub(super) fn open_in_workspace(
        &mut self,
        thread: ThreadKey,
        then: Option<AfterOpen>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.uncover_workspace();
        if self
            ._starting_draft
            .as_ref()
            .is_some_and(|(for_pane, _)| !*for_pane)
        {
            self._starting_draft = None;
        }
        self.spaces_view.update(cx, |view, cx| {
            let item = PaneItem::Thread(thread);
            match then {
                Some(then) => view.open_item_then(item, then, window, cx),
                None => view.open_item(item, window, cx),
            }
        });
        cx.notify();
    }

    /// Opens a thread's terminal in a pane, or focuses the one it has.
    pub(super) fn open_terminal_in_workspace(
        &mut self,
        terminal: ThreadTerminalKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.uncover_workspace();
        self.spaces_view.update(cx, |view, cx| {
            view.open_item(PaneItem::ThreadTerminal(terminal), window, cx)
        });
        cx.notify();
    }

    fn uncover_workspace(&mut self) {
        self.settings_page = None;
        self.usage_sheet = None;
        self.sheet_previous_focus = None;
        self.tablet_drawer_open = false;
    }

    /// Tells the sidebar which threads and terminals have panes and which pane's has the focus, before it
    /// draws. In the other modes it marks the open thread.
    pub(super) fn prepare_sidebar(&mut self, cx: &mut Context<Self>) {
        let threads = self.in_workspace(cx).then(|| {
            let spaces = self.spaces_view.read(cx);
            let mut threads = ThreadsInPanes {
                open: spaces.threads_in_panes(cx),
                open_terminals: spaces.terminals_in_panes(cx),
                ..Default::default()
            };
            match spaces.focused_item(cx) {
                Some(PaneItem::Thread(thread)) => threads.focused = Some(thread),
                Some(PaneItem::ThreadTerminal(terminal)) => {
                    threads.focused_terminal = Some(terminal)
                }
                _ => {}
            }
            threads
        });
        let is_leaving = threads.is_none() && self.sidebar.read(cx).is_in_workspace();
        let active = self.active_thread;
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.set_threads_in_panes(threads, cx);
            if is_leaving {
                sidebar.set_active_thread(active, cx);
            }
        });
    }

    /// Lights the threads and terminals in other panes on screen in the agent panel's lists, as
    /// the tabbed panel does for its tabs.
    pub(super) fn prepare_agent_panel(&mut self, cx: &mut Context<Self>) {
        if !self.in_workspace(cx) {
            return;
        }
        let spaces = self.spaces_view.read(cx);
        let Some(focused) = spaces.focused_thread(cx) else {
            return;
        };
        let beside = spaces
            .drawn_threads(cx)
            .into_iter()
            .filter(|thread| thread.machine == focused.machine && *thread != focused)
            .map(|thread| thread.thread)
            .collect();
        let terminals = spaces
            .drawn_terminals(cx)
            .into_iter()
            .filter(|terminal| terminal.thread == focused)
            .map(|terminal| terminal.number)
            .collect();
        if let Some(view) = self.pane_view(focused, cx) {
            view.update(cx, |view, cx| {
                view.set_open_beside(beside, cx);
                view.set_terminals_in_panes(terminals, cx);
            });
        }
    }

    /// The user goes to another mode, with the thread open in this one: in Workspace its pane
    /// gets the focus, or it gets one, and back from there it's the thread that was in focus.
    pub(super) fn switch_mode(
        &mut self,
        mode: LayoutMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_in_workspace = self.in_workspace(cx);
        if was_in_workspace == !mode.shows_threads() || self.is_phone {
            self.set_mode(mode, window, cx);
            return;
        }
        if was_in_workspace {
            let thread = self
                .spaces_view
                .read(cx)
                .focused_thread(cx)
                .filter(|thread| self.thread(*thread, cx).is_some());
            let Some(thread) = thread else {
                self.set_mode(mode, window, cx);
                return;
            };
            let typed = (!self.open_threads.contains_key(&thread))
                .then(|| self.pane_view(thread, cx))
                .flatten()
                .and_then(|view| view.update(cx, |view, cx| view.composer_draft(cx)));
            self.change_mode(mode, window, cx);
            self.open_thread(thread, window, cx);
            if let Some(draft) = typed
                && let Some(view) = self.agent_view(thread)
            {
                view.update(cx, |view, cx| view.take_draft(draft, cx));
            }
        } else {
            // A new thread nothing was typed in has nothing to go on with.
            let thread = self.active_thread.filter(|thread| {
                self.thread(*thread, cx).is_some()
                    && !self
                        .agent_view(*thread)
                        .is_some_and(|view| view.read(cx).is_untouched_draft(cx))
            });
            let typed = thread
                .filter(|thread| self.pane_view(*thread, cx).is_none())
                .and_then(|thread| self.agent_view(thread))
                .and_then(|view| view.update(cx, |view, cx| view.composer_draft(cx)));
            self.set_mode(mode, window, cx);
            if let Some(thread) = thread {
                self.open_in_workspace(thread, typed.map(AfterOpen::Draft), window, cx);
            }
        }
    }

    /// Back to the last of Full Screen and Side with a pane's thread open.
    pub(super) fn show_in_threads_mode(
        &mut self,
        thread: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_mode(PanelLayouts::threads_mode(cx), window, cx);
        self.open_thread(thread, window, cx);
    }

    /// What's typed in a thread goes with the user between its view in a pane and its view in
    /// the other modes, and is kept on its machine for a view made later.
    pub(super) fn carry_drafts(&self, to: MainView, cx: &mut Context<Self>) {
        let in_panes: Vec<(ThreadKey, Entity<AgentView>)> = self
            .spaces_view
            .read(cx)
            .agent_views()
            .map(|(_, thread, view)| (thread, view.clone()))
            .collect();
        for (thread, in_pane) in in_panes {
            let on_its_own = self.agent_view(thread);
            let (from, to) = match to {
                MainView::Workspaces => match on_its_own {
                    Some(view) => (view, Some(in_pane)),
                    None => continue,
                },
                MainView::Agents => (in_pane, on_its_own),
            };
            from.update(cx, |from, cx| {
                from.save_unsent_text_now(cx);
                if let Some(to) = to {
                    from.share_draft(&to, cx);
                }
            });
        }
        if to == MainView::Workspaces {
            for open in self.open_threads.values() {
                if let ThreadView::Agent(view) = &open.view {
                    view.update(cx, |view, cx| view.save_unsent_text_now(cx));
                }
            }
        }
    }

    /// A dictation ended: what it wrote in a view out of sight goes to the one of the same
    /// thread the user sees.
    pub(super) fn show_dictated_text(&self, thread: ThreadKey, cx: &mut Context<Self>) {
        let (Some(on_its_own), Some(in_pane)) =
            (self.agent_view(thread), self.pane_view(thread, cx))
        else {
            return;
        };
        let (from, to) = match self.view(cx) {
            MainView::Agents => (in_pane, on_its_own),
            MainView::Workspaces => (on_its_own, in_pane),
        };
        from.update(cx, |from, cx| from.share_draft(&to, cx));
    }

    /// The view of a thread's pane, once it has shown.
    pub(super) fn pane_view(&self, thread: ThreadKey, cx: &App) -> Option<Entity<AgentView>> {
        self.spaces_view
            .read(cx)
            .agent_views()
            .find(|(_, in_pane, _)| *in_pane == thread)
            .map(|(_, _, view)| view.clone())
    }

    /// The view the status line and the agent panel follow: the focused pane's thread's, or
    /// that of the thread its file or changes are of, if it's in a pane.
    pub(super) fn focused_agent_view(&self, cx: &App) -> Option<Entity<AgentView>> {
        self.pane_view(self.spaces_view.read(cx).focused_thread(cx)?, cx)
    }

    /// Shows or hides the agent panel over the status line. It stays as the focus moves, for
    /// the thread in focus then.
    pub(super) fn toggle_agent_card(
        &mut self,
        _: &ToggleThreadDetails,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_agent_card_open = !self.is_agent_card_open;
        cx.notify();
    }

    pub(super) fn render_workspace(
        &mut self,
        sidebar_width: Option<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shows_drawer = self.tablet_drawer_open && crate::responsive::sidebar_is_drawer(window);
        v_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                h_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .children(
                        sidebar_width.map(|width| self.render_inline_sidebar(width, window, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(self.spaces_view.clone()),
                    )
                    .children(self.render_agent_card(window, cx))
                    .when(shows_drawer, |row| row.child(self.render_drawer(cx))),
            )
            .child(self.render_status_line(window, cx))
            .into_any_element()
    }

    fn render_agent_card(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.is_agent_card_open {
            return None;
        }
        let view = self.focused_agent_view(cx)?;
        let room = window.viewport_size().height
            - TITLE_BAR_HEIGHT
            - super::status_line::STATUS_LINE_HEIGHT
            - CARD_GAP * 2.;
        let card = view.update(cx, |view, cx| {
            view.render_panel_card(room.max(px(160.)), window, cx)
        })?;
        Some(
            div()
                .debug_selector(|| "agent-card".into())
                .absolute()
                .right(CARD_GAP)
                .bottom(CARD_GAP)
                .occlude()
                .child(card)
                .into_any_element(),
        )
    }

    /// The sidebar beside the content, as wide as `width`.
    pub(super) fn render_inline_sidebar(
        &self,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_touch = crate::responsive::is_touch_layout(window);
        div()
            .debug_selector(|| "sidebar".into())
            .relative()
            .flex_none()
            .h_full()
            .w(width)
            .child(self.render_sidebar_face(cx))
            .when(!is_touch, |sidebar| {
                sidebar.child(self.render_sidebar_edge(cx))
            })
            .into_any_element()
    }

    /// The sidebar over the content, where the window has no room for it beside.
    pub(super) fn render_drawer(&self, cx: &mut Context<Self>) -> AnyElement {
        crate::sidebar_drawer::render_sidebar_drawer(
            "sidebar-drawer",
            self.render_sidebar_face(cx),
            cx.listener(|this, _, _, cx| {
                this.tablet_drawer_open = false;
                cx.notify();
            }),
        )
        .into_any_element()
    }

    /// The threads, or in Workspace the files the status line's button turned them to.
    fn render_sidebar_face(&self, cx: &mut Context<Self>) -> AnyElement {
        self.render_files_face(cx)
            .unwrap_or_else(|| self.sidebar.clone().into_any_element())
    }
}
