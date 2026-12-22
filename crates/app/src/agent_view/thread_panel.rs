//! The thread's panel (`design/thread-panel`): its toolbar buttons, the blocks it shows (where
//! the thread works, its git, servers, lineage, context and account's usage), and the agent's
//! options. `blocks` lists the blocks; `arrange` lays them out, drags them and hides them;
//! `usage` draws the account's usage at the foot.

mod arrange;
pub(crate) mod blocks;
mod context;
mod machine_load;
pub(super) mod usage;

use std::time::Duration;

use agentz_protocol::diff::DiffScope;
use agentz_protocol::{Request, Response};
use gpui::{Animation, AnimationExt as _, AnyElement, App, Context, Pixels, pulsating_between};
use projects::ThreadId;
use ui::{
    ButtonLike, ContextMenu, LOOPING_ANIMATION_FPS, PopoverMenu, ScrollAxes, Tooltip, prelude::*,
};

use crate::controls::AgentIcon;
use crate::server_client::ServerClient;
use crate::thread_inspector::{INSPECTOR_GAP, inspector_width, rows};
use crate::{ToggleDiff, ToggleTerminalDrawer, open_in_editor};

use super::agent_picker::with_agent_options;
use super::composer::ChipStyle;
use super::format::{diff_stat, indicator_dot};
use super::panes::open_with;
use super::{AgentView, AgentViewEvent, KEY_CONTEXT, TOOLBAR_HEIGHT, with_scrollbar};
use arrange::ArrangedBlocks;
pub(super) use arrange::MENU_KEY_CONTEXT as BLOCKS_MENU_KEY_CONTEXT;
pub(crate) use arrange::PanelBlocksState;
use blocks::BlockInputs;

/// The servers' block: its heading and five rows before it scrolls.
const SERVERS_MAX_HEIGHT: Pixels = px(190.);

/// Where the thread panel draws (`design/panels`, topics 1 A and 2 A).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PanelPlacement {
    /// A column at the thread's right.
    Docked,
    /// t3code's card over the conversation's top right, which stays open.
    Card,
    /// Over the conversation from the header's button, where neither fits, until a click
    /// outside.
    Popover,
    /// The card in the window's corner over Workspace mode's status line, up to as tall as
    /// the window leaves it (`status_line.rs`).
    OverPanes { max_height: Pixels },
}

impl AgentView {
    /// The changes, terminal and agent options buttons; a chat's agent options alone.
    /// The commands still running in the thread's terminals while its drawer is hidden.
    pub(super) fn hidden_running_commands(&self, cx: &App) -> Vec<String> {
        if self.is_drawer_open || self.is_terminal_tab_shown {
            return Vec::new();
        }
        self.client
            .read(cx)
            .projects()
            .read(cx)
            .drawer_commands(self.thread_id)
            .map(|(_, command)| command.to_string())
            .collect()
    }

    /// Terminal and the panel's toggle: the rest is in the panel (`design/thread-panel`,
    /// topic 2 A with B's Terminal). Narrow, the artifacts pill's artifacts are in ⋯.
    pub(super) fn render_toolbar_buttons(
        &self,
        is_chat: bool,
        is_compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        h_flex()
            .flex_none()
            .gap_1p5()
            .when(is_compact, |this| {
                this.children(self.render_artifacts_menu(cx))
            })
            // The details' toggle, then the tabbed panel's and the drawer's
            // (`design/thread-panel-2`, topic 1 A): the right panel, then the bottom one.
            .children(self.render_details_toggle(cx))
            .children(self.render_panel_toggle(cx))
            .when(!is_chat, |this| this.child(self.render_terminal_button(cx)))
    }

    fn render_terminal_button(&self, cx: &mut Context<Self>) -> AnyElement {
        // With the drawer hidden, a dot says something still runs in its terminals.
        let running = self.hidden_running_commands(cx);
        let tooltip: SharedString = match running.as_slice() {
            [] => "Toggle Terminal".into(),
            [command] => format!("Toggle Terminal · {command} running").into(),
            commands => format!("Toggle Terminal · {} running", commands.join(", ")).into(),
        };
        div()
            .debug_selector(|| "thread-header-terminal".into())
            .relative()
            .child(
                IconButton::new(
                    "toggle-terminal-drawer",
                    if self.is_drawer_open {
                        IconName::ThreadsBottomPanelOpen
                    } else {
                        IconName::ThreadsBottomPanelClosed
                    },
                )
                .icon_size(IconSize::Small)
                .toggle_state(self.is_drawer_open)
                .tooltip(move |_, cx| {
                    Tooltip::for_action(tooltip.clone(), &ToggleTerminalDrawer, cx)
                })
                // Directly: dispatched, the action would start wherever focus is,
                // which may be outside this view.
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_terminal_drawer(&ToggleTerminalDrawer, window, cx)
                })),
            )
            .when(!running.is_empty(), |button| {
                button.child(indicator_dot(cx))
            })
            .into_any_element()
    }

    /// The thread's panel (`design/thread-panel`, topics 3 A and 4 A; `design/thread-panel-2`),
    /// docked at its right or floating over it, the same blocks for a new thread and a sent
    /// one, in the order the user dragged them to (`blocks::PANEL_BLOCKS`): where it works with
    /// Open in, its git, its servers and its lineage, which scrolls, over a foot that stays
    /// with its context and its account's usage.
    pub(super) fn render_thread_panel(
        &self,
        is_new_thread: bool,
        placement: PanelPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let inspector = self.inspector.clone()?;
        let inputs = BlockInputs {
            is_new_thread,
            inspector,
        };
        // The explorer, opened from the Files row, has the whole panel.
        let explorer = self.shown_file_explorer();
        let is_showing_files = explorer.is_some();
        let ArrangedBlocks { body, foot, fills } = match explorer {
            Some(explorer) => ArrangedBlocks {
                body: vec![self.render_panel_explorer(explorer, cx)],
                foot: Vec::new(),
                fills: true,
            },
            None => self.arrange_panel_blocks(&inputs, window, cx),
        };
        let back_to_parent = self.render_back_to_parent(cx);
        let colors = cx.theme().colors();
        let has_body = !body.is_empty();
        let is_floating = placement != PanelPlacement::Docked;
        let panel = v_flex()
            .debug_selector(|| "thread-inspector".into())
            .w(if placement == PanelPlacement::Docked {
                self.docked_width(cx)
            } else {
                inspector_width(window.rem_size())
            })
            .flex_none()
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(Self::on_panel_right_click),
            )
            .child(self.measure_panel())
            .children(back_to_parent)
            .child(
                v_flex()
                    .id("thread-panel")
                    .debug_selector(|| "thread-panel-top".into())
                    // Fills the docked panel, so the foot sits at its bottom; floating, it
                    // gives way under the card's height.
                    .flex_auto()
                    .min_h_0()
                    .children(body)
                    // Docked, the space left goes under them, so the foot sits at the bottom.
                    .when(!fills && !is_floating, |this| this.child(div().flex_auto())),
            )
            .when(!foot.is_empty(), |panel| {
                panel.child(
                    v_flex()
                        .debug_selector(|| "thread-panel-foot".into())
                        .flex_none()
                        .when(has_body, |foot| {
                            foot.border_t_1().border_color(rows::hairline(cx))
                        })
                        .children(foot),
                )
            })
            .children(self.render_panel_menu());
        Some(if is_floating {
            // Opaque, as the window's background is see-through over a blur and the
            // conversation would show through. The card has t3code's 16 px corners; the
            // popover keeps its own.
            let mut background = colors.elevated_surface_background;
            background.a = 1.;
            // It fits under the header, whatever is left of the view.
            let max_height = if let PanelPlacement::OverPanes { max_height } = placement {
                max_height
            } else if self.view_height > px(0.) {
                (self.view_height - TOOLBAR_HEIGHT - INSPECTOR_GAP * 2.).max(px(160.))
            } else {
                px(560.)
            };
            panel
                .max_h(max_height)
                // The explorer's list has no height of its own to give the card.
                .when(is_showing_files, |panel| panel.h(max_height))
                .map(|panel| {
                    if placement == PanelPlacement::Popover {
                        panel.rounded_xl()
                    } else {
                        panel.rounded(px(16.))
                    }
                })
                .border_1()
                .border_color(colors.border)
                .bg(background)
                .shadow_md()
                .overflow_hidden()
                // Its clicks stay in the panel, not the conversation under it, which closes it.
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .into_any_element()
        } else {
            panel
                .relative()
                .h_full()
                .border_l_1()
                .border_color(colors.border)
                .bg(colors.panel_background)
                .when(!self.touch_layout, |panel| {
                    panel.child(self.render_panel_edge(cx))
                })
                .into_any_element()
        })
    }

    /// In Full Screen a subthread takes its parent's place, so its panel starts with the way
    /// back (`design/small-and-wide`, topic 1 A).
    fn render_back_to_parent(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let parent = self.full_screen_parent(cx)?;
        Some(
            div()
                .flex_none()
                .pt_1()
                .child(
                    crate::back_line::render_back_line(parent, cx)
                        .on_click(cx.listener(move |this, _, _, cx| this.open_thread(parent, cx))),
                )
                .into_any_element(),
        )
    }

    /// Where the thread works: its machine with the folder's Reveal, or a new thread's
    /// machine and checkout pickers.
    fn render_machine_block(
        &self,
        inputs: &BlockInputs,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if inputs.is_new_thread {
            return Some(self.render_place_pickers(cx));
        }
        Some(
            inputs
                .inspector
                .update(cx, |inspector, cx| inspector.render_machine_row(cx)),
        )
    }

    fn render_open_in_block(
        &self,
        _: &BlockInputs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.render_panel_open_in(window, cx)
    }

    /// The branch, or a new thread's branch picker (a planned worktree's "From").
    fn render_branch_block(
        &self,
        inputs: &BlockInputs,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !inputs.is_new_thread {
            return inputs
                .inspector
                .update(cx, |inspector, cx| inspector.render_branch_block(cx));
        }
        if self.is_chat(cx) {
            return None;
        }
        let style = ChipStyle::PanelRow;
        let branch = match self.planned_workspace(cx) {
            Some(plan) if self.replacing.is_none() => self.render_base_picker(plan, style, cx),
            // The checkout's own branch is the sent thread's row, which opens the branch picker.
            None if self.replacing.is_none() => {
                return inputs
                    .inspector
                    .update(cx, |inspector, cx| inspector.render_branch_block(cx));
            }
            _ => self.render_strip_branch("new-thread-branch", style, cx)?,
        };
        Some(
            div()
                // Its menus' keys (Escape, Enter, the arrows) are bound in the composer's
                // context.
                .key_context(KEY_CONTEXT)
                .child(branch)
                .into_any_element(),
        )
    }

    fn render_commit_block(
        &self,
        inputs: &BlockInputs,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if inputs.is_new_thread {
            return None;
        }
        let has_turns = self.has_turns(cx);
        inputs.inspector.update(cx, |inspector, cx| {
            inspector.render_commit_block(has_turns, cx)
        })
    }

    fn render_changes_block(
        &self,
        inputs: &BlockInputs,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if inputs.is_new_thread {
            return None;
        }
        let is_diff_open = self.is_diff_open;
        let has_turns = self.has_turns(cx);
        inputs.inspector.update(cx, |inspector, cx| {
            inspector.render_changes_block(is_diff_open, has_turns, cx)
        })
    }

    /// Whether the thread has had a turn of its own. A thread with none opens on the new
    /// thread screen, whose panel has no Commit or Changes, except a fresh fork, which has only
    /// its source's. (Its entries alone can't say: they load after the panel shows.)
    pub(super) fn has_turns(&self, cx: &App) -> bool {
        !self.is_fresh_fork(cx)
    }

    /// The local servers the thread started (t3code's `ThreadServersPanel`), under their
    /// heading, scrolling past five.
    fn render_servers_block(
        &self,
        inputs: &BlockInputs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if inputs.is_new_thread {
            return None;
        }
        let servers = inputs
            .inspector
            .update(cx, |inspector, cx| inspector.render_servers(cx))?;
        Some(
            v_flex()
                .debug_selector(|| "inspector-servers".into())
                .max_h(SERVERS_MAX_HEIGHT)
                .child(
                    h_flex().flex_none().h(px(28.)).px(rows::ROW_PADDING).child(
                        Label::new("Servers")
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    ),
                )
                .child(with_scrollbar(
                    v_flex()
                        .id("thread-panel-servers")
                        .flex_auto()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(servers),
                    v_flex().flex_auto().min_h_0(),
                    format!("thread-panel-servers-{}", self.thread_id.0),
                    ScrollAxes::Vertical,
                    window,
                    cx,
                ))
                .into_any_element(),
        )
    }

    fn render_lineage_block(
        &self,
        inputs: &BlockInputs,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if inputs.is_new_thread {
            return None;
        }
        inputs
            .inspector
            .update(cx, |inspector, cx| inspector.render_lineage_block(cx))
    }

    fn render_chats_block(
        &self,
        inputs: &BlockInputs,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if inputs.is_new_thread {
            return None;
        }
        inputs
            .inspector
            .update(cx, |inspector, cx| inspector.render_chats_block(cx))
    }

    fn render_usage_block(
        &self,
        _: &BlockInputs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.render_panel_usage(window.rem_size(), cx)
    }

    /// Open in the editor, under where the thread works. A chat has none.
    fn render_panel_open_in(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (machine, folder) = self.editor_target(cx)?;
        Some(open_in_editor::render_panel_row(
            machine,
            folder,
            open_with(cx.weak_entity()),
            window,
            cx,
        ))
    }

    /// A new thread's pickers for where it will work (`design/thread-panel`, topic 4 A), drawn
    /// as the sent thread's rows (`design/thread-panel-2`, topic 2 A): the machine and the
    /// checkout (a Workspaces thread's folder; a chat's machine alone). Open in and the branch
    /// are blocks of their own.
    fn render_place_pickers(&self, cx: &mut Context<Self>) -> AnyElement {
        let is_chat = self.is_chat(cx);
        let style = ChipStyle::PanelRow;
        let mut place = Vec::new();
        match &self.replacing {
            Some(status) => place.push(
                h_flex()
                    .h(rows::ROW_HEIGHT)
                    .px(rows::ROW_PADDING)
                    .child(
                        Label::new(status.clone())
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .with_animation(
                                "new-thread-replacing",
                                Animation::new(Duration::from_secs(2))
                                    .repeat()
                                    .with_max_fps(LOOPING_ANIMATION_FPS)
                                    .with_easing(pulsating_between(0.4, 0.8)),
                                |label, delta| label.alpha(delta),
                            ),
                    )
                    .into_any_element(),
            ),
            None => {
                if self.in_workspaces(cx) {
                    place.push(self.render_machine_label("new-thread-machine", style, cx));
                    place.push(self.render_folder_picker(style, cx));
                } else if is_chat {
                    place.push(
                        self.render_chat_machine_picker(style, cx)
                            .unwrap_or_else(|| {
                                self.render_machine_label("new-thread-machine", style, cx)
                            }),
                    );
                } else {
                    place.push(self.render_machine_picker(style, cx).unwrap_or_else(|| {
                        self.render_machine_label("new-thread-machine", style, cx)
                    }));
                    place.push(self.render_checkout_picker(style, cx));
                }
            }
        }
        v_flex()
            .debug_selector(|| "panel-pickers".into())
            // Its menus' keys (Escape, Enter, the arrows) are bound in the composer's context.
            .key_context(KEY_CONTEXT)
            .children(place)
            .into_any_element()
    }

    /// The header's button for the panel, before the terminal's.
    fn render_details_toggle(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.inspector.as_ref()?;
        let is_shown = self.shows_inspector();
        Some(
            div()
                .debug_selector(|| "thread-header-details".into())
                .child(
                    IconButton::new("toggle-thread-details", IconName::SquareMenu)
                        .icon_size(IconSize::Small)
                        .toggle_state(is_shown)
                        .tooltip(Tooltip::text(if is_shown {
                            "Hide Thread Details"
                        } else {
                            "Show Thread Details"
                        }))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_inspector(cx))),
                )
                .into_any_element(),
        )
    }

    /// The tabbed panel beside the thread (Changes, Terminal, files, threads), shown or hidden
    /// by the shell.
    fn render_panel_toggle(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let is_shown = self.tabbed_panel?;
        Some(
            div()
                .debug_selector(|| "thread-header-panel".into())
                .child(
                    IconButton::new(
                        "toggle-tabbed-panel",
                        if is_shown {
                            IconName::ThreadsSidebarRightOpen
                        } else {
                            IconName::ThreadsSidebarRightClosed
                        },
                    )
                    .icon_size(IconSize::Small)
                    .toggle_state(is_shown)
                    .tooltip(Tooltip::text(if is_shown {
                        "Hide Panel"
                    } else {
                        "Show Panel"
                    }))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(AgentViewEvent::TogglePanel))),
                )
                .into_any_element(),
        )
    }

    /// Zed's agent options: log in again, log out, or restart the agent. A workspace pane's
    /// header shows them too.
    pub(crate) fn render_agent_options(&self, cx: &mut Context<Self>) -> AnyElement {
        let thread = self.thread.clone();
        let view = cx.weak_entity();
        let agent_name = self.agent_name(cx);
        let menu = PopoverMenu::new("thread-options")
            .menu(move |window, cx| {
                let thread = thread.clone();
                let view = view.clone();
                let agent_name = agent_name.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, cx| {
                    with_agent_options(menu, &thread, &view, &agent_name, cx)
                }))
            })
            .trigger_with_tooltip(
                IconButton::new("thread-options-trigger", IconName::Ellipsis)
                    .icon_size(IconSize::Small),
                Tooltip::text("Agent Options"),
            )
            .anchor(gpui::Anchor::TopRight);
        div()
            .debug_selector(|| "thread-options".into())
            .child(menu)
            .into_any_element()
    }
}

/// A panel row's icon and label, as `ThreadInspector::render_row`'s rows have them. Its padding
/// is what a picker's button leaves of [`rows::ROW_PADDING`]; a row without one sets its own.
pub(super) fn panel_row_content(icon: impl Into<AgentIcon>, label: SharedString) -> Div {
    h_flex()
        .w_full()
        .min_w_0()
        // With the button's own 4 px, as far in as the rows' content.
        .px(rows::ROW_PADDING - px(4.))
        .gap(rows::ROW_PADDING)
        .child(icon.into().size(IconSize::Medium).color(Color::Muted))
        .child(
            div()
                .debug_selector({
                    let label = label.clone();
                    move || format!("panel-row-label-{label}")
                })
                .flex_1()
                .min_w_0()
                .text_left()
                .child(rows::RowLabel(label)),
        )
}

/// What a thread changed: files, and lines added and removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ChangeStat {
    pub(super) files: usize,
    pub(super) additions: usize,
    pub(super) deletions: usize,
}

impl ChangeStat {
    /// What a task's thread changed, as its server kept it when it ended.
    pub(crate) fn of_task(changes: projects::TaskChanges) -> Self {
        Self {
            files: changes.files as usize,
            additions: changes.additions as usize,
            deletions: changes.deletions as usize,
        }
    }
}

/// Asks the thread's server what the thread changed, for its header's button. `None` when it
/// couldn't say.
pub(crate) fn load_change_stat(
    client: &ServerClient,
    thread_id: ThreadId,
) -> impl std::future::Future<Output = Option<ChangeStat>> + use<> {
    let request = client.request(Request::ThreadDiff {
        thread_id,
        scope: DiffScope::All,
    });
    async move {
        match request.await {
            Ok(Response::ThreadDiff(diff)) => Some(ChangeStat {
                files: diff.files.len(),
                additions: diff.files.iter().map(|file| file.additions as usize).sum(),
                deletions: diff.files.iter().map(|file| file.deletions as usize).sum(),
            }),
            Ok(response) => {
                log::error!("expected a diff, got {response:?}");
                None
            }
            Err(error) => {
                log::warn!("couldn't load the thread's changes: {error:#}");
                None
            }
        }
    }
}

/// The header's changes button: what the thread changed, in lines, as t3code's header shows it,
/// or the changes icon while it changed nothing.
pub(crate) fn render_changes_button(changes: ChangeStat, is_open: bool) -> AnyElement {
    let tooltip: SharedString = match changes.files {
        0 => "Show Changes".into(),
        1 => "Show Changes · 1 file changed".into(),
        count => format!("Show Changes · {count} files changed").into(),
    };
    if changes.files > 0 {
        ButtonLike::new("toggle-diff")
            .style(ButtonStyle::Outlined)
            .size(ButtonSize::Compact)
            .toggle_state(is_open)
            .child(
                div()
                    .px_1()
                    .child(diff_stat(changes.additions, changes.deletions)),
            )
            .tooltip(move |_, cx| Tooltip::for_action(tooltip.clone(), &ToggleDiff, cx))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleDiff), cx))
            .into_any_element()
    } else {
        IconButton::new("toggle-diff", IconName::Diff)
            .icon_size(IconSize::Small)
            .toggle_state(is_open)
            .tooltip(move |_, cx| Tooltip::for_action(tooltip.clone(), &ToggleDiff, cx))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleDiff), cx))
            .into_any_element()
    }
}
