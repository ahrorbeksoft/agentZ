//! Claude Agent's accounts.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, SystemTime};

use agentz_protocol::accounts::{AccountStatus, ExtraUsage, LimitWindow};
use agentz_protocol::agents::AgentCommand;
use agentz_protocol::models::ModelGrammar;
use anyhow::{Context as _, Result, anyhow, bail};
use serde::Deserialize;

use super::login_checks::{account_command, run_with_account_env};
use super::quota::hours_name;
use super::readers::{Read, format_number};
use super::{
    AgentDescription, HistoryFiles, HistoryFormat, LoggedIn, LoginCheck, LoginSync, Reader,
    StatusCommand, TokenLogin,
};

const HOME_VARIABLE: &str = "CLAUDE_CONFIG_DIR";
/// The adapter runs Claude Code itself with the arguments around this one, as its terminal
/// logins do.
const CLI: &str = "--cli";
const AUTH_STATUS: [&str; 3] = ["auth", "status", "--json"];
/// Makes a long-lived login for the user's other machines (account sync): Claude's OAuth in
/// the browser, then the token printed, good for a year.
const SETUP_TOKEN: [&str; 1] = ["setup-token"];
/// Where Claude Code takes a long-lived token from, which no other login variable overrides.
const OAUTH_TOKEN_VARIABLE: &str = "CLAUDE_CODE_OAUTH_TOKEN";
/// How `setup-token`'s tokens start.
const OAUTH_TOKEN_PREFIX: &str = "sk-ant-oat01-";
/// Claude Code reading control requests from its input with no prompt, as the Agent SDK
/// starts it: nothing reaches the model. It keeps no session, starts no MCP servers, and runs
/// none of the user's hooks, which would take each read for a session starting (t3code's
/// capabilities probe).
const USAGE: [&str; 10] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--no-session-persistence",
    "--strict-mcp-config",
    "--settings",
    r#"{"disableAllHooks":true}"#,
];
/// What t3code's probe sets beside those: no claude.ai MCP servers, which aren't in any
/// settings file, and no looking for an IDE.
const USAGE_ENV: [(&str, &str); 3] = [
    ("ENABLE_CLAUDEAI_MCP_SERVERS", "false"),
    ("CLAUDE_CODE_AUTO_CONNECT_IDE", "0"),
    ("CLAUDE_CODE_IDE_SKIP_AUTO_INSTALL", "1"),
];
const USAGE_REQUEST: &str = "usage";
/// It asks Anthropic for the limits, in 1 to 4 seconds.
const USAGE_TIMEOUT: Duration = Duration::from_secs(30);
/// Each overrides the account's own login, as the adapter's own list of them says, or sends
/// it elsewhere: a gateway's `ANTHROPIC_BASE_URL` takes a subscription's requests to a server
/// that answers with its own key, and the others use another cloud's credentials.
const LOGIN_VARIABLES: [&str; 7] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
];
const SESSION_LENGTH: Duration = Duration::from_secs(5 * 60 * 60);
const WEEK_LENGTH: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Claude Code keeps everything in `CLAUDE_CONFIG_DIR`, or else `~/.claude` (and
/// `~/.claude.json`). Its keychain entry is named after that folder, so each home has its own
/// login.
pub(super) fn description() -> AgentDescription {
    AgentDescription {
        home_variables: BTreeMap::from([(HOME_VARIABLE.into(), String::new())]),
        shared_folders: BTreeMap::new(),
        external_links: Vec::new(),
        file_storage: BTreeMap::new(),
        home_files: BTreeMap::new(),
        // The model, permissions, hooks and environment. The login is in the keychain.
        settings_files: vec!["settings.json".into()],
        // What logs Claude Code in from its settings, over the account's own login: a
        // command that prints a key, another cloud's credentials, and the login variables in
        // its `env`. A copy with the user's `apiKeyHelper` logged every new account in with
        // the CLI's key.
        login_settings: BTreeMap::from([(
            "settings.json".into(),
            [
                "/apiKeyHelper",
                "/awsAuthRefresh",
                "/awsCredentialExport",
                "/forceLoginMethod",
                "/forceLoginOrgUUID",
            ]
            .into_iter()
            .map(String::from)
            .chain(
                LOGIN_VARIABLES
                    .iter()
                    .map(|variable| format!("/env/{variable}")),
            )
            .collect(),
        )]),
        normal_home: ".claude".into(),
        login_variables: LOGIN_VARIABLES.iter().copied().map(String::from).collect(),
        variables: BTreeMap::new(),
        // Its ACP v2 surface is behind this until it's done.
        acp_v2_variables: BTreeMap::from([("CLAUDE_AGENT_ACP_EXPERIMENTAL_V2".into(), "1".into())]),
        skills_folders: vec!["skills".into()],
        outside_skills_folders: Vec::new(),
        commands_folders: vec!["commands".into()],
        // Its sessions list the skills they load among their commands.
        project_skills_folders: vec![".claude/skills".into()],
        // Its CLAUDE.md, else AGENTS.md, in a project.
        project_instructions: vec!["CLAUDE.md".into(), "AGENTS.md".into()],
        // CLAUDE_CONFIG_DIR is the account's home itself.
        instructions_file: Some("CLAUDE.md".into()),
        // Its sessions open while it's logged out. `loggedIn` is also true on an API key or
        // another cloud's credentials.
        login_check: LoginCheck::Command(StatusCommand {
            program: None,
            args: cli_args(&AUTH_STATUS),
            after_agent_args: true,
            logged_in: LoggedIn::Pointer("/loggedIn".into()),
        }),
        reader: Some(Reader::ClaudeCode),
        // Its logins are Claude's own: in a terminal, or a gateway.
        key_login: None,
        usage_page: Some("https://claude.ai/settings/usage".into()),
        no_usage_polling: false,
        history: Some(HistoryFiles {
            format: HistoryFormat::ClaudeCode,
            folder: "projects".into(),
            title_runs: true,
        }),
        login_sync: LoginSync::Token(TokenLogin {
            program: None,
            args: cli_args(&SETUP_TOKEN),
            after_agent_args: true,
            variable: OAUTH_TOKEN_VARIABLE.into(),
            prefix: OAUTH_TOKEN_PREFIX.into(),
        }),
        model_grammar: ModelGrammar::Plain,
    }
}

fn cli_args(args: &[&str]) -> Vec<String> {
    std::iter::once(CLI)
        .chain(args.iter().copied())
        .map(String::from)
        .collect()
}

/// Reads the account: who's logged in from `auth status`, then the limits from `get_usage`,
/// which is what Claude Code's `/usage` shows, run in `folder`.
pub(super) async fn read(agent: AgentCommand, folder: &Path) -> Result<Read> {
    let args: Vec<String> = agent
        .args
        .iter()
        .cloned()
        .chain(cli_args(&AUTH_STATUS))
        .collect();
    // Logged out, it exits with 1 and still prints its status.
    let output = run_with_account_env(None, &args, agent.clone()).await?;
    let status: AuthStatus = serde_json::from_slice(&output.stdout)
        .context("`claude auth status` didn't print its status")?;
    if !status.logged_in {
        return Ok(Read {
            logged_in: Some(false),
            status: AccountStatus::default(),
        });
    }
    let usage = read_usage(&agent, folder).await?;
    let plan_name = plan_name(&agent, &status);
    let mut status = account_status(status, usage);
    status.plan = plan_name.or(status.plan);
    Ok(Read {
        logged_in: Some(true),
        status,
    })
}

/// The plan as Claude names it now, from the profile Claude Code keeps beside its settings:
/// since October 30, 2026 Max 5x is "Max" and Max 20x is "Ultra", while `auth status` says
/// "max" for both, and its `planTier` stays what it was at the login. `None` when there's no
/// profile of the account that's logged in, as with a long-lived token.
fn plan_name(agent: &AgentCommand, status: &AuthStatus) -> Option<String> {
    let path = Path::new(agent.env.get(HOME_VARIABLE)?).join(".claude.json");
    let text = match std::fs::read(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            log::warn!("reading {}: {error}", path.display());
            return None;
        }
    };
    let config: ClaudeConfig = serde_json::from_slice(&text)
        .inspect_err(|error| log::warn!("reading {}: {error}", path.display()))
        .ok()?;
    let profile = config.oauth_account?;
    // One left from an earlier login says nothing about this one.
    (profile.email_address == status.email)
        .then_some(profile.plan_display_name)
        .flatten()
        .filter(|name| !name.trim().is_empty())
}

async fn read_usage(agent: &AgentCommand, folder: &Path) -> Result<Usage> {
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    let args: Vec<String> = agent.args.iter().cloned().chain(cli_args(&USAGE)).collect();
    let request = serde_json::json!({
        "type": "control_request",
        "request_id": USAGE_REQUEST,
        "request": {"subtype": "get_usage", "skip_behaviors": true},
    });
    // At the end of its input it answers what it was asked, then quits.
    let input = child_process::input(format!("{request}\n").as_bytes())
        .context("asking Claude Code for its usage")?;
    let mut command = account_command(&agent.path, &args, agent);
    command.envs(USAGE_ENV).current_dir(folder).stdin(input);
    let child = command.spawn().context("starting Claude Code")?;
    let output = tokio::time::timeout(USAGE_TIMEOUT, child_process::wait_with_output(child))
        .await
        .map_err(|_| anyhow!("Claude Code didn't answer in {}s", USAGE_TIMEOUT.as_secs()))?
        .context("reading Claude Code's usage")?;
    usage_response(&output.stdout)
}

/// `claude auth status --json`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthStatus {
    logged_in: bool,
    email: Option<String>,
    /// "pro", "max", "team", … for a Claude login.
    subscription_type: Option<String>,
}

/// What agentZ reads of Claude Code's `.claude.json`, which holds no login.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeConfig {
    oauth_account: Option<Profile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    email_address: Option<String>,
    plan_display_name: Option<String>,
}

/// The `get_usage` answer, as the adapter's and t3code's `/usage` read it.
#[derive(Deserialize)]
struct Usage {
    subscription_type: Option<String>,
    #[serde(default)]
    rate_limits_available: bool,
    rate_limits: Option<RateLimits>,
}

#[derive(Deserialize)]
struct RateLimits {
    five_hour: Option<UsageWindow>,
    seven_day: Option<UsageWindow>,
    /// Weekly limits of single models, beside the one for all of them.
    #[serde(default)]
    model_scoped: Vec<ModelWindow>,
    #[serde(default)]
    extra_usage: Option<UsageCredits>,
}

/// Usage credits, which go on past the plan's limits. Amounts are in cents, and
/// `monthly_limit` is named so whatever the period.
#[derive(Deserialize)]
struct UsageCredits {
    #[serde(default)]
    is_enabled: bool,
    monthly_limit: Option<f64>,
    used_credits: Option<f64>,
    currency: Option<String>,
    /// Why they're off: "org_level_disabled".
    disabled_reason: Option<String>,
}

#[derive(Deserialize)]
struct UsageWindow {
    /// Percent used.
    utilization: Option<f64>,
    resets_at: Option<String>,
}

#[derive(Deserialize)]
struct ModelWindow {
    display_name: String,
    utilization: Option<f64>,
    resets_at: Option<String>,
}

/// The answer to agentZ's `get_usage` among the lines Claude Code printed.
fn usage_response(stdout: &[u8]) -> Result<Usage> {
    for line in stdout.split(|byte| *byte == b'\n') {
        let Ok(message) = serde_json::from_slice::<serde_json::Value>(line) else {
            continue;
        };
        let response = &message["response"];
        if message["type"] != "control_response" || response["request_id"] != USAGE_REQUEST {
            continue;
        }
        if response["subtype"] != "success" {
            bail!("Claude Code couldn't read the usage: {}", response["error"]);
        }
        return serde_json::from_value(response["response"].clone())
            .context("Claude Code's usage isn't in the expected shape");
    }
    bail!("Claude Code ended without its usage")
}

/// t3code's windows for Claude: the session and the week for all models, then each model's
/// week. A login with no limits (an API key) has none.
fn account_status(status: AuthStatus, usage: Usage) -> AccountStatus {
    let subscription = status.subscription_type.or(usage.subscription_type);
    let limits = usage.rate_limits.filter(|_| usage.rate_limits_available);
    let extra_usage = limits
        .as_ref()
        .and_then(|limits| usage_credits(subscription.as_deref()?, limits.extra_usage.as_ref()?));
    let windows = match limits {
        Some(limits) => {
            let windows = [
                (hours_name(SESSION_LENGTH), SESSION_LENGTH, limits.five_hour),
                ("Weekly".to_string(), WEEK_LENGTH, limits.seven_day),
            ]
            .into_iter()
            .filter_map(|(label, length, window)| {
                let window = window?;
                Some((label, length, window.utilization?, window.resets_at))
            });
            let model_windows = limits.model_scoped.into_iter().filter_map(|window| {
                Some((
                    format!("Weekly · {}", window.display_name),
                    WEEK_LENGTH,
                    window.utilization?,
                    window.resets_at,
                ))
            });
            windows
                .chain(model_windows)
                .map(|(label, length, used_percent, resets_at)| LimitWindow {
                    label,
                    used_percent,
                    // None until the window starts.
                    resets_at: resets_at
                        .as_deref()
                        .and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok())
                        .map(SystemTime::from),
                    length: Some(length),
                })
                .collect()
        }
        None => Vec::new(),
    };
    AccountStatus {
        email: status.email,
        plan: subscription.map(|plan| plan_label(&plan)),
        windows,
        extra_usage,
        ..AccountStatus::default()
    }
}

/// Claude Code's "Usage credits" in `/usage`: a Pro or Max login's whether they're on or not,
/// a team's only once they are.
fn usage_credits(subscription: &str, credits: &UsageCredits) -> Option<ExtraUsage> {
    if !is_personal_plan(subscription) && !matches!(subscription, "team" | "enterprise") {
        return None;
    }
    if !credits.is_enabled {
        return usage_credits_off(
            is_personal_plan(subscription),
            credits.disabled_reason.as_deref().and_then(why_off),
        );
    }
    let currency = credits.currency.as_deref().unwrap_or("USD");
    let amount = |minor: f64| {
        if has_no_smaller_unit(currency) {
            minor
        } else {
            minor / 100.
        }
    };
    usage_credits_line(
        is_personal_plan(subscription),
        credits.is_enabled,
        credits.monthly_limit.map(amount),
        credits.used_credits.map(amount),
        currency,
    )
}

/// Whether the plan is a person's own, by its name ("max", "Ultra") rather than a team's.
pub(super) fn is_personal_plan(plan: &str) -> bool {
    let name = plan.split_whitespace().next().unwrap_or_default();
    ["pro", "max", "ultra"]
        .iter()
        .any(|personal| name.eq_ignore_ascii_case(personal))
}

/// The usage credits' line, the same whether agentZ's reader or the running agent reported
/// them. The amounts are in the currency's main unit.
pub(super) fn usage_credits_line(
    is_personal: bool,
    is_enabled: bool,
    monthly_limit: Option<f64>,
    used: Option<f64>,
    currency: &str,
) -> Option<ExtraUsage> {
    let summary = match (is_enabled, monthly_limit, used) {
        (false, _, _) => return usage_credits_off(is_personal, None),
        (true, None, _) if is_personal => "Unlimited".to_string(),
        (true, None, Some(used)) => format!("{} spent", format_money(used, currency)),
        // Claude Code's `/usage` has the limit reset at the start of each month.
        (true, Some(limit), Some(used)) => format!(
            "{} of {} left this month",
            format_money(limit - used, currency),
            format_money(limit, currency)
        ),
        (true, _, None) => return None,
    };
    Some(ExtraUsage {
        label: "Usage credits".into(),
        summary,
        note: None,
    })
}

/// The line of usage credits that are off, and why where that's known. A team's is shown
/// only when something turned them off, not where they were never set up.
pub(super) fn usage_credits_off(is_personal: bool, why: Option<String>) -> Option<ExtraUsage> {
    if !is_personal && why.as_deref().is_none_or(|why| why == NOT_SET_UP) {
        return None;
    }
    Some(ExtraUsage {
        label: "Usage credits".into(),
        summary: "Off".into(),
        note: why,
    })
}

const NOT_SET_UP: &str = "Extra usage is not set up";

/// Why usage credits are off, by Claude Code's reason for it, in Claude Agent's words, which
/// its quota has (`OVERAGE_UNAVAILABLE` in its `quota-status.js`). `None` for one it doesn't
/// explain either.
fn why_off(reason: &str) -> Option<String> {
    let why = match reason {
        "overage_not_provisioned" => NOT_SET_UP,
        "org_level_disabled" | "org_service_level_disabled" => "Disabled by your organization",
        "org_level_disabled_until" => "Temporarily disabled by your organization",
        "seat_tier_level_disabled" => "Disabled for your seat tier",
        "member_level_disabled" => "Disabled for your account",
        "seat_tier_zero_credit_limit" => "Zero credit limit for your seat tier",
        "group_zero_credit_limit" => "Zero credit limit for your group",
        "member_zero_credit_limit" => "Zero credit limit for your account",
        "no_limits_configured" => "No extra usage limits configured",
        _ => return None,
    };
    Some(why.into())
}

/// Currencies whose smallest amount is a whole one: Claude Code's "cents" of them are too.
fn has_no_smaller_unit(currency: &str) -> bool {
    ["JPY", "KRW", "VND"]
        .iter()
        .any(|code| currency.eq_ignore_ascii_case(code))
}

/// Claude Code's way of writing an amount of money: "$228.60", "€5.00", "CHF 5.00", "¥500".
pub(super) fn format_money(amount: f64, currency: &str) -> String {
    let currency = currency.to_uppercase();
    let symbol = match currency.as_str() {
        "USD" => "$".to_string(),
        "EUR" => "€".to_string(),
        "GBP" => "£".to_string(),
        "JPY" => "¥".to_string(),
        "BRL" => "R$".to_string(),
        "CAD" => "CA$".to_string(),
        "AUD" => "A$".to_string(),
        "NZD" => "NZ$".to_string(),
        "SGD" => "S$".to_string(),
        _ => format!("{currency} "),
    };
    if has_no_smaller_unit(&currency) {
        return format!("{symbol}{}", format_number(amount, 0, false));
    }
    format!("{symbol}{}", format_number(amount, 2, true))
}

/// "pro" as "Pro", "max" as "Max".
fn plan_label(plan: &str) -> String {
    plan.split(['_', '-', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut letters = word.chars();
            letters
                .next()
                .map(|first| first.to_uppercase().chain(letters).collect())
                .unwrap_or_default()
        })
        .collect::<Vec<String>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTH_STATUS_FIXTURE: &str = include_str!("claude_reads/auth-status.json");
    const LOGGED_OUT: &str = include_str!("claude_reads/auth-status-logged-out.json");
    /// What Claude Code 2.1.287 printed for `get_usage` on a Pro account.
    const USAGE_FIXTURE: &str = include_str!("claude_reads/usage.jsonl");

    fn fixture_usage(change: impl FnOnce(&mut serde_json::Value)) -> String {
        let mut message: serde_json::Value =
            serde_json::from_str(USAGE_FIXTURE.trim()).expect("fixture");
        change(&mut message["response"]["response"]);
        message.to_string()
    }

    #[test]
    fn auth_status_and_usage_give_the_account() {
        let status = || serde_json::from_str::<AuthStatus>(AUTH_STATUS_FIXTURE).expect("status");
        assert!(status().logged_in);
        let logged_out: AuthStatus = serde_json::from_str(LOGGED_OUT).expect("status");
        assert!(!logged_out.logged_in);
        let usage = usage_response(USAGE_FIXTURE.as_bytes()).expect("usage");
        let account = account_status(status(), usage);
        assert_eq!(account.email.as_deref(), Some("work@example.com"));
        assert_eq!(account.plan.as_deref(), Some("Pro"));
        let week_resets = chrono::DateTime::parse_from_rfc3339("2026-10-10T22:00:00.194008Z")
            .map(SystemTime::from)
            .expect("time");
        assert_eq!(
            account.windows,
            [
                // Not started: nothing used, and no reset.
                LimitWindow {
                    label: "5-hour".into(),
                    used_percent: 0.,
                    resets_at: None,
                    length: Some(SESSION_LENGTH),
                },
                LimitWindow {
                    label: "Weekly".into(),
                    used_percent: 67.,
                    resets_at: Some(week_resets),
                    length: Some(WEEK_LENGTH),
                },
            ]
        );

        let with_model = fixture_usage(|usage| {
            usage["rate_limits"]["five_hour"]["utilization"] = 100.into();
            usage["rate_limits"]["five_hour"]["resets_at"] = "2026-10-07T17:00:00+00:00".into();
            usage["rate_limits"]["model_scoped"] = serde_json::json!([
                {"display_name": "Fable", "utilization": 12, "resets_at": "2026-10-10T22:00:00+00:00"},
                {"display_name": "Not read", "utilization": null, "resets_at": null},
            ]);
        });
        let usage = usage_response(with_model.as_bytes()).expect("usage");
        let account = account_status(status(), usage);
        let windows: Vec<(&str, f64, bool)> = account
            .windows
            .iter()
            .map(|window| {
                (
                    window.label.as_str(),
                    window.used_percent,
                    window.resets_at.is_some(),
                )
            })
            .collect();
        assert_eq!(
            windows,
            [
                ("5-hour", 100., true),
                ("Weekly", 67., true),
                ("Weekly · Fable", 12., true),
            ]
        );

        // An API key has no limits.
        let key =
            r#"{"loggedIn": true, "authMethod": "api_key", "apiKeySource": "ANTHROPIC_API_KEY"}"#;
        let no_limits = fixture_usage(|usage| {
            usage["subscription_type"] = serde_json::Value::Null;
            usage["rate_limits_available"] = false.into();
            usage["rate_limits"] = serde_json::Value::Null;
        });
        let account = account_status(
            serde_json::from_str(key).expect("status"),
            usage_response(no_limits.as_bytes()).expect("usage"),
        );
        assert_eq!(account, AccountStatus::default());

        let failed = r#"{"type":"control_response","response":{"subtype":"error","request_id":"usage","error":"offline"}}"#;
        assert!(usage_response(failed.as_bytes()).is_err());
        assert!(usage_response(b"").is_err());
    }

    #[test]
    fn usage_credits_are_read_as_claude_code_shows_them() {
        let status = || serde_json::from_str::<AuthStatus>(AUTH_STATUS_FIXTURE).expect("status");
        let summary = |subscription: &str, credits: serde_json::Value| {
            let usage = fixture_usage(|usage| {
                usage["subscription_type"] = subscription.into();
                usage["rate_limits"]["extra_usage"] = credits;
            });
            let mut status = status();
            status.subscription_type = None;
            account_status(status, usage_response(usage.as_bytes()).expect("usage"))
                .extra_usage
                .map(|credits| {
                    assert_eq!(credits.label, "Usage credits");
                    credits.summary
                })
        };
        // The captured Pro account has them off.
        let usage = usage_response(USAGE_FIXTURE.as_bytes()).expect("usage");
        assert_eq!(
            account_status(status(), usage).extra_usage,
            Some(ExtraUsage {
                label: "Usage credits".into(),
                summary: "Off".into(),
                note: None,
            })
        );
        let on = |limit: serde_json::Value, used: serde_json::Value, currency: &str| {
            serde_json::json!({"is_enabled": true, "monthly_limit": limit, "used_credits": used,
                "utilization": null, "currency": currency})
        };
        assert_eq!(
            summary("max", on(50000.into(), 27140.into(), "USD")).as_deref(),
            Some("$228.60 of $500.00 left this month")
        );
        assert_eq!(
            summary("pro", on(1000.into(), 1250.into(), "eur")).as_deref(),
            Some("€0.00 of €10.00 left this month")
        );
        assert_eq!(
            summary("team", on(500000.into(), 1200.into(), "JPY")).as_deref(),
            Some("¥498,800 of ¥500,000 left this month")
        );
        assert_eq!(
            summary("pro", on(serde_json::Value::Null, 1200.into(), "USD")).as_deref(),
            Some("Unlimited")
        );
        assert_eq!(
            summary(
                "enterprise",
                on(serde_json::Value::Null, 1200.into(), "CHF")
            )
            .as_deref(),
            Some("CHF 12.00 spent")
        );
        // A team's are shown only once they're on; other logins have none.
        let off = serde_json::json!({"is_enabled": false, "monthly_limit": null,
            "used_credits": null, "utilization": null});
        assert_eq!(summary("team", off.clone()), None);
        // Unless their organization turned them off, as the agent says too.
        let disabled = fixture_usage(|usage| {
            usage["subscription_type"] = "team".into();
            usage["rate_limits"]["extra_usage"] = off.clone();
            usage["rate_limits"]["extra_usage"]["disabled_reason"] = "org_level_disabled".into();
        });
        let mut team = status();
        team.subscription_type = None;
        assert_eq!(
            account_status(team, usage_response(disabled.as_bytes()).expect("usage")).extra_usage,
            Some(ExtraUsage {
                label: "Usage credits".into(),
                summary: "Off".into(),
                note: Some("Disabled by your organization".into()),
            })
        );
        assert_eq!(summary("free", off), None);
        assert_eq!(summary("max", serde_json::Value::Null), None);
    }

    #[test]
    fn plans_are_named_as_claude_does() {
        assert_eq!(plan_label("pro"), "Pro");
        assert_eq!(plan_label("max"), "Max");
        assert_eq!(plan_label("team_premium"), "Team Premium");
        assert_eq!(plan_label(""), "");
    }

    /// The adapter as the reader sees it: with `--cli`, Claude Code's `auth status` prints the
    /// captured status, and `-p` answers the captured usage after a line of its own. It writes
    /// down how it was run.
    const FAKE_ADAPTER: &str = r#"
import json, os, sys

reads = os.environ["CLAUDE_READS"]
args = sys.argv[1:]
assert args[0] == "--cli", args
if args[1:] == ["auth", "status", "--json"]:
    name = "auth-status-logged-out.json" if os.environ.get("CLAUDE_LOGGED_OUT") else "auth-status.json"
    with open(os.path.join(reads, name)) as file:
        status = json.load(file)
    print(json.dumps(status))
    sys.exit(0 if status["loggedIn"] else 1)
with open("run.json", "w") as file:
    json.dump({"args": args[1:], "env": {k: os.environ.get(k) for k in ["ENABLE_CLAUDEAI_MCP_SERVERS", "CLAUDE_CONFIG_DIR"]}}, file)
request = json.loads(sys.stdin.readline())
assert request["request"] == {"subtype": "get_usage", "skip_behaviors": True}, request
# Ends at the end of its input.
assert sys.stdin.read() == ""
print(json.dumps({"type": "system", "subtype": "status"}))
assert request["request_id"] == "usage", request
with open(os.path.join(reads, "usage.jsonl")) as file:
    sys.stdout.write(file.read())
"#;

    fn fake_adapter(dir: &Path) -> Option<AgentCommand> {
        let path = std::env::var_os("PATH")?;
        let python = std::env::split_paths(&path)
            .map(|dir| dir.join("python3"))
            .find(|candidate| candidate.is_file())?;
        let script = dir.join("fake_adapter.py");
        std::fs::write(&script, FAKE_ADAPTER).expect("write the fake");
        Some(AgentCommand {
            path: python,
            args: vec![script.to_string_lossy().into_owned()],
            env: [
                (
                    "CLAUDE_READS".to_string(),
                    concat!(env!("CARGO_MANIFEST_DIR"), "/src/accounts/claude_reads").into(),
                ),
                (
                    "CLAUDE_CONFIG_DIR".to_string(),
                    "/accounts/claude-acp/2".into(),
                ),
            ]
            .into_iter()
            .collect(),
            ..AgentCommand::default()
        })
    }

    #[tokio::test]
    async fn reads_claude_code_through_the_adapter() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = dir.path().join("reader");
        let Some(agent) = fake_adapter(dir.path()) else {
            return;
        };
        let LoginCheck::Command(login_check) = description().login_check else {
            panic!("Claude's sessions open logged out, so its status command tells");
        };
        assert!(login_check.run(agent.clone()).await.expect("check"));

        let found = read(agent.clone(), &folder).await.expect("read");
        assert_eq!(found.logged_in, Some(true));
        assert_eq!(found.status.email.as_deref(), Some("work@example.com"));
        assert_eq!(found.status.windows.len(), 2);
        let run: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(folder.join("run.json")).expect("run"))
                .expect("json");
        assert_eq!(run["args"], serde_json::json!(USAGE));
        assert_eq!(run["env"]["ENABLE_CLAUDEAI_MCP_SERVERS"], "false");
        assert_eq!(run["env"]["CLAUDE_CONFIG_DIR"], "/accounts/claude-acp/2");

        // Logged out, it doesn't ask for the usage.
        std::fs::remove_file(folder.join("run.json")).expect("remove");
        let mut logged_out = agent;
        logged_out
            .env
            .insert("CLAUDE_LOGGED_OUT".into(), "1".into());
        assert!(!login_check.run(logged_out.clone()).await.expect("check"));
        let found = read(logged_out, &folder).await.expect("read");
        assert_eq!(found.logged_in, Some(false));
        assert_eq!(found.status, AccountStatus::default());
        assert!(!folder.join("run.json").exists());
    }

    #[tokio::test]
    async fn the_plan_is_named_as_the_profile_names_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let Some(mut agent) = fake_adapter(dir.path()) else {
            return;
        };
        let home = dir.path().join("home");
        std::fs::create_dir(&home).expect("home");
        agent
            .env
            .insert(HOME_VARIABLE.into(), home.to_string_lossy().into_owned());
        let folder = dir.path().join("reader");
        let plan = async |config: Option<&str>| {
            if let Some(config) = config {
                std::fs::write(home.join(".claude.json"), config).expect("write");
            }
            let found = read(agent.clone(), &folder).await.expect("read");
            found.status.plan
        };
        // `auth status` names the plan while there's no profile.
        assert_eq!(plan(None).await.as_deref(), Some("Pro"));
        let ultra = r#"{"oauthAccount": {"emailAddress": "work@example.com",
            "organizationType": "claude_max", "planDisplayName": "Ultra"}}"#;
        assert_eq!(plan(Some(ultra)).await.as_deref(), Some("Ultra"));
        // Another login's, an older Claude Code's, or a file being written.
        for config in [
            r#"{"oauthAccount": {"emailAddress": "home@example.com", "planDisplayName": "Ultra"}}"#,
            r#"{"oauthAccount": {"emailAddress": "work@example.com"}}"#,
            r#"{"numStartups": 3}"#,
            r#"{"oauthAccount""#,
        ] {
            assert_eq!(plan(Some(config)).await.as_deref(), Some("Pro"), "{config}");
        }
    }

    #[test]
    fn accounts_get_their_own_config_folder() {
        let mut command = AgentCommand {
            env: [
                ("ANTHROPIC_API_KEY".to_string(), "sk-outside".to_string()),
                (
                    "ANTHROPIC_BASE_URL".to_string(),
                    "http://gateway.example".to_string(),
                ),
            ]
            .into_iter()
            .collect(),
            ..AgentCommand::default()
        };
        let home = Path::new("/data/accounts/claude-acp/2");
        description().apply(&mut command, BTreeMap::new(), home, None, false);
        assert_eq!(
            command.env.get("CLAUDE_CONFIG_DIR").map(String::as_str),
            Some("/data/accounts/claude-acp/2")
        );
        assert!(!command.env.contains_key("ANTHROPIC_API_KEY"));
        assert!(!command.env.contains_key("ANTHROPIC_BASE_URL"));
        assert!(
            command
                .env_remove
                .contains(&"CLAUDE_CODE_OAUTH_TOKEN".to_string())
        );
    }

    /// The user's CLI logs in with a key helper and a gateway; an account copying its
    /// settings gets neither, and keeps the rest.
    #[test]
    fn copied_settings_leave_the_login_behind() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (from, home) = (dir.path().join("from"), dir.path().join("home"));
        std::fs::create_dir_all(&from).expect("folder");
        let settings = serde_json::json!({
            "apiKeyHelper": "~/bin/key",
            "model": "opus",
            "env": {"ANTHROPIC_BASE_URL": "http://gateway.example", "DEBUG": "1"},
        });
        std::fs::write(from.join("settings.json"), settings.to_string()).expect("settings");
        description()
            .copy_settings_files(Some(&from), &home)
            .expect("copy");
        let copied: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(home.join("settings.json")).expect("copied"),
        )
        .expect("json");
        assert_eq!(
            copied,
            serde_json::json!({"model": "opus", "env": {"DEBUG": "1"}})
        );
    }
}
