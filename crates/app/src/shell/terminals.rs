//! The threads' terminals in the shell (`design/december-26`, topics 7 A and 8 A): each is a tab
//! of its own in the side panel, or with that closed has the thread's place (`full_place.rs`).
//! What a click on its row, New Terminal, `/terminal` and ⌘J do, the views the tabs show, and
//! what becomes of a tab as its terminal ends. The servers keep the terminals running and list
//! them (`thread_terminals.rs`): closing a tab leaves its terminal in the agent panel's list,
//! and only its × there, or its shell's `exit`, ends it.

use agentz_protocol::terminal::TerminalKey;
use collections::{HashMap, HashSet};
use gpui::{App, AppContext as _, Context, Entity, Window};
use projects::ThreadId;

use super::{Shell, ThreadView};
use crate::ToggleTerminal;
use crate::machines::{MachineId, ThreadKey};
use crate::panel_layouts::PanelLayouts;
use crate::tabbed_panel::PanelTab;
use crate::terminal_element::TerminalMode;
use crate::terminal_entity::Terminal;
use crate::terminal_view::TerminalView;
use crate::thread_terminals::{self, ListedTerminals};

/// A terminal by its thread and its number there.
type Place = (ThreadKey, u32);

#[derive(Default)]
pub(super) struct Terminals {
    /// Those shown since their thread was opened. Kept hidden for the next time, when they
    /// stream nothing and have their last screen at once.
    views: HashMap<Place, Entity<TerminalView>>,
    /// The one each thread showed last, which ⌘J goes to.
    last_shown: HashMap<ThreadKey, u32>,
    /// What each machine's server listed last.
    listed: HashMap<MachineId, ListedTerminals<(ThreadId, u32)>>,
    /// Those ended here that their server still lists.
    closing: HashSet<Place>,
}

impl Shell {
    /// A chat's folder, where they'd run, is never shown, and a terminal thread is a terminal
    /// already.
    pub(super) fn can_have_terminals(&self, thread: ThreadKey, cx: &App) -> bool {
        self.has_changes(thread, cx)
            && self
                .thread(thread, cx)
                .is_some_and(|thread| thread.terminal.is_none())
    }

    /// A terminal of the thread's was asked for, there or in its row: it shows, focused. Without
    /// a number another one starts.
    pub(super) fn open_terminal(
        &mut self,
        thread: ThreadKey,
        number: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        if self.is_phone || !self.can_have_terminals(thread, cx) {
            return;
        }
        match number {
            Some(number) => self.show_terminal(thread, number, cx),
            None => self.start_terminal(thread, cx),
        }
    }

    /// ⌘J: the thread's terminal shows, the one shown last or a first one, or, shown already,
    /// goes, running on. A phone has them under the conversation.
    pub(super) fn toggle_terminal(
        &mut self,
        _: &ToggleTerminal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_sheet() {
            return;
        }
        let Some(thread) = self.active_thread else {
            return;
        };
        if self.is_phone {
            if let Some(view) = self.agent_view(thread) {
                view.update(cx, |view, cx| view.toggle_terminal_drawer(window, cx));
            }
            return;
        }
        let number = self.terminal_to_show(thread, cx);
        let shown = number
            .map(|number| PanelTab::terminal(thread, number))
            .filter(|tab| {
                self.shown_panel(cx)
                    .is_some_and(|(_, tabs)| tabs.shows(tab))
            });
        match shown {
            Some(tab) => {
                self.update_panel(|tabs| tabs.remove(&tab), cx);
            }
            None => self.open_terminal(thread, number, cx),
        }
    }

    /// The thread's terminal shown last, or else one it has a tab of, one on screen first, or
    /// else its first.
    fn terminal_to_show(&self, thread: ThreadKey, cx: &App) -> Option<u32> {
        let listed: Vec<u32> = self
            .machines
            .read(cx)
            .projects(thread.machine, cx)?
            .read(cx)
            .drawer_terminals(thread.thread)
            .map(|(number, _)| number)
            .filter(|number| !self.terminals.closing.contains(&(thread, *number)))
            .collect();
        let is_there = |number: &u32| {
            listed.contains(number) || self.terminals.views.contains_key(&(thread, *number))
        };
        let last_shown = self.terminals.last_shown.get(&thread).copied();
        let panel = self.tabs_of(thread, cx);
        let own = |tab: &PanelTab| {
            let (owner, number) = tab.terminal_place()?;
            (owner == thread).then_some(number)
        };
        last_shown
            .into_iter()
            .chain(panel.shown_tabs().into_iter().filter_map(own))
            .chain(panel.tabs().filter_map(|(_, tab)| own(tab)))
            .find(is_there)
            .or(listed.first().copied())
    }

    /// Starts another terminal in the thread's folder and shows it.
    fn start_terminal(&mut self, thread: ThreadKey, cx: &mut Context<Self>) {
        let Some(client) = self.machines.read(cx).client(thread.machine, cx) else {
            return;
        };
        let has_any = client
            .read(cx)
            .projects()
            .read(cx)
            .drawer_terminals(thread.thread)
            .next()
            .is_some();
        // The first needs no answer to show: its number is 1, and the server starts it as it's
        // asked for its screen.
        if !has_any && client.read(cx).is_session_loaded() {
            self.terminal_view((thread, 1), cx);
            self.show_terminal(thread, 1, cx);
            return;
        }
        // The thread's own view says so when it fails, wherever it was asked for.
        let agent_view = self
            .open_threads
            .get(&thread)
            .or_else(|| self.panel_views.get(&thread))
            .and_then(|open| match &open.view {
                ThreadView::Agent(view) => Some(view.downgrade()),
                ThreadView::Terminal(_) => None,
            });
        // Asked for from that view, it's being updated still.
        if let Some(view) = agent_view.clone() {
            cx.defer(move |cx| {
                view.update(cx, |view, cx| view.terminal_starts(cx)).ok();
            });
        }
        let started = thread_terminals::start_terminal(&client, thread.thread, cx);
        cx.spawn(async move |this, cx| {
            let number = match started.await {
                Ok(number) => number,
                Err(error) => {
                    let reason = format!("{error:#}");
                    match agent_view {
                        Some(view) => {
                            view.update(cx, |view, cx| view.terminal_failed(&reason, cx))
                                .ok();
                        }
                        None => log::error!("couldn't start a terminal: {reason}"),
                    }
                    return;
                }
            };
            this.update(cx, |this, cx| {
                this.terminals.closing.remove(&(thread, number));
                this.terminal_view((thread, number), cx);
                this.show_terminal(thread, number, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Shows the terminal beside the open thread or in its place, focused: that thread's own, or
    /// that of a thread in a tab there. For one the user has left meanwhile it's the one ⌘J goes
    /// to.
    fn show_terminal(&mut self, thread: ThreadKey, number: u32, cx: &mut Context<Self>) {
        self.terminals.last_shown.insert(thread, number);
        if self.is_phone
            || self.active_thread != Some(thread) && !self.panel_views.contains_key(&thread)
        {
            return;
        }
        let tab = PanelTab::terminal(thread, number);
        self.update_panel(|tabs| tabs.open(tab.clone()), cx);
        if !self.has_sheet() {
            self.focus_panel_tab = Some(tab);
        }
        cx.notify();
    }

    /// Notes the terminal a tab clicked shows, which ⌘J then goes back to.
    pub(super) fn note_terminal_shown(&mut self, tab: Option<&PanelTab>) {
        if let Some((thread, number)) = tab.and_then(PanelTab::terminal_place) {
            self.terminals.last_shown.insert(thread, number);
        }
    }

    /// × in the list ended the terminal: its tab goes at once, before the server's list says so.
    pub(super) fn terminal_closed(
        &mut self,
        thread: ThreadKey,
        number: u32,
        cx: &mut Context<Self>,
    ) {
        self.terminals.closing.insert((thread, number));
        self.end_terminal((thread, number), cx);
    }

    /// Closes the terminal's tab in every panel that has it, whichever thread is open.
    fn end_terminal(&mut self, place: Place, cx: &mut Context<Self>) {
        let (thread, number) = place;
        let tab = PanelTab::terminal(thread, number);
        self.terminals.views.remove(&place);
        if self.terminals.last_shown.get(&thread) == Some(&number) {
            self.terminals.last_shown.remove(&thread);
        }
        if self
            .panel_tabs(cx)
            .is_some_and(|(_, tabs)| tabs.find(&tab).is_some())
        {
            self.update_panel(|tabs| tabs.remove(&tab), cx);
        }
        // Also from other threads' panels, and this one's while it's closed.
        PanelLayouts::remove_tab(&tab, cx);
        cx.notify();
    }

    /// The machines' lists may have changed: the tabs of terminals that ended close.
    pub(super) fn follow_terminals(&mut self, cx: &mut Context<Self>) {
        let mut ended = Vec::new();
        for client in self.machines.read(cx).clients() {
            let client = client.read(cx);
            // Until its server's own list is here, the store has the one from before: taken for
            // the server's, a server that started again would seem to have ended them all.
            if !client.is_session_loaded() {
                continue;
            }
            let machine = client.machine();
            let listed = client.projects().read(cx).all_drawer_terminals().collect();
            let place = |(thread, number)| (ThreadKey { machine, thread }, number);
            let of_machine = self.terminals.listed.entry(machine).or_default();
            ended.extend(of_machine.update(client, listed).into_iter().map(place));
            self.terminals.closing.retain(|(thread, number)| {
                thread.machine != machine || of_machine.contains(&(thread.thread, *number))
            });
        }
        for place in ended {
            self.end_terminal(place, cx);
        }
    }

    /// Whether a terminal's tab has nothing to show anymore: its thread was deleted, or it ended
    /// while the app was closed, as its server's list says once it's here. One that's shown stays
    /// until the server says it ended: it may not be listed yet, or start again with its server.
    pub(super) fn is_terminal_gone(&self, thread: ThreadKey, number: u32, cx: &App) -> bool {
        if self.is_deleted(thread, cx) {
            return true;
        }
        let Some(client) = self.machines.read(cx).client(thread.machine, cx) else {
            return false;
        };
        let client = client.read(cx);
        let store = client.projects().read(cx);
        if store.thread(thread.thread).is_some() && !self.can_have_terminals(thread, cx) {
            return true;
        }
        client.is_session_loaded()
            && !self.terminals.views.contains_key(&(thread, number))
            && !store
                .drawer_terminals(thread.thread)
                .any(|(listed, _)| listed == number)
    }

    pub(super) fn terminal_view_of(&self, tab: &PanelTab) -> Option<&Entity<TerminalView>> {
        self.terminals.views.get(&tab.terminal_place()?)
    }

    /// The terminal's view, made the first time it shows. Asking for its screen starts a terminal
    /// that isn't running, so this is only for one that is or that's wanted.
    fn terminal_view(&mut self, place: Place, cx: &mut Context<Self>) {
        let (thread, number) = place;
        if self.terminals.views.contains_key(&place) {
            return;
        }
        let Some(client) = self.machines.read(cx).client(thread.machine, cx) else {
            return;
        };
        let key = TerminalKey::drawer(thread.thread, number);
        let terminal = Terminal::shared(&client, key, cx);
        let view = cx.new(|cx| {
            let mut view = TerminalView::new(terminal, TerminalMode::Scrollable, cx);
            view.set_on_panel(true, cx);
            view
        });
        self.terminals.views.insert(place, view);
    }

    /// Before drawing: a view for each terminal that shows, once its server's list is here, and
    /// the rest hidden, so they stop streaming.
    pub(super) fn prepare_terminals(&mut self, shown: &[PanelTab], cx: &mut Context<Self>) {
        for (thread, number) in shown.iter().filter_map(PanelTab::terminal_place) {
            let is_loaded = self
                .machines
                .read(cx)
                .client(thread.machine, cx)
                .is_some_and(|client| client.read(cx).is_session_loaded());
            if is_loaded {
                self.terminal_view((thread, number), cx);
            }
        }
        for ((thread, number), view) in &self.terminals.views {
            let tab = PanelTab::terminal(*thread, *number);
            let is_shown = shown.contains(&tab)
                || self.opens_in_place(cx) && self.full_place.draws(*thread, &tab);
            view.update(cx, |view, cx| view.set_hidden(!is_shown, cx));
        }
    }

    /// Lets go of the views of threads that aren't open anymore, in the main area or a tab.
    pub(super) fn drop_terminal_views(&mut self, cx: &App) {
        if self.terminals.views.is_empty() {
            return;
        }
        let tabs: HashSet<Place> = self
            .open_threads
            .keys()
            .chain(self.panel_views.keys())
            .flat_map(|host| {
                PanelLayouts::tabs(*host, cx)
                    .tabs()
                    .filter_map(|(_, tab)| tab.terminal_place())
                    .collect::<Vec<_>>()
            })
            .collect();
        let (open_threads, panel_views) = (&self.open_threads, &self.panel_views);
        let full_place = &self.full_place;
        self.terminals.views.retain(|(thread, number), _| {
            open_threads.contains_key(thread)
                || panel_views.contains_key(thread)
                || tabs.contains(&(*thread, *number))
                || full_place.draws(*thread, &PanelTab::terminal(*thread, *number))
        });
    }
}
