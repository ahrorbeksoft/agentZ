//! Google Antigravity's accounts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

use agentz_protocol::accounts::{AccountStatus, LimitPool, LimitWindow};
use agentz_protocol::agents::AgentCommand;
use agentz_protocol::models::ModelGrammar;
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use regex::Regex;
use serde::Deserialize;

use super::login_checks::account_command;
use super::readers::{Read, account_variable};
use super::{AgentDescription, KeyLogin, LoginCheck, LoginSync, Reader};

pub use logs::prune_agent_logs;

const HOME_VARIABLE: &str = "GEMINI_HOME";
const GEMINI_FOLDER: &str = ".gemini";
/// Read only by the registry's older `agy_acp_server`: `agy` 1.5 doesn't know it.
const FILE_STORAGE_VARIABLE: &str = "AGY_ACP_FORCE_FILE_STORAGE";
/// Google's Antigravity CLI, whose `acp` and `usage` share `$HOME/.gemini/antigravity-cli`
/// (1.5.22 and later).
const CLI: &str = "agy";
const CLI_USAGE: [&str; 2] = ["usage", "--json"];
/// Where its installer and Homebrew put it, which OpenUsage looks in, after the account's
/// `PATH`. The first is in the user's home.
const CLI_FOLDERS: [&str; 3] = [".local/bin", "/opt/homebrew/bin", "/usr/local/bin"];
const CLI_TIMEOUT: Duration = Duration::from_secs(30);
/// Keeps the login of `agy acp` and `agy usage` in a file in their profile, where it would
/// otherwise go to the keychain entry the user's own login is in (`agy acp` 1.5.26 logs "Using
/// file-based token storage because AGY_CLI_FORCE_FILE_TOKEN_STORAGE is set").
const CLI_FILE_STORAGE_VARIABLE: &str = "AGY_CLI_FORCE_FILE_TOKEN_STORAGE";
/// Keeps the CLI from replacing the user's binary under them.
const CLI_DISABLE_AUTO_UPDATE_VARIABLE: &str = "AGY_CLI_DISABLE_AUTO_UPDATE";
/// `agy` believes it runs over SSH with this set, as t3code has it believe: it then keeps
/// Google logins out of the keychain entry every profile shares (1.5 before 1.5.26 did so only
/// over SSH), never opens a browser itself, and logs in with Google only through
/// `agy acp --login` ([`GOOGLE_LOGIN`]).
const SSH_VARIABLE: &str = "SSH_CONNECTION";
/// What it's set to where the server's own environment has none. The server ignores it in an
/// environment it inherits ([`crate::browser::hands_pages_to_clients`]).
pub const STAND_IN_SSH_CONNECTION: &str = "127.0.0.1 0 127.0.0.1 0";
/// Variables it inherits that t3code takes away from it too, which agentZ doesn't set.
const INHERITED_VARIABLES: [&str; 3] = [
    "PYTHONUNBUFFERED",
    "ELECTRON_RUN_AS_NODE",
    // An inherited pipe whose owner exited makes a runtime print Crashpad errors (t3code).
    "CHROME_CRASHPAD_PIPE_NAME",
];
/// Its Google login, which `agy acp` refuses through `authenticate` while it believes it runs
/// over SSH ("No browser is available here"), and the terminal login it offers for it,
/// `agy acp --login`, which prints Google's link and reads back the code the page shows, with
/// no callback on this machine (t3code's `codeLogin`). The Google login runs that one.
pub const GOOGLE_LOGIN: &str = "oauth-personal";
pub const TERMINAL_LOGIN: &str = "terminal-login";
/// Where the CLI keeps a login in its profile with file storage on (t3code's `tokenPath`).
const CLI_PROFILE: &str = "antigravity-cli";
const LOGIN_FILE: &str = "antigravity-oauth-token";
/// The home `agy usage` runs in, in the account's home, with a copy of the agent's login
/// (t3code's `usage-home`).
const USAGE_HOME: &str = "usage-home";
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
/// account's home: `agy acp --gemini-dir <home>/.gemini` keeps them in
/// `.gemini/antigravity-cli`, while the registry's `agy_acp_server` reads `GEMINI_HOME` when
/// `agy` isn't installed. `agy usage --json` reads a copy of the login in [`USAGE_HOME`].
pub(super) fn description() -> AgentDescription {
    AgentDescription {
        home_variables: BTreeMap::from([(HOME_VARIABLE.into(), GEMINI_FOLDER.into())]),
        shared_folders: BTreeMap::new(),
        external_links: Vec::new(),
        // Without these, logins go to a keychain entry every home shares, where the user's own
        // is. With them, `agy acp` keeps its login in `.gemini/antigravity-cli` in the home, and
        // the fallback ACP server writes `.gemini/antigravity-acp/acp_token.json`.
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
            "GOOGLE_CLOUD_QUOTA_PROJECT",
            "GOOGLE_GENAI_USE_VERTEXAI",
            "GCLOUD_PROJECT",
            "CLOUDSDK_CORE_PROJECT",
            "AGY_ACP_ENABLE_OAUTH",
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
        commands_folders: Vec::new(),
        project_skills_folders: vec![".agents/skills".into()],
        project_instructions: vec!["AGENTS.md".into(), "GEMINI.md".into()],
        instructions_file: Some(".gemini/AGENTS.md".into()),
        // Logged out, `session/new` fails with "Authentication required".
        login_check: LoginCheck::Session,
        // Nothing over ACP gives the quota: the Antigravity CLI's `usage` does.
        reader: Some(Reader::AntigravityCli),
        // Google asks that Antigravity's quota not be polled on a timer (OpenUsage's
        // providers.md › Antigravity). It's still read at its resets, so no window shows
        // "Resetting" until the next turn (the user's word of December 19, 2026).
        no_usage_polling: true,
        // "Gemini API key" reads `GEMINI_API_KEY` when `authenticate` brings none.
        key_login: Some(KeyLogin {
            method: "gemini-api-key".into(),
            variable: "GEMINI_API_KEY".into(),
            reader: None,
        }),
        usage_page: None,
        history: Some(super::HistoryFiles {
            format: super::HistoryFormat::Antigravity,
            folder: ".gemini".into(),
            title_runs: false,
        }),
        // Its login never leaves its machine (the user's spec), not even a key.
        login_sync: LoginSync::Never,
        model_grammar: ModelGrammar::Plain,
    }
}

/// Prepares a registry Antigravity command for the account in `home`. With the CLI (the
/// registry's own, else `agy`, [`Cli::find`]), it runs `<cli> acp --disable-telemetry
/// --gemini-dir <home>/.gemini`, keeping its login in the account's `.gemini/antigravity-cli`
/// without overriding `HOME` for tools the agent runs.
/// Either way it believes it runs over SSH ([`SSH_VARIABLE`]), and runs without the variables
/// t3code takes from it.
pub fn prepare(command: &mut AgentCommand, home: &Path) {
    let cli = Cli::find(command);
    prepare_with(command, home, &cli);
}

fn prepare_with(command: &mut AgentCommand, home: &Path, cli: &Cli) {
    seems_remote(command);
    for variable in INHERITED_VARIABLES {
        if !command.env.contains_key(variable)
            && !command.env_remove.iter().any(|removed| removed == variable)
        {
            command.env_remove.push(variable.into());
        }
    }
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

/// Has the command believe it runs over SSH, keeping a real connection's `SSH_CONNECTION`.
fn seems_remote(command: &mut AgentCommand) {
    if account_variable(command, SSH_VARIABLE).is_none_or(|value| value.is_empty()) {
        command
            .env
            .insert(SSH_VARIABLE.into(), STAND_IN_SSH_CONNECTION.into());
    }
}

/// Reads the account's quota with `agy usage --json`, as OpenUsage reads Antigravity's: the
/// Antigravity CLI asks Google with its own login, which it renews itself, and agentZ never
/// reads or sends a login of its own. It runs on a copy of the agent's login, as t3code's
/// does, so its renewal never writes the login the agent runs on.
pub(super) async fn read(agent: AgentCommand, folder: &Path) -> Result<Read> {
    let cli = Cli::find(&agent);
    read_with(agent, folder, &cli).await
}

async fn read_with(mut agent: AgentCommand, folder: &Path, cli: &Cli) -> Result<Read> {
    let program = cli.program.as_ref().context(
        "the Antigravity CLI (`agy`) 1.5.22 or later, which reads Antigravity's usage, isn't \
         installed",
    )?;
    let home = account_home(&agent).context("the account's Antigravity has no home")?;
    // `agy` keeps its login in `$HOME/.gemini` whatever `GEMINI_HOME` says, so it reads in a
    // home of its own in the account's, with a copy of the agent's login there, copied for
    // each read so it follows the account's login (t3code's usage probe).
    let Some(usage_home) = copy_login(&home)? else {
        // Logged out: nothing to read, which says nothing of whether the agent is.
        return Ok(Read::default());
    };
    let _run = logs::UsageRun::start(&usage_home);
    agent
        .env
        .insert("HOME".into(), usage_home.to_string_lossy().into_owned());
    agent
        .env
        .insert(CLI_FILE_STORAGE_VARIABLE.into(), "1".into());
    seems_remote(&mut agent);
    let bin = folder.join("bin");
    std::fs::create_dir_all(&bin).with_context(|| format!("creating {}", bin.display()))?;
    let open = bin.join("open");
    for browser in [&open, &bin.join("xdg-open")] {
        crate::browser::write_executable(browser, NO_BROWSER)?;
    }
    let bin_text = bin.to_string_lossy().into_owned();
    let path = match account_variable(&agent, "PATH").filter(|path| !path.is_empty()) {
        Some(path) => format!("{bin_text}{}{path}", if cfg!(windows) { ";" } else { ":" }),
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
    command.current_dir(&usage_home);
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
            // Its copy of the login was refused, which says nothing of whether the agent is
            // logged in: there's nothing to read.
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

/// The agent's login in the account's `home`, as `agy acp --gemini-dir <home>/.gemini` keeps it.
fn login_file(home: &Path) -> PathBuf {
    home.join(GEMINI_FOLDER).join(CLI_PROFILE).join(LOGIN_FILE)
}

/// The copy of it `agy usage` reads, in [`USAGE_HOME`].
fn usage_login_file(home: &Path) -> PathBuf {
    login_file(&home.join(USAGE_HOME))
}

/// Copies the agent's login in the account's `home` to the usage home, returning that home, or
/// forgets the copy and returns `None` while the agent has no login. The user allowed this
/// copy for Antigravity only (December 10, 2026): agentZ copies no other agent's login.
fn copy_login(home: &Path) -> Result<Option<PathBuf>> {
    let login = login_file(home);
    if !login.is_file() {
        forget_usage_login(home)?;
        return Ok(None);
    }
    let copy = usage_login_file(home);
    let folder = copy.parent().context("the copy has a folder")?;
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    restrict(folder, 0o700)?;
    std::fs::copy(&login, &copy)
        .with_context(|| format!("copying {} to {}", login.display(), copy.display()))?;
    restrict(&copy, 0o600)?;
    Ok(Some(home.join(USAGE_HOME)))
}

#[cfg(unix)]
fn restrict(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .with_context(|| format!("restricting {}", path.display()))
}

#[cfg(windows)]
fn restrict(_path: &Path, _mode: u32) -> Result<()> {
    // Windows profiles already inherit user-only ACLs; POSIX modes don't exist there.
    Ok(())
}

/// Forgets the copy of the login the usage reads in the account's `home`, as the account logs
/// out.
pub(super) fn forget_usage_login(home: &Path) -> Result<()> {
    super::descriptions::remove_file(&usage_login_file(home))
}

fn account_home(agent: &AgentCommand) -> Option<PathBuf> {
    let value = account_variable(agent, HOME_VARIABLE).filter(|home| !home.is_empty())?;
    let path = Path::new(&value);
    if path.file_name() == Some(std::ffi::OsStr::new(GEMINI_FOLDER))
        && let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
    {
        return Some(parent.to_path_buf());
    }
    Some(PathBuf::from(value))
}

/// The Antigravity CLI.
struct Cli {
    /// `None` while it isn't installed.
    program: Option<PathBuf>,
}

impl Cli {
    /// The registry's own copy when the agent's command is the CLI (`antigravity acp`, as the
    /// registry ships it now), which agentZ installs and updates with the registry: run in
    /// its place, the user's `agy` kept an older version running and hid every update.
    /// Else (the registry's older `agy_acp_server`, without `usage` or `--gemini-dir`) `agy`
    /// on the account's `PATH`, or where its installer or Homebrew puts it.
    fn find(agent: &AgentCommand) -> Self {
        if agent.args.first().is_some_and(|arg| arg == "acp") && agent.path.is_file() {
            return Cli {
                program: Some(agent.path.clone()),
            };
        }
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

/// The quotas `agy usage` reports that agentZ shows: Gemini models' windows, and the
/// third-party Claude and GPT models' (Argon's separate allowance is ignored).
const QUOTAS: [Quota; 4] = [
    Quota::new("gemini-5h", Window::FiveHours, Pool::Gemini),
    Quota::new("gemini-weekly", Window::Weekly, Pool::Gemini),
    Quota::new("3p-5h", Window::FiveHours, Pool::ThirdParty),
    Quota::new("3p-weekly", Window::Weekly, Pool::ThirdParty),
];

struct Quota {
    id: &'static str,
    window: Window,
    pool: Pool,
}

impl Quota {
    const fn new(id: &'static str, window: Window, pool: Pool) -> Self {
        Quota { id, window, pool }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pool {
    Gemini,
    ThirdParty,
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
    /// The CLI's name for the models the group's quotas are for ("Gemini Models", "Claude and
    /// GPT models"), which labels the pool.
    name: Option<String>,
    /// Read one at a time: a quota agentZ doesn't know, or a disabled one, may be in any shape.
    buckets: Vec<serde_json::Map<String, serde_json::Value>>,
}

#[derive(Deserialize)]
struct UsageBucket {
    window: String,
    remaining_fraction: f64,
    reset_time: Option<String>,
}

/// The account's quotas in `agy usage --json`'s answer: Gemini's windows in its own pool, and
/// the third-party Claude and GPT models' in another. A known quota it can't read fails the
/// read, as in OpenUsage, so a change in the CLI's answer shows rather than a quota quietly
/// going missing.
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
    let mut gemini_pool = None;
    let mut third_party_pool = None;
    for group in answer.command.data.groups {
        for bucket in group.buckets {
            let id = bucket
                .get("id")
                .and_then(|id| id.as_str())
                .context("a quota in the Antigravity CLI's usage has no id")?;
            let Some(quota) = QUOTAS.iter().find(|quota| quota.id == id) else {
                continue;
            };
            let disabled = match bucket.get("disabled") {
                None | Some(serde_json::Value::Null) => false,
                Some(disabled) => disabled.as_bool().with_context(|| {
                    format!("the Antigravity CLI's {id} is disabled: {disabled}")
                })?,
            };
            if disabled {
                continue;
            }
            ensure!(
                found.iter().all(|(other, _)| other.id != id),
                "the Antigravity CLI reported {id} twice"
            );
            match quota.pool {
                Pool::Gemini => gemini_pool = gemini_pool.or(group.name.clone()),
                Pool::ThirdParty => third_party_pool = third_party_pool.or(group.name.clone()),
            }
            found.push((quota, window(quota, bucket)?));
        }
    }
    let windows = ordered_windows(Pool::Gemini, &found);
    ensure!(
        !windows.is_empty(),
        "the Antigravity CLI's usage has no Gemini quotas"
    );
    let third_party_windows = ordered_windows(Pool::ThirdParty, &found);
    let other_pools = if third_party_windows.is_empty() {
        Vec::new()
    } else {
        vec![LimitPool {
            label: third_party_pool.unwrap_or_else(|| "Claude models".into()),
            windows: third_party_windows,
        }]
    };
    Ok(AccountStatus {
        windows,
        pool: (!other_pools.is_empty())
            .then(|| gemini_pool.unwrap_or_else(|| "Gemini models".into())),
        other_pools,
        ..AccountStatus::default()
    })
}

fn ordered_windows(pool: Pool, found: &[(&Quota, LimitWindow)]) -> Vec<LimitWindow> {
    QUOTAS
        .iter()
        .filter(|quota| quota.pool == pool)
        .filter_map(|quota| {
            found
                .iter()
                .find(|(found, _)| found.id == quota.id)
                .map(|(_, window)| window.clone())
        })
        .collect()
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

mod logs;
#[cfg(test)]
mod tests;
