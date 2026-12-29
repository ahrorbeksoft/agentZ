//! What each way to log in is called: the agents agentZ knows describe theirs by repeating
//! their names ("Use ChatGPT to authenticate"), so a table says what each one does, and which
//! is the usual one. Any other method keeps the agent's own name and description.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{LoginInput, login_input, logs_in_through_terminal};
use gpui::SharedString;
use ui::IconName;

/// A method as the login shows it.
pub(super) struct Way {
    pub name: SharedString,
    /// Its words as the card's main button.
    pub button: SharedString,
    /// What picking it does.
    pub line: Option<SharedString>,
    /// The line, unless the button says as much.
    pub button_line: Option<SharedString>,
    pub icon: IconName,
}

struct KnownWay {
    agent: &'static str,
    method: &'static str,
    /// One most people use, in the words of the card's main button.
    button: Option<&'static str>,
    name: &'static str,
    line: &'static str,
    icon: IconName,
}

const OPENS_BROWSER: &str = "Opens your browser";

/// Each agent's ways as they're listed, the usual one first.
const KNOWN_WAYS: &[KnownWay] = &[
    KnownWay {
        agent: "codex-acp",
        method: "chat-gpt",
        button: Some("Log in with ChatGPT"),
        name: "ChatGPT",
        line: OPENS_BROWSER,
        icon: IconName::ToolWeb,
    },
    KnownWay {
        agent: "codex-acp",
        method: "chat-gpt-device-code",
        button: Some("Log in with ChatGPT"),
        name: "ChatGPT with a code",
        line: "Enter a short code on any device",
        icon: IconName::Hash,
    },
    KnownWay {
        agent: "codex-acp",
        method: "api-key",
        button: None,
        name: "API key",
        line: "Pay per use with your OpenAI key",
        icon: IconName::Key,
    },
    KnownWay {
        agent: "codex-acp",
        method: "gateway",
        button: None,
        name: "Custom model gateway",
        line: "Your own address for the models",
        icon: IconName::Server,
    },
    KnownWay {
        agent: "claude-acp",
        method: "claude-ai-login",
        button: Some("Log in with Claude"),
        name: "Claude subscription",
        line: OPENS_BROWSER,
        icon: IconName::ToolWeb,
    },
    KnownWay {
        agent: "claude-acp",
        method: "claude-login",
        button: Some("Log in with Claude"),
        name: "Claude subscription",
        line: OPENS_BROWSER,
        icon: IconName::ToolWeb,
    },
    KnownWay {
        agent: "claude-acp",
        method: "console-login",
        button: None,
        name: "Anthropic Console",
        line: "Pay per use, billed by Anthropic",
        icon: IconName::Coins,
    },
    KnownWay {
        agent: "claude-acp",
        method: "gateway",
        button: None,
        name: "Custom model gateway",
        line: "Your own address for the models",
        icon: IconName::Server,
    },
    KnownWay {
        agent: "antigravity-acp",
        method: "oauth-personal",
        button: Some("Log in with Google"),
        name: "Google",
        line: OPENS_BROWSER,
        icon: IconName::ToolWeb,
    },
    KnownWay {
        agent: "devin",
        method: "devin-browser",
        button: Some("Log in with your browser"),
        name: "Browser",
        line: OPENS_BROWSER,
        icon: IconName::ToolWeb,
    },
];

fn known(agent: Option<&AgentId>, method: &acp::AuthMethod) -> Option<(usize, &'static KnownWay)> {
    let agent = agent?;
    KNOWN_WAYS
        .iter()
        .enumerate()
        .find(|(_, way)| way.agent == agent.0.as_ref() && way.method == method.id().0.as_ref())
}

impl Way {
    pub(super) fn of(
        agent: Option<&AgentId>,
        method: &acp::AuthMethod,
        agent_name: &SharedString,
    ) -> Self {
        if let Some((_, way)) = known(agent, method) {
            let line = SharedString::from(way.line);
            let button_says_it = way.button.is_some_and(|button| button.contains("browser"));
            return Self {
                name: way.name.into(),
                button: way.button.unwrap_or(way.name).into(),
                button_line: (!button_says_it).then(|| line.clone()),
                line: Some(line),
                icon: way.icon,
            };
        }
        // Antigravity's login for companies, whose id isn't documented.
        if agent.is_some_and(|agent| agent.0.as_ref() == "antigravity-acp")
            && method.name().contains("Enterprise")
        {
            let line = Some(SharedString::from("Your company's Google Cloud"));
            return Self {
                name: "Gemini Enterprise".into(),
                button: "Log in with Gemini Enterprise".into(),
                button_line: line.clone(),
                line,
                icon: IconName::Cloud,
            };
        }
        let line = method_description(method, agent_name).map(SharedString::from);
        Self {
            name: method.name().to_string().into(),
            button: method.name().to_string().into(),
            button_line: line.clone(),
            line,
            icon: method_icon(method),
        }
    }
}

/// The methods as the login lists them: the usual one, which its main button is for, then the
/// others. For an agent with none in the table, that's the first that asks for nothing outside
/// a terminal, else the first in one, else the first.
pub(super) fn by_use(
    agent: Option<&AgentId>,
    methods: &[acp::AuthMethod],
) -> Option<(acp::AuthMethod, Vec<acp::AuthMethod>)> {
    let place = |method: &acp::AuthMethod| known(agent, method).map_or(usize::MAX, |(ix, _)| ix);
    let mut methods = methods.to_vec();
    methods.sort_by_key(place);
    let position = |is_usual: &dyn Fn(&acp::AuthMethod) -> bool| methods.iter().position(is_usual);
    let usual =
        position(&|method| known(agent, method).is_some_and(|(_, way)| way.button.is_some()))
            .or_else(|| {
                position(&|method| {
                    login_input(method) == LoginInput::Nothing && !logs_in_through_terminal(method)
                })
            })
            .or_else(|| position(&|method| logs_in_through_terminal(method)))
            .unwrap_or_default();
    if methods.is_empty() {
        return None;
    }
    let usual = methods.remove(usual);
    Some((usual, methods))
}

/// A method's icon by how it logs in: a browser, a key, a gateway, or a terminal.
fn method_icon(method: &acp::AuthMethod) -> IconName {
    if logs_in_through_terminal(method) {
        return IconName::Terminal;
    }
    match login_input(method) {
        LoginInput::Nothing => IconName::ToolWeb,
        LoginInput::ApiKey => IconName::Key,
        LoginInput::Gateway => IconName::Server,
    }
}

/// The agent's description of the method, or what a terminal method does when it gives none.
pub(super) fn method_description(
    method: &acp::AuthMethod,
    agent_name: &SharedString,
) -> Option<String> {
    if let Some(description) = method.description().filter(|text| !text.trim().is_empty()) {
        return Some(description.to_string());
    }
    logs_in_through_terminal(method)
        .then(|| format!("Runs {agent_name}'s login in a terminal where it runs."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn method(id: &str) -> acp::AuthMethod {
        acp::AuthMethod::Agent(acp::AuthMethodAgent::new(id.to_string(), id.to_string()))
    }

    fn listed(agent: &str, ids: &[&str]) -> Vec<String> {
        let methods: Vec<_> = ids.iter().map(|id| method(id)).collect();
        let (usual, others) =
            by_use(Some(&AgentId::new(agent.to_string())), &methods).expect("methods");
        std::iter::once(usual)
            .chain(others)
            .map(|method| method.id().0.to_string())
            .collect()
    }

    /// Codex lists its API key first, and leaves its browser login out where there's no
    /// browser, so the code is the usual way there.
    #[test]
    fn the_usual_way_comes_first() {
        assert_eq!(
            listed(
                "codex-acp",
                &["api-key", "gateway", "chat-gpt-device-code", "chat-gpt"]
            ),
            ["chat-gpt", "chat-gpt-device-code", "api-key", "gateway"]
        );
        assert_eq!(
            listed("codex-acp", &["api-key", "chat-gpt-device-code"]),
            ["chat-gpt-device-code", "api-key"]
        );
        assert!(by_use(None, &[]).is_none());
    }

    /// An agent agentZ doesn't know: what asks for nothing comes before a key and a terminal.
    #[test]
    fn an_unknown_agents_usual_way_asks_for_nothing() {
        let key = acp::AuthMethod::Agent(acp::AuthMethodAgent::new("key", "Key").meta(
            acp::Meta::from_iter([("api-key".to_string(), serde_json::json!({}))]),
        ));
        let (usual, others) = by_use(None, &[key.clone(), method("browser")]).expect("the methods");
        assert_eq!(usual.id().0.as_ref(), "browser");
        assert_eq!(others, std::slice::from_ref(&key));
        let (usual, _) = by_use(None, &[key]).expect("the only one");
        assert_eq!(usual.id().0.as_ref(), "key");
    }
}
