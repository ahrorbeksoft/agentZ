//! A thread's terminals: t3code's terminal drawer (`ThreadTerminalDrawer.tsx`) with Zed's
//! terminal panel's tabs in place of its groups and splits, as picked in
//! `design/thread-terminals/`. A strip across the top has a tab for each shell, named by what
//! runs in it, then New Terminal and Full Screen; one shell shows at a time. The server keeps the
//! terminals running and lists them (`thread_terminals.rs`), and the tabs follow its list: one
//! started or closed on another device, in the agent panel or in the sidebar comes and goes
//! here too.
//!
//! In the tabbed panel (`design/small-and-wide`, topic 8 A) it's only the terminal, on the
//! panel's own background: the panel's tab names what runs, and the strip shows once there are
//! several shells to pick from.

mod list;

use std::collections::BTreeSet;

use agentz_protocol::Request;
use agentz_protocol::terminal::TerminalKey;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, ScrollHandle, Subscription, Window,
};
use projects::ThreadId;
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use crate::followed_tab::FollowedTab;
use crate::server_client::ServerClient;
use crate::terminal_element::{TerminalMetrics, TerminalMode};
use crate::terminal_entity::Terminal;
use crate::terminal_view::TerminalView;
use crate::thread_terminals::{self, ListedTerminals, ThreadTerminal};

/// The strip's height, as in the design's mock.
const STRIP_HEIGHT: Pixels = px(30.);
/// Past this a tab's name is cut short: a long command line would push the others away.
const MAX_TAB_NAME_WIDTH: Pixels = px(160.);
/// Around a terminal in the panel, as in the design's mock.
const PANEL_MARGIN_X: Pixels = px(16.);
const PANEL_MARGIN_Y: Pixels = px(10.);

pub enum TerminalDrawerEvent {
    ToggleFullScreen,
    /// Its last terminal closed.
    Empty,
}

struct DrawerTerminal {
    number: u32,
    view: Entity<TerminalView>,
}

pub struct TerminalDrawer {
    client: Entity<ServerClient>,
    thread_id: ThreadId,
    /// By number.
    terminals: Vec<DrawerTerminal>,
    active: u32,
    listed: ListedTerminals<u32>,
    /// Those closed here that the server still lists.
    closing: BTreeSet<u32>,
    /// How many were asked for and haven't come yet.
    starting: usize,
    /// The shell in front takes the focus as it's drawn.
    takes_focus: bool,
    is_hidden: bool,
    is_full_screen: bool,
    /// In the thread's place, with its shells listed beside it rather than in the strip.
    is_in_place: bool,
    /// The tabbed panel's Terminal tab has it, rather than the thread, under the conversation.
    is_in_panel: bool,
    tab_scroll: ScrollHandle,
    shown_tab: FollowedTab<u32>,
    /// What holds the focus while there's no shell to: before the first one is known, and as
    /// the shell in front closes, whose own handle this then is. The next shell takes it over.
    interim_focus: FocusHandle,
    /// The shells, and what runs in each, which the server reports in the projects.
    _listed: Subscription,
}

impl EventEmitter<TerminalDrawerEvent> for TerminalDrawer {}

impl Focusable for TerminalDrawer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.terminal(self.active) {
            Some(terminal) => terminal.view.focus_handle(cx),
            None => self.interim_focus.clone(),
        }
    }
}

impl TerminalDrawer {
    /// Opens with the thread's terminals running on the server, or a first shell when none
    /// runs.
    pub fn new(client: Entity<ServerClient>, thread_id: ThreadId, cx: &mut Context<Self>) -> Self {
        let projects = client.read(cx).projects().clone();
        let mut this = Self {
            client,
            thread_id,
            terminals: Vec::new(),
            active: 1,
            listed: ListedTerminals::default(),
            closing: BTreeSet::new(),
            starting: 0,
            takes_focus: false,
            is_hidden: false,
            is_full_screen: false,
            is_in_place: false,
            is_in_panel: false,
            tab_scroll: ScrollHandle::new(),
            shown_tab: FollowedTab::default(),
            interim_focus: cx.focus_handle(),
            _listed: cx.observe(&projects, |this, _, cx| this.follow_list(cx)),
        };
        this.follow_list(cx);
        if this.terminals.is_empty() {
            // The server starts it as it's asked for its screen.
            this.add_view(1, cx);
        }
        this
    }

    /// Takes in the shells the server lists now, and drops those that ended.
    fn follow_list(&mut self, cx: &mut Context<Self>) {
        let client = self.client.read(cx);
        let listed: BTreeSet<u32> = client
            .projects()
            .read(cx)
            .drawer_terminals(self.thread_id)
            .map(|(number, _)| number)
            .collect();
        let ended = self.listed.update(client, listed.clone());
        self.closing.retain(|number| listed.contains(number));
        for number in listed
            .difference(&self.closing)
            .copied()
            .collect::<Vec<_>>()
        {
            self.add_view(number, cx);
        }
        // After those that came, or the drawer would close as empty in between.
        for number in ended {
            self.remove_view(number, cx);
        }
        cx.notify();
    }

    fn terminal(&self, number: u32) -> Option<&DrawerTerminal> {
        self.terminals
            .iter()
            .find(|terminal| terminal.number == number)
    }

    /// Its thread's view is kept hidden, or shown again: hidden terminals stop streaming.
    pub fn set_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        self.is_hidden = hidden;
        for terminal in &self.terminals {
            terminal
                .view
                .update(cx, |view, cx| view.set_hidden(hidden, cx));
        }
    }

    #[cfg(test)]
    pub(crate) fn is_full_screen(&self) -> bool {
        self.is_full_screen
    }

    #[cfg(test)]
    pub(crate) fn end_for_test(&mut self, cx: &mut Context<Self>) {
        while let Some(terminal) = self.terminals.first() {
            self.close_terminal(terminal.number, cx);
        }
    }

    pub fn set_full_screen(&mut self, is_full_screen: bool, cx: &mut Context<Self>) {
        if self.is_full_screen != is_full_screen {
            self.is_full_screen = is_full_screen;
            cx.notify();
        }
    }

    pub fn set_in_panel(&mut self, is_in_panel: bool, cx: &mut Context<Self>) {
        if self.is_in_panel == is_in_panel {
            return;
        }
        self.is_in_panel = is_in_panel;
        for terminal in &self.terminals {
            terminal
                .view
                .update(cx, |view, cx| view.set_on_panel(is_in_panel, cx));
        }
        cx.notify();
    }

    /// Adds a tab for the shell, unless it has one. The first to come shows.
    fn add_view(&mut self, number: u32, cx: &mut Context<Self>) {
        let position = self
            .terminals
            .partition_point(|terminal| terminal.number < number);
        if self
            .terminals
            .get(position)
            .is_some_and(|terminal| terminal.number == number)
        {
            return;
        }
        let key = TerminalKey::drawer(self.thread_id, number);
        let terminal = Terminal::shared(&self.client, key, cx);
        let (is_in_panel, is_hidden) = (self.is_in_panel, self.is_hidden);
        let view = cx.new(|cx| {
            let mut view = TerminalView::new(terminal, TerminalMode::Scrollable, cx);
            view.set_on_panel(is_in_panel, cx);
            view.set_hidden(is_hidden, cx);
            view
        });
        if self.terminals.is_empty() {
            self.active = number;
        }
        self.terminals
            .insert(position, DrawerTerminal { number, view });
        cx.notify();
    }

    /// Drops the shell's tab. The next one along shows, as in t3code.
    fn remove_view(&mut self, number: u32, cx: &mut Context<Self>) {
        let Some(position) = self
            .terminals
            .iter()
            .position(|terminal| terminal.number == number)
        else {
            return;
        };
        let removed = self.terminals.remove(position);
        if self.active == number {
            self.interim_focus = removed.view.focus_handle(cx);
            let next = position.min(self.terminals.len().saturating_sub(1));
            if let Some(terminal) = self.terminals.get(next) {
                self.active = terminal.number;
            }
        }
        self.emit_if_empty(cx);
        cx.notify();
    }

    fn emit_if_empty(&self, cx: &mut Context<Self>) {
        if self.terminals.is_empty() && self.starting == 0 {
            cx.emit(TerminalDrawerEvent::Empty);
        }
    }

    /// Starts another shell in the thread's folder and shows it, focused.
    pub(crate) fn new_terminal(&mut self, cx: &mut Context<Self>) {
        self.starting += 1;
        let started = thread_terminals::start_terminal(&self.client, self.thread_id, cx);
        cx.spawn(async move |this, cx| {
            let number = started.await.log_err();
            this.update(cx, |this, cx| {
                this.starting -= 1;
                if let Some(number) = number {
                    this.closing.remove(&number);
                    this.add_view(number, cx);
                    this.show(number, cx);
                }
                this.emit_if_empty(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Shows the shell, focused, for a click outside the drawer.
    pub(crate) fn show(&mut self, number: u32, cx: &mut Context<Self>) {
        if self.terminal(number).is_some() {
            self.active = number;
            self.focus_when_drawn(cx);
        }
    }

    /// Focuses the shell in front once it's drawn, for what opens the drawer without a window.
    pub(crate) fn focus_when_drawn(&mut self, cx: &mut Context<Self>) {
        self.takes_focus = true;
        cx.notify();
    }

    /// The number of the shell in front.
    pub(crate) fn active(&self) -> u32 {
        self.active
    }

    /// The shell and what runs in it, as the server reports it.
    fn listed_terminal(&self, number: u32, cx: &App) -> ThreadTerminal {
        let store = self.client.read(cx).projects().read(cx);
        thread_terminals::thread_terminal(store, self.thread_id, number)
    }

    /// × ends an idle shell at once, and asks first while a program runs in it.
    pub(crate) fn request_close(
        &mut self,
        number: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(program) = self.listed_terminal(number, cx).program else {
            self.close_terminal(number, cx);
            return;
        };
        let answer = thread_terminals::ask_to_close(&program, window, cx);
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                this.update(cx, |this, cx| this.close_terminal(number, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Close Terminal in the panel's tab's menu, where one shell has no strip with a ×.
    pub(crate) fn request_close_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.request_close(self.active, window, cx);
    }

    /// Ends the terminal on the server. Its tab goes at once, before the server's list says so.
    fn close_terminal(&mut self, number: u32, cx: &mut Context<Self>) {
        if self.terminal(number).is_none() {
            return;
        }
        self.client.read(cx).send(
            Request::CloseTerminal(TerminalKey::drawer(self.thread_id, number)),
            cx,
        );
        if self.listed.contains(&number) {
            self.closing.insert(number);
        }
        self.remove_view(number, cx);
    }

    fn activate(&mut self, number: u32, window: &mut Window, cx: &mut Context<Self>) {
        if self.terminal(number).is_some() {
            self.active = number;
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    fn focus_active(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(terminal) = self.terminal(self.active) {
            window.focus(&terminal.view.focus_handle(cx), cx);
        }
    }

    /// A shell's tab: the terminal icon, what runs in it (as a workspace pane names it), and
    /// its ×, which shows on the tab in front and under the mouse, as Zed's do.
    fn render_tab(&self, number: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let is_active = number == self.active;
        let color = if is_active {
            Color::Default
        } else {
            Color::Muted
        };
        let name = self.listed_terminal(number, cx).name();
        let group = SharedString::from(format!("drawer-tab-{number}"));
        h_flex()
            .id(("drawer-tab", number as usize))
            .debug_selector(|| format!("drawer-tab-{number}"))
            .group(group.clone())
            .h_full()
            .flex_none()
            .pl_2p5()
            .pr_1()
            .gap_1p5()
            .border_r_1()
            .border_color(colors.border)
            .map(|tab| {
                if is_active {
                    tab.bg(self.background(cx))
                } else {
                    tab.border_b_1()
                        .cursor_pointer()
                        .hover(|tab| tab.bg(colors.ghost_element_hover))
                }
            })
            .child(
                Icon::new(IconName::Terminal)
                    .size(IconSize::XSmall)
                    .color(color),
            )
            .child(
                div().max_w(MAX_TAB_NAME_WIDTH).child(
                    Label::new(name)
                        .size(LabelSize::Small)
                        .color(color)
                        .truncate(),
                ),
            )
            .child(
                div()
                    .when(!is_active, |close| close.visible_on_hover(group))
                    .child(
                        IconButton::new(("drawer-close-tab", number as usize), IconName::Close)
                            .icon_size(IconSize::XSmall)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text("Close Terminal"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.request_close(number, window, cx)
                            })),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.activate(number, window, cx)))
    }

    /// Zed's terminal panel's strip: the tabs, then New Terminal and Full Screen at its end.
    fn render_strip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = self
            .terminals
            .iter()
            .map(|terminal| self.render_tab(terminal.number, cx).into_any_element())
            .collect::<Vec<_>>();
        let colors = cx.theme().colors();
        h_flex()
            .h(STRIP_HEIGHT)
            .flex_none()
            .w_full()
            .bg(colors.panel_background)
            .child(
                h_flex()
                    .id("drawer-tabs")
                    .h_full()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(&self.tab_scroll)
                    .children(tabs),
            )
            // The tab in front has no bottom border, so it runs into its shell.
            .child(
                h_flex()
                    .flex_1()
                    .h_full()
                    .justify_end()
                    .gap_0p5()
                    .px_1p5()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        IconButton::new("drawer-new-terminal", IconName::Plus)
                            .icon_size(IconSize::XSmall)
                            .tooltip(Tooltip::text("New Terminal"))
                            .on_click(cx.listener(|this, _, _, cx| this.new_terminal(cx))),
                    )
                    // The panel's bar, right above, has its own.
                    .when(!self.is_in_panel, |buttons| {
                        buttons.child(
                            IconButton::new(
                                "drawer-full-screen",
                                if self.is_full_screen {
                                    IconName::Minimize
                                } else {
                                    IconName::Maximize
                                },
                            )
                            .icon_size(IconSize::XSmall)
                            .tooltip(Tooltip::text(if self.is_full_screen {
                                "Exit Full Screen"
                            } else {
                                "Full Screen"
                            }))
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(TerminalDrawerEvent::ToggleFullScreen)
                            })),
                        )
                    }),
            )
    }

    /// Under the conversation always, in the tabbed panel only with several shells to pick
    /// from, and never in the thread's place, which lists them beside.
    fn has_strip(&self) -> bool {
        !self.is_in_place && (!self.is_in_panel || self.terminals.len() > 1)
    }

    fn background(&self, cx: &App) -> gpui::Hsla {
        let colors = cx.theme().colors();
        if self.is_in_panel {
            colors.editor_background
        } else {
            colors.terminal_background
        }
    }
}

impl Render for TerminalDrawer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(index) = self
            .terminals
            .iter()
            .position(|terminal| terminal.number == self.active)
        {
            self.shown_tab.follow(&self.tab_scroll, self.active, index);
        }
        if self.interim_focus.is_focused(window)
            || (std::mem::take(&mut self.takes_focus) && !self.terminals.is_empty())
        {
            self.focus_active(window, cx);
        }
        let active = self
            .terminal(self.active)
            .map(|terminal| (terminal.number, terminal.view.clone()));
        // A terminal starts a cell in from its left side by itself.
        let margin_left = self
            .is_in_panel
            .then(|| (PANEL_MARGIN_X - TerminalMetrics::new(window, cx).cell_width).max(px(0.)));
        v_flex()
            .size_full()
            .when(active.is_none(), |drawer| {
                drawer.track_focus(&self.interim_focus)
            })
            .bg(self.background(cx))
            .when(self.has_strip(), |drawer| {
                drawer.child(self.render_strip(cx))
            })
            .children(active.map(|(number, view)| {
                div()
                    .id(("drawer-terminal", number as usize))
                    .debug_selector(|| "drawer-terminal".into())
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .map(|terminal| match margin_left {
                        Some(left) => terminal.pl(left).pr(PANEL_MARGIN_X).py(PANEL_MARGIN_Y),
                        None => terminal.pt_1(),
                    })
                    .child(view)
            }))
    }
}

#[cfg(test)]
mod tests;
