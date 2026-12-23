//! What opens beside or below the conversation: the thread inspector, subchats, the terminal
//! drawer, the diff panel, and files, folders and links opened in an editor or browser.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, DragMoveEvent, Entity, EntityId, Focusable, Pixels,
    WeakEntity, Window,
};
use ui::prelude::*;
use util::ResultExt as _;

use crate::app_settings::{AppSettingsStore, ThreadPanelStyle};
use crate::machines::{MachineId, ThreadKey};
use crate::open_in_editor::{self, Choices, OpenWith};
use crate::panel_layouts::{MIN_AGENT_PANEL_WIDTH, PanelLayouts, ThreadPanel};
use crate::terminal_drawer::{TerminalDrawer, TerminalDrawerEvent};
use crate::thread_inspector::{ThreadInspector, ThreadInspectorEvent, inspector_width};
use crate::{OpenInEditor, ToggleTerminalDrawer};

use super::{AgentView, AgentViewEvent, MAX_CONTENT_WIDTH, RESIZE_EDGE_SIZE};

/// The narrowest the conversation gets beside the details card: narrower, the card floats
/// over the conversation from the header's button instead.
const MIN_INSPECTOR_CONVERSATION_WIDTH: Pixels = px(560.);
/// What the conversation's column keeps clear of the card (t3code's
/// `DETAILS_CARD_CLEARANCE`).
const CARD_CLEARANCE: Pixels = px(32.);

const MIN_DRAWER_HEIGHT: Pixels = px(100.);
/// What the drawer leaves of the conversation.
const MIN_CONVERSATION_HEIGHT: Pixels = px(160.);

/// The drawer's top edge, being dragged to resize it.
pub(super) struct DraggedDrawerEdge;

/// The docked thread panel's left edge, being dragged to resize it.
pub(super) struct DraggedPanelEdge {
    /// Whose panel it is: a thread open in a tab beside this one hears the drag too.
    view: EntityId,
    /// The view as the drag found it. As the panel narrows, the tabbed panel takes the room it
    /// left, which moves the view's right edge: measured from there, the panel would narrow
    /// again with each move.
    started_in: Cell<Option<Bounds<Pixels>>>,
}

impl AgentView {
    pub(super) fn make_inspector(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let thread_id = self.thread_id;
        let inspector = cx.new(|cx| ThreadInspector::new(client, thread_id, cx));
        // The panel draws the inspector's sections, so it's drawn again as they change.
        let observation = cx.observe(&inspector, |_, _, cx| cx.notify());
        let events = cx.subscribe(&inspector, |this, _, event, cx| match event {
            ThreadInspectorEvent::OpenThread(thread) => {
                let key = ThreadKey {
                    machine: this.client.read(cx).machine(),
                    thread: *thread,
                };
                this.is_inspector_floating = false;
                this.open_thread(key, cx);
            }
            ThreadInspectorEvent::OpenSubthread {
                thread,
                other_place,
            } => {
                this.is_inspector_floating = false;
                this.open_subthread(*thread, *other_place, cx);
            }
            ThreadInspectorEvent::StopSubthread(thread) => this.stop_subthread(*thread, cx),
            ThreadInspectorEvent::OpenChangesAgainstBase => {
                cx.emit(AgentViewEvent::OpenChangesAgainstBase)
            }
        });
        self._inspector_events = vec![observation, events];
        self.inspector = Some(inspector);
    }

    /// The header's details button: shows or hides the panel, or where there's no room for it
    /// beside the conversation, floats it over the conversation.
    pub(super) fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        if self.is_inspector_inline() {
            self.is_inspector_open = !self.is_inspector_open;
            self.is_inspector_floating = false;
        } else {
            self.is_inspector_floating = !self.is_inspector_floating;
        }
        cx.notify();
    }

    /// Where the window has no room for the panel and what's open beside the thread, the shell
    /// takes it from the conversation's side: the header's button then floats it over the
    /// conversation (`design/small-and-wide`, topic 24 C).
    pub(crate) fn set_undocked(&mut self, is_undocked: bool) {
        if self.is_panel_undocked == is_undocked {
            return;
        }
        // It goes from the conversation's side, not to its card there and then. One that
        // floated already, in a narrow view, stays as it is.
        if is_undocked && self.is_inspector_inline() {
            self.is_inspector_floating = false;
        }
        self.is_panel_undocked = is_undocked;
    }

    /// Whether the view is wide enough for the panel beside a conversation of at least
    /// `MIN_INSPECTOR_CONVERSATION_WIDTH`.
    /// Docked, the panel narrows to its minimum before it hides (`design/panels`, topic 4 B).
    /// As a card, it's whether the conversation keeps that width clear of the card.
    pub(super) fn is_inspector_inline(&self) -> bool {
        let beside = if self.is_panel_card {
            card_room(self.rem_size)
        } else {
            MIN_AGENT_PANEL_WIDTH
        };
        !self.is_panel_undocked && !self.is_narrower_than(MIN_INSPECTOR_CONVERSATION_WIDTH + beside)
    }

    /// What the panel takes beside the conversation until it's dragged, docked or as a card,
    /// or none for a thread without one. Also while it's hidden, so showing it moves nothing
    /// else.
    pub(crate) fn panel_room(&self, window: &Window, cx: &App) -> Option<Pixels> {
        if !self.has_own_panel() {
            return None;
        }
        let style = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .thread_panel;
        Some(match style {
            ThreadPanelStyle::Docked => inspector_width(window.rem_size()),
            ThreadPanelStyle::Card => card_room(window.rem_size()),
        })
    }

    /// The docked panel's width as set: dragged, or its default for the text size.
    fn set_panel_width(&self, cx: &App) -> Pixels {
        PanelLayouts::width(self.thread_key(cx), ThreadPanel::Agent, cx)
            .unwrap_or_else(|| inspector_width(self.rem_size))
    }

    /// The docked panel's width as it draws: as set, narrowed toward its minimum where the
    /// conversation would be under its own.
    pub(super) fn docked_width(&self, cx: &App) -> Pixels {
        let set = self.set_panel_width(cx);
        if self.view_width <= px(0.) {
            return set;
        }
        (self.view_width - MIN_INSPECTOR_CONVERSATION_WIDTH)
            .min(set)
            .max(MIN_AGENT_PANEL_WIDTH)
    }

    /// The docked panel's width as set, when the view docks it, for the shell to fit the
    /// window's panels around. Also while the shell undocks it, which is the shell's to count
    /// in: it measures before it tells the view.
    pub(crate) fn docked_panel_width(&self, cx: &App) -> Option<Pixels> {
        let docks = self.has_own_panel()
            && self.is_inspector_open
            && !self.drawer_full_screen
            && AppSettingsStore::global(cx)
                .read(cx)
                .settings()
                .thread_panel
                == ThreadPanelStyle::Docked;
        docks.then(|| self.set_panel_width(cx))
    }

    /// The panel's left edge follows the pointer, from its minimum up to what leaves the
    /// conversation its own (`design/panels`, topic 3 A).
    pub(super) fn drag_panel_edge(
        &mut self,
        event: &DragMoveEvent<DraggedPanelEdge>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dragged = event.drag(cx);
        if dragged.view != cx.entity_id() {
            return;
        }
        let view = dragged.started_in.get().unwrap_or(event.bounds);
        dragged.started_in.set(Some(view));
        let most = (view.size.width - MIN_INSPECTOR_CONVERSATION_WIDTH).max(MIN_AGENT_PANEL_WIDTH);
        let width = (view.right() - event.event.position.x)
            .clamp(MIN_AGENT_PANEL_WIDTH, most)
            .round();
        if width != self.docked_width(cx) {
            PanelLayouts::set_width(self.thread_key(cx), ThreadPanel::Agent, Some(width), cx);
            cx.notify();
        }
    }

    /// The 6 px strip over the docked panel's left border: dragging sets its width, a
    /// double-click puts it back.
    pub(super) fn render_panel_edge(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("thread-panel-resize-edge")
            .debug_selector(|| "thread-panel-resize-edge".into())
            .absolute()
            .left(-RESIZE_EDGE_SIZE / 2.)
            .top_0()
            .h_full()
            .w(RESIZE_EDGE_SIZE)
            .cursor_col_resize()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    PanelLayouts::set_width(this.thread_key(cx), ThreadPanel::Agent, None, cx);
                    cx.notify();
                }
            }))
            .on_drag(
                DraggedPanelEdge {
                    view: cx.entity_id(),
                    started_in: Cell::new(None),
                },
                |_, _, _, cx| cx.new(|_| gpui::Empty),
            )
    }

    /// How far the conversation's column moves in from the right to stay [`CARD_CLEARANCE`]
    /// clear of the card: none while the centered column already is.
    pub(super) fn card_clearance(&self, window: &Window) -> Pixels {
        card_clearance(
            self.view_width,
            MAX_CONTENT_WIDTH,
            card_room(window.rem_size()),
        )
    }

    /// Whether the panel shows, beside the conversation or over it.
    pub(super) fn shows_inspector(&self) -> bool {
        self.has_own_panel()
            && if self.is_inspector_inline() {
                self.is_inspector_open
            } else {
                self.is_inspector_floating
            }
    }

    /// Subchats open beside a top-level thread with a conversation: not beside a subthread or
    /// another subchat, a draft, or an archived thread.
    pub(super) fn can_start_subchat(&self, cx: &App) -> bool {
        self.inspector.is_some()
            && self.parent(cx).is_none()
            && !self.is_archived
            && !self.is_draft(cx)
    }

    /// Starts a subchat beside this thread (t3code's side chat), which opens full screen.
    pub(super) fn start_subchat(&mut self, cx: &mut Context<Self>) {
        if let Some(inspector) = &self.inspector {
            inspector.update(cx, |inspector, cx| inspector.new_subchat(None, cx));
        }
    }

    /// Whether the thread draws its panel itself. In a pane of a workspace the shell draws it,
    /// over the status line, for the pane in focus.
    pub(super) fn has_own_panel(&self) -> bool {
        self.inspector.is_some() && !self.is_in_pane
    }

    pub fn show_in_pane(&mut self, cx: &mut Context<Self>) {
        self.is_in_pane = true;
        cx.notify();
    }

    pub fn set_archived(&mut self, is_archived: bool, cx: &mut Context<Self>) {
        if self.is_archived != is_archived {
            self.is_archived = is_archived;
            cx.notify();
        }
    }

    pub(crate) fn set_tabbed_panel(&mut self, tabbed_panel: Option<bool>, cx: &mut Context<Self>) {
        if self.tabbed_panel != tabbed_panel {
            self.tabbed_panel = tabbed_panel;
            cx.notify();
        }
    }

    /// The threads that show beside this one in the tabbed panel: their rows in the thread
    /// panel are lit.
    pub(crate) fn set_open_beside(
        &mut self,
        threads: HashSet<projects::ThreadId>,
        cx: &mut Context<Self>,
    ) {
        if let Some(inspector) = &self.inspector {
            inspector.update(cx, |inspector, cx| inspector.set_open_beside(threads, cx));
        }
    }

    pub fn set_diff_open(&mut self, is_diff_open: bool, cx: &mut Context<Self>) {
        if self.is_diff_open != is_diff_open {
            self.is_diff_open = is_diff_open;
            cx.notify();
        }
    }

    /// Opens the thread's terminal under it and focuses it, or closes it.
    pub fn toggle_terminal_drawer(
        &mut self,
        _: &ToggleTerminalDrawer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A chat's folder, where its terminals would run, is never shown.
        if self.is_chat(cx) && !self.is_drawer_open {
            return;
        }
        // In the tabbed panel, ⌘J is its tab's.
        if self.is_terminal_in_panel {
            cx.emit(AgentViewEvent::ToggleTerminalTab);
            return;
        }
        if self.is_drawer_open {
            self.is_drawer_open = false;
            self.drawer_full_screen = false;
            window.focus(&self.focus_handle(cx), cx);
        } else {
            let drawer = self.ensure_drawer(cx);
            self.is_drawer_open = true;
            window.focus(&drawer.focus_handle(cx), cx);
        }
        let is_full_screen = self.drawer_full_screen;
        if let Some((drawer, _)) = &self.drawer {
            drawer.update(cx, |drawer, cx| drawer.set_full_screen(is_full_screen, cx));
        }
        cx.notify();
    }

    /// Whether ⌘J acts on the drawer under the thread, rather than on its tab in the panel. A
    /// chat has none.
    pub(crate) fn can_toggle_drawer(&self, cx: &App) -> bool {
        !self.is_terminal_in_panel && !self.is_chat(cx)
    }

    /// Focuses the drawer when it's open. Returns whether it was.
    pub(crate) fn focus_open_drawer(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((drawer, _)) = self.drawer.as_ref().filter(|_| self.is_drawer_open) else {
            return false;
        };
        window.focus(&drawer.focus_handle(cx), cx);
        true
    }

    /// The thread's terminals, made the first time they're asked for.
    pub(super) fn ensure_drawer(&mut self, cx: &mut Context<Self>) -> Entity<TerminalDrawer> {
        if let Some((drawer, _)) = &self.drawer {
            return drawer.clone();
        }
        let client = self.client.clone();
        let thread_id = self.thread_id;
        let drawer = cx.new(|cx| TerminalDrawer::new(client, thread_id, cx));
        let events = cx.subscribe(&drawer, |this, drawer, event, cx| match event {
            // As a tab, its Full Screen is the panel's.
            TerminalDrawerEvent::ToggleFullScreen if this.is_terminal_in_panel => {
                cx.emit(AgentViewEvent::TerminalTabFullScreen)
            }
            TerminalDrawerEvent::ToggleFullScreen => {
                this.drawer_full_screen = !this.drawer_full_screen;
                let is_full_screen = this.drawer_full_screen;
                drawer.update(cx, |drawer, cx| drawer.set_full_screen(is_full_screen, cx));
                cx.notify();
            }
            // Its last terminal closed, so the drawer, or its tab, does too.
            TerminalDrawerEvent::Empty => {
                this.drawer = None;
                this.is_drawer_open = false;
                this.drawer_full_screen = false;
                if this.is_terminal_in_panel {
                    cx.emit(AgentViewEvent::TerminalTabClosed);
                } else {
                    this.ended_drawer_focus = Some(drawer.focus_handle(cx));
                }
                cx.notify();
            }
        });
        self.drawer = Some((drawer.clone(), events));
        drawer
    }

    /// The drawer's shells all end, as their `exit` has them.
    #[cfg(test)]
    pub(crate) fn end_drawer_for_test(&mut self, cx: &mut Context<Self>) {
        if let Some((drawer, _)) = &self.drawer {
            drawer.update(cx, |drawer, cx| drawer.end_for_test(cx));
        }
    }

    /// Gives the composer the focus that went with the drawer's last terminal, where no key
    /// would reach the app.
    pub(super) fn refocus_after_drawer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .ended_drawer_focus
            .take()
            .is_some_and(|focus| focus.is_focused(window))
        {
            window.focus(&self.focus_handle(cx), cx);
        }
    }

    /// The thread's terminals as a tab of the tabbed panel (`design/panels`, topic 6 F): the
    /// drawer moves into the panel, and ⌘J goes to its tab there, until the tab closes and
    /// the drawer is under the conversation again, closed. In Full Screen it's always the
    /// shell's, which shows it in the thread's place, `is_open` or not.
    pub(crate) fn set_terminal_in_panel(
        &mut self,
        in_panel: bool,
        is_open: bool,
        cx: &mut Context<Self>,
    ) {
        if in_panel && is_open {
            self.ensure_drawer(cx);
        }
        if self.is_terminal_in_panel == in_panel {
            return;
        }
        self.is_terminal_in_panel = in_panel;
        self.is_drawer_open = false;
        self.drawer_full_screen = false;
        if let Some((drawer, _)) = &self.drawer {
            drawer.update(cx, |drawer, cx| {
                drawer.set_in_panel(in_panel, cx);
                drawer.set_full_screen(false, cx)
            });
        }
        cx.notify();
    }

    /// How the panel draws the Terminal tab: whether it shows, and full screen, which the
    /// drawer's own button then leaves. In the thread's place, in Full Screen, the terminals
    /// are listed beside the one that shows, so it has no strip of tabs.
    pub(crate) fn set_terminal_tab(
        &mut self,
        is_shown: bool,
        is_full_screen: bool,
        is_in_place: bool,
        cx: &mut Context<Self>,
    ) {
        if self.is_terminal_tab_shown != is_shown {
            self.is_terminal_tab_shown = is_shown;
            cx.notify();
        }
        if self.is_terminal_in_panel
            && let Some((drawer, _)) = &self.drawer
        {
            drawer.update(cx, |drawer, cx| {
                drawer.set_full_screen(is_full_screen, cx);
                drawer.set_in_place(is_in_place, cx);
            });
        }
    }

    /// The terminals the panel's Terminal tab shows.
    pub(crate) fn terminal_drawer(&self) -> Option<Entity<TerminalDrawer>> {
        self.drawer
            .as_ref()
            .filter(|_| self.is_terminal_in_panel)
            .map(|(drawer, _)| drawer.clone())
    }

    /// The thread's folder and its machine, which Open in Editor opens. A chat's folder is
    /// never shown, so it has none.
    pub(super) fn editor_target(&self, cx: &App) -> Option<(MachineId, PathBuf)> {
        if self.is_chat(cx) {
            return None;
        }
        let store = self.store.read(cx);
        Some((store.machine(), store.thread_folder(self.thread_id)?))
    }

    /// Cmd-Shift-O: the thread's folder in the editor last used, else the first found.
    pub fn open_in_editor(&mut self, _: &OpenInEditor, _: &mut Window, cx: &mut Context<Self>) {
        let Some((machine, _)) = self.editor_target(cx) else {
            return;
        };
        if let Some(editor) = Choices::of(machine, cx).preferred() {
            self.open_folder_in(editor, cx);
        }
    }

    fn open_folder_in(
        &mut self,
        editor: &'static agentz_protocol::editors::Editor,
        cx: &mut Context<Self>,
    ) {
        let Some((machine, folder)) = self.editor_target(cx) else {
            return;
        };
        self.open_path_in(machine, &folder, editor, None, cx);
    }

    fn open_path_in(
        &mut self,
        machine: MachineId,
        path: &Path,
        editor: &'static agentz_protocol::editors::Editor,
        line: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        self.continue_error = None;
        let opened = open_in_editor::open(machine, path, editor, line, cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = opened.await {
                this.update(cx, |this, cx| {
                    this.continue_error =
                        Some(format!("Couldn't open in {}: {error:#}", editor.label).into());
                    cx.notify();
                })
                .log_err();
            }
        })
        .detach();
        cx.notify();
    }

    /// A link in a message. A file on this machine opens in its OS default app; a file on
    /// another machine opens in the editor Open in Editor opens, at its line; in a browser, a
    /// machine's file opens as `machine_files` opens it. Anything else goes to the OS.
    pub(super) fn open_link(&mut self, url: &str, cx: &mut Context<Self>) {
        // A secret's chip names its file, which it never opens: the value stays out of sight.
        if agentz_protocol::parse_secret_uri(url).is_some() {
            return;
        }
        let store = self.store.read(cx);
        let machine = store.machine();
        let folder = store.thread_folder(self.thread_id);
        let Some(link) = open_in_editor::FileLink::parse(url, folder.as_deref()) else {
            cx.open_url(url);
            return;
        };
        // Beside the thread, a file opens as a tab of the tabbed panel (`design/panels`, topic
        // 6 E), as does one from a thread in a tab there. A workspace pane has no panel, and a
        // folder no viewer.
        if (!self.is_in_pane || self.is_panel_tab) && !url.trim_end().ends_with('/') {
            cx.emit(AgentViewEvent::OpenFile {
                path: link.path,
                line: link.line,
            });
            return;
        }
        let choices = Choices::of(machine, cx);
        if !choices.is_remote() {
            self.continue_error = None;
            let opened = crate::machine_files::open(machine, &link.path, cx);
            let path = link.path.clone();
            cx.spawn(async move |this, cx| {
                if let Err(error) = opened.await {
                    this.update(cx, |this, cx| {
                        this.continue_error =
                            Some(format!("Couldn't open {}: {error:#}", path.display()).into());
                        cx.notify();
                    })
                    .log_err();
                }
            })
            .detach();
            return;
        }
        match choices.preferred() {
            Some(editor) => self.open_path_in(machine, &link.path, editor, link.line, cx),
            None => {
                self.continue_error = Some(
                    format!(
                        "Couldn't open {}: no editor here opens files on another machine",
                        link.path.display()
                    )
                    .into(),
                );
                cx.notify();
            }
        }
    }

    /// The drawer's height as it draws: as set, shorter in a view that has shrunk since, so the
    /// conversation and its composer keep the room a drag leaves them.
    fn drawn_drawer_height(&self) -> Pixels {
        if self.view_height <= px(0.) {
            return self.drawer_height;
        }
        fit_drawer(self.drawer_height, self.view_height)
    }

    /// The drawer's top edge follows the pointer.
    pub(super) fn drag_drawer_edge(
        &mut self,
        event: &DragMoveEvent<DraggedDrawerEdge>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let height = fit_drawer(
            event.bounds.bottom() - event.event.position.y,
            event.bounds.size.height,
        );
        // Unmoved, it may be drawn shorter than set, which it keeps.
        if height != self.drawn_drawer_height() {
            self.drawer_height = height;
            cx.notify();
        }
    }

    /// The drawer under the conversation, or filling the thread's area.
    pub(super) fn render_drawer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (drawer, _) = self
            .drawer
            .as_ref()
            .filter(|_| self.is_drawer_open && !self.is_terminal_in_panel)?;
        let colors = cx.theme().colors();
        let is_full_screen = self.drawer_full_screen;
        // The top edge drags to resize, as t3code's does.
        let resize_edge = div()
            .id("drawer-resize-edge")
            .debug_selector(|| "drawer-resize-edge".into())
            .absolute()
            .top(-RESIZE_EDGE_SIZE / 2.)
            .left_0()
            .w_full()
            .h(RESIZE_EDGE_SIZE)
            .cursor_row_resize()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_drag(DraggedDrawerEdge, |_, _, _, cx| cx.new(|_| gpui::Empty));
        Some(
            div()
                .debug_selector(|| "terminal-drawer".into())
                .relative()
                .map(|this| {
                    if is_full_screen {
                        this.flex_1().min_h_0()
                    } else {
                        this.h(self.drawn_drawer_height()).flex_none()
                    }
                })
                .border_t_1()
                .border_color(colors.border)
                .child(drawer.clone())
                .when(!is_full_screen, |this| this.child(resize_edge))
                .into_any_element(),
        )
    }

    pub fn set_title(&mut self, title: SharedString, cx: &mut Context<Self>) {
        if self.title != title {
            self.title = title;
            cx.notify();
        }
    }
}

/// The height a drawer set to `height` gets in a view `view` tall.
fn fit_drawer(height: Pixels, view: Pixels) -> Pixels {
    height
        .min(view - MIN_CONVERSATION_HEIGHT)
        .max(MIN_DRAWER_HEIGHT)
}

/// What Open in Editor's button and menu start: the view opens its thread's folder in the
/// editor picked.
pub(super) fn open_with(view: WeakEntity<AgentView>) -> OpenWith {
    Rc::new(move |editor, _, cx| {
        view.update(cx, |view, cx| view.open_folder_in(editor, cx))
            .log_err();
    })
}

/// The card's width with its gap from the view's edge and the clearance the conversation keeps
/// from it.
fn card_room(rem_size: Pixels) -> Pixels {
    inspector_width(rem_size) + crate::thread_inspector::INSPECTOR_GAP + CARD_CLEARANCE
}

/// The right padding that keeps a column of at most `column` px, centered in `view`, `room`
/// px from the right edge: a centered column already that far in needs none; one that would
/// come closer moves left, and narrows once it meets the left edge.
pub(super) fn card_clearance(view: Pixels, column: Pixels, room: Pixels) -> Pixels {
    (room * 2. - view + column).clamp(px(0.), room)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_column_moves_only_as_far_as_the_card_needs() {
        let room = px(324.);
        // Wide: the centered 736 px column is 400 px from the edge already.
        assert_eq!(card_clearance(px(1536.), px(736.), room), px(0.));
        // Narrower: it moves left just enough.
        assert_eq!(card_clearance(px(1300.), px(736.), room), px(84.));
        // Narrower still: it meets the left edge and narrows, all of the room kept clear.
        assert_eq!(card_clearance(px(900.), px(736.), room), room);
    }
}
