//! What the machines follow from the app: the saved machines, the settings machines share,
//! and each machine's peers.

use agentz_protocol::artifacts::{DesignDefaults, DesignSettings};
use agentz_protocol::{PeerMachine, Peers, Request};
use gpui::{Context, Entity};
use ui::SharedString;

use crate::app_settings::{AppSettingsStore, MachineProfile};
use crate::server_client::ServerClient;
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
            let client = match self.client(machine, cx) {
                Some(client) => {
                    client.update(cx, |client, cx| {
                        client.set_label(profile.display_label().into(), cx)
                    });
                    client
                }
                None => {
                    let client = ServerClient::new(
                        machine,
                        profile.display_label().into(),
                        transport_of(profile),
                        cx,
                    );
                    self.add(client.clone(), cx);
                    changed = true;
                    client
                }
            };
            client.update(cx, |client, _| {
                client.set_machine_id(profile.machine_id.clone());
                client.set_saved_addresses(&profile.addresses);
            });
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
        self.sync_found(cx);
    }

    /// What each server is told of the app's state, as it changes and as it connects.
    pub(super) fn sync_servers(&mut self, cx: &mut Context<Self>) {
        self.sync_peers(cx);
        self.sync_design_defaults(cx);
        self.sync_auto_archive(cx);
        self.sync_subthread_limit(cx);
        self.sync_model_preferences(cx);
        self.sync_acp_v2(cx);
        self.sync_prompt_suggestions(cx);
        self.sync_continue_after_restarts(cx);
        self.sync_native_subagents(cx);
        self.sync_shared_settings(cx);
        self.sync_page_theme(cx);
        self.sync_logins(cx);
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

            let instructions = client.read(cx).instructions().clone();
            match shared.decision(machine, SharedSection::Instructions) {
                None => {
                    let own = match &shared.instructions {
                        None => {
                            shared.instructions = Some(instructions);
                            false
                        }
                        Some(start) => *start != instructions,
                    };
                    shared
                        .sharing_mut(machine)
                        .own
                        .insert(SharedSection::Instructions, own);
                }
                Some(false) => {
                    if let Some(instructions) = &shared.instructions {
                        client.update(cx, |client, cx| {
                            client.follow_shared_instructions(instructions, cx)
                        });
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
        let client = client.clone();
        let task = cx.spawn(async move |this, cx| {
            for step in steps {
                let request = match &step {
                    ListStep::AddSkill(skill) => {
                        let files = cx
                            .update(|cx| shared_settings::skill_files::read(skill.name.clone(), cx))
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

    /// Gives each server the Agents use their own subagents setting, which it keeps.
    fn sync_native_subagents(&mut self, cx: &mut Context<Self>) {
        let native_subagents = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .native_subagents;
        for client in self.clients.clone() {
            client.update(cx, |client, cx| {
                client.set_native_subagents(native_subagents, cx)
            });
        }
    }

    /// Gives each server the ACP v2 setting, which it keeps.
    fn sync_acp_v2(&mut self, cx: &mut Context<Self>) {
        let acp_v2 = AppSettingsStore::global(cx).read(cx).settings().acp_v2;
        for client in self.clients.clone() {
            client.update(cx, |client, cx| client.set_acp_v2(acp_v2, cx));
        }
    }

    /// Gives each server the prompt suggestions setting, which it keeps.
    fn sync_prompt_suggestions(&mut self, cx: &mut Context<Self>) {
        let enabled = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .prompt_suggestions;
        for client in self.clients.clone() {
            client.update(cx, |client, cx| client.set_prompt_suggestions(enabled, cx));
        }
    }

    /// Gives each server the Continue threads after restarts setting, which it keeps.
    fn sync_continue_after_restarts(&mut self, cx: &mut Context<Self>) {
        let enabled = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .continue_after_restarts;
        for client in self.clients.clone() {
            client.update(cx, |client, cx| {
                client.set_continue_after_restarts(enabled, cx)
            });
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
                is_remote: machine != MachineId::Local,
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
