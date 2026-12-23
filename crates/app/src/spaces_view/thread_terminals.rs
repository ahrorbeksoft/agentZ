//! Threads' terminals in panes: the shells their drawers have in the other modes, each in a
//! pane of its own. Closing the pane leaves the shell, and a shell that ends closes it: its
//! own machine's server closes the panes of the workspaces there, and here those of the
//! workspaces on other machines, whose servers don't hear of it.

use agentz_protocol::spaces::SpaceRequest;
use collections::HashSet;
use gpui::{App, Context, Window};
use util::ResultExt as _;

use super::items::PaneItem;
use super::{PaneKey, SpacesView};
use crate::machines::{MachineId, ThreadKey};
use crate::thread_terminals::{ThreadTerminalKey, start_terminal};

impl SpacesView {
    /// Opens the thread's terminal in a tab of its own, or focuses the pane it has. Without a
    /// number, a new one's.
    pub(super) fn open_thread_terminal(
        &mut self,
        thread: ThreadKey,
        number: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(number) = number {
            let terminal = ThreadTerminalKey { thread, number };
            self.open_item(PaneItem::ThreadTerminal(terminal), window, cx);
            return;
        }
        let Some(client) = self.machines.read(cx).client(thread.machine, cx) else {
            return;
        };
        let started = start_terminal(&client, thread.thread, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(number) = started.await.log_err() else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                this.open_thread_terminal(thread, Some(number), window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// The threads' terminals with a pane, in any workspace.
    pub(crate) fn terminals_in_panes(&self, cx: &App) -> HashSet<ThreadTerminalKey> {
        self.terminal_panes(cx)
            .into_iter()
            .map(|(_, terminal)| terminal)
            .collect()
    }

    /// Those whose pane is on screen.
    pub(crate) fn drawn_terminals(&self, cx: &App) -> HashSet<ThreadTerminalKey> {
        let drawn = self.drawn_panes(cx);
        self.terminal_panes(cx)
            .into_iter()
            .filter(|(pane, _)| drawn.contains(pane))
            .map(|(_, terminal)| terminal)
            .collect()
    }

    fn terminal_panes(&self, cx: &App) -> Vec<(PaneKey, ThreadTerminalKey)> {
        let mut panes = Vec::new();
        for (machine, space) in self.all_spaces(cx) {
            for pane in space.tabs.iter().flat_map(|tab| &tab.panes) {
                if let Some(PaneItem::ThreadTerminal(terminal)) = self.item_of(machine, pane, cx) {
                    let pane = pane.id;
                    panes.push((PaneKey { machine, pane }, terminal));
                }
            }
        }
        panes
    }

    /// Closes the panes of terminals that ended on another machine than their workspace's.
    pub(super) fn close_ended_terminals(&mut self, cx: &mut Context<Self>) {
        let mut ended: HashSet<ThreadTerminalKey> = HashSet::default();
        for client in self.machines.read(cx).clients().to_vec() {
            let client = client.read(cx);
            let store = client.projects().read(cx);
            // Until its threads are known, it lists nothing.
            if !store.has_snapshot() {
                continue;
            }
            let machine: MachineId = client.machine();
            let listed = store.all_drawer_terminals().collect();
            let gone = self
                .listed_terminals
                .entry(machine)
                .or_default()
                .update(client, listed);
            ended.extend(gone.into_iter().map(|(thread, number)| ThreadTerminalKey {
                thread: ThreadKey { machine, thread },
                number,
            }));
        }
        if ended.is_empty() {
            return;
        }
        for (pane, terminal) in self.terminal_panes(cx) {
            if pane.machine != terminal.thread.machine && ended.contains(&terminal) {
                self.send(pane.machine, SpaceRequest::ClosePane(pane.pane), cx);
            }
        }
    }
}
