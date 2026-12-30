//! The catalog by area, which `agentz_tool_search` lists when it's asked for nothing, so an
//! agent finds a tool without guessing its words.

/// An area's name, what's in it, and how its tools' names start after `agentz_`.
pub(in crate::server::tools::catalog) struct Area {
    pub name: &'static str,
    pub about: &'static str,
    prefixes: &'static [&'static str],
}

const fn area(name: &'static str, about: &'static str, prefixes: &'static [&'static str]) -> Area {
    Area {
        name,
        about,
        prefixes,
    }
}

pub(in crate::server::tools::catalog) const AREAS: [Area; 14] = [
    area(
        "threads",
        "Search messages; snooze, fork, retry, restore, commit, switch the agent, branch or mode",
        &["thread_", "message_"],
    ),
    area(
        "queue",
        "The messages waiting in a thread until its agent is free",
        &["queue_"],
    ),
    area(
        "terminals",
        "Restart or stop a terminal, and the local servers threads started",
        &["terminal_", "local_server_"],
    ),
    area(
        "projects",
        "Clone, rename, and the worktrees and skills of a project",
        &["project_", "workspace_"],
    ),
    area(
        "agents",
        "Install, update and remove agents, custom ones, and their earlier sessions",
        &["agent_", "registry_", "custom_agent_"],
    ),
    area(
        "accounts",
        "The logins agents run on: names, defaults, models, limits, sync",
        &["account_"],
    ),
    area(
        "skills",
        "Skills and instructions every agent gets",
        &["skill_", "instructions_"],
    ),
    area("mcp_servers", "MCP servers agents get", &["mcp_server_"]),
    area(
        "machines",
        "Machines, paired devices and network access",
        &["machine_", "device_", "network_"],
    ),
    area(
        "storage",
        "What agentZ keeps on disk, and cleaning up",
        &["storage_", "cleanup_", "clean_"],
    ),
    area(
        "usage",
        "What agents used, and prices of models",
        &["usage_", "model_"],
    ),
    area(
        "artifacts",
        "Published documents and designs",
        &["artifact_"],
    ),
    area(
        "settings",
        "agentZ's settings, one by one",
        &["settings_", "shared_", "title_"],
    ),
    area(
        "activity",
        "What agents and apps changed lately",
        &["activity_"],
    ),
];

/// The area of a catalog tool: the one with the longest beginning of its name.
pub(in crate::server::tools::catalog) fn area_of(tool: &str) -> &'static str {
    let name = tool.strip_prefix("agentz_").unwrap_or(tool);
    AREAS
        .iter()
        .flat_map(|area| area.prefixes.iter().map(move |prefix| (area.name, *prefix)))
        .filter(|(_, prefix)| name.starts_with(prefix))
        .max_by_key(|(_, prefix)| prefix.len())
        .map_or("settings", |(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::super::tools;
    use super::*;

    #[test]
    fn every_tool_is_in_an_area_and_every_area_has_tools() {
        for tool in tools() {
            let name = tool.name.strip_prefix("agentz_").expect("agentz_ first");
            assert!(
                AREAS
                    .iter()
                    .any(|area| area.prefixes.iter().any(|prefix| name.starts_with(prefix))),
                "{name}"
            );
        }
        for area in &AREAS {
            assert!(
                tools().iter().any(|tool| area_of(tool.name) == area.name),
                "{}",
                area.name
            );
        }
        assert_eq!(area_of("agentz_model_price"), "usage");
        assert_eq!(area_of("agentz_custom_agent_save"), "agents");
    }
}
