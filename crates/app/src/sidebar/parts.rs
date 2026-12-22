//! Small pieces of a thread's row that other views draw too (the inspector, the Workspaces
//! view, Settings, the project switcher): its agent icon and account color, status pill and
//! dot, lineage labels, branch, relative time and the foot's buttons. Apart so the sidebar's own
//! modules aren't where those views reach.

use std::path::Path;
use std::time::SystemTime;

use agentz_protocol::agents::AgentId;
use gpui::{Action, AnyElement, App, Entity, FontWeight, Hsla};
use projects::{Thread, ThreadId};
use ui::{ContextMenu, ContextMenuEntry, Tooltip, prelude::*};

use crate::agent_icons::agent_logo_or;
use crate::controls::{AgentIcon, account_fill_color};
use crate::machines::{MachineId, Machines};
use crate::project_store::ThreadStatus;
use crate::server_client::ServerClient;
use crate::{OpenSettings, OpenUsage};

/// The sidebar's foot (`design/usage-panel` topic 8 A, t3code's `SidebarUtilityItem`s with
/// labels): a 44 px row with Settings and Usage as 32 px buttons, each with its icon and name.
/// Usage opens the sheet whose "Limits | Activity & Cost" switch has Stats. `id` tells the
/// Threads and Workspaces sidebars' apart.
pub fn render_sidebar_foot(id: &'static str, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let hover = colors.ghost_element_hover;
    let button =
        |name: &'static str, title: &'static str, icon: IconName, action: Box<dyn Action>| {
            let element_id = format!("{id}-{name}");
            let selector = element_id.clone();
            let tooltip_action = action.boxed_clone();
            h_flex()
                .id(SharedString::from(element_id))
                .debug_selector(move || selector)
                .h(px(32.))
                .px(px(10.))
                .gap_2()
                .flex_none()
                .rounded(px(7.))
                .cursor_pointer()
                .hover(move |button| button.bg(hover))
                .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
                .child(Label::new(title).color(Color::Muted).single_line())
                .tooltip(move |_, cx| Tooltip::for_action(title, tooltip_action.as_ref(), cx))
                .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
        };
    h_flex()
        .debug_selector(move || id.to_string())
        .flex_none()
        .h(px(44.))
        .px(px(6.))
        .gap_1()
        .border_t_1()
        .border_color(colors.border)
        .child(button(
            "settings",
            "Settings",
            IconName::Settings,
            Box::new(OpenSettings),
        ))
        .child(button(
            "usage",
            "Usage",
            IconName::Gauge,
            Box::new(OpenUsage),
        ))
        .into_any_element()
}

/// A short "time ago" label: `now`, `5m`, `3h`, `2d`, `1w`.
pub(crate) fn format_relative_time(time: SystemTime, now: SystemTime) -> String {
    let seconds = now.duration_since(time).unwrap_or_default().as_secs();
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    const WEEK: u64 = 7 * DAY;
    match seconds {
        seconds if seconds < MINUTE => "now".to_string(),
        seconds if seconds < HOUR => format!("{}m", seconds / MINUTE),
        seconds if seconds < DAY => format!("{}h", seconds / HOUR),
        seconds if seconds < WEEK => format!("{}d", seconds / DAY),
        seconds => format!("{}w", seconds / WEEK),
    }
}

/// t3code's Regenerate title, after Rename in a thread's menus, while the thread's machine
/// titles threads; "Regenerating Title…" and disabled till the new title is set.
pub(crate) fn with_regenerate_title(
    menu: ContextMenu,
    client: &Entity<ServerClient>,
    thread: ThreadId,
    cx: &App,
) -> ContextMenu {
    if !client.read(cx).can_regenerate_titles() {
        return menu;
    }
    let is_regenerating = client.read(cx).is_regenerating_title(thread);
    let client = client.clone();
    menu.item(
        ContextMenuEntry::new(if is_regenerating {
            "Regenerating Title…"
        } else {
            "Regenerate Title"
        })
        .icon(IconName::RefreshTitle)
        .icon_color(Color::Muted)
        .disabled(is_regenerating)
        .handler(move |_, cx| regenerate_title(&client, thread, cx)),
    )
}

/// Asks the thread's machine to title it again, as the menus' Regenerate Title row does
/// (the phone's thread menu sheet calls it too).
pub(crate) fn regenerate_title(client: &Entity<ServerClient>, thread: ThreadId, cx: &mut App) {
    client.update(cx, |client, cx| client.regenerate_title(thread, cx));
}

/// The icon of the agent a thread runs: its logo in its own color (else in `color`), or white
/// on its account's color ([`thread_account_color`]) while its agent has more than one account.
/// A terminal thread's is a terminal.
pub(crate) fn thread_agent_icon(
    machine: MachineId,
    thread: &Thread,
    color: Color,
    cx: &App,
) -> AgentIcon {
    let icon = match &thread.agent_id {
        Some(agent_id) => agent_logo_or(
            &AgentId::new(agent_id.clone()),
            IconName::Terminal,
            color,
            cx,
        ),
        None => Icon::new(IconName::Terminal).color(color),
    };
    AgentIcon::new(icon, thread_account_color(machine, thread, cx))
}

/// The color of the account a thread runs on, while its agent has others
/// ([`AgentAccounts::thread_color`]), behind its agent's icon.
///
/// [`AgentAccounts::thread_color`]: agentz_protocol::accounts::AgentAccounts::thread_color
pub(crate) fn thread_account_color(machine: MachineId, thread: &Thread, cx: &App) -> Option<Hsla> {
    let agent_id = AgentId::new(thread.agent_id.clone()?);
    let client = Machines::global(cx).read(cx).client(machine, cx)?;
    let hex = client.read(cx).thread_color(&agent_id, thread.account)?;
    account_fill_color(hex)
}

/// Purple, apart from the other statuses' colors. Every bundled theme's fourth player color is
/// one, and `Color::Player` skips the first (the local user's).
pub(crate) const AWAITING_INPUT_COLOR: Color = Color::Player(2);

/// The thread's subthreads that the parent's badge counts.
pub(crate) fn listed_subthreads(
    store: &projects::ProjectStore,
    thread: projects::ThreadId,
) -> Vec<&projects::Thread> {
    store
        .subthreads(thread)
        .into_iter()
        .filter(|thread| thread.task.as_ref().is_some_and(projects::Task::is_listed))
        .collect()
}

/// The thread's subthreads, and how many of them still run their task. The agent's own
/// subagents count only while they run, though they stay listed in the panel.
pub(super) fn subthread_counts(
    store: &projects::ProjectStore,
    thread: projects::ThreadId,
) -> (usize, usize) {
    let subthreads = listed_subthreads(store, thread);
    let running = subthreads
        .iter()
        .filter(|thread| {
            thread
                .task
                .as_ref()
                .is_some_and(|task| task.outcome.is_none())
        })
        .count();
    (subthreads.len(), running)
}

/// The subchats opened beside the thread that are still around: archived ones are out of the
/// way, as their parent's would be.
pub(super) fn subchat_count(store: &projects::ProjectStore, thread: projects::ThreadId) -> usize {
    store
        .subchats(thread)
        .filter(|subchat| subchat.archived_at.is_none())
        .count()
}

/// "3 subthreads, 1 running", or nothing without any.
pub(super) fn subthreads_label(count: usize, running: usize) -> Option<String> {
    match (count, running) {
        (0, _) => None,
        (1, 0) => Some("1 subthread".to_string()),
        (count, 0) => Some(format!("{count} subthreads")),
        (count, running) => Some(format!("{count} subthreads, {running} running")),
    }
}

/// "3 subthreads, 1 running · 2 subchats", what the details popover says a card's lineage
/// holds, now that the sidebar no longer lists it.
pub(super) fn lineage_label(subthreads: usize, running: usize, subchats: usize) -> Option<String> {
    let subchats = match subchats {
        0 => None,
        1 => Some("1 subchat".to_string()),
        count => Some(format!("{count} subchats")),
    };
    match (subthreads_label(subthreads, running), subchats) {
        (Some(subthreads), Some(subchats)) => Some(format!("{subthreads} · {subchats}")),
        (subthreads, subchats) => subthreads.or(subchats),
    }
}

/// t3code's running-subagents badge: "2 subagents running".
pub(super) fn running_subagents_label(running: usize) -> String {
    match running {
        1 => "1 subagent running".to_string(),
        running => format!("{running} subagents running"),
    }
}

/// Whether the sidebar lists the thread: never a subthread or a subchat, which open from their
/// parent's lineage in the inspector, as t3code keeps delegated threads under their parent.
pub(super) fn is_listed_in_sidebar(thread: &Thread) -> bool {
    thread.parent().is_none() && thread.remote_parent().is_none()
}

/// t3code's status colors (`SidebarThreadRow`'s `runStatus`): Working in the info color,
/// Waiting muted, Approval warning, Input indigo (the theme's purple here), and Done in the
/// success color, which shows only while the turn hasn't been seen. A failed turn is the error
/// color's (`design/small-and-wide`, topic 36 D).
pub(crate) fn status_color(status: ThreadStatus) -> Color {
    match status {
        ThreadStatus::PendingApproval => Color::Warning,
        ThreadStatus::AwaitingInput => AWAITING_INPUT_COLOR,
        ThreadStatus::Working => Color::Info,
        ThreadStatus::Waiting => Color::Muted,
        ThreadStatus::Failed(_) => Color::Error,
        ThreadStatus::Completed => Color::Success,
    }
}

/// t3code's status pill: a dot and a label in the status color.
pub(crate) fn render_status_pill(status: ThreadStatus, cx: &App) -> impl IntoElement {
    h_flex().gap_1().child(render_status_dot(status, cx)).child(
        Label::new(status.label())
            .size(LabelSize::Small)
            .weight(FontWeight::MEDIUM)
            .color(status_color(status)),
    )
}

/// An agent's icon with the dot of how its thread stands at its corner, cut out of what's
/// under it, `background`.
pub(crate) fn render_agent_with_state(
    icon: AgentIcon,
    status: Option<ThreadStatus>,
    background: Hsla,
    cx: &App,
) -> AnyElement {
    div()
        .relative()
        .flex_none()
        .child(icon.size(IconSize::Small))
        .children(status.map(|status| {
            div()
                .absolute()
                .right(px(-3.))
                .bottom(px(-3.))
                .size(px(8.))
                .rounded_full()
                .border(px(1.5))
                .border_color(background)
                .bg(status_color(status).color(cx))
        }))
        .into_any_element()
}

pub(crate) fn render_status_dot(status: ThreadStatus, cx: &App) -> impl IntoElement {
    div()
        .flex_none()
        .size_1p5()
        .rounded_full()
        .bg(status_color(status).color(cx))
}

/// The branch a terminal's folder is on, or outside git, where the folder is. Under a title
/// that isn't the repository's name, the branch says which repository it's in.
pub(super) fn folder_branch_label(
    folder: &projects::TerminalFolder,
    title: Option<&str>,
) -> Option<String> {
    if folder.is_repository {
        let branch = folder.branch.as_deref()?;
        Some(repository_branch(
            title,
            folder.repository.as_deref(),
            branch,
        ))
    } else {
        Some(
            folder
                .display_path
                .clone()
                .unwrap_or_else(|| folder.path.display().to_string()),
        )
    }
}

/// `repository/branch`, unless the title already is the repository's name.
pub(crate) fn repository_branch(
    title: Option<&str>,
    repository: Option<&str>,
    branch: &str,
) -> String {
    match (title, repository) {
        (Some(title), Some(repository)) if title != repository => {
            format!("{repository}/{branch}")
        }
        _ => branch.to_string(),
    }
}

/// A chat's icon, in a slot as wide as a project's icon so names line up.
pub(crate) fn render_chat_icon() -> AnyElement {
    h_flex()
        .size_4()
        .flex_none()
        .justify_center()
        .child(
            Icon::new(IconName::Chat)
                .size(IconSize::Small)
                .color(Color::Muted),
        )
        .into_any_element()
}

pub(crate) fn render_folder_icon() -> AnyElement {
    h_flex()
        .size_4()
        .flex_none()
        .justify_center()
        .child(
            Icon::new(IconName::Folder)
                .size(IconSize::Small)
                .color(Color::Muted),
        )
        .into_any_element()
}

pub(super) fn folder_name(folder: &Path) -> SharedString {
    folder
        .file_name()
        .map_or_else(
            || folder.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
        .into()
}
