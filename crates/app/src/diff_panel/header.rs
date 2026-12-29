//! The panel's header, with t3code's scope menu and the buttons beside it, and the summary of
//! the changes under it.

use agentz_protocol::diff::{DiffScope, RestoreAvailability, ThreadDiff};
use gpui::{AnyElement, App, Context, Window};
use ui::utils::has_touch_sizes;
use ui::{ContextMenu, IconPosition, PopoverMenu, Tooltip, prelude::*};

use super::DiffPanel;
use super::rows::line_stat;
use crate::agent_view::TOOLBAR_HEIGHT;
use crate::quick_loading::ask_again_button;
use crate::responsive::{TOUCH_TARGET_MIN, is_touch_layout};
use crate::times::format_moment;

impl DiffPanel {
    /// t3code's names for the scopes.
    fn scope_label(&self, cx: &App) -> SharedString {
        match self.scope {
            DiffScope::WorkingTree => "Working tree".into(),
            DiffScope::Branch => "Branch changes".into(),
            DiffScope::AgainstBase => self.base_label(cx),
            DiffScope::LatestTurn => "Latest turn".into(),
            DiffScope::All => "All turns".into(),
            DiffScope::Turn(turn) => format!("Turn {turn}").into(),
        }
    }

    /// "Changes vs main", as Details' row says it.
    fn base_label(&self, cx: &App) -> SharedString {
        let store = self.client.read(cx).projects().read(cx);
        let base = self.base_ref.as_ref().or_else(|| {
            // Details may have asked already.
            store
                .last_base_changes(self.thread_id)
                .and_then(|changes| changes.base_ref.as_ref())
        });
        match base {
            Some(base) => format!("Changes vs {base}").into(),
            None => "Changes vs base".into(),
        }
    }

    /// t3code's scope menu: what's different from the base branch, the folder's working tree and
    /// branch changes, the latest turn, all of them, and any finished turn. The turns are left out
    /// until one has finished.
    fn render_scope_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = cx.entity().downgrade();
        let scope = self.scope;
        let base_label = self.base_label(cx);
        let has_turns = !self.has_no_turns || scope.is_turns();
        let finished_turns = self
            .diff
            .as_ref()
            .map(|diff| diff.finished_turns.clone())
            .unwrap_or_else(|| self.finished_turns.clone());
        PopoverMenu::new("diff-scope-menu")
            .trigger(
                Button::new("diff-scope", self.scope_label(cx))
                    .label_size(LabelSize::Small)
                    .when(has_touch_sizes(cx), |button| {
                        button
                            .size(ButtonSize::Large)
                            .label_size(LabelSize::Default)
                    })
                    .style(ButtonStyle::Filled)
                    .end_icon(Icon::new(IconName::ChevronDown).size(IconSize::XSmall)),
            )
            .anchor(gpui::Anchor::TopLeft)
            .menu(move |window, cx| {
                let panel = panel.clone();
                let finished_turns = finished_turns.clone();
                let base_label = base_label.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, _| {
                    let entry = |menu: ContextMenu, label: SharedString, target: DiffScope| {
                        let panel = panel.clone();
                        let selected = scope == target;
                        menu.toggleable_entry(
                            label,
                            selected,
                            IconPosition::End,
                            None,
                            move |_, cx| {
                                panel.update(cx, |this, cx| this.set_scope(target, cx)).ok();
                            },
                        )
                    };
                    let menu = entry(menu, base_label, DiffScope::AgainstBase);
                    let menu = entry(menu, "Working tree".into(), DiffScope::WorkingTree);
                    let menu = entry(menu, "Branch changes".into(), DiffScope::Branch);
                    if !has_turns {
                        return menu;
                    }
                    let menu = entry(menu, "Latest turn".into(), DiffScope::LatestTurn);
                    let menu = entry(menu, "All turns".into(), DiffScope::All);
                    let panel = panel.clone();
                    let finished_turns = finished_turns.clone();
                    menu.submenu("Turn", move |mut menu, _, _| {
                        // The latest first, as t3code lists them.
                        for turn in finished_turns.iter().rev() {
                            let panel = panel.clone();
                            let number = turn.number;
                            let time = turn
                                .finished_at
                                .map(|time| format_moment(time, crate::clock::now()))
                                .unwrap_or_default();
                            menu = menu.toggleable_entry(
                                format!("Turn {number}  {time}"),
                                scope == DiffScope::Turn(number),
                                IconPosition::End,
                                None,
                                move |_, cx| {
                                    panel
                                        .update(cx, |this, cx| {
                                            this.set_scope(DiffScope::Turn(number), cx)
                                        })
                                        .ok();
                                },
                            );
                        }
                        menu
                    })
                }))
            })
    }

    pub(super) fn render_header(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Nothing there has the keys to press.
        let is_touch = is_touch_layout(window);
        let undo_label = if is_touch {
            "Undo Revert"
        } else {
            undo_revert_button_label(cx.platform_info().is_mac())
        };
        let files = self.diff.as_ref().map(|diff| diff.files.as_slice());
        let all_collapsed = files.is_some_and(|files| {
            !files.is_empty() && files.iter().all(|file| self.collapsed.contains(&file.path))
        });
        h_flex()
            .h(if is_touch {
                TOUCH_TARGET_MIN + px(4.)
            } else {
                TOOLBAR_HEIGHT
            })
            .flex_none()
            .px_2()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            .child(self.render_scope_menu(cx))
            .child(div().flex_1())
            .when_some(files.filter(|files| !files.is_empty()), |this, files| {
                let viewed = files
                    .iter()
                    .filter(|file| self.viewed.contains_key(&file.path))
                    .count();
                let left = files.len() - viewed;
                this.when(left > 0 && !is_touch, |this| {
                    this.child(
                        div().debug_selector(|| "diff-review-hint".into()).child(
                            Label::new(review_next_hint(cx.platform_info().is_mac()))
                                .size(LabelSize::XSmall)
                                .color(Color::Placeholder),
                        ),
                    )
                })
                .child(
                    Label::new(format!("{viewed}/{} viewed", files.len()))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    IconButton::new(
                        "diff-collapse-all",
                        if all_collapsed {
                            IconName::ExpandVertical
                        } else {
                            IconName::FoldVertical
                        },
                    )
                    .icon_size(IconSize::Small)
                    .tooltip(Tooltip::text(if all_collapsed {
                        "Expand All Files"
                    } else {
                        "Collapse All Files"
                    }))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_all_collapsed(cx))),
                )
            })
            .when(
                self.diff
                    .as_ref()
                    .is_some_and(|diff| self.shows_undo_revert(diff)),
                |this| {
                    this.child(
                        div()
                            .debug_selector(|| "diff-header-undo-revert".into())
                            .child(
                                Button::new("diff-header-undo-revert-button", undo_label)
                                    .label_size(if is_touch {
                                        LabelSize::Default
                                    } else {
                                        LabelSize::XSmall
                                    })
                                    .when(!is_touch, |button| button.size(ButtonSize::Compact))
                                    .style(ButtonStyle::Outlined)
                                    .disabled(self.loading)
                                    .tooltip(Tooltip::text("Undo Revert"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.undo_revert(window, cx);
                                    })),
                            ),
                    )
                },
            )
            .when(
                !self
                    .diff
                    .as_ref()
                    .is_some_and(|diff| self.shows_undo_revert(diff)),
                |this| {
                    this.when_some(
                        self.diff
                            .as_ref()
                            .filter(|diff| !diff.files.is_empty() && self.can_revert_scope(diff))
                            .map(|diff| diff.restore.clone()),
                        |this, restore| {
                            let label = match self.scope {
                                DiffScope::All => "Revert All",
                                DiffScope::LatestTurn
                                | DiffScope::Turn(_)
                                | DiffScope::WorkingTree
                                | DiffScope::Branch
                                | DiffScope::AgainstBase => "Revert Latest Turn",
                            };
                            let (available, tooltip) = match restore {
                                RestoreAvailability::Available => (true, SharedString::from(label)),
                                RestoreAvailability::Unavailable(reason) => (false, reason.into()),
                                RestoreAvailability::Unknown(_) => {
                                    (false, "This server can't restore files.".into())
                                }
                            };
                            // Without a tooltip to say what an arrow does, words do.
                            if is_touch {
                                return this.child(
                                    div().debug_selector(|| "diff-restore".into()).child(
                                        Button::new("diff-restore-button", "Revert")
                                            .size(ButtonSize::Large)
                                            .style(ButtonStyle::Filled)
                                            .disabled(!available || self.loading)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.restore(window, cx)
                                            })),
                                    ),
                                );
                            }
                            this.child(
                                div().debug_selector(|| "diff-restore".into()).child(
                                    IconButton::new("diff-restore-button", IconName::Undo)
                                        .icon_size(IconSize::Small)
                                        .disabled(!available || self.loading)
                                        .tooltip(Tooltip::text(tooltip))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.restore(window, cx)
                                        })),
                                ),
                            )
                        },
                    )
                },
            )
            .child(ask_again_button(
                "diff-refresh",
                "Refresh",
                self.refreshing,
                cx.listener(|this, _, _, cx| this.refresh(cx)),
            ))
    }

    /// The reverted checkpoint belongs to the thread rather than one scope, so every turns
    /// scope's Revert button is the undo one while the server keeps it.
    pub(super) fn shows_undo_revert(&self, diff: &ThreadDiff) -> bool {
        diff.undo_revert && !self.undo_revert_dropped && self.scope.is_turns()
    }

    /// Whether the scope is turns the checkpoint can put back: the latest turn, or all of them.
    fn can_revert_scope(&self, diff: &ThreadDiff) -> bool {
        match self.scope {
            DiffScope::LatestTurn | DiffScope::All => true,
            DiffScope::Turn(turn) => turn == diff.turns,
            DiffScope::WorkingTree | DiffScope::Branch | DiffScope::AgainstBase => false,
        }
    }

    pub(super) fn render_summary(&self, diff: &ThreadDiff, cx: &App) -> Option<AnyElement> {
        if diff.files.is_empty() {
            return None;
        }
        let additions: u32 = diff.files.iter().map(|file| file.additions).sum();
        let deletions: u32 = diff.files.iter().map(|file| file.deletions).sum();
        let count = diff.files.len();
        let compared = match self.scope {
            DiffScope::LatestTurn => format!("Turn {}", diff.turns),
            DiffScope::Turn(turn) => format!("Turn {turn}"),
            DiffScope::All if diff.turns == 1 => "1 turn".to_string(),
            DiffScope::All => format!("{} turns", diff.turns),
            DiffScope::WorkingTree => "Uncommitted".to_string(),
            // Why it isn't at the latest turn, which nobody left.
            DiffScope::AgainstBase if self.is_latest_turn_empty => {
                "The latest turn changed no files.".to_string()
            }
            DiffScope::Branch | DiffScope::AgainstBase => match &diff.base_ref {
                Some(base) => format!("Against {base}"),
                None => String::new(),
            },
        };
        // Fingers get no tooltip to say why Revert is off.
        let no_revert = match &diff.restore {
            RestoreAvailability::Unavailable(reason)
                if has_touch_sizes(cx)
                    && self.can_revert_scope(diff)
                    && !self.shows_undo_revert(diff) =>
            {
                Some(SharedString::from(reason.clone()))
            }
            _ => None,
        };
        let summary = h_flex()
            .px_2()
            .py_1()
            .gap_2()
            .flex_none()
            .child(
                Label::new(if count == 1 {
                    "1 file".to_string()
                } else {
                    format!("{count} files")
                })
                .size(LabelSize::Small),
            )
            .child(line_stat(additions, deletions))
            .child(div().flex_1())
            .child(
                div().debug_selector(|| "diff-summary-end".into()).child(
                    Label::new(compared)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
            );
        Some(
            v_flex()
                .flex_none()
                .child(summary)
                .children(no_revert.map(|reason| {
                    div()
                        .debug_selector(|| "diff-no-revert".into())
                        .px_2()
                        .pb_1p5()
                        .child(
                            Label::new(reason)
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                }))
                .into_any_element(),
        )
    }
}

/// The hints name the host's keys: a Mac's browser's are ⌥ and ⌘ too.
fn review_next_hint(is_mac: bool) -> &'static str {
    if is_mac {
        "⌥↓ next"
    } else {
        "Alt-↓ next"
    }
}

fn undo_revert_button_label(is_mac: bool) -> &'static str {
    if is_mac {
        "Undo Revert ⌘Z"
    } else {
        "Undo Revert Ctrl-Z"
    }
}
