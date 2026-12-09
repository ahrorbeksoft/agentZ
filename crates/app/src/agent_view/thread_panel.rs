//! The thread's panel (`design/thread-panel`): its toolbar buttons, the rows for where the
//! thread works, its account's usage and its changes, and the agent's options.

use std::time::Duration;

use agentz_protocol::diff::DiffScope;
use agentz_protocol::{Request, Response};
use gpui::{
    Anchor, Animation, AnimationExt as _, AnyElement, App, Context, Pixels, pulsating_between,
};
use projects::ThreadId;
use ui::{
    ButtonLike, ContextMenu, LOOPING_ANIMATION_FPS, PopoverMenu, ScrollAxes, Tooltip, prelude::*,
};

use crate::controls::AgentIcon;
use crate::server_client::ServerClient;
use crate::thread_inspector::{INSPECTOR_GAP, INSPECTOR_WIDTH, ThreadInspector};
use crate::usage_limits::{LOW_PERCENT, UsagePopover};
use crate::{ToggleDiff, ToggleTerminalDrawer, open_in_editor};

use super::agent_picker::with_agent_options;
use super::composer::ChipStyle;
use super::format::{diff_stat, indicator_dot};
use super::panes::open_with;
use super::{AgentView, KEY_CONTEXT, TOOLBAR_HEIGHT, with_scrollbar};

mod machine_load;

/// The servers' part of the panel: a row at least, and five before it scrolls.
const SERVERS_MIN_HEIGHT: Pixels = px(68.);
const SERVERS_MAX_HEIGHT: Pixels = px(190.);

impl AgentView {
    /// The changes, terminal and agent options buttons; a chat's agent options alone.
    /// The commands still running in the thread's terminals while its drawer is hidden.
    fn hidden_running_commands(&self, cx: &App) -> Vec<String> {
        if self.is_drawer_open {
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
            // The panel's toggle, then the drawer's (`design/thread-panel-2`, topic 1 A): the
            // right panel, then the bottom one.
            .children(self.render_details_toggle(cx))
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
    /// docked at its right or floating over it, the same rows for a new thread and a sent one:
    /// where it works with Open in, its git, its servers and its lineage, which scrolls, over a
    /// foot that stays with its context and its account's usage.
    pub(super) fn render_thread_panel(
        &self,
        is_new_thread: bool,
        is_floating: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let inspector = self.inspector.clone()?;
        // Where the thread works, at its own height; then its servers, between a least and a
        // most height; then its agents and chats, which take what's left and scroll; then the
        // foot.
        let mut top: Vec<AnyElement> = Vec::new();
        let mut lineage: Vec<AnyElement> = Vec::new();
        let mut servers: Option<AnyElement> = None;
        let mut foot: Vec<AnyElement> = Vec::new();
        if is_new_thread {
            top.extend(self.render_panel_pickers(cx));
        } else {
            let (machine, git, thread_servers, thread_lineage, context) =
                inspector.update(cx, |inspector, cx| {
                    (
                        inspector.render_machine_row(cx),
                        inspector.render_git_section(self.is_diff_open, cx),
                        inspector.render_servers(cx),
                        inspector.render_lineage_sections(cx),
                        inspector.render_context_bar(cx),
                    )
                });
            top.push(
                v_flex()
                    .p_1()
                    .child(machine)
                    .children(self.render_panel_open_in(cx))
                    .into_any_element(),
            );
            top.extend(git);
            lineage = thread_lineage;
            servers = thread_servers;
            foot.extend(context);
        }
        foot.extend(self.render_panel_usage(cx));
        foot.extend(machine_load::render_machine_load(&self.client, window, cx));
        let border = cx.theme().colors().border;
        let lineage = (!lineage.is_empty()).then(|| {
            with_scrollbar(
                v_flex()
                    .id("thread-panel-lineage")
                    .debug_selector(|| "thread-panel-lineage".into())
                    .flex_auto()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(lineage),
                // As its content high while it fits; floating, the card's height is its
                // content's, so a basis of nothing would leave none.
                v_flex().flex_auto().min_h_0(),
                format!("thread-panel-lineage-{}", self.thread_id.0),
                ScrollAxes::Vertical,
                window,
                cx,
            )
        });
        let fills_below_top = lineage.is_none() && !is_floating;
        let servers = servers.map(|servers| {
            v_flex()
                .debug_selector(|| "inspector-servers".into())
                .flex_none()
                .min_h(SERVERS_MIN_HEIGHT)
                .max_h(SERVERS_MAX_HEIGHT)
                .border_t_1()
                .border_color(border)
                .child(
                    h_flex().flex_none().min_h(px(28.)).px_3().child(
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
                        .px_1()
                        .pb_1()
                        .overflow_y_scroll()
                        .child(servers),
                    v_flex().flex_auto().min_h_0(),
                    format!("thread-panel-servers-{}", self.thread_id.0),
                    ScrollAxes::Vertical,
                    window,
                    cx,
                ))
        });
        let colors = cx.theme().colors();
        let panel = v_flex()
            .debug_selector(|| "thread-inspector".into())
            .w(INSPECTOR_WIDTH)
            .flex_none()
            .child(
                v_flex()
                    .id("thread-panel")
                    // Fills the docked panel, so the foot sits at its bottom; floating, it
                    // gives way under the card's height.
                    .flex_auto()
                    .min_h_0()
                    .child(
                        v_flex()
                            .debug_selector(|| "thread-panel-top".into())
                            .flex_none()
                            .children(top),
                    )
                    .children(servers)
                    .children(lineage)
                    // Docked, the space left goes under them, so the foot sits at the bottom.
                    .when(fills_below_top, |this| this.child(div().flex_auto())),
            )
            .when(!foot.is_empty(), |panel| {
                panel.child(
                    v_flex()
                        .debug_selector(|| "thread-panel-foot".into())
                        .flex_none()
                        .py_1()
                        .border_t_1()
                        .border_color(colors.border)
                        .children(foot),
                )
            });
        Some(if is_floating {
            // Opaque, as the window's background is see-through over a blur and the
            // conversation would show through.
            let mut background = colors.elevated_surface_background;
            background.a = 1.;
            // It fits under the header, whatever is left of the view.
            let max_height = if self.view_height > px(0.) {
                (self.view_height - TOOLBAR_HEIGHT - INSPECTOR_GAP * 2.).max(px(160.))
            } else {
                px(560.)
            };
            panel
                .max_h(max_height)
                .rounded_xl()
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
                .h_full()
                .border_l_1()
                .border_color(colors.border)
                .bg(colors.panel_background)
                .into_any_element()
        })
    }

    /// Open in the editor, under where the thread works. A chat has none.
    fn render_panel_open_in(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (machine, folder) = self.editor_target(cx)?;
        Some(open_in_editor::render_panel_row(
            machine,
            folder,
            open_with(cx.weak_entity()),
            cx,
        ))
    }

    /// The thread's account's usage in the panel's foot, above Context
    /// (`design/thread-panel-2`, topic 4 A): the window the usage setting picks as a bar of
    /// what's left; a click opens the account's windows.
    fn render_panel_usage(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let window = self.gauged_window(cx)?;
        let agent_id = self.agent_id.clone()?;
        let account = self.store.read(cx).thread(self.thread_id)?.account;
        let left = window.left_percent();
        let status = cx.theme().status();
        let fill = if left == 0 {
            status.error
        } else if left <= LOW_PERCENT {
            status.warning
        } else {
            status.success
        };
        let remaining = (left as f32 / 100.).clamp(0., 1.);
        let usage_page = self
            .registry
            .read(cx)
            .agent(&agent_id)
            .and_then(|agent| agent.accounts.as_ref())
            .and_then(|support| support.usage_page.clone());
        let client = self.client.clone();
        let limit_reset = self.limit_reset_action(agent_id.clone(), account, cx);
        let meter = ThreadInspector::render_meter(
            "panel-usage",
            window.label.clone().into(),
            remaining,
            fill,
            format!("{left}% left").into(),
            cx,
        );
        Some(
            div()
                .debug_selector(|| "panel-usage".into())
                .px_1()
                .child(
                    PopoverMenu::new("panel-usage-menu")
                        .full_width(true)
                        .trigger_with_tooltip(
                            ButtonLike::new("panel-usage")
                                .style(ButtonStyle::Subtle)
                                .height(px(28.).into())
                                .full_width()
                                .child(meter),
                            Tooltip::text(format!("{}: {left}% left", window.label)),
                        )
                        .menu(move |window, cx| {
                            Some(cx.new(|cx| {
                                UsagePopover::new(
                                    client.clone(),
                                    agent_id.clone(),
                                    account,
                                    usage_page.clone(),
                                    limit_reset.clone(),
                                    window,
                                    cx,
                                )
                            }))
                        })
                        .anchor(Anchor::BottomRight)
                        .offset(gpui::point(px(0.), px(-4.))),
                )
                .into_any_element(),
        )
    }

    /// A new thread's pickers for where it will work (`design/thread-panel`, topic 4 A), drawn
    /// as the sent thread's rows (`design/thread-panel-2`, topic 2 A): the machine and the
    /// checkout (a Workspaces thread's folder; a chat's machine alone) with Open in, then the
    /// branch (a planned worktree's "From").
    fn render_panel_pickers(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let is_chat = self.is_chat(cx);
        let style = ChipStyle::PanelRow;
        let mut place = Vec::new();
        match &self.replacing {
            Some(status) => place.push(
                h_flex()
                    .min_h(px(30.))
                    .px_2()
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
        place.extend(self.render_panel_open_in(cx));
        let mut sections = vec![
            v_flex()
                .debug_selector(|| "panel-pickers".into())
                // Its menus' keys (Escape, Enter, the arrows) are bound in the composer's
                // context.
                .key_context(KEY_CONTEXT)
                .p_1()
                .children(place)
                .into_any_element(),
        ];
        if !is_chat {
            let branch = match self.planned_workspace(cx) {
                Some(plan) if self.replacing.is_none() => {
                    Some(self.render_base_picker(plan, style, cx))
                }
                _ => self.render_strip_branch("new-thread-branch", style, cx),
            };
            sections.extend(branch.map(|branch| {
                ThreadInspector::render_section(cx)
                    .key_context(KEY_CONTEXT)
                    .child(branch)
                    .into_any_element()
            }));
        }
        sections
    }

    /// The header's button for the panel, before the terminal's.
    fn render_details_toggle(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.inspector.as_ref()?;
        let is_shown = self.shows_inspector();
        Some(
            div()
                .debug_selector(|| "thread-header-details".into())
                .child(
                    IconButton::new(
                        "toggle-thread-details",
                        if is_shown {
                            IconName::ThreadsSidebarRightOpen
                        } else {
                            IconName::ThreadsSidebarRightClosed
                        },
                    )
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

/// A panel row's icon and label, as `ThreadInspector::render_row`'s rows have them.
pub(super) fn panel_row_content(icon: impl Into<AgentIcon>, label: SharedString) -> Div {
    h_flex()
        .w_full()
        .min_w_0()
        .px_1()
        .gap_2()
        .child(icon.into().size(IconSize::Small).color(Color::Muted))
        .child(div().flex_1().min_w_0().child(Label::new(label).truncate()))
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
    pub(super) fn of_task(changes: projects::TaskChanges) -> Self {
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
