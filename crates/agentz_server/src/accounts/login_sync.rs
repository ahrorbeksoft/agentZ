//! What of an account's login goes to the user's other machines (design/account-sync), as an
//! agent's description names it, and how each side keeps it in the account's folder.
//!
//! This is the user's exception (December 13, 2026) to agentZ never copying or renewing an
//! agent's stored login, for these alone: Claude's long-lived token (`claude setup-token`),
//! Devin's `credentials.toml`, Codex's `auth.json` (renewed by Codex on the source only, and
//! sent with `tokens.refresh_token` set to `""` so no target can spend the source's single-use
//! refresh token) and API keys. Antigravity's login never leaves its machine.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentz_protocol::account_sync::{LoginCopy, LoginSyncSupport, PullAccess, SyncedFile};
use anyhow::{Context as _, Result, bail};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::descriptions::{inside, remove_file};

/// The long-lived token made for an account's other machines: on the source, as made; on a
/// target, as run in [`TokenLogin::variable`].
pub const LONG_LIVED_TOKEN_FILE: &str = "agentz-long-lived-token";
/// On the source: each target's token for pulling, by machine id.
const TARGET_TOKENS_FILE: &str = "agentz-sync-targets.json";
/// On a target: how it reaches the source for the latest login.
const PULL_ACCESS_FILE: &str = "agentz-sync-source.json";
/// The source has Codex renew its login this long before the access token expires.
const RENEW_BEFORE_EXPIRY: Duration = Duration::from_secs(60 * 60);
/// A target asks for a renewed Codex login this long before its copy expires.
pub const PULL_BEFORE_EXPIRY: Duration = Duration::from_secs(30 * 60);
/// Codex renews its login itself once `last_refresh` is 8 days old; the source has it renew a
/// day before, so the copies never carry a login Codex would want to renew.
const RENEW_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// What of an account's login syncs, in an agent's description. A custom agent names it in
/// `agents/custom.json`, under `accounts`: `"login_sync": {"token": {…}}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginSync {
    /// Only an account that logs in with a key agentZ keeps syncs: its key.
    #[default]
    KeyAccounts,
    /// Never, key or not: Antigravity's login stays on its machine (the user's spec).
    Never,
    /// A long-lived token the agent's CLI makes in a terminal on the source (Claude's
    /// `setup-token`), which targets run in a variable.
    Token(TokenLogin),
    /// These files of the login, by their path in a home, copied as they are (Devin's
    /// `credentials.toml`).
    Files(Vec<String>),
    /// Codex's `auth.json`, at this path in a home: renewed by Codex on the source alone, and
    /// sent with `tokens.refresh_token` set to `""`, never left out, which Codex couldn't read.
    CodexAuth(String),
}

/// How the agent's CLI makes a long-lived token, and how a target runs it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TokenLogin {
    /// A path, or a name looked up on `PATH`. Without one, the agent's own program runs, with
    /// `args` in place of its arguments, or after them with `after_agent_args`.
    pub program: Option<String>,
    pub args: Vec<String>,
    pub after_agent_args: bool,
    /// The variable the agent takes the token from: `CLAUDE_CODE_OAUTH_TOKEN`.
    pub variable: String,
    /// What the token starts with, to find it in what the command printed.
    pub prefix: String,
}

impl LoginSync {
    pub fn support(&self) -> LoginSyncSupport {
        match self {
            LoginSync::Never => LoginSyncSupport::Never,
            LoginSync::KeyAccounts => LoginSyncSupport::KeyAccounts,
            LoginSync::Token(_) | LoginSync::Files(_) | LoginSync::CodexAuth(_) => {
                LoginSyncSupport::Always
            }
        }
    }

    /// The long-lived token's command, when the agent's sync needs one made.
    pub fn token_login(&self, logs_in_with_key: bool) -> Option<&TokenLogin> {
        match self {
            LoginSync::Token(token) if !logs_in_with_key => Some(token),
            _ => None,
        }
    }

    /// The login a target of the account in `home` is sent, or `None` while there's none to
    /// send: no long-lived token made yet, or no login stored.
    pub fn export(&self, home: &Path, logs_in_with_key: bool) -> Result<Option<LoginCopy>> {
        if let LoginSync::Never = self {
            bail!("this agent's login never leaves its machine");
        }
        if logs_in_with_key {
            return Ok(super::stored_key(home)?.map(LoginCopy::Key));
        }
        match self {
            LoginSync::Never => bail!("this agent's login never leaves its machine"),
            LoginSync::KeyAccounts => bail!("only an account that logs in with an API key syncs"),
            LoginSync::Token(_) => Ok(read_optional(&home.join(LONG_LIVED_TOKEN_FILE))?
                .map(|token| token.trim().to_string())
                .filter(|token| !token.is_empty())
                .map(LoginCopy::Token)),
            LoginSync::Files(paths) => {
                let mut files = Vec::new();
                for path in paths {
                    let Some(contents) = read_optional(&inside(home, path)?)? else {
                        return Ok(None);
                    };
                    files.push(SyncedFile {
                        path: path.clone(),
                        contents,
                    });
                }
                Ok(Some(LoginCopy::Files(files)))
            }
            LoginSync::CodexAuth(path) => {
                let Some(auth) = read_optional(&inside(home, path)?)? else {
                    return Ok(None);
                };
                Ok(Some(LoginCopy::Files(vec![SyncedFile {
                    path: path.clone(),
                    contents: blank_refresh_token(&auth)?,
                }])))
            }
        }
    }

    /// Keeps a login sent to the target account in `home`, each file only for the user to
    /// read, as agents keep their own. Returns whether the account now logs in with a key.
    pub fn store(&self, home: &Path, copy: &LoginCopy) -> Result<bool> {
        if let LoginSync::Never = self {
            bail!("this agent's login never leaves its machine");
        }
        match copy {
            LoginCopy::Key(key) => {
                super::store_key(home, Some(key))?;
                Ok(true)
            }
            LoginCopy::Token(token) => {
                anyhow::ensure!(
                    matches!(self, LoginSync::Token(_)),
                    "this agent takes no long-lived token"
                );
                write_private(&home.join(LONG_LIVED_TOKEN_FILE), token)?;
                Ok(false)
            }
            LoginCopy::Files(files) => {
                let allowed: Vec<&str> = match self {
                    LoginSync::Files(paths) => paths.iter().map(String::as_str).collect(),
                    LoginSync::CodexAuth(path) => vec![path.as_str()],
                    _ => Vec::new(),
                };
                for file in files {
                    anyhow::ensure!(
                        allowed.contains(&file.path.as_str()),
                        "{} isn't part of this agent's login",
                        file.path
                    );
                    write_private(&inside(home, &file.path)?, &file.contents)?;
                }
                Ok(false)
            }
        }
    }

    /// Deletes a synced login from the target account in `home`.
    pub fn forget(&self, home: &Path) -> Result<()> {
        remove_file(&home.join(LONG_LIVED_TOKEN_FILE))?;
        super::store_key(home, None)?;
        match self {
            LoginSync::Files(paths) => {
                for path in paths {
                    remove_file(&inside(home, path)?)?;
                }
            }
            LoginSync::CodexAuth(path) => remove_file(&inside(home, path)?)?,
            LoginSync::Token(_) | LoginSync::KeyAccounts | LoginSync::Never => {}
        }
        remove_file(&home.join(PULL_ACCESS_FILE))
    }

    /// The variable a target's agent takes its long-lived token from.
    pub fn token_variable(&self) -> Option<&str> {
        match self {
            LoginSync::Token(token) => Some(&token.variable),
            _ => None,
        }
    }

    /// The path of Codex's `auth.json` in a home.
    pub fn codex_auth(&self) -> Option<&str> {
        match self {
            LoginSync::CodexAuth(path) => Some(path),
            _ => None,
        }
    }
}

/// The long-lived token a target account in `home` runs on, if it was sent one.
pub fn synced_token(home: &Path) -> Result<Option<String>> {
    Ok(read_optional(&home.join(LONG_LIVED_TOKEN_FILE))?
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty()))
}

/// Keeps the long-lived token made on the source.
pub fn store_long_lived_token(home: &Path, token: &str) -> Result<()> {
    write_private(&home.join(LONG_LIVED_TOKEN_FILE), token)
}

/// The SHA-256 of a login, to tell when it changed.
pub fn login_sha256(copy: &LoginCopy) -> String {
    let bytes = serde_json::to_vec(copy).unwrap_or_default();
    crate::network::hex(&Sha256::digest(bytes))
}

/// The token a command that makes long-lived tokens printed: the last word starting with
/// `prefix`, as `claude setup-token` prints it. The terminal's text joins the rows a long line
/// wrapped onto.
pub fn find_token(text: &str, prefix: &str) -> Option<String> {
    if prefix.is_empty() {
        return None;
    }
    let start = text.rfind(prefix)?;
    let token: String = text[start..]
        .chars()
        .take_while(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | '~')
        })
        .collect();
    (token.len() > prefix.len()).then_some(token)
}

/// On the source: each target's pull token, by machine id.
pub fn target_tokens(home: &Path) -> Result<BTreeMap<String, String>> {
    match read_optional(&home.join(TARGET_TOKENS_FILE))? {
        Some(text) => serde_json::from_str(&text)
            .with_context(|| format!("reading {}", home.join(TARGET_TOKENS_FILE).display())),
        None => Ok(BTreeMap::new()),
    }
}

pub fn set_target_tokens(home: &Path, tokens: &BTreeMap<String, String>) -> Result<()> {
    let path = home.join(TARGET_TOKENS_FILE);
    if tokens.is_empty() {
        return remove_file(&path);
    }
    write_private(&path, &serde_json::to_string_pretty(tokens)?)
}

/// On a target: how it reaches the source.
pub fn pull_access(home: &Path) -> Result<Option<PullAccess>> {
    read_optional(&home.join(PULL_ACCESS_FILE))?
        .map(|text| serde_json::from_str(&text).context("reading how to reach the source"))
        .transpose()
}

pub fn set_pull_access(home: &Path, access: &PullAccess) -> Result<()> {
    write_private(
        &home.join(PULL_ACCESS_FILE),
        &serde_json::to_string_pretty(access)?,
    )
}

/// `auth.json` with `tokens.refresh_token` set to `""`: Codex reads it as a logged-in ChatGPT
/// account, and a target can never spend the source's refresh token, which works once. The
/// key is never left out (Codex then can't read the file), and `last_refresh` is kept.
pub fn blank_refresh_token(auth: &str) -> Result<String> {
    let mut json: serde_json::Value =
        serde_json::from_str(auth).context("Codex's auth.json isn't JSON")?;
    if let Some(tokens) = json
        .get_mut("tokens")
        .and_then(serde_json::Value::as_object_mut)
    {
        tokens.insert(
            "refresh_token".into(),
            serde_json::Value::String(String::new()),
        );
    }
    let mut text = serde_json::to_string_pretty(&json)?;
    text.push('\n');
    Ok(text)
}

/// What a Codex login says of its age.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CodexLogin {
    /// The access token's `exp`.
    pub expires_at: Option<SystemTime>,
    /// When Codex last renewed it.
    pub last_refresh: Option<SystemTime>,
}

impl CodexLogin {
    pub fn read(auth: &str) -> Self {
        let Ok(json) = serde_json::from_str::<serde_json::Value>(auth) else {
            return Self::default();
        };
        let expires_at = json
            .pointer("/tokens/access_token")
            .and_then(serde_json::Value::as_str)
            .and_then(jwt_expiry);
        let last_refresh = json
            .get("last_refresh")
            .and_then(serde_json::Value::as_str)
            .and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok())
            .map(SystemTime::from);
        Self {
            expires_at,
            last_refresh,
        }
    }

    /// Whether the source should have Codex renew it now: its access token ends within the
    /// hour, or Codex's own renewal is a day away.
    pub fn needs_renewal(&self, now: SystemTime) -> bool {
        let expiring = self
            .expires_at
            .is_some_and(|expires_at| expires_at <= now + RENEW_BEFORE_EXPIRY);
        let old = self.last_refresh.is_some_and(|last_refresh| {
            now.duration_since(last_refresh)
                .is_ok_and(|age| age >= RENEW_AFTER)
        });
        expiring || old
    }

    /// Whether a target's copy ends soon enough to ask the source for a renewed one.
    pub fn nears_expiry(&self, now: SystemTime) -> bool {
        self.expires_at
            .is_some_and(|expires_at| expires_at <= now + PULL_BEFORE_EXPIRY)
    }
}

/// A JWT's `exp`, read without checking its signature: only to know when to renew.
fn jwt_expiry(token: &str) -> Option<SystemTime> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let exp = claims.get("exp")?.as_f64()?;
    (exp > 0.).then(|| UNIX_EPOCH + Duration::from_secs_f64(exp))
}

fn read_optional(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// Writes a file only the user can read, replacing it whole, so an agent reading it never
/// sees half of it.
fn write_private(path: &Path, contents: &str) -> Result<()> {
    let folder = path.parent().context("a file has a folder")?;
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    let name = path
        .file_name()
        .context("a file has a name")?
        .to_string_lossy();
    let temporary = folder.join(format!(".{name}.agentz-sync"));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(&temporary)
        .with_context(|| format!("writing {}", temporary.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .with_context(|| format!("writing {}", temporary.display()))?;
    }
    std::io::Write::write_all(&mut file, contents.as_bytes())
        .with_context(|| format!("writing {}", temporary.display()))?;
    drop(file);
    std::fs::rename(&temporary, path).with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests;
