//! How the view lays itself out for its size: the Render impl, the header, conversation,
//! composer and a phone's drawer around each other, and the widths where each goes compact.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::ConnectionStatus;
use gpui::{
    AnyElement, App, Context, Entity, Focusable, Pixels, ScrollEvent, ScrollSource, TouchPhase,
    Window, canvas, container_query, list,
};
use ui::{WithScrollbar as _, prelude::*};

use crate::quick_loading::{loading_line, shown_once_slow};
use crate::thread_inspector::INSPECTOR_GAP;
use crate::top_row::TopRow;
use crate::view_part::ViewPart;

use super::thread_panel::PanelPlacement;
use super::{
    AgentView, AgentViewEvent, AllowAlways, AllowOnce, FocusMessageEditor, MAX_CONTENT_WIDTH,
    MoveToAnotherMachine, OpenParentThread, RejectOnce, StartSubchat, THREAD_KEY_CONTEXT,
    TOOLBAR_HEIGHT, ToggleCaseSensitive, ToggleRegex, ToggleThreadDetails, ToggleWholeWord,
};

/// Narrower than this, the thread's header moves its artifacts into a ⋯ menu
/// (`design/thread-narrow`, topic 2C).
pub(super) const COMPACT_HEADER_WIDTH: Pixels = px(480.);

/// Narrower than this even the shortened chip can't leave the buttons room, so they take
/// their own line as before.
const WRAPPED_COMPOSER_WIDTH: Pixels = px(360.);
/// Narrower or shorter than this, the new thread screen shrinks its headline and gaps and
/// wraps what's under its composer, as in a small group of tabs.
const COMPACT_NEW_THREAD_WIDTH: Pixels = px(480.);
const COMPACT_NEW_THREAD_HEIGHT: Pixels = px(420.);

impl AgentView {
    fn surroundings(&self, cx: &App) -> Surroundings {
        Surroundings {
            size: gpui::size(self.view_width, self.view_height),
            in_mobile_shell: self.in_mobile_shell,
            touch_layout: self.touch_layout,
            is_panel_undocked: self.is_panel_undocked,
            is_panel_card: self.is_panel_card,
            terminal: self.terminal_in_place().map(|place| place.number),
            top_row: TopRow::get(cx),
        }
    }

    /// The header, the conversation or new thread screen, the composer and the drawer, laid
    /// out for the view's size.
    fn render_contents(
        &mut self,
        layout: ContentsLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ContentsLayout {
            has_rows,
            is_read_only,
            is_drawer_full_screen,
            shows_new_thread_screen,
            ..
        } = layout;
        // The panel docks at the right of the conversation (or the new thread screen, or the
        // terminal in their place), or where that leaves the conversation too narrow, floats
        // over them (`design/thread-panel`, topics 1 A and 5 A).
        let is_floating = !self.is_inspector_inline();
        let is_card = self.is_panel_card && !is_floating;
        let panel = (!is_drawer_full_screen && self.shows_inspector())
            .then(|| {
                let is_new_thread = self.is_on_new_thread_screen;
                let placement = if is_floating {
                    PanelPlacement::Popover
                } else if is_card {
                    PanelPlacement::Card
                } else {
                    PanelPlacement::Docked
                };
                if placement != PanelPlacement::Docked {
                    return self.render_thread_panel(is_new_thread, placement, window, cx);
                }
                let input = (self.surroundings(cx), is_new_thread);
                let width = self.docked_width(cx);
                let panel = div().flex_none().h_full().w(width).child(ViewPart::draw(
                    &self.parts.docked_panel,
                    input,
                    cx,
                ));
                Some(panel.into_any_element())
            })
            .flatten();
        let panel_shows = panel.is_some();
        if let Some(inspector) = &self.inspector {
            let is_shown = panel_shows && !self.is_on_new_thread_screen && !self.is_kept;
            inspector.update(cx, |inspector, cx| inspector.set_shown(is_shown, cx));
        }
        let card_clearance = if is_card && panel_shows {
            self.card_clearance(window)
        } else {
            px(0.)
        };
        let (docked_panel, floating_panel) = if is_floating || is_card {
            (None, panel)
        } else {
            (panel, None)
        };
        // Only the popover closes on a click outside; the card stays open.
        let closes_on_click_outside = is_floating && floating_panel.is_some();
        // A terminal goes up to the card, as it isn't a column in the middle.
        let terminal_clearance = if is_card && panel_shows {
            super::panes::card_room(self.rem_size)
        } else {
            px(0.)
        };
        let terminal = self.render_terminal_place(terminal_clearance, window, cx);
        let shows_thread = !is_drawer_full_screen && !self.is_covered_by_terminal();
        self.conversation_height = self.list_state.viewport_bounds().size.height;
        let surroundings = self.surroundings(cx);
        let conversation = ConversationInput {
            layout,
            surroundings: surroundings.clone(),
            height: self.conversation_height,
            rows_revision: self.rows_revision,
        };
        let thread = v_flex()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .when(shows_thread, |this| {
                this.children(
                    self.render_crumb_line(cx)
                        .map(|line| div().flex_none().w_full().pr(card_clearance).child(line)),
                )
            })
            .when(shows_thread && shows_new_thread_screen, |this| {
                this.child(self.render_new_thread(window, cx))
            })
            // A terminal in their place hides the conversation and the composer.
            .when(shows_thread && !shows_new_thread_screen, |this| {
                this.child(
                    v_flex()
                        .debug_selector(|| "thread-canvas".into())
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        // The column moves left to stay clear of the card.
                        .pr(card_clearance)
                        .children(self.render_find_bar(window, cx))
                        .children(self.render_restore_notice(cx))
                        .children((self.renaming && self.is_phone()).then(|| {
                            // A phone has no toolbar to rename in: the rename input is a bar
                            // over the conversation instead.
                            let colors = cx.theme().colors();
                            h_flex()
                                .h(px(48.))
                                .px(px(10.))
                                .border_b_1()
                                .border_color(colors.border)
                                .bg(colors.panel_background)
                                .items_center()
                                .child(self.render_rename_input(cx))
                        }))
                        .child(
                            // The conversation stays as it was drawn while the composer under
                            // it is typed in and its cursor blinks.
                            div().flex_1().min_h_0().w_full().child(ViewPart::draw(
                                &self.parts.conversation,
                                conversation,
                                cx,
                            )),
                        )
                        .children(self.render_request_elicitations(cx))
                        .when(!self.finds_on_phone(), |this| {
                            this.children(self.render_activity_bar(window, cx))
                        })
                        .map(|this| {
                            // The top sections of the composer's card, or of what takes its
                            // place (`design/consistency`, topic 4).
                            let mut notices = self.render_notices(has_rows, cx);
                            // A read-only subthread has no composer: an agent's own subagent
                            // says why in its place; the others' conversations run to the
                            // bottom. On a phone a waiting request takes the bar's place,
                            // as t3code's pending-approval panel takes the composer's.
                            // Its composer rests under it, where it has one.
                            let is_offline =
                                !self.is_archived && self.client.read(cx).shows_offline();
                            let has_composer = !is_read_only && !self.is_archived && !is_offline;
                            if let Some(dock) =
                                self.render_phone_dock(&mut notices, !has_composer, window, cx)
                            {
                                let this = this.child(dock);
                                if is_offline {
                                    // An answer can't go now, which nothing else would say.
                                    let bar = Some(self.render_offline_bar(cx));
                                    return this.children(
                                        self.render_composer_place(notices, bar, window, cx),
                                    );
                                }
                                return this.when(has_composer, |this| {
                                    this.child(self.render_thread_composer(notices, window, cx))
                                });
                            }
                            if self.finds_on_phone() {
                                return this;
                            }
                            let this = this.children(self.render_phone_dock_line(cx));
                            let bar = if is_read_only {
                                self.render_read_only_bar(cx)
                            } else if let Some(bar) = self.render_move_bar(cx) {
                                Some(bar)
                            } else if self.client.read(cx).shows_offline() {
                                // Quiet for five seconds while another route is tried
                                // (`design/connections`, topic 6 A).
                                Some(self.render_offline_bar(cx))
                            } else {
                                return this
                                    .child(self.render_thread_composer(notices, window, cx));
                            };
                            this.children(self.render_composer_place(notices, bar, window, cx))
                        }),
                )
            })
            .children(self.render_drawer(cx))
            .children(terminal)
            .children(self.render_message_menu())
            // A click outside the popover closes it.
            .when(closes_on_click_outside, |this| {
                this.on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.close_floating_panel(cx)),
                )
            })
            .children(floating_panel.map(|panel| {
                div()
                    // A terminal under it takes a click outside as leaving it.
                    .when(self.terminal_place.is_some(), |this| this.occlude())
                    .absolute()
                    .top(INSPECTOR_GAP)
                    .right(INSPECTOR_GAP)
                    .child(panel)
            }));
        v_flex()
            .size_full()
            .relative()
            .when(
                !self.is_panel_tab && !self.is_own_tab && !self.in_mobile_shell,
                |this| {
                    this.child(
                        div()
                            .flex_none()
                            .w_full()
                            .h(TOOLBAR_HEIGHT)
                            .child(ViewPart::draw(
                                &self.parts.toolbar,
                                surroundings.clone(),
                                cx,
                            )),
                    )
                },
            )
            // Its title is on its tab, which has no room to rename in. One with a parent has it in
            // its breadcrumb line.
            .when(
                self.is_own_tab && self.renaming && self.parent(cx).is_none(),
                |this| {
                    this.child(
                        h_flex()
                            .flex_none()
                            .h(TOOLBAR_HEIGHT)
                            .px_2()
                            .border_b_1()
                            .border_color(cx.theme().colors().border)
                            .child(self.render_rename_input(cx)),
                    )
                },
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .on_drag_move(cx.listener(Self::drag_panel_edge))
                    .child(thread)
                    .children(docked_panel),
            )
            .children(self.render_image_hover(cx))
            .children(self.render_file_hover(cx))
            .children(self.render_image_viewer())
            .children(self.render_phone_sheet(window, cx))
            .into_any_element()
    }

    /// The thread's messages, or what an empty thread shows in their place.
    fn render_conversation(
        &mut self,
        input: &ConversationInput,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ContentsLayout {
            has_rows,
            is_connecting,
            needs_login,
            ..
        } = input.layout;
        self.hold_scroll_while_moving();
        self.remeasure_loaded_images(window, cx);
        // Only the rows in view are drawn, so long threads stay quick (Zed's list).
        v_flex()
            .id("agent-conversation")
            .debug_selector(|| "agent-conversation".into())
            .size_full()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.put_phone_keyboard_away(window, cx);
                }),
            )
            // A link scrolled from under the mouse no longer shows its image
            // or folder.
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                // Scrolling back to read, as phones' own chats do.
                if event.source == ScrollSource::Touch && event.touch_phase == TouchPhase::Started {
                    this.put_phone_keyboard_away(window, cx);
                }
                let had_file = this.hovered_file.take().is_some();
                if this.hovered_image.take().is_some() || had_file {
                    cx.notify();
                }
            }))
            .when(!has_rows, |this| this.pt_2().pb_4())
            .relative()
            .items_center()
            .when(has_rows, |this| {
                let row_width = self.row_width.clone();
                this.child(
                    // Before the list, whose rows need it while they're laid out.
                    canvas(
                        move |bounds, _, _| row_width.set(bounds.size.width),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .child(
                    list(
                        self.list_state.clone(),
                        cx.processor(|this, index: usize, window, cx| {
                            this.render_conversation_row(index, window, cx)
                        }),
                    )
                    .with_sizing_behavior(gpui::ListSizingBehavior::Auto)
                    .flex_1()
                    .w_full(),
                )
                .child(self.render_conversation_measure(cx))
                .children(self.render_turn_rail(window, cx))
                .map(|this| match self.render_waiting_pill(cx) {
                    // The request's pill scrolls down too.
                    Some(pill) => this.child(pill),
                    None => this.children(self.render_scroll_to_end_pill(cx)),
                })
                .vertical_scrollbar_for(&self.list_state, window, cx)
            })
            .when(!has_rows && is_connecting, |this| {
                // Zed's loading state: while the agent starts and the session (and its
                // history) loads, not the empty-thread prompt.
                this.child(
                    v_flex()
                        .debug_selector(|| "thread-loading".into())
                        .flex_1()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .child(
                            // A thread that opens at once shows its
                            // conversation without this blinking first.
                            shown_once_slow(
                                "thread-loading-line",
                                "thread-loading-line",
                                loading_line("Loading…").label_size(LabelSize::Default),
                            ),
                        ),
                )
            })
            .when(!has_rows && !is_connecting && !needs_login, |this| {
                let prompt = format!("Start a conversation with {}.", self.agent_name(cx));
                this.child(
                    div()
                        .w_full()
                        .max_w(MAX_CONTENT_WIDTH)
                        .px_5()
                        .py_8()
                        .child(Label::new(prompt).color(Color::Muted)),
                )
            })
            // The login's card takes the empty thread's middle. After a message,
            // a line over the composer opens it in a dialog.
            .when(needs_login && !has_rows, |this| {
                this.child(crate::form_fields::keyboard_scope(
                    v_flex()
                        .id("thread-login-scroll")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .items_center()
                        .overflow_y_scroll()
                        .child(
                            // As tall as the room there is, where the card is in the middle, or
                            // as the card.
                            v_flex()
                                .debug_selector(|| "thread-login".into())
                                .flex_none()
                                .min_h_full()
                                .w_full()
                                .max_w(MAX_CONTENT_WIDTH)
                                .px_5()
                                .py_8()
                                .items_center()
                                .justify_center()
                                .child(self.login.clone()),
                        ),
                    cx,
                ))
            })
            .into_any_element()
    }

    /// Whether the view is narrower than `width`. Before it's drawn, it's taken to be wide.
    pub(super) fn is_narrower_than(&self, width: Pixels) -> bool {
        self.view_width > px(0.) && self.view_width < width
    }

    pub(super) fn is_header_compact(&self) -> bool {
        self.is_narrower_than(COMPACT_HEADER_WIDTH)
    }

    /// Whether the new thread screen is small: in one of several groups of tabs.
    pub(super) fn is_new_thread_compact(&self) -> bool {
        self.is_narrower_than(COMPACT_NEW_THREAD_WIDTH)
            || (self.view_height > px(0.) && self.view_height < COMPACT_NEW_THREAD_HEIGHT)
    }

    /// Whether even the shortened chip can't leave the composer's controls room.
    pub(super) fn wraps_composer_controls(&self) -> bool {
        self.is_narrower_than(WRAPPED_COMPOSER_WIDTH)
    }

    /// Whether the thread's agent works while its conversation is still on its way here: what
    /// is drawn meanwhile is a working thread's, as it will be, rather than an idle one's.
    pub(super) fn is_opening_at_work(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        thread.status() == &ConnectionStatus::Connecting
            && thread.entries().is_empty()
            && self.store.read(cx).is_thread_working(self.thread_id)
    }

    /// Whether this is a fork with no message of its own yet: its entries are still only the
    /// ones copied from its source. It opens on the new thread screen, the copied conversation
    /// a chip in the composer, until its first message.
    pub(super) fn is_fresh_fork(&self, cx: &App) -> bool {
        let Some(fork_point) = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .and_then(|thread| thread.forked_from)
        else {
            return false;
        };
        let thread = self.thread.read(cx);
        // Fewer entries than were copied means they're still loading.
        thread.entries().len() == fork_point.entries
            && thread.state.queued_messages.is_empty()
            && !thread.is_working()
            && !self.is_subthread(cx)
            && !self.is_archived
            && !self.needs_login(cx)
            && !self.client.read(cx).shows_offline()
    }
}

/// What the view's parts draw from that is set before each time it's drawn, with no word to
/// them: where it is and how much room it has.
#[derive(Clone, PartialEq)]
pub(super) struct Surroundings {
    size: gpui::Size<Pixels>,
    in_mobile_shell: bool,
    touch_layout: bool,
    is_panel_undocked: bool,
    is_panel_card: bool,
    /// The terminal in the thread's place.
    terminal: Option<u32>,
    top_row: TopRow,
}

#[derive(Clone, PartialEq)]
pub(super) struct ConversationInput {
    layout: ContentsLayout,
    surroundings: Surroundings,
    height: Pixels,
    rows_revision: usize,
}

/// The view's parts that stay as they were drawn while what they show does (`view_part.rs`).
/// The rest of it, the composer first, is drawn on every frame of the window.
pub(super) struct ViewParts {
    toolbar: Entity<ViewPart<AgentView, Surroundings>>,
    conversation: Entity<ViewPart<AgentView, ConversationInput>>,
    /// The thread's panel at its side; over the conversation it's as tall as what's in it,
    /// which only drawing it tells.
    docked_panel: Entity<ViewPart<AgentView, (Surroundings, bool)>>,
}

impl ViewParts {
    pub(super) fn new(cx: &mut Context<AgentView>) -> Self {
        Self {
            toolbar: ViewPart::new(
                |view, _, _, cx| view.render_toolbar(cx).into_any_element(),
                cx,
            ),
            conversation: ViewPart::new(AgentView::render_conversation, cx),
            docked_panel: ViewPart::new(
                |view, (_, is_new_thread), window, cx| {
                    let placement = PanelPlacement::Docked;
                    view.render_thread_panel(*is_new_thread, placement, window, cx)
                        .unwrap_or_else(|| gpui::Empty.into_any_element())
                },
                cx,
            ),
        }
    }

    /// Each part, by its name.
    #[cfg(test)]
    pub(super) fn ids_for_test(&self) -> [(&'static str, gpui::EntityId); 3] {
        [
            ("toolbar", self.toolbar.entity_id()),
            ("conversation", self.conversation.entity_id()),
            ("thread panel", self.docked_panel.entity_id()),
        ]
    }
}

/// What the view's render works out before its size is known, for its contents.
#[derive(Clone, Copy, PartialEq)]
struct ContentsLayout {
    has_rows: bool,
    is_connecting: bool,
    needs_login: bool,
    /// A subthread the user can't message: no composer.
    is_read_only: bool,
    is_drawer_full_screen: bool,
    shows_new_thread_screen: bool,
}

impl Render for AgentView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The view follows the window it is in, which tests resize.
        self.in_mobile_shell = crate::responsive::has_phone_chrome(window);
        self.touch_layout = crate::responsive::is_touch_layout(window);
        self.sync_thinking(cx);
        self.is_panel_card = crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .thread_panel
            == crate::app_settings::ThreadPanelStyle::Card;
        let placeholder: SharedString = if self.is_subthread(cx) {
            super::SUBTHREAD_PLACEHOLDER.into()
        } else if self.in_mobile_shell {
            format!("Message {}…", self.agent_name(cx)).into()
        } else {
            super::COMPOSER_PLACEHOLDER.into()
        };
        self.sync_prompt_suggestion(placeholder, cx);
        if let Some((images, index, composer_image)) = self.pending_image_viewer.take() {
            self.open_image_viewer(images, index, composer_image, window, cx);
        }
        // Until it's drawn again below, if it is.
        self.composer_bounds.set(None);
        if !self.in_mobile_shell && self.drawer.is_some() {
            self.drop_drawer(cx);
        }
        self.refocus_after_drawer(window, cx);
        self.show_new_phone_dock(window, cx);
        self.refocus_after_files(window, cx);
        self.refocus_after_cards(window, cx);
        // The panel comes and goes with its button and with the room there is.
        self.tell_explorer_if_shown(cx);
        self.sync_mention_query(cx);
        let menu_open = self.mention_query.is_some() || self.has_matching_commands(cx);
        self.composer
            .update(cx, |composer, cx| composer.set_menu_open(menu_open, cx));
        // The thread is Zed's center pane: the editor's color, between the docks' panel color.
        let thread_background = cx.theme().colors().editor_background;
        let entry_count = self.thread.read(cx).entries().len();
        let has_rows = entry_count > 0 || !self.render_tail_rows(window, cx).is_empty();
        let is_connecting = self.thread.read(cx).status() == &ConnectionStatus::Connecting;
        let needs_login = self.needs_login(cx);

        let parent = self.parent(cx);
        let is_subthread = self.is_subthread(cx);
        let is_drawer_full_screen = (self.drawer_full_screen || self.in_mobile_shell)
            && self.is_drawer_open
            && self.drawer.is_some();
        // A thread that never had a session has no history to load, so it shows the new
        // thread screen while its agent starts too, and so does a draft (but a fork's), which
        // has had nothing sent: one made in another's place, with another agent, takes its
        // place at once rather than showing "Loading…" until its agent answers.
        let is_never_opened = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .is_some_and(|thread| {
                // One started with its first message, whose session is still opening, has
                // a conversation, which would replace the new thread screen a moment later.
                // So does one that moved here, whose session is made with its next message.
                (thread.session_id.is_none()
                    && thread.moves.is_empty()
                    && !self.is_opening_at_work(cx))
                    || (thread.is_draft && thread.forked_from.is_none())
            });
        let is_new_thread = !has_rows
            && self.thread.read(cx).state.queued_messages.is_empty()
            && (!is_connecting || is_never_opened)
            && !needs_login
            && !is_subthread
            && !self.is_archived
            && !self.client.read(cx).shows_offline();
        if is_new_thread && self.client.read(cx).is_online() {
            self.load_new_thread_git(cx);
        }
        let shows_new_thread_screen = is_new_thread || self.is_fresh_fork(cx);
        self.is_on_new_thread_screen = shows_new_thread_screen && !self.is_fresh_fork(cx);
        if needs_login && !has_rows {
            let account = self.login_account(cx);
            self.login
                .update(cx, |login, cx| login.set_account(account, cx));
        }

        // Once the login is done, the card's keys go to the message.
        if !self.shows_login_card(cx) && self.login.focus_handle(cx).contains_focused(window, cx) {
            window.focus(&Focusable::focus_handle(self, cx), cx);
        }

        let layout = ContentsLayout {
            has_rows,
            is_connecting,
            needs_login,
            is_read_only: !self.takes_messages(cx),
            is_drawer_full_screen,
            shows_new_thread_screen,
        };
        let view = cx.entity();

        v_flex()
            // The keys act on what's seen: with a terminal in the thread's place, none answers a
            // request there or dictates into its composer.
            .when(self.terminal_in_place().is_none(), |this| {
                this.key_context(THREAD_KEY_CONTEXT)
                    // Dictation's keys work wherever focus is in the thread, not only in the
                    // composer: 🌐 held in the conversation or the panel dictates into the
                    // composer too (the user's word of December 16, 2026). Modifier changes go
                    // only along the focus's path, so they're heard here, at the thread's root.
                    .on_key_up(cx.listener(Self::dictation_key_up))
                    .on_modifiers_changed(cx.listener(Self::dictation_modifiers_changed))
                    .capture_key_down(cx.listener(Self::dictation_key_down))
            })
            // Otherwise clicking the conversation would take focus from the message editor.
            // On a phone it's tracked too, so a tap on the conversation can collapse the
            // composer onto it, and it keeps the focus as the phone is turned on its side:
            // without one no button's action would reach the app.
            .when(
                !self.takes_messages(cx)
                    || self.in_mobile_shell
                    || self.focus_handle.is_focused(window),
                |this| this.track_focus(&self.focus_handle),
            )
            // Escape closes the panel floating over the conversation before it reaches the
            // composer, where it would stop the turn. The composer's own menus, under the
            // keys, close first, and a search in the panel's files clears first.
            .capture_action(cx.listener(|this, _: &menu::Cancel, window, cx| {
                if this.phone_sheet.is_some() {
                    this.close_phone_sheet(cx);
                    cx.stop_propagation();
                    return;
                }
                let has_composer_menu = this.mention_query.is_some()
                    || this.has_matching_commands(cx)
                    || this.composer.read(cx).has_edit_menu();
                if this.is_inspector_floating
                    && !this.is_inspector_inline()
                    && this.shows_inspector()
                    && !has_composer_menu
                    && !this.is_searching_files(window, cx)
                {
                    this.close_floating_panel(cx);
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &FocusMessageEditor, window, cx| {
                window.focus(&Focusable::focus_handle(this, cx), cx)
            }))
            .when_some(parent, |this, parent| {
                this.on_action(cx.listener(move |this, _: &OpenParentThread, _, cx| {
                    this.open_thread(parent, cx)
                }))
            })
            .when_some(
                self.full_screen_parent(cx)
                    .filter(|_| !self.takes_messages(cx)),
                |this, parent| {
                    this.on_action(cx.listener(move |this, _: &menu::Cancel, _, cx| {
                        this.open_thread(parent, cx)
                    }))
                },
            )
            // Only where it can go: the command palette lists what's handled.
            .when(self.can_move_to_another_machine(cx), |this| {
                this.on_action(cx.listener(|_, _: &MoveToAnotherMachine, _, cx| {
                    cx.emit(AgentViewEvent::MoveToMachine { to: None })
                }))
            })
            // Each only while a request takes it, as the command palette lists what's handled.
            .when(
                self.can_answer_first_request(acp::PermissionOptionKind::AllowOnce, cx),
                |this| {
                    this.on_action(cx.listener(|this, _: &AllowOnce, _, cx| {
                        this.answer_first_request(acp::PermissionOptionKind::AllowOnce, cx)
                    }))
                },
            )
            .when(
                self.can_answer_first_request(acp::PermissionOptionKind::AllowAlways, cx),
                |this| {
                    this.on_action(cx.listener(|this, _: &AllowAlways, _, cx| {
                        this.answer_first_request(acp::PermissionOptionKind::AllowAlways, cx)
                    }))
                },
            )
            .when(
                self.can_answer_first_request(acp::PermissionOptionKind::RejectOnce, cx),
                |this| {
                    this.on_action(cx.listener(|this, _: &RejectOnce, _, cx| {
                        this.answer_first_request(acp::PermissionOptionKind::RejectOnce, cx)
                    }))
                },
            )
            .on_action(cx.listener(Self::find_in_thread))
            .on_action(cx.listener(Self::scroll_to_previous_message))
            .on_action(cx.listener(Self::scroll_to_next_message))
            .when(self.has_own_panel(), |this| {
                this.on_action(
                    cx.listener(|this, _: &ToggleThreadDetails, _, cx| this.toggle_details(cx)),
                )
            })
            .when(self.can_start_subchat(cx), |this| {
                this.on_action(cx.listener(|this, _: &StartSubchat, _, cx| this.start_subchat(cx)))
            })
            .when(self.find.is_some(), |this| {
                this.on_action(cx.listener(Self::dismiss_thread_search))
                    .on_action(cx.listener(Self::select_next_thread_match))
                    .on_action(cx.listener(Self::select_previous_thread_match))
                    .on_action(cx.listener(|this, _: &ToggleCaseSensitive, _, cx| {
                        this.toggle_find_option(
                            |options| options.case_sensitive = !options.case_sensitive,
                            cx,
                        )
                    }))
                    .on_action(cx.listener(|this, _: &ToggleWholeWord, _, cx| {
                        this.toggle_find_option(
                            |options| options.whole_word = !options.whole_word,
                            cx,
                        )
                    }))
                    .on_action(cx.listener(|this, _: &ToggleRegex, _, cx| {
                        this.toggle_find_option(|options| options.regex = !options.regex, cx)
                    }))
            })
            .size_full()
            .bg(thread_background)
            .map(|this| TopRow::get(cx).round_thread(this))
            .when(!self.is_panel_tab, |this| {
                this.on_action(cx.listener(Self::open_in_editor))
            })
            // The header and composer leave parts out as the view narrows, so its contents
            // are built for the size it was given.
            .child(container_query(move |size, window, cx| {
                view.update(cx, |view, cx| {
                    (view.view_width, view.view_height) = (size.width, size.height);
                    view.rem_size = window.rem_size();
                    view.render_contents(layout, window, cx)
                })
            }))
    }
}
