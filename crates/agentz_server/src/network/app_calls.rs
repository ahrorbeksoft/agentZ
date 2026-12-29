//! Connected apps' calls (`POST /app/call`): Claude Code, claude.ai and the other apps the
//! user let in call agentZ's tools through the account's Worker (`site/web/worker/apps_mcp.ts`),
//! which sends each one down this machine's Cloud Relay tunnel with a credential it signed for
//! that call: who the app is, what it may do, and this machine alone. The signature proves the
//! user let the app in; what an app may do here is this server's own to decide, by the switch
//! in Sharing and by its table of tools (`server/tools/connected_apps.rs`).
//!
//! One plain request and one plain answer: `{tool, arguments}` in, MCP's `CallToolResult` out,
//! within the time apps wait ([`crate::server::APP_CALL_TIMEOUT`]). What's refused before a
//! tool runs is `{error}` with a status: 401 for the credential, 403 for a page's request or
//! the switch, 413, or 429 for too many calls at once.

use anyhow::{Context as _, Result, bail};
use projects::ConnectedAppId;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt as _, AsyncRead, AsyncReadExt as _, AsyncWrite,
    AsyncWriteExt as _, BufReader,
};

use super::Network;
use super::account_access::{AccessKey, AccessRefusal, SignedClaims, now_secs, signed};
use super::listener::HELLO_TIMEOUT;
use super::websocket::DRAIN_TIMEOUT;
use crate::server::{AppCall, AppLevel};

/// The path the Worker calls.
pub(super) const CALL_PATH: &str = "/app/call";
/// The version of this route a machine tells the Worker it takes; 0 says its switch is off.
/// Raised with a change an older Worker or machine wouldn't understand.
const ROUTE_VERSION: u32 = 1;
/// What the Worker's credentials for a call say they are. A device's say otherwise, so
/// neither passes for the other.
const CALL_TYPE: &str = "agentz-app-call";
const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 1024 * 1024;
const MAX_NAME_CHARS: usize = 60;

/// What an app call's credential says.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct AppClaims {
    typ: String,
    v: u32,
    acct: String,
    mach: String,
    exp: u64,
    pub(crate) app: ConnectedAppId,
    /// The name the app gave itself.
    pub(crate) name: String,
    pub(crate) access: AppLevel,
}

impl SignedClaims for AppClaims {
    const TYPE: &'static str = CALL_TYPE;

    fn header(&self) -> (&str, u32) {
        (&self.typ, self.v)
    }

    fn holder(&self) -> (&str, &str, u64) {
        (&self.mach, &self.acct, self.exp)
    }
}

/// Checks an app call's credential, as [`super::account_access::verify`] does a device's.
pub(crate) fn verify(
    credential: &str,
    key: &AccessKey,
    machine_id: &str,
    account_id: &str,
    now: u64,
) -> Result<AppClaims, AccessRefusal> {
    signed(credential, key, machine_id, account_id, now)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallBody {
    tool: String,
    #[serde(default)]
    arguments: Value,
}

/// A request refused before a tool ran: its status line and why.
struct Refused(&'static str, String);

fn refused(status: &'static str, why: impl Into<String>) -> Refused {
    Refused(status, why.into())
}

impl Network {
    /// What this machine tells the Worker of connected apps with every heartbeat.
    pub(super) fn apps_version(&self) -> u32 {
        match self.settings().connected_apps {
            true => ROUTE_VERSION,
            false => 0,
        }
    }

    fn verify_app_call(&self, credential: &str) -> Result<AppClaims, AccessRefusal> {
        let (key, account) = self.relay_access_key().ok_or(AccessRefusal::NotLinked)?;
        let machine = self
            .server_identity()
            .ok_or(AccessRefusal::NotLinked)?
            .machine_id;
        verify(credential, &key, &machine, &account, now_secs())
    }
}

/// Answers one call. `cloudflared` hands it over on 127.0.0.1.
pub(super) async fn serve(
    network: Network,
    stream: impl AsyncRead + AsyncWrite + Unpin,
) -> Result<()> {
    let mut stream = BufReader::new(stream);
    let head = tokio::time::timeout(HELLO_TIMEOUT, read_head(&mut stream))
        .await
        .context("its request didn't end")??;
    // Decided before the body is looked at, and answered once it's read.
    let claims = admitted(&network, &head);
    let body = tokio::time::timeout(HELLO_TIMEOUT, read_body(&mut stream, &head, claims.is_ok()))
        .await
        .context("its body didn't end")??;
    let answer = match (claims, body) {
        (Err(refused), _) => Err(refused),
        (Ok(_), None) => Err(refused("413 Content Too Large", "The call is over 1 MB.")),
        (Ok(claims), Some(body)) => call(&network, claims, &body).await,
    };
    let (status, body) = match answer {
        Ok(result) => ("200 OK", result),
        Err(Refused(status, error)) => {
            log::info!("refused a connected app's call: {error}");
            (status, json!({ "error": error }))
        }
    };
    let body = body.to_string();
    let head = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
         cache-control: no-store\r\nconnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.shutdown().await?;
    // Closing with a body too long left unread would reset the connection and lose the answer.
    let mut rest = tokio::io::sink();
    if tokio::time::timeout(DRAIN_TIMEOUT, tokio::io::copy(&mut stream, &mut rest))
        .await
        .is_err()
    {
        log::debug!("a connected app's call kept its connection open");
    }
    Ok(())
}

/// Whose call it is, once its credential and this machine's switch let it in.
fn admitted(network: &Network, head: &Head) -> Result<AppClaims, Refused> {
    if head.method != "POST" {
        return Err(refused("405 Method Not Allowed", "Use POST."));
    }
    // The Worker sends none; a page in a browser always does.
    if head.header("origin").is_some() {
        return Err(refused("403 Forbidden", "Pages can't call agentZ's tools."));
    }
    let credential = head
        .header("authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .unwrap_or_default();
    let claims = network
        .verify_app_call(credential)
        .map_err(|refusal| refused("401 Unauthorized", refusal.message()))?;
    if !network.settings().connected_apps {
        return Err(refused(
            "403 Forbidden",
            "This machine lets no connected apps in. The user can change that in Settings › \
             Sharing.",
        ));
    }
    Ok(claims)
}

async fn call(network: &Network, claims: AppClaims, body: &[u8]) -> Result<Value, Refused> {
    let CallBody { tool, arguments } = serde_json::from_slice(body)
        .map_err(|error| refused("400 Bad Request", format!("That isn't a call: {error}")))?;
    let server = network
        .server()
        .ok_or_else(|| refused("503 Service Unavailable", "The server is starting."))?;
    let name: String = claims
        .name
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_NAME_CHARS)
        .collect();
    let call = AppCall {
        app: claims.app,
        name,
        access: claims.access,
        tool,
        arguments,
    };
    server
        .call_for_app(call)
        .await
        .map_err(|busy| refused("429 Too Many Requests", busy))
}

struct Head {
    method: String,
    headers: Vec<(String, String)>,
}

impl Head {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }
}

async fn read_head(stream: &mut (impl AsyncBufRead + Unpin)) -> Result<Head> {
    let mut head = String::new();
    loop {
        let before = head.len();
        // The limit is on what one line can add, so a line without an end is cut off too.
        let read = (&mut *stream)
            .take((MAX_HEAD + 1 - before) as u64)
            .read_line(&mut head)
            .await?;
        anyhow::ensure!(read > 0, "it closed mid-request");
        anyhow::ensure!(head.len() <= MAX_HEAD, "its headers are too long");
        if matches!(&head[before..], "\r\n" | "\n") {
            break;
        }
    }
    let mut lines = head.lines();
    let method = lines
        .next()
        .and_then(|line| line.split_whitespace().next())
        .context("an empty request")?
        .to_string();
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    Ok(Head { method, headers })
}

/// The request's body, by its length or in chunks as `cloudflared` may pass it on; `None` when
/// it's over [`MAX_BODY`]. One that isn't to be kept is read past, so a stranger's takes no
/// memory, and a kept one takes it as it comes.
async fn read_body(
    stream: &mut (impl AsyncBufRead + Unpin),
    head: &Head,
    keep: bool,
) -> Result<Option<Vec<u8>>> {
    let chunked = match head.header("transfer-encoding") {
        Some(encoding) if encoding.eq_ignore_ascii_case("chunked") => true,
        Some(encoding) => bail!("its body's encoding is {encoding}"),
        None => false,
    };
    let mut body = Vec::new();
    if !chunked {
        let length: usize = match head.header("content-length") {
            Some(length) => length.parse().context("its body's length")?,
            None => 0,
        };
        if length > MAX_BODY {
            return Ok(None);
        }
        read_part(stream, length, keep.then_some(&mut body)).await?;
        return Ok(Some(body));
    }
    let mut total = 0;
    loop {
        let size = read_short_line(stream).await?;
        let size = size.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size, 16).context("a chunk's length")?;
        if size == 0 {
            break;
        }
        if size > MAX_BODY - total {
            return Ok(None);
        }
        total += size;
        read_part(stream, size, keep.then_some(&mut body)).await?;
        anyhow::ensure!(
            read_short_line(stream).await?.is_empty(),
            "a chunk runs on past its length"
        );
    }
    // Trailers, to the blank line that ends them.
    while !read_short_line(stream).await?.is_empty() {}
    Ok(Some(body))
}

async fn read_part(
    stream: &mut (impl AsyncBufRead + Unpin),
    length: usize,
    into: Option<&mut Vec<u8>>,
) -> Result<()> {
    let mut part = (&mut *stream).take(length as u64);
    let read = match into {
        Some(body) => part.read_to_end(body).await? as u64,
        None => tokio::io::copy(&mut part, &mut tokio::io::sink()).await?,
    };
    anyhow::ensure!(read == length as u64, "its body ended early");
    Ok(())
}

async fn read_short_line(stream: &mut (impl AsyncBufRead + Unpin)) -> Result<String> {
    let mut line = String::new();
    (&mut *stream).take(1024).read_line(&mut line).await?;
    anyhow::ensure!(line.ends_with('\n'), "a line in its body has no end");
    Ok(line.trim_end().to_string())
}

#[cfg(test)]
impl super::TestSigner {
    /// A credential for a call of `app` on `machine`, as the Worker signs one.
    pub(crate) fn sign_app_call(
        &self,
        account: &str,
        machine: &str,
        app: ConnectedAppId,
        name: &str,
        access: &str,
        expires_in: i64,
    ) -> String {
        let now = now_secs();
        self.sign_claims(&json!({
            "typ": CALL_TYPE,
            "v": 1,
            "acct": account,
            "app": app,
            "name": name,
            "access": access,
            "mach": machine,
            "iat": now,
            "exp": now.saturating_add_signed(expires_in),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stranger's body is read to its end, for the answer to arrive, and none of it kept.
    #[tokio::test]
    async fn a_refused_calls_body_is_read_past() {
        for (header, body) in [
            ("content-length", "hello"),
            ("transfer-encoding", "5\r\nhello\r\n0\r\n\r\n"),
        ] {
            let value = match header {
                "content-length" => "5",
                _ => "chunked",
            };
            let head = Head {
                method: "POST".into(),
                headers: vec![(header.into(), value.into())],
            };
            for (keep, kept) in [(true, "hello"), (false, "")] {
                let sent = format!("{body}next");
                let mut stream = BufReader::new(sent.as_bytes());
                let read = read_body(&mut stream, &head, keep).await.expect("a body");
                assert_eq!(read.expect("not too long"), kept.as_bytes());
                let mut rest = String::new();
                stream.read_to_string(&mut rest).await.expect("the rest");
                assert_eq!(rest, "next");
            }
        }
    }
}
