//! What the machines follow from the app: the saved machines, the settings machines share,
//! and each machine's peers.

use agentz_protocol::skills::SkillFile;
use agentz_protocol::{PeerMachine, Peers, Request, Response};
use anyhow::{Result, bail};
use collections::HashMap;
use gpui::{App, AsyncApp, Context, Entity, Task};
use util::ResultExt as _;

use crate::app_settings::{AppSettingsStore, MachineProfile};
use crate::server_client::ServerClient;
use crate::shared_settings::{
    ListStep, SharedMachineSettings, SharedSection, SharedSkill, list_steps, skill_files,
};

use super::project_groups::peer_checkouts;
use super::{MachineId, Machines, transport_of};

const IN_BROWSER: bool = cfg!(target_family = "wasm");

/// A shared skill's files as `machine` was given them, kept on this device too.
async fn files_given(
    machine: &Entity<ServerClient>,
    skill: &SharedSkill,
    cx: &mut AsyncApp,
) -> Result<Vec<SkillFile>> {
    let read = machine.read_with(cx, |client, _| {
        client.request(Request::ReadSkill(skill.name.clone()))
    });
    let files = match read.await? {
        Response::SkillFiles(files) => files,
        response => bail!("unexpected response: {response:?}"),
    };
    cx.update(|cx| skill_files::replace(skill, files.clone(), cx))
        .await
        .log_err();
    Ok(files)
}

impl Machines {
    /// Follows the saved machines: connects to newly enabled ones, and drops removed or
    /// disabled ones, whose servers keep running.
    pub(super) fn sync(&mut self, cx: &mut Context<Self>) {
        let local_machine_id = self.local_machine_id(cx);
        let profiles: Vec<MachineProfile> = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .machines
            .iter()
            .filter(|profile| {
                profile.enabled
                    && !crate::user_account::is_self_machine(profile, local_machine_id.as_deref())
            })
            .cloned()
            .collect();
        self.forget_removed(cx);
        let mut changed = false;
        self.clients.retain(|client| {
            let client = client.read(cx);
            let keep = match client.machine() {
                MachineId::Local => true,
                MachineId::Remote(id) => profiles.iter().any(|profile| {
                    // Machines without an SSH target all have one transport, so one that's now
                    // another machine is told by its id.
                    let is_another = match (&profile.machine_id, client.machine_id()) {
                        (Some(saved), Some(known)) => *saved != known,
                        _ => false,
                    };
                    profile.id == id && transport_of(profile) == *client.transport() && !is_another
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
                client.set_machine_id(profile.machine_id.clone())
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

    /// Gives each machine its routes' settings from its profile: where it was paired and
    /// learned, its order, the route held and those switched off (`design/connections`).
    fn sync_route_settings(&mut self, cx: &mut Context<Self>) {
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let route_order = settings.route_order.clone();
        let profiles = settings.machines.clone();
        for client in self.clients.clone() {
            let MachineId::Remote(id) = client.read(cx).machine() else {
                continue;
            };
            if let Some(profile) = profiles.iter().find(|profile| profile.id == id) {
                client.update(cx, |client, cx| {
                    client.set_route_settings(profile, &route_order, cx)
                });
            }
        }
    }

    /// Keeps where a machine's server said it listens as its learned routes
    /// (`design/connections`, topic 7 D), less where it was paired.
    pub(super) fn keep_learned_addresses(
        &mut self,
        machine: MachineId,
        addresses: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let MachineId::Remote(id) = machine else {
            return;
        };
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            let Some(profile) = store.settings().machines.iter().find(|p| p.id == id) else {
                return;
            };
            let learned: Vec<String> = addresses
                .into_iter()
                .filter(|address| !profile.addresses.contains(address))
                .collect();
            if profile.learned_addresses == learned {
                return;
            }
            store.update(
                |settings| {
                    if let Some(profile) = settings.machines.iter_mut().find(|p| p.id == id) {
                        profile.learned_addresses = learned;
                    }
                },
                cx,
            )
        });
    }

    /// What each server is told of the app's state, as it changes and as it connects.
    pub(super) fn sync_servers(&mut self, cx: &mut Context<Self>) {
        self.sync_route_settings(cx);
        self.sync_peers(cx);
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

            let general = client.read(cx).general_settings();
            match shared.decision(machine, SharedSection::General) {
                None => {
                    let own = match &shared.general {
                        None => {
                            shared.general = Some(general);
                            false
                        }
                        Some(start) => *start != general,
                    };
                    shared
                        .sharing_mut(machine)
                        .own
                        .insert(SharedSection::General, own);
                }
                Some(false) => match &shared.general {
                    Some(general) => {
                        client.update(cx, |client, cx| client.follow_shared_general(general, cx));
                    }
                    None => shared.general = Some(general),
                },
                Some(true) => client.update(cx, |client, _| client.clear_shared_general_applied()),
            }

            let auto_archive = client.read(cx).shared_auto_archive();
            match shared.decision(machine, SharedSection::AutoArchive) {
                None => {
                    let own = match &shared.auto_archive {
                        None => {
                            shared.auto_archive = Some(auto_archive);
                            false
                        }
                        Some(start) => *start != auto_archive,
                    };
                    shared
                        .sharing_mut(machine)
                        .own
                        .insert(SharedSection::AutoArchive, own);
                }
                Some(false) => match &shared.auto_archive {
                    Some(auto_archive) => {
                        client.update(cx, |client, cx| {
                            client.follow_shared_auto_archive(auto_archive, cx)
                        });
                    }
                    None => shared.auto_archive = Some(auto_archive),
                },
                Some(true) => {
                    client.update(cx, |client, _| client.clear_shared_auto_archive_applied())
                }
            }

            let subthreads = client.read(cx).shared_subthreads();
            match shared.decision(machine, SharedSection::Subthreads) {
                None => {
                    let own = match &shared.subthreads {
                        None => {
                            shared.subthreads = Some(subthreads);
                            false
                        }
                        Some(start) => *start != subthreads,
                    };
                    shared
                        .sharing_mut(machine)
                        .own
                        .insert(SharedSection::Subthreads, own);
                }
                Some(false) => match &shared.subthreads {
                    Some(subthreads) => {
                        client.update(cx, |client, cx| {
                            client.follow_shared_subthreads(subthreads, cx)
                        });
                    }
                    None => shared.subthreads = Some(subthreads),
                },
                Some(true) => {
                    client.update(cx, |client, _| client.clear_shared_subthreads_applied())
                }
            }

            let design_defaults = client.read(cx).design_settings().general;
            match shared.decision(machine, SharedSection::DesignDefaults) {
                None => {
                    let own = match &shared.design_defaults {
                        None => {
                            shared.design_defaults = Some(design_defaults);
                            false
                        }
                        Some(start) => *start != design_defaults,
                    };
                    shared
                        .sharing_mut(machine)
                        .own
                        .insert(SharedSection::DesignDefaults, own);
                }
                Some(false) => match &shared.design_defaults {
                    Some(defaults) => {
                        client.update(cx, |client, cx| {
                            client.follow_shared_design_defaults(defaults, cx)
                        });
                    }
                    None => shared.design_defaults = Some(design_defaults),
                },
                Some(true) => client.update(cx, |client, _| {
                    client.clear_shared_design_defaults_applied()
                }),
            }
        }
        if shared != before {
            // Storing it runs this again, which gives the machines just decided theirs.
            store.update(cx, |store, cx| {
                store.update(|settings| settings.shared = shared, cx)
            });
            return;
        }
        self.retry_missing_skills(&shared, cx);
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
            // Read first: a skill whose files can't be had keeps the copy the machine has,
            // rather than lose it with nothing in its place.
            let mut skills = HashMap::default();
            for step in &steps {
                let ListStep::AddSkill(skill) = step else {
                    continue;
                };
                let Ok(files) = this.update(cx, |this, cx| this.shared_skill_files(skill, cx))
                else {
                    return;
                };
                let files = files.await.map_err(|error| {
                    log::error!("reading the shared skill {}: {error:#}", skill.name)
                });
                skills.insert(skill.name.clone(), files.ok());
            }
            for step in steps {
                let request = match &step {
                    ListStep::AddSkill(skill) => match skills.remove(&skill.name).flatten() {
                        Some(files) => Some(Request::AddSkill(files)),
                        None => continue,
                    },
                    ListStep::DeleteSkill(name) if skills.get(name) == Some(&None) => continue,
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

    /// A shared skill's files. One that came with the account has none on this device, or those
    /// of the skill it replaced, so they're taken from a connected machine that was given it,
    /// and kept.
    fn shared_skill_files(
        &self,
        skill: &SharedSkill,
        cx: &mut Context<Self>,
    ) -> Task<Result<Vec<SkillFile>>> {
        let shared = &AppSettingsStore::global(cx).read(cx).settings().shared;
        let given = self.machine_given(skill, shared, cx).cloned();
        let skill = skill.clone();
        cx.spawn(async move |this, cx| {
            // A browser can't tell whose files it has (`skill_files::read`), so there a machine
            // that was given the skill goes first.
            if IN_BROWSER
                && let Some(given) = &given
                && let Some(files) = files_given(given, &skill, cx).await.log_err()
            {
                return Ok(files);
            }
            let missing = match cx.update(|cx| skill_files::read(&skill, cx)).await {
                Ok(files) => return Ok(files),
                Err(error) => error,
            };
            match &given {
                Some(given) if !IN_BROWSER => files_given(given, &skill, cx).await,
                Some(_) => Err(missing),
                None => {
                    this.update(cx, |this, _| {
                        if !this.missing_skills.contains(&skill) {
                            this.missing_skills.push(skill);
                        }
                    })?;
                    Err(missing)
                }
            }
        })
    }

    /// A connected machine that was given the revision of the skill Shared has now, and still
    /// has it.
    fn machine_given(
        &self,
        skill: &SharedSkill,
        shared: &SharedMachineSettings,
        cx: &App,
    ) -> Option<&Entity<ServerClient>> {
        self.clients.iter().find(|client| {
            let client = client.read(cx);
            client.is_online()
                && client.skills().iter().any(|has| has.name == skill.name)
                && shared.sharing(client.machine()).is_some_and(|sharing| {
                    sharing.skills_given.get(&skill.name) == Some(&skill.revision)
                })
        })
    }

    /// The machines waiting for a skill nobody could give are tried again once one that can
    /// connects.
    fn retry_missing_skills(&mut self, shared: &SharedMachineSettings, cx: &App) {
        let (found, missing): (Vec<_>, Vec<_>) = std::mem::take(&mut self.missing_skills)
            .into_iter()
            .partition(|skill| self.machine_given(skill, shared, cx).is_some());
        self.missing_skills = missing;
        self.shared_list_attempts.retain(|_, steps| {
            !steps
                .iter()
                .any(|step| matches!(step, ListStep::AddSkill(skill) if found.contains(skill)))
        });
    }

    /// Tells each server about the other machines and the projects combined with its own, so
    /// its agents can work there.
    fn sync_peers(&mut self, cx: &mut Context<Self>) {
        let groups = self.project_groups(cx);
        let machines: Vec<(MachineId, PeerMachine)> = self
            .clients
            .iter()
            .map(|client| {
                let client = client.read(cx);
                (
                    client.machine(),
                    PeerMachine {
                        name: client.label().to_string(),
                        id: client.machine_id(),
                        host: client.hostname().map(str::to_string),
                        online: client.is_online(),
                    },
                )
            })
            .collect();
        for client in self.clients.clone() {
            let machine = client.read(cx).machine();
            let peers = Peers {
                this_machine: self.label(machine, cx).to_string(),
                is_remote: machine != MachineId::Local,
                machines: machines
                    .iter()
                    .filter(|(other, _)| *other != machine)
                    .map(|(_, peer)| peer.clone())
                    .collect(),
                checkouts: peer_checkouts(&groups, machine, |machine| {
                    self.label(machine, cx).to_string()
                }),
            };
            client.update(cx, |client, cx| client.set_peers(peers, cx));
        }
    }
}
