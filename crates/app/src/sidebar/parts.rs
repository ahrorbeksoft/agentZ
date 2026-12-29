//! Small pieces of a thread's row that other views draw too (the inspector, Settings, the
//! project switcher): its agent icon and account color, status pill,
//! lineage labels, branch, relative time and the foot's buttons. Apart so the sidebar's own
//! modules aren't where those views reach.

use std::path::Path;

use agentz_protocol::agents::AgentId;
use gpui::{Action, AnyElement, App, Entity, FontWeight, Hsla};
use projects::{Thread, ThreadId};
use ui::{ContextMenu, ContextMenuEntry, Tooltip, prelude::*};

use crate::agent_icons::agent_logo_or;
use crate::controls::{AgentIcon, account_fill_color};
use crate::machines::{MachineId, Machines};
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::server_client::ServerClient;
use crate::status_marks::render_status_icon;
use crate::subthread_state::SubthreadState;
pub(crate) use crate::times::format_relative_time;
use crate::{OpenSettings, OpenUsage};

/// The sidebar's foot (`design/usage-panel` topic 8 A, t3code's `SidebarUtilityItem`s with
/// labels): a 44 px row with Settings and Usage as 32 px buttons, each with its icon and name.
/// Usage opens the sheet whose "Limits | Activity & Cost" switch has Stats.
pub fn render_sidebar_foot(cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let hover = colors.ghost_element_hover;
    let button =
        |name: &'static str, title: &'static str, icon: IconName, action: Box<dyn Action>| {
            let element_id = format!("sidebar-foot-{name}");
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
        .debug_selector(|| "sidebar-foot".into())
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

/// The thread's subthreads that the parent's badge counts.
pub(super) fn listed_subthreads(
    store: &projects::ProjectStore,
    thread: projects::ThreadId,
) -> Vec<&projects::Thread> {
    store
        .subthreads(thread)
        .into_iter()
        .filter(|thread| thread.task.as_ref().is_some_and(projects::Task::is_listed))
        .collect()
}

/// How each of the thread's listed subthreads stands. The agent's own subagents are among them
/// only while they run, though they stay listed in the panel.
pub(super) fn subthread_states(
    store: &ProjectStore,
    thread: projects::ThreadId,
) -> Vec<SubthreadState> {
    listed_subthreads(store, thread)
        .into_iter()
        .filter_map(|thread| SubthreadState::of(store, thread))
        .collect()
}

/// The subchats opened beside the thread that are still around: archived ones are out of the
/// way, as their parent's would be.
pub(super) fn subchat_count(store: &projects::ProjectStore, thread: projects::ThreadId) -> usize {
    store
        .subchats(thread)
        .filter(|subchat| subchat.archived_at.is_none())
        .count()
}

/// "3 subthreads", or nothing without any.
fn subthreads_label(states: &[SubthreadState]) -> Option<String> {
    match states.len() {
        0 => None,
        1 => Some("1 subthread".to_string()),
        count => Some(format!("{count} subthreads")),
    }
}

/// "2 need you, 1 working", in the panel's words: what the subthreads that haven't ended are
/// doing, or nothing once they all have.
fn live_subthreads_label(states: &[SubthreadState]) -> Option<String> {
    let needing = states.iter().filter(|state| state.needs_user()).count();
    let working = states
        .iter()
        .filter(|state| **state == SubthreadState::Working)
        .count();
    let needing = match needing {
        0 => None,
        1 => Some("1 needs you".to_string()),
        count => Some(format!("{count} need you")),
    };
    let working = (working > 0).then(|| format!("{working} working"));
    match (needing, working) {
        (Some(needing), Some(working)) => Some(format!("{needing}, {working}")),
        (needing, working) => needing.or(working),
    }
}

/// "3 subthreads: 2 need you, 1 working", the tooltip of a parent card's badge.
pub(super) fn subthreads_tooltip(states: &[SubthreadState]) -> Option<String> {
    let count = subthreads_label(states)?;
    Some(match live_subthreads_label(states) {
        Some(live) => format!("{count}: {live}"),
        None => count,
    })
}

/// "3 subthreads, 1 working · 2 subchats", what the details popover says a card's lineage
/// holds.
pub(super) fn lineage_label(subthreads: &[SubthreadState], subchats: usize) -> Option<String> {
    let subchats = match subchats {
        0 => None,
        1 => Some("1 subchat".to_string()),
        count => Some(format!("{count} subchats")),
    };
    let subthreads =
        subthreads_label(subthreads).map(|count| match live_subthreads_label(subthreads) {
            Some(live) => format!("{count}, {live}"),
            None => count,
        });
    match (subthreads, subchats) {
        (Some(subthreads), Some(subchats)) => Some(format!("{subthreads} · {subchats}")),
        (subthreads, subchats) => subthreads.or(subchats),
    }
}

/// Whether the sidebar lists the thread: never a subthread or a subchat, which open from their
/// parent's lineage in the inspector, as t3code keeps delegated threads under their parent.
pub(super) fn is_listed_in_sidebar(thread: &Thread) -> bool {
    thread.parent().is_none() && thread.remote_parent().is_none()
}

/// t3code's status pill: the status's icon and its label in the status color.
pub(crate) fn render_status_pill(status: ThreadStatus) -> impl IntoElement {
    h_flex().gap_1().child(render_status_icon(status)).child(
        Label::new(status.label())
            .size(LabelSize::Small)
            .weight(FontWeight::MEDIUM)
            .color(status.color()),
    )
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
pub(super) fn repository_branch(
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
