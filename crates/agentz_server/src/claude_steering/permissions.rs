//! What Claude Code still asks in Bypass permissions about deletes. It asks there where one of
//! the user's own "ask" rules matches or one of its safety checks stops a call, and with
//! Approve everything in Bypass permissions on (`server/approve_in_bypass.rs`) the server allows
//! those by itself. A delete the check calls dangerous, such as `rm -rf $DIR/build`, where an
//! empty `$DIR` removes `/build`, must not go through so: ACP brings a request without the
//! check's reason, so the proxy, which sees it in the CLI's `can_use_tool` request, answers in
//! the server's place. It refuses the delete and says it was the check, not the user, as t3code
//! does (its `ClaudeAdapter.ts`), so the turn goes on. Claude Agent's adapter refuses most of
//! them itself (read in 0.120.1), whatever the setting, but passes on one that a rule of the
//! user's asks about too.

use std::path::{Path, PathBuf};

use agent_thread::{REMOVAL_CHECK_VARIABLE, without_terminal_escapes};
use agentz_protocol::agents::AgentCommand;
use serde_json::{Value, json};

use super::REAL_CLI_VARIABLE;
use crate::agent_settings::read_json;

/// Tells Claude Agent's proxy, if it has one, where the setting is kept: it's read as a request
/// comes, so a change holds for running agents. Without it, the server leaves Claude's commands
/// to the user.
pub(crate) fn follow_setting(command: &mut AgentCommand, setting: &Path) {
    if !command.env.contains_key(REAL_CLI_VARIABLE) {
        return;
    }
    command.env.insert(
        REMOVAL_CHECK_VARIABLE.to_string(),
        setting.to_string_lossy().into_owned(),
    );
}

/// Finds the dangerous deletes among the CLI's messages while it bypasses permissions.
pub(super) struct RemovalCheck {
    setting: Option<PathBuf>,
    /// Whether the CLI is in Bypass permissions ([`mode_in_effect`]).
    bypassing: bool,
}

impl RemovalCheck {
    pub(super) fn from_environment() -> Self {
        Self::new(std::env::var_os(REMOVAL_CHECK_VARIABLE).map(PathBuf::from))
    }

    fn new(setting: Option<PathBuf>) -> Self {
        Self {
            setting,
            bypassing: false,
        }
    }

    /// The answer that refuses the CLI's request, if it's for a dangerous delete the server
    /// would allow by itself.
    pub(super) fn refusal(&mut self, message: &Value) -> Option<String> {
        if let Some(mode) = mode_in_effect(message) {
            self.bypassing = mode == "bypassPermissions";
        }
        if !self.bypassing || message.get("type").and_then(Value::as_str) != Some("control_request")
        {
            return None;
        }
        let request = message.get("request")?;
        if request.get("subtype").and_then(Value::as_str) != Some("can_use_tool") {
            return None;
        }
        let reason = request.get("decision_reason").and_then(Value::as_str)?;
        let reason = without_terminal_escapes(reason);
        let reason = reason.trim();
        if !is_dangerous_removal(reason) || !self.is_on() {
            return None;
        }
        let answer = json!({
            "type": "control_response",
            "response": {
                "subtype": "success",
                "request_id": message.get("request_id")?,
                "response": {
                    "behavior": "deny",
                    "message": refusal_message(reason),
                    "toolUseID": request.get("tool_use_id"),
                },
            },
        });
        Some(format!("{answer}\n"))
    }

    fn is_on(&self) -> bool {
        let Some(setting) = &self.setting else {
            return false;
        };
        match read_json::<bool>(setting) {
            Ok(on) => on.unwrap_or(false),
            Err(error) => {
                log::error!("reading Approve everything in Bypass permissions: {error:#}");
                false
            }
        }
    }
}

/// The permission mode the CLI says it's in: as each turn starts (`init`), as it changes
/// (`status`), and in its answer to the adapter's `set_permission_mode`.
fn mode_in_effect(message: &Value) -> Option<&str> {
    const MODES: [&str; 7] = [
        "default",
        "manual",
        "acceptEdits",
        "bypassPermissions",
        "plan",
        "dontAsk",
        "auto",
    ];
    let mode = match message.get("type").and_then(Value::as_str)? {
        "system" => message.get("permissionMode"),
        "control_response" => message.pointer("/response/response/mode"),
        _ => None,
    };
    mode.and_then(Value::as_str)
        .filter(|mode| MODES.contains(mode))
}

/// Whether the reason is Claude Code's removal check's, which no field of the request names
/// (t3code matches the same words).
fn is_dangerous_removal(reason: &str) -> bool {
    let lowercase = reason.to_lowercase();
    let names_rm = lowercase
        .strip_prefix("dangerous rm")
        .map(|rest| rest.strip_prefix("dir").unwrap_or(rest))
        .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric));
    names_rm
        || lowercase.contains("dangerous removal")
        || reason.starts_with("This shell -c script runs rm and could not be checked")
        || reason.starts_with("A permission rule denies a command in this shell -c script")
}

/// t3code's words to Claude.
fn refusal_message(reason: &str) -> String {
    format!(
        "Claude Code's removal safety check denied this command; the user did not reject it. The \
         command did not run. Do not bypass the check by splitting the removal, putting it in a \
         script, or using another tool or shell. If the warning below supplies a safe rewrite, \
         use it and let the same check evaluate it. Otherwise continue the rest of the task \
         without the removal and tell the user what you needed to delete and why. Warning: \
         {reason}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(reason: &str, extra: Value) -> Value {
        let mut request = json!({
            "subtype": "can_use_tool", "tool_name": "Bash", "tool_use_id": "toolu_1",
            "input": {"command": "rm -rf $DIR/build"}, "decision_reason": reason,
        });
        if let (Some(request), Some(extra)) = (request.as_object_mut(), extra.as_object()) {
            request.extend(extra.clone());
        }
        json!({"type": "control_request", "request_id": "ask-1", "request": request})
    }

    fn mode(subtype: &str, mode: &str) -> Value {
        json!({"type": "system", "subtype": subtype, "permissionMode": mode})
    }

    const DANGEROUS: &str = "Dangerous rm operation on critical path: $DIR/build";

    /// The setting's variable says that the proxy refuses dangerous deletes, so an agent without
    /// the proxy doesn't get it.
    #[test]
    fn tells_only_an_agent_behind_the_proxy_of_the_setting() {
        let mut command = AgentCommand {
            path: "claude-agent-acp".into(),
            args: Vec::new(),
            env: Default::default(),
            env_remove: Vec::new(),
        };
        follow_setting(&mut command, Path::new("setting.json"));
        assert!(command.env.is_empty());
        command
            .env
            .insert(REAL_CLI_VARIABLE.into(), "claude".into());
        follow_setting(&mut command, Path::new("setting.json"));
        assert_eq!(command.env[REMOVAL_CHECK_VARIABLE], "setting.json");
    }

    /// With the setting on, a dangerous delete is refused with the check's reason in Bypass
    /// permissions, one the user's own rule asks about too; everything else goes on.
    #[test]
    fn refuses_dangerous_deletes_only_where_the_server_would_allow_them() {
        let folder = tempfile::tempdir().expect("temp dir");
        let setting = folder.path().join("approve-in-bypass.json");
        let mut check = RemovalCheck::new(Some(setting.clone()));
        let dangerous = asks(DANGEROUS, json!({}));

        check.refusal(&mode("init", "bypassPermissions"));
        assert!(check.refusal(&dangerous).is_none(), "the setting is off");
        std::fs::write(&setting, "true").expect("write");
        let refused = check.refusal(&dangerous).expect("it's refused");
        assert!(refused.ends_with('\n'));
        let answer: Value = serde_json::from_str(&refused).expect("JSON");
        assert_eq!(answer["type"], "control_response");
        assert_eq!(answer["response"]["request_id"], "ask-1");
        let decision = &answer["response"]["response"];
        assert_eq!(decision["behavior"], "deny");
        assert_eq!(decision["toolUseID"], "toolu_1");
        assert!(
            decision["message"]
                .as_str()
                .is_some_and(|message| message.ends_with(DANGEROUS))
        );

        let rule = json!({"matched_ask_rule": {"source": "userSettings", "tool_name": "Bash"}});
        assert!(check.refusal(&asks(DANGEROUS, rule)).is_some());
        assert!(
            check
                .refusal(&asks("Command writes outside the project", json!({})))
                .is_none()
        );

        // In another mode the user is asked.
        check.refusal(&mode("status", "default"));
        assert!(check.refusal(&dangerous).is_none());
        // It answers a change of mode with the mode, and says nothing of it in other messages.
        check.refusal(&json!({"type": "control_response", "response": {
            "subtype": "success", "request_id": "1",
            "response": {"mode": "bypassPermissions"}}}));
        check.refusal(&json!({"type": "system", "subtype": "status", "status": "compacting"}));
        assert!(check.refusal(&dangerous).is_some());
    }

    #[test]
    fn knows_the_removal_checks_reasons() {
        for reason in [
            DANGEROUS,
            "Dangerous rmdir operation on /usr",
            "This command has a dangerous removal in a subshell",
            "This shell -c script runs rm and could not be checked",
            "A permission rule denies a command in this shell -c script",
        ] {
            assert!(is_dangerous_removal(reason), "{reason}");
        }
        for reason in ["Dangerous rmate call", "Removes a file", ""] {
            assert!(!is_dangerous_removal(reason), "{reason}");
        }
    }
}
