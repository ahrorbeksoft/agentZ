//! Settings › Threads › Snooze: the options every snooze menu lists, a row each, as t3code's
//! `SnoozePresetsRow`, and whether a message leaves a snoozed thread snoozed. The rows are saved
//! as they change, and sorted soonest first once focus leaves them, so none moves mid-edit.

use gpui::{
    AnyElement, App, Context, Entity, EntityId, Focusable as _, ListOffset, Subscription, Window,
    px,
};
use text_input::{TextInput, TextInputEvent};
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, Tooltip, prelude::*};
use util::ResultExt as _;

use super::defaults::reset_app_setting;
use super::rows::{
    ResetToDefault, SettingsSelect as _, render_row_with_reset, render_section, render_stacked_row,
};
use super::{Section, SettingsPage};
use crate::app_settings::{
    ClockTime, MAX_SNOOZE_MINUTES, MAX_SNOOZE_OPTIONS, SnoozeDay, SnoozeOption,
    default_snooze_options,
};
use crate::controls::text_field;
use crate::snooze::SnoozeUnit;
use crate::snooze::options::{LeftOut, left_out, sort_options};

/// Where the Threads page has the Snooze section, for Edit Snooze Options to open it at.
pub(super) const SNOOZE_SECTION: usize = 1;

const DEFAULT_TIME: ClockTime = ClockTime::on_the_hour(9);
const DEFAULT_MINUTES: u32 = 60;

/// An option's row. What's typed that isn't an amount or a time stays there, marked, over the
/// option as it was. Both fields keep what they hold while the row is of the other kind, so
/// one picked by mistake is undone by picking the first again.
pub(super) struct OptionRow {
    /// Its own while the list is sorted or loses rows, for the menus open on it.
    id: EntityId,
    option: SnoozeOption,
    unit: SnoozeUnit,
    amount: Entity<TextInput>,
    time: Entity<TextInput>,
    _subscriptions: [Subscription; 4],
}

impl OptionRow {
    fn typed_minutes(&self, cx: &App) -> Option<u32> {
        let amount: u32 = self.amount.read(cx).text().trim().parse().ok()?;
        amount
            .checked_mul(self.unit.minutes())
            .filter(|minutes| (1..=MAX_SNOOZE_MINUTES).contains(minutes))
    }

    fn typed_time(&self, cx: &App) -> Option<ClockTime> {
        self.time.read(cx).text().parse().ok()
    }

    /// The option as typed, unless it can't be one.
    fn typed(&self, cx: &App) -> Option<SnoozeOption> {
        match self.option {
            SnoozeOption::After { .. } => self
                .typed_minutes(cx)
                .map(|minutes| SnoozeOption::After { minutes }),
            SnoozeOption::At { day, .. } => self
                .typed_time(cx)
                .map(|time| SnoozeOption::At { day, time }),
        }
    }

    fn is_focused(&self, window: &Window, cx: &App) -> bool {
        [&self.amount, &self.time]
            .into_iter()
            .any(|input| input.focus_handle(cx).is_focused(window))
    }

    /// The fields as the option has them, dropping what can't be one.
    fn show_option(&self, cx: &mut App) {
        match self.option {
            SnoozeOption::After { minutes } => show(
                &self.amount,
                (minutes / self.unit.minutes()).to_string(),
                cx,
            ),
            SnoozeOption::At { time, .. } => show(&self.time, time.to_string(), cx),
        }
    }
}

fn show(input: &Entity<TextInput>, text: String, cx: &mut App) {
    if input.read(cx).text() != text.as_str() {
        input.update(cx, |input, cx| input.set_text(text, cx));
    }
}

/// Whether both lists hold the same options: their order is only how they're shown.
fn same_options(left: &[SnoozeOption], right: &[SnoozeOption]) -> bool {
    let count =
        |options: &[SnoozeOption], option| options.iter().filter(|other| *other == option).count();
    left.len() == right.len()
        && left
            .iter()
            .all(|option| count(left, option) == count(right, option))
}

/// What Add Option adds: the first of the defaults and a few more that isn't there (t3code's
/// `ADD_CANDIDATES`).
fn next_option(options: &[SnoozeOption]) -> SnoozeOption {
    default_snooze_options()
        .into_iter()
        .chain([
            SnoozeOption::After { minutes: 30 },
            SnoozeOption::At {
                day: SnoozeDay::Saturday,
                time: DEFAULT_TIME,
            },
            SnoozeOption::After { minutes: 24 * 60 },
        ])
        .find(|option| !options.contains(option))
        .unwrap_or(SnoozeOption::After {
            minutes: DEFAULT_MINUTES,
        })
}

impl SettingsPage {
    /// Threads at its Snooze section, from Custom…'s Edit Snooze Options.
    pub(crate) fn show_snooze_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_section(Section::Threads, window, cx);
        // Once the page's rows are there to scroll to.
        cx.on_next_frame(window, |this, _, cx| {
            this.content_list.scroll_to(ListOffset {
                item_ix: SNOOZE_SECTION,
                offset_in_item: px(0.),
            });
            cx.notify();
        });
    }

    /// Gives each of the settings' options a row, before the page draws. Those that changed
    /// elsewhere (another device, an agent, Reset) get new ones.
    pub(super) fn sync_snooze_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut options = self.app_settings.read(cx).settings().snooze_options.clone();
        if same_options(&options, &self.snooze_row_options()) {
            return;
        }
        sort_options(&mut options, crate::clock::now());
        let mut kept = std::mem::take(&mut self.snooze_rows);
        self.snooze_rows = options
            .into_iter()
            .map(
                |option| match kept.iter().position(|row| row.option == option) {
                    Some(index) => kept.swap_remove(index),
                    None => Self::new_snooze_row(option, window, cx),
                },
            )
            .collect();
    }

    pub(super) fn snooze_row_options(&self) -> Vec<SnoozeOption> {
        self.snooze_rows.iter().map(|row| row.option).collect()
    }

    fn new_snooze_row(
        option: SnoozeOption,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> OptionRow {
        let (minutes, time) = match option {
            SnoozeOption::After { minutes } => (minutes, DEFAULT_TIME),
            SnoozeOption::At { time, .. } => (DEFAULT_MINUTES, time),
        };
        let unit = SnoozeUnit::of_minutes(minutes);
        let input = |text: String, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut input = TextInput::new("", cx);
                input.set_text(text, cx);
                input
            })
        };
        let amount = input((minutes / unit.minutes()).to_string(), cx);
        let time = input(time.to_string(), cx);
        let changed = |this: &mut Self,
                       input: Entity<TextInput>,
                       event: &TextInputEvent,
                       cx: &mut Context<Self>| {
            if let TextInputEvent::Changed = event {
                this.snooze_row_typed(&input, cx);
            }
        };
        let left = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.leave_snooze_rows(window, cx)
        };
        let (amount_focus, time_focus) = (amount.focus_handle(cx), time.focus_handle(cx));
        let subscriptions = [
            cx.subscribe(&amount, changed),
            cx.subscribe(&time, changed),
            cx.on_blur(&amount_focus, window, left),
            cx.on_blur(&time_focus, window, left),
        ];
        OptionRow {
            id: amount.entity_id(),
            option,
            unit,
            _subscriptions: subscriptions,
            amount,
            time,
        }
    }

    fn snooze_row_typed(&mut self, input: &Entity<TextInput>, cx: &mut Context<Self>) {
        if let Some(row) = self
            .snooze_rows
            .iter_mut()
            .find(|row| row.amount == *input || row.time == *input)
            && let Some(option) = row.typed(cx)
        {
            row.option = option;
        }
        self.save_snooze_rows(cx);
    }

    /// Once no field of the list has focus, the rows go back to what's saved, soonest first. A
    /// row's menu taking the keys doesn't leave them: its row would move from under it.
    fn leave_snooze_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window
            .context_stack()
            .iter()
            .any(|context| context.contains("menu"))
        {
            return;
        }
        for row in &self.snooze_rows {
            if !row.is_focused(window, cx) {
                row.show_option(cx);
            }
        }
        if self
            .snooze_rows
            .iter()
            .any(|row| row.is_focused(window, cx))
        {
            return;
        }
        self.sort_snooze_rows();
        cx.notify();
    }

    /// Puts the keys in the row's field, which its menus and Add Option lead to: the list sorts
    /// as they leave it. On a touch screen that would bring up the keyboard, so it sorts now.
    fn edit_snooze_row(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.snooze_rows.iter().find(|row| row.id == id) else {
            return;
        };
        if crate::responsive::is_touch_layout(window) {
            window.focus(&self.focus_handle, cx);
            self.sort_snooze_rows();
            cx.notify();
            return;
        }
        let input = match row.option {
            SnoozeOption::After { .. } => &row.amount,
            SnoozeOption::At { .. } => &row.time,
        };
        input.update(cx, |input, cx| input.select_all_text(cx));
        window.focus(&input.focus_handle(cx), cx);
    }

    pub(super) fn sort_snooze_rows(&mut self) {
        let mut options = self.snooze_row_options();
        sort_options(&mut options, crate::clock::now());
        let mut rows = std::mem::take(&mut self.snooze_rows);
        for option in options {
            if let Some(index) = rows.iter().position(|row| row.option == option) {
                self.snooze_rows.push(rows.remove(index));
            }
        }
    }

    fn save_snooze_rows(&mut self, cx: &mut Context<Self>) {
        let options = self.snooze_row_options();
        let is_saved = same_options(
            &options,
            &self.app_settings.read(cx).settings().snooze_options,
        );
        if !is_saved {
            self.app_settings.update(cx, |store, cx| {
                store.update(|settings| settings.snooze_options = options, cx)
            });
        }
        cx.notify();
    }

    /// The row's option is now a while from now, or a time on `day`, with what its other field
    /// held.
    fn set_snooze_when(
        &mut self,
        id: EntityId,
        day: Option<SnoozeDay>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.snooze_rows.iter_mut().find(|row| row.id == id) else {
            return;
        };
        row.option = match day {
            None => SnoozeOption::After {
                minutes: row.typed_minutes(cx).unwrap_or(DEFAULT_MINUTES),
            },
            Some(day) => SnoozeOption::At {
                day,
                time: row.typed_time(cx).unwrap_or(DEFAULT_TIME),
            },
        };
        if day.is_none() && row.typed_minutes(cx).is_none() {
            row.unit = SnoozeUnit::of_minutes(DEFAULT_MINUTES);
        }
        row.show_option(cx);
        self.save_snooze_rows(cx);
        self.edit_snooze_row(id, window, cx);
    }

    /// The same amount of another unit, as many of it as an option can hold.
    fn set_snooze_unit(
        &mut self,
        id: EntityId,
        unit: SnoozeUnit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.snooze_rows.iter_mut().find(|row| row.id == id) else {
            return;
        };
        let SnoozeOption::After { minutes } = row.option else {
            return;
        };
        let amount = (minutes / row.unit.minutes()).min(MAX_SNOOZE_MINUTES / unit.minutes());
        row.unit = unit;
        row.option = SnoozeOption::After {
            minutes: amount * unit.minutes(),
        };
        row.show_option(cx);
        self.save_snooze_rows(cx);
        self.edit_snooze_row(id, window, cx);
    }

    pub(super) fn render_snooze_section(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let options = self.snooze_row_options();
        let reset =
            (!same_options(&options, &default_snooze_options())).then(|| -> ResetToDefault {
                let app_settings = self.app_settings.clone();
                Box::new(move |_, cx| {
                    app_settings.update(cx, |store, cx| {
                        store.update(
                            |settings| settings.snooze_options = default_snooze_options(),
                            cx,
                        )
                    })
                })
            });
        let left_out = left_out(&options, crate::clock::now());
        let rows: Vec<AnyElement> = left_out
            .into_iter()
            .enumerate()
            .map(|(index, left_out)| self.render_snooze_option(index, left_out, window, cx))
            .collect();
        let is_full = options.len() >= MAX_SNOOZE_OPTIONS;
        let list = v_flex()
            .gap_1p5()
            .children(rows)
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div().debug_selector(|| "snooze-option-add".into()).child(
                            Button::new("snooze-option-add", "Add Option")
                                .style(ButtonStyle::Subtle)
                                .label_size(LabelSize::Small)
                                .color(Color::Muted)
                                .start_icon(
                                    Icon::new(IconName::Plus)
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                )
                                .disabled(is_full)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let option = next_option(&this.snooze_row_options());
                                    let row = Self::new_snooze_row(option, window, cx);
                                    let id = row.id;
                                    this.snooze_rows.push(row);
                                    this.save_snooze_rows(cx);
                                    this.edit_snooze_row(id, window, cx);
                                })),
                        ),
                    )
                    .when(is_full, |line| {
                        line.child(muted(format!("Up to {MAX_SNOOZE_OPTIONS} options")))
                    }),
            )
            .into_any_element();
        let keep_snoozed = self.app_settings.read(cx).settings().keep_snoozed;
        let app_settings = self.app_settings.clone();
        render_section(
            "Snooze",
            vec![
                render_stacked_row(
                    "Snooze options",
                    "The choices in every snooze menu, soonest first. A weekday is the next one \
                     after today.",
                    "presets times later this evening next week remind",
                    list,
                    reset,
                    cx,
                ),
                render_row_with_reset(
                    "Keep snoozed when I send",
                    "On, a message you send to a snoozed thread leaves it snoozed. It comes back \
                     at its time, or once it needs you: a question, an approval or an error. \
                     Off, sending brings it back.",
                    div()
                        .debug_selector(|| "keep-snoozed".into())
                        .child(Switch::new("keep-snoozed", keep_snoozed.into()).on_click(
                            move |state, _, cx| {
                                let enabled = *state == ToggleState::Selected;
                                app_settings.update(cx, |store, cx| {
                                    store.update(|settings| settings.keep_snoozed = enabled, cx)
                                })
                            },
                        ))
                        .into_any_element(),
                    reset_app_setting!(self, cx, keep_snoozed),
                    cx,
                ),
            ],
            cx,
        )
    }

    fn render_snooze_option(
        &self,
        index: usize,
        left_out: Option<LeftOut>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(row) = self.snooze_rows.get(index) else {
            return gpui::Empty.into_any_element();
        };
        let id = row.id;
        let current_day = match row.option {
            SnoozeOption::After { .. } => None,
            SnoozeOption::At { day, .. } => Some(day),
        };
        let when_label = |day: Option<SnoozeDay>| day.map_or("In", SnoozeDay::label);
        let page = cx.weak_entity();
        let when = {
            let page = page.clone();
            ContextMenu::build(window, cx, move |mut menu, _, _| {
                for day in std::iter::once(None).chain(SnoozeDay::ALL.into_iter().map(Some)) {
                    let page = page.clone();
                    menu = menu.toggleable_entry(
                        when_label(day),
                        day == current_day,
                        IconPosition::End,
                        None,
                        move |window, cx| {
                            page.update(cx, |page, cx| page.set_snooze_when(id, day, window, cx))
                                .log_err();
                        },
                    );
                }
                menu
            })
        };
        let is_invalid = row.typed(cx).is_none();
        let fields = if current_day.is_none() {
            let current = row.unit;
            let units = ContextMenu::build(window, cx, move |mut menu, _, _| {
                for unit in SnoozeUnit::ALL {
                    let page = page.clone();
                    menu = menu.toggleable_entry(
                        unit.label(),
                        unit == current,
                        IconPosition::End,
                        None,
                        move |window, cx| {
                            page.update(cx, |page, cx| page.set_snooze_unit(id, unit, window, cx))
                                .log_err();
                        },
                    );
                }
                menu
            });
            h_flex()
                .gap_2()
                .child(
                    text_field(&row.amount, is_invalid, window, cx)
                        .debug_selector(move || format!("snooze-option-amount-{index}"))
                        .w(px(64.)),
                )
                .child(
                    div()
                        .debug_selector(move || format!("snooze-option-unit-{index}"))
                        .child(
                            DropdownMenu::new(("snooze-option-unit", id), current.label(), units)
                                .settings_select(),
                        ),
                )
        } else {
            h_flex().child(
                text_field(&row.time, is_invalid, window, cx)
                    .debug_selector(move || format!("snooze-option-time-{index}"))
                    .w(px(64.)),
            )
        };
        h_flex()
            .debug_selector(move || format!("snooze-option-{index}"))
            .gap_2()
            .child(
                div()
                    .debug_selector(move || format!("snooze-option-when-{index}"))
                    .child(
                        DropdownMenu::new(
                            ("snooze-option-when", id),
                            when_label(current_day),
                            when,
                        )
                        .settings_select(),
                    ),
            )
            .child(fields)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_end()
                    .children(left_out.map(|left_out| muted(left_out.label()).truncate())),
            )
            .child(
                div()
                    .flex_none()
                    .debug_selector(move || format!("snooze-option-remove-{index}"))
                    .child(
                        IconButton::new(("snooze-option-remove", id), IconName::Close)
                            .icon_size(IconSize::XSmall)
                            .tooltip(Tooltip::text("Remove Option"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                // Its field goes with it, and the page's keys need a focus.
                                if this
                                    .snooze_rows
                                    .iter()
                                    .any(|row| row.id == id && row.is_focused(window, cx))
                                {
                                    window.focus(&this.focus_handle, cx);
                                }
                                this.snooze_rows.retain(|row| row.id != id);
                                this.save_snooze_rows(cx);
                            })),
                    ),
            )
            .into_any_element()
    }
}

fn muted(text: impl Into<SharedString>) -> Label {
    Label::new(text).size(LabelSize::Small).color(Color::Muted)
}
