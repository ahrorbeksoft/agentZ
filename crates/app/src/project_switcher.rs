//! The project picker behind the title bar's project button, modeled on Zed's recent-projects
//! popover: search, "All projects", Chats, the projects with their icons, and Add Project. With
//! other machines, projects are listed under their machine, and combined ones above them, and
//! the Machines group at the bottom picks whose threads show (`machine_filter.rs`).

use std::rc::Rc;

use crate::machines::{GroupKey, MachineId, Machines, ProjectGroup, ProjectKey, Scope};
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, ScrollHandle, Subscription, Window,
};
use text_input::{TextInput, TextInputEvent};
use ui::{
    ButtonLike, Divider, HighlightedLabel, KeyBinding as KeyBindingHint, ListItem, ListItemSpacing,
    ListSubHeader, Tooltip, WithScrollbar as _, prelude::*,
};

use crate::controls::{nothing_listed, picker_note};
use crate::dialog_layout::{list_row_icon, picker_search_row};
use crate::project_info::render_project_icon;
use crate::sidebar::render_chat_icon;
use crate::status_marks::render_status_icon;
use crate::{AddProject, CloneRepository, responsive};
use search_folding::{MatchRank, SearchQuery};

mod machine_filter;

pub(crate) const KEY_CONTEXT: &str = "ProjectSwitcher";
const ALL_PROJECTS_LABEL: &str = "All projects";
const CHATS_LABEL: &str = "Chats";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

#[derive(Clone, PartialEq)]
enum Entry {
    AllProjects,
    Chats,
    Project(GroupKey),
}

impl Entry {
    fn scope(&self) -> Scope {
        match self {
            Entry::AllProjects => Scope::All,
            Entry::Chats => Scope::Chats,
            Entry::Project(key) => Scope::Group(key.clone()),
        }
    }
}

pub struct ProjectSwitcher {
    machines: Entity<Machines>,
    open_project_settings: Rc<dyn Fn(ProjectKey, &mut Window, &mut App)>,
    search: Entity<TextInput>,
    /// The focus where the search doesn't take it at once: on a phone it would bring the
    /// keyboard up over the projects, most often opened to press one.
    focus_handle: FocusHandle,
    opens_on_search: bool,
    entries: Vec<Entry>,
    /// The heading each project entry is listed under.
    sections: Vec<SharedString>,
    /// Byte positions of the search's letters in each entry's name, for highlighting.
    match_positions: Vec<Vec<usize>>,
    selected_index: usize,
    scroll_handle: ScrollHandle,
    /// Whether the Machines group is open: as it opens, while the filter leaves a machine out.
    machines_expanded: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for ProjectSwitcher {}

impl Focusable for ProjectSwitcher {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.opens_on_search {
            self.search.focus_handle(cx)
        } else {
            self.focus_handle.clone()
        }
    }
}

impl ProjectSwitcher {
    pub fn new(
        open_project_settings: impl Fn(ProjectKey, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let machines = Machines::global(cx);
        let search = cx.new(|cx| TextInput::new("Search projects…", cx));
        let subscriptions = vec![
            cx.subscribe(&search, |this, _, _: &TextInputEvent, cx| {
                this.selected_index = 0;
                this.scroll_handle.scroll_to_item(0);
                this.update_entries(cx)
            }),
            cx.observe(&machines, |this, _, cx| this.update_entries(cx)),
        ];
        let machines_expanded = machines.read(cx).hides_machines(cx);

        let mut this = Self {
            machines,
            open_project_settings: Rc::new(open_project_settings),
            search,
            focus_handle: cx.focus_handle(),
            opens_on_search: !(responsive::has_phone_chrome(window)
                && responsive::is_touch_device()),
            entries: Vec::new(),
            sections: Vec::new(),
            match_positions: Vec::new(),
            selected_index: 0,
            scroll_handle: ScrollHandle::new(),
            machines_expanded,
            _subscriptions: subscriptions,
        };
        this.update_entries(cx);
        let current = match this.machines.read(cx).scope(cx) {
            Scope::All => Entry::AllProjects,
            Scope::Chats => Entry::Chats,
            Scope::Group(key) => Entry::Project(key),
        };
        if let Some(index) = this.entries.iter().position(|entry| *entry == current) {
            this.selected_index = index;
        }
        window.focus(&this.focus_handle(cx), cx);
        this
    }

    fn update_entries(&mut self, cx: &mut Context<Self>) {
        let query = SearchQuery::new(self.search.read(cx).text().trim());
        let machines = self.machines.read(cx);

        // Each with the heading it's under, the entries before the projects under none.
        let mut found: Vec<(MatchRank, Entry, SharedString, Vec<usize>)> = Vec::new();
        if let Some((rank, positions)) = query.rank(ALL_PROJECTS_LABEL) {
            found.push((rank, Entry::AllProjects, SharedString::default(), positions));
        }
        if Machines::chats_enabled(cx)
            && let Some((rank, positions)) = query.rank(CHATS_LABEL)
        {
            found.push((rank, Entry::Chats, SharedString::default(), positions));
        }
        let section = |group: &crate::machines::ProjectGroup| -> (usize, SharedString) {
            if !machines.has_remotes() {
                return (0, "Projects".into());
            }
            match group.machines().as_slice() {
                [machine] => (
                    1 + machines
                        .clients()
                        .iter()
                        .position(|client| client.read(cx).machine() == *machine)
                        .unwrap_or(usize::MAX - 1),
                    machines.label(*machine, cx),
                ),
                _ => (0, "On several machines".into()),
            }
        };
        let mut groups: Vec<_> = machines
            .project_groups(cx)
            .into_iter()
            .filter_map(|group| {
                let (rank, positions) = match_group(&query, &group, machines, cx)?;
                Some((section(&group), rank, group.key, positions))
            })
            .collect();
        // Stable, so projects that match as closely keep their order in each section.
        groups.sort_by_key(|((place, _), rank, ..)| (*place, *rank));
        found.extend(
            groups
                .into_iter()
                .map(|((_, title), rank, key, positions)| {
                    (rank, Entry::Project(key), title, positions)
                }),
        );
        // The sections come before how closely a name matches, so once a name holds what's
        // typed, those with only its letters go: Enter would open one under an earlier heading.
        let holds_it = |(rank, entry, ..): &(MatchRank, Entry, SharedString, Vec<usize>)| {
            rank.is_whole() && matches!(entry, Entry::Project(_))
        };
        if found.iter().any(holds_it) {
            found.retain(|(rank, ..)| !matches!(rank, MatchRank::Letters(_)));
        }

        self.entries.clear();
        self.sections.clear();
        self.match_positions.clear();
        for (_, entry, section, positions) in found {
            self.entries.push(entry);
            self.sections.push(section);
            self.match_positions.push(positions);
        }
        self.selected_index = self
            .selected_index
            .min(self.entries.len().saturating_sub(1));
        cx.notify();
    }

    fn select_next(&mut self, _: &menu::SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        if !self.entries.is_empty() {
            self.selected_index = (self.selected_index + 1) % self.entries.len();
            self.scroll_to_selection();
            cx.notify();
        }
    }

    /// Whether the entry is the first of its section, under a heading.
    fn starts_section(&self, index: usize) -> bool {
        matches!(self.entries.get(index), Some(Entry::Project(_)))
            && (index == 0
                || !matches!(self.entries.get(index - 1), Some(Entry::Project(_)))
                || self.sections.get(index - 1) != self.sections.get(index))
    }

    /// Keeps the selected row in view. The list's children are its rows plus a heading before
    /// each section.
    fn scroll_to_selection(&self) {
        let headings = (0..=self.selected_index)
            .filter(|index| self.starts_section(*index))
            .count();
        self.scroll_handle
            .scroll_to_item(self.selected_index + headings);
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.entries.is_empty() {
            self.selected_index = self
                .selected_index
                .checked_sub(1)
                .unwrap_or(self.entries.len() - 1);
            self.scroll_to_selection();
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(entry) = self.entries.get(self.selected_index).cloned() {
            self.choose(&entry, cx);
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn choose(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        Machines::set_scope(entry.scope(), cx);
        cx.emit(DismissEvent);
    }

    fn render_entry(&self, index: usize, entry: Entry, cx: &mut Context<Self>) -> AnyElement {
        let machines = self.machines.read(cx);
        let is_current = machines.scope(cx) == entry.scope();
        let positions = self.match_positions.get(index).cloned().unwrap_or_default();
        let check = is_current.then(|| {
            Icon::new(IconName::Check)
                .size(IconSize::Small)
                .color(Color::Accent)
        });
        let item = ListItem::new(("project-switcher-entry", index))
            .inset(true)
            .spacing(ListItemSpacing::Sparse)
            .toggle_state(index == self.selected_index)
            .on_click({
                let entry = entry.clone();
                cx.listener(move |this, _, _, cx| this.choose(&entry, cx))
            });

        match entry {
            Entry::AllProjects => {
                let count = machines.project_groups(cx).len();
                let detail = match count {
                    1 => "1 project".to_string(),
                    count => format!("{count} projects"),
                };
                item.start_slot(list_row_icon(IconName::ListTree))
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_1()
                            .child(HighlightedLabel::new(ALL_PROJECTS_LABEL, positions))
                            .child(Label::new(detail).color(Color::Muted)),
                    )
                    .end_slot::<Icon>(check)
                    .into_any_element()
            }
            Entry::Chats => {
                let detail = match machines.chat_count(cx) {
                    1 => "1 chat".to_string(),
                    count => format!("{count} chats"),
                };
                let status = machines.chats_status(cx).map(render_status_icon);
                item.start_slot(render_chat_icon())
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_1()
                            .child(HighlightedLabel::new(CHATS_LABEL, positions))
                            .child(Label::new(detail).color(Color::Muted))
                            .children(status),
                    )
                    .end_slot::<Icon>(check)
                    .into_any_element()
            }
            Entry::Project(key) => {
                let Some(group) = machines.group(&key, cx) else {
                    return div().into_any_element();
                };
                let Some((machine, project)) = group.primary() else {
                    return div().into_any_element();
                };
                let id = ProjectKey {
                    machine,
                    project: project.id,
                };
                let name = group.name();
                // A project on one machine is under that machine's heading.
                let machine_icons = render_machine_icons(&group, cx);
                let path: SharedString = group
                    .members
                    .iter()
                    .map(|(machine, project)| match machine {
                        MachineId::Local => compact_path(&project.path),
                        machine => {
                            format!(
                                "{}: {}",
                                machines.label(*machine, cx),
                                project.path.display()
                            )
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
                    .into();
                let tooltip_title = name.clone();
                let open_project_settings = self.open_project_settings.clone();
                let status = machines.group_status(&group, cx).map(render_status_icon);
                let is_offline = machines.is_group_offline(&group, cx);
                item.start_slot(render_project_icon(machine, project, px(16.), cx))
                    .child(
                        // Like Zed's popover, the path shows on hover rather than in the row.
                        h_flex()
                            .id(("project-switcher-row", index))
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .debug_selector(move || {
                                        format!("project-switcher-name-{index}")
                                    })
                                    .min_w_0()
                                    .child(HighlightedLabel::new(name, positions).truncate()),
                            )
                            .children(machine_icons)
                            .when(is_offline, |row| row.opacity(0.5))
                            .children(status)
                            .tooltip(move |_, cx| {
                                Tooltip::with_meta(tooltip_title.clone(), None, path.clone(), cx)
                            }),
                    )
                    .end_slot(
                        h_flex().flex_none().gap_1().children(check).child(
                            IconButton::new(("project-settings", index), IconName::Settings)
                                .icon_size(IconSize::Small)
                                .tooltip(Tooltip::text("Project Settings"))
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    cx.stop_propagation();
                                    cx.emit(DismissEvent);
                                    // After the popover has closed and given focus back, so
                                    // settings can take it.
                                    let open_project_settings = open_project_settings.clone();
                                    window.defer(cx, move |window, cx| {
                                        open_project_settings(id, window, cx)
                                    });
                                })),
                        ),
                    )
                    .into_any_element()
            }
        }
    }
}

impl Render for ProjectSwitcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let divider = cx.theme().colors().border;
        let mut rows = Vec::with_capacity(self.entries.len() + 1);
        for (index, entry) in self.entries.clone().into_iter().enumerate() {
            if self.starts_section(index) {
                let title = self.sections.get(index).cloned().unwrap_or_default();
                rows.push(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .when(index > 0, |this| this.mt_1().child(Divider::horizontal()))
                        .child(ListSubHeader::new(title).inset(true))
                        .into_any_element(),
                );
            }
            rows.push(self.render_entry(index, entry, cx));
        }

        v_flex()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            // Like Zed's menus, a click anywhere outside closes it.
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .w(rems(22.))
            .elevation_3(cx)
            .overflow_hidden()
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(picker_search_row(&self.search, cx))
            .child(
                // The scrollbar sits on this non-scrolling wrapper so it stays put, as in Zed.
                div()
                    .id("project-switcher-scroll")
                    .child(
                        v_flex()
                            .id("project-switcher-entries")
                            .max_h(rems(24.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .p_1()
                            .children(rows)
                            .when(self.entries.is_empty(), |list| {
                                let query = self.search.read(cx).text();
                                list.child(picker_note(nothing_listed(
                                    query,
                                    "Add your first project",
                                )))
                            }),
                    )
                    .vertical_scrollbar_for(&self.scroll_handle, window, cx),
            )
            .children(self.render_machine_filter(cx))
            .child(
                v_flex()
                    .p_1()
                    .border_t_1()
                    .border_color(divider)
                    .child(foot_row(
                        "add-project",
                        "Add Project…",
                        IconName::FolderOpen,
                        AddProject,
                        cx,
                    ))
                    .child(foot_row(
                        "clone-repository",
                        "Clone Repository…",
                        IconName::GitBranch,
                        CloneRepository,
                        cx,
                    )),
            )
    }
}

/// A row under the projects that adds one.
fn foot_row(
    id: &'static str,
    label: &'static str,
    icon: IconName,
    action: impl gpui::Action,
    cx: &mut Context<ProjectSwitcher>,
) -> impl IntoElement {
    ButtonLike::new(id)
        .full_width()
        .child(
            h_flex()
                .w_full()
                .px_1()
                .gap_2()
                .justify_between()
                .child(
                    h_flex()
                        .gap_2()
                        .child(list_row_icon(icon))
                        .child(Label::new(label)),
                )
                .child(KeyBindingHint::for_action(&action, cx)),
        )
        .on_click(cx.listener(move |_, _, window, cx| {
            window.dispatch_action(action.boxed_clone(), cx);
            cx.emit(DismissEvent);
        }))
}

/// How a project matches what's typed, by its name, or by a folder or another machine it's in,
/// which has nothing in the name to light up.
pub(crate) fn match_group(
    query: &SearchQuery,
    group: &ProjectGroup,
    machines: &Machines,
    cx: &App,
) -> Option<(MatchRank, Vec<usize>)> {
    query.rank_or(&group.name(), |query| {
        group.members.iter().any(|(machine, project)| {
            query.is_in(&project.path.to_string_lossy())
                || (*machine != MachineId::Local && query.is_in(&machines.label(*machine, cx)))
        })
    })
}

/// The machines a project combined from several is on, each by its icon (its kind, as
/// Settings › Machines chose it), named in the icon's tooltip. `None` on one machine.
pub(crate) fn render_machine_icons(group: &ProjectGroup, cx: &App) -> Option<AnyElement> {
    let group_machines = group.machines();
    if group_machines.len() < 2 {
        return None;
    }
    let machines = Machines::global(cx).read(cx);
    Some(
        h_flex()
            .flex_none()
            .gap_0p5()
            .children(
                group_machines
                    .into_iter()
                    .enumerate()
                    .map(|(index, machine)| {
                        let label = machines.label(machine, cx);
                        div()
                            .id(("machine-icon", index))
                            .debug_selector(|| format!("machine-icon-{label}"))
                            .child(
                                Icon::new(machines.machine_icon(machine, cx))
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            )
                            .tooltip(Tooltip::text(label))
                    }),
            )
            .into_any_element(),
    )
}

pub fn compact_path(path: &std::path::Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(relative) = path.strip_prefix(&home)
    {
        return format!("~/{}", relative.display());
    }
    path.display().to_string()
}

#[cfg(test)]
mod view_tests {
    use gpui::TestAppContext;
    use projects::{Project, ProjectId, ProjectsSnapshot, RepositoryIdentity};

    use super::{Entry, ProjectSwitcher};
    use crate::machines::{MachineId, Machines, Scope};
    use crate::server_client::ServerClient;

    /// This Mac, with projects in these folders.
    fn init_projects(paths: &[&str], cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
            client.update(cx, |client, cx| client.set_online_for_test(cx));
            let projects = client.read(cx).projects().clone();
            projects.update(cx, |store, cx| {
                store.set_snapshot(
                    ProjectsSnapshot {
                        projects: (1..)
                            .zip(paths)
                            .map(|(id, path)| Project {
                                share_project_skills: false,
                                kept_off_skills: Vec::new(),
                                id: ProjectId(id),
                                path: path.into(),
                                custom_name: None,
                                icon: None,
                                workspaces: Vec::new(),
                                repository: None,
                            })
                            .collect(),
                        ..Default::default()
                    },
                    cx,
                )
            });
            crate::machines::init_for_test(vec![client], cx);
        });
    }

    /// Enter picks the project named as typed: those that only have the letters, which could
    /// be under an earlier machine's heading, show only while no name holds it.
    #[gpui::test]
    fn a_name_that_holds_the_query_leaves_out_loose_matches(cx: &mut TestAppContext) {
        init_projects(&["/work/a-pipeline", "/work/my-api", "/work/api"], cx);
        let (switcher, cx) =
            cx.add_window_view(|window, cx| ProjectSwitcher::new(|_, _, _| {}, window, cx));
        cx.run_until_parked();
        let found = |query: &str, cx: &mut gpui::VisualTestContext| {
            switcher.update(cx, |switcher, cx| {
                let query = query.to_string();
                switcher
                    .search
                    .update(cx, |search, cx| search.set_text(query, cx));
            });
            cx.run_until_parked();
            switcher.read_with(cx, |switcher, cx| {
                let machines = switcher.machines.read(cx);
                switcher
                    .entries
                    .iter()
                    .filter_map(|entry| match entry {
                        Entry::Project(key) => Some(machines.group(key, cx)?.name().to_string()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(found("api", cx), ["api", "my-api"]);
        assert_eq!(found("apln", cx), ["a-pipeline"]);
        // "All projects" isn't one.
        assert_eq!(found("al", cx), ["a-pipeline"]);
    }

    /// While chats are on, Chats comes second, under All projects, and picking it shows only
    /// chats. Off, it's gone, and a picked Chats shows every project.
    #[gpui::test]
    fn chats_come_second_and_show_only_chats(cx: &mut TestAppContext) {
        use gpui::AppContext as _;

        init_projects(&["/work/agentZ"], cx);
        let (switcher, cx) =
            cx.add_window_view(|window, cx| ProjectSwitcher::new(|_, _, _| {}, window, cx));
        cx.run_until_parked();
        switcher.read_with(cx, |switcher, _| {
            assert!(matches!(
                switcher.entries.as_slice(),
                [Entry::AllProjects, Entry::Chats, Entry::Project(_)]
            ))
        });
        // Typing goes back to the first match, whatever was picked before.
        cx.dispatch_action(menu::SelectNext);
        cx.dispatch_action(menu::SelectNext);
        switcher.update(cx, |switcher, cx| {
            switcher
                .search
                .update(cx, |search, cx| search.set_text("t", cx))
        });
        cx.run_until_parked();
        switcher.read_with(cx, |switcher, _| {
            assert_eq!(switcher.entries.len(), 3);
            assert_eq!(switcher.selected_index, 0);
        });
        cx.dispatch_action(menu::SelectNext);
        cx.dispatch_action(menu::Confirm);
        let scope = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| Machines::global(cx).read(cx).scope(cx))
        };
        assert_eq!(scope(cx), Scope::Chats);

        cx.update(|_, cx| {
            crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
                store.update(|settings| settings.chats = false, cx)
            })
        });
        assert_eq!(scope(cx), Scope::All);
        let switcher =
            cx.update(|window, cx| cx.new(|cx| ProjectSwitcher::new(|_, _, _| {}, window, cx)));
        switcher.read_with(cx, |switcher, _| {
            assert!(matches!(
                switcher.entries.as_slice(),
                [Entry::AllProjects, Entry::Project(_)]
            ))
        });
    }

    /// A project on several machines shows each one's icon, named in its tooltip, where it
    /// used to name them all.
    #[gpui::test]
    fn a_project_on_several_machines_shows_their_icons(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            let clients = [
                (MachineId::Local, "This Mac", "/work/agentZ"),
                (MachineId::Remote(1), "Devbox 1", "/root/projects/agentZ"),
                (MachineId::Remote(2), "Devbox 2", "/srv/other"),
            ]
            .map(|(machine, label, path)| {
                let client = ServerClient::new_for_test(machine, label.into(), cx);
                client.update(cx, |client, cx| client.set_online_for_test(cx));
                let repository = (path != "/srv/other").then(|| RepositoryIdentity {
                    canonical_key: "github.com/ahrorbeksoft/agentz".into(),
                    root_path: path.into(),
                    remote_name: "origin".into(),
                    remote_url: "https://github.com/ahrorbeksoft/agentZ.git".into(),
                    display_name: None,
                    name: Some("agentZ".into()),
                });
                let projects = client.read(cx).projects().clone();
                projects.update(cx, |store, cx| {
                    store.set_snapshot(
                        ProjectsSnapshot {
                            projects: vec![Project {
                                share_project_skills: false,
                                kept_off_skills: Vec::new(),
                                id: ProjectId(1),
                                path: path.into(),
                                custom_name: None,
                                icon: None,
                                workspaces: Vec::new(),
                                repository,
                            }],
                            ..Default::default()
                        },
                        cx,
                    )
                });
                client
            });
            crate::machines::init_for_test(clients.to_vec(), cx);
            let machines = Machines::global(cx);
            let group = machines
                .read(cx)
                .project_groups(cx)
                .into_iter()
                .find(|group| group.machines().len() == 2)
                .expect("agentZ on two machines");
            Machines::set_scope(Scope::Group(group.key), cx);
        });
        let (_, cx) =
            cx.add_window_view(|window, cx| ProjectSwitcher::new(|_, _, _| {}, window, cx));
        cx.run_until_parked();

        assert!(cx.debug_bounds("machine-icon-This Mac").is_some());
        assert!(cx.debug_bounds("machine-icon-Devbox 1").is_some());
        // A project on one machine is under its heading, with no icon of its own.
        assert!(cx.debug_bounds("machine-icon-Devbox 2").is_none());
    }
}
