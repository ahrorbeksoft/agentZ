//! The title bar's Waiting list (`design/next-ideas`, topic 3 B), modeled on herdr's
//! priority-sorted agent panel: everything waiting for the user, oldest first, opening threads
//! without closing so the user can go down the queue.

use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gpui::{
    AnyView, App, ClickEvent, Context, CursorStyle, DismissEvent, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, FontWeight, KeyBinding, MouseButton, ScrollHandle, Subscription, Task,
    Window,
};
use ui::{Clickable, ListItem, ListItemSpacing, Toggleable, WithScrollbar as _, prelude::*};

use crate::machines::{Machines, ThreadKey, WaitingThread};
use crate::project_info::render_project_icon;
use crate::project_store::ThreadStatus;
use crate::sidebar::{format_relative_time, render_chat_icon, render_folder_icon};

const KEY_CONTEXT: &str = "WaitingList";
/// As the sidebar's activity times: a minute doesn't need the list redrawn every second.
const REFRESH_INTERVAL: Duration = Duration::from_secs(30);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// The title bar button's trigger: the mock's small warning-colored pill, a bell and the
/// count. `ButtonLike` can't round fully, so this is its one custom control.
#[derive(IntoElement)]
pub(crate) struct WaitingTrigger {
    id: ElementId,
    count: usize,
    selected: bool,
    cursor: CursorStyle,
    tooltip: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>>,
    on_click: Option<ClickHandler>,
}

impl WaitingTrigger {
    pub(crate) fn new(id: impl Into<ElementId>, count: usize) -> Self {
        Self {
            id: id.into(),
            count,
            selected: false,
            cursor: CursorStyle::PointingHand,
            tooltip: None,
            on_click: None,
        }
    }

    pub(crate) fn tooltip(
        mut self,
        tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        self.tooltip = Some(Box::new(tooltip));
        self
    }
}

impl Clickable for WaitingTrigger {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    fn cursor_style(mut self, cursor_style: CursorStyle) -> Self {
        self.cursor = cursor_style;
        self
    }
}

impl Toggleable for WaitingTrigger {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl RenderOnce for WaitingTrigger {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let warning = cx.theme().status().warning;
        let background = warning.opacity(if self.selected { 0.22 } else { 0.14 });
        let count_selector = format!("waiting-count-{}", self.count);
        h_flex()
            .id(self.id)
            .debug_selector(move || count_selector)
            .role(gpui::Role::Button)
            .aria_label(match self.count {
                1 => "1 thread waiting".to_string(),
                count => format!("{count} threads waiting"),
            })
            .h(px(22.))
            .px_2()
            .gap_1()
            .rounded_full()
            .bg(background)
            .cursor(self.cursor)
            .hover(move |trigger| trigger.bg(warning.opacity(0.22)))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .when_some(self.on_click, |trigger, on_click| {
                trigger.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    (on_click)(event, window, cx);
                })
            })
            .when_some(
                self.tooltip.filter(|_| !self.selected),
                |trigger, tooltip| trigger.tooltip(move |window, cx| tooltip(window, cx)),
            )
            .child(
                Icon::new(IconName::Bell)
                    .size(IconSize::XSmall)
                    .color(Color::Custom(warning)),
            )
            .child(
                Label::new(self.count.to_string())
                    .size(LabelSize::Small)
                    .weight(FontWeight::MEDIUM)
                    .color(Color::Custom(warning)),
            )
    }
}

/// The popover the Waiting button opens. It keeps focus after opening a thread, so Enter and
/// the arrow keys keep walking the list; Escape, the button or a click outside closes it.
pub(crate) struct WaitingList {
    machines: Entity<Machines>,
    open_thread: Rc<dyn Fn(ThreadKey, &mut Window, &mut App) -> Option<FocusHandle>>,
    focus_handle: FocusHandle,
    opened_focus: Option<FocusHandle>,
    rows: Vec<WaitingThread>,
    selected_index: usize,
    scroll_handle: ScrollHandle,
    _refresh: Option<Task<()>>,
    _machines_subscription: Subscription,
    _dismiss_subscription: Subscription,
}

impl EventEmitter<DismissEvent> for WaitingList {}

impl Focusable for WaitingList {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl WaitingList {
    pub(crate) fn new(
        open_thread: impl Fn(ThreadKey, &mut Window, &mut App) -> Option<FocusHandle> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let machines = Machines::global(cx);
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let machines_subscription = cx.observe(&machines, |this, _, cx| {
            if this.update_rows(cx) {
                cx.emit(DismissEvent);
            }
        });
        // The button's own close click emits DismissEvent inside PopoverMenu rather than
        // calling close, so every dismissal goes through this one focus handoff.
        let dismiss_subscription = window.subscribe(&cx.entity(), cx, |this, _, window, cx| {
            if let Some(focus) = this.read(cx).opened_focus.clone() {
                window.focus(&focus, cx);
            }
        });
        let mut this = Self {
            machines,
            open_thread: Rc::new(open_thread),
            focus_handle,
            opened_focus: None,
            rows: Vec::new(),
            selected_index: 0,
            scroll_handle: ScrollHandle::new(),
            _refresh: None,
            _machines_subscription: machines_subscription,
            _dismiss_subscription: dismiss_subscription,
        };
        if this.update_rows(cx) {
            cx.emit(DismissEvent);
        }
        this.schedule_refresh(cx);
        this
    }

    fn schedule_refresh(&mut self, cx: &mut Context<Self>) {
        self._refresh = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REFRESH_INTERVAL).await;
            this.update(cx, |this, cx| {
                this.schedule_refresh(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Reads the queue again, keeping the same row selected while it's still waiting. When
    /// the selected one leaves (a finished turn opens and is seen), the row that moves up is
    /// selected next; with nothing left, the list closes with the button.
    /// Returns whether the list has emptied and must close.
    fn update_rows(&mut self, cx: &mut Context<Self>) -> bool {
        let selected = self.rows.get(self.selected_index).map(|row| row.key);
        self.rows = self.machines.read(cx).waiting_for_user(cx);
        if self.rows.is_empty() {
            return true;
        }
        self.selected_index = selected
            .and_then(|selected| self.rows.iter().position(|row| row.key == selected))
            .unwrap_or(self.selected_index)
            .min(self.rows.len() - 1);
        self.scroll_to_selection();
        cx.notify();
        false
    }

    fn scroll_to_selection(&self) {
        if !self.rows.is_empty() {
            self.scroll_handle.scroll_to_item(self.selected_index);
        }
    }

    fn select_next(&mut self, _: &menu::SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        if !self.rows.is_empty() {
            self.selected_index = (self.selected_index + 1) % self.rows.len();
            self.scroll_to_selection();
            cx.notify();
        }
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.rows.is_empty() {
            self.selected_index = self
                .selected_index
                .checked_sub(1)
                .unwrap_or(self.rows.len() - 1);
            self.scroll_to_selection();
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        self.open(self.selected_index, window, cx);
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        self.close(cx);
    }

    /// Closing lands in the thread the list last opened, not in the one the user happened to
    /// leave when the list opened: the keyboard queue's next step is answering what it opened.
    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    /// Opens the row but deliberately neither dismisses nor moves focus to the thread yet:
    /// the list is the thing the user is going down. Closing it lands in the thread opened.
    fn open(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        let key = row.key;
        if let Some(focus) = (self.open_thread)(key, window, cx) {
            self.opened_focus = Some(focus);
        }
        window.focus(&self.focus_handle, cx);
        if self.update_rows(cx) {
            self.close(cx);
        }
    }

    fn status_label(status: ThreadStatus) -> &'static str {
        match status {
            ThreadStatus::PendingApproval => "Pending Approval",
            ThreadStatus::AwaitingInput => "Awaiting Input",
            ThreadStatus::Completed => "Finished, unseen",
            ThreadStatus::Working => "Working",
            ThreadStatus::Waiting => "Waiting",
        }
    }

    fn status_color(status: ThreadStatus) -> Color {
        match status {
            ThreadStatus::PendingApproval => Color::Warning,
            ThreadStatus::AwaitingInput => crate::sidebar::AWAITING_INPUT_COLOR,
            ThreadStatus::Completed => Color::Success,
            ThreadStatus::Working => Color::Info,
            ThreadStatus::Waiting => Color::Muted,
        }
    }

    fn render_row(&self, index: usize, row: &WaitingThread, cx: &mut Context<Self>) -> AnyElement {
        let machines = self.machines.read(cx);
        let machine = machines.label(row.key.machine, cx);
        let project_name = if row.thread.is_chat() {
            "Chat".into()
        } else if let Some(project) = &row.project {
            machines.project_label(row.key.machine, project, cx)
        } else {
            "Unknown project".into()
        };
        let icon = match (&row.thread, &row.project) {
            (thread, _) if thread.is_chat() => render_chat_icon(),
            (_, Some(project)) => render_project_icon(row.key.machine, project, px(14.), cx),
            _ => render_folder_icon(),
        };
        let selector = format!(
            "waiting-row-{}-{}",
            row.key.machine.slug(),
            row.key.thread.0
        );
        let status = Self::status_label(row.status);
        let waited = format_relative_time(row.since, SystemTime::now());
        let title = row.thread.title.clone();
        let accessible_label =
            format!("{status}, waited {waited}, {title}, {project_name}, {machine}");
        ListItem::new(("waiting-list-row", index))
            .inset(true)
            .spacing(ListItemSpacing::Sparse)
            .toggle_state(index == self.selected_index)
            .aria_role(gpui::Role::MenuItem)
            .aria_label(accessible_label)
            .when(index == self.selected_index, |item| {
                item.aria_active_descendant()
            })
            .child(
                v_flex()
                    .debug_selector(move || selector)
                    .w_full()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Label::new(status)
                                    .size(LabelSize::Small)
                                    .weight(FontWeight::MEDIUM)
                                    .color(Self::status_color(row.status)),
                            )
                            .child(
                                Label::new(format!("· {waited}"))
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .mt_0p5()
                            .gap_1p5()
                            .child(icon)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Label::new(title).size(LabelSize::Default).truncate()),
                            )
                            .child(
                                Label::new(machine)
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                            ),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.selected_index = index;
                this.open(index, window, cx);
            }))
            .into_any_element()
    }
}

impl Render for WaitingList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| self.render_row(index, row, cx))
            .collect::<Vec<_>>();
        v_flex()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .debug_selector(|| "waiting-list".into())
            // Like Zed's menus, a click anywhere outside closes it.
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close(cx)))
            .w(rems(24.))
            .elevation_3(cx)
            .overflow_hidden()
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(
                h_flex()
                    .px_2()
                    .py_2()
                    .child(
                        Label::new("Waiting for you · oldest first")
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(div().flex_1())
                    .child(
                        Label::new("↑↓ ↵")
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    ),
            )
            .child(
                // The scrollbar sits on this non-scrolling wrapper so it stays put, as in Zed.
                div()
                    .id("waiting-list-scroll")
                    .child(
                        v_flex()
                            .id("waiting-list-rows")
                            .max_h(rems(22.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .p_1()
                            .children(rows),
                    )
                    .vertical_scrollbar_for(&self.scroll_handle, window, cx),
            )
    }
}
