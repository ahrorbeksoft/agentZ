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
            let client = ServerClient::new_for_test(machine, label.into(), cx);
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

/// A shared skill that came with the account has no files on this device, or the ones it had
/// before another device replaced it. A machine that was given it hands its own over; with none
/// that can, a machine keeps the earlier one it has.
#[gpui::test]
fn a_shared_skill_from_the_account_is_taken_from_a_machine_that_has_it(
    cx: &mut gpui::TestAppContext,
) {
    use agentz_protocol::skills::{Skill, SkillFile};
    use agentz_protocol::{Request, Response};

    use crate::app_settings::AppSettingsStore;
    use crate::server_client::{MachineStatus, ServerClient};
    use crate::shared_settings::{MachineSharing, SharedSkill, create_skill};

    /// When the other device replaced it, in milliseconds since the epoch.
    const REPLACED: u64 = 1_000_000_000;

    let (has_it, needs_it) = (MachineId::Local, MachineId::Remote(1));
    let files = vec![SkillFile {
        path: "SKILL.md".into(),
        data: "LS0tCm5hbWU6IHJldmlldwpkZXNjcmlwdGlvbjogUmV2aWV3cyBhIGNoYW5nZS4KLS0tClJlYWQgaXQu"
            .into(),
        executable: false,
    }];
    let clients = cx.update(|cx| {
        crate::init_for_test(cx);
        let clients: Vec<_> = [has_it, needs_it]
            .into_iter()
            .map(|machine| {
                let client = ServerClient::new_for_test(machine, machine.slug().into(), cx);
                client.update(cx, |client, cx| {
                    let files = files.clone();
                    client.answer_for_test(move |request| match request {
                        Request::ReadSkill(_) => Some(Response::SkillFiles(files.clone())),
                        Request::AddSkill(_) | Request::DeleteSkill(_) => Some(Response::Ok),
                        _ => None,
                    });
                    client.set_skills_for_test(
                        vec![Skill {
                            name: "review".into(),
                            description: String::new(),
                            path: "/skills/review/SKILL.md".into(),
                            skipped: Vec::new(),
                            kept_off: Vec::new(),
                            source: None,
                            update: None,
                        }],
                        cx,
                    );
                    client.set_session_loaded_for_test(cx);
                });
                client
            })
            .collect();
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.shared.put_skill(SharedSkill {
                        name: "review".into(),
                        description: String::new(),
                        revision: REPLACED,
                    });
                    for (machine, given) in [(has_it, REPLACED), (needs_it, 1)] {
                        *settings.shared.sharing_mut(machine) = MachineSharing {
                            skills_given: BTreeMap::from([("review".into(), given)]),
                            ..MachineSharing::following()
                        };
                    }
                },
                cx,
            )
        });
        clients[0].update(cx, |client, cx| {
            client.set_status_for_test(MachineStatus::Connecting, cx)
        });
        super::init_for_test(clients.clone(), cx);
        clients
    });
    let folder = cx.update(|cx| {
        AppSettingsStore::global(cx)
            .read(cx)
            .shared_skills_folder()
            .clone()
    });
    create_skill(&folder, "review", "Before.", "What it was.").expect("its earlier files");
    std::fs::File::options()
        .write(true)
        .open(folder.join("review/SKILL.md"))
        .and_then(|file| file.set_modified(std::time::UNIX_EPOCH))
        .expect("written long ago");
    let sent = |cx: &mut gpui::TestAppContext| -> Vec<Request> {
        clients[1].read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter(|request| matches!(request, Request::AddSkill(_) | Request::DeleteSkill(_)))
                .collect()
        })
    };
    clients[1].update(cx, |client, cx| client.set_session_loaded_for_test(cx));
    cx.run_until_parked();
    assert_eq!(sent(cx), [], "nothing can give it yet");

    clients[0].update(cx, |client, cx| client.set_online_for_test(cx));
    cx.run_until_parked();
    assert_eq!(
        sent(cx),
        [
            Request::DeleteSkill("review".into()),
            Request::AddSkill(files)
        ]
    );
    // Kept here too, for the next machine.
    let kept = std::fs::read_to_string(folder.join("review/SKILL.md")).expect("its files");
    assert!(kept.contains("Reviews a change."), "{kept}");
    std::fs::remove_dir_all(folder).ok();
}

fn identity() -> RepositoryIdentity {
    RepositoryIdentity {
        canonical_key: "github.com/t3tools/t3code".into(),
        root_path: PathBuf::from("/work/t3code"),
        remote_name: "upstream".into(),
        remote_url: "https://github.com/t3tools/t3code.git".into(),
        display_name: Some("T3 Code".into()),
        name: Some("t3code".into()),
    }
}

fn project(id: u64, path: &str, custom_name: Option<&str>) -> Project {
    let mut repository = identity();
    repository.root_path = PathBuf::from(path);
    Project {
        share_project_skills: false,
        kept_off_skills: Vec::new(),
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

    use crate::server_client::ServerClient;

    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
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

/// A fresh client (such as a newly opened browser running the web app with default AppSettings)
/// must not overwrite a connected server's agent-behavior settings by sending `Set*` requests
/// on connect.
#[gpui::test]
fn a_fresh_client_sends_no_agent_behavior_set_requests_on_connect(cx: &mut gpui::TestAppContext) {
    use agentz_protocol::Request;

    use crate::server_client::ServerClient;

    let (local, remote) = cx.update(|cx| {
        crate::init_for_test(cx);
        let local = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let remote = ServerClient::new_for_test(MachineId::Remote(1), "Devbox 1".into(), cx);
        local.update(cx, |client, cx| {
            client.set_prompt_suggestions_for_test(true, cx);
            client.set_online_for_test(cx);
        });
        remote.update(cx, |client, cx| {
            client.set_prompt_suggestions_for_test(false, cx);
            client.set_online_for_test(cx);
        });
        super::init_for_test(vec![local.clone(), remote.clone()], cx);
        (local, remote)
    });
    cx.run_until_parked();
    // Session snapshots arrive on both machines; Shared seeds from the first and keeps the
    // second's different value as its own without pushing any Set* requests.
    cx.update(|cx| {
        local.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        remote.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
    });
    cx.run_until_parked();

    for client in [&local, &remote] {
        let overwrites: Vec<Request> = client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter(|request| {
                    matches!(
                        request,
                        Request::SetModelPreferences(_)
                            | Request::SetAcpV2(_)
                            | Request::SetPromptSuggestions(_)
                            | Request::SetContinueAfterRestarts(_)
                            | Request::SetApproveInBypass(_)
                            | Request::SetNativeSubagents(_)
                            | Request::SetSubthreadLimit(_)
                            | Request::SetAutoArchive(_)
                            | Request::SetDesignDefaults(_)
                    )
                })
                .collect()
        });
        assert!(
            overwrites.is_empty(),
            "a fresh client pushed default settings to the server on connect: {overwrites:?}"
        );
    }
}

/// An agent's command on another machine is stopped there when the agent's own machine drops
/// off, as nobody is left to say its call is gone.
#[gpui::test]
fn a_dropped_machines_commands_elsewhere_are_stopped(cx: &mut gpui::TestAppContext) {
    use agentz_protocol::{
        CAPABILITY_RELAY, PeerMachine, Peers, RELAYED_COMMAND, RelayToolCall, Request,
    };

    use crate::server_client::{MachineStatus, ServerClient, ServerClientEvent};

    let (source, target) = cx.update(|cx| {
        crate::init_for_test(cx);
        let source = ServerClient::new_for_test(MachineId::Remote(1), "devbox".into(), cx);
        let target = ServerClient::new_for_test(MachineId::Remote(2), "builder".into(), cx);
        for client in [&source, &target] {
            client.update(cx, |client, cx| {
                client.hold_unanswered_for_test();
                client.set_online_for_test(cx);
            });
        }
        super::init_for_test(vec![source.clone(), target.clone()], cx);
        (source, target)
    });
    cx.run_until_parked();
    source.update(cx, |client, cx| {
        client.add_capability_for_test(CAPABILITY_RELAY);
        client.set_peers(
            Peers {
                this_machine: "devbox".into(),
                is_remote: true,
                machines: vec![PeerMachine {
                    name: "builder".into(),
                    id: None,
                    host: None,
                    online: true,
                }],
                checkouts: Vec::new(),
            },
            cx,
        );
        cx.emit(ServerClientEvent::RelayToolCall(RelayToolCall {
            relay_id: 1,
            machine: "builder".into(),
            path: None,
            from_chat: false,
            name: "agentz_command_run".into(),
            arguments: serde_json::json!({"command": "make", RELAYED_COMMAND: "key-1"}),
        }));
    });
    cx.run_until_parked();
    let stopped = |cx: &mut gpui::TestAppContext| {
        target.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter(|request| {
                    matches!(request, Request::StopRelayedCommand { command } if command == "key-1")
                })
                .count()
        })
    };
    // Other news of the machine leaves the command running.
    source.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(stopped(cx), 0);
    assert!(target.read_with(cx, |client, _| {
        client
            .sent_for_test()
            .iter()
            .any(|request| matches!(request, Request::CallTool { .. }))
    }));

    source.update(cx, |client, cx| {
        client.set_status_for_test(MachineStatus::Connecting, cx)
    });
    cx.run_until_parked();
    assert_eq!(stopped(cx), 1);
}
