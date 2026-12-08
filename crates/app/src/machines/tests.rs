use std::collections::BTreeMap;
use std::path::PathBuf;

use projects::{Project, ProjectId, RepositoryIdentity};

use super::project_groups::build_project_groups;
use super::{GroupKey, MachineId, ProjectGroupingMode, ProjectKey};

/// A machine that uses shared settings is given Shared's thread titles, cleanup rules,
/// skills and MCP servers once its session arrives. The first machine seen starts Shared,
/// and one saved before Shared whose values differ keeps them as its own.
#[gpui::test]
fn machines_that_use_shared_settings_are_given_them(cx: &mut gpui::TestAppContext) {
    use std::cell::RefCell;
    use std::rc::Rc;

    use agentz_protocol::mcp_servers::{McpServer, McpTransport};
    use agentz_protocol::spaces::SpacesSnapshot;
    use agentz_protocol::storage::{CleanupRules, Storage};
    use agentz_protocol::title_generation::{TitleGeneration, TitleGenerationState};
    use agentz_protocol::{Request, Response};

    use crate::app_settings::AppSettingsStore;
    use crate::server_client::ServerClient;
    use crate::shared_settings::{self, MachineSharing, SharedSection};

    let titles = TitleGeneration {
        enabled: true,
        ..TitleGeneration::default()
    };
    let own_rules = CleanupRules {
        merged: true,
        ..CleanupRules::default()
    };
    let github = McpServer {
        name: "github".into(),
        enabled: true,
        transport: McpTransport::Local {
            command: "npx".into(),
            args: Vec::new(),
            env: Vec::new(),
        },
        kept_off: Vec::new(),
    };
    let requests: Rc<RefCell<Vec<(MachineId, Request)>>> = Rc::default();
    let devbox_2 = MachineId::Remote(2);
    let clients = cx.update(|cx| {
        crate::init_for_test(cx);
        let clients: Vec<_> = [
            (MachineId::Local, "This Mac"),
            (MachineId::Remote(1), "Devbox 1"),
            (devbox_2, "Devbox 2"),
        ]
        .into_iter()
        .map(|(machine, label)| {
            let client =
                ServerClient::new_for_test(machine, label.into(), SpacesSnapshot::default(), cx);
            let requests = requests.clone();
            client.update(cx, |client, _| {
                client.answer_for_test(move |request| {
                    requests.borrow_mut().push((machine, request.clone()));
                    matches!(
                        request,
                        Request::AddSkill(_) | Request::SaveMcpServer { .. }
                    )
                    .then_some(Response::Ok)
                })
            });
            client
        })
        .collect();
        clients[0].update(cx, |client, cx| {
            client.set_title_generation_for_test(
                TitleGenerationState {
                    settings: titles.clone(),
                    providers: Vec::new(),
                },
                cx,
            )
        });
        // Devbox 1 was saved before Shared, with rules of its own.
        clients[1].update(cx, |client, cx| {
            let mut storage = Storage::default();
            storage.cleanup.rules = own_rules.clone();
            client.set_storage_for_test(storage, cx)
        });
        let store = AppSettingsStore::global(cx);
        let folder = store.read(cx).shared_skills_folder().clone();
        let review =
            shared_settings::create_skill(&folder, "review", "Reviews a change.", "Read it.")
                .expect("the shared skill is written");
        store.update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.shared.put_skill(review);
                    settings.shared.mcp_servers.push(github.clone());
                    // Devbox 2 was added since.
                    *settings.shared.sharing_mut(devbox_2) = MachineSharing::following();
                },
                cx,
            )
        });
        super::init_for_test(clients.clone(), cx);
        clients
    });
    let shared = |cx: &mut gpui::TestAppContext| {
        cx.update(|cx| {
            AppSettingsStore::global(cx)
                .read(cx)
                .settings()
                .shared
                .clone()
        })
    };

    // Nothing is decided before a machine's session arrives.
    cx.run_until_parked();
    assert_eq!(shared(cx).title_generation, None);
    assert!(requests.borrow().is_empty());
    for client in &clients {
        client.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        cx.run_until_parked();
    }

    let shared = shared(cx);
    assert_eq!(shared.title_generation, Some(titles.clone()));
    assert_eq!(shared.cleanup_rules, Some(CleanupRules::default()));
    assert!(!shared.sets_own(MachineId::Local, SharedSection::ThreadTitles));
    for section in [SharedSection::ThreadTitles, SharedSection::CleanupRules] {
        assert!(shared.sets_own(MachineId::Remote(1), section));
        assert!(!shared.sets_own(devbox_2, section));
    }
    let sent = |client: &gpui::Entity<ServerClient>, cx: &mut gpui::TestAppContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter(|request| {
                    matches!(
                        request,
                        Request::SetTitleGeneration(_) | Request::SetCleanupRules(_)
                    )
                })
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(sent(&clients[2], cx), [Request::SetTitleGeneration(titles)]);
    assert!(sent(&clients[1], cx).is_empty());
    assert_eq!(
        clients[1].read_with(cx, |client, _| client.storage().cleanup.rules.clone()),
        own_rules
    );

    // Every machine follows Shared's lists unless it says otherwise, so each is given
    // the skill and the server once.
    for client in &clients {
        let machine = client.read_with(cx, |client, _| client.machine());
        let given: Vec<String> = requests
            .borrow()
            .iter()
            .filter(|(to, _)| *to == machine)
            .filter_map(|(_, request)| match request {
                Request::AddSkill(files) => Some(format!("skill {}", files.len())),
                Request::SaveMcpServer { replacing, server } => {
                    Some(format!("server {} {replacing:?}", server.name))
                }
                _ => None,
            })
            .collect();
        assert_eq!(given, ["skill 1", "server github None"], "{machine:?}");
        let sharing = shared.sharing(machine).cloned().unwrap_or_default();
        assert!(sharing.skills_given.contains_key("review"));
        assert!(sharing.mcp_servers_given.contains("github"));
    }
    let folder = cx.update(|cx| {
        AppSettingsStore::global(cx)
            .read(cx)
            .shared_skills_folder()
            .clone()
    });
    std::fs::remove_dir_all(folder).ok();
}
/// This Mac's server hears what's working on each provider machine and whether anything of
/// it is open, each time that changes. Each of its cloud notices is shown once and then
/// dismissed, and a notification's Add Credit opens the provider's billing page.
#[gpui::test]
fn tells_this_macs_server_of_cloud_machines_and_shows_its_notices(cx: &mut gpui::TestAppContext) {
    use agentz_protocol::Request;
    use agentz_protocol::cloud::{
        CloudActivity, CloudNotice, CloudSnapshot, CloudState, NoticeKind, Provider,
    };
    use agentz_protocol::layout::{Node, PaneId};
    use agentz_protocol::spaces::{
        Pane, PaneAgent, PaneAgentState, PaneContent, PaneTerminal, Space, SpaceId, SpacesSnapshot,
        Tab, TabId,
    };
    use collections::HashSet;

    use crate::app_settings::CloudLink;
    use crate::cloud_machines::{NoticeAction, act_on_notification};
    use crate::server_client::{ServerClient, Transport};

    let spaces = |state: PaneAgentState| {
        let mut pane = Pane::new(
            PaneId(1),
            PaneContent::Terminal(PaneTerminal {
                folder: "/root".into(),
                command: None,
            }),
        );
        pane.agent = Some(PaneAgent {
            name: "Claude Code".into(),
            state,
            registry_agent: None,
        });
        SpacesSnapshot {
            spaces: vec![Space {
                id: SpaceId(1),
                name: None,
                folder: "/root".into(),
                project_id: None,
                tabs: vec![Tab {
                    id: TabId(1),
                    name: None,
                    root: Node::Pane(PaneId(1)),
                    panes: vec![pane],
                }],
                git: None,
                current: None,
            }],
        }
    };
    let (mac, devbox) = cx.update(|cx| {
        crate::init_for_test(cx);
        cx.set_app_identity("dev.agentz.test", "agentZ");
        let mac = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        mac.update(cx, |mac, cx| mac.set_online_for_test(cx));
        let devbox = ServerClient::new_for_test(
            MachineId::Remote(1),
            "devbox5".into(),
            spaces(PaneAgentState::Working),
            cx,
        );
        devbox.update(cx, |devbox, _| {
            devbox.set_transport_for_test(Transport::Cloud {
                link: CloudLink {
                    provider: Provider::Proton,
                    machine: "c-1".into(),
                },
                target: None,
            })
        });
        super::init_for_test(vec![mac.clone(), devbox.clone()], cx);
        (mac, devbox)
    });
    let sent = |cx: &mut gpui::TestAppContext| mac.read_with(cx, |mac, _| mac.sent_for_test());
    let reports = |cx: &mut gpui::TestAppContext| {
        sent(cx)
            .into_iter()
            .filter_map(|request| match request {
                Request::ReportCloudActivity(activity) => Some(activity),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let activity = |working: &[&str], open: bool| {
        vec![CloudActivity {
            provider: Provider::Proton,
            machine: "c-1".into(),
            working: working.iter().map(|name| name.to_string()).collect(),
            open,
        }]
    };
    assert_eq!(reports(cx), [activity(&["Claude Code"], false)]);

    let open = |cx: &mut gpui::TestAppContext| {
        cx.update(|cx| {
            super::Machines::global(cx).update(cx, |machines, cx| {
                machines.set_open_machines(HashSet::from_iter([MachineId::Remote(1)]), cx)
            })
        })
    };
    open(cx);
    open(cx);
    devbox.update(cx, |devbox, cx| {
        devbox.set_spaces_for_test(spaces(PaneAgentState::Idle), cx)
    });
    cx.run_until_parked();
    assert_eq!(
        reports(cx),
        [
            activity(&["Claude Code"], false),
            activity(&["Claude Code"], true),
            activity(&[], true),
        ]
    );

    let notice = |id: u64| CloudNotice {
        id,
        provider: Provider::Proton,
        kind: NoticeKind::Stopped {
            machine: "c-1".into(),
            name: "devbox5".into(),
            state: CloudState::Stopped,
            working: vec![format!("Thread {id}")],
        },
        at: std::time::SystemTime::UNIX_EPOCH,
    };
    let notices = |ids: &[u64], cx: &mut gpui::TestAppContext| {
        let cloud = CloudSnapshot {
            notices: ids.iter().map(|id| notice(*id)).collect(),
            last_notice: ids.last().copied().unwrap_or_default(),
            ..Default::default()
        };
        mac.update(cx, |mac, cx| mac.set_cloud_for_test(cloud, cx));
        cx.run_until_parked();
    };
    let shown = |cx: &mut gpui::TestAppContext| {
        cx.shown_system_notifications()
            .into_iter()
            .map(|shown| shown.body.to_string())
            .collect::<Vec<_>>()
    };
    let dismissed = |cx: &mut gpui::TestAppContext| {
        sent(cx)
            .into_iter()
            .filter_map(|request| match request {
                Request::DismissCloudNotices(up_to) => Some(up_to),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    notices(&[1], cx);
    assert_eq!(shown(cx), ["Working on it: Thread 1"]);
    assert_eq!(dismissed(cx), [1]);
    // Sent again before the server drops it, it isn't shown twice.
    notices(&[1, 2], cx);
    assert_eq!(
        shown(cx),
        ["Working on it: Thread 1", "Working on it: Thread 2"]
    );
    assert_eq!(dismissed(cx), [1, 2]);

    cx.update(|cx| act_on_notification(Provider::Proton, NoticeAction::AddCredit, cx));
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://app.cube.computer/billing")
    );
}

fn identity() -> RepositoryIdentity {
    RepositoryIdentity {
        canonical_key: "github.com/t3tools/t3code".into(),
        root_path: PathBuf::from("/work/t3code"),
        remote_name: "upstream".into(),
        remote_url: "https://github.com/t3tools/t3code.git".into(),
        display_name: Some("T3 Code".into()),
        owner: Some("t3tools".into()),
        name: Some("t3code".into()),
    }
}

fn project(id: u64, path: &str, custom_name: Option<&str>) -> Project {
    let mut repository = identity();
    repository.root_path = PathBuf::from(path);
    Project {
        id: ProjectId(id),
        path: PathBuf::from(path),
        custom_name: custom_name.map(str::to_string),
        icon: None,
        workspaces: Vec::new(),
        repository: Some(repository),
    }
}

fn clones() -> Vec<(MachineId, Project)> {
    vec![
        (MachineId::Local, project(1, "/work/t3code", None)),
        (MachineId::Local, project(2, "/work/t3code-2", None)),
        (MachineId::Remote(1), project(1, "/home/me/t3code-3", None)),
    ]
}

fn member_ids(groups: &[super::ProjectGroup]) -> Vec<Vec<(MachineId, u64)>> {
    groups
        .iter()
        .map(|group| {
            group
                .members
                .iter()
                .map(|(machine, project)| (*machine, project.id.0))
                .collect()
        })
        .collect()
}

#[test]
fn combines_every_clone_in_repository_modes() {
    for mode in [
        ProjectGroupingMode::Repository,
        ProjectGroupingMode::RepositoryPath,
    ] {
        let groups = build_project_groups(clones(), mode, &BTreeMap::new(), true);
        assert_eq!(
            member_ids(&groups),
            [vec![
                (MachineId::Local, 1),
                (MachineId::Local, 2),
                (MachineId::Remote(1), 1)
            ]]
        );
        assert_eq!(groups[0].label.as_ref(), "T3 Code");
    }
}

#[test]
fn labels_like_t3code() {
    let named = vec![
        (
            MachineId::Local,
            project(1, "/work/a", Some("Custom project")),
        ),
        (
            MachineId::Local,
            project(2, "/work/b", Some("Custom project")),
        ),
    ];
    let groups = build_project_groups(
        named,
        ProjectGroupingMode::Repository,
        &BTreeMap::new(),
        true,
    );
    assert_eq!(groups[0].label.as_ref(), "Custom project");

    let repository_named = vec![
        (MachineId::Local, project(1, "/work/a/t3code", None)),
        (MachineId::Remote(1), project(1, "/srv/t3code", None)),
    ];
    let groups = build_project_groups(
        repository_named,
        ProjectGroupingMode::Repository,
        &BTreeMap::new(),
        true,
    );
    assert_eq!(groups[0].label.as_ref(), "T3 Code");

    let alone = build_project_groups(
        vec![(MachineId::Local, project(1, "/work/t3code", None))],
        ProjectGroupingMode::Repository,
        &BTreeMap::new(),
        true,
    );
    assert_eq!(alone[0].label.as_ref(), "t3code");
}

#[test]
fn labels_ignore_case_and_can_hide_the_owner() {
    // Folders named `agentZ` and `AGENTZ`, of a remote written `Owner/agentz`.
    let checkouts = || {
        [
            (MachineId::Local, "/work/agentZ"),
            (MachineId::Remote(1), "/srv/AGENTZ"),
        ]
        .into_iter()
        .map(|(machine, path)| {
            let mut project = project(1, path, None);
            if let Some(repository) = &mut project.repository {
                repository.display_name = Some("Owner/agentz".into());
                repository.name = Some("agentz".into());
            }
            (machine, project)
        })
        .collect::<Vec<_>>()
    };
    let groups = build_project_groups(
        checkouts(),
        ProjectGroupingMode::Repository,
        &BTreeMap::new(),
        true,
    );
    assert_eq!(groups[0].label.as_ref(), "Owner/agentz");

    let groups = build_project_groups(
        checkouts(),
        ProjectGroupingMode::Repository,
        &BTreeMap::new(),
        false,
    );
    assert_eq!(groups[0].label.as_ref(), "agentz");
}

#[test]
fn keeps_clones_apart_when_asked() {
    let groups = build_project_groups(
        clones(),
        ProjectGroupingMode::Separate,
        &BTreeMap::new(),
        true,
    );
    assert_eq!(groups.len(), 3);
    assert_eq!(
        groups
            .iter()
            .map(|group| group.label.to_string())
            .collect::<Vec<_>>(),
        ["t3code", "t3code-2", "t3code-3"]
    );

    let overrides = BTreeMap::from([(
        GroupKey::of_project(ProjectKey {
            machine: MachineId::Local,
            project: ProjectId(2),
        }),
        ProjectGroupingMode::Separate,
    )]);
    let groups = build_project_groups(clones(), ProjectGroupingMode::Repository, &overrides, true);
    assert_eq!(
        member_ids(&groups),
        [
            vec![(MachineId::Local, 1), (MachineId::Remote(1), 1)],
            vec![(MachineId::Local, 2)]
        ]
    );
}

#[test]
fn repository_path_mode_keeps_monorepo_folders_apart() {
    let mut app = project(1, "/work/mono/apps/web", None);
    let mut server = project(2, "/work/mono/apps/server", None);
    let mut remote_app = project(1, "/srv/mono/apps/web", None);
    for (project, root) in [
        (&mut app, "/work/mono"),
        (&mut server, "/work/mono"),
        (&mut remote_app, "/srv/mono"),
    ] {
        if let Some(repository) = &mut project.repository {
            repository.root_path = PathBuf::from(root);
        }
    }
    let projects = vec![
        (MachineId::Local, app),
        (MachineId::Local, server),
        (MachineId::Remote(1), remote_app),
    ];
    let by_path = build_project_groups(
        projects.clone(),
        ProjectGroupingMode::RepositoryPath,
        &BTreeMap::new(),
        true,
    );
    assert_eq!(
        member_ids(&by_path),
        [
            vec![(MachineId::Local, 1), (MachineId::Remote(1), 1)],
            vec![(MachineId::Local, 2)]
        ]
    );
    let by_repository = build_project_groups(
        projects,
        ProjectGroupingMode::Repository,
        &BTreeMap::new(),
        true,
    );
    assert_eq!(by_repository.len(), 1);
}

#[test]
fn a_project_is_found_from_its_own_key() {
    let key = ProjectKey {
        machine: MachineId::Remote(7),
        project: ProjectId(3),
    };
    assert_eq!(GroupKey::of_project(key).project(), Some(key));
    assert_eq!(GroupKey("repository:github.com/a/b".into()).project(), None);
}

#[test]
fn folders_without_a_remote_stand_alone() {
    let mut first = project(1, "/work/a", None);
    let mut second = project(2, "/work/b", None);
    first.repository = None;
    second.repository = None;
    let groups = build_project_groups(
        vec![(MachineId::Local, first), (MachineId::Local, second)],
        ProjectGroupingMode::Repository,
        &BTreeMap::new(),
        true,
    );
    assert_eq!(groups.len(), 2);
}
