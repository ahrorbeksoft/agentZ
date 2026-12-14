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
        sign_in: None,
        missing_environment: Vec::new(),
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

/// The server writes the pages' theme to disk, so a machine is given it once, and again only
/// when it changes: not for every change of the machines' threads and projects.
#[gpui::test]
fn the_page_theme_is_sent_once_until_it_changes(cx: &mut gpui::TestAppContext) {
    use agentz_protocol::Request;
    use agentz_protocol::artifacts::PageTheme;
    use agentz_protocol::spaces::SpacesSnapshot;

    use crate::server_client::ServerClient;

    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        super::init_for_test(vec![client.clone()], cx);
        client
    });
    let sent = |cx: &mut gpui::TestAppContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter(|request| matches!(request, Request::SetPageTheme(_)))
                .count()
        })
    };
    let dark = PageTheme {
        dark: true,
        ..PageTheme::default()
    };
    cx.update(|cx| {
        super::Machines::global(cx)
            .update(cx, |machines, cx| machines.set_page_theme(dark.clone(), cx))
    });
    assert_eq!(sent(cx), 1);

    // A minute of a busy machine: its projects and threads change many times a second.
    for _ in 0..600 {
        client.update(cx, |client, cx| {
            client.projects().update(cx, |_, cx| cx.notify());
            cx.notify();
        });
        cx.run_until_parked();
    }
    assert_eq!(sent(cx), 1);

    cx.update(|cx| {
        super::Machines::global(cx).update(cx, |machines, cx| {
            machines.set_page_theme(PageTheme::default(), cx)
        })
    });
    assert_eq!(sent(cx), 2);
}

/// MCP sign-in sync's push (design/mcp-auth topic 10): a server signed in on one connected
/// machine is exported and stored on another that has the same server unsigned; a copy is
/// pushed again only when its revision moves or it asks for renewal; when the connected owner
/// no longer has the grant the target is told it stopped; and a target the owner still lists
/// whose sign-in is now its own is removed from the owner.
#[gpui::test]
fn mcp_sync_pushes_copies_and_cleans_up(cx: &mut gpui::TestAppContext) {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::SystemTime;

    use agentz_protocol::mcp_servers::{McpServer, McpTransport};
    use agentz_protocol::mcp_sign_in::{McpSignInState, McpSignInStatus};
    use agentz_protocol::mcp_sync::{McpCopy, McpSyncRequest};
    use agentz_protocol::spaces::SpacesSnapshot;
    use agentz_protocol::{Request, Response};

    use crate::server_client::ServerClient;

    let url = "https://linear.example/mcp";
    let server = |sign_in| McpServer {
        name: "linear".into(),
        enabled: true,
        transport: McpTransport::Remote {
            url: url.into(),
            headers: Vec::new(),
            oauth: None,
        },
        kept_off: Vec::new(),
        sign_in,
        missing_environment: Vec::new(),
    };
    let signed_in = |at: SystemTime, via_id: Option<String>, used_by_ids: Vec<String>| {
        Some(McpSignInStatus {
            signed_in_at: Some(at),
            via: via_id.as_ref().map(|_| "This Mac".to_string()),
            via_id,
            used_by_ids,
            ..McpSignInStatus::new(McpSignInState::SignedIn)
        })
    };
    let t0 = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000);
    let requests: Rc<RefCell<Vec<(MachineId, Request)>>> = Rc::default();
    let clients = cx.update(|cx| {
        crate::init_for_test(cx);
        let requests2 = requests.clone();
        let clients: Vec<_> = [
            (MachineId::Local, "This Mac", "mac"),
            (MachineId::Remote(1), "Devbox 1", "box"),
        ]
        .into_iter()
        .map(|(machine, label, id)| {
            let client =
                ServerClient::new_for_test(machine, label.into(), SpacesSnapshot::default(), cx);
            let requests = requests2.clone();
            client.update(cx, |client, _| {
                client.set_machine_id(Some(id.into()));
                client.answer_for_test(move |request| {
                    requests.borrow_mut().push((machine, request.clone()));
                    match request {
                        Request::McpSync(McpSyncRequest::Export {
                            server,
                            url,
                            target_id,
                            ..
                        }) => Some(Response::McpCopy(Box::new(McpCopy {
                            server: server.clone(),
                            url: url.clone(),
                            machine_id: id.into(),
                            machine_name: label.into(),
                            target_id: target_id.clone(),
                            signed_in_at: t0,
                            renewed_at: None,
                            expires_at: None,
                            scopes: Vec::new(),
                            issuer: "https://issuer.example".into(),
                            registration: "dcr".into(),
                            access_token: "tok".into(),
                            pull: None,
                        }))),
                        Request::McpSync(_) => Some(Response::Ok),
                        _ => None,
                    }
                })
            });
            client
        })
        .collect();
        clients[0].update(cx, |client, cx| {
            client.set_mcp_servers_for_test(vec![server(signed_in(t0, None, Vec::new()))], cx);
            client.set_session_loaded_for_test(cx);
        });
        clients[1].update(cx, |client, cx| {
            client.set_mcp_servers_for_test(
                vec![server(Some(McpSignInStatus::new(
                    McpSignInState::NeedsSignIn,
                )))],
                cx,
            );
            client.set_session_loaded_for_test(cx);
        });
        super::init_for_test(clients.clone(), cx);
        clients
    });
    cx.run_until_parked();

    // The MCP sync requests a machine got — other sync traffic to it doesn't count.
    let sent = |machine: MachineId| -> Vec<Request> {
        requests
            .borrow()
            .iter()
            .filter(|(m, request)| *m == machine && matches!(request, Request::McpSync(_)))
            .map(|(_, request)| request.clone())
            .collect()
    };
    let exports = sent(MachineId::Local)
        .into_iter()
        .filter(|request| matches!(request, Request::McpSync(McpSyncRequest::Export { .. })))
        .count();
    assert_eq!(exports, 1, "the owner's server was asked for a copy once");
    let stores = sent(MachineId::Remote(1))
        .into_iter()
        .filter(|request| matches!(request, Request::McpSync(McpSyncRequest::Store(_))))
        .count();
    assert_eq!(stores, 1, "the target stored the copy");

    // Nothing new while the target still asks and the revision stands — the push
    // doesn't loop on every update.
    cx.update(|cx| {
        super::Machines::global(cx).update(cx, |machines, cx| machines.sync_servers(cx))
    });
    cx.run_until_parked();
    assert_eq!(sent(MachineId::Local).len(), 1, "no re-export");
    assert_eq!(sent(MachineId::Remote(1)).len(), 1, "no re-store");

    // The owner loses the grant: the copy the target holds is told it stopped.
    clients[0].update(cx, |client, cx| {
        client.set_mcp_servers_for_test(
            vec![server(Some(McpSignInStatus::new(
                McpSignInState::NeedsSignIn,
            )))],
            cx,
        )
    });
    clients[1].update(cx, |client, cx| {
        client.set_mcp_servers_for_test(
            vec![server(signed_in(t0, Some("mac".into()), Vec::new()))],
            cx,
        )
    });
    cx.update(|cx| {
        super::Machines::global(cx).update(cx, |machines, cx| machines.sync_servers(cx))
    });
    cx.run_until_parked();
    let stops = sent(MachineId::Remote(1))
        .into_iter()
        .filter(|request| {
            matches!(
                request,
                Request::McpSync(McpSyncRequest::SourceStopped { machine_id, .. })
                    if machine_id == "mac"
            )
        })
        .count();
    assert_eq!(stops, 1, "the target was told its copy stopped");

    // The owner still lists the target while the target's sign-in is now its own:
    // the owner is told to drop the target's pull credential — never to store over it.
    clients[0].update(cx, |client, cx| {
        client.set_mcp_servers_for_test(vec![server(signed_in(t0, None, vec!["box".into()]))], cx)
    });
    clients[1].update(cx, |client, cx| {
        client.set_mcp_servers_for_test(vec![server(signed_in(t0, None, Vec::new()))], cx)
    });
    cx.update(|cx| {
        super::Machines::global(cx).update(cx, |machines, cx| machines.sync_servers(cx))
    });
    cx.run_until_parked();
    let removals = sent(MachineId::Local)
        .into_iter()
        .filter(|request| {
            matches!(
                request,
                Request::McpSync(McpSyncRequest::RemoveTarget { target_id, .. })
                    if target_id == "box"
            )
        })
        .count();
    assert_eq!(removals, 1, "the owner was told to drop the target");
    let stores = sent(MachineId::Remote(1))
        .into_iter()
        .filter(|request| matches!(request, Request::McpSync(McpSyncRequest::Store(_))))
        .count();
    assert_eq!(stores, 1, "a local sign-in is never overwritten by a copy");

    // The race the cleanup had: the owner's `used_by` names the target the moment
    // the Export minted its pull token — while the target's `Store` hasn't landed
    // and its row still reads NeedsSignIn. That's not the copy being gone: nothing
    // may be revoked for it.
    requests.borrow_mut().clear();
    clients[0].update(cx, |client, cx| {
        client.set_mcp_servers_for_test(vec![server(signed_in(t0, None, vec!["box".into()]))], cx)
    });
    clients[1].update(cx, |client, cx| {
        client.set_mcp_servers_for_test(
            vec![server(Some(McpSignInStatus::new(
                McpSignInState::NeedsSignIn,
            )))],
            cx,
        )
    });
    cx.update(|cx| {
        super::Machines::global(cx).update(cx, |machines, cx| machines.sync_servers(cx))
    });
    cx.run_until_parked();
    let removals = sent(MachineId::Local)
        .into_iter()
        .filter(|request| {
            matches!(
                request,
                Request::McpSync(McpSyncRequest::RemoveTarget { .. })
            )
        })
        .count();
    assert_eq!(
        removals, 0,
        "an intermediate target state never revokes the pull token a push just minted"
    );

    // An expired copy still names its owner: a fresher grant there is pushed to it
    // the same as a live copy's renewal.
    requests.borrow_mut().clear();
    let t1 = t0 + std::time::Duration::from_secs(60);
    clients[0].update(cx, |client, cx| {
        client.set_mcp_servers_for_test(vec![server(signed_in(t1, None, vec!["box".into()]))], cx)
    });
    clients[1].update(cx, |client, cx| {
        client.set_mcp_servers_for_test(
            vec![server(Some(McpSignInStatus {
                signed_in_at: Some(t0),
                via: Some("This Mac".into()),
                via_id: Some("mac".into()),
                ..McpSignInStatus::new(McpSignInState::Expired)
            }))],
            cx,
        )
    });
    cx.update(|cx| {
        super::Machines::global(cx).update(cx, |machines, cx| machines.sync_servers(cx))
    });
    cx.run_until_parked();
    let exports = sent(MachineId::Local)
        .into_iter()
        .filter(|request| matches!(request, Request::McpSync(McpSyncRequest::Export { .. })))
        .count();
    assert_eq!(exports, 1, "the expired copy got its replacement pushed");
    let stores = sent(MachineId::Remote(1))
        .into_iter()
        .filter(|request| matches!(request, Request::McpSync(McpSyncRequest::Store(_))))
        .count();
    assert_eq!(stores, 1, "the replacement landed on the expired copy");
}
