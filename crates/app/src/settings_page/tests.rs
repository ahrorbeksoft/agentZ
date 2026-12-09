//! The settings page's tests, a module per page, and the fixtures they and the sections'
//! own tests share.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::accounts::{
    Account, AccountChange, AccountChoices, AccountId, AccountStatus, AccountSupport,
    AgentAccounts, AtLimit, DuplicateLogin, ExtraUsage, LimitPool, LimitResets, LimitWindow,
    SettingsSource, SharedAccountSection, SharedAccountSettings, StatusRead,
};
use agentz_protocol::agents::{
    AgentCommand, AgentListing, AgentSession, AgentSessions, AgentSettings, InstallState,
    RegistryAgentMetadata, RegistrySnapshot,
};
use agentz_protocol::artifacts::{DesignDefaults, DesignSizes, VariantsAs};
use agentz_protocol::cloud::{
    Change, CloudMachine, CloudSnapshot, CloudState, CloudUsage, Lifecycle, MachineChange,
    MachineSize, Provider, ProviderState, ProviderStatus,
};
use agentz_protocol::models::ModelPreferences;
use agentz_protocol::spaces::SpacesSnapshot;
use agentz_protocol::thread::{ConnectionStatus, ThreadState, ThreadView};
use agentz_protocol::title_generation::{TitleGeneration, TitleProvider};
use agentz_protocol::{AgentSettingsChange, ConnectionId, Request, Response};
use gpui::{DismissEvent, TestAppContext};
use projects::{ImportedSession, Project, ProjectIcon, ProjectId, ProjectsSnapshot};

use super::account_entries::login_method_subject;
use super::agent_panel::{AccountState, SessionList};
use super::project_page::{copy_label, kept_copies};
use super::usage::UsageTable;
use super::*;
use crate::app_settings::{AutoArchive, CloudLink, PlaySound};
use crate::server_client::ServerClient;
use crate::sound::{self, Sound};

mod account_settings;
mod accounts;
mod agents;
mod general;
mod machines;
mod project_page;
mod server_update;
mod usage;

pub(super) fn listing(id: &str, name: &str, install_state: InstallState) -> AgentListing {
    AgentListing {
        metadata: RegistryAgentMetadata {
            id: AgentId::new(id.to_string()),
            name: name.to_string().into(),
            description: format!("{name}, for tests").into(),
            version: "2.0.0".into(),
            repository: None,
            website: None,
            license_url: None,
            icon: None,
        },
        supports_current_platform: true,
        install_state,
        custom_command: None,
        accounts: None,
    }
}

fn agent_page_id(page: &Entity<SettingsPage>, cx: &mut gpui::VisualTestContext) -> Option<String> {
    page.read_with(cx, |page, _| {
        page.agent_panel().map(|panel| panel.agent_id.0.to_string())
    })
}

/// The settings page under a modal layer like the shell's, which shows its account dialog.
struct DialogHost {
    page: Entity<SettingsPage>,
    dialog: Option<(Entity<AccountDialog>, Subscription)>,
    _subscription: Subscription,
}

impl DialogHost {
    fn new(cx: &mut Context<Self>) -> Self {
        let page = cx.new(SettingsPage::new);
        let subscription = cx.subscribe(&page, |this, _, event: &SettingsPageEvent, cx| {
            if let SettingsPageEvent::OpenDialog(dialog) = event {
                let dismissed = cx.subscribe(dialog, |this, _, _: &DismissEvent, cx| {
                    this.dialog = None;
                    cx.notify();
                });
                this.dialog = Some((dialog.clone(), dismissed));
                cx.notify();
            }
        });
        Self {
            page,
            dialog: None,
            _subscription: subscription,
        }
    }
}

impl Render for DialogHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .child(self.page.clone())
            .children(self.dialog.as_ref().map(|(dialog, _)| {
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .occlude()
                    .child(dialog.clone())
            }))
    }
}

fn open_page_with_dialogs(
    cx: &mut TestAppContext,
) -> (Entity<SettingsPage>, &mut gpui::VisualTestContext) {
    let (host, cx) = cx.add_window_view(|_, cx| DialogHost::new(cx));
    let page = host.read_with(cx, |host, _| host.page.clone());
    (page, cx)
}

fn limit(label: &str, used_percent: f64, resets_in: Duration, length: Duration) -> LimitWindow {
    LimitWindow {
        label: label.into(),
        used_percent,
        resets_at: Some(SystemTime::now() + resets_in),
        length: Some(length),
    }
}

pub(super) fn account(id: u64, label: Option<&str>, status: Option<AccountStatus>) -> Account {
    Account {
        id: AccountId(id),
        choices: AccountChoices {
            label: label.map(str::to_string),
            ..AccountChoices::default()
        },
        settings: AgentSettings::default(),
        settings_from: SettingsSource::default(),
        logged_in: Some(status.is_some()),
        logs_in_with_key: false,
        status: status.map(|status| StatusRead {
            status,
            read_at: SystemTime::now() - Duration::from_secs(180),
        }),
        read_error: None,
    }
}

/// A login session as the server sends it: logged in, or offering its login.
fn login_session(logged_in: bool) -> ThreadView {
    ThreadView {
        state: ThreadState {
            status: if logged_in {
                ConnectionStatus::Ready
            } else {
                ConnectionStatus::AuthRequired
            },
            agent_name: "Mock".into(),
            logged_in: Some(logged_in),
            auth_methods: if logged_in {
                Vec::new()
            } else {
                vec![acp::AuthMethod::Agent(acp::AuthMethodAgent::new(
                    "login", "Log In",
                ))]
            },
            ..ThreadState::default()
        },
        entries: Vec::new(),
    }
}

fn checkout(id: u64, path: &str) -> Project {
    Project {
        id: ProjectId(id),
        path: path.into(),
        custom_name: None,
        icon: None,
        workspaces: Vec::new(),
        repository: Some(projects::RepositoryIdentity {
            canonical_key: "github.com/agentz/agentz".into(),
            root_path: path.into(),
            remote_name: "origin".into(),
            remote_url: "https://github.com/agentz/agentz.git".into(),
            display_name: Some("agentz/agentz".into()),
            owner: Some("agentz".into()),
            name: Some("agentz".into()),
        }),
    }
}

fn folder(id: u64, path: &str) -> Project {
    Project {
        repository: None,
        ..checkout(id, path)
    }
}

/// This Mac with two checkouts of one repository and a folder, and Devbox 1 with a third    /// checkout and a folder of its own.
pub(super) fn machines_with_copies(
    cx: &mut TestAppContext,
) -> (Entity<ServerClient>, Entity<ServerClient>) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let local = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        let devbox = ServerClient::new_for_test(
            MachineId::Remote(1),
            "Devbox 1".into(),
            SpacesSnapshot::default(),
            cx,
        );
        for (client, projects) in [
            (
                &local,
                vec![
                    checkout(1, "/work/agentz"),
                    checkout(2, "/work/agentz-2"),
                    folder(3, "/work/notes"),
                ],
            ),
            (
                &devbox,
                vec![
                    checkout(1, "/home/me/agentz"),
                    folder(2, "/home/me/scratch"),
                ],
            ),
        ] {
            client.read(cx).projects().clone().update(cx, |store, cx| {
                store.set_snapshot(
                    ProjectsSnapshot {
                        projects,
                        ..Default::default()
                    },
                    cx,
                )
            });
        }
        crate::machines::init_for_test(vec![local.clone(), devbox.clone()], cx);
        (local, devbox)
    })
}

fn shown_section(page: &Entity<SettingsPage>, cx: &mut gpui::VisualTestContext) -> Section {
    page.read_with(cx, |page, _| page.section)
}

pub(super) fn cloud_machine(id: &str, name: &str, state: CloudState) -> CloudMachine {
    CloudMachine {
        id: id.into(),
        name: name.into(),
        state,
        size: MachineSize {
            vcpus: Some(8),
            memory_mib: Some(2048),
            memory_ceiling_mib: Some(65536),
            disk_gib: Some(50),
        },
        ssh_address: None,
        created_at: None,
        error: None,
    }
}

pub(super) fn provider_state(provider: Provider, status: ProviderStatus) -> ProviderState {
    ProviderState {
        provider,
        status,
        machines: Vec::new(),
        usage: None,
        listed_at: None,
        error: None,
        changing: Vec::new(),
        stop_when_idle: Default::default(),
        balance_low: false,
    }
}
