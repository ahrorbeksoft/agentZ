//! A secret an agent asks the user for with `agentz_secret_request` (design/secrets), after t3code's
//! secret requests: the card in the thread, what the user answers, and what's kept of it.
//!
//! None of it ever holds the value. It goes once from the card to the thread's server in a
//! [`SecretValue`], which writes it to a private file and forgets it; the request keeps only
//! the file's path. One a setting asks for ([`SecretSetting`]) goes into that setting instead,
//! and the request keeps only what the setting is.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use serde::{Deserialize, Serialize};

/// A request for one or more secrets, on its thread's state ([`super::ThreadState::secret_requests`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SecretRequest {
    /// The thread's own id for it, to answer with.
    pub id: u64,
    /// The agent's tool call that asks, when it reported one: its row hides while the card
    /// shows, as a question's does.
    #[serde(default)]
    pub tool_call_id: Option<acp::ToolCallId>,
    /// The card's title, such as "GitHub webhook secret".
    pub label: String,
    /// What it's for and where to get it.
    pub reason: String,
    /// The sign-in or setup page, checked to be http or https.
    #[serde(default)]
    pub url: Option<String>,
    /// The single field's placeholder.
    #[serde(default)]
    pub placeholder: Option<String>,
    /// The values asked for, one field each; empty for a single value.
    #[serde(default)]
    pub fields: Vec<SecretField>,
    pub status: SecretStatus,
    pub asked_at: SystemTime,
    #[serde(default)]
    pub answered_at: Option<SystemTime>,
    /// The files the values went to, by field name (`""` for a single value), once saved.
    #[serde(default)]
    pub files: Vec<(String, PathBuf)>,
    /// The setting the values go into, in place of files: one a catalog tool asked for.
    #[serde(default)]
    pub setting: Option<SecretSetting>,
}

/// A change to a setting that waits for the secrets it left to the user
/// (`design/agent-control-everything`, topic 16 A). It holds no secret, so it's kept with the
/// request and any server, one started since included, can make the change once they're typed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SecretSetting {
    /// The catalog tool that makes the change.
    pub tool: String,
    /// The tool's arguments, with `{"ask": true}` still in each secret's place.
    pub arguments: serde_json::Value,
    /// Whether what the call changes was there as it asked, rather than new: once that's no
    /// longer so, the change isn't the one the agent asked for.
    pub changes_existing: bool,
    /// Where the values are kept, as Settings names it: "Settings › MCP Servers".
    pub kept_in: String,
    /// An answer couldn't be saved, which a decline then says to the agent.
    #[serde(default)]
    pub failed: bool,
    /// What the tool answered once the change was made.
    #[serde(default)]
    pub result: Option<serde_json::Value>,
}

impl SecretRequest {
    /// Whether `other` asks the user for the very same thing, all its card says included.
    pub fn asks_the_same(&self, other: &Self) -> bool {
        let same_setting = match (&self.setting, &other.setting) {
            (None, None) => true,
            (Some(setting), Some(other)) => {
                setting.tool == other.tool
                    && setting.arguments == other.arguments
                    && setting.changes_existing == other.changes_existing
            }
            _ => false,
        };
        same_setting
            && self.label == other.label
            && self.reason == other.reason
            && self.url == other.url
            && self.fields == other.fields
    }

    /// Whether the user answered but nothing was saved, as what the setting was for had
    /// changed by then.
    pub fn lost_its_setting(&self) -> bool {
        self.setting.is_some()
            && self.status == SecretStatus::Cancelled
            && self.answered_at.is_some()
    }

    pub fn is_pending(&self) -> bool {
        self.status == SecretStatus::Pending
    }

    /// The page to get it from: the request's `url`, or else the one http(s) link in its
    /// reason (design/secrets topic 3 A). A setting's reason names the address it's for, which
    /// isn't where to get the secret.
    pub fn page(&self) -> Option<&str> {
        if self.setting.is_some() {
            return None;
        }
        if let Some(url) = &self.url {
            return Some(url);
        }
        let mut links = self
            .reason
            .split(|character: char| character.is_whitespace() || "<>()[]\"'".contains(character))
            .map(|word| word.trim_end_matches(['.', ',', ';', ':', '!', '?']))
            .filter(|word| is_web_address(word));
        let link = links.next()?;
        links.next().is_none().then_some(link)
    }
}

/// Whether the text is an http or https address, the only pages a card opens.
pub fn is_web_address(text: &str) -> bool {
    url::Url::parse(text).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|h| !h.is_empty())
    })
}

/// One of several values a request asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretField {
    /// Its key in the tool's result (`files`).
    pub name: String,
    pub label: String,
    #[serde(default)]
    pub placeholder: Option<String>,
    /// Masked as it's typed; `false` for a value that isn't secret, such as an email.
    pub secret: bool,
}

/// Where a request stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SecretStatus {
    /// The card waits for the user, for as long as it takes: it outlives the call that asked.
    Pending,
    /// The values are in their files until `deleted_at`.
    Saved {
        deleted_at: SystemTime,
    },
    /// The values are in the request's setting ([`SecretSetting`]).
    Set,
    Declined,
    /// The user stopped the turn that asked, or its thread went, before an answer. Older
    /// transcripts also name a card whose time was up.
    #[serde(alias = "TimedOut")]
    Cancelled,
    /// Its files were deleted: their time was up, the user deleted them, or the thread was
    /// archived.
    Deleted,
}

/// The user's answer to a request ([`crate::Request::AnswerSecretRequest`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SecretAnswer {
    /// The values by field name (`""` for a single value).
    Save {
        values: BTreeMap<String, SecretValue>,
    },
    Decline,
}

/// A value the user typed into a secret card. It never prints, so an error that formats a
/// request with `{:?}` can't show it, and its memory is wiped once it's dropped.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretValue(String);

impl SecretValue {
    pub fn new(value: String) -> Self {
        Self(value)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    /// `text` without the blanks around it that copying brings along. One of several lines
    /// keeps the line break at its end: OpenSSH refuses a private key without it.
    pub fn trimmed(text: &str) -> &str {
        let value = text.trim();
        if !value.contains('\n') {
            return value;
        }
        let text = text.trim_start();
        match text[value.len()..].starts_with('\n') {
            true => &text[..value.len() + 1],
            false => value,
        }
    }
}

impl std::fmt::Debug for SecretValue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("(hidden)")
    }
}

impl Drop for SecretValue {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.0);
    }
}

/// The only errors answering a secret request gives, as t3code's: none repeats what was
/// typed. The app shows these, and [`SECRET_ANSWER_FAILED`] for anything else.
pub const SECRET_REQUEST_GONE: &str = "This secret request no longer exists.";
pub const SECRET_REQUEST_ANSWERED: &str = "This secret request was already answered.";
pub const SECRET_REQUEST_ENDED: &str =
    "The agent that asked has stopped, so this secret can't be used.";
pub const SECRET_NOT_STORED: &str = "Could not store the secret.";
pub const SECRET_SETTING_NOT_SAVED: &str =
    "The setting could not be saved with this, so nothing was kept.";
pub const SECRET_SETTING_GONE: &str =
    "What this secret was for has changed since, so nothing was saved.";
pub const SECRET_ANSWER_FAILED: &str = "Could not answer the request. Try again.";

/// What the app shows when answering failed: the server's message if it's one of the known
/// ones, never anything else.
pub fn secret_answer_error(message: &str) -> &'static str {
    [
        SECRET_REQUEST_GONE,
        SECRET_REQUEST_ANSWERED,
        SECRET_REQUEST_ENDED,
        SECRET_NOT_STORED,
        SECRET_SETTING_NOT_SAVED,
        SECRET_SETTING_GONE,
    ]
    .into_iter()
    .find(|known| message.contains(known))
    .unwrap_or(SECRET_ANSWER_FAILED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_value_never_prints() {
        let answer = SecretAnswer::Save {
            values: BTreeMap::from([("".to_string(), SecretValue::new("hunter2".into()))]),
        };
        assert!(!format!("{answer:?}").contains("hunter2"));
        assert!(format!("{answer:?}").contains("(hidden)"));
    }

    #[test]
    fn the_page_is_the_url_or_the_one_link_in_the_reason() {
        let mut request = SecretRequest {
            id: 1,
            tool_call_id: None,
            label: "Token".into(),
            reason: "Make one at https://dash.cloudflare.com/profile/api-tokens.".into(),
            url: None,
            placeholder: None,
            fields: Vec::new(),
            status: SecretStatus::Pending,
            asked_at: SystemTime::UNIX_EPOCH,
            answered_at: None,
            files: Vec::new(),
            setting: None,
        };
        assert_eq!(
            request.page(),
            Some("https://dash.cloudflare.com/profile/api-tokens")
        );
        request.reason = "See https://a.example and https://b.example".into();
        assert_eq!(request.page(), None);
        request.reason = "javascript:alert(1)".into();
        assert_eq!(request.page(), None);
        request.url = Some("https://github.com/settings/tokens".into());
        assert_eq!(request.page(), Some("https://github.com/settings/tokens"));
    }

    /// A transcript kept while cards had a time limit still loads.
    #[test]
    fn a_timed_out_request_loads_as_ended() {
        assert_eq!(
            serde_json::from_str::<SecretStatus>("\"TimedOut\"").expect("known"),
            SecretStatus::Cancelled
        );
    }

    #[test]
    fn answer_errors_never_repeat_the_message() {
        assert_eq!(
            secret_answer_error("failed: Could not store the secret."),
            SECRET_NOT_STORED
        );
        assert_eq!(secret_answer_error("hunter2"), SECRET_ANSWER_FAILED);
    }
}
