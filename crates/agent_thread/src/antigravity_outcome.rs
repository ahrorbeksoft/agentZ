//! Detects silent turn failures in Google Antigravity (`agy acp`), ported from `t3code`'s
//! `AntigravityTurnOutcome.ts`.
//!
//! Antigravity reports upstream API failures (such as HTTP 403 `VALIDATION_REQUIRED` with a
//! Google verification URL, quota exhaustion, or a broken thinking signature) by emitting a
//! stub assistant message like `"⚠ Verification Required"` and ending the prompt with
//! `StopReason::EndTurn`. Its native SQLite session log records an `ERROR_MESSAGE` step
//! (`step_type == 17`) at the end of the turn, so we capture the cursor before sending a prompt
//! and inspect only steps added during that prompt, read-only, rejecting symlinks.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use agent_client_protocol::v1::schema as acp;
use regex::Regex;
use rusqlite::{Connection, OpenFlags};
use url::Url;

/// `CORTEX_STEP_TYPE_ERROR_MESSAGE` in Antigravity's native trajectory DB.
const ERROR_STEP_TYPE: i64 = 17;
/// `CORTEX_STEP_TYPE_PLANNER_RESPONSE` in Antigravity's native trajectory DB.
const PLANNER_RESPONSE_STEP_TYPE: i64 = 15;
/// The harness error text leads the payload; a Go stack trace follows it.
const MAX_ERROR_PAYLOAD_BYTES: i64 = 16_384;
/// Maximum accepted length for a Google verification URL.
const MAX_VERIFICATION_URL_LEN: usize = 4_096;

/// Subdirectories under `GEMINI_HOME` where Antigravity CLI / ACP stores session DBs.
const CONVERSATION_DIRS: &[&str] = &["antigravity-cli", "antigravity-acp"];

const NETWORK_ISSUE_BANNER: &str =
    "There was a network issue connecting to the server, please try again.";

static API_ERROR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)Error (\d{3}), Message: (.+?), Status: ([A-Z_]+|\d{3}[^,\n]*)")
        .expect("static API_ERROR_RE regex")
});
static STATUS_ERROR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[^A-Z_])([A-Z_]+) \(code (\d{3})\): ([^\x00-\x1f\x7f]+)")
        .expect("static STATUS_ERROR_RE regex")
});
static QUOTA_EXHAUSTED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\breason"?\s*:\s*"?QUOTA_EXHAUSTED\b"#).expect("static QUOTA_EXHAUSTED_RE regex")
});
static INVALID_THINKING_SIGNATURE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\bmessages\.\d+\.content\.\d+(?:\.thinking\.signature: Field required|: Invalid `signature` in `thinking` block)",
    )
    .expect("static INVALID_THINKING_SIGNATURE_RE regex")
});
static STREAM_IDLE_TIMEOUT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\brequest failed: stream idle timeout\b")
        .expect("static STREAM_IDLE_TIMEOUT_RE regex")
});
static TRANSPORT_ERROR_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"\b(?:stream reading error|request failed: (?:Post|Get) "https?://[^"\n]{1,512}"): [^\n]{0,256}(?:unexpected EOF|EOF|connection reset by peer|broken pipe|network is unreachable|no such host|TLS handshake timeout|i/o timeout|context deadline exceeded|connection refused|use of closed network connection)"#,
    )
    .expect("static TRANSPORT_ERROR_LINE_RE regex")
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AntigravityTurnFailure {
    pub message: String,
    pub verification_url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileIdentity {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
}

#[derive(Clone, Debug)]
struct CandidateBaseline {
    dir: &'static str,
    identity: Option<FileIdentity>,
    start_index: i64,
}

#[derive(Clone, Debug)]
pub(crate) struct AntigravityOutcomeWatcher {
    gemini_home: Option<PathBuf>,
    session_id: String,
    baselines: Vec<CandidateBaseline>,
}

#[derive(Debug)]
struct LastStep {
    step_type: i64,
    payload: Vec<u8>,
}

impl AntigravityOutcomeWatcher {
    /// Builds a watcher for an Antigravity session before a prompt is sent.
    /// Does not perform disk I/O yet; call [`Self::capture_baseline`] on a blocking thread right
    /// before sending `session/prompt`.
    pub(crate) fn new(gemini_home: Option<PathBuf>, session_id: &str) -> Self {
        Self {
            gemini_home,
            session_id: session_id.to_string(),
            baselines: Vec::new(),
        }
    }

    pub(crate) fn from_command(command: Option<&registry::AgentCommand>, session_id: &str) -> Self {
        let gemini_home = command
            .and_then(|command| command.env.get("GEMINI_HOME"))
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                command
                    .and_then(|command| command.env.get("HOME"))
                    .filter(|value| !value.is_empty())
                    .map(|home| PathBuf::from(home).join(".gemini"))
            })
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".gemini")));
        Self::new(gemini_home, session_id)
    }

    /// Snapshots `max(idx)` in this session's native Antigravity SQLite DB(s), if present.
    pub(crate) fn capture_baseline(&mut self) {
        self.baselines.clear();
        if !is_safe_session_id(&self.session_id) {
            return;
        }
        let Some(gemini_home) = &self.gemini_home else {
            return;
        };
        let filename = format!("{}.db", self.session_id);
        for &dir in CONVERSATION_DIRS {
            let Some(conversations_dir) =
                safe_managed_path(gemini_home, &[dir, "conversations"], false)
            else {
                continue;
            };
            let db_path = conversations_dir.join(&filename);
            match std::fs::symlink_metadata(&db_path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    self.baselines.push(CandidateBaseline {
                        dir,
                        identity: None,
                        start_index: -1,
                    });
                }
                Ok(meta) if meta.file_type().is_file() => {
                    if let Some(start_index) = read_last_step_index(&db_path) {
                        self.baselines.push(CandidateBaseline {
                            dir,
                            identity: file_identity(&meta),
                            start_index,
                        });
                    }
                }
                // Symlink, directory, or unreadable: ignore this candidate safely.
                _ => {}
            }
        }
    }

    /// Inspects steps added since [`Self::capture_baseline`] and returns a structured failure if
    /// Antigravity ended the turn with an error step (or typed `Refusal`).
    pub(crate) fn check(&self, stop_reason: acp::StopReason) -> Option<AntigravityTurnFailure> {
        let mut last_step = None;
        if let Some(gemini_home) = &self.gemini_home
            && is_safe_session_id(&self.session_id)
        {
            let filename = format!("{}.db", self.session_id);
            for baseline in &self.baselines {
                let Some(db_path) = safe_managed_path(
                    gemini_home,
                    &[baseline.dir, "conversations", &filename],
                    true,
                ) else {
                    continue;
                };
                let Ok(meta) = std::fs::symlink_metadata(&db_path) else {
                    continue;
                };
                if !meta.file_type().is_file() {
                    continue;
                }
                if let Some(before_id) = baseline.identity
                    && file_identity(&meta) != Some(before_id)
                {
                    continue;
                }
                if let Some(step) = read_last_step_after(&db_path, baseline.start_index) {
                    last_step = Some(step);
                    break;
                }
            }
        }
        classify_turn_failure(stop_reason, last_step.as_ref())
    }
}

/// Returns true if `text` is Antigravity's swallowed verification stub message
/// (`"⚠ Verification Required"`), so it can be removed when replaced by a structured turn error.
pub(crate) fn is_antigravity_verification_stub(text: &str) -> bool {
    let trimmed = text.trim();
    matches!(
        trimmed,
        "⚠ Verification Required" | "⚠️ Verification Required" | "Verification Required"
    )
}

/// Strictly validates a Google account verification URL matching `t3code`'s
/// `GoogleAccountVerificationUrl` contract: HTTPS only, host exactly `accounts.google.com`,
/// path `/signin/continue` or `/v3/signin/continue` with a non-empty query string, no userinfo,
/// no custom port, no fragment, and no whitespace, control characters, or backslashes.
pub(crate) fn normalize_google_verification_url(raw: &str) -> Option<String> {
    if raw.is_empty()
        || raw.len() > MAX_VERIFICATION_URL_LEN
        || raw
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '\\' || ch == '#')
    {
        return None;
    }
    let parsed = Url::parse(raw).ok()?;
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("accounts.google.com")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
        || parsed.fragment().is_some()
    {
        return None;
    }
    if !matches!(parsed.path(), "/signin/continue" | "/v3/signin/continue") {
        return None;
    }
    if parsed.query().is_none_or(str::is_empty) {
        return None;
    }
    Some(raw.to_string())
}

fn is_safe_session_id(session_id: &str) -> bool {
    !session_id.is_empty()
        && session_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// Walks `segments` under `root` checking `symlink_metadata` at every step so symlinks are never
/// followed outside the Antigravity profile directory.
fn safe_managed_path(root: &Path, segments: &[&str], expect_file: bool) -> Option<PathBuf> {
    let root_meta = std::fs::symlink_metadata(root).ok()?;
    if !root_meta.file_type().is_dir() {
        return None;
    }
    let mut current = root.to_path_buf();
    for (idx, segment) in segments.iter().enumerate() {
        current.push(segment);
        let meta = std::fs::symlink_metadata(&current).ok()?;
        let is_last = idx + 1 == segments.len();
        if is_last && expect_file {
            if !meta.file_type().is_file() {
                return None;
            }
        } else if !meta.file_type().is_dir() {
            return None;
        }
    }
    Some(current)
}

#[cfg(unix)]
fn file_identity(meta: &std::fs::Metadata) -> Option<FileIdentity> {
    use std::os::unix::fs::MetadataExt;
    Some(FileIdentity {
        dev: meta.dev(),
        ino: meta.ino(),
    })
}

#[cfg(not(unix))]
fn file_identity(_meta: &std::fs::Metadata) -> Option<FileIdentity> {
    Some(FileIdentity {})
}

fn open_readonly_steps_db(path: &Path) -> Option<Connection> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    if let Err(error) = connection.pragma_update(None, "busy_timeout", 100) {
        log::debug!("could not set busy_timeout on Antigravity session db: {error}");
    }
    let has_steps: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'steps')",
            [],
            |row| row.get(0),
        )
        .ok()?;
    has_steps.then_some(connection)
}

fn read_last_step_index(path: &Path) -> Option<i64> {
    let connection = open_readonly_steps_db(path)?;
    let index: Option<i64> = connection
        .query_row("SELECT max(idx) FROM steps", [], |row| row.get(0))
        .ok()?;
    Some(index.unwrap_or(-1))
}

fn read_last_step_after(path: &Path, start_index: i64) -> Option<LastStep> {
    let connection = open_readonly_steps_db(path)?;
    let row: Option<(i64, Vec<u8>)> = connection
        .query_row(
            "SELECT step_type, COALESCE(substr(step_payload, 1, ?1), X'') \
             FROM steps WHERE idx > ?2 ORDER BY idx DESC LIMIT 1",
            rusqlite::params![MAX_ERROR_PAYLOAD_BYTES, start_index],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok();
    let (step_type, payload) = row?;
    // Ignore normal planner response steps that finished the turn cleanly.
    if step_type == PLANNER_RESPONSE_STEP_TYPE {
        return None;
    }
    Some(LastStep { step_type, payload })
}

fn classify_turn_failure(
    stop_reason: acp::StopReason,
    step: Option<&LastStep>,
) -> Option<AntigravityTurnFailure> {
    let error_text = step
        .filter(|step| step.step_type == ERROR_STEP_TYPE)
        .map(|step| String::from_utf8_lossy(&step.payload).into_owned());
    if error_text.is_none() && stop_reason != acp::StopReason::Refusal {
        return None;
    }
    let text = error_text.as_deref().unwrap_or("");
    if stop_reason == acp::StopReason::Refusal || QUOTA_EXHAUSTED_RE.is_match(text) {
        return Some(AntigravityTurnFailure {
            message: "You have reached your Antigravity quota for this period.".into(),
            verification_url: None,
        });
    }
    if INVALID_THINKING_SIGNATURE_RE.is_match(text) {
        return Some(AntigravityTurnFailure {
            message: "Antigravity's saved conversation can no longer be sent to the model. Start a fresh thread or continue in a new thread.".into(),
            verification_url: None,
        });
    }
    if let Some(verification_url) = extract_verification_error(text) {
        return Some(AntigravityTurnFailure {
            message: "Verify your Google account, then retry this turn.".into(),
            verification_url,
        });
    }
    if let Some(message) = api_error_message(text) {
        return Some(AntigravityTurnFailure {
            message: message.trim().to_string(),
            verification_url: None,
        });
    }
    if STREAM_IDLE_TIMEOUT_RE.is_match(text) {
        return Some(AntigravityTurnFailure {
            message:
                "Antigravity timed out waiting for a response from the server. Retry this turn."
                    .into(),
            verification_url: None,
        });
    }
    if text.contains(NETWORK_ISSUE_BANNER) || TRANSPORT_ERROR_LINE_RE.is_match(text) {
        return Some(AntigravityTurnFailure {
            message: "There was a network issue connecting to Antigravity. Retry this turn.".into(),
            verification_url: None,
        });
    }
    Some(AntigravityTurnFailure {
        message: "Antigravity stopped this turn because of an error.".into(),
        verification_url: None,
    })
}

/// What went wrong, from an API error in either form Antigravity prints one: with its HTTP
/// status before it (`Error 503, Message: …, Status: UNAVAILABLE`) or after its name
/// (`UNAVAILABLE (code 503): …`).
fn api_error_message(text: &str) -> Option<&str> {
    let message = API_ERROR_RE
        .captures(text)
        .and_then(|captures| captures.get(2))
        .map(|message| message.as_str())
        .filter(|message| !message.contains(", Status: "));
    message.or_else(|| Some(STATUS_ERROR_RE.captures(text)?.get(3)?.as_str()))
}

/// Scans `text` for a balanced JSON object carrying Google's 403 `PERMISSION_DENIED` /
/// `VALIDATION_REQUIRED` `ErrorInfo` detail. Returns `Some(validated_url_option)` when a
/// `VALIDATION_REQUIRED` error is present (`Some(None)` if the URL was missing or untrusted).
fn extract_verification_error(text: &str) -> Option<Option<String>> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{'
            && let Some(json_slice) = balanced_json_object(text, i)
            && json_slice.contains("\"error\"")
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(json_slice)
            && let Some(error) = value.get("error").and_then(serde_json::Value::as_object)
            && error.get("code").and_then(serde_json::Value::as_i64) == Some(403)
            && error.get("status").and_then(serde_json::Value::as_str) == Some("PERMISSION_DENIED")
            && let Some(details) = error.get("details").and_then(serde_json::Value::as_array)
        {
            for detail in details {
                let Some(obj) = detail.as_object() else {
                    continue;
                };
                if obj.get("@type").and_then(serde_json::Value::as_str)
                    == Some("type.googleapis.com/google.rpc.ErrorInfo")
                    && obj.get("domain").and_then(serde_json::Value::as_str)
                        == Some("cloudcode-pa.googleapis.com")
                    && obj.get("reason").and_then(serde_json::Value::as_str)
                        == Some("VALIDATION_REQUIRED")
                {
                    let url = obj
                        .get("metadata")
                        .and_then(serde_json::Value::as_object)
                        .and_then(|meta| meta.get("validation_url"))
                        .and_then(serde_json::Value::as_str)
                        .and_then(normalize_google_verification_url);
                    return Some(url);
                }
            }
        }
        i += 1;
    }
    None
}

fn balanced_json_object(text: &str, start: usize) -> Option<&str> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in text[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&text[start..start + offset + 1]);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_session_db(path: &Path, steps: &[(i64, i64, &[u8])]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let conn = Connection::open(path).unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS steps (idx INTEGER PRIMARY KEY, step_type INTEGER, step_payload BLOB)",
            [],
        )
        .unwrap();
        for &(idx, step_type, payload) in steps {
            conn.execute(
                "INSERT INTO steps (idx, step_type, step_payload) VALUES (?1, ?2, ?3)",
                rusqlite::params![idx, step_type, payload],
            )
            .unwrap();
        }
    }

    fn validation_payload(url: &str) -> Vec<u8> {
        format!(
            "prefix\x12\x04{{\"error\":{{\"code\":403,\"message\":\"Verify your account to continue.\",\"status\":\"PERMISSION_DENIED\",\"details\":[{{\"@type\":\"type.googleapis.com/google.rpc.ErrorInfo\",\"reason\":\"VALIDATION_REQUIRED\",\"domain\":\"cloudcode-pa.googleapis.com\",\"metadata\":{{\"validation_url\":\"{url}\"}}}}]}}}}suffix"
        )
        .into_bytes()
    }

    #[test]
    fn detects_validation_required_with_valid_google_url() {
        let dir = tempfile::tempdir().unwrap();
        let gemini_home = dir.path().join(".gemini");
        let db = gemini_home.join("antigravity-cli/conversations/sess-1.db");
        create_session_db(&db, &[(0, 1, b"user prompt")]);

        let mut watcher = AntigravityOutcomeWatcher::new(Some(gemini_home), "sess-1");
        watcher.capture_baseline();

        let url = "https://accounts.google.com/v3/signin/continue?dsh=S123&flowName=GlifWebSignIn";
        create_session_db(&db, &[(1, ERROR_STEP_TYPE, &validation_payload(url))]);

        let failure = watcher
            .check(acp::StopReason::EndTurn)
            .expect("should detect verification failure");
        assert_eq!(
            failure.message,
            "Verify your Google account, then retry this turn."
        );
        assert_eq!(failure.verification_url.as_deref(), Some(url));
    }

    #[test]
    fn rejects_untrusted_or_malformed_verification_urls() {
        assert!(
            normalize_google_verification_url("https://accounts.google.com/signin/continue?a=1")
                .is_some()
        );
        assert!(
            normalize_google_verification_url("https://accounts.google.com/v3/signin/continue?a=1")
                .is_some()
        );
        for bad in [
            "http://accounts.google.com/signin/continue?a=1",
            "https://evil.example/signin/continue?a=1",
            "https://accounts.google.com@evil.example/signin/continue?a=1",
            "https://accounts.google.com:8443/signin/continue?a=1",
            "https://accounts.google.com/other?a=1",
            "https://accounts.google.com/signin/continue",
            "https://accounts.google.com/signin/continue?a=1#frag",
            "https://accounts.google.com/signin/continue?a=1\n",
            "https://accounts.google.com/signin/continue?a=1\\b",
        ] {
            assert_eq!(
                normalize_google_verification_url(bad),
                None,
                "should reject {bad:?}"
            );
        }

        let dir = tempfile::tempdir().unwrap();
        let gemini_home = dir.path().join(".gemini");
        let db = gemini_home.join("antigravity-acp/conversations/sess-bad.db");
        std::fs::create_dir_all(db.parent().unwrap()).unwrap();
        let mut watcher = AntigravityOutcomeWatcher::new(Some(gemini_home), "sess-bad");
        watcher.capture_baseline();
        create_session_db(
            &db,
            &[(
                0,
                ERROR_STEP_TYPE,
                &validation_payload("https://evil.example/signin/continue?token=abc"),
            )],
        );
        let failure = watcher
            .check(acp::StopReason::EndTurn)
            .expect("should still fail turn");
        assert_eq!(
            failure.message,
            "Verify your Google account, then retry this turn."
        );
        assert_eq!(failure.verification_url, None);
    }

    #[test]
    fn detects_quota_invalid_thinking_and_completed_tool_followed_by_error() {
        let dir = tempfile::tempdir().unwrap();
        let gemini_home = dir.path().join(".gemini");
        let db = gemini_home.join("antigravity-cli/conversations/sess-2.db");
        create_session_db(
            &db,
            &[(0, 1, b"turn 1"), (1, PLANNER_RESPONSE_STEP_TYPE, b"ok")],
        );

        // Quota error after a tool step in turn 2.
        let mut watcher = AntigravityOutcomeWatcher::new(Some(gemini_home), "sess-2");
        watcher.capture_baseline();
        create_session_db(
            &db,
            &[
                (2, 8, b"completed tool"),
                (
                    3,
                    ERROR_STEP_TYPE,
                    b"Error 429, Message: Quota exceeded, Status: RESOURCE_EXHAUSTED, reason:QUOTA_EXHAUSTED",
                ),
            ],
        );
        let quota = watcher.check(acp::StopReason::EndTurn).unwrap();
        assert_eq!(
            quota.message,
            "You have reached your Antigravity quota for this period."
        );

        // Invalid thinking signature in turn 3.
        watcher.capture_baseline();
        create_session_db(
            &db,
            &[(
                4,
                ERROR_STEP_TYPE,
                b"messages.3.content.0.thinking.signature: Field required",
            )],
        );
        let sig = watcher.check(acp::StopReason::EndTurn).unwrap();
        assert!(sig.message.contains("saved conversation"));

        // Normal successful turn produces no failure.
        watcher.capture_baseline();
        create_session_db(&db, &[(5, PLANNER_RESPONSE_STEP_TYPE, b"all good")]);
        assert_eq!(watcher.check(acp::StopReason::EndTurn), None);
    }

    #[test]
    fn says_what_an_api_error_says() {
        let message = |text: &str| {
            let step = LastStep {
                step_type: ERROR_STEP_TYPE,
                payload: text.as_bytes().to_vec(),
            };
            classify_turn_failure(acp::StopReason::EndTurn, Some(&step))
                .expect("a failure")
                .message
        };
        for text in [
            "Error 503, Message: The model is overloaded., Status: UNAVAILABLE",
            "UNAVAILABLE (code 503): The model is overloaded.",
        ] {
            assert_eq!(message(text), "The model is overloaded.");
        }
        assert_eq!(
            message(NETWORK_ISSUE_BANNER),
            "There was a network issue connecting to Antigravity. Retry this turn."
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_session_db() {
        let dir = tempfile::tempdir().unwrap();
        let gemini_home = dir.path().join(".gemini");
        let conv_dir = gemini_home.join("antigravity-cli/conversations");
        std::fs::create_dir_all(&conv_dir).unwrap();
        let real_db = dir.path().join("outside.db");
        create_session_db(&real_db, &[(0, ERROR_STEP_TYPE, b"reason:QUOTA_EXHAUSTED")]);
        std::os::unix::fs::symlink(&real_db, conv_dir.join("sess-sym.db")).unwrap();

        let mut watcher = AntigravityOutcomeWatcher::new(Some(gemini_home), "sess-sym");
        watcher.capture_baseline();
        assert_eq!(watcher.check(acp::StopReason::EndTurn), None);
    }
}
