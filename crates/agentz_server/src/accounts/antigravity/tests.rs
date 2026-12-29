//! Antigravity's description, its command, and its usage read with a fake `agy`.

use super::*;

/// What the ACP server 1.3.0 answered in a new home.
const INITIALIZE: &str = include_str!("../antigravity_reads/initialize.json");
/// `agy usage --json` for a login with some of each pool used, in the shape OpenUsage's
/// tests give it: Gemini's 5-hour window unused, with the epoch for its reset.
const USAGE: &str = include_str!("../antigravity_reads/usage.json");
/// With Argon's separate weekly allowance first, a used-up Gemini 5-hour window without a
/// reset, and a disabled window.
const USAGE_ARGON: &str = include_str!("../antigravity_reads/usage-argon.json");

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
fn usage_reads_each_pools_windows() {
    let status = usage(USAGE.as_bytes()).expect("parse");
    assert_eq!(status.pool.as_deref(), Some("Gemini Models"));
    // Nothing used of Gemini's 5-hour window yet, so no reset until the first use.
    assert_eq!(
        status.windows,
        [
            limit("5-hour", 0.0, None),
            limit("Weekly", 25.0, at("2026-12-14T09:30:00Z")),
        ]
    );
    assert_eq!(
        status.other_pools,
        [LimitPool {
            label: "Claude and GPT models".into(),
            windows: vec![
                limit("5-hour", 50.0, at("2026-12-08T11:02:03.123Z")),
                limit(
                    "Weekly",
                    (1.0 - 0.944977) * 100.0,
                    at("2026-12-14T05:30:00Z"),
                ),
            ],
        }]
    );
    assert_eq!(status.email, None);
    assert_eq!(status.plan, None);

    // A read without the third-party group still reads Gemini's, with no pools to tell apart.
    let mut gemini_only = json(USAGE);
    gemini_only["command"]["data"]["groups"]
        .as_array_mut()
        .expect("groups")
        .truncate(1);
    let status = usage(gemini_only.to_string().as_bytes()).expect("parse");
    assert_eq!(status.pool, None);
    assert!(status.other_pools.is_empty());
}

#[test]
fn unknown_and_disabled_quota_groups_are_ignored() {
    let status = usage(USAGE_ARGON.as_bytes()).expect("parse");
    assert_eq!(status.pool.as_deref(), Some("Gemini Models"));
    assert_eq!(
        status.windows,
        [
            limit("5-hour", 100.0, None),
            limit("Weekly", 50.0, at("2026-12-14T09:30:00Z")),
        ]
    );
    assert_eq!(
        status.other_pools,
        [LimitPool {
            label: "Claude and GPT models".into(),
            windows: vec![limit("Weekly", 0.0, None)],
        }]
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
    replacing_bucket(0, "gemini-weekly", bucket)
}

/// `USAGE` with the third-party `3p-weekly` replaced by `bucket`.
fn replacing_third_party_weekly(bucket: serde_json::Value) -> Vec<u8> {
    replacing_bucket(1, "3p-weekly", bucket)
}

fn replacing_bucket(group: usize, id: &str, bucket: serde_json::Value) -> Vec<u8> {
    let mut answer = json(USAGE);
    let buckets = answer["command"]["data"]["groups"][group]["buckets"]
        .as_array_mut()
        .expect("buckets");
    buckets.retain(|b| b.get("id").and_then(|v| v.as_str()) != Some(id));
    buckets.push(bucket);
    answer.to_string().into_bytes()
}

#[test]
fn unknown_and_disabled_quotas_are_left_out_and_known_ones_checked() {
    let expected = usage(USAGE.as_bytes()).expect("parse");
    for ignored in [
        r#"{"id": "future", "window": {}, "disabled": "unknown"}"#,
        r#"{"id": "gemini-argon-wtu-weekly", "window": "weekly", "remaining_fraction": 0.25}"#,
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

    for invalid in [
        json(r#"{"id": "3p-weekly", "window": "5h", "remaining_fraction": 1}"#),
        json(r#"{"id": "3p-weekly", "window": "weekly", "remaining_fraction": true}"#),
        json(r#"{"id": "3p-weekly", "window": "weekly", "remaining_fraction": 1.01}"#),
        json(r#"{"id": "3p-weekly", "window": "weekly"}"#),
    ] {
        assert!(
            usage(&replacing_third_party_weekly(invalid.clone())).is_err(),
            "{invalid}"
        );
    }

    let mut failed = json(USAGE);
    failed["status"] = "ERROR".into();
    assert!(usage(failed.to_string().as_bytes()).is_err());
    let mut other_command = json(USAGE);
    other_command["command"]["name"] = "models".into();
    assert!(usage(other_command.to_string().as_bytes()).is_err());
    let mut only_unknown = json(USAGE);
    only_unknown["command"]["data"]["groups"] =
        json(r#"[{"buckets": [{"id": "future", "window": "weekly", "remaining_fraction": 1}]}]"#);
    assert!(usage(only_unknown.to_string().as_bytes()).is_err());
    assert!(usage(b"not JSON").is_err());
}

/// `agy`, as the reader runs it: what it was run with, and the login it found, are noted,
/// and it answers as the real one does, from the files `FAKE_ANSWER` and `FAKE_ERRORS`
/// name, exiting with `FAKE_STATUS`.
#[cfg(unix)]
const FAKE_CLI: &str = r#"#!/bin/sh
{
    echo "$*"
    echo "HOME=$HOME"
    echo "PWD=$(pwd -P)"
    echo "LOGIN=$(cat "$HOME/.gemini/antigravity-cli/antigravity-oauth-token")"
    echo "FILE=$AGY_CLI_FORCE_FILE_TOKEN_STORAGE"
    echo "SSH=$SSH_CONNECTION"
    echo "NO_BROWSER=$NO_BROWSER"
    echo "UPDATE=$AGY_CLI_DISABLE_AUTO_UPDATE"
    echo "BROWSER=$BROWSER"
    echo "open=$(command -v open)"
    echo "xdg-open=$(command -v xdg-open)"
} > "$FAKE_LOG"
# A log of its own for the run, which `cli.log` then links to, as `agy` 1.5 leaves them.
if [ -n "$FAKE_CLI_LOG" ]; then
    mkdir -p "$HOME/.gemini/antigravity-cli/log"
    touch "$HOME/.gemini/antigravity-cli/log/$FAKE_CLI_LOG"
    ln -sfn "log/$FAKE_CLI_LOG" "$HOME/.gemini/antigravity-cli/cli.log"
fi
[ -f "$FAKE_ANSWER" ] && cat "$FAKE_ANSWER"
[ -f "$FAKE_ERRORS" ] && cat "$FAKE_ERRORS" >&2
exit "${FAKE_STATUS:-0}"
"#;

#[cfg(unix)]
struct FakeCli {
    dir: tempfile::TempDir,
    cli: Cli,
}

#[cfg(unix)]
impl FakeCli {
    #[allow(
        clippy::disallowed_methods,
        reason = "a test writing its stand-in, waiting on a `sh` that only writes it"
    )]
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let program = dir.path().join("agy");
        // Through a `sh`, so this process never holds it open for writing: one another test
        // starts meanwhile would inherit that, and running the fake then fails as "busy".
        let written = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg("printf %s \"$1\" > \"$0\" && chmod 755 \"$0\"")
            .arg(&program)
            .arg(FAKE_CLI)
            .status()
            .expect("start sh");
        assert!(written.success(), "write the fake");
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

    fn home(&self) -> PathBuf {
        self.path("account")
    }

    /// The account's agent, as the server prepares it.
    fn agent(&self) -> AgentCommand {
        let mut command = AgentCommand {
            env: [
                ("FAKE_LOG", self.path("log")),
                ("FAKE_ANSWER", self.path("answer")),
                ("FAKE_ERRORS", self.path("errors")),
            ]
            .into_iter()
            .map(|(variable, path)| (variable.to_string(), path.to_string_lossy().into_owned()))
            .chain([
                ("PATH".to_string(), "/usr/bin:/bin".to_string()),
                (SSH_VARIABLE.to_string(), String::new()),
            ])
            .collect(),
            ..AgentCommand::default()
        };
        description().apply(&mut command, BTreeMap::new(), &self.home(), None, false);
        prepare_with(&mut command, &self.home(), &self.cli);
        command
    }

    /// Gives the agent a login, as `agy acp` keeps it.
    fn log_in(&self, login: &str) {
        let file = login_file(&self.home());
        std::fs::create_dir_all(file.parent().expect("folder")).expect("create");
        std::fs::write(file, login).expect("write");
    }

    fn answer(&self, stdout: &str, stderr: &str, status: u8) -> AgentCommand {
        std::fs::write(self.path("answer"), stdout).expect("write");
        std::fs::write(self.path("errors"), stderr).expect("write");
        let mut agent = self.agent();
        agent.env.insert("FAKE_STATUS".into(), status.to_string());
        agent
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.path("log")).expect("the CLI's log")
    }
}

#[cfg(unix)]
#[tokio::test]
async fn an_account_reads_a_copy_of_its_login() {
    let fake = FakeCli::new();
    let folder = fake.path("reader");
    let home = fake.home();
    std::fs::write(fake.path("answer"), USAGE_ARGON).expect("write");
    fake.log_in("first");
    let found = read_with(fake.agent(), &folder, &fake.cli)
        .await
        .expect("read");
    // The CLI's login says nothing of whether the ACP server is logged in.
    assert_eq!(found.logged_in, None);
    assert_eq!(
        found.status.windows,
        [
            limit("5-hour", 100.0, None),
            limit("Weekly", 50.0, at("2026-12-14T09:30:00Z")),
        ]
    );
    let usage_home = home.join(USAGE_HOME);
    let no_browser = folder.join("bin/open").to_string_lossy().into_owned();
    let no_xdg_open = folder.join("bin/xdg-open").to_string_lossy().into_owned();
    // A home of its own with the agent's login in a file, believing it runs over SSH,
    // with no login page and no update.
    assert_eq!(
        fake.log(),
        format!(
            "usage --json\nHOME={usage}\nPWD={working}\nLOGIN=first\nFILE=1\n\
             SSH={STAND_IN_SSH_CONNECTION}\nNO_BROWSER=true\nUPDATE=true\n\
             BROWSER={no_browser}\nopen={no_browser}\nxdg-open={no_xdg_open}\n",
            usage = usage_home.display(),
            working = dunce::canonicalize(&usage_home)
                .expect("usage home")
                .display(),
        )
    );
    let copy = usage_login_file(&home);
    #[cfg(unix)]
    {
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(&copy).expect("the copy").permissions(),
        );
        assert_eq!(mode & 0o777, 0o600);
    }

    // What the CLI writes is its copy's, never the agent's login. The next read copies
    // the agent's login again, as it is then.
    std::fs::write(&copy, "renewed by the CLI").expect("write");
    assert_eq!(
        std::fs::read_to_string(login_file(&home)).expect("login"),
        "first"
    );
    fake.log_in("second");
    read_with(fake.agent(), &folder, &fake.cli)
        .await
        .expect("read");
    assert!(fake.log().contains("\nLOGIN=second\n"), "{}", fake.log());

    // Logged out, the copy goes and the CLI isn't run.
    std::fs::remove_file(login_file(&home)).expect("log out");
    std::fs::remove_file(fake.path("log")).expect("remove");
    let found = read_with(fake.agent(), &folder, &fake.cli)
        .await
        .expect("read");
    assert_eq!(found, Read::default());
    assert!(!copy.exists());
    assert!(!fake.path("log").exists());

    // And so it does as the account logs out.
    fake.log_in("third");
    read_with(fake.agent(), &folder, &fake.cli)
        .await
        .expect("read");
    assert!(copy.exists());
    Reader::AntigravityCli.logged_out(&home).expect("forget");
    assert!(!copy.exists());
    assert!(login_file(&home).exists());
    Reader::AntigravityCli
        .logged_out(&home)
        .expect("forget again");
}

fn file_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .expect("the folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[cfg(unix)]
#[tokio::test]
async fn each_read_deletes_the_cli_logs_before_the_current_one() {
    let fake = FakeCli::new();
    let folder = fake.path("reader");
    std::fs::write(fake.path("answer"), USAGE).expect("write");
    fake.log_in("login");
    let profile = fake.home().join(USAGE_HOME).join(".gemini/antigravity-cli");
    std::fs::create_dir_all(profile.join("log")).expect("create");
    std::fs::write(profile.join("log/notes.txt"), "").expect("write");
    for run in 1..=5 {
        let mut agent = fake.agent();
        agent.env.insert(
            "FAKE_CLI_LOG".into(),
            format!("cli-20261208_11560{run}.log"),
        );
        read_with(agent, &folder, &fake.cli).await.expect("read");
    }
    // The run before the last one's, which `cli.log` linked to as the last began, and the
    // last one's; and what isn't the CLI's log.
    assert_eq!(
        file_names(&profile.join("log")),
        [
            "cli-20261208_115604.log",
            "cli-20261208_115605.log",
            "notes.txt"
        ]
    );
    assert_eq!(
        std::fs::read_link(profile.join("cli.log")).expect("the link"),
        Path::new("log/cli-20261208_115605.log")
    );
    assert_eq!(
        std::fs::read_to_string(profile.join(LOGIN_FILE)).expect("the copy"),
        "login"
    );

    // Another run in the folder may be about to link `cli.log` to a log: none go meanwhile.
    let other_run = logs::UsageRun::start(&fake.home().join(USAGE_HOME));
    std::fs::write(profile.join("log/cli-20261208_115500.log"), "").expect("write");
    read_with(fake.agent(), &folder, &fake.cli)
        .await
        .expect("read");
    assert!(profile.join("log/cli-20261208_115500.log").exists());
    drop(other_run);
    read_with(fake.agent(), &folder, &fake.cli)
        .await
        .expect("read");
    assert!(!profile.join("log/cli-20261208_115500.log").exists());
}

#[cfg(unix)]
#[test]
fn starting_the_agent_deletes_the_logs_of_ended_runs() {
    let home = tempfile::tempdir().expect("temp dir");
    let profile = home.path().join(".gemini/antigravity-cli");
    let log = profile.join("log");
    std::fs::create_dir_all(&log).expect("create");
    // Above any system's highest process number, so surely not running. (Starting and
    // waiting for a process here would race the fake CLIs other tests write and run.)
    let ended_pid = i32::MAX - 1;
    let running = std::process::id();
    let names = [
        format!("acp-server-20261211_025022-{ended_pid}.log"),
        format!("acp-login-20261211_025024-{ended_pid}.log"),
        format!("acp-server-20261221_014355-{running}.log"),
        "cli-20261211_025053.log".to_string(),
        "notes.txt".to_string(),
    ];
    for name in &names {
        std::fs::write(log.join(name), "").expect("write");
    }
    std::fs::write(profile.join(LOGIN_FILE), "login").expect("write");

    prune_agent_logs(home.path());

    let mut kept = names[2..].to_vec();
    kept.sort();
    assert_eq!(file_names(&log), kept);
    assert_eq!(
        std::fs::read_to_string(profile.join(LOGIN_FILE)).expect("the login"),
        "login"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn what_the_cli_says_when_it_cant_read() {
    let fake = FakeCli::new();
    let folder = fake.path("reader");
    fake.log_in("login");

    // Its copy of the login refused, as the CLI 1.5.25 says it: nothing to read.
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
    let error = read_with(fake.agent(), &folder, &uninstalled)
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
        command.env.get("GEMINI_HOME").map(PathBuf::from),
        Some(home.join(".gemini"))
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
fn runs_cli_acp_believing_it_runs_over_ssh() {
    let home = Path::new("/data/accounts/antigravity-acp/2");
    let original = AgentCommand {
        path: PathBuf::from("/registry/agy_acp_server.par"),
        args: vec!["--uid=".into()],
        env: [(SSH_VARIABLE.to_string(), String::new())]
            .into_iter()
            .collect(),
        env_remove: vec!["ELECTRON_RUN_AS_NODE".into()],
    };

    let mut without_cli = original.clone();
    prepare_with(&mut without_cli, home, &Cli { program: None });
    assert_eq!(without_cli.path, original.path);
    assert_eq!(without_cli.args, original.args);
    assert_eq!(
        without_cli.env.get(SSH_VARIABLE).map(String::as_str),
        Some(STAND_IN_SSH_CONNECTION)
    );
    // Each once, the inherited ones it runs without.
    assert_eq!(
        without_cli.env_remove,
        [
            "ELECTRON_RUN_AS_NODE",
            "PYTHONUNBUFFERED",
            "CHROME_CRASHPAD_PIPE_NAME"
        ]
    );

    let mut with_cli = original;
    let agy = PathBuf::from("/Users/me/.local/bin/agy");
    with_cli
        .env
        .insert(SSH_VARIABLE.into(), "10.0.0.1 52000 10.0.0.2 22".into());
    prepare_with(
        &mut with_cli,
        home,
        &Cli {
            program: Some(agy.clone()),
        },
    );
    assert_eq!(with_cli.path, agy);
    let gemini_dir = home.join(".gemini").to_string_lossy().into_owned();
    assert_eq!(
        with_cli.args,
        [
            "acp".to_string(),
            "--disable-telemetry".to_string(),
            "--gemini-dir".to_string(),
            gemini_dir,
        ]
    );
    // A real connection's stays.
    assert_eq!(
        with_cli.env.get(SSH_VARIABLE).map(String::as_str),
        Some("10.0.0.1 52000 10.0.0.2 22")
    );
}

/// The registry ships the CLI itself now: agentZ runs the copy it installs and updates, not an
/// older `agy` the user has.
#[test]
fn runs_the_registrys_cli_over_the_users_agy() {
    let folder = tempfile::tempdir().expect("a folder");
    let registry_cli = folder.path().join("antigravity");
    std::fs::write(&registry_cli, "").expect("a stand-in CLI");
    let registry = AgentCommand {
        path: registry_cli.clone(),
        args: vec!["acp".into(), "--process-per-session".into()],
        env: Default::default(),
        env_remove: Vec::new(),
    };
    assert_eq!(Cli::find(&registry).program, Some(registry_cli.clone()));

    let home = Path::new("/data/accounts/antigravity-acp/2");
    let mut prepared = registry.clone();
    prepare(&mut prepared, home);
    assert_eq!(prepared.path, registry_cli);
    assert_eq!(prepared.args[..2], ["acp", "--disable-telemetry"]);

    // The older ACP server isn't the CLI: `agy` stands in for it, wherever it is.
    let older = AgentCommand {
        path: folder.path().join("agy_acp_server.par"),
        args: vec!["--uid=".into()],
        ..registry
    };
    std::fs::write(&older.path, "").expect("a stand-in server");
    assert_ne!(Cli::find(&older).program, Some(older.path.clone()));
}
