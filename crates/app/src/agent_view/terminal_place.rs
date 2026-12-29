//! One of the thread's terminals in its place (`design/december-26`, topic 7 A), the side panel
//! being closed: it covers the conversation and the composer, and the header says project,
//! thread and terminal as it does for a subthread, the thread's title going back. The thread's
//! own view draws it, so its panel stays whole beside it, with the terminal's row lit. Which one,
//! and how far it has faded in, is the shell's to say (`shell/full_place.rs`).

use gpui::{AnyElement, Context, Entity, FocusHandle, Focusable as _, Window};
use ui::{ContextMenu, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use super::header::{
    MAX_THREAD_CRUMB_WIDTH, MIN_THREAD_CRUMB_WIDTH, render_crumb_slash, render_thread_crumb,
};
use super::{AgentView, AgentViewEvent};
use crate::ToggleTerminal;
use crate::terminal_view::TerminalView;
use crate::thread_terminals::{render_pane, thread_terminal};

pub(crate) struct TerminalPlace {
    pub(crate) number: u32,
    /// None while its machine is away, with nothing of it to show yet.
    pub(crate) view: Option<Entity<TerminalView>>,
    /// It has the place, rather than fading out as the thread comes back.
    pub(crate) is_open: bool,
    /// How much of what's under it it covers, from 0 to 1, as it fades in or out.
    pub(crate) opacity: f32,
    /// Where the shell finds that the terminal had the focus as it goes.
    pub(crate) focus: Option<FocusHandle>,
}

impl AgentView {
    /// The shell says so before each time the view is drawn.
    pub(crate) fn set_terminal_place(&mut self, place: Option<TerminalPlace>) {
        // What the pointer was over in the conversation is out of sight.
        if place.as_ref().is_some_and(|place| place.is_open) {
            self.hovered_image = None;
            self.hovered_file = None;
        }
        self.terminal_place = place;
    }

    /// The terminal that has the thread's place.
    pub(super) fn terminal_in_place(&self) -> Option<&TerminalPlace> {
        self.terminal_place.as_ref().filter(|place| place.is_open)
    }

    /// Whether nothing of the thread shows under it.
    pub(super) fn is_covered_by_terminal(&self) -> bool {
        self.terminal_in_place()
            .is_some_and(|place| place.opacity >= 1.)
    }

    /// The terminal over the thread's area, `clearance` px of it kept clear at the right for the
    /// thread's card.
    pub(super) fn render_terminal_place(
        &self,
        clearance: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let place = self.terminal_place.as_ref()?;
        let is_open = place.is_open;
        Some(
            div()
                .debug_selector(|| "terminal-place".into())
                .when_some(place.focus.as_ref(), |this, focus| this.track_focus(focus))
                .absolute()
                .inset_0()
                .pr(clearance)
                .bg(cx.theme().colors().editor_background)
                .opacity(place.opacity)
                // What's under it takes no clicks, nor does a terminal that's going. A click in
                // it closes the panel floating over it, which the terminal doesn't pass on.
                .occlude()
                .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                    if this.is_inspector_floating && !this.is_inspector_inline() {
                        this.is_inspector_floating = false;
                        cx.notify();
                    }
                }))
                .child(render_pane(
                    place.view.as_ref(),
                    Some(&self.client),
                    window,
                    cx,
                ))
                .when(!is_open, |this| {
                    this.child(div().absolute().inset_0().occlude())
                })
                .into_any_element(),
        )
    }

    /// The header's thread, which goes back, and the terminal's name. A subthread's parent is
    /// before them, as in its own header.
    pub(super) fn render_terminal_crumbs(
        &self,
        place: &TerminalPlace,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let terminal = thread_terminal(self.store.read(cx), self.thread_id, place.number);
        // On Linux the shell takes ⌃J, so another key is named there.
        let focus = place
            .view
            .as_ref()
            .map_or_else(|| self.focus_handle(cx), |view| view.focus_handle(cx));
        let parent = self
            .parent(cx)
            .map(|parent| self.render_parent_crumb(parent, false, cx));
        h_flex()
            .debug_selector(|| "terminal-place-crumbs".into())
            .w_full()
            .min_w_0()
            .gap_1()
            .when_some(parent, |crumbs, parent| {
                crumbs.child(parent).child(render_crumb_slash())
            })
            .child(
                render_thread_crumb("terminal-place-back", None, self.title.clone(), cx)
                    .min_w(MIN_THREAD_CRUMB_WIDTH)
                    .max_w(MAX_THREAD_CRUMB_WIDTH)
                    .tooltip(move |_, cx| {
                        Tooltip::for_action_in("Back to Thread", &ToggleTerminal, &focus, cx)
                    })
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(AgentViewEvent::BackToThread))),
            )
            .child(render_crumb_slash())
            .child(
                h_flex()
                    .debug_selector(|| "terminal-place-name".into())
                    .flex_1()
                    .min_w(px(48.))
                    .px_1()
                    .gap_1p5()
                    .child(terminal.render_icon(IconSize::Small, cx))
                    .child(
                        div().min_w_0().child(
                            Label::new(terminal.name())
                                .size(LabelSize::Small)
                                .truncate(),
                        ),
                    ),
            )
            .into_any_element()
    }

    /// The header's ⋯ over a terminal: another one, and what its row's × does.
    pub(super) fn render_terminal_menu(&self, number: u32, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        div()
            .debug_selector(|| "terminal-menu".into())
            .child(
                PopoverMenu::new("terminal-menu")
                    .trigger_with_tooltip(
                        IconButton::new("terminal-menu-button", IconName::Ellipsis)
                            .icon_size(IconSize::Small),
                        Tooltip::text("More"),
                    )
                    .anchor(gpui::Anchor::TopRight)
                    .menu(move |window, cx| {
                        let add = this.clone();
                        let close = this.clone();
                        Some(ContextMenu::build(window, cx, move |menu, _, _| {
                            menu.entry("New Terminal", None, move |_, cx| {
                                add.update(cx, |this, cx| this.open_terminal(None, cx))
                                    .log_err();
                            })
                            .entry(
                                "Close Terminal",
                                None,
                                move |window, cx| {
                                    close
                                        .update(cx, |this, cx| {
                                            this.close_terminal(number, window, cx)
                                        })
                                        .log_err();
                                },
                            )
                        }))
                    }),
            )
            .into_any_element()
    }
}
