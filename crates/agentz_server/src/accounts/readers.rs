//! How agentZ reads an account's identity and limits (plan.md › Agent descriptions, the
//! readers' kinds). Each kind comes with the first agent that needs it.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agentz_protocol::accounts::AccountStatus;
use agentz_protocol::agents::AgentCommand;
use anyhow::{Context as _, Result, anyhow, bail};
use futures::AsyncReadExt as _;
use http_client::http::header::RETRY_AFTER;
use http_client::{AsyncBody, HttpClient, Request, Response, StatusCode};
use serde::{Deserialize, Serialize};

use super::login_checks::run_with_account_env;

/// How long an HTTP reader waits for its answer.
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reader {
    /// A command that prints a [`Read`] as JSON, run with the account's environment, as the
    /// mock agent's `--usage` does.
    Command(ReaderCommand),
    /// Claude Code's `auth status` and its `get_usage` control request, through the adapter's
    /// `--cli` (plan.md, reader kinds 1 and 2).
    ClaudeCode,
    /// Codex's `account/read` and `account/rateLimits/read`, from its app-server run through
    /// the adapter's `cli` (plan.md, reader kind 2).
    CodexAppServer,
    /// Devin's `auth status`, then the `GetUserStatus` Devin asks its API server for, sent the
    /// key Devin keeps, as OpenUsage reads it (plan.md, reader kinds 1 and 7).
    DevinApi,
    /// Grok's own ACP extensions `_x.ai/auth/check_subscription` and `_x.ai/billing`, asked
    /// right after `initialize`, with no session (plan.md, reader kind 3).
    GrokExtensions,
    /// The Antigravity CLI's `agy usage --json`, run on a copy of the account's login, as
    /// OpenUsage reads Antigravity's and t3code copies its login (plan.md, reader kind 1).
    AntigravityCli,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReaderCommand {
    /// A path, or a name looked up on `PATH`. Without one, the agent's own program runs, with
    /// `args` in place of its arguments.
    pub program: Option<String>,
    pub args: Vec<String>,
}

/// What a reader found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Read {
    /// Whether the account is logged in, when the reader can tell.
    pub logged_in: Option<bool>,
    #[serde(flatten)]
    pub status: AccountStatus,
}

impl Reader {
    /// Reads the account whose agent command is `agent`. A reader that runs the agent's own UI
    /// runs it in `folder` (the agent's [`super::reader_folder`]).
    pub async fn read(
        &self,
        agent: AgentCommand,
        http: Arc<dyn HttpClient>,
        folder: &Path,
    ) -> Result<Read> {
        match self {
            Reader::ClaudeCode => super::claude::read(agent, folder).await,
            Reader::CodexAppServer => super::codex::read(agent, folder).await,
            Reader::DevinApi => super::devin::read(agent, http).await,
            Reader::GrokExtensions => super::grok::read(agent, folder).await,
            Reader::AntigravityCli => super::antigravity::read(agent, folder).await,
            Reader::Command(command) => {
                let output =
                    run_with_account_env(command.program.as_deref(), &command.args, agent).await?;
                if !output.status.success() {
                    bail!("it exited with {}", output.status);
                }
                serde_json::from_slice(&output.stdout).context("its output isn't a read")
            }
        }
    }

    /// Forgets what the reader keeps of the login of the account in `home`, as it logs out:
    /// Antigravity's copy of it.
    pub fn logged_out(&self, home: &Path) -> Result<()> {
        match self {
            Reader::AntigravityCli => super::antigravity::forget_usage_login(home),
            Reader::ClaudeCode
            | Reader::CodexAppServer
            | Reader::DevinApi
            | Reader::GrokExtensions
            | Reader::Command(_) => Ok(()),
        }
    }

    /// Uses one of the account's limit resets (decisions.md §9), then reads it. `attempt` is
    /// the same for every try of one use, so a retry can't spend a second reset.
    pub async fn use_limit_reset(
        &self,
        agent: AgentCommand,
        http: Arc<dyn HttpClient>,
        folder: &Path,
        attempt: &str,
    ) -> Result<LimitResetUse> {
        match self {
            Reader::CodexAppServer => super::codex::use_limit_reset(agent, folder, attempt).await,
            // The mock agent's `--usage` uses one when given the attempt, and prints the outcome.
            Reader::Command(command) => {
                let mut using = agent.clone();
                using
                    .env
                    .insert("AGENTZ_LIMIT_RESET_ATTEMPT".into(), attempt.into());
                let output =
                    run_with_account_env(command.program.as_deref(), &command.args, using).await?;
                if !output.status.success() {
                    bail!("it exited with {}", output.status);
                }
                let answer: OutcomeAnswer = serde_json::from_slice(&output.stdout)
                    .context("its output isn't an outcome")?;
                Ok(LimitResetUse {
                    outcome: answer.outcome,
                    read: self.read(agent, http, folder).await,
                })
            }
            Reader::ClaudeCode
            | Reader::DevinApi
            | Reader::GrokExtensions
            | Reader::AntigravityCli => bail!("only Codex has limit resets"),
        }
    }
}

/// What came of using a limit reset, and the read after it.
pub struct LimitResetUse {
    pub outcome: LimitResetOutcome,
    /// Apart from the outcome: the reset is used even if the read after it fails.
    pub read: Result<Read>,
}

/// Codex's `ConsumeAccountRateLimitResetCreditOutcome`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LimitResetOutcome {
    /// One was used, and the limits it covers cleared.
    Reset,
    /// No limit is used enough to reset.
    NothingToReset,
    /// The account has none left.
    NoCredit,
    /// This attempt already used one.
    AlreadyRedeemed,
}

#[derive(Deserialize)]
struct OutcomeAnswer {
    outcome: LimitResetOutcome,
}

/// One answer in a JSON-RPC server's output: its id, and its result or the message of its
/// error. `None` for a notification or a request.
pub(super) fn json_rpc_answer(line: &str) -> Option<(u64, Result<serde_json::Value, String>)> {
    let mut message = serde_json::from_str::<serde_json::Value>(line).ok()?;
    if message.get("method").is_some() {
        return None;
    }
    let id = message["id"].as_u64()?;
    let answer = match message.get_mut("error") {
        Some(error) => Err(error["message"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| error.to_string())),
        None => Ok(message["result"].take()),
    };
    Some((id, answer))
}

/// A variable as the agent's run of the account sees it.
pub(super) fn account_variable(agent: &AgentCommand, name: &str) -> Option<String> {
    if let Some(value) = agent.env.get(name) {
        return Some(value.clone());
    }
    if agent.env_remove.iter().any(|removed| removed == name) {
        return None;
    }
    std::env::var(name).ok()
}

/// A vendor's HTTP 429: it asks not to be read again for `retry_after`, when it says
/// (`Retry-After`), as OpenUsage honors it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimited {
    pub retry_after: Option<Duration>,
}

impl std::fmt::Display for RateLimited {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.retry_after {
            Some(wait) => write!(
                formatter,
                "too many requests: asked to wait {}s",
                wait.as_secs()
            ),
            None => write!(formatter, "too many requests"),
        }
    }
}

impl std::error::Error for RateLimited {}

/// `Retry-After` as seconds or an HTTP date, if it asks for a wait still to come.
fn retry_after(response: &Response<AsyncBody>, now: SystemTime) -> Option<Duration> {
    let value = response.headers().get(RETRY_AFTER)?.to_str().ok()?.trim();
    let wait = match value.parse::<u64>() {
        Ok(seconds) => Duration::from_secs(seconds),
        Err(_) => SystemTime::from(chrono::DateTime::parse_from_rfc2822(value).ok()?)
            .duration_since(now)
            .ok()?,
    };
    (!wait.is_zero()).then_some(wait)
}

/// Sends `request` and reads the whole answer. A 429 is a [`RateLimited`] error, whose body
/// isn't read.
pub(super) async fn send(
    http: Arc<dyn HttpClient>,
    request: Request<AsyncBody>,
) -> Result<(StatusCode, Vec<u8>)> {
    let url = request.uri().to_string();
    let read = async {
        let mut response = http
            .send(request)
            .await
            .with_context(|| format!("requesting {url}"))?;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            let rate_limited = RateLimited {
                retry_after: retry_after(&response, SystemTime::now()),
            };
            return Err(anyhow::Error::new(rate_limited).context(format!("requesting {url}")));
        }
        let mut body = Vec::new();
        response
            .body_mut()
            .read_to_end(&mut body)
            .await
            .with_context(|| format!("reading {url}"))?;
        anyhow::Ok((response.status(), body))
    };
    tokio::time::timeout(HTTP_TIMEOUT, read)
        .await
        .map_err(|_| anyhow!("{url} didn't answer in {}s", HTTP_TIMEOUT.as_secs()))?
}

/// A non-negative `amount` as JavaScript's `toLocaleString("en-US")` writes it with at most
/// `decimals` places, as the agents' own screens do: "1,240", "12.4" with 1, "12.40" with
/// `fixed`.
pub(super) fn format_number(amount: f64, decimals: usize, fixed: bool) -> String {
    let text = format!("{:.*}", decimals, amount.max(0.));
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let fraction = if fixed {
        fraction
    } else {
        fraction.trim_end_matches('0')
    };
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if fraction.is_empty() {
        grouped
    } else {
        format!("{grouped}.{fraction}")
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use http_client::BlockedHttpClient;
    use http_client::FakeHttpClient;

    use super::*;

    #[cfg(unix)]
    fn no_http() -> Arc<dyn HttpClient> {
        Arc::new(BlockedHttpClient)
    }

    /// Commands and HTTP readers run nothing in the reader's folder.
    #[cfg(unix)]
    fn unused_folder() -> &'static Path {
        Path::new("/nonexistent")
    }

    #[cfg(unix)]
    fn shell(script: &str) -> Reader {
        Reader::Command(ReaderCommand {
            program: Some("/bin/sh".into()),
            args: vec!["-c".into(), script.into()],
        })
    }

    #[test]
    fn numbers_are_written_as_the_agents_write_them() {
        assert_eq!(format_number(0., 2, true), "0.00");
        assert_eq!(format_number(228.6, 2, true), "228.60");
        assert_eq!(format_number(1_234_567.891, 2, true), "1,234,567.89");
        assert_eq!(format_number(1240., 2, false), "1,240");
        assert_eq!(format_number(12.5, 2, false), "12.5");
        assert_eq!(format_number(999.999, 2, false), "1,000");
        assert_eq!(format_number(-3., 0, false), "0");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn commands_print_what_they_read() {
        let agent = AgentCommand {
            env: [("PLAN".to_string(), "Pro".to_string())]
                .into_iter()
                .collect(),
            ..AgentCommand::default()
        };
        let read = shell(
            r#"echo "{\"logged_in\": true, \"email\": \"work@example.com\", \"plan\": \"$PLAN\",
                \"windows\": [{\"label\": \"5-hour\", \"used_percent\": 40,
                \"resets_at\": {\"secs_since_epoch\": 60, \"nanos_since_epoch\": 0}}]}""#,
        )
        .read(agent.clone(), no_http(), unused_folder())
        .await
        .expect("read");
        assert_eq!(read.logged_in, Some(true));
        assert_eq!(read.status.email.as_deref(), Some("work@example.com"));
        assert_eq!(read.status.plan.as_deref(), Some("Pro"));
        let [window] = &read.status.windows[..] else {
            panic!("expected a window");
        };
        assert_eq!(window.label, "5-hour");
        assert_eq!(window.used_percent, 40.0);
        assert_eq!(
            window.resets_at,
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(60))
        );

        let logged_out = shell(r#"echo '{"logged_in": false}'"#)
            .read(agent.clone(), no_http(), unused_folder())
            .await
            .expect("read");
        assert_eq!(logged_out.logged_in, Some(false));
        assert!(logged_out.status.windows.is_empty());

        assert!(
            shell("echo '{}'; exit 1")
                .read(agent.clone(), no_http(), unused_folder())
                .await
                .is_err()
        );
        assert!(
            shell("echo 5-hour: 40%")
                .read(agent, no_http(), unused_folder())
                .await
                .is_err()
        );
    }

    /// A 429 says how long the vendor asks to wait, in seconds or until a date, and its
    /// body isn't read.
    #[tokio::test]
    async fn too_many_requests_say_how_long_to_wait() {
        let answer = |retry_after: Option<&'static str>| {
            FakeHttpClient::create(move |_| async move {
                let mut response = Response::builder().status(429);
                if let Some(retry_after) = retry_after {
                    response = response.header(RETRY_AFTER, retry_after);
                }
                Ok(response.body(AsyncBody::from("slow down"))?)
            })
        };
        let rate_limited = async |retry_after| {
            let request = Request::get("https://example.com/usage")
                .body(AsyncBody::default())
                .expect("a request");
            let error = send(answer(retry_after), request)
                .await
                .expect_err("a 429 fails");
            *error.downcast_ref::<RateLimited>().expect("a rate limit")
        };
        assert_eq!(
            rate_limited(Some("120")).await.retry_after,
            Some(Duration::from_secs(120))
        );
        assert_eq!(rate_limited(None).await.retry_after, None);
        assert_eq!(rate_limited(Some("soon")).await.retry_after, None);
        assert_eq!(
            rate_limited(Some("Wed, 21 Oct 2015 07:28:00 GMT"))
                .await
                .retry_after,
            None,
            "a date gone by asks for no wait"
        );

        let in_an_hour = chrono::Utc::now() + chrono::Duration::hours(1);
        let response = Response::builder()
            .status(429)
            .header(RETRY_AFTER, in_an_hour.to_rfc2822().replace("+0000", "GMT"))
            .body(AsyncBody::default())
            .expect("a response");
        let wait = retry_after(&response, SystemTime::now()).expect("a wait");
        assert!(
            wait > Duration::from_secs(3590) && wait <= Duration::from_secs(3600),
            "{wait:?}"
        );
    }
}
