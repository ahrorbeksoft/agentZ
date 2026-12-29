//! What every catalog call is checked against before its action builds: the tool's
//! schema ([`check_arguments`]), that it carries no secrets ([`reject_secrets`]), and the
//! checked getters the areas share.

use serde_json::{Map, Value};

use super::{Failure, failure, invalid};

/// Refuses a call that asks for a secret in place or holds what looks like one: `{ask: true}`
/// anywhere (the key-card seam the Secrets build answers), a secret-named field's literal —
/// even a short one, headers included — a known key prefix in any string, arrays and URLs
/// included, a URL's credentials or a key-like query parameter, or a long key-like value
/// under `env`/`headers`-like maps. Ordinary paths, setting keys, account and machine ids
/// pass.
pub fn reject_secrets(arguments: &Map<String, Value>) -> Result<(), Failure> {
    const KEY_CARD: &str = "Ask for it with a key card; don't pass secrets.";
    /// Inside `env`, `headers` and the like, where values are what they say they are.
    fn is_secret_map(key: &str) -> bool {
        matches!(
            key.to_lowercase().as_str(),
            "env" | "environment" | "headers" | "variables" | "secrets" | "credentials" | "auth"
        )
    }
    /// A string under `key`, which may be a secret-named field (an array's elements share
    /// their field's name).
    fn text_is_secret(key: &str, text: &str, in_secret_map: bool) -> bool {
        // A secret-named field takes no literal at all, even a short one — except `key`,
        // which names settings and targets, not a secret.
        (is_secret_named(key) && key != "key" && !text.is_empty())
            || has_known_prefix(text)
            || has_url_secret(text)
            || (in_secret_map && looks_secret(text))
    }
    fn has_secret(map: &Map<String, Value>, in_secret_map: bool) -> bool {
        map.iter().any(|(key, value)| {
            if key == "ask" && *value == true {
                return true;
            }
            let nested = in_secret_map || is_secret_map(key);
            match value {
                Value::Object(map) => has_secret(map, nested),
                Value::Array(values) => values.iter().any(|value| match value {
                    Value::Object(map) => has_secret(map, nested),
                    Value::String(text) => text_is_secret(key, text, nested),
                    _ => false,
                }),
                Value::String(text) => text_is_secret(key, text, in_secret_map),
                _ => false,
            }
        })
    }
    if has_secret(arguments, false) {
        Err(failure("capability_denied", KEY_CARD))
    } else {
        Ok(())
    }
}

/// A field whose value would be a secret: tokens, secrets, passwords, credentials, and
/// `*key` names longer than `key` itself (`apiKey`, `privateKey` — never `key`, which names
/// settings and targets here).
pub fn is_secret_named(key: &str) -> bool {
    let key = key.to_lowercase();
    [
        "token",
        "secret",
        "password",
        "authorization",
        "credential",
        "apikey",
        "api_key",
    ]
    .iter()
    .any(|name| key.contains(name))
        || (key.ends_with("key") && key.len() > 3)
        || key.ends_with("_key")
}

/// A known token prefix anywhere in the text — a URL's credentials or query included: the
/// prefix at the string's start or after a character that can't be part of a longer word.
fn has_known_prefix(text: &str) -> bool {
    const STRONG: [&str; 7] = [
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "github_pat_",
        "xoxb-",
        "sntrys_",
    ];
    if STRONG.iter().any(|prefix| text.contains(prefix)) {
        return true;
    }
    const WEAK: [&str; 6] = ["sk-", "xoxp-", "xoxa-", "xoxr-", "xoxs-", "Bearer "];
    WEAK.iter().any(|prefix| {
        text.match_indices(prefix).any(|(index, _)| {
            index == 0
                || text[..index]
                    .chars()
                    .next_back()
                    .is_some_and(|before| !before.is_ascii_alphanumeric())
        })
    })
}

/// Text that looks like a key: 24+ characters of key-like text.
fn looks_secret(text: &str) -> bool {
    text.len() >= 24
        && text
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-.".contains(character))
}

/// A URL's secrets: credentials before its host (`scheme://user:token@host`) or a
/// credential-named query parameter (`?token=`, `&api_key=`). Checked on any string — a
/// URL can sit inside a path, an arg or a header value.
fn has_url_secret(text: &str) -> bool {
    let Some(rest) = text.split("://").nth(1) else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return true;
    }
    let Some((_, query)) = rest.split_once('?') else {
        return false;
    };
    query.split('&').any(|pair| {
        let name = pair.split('=').next().unwrap_or_default().to_lowercase();
        matches!(
            name.as_str(),
            "key"
                | "api_key"
                | "apikey"
                | "token"
                | "access_token"
                | "auth_token"
                | "secret"
                | "client_secret"
                | "password"
                | "credential"
                | "credentials"
                | "auth"
                | "signature"
                | "sig"
                | "private_key"
                | "session_token"
        )
    })
}

/// Checks the call against the tool's schema: the keys `required` names — `null` counts as
/// missing — no keys the schema doesn't declare (a `null` one too), and each value's type
/// and length, concrete objects and arrays nested as their schemas say.
pub fn check_arguments(schema: &Value, arguments: &Map<String, Value>) -> Result<(), String> {
    let required = schema["required"].as_array();
    for key in required.into_iter().flatten().filter_map(Value::as_str) {
        if arguments.get(key).is_none_or(Value::is_null) {
            return Err(format!("{key} is required."));
        }
    }
    let empty = Map::new();
    let properties = schema["properties"].as_object().unwrap_or(&empty);
    for (key, value) in arguments {
        let Some(property) = properties.get(key) else {
            return Err(format!("There is no argument {key}."));
        };
        check_value(key, property, value)?;
    }
    Ok(())
}

fn check_value(key: &str, schema: &Value, value: &Value) -> Result<(), String> {
    // A declared argument may take null when its schema allows no type check on it.
    if value.is_null() && !schema["required"].is_array() && schema["type"].is_null() {
        return Ok(());
    }
    match schema["type"].as_str() {
        Some("string") => {
            let Some(text) = value.as_str() else {
                return Err(format!("{key} must be a string."));
            };
            if let Some(max) = schema["maxLength"].as_u64()
                && text.chars().count() > max as usize
            {
                return Err(format!("{key} is over {max} characters long."));
            }
            if let Some(pattern) = schema["pattern"].as_str()
                && !regex::Regex::new(pattern).is_ok_and(|pattern| pattern.is_match(text))
            {
                return Err(format!("{key} doesn't match its pattern."));
            }
            if let Some(choices) = schema["enum"].as_array()
                && !choices.iter().any(|choice| choice.as_str() == Some(text))
            {
                return Err(format!("{key} isn't one of its choices."));
            }
            if text.trim().is_empty() {
                return Err(format!("{key} can't be empty."));
            }
            Ok(())
        }
        Some("boolean") => {
            if value.is_boolean() {
                Ok(())
            } else {
                Err(format!("{key} must be true or false."))
            }
        }
        Some("integer") => {
            if value.is_i64() || value.is_u64() {
                Ok(())
            } else {
                Err(format!("{key} must be a number."))
            }
        }
        Some("number") => {
            if value.is_number() {
                Ok(())
            } else {
                Err(format!("{key} must be a number."))
            }
        }
        Some("object") => match value.as_object() {
            Some(value) => {
                let free_form = schema["additionalProperties"].is_object();
                if free_form {
                    // A map like env/headers: any name, each value as declared.
                    for (inner, value) in value {
                        check_value(inner, &schema["additionalProperties"], value)?;
                    }
                    Ok(())
                } else {
                    check_arguments(schema, value)
                }
            }
            None => Err(format!("{key} must be an object.")),
        },
        Some("array") => {
            let Some(values) = value.as_array() else {
                return Err(format!("{key} must be an array."));
            };
            if let Some(item_schema) = schema["items"].as_object() {
                for (index, value) in values.iter().enumerate() {
                    check_value(
                        &format!("{key}[{index}]"),
                        &Value::Object(item_schema.clone()),
                        value,
                    )?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Checked argument getters the areas share. [`check_arguments`] has already refused
/// unknown keys and wrong types, so these stay lenient; the lookups they feed say what
/// wasn't found.
pub mod arg {
    use serde_json::{Map, Value};

    use agentz_protocol::accounts::AccountId;
    use projects::ThreadId;

    use super::{Failure, invalid};

    pub fn text(arguments: &Map<String, Value>, key: &str) -> String {
        arguments
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    pub fn opt_text(arguments: &Map<String, Value>, key: &str) -> Option<String> {
        arguments
            .get(key)
            .filter(|value| !value.is_null())
            .map(|value| arg_text_lossy(value))
    }

    fn arg_text_lossy(value: &Value) -> String {
        match value {
            Value::String(text) => text.clone(),
            value => value.to_string(),
        }
    }

    /// Whether `key` is present at all — `null` counts as given where the schema permits.
    pub fn has(arguments: &Map<String, Value>, key: &str) -> bool {
        arguments.contains_key(key)
    }

    pub fn int(arguments: &Map<String, Value>, key: &str) -> u64 {
        arguments.get(key).and_then(Value::as_u64).unwrap_or(0)
    }

    pub fn opt_int(arguments: &Map<String, Value>, key: &str) -> Option<u64> {
        arguments
            .get(key)
            .filter(|value| !value.is_null())
            .and_then(Value::as_u64)
    }

    /// Where a list's page starts and how many rows it has at most, from `cursor` and `limit`.
    pub fn page(arguments: &Map<String, Value>) -> (usize, usize) {
        let limit = opt_int(arguments, "limit").unwrap_or(crate::server::tools::DEFAULT_LIST_LIMIT);
        let cursor = opt_int(arguments, "cursor").unwrap_or(0);
        (cursor as usize, limit.clamp(1, 100) as usize)
    }

    pub fn boolean(arguments: &Map<String, Value>, key: &str) -> bool {
        arguments.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn account(
        arguments: &Map<String, Value>,
        key: &str,
    ) -> Result<Option<AccountId>, Failure> {
        match arguments.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_u64()
                .map(|id| Some(AccountId(id)))
                .ok_or_else(|| invalid(format!("{key} must be an account's number."))),
        }
    }

    pub fn thread(arguments: &Map<String, Value>, key: &str) -> Result<ThreadId, Failure> {
        match arguments.get(key) {
            None | Some(Value::Null) => Err(invalid(format!("{key} names the thread."))),
            Some(value) => value
                .as_u64()
                .map(|number| ThreadId(number))
                .ok_or_else(|| invalid(format!("{key} must be a thread's number."))),
        }
    }
}
