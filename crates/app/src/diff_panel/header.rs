//! The panel's header, with t3code's scope menu and the buttons beside it, and the summary of
//! the changes under it.

use agentz_protocol::diff::{DiffScope, RestoreAvailability, ThreadDiff};
use gpui::{AnyElement, Context};
use ui::{ContextMenu, IconPosition, PopoverMenu, Tooltip, prelude::*};

use super::rows::{content_hash, line_stat};
use super::{DiffPanel, DiffPanelEvent};
use crate::ToggleDiff;
use crate::agent_view::TOOLBAR_HEIGHT;

impl DiffPanel {
    /// t3code's names for the scopes.
    fn scope_label(&self) -> SharedString {
        match self.scope {
            DiffScope::WorkingTree => "Working tree".into(),
            DiffScope::Branch => "Branch changes".into(),
            DiffScope::AgainstBase => {
                match self.diff.as_ref().and_then(|diff| diff.base_ref.as_ref()) {
                    Some(base) => format!("Changes vs {base}").into(),
                    None => "Changes vs base".into(),
                }
            }
            DiffScope::LatestTurn | DiffScope::All => "Latest turn".into(),
            DiffScope::Turn(turn) => format!("Turn {turn}").into(),
        }
    }

    /// t3code's scope menu: the folder's working tree and branch changes, the latest turn, and
    /// any finished turn.
    fn render_scope_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = cx.entity().downgrade();
        let scope = self.scope;
        let finished_turns = self
            .diff
            .as_ref()
            .map(|diff| diff.finished_turns.clone())
            .unwrap_or_else(|| self.finished_turns.clone());
        PopoverMenu::new("diff-scope-menu")
            .trigger(
                Button::new("diff-scope", self.scope_label())
                    .label_size(LabelSize::Small)
                    .style(ButtonStyle::Filled)
                    .end_icon(Icon::new(IconName::ChevronDown).size(IconSize::XSmall)),
            )
            .anchor(gpui::Anchor::TopLeft)
            .menu(move |window, cx| {
                let panel = panel.clone();
                let finished_turns = finished_turns.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, _| {
                    let entry = |menu: ContextMenu, label: &'static str, target: DiffScope| {
                        let panel = panel.clone();
                        let selected = scope == target
                            || (target == DiffScope::LatestTurn && scope == DiffScope::All);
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
                    let menu = entry(menu, "Working tree", DiffScope::WorkingTree);
                    let menu = entry(menu, "Branch changes", DiffScope::Branch);
                    let menu = entry(menu, "Latest turn", DiffScope::LatestTurn);
                    let panel = panel.clone();
                    let finished_turns = finished_turns.clone();
                    menu.submenu("Turn", move |mut menu, _, _| {
                        // The latest first, as t3code lists them.
                        for turn in finished_turns.iter().rev() {
                            let panel = panel.clone();
                            let number = turn.number;
                            let time = turn
                                .finished_at
                                .map(|time| {
                                    chrono::DateTime::<chrono::Local>::from(time)
                                        .format("%H:%M")
                                        .to_string()
                                })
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

    pub(super) fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let files = self.diff.as_ref().map(|diff| diff.files.as_slice());
        let all_collapsed = files.is_some_and(|files| {
            !files.is_empty() && files.iter().all(|file| self.collapsed.contains(&file.path))
        });
        h_flex()
            .h(TOOLBAR_HEIGHT)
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
                    .filter(|file| self.viewed.get(&file.path) == Some(&content_hash(file)))
                    .count();
                let left = files.len() - viewed;
                this.when(left > 0, |this| {
                    this.child(
                        Label::new(review_next_hint(cx.platform_info().is_mac()))
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder),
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
                                Button::new(
                                    "diff-header-undo-revert-button",
                                    undo_revert_button_label(cx.platform_info().is_mac()),
                                )
                                .label_size(LabelSize::XSmall)
                                .size(ButtonSize::Compact)
                                .style(ButtonStyle::Outlined)
                                .disabled(self.loading)
                                .tooltip(Tooltip::text("Undo Revert"))
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.undo_revert(window, cx);
                                    },
                                )),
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
            .child(
                IconButton::new("diff-refresh", IconName::ArrowCircle)
                    .icon_size(IconSize::Small)
                    .disabled(self.loading)
                    .tooltip(Tooltip::text("Refresh"))
                    .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
            )
            .when(!self.only_full_screen, |this| {
                let is_full_screen = self.is_full_screen;
                this.child(
                    IconButton::new(
                        "diff-full-screen",
                        if is_full_screen {
                            IconName::Minimize
                        } else {
                            IconName::Maximize
                        },
                    )
                    .icon_size(IconSize::Small)
                    .tooltip(Tooltip::text(if is_full_screen {
                        "Exit Full Screen"
                    } else {
                        "Full Screen"
                    }))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DiffPanelEvent::ToggleFullScreen))),
                )
            })
            .child(
                IconButton::new("diff-close", IconName::Close)
                    .icon_size(IconSize::Small)
                    .tooltip(|_, cx| Tooltip::for_action("Hide Changes", &ToggleDiff, cx))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DiffPanelEvent::Close))),
            )
    }

    /// The reverted checkpoint belongs to the thread rather than one scope, so every turns
    /// scope's Revert button is the undo one while the server keeps it.
    fn shows_undo_revert(&self, diff: &ThreadDiff) -> bool {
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

    pub(super) fn render_summary(&self, diff: &ThreadDiff) -> Option<AnyElement> {
        if diff.files.is_empty() {
            return None;
        }
        let additions: u32 = diff.files.iter().map(|file| file.additions).sum();
        let deletions: u32 = diff.files.iter().map(|file| file.deletions).sum();
        let count = diff.files.len();
        let turns = match self.scope {
            DiffScope::LatestTurn => format!("Turn {}", diff.turns),
            DiffScope::Turn(turn) => format!("Turn {turn}"),
            DiffScope::All if diff.turns == 1 => "1 turn".to_string(),
            DiffScope::All => format!("{} turns", diff.turns),
            DiffScope::WorkingTree => "Uncommitted".to_string(),
            DiffScope::Branch | DiffScope::AgainstBase => match &diff.base_ref {
                Some(base) => format!("Against {base}"),
                None => String::new(),
            },
        };
        Some(
            h_flex()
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
                .child(Label::new(turns).size(LabelSize::Small).color(Color::Muted))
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
