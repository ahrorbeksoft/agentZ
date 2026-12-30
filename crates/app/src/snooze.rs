//! Snoozing a thread, as t3code does: the menu of the user's options (`SnoozeMenuButton`;
//! `options.rs` works out their times, and Settings › Threads edits them), and Custom…'s
//! dialog, with only its Duration mode (`CustomSnoozeDialog`).

use std::rc::Rc;
use std::time::{Duration, SystemTime};

use agentz_protocol::accounts::used_up_window;
use agentz_protocol::agents::AgentId;
use anyhow::{Context as _, Result};
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    Subscription,
};
use projects::Thread;
use text_input::{TextInput, TextInputEvent};
use ui::{ContextMenu, DropdownMenu, IconPosition, prelude::*};
use util::ResultExt as _;

use crate::machines::{Machines, ThreadKey};
use crate::server_client::ServerClient;

use crate::app_settings::AppSettingsStore;
use crate::confirm_dialog::CONFIRM_WIDTH;
use crate::controls::{error_line, field_label};
use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_footer, dialog_heading, dialog_input,
    dialog_surface, footer_button,
};
use crate::times::format_moment;

pub mod options;

use options::{SnoozePreset, snooze_presets};

const KEY_CONTEXT: &str = "CustomSnoozeModal";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

/// When the thread's account's used-up limit resets, for the menu's "Until the limit resets".
pub fn limit_reset(thread: &Thread, client: &ServerClient, now: SystemTime) -> Option<SystemTime> {
    let accounts = client.accounts(&AgentId::new(thread.agent_id.clone()?));
    let status = accounts.status(thread.account)?;
    used_up_window(&status.status.windows, now)?
        .resets_at
        .filter(|resets_at| *resets_at > now)
}

/// Snoozes the thread from this app, which offers to undo it for a moment.
pub fn snooze_thread(thread: ThreadKey, until: SystemTime, cx: &mut App) -> Result<()> {
    let store = Machines::global(cx)
        .read(cx)
        .projects(thread.machine, cx)
        .context("the thread's machine is gone")?;
    store.update(cx, |store, cx| {
        store.snooze_thread(thread.thread, until, cx)
    })
}

/// t3code's snooze menu: "Until the limit resets" first while the thread's account has a limit
/// used up, then the user's options, each with its time on the right, Indefinitely, then
/// Custom…. Several selected threads are snoozed together.
pub fn snooze_menu(
    mut menu: ContextMenu,
    threads: Rc<[ThreadKey]>,
    limit_reset: Option<SystemTime>,
    on_custom: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> ContextMenu {
    let now = crate::clock::now();
    if let Some(resets_at) = limit_reset {
        menu = add_preset(menu, threads.clone(), limit_reset_preset(resets_at, now)).separator();
    }
    for preset in offered_presets(now, cx) {
        menu = add_preset(menu, threads.clone(), preset);
    }
    menu.separator().custom_entry(
        |_, _| {
            div()
                .debug_selector(|| "snooze-custom".into())
                .child(Label::new("Custom…"))
                .into_any_element()
        },
        on_custom,
    )
}

/// The user's options with their times now, and Indefinitely.
pub fn offered_presets(now: SystemTime, cx: &App) -> Vec<SnoozePreset> {
    let settings = AppSettingsStore::global(cx).read(cx).settings();
    snooze_presets(&settings.snooze_options, now)
}

/// The preset for when the thread's used-up limit resets, which goes first.
pub fn limit_reset_preset(resets_at: SystemTime, now: SystemTime) -> SnoozePreset {
    SnoozePreset {
        id: "limit-reset".into(),
        label: "Until the limit resets".into(),
        when: format_moment(resets_at, now),
        until: resets_at,
        after: None,
    }
}

/// When a preset picked now wakes the thread: one of a length counts from the pick, not from
/// when its menu opened.
pub fn snoozed_until(until: SystemTime, after: Option<Duration>) -> SystemTime {
    after.map_or(until, |after| crate::clock::now() + after)
}

fn add_preset(menu: ContextMenu, threads: Rc<[ThreadKey]>, preset: SnoozePreset) -> ContextMenu {
    let SnoozePreset {
        id,
        label,
        when,
        until,
        after,
    } = preset;
    menu.custom_entry(
        move |_, _| {
            h_flex()
                .debug_selector(|| format!("snooze-{id}"))
                .w_full()
                .gap_4()
                .justify_between()
                .child(Label::new(label.clone()))
                .child(Label::new(when.clone()).color(Color::Muted))
                .into_any_element()
        },
        move |_, cx| {
            let until = snoozed_until(until, after);
            for thread in threads.iter() {
                snooze_thread(*thread, until, cx).log_err();
            }
        },
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SnoozeUnit {
    Minutes,
    Hours,
    Days,
}

impl SnoozeUnit {
    pub(crate) const ALL: [Self; 3] = [Self::Minutes, Self::Hours, Self::Days];

    /// The largest unit `minutes` is a whole number of.
    pub(crate) fn of_minutes(minutes: u32) -> Self {
        [Self::Days, Self::Hours]
            .into_iter()
            .find(|unit| minutes > 0 && minutes.is_multiple_of(unit.minutes()))
            .unwrap_or(Self::Minutes)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Minutes => "minutes",
            Self::Hours => "hours",
            Self::Days => "days",
        }
    }

    /// Its label after `amount`, as in "1 hour".
    pub(crate) fn label_after(self, amount: &str) -> &'static str {
        let label = self.label();
        match amount.trim() {
            "1" => label.strip_suffix('s').unwrap_or(label),
            _ => label,
        }
    }

    pub(crate) fn minutes(self) -> u32 {
        match self {
            Self::Minutes => 1,
            Self::Hours => 60,
            Self::Days => 24 * 60,
        }
    }

    fn length(self) -> Duration {
        Duration::from_secs(u64::from(self.minutes()) * 60)
    }
}

/// The longest a thread snoozes: about ten years. A time past what a date can hold would end
/// the app as it's drawn, a few held keys away.
const LONGEST_SNOOZE: Duration = Duration::from_secs(10 * 366 * 24 * 60 * 60);

/// How long "Snooze for `amount` `unit`" is, when the amount is a positive number that isn't
/// past [`LONGEST_SNOOZE`].
fn snooze_duration(amount: &str, unit: SnoozeUnit) -> Option<Duration> {
    let amount: f64 = amount.trim().parse().ok()?;
    if !amount.is_finite() || amount <= 0. {
        return None;
    }
    Duration::try_from_secs_f64(amount * unit.length().as_secs_f64())
        .ok()
        .filter(|duration| !duration.is_zero() && *duration <= LONGEST_SNOOZE)
}

/// Custom… from the snooze menu: t3code's dialog in its Duration mode, "Snooze for" an amount
/// of minutes, hours or days.
pub struct CustomSnoozeModal {
    threads: Vec<ThreadKey>,
    amount_input: Entity<TextInput>,
    unit: SnoozeUnit,
    error: Option<SharedString>,
    _subscription: Subscription,
}

impl EventEmitter<DismissEvent> for CustomSnoozeModal {}

/// The dialog's Edit Snooze Options: Settings › Threads, where they're edited, in its place.
pub struct EditSnoozeOptions;

impl EventEmitter<EditSnoozeOptions> for CustomSnoozeModal {}

impl Focusable for CustomSnoozeModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.amount_input.focus_handle(cx)
    }
}

impl CustomSnoozeModal {
    pub fn new(threads: Vec<ThreadKey>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let amount_input = cx.new(|cx| TextInput::new("2", cx));
        // t3code starts at 2 hours, selected so typing replaces it.
        amount_input.update(cx, |input, cx| {
            input.set_text("2", cx);
            input.select_all_text(cx);
        });
        let subscription = cx.subscribe(&amount_input, |this, _, _: &TextInputEvent, cx| {
            this.error = None;
            cx.notify();
        });
        window.focus(&amount_input.focus_handle(cx), cx);
        Self {
            threads,
            amount_input,
            unit: SnoozeUnit::Hours,
            error: None,
            _subscription: subscription,
        }
    }

    fn duration(&self, cx: &App) -> Option<Duration> {
        snooze_duration(self.amount_input.read(cx).text(), self.unit)
    }

    fn set_unit(&mut self, unit: SnoozeUnit, cx: &mut Context<Self>) {
        self.unit = unit;
        self.error = None;
        cx.notify();
    }

    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        let Some(duration) = self.duration(cx) else {
            self.error = Some("Enter a positive duration of up to 10 years.".into());
            cx.notify();
            return;
        };
        let until = crate::clock::now() + duration;
        let snoozed = self
            .threads
            .iter()
            .try_for_each(|thread| snooze_thread(*thread, until, cx));
        match snoozed {
            Ok(()) => cx.emit(DismissEvent),
            Err(error) => {
                self.error = Some(format!("Couldn't snooze it: {error:#}").into());
                cx.notify();
            }
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }
}

impl Render for CustomSnoozeModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = crate::clock::now();
        let hint = match (&self.error, self.duration(cx)) {
            (Some(error), _) => Some(error_line(error.clone()).into_any_element()),
            (None, Some(duration)) => Some(
                Label::new(format!("Until {}", format_moment(now + duration, now)))
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
            ),
            (None, None) => None,
        };
        let modal = cx.weak_entity();
        let current = self.unit;
        let unit_menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for unit in SnoozeUnit::ALL {
                let modal = modal.clone();
                menu = menu.toggleable_entry(
                    unit.label(),
                    unit == current,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        modal
                            .update(cx, |modal, cx| modal.set_unit(unit, cx))
                            .log_err();
                    },
                );
            }
            menu
        });
        dialog_surface(DialogFrame::Card, CONFIRM_WIDTH, window, cx)
            .key_context(KEY_CONTEXT)
            .debug_selector(|| "custom-snooze-modal".into())
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(
                dialog_body(window)
                    .child(dialog_heading(
                        "Custom snooze",
                        if self.threads.len() > 1 {
                            "Choose when the threads come back to the list."
                        } else {
                            "Choose when the thread comes back to the list."
                        },
                        window,
                        cx,
                    ))
                    .child(
                        v_flex()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(field_label("Snooze for"))
                                    .child(
                                        dialog_input(
                                            &self.amount_input,
                                            self.error.is_some() && self.duration(cx).is_none(),
                                            window,
                                            cx,
                                        )
                                        .debug_selector(|| "custom-snooze-amount".into())
                                        .w(px(60.)),
                                    )
                                    .child(
                                        div().debug_selector(|| "custom-snooze-unit".into()).child(
                                            DropdownMenu::new(
                                                "custom-snooze-unit",
                                                self.unit.label(),
                                                unit_menu,
                                            )
                                            .trigger_size(ButtonSize::Medium)
                                            .trigger_icon(IconName::ChevronDown),
                                        ),
                                    ),
                            )
                            .children(hint),
                    ),
            )
            .child(dialog_footer(
                Some(
                    h_flex()
                        .child(footer_button(
                            "custom-snooze-edit-options",
                            "Edit Snooze Options",
                            FooterRole::Cancel,
                            false,
                            cx.listener(|_, _, _, cx| cx.emit(EditSnoozeOptions)),
                            window,
                        ))
                        .into_any_element(),
                ),
                vec![
                    footer_button(
                        "custom-snooze-cancel",
                        "Cancel",
                        FooterRole::Cancel,
                        false,
                        cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                        window,
                    ),
                    footer_button(
                        "custom-snooze-confirm",
                        "Snooze",
                        FooterRole::Primary,
                        false,
                        cx.listener(|this, _, window, cx| this.confirm(&menu::Confirm, window, cx)),
                        window,
                    ),
                ],
                window,
                cx,
            ))
    }
}

#[cfg(test)]
mod tests {
    const MINUTE: Duration = Duration::from_secs(60);
    const HOUR: Duration = Duration::from_secs(60 * 60);
    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    use std::cell::Cell;
    use std::rc::Rc;

    use agentz_protocol::Request;
    use gpui::TestAppContext;
    use projects::{Project, ProjectId, ProjectsSnapshot, ThreadId};
    use serde_json::json;

    use super::*;
    use crate::machines::MachineId;

    #[test]
    fn a_duration_is_a_positive_amount() {
        assert_eq!(SnoozeUnit::Hours.label_after("1"), "hour");
        assert_eq!(SnoozeUnit::Hours.label_after("10"), "hours");
        assert_eq!(snooze_duration("2", SnoozeUnit::Hours), Some(2 * HOUR));
        assert_eq!(
            snooze_duration(" 1.5 ", SnoozeUnit::Hours),
            Some(90 * MINUTE)
        );
        assert_eq!(snooze_duration("3", SnoozeUnit::Days), Some(3 * DAY));
        assert_eq!(snooze_duration("3650", SnoozeUnit::Days), Some(3650 * DAY));
        // Past what a date holds, which drawing "Until …" would panic on.
        assert_eq!(snooze_duration("96000000", SnoozeUnit::Days), None);
        assert_eq!(snooze_duration("2300000000", SnoozeUnit::Hours), None);
        for amount in ["", "0", "-1", "soon", "inf", "NaN"] {
            assert_eq!(
                snooze_duration(amount, SnoozeUnit::Minutes),
                None,
                "{amount}"
            );
        }
    }

    #[gpui::test]
    fn a_custom_duration_snoozes_the_thread_until_then(cx: &mut TestAppContext) {
        let client = cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
            let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
            client.update(cx, |client, cx| client.set_online_for_test(cx));
            crate::machines::init_for_test(vec![client.clone()], cx);
            client
        });
        let store = cx.update(|cx| client.read(cx).projects().clone());
        let thread: Thread = serde_json::from_value(json!({
            "id": 1,
            "project_id": 1,
            "title": "Fix the cart",
            "agent_id": "mock",
        }))
        .expect("a thread");
        cx.update(|cx| {
            store.update(cx, |store, cx| {
                store.set_snapshot(
                    ProjectsSnapshot {
                        projects: vec![Project {
                            share_project_skills: false,
                            kept_off_skills: Vec::new(),
                            id: ProjectId(1),
                            path: "/tmp/demo".into(),
                            custom_name: None,
                            icon: None,
                            workspaces: Vec::new(),
                            repository: None,
                        }],
                        threads: vec![thread],
                        ..Default::default()
                    },
                    cx,
                )
            })
        });
        let key = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(1),
        };
        let (modal, cx) =
            cx.add_window_view(move |window, cx| CustomSnoozeModal::new(vec![key], window, cx));
        let dismissed = Rc::new(Cell::new(0));
        cx.update(|_, cx| {
            let dismissed = dismissed.clone();
            cx.subscribe(&modal, move |_, _: &DismissEvent, _| {
                dismissed.set(dismissed.get() + 1)
            })
            .detach()
        });

        // Typing replaces the 2 hours it starts with.
        cx.simulate_input("0");
        cx.simulate_keystrokes("enter");
        assert_eq!(dismissed.get(), 0);
        modal.read_with(cx, |modal, _| {
            assert_eq!(
                modal.error.as_ref().map(SharedString::as_ref),
                Some("Enter a positive duration of up to 10 years.")
            );
        });

        modal.update(cx, |modal, cx| modal.set_unit(SnoozeUnit::Days, cx));
        cx.simulate_keystrokes("backspace");
        cx.simulate_input("3");
        let before = crate::clock::now();
        cx.simulate_keystrokes("enter");
        assert_eq!(dismissed.get(), 1);
        let until = cx.update(|_, cx| {
            store
                .read(cx)
                .thread(ThreadId(1))
                .and_then(|thread| thread.snoozed_until)
                .expect("snoozed")
        });
        let off = until
            .duration_since(before + 3 * DAY)
            .unwrap_or_else(|error| error.duration());
        assert!(off < MINUTE, "until 3 days later, {off:?} off");
        let sent = cx.update(|_, cx| client.read(cx).sent_for_test());
        assert!(
            sent.iter().any(|request| matches!(
                request,
                Request::SnoozeThread { thread_id: ThreadId(1), until: sent } if *sent == until
            )),
            "{sent:?}"
        );
    }
}
