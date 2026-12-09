//! Storage's Cleanup section (design/storage): the rules that remove archived threads and
//! finished checkouts after a while, Shared's or a machine's own, Clean build output, Clean Up
//! Now, and what the last cleanup removed.

use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::storage::{
    ArchivedCleanup, CleanupEntry, CleanupOutcome, CleanupRules, IdleCleanup, WorkspaceCleanup,
};
use gpui::{AnyElement, App, Context, Entity, Window};
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, prelude::*};
use util::ResultExt as _;

use super::super::search::wrap_section;
use super::super::sharing::MachineScope;
use super::super::{SettingsPage, render_row, render_row_with_note, render_section_with_note};
use super::{SIZE_WIDTH, format_size, long_ago, render_tag};
use crate::machines::MachineId;
use crate::server_client::ServerClient;
use crate::settings_page::rows::SettingsSelect as _;
use crate::shared_settings::SharedSection;

/// The last cleanup run's results shown; the rest are counted.
const CLEANUP_RESULTS_SHOWN: usize = 50;
const NEVER_REMOVED: &str = "Workspaces with changes, and ones a working thread or another \
                             thread still uses, are never removed.";

/// What a cleanup rule's row changes.
type SetRules = Rc<dyn Fn(CleanupRules, &mut App)>;

/// A cleanup rule's row, for its "Set on" note.
#[derive(Clone, Copy, PartialEq)]
enum CleanupRule {
    Archived,
    Deleted,
    Inactive,
    Merged,
    Unchanged,
    BuildOutput,
}

impl CleanupRule {
    const ALL: [CleanupRule; 6] = [
        CleanupRule::Archived,
        CleanupRule::Deleted,
        CleanupRule::Inactive,
        CleanupRule::Merged,
        CleanupRule::Unchanged,
        CleanupRule::BuildOutput,
    ];

    fn id(self) -> &'static str {
        match self {
            CleanupRule::Archived => "cleanup-archived",
            CleanupRule::Deleted => "cleanup-deleted",
            CleanupRule::Inactive => "cleanup-inactive",
            CleanupRule::Merged => "cleanup-merged",
            CleanupRule::Unchanged => "cleanup-unchanged",
            CleanupRule::BuildOutput => "cleanup-build-output",
        }
    }

    fn is_on(self, rules: &CleanupRules) -> bool {
        match self {
            CleanupRule::Archived => rules.archived != ArchivedCleanup::Never,
            CleanupRule::Deleted => rules.deleted,
            CleanupRule::Inactive => rules.inactive_days.is_some(),
            CleanupRule::Merged => rules.merged,
            CleanupRule::Unchanged => rules.unchanged,
            CleanupRule::BuildOutput => rules.idle_build_output != IdleCleanup::Never,
        }
    }

    /// The rule's value as its row shows it.
    fn value(self, rules: &CleanupRules) -> SharedString {
        match self {
            CleanupRule::Archived => rules.archived.label().into(),
            CleanupRule::BuildOutput => rules.idle_build_output.label().into(),
            CleanupRule::Inactive => match rules.inactive_days {
                Some(1) => "1 day".into(),
                Some(days) => format!("{days} days").into(),
                None => "Off".into(),
            },
            rule if rule.is_on(rules) => "On".into(),
            _ => "Off".into(),
        }
    }
}

impl SettingsPage {
    /// Cleaning up (design/archive-cleanup): t3code's cleanup rules, every one off at first,
    /// then Clean build output (design/planned-ui), Clean Up Now and what the last run did.
    /// With other machines, "Use shared settings" comes first, and the rules show once the
    /// machine sets its own.
    pub(super) fn render_cleanup(
        &self,
        machine: MachineId,
        client: &Entity<ServerClient>,
        cleanup: &WorkspaceCleanup,
        build_bytes: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rules = cleanup.rules.clone();
        let colors = cx.theme().colors().clone();
        let has_remotes = self.machines.read(cx).has_remotes();
        let follows = !self.sets_own(machine, SharedSection::CleanupRules, cx);
        let mut rows = Vec::new();
        if has_remotes {
            let shared = self
                .shared_settings(cx)
                .cleanup_rules
                .clone()
                .unwrap_or_default();
            rows.push(self.render_use_shared_row(
                machine,
                SharedSection::CleanupRules,
                cleanup_summary(&shared),
                cx,
            ));
        }
        if !has_remotes || !follows {
            let client = client.clone();
            let store = self.app_settings.clone();
            // With only this Mac, its rules are Shared's while it follows them.
            let writes_shared = follows;
            let set: SetRules = Rc::new(move |rules: CleanupRules, cx: &mut App| {
                client.update(cx, |client, cx| client.set_cleanup_rules(rules.clone(), cx));
                if writes_shared {
                    store.update(cx, |store, cx| {
                        store.update(|app| app.shared.cleanup_rules = Some(rules), cx)
                    });
                }
            });
            rows.extend(self.render_cleanup_rules(&rules, set, false, window, cx));
        }

        rows.push(self.render_clean_build_output(machine, client, build_bytes, cx));

        let is_running = cleanup.running || self.storage_page.cleaning_up.contains(&machine);
        let last_run = if !rules.any() {
            "Turn on a cleanup rule to use this.".to_string()
        } else if let Some(report) = &cleanup.last_run {
            let failed = match report.count(CleanupOutcome::Failed) {
                0 => String::new(),
                1 => " 1 couldn't be removed.".to_string(),
                failed => format!(" {failed} couldn't be removed."),
            };
            format!(
                "Last run {}. {} recovered.{failed}",
                long_ago(report.finished_at, SystemTime::now()),
                format_size(report.bytes_freed())
            )
        } else {
            "Cleanup hasn't run yet.".to_string()
        };
        let clean_up = {
            let client = client.clone();
            div()
                .debug_selector(|| "cleanup-now".into())
                .child(
                    Button::new(
                        "cleanup-now",
                        if is_running {
                            "Cleaning Up…"
                        } else {
                            "Clean Up Now"
                        },
                    )
                    .style(ButtonStyle::Outlined)
                    .size(ButtonSize::Compact)
                    .label_size(LabelSize::Small)
                    .disabled(is_running || !rules.any())
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.clean_up_now(machine, &client, cx)),
                    ),
                )
                .into_any_element()
        };
        rows.push(render_row("Clean up now", last_run, clean_up, cx));
        if let Some(report) = &cleanup.last_run {
            let is_open = self.storage_page.report_open;
            let mut summary = format!(
                "Last run: {} removed, {} kept",
                report.count(CleanupOutcome::Removed),
                report.count(CleanupOutcome::Kept)
            );
            let failed = report.count(CleanupOutcome::Failed);
            if failed > 0 {
                summary.push_str(&format!(", {failed} failed"));
            }
            rows.push(
                h_flex()
                    .id("cleanup-report")
                    .debug_selector(|| "cleanup-report".into())
                    .px_4()
                    .py_2()
                    .gap_1p5()
                    .cursor_pointer()
                    .hover(|row| row.bg(colors.ghost_element_hover))
                    .child(
                        Icon::new(if is_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                    )
                    .child(
                        Label::new(summary)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.storage_page.report_open = !this.storage_page.report_open;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            if is_open {
                rows.extend(
                    report
                        .entries
                        .iter()
                        .take(CLEANUP_RESULTS_SHOWN)
                        .map(|entry| render_cleanup_entry(entry, cx)),
                );
                let hidden = report.entries.len().saturating_sub(CLEANUP_RESULTS_SHOWN);
                if report.entries.is_empty() {
                    rows.push(render_cleanup_note("Nothing needed cleanup.".into()));
                } else if hidden > 0 {
                    rows.push(render_cleanup_note(format!("{hidden} more results.")));
                }
            }
        }
        wrap_section(
            render_section_with_note("Cleaning up", rows, NEVER_REMOVED, cx),
            |section| {
                div()
                    .debug_selector(|| "storage-cleanup".into())
                    .child(section)
                    .into_any_element()
            },
        )
    }

    /// Shared's cleanup rules, which every machine that uses shared settings runs. Each runs
    /// them itself, so Clean Up Now is on each machine's page.
    pub(super) fn render_shared_cleanup(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rules = self
            .shared_settings(cx)
            .cleanup_rules
            .clone()
            .unwrap_or_default();
        let store = self.app_settings.clone();
        let set: SetRules = Rc::new(move |rules: CleanupRules, cx: &mut App| {
            store.update(cx, |store, cx| {
                store.update(|app| app.shared.cleanup_rules = Some(rules), cx)
            })
        });
        let rows = self.render_cleanup_rules(&rules, set, true, window, cx);
        let mut note =
            format!("Machines that use shared settings clean up this way. {NEVER_REMOVED}");
        if let Some(own) = self.own_note(SharedSection::CleanupRules, cx) {
            note.push(' ');
            note.push_str(&own);
        }
        wrap_section(
            render_section_with_note("Cleaning up", rows, note, cx),
            |section| {
                div()
                    .debug_selector(|| "storage-cleanup".into())
                    .child(section)
                    .into_any_element()
            },
        )
    }

    /// The rules' rows, on Shared with "Set on Devbox 1" after a rule a machine sets
    /// differently.
    fn render_cleanup_rules(
        &self,
        rules: &CleanupRules,
        set: SetRules,
        on_shared: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let rules = rules.clone();
        let change = |rules: CleanupRules| {
            let set = set.clone();
            move |cx: &mut App| set(rules.clone(), cx)
        };
        let colors = cx.theme().colors().clone();

        let archived = rules.archived;
        let menu = {
            let set = set.clone();
            ContextMenu::build(window, cx, move |mut menu, _, _| {
                for value in ArchivedCleanup::ALL {
                    let set = set.clone();
                    let rules = CleanupRules {
                        archived: value,
                        ..rules
                    };
                    menu = menu.toggleable_entry(
                        value.label(),
                        archived == value,
                        IconPosition::End,
                        None,
                        move |_, cx| set(rules.clone(), cx),
                    );
                }
                menu
            })
        };
        let switch = |id: &'static str, on: bool, toggle: Box<dyn Fn(&mut App)>| {
            div()
                .debug_selector(move || id.to_string())
                .child(Switch::new(id, on.into()).on_click(move |_, _, cx| toggle(cx)))
                .into_any_element()
        };

        let inactive = match rules.inactive_days {
            Some(days) => {
                let fewer = change(CleanupRules {
                    inactive_days: Some(days.saturating_sub(1).max(1)),
                    ..rules
                });
                let more = change(CleanupRules {
                    inactive_days: Some((days + 1).min(CleanupRules::MAX_INACTIVE_DAYS)),
                    ..rules
                });
                h_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .debug_selector(|| "cleanup-inactive-days".into())
                            .h(px(28.))
                            .px_0p5()
                            .gap_1()
                            .rounded_md()
                            .border_1()
                            .border_color(colors.border)
                            .bg(colors.editor_background)
                            .child(
                                div().debug_selector(|| "cleanup-fewer-days".into()).child(
                                    IconButton::new("cleanup-fewer-days", IconName::Dash)
                                        .icon_size(IconSize::Small)
                                        .disabled(days <= 1)
                                        .on_click(move |_, _, cx| fewer(cx)),
                                ),
                            )
                            .child(
                                div()
                                    .min_w(px(16.))
                                    .flex()
                                    .justify_center()
                                    .child(Label::new(days.to_string())),
                            )
                            .child(
                                div().debug_selector(|| "cleanup-more-days".into()).child(
                                    IconButton::new("cleanup-more-days", IconName::Plus)
                                        .icon_size(IconSize::Small)
                                        .disabled(days >= CleanupRules::MAX_INACTIVE_DAYS)
                                        .on_click(move |_, _, cx| more(cx)),
                                ),
                            ),
                    )
                    .child(
                        Label::new("days")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .into_any_element()
            }
            None => Label::new("Off")
                .size(LabelSize::Small)
                .color(Color::Muted)
                .into_any_element(),
        };
        let idle_build_output = rules.idle_build_output;
        let idle_menu = {
            let set = set.clone();
            ContextMenu::build(window, cx, move |mut menu, _, _| {
                for value in IdleCleanup::ALL {
                    let set = set.clone();
                    let rules = CleanupRules {
                        idle_build_output: value,
                        ..rules
                    };
                    menu = menu.toggleable_entry(
                        value.label(),
                        idle_build_output == value,
                        IconPosition::End,
                        None,
                        move |_, cx| set(rules.clone(), cx),
                    );
                }
                menu
            })
        };
        let inactive = h_flex()
            .gap_3()
            .child(inactive)
            .child(switch(
                "cleanup-inactive",
                rules.inactive_days.is_some(),
                Box::new(change(CleanupRules {
                    inactive_days: match rules.inactive_days {
                        Some(_) => None,
                        None => Some(CleanupRules::DEFAULT_INACTIVE_DAYS),
                    },
                    ..rules
                })),
            ))
            .into_any_element();

        vec![
            render_row_with_note(
                "Remove archived threads’ workspaces",
                self.cleanup_set_on(CleanupRule::Archived, &rules, on_shared, cx),
                "Removes the worktree or pasture of a thread archived this long ago. Its branch \
                 and conversation stay.",
                div()
                    .debug_selector(|| "cleanup-archived".into())
                    .child(
                        DropdownMenu::new("cleanup-archived", archived.label(), menu)
                            .settings_select(),
                    )
                    .into_any_element(),
                cx,
            ),
            render_row_with_note(
                "Remove deleted threads’ workspaces",
                self.cleanup_set_on(CleanupRule::Deleted, &rules, on_shared, cx),
                "Removes the worktree or pasture of a thread you delete, once no other thread \
                 uses it.",
                switch(
                    "cleanup-deleted",
                    rules.deleted,
                    Box::new(change(CleanupRules {
                        deleted: !rules.deleted,
                        ..rules
                    })),
                ),
                cx,
            ),
            render_row_with_note(
                "Remove inactive threads’ workspaces",
                self.cleanup_set_on(CleanupRule::Inactive, &rules, on_shared, cx),
                "Removes the worktree or pasture of a thread inactive this long, archived or \
                 not. Its branch and conversation stay.",
                inactive,
                cx,
            ),
            render_row_with_note(
                "Remove merged worktrees and pastures",
                self.cleanup_set_on(CleanupRule::Merged, &rules, on_shared, cx),
                "Removes worktrees and pastures whose branch is merged into the project’s \
                 default branch.",
                switch(
                    "cleanup-merged",
                    rules.merged,
                    Box::new(change(CleanupRules {
                        merged: !rules.merged,
                        ..rules
                    })),
                ),
                cx,
            ),
            render_row_with_note(
                "Remove workspaces with nothing of their own",
                self.cleanup_set_on(CleanupRule::Unchanged, &rules, on_shared, cx),
                "Removes worktrees and pastures with no commits beyond the default branch and no \
                 changes.",
                switch(
                    "cleanup-unchanged",
                    rules.unchanged,
                    Box::new(change(CleanupRules {
                        unchanged: !rules.unchanged,
                        ..rules
                    })),
                ),
                cx,
            ),
            render_row_with_note(
                "Clean build output of idle pastures",
                self.cleanup_set_on(CleanupRule::BuildOutput, &rules, on_shared, cx),
                "Deletes target, .build, DerivedData and .turbo in a pasture whose thread has \
                 been idle this long, keeping the pasture.",
                div()
                    .debug_selector(|| "cleanup-build-output".into())
                    .child(
                        DropdownMenu::new(
                            "cleanup-build-output",
                            idle_build_output.label(),
                            idle_menu,
                        )
                        .settings_select(),
                    )
                    .into_any_element(),
                cx,
            ),
        ]
    }

    /// "Set on Devbox 1" after a rule's title on Shared.
    fn cleanup_set_on(
        &self,
        rule: CleanupRule,
        shared: &CleanupRules,
        on_shared: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !on_shared {
            return None;
        }
        let key = rule.value(shared).to_string();
        let entries = self.set_on_entries(
            SharedSection::CleanupRules,
            |client| {
                let value = rule.value(&client.storage().cleanup.rules);
                Some((value.to_string(), value))
            },
            &key,
            cx,
        );
        self.render_set_on(
            rule.id(),
            entries,
            |this, machine, cx| this.show_storage(MachineScope::Machine(machine), cx),
            cx,
        )
    }
    fn clean_up_now(
        &mut self,
        machine: MachineId,
        client: &Entity<ServerClient>,
        cx: &mut Context<Self>,
    ) {
        self.storage_page.error = None;
        self.storage_page.cleaning_up.insert(machine);
        let cleaned = client.read(cx).clean_up_now(cx);
        cx.spawn(async move |this, cx| {
            let result = cleaned.await;
            this.update(cx, |this, cx| {
                this.storage_page.cleaning_up.remove(&machine);
                if let Err(error) = result {
                    this.storage_page.error = Some(format!("Couldn't clean up: {error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }
}

/// A workspace the last cleanup run looked at (t3code's cleanup results): its folder's name
/// over its thread and why, what became of it, and its size.
fn render_cleanup_entry(entry: &CleanupEntry, cx: &App) -> AnyElement {
    let name = entry
        .path
        .file_name()
        .unwrap_or(entry.path.as_os_str())
        .to_string_lossy()
        .into_owned();
    let detail = match &entry.thread_title {
        Some(title) if *title != name => format!("{title}. {}", entry.reason),
        _ => entry.reason.clone(),
    };
    let (tag, color) = match entry.outcome {
        CleanupOutcome::Removed => ("Removed", Color::Muted),
        CleanupOutcome::Kept => ("Kept", Color::Success),
        CleanupOutcome::Failed => ("Failed", Color::Error),
    };
    let is_failed = entry.outcome == CleanupOutcome::Failed;
    let selector = format!("cleanup-entry-{name}");
    h_flex()
        .debug_selector(move || selector)
        .min_h(px(34.))
        .py_1()
        .pl_8()
        .pr_3()
        .gap_2p5()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(Label::new(name).truncate())
                .child(
                    Label::new(detail)
                        .size(LabelSize::XSmall)
                        .color(if is_failed {
                            Color::Error
                        } else {
                            Color::Placeholder
                        })
                        .when(!is_failed, |label| label.truncate()),
                ),
        )
        .child(render_tag(tag, color, cx))
        .child(
            div().w(SIZE_WIDTH).flex_none().flex().justify_end().child(
                Label::new(format_size(entry.bytes))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            ),
        )
        .into_any_element()
}

/// A line under the last run's results.
/// What "Use shared settings" means for cleanup: "2 of 5 rules on".
fn cleanup_summary(rules: &CleanupRules) -> String {
    match CleanupRule::ALL
        .into_iter()
        .filter(|rule| rule.is_on(rules))
        .count()
    {
        0 => "Every rule off".to_string(),
        on => format!("{on} of {} rules on", CleanupRule::ALL.len()),
    }
}

fn render_cleanup_note(text: String) -> AnyElement {
    div()
        .pl_8()
        .pr_3()
        .py_2p5()
        .child(Label::new(text).size(LabelSize::Small).color(Color::Muted))
        .into_any_element()
}
