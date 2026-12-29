//! A thread's terminals as its server lists them
//! ([`projects::ProjectsSnapshot::drawer_terminals`]), for every place that shows them: the
//! agent panel's list, a tab of the side panel or the thread's place (`shell/terminals.rs`), and
//! a phone's drawer. What each is called, how a new one starts, what closing one asks, their
//! row, and how one is drawn in the panel.

use std::collections::BTreeSet;

use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::{Request, Response};
use anyhow::{Result, anyhow};
use futures::channel::oneshot;
use gpui::{AnyElement, App, ClickEvent, Entity, Hsla, PromptLevel, Stateful, Window};
use projects::ThreadId;
use ui::{Tooltip, prelude::*};

use crate::server_client::ServerClient;
use crate::subthread_rows::render_agent_avatar;
use crate::terminal_element::TerminalMetrics;
use crate::terminal_view::TerminalView;
use crate::thread_inspector::rows;
use crate::view_part::still;

/// Around a terminal in the side panel and in the thread's place, as in the design's mock.
const PANE_MARGIN_X: Pixels = px(16.);
const PANE_MARGIN_Y: Pixels = px(10.);

/// The terminals a server listed last, to tell which ended since. A server that started again
/// lists none at first, though those shown in the app start again with it: what it lists is
/// compared only with what the same run of it did.
#[derive(Debug)]
pub(crate) struct ListedTerminals<T> {
    terminals: BTreeSet<T>,
    server: Option<u32>,
}

impl<T> Default for ListedTerminals<T> {
    fn default() -> Self {
        Self {
            terminals: BTreeSet::new(),
            server: None,
        }
    }
}

impl<T: Copy + Ord> ListedTerminals<T> {
    pub fn contains(&self, terminal: &T) -> bool {
        self.terminals.contains(terminal)
    }

    /// Takes in what `client`'s server lists now, and gives those that ended since.
    pub fn update(&mut self, client: &ServerClient, listed: BTreeSet<T>) -> Vec<T> {
        let server = client
            .connection()
            .map(|connection| connection.welcome().pid);
        if server.is_some() && server != self.server {
            self.server = server;
            self.terminals.clear();
        }
        let ended = self.terminals.difference(&listed).copied().collect();
        self.terminals = listed;
        ended
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ThreadTerminal {
    pub number: u32,
    /// What runs in front of its shell.
    pub program: Option<SharedString>,
}

impl ThreadTerminal {
    /// What it's called: what runs in it, else "Terminal", with its number from the second on.
    pub fn name(&self) -> SharedString {
        match (&self.program, self.number) {
            (Some(program), _) => program.clone(),
            (None, 0 | 1) => "Terminal".into(),
            (None, number) => format!("Terminal {number}").into(),
        }
    }

    pub fn is_running(&self) -> bool {
        self.program.is_some()
    }

    /// Its icon, with the running mark while a program runs in it.
    pub fn render_icon(&self, size: IconSize, cx: &App) -> Div {
        self.render_icon_over(cx.theme().colors().panel_background, size)
    }

    /// Its icon where something else than a panel's color is behind it.
    pub fn render_icon_over(&self, background: Hsla, size: IconSize) -> Div {
        let icon = rows::row_icon(IconName::Terminal);
        render_agent_avatar(icon, self.is_running(), size, background)
    }
}

/// The thread's terminals running now, by number.
pub(crate) fn thread_terminals(
    store: &projects::ProjectStore,
    id: ThreadId,
) -> Vec<ThreadTerminal> {
    store
        .drawer_terminals(id)
        .map(|(number, program)| ThreadTerminal {
            number,
            program: program.map(|program| program.to_string().into()),
        })
        .collect()
}

/// One of the thread's terminals. One the server hasn't listed yet has an idle shell.
pub(crate) fn thread_terminal(
    store: &projects::ProjectStore,
    id: ThreadId,
    number: u32,
) -> ThreadTerminal {
    thread_terminals(store, id)
        .into_iter()
        .find(|terminal| terminal.number == number)
        .unwrap_or(ThreadTerminal {
            number,
            program: None,
        })
}

/// Starts another terminal in the thread's folder and gives its number, which the server
/// picks: another device may start one at the same time.
pub(crate) fn start_terminal(
    client: &Entity<ServerClient>,
    id: ThreadId,
    cx: &App,
) -> impl Future<Output = Result<u32>> + use<> {
    let started = client.read(cx).request(Request::StartTerminal(id));
    async move {
        match started.await? {
            Response::TerminalStarted(number) => Ok(number),
            response => Err(anyhow!("unexpected response: {response:?}")),
        }
    }
}

/// Ends the terminal: an idle shell at once, and one a program runs in once the user agreed.
/// `on_close` hears of it then, before the server's list says so.
pub(crate) fn request_close(
    client: &Entity<ServerClient>,
    id: ThreadId,
    number: u32,
    on_close: impl FnOnce(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let close = {
        let client = client.clone();
        move |cx: &mut App| {
            let key = TerminalKey::drawer(id, number);
            client.read(cx).send(Request::CloseTerminal(key), cx);
            on_close(cx);
        }
    };
    let terminal = thread_terminal(client.read(cx).projects().read(cx), id, number);
    let Some(program) = terminal.program else {
        close(cx);
        return;
    };
    let answer = ask_to_close(&program, window, cx);
    cx.spawn(async move |cx| {
        if answer.await == Ok(0) {
            cx.update(close);
        }
    })
    .detach();
}

/// Asks before ending a terminal a program runs in, as Ghostty does. The first answer closes
/// it.
pub(crate) fn ask_to_close(
    program: &str,
    window: &mut Window,
    cx: &mut App,
) -> oneshot::Receiver<usize> {
    ask_to_end(program, "Close", "closing", window, cx)
}

/// The same before starting its shell anew.
pub(crate) fn ask_to_restart(
    program: &str,
    window: &mut Window,
    cx: &mut App,
) -> oneshot::Receiver<usize> {
    ask_to_end(program, "Restart", "restarting", window, cx)
}

fn ask_to_end(
    program: &str,
    verb: &str,
    doing: &str,
    window: &mut Window,
    cx: &mut App,
) -> oneshot::Receiver<usize> {
    window.prompt(
        PromptLevel::Info,
        &format!("{verb} “{program}”?"),
        Some(&format!(
            "It's still running, and {doing} the terminal ends it."
        )),
        &[verb, "Cancel"],
        cx,
    )
}

/// The terminal by itself, on the side panel's background and evenly in from its edges, in a tab
/// or in the thread's place. One whose machine is away has nothing to show yet.
pub(crate) fn render_pane(
    view: Option<&Entity<TerminalView>>,
    client: Option<&Entity<ServerClient>>,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    let pane = v_flex()
        .debug_selector(|| "terminal-pane".into())
        .size_full()
        .bg(cx.theme().colors().editor_background);
    let Some(view) = view else {
        let away = client
            .map(|client| client.read(cx))
            .filter(|client| client.shows_offline())
            .map(|client| format!("{} is offline", client.label()));
        return pane
            .items_center()
            .justify_center()
            .children(away.map(|away| Label::new(away).color(Color::Muted)))
            .into_any_element();
    };
    // A terminal starts a cell in from its left side by itself.
    let margin_left = (PANE_MARGIN_X - TerminalMetrics::new(window, cx).cell_width).max(px(0.));
    pane.pl(margin_left)
        .pr(PANE_MARGIN_X)
        .py(PANE_MARGIN_Y)
        .child(
            div()
                .debug_selector(|| "thread-terminal".into())
                .flex_1()
                .min_h_0()
                .w_full()
                .child(still(view)),
        )
        .into_any_element()
}

/// Fills a row with a terminal: its icon, its name, and × under the mouse. `list` names the
/// row's list, for its elements' ids.
pub(crate) fn fill_row(
    row: Stateful<Div>,
    list: &str,
    number: u32,
    icon: impl IntoElement,
    name: Label,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let group = row_group(list, number);
    let close: SharedString = format!("{list}-close-{number}").into();
    row.debug_selector(|| group.to_string())
        .group(group.clone())
        .relative()
        .cursor_pointer()
        .child(icon)
        .child(
            div()
                .flex_1()
                .min_w_0()
                // A long name ends before the ×.
                .group_hover(group.clone(), |name| name.pr(px(20.)))
                .child(name.truncate()),
        )
        .child(
            div()
                .debug_selector(|| close.to_string())
                .absolute()
                .right_1()
                .visible_on_hover(group)
                .child(
                    IconButton::new(ElementId::Name(close), IconName::Close)
                        .icon_size(IconSize::XSmall)
                        .tooltip(Tooltip::text("Close Terminal"))
                        .on_click(move |event, window, cx| {
                            cx.stop_propagation();
                            on_close(event, window, cx)
                        }),
                ),
        )
}

/// The hover group of a row [`fill_row`] fills.
pub(crate) fn row_group(list: &str, number: u32) -> SharedString {
    format!("{list}-{number}").into()
}

/// Numbers the terminals a test client starts from `next`, as the server would. For its
/// `answer_for_test`.
#[cfg(test)]
pub(crate) fn numbers_from(next: u32) -> impl Fn(&Request) -> Option<Response> {
    let next = std::cell::Cell::new(next);
    move |request| {
        matches!(request, Request::StartTerminal(_))
            .then(|| Response::TerminalStarted(next.replace(next.get() + 1)))
    }
}

/// What the server lists for a test client's thread.
#[cfg(test)]
pub(crate) fn list_for_test(
    client: &Entity<ServerClient>,
    id: ThreadId,
    terminals: &[(u32, Option<&str>)],
    cx: &mut App,
) {
    let projects = client.read(cx).projects().clone();
    projects.update(cx, |store, cx| {
        let mut snapshot = store.snapshot();
        snapshot
            .drawer_terminals
            .retain(|(thread, _, _)| *thread != id);
        snapshot.drawer_terminals.extend(
            terminals
                .iter()
                .map(|(number, program)| (id, *number, program.map(str::to_string))),
        );
        store.set_snapshot(snapshot, cx);
    });
}
