//! Google Antigravity's accounts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

use agentz_protocol::accounts::{AccountStatus, LimitWindow};
use agentz_protocol::agents::AgentCommand;
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use regex::Regex;
use serde::Deserialize;

use super::login_checks::account_command;
use super::readers::{Read, account_variable};
use super::{AgentDescription, KeyLogin, LoginCheck, Reader};

const HOME_VARIABLE: &str = "GEMINI_HOME";
const GEMINI_FOLDER: &str = ".gemini";
const FILE_STORAGE_VARIABLE: &str = "AGY_ACP_FORCE_FILE_STORAGE";
/// Google's Antigravity CLI, whose `acp` and `usage` share `$HOME/.gemini/antigravity-cli`
/// (1.5.22 and later).
const CLI: &str = "agy";
const CLI_USAGE: [&str; 2] = ["usage", "--json"];
/// Where its installer and Homebrew put it, which OpenUsage looks in, after the account's
/// `PATH`. The first is in the user's home.
const CLI_FOLDERS: [&str; 3] = [".local/bin", "/opt/homebrew/bin", "/usr/local/bin"];
const CLI_TIMEOUT: Duration = Duration::from_secs(30);
/// Keeps the CLI's login in a file in its home, where it would otherwise read the keychain
/// entry the user's own login is in.
const CLI_FILE_STORAGE_VARIABLE: &str = "AGY_CLI_FORCE_FILE_TOKEN_STORAGE";
/// Keeps the CLI from replacing the user's binary under them.
const CLI_DISABLE_AUTO_UPDATE_VARIABLE: &str = "AGY_CLI_DISABLE_AUTO_UPDATE";
/// What the CLI says on stderr without a login.
const SIGNED_OUT: &str = "Please sign in to view account usage";
/// What a CLI older than `usage` says on stderr.
const NO_USAGE_COMMAND: &str = r#"unexpected argument "usage""#;
/// The `open` and `xdg-open` the CLI finds first, so it can't show a login page.
const NO_BROWSER: &str = "#!/bin/sh\n\
    # agentZ: the Antigravity CLI reads its usage here, where no login page opens.\n\
    exit 0\n";
const FIVE_HOURS: Duration = Duration::from_secs(5 * 60 * 60);
const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Antigravity keeps its login, sessions, MCP servers, hooks and skills in `.gemini` inside the
/// account's home: `agy acp --gemini-dir <home>/.gemini` and `agy usage --json` (with
/// `HOME=<home>`) share `.gemini/antigravity-cli`, while the registry's `agy_acp_server` reads
/// `GEMINI_HOME` when `agy` isn't installed.
pub(super) fn description() -> AgentDescription {
    AgentDescription {
        home_variables: BTreeMap::from([(HOME_VARIABLE.into(), GEMINI_FOLDER.into())]),
        shared_folders: BTreeMap::new(),
        external_links: Vec::new(),
        // Without these, logins go to a keychain entry every home shares, where the user's own
        // is. With them, `agy acp` and `agy usage` share `.gemini/antigravity-cli` in the home,
        // and the fallback ACP server writes `.gemini/antigravity-acp/acp_token.json`.
        file_storage: BTreeMap::from([
            (FILE_STORAGE_VARIABLE.into(), "1".into()),
            (CLI_FILE_STORAGE_VARIABLE.into(), "1".into()),
        ]),
        // Never its `antigravity-acp/settings.json`: with a login method named there and none
        // stored, `session/new` waits up to 5 minutes on a browser login.
        home_files: BTreeMap::new(),
        // Its MCP servers and hooks. Its own `settings.json` holds only the login's method and
        // project.
        settings_files: vec![
            ".gemini/config/mcp_config.json".into(),
            ".gemini/config/hooks.json".into(),
        ],
        login_settings: BTreeMap::new(),
        normal_home: String::new(),
        // Each logs it in by another method than Google's.
        login_variables: [
            "GEMINI_API_KEY",
            "GOOGLE_API_KEY",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "GOOGLE_CLOUD_PROJECT",
            "GOOGLE_CLOUD_LOCATION",
            "AGY_LLM_GATEWAY_URL",
            "AGY_LLM_GATEWAY_API_KEY",
            "AGY_LLM_GATEWAY_HEADERS",
            "AGY_GATEWAY_URL",
            "AGY_GATEWAY_API_KEY",
            "AGY_GATEWAY_HEADERS",
            "AGY_ACP_CCPA_PROJECT",
        ]
        .map(String::from)
        .to_vec(),
        variables: BTreeMap::from([(CLI_DISABLE_AUTO_UPDATE_VARIABLE.into(), "true".into())]),
        acp_v2_variables: BTreeMap::new(),
        skills_folders: vec![
            ".gemini/config/skills".into(),
            ".gemini/antigravity-cli/skills".into(),
        ],
        // It reads no skills outside its home but the project's.
        outside_skills_folders: Vec::new(),
        // Logged out, `session/new` fails with "Authentication required".
        login_check: LoginCheck::Session,
        // Nothing over ACP gives the quota: the Antigravity CLI's `usage` does.
        reader: Some(Reader::AntigravityCli),
        // Google asks that Antigravity's quota not be polled on a timer (OpenUsage's
        // providers.md › Antigravity).
        no_usage_polling: true,
        // "Gemini API key" reads `GEMINI_API_KEY` when `authenticate` brings none.
        key_login: Some(KeyLogin {
            method: "gemini-api-key".into(),
            variable: "GEMINI_API_KEY".into(),
            reader: None,
        }),
        usage_page: None,
    }
}

/// Switches a registry Antigravity command to `agy acp --disable-telemetry --gemini-dir
/// <home>/.gemini` when `agy` is installed, so ACP logins and `agy usage --json` share the
/// account's `.gemini/antigravity-cli` profile without overriding `HOME` for tools the agent
/// runs.
pub fn use_cli_acp(command: &mut AgentCommand, home: &Path) {
    let cli = Cli::find(command);
    use_cli_acp_with(command, home, &cli);
}

fn use_cli_acp_with(command: &mut AgentCommand, home: &Path, cli: &Cli) {
    let Some(program) = &cli.program else {
        return;
    };
    command.path = program.clone();
    command.args = vec![
        "acp".into(),
        "--disable-telemetry".into(),
        "--gemini-dir".into(),
        home.join(GEMINI_FOLDER).to_string_lossy().into_owned(),
    ];
}

/// Reads the account's quota with `agy usage --json`, as OpenUsage reads Antigravity's: the
/// Antigravity CLI asks Google with its own login, which it renews itself, and agentZ never
/// reads or sends a login of its own.
pub(super) async fn read(agent: AgentCommand, folder: &Path) -> Result<Read> {
    let cli = Cli::find(&agent);
    read_with(agent, folder, &cli).await
}

async fn read_with(mut agent: AgentCommand, folder: &Path, cli: &Cli) -> Result<Read> {
    let program = cli.program.as_ref().context(
        "the Antigravity CLI (`agy`) 1.5.22 or later, which reads Antigravity's usage, isn't \
         installed",
    )?;
    if uses_file_storage(&agent) {
        // `agy` keeps its login in `$HOME/.gemini` whatever `GEMINI_HOME` says, so an account's
        // CLI has a private profile in the account's home, as each OpenUsage account has, with
        // its login in a file there: the user's own login never stands in for the account's.
        let home = account_home(&agent).context("the account's Antigravity has no home")?;
        agent.env.insert("HOME".into(), home);
        agent
            .env
            .insert(CLI_FILE_STORAGE_VARIABLE.into(), "1".into());
    }
    let bin = folder.join("bin");
    std::fs::create_dir_all(&bin).with_context(|| format!("creating {}", bin.display()))?;
    let open = bin.join("open");
    for browser in [&open, &bin.join("xdg-open")] {
        crate::browser::write_executable(browser, NO_BROWSER)?;
    }
    let bin_text = bin.to_string_lossy().into_owned();
    let path = match account_variable(&agent, "PATH").filter(|path| !path.is_empty()) {
        Some(path) => format!("{bin_text}:{path}"),
        None => bin_text,
    };
    agent.env.insert("PATH".into(), path);
    agent
        .env
        .insert("BROWSER".into(), open.to_string_lossy().into_owned());
    agent.env.insert("NO_BROWSER".into(), "true".into());
    // A read mustn't replace the user's CLI under them.
    agent
        .env
        .insert(CLI_DISABLE_AUTO_UPDATE_VARIABLE.into(), "true".into());

    let mut command = account_command(program, &CLI_USAGE.map(String::from), &agent);
    command.current_dir(folder);
    let output = tokio::time::timeout(CLI_TIMEOUT, child_process::output(&mut command))
        .await
        .map_err(|_| {
            anyhow!(
                "the Antigravity CLI didn't finish in {}s",
                CLI_TIMEOUT.as_secs()
            )
        })?
        .context("running the Antigravity CLI")?;
    if !output.status.success() {
        let errors = String::from_utf8_lossy(&output.stderr);
        if errors.contains(SIGNED_OUT) {
            // Its CLI isn't signed in, which says nothing of whether the ACP server is: there's
            // nothing to read.
            return Ok(Read::default());
        }
        if errors.contains(NO_USAGE_COMMAND) {
            bail!("the Antigravity CLI (`agy`) can't read usage before 1.5.22: update it");
        }
        let error = errors
            .lines()
            .find_map(|line| line.trim().strip_prefix("Error:"))
            .map(str::trim);
        bail!(
            "the Antigravity CLI exited with {}{}",
            output.status,
            error.map(|error| format!(": {error}")).unwrap_or_default()
        );
    }
    Ok(Read {
        logged_in: None,
        status: usage(&output.stdout)?,
    })
}

fn uses_file_storage(agent: &AgentCommand) -> bool {
    [FILE_STORAGE_VARIABLE, CLI_FILE_STORAGE_VARIABLE]
        .into_iter()
        .any(|variable| {
            account_variable(agent, variable)
                .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
        })
}

fn account_home(agent: &AgentCommand) -> Option<String> {
    let value = account_variable(agent, HOME_VARIABLE).filter(|home| !home.is_empty())?;
    let path = Path::new(&value);
    if path.file_name() == Some(std::ffi::OsStr::new(GEMINI_FOLDER))
        && let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
    {
        return Some(parent.to_string_lossy().into_owned());
    }
    Some(value)
}

/// The Antigravity CLI.
struct Cli {
    /// `None` while it isn't installed.
    program: Option<PathBuf>,
}

impl Cli {
    /// `agy` on the account's `PATH`, or where its installer or Homebrew puts it.
    fn find(agent: &AgentCommand) -> Self {
        let path = account_variable(agent, "PATH").unwrap_or_default();
        let program = std::env::split_paths(&path)
            .chain(
                CLI_FOLDERS
                    .iter()
                    .map(|folder| util::paths::home_dir().join(folder)),
            )
            .map(|folder| folder.join(CLI))
            .find(|candidate| candidate.is_file());
        Cli { program }
    }
}

/// The quotas `agy usage` reports that agentZ shows: Gemini models' 5-hour and Weekly windows
/// only (ignoring Argon and third-party Claude/GPT pools).
const QUOTAS: [Quota; 2] = [
    Quota::new("gemini-5h", Window::FiveHours),
    Quota::new("gemini-weekly", Window::Weekly),
];

struct Quota {
    id: &'static str,
    window: Window,
}

impl Quota {
    const fn new(id: &'static str, window: Window) -> Self {
        Quota { id, window }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Window {
    FiveHours,
    Weekly,
}

impl Window {
    /// The CLI's name for it.
    fn id(self) -> &'static str {
        match self {
            Window::FiveHours => "5h",
            Window::Weekly => "weekly",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Window::FiveHours => "5-hour",
            Window::Weekly => "Weekly",
        }
    }

    fn length(self) -> Duration {
        match self {
            Window::FiveHours => FIVE_HOURS,
            Window::Weekly => WEEK,
        }
    }
}

/// `agy usage --json`'s answer, as far as it's read.
#[derive(Deserialize)]
struct UsageAnswer {
    status: String,
    command: UsageCommand,
}

#[derive(Deserialize)]
struct UsageCommand {
    name: String,
    data: UsageData,
}

#[derive(Deserialize)]
struct UsageData {
    groups: Vec<UsageGroup>,
}

#[derive(Deserialize)]
struct UsageGroup {
    /// Read one at a time: a quota agentZ doesn't know, or a disabled one, may be in any shape.
    buckets: Vec<serde_json::Map<String, serde_json::Value>>,
}

#[derive(Deserialize)]
struct UsageBucket {
    window: String,
    remaining_fraction: f64,
    reset_time: Option<String>,
}

/// The account's Gemini quotas in `agy usage --json`'s answer: Gemini's 5-hour and Weekly
/// windows only. A known Gemini quota it can't read fails the read, as in OpenUsage, so a change
/// in the CLI's answer shows rather than a quota quietly going missing.
fn usage(stdout: &[u8]) -> Result<AccountStatus> {
    let answer: UsageAnswer = serde_json::from_slice(stdout)
        .map_err(|_| anyhow!("the Antigravity CLI's usage isn't in the expected shape"))?;
    ensure!(
        answer.status == "SUCCESS" && answer.command.name == "usage",
        "the Antigravity CLI answered {} to {}",
        answer.status,
        answer.command.name
    );
    let mut found: Vec<(&Quota, LimitWindow)> = Vec::new();
    for bucket in answer
        .command
        .data
        .groups
        .into_iter()
        .flat_map(|group| group.buckets)
    {
        let id = bucket
            .get("id")
            .and_then(|id| id.as_str())
            .context("a quota in the Antigravity CLI's usage has no id")?;
        let Some(quota) = QUOTAS.iter().find(|quota| quota.id == id) else {
            continue;
        };
        let disabled = match bucket.get("disabled") {
            None | Some(serde_json::Value::Null) => false,
            Some(disabled) => disabled
                .as_bool()
                .with_context(|| format!("the Antigravity CLI's {id} is disabled: {disabled}"))?,
        };
        if disabled {
            continue;
        }
        ensure!(
            found.iter().all(|(other, _)| other.id != id),
            "the Antigravity CLI reported {id} twice"
        );
        found.push((quota, window(quota, bucket)?));
    }
    let windows: Vec<LimitWindow> = QUOTAS
        .iter()
        .filter_map(|quota| {
            found
                .iter()
                .find(|(found, _)| found.id == quota.id)
                .map(|(_, window)| window.clone())
        })
        .collect();
    ensure!(
        !windows.is_empty(),
        "the Antigravity CLI's usage has no Gemini quotas"
    );
    Ok(AccountStatus {
        windows,
        ..AccountStatus::default()
    })
}

fn window(
    quota: &Quota,
    bucket: serde_json::Map<String, serde_json::Value>,
) -> Result<LimitWindow> {
    let id = quota.id;
    let bucket: UsageBucket = serde_json::from_value(serde_json::Value::Object(bucket))
        .with_context(|| format!("the Antigravity CLI's {id} isn't in the expected shape"))?;
    ensure!(
        bucket.window == quota.window.id(),
        "the Antigravity CLI's {id} is a {} window",
        bucket.window
    );
    ensure!(
        (0.0..=1.0).contains(&bucket.remaining_fraction),
        "the Antigravity CLI's {id} has {} left",
        bucket.remaining_fraction
    );
    let resets_at = bucket.reset_time.as_deref().map(reset_time).transpose()?;
    Ok(LimitWindow {
        label: quota.window.label().into(),
        used_percent: (1.0 - bucket.remaining_fraction) * 100.0,
        // The CLI reports the Unix epoch for a window nothing was used in: it starts at the
        // first use.
        resets_at: resets_at.filter(|at| *at > SystemTime::UNIX_EPOCH),
        length: Some(quota.window.length()),
    })
}

/// An RFC 3339 time as OpenUsage takes it: a date that exists, with `T`, and a `Z` or an
/// offset.
static TIMESTAMP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T(?:[01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](?:\.[0-9]+)?(?:Z|[+-](?:[01][0-9]|2[0-3]):[0-5][0-9])$",
    )
    .expect("valid timestamp pattern")
});

fn reset_time(text: &str) -> Result<SystemTime> {
    let not_a_time = || anyhow!("the Antigravity CLI's reset time {text:?} isn't a time");
    if !TIMESTAMP.is_match(text) {
        return Err(not_a_time());
    }
    let time = chrono::DateTime::parse_from_rfc3339(text).map_err(|_| not_a_time())?;
    Ok(time.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the ACP server 1.3.0 answered in a new home.
    const INITIALIZE: &str = include_str!("antigravity_reads/initialize.json");
    /// `agy usage --json` for a login with some of each pool used, in the shape OpenUsage's
    /// tests give it: Gemini's 5-hour window unused, with the epoch for its reset.
    const USAGE: &str = include_str!("antigravity_reads/usage.json");
    /// With Argon's separate weekly allowance first, a used-up Gemini 5-hour window without a
    /// reset, and a disabled window.
    const USAGE_ARGON: &str = include_str!("antigravity_reads/usage-argon.json");

    fn at(text: &str) -> Option<SystemTime> {
        Some(
            chrono::DateTime::parse_from_rfc3339(text)
                .expect("time")
                .into(),
        )
    }

    fn json(text: &str) -> serde_json::Value {
        serde_json::from_str(text).expect("json")
    }

    fn limit(label: &str, used_percent: f64, resets_at: Option<SystemTime>) -> LimitWindow {
        LimitWindow {
            label: label.into(),
            used_percent,
            resets_at,
            length: Some(if label == "5-hour" { FIVE_HOURS } else { WEEK }),
        }
    }

    #[test]
    fn usage_reads_only_gemini_windows() {
        let status = usage(USAGE.as_bytes()).expect("parse");
        assert_eq!(status.pool, None);
        assert!(status.other_pools.is_empty());
        // Nothing used yet, so no reset until the first use.
        assert_eq!(
            status.windows,
            [
                limit("5-hour", 0.0, None),
                limit("Weekly", 25.0, at("2026-12-14T09:30:00Z")),
            ]
        );
        assert_eq!(status.email, None);
        assert_eq!(status.plan, None);
    }

    #[test]
    fn non_gemini_and_disabled_quotas_are_ignored() {
        let status = usage(USAGE_ARGON.as_bytes()).expect("parse");
        assert_eq!(status.pool, None);
        assert!(status.other_pools.is_empty());
        assert_eq!(
            status.windows,
            [
                limit("5-hour", 100.0, None),
                limit("Weekly", 50.0, at("2026-12-14T09:30:00Z")),
            ]
        );

        // With only Argon and no Gemini buckets, there are no Gemini quotas to read.
        let mut only_argon = json(USAGE_ARGON);
        only_argon["command"]["data"]["groups"]
            .as_array_mut()
            .expect("groups")
            .truncate(1);
        assert!(usage(only_argon.to_string().as_bytes()).is_err());
    }

    /// `USAGE` with `bucket` added to its first group.
    fn with_bucket(bucket: serde_json::Value) -> Vec<u8> {
        let mut answer = json(USAGE);
        answer["command"]["data"]["groups"][0]["buckets"]
            .as_array_mut()
            .expect("buckets")
            .push(bucket);
        answer.to_string().into_bytes()
    }

    /// `USAGE` with Gemini's `gemini-weekly` replaced by `bucket`.
    fn replacing_gemini_weekly(bucket: serde_json::Value) -> Vec<u8> {
        let mut answer = json(USAGE);
        let buckets = answer["command"]["data"]["groups"][0]["buckets"]
            .as_array_mut()
            .expect("buckets");
        buckets.retain(|b| b.get("id").and_then(|v| v.as_str()) != Some("gemini-weekly"));
        buckets.push(bucket);
        answer.to_string().into_bytes()
    }

    #[test]
    fn unknown_and_disabled_quotas_are_left_out_and_known_ones_checked() {
        let expected = usage(USAGE.as_bytes()).expect("parse");
        for ignored in [
            r#"{"id": "future", "window": {}, "disabled": "unknown"}"#,
            r#"{"id": "gemini-argon-wtu-weekly", "window": "weekly", "remaining_fraction": 0.25}"#,
            r#"{"id": "3p-5h", "window": "5h", "remaining_fraction": 0.5}"#,
        ] {
            assert_eq!(
                usage(&with_bucket(json(ignored))).expect(ignored),
                expected,
                "{ignored}"
            );
        }
        let disabled_weekly = usage(&replacing_gemini_weekly(json(
            r#"{"id": "gemini-weekly", "disabled": true, "remaining_fraction": "unavailable"}"#,
        )))
        .expect("disabled gemini-weekly");
        assert_eq!(disabled_weekly.windows, [limit("5-hour", 0.0, None)]);

        let gemini_5h = json(USAGE)["command"]["data"]["groups"][0]["buckets"][0].clone();
        assert!(usage(&with_bucket(gemini_5h)).is_err());
        for invalid in [
            json(r#"{"id": "gemini-weekly", "window": "5h", "remaining_fraction": 1}"#),
            json(r#"{"id": "gemini-weekly", "window": "weekly", "remaining_fraction": true}"#),
            json(r#"{"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 1.01}"#),
            json(r#"{"id": "gemini-weekly", "window": "weekly", "remaining_fraction": -0.1}"#),
            json(r#"{"id": "gemini-weekly", "window": "weekly"}"#),
            json(
                r#"{"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 1, "disabled": "no"}"#,
            ),
            json(r#"{"window": "weekly", "remaining_fraction": 1}"#),
        ] {
            assert!(
                usage(&replacing_gemini_weekly(invalid.clone())).is_err(),
                "{invalid}"
            );
        }
        for time in [
            "2026-02-31T10:30:00Z",
            "2026-12-06T10:30:00Zgarbage",
            "2026-12-06T24:15:00Z",
            "2026-12-06 10:30:00Z",
            "bad",
        ] {
            let bucket = serde_json::json!({
                "id": "gemini-weekly",
                "window": "weekly",
                "remaining_fraction": 0,
                "reset_time": time,
            });
            assert!(usage(&replacing_gemini_weekly(bucket)).is_err(), "{time}");
        }
        let offset = serde_json::json!({
            "id": "gemini-weekly",
            "window": "weekly",
            "remaining_fraction": 1,
            "reset_time": "2028-02-29T03:02:03.123456+02:00",
        });
        let status = usage(&replacing_gemini_weekly(offset)).expect("parse");
        assert_eq!(
            status.windows[1].resets_at,
            at("2028-02-29T01:02:03.123456Z")
        );

        let mut failed = json(USAGE);
        failed["status"] = "ERROR".into();
        assert!(usage(failed.to_string().as_bytes()).is_err());
        let mut other_command = json(USAGE);
        other_command["command"]["name"] = "models".into();
        assert!(usage(other_command.to_string().as_bytes()).is_err());
        let mut only_unknown = json(USAGE);
        only_unknown["command"]["data"]["groups"] = json(
            r#"[{"buckets": [{"id": "future", "window": "weekly", "remaining_fraction": 1}]}]"#,
        );
        assert!(usage(only_unknown.to_string().as_bytes()).is_err());
        assert!(usage(b"not JSON").is_err());
    }

    /// `agy`, as the reader runs it: what it was run with is noted, and it answers as the real
    /// one does, from the files `FAKE_ANSWER` and `FAKE_ERRORS` name, exiting with
    /// `FAKE_STATUS`.
    const FAKE_CLI: &str = r#"#!/bin/sh
{
    echo "$*"
    echo "HOME=$HOME"
    echo "FILE=$AGY_CLI_FORCE_FILE_TOKEN_STORAGE"
    echo "NO_BROWSER=$NO_BROWSER"
    echo "UPDATE=$AGY_CLI_DISABLE_AUTO_UPDATE"
    echo "BROWSER=$BROWSER"
    echo "open=$(command -v open)"
    echo "xdg-open=$(command -v xdg-open)"
} > "$FAKE_LOG"
[ -f "$FAKE_ANSWER" ] && cat "$FAKE_ANSWER"
[ -f "$FAKE_ERRORS" ] && cat "$FAKE_ERRORS" >&2
exit "${FAKE_STATUS:-0}"
"#;

    struct FakeCli {
        dir: tempfile::TempDir,
        cli: Cli,
    }

    impl FakeCli {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("temp dir");
            let program = dir.path().join("agy");
            crate::browser::write_executable(&program, FAKE_CLI).expect("write the fake");
            FakeCli {
                cli: Cli {
                    program: Some(program),
                },
                dir,
            }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        /// The External account's agent, or, with a home, an account's.
        fn agent(&self, home: Option<&Path>) -> AgentCommand {
            let mut env: BTreeMap<String, String> = [
                ("FAKE_LOG", self.path("log")),
                ("FAKE_ANSWER", self.path("answer")),
                ("FAKE_ERRORS", self.path("errors")),
            ]
            .into_iter()
            .map(|(variable, path)| (variable.to_string(), path.to_string_lossy().into_owned()))
            .chain([("PATH".to_string(), "/usr/bin:/bin".to_string())])
            .collect();
            let mut env_remove = vec![
                HOME_VARIABLE.to_string(),
                FILE_STORAGE_VARIABLE.to_string(),
                CLI_FILE_STORAGE_VARIABLE.to_string(),
            ];
            if let Some(home) = home {
                env.insert(
                    HOME_VARIABLE.into(),
                    home.join(GEMINI_FOLDER).to_string_lossy().into_owned(),
                );
                env.insert(FILE_STORAGE_VARIABLE.into(), "1".into());
                env.insert(CLI_FILE_STORAGE_VARIABLE.into(), "1".into());
                env_remove.clear();
            }
            AgentCommand {
                env: env.into_iter().collect(),
                env_remove,
                ..AgentCommand::default()
            }
        }

        fn answer(&self, stdout: &str, stderr: &str, status: u8) -> AgentCommand {
            std::fs::write(self.path("answer"), stdout).expect("write");
            std::fs::write(self.path("errors"), stderr).expect("write");
            let mut agent = self.agent(None);
            agent.env.insert("FAKE_STATUS".into(), status.to_string());
            agent
        }

        fn log(&self) -> String {
            std::fs::read_to_string(self.path("log")).expect("the CLI's log")
        }
    }

    #[tokio::test]
    async fn the_external_account_reads_the_users_cli() {
        let fake = FakeCli::new();
        let folder = fake.path("reader");
        std::fs::write(fake.path("answer"), USAGE).expect("write");
        let found = read_with(fake.agent(None), &folder, &fake.cli)
            .await
            .expect("read");
        // The CLI's login says nothing of whether the ACP server is logged in.
        assert_eq!(found.logged_in, None);
        assert_eq!(found.status, usage(USAGE.as_bytes()).expect("parse"));
        let no_browser = folder.join("bin/open").to_string_lossy().into_owned();
        let no_xdg_open = folder.join("bin/xdg-open").to_string_lossy().into_owned();
        // Its own home and keychain, with no login page and no update.
        assert_eq!(
            fake.log(),
            format!(
                "usage --json\nHOME={}\nFILE=\nNO_BROWSER=true\nUPDATE=true\n\
                 BROWSER={no_browser}\nopen={no_browser}\nxdg-open={no_xdg_open}\n",
                std::env::var("HOME").unwrap_or_default()
            )
        );
    }

    #[tokio::test]
    async fn an_account_reads_the_cli_profile_in_its_home() {
        let fake = FakeCli::new();
        let home = fake.path("account");
        std::fs::write(fake.path("answer"), USAGE_ARGON).expect("write");
        let found = read_with(fake.agent(Some(&home)), &fake.path("reader"), &fake.cli)
            .await
            .expect("read");
        assert_eq!(
            found.status.windows,
            [
                limit("5-hour", 100.0, None),
                limit("Weekly", 50.0, at("2026-12-14T09:30:00Z")),
            ]
        );
        assert_eq!(found.status.pool, None);
        assert!(found.status.other_pools.is_empty());
        let log = fake.log();
        assert!(
            log.contains(&format!("\nHOME={}\nFILE=1\n", home.display())),
            "{log}"
        );
    }

    #[tokio::test]
    async fn what_the_cli_says_when_it_cant_read() {
        let fake = FakeCli::new();
        let folder = fake.path("reader");

        // Without a login, as the CLI 1.5.25 says it: nothing to read.
        let signed_out = fake.answer(
            "",
            "Error: Please sign in to view account usage. Launch the CLI without arguments to \
             sign in.\n",
            1,
        );
        let found = read_with(signed_out, &folder, &fake.cli)
            .await
            .expect("read");
        assert_eq!(found, Read::default());

        // A CLI from before `usage`, as it says of any command it doesn't know.
        let old = fake.answer(
            "",
            "Error: unexpected argument \"usage\".\nPrompts are read only from -p/--print, \
             -i/--prompt-interactive, or stdin, so this argument would have been ignored.\n",
            2,
        );
        let error = read_with(old, &folder, &fake.cli)
            .await
            .expect_err("an old CLI");
        assert!(format!("{error:#}").contains("1.5.22"), "{error:#}");

        let failed = fake.answer("", "warning\nError: quota service unavailable\n", 1);
        let error = read_with(failed, &folder, &fake.cli)
            .await
            .expect_err("a failure");
        assert!(
            format!("{error:#}").ends_with(": quota service unavailable"),
            "{error:#}"
        );

        let not_json = fake.answer("Usage: 25% used", "", 0);
        assert!(read_with(not_json, &folder, &fake.cli).await.is_err());

        let uninstalled = Cli { program: None };
        let error = read_with(fake.agent(None), &folder, &uninstalled)
            .await
            .expect_err("no CLI");
        assert!(
            format!("{error:#}").contains("isn't installed"),
            "{error:#}"
        );
    }

    #[test]
    fn its_key_login_is_one_of_its_methods() {
        let initialize: serde_json::Value = serde_json::from_str(INITIALIZE).expect("json");
        let methods: Vec<&str> = initialize["authMethods"]
            .as_array()
            .expect("methods")
            .iter()
            .filter_map(|method| method["id"].as_str())
            .collect();
        let key_login = description().key_login.expect("key login");
        assert!(methods.contains(&key_login.method.as_str()), "{methods:?}");
    }

    #[test]
    fn accounts_keep_their_login_in_their_home() {
        let mut command = AgentCommand {
            env: [
                ("GEMINI_API_KEY".to_string(), "outside".to_string()),
                ("GOOGLE_CLOUD_PROJECT".to_string(), "outside".to_string()),
            ]
            .into_iter()
            .collect(),
            ..AgentCommand::default()
        };
        let home = Path::new("/data/accounts/antigravity-acp/2");
        description().apply(
            &mut command,
            BTreeMap::new(),
            home,
            Some("key".into()),
            false,
        );
        assert_eq!(
            command.env.get("GEMINI_HOME").map(String::as_str),
            Some("/data/accounts/antigravity-acp/2/.gemini")
        );
        assert_eq!(
            command
                .env
                .get("AGY_ACP_FORCE_FILE_STORAGE")
                .map(String::as_str),
            Some("1")
        );
        assert_eq!(
            command
                .env
                .get("AGY_CLI_FORCE_FILE_TOKEN_STORAGE")
                .map(String::as_str),
            Some("1")
        );
        assert_eq!(
            command
                .env
                .get("AGY_CLI_DISABLE_AUTO_UPDATE")
                .map(String::as_str),
            Some("true")
        );
        assert_eq!(
            command.env.get("GEMINI_API_KEY").map(String::as_str),
            Some("key")
        );
        assert!(!command.env.contains_key("GOOGLE_CLOUD_PROJECT"));
        assert!(
            command
                .env_remove
                .contains(&"GOOGLE_CLOUD_PROJECT".to_string())
        );
        // Nothing names a login method before one is used.
        let description = description();
        assert!(description.home_files.is_empty());
        assert!(
            !description
                .settings_files
                .iter()
                .any(|path| path.contains("antigravity-acp"))
        );
    }

    #[test]
    fn uses_cli_acp_sharing_the_usage_profile() {
        let home = Path::new("/data/accounts/antigravity-acp/2");
        let original = AgentCommand {
            path: PathBuf::from("/registry/agy_acp_server.par"),
            args: vec!["--uid=".into()],
            ..AgentCommand::default()
        };

        let mut without_cli = original.clone();
        use_cli_acp_with(&mut without_cli, home, &Cli { program: None });
        assert_eq!(without_cli, original);

        let mut with_cli = original;
        let agy = PathBuf::from("/Users/me/.local/bin/agy");
        use_cli_acp_with(
            &mut with_cli,
            home,
            &Cli {
                program: Some(agy.clone()),
            },
        );
        assert_eq!(with_cli.path, agy);
        assert_eq!(
            with_cli.args,
            [
                "acp",
                "--disable-telemetry",
                "--gemini-dir",
                "/data/accounts/antigravity-acp/2/.gemini",
            ]
        );
    }
}
