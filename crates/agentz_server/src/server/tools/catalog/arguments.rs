//! What every catalog call is checked against before its action builds: the tool's
//! schema ([`check_arguments`]), that it carries no secrets ([`reject_secrets`]) but asks the
//! user for them ([`asked_secrets`]), and the checked getters the areas share.

use serde_json::{Map, Value};

use super::{Failure, failure, invalid};

/// What a refused secret answers, so the agent knows what to do instead: no tool here takes
/// one, but the user is asked for it.
const ASK_INSTEAD: &str = "For a value of env, headers or add, give {\"ask\": true, \"label\": \
                           what to type} in its place, and agentZ asks the user for it in a \
                           private card. Anywhere else, leave it out and ask the user to enter \
                           it in Settings.";

/// The arguments whose values may be asked for: an environment's, headers' and
/// `agentz_account_env`'s, as their schemas say.
const ASKING_ARGUMENTS: [&str; 3] = ["env", "headers", "add"];

/// A secret a call leaves to the user, with `{"ask": true, "label": "…"}` in its place.
pub struct AskedSecret {
    /// The argument it's a value of, one of [`ASKING_ARGUMENTS`].
    pub argument: &'static str,
    /// The variable or header.
    pub name: String,
    /// What the user is to type, if the call says.
    pub label: Option<String>,
}

/// Whether a value asks the user for a secret. A label is shown and kept, so one that holds a
/// secret itself is no such value.
fn is_ask(value: &Value) -> bool {
    value.get("ask") == Some(&Value::Bool(true))
        && !value
            .get("label")
            .and_then(Value::as_str)
            .is_some_and(text_looks_secret)
}

/// The secrets the call leaves to the user.
pub fn asked_secrets(arguments: &Map<String, Value>) -> Vec<AskedSecret> {
    let mut asked = Vec::new();
    for argument in ASKING_ARGUMENTS {
        let entries = arguments.get(argument).and_then(Value::as_object);
        for (name, value) in entries.into_iter().flatten() {
            if is_ask(value) {
                asked.push(AskedSecret {
                    argument,
                    name: name.clone(),
                    label: value
                        .get("label")
                        .and_then(Value::as_str)
                        .map(|label| label.trim().to_string()),
                });
            }
        }
    }
    asked
}

/// The call with each secret it asks for in its place, as if it had been given.
pub fn with_secrets(
    arguments: &Map<String, Value>,
    secret: impl Fn(&str) -> Option<String>,
) -> Map<String, Value> {
    let mut arguments = arguments.clone();
    for argument in ASKING_ARGUMENTS {
        let entries = arguments.get_mut(argument).and_then(Value::as_object_mut);
        for (name, value) in entries.into_iter().flatten() {
            if is_ask(value)
                && let Some(secret) = secret(name)
            {
                *value = Value::String(secret);
            }
        }
    }
    arguments
}

/// The refusal of the argument or entry `name`, whose value is never repeated.
fn secret_refused(name: &str) -> Failure {
    failure(
        "capability_denied",
        format!(
            "{name} is or holds what looks like a secret, which these tools don't take. \
             {ASK_INSTEAD}"
        ),
    )
}

/// Refuses a call that holds what looks like a secret, or asks for one where none can be put:
/// `{ask: true}` outside [`ASKING_ARGUMENTS`], a secret-named field's literal — even a short one, headers included — a known key
/// prefix in any string, arrays and URLs included, a URL's credentials or a key-like query
/// parameter, or a long key-like value under `env`/`headers`-like maps. Ordinary paths,
/// setting keys, account and machine ids pass.
pub fn reject_secrets(arguments: &Map<String, Value>) -> Result<(), Failure> {
    /// Inside `env`, `headers` and the like (`add` is `agentz_account_env`'s), where values are
    /// what they say they are.
    fn is_secret_map(key: &str) -> bool {
        matches!(
            key.to_lowercase().as_str(),
            "env"
                | "add"
                | "environment"
                | "headers"
                | "variables"
                | "secrets"
                | "credentials"
                | "auth"
        )
    }
    /// A string under `key`, which may be a secret-named field (an array's elements share
    /// their field's name).
    fn text_is_secret(key: &str, text: &str, in_secret_map: bool) -> bool {
        // A secret-named field takes no literal at all, even a short one — except `key`,
        // which names settings and targets, not a secret.
        (is_secret_named(key) && key != "key" && !text.is_empty())
            || text_looks_secret(text)
            || (in_secret_map && looks_secret(text))
            || (key.to_lowercase().contains("token") && has_key_like_part(text))
    }
    /// The name of the first field that holds one.
    fn secret_field(map: &Map<String, Value>, in_secret_map: bool) -> Option<&str> {
        map.iter().find_map(|(key, value)| {
            if key == "ask" && *value == true {
                return Some(key.as_str());
            }
            let nested = in_secret_map || is_secret_map(key);
            match value {
                Value::Object(map) if map.get("ask") == Some(&Value::Bool(true)) => {
                    Some(key.as_str())
                }
                Value::Object(map) => secret_field(map, nested),
                Value::Array(values) => values.iter().find_map(|value| match value {
                    Value::Object(map) => secret_field(map, nested),
                    Value::String(text) => {
                        text_is_secret(key, text, nested).then_some(key.as_str())
                    }
                    _ => None,
                }),
                Value::String(text) => {
                    text_is_secret(key, text, in_secret_map).then_some(key.as_str())
                }
                _ => None,
            }
        })
    }
    let mut literal = arguments.clone();
    for argument in ASKING_ARGUMENTS {
        if let Some(entries) = literal.get_mut(argument).and_then(Value::as_object_mut) {
            entries.retain(|_, value| !is_ask(value));
        }
    }
    match secret_field(&literal, false) {
        Some(name) => Err(secret_refused(name)),
        None => Ok(()),
    }
}

/// Text that holds a secret wherever it stands: a known key prefix, a bearer token, or a URL's
/// credentials.
fn text_looks_secret(text: &str) -> bool {
    has_known_prefix(text) || has_bearer_token(text) || has_url_secret(text)
}

const HIDDEN: &str = "<hidden>";

/// A command's arguments as an agent or a card may show them: of a key among them only that
/// it's there, whether it stands alone, follows a flag that names one (`--api-key …`) or the
/// name itself (`API_KEY=…`, `X-Api-Key: …`).
pub fn shown_args<'a>(args: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut shown = Vec::new();
    let mut hides_next = false;
    for arg in args {
        let is_flag = arg.starts_with('-');
        shown.push(if hides_next && !is_flag {
            HIDDEN.to_string()
        } else {
            shown_arg(arg)
        });
        hides_next = is_flag && !arg.contains(['=', ':']) && is_secret_named(arg);
    }
    shown
}

fn shown_arg(arg: &str) -> String {
    if arg.contains(char::is_whitespace) {
        return shown_words(arg);
    }
    let Some(separator) = arg.find(['=', ':']) else {
        // A long flag is made of the same characters as a key.
        return if looks_secret(arg) && !arg.starts_with('-') {
            HIDDEN.to_string()
        } else {
            arg.to_string()
        };
    };
    let (name, value) = arg.split_at(separator + 1);
    if is_secret_named(&arg[..separator]) && !value.is_empty() {
        format!("{name}{HIDDEN}")
    } else if text_looks_secret(arg) {
        HIDDEN.to_string()
    } else {
        format!("{name}{}", shown_arg(value))
    }
}

/// An argument of several words, a header or a script (`sh -c`): each as an argument is, and
/// nothing after a name with a space before its value (`Authorization: Bearer …`).
fn shown_words(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let secret_at = words.iter().position(|word| {
        word.ends_with(['=', ':']) && is_secret_named(word.trim_end_matches(['=', ':']))
    });
    let shown_until = secret_at.map_or(words.len(), |index| index + 1);
    let mut shown = shown_args(words[..shown_until].iter().copied());
    if shown_until < words.len() {
        shown.push(HIDDEN.to_string());
    }
    let shown = shown.join(" ");
    if text_looks_secret(&shown) {
        HIDDEN.to_string()
    } else if shown == words.join(" ") {
        text.to_string()
    } else {
        shown
    }
}

/// A field whose value would be a secret: tokens, secrets, passwords, credentials, and
/// `*key` names longer than `key` itself (`apiKey`, `privateKey` — never `key`, which names
/// settings and targets here).
pub fn is_secret_named(key: &str) -> bool {
    // A token's name says one (`TOKEN`, `accessToken`); `MAX_THINKING_TOKENS` is a count.
    if words(key).any(|word| word.ends_with("token")) {
        return true;
    }
    let key = key.to_lowercase();
    [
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

/// A name's words, lowercase: `CLAUDE_CODE_TOKEN` and `accessToken` alike end in `token`.
fn words(name: &str) -> impl Iterator<Item = String> {
    let mut words = vec![String::new()];
    let mut after_lowercase = false;
    for character in name.chars() {
        if !character.is_ascii_alphabetic() || (after_lowercase && character.is_ascii_uppercase()) {
            words.push(String::new());
        }
        if character.is_ascii_alphabetic()
            && let Some(word) = words.last_mut()
        {
            word.push(character.to_ascii_lowercase());
        }
        after_lowercase = character.is_ascii_lowercase();
    }
    words.into_iter().filter(|word| !word.is_empty())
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
    const WEAK: [&str; 5] = ["sk-", "xoxp-", "xoxa-", "xoxr-", "xoxs-"];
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

/// A `Bearer` followed by a key itself, rather than by what stands for one in instructions
/// (`Bearer $TOKEN`, `Bearer <token>`) or by a word (`Bearer tokens`). Keys come in any length
/// and with any punctuation (`12|…`), so whatever else has a digit counts.
fn has_bearer_token(text: &str) -> bool {
    text.match_indices("Bearer ").any(|(index, bearer)| {
        let token = text[index + bearer.len()..]
            .trim_start()
            .split(|character: char| character.is_whitespace() || "\"'`".contains(character))
            .next()
            .unwrap_or_default();
        !token.starts_with(['$', '<', '{', '%'])
            && (token.len() >= KEY_LENGTH || token.contains(|digit: char| digit.is_ascii_digit()))
    })
}

/// A list of keys: one of its parts looks like one.
fn has_key_like_part(text: &str) -> bool {
    text.split(|character: char| character.is_whitespace() || ",;:".contains(character))
        .any(looks_secret)
}

/// From how many characters on key-like text counts as a key.
const KEY_LENGTH: usize = 24;

/// Text that looks like a key: 24+ characters of key-like text.
fn looks_secret(text: &str) -> bool {
    text.len() >= KEY_LENGTH
        && text
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-.".contains(character))
}

/// A URL's secrets: credentials before its host (`scheme://user:token@host`) or a
/// credential-named query parameter (`?token=`, `&api_key=`). Checked on every URL in any
/// string — one can sit inside a path, an arg, a header value or a page of text.
fn has_url_secret(text: &str) -> bool {
    text.match_indices("://").any(|(index, separator)| {
        // The URL ends where the text around it goes on.
        let url = text[index + separator.len()..]
            .split(|character: char| character.is_whitespace() || "\"'`<>)".contains(character))
            .next()
            .unwrap_or_default();
        url_holds_secret(url)
    })
}

/// Whether `url`, without its scheme, holds one.
fn url_holds_secret(url: &str) -> bool {
    let authority = url.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return true;
    }
    let Some((_, query)) = url.split_once('?') else {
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
/// missing where the schema doesn't take it — no keys the schema doesn't declare (a `null` one
/// too), and each value's type and length, concrete objects and arrays nested as their schemas
/// say.
pub fn check_arguments(schema: &Value, arguments: &Map<String, Value>) -> Result<(), String> {
    let required = schema["required"].as_array();
    for key in required.into_iter().flatten().filter_map(Value::as_str) {
        let given = arguments
            .get(key)
            .is_some_and(|value| !value.is_null() || takes_null(&schema["properties"][key]));
        if !given {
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

/// Whether an argument takes `null`: its type lists it (`["string", "null"]`), or it declares
/// no type at all.
fn takes_null(schema: &Value) -> bool {
    match &schema["type"] {
        Value::Null => schema.is_object() && !schema["required"].is_array(),
        Value::Array(types) => types.iter().any(|kind| kind == "null"),
        _ => false,
    }
}

fn check_value(key: &str, schema: &Value, value: &Value) -> Result<(), String> {
    // Of several kinds, the one for a value like this, or the first, whose refusal then says
    // what's expected.
    if let Some(kinds) = schema["anyOf"].as_array() {
        let is_object = value.is_object();
        let kind = kinds
            .iter()
            .find(|kind| (kind["type"] == "object") == is_object)
            .or(kinds.first());
        return kind.map_or(Ok(()), |kind| check_value(key, kind, value));
    }
    if let Some(constant) = schema.get("const") {
        return if value == constant {
            Ok(())
        } else {
            Err(format!("{key} must be {constant}."))
        };
    }
    if value.is_null() && takes_null(schema) {
        return Ok(());
    }
    let kind = match &schema["type"] {
        Value::Array(types) => types
            .iter()
            .filter_map(Value::as_str)
            .find(|kind| *kind != "null"),
        kind => kind.as_str(),
    };
    match kind {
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
            if !value.is_i64() && !value.is_u64() {
                return Err(format!("{key} must be a number."));
            }
            match schema["minimum"].as_i64() {
                Some(minimum) if value.as_i64().is_some_and(|value| value < minimum) => {
                    Err(format!("{key} must be {minimum} or more."))
                }
                _ => Ok(()),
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

    /// A number the call can't go without: read as 0, a missing or negative one would act on
    /// the first thing there is.
    pub fn int(arguments: &Map<String, Value>, key: &str) -> Result<u64, Failure> {
        arguments
            .get(key)
            .and_then(Value::as_u64)
            .ok_or_else(|| invalid(format!("{key} must be a number, 0 or more.")))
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn refusal(arguments: Value) -> Option<String> {
        reject_secrets(arguments.as_object().expect("an object"))
            .err()
            .map(|failure| failure.message)
    }

    #[test]
    fn ordinary_setup_calls_pass_the_secret_check() {
        for arguments in [
            json!({"body": "curl -H \"Authorization: Bearer $TOKEN\" https://api.example.com"}),
            json!({"body": "Send `Bearer <token>`, or Bearer {token}."}),
            json!({"body": "Bearer tokens (RFC 6750): `Bearer ${TOKEN_1}` or Bearer %TOKEN_1%."}),
            json!({"body": "Run it at http://localhost:3000 and mail ops@example.com"}),
            json!({"body": "See (http://localhost:3000), then ask ops@example.com?token=no"}),
            json!({"add": {"CLAUDE_CODE_MAX_OUTPUT_TOKENS": "32000", "MAX_THINKING_TOKENS": "1"}}),
            json!({"env": {"TOKENIZERS_PARALLELISM": "false"}}),
            json!({"key": "theme_mode", "value": "dark"}),
        ] {
            assert_eq!(refusal(arguments.clone()), None, "{arguments}");
        }
    }

    #[test]
    fn a_secret_is_refused_by_the_name_of_its_argument() {
        let key = "0123456789abcdef0123456789";
        for (arguments, name) in [
            (
                json!({"body": format!("Authorization: Bearer {key}")}),
                "body",
            ),
            (
                json!({"url": format!("see https://example.com/a then https://me:{key}@b.com")}),
                "url",
            ),
            (
                json!({"args": ["https://example.com", format!("http://[::1]:80/?token={key}")]}),
                "args",
            ),
            (json!({"add": {"accessToken": key}}), "accessToken"),
            (json!({"add": {"GITHUB_TOKEN2": "short"}}), "GITHUB_TOKEN2"),
            (json!({"add": {"PGPASSWORD": "short"}}), "PGPASSWORD"),
            (
                json!({"add": {"GITHUB_TOKENS": format!("a,{key}")}}),
                "GITHUB_TOKENS",
            ),
            (
                json!({"body": "-H 'Authorization: Bearer abc123def456'"}),
                "body",
            ),
            (json!({"body": format!("Bearer 12|{key}")}), "body"),
            (json!({"add": {"GITHUB_PAT": key}}), "GITHUB_PAT"),
            (json!({"env": {"NOTE": key}}), "NOTE"),
            (json!({"server": {"env": {"API": {"ask": true}}}}), "API"),
            (json!({"token": {"ask": true}}), "token"),
            (
                json!({"env": {"API": {"ask": true, "label": format!("Bearer {key}")}}}),
                "API",
            ),
            (
                json!({"env": {"API": {"ask": true}, "GITHUB_TOKEN": "short"}}),
                "GITHUB_TOKEN",
            ),
        ] {
            let refusal = refusal(arguments).expect("a refusal");
            assert!(refusal.starts_with(&format!("{name} ")), "{refusal}");
            assert!(refusal.contains("Settings"), "{refusal}");
            assert!(!refusal.contains(key), "{refusal}");
        }
    }

    /// A secret is asked for only as a variable's or a header's value, and goes there alone.
    #[test]
    fn a_secret_is_asked_for_in_its_place() {
        let schema = super::super::definitions::tool_named("agentz_mcp_server_save")
            .expect("the tool")
            .schema
            .clone();
        let call = json!({
            "name": "docs",
            "command": "docs",
            "env": {
                "MODE": "fast",
                "DOCS_TOKEN": {"ask": true, "label": "Docs token"},
            },
        });
        let arguments = call.as_object().expect("an object");
        assert!(reject_secrets(arguments).is_ok());
        assert_eq!(check_arguments(&schema, arguments), Ok(()));
        let asked = asked_secrets(arguments);
        let [asked] = asked.as_slice() else {
            panic!("one secret");
        };
        assert_eq!((asked.argument, asked.name.as_str()), ("env", "DOCS_TOKEN"));
        assert_eq!(asked.label.as_deref(), Some("Docs token"));
        let filled = with_secrets(arguments, |name| Some(format!("{name}'s")));
        assert_eq!(
            filled["env"],
            json!({"MODE": "fast", "DOCS_TOKEN": "DOCS_TOKEN's"})
        );

        for (value, message) in [
            (json!(5), "TOKEN must be a string."),
            (json!(null), "TOKEN must be a string."),
            (json!({"ask": false}), "ask must be true."),
            (json!({"label": "Token"}), "ask is required."),
            (
                json!({"ask": true, "value": "x"}),
                "There is no argument value.",
            ),
        ] {
            let call = json!({"name": "docs", "command": "docs", "env": {"TOKEN": value}});
            assert_eq!(
                check_arguments(&schema, call.as_object().expect("an object")),
                Err(message.to_string())
            );
        }
    }

    #[test]
    fn a_commands_arguments_show_without_their_keys() {
        let key = "0123456789abcdef0123456789abcdef";
        for (args, shown) in [
            (
                vec![format!("DEVIN_API_KEY={key}"), "agent".into(), "acp".into()],
                vec!["DEVIN_API_KEY=<hidden>", "agent", "acp"],
            ),
            (vec![key.into()], vec!["<hidden>"]),
            (vec![format!("--note={key}")], vec!["--note=<hidden>"]),
            (
                vec!["--header".into(), "X-Api-Key: short".into()],
                vec!["--header", "X-Api-Key: <hidden>"],
            ),
            (
                vec!["--header=Authorization: Bearer short".into()],
                vec!["--header=Authorization: <hidden>"],
            ),
            (
                vec!["--api-key".into(), "short".into(), "--verbose".into()],
                vec!["--api-key", "<hidden>", "--verbose"],
            ),
            (
                vec!["-c".into(), "run --token short now".into()],
                vec!["-c", "run --token <hidden> now"],
            ),
        ] {
            assert_eq!(shown_args(args.iter().map(String::as_str)), shown);
        }
        let ordinary = [
            "--dangerously-skip-permissions",
            "MOCK_AGENT_VERSION=2.0.0",
            "/usr/lib/agent/server.py",
            "-c",
            "echo a  b;\necho c",
            "http://localhost:3000/mcp",
        ];
        assert_eq!(shown_args(ordinary), ordinary);
    }

    #[test]
    fn null_and_negative_numbers_follow_the_schema() {
        let schema = json!({
            "type": "object",
            "properties": {
                "color": {"type": ["string", "null"], "maxLength": 8},
                "icon": {},
                "entry": {"type": "integer", "minimum": 0},
            },
            "required": ["color", "icon", "entry"],
        });
        let check =
            |arguments: Value| check_arguments(&schema, arguments.as_object().expect("an object"));
        assert_eq!(
            check(json!({"color": null, "icon": null, "entry": 0})),
            Ok(())
        );
        assert_eq!(
            check(json!({"color": "red", "icon": 1, "entry": 2})),
            Ok(())
        );
        for (arguments, message) in [
            (json!({"icon": null, "entry": 0}), "color is required."),
            (
                json!({"color": 5, "icon": 1, "entry": 0}),
                "color must be a string.",
            ),
            (
                json!({"color": "red", "icon": 1, "entry": null}),
                "entry is required.",
            ),
            (
                json!({"color": "red", "icon": 1, "entry": -1}),
                "entry must be 0 or more.",
            ),
        ] {
            assert_eq!(check(arguments), Err(message.to_string()));
        }
    }
}
