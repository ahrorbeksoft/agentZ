//! The app's copy of a terminal on the server: the last frame it sent, kept whole by applying
//! the changes that follow. Its actions are requests, as the thread copy's are.

use std::rc::Rc;

use agentz_protocol::terminal::{
    TerminalFrame, TerminalInput, TerminalKey, TerminalMatches, TerminalModes, TerminalRange,
    TerminalScroll, TerminalSelectionUpdate,
};
use agentz_protocol::{Request, Response};
use anyhow::{Result, anyhow};
use collections::{HashMap, HashSet};
#[cfg(not(target_family = "wasm"))]
use gpui::ClipboardItem;
use gpui::{App, AppContext as _, Context, Entity, EntityId, SharedString, Subscription, Task};
use theme::GlobalTheme;

use crate::server_client::ServerClient;
use crate::terminal_element::terminal_palette;

/// The grid the view lays out, as the server needs it to size the PTY.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalSize {
    pub columns: u16,
    pub screen_lines: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}

pub struct Terminal {
    /// The server of the terminal's machine.
    client: Entity<ServerClient>,
    key: TerminalKey,
    /// `None` until the server has answered the subscription. Shared with the element that
    /// draws it, which would otherwise copy every row on each frame.
    frame: Option<Rc<TerminalFrame>>,
    /// Frames that arrived while the first one was on its way.
    queued_frames: Option<Vec<TerminalFrame>>,
    /// Why the terminal can't be shown: it failed to start, or the server closed it.
    error: Option<SharedString>,
    /// The size last sent, so a view that lays out the same grid again sends nothing.
    size: Option<TerminalSize>,
    /// Each view's grid when it last drew.
    view_sizes: HashMap<EntityId, TerminalSize>,
    /// The view the user last interacted with. A terminal shown in several places takes its
    /// size, as herdr sizes a terminal several clients show.
    sizing_view: Option<EntityId>,
    /// Every view of the terminal, and those of them their owners hide, as for a terminal
    /// thread that's not open. Once every view is hidden, the server stops sending frames
    /// until one is shown again, as nothing would draw them.
    views: HashSet<EntityId>,
    hidden_views: HashSet<EntityId>,
    is_paused: bool,
    /// Kept to unsubscribe on drop, when there's no context to look it up.
    server: Option<agentz_client::Connection>,
    /// The theme's colors as last sent, which the server answers a program's questions with.
    palette: Option<Vec<[u8; 3]>>,
    _subscribe: Task<()>,
    _restart: Task<()>,
    _theme: Subscription,
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if let Some(server) = &self.server {
            drop(server.request(Request::UnsubscribeTerminal(self.key.clone())));
        }
    }
}

impl Terminal {
    /// The app's one copy of the terminal, shared by every view showing it. The server starts
    /// a thread's terminal or drawer if it isn't running.
    pub fn shared(client: &Entity<ServerClient>, key: TerminalKey, cx: &mut App) -> Entity<Self> {
        if let Some(terminal) = client.read(cx).terminal(&key) {
            return terminal;
        }
        let client = client.clone();
        cx.new(|cx| {
            let mut this = Self {
                client: client.clone(),
                key: key.clone(),
                frame: None,
                queued_frames: None,
                error: None,
                size: None,
                view_sizes: HashMap::default(),
                sizing_view: None,
                views: HashSet::default(),
                hidden_views: HashSet::default(),
                is_paused: false,
                server: None,
                palette: None,
                _subscribe: Task::ready(()),
                _restart: Task::ready(()),
                _theme: cx.observe_global::<GlobalTheme>(Self::theme_changed),
            };
            let weak = cx.weak_entity();
            client.update(cx, |client, _| client.register_terminal(key, weak));
            this.subscribe(cx);
            this
        })
    }

    pub fn frame(&self) -> Option<&TerminalFrame> {
        self.frame.as_deref()
    }

    /// The frame, to keep while drawing it.
    pub fn shared_frame(&self) -> Option<Rc<TerminalFrame>> {
        self.frame.clone()
    }

    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    pub fn modes(&self) -> TerminalModes {
        self.frame
            .as_ref()
            .map_or(TerminalModes::NONE, |frame| frame.modes)
    }

    pub fn has_exited(&self) -> bool {
        self.frame
            .as_ref()
            .is_some_and(|frame| frame.exited.is_some())
    }

    fn subscribe(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        self.server = client.read(cx).connection().cloned();
        self.queued_frames = Some(Vec::new());
        // The new connection's terminal hasn't been sized yet.
        self.size = None;
        let response = client
            .read(cx)
            .request(Request::SubscribeTerminal(self.key.clone()));
        self._subscribe = cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| match response {
                Ok(Response::TerminalFrame(frame)) => {
                    let mut frame = frame;
                    for queued in this.queued_frames.take().unwrap_or_default() {
                        frame.apply(queued);
                    }
                    this.frame = Some(Rc::new(frame));
                    this.error = None;
                    this.send_palette(terminal_palette(cx), cx);
                    cx.notify();
                }
                Ok(response) => this.fail(format!("unexpected response: {response:?}"), cx),
                Err(error) => this.fail(format!("{error:#}"), cx),
            })
            .ok();
        });
    }

    fn send_palette(&mut self, palette: Vec<[u8; 3]>, cx: &mut Context<Self>) {
        self.palette = Some(palette.clone());
        self.input(TerminalInput::Palette(palette), cx);
    }

    /// A program that asks for the background later should hear the one it's drawn on now. The
    /// theme is set anew on every change of a setting, mostly to the same colors.
    fn theme_changed(&mut self, cx: &mut Context<Self>) {
        // A subscription sends the palette with its answer.
        if self.frame.is_none() || self.is_paused || self.queued_frames.is_some() {
            return;
        }
        let palette = terminal_palette(cx);
        if self.palette.as_ref() != Some(&palette) {
            self.send_palette(palette, cx);
        }
    }

    pub(crate) fn apply_frame(&mut self, frame: TerminalFrame, cx: &mut Context<Self>) {
        // Frames sent before the server heard of the pause may follow a subscription whose
        // first frame was dropped; resuming brings a whole one.
        if self.is_paused {
            return;
        }
        match (&mut self.queued_frames, &mut self.frame) {
            (Some(queued), _) => queued.push(frame),
            (None, Some(current)) => {
                // The element lets go of the frame once it's drawn, so this doesn't copy it.
                Rc::make_mut(current).apply(frame);
                cx.notify();
            }
            (None, None) => {}
        }
    }

    pub(crate) fn reconnected(&mut self, cx: &mut Context<Self>) {
        if self.is_paused {
            // The new connection subscribes once a view is shown.
            self.server = self.client.read(cx).connection().cloned();
        } else {
            self.subscribe(cx);
        }
    }

    /// A view of the terminal was made.
    pub fn add_view(&mut self, view: EntityId, cx: &mut Context<Self>) {
        self.views.insert(view);
        self.update_streaming(cx);
    }

    /// The view's owner shows or hides it.
    pub fn set_view_hidden(&mut self, view: EntityId, hidden: bool, cx: &mut Context<Self>) {
        let changed = if hidden {
            self.hidden_views.insert(view)
        } else {
            self.hidden_views.remove(&view)
        };
        if changed {
            self.update_streaming(cx);
        }
    }

    /// Whether the server streams the terminal's frames: while a view may be drawing it.
    /// A terminal no view shows yet keeps them, for the view about to be made.
    #[cfg(test)]
    pub fn is_streaming(&self) -> bool {
        !self.is_paused
    }

    fn update_streaming(&mut self, cx: &mut Context<Self>) {
        let wanted = self.views.is_empty()
            || self
                .views
                .iter()
                .any(|view| !self.hidden_views.contains(view));
        if wanted == !self.is_paused {
            return;
        }
        self.is_paused = !wanted;
        if wanted {
            self.subscribe(cx);
        } else {
            self.queued_frames = None;
            // An answer still on its way is dropped with it.
            self._subscribe = Task::ready(());
            self.client
                .read(cx)
                .send(Request::UnsubscribeTerminal(self.key.clone()), cx);
        }
    }

    /// The server closed the terminal, as when its thread was deleted. The last screen stays.
    pub(crate) fn closed(&mut self, cx: &mut Context<Self>) {
        self.fail("The terminal was closed.".to_string(), cx);
    }

    fn fail(&mut self, error: String, cx: &mut Context<Self>) {
        self.queued_frames = None;
        self.error = Some(error.into());
        cx.notify();
    }

    pub fn input(&mut self, input: TerminalInput, cx: &mut Context<Self>) {
        self.client.read(cx).send(
            Request::TerminalInput {
                terminal: self.key.clone(),
                input,
            },
            cx,
        );
    }

    pub fn write(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if !bytes.is_empty() && !self.has_exited() {
            self.input(TerminalInput::Bytes(bytes), cx);
        }
    }

    pub fn paste(&mut self, text: String, cx: &mut Context<Self>) {
        if !self.has_exited() {
            self.input(TerminalInput::Paste(text), cx);
        }
    }

    /// A view drew the terminal at this size. Only the view sizing it resizes it.
    pub fn resize(&mut self, view: EntityId, size: TerminalSize, cx: &mut Context<Self>) {
        self.view_sizes.insert(view, size);
        if self.sizing_view.is_none() {
            self.sizing_view = Some(view);
        }
        if self.sizing_view == Some(view) {
            self.send_size(size, cx);
        }
    }

    /// The user interacted with the view, so the terminal takes its size.
    pub fn set_sizing_view(&mut self, view: EntityId, cx: &mut Context<Self>) {
        self.sizing_view = Some(view);
        // Another client may have resized it since.
        self.size = None;
        if let Some(size) = self.view_sizes.get(&view).copied() {
            self.send_size(size, cx);
        }
    }

    pub fn is_sized_by(&self, view: EntityId) -> bool {
        self.sizing_view == Some(view)
    }

    /// The view is gone. The next view to draw sizes the terminal, if it was this one.
    pub fn remove_view(&mut self, view: EntityId, cx: &mut Context<Self>) {
        self.view_sizes.remove(&view);
        if self.sizing_view == Some(view) {
            self.sizing_view = None;
        }
        self.views.remove(&view);
        self.hidden_views.remove(&view);
        if !self.views.is_empty() {
            self.update_streaming(cx);
        }
    }

    fn send_size(&mut self, size: TerminalSize, cx: &mut Context<Self>) {
        if self.size == Some(size) || self.frame.is_none() {
            return;
        }
        self.size = Some(size);
        self.input(
            TerminalInput::Resize {
                columns: size.columns,
                screen_lines: size.screen_lines,
                cell_width: size.cell_width,
                cell_height: size.cell_height,
            },
            cx,
        );
    }

    pub fn scroll(&mut self, scroll: TerminalScroll, cx: &mut Context<Self>) {
        self.input(TerminalInput::Scroll(scroll), cx);
    }

    pub fn select(&mut self, update: Option<TerminalSelectionUpdate>, cx: &mut Context<Self>) {
        self.input(TerminalInput::Select(update), cx);
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.input(TerminalInput::SelectAll, cx);
    }

    pub fn focus(&mut self, focused: bool, cx: &mut Context<Self>) {
        if !self.has_exited() {
            self.input(TerminalInput::Focus(focused), cx);
        }
    }

    pub fn has_selection(&self) -> bool {
        self.frame
            .as_ref()
            .is_some_and(|frame| frame.selection.is_some())
    }

    /// Copies the selection, which only the server has the text of.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        if !self.has_selection() {
            return;
        }
        let response = self
            .client
            .read(cx)
            .request(Request::TerminalSelectionText(self.key.clone()));
        // Safari takes a copy only as its key is handled, before the server's answer.
        #[cfg(target_family = "wasm")]
        gpui_web::write_text_when_ready(async move {
            match response.await? {
                Response::Message(text) => Ok(text),
                response => Err(anyhow!("expected the selection's text, got {response:?}")),
            }
        });
        #[cfg(not(target_family = "wasm"))]
        cx.spawn(async move |_, cx| match response.await {
            Ok(Response::Message(text)) if !text.is_empty() => {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
            }
            Ok(_) => {}
            Err(error) => log::error!("failed to copy from the terminal: {error:#}"),
        })
        .detach();
    }

    /// Where `query` appears in the screen and history, which only the server has.
    pub fn find(&self, query: String, cx: &App) -> Task<Result<TerminalMatches>> {
        let response = self.client.read(cx).request(Request::FindInTerminal {
            terminal: self.key.clone(),
            query,
        });
        cx.background_spawn(async move {
            match response.await? {
                Response::TerminalMatches(matches) => Ok(matches),
                response => Err(anyhow!("expected matches, got {response:?}")),
            }
        })
    }

    pub fn show_match(&mut self, range: TerminalRange, cx: &mut Context<Self>) {
        self.input(TerminalInput::ShowMatch(range), cx);
    }

    /// The selected text, when there's a selection.
    pub fn selection_text(&self, cx: &App) -> Option<Task<Result<String>>> {
        if !self.has_selection() {
            return None;
        }
        let response = self
            .client
            .read(cx)
            .request(Request::TerminalSelectionText(self.key.clone()));
        Some(cx.background_spawn(async move {
            match response.await? {
                Response::Message(text) => Ok(text),
                response => Err(anyhow!("expected the selection, got {response:?}")),
            }
        }))
    }

    /// Runs the terminal's program again, in place of the one that ran.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        self.size = None;
        let response = self
            .client
            .read(cx)
            .request(Request::RestartTerminal(self.key.clone()));
        self._restart = cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| match response {
                Ok(_) => {
                    // The server doesn't stream a terminal that couldn't start to the client
                    // that asked for it.
                    if !this.is_paused && (this.error.is_some() || this.frame.is_none()) {
                        this.subscribe(cx);
                    }
                }
                Err(error) => this.fail(format!("{error:#}"), cx),
            })
            .ok();
        });
    }
}
