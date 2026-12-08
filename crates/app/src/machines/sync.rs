//! What the machines follow from the app: the saved machines, the cloud's, the settings
//! machines share, and each machine's peers.

use agentz_client::ssh::Ssh;
use agentz_protocol::artifacts::{DesignDefaults, DesignSettings};
use agentz_protocol::cloud::{CloudActivity, CloudNotice, SshAddress};
use agentz_protocol::spaces::{PaneAgentState, PaneContent};
use agentz_protocol::subthread_roles::TaskRole;
use agentz_protocol::{PeerMachine, Peers, Request};
use collections::HashSet;
use gpui::{AppContext as _, Context, Entity};
use ui::SharedString;

use crate::app_settings::{AppSettingsStore, CloudLink, MachineProfile};
use crate::cloud_machines;
use crate::project_store::ThreadStatus;
use crate::server_client::{ServerClient, Transport};
use crate::shared_settings::{self, ListStep, SharedMachineSettings, SharedSection, list_steps};

use super::project_groups::peer_checkouts;
use super::{MachineId, Machines, ProjectGroup, transport_of};

impl Machines {
    /// Follows the saved machines: connects to newly enabled ones, and drops removed or
    /// disabled ones, whose servers keep running.
    pub(super) fn sync(&mut self, cx: &mut Context<Self>) {
        let profiles: Vec<MachineProfile> = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .machines
            .iter()
            .filter(|profile| profile.enabled)
            .cloned()
            .collect();
        let mut changed = false;
        self.clients.retain(|client| {
            let client = client.read(cx);
            let keep = match client.machine() {
                MachineId::Local => true,
                MachineId::Remote(id) => profiles.iter().any(|profile| {
                    profile.id == id && transport_of(profile) == *client.transport()
                }),
            };
            changed |= !keep;
            keep
        });
        let kept: Vec<MachineId> = self
            .clients
            .iter()
            .map(|client| client.read(cx).machine())
            .collect();
        self.subscriptions
            .retain(|machine, _| kept.contains(machine));
        for profile in &profiles {
            let machine = MachineId::Remote(profile.id);
            match self.client(machine, cx) {
                Some(client) => client.update(cx, |client, cx| {
                    client.set_label(profile.display_label().into(), cx)
                }),
                None => {
                    let client = ServerClient::new(
                        machine,
                        profile.display_label().into(),
                        transport_of(profile),
                        cx,
                    );
                    self.add(client, cx);
                    changed = true;
                }
            }
        }
        // Saved order, after this Mac.
        let order = |machine: MachineId| match machine {
            MachineId::Local => 0,
            MachineId::Remote(id) => {
                1 + profiles
                    .iter()
                    .position(|profile| profile.id == id)
                    .unwrap_or(usize::MAX - 1)
            }
        };
        self.clients
            .sort_by_cached_key(|client| order(client.read(cx).machine()));
        if changed {
            cx.notify();
        }
        self.sync_servers(cx);
        self.link_cloud_machines(cx);
    }

    /// A new listing of the providers' machines: those waiting for theirs to run look again
    /// now, and SSH machines are linked to the ones they reach.
    pub(super) fn cloud_changed(&mut self, cx: &mut Context<Self>) {
        for client in &self.clients {
            let waiting = {
                let client = client.read(cx);
                matches!(client.transport(), Transport::Cloud { .. }) && !client.is_online()
            };
            if waiting {
                client.update(cx, |client, _| client.retry());
            }
        }
        self.link_cloud_machines(cx);
        self.tell_cloud_notices(cx);
    }

    /// Shows what this Mac's server noticed of the providers' machines (design/cloud topic 12
    /// C and D) as notifications, once each, and has it drop them.
    fn tell_cloud_notices(&mut self, cx: &mut Context<Self>) {
        let local = self.clients[0].read(cx);
        let new: Vec<&CloudNotice> = local
            .cloud()
            .notices
            .iter()
            .filter(|notice| notice.id > self.cloud_notices_told)
            .collect();
        let Some(last) = new.last().map(|notice| notice.id) else {
            return;
        };
        for notice in new {
            cx.show_system_notification(cloud_machines::notification(notice));
        }
        if local.is_online() {
            local.send(Request::DismissCloudNotices(last), cx);
        }
        self.cloud_notices_told = last;
    }

    /// Which machines a window has something of open, for stopping the provider machines left
    /// idle.
    pub fn set_open_machines(&mut self, open: HashSet<MachineId>, cx: &mut Context<Self>) {
        if open != self.open_machines {
            self.open_machines = open;
            self.sync_cloud_activity(cx);
        }
    }

    /// Tells this Mac's server what's working on each provider machine and whether anything of
    /// it is open (design/cloud topic 12 B): its threads that work or wait on the user, and the
    /// agents in its workspaces.
    fn sync_cloud_activity(&mut self, cx: &mut Context<Self>) {
        let activity: Vec<CloudActivity> = self
            .clients
            .iter()
            .filter_map(|client| {
                let client = client.read(cx);
                let Transport::Cloud { link, .. } = client.transport() else {
                    return None;
                };
                let store = client.projects().read(cx);
                let threads = store
                    .threads()
                    .iter()
                    .filter(|thread| store.root_thread(thread.id) == thread.id)
                    .filter(|thread| {
                        store
                            .thread_status(thread.id)
                            .is_some_and(|status| status != ThreadStatus::Completed)
                    })
                    .map(|thread| thread.title.clone());
                let agents = client
                    .spaces()
                    .spaces
                    .iter()
                    .flat_map(|space| &space.tabs)
                    .flat_map(|tab| &tab.panes)
                    .filter(|pane| !matches!(pane.content, PaneContent::Thread(_)))
                    .filter_map(|pane| pane.agent.as_ref())
                    .filter(|agent| {
                        matches!(
                            agent.state,
                            PaneAgentState::Working | PaneAgentState::Blocked
                        )
                    })
                    .map(|agent| agent.name.clone());
                Some(CloudActivity {
                    provider: link.provider,
                    machine: link.machine.clone(),
                    working: threads.chain(agents).collect(),
                    open: self.open_machines.contains(&client.machine()),
                })
            })
            .collect();
        self.clients[0].update(cx, |local, cx| local.report_cloud_activity(activity, cx));
    }

    /// Links each SSH machine to the provider's machine it reaches, by the host and port `ssh`
    /// dials, so it moves into the provider's group (design/cloud topic 10 B).
    fn link_cloud_machines(&mut self, cx: &mut Context<Self>) {
        let reachable: Vec<(SshAddress, CloudLink)> = self.clients[0]
            .read(cx)
            .cloud()
            .providers
            .iter()
            .flat_map(|state| {
                state.machines.iter().filter_map(|machine| {
                    let link = CloudLink {
                        provider: state.provider,
                        machine: machine.id.clone(),
                    };
                    Some((machine.ssh_address.clone()?, link))
                })
            })
            .collect();
        if reachable.is_empty() {
            return;
        }
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let mut links: Vec<(u64, CloudLink)> = Vec::new();
        let mut lookups = Vec::new();
        for profile in settings
            .machines
            .iter()
            .filter(|profile| profile.cloud.is_none() && !profile.target.is_empty())
        {
            match self.ssh_addresses.get(&profile.target) {
                None => lookups.push(profile.target.clone()),
                // Being looked up, or `ssh` couldn't say.
                Some(None) => {}
                Some(Some(address)) => {
                    let reached = reachable.iter().find(|(reached, _)| {
                        reached.port == address.port
                            && reached.host.eq_ignore_ascii_case(&address.host)
                    });
                    if let Some((_, link)) = reached
                        && settings
                            .cloud_machine(link.provider, &link.machine)
                            .is_none()
                        && !links.iter().any(|(_, linked)| linked == link)
                    {
                        links.push((profile.id, link.clone()));
                    }
                }
            }
        }
        for target in lookups {
            self.look_up_address(target, cx);
        }
        if links.is_empty() {
            return;
        }
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    for (id, link) in links {
                        if let Some(profile) = settings
                            .machines
                            .iter_mut()
                            .find(|profile| profile.id == id)
                        {
                            profile.cloud = Some(link);
                        }
                    }
                },
                cx,
            )
        });
    }

    fn look_up_address(&mut self, target: String, cx: &mut Context<Self>) {
        self.ssh_addresses.insert(target.clone(), None);
        let looked_up = reqwest_client::runtime().handle().spawn({
            let target = target.clone();
            async move { Ssh::new(&target)?.address().await }
        });
        cx.spawn(async move |this, cx| {
            let address = match looked_up.await {
                Ok(Ok(address)) => Some(address),
                Ok(Err(error)) => {
                    log::warn!("couldn't find where `ssh {target}` dials: {error:#}");
                    None
                }
                Err(error) => {
                    log::warn!("looking up where `ssh {target}` dials ended: {error}");
                    None
                }
            };
            this.update(cx, |this, cx| {
                this.ssh_addresses.insert(target, address);
                this.link_cloud_machines(cx);
            })
            .ok();
        })
        .detach();
    }

    /// What each server is told of the app's state, as it changes and as it connects.
    pub(super) fn sync_servers(&mut self, cx: &mut Context<Self>) {
        self.sync_peers(cx);
        self.sync_design_defaults(cx);
        self.sync_auto_archive(cx);
        self.sync_subthread_limit(cx);
        self.sync_subthread_roles(cx);
        self.sync_model_preferences(cx);
        self.sync_acp_v2(cx);
        self.sync_cloud_activity(cx);
        self.sync_shared_settings(cx);
    }

    /// Gives each machine that follows Shared its thread titles, cleanup rules, skills and MCP
    /// servers, once its session has arrived. A machine saved before Shared is decided the
    /// first time it's seen: values of its own are kept as its own, and the first machine's
    /// start Shared.
    fn sync_shared_settings(&mut self, cx: &mut Context<Self>) {
        let store = AppSettingsStore::global(cx);
        let before = store.read(cx).settings().shared.clone();
        let mut shared = before.clone();
        let mut loaded = Vec::new();
        for client in self.clients.clone() {
            let machine = client.read(cx).machine();
            if !client.read(cx).is_session_loaded() {
                self.shared_list_attempts.remove(&machine);
                continue;
            }
            loaded.push(client.clone());

            let titles = client.read(cx).title_generation().settings.clone();
            match shared.decision(machine, SharedSection::ThreadTitles) {
                None => {
                    let own = match &shared.title_generation {
                        None => {
                            shared.title_generation = Some(titles);
                            false
                        }
                        Some(start) => *start != titles,
                    };
                    shared
                        .sharing_mut(machine)
                        .own
                        .insert(SharedSection::ThreadTitles, own);
                }
                Some(false) => {
                    if let Some(titles) = &shared.title_generation {
                        client.update(cx, |client, cx| client.follow_shared_titles(titles, cx));
                    }
                }
                Some(true) => {}
            }

            let rules = client.read(cx).storage().cleanup.rules.clone();
            match shared.decision(machine, SharedSection::CleanupRules) {
                None => {
                    let own = match &shared.cleanup_rules {
                        None => {
                            shared.cleanup_rules = Some(rules);
                            false
                        }
                        Some(start) => *start != rules,
                    };
                    shared
                        .sharing_mut(machine)
                        .own
                        .insert(SharedSection::CleanupRules, own);
                }
                Some(false) => {
                    if let Some(rules) = &shared.cleanup_rules {
                        client.update(cx, |client, cx| client.follow_shared_cleanup(rules, cx));
                    }
                }
                Some(true) => {}
            }
        }
        if shared != before {
            // Storing it runs this again, which gives the machines just decided theirs.
            store.update(cx, |store, cx| {
                store.update(|settings| settings.shared = shared, cx)
            });
            return;
        }
        for client in loaded {
            self.sync_shared_lists(&client, &shared, cx);
        }
    }

    /// Sends a machine the requests that give it Shared's skills and MCP servers, one at a
    /// time, noting each that's done. Steps that failed aren't tried again until something
    /// changes, or the machine connects again.
    fn sync_shared_lists(
        &mut self,
        client: &Entity<ServerClient>,
        shared: &SharedMachineSettings,
        cx: &mut Context<Self>,
    ) {
        let machine = client.read(cx).machine();
        if self.shared_list_syncs.contains_key(&machine) {
            return;
        }
        let steps = list_steps(
            shared,
            machine,
            client.read(cx).skills(),
            client.read(cx).mcp_servers(),
        );
        if steps.is_empty() {
            self.shared_list_attempts.remove(&machine);
            return;
        }
        // Until the machine's lists arrive, what was just done reads as still to do.
        if self.shared_list_attempts.get(&machine) == Some(&steps) {
            return;
        }
        self.shared_list_attempts.insert(machine, steps.clone());
        let store = AppSettingsStore::global(cx);
        let folder = store.read(cx).shared_skills_folder().clone();
        let client = client.clone();
        let task = cx.spawn(async move |this, cx| {
            for step in steps {
                let request = match &step {
                    ListStep::AddSkill(skill) => {
                        let skill_folder = shared_settings::skill_folder(&folder, &skill.name);
                        let files = cx
                            .background_spawn(async move {
                                shared_settings::read_skill_folder(&skill_folder)
                            })
                            .await;
                        match files {
                            Ok(files) => Some(Request::AddSkill(files)),
                            Err(error) => {
                                log::error!("reading the shared skill {}: {error:#}", skill.name);
                                continue;
                            }
                        }
                    }
                    ListStep::DeleteSkill(name) => Some(Request::DeleteSkill(name.clone())),
                    ListStep::SaveMcpServer { replacing, server } => Some(Request::SaveMcpServer {
                        replacing: replacing.clone(),
                        server: server.clone(),
                    }),
                    ListStep::DeleteMcpServer(name) => Some(Request::DeleteMcpServer(name.clone())),
                    ListStep::ForgetSkill(_)
                    | ListStep::KeepMcpServer(_)
                    | ListStep::ForgetMcpServer(_) => None,
                };
                if let Some(request) = request {
                    let response = client.read_with(cx, |client, _| client.request(request));
                    if let Err(error) = response.await {
                        log::error!("giving a machine Shared's {step:?} failed: {error:#}");
                        continue;
                    }
                }
                store.update(cx, |store, cx| {
                    store.update(
                        |settings| settings.shared.sharing_mut(machine).record(&step),
                        cx,
                    )
                });
            }
            this.update(cx, |this, cx| {
                this.shared_list_syncs.remove(&machine);
                this.sync_servers(cx);
            })
            .ok();
        });
        self.shared_list_syncs.insert(machine, task);
    }

    /// Gives each server the ACP v2 setting, which it keeps.
    fn sync_acp_v2(&mut self, cx: &mut Context<Self>) {
        let acp_v2 = AppSettingsStore::global(cx).read(cx).settings().acp_v2;
        for client in self.clients.clone() {
            client.update(cx, |client, cx| client.set_acp_v2(acp_v2, cx));
        }
    }

    /// Gives each server the number of subthreads a thread runs at once, which it keeps.
    fn sync_subthread_limit(&mut self, cx: &mut Context<Self>) {
        let limit = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .subthread_limit;
        for client in self.clients.clone() {
            client.update(cx, |client, cx| client.set_subthread_limit(limit, cx));
        }
    }

    /// Gives each server what each role of delegated task runs on, which it keeps. The
    /// accounts chosen for a pick are This Mac's, so other machines use all of theirs.
    fn sync_subthread_roles(&mut self, cx: &mut Context<Self>) {
        let roles = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .subthread_roles
            .clone();
        let mut every_account = roles.clone();
        for role in TaskRole::ALL {
            for pick in every_account.picks_mut(role) {
                pick.accounts = None;
            }
        }
        for client in self.clients.clone() {
            let roles = if client.read(cx).machine() == MachineId::Local {
                &roles
            } else {
                &every_account
            };
            client.update(cx, |client, cx| client.set_subthread_roles(roles, cx));
        }
    }

    /// Gives each server Shared's model preferences, which it keeps.
    fn sync_model_preferences(&mut self, cx: &mut Context<Self>) {
        let preferences = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .model_preferences
            .clone();
        for client in self.clients.clone() {
            client.update(cx, |client, cx| {
                client.set_model_preferences(&preferences, cx)
            });
        }
    }

    /// Gives each server the setting for archiving threads left alone, which it keeps.
    fn sync_auto_archive(&mut self, cx: &mut Context<Self>) {
        let days = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .auto_archive
            .days();
        for client in self.clients.clone() {
            client.update(cx, |client, cx| client.set_auto_archive(days, cx));
        }
    }

    /// Gives each server Settings › Artifacts' design defaults, and those of its projects whose combined
    /// project has its own (`design/artifacts-2`, topic 21 B).
    fn sync_design_defaults(&mut self, cx: &mut Context<Self>) {
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let general = settings.design_defaults;
        let own: Vec<(ProjectGroup, DesignDefaults)> =
            if settings.project_design_defaults.is_empty() {
                Vec::new()
            } else {
                let own = settings.project_design_defaults.clone();
                self.project_groups(cx)
                    .into_iter()
                    .filter_map(|group| {
                        let defaults = *own.get(&group.key)?;
                        Some((group, defaults))
                    })
                    .collect()
            };
        for client in self.clients.clone() {
            let machine = client.read(cx).machine();
            let projects = own
                .iter()
                .flat_map(|(group, defaults)| {
                    group
                        .members
                        .iter()
                        .filter(|(member_machine, _)| *member_machine == machine)
                        .map(|(_, project)| (project.id, *defaults))
                })
                .collect();
            client.update(cx, |client, cx| {
                client.set_design_settings(DesignSettings { general, projects }, cx)
            });
        }
    }

    /// Tells each server about the other machines and the projects combined with its own, so
    /// its agents can work there.
    fn sync_peers(&mut self, cx: &mut Context<Self>) {
        let groups = self.project_groups(cx);
        let machines: Vec<(MachineId, SharedString, bool)> = self
            .clients
            .iter()
            .map(|client| {
                let client = client.read(cx);
                (client.machine(), client.label().clone(), client.is_online())
            })
            .collect();
        for client in self.clients.clone() {
            let machine = client.read(cx).machine();
            let peers = Peers {
                this_machine: self.label(machine, cx).to_string(),
                machines: machines
                    .iter()
                    .filter(|(other, _, _)| *other != machine)
                    .map(|(_, name, online)| PeerMachine {
                        name: name.to_string(),
                        online: *online,
                    })
                    .collect(),
                checkouts: peer_checkouts(&groups, machine, |machine| {
                    self.label(machine, cx).to_string()
                }),
            };
            client.update(cx, |client, cx| client.set_peers(peers, cx));
        }
    }
}
