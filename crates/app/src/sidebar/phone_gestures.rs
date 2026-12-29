//! The phone home list's touch gestures (`design/mobile-view`, topic 14 B–D): swipe a thread
//! row for Snooze and Archive, pull the list down to refresh, and long-press a row for its menu.

use std::time::Duration;

use gpui::{
    Anchor, AnyElement, App, Axis, Bounds, Context, DismissEvent, Entity, Pixels, ScrollEvent,
    ScrollSource, Subscription, Task, TouchPhase, Window, anchored, black, deferred, div, point,
    px,
};
use ui::prelude::*;
use ui::utils::calculate_contrast_ratio;
use ui::{ContextMenu, rems_from_px};

use super::phone_home::{PhoneRow, RAISED_ROW_RADIUS};
use super::snoozing::SnoozeItem;
use super::{Sidebar, SidebarEvent};
use crate::machines::ThreadKey;
use crate::quick_loading::ask_again_icon;
use crate::touch_pan::PanStep;

pub(super) const ROW_SWIPE_SNAP: Duration = Duration::from_millis(150);
const REFRESH_HOLD: Duration = Duration::from_millis(1200);
const REFRESH_PULL: Pixels = px(56.);
const MAX_PULL: Pixels = px(96.);
const TILE_WIDTH: Pixels = px(75.);

/// The row swipe in progress or resting open. Only one row can be open.
pub(super) struct PhoneRowSwipe {
    pub(super) key: ThreadKey,
    pub(super) offset: Pixels,
    pub(super) open: bool,
    pub(super) snap_from: Option<Pixels>,
    pub(super) generation: u64,
    pub(super) snap_task: Option<Task<()>>,
}

/// The pull-to-refresh band's state.
#[derive(Default)]
pub(super) struct PhonePull {
    pub(super) pull: Pixels,
    /// The pan's vertical travel when the pull started, so travel before the list reached its
    /// top doesn't open the band in a jump.
    pub(super) pull_start: Pixels,
    pub(super) refreshing: bool,
    pub(super) task: Option<Task<()>>,
}

/// The long-press thread menu and the row it raises.
pub(super) struct PhoneThreadMenu {
    pub(super) key: ThreadKey,
    pub(super) row: PhoneRow,
    pub(super) menu: Entity<ContextMenu>,
    pub(super) row_bounds: Bounds<Pixels>,
    _subscription: Subscription,
}

impl Sidebar {
    /// Archives as the thread menu's Archive entry does, so the server's undo notice is offered.
    pub(super) fn archive_phone_row(&mut self, key: ThreadKey, cx: &mut Context<Self>) {
        if let Some(store) = self.store(key.machine, cx) {
            store.update(cx, |store, cx| store.archive_thread(key.thread, cx));
        }
        self.phone_row_swipe = None;
        cx.notify();
    }

    /// How wide the row's revealed actions are: Snooze, or Wake Now for a snoozed thread, where
    /// the thread menu offers it, and Archive, or Unarchive for an archived one.
    pub(super) fn phone_action_width(&self, key: ThreadKey, cx: &App) -> Pixels {
        let tiles = 1 + usize::from(self.snooze_item(key, cx).is_some());
        TILE_WIDTH * tiles as f32
    }

    fn is_phone_row_archived(&self, key: ThreadKey, cx: &App) -> bool {
        self.store(key.machine, cx).is_some_and(|store| {
            store
                .read(cx)
                .thread(key.thread)
                .is_some_and(|thread| thread.archived_at.is_some())
        })
    }

    /// The action at the row's end, which a full swipe takes: Archive, or for an archived thread
    /// the way back.
    fn take_phone_row_action(&mut self, key: ThreadKey, cx: &mut Context<Self>) {
        if !self.is_phone_row_archived(key, cx) {
            return self.archive_phone_row(key, cx);
        }
        if let Some(store) = self.store(key.machine, cx) {
            store.update(cx, |store, cx| store.unarchive_thread(key.thread, cx));
        }
        self.phone_row_swipe = None;
        cx.notify();
    }

    pub(super) fn phone_row_offset(&self, key: ThreadKey) -> Option<(Pixels, Option<Pixels>, u64)> {
        let swipe = self.phone_row_swipe.as_ref()?;
        (swipe.key == key).then(|| (swipe.offset, swipe.snap_from, swipe.generation))
    }

    /// The gesture handler on the list's content wrapper. Row listeners run first and name the
    /// row a touch started on; this one decides what the pan means.
    pub(super) fn phone_list_pan(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.source != ScrollSource::Touch {
            return;
        }
        if event.touch_phase == TouchPhase::Started {
            // What's searched for stays, and the list gets the keyboard's room.
            window.dismiss_virtual_keyboard();
            if self.phone_row_swipe.take().is_some() {
                cx.notify();
            }
        }
        let Some(step) = self.phone_pan.step(event) else {
            return;
        };
        let released = matches!(step, PanStep::Released { .. });
        match self.phone_pan.axis() {
            Some(Axis::Horizontal) => self.phone_horizontal_pan(step, window, cx),
            Some(Axis::Vertical) => self.phone_vertical_pan(step, event, window, cx),
            None => {}
        }
        if released {
            self.phone_pan_row = None;
        }
    }

    fn phone_horizontal_pan(&mut self, step: PanStep, window: &mut Window, cx: &mut Context<Self>) {
        // A horizontal finger pan must never become a vertical scroll in the list.
        cx.stop_propagation();
        let width = window.viewport_size().width;
        let key = self.phone_pan_row;
        // As the thread menu, which archives neither a terminal nor a thread in no project.
        // Nor is there anything to swipe to while its machine is offline.
        let row_is_thread = key.is_some_and(|key| {
            !self.machines.read(cx).shows_offline(key.machine, cx)
                && self
                    .store(key.machine, cx)
                    .and_then(|store| store.read(cx).thread(key.thread))
                    .is_some_and(|thread| thread.can_snooze() || thread.archived_at.is_some())
        });
        match step {
            PanStep::Moved => {
                if row_is_thread && let Some(key) = key {
                    let travel = self.phone_pan.travel().x.clamp(-width, px(0.));
                    if travel < px(0.) {
                        let generation = self
                            .phone_row_swipe
                            .as_ref()
                            .map_or(0, |swipe| swipe.generation);
                        self.phone_row_swipe = Some(PhoneRowSwipe {
                            key,
                            offset: travel,
                            open: false,
                            snap_from: None,
                            generation,
                            snap_task: None,
                        });
                        cx.notify();
                    }
                }
            }
            PanStep::Released { .. } => {
                let Some(swipe) = self.phone_row_swipe.take() else {
                    return;
                };
                let travel = swipe.offset;
                let key = swipe.key;
                let tiles = self.phone_action_width(key, cx);
                let swiped = -travel;
                if swiped > width * 0.6 {
                    self.take_phone_row_action(key, cx);
                    return;
                }
                let open = swiped > tiles * 0.5;
                let generation = swipe.generation + 1;
                self.phone_row_swipe = Some(PhoneRowSwipe {
                    key,
                    offset: if open { -tiles } else { px(0.) },
                    open,
                    snap_from: Some(travel),
                    generation,
                    snap_task: None,
                });
                let task = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(ROW_SWIPE_SNAP).await;
                    this.update(cx, |this, cx| {
                        if this
                            .phone_row_swipe
                            .as_ref()
                            .is_some_and(|swipe| swipe.generation == generation)
                        {
                            if this
                                .phone_row_swipe
                                .as_ref()
                                .is_some_and(|swipe| swipe.open)
                            {
                                if let Some(swipe) = this.phone_row_swipe.as_mut() {
                                    swipe.snap_from = None;
                                    swipe.snap_task = None;
                                }
                            } else {
                                this.phone_row_swipe = None;
                            }
                            cx.notify();
                        }
                    })
                    .ok();
                });
                if let Some(swipe) = self.phone_row_swipe.as_mut() {
                    swipe.snap_task = Some(task);
                }
                cx.notify();
            }
        }
    }

    fn phone_vertical_pan(
        &mut self,
        step: PanStep,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at_top = self.phone_home_scroll.offset().y >= px(0.);
        let downward = self.phone_pan.travel().y * 0.5;
        match step {
            PanStep::Moved => {
                if self.phone_pull.refreshing {
                    cx.stop_propagation();
                    return;
                }
                if at_top && (downward > px(0.) || self.phone_pull.pull > px(0.)) {
                    if self.phone_pull.pull == px(0.) && self.phone_pull.pull_start == px(0.) {
                        let step_y = event.delta.pixel_delta(px(1.)).y;
                        self.phone_pull.pull_start = self.phone_pan.travel().y - step_y;
                    }
                    let pulled = self.phone_pan.travel().y - self.phone_pull.pull_start;
                    self.phone_pull.pull = (pulled * 0.5).clamp(px(0.), MAX_PULL);
                    if self.phone_pull.pull > px(0.) {
                        cx.stop_propagation();
                    }
                    cx.notify();
                }
            }
            PanStep::Released { .. } => {
                if self.phone_pull.refreshing {
                    return;
                }
                let refresh = self.phone_pull.pull >= REFRESH_PULL;
                self.phone_pull.pull_start = px(0.);
                if self.phone_pull.pull == px(0.) {
                    return;
                }
                cx.stop_propagation();
                if refresh {
                    cx.emit(SidebarEvent::Refresh);
                    self.phone_pull.pull = REFRESH_PULL;
                    self.phone_pull.refreshing = true;
                    self.phone_pull.task = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(REFRESH_HOLD).await;
                        this.update(cx, |this, cx| {
                            this.phone_pull.pull = px(0.);
                            this.phone_pull.refreshing = false;
                            this.phone_pull.task = None;
                            cx.notify();
                        })
                        .ok();
                    }));
                } else {
                    self.phone_pull.pull = px(0.);
                }
                cx.notify();
            }
        }
    }

    /// The band pull-to-refresh opens between the search row and the list.
    pub(super) fn render_phone_pull_band(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pull = self.phone_pull.pull;
        if pull == px(0.) {
            return None;
        }
        let refreshing = self.phone_pull.refreshing;
        let text = if refreshing {
            let machines = self.machines.read(cx).clients().len();
            if machines == 1 {
                "Reconnecting to 1 machine…".to_string()
            } else {
                format!("Reconnecting to {machines} machines…")
            }
        } else if pull >= REFRESH_PULL {
            "Release to refresh".to_string()
        } else {
            "Pull to refresh".to_string()
        };
        Some(
            div()
                .debug_selector(|| "phone-pull-band".into())
                // GPUI sends a pan to what's under the point it started at, which is the band
                // once it has pushed a list pulled from near its top down past that point.
                .on_scroll(cx.listener(Self::phone_list_pan))
                .w_full()
                .h(pull)
                .flex_none()
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .child(ask_again_icon(IconSize::Small, refreshing))
                .child(
                    Label::new(text)
                        .size(LabelSize::Custom(rems_from_px(13_f32)))
                        .color(Color::Muted),
                )
                .into_any_element(),
        )
    }

    /// The actions revealed behind a row swiped left, flush with the row's right edge.
    pub(super) fn render_phone_row_actions(
        &self,
        key: ThreadKey,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let status = theme.status();
        let colors = theme.colors();
        let tile = |id: &'static str,
                    selector: &'static str,
                    icon: IconName,
                    label: &'static str,
                    background: gpui::Hsla| {
            let text = tile_text(background);
            div()
                .id(id)
                .debug_selector(move || selector.into())
                .w(TILE_WIDTH)
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .bg(background)
                .text_color(text)
                .cursor_pointer()
                .child(Icon::new(icon).size(ui::IconSize::Custom(rems_from_px(16_f32))))
                .child(
                    Label::new(label)
                        .size(LabelSize::Custom(rems_from_px(11_f32)))
                        .color(Color::Custom(text)),
                )
        };
        let snooze_background = colors.panel_background.blend(status.info.opacity(0.7));
        let snooze = self.snooze_item(key, cx).map(|item| match item {
            SnoozeItem::WakeNow => tile(
                "phone-row-wake",
                "phone-row-wake",
                IconName::AlarmClockOff,
                "Wake Now",
                snooze_background,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.phone_row_swipe = None;
                this.wake_thread(key, cx);
                cx.notify();
            }))
            .into_any_element(),
            SnoozeItem::Snooze(_) => tile(
                "phone-row-snooze",
                "phone-row-snooze",
                IconName::AlarmClock,
                "Snooze",
                snooze_background,
            )
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.phone_row_swipe = None;
                    this.open_snooze_menu(key, event.position(), window, cx);
                }),
            )
            .into_any_element(),
        });
        let is_archived = self.is_phone_row_archived(key, cx);
        let archive = tile(
            "phone-row-archive",
            "phone-row-archive",
            if is_archived {
                IconName::Undo
            } else {
                IconName::Archive
            },
            if is_archived { "Unarchive" } else { "Archive" },
            colors.panel_background.blend(status.warning.opacity(0.7)),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.take_phone_row_action(key, cx);
        }));
        h_flex()
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .h_full()
            .children(snooze)
            .child(archive)
            .into_any_element()
    }

    /// The menu builder a long press opens with, or none while the row is renamed or swiped.
    /// Building it reads the sidebar for a selection, so the caller runs it outside any
    /// sidebar update.
    pub(super) fn phone_thread_menu_builder(
        &self,
        row: &PhoneRow,
        cx: &mut Context<Self>,
    ) -> Option<Box<dyn Fn(&mut Window, &mut App) -> Entity<ContextMenu> + 'static>> {
        if self.renaming_thread == Some(row.key)
            || self
                .phone_row_swipe
                .as_ref()
                .is_some_and(|swipe| swipe.open || swipe.offset != px(0.))
        {
            return None;
        }
        Some(Box::new(self.card_menu(
            row.key,
            row.thread.terminal.is_some(),
            cx,
        )))
    }

    /// The menu opened, focused and kept until it dismisses, as the snooze menu is.
    pub(super) fn finish_phone_thread_menu(
        &mut self,
        row: PhoneRow,
        row_bounds: Bounds<Pixels>,
        menu: Entity<ContextMenu>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscription = self.focus_menu(&menu, |this| this.phone_thread_menu = None, window, cx);
        self.phone_thread_menu = Some(PhoneThreadMenu {
            key: row.key,
            row,
            menu,
            row_bounds,
            _subscription: subscription,
        });
    }

    /// The scrim, raised row and anchored menu for a long-pressed thread row.
    pub(super) fn render_phone_thread_menu(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu_state = self.phone_thread_menu.as_ref()?;
        let row_bounds = menu_state.row_bounds;
        let card_bounds = Bounds::new(
            point(row_bounds.origin.x + px(12.), row_bounds.origin.y),
            gpui::size(row_bounds.size.width - px(24.), row_bounds.size.height),
        );
        let colors = cx.theme().colors();
        let scrim = anchored().position(point(px(0.), px(0.))).child(
            div()
                .id("phone-thread-menu-scrim")
                .debug_selector(|| "phone-thread-menu-scrim".into())
                .w(window.viewport_size().width)
                .h(window.viewport_size().height)
                .occlude()
                .bg(black().opacity(0.6))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(menu) = this
                        .phone_thread_menu
                        .as_ref()
                        .map(|menu_state| menu_state.menu.clone())
                    {
                        menu.update(cx, |_, cx| cx.emit(DismissEvent));
                    }
                })),
        );
        let row = menu_state.row.clone();
        let raised = div()
            .absolute()
            .inset_0()
            .child(
                deferred(
                    div()
                        .size_full()
                        .child(scrim)
                        .child(
                            anchored()
                                .position(card_bounds.origin)
                                .anchor(Anchor::TopLeft)
                                .child(
                                    div()
                                        .debug_selector(|| "phone-raised-row".into())
                                        .w(card_bounds.size.width)
                                        .h(card_bounds.size.height)
                                        .rounded(RAISED_ROW_RADIUS)
                                        .bg(colors.elevated_surface_background)
                                        .overflow_hidden()
                                        .child(self.render_phone_row_content(&row, true, cx)),
                                ),
                        )
                        .child(
                            anchored()
                                .attach(card_bounds, Anchor::BottomLeft)
                                .anchor(Anchor::TopLeft)
                                .offset(point(px(0.), px(8.)))
                                .snap_to_window_with_margin(px(8.))
                                .child(
                                    div()
                                        .id(("phone-thread-menu", menu_state.key.thread.0))
                                        .debug_selector(|| "phone-thread-menu".into())
                                        .child(menu_state.menu.clone()),
                                ),
                        ),
                )
                .with_priority(1),
            )
            .into_any_element();
        Some(raised)
    }
}

/// White or black, whichever reads better on a swiped row's tile: some themes' warning and info
/// are too light for white.
fn tile_text(background: gpui::Hsla) -> gpui::Hsla {
    [gpui::white(), black()]
        .into_iter()
        .max_by(|a, b| {
            calculate_contrast_ratio(*a, background)
                .total_cmp(&calculate_contrast_ratio(*b, background))
        })
        .unwrap_or_else(black)
}
