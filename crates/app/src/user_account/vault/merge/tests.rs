//! What a merge keeps, a rule at a time. Two devices syncing for real are
//! `user_account/tests/sync.rs`.

use super::super::super::vault::{
    SyncCategories, SyncedDesktopToken, apply_vault_to_settings, capture_vault,
};
use super::*;
use crate::app_settings::{AppSettings, SavedRoute, ThemeMode};
use crate::machines::{GroupKey, MachineId, ProjectGroupingMode};
use crate::shared_settings::{SharedSection, SharedSkill};
use agentz_client::routes::RouteKind;
use agentz_protocol::agents::AgentId;
use agentz_protocol::instructions::Instructions;
use agentz_protocol::models::ModelPreferences;

const THEIRS_AT: i64 = 200;

fn machine(name: &str) -> MachineProfile {
    MachineProfile {
        id: 1,
        label: name.into(),
        target: format!("root@{name}"),
        machine_id: Some(format!("id-{name}")),
        enabled: true,
        ..MachineProfile::default()
    }
}

/// A device's side, as its settings make it.
fn side(change: impl FnOnce(&mut AppSettings)) -> VaultPayload {
    let mut settings = AppSettings::default();
    change(&mut settings);
    capture_vault(&settings, &SyncCategories::default(), None, None)
}

/// The account's, last written by another device at [`THEIRS_AT`].
fn account(change: impl FnOnce(&mut AppSettings)) -> VaultPayload {
    let vault = side(change);
    VaultPayload {
        machines: vault.machines.map(|section| section.stamped(THEIRS_AT)),
        preferences: vault.preferences.map(|section| section.stamped(THEIRS_AT)),
        shared_setup: vault.shared_setup.map(|section| section.stamped(THEIRS_AT)),
        ..vault
    }
}

fn merge(
    base: Option<&VaultPayload>,
    local: &VaultPayload,
    edited_at: Option<i64>,
    remote: &VaultPayload,
) -> VaultPayload {
    merge_vaults_on(false, base, local, edited_at, remote).expect("merged")
}

fn preferences(vault: &VaultPayload) -> &SyncedPreferences {
    vault.preferences.as_ref().expect("preferences")
}

fn machines(vault: &VaultPayload) -> &SyncedMachines {
    vault.machines.as_ref().expect("machines")
}

fn labels(vault: &VaultPayload) -> Vec<&str> {
    machines(vault)
        .profiles
        .iter()
        .map(|profile| profile.label.as_str())
        .collect()
}

/// Two devices change different preferences: both changes stay. The same one: the later stays,
/// and an edit from before a restart, whose time isn't known, is the earlier.
#[test]
fn each_preference_is_merged_and_the_later_change_wins() {
    let base = side(|settings| settings.text_size = 14.);
    let local = side(|settings| {
        settings.text_size = 16.;
        settings.theme_mode = ThemeMode::Light;
    });
    let remote = account(|settings| {
        settings.text_size = 18.;
        settings.show_thinking = true;
    });

    let merged = merge(Some(&base), &local, Some(THEIRS_AT + 1), &remote);
    assert_eq!(preferences(&merged).theme_mode, ThemeMode::Light);
    assert!(preferences(&merged).show_thinking);
    assert_eq!(preferences(&merged).text_size, 16.);
    for earlier in [Some(THEIRS_AT - 1), None] {
        let merged = merge(Some(&base), &local, earlier, &remote);
        assert_eq!(preferences(&merged).theme_mode, ThemeMode::Light);
        assert_eq!(preferences(&merged).text_size, 18.);
    }

    // Nothing changed here: the account's as it is, so nothing goes up.
    assert_eq!(merge(Some(&base), &base, None, &remote), remote);
}

/// A machine gone on one side was removed there, with its token, whatever the other changed
/// of it; one only one side has and neither had before was added there.
#[test]
fn a_removed_machine_goes_with_its_token_and_an_added_one_stays() {
    let token = |name: &str| {
        (
            format!("id-{name}"),
            SyncedDesktopToken {
                device: "mac".into(),
                token: format!("token-{name}"),
                fingerprint: "fingerprint".into(),
                issued_at: 1,
            },
        )
    };
    let with_tokens = |mut vault: VaultPayload, names: &[&str]| {
        if let Some(machines) = &mut vault.machines {
            machines.desktop_tokens = names.iter().map(|name| token(name)).collect();
        }
        vault
    };
    let base = side(|settings| settings.machines = vec![machine("devbox"), machine("proton")]);
    let removed = side(|settings| settings.machines = vec![machine("devbox"), machine("laptop")]);
    let renamed = side(|settings| {
        settings.machines = vec![
            machine("devbox"),
            MachineProfile {
                label: "Proton".into(),
                ..machine("proton")
            },
        ]
    });

    let removed_here = merge(
        Some(&base),
        &with_tokens(removed.clone(), &["devbox", "laptop"]),
        Some(THEIRS_AT - 1),
        &with_tokens(renamed.clone(), &["devbox", "proton"]),
    );
    let removed_there = merge(
        Some(&base),
        &with_tokens(renamed, &["devbox", "proton"]),
        Some(THEIRS_AT + 1),
        &with_tokens(removed, &["devbox", "laptop"]),
    );
    for merged in [&removed_here, &removed_there] {
        assert_eq!(labels(merged), ["devbox", "laptop"]);
        assert_eq!(
            machines(merged).desktop_tokens.keys().collect::<Vec<_>>(),
            ["id-devbox", "id-laptop"]
        );
    }
}

/// A machine is one machine as it learns the id its server reports, so what another device
/// named it stays; and an address or a route switched on one device doesn't undo another's.
#[test]
fn a_machine_is_merged_a_field_at_a_time() {
    let route = |address: &str| SavedRoute {
        kind: RouteKind::Tailscale,
        address: address.into(),
    };
    let saved = MachineProfile {
        machine_id: None,
        addresses: vec!["relay".into(), "lan".into()],
        routes_off: vec![route("tailnet")],
        ..machine("devbox")
    };
    let base = side(|settings| settings.machines = vec![saved.clone()]);
    let local = side(|settings| {
        settings.machines = vec![MachineProfile {
            machine_id: Some("id-devbox".into()),
            addresses: vec!["relay".into(), "lan".into(), "added-here".into()],
            routes_off: Vec::new(),
            ..saved.clone()
        }]
    });
    let remote = account(|settings| {
        settings.machines = vec![MachineProfile {
            label: "Build box".into(),
            addresses: vec!["lan".into(), "added-there".into()],
            enabled: false,
            ..saved.clone()
        }]
    });
    let merged = merge(Some(&base), &local, Some(THEIRS_AT + 1), &remote);
    let [devbox] = machines(&merged).profiles.as_slice() else {
        panic!("one machine, not {:?}", labels(&merged));
    };
    assert_eq!(devbox.label, "Build box");
    assert!(!devbox.enabled);
    assert_eq!(devbox.machine_id.as_deref(), Some("id-devbox"));
    assert_eq!(devbox.addresses, ["lan", "added-there", "added-here"]);
    assert!(devbox.routes_off.is_empty(), "switched on here");
}

/// Two devices each add to Shared, and each notes what it gave the same machine.
#[test]
fn shared_is_merged_a_skill_and_a_machine_at_a_time() {
    let skill = |name: &str, revision| SharedSkill {
        name: name.into(),
        description: String::new(),
        revision,
    };
    let device = |skills: &[(&str, u64)], given: &str| {
        let skills: Vec<SharedSkill> = skills
            .iter()
            .map(|(name, revision)| skill(name, *revision))
            .collect();
        let given = given.to_string();
        move |settings: &mut AppSettings| {
            settings.machines = vec![machine("devbox")];
            settings.shared.skills = skills;
            settings
                .shared
                .sharing_mut(MachineId::Remote(1))
                .mcp_servers_given
                .insert(given);
        }
    };
    let base = side(device(&[("lint", 1), ("review", 1)], "github"));
    let local = side(|settings| {
        device(&[("deploy", 2), ("lint", 1), ("review", 1)], "github")(settings);
        settings
            .shared
            .set_own(MachineId::Remote(1), SharedSection::Instructions, true);
        let devbox = settings.shared.sharing_mut(MachineId::Remote(1));
        devbox.skills_given.insert("deploy".into(), 2);
    });
    let remote = account(|settings| {
        device(&[("review", 3), ("test", 1)], "linear")(settings);
        let devbox = settings.shared.sharing_mut(MachineId::Remote(1));
        devbox.skills_given.insert("review".into(), 3);
    });
    let merged = merge(Some(&base), &local, Some(THEIRS_AT + 1), &remote);
    let setup = merged.shared_setup.expect("shared setup");
    assert_eq!(
        setup
            .shared
            .skills
            .iter()
            .map(|skill| (skill.name.as_str(), skill.revision))
            .collect::<Vec<_>>(),
        [("deploy", 2), ("review", 3), ("test", 1)]
    );
    let devbox = &setup.machines["id-devbox"];
    assert!(devbox.mcp_servers_given.contains("linear"));
    assert_eq!(devbox.own.get(&SharedSection::Instructions), Some(&true));
    assert_eq!(
        devbox.skills_given,
        BTreeMap::from([("deploy".into(), 2), ("review".into(), 3)])
    );
}

/// A device's side leaves out what's kept for machines it doesn't have. A change it makes to
/// another machine's doesn't take that from the account.
#[test]
fn a_change_here_keeps_what_the_account_has_for_a_machine_only_elsewhere() {
    let project = |machine, project| {
        GroupKey::of_project(crate::machines::ProjectKey {
            machine,
            project: projects::ProjectId(project),
        })
    };
    let change = |settings: &mut AppSettings, machine: MachineId| {
        settings
            .project_grouping_overrides
            .insert(project(machine, 5), ProjectGroupingMode::Separate);
        settings.usage_filters.machines.set_shown(&machine, false);
    };
    let base = side(|settings| settings.machines = vec![machine("devbox")]);
    let local = side(|settings| {
        settings.machines = vec![machine("devbox")];
        change(settings, MachineId::Remote(1));
    });
    let remote = account(|settings| {
        settings.machines = vec![machine("nas")];
        change(settings, MachineId::Remote(1));
    });
    let merged = merge(Some(&base), &local, Some(THEIRS_AT + 1), &remote);
    let merged = preferences(&merged);
    assert_eq!(
        merged.project_grouping_overrides.keys().collect::<Vec<_>>(),
        [
            &GroupKey("id-devbox/5".into()),
            &GroupKey("id-nas/5".into())
        ]
    );
    assert_eq!(
        merged.usage_hides_machines.iter().collect::<Vec<_>>(),
        ["id-devbox", "id-nas"]
    );
}

/// With nothing known of what either had before: machines of both, and this device's
/// settings where the user set them, not where they're at their defaults, as the ones the
/// first machine starts Shared with.
#[test]
fn a_first_merge_keeps_both_sides_and_no_default_replaces_a_setting() {
    let local = side(|settings| {
        settings.machines = vec![machine("devbox")];
        settings.theme_mode = ThemeMode::Light;
        settings.shared.instructions = Some(Instructions::default());
    });
    let remote = account(|settings| {
        settings.machines = vec![machine("proton")];
        settings.theme_mode = ThemeMode::Dark;
        settings.text_size = 18.;
        settings.shared.instructions = Some(Instructions {
            text: "Answer briefly.".into(),
            also_agents_own: false,
        });
    });
    let merged = merge(None, &local, None, &remote);
    assert_eq!(labels(&merged), ["devbox", "proton"]);
    assert_eq!(preferences(&merged).theme_mode, ThemeMode::Light);
    assert_eq!(preferences(&merged).text_size, 18.);
    let instructions = merged
        .shared_setup
        .expect("shared setup")
        .shared
        .instructions
        .expect("instructions");
    assert_eq!(instructions.text, "Answer briefly.");
}

/// Settings that couldn't be read whole have defaults where they weren't, and machines
/// missing: the account keeps its own preferences, routes and machines over them, whether or
/// not what this device last had of it could be read, and still gets what was added here.
#[test]
fn settings_not_read_whole_never_replace_the_accounts() {
    let skill = |name: &str| SharedSkill {
        name: name.into(),
        description: String::new(),
        revision: 1,
    };
    let routes = Some(vec![RouteKind::Relay, RouteKind::Ssh]);
    let in_full = |settings: &mut AppSettings| {
        settings.theme_mode = ThemeMode::Dark;
        settings.machines = vec![
            MachineProfile {
                route_order: routes.clone(),
                ..machine("devbox")
            },
            machine("proton"),
        ];
        settings.shared.skills = vec![skill("review")];
        settings.shared.instructions = Some(Instructions {
            text: "Answer briefly.".into(),
            also_agents_own: false,
        });
    };
    let last_had = side(in_full);
    let remote = account(in_full);
    let unread = side(|settings| {
        settings.theme_mode = ThemeMode::Light;
        settings.machines = vec![machine("devbox"), machine("nas")];
        settings.shared.skills = vec![skill("written-here")];
    });

    for known in [Some(&last_had), None] {
        let base = unread.clone().as_base_of_unread(known);
        let merged = merge(Some(&base), &unread, None, &remote);
        assert_eq!(preferences(&merged), preferences(&remote));
        let route_orders: Vec<_> = machines(&merged)
            .profiles
            .iter()
            .map(|profile| (profile.label.as_str(), profile.route_order.clone()))
            .collect();
        assert_eq!(
            route_orders,
            [("devbox", routes.clone()), ("nas", None), ("proton", None)]
        );
        let shared = merged.shared_setup.expect("shared setup").shared;
        let theirs = &remote.shared_setup.as_ref().expect("shared setup").shared;
        assert_eq!(shared.instructions, theirs.instructions);
        assert_eq!(shared.skills, [skill("review"), skill("written-here")]);
    }

    // Removed on another device since, what this one last had goes here too.
    let removed_there = account(|settings| settings.machines = vec![machine("proton")]);
    let base = unread.clone().as_base_of_unread(Some(&last_had));
    let merged = merge(Some(&base), &unread, None, &removed_there);
    assert_eq!(labels(&merged), ["nas", "proton"]);
}

/// An app from before stamped all it had as changed at every sync. The desktop app keeps its
/// own over such a vault; a browser, whose copy was the account's, takes it and pushes
/// nothing as its own.
#[test]
fn a_vault_from_before_changes_nothing_on_the_desktop() {
    let base = side(|settings| settings.text_size = 16.);
    let from_before = VaultPayload {
        version: 1,
        ..account(|settings| settings.text_size = 12.)
    };
    let merged = merge(Some(&base), &base, None, &from_before);
    assert_eq!(merged.version, VAULT_VERSION);
    assert_eq!(preferences(&merged).text_size, 16.);

    let in_browser = merge_vaults_on(true, None, &base, None, &from_before).expect("merged");
    assert_eq!(in_browser, from_before);
}

/// Each device numbers its machines itself, and This Mac is another computer on each. What
/// the vault says of a machine reaches it on both, and comes back as it was.
#[test]
fn a_machines_settings_follow_it_whatever_its_number() {
    let categories = SyncCategories::default();
    let group = |machine, project| {
        GroupKey::of_project(crate::machines::ProjectKey {
            machine,
            project: projects::ProjectId(project),
        })
    };
    let mut mac = AppSettings {
        machines: vec![machine("devbox"), {
            MachineProfile {
                id: 2,
                ..machine("proton")
            }
        }],
        ..AppSettings::default()
    };
    mac.account.this_machine = Some(MachineProfile {
        id: 2,
        ..machine("mac")
    });
    mac.project_grouping_overrides = BTreeMap::from([
        (group(MachineId::Local, 7), ProjectGroupingMode::Separate),
        (
            group(MachineId::Remote(2), 5),
            ProjectGroupingMode::Separate,
        ),
    ]);
    mac.usage_filters
        .machines
        .set_shown(&MachineId::Remote(2), false);
    mac.shared
        .set_own(MachineId::Local, SharedSection::Instructions, true);
    mac.shared
        .set_own(MachineId::Remote(2), SharedSection::McpServers, true);
    let vault = capture_vault(&mac, &categories, None, Some("id-mac"));

    // Proton is this device's first machine, and there's one more only here.
    let mut laptop = AppSettings {
        machines: vec![
            machine("proton"),
            MachineProfile {
                id: 4,
                machine_id: None,
                ..machine("new")
            },
        ],
        ..AppSettings::default()
    };
    laptop
        .shared
        .set_own(MachineId::Remote(4), SharedSection::General, true);
    let merged = merge(
        None,
        &capture_vault(&laptop, &categories, None, Some("id-laptop")),
        None,
        &vault,
    );
    apply_vault_to_settings(&merged, &mut laptop, &categories, Some("id-laptop"));
    assert_eq!(
        laptop
            .machines
            .iter()
            .map(|machine| (machine.id, machine.label.as_str()))
            .collect::<Vec<_>>(),
        [(1, "proton"), (4, "new"), (5, "devbox"), (6, "mac")]
    );
    let (proton, new, mac_there) = (
        MachineId::Remote(1),
        MachineId::Remote(4),
        MachineId::Remote(6),
    );
    assert!(laptop.shared.sets_own(proton, SharedSection::McpServers));
    assert!(laptop.shared.sets_own(new, SharedSection::General));
    assert!(
        laptop
            .shared
            .sets_own(mac_there, SharedSection::Instructions)
    );
    assert!(
        !laptop
            .shared
            .sets_own(MachineId::Local, SharedSection::Instructions)
    );
    assert_eq!(
        laptop.project_grouping_overrides.keys().collect::<Vec<_>>(),
        [&group(proton, 5), &group(mac_there, 7)]
    );
    assert!(!laptop.usage_filters.machines.shows(&proton));

    // What the laptop then has is what the account has: nothing more goes up, and the Mac
    // reads its own back.
    let again = capture_vault(&laptop, &categories, None, Some("id-laptop"));
    assert_eq!(merge(Some(&again), &again, None, &merged), merged);
    let before = mac.clone();
    apply_vault_to_settings(&vault, &mut mac, &categories, Some("id-mac"));
    assert_eq!(mac, before);
}

/// A machine that gives a device a new token revokes the old: a device still holding the old
/// one mustn't put it back over the vault's, while a token a device got after the vault's
/// goes up.
#[test]
fn the_newest_token_for_a_machine_wins() {
    let tokens = |token: &str, issued_at: i64| {
        BTreeMap::from([("devbox".to_string(), (token.to_string(), issued_at))])
    };
    let newest = |base, incoming| {
        newest_tokens(base, incoming, |(_, issued_at): &(String, i64)| *issued_at)["devbox"]
            .0
            .clone()
    };
    assert_eq!(newest(tokens("new", 200), tokens("old", 0)), "new");
    assert_eq!(newest(tokens("old", 0), tokens("new", 200)), "new");
    assert_eq!(
        newest(tokens("kept", 200), tokens("same-time", 200)),
        "kept"
    );
}

fn models(agents: &[(&str, &str)]) -> SyncedAgentDefaults {
    SyncedAgentDefaults {
        updated_at: 0,
        model_preferences: agents
            .iter()
            .map(|(agent, hidden)| {
                let preferences = ModelPreferences {
                    hidden: BTreeSet::from([hidden.to_string()]),
                    ..Default::default()
                };
                (AgentId((*agent).into()), preferences)
            })
            .collect(),
    }
}

fn merge_models(
    base: Option<&SyncedAgentDefaults>,
    local: &SyncedAgentDefaults,
    remote: &SyncedAgentDefaults,
) -> SyncedAgentDefaults {
    let vault = |models: &SyncedAgentDefaults| VaultPayload {
        agent_defaults: Some(models.clone()),
        ..VaultPayload::default()
    };
    let base = VaultPayload {
        agent_defaults: base.cloned(),
        ..VaultPayload::default()
    };
    merge(Some(&base), &vault(local), Some(1), &vault(remote))
        .agent_defaults
        .expect("the models")
        .stamped(0)
}

/// A computer that signs in with nothing hidden, or with its own for another agent, leaves
/// what the account has; what changes on it after that goes up, an agent whose models are
/// all shown again included.
#[test]
fn only_the_models_changed_here_change_the_accounts() {
    let account = models(&[("claude", "haiku"), ("codex", "mini")]);
    assert_eq!(merge_models(None, &models(&[]), &account), account);
    assert_eq!(
        merge_models(
            None,
            &models(&[("claude", "opus"), ("devin", "swe")]),
            &account
        ),
        models(&[("claude", "haiku"), ("codex", "mini"), ("devin", "swe")])
    );

    let had = models(&[("claude", "opus"), ("devin", "swe")]);
    assert_eq!(merge_models(Some(&had), &had, &account), account);
    assert_eq!(
        merge_models(
            Some(&had),
            &models(&[("claude", "sonnet")]),
            &models(&[("claude", "opus"), ("devin", "swe")])
        ),
        models(&[("claude", "sonnet")])
    );
}

/// Another device's change to one agent's models and this one's to another's both stay.
#[test]
fn two_devices_changes_to_two_agents_models_both_stay() {
    assert_eq!(
        merge_models(
            Some(&models(&[("claude", "haiku"), ("codex", "mini")])),
            &models(&[("claude", "opus"), ("codex", "mini")]),
            &models(&[("claude", "haiku"), ("codex", "nano")]),
        ),
        models(&[("claude", "opus"), ("codex", "nano")])
    );
}
