//! Which name a pasted key gets (t3code's `detectPastedSecret`): a known vendor's key shape
//! names it as that vendor's variable, and a pasted `NAME=value` line keeps its own name and
//! only the key.

use std::sync::LazyLock;

use regex::Regex;

/// The random part's alphabet, checked so camelCase names and readable slugs don't match.
#[derive(Clone, Copy)]
enum Body {
    Alphanumeric,
    Letters,
    /// Not checked: the shape alone is distinctive.
    Any,
}

struct KeyShape {
    name: &'static str,
    /// Group 1 is the documented prefix; group 2, if any, is the random part.
    pattern: Regex,
    body: Body,
}

/// t3code's list: whole-token matches on documented prefixes and lengths only, so an unlisted
/// shape is left alone.
static KEY_SHAPES: LazyLock<Vec<KeyShape>> = LazyLock::new(|| {
    use Body::*;
    [
        ("OPENROUTER_API_KEY", r"^(sk-or-v1-)[0-9a-f]{64}$", Any),
        (
            "ANTHROPIC_API_KEY",
            r"^(sk-ant-(?:api03|admin01)-)([A-Za-z0-9_-]{93})AA$",
            Alphanumeric,
        ),
        (
            "CLAUDE_CODE_OAUTH_TOKEN",
            r"^(sk-ant-oat01-)[A-Za-z0-9_-]{80,120}$",
            Alphanumeric,
        ),
        (
            "OPENAI_API_KEY",
            r"^(sk-(?:proj|svcacct|admin)-)(?:[A-Za-z0-9_-]{74}|[A-Za-z0-9_-]{58})T3BlbkFJ(?:[A-Za-z0-9_-]{74}|[A-Za-z0-9_-]{58})$",
            Alphanumeric,
        ),
        (
            "OPENAI_API_KEY",
            r"^(sk-)[A-Za-z0-9]{20}T3BlbkFJ[A-Za-z0-9]{20}$",
            Alphanumeric,
        ),
        ("GITHUB_TOKEN", r"^(gh[pousr]_)[A-Za-z0-9]{36}$", Alphanumeric),
        (
            "GITHUB_TOKEN",
            r"^(github_pat_)[A-Za-z0-9]{22}_[A-Za-z0-9]{59}$",
            Alphanumeric,
        ),
        ("GOOGLE_API_KEY", r"^(AIza)[0-9A-Za-z_-]{35}$", Alphanumeric),
        ("GROQ_API_KEY", r"^(gsk_)[A-Za-z0-9]{52}$", Alphanumeric),
        ("XAI_API_KEY", r"^(xai-)[A-Za-z0-9]{80}$", Alphanumeric),
        ("HF_TOKEN", r"^(hf_)[A-Za-z]{34}$", Letters),
        ("PERPLEXITY_API_KEY", r"^(pplx-)[A-Za-z0-9]{48}$", Alphanumeric),
        ("REPLICATE_API_TOKEN", r"^(r8_)[A-Za-z0-9]{37}$", Alphanumeric),
        (
            "STRIPE_SECRET_KEY",
            r"^((?:sk|rk)_(?:live|test)_)[A-Za-z0-9]{24,247}$",
            Alphanumeric,
        ),
        ("NPM_TOKEN", r"^(npm_)[A-Za-z0-9]{36}$", Alphanumeric),
        ("LINEAR_API_KEY", r"^(lin_api_)[A-Za-z0-9]{40}$", Alphanumeric),
        (
            "SENDGRID_API_KEY",
            r"^(SG\.)[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}$",
            Alphanumeric,
        ),
        (
            "SLACK_TOKEN",
            r"^(xox[bp]-)\d{6,}-\d{6,}(?:-\d{6,})?-[A-Za-z0-9]{24,64}$",
            Any,
        ),
    ]
    .into_iter()
    .filter_map(|(name, pattern, body)| {
        Some(KeyShape {
            name,
            pattern: Regex::new(pattern).ok()?,
            body,
        })
    })
    .collect()
});

static ASSIGNMENT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r#"^(?:export[ \t]+)?([A-Za-z_][A-Za-z0-9_]{0,63})[ \t]*=[ \t]*["']?([^\s"'#]+)["']?(?:[ \t]*#.*)?$"#,
    )
    .ok()
});

/// Build tools ship variables with these prefixes to the browser, so a `NAME=value` line
/// using one holds a value its owner already publishes.
const PUBLIC_PREFIXES: &[&str] = &[
    "NEXT_PUBLIC_",
    "NUXT_PUBLIC_",
    "EXPO_PUBLIC_",
    "PUBLIC_",
    "VITE_",
    "REACT_APP_",
    "VUE_APP_",
    "GATSBY_",
    "STORYBOOK_",
];

/// A recognized key in what was pasted.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DetectedKey<'a> {
    /// The key alone, without a `NAME=` the paste carried.
    pub value: &'a str,
    /// The paste's own name, or the one its shape gives.
    pub name: &'a str,
}

/// The key when the whole paste is one known key shape, optionally as a single `NAME=value`.
pub(crate) fn detect_key(text: &str) -> Option<DetectedKey<'_>> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return None;
    }
    let assignment = ASSIGNMENT
        .as_ref()
        .and_then(|assignment| assignment.captures(trimmed));
    let assigned = assignment
        .as_ref()
        .and_then(|captures| captures.get(1))
        .map(|name| name.as_str());
    if assigned.is_some_and(|name| {
        let name = name.to_ascii_uppercase();
        PUBLIC_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
    }) {
        return None;
    }
    let value = assignment
        .as_ref()
        .and_then(|captures| captures.get(2))
        .map_or(trimmed, |value| value.as_str());
    let shape_name = shape_name(value)?;
    Some(DetectedKey {
        value,
        name: assigned.unwrap_or(shape_name),
    })
}

fn shape_name(value: &str) -> Option<&'static str> {
    let shape = KEY_SHAPES
        .iter()
        .find(|shape| shape.pattern.is_match(value))?;
    let captures = shape.pattern.captures(value)?;
    let prefix = captures.get(1).map_or(0, |prefix| prefix.end());
    let body = captures
        .get(2)
        .map_or(&value[prefix..], |body| body.as_str());
    let random = match shape.body {
        Body::Any => true,
        Body::Alphanumeric => looks_random(body, true),
        Body::Letters => looks_random(body, false),
    };
    random.then_some(shape.name)
}

/// Random bodies have both cases with two capitals in a row somewhere (and a digit, when the
/// alphabet has digits); camelCase names and Title-Case slugs almost never do.
fn looks_random(body: &str, has_digits: bool) -> bool {
    let bytes = body.as_bytes();
    bytes.iter().any(u8::is_ascii_lowercase)
        && bytes
            .windows(2)
            .any(|pair| pair[0].is_ascii_uppercase() && pair[1].is_ascii_uppercase())
        && (!has_digits || bytes.iter().any(u8::is_ascii_digit))
}

/// What's wrong with a name for a secret: it must work as an environment variable's name and
/// not itself look like a key (t3code's `pastedSecretNameProblem`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NameProblem {
    Invalid,
    Taken,
}

pub(crate) fn name_problem(name: &str, taken: &[String]) -> Option<NameProblem> {
    if !agentz_protocol::is_secret_name(name) || detect_key(name).is_some() {
        return Some(NameProblem::Invalid);
    }
    taken
        .iter()
        .any(|taken| taken == name)
        .then_some(NameProblem::Taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A random-looking body of `length` letters and digits.
    fn random(length: usize) -> String {
        "aB3cDE9fGh".chars().cycle().take(length).collect()
    }

    #[test]
    fn known_shapes_name_their_keys() {
        let github = format!("ghp_{}", random(36));
        assert_eq!(
            detect_key(&format!("{github}\n")),
            Some(DetectedKey {
                value: &github,
                name: "GITHUB_TOKEN"
            })
        );
        let anthropic = format!("sk-ant-api03-{}AA", random(93));
        assert_eq!(
            detect_key(&anthropic).map(|key| key.name),
            Some("ANTHROPIC_API_KEY")
        );
        let openai = format!("sk-proj-{}T3BlbkFJ{}", random(74), random(74));
        assert_eq!(
            detect_key(&openai).map(|key| key.name),
            Some("OPENAI_API_KEY")
        );
        // A `NAME=value` line keeps its name and only the key.
        let groq = format!("gsk_{}", random(52));
        assert_eq!(
            detect_key(&format!("MY_GROQ=\"{groq}\"")),
            Some(DetectedKey {
                value: &groq,
                name: "MY_GROQ"
            })
        );
        assert_eq!(detect_key(&format!("VITE_GROQ={groq}")), None);
        // Readable slugs and unknown shapes are left alone.
        assert_eq!(
            detect_key(&format!("ghp_{}", &"abcdefghij".repeat(4)[..36])),
            None
        );
        assert_eq!(detect_key("sk-proj-4f9a1c0d7e3b2a8f6c5d"), None);
        assert_eq!(detect_key(""), None);
    }

    #[test]
    fn a_name_must_be_a_variable_name() {
        let taken = vec!["GITHUB_TOKEN".to_string()];
        assert_eq!(name_problem("OPENAI_API_KEY", &taken), None);
        assert_eq!(
            name_problem("GITHUB_TOKEN", &taken),
            Some(NameProblem::Taken)
        );
        assert_eq!(name_problem("my key", &taken), Some(NameProblem::Invalid));
        assert_eq!(name_problem("1KEY", &taken), Some(NameProblem::Invalid));
        let key = format!("ghp_{}", random(36));
        assert_eq!(name_problem(&key, &taken), Some(NameProblem::Invalid));
    }
}
