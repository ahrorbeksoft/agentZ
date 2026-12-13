//! What the Agent HTTPS exit (`network/exit.rs`) and the route to it (`exit_route.rs`) share:
//! reading an HTTP proxy request's head, its `Proxy-Authorization`, answering it, opening a
//! tunnel through another `CONNECT` proxy, and copying bytes both ways. Neither ends TLS or
//! reads what goes through a tunnel.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use base64::Engine as _;
use futures::FutureExt as _;
use futures::future::BoxFuture;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::TcpStream;

/// The most a request's or an answer's head may hold.
const MAX_HEAD: usize = 16 * 1024;
/// How long a client has to send its request, and an upstream to answer one.
pub(crate) const HEAD_TIMEOUT: Duration = Duration::from_secs(30);
/// How long connecting to a host may take.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Opens a TCP connection to a host and port. Tests point hosts at their own listeners.
pub(crate) type Dial =
    Arc<dyn Fn(String, u16) -> BoxFuture<'static, std::io::Result<TcpStream>> + Send + Sync>;

/// Connects to the host itself, as named.
pub(crate) fn direct_dial() -> Dial {
    Arc::new(|host: String, port: u16| {
        async move {
            match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host.as_str(), port)))
                .await
            {
                Ok(connected) => connected,
                Err(_) => Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("connecting to {host}:{port} timed out"),
                )),
            }
        }
        .boxed()
    })
}

/// A request's head: its request line and headers.
#[derive(Debug)]
pub(crate) struct RequestHead {
    pub method: String,
    pub target: String,
    pub version: String,
    pub headers: Vec<(String, String)>,
}

impl RequestHead {
    /// The first header of that name, whatever its case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The user and password of its `Proxy-Authorization: Basic …`.
    pub fn proxy_credentials(&self) -> Option<(String, String)> {
        let value = self.header("Proxy-Authorization")?.trim();
        let (scheme, encoded) = value.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("basic") {
            return None;
        }
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(encoded.trim())
            .ok()?;
        let decoded = String::from_utf8(decoded).ok()?;
        let (user, password) = decoded.split_once(':')?;
        Some((user.to_string(), password.to_string()))
    }

    /// The host and port a `CONNECT` asks for: `host:port`, or `[v6]:port`.
    pub fn connect_target(&self) -> Option<(String, u16)> {
        split_host_port(&self.target)
    }
}

/// `host:port` or `[v6]:port`, the host without its brackets.
pub(crate) fn split_host_port(target: &str) -> Option<(String, u16)> {
    let (host, port) = target.rsplit_once(':')?;
    let port = port.parse().ok()?;
    let host = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    (!host.is_empty()).then(|| (host.to_string(), port))
}

/// Reads a request's head, and the bytes that came after it.
pub(crate) async fn read_request<S: AsyncRead + Unpin>(
    stream: &mut S,
) -> Result<(RequestHead, Vec<u8>)> {
    let (head, rest) = read_head(stream).await?;
    let mut lines = head.split("\r\n");
    let request_line = lines.next().context("an empty request")?;
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        bail!("a malformed request line: {request_line:?}");
    };
    let headers = lines
        .filter(|line| !line.is_empty())
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.trim().to_string(), value.trim().to_string()))
        })
        .collect();
    Ok((
        RequestHead {
            method: method.to_string(),
            target: target.to_string(),
            version: version.to_string(),
            headers,
        },
        rest,
    ))
}

/// Reads an answer's head: its status code, and the bytes that came after it.
pub(crate) async fn read_answer<S: AsyncRead + Unpin>(stream: &mut S) -> Result<(u16, Vec<u8>)> {
    let (head, rest) = read_head(stream).await?;
    let status_line = head.split("\r\n").next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .with_context(|| format!("a malformed answer: {status_line:?}"))?;
    Ok((status, rest))
}

async fn read_head<S: AsyncRead + Unpin>(stream: &mut S) -> Result<(String, Vec<u8>)> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0; 1024];
    loop {
        if let Some(end) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            let rest = buffer.split_off(end + 4);
            buffer.truncate(end);
            let head = String::from_utf8(buffer).context("a head that isn't UTF-8")?;
            return Ok((head, rest));
        }
        if buffer.len() > MAX_HEAD {
            bail!("a head over {MAX_HEAD} bytes");
        }
        let read = stream.read(&mut chunk).await.context("reading a head")?;
        if read == 0 {
            bail!("the connection closed before its head ended");
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
}

/// The answers a proxy gives besides a tunnel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    BadRequest,
    /// No credentials, or ones that don't work.
    AuthenticationRequired,
    /// A host off the list.
    Forbidden,
    MethodNotAllowed,
    /// The host, or the exit before it, couldn't be reached.
    BadGateway,
}

impl Refusal {
    fn status_line(self) -> &'static str {
        match self {
            Refusal::BadRequest => "400 Bad Request",
            Refusal::AuthenticationRequired => "407 Proxy Authentication Required",
            Refusal::Forbidden => "403 Forbidden",
            Refusal::MethodNotAllowed => "405 Method Not Allowed",
            Refusal::BadGateway => "502 Bad Gateway",
        }
    }
}

/// Answers with the refusal and nothing more.
pub(crate) async fn refuse<S: AsyncWrite + Unpin>(stream: &mut S, refusal: Refusal) -> Result<()> {
    let challenge = match refusal {
        Refusal::AuthenticationRequired => "Proxy-Authenticate: Basic realm=\"agentZ\"\r\n",
        _ => "",
    };
    let answer = format!(
        "HTTP/1.1 {}\r\n{challenge}Content-Length: 0\r\nConnection: close\r\n\r\n",
        refusal.status_line()
    );
    stream.write_all(answer.as_bytes()).await?;
    stream.shutdown().await.ok();
    Ok(())
}

/// Tells the client its tunnel is open.
pub(crate) async fn tunnel_opened<S: AsyncWrite + Unpin>(stream: &mut S) -> Result<()> {
    stream
        .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
        .await
        .context("answering the client")
}

/// A `CONNECT` through another proxy at `proxy`, as `user:password`, naming `account` in
/// [`agentz_protocol::https_exit::ACCOUNT_HEADER`]. Returns the tunnel and what came after the
/// proxy's answer, or the proxy's refusal.
pub(crate) async fn connect_through(
    mut proxy: TcpStream,
    host: &str,
    port: u16,
    credentials: (&str, &str),
    account: Option<&str>,
) -> Result<(TcpStream, Vec<u8>), ChainError> {
    let authorization = base64::engine::general_purpose::STANDARD
        .encode(format!("{}:{}", credentials.0, credentials.1));
    let target = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let account = account
        // A header value can't hold a line break.
        .map(|account| account.replace(['\r', '\n'], " "))
        .map(|account| {
            format!(
                "{}: {account}\r\n",
                agentz_protocol::https_exit::ACCOUNT_HEADER
            )
        })
        .unwrap_or_default();
    let request = format!(
        "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nProxy-Authorization: Basic \
         {authorization}\r\n{account}\r\n"
    );
    proxy
        .write_all(request.as_bytes())
        .await
        .map_err(|error| ChainError::Unreachable(anyhow!(error)))?;
    let (status, rest) = tokio::time::timeout(HEAD_TIMEOUT, read_answer(&mut proxy))
        .await
        .map_err(|_| ChainError::Unreachable(anyhow!("it didn't answer")))?
        .map_err(ChainError::Unreachable)?;
    match status {
        200..=299 => Ok((proxy, rest)),
        407 => Err(ChainError::Refused(
            "it refused this machine's credentials".into(),
        )),
        403 => Err(ChainError::Refused(format!(
            "it doesn't let {host} through"
        ))),
        status => Err(ChainError::HostUnreachable(format!(
            "it couldn't reach {host} ({status})"
        ))),
    }
}

/// Why a tunnel through an exit didn't open.
#[derive(Debug)]
pub(crate) enum ChainError {
    /// The exit didn't answer, or the connection to it failed.
    Unreachable(anyhow::Error),
    /// It answered and refused: the credentials or the host.
    Refused(String),
    /// It answered, but couldn't reach the host itself.
    HostUnreachable(String),
}

impl std::fmt::Display for ChainError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChainError::Unreachable(error) => write!(formatter, "{error:#}"),
            ChainError::Refused(reason) | ChainError::HostUnreachable(reason) => {
                formatter.write_str(reason)
            }
        }
    }
}

/// Copies bytes both ways until either side closes, after handing each side what was read
/// from the other beyond its head.
pub(crate) async fn splice(
    mut client: TcpStream,
    client_rest: Vec<u8>,
    mut upstream: TcpStream,
    upstream_rest: Vec<u8>,
) -> Result<()> {
    if !client_rest.is_empty() {
        upstream.write_all(&client_rest).await?;
    }
    if !upstream_rest.is_empty() {
        client.write_all(&upstream_rest).await?;
    }
    client.set_nodelay(true).ok();
    upstream.set_nodelay(true).ok();
    tokio::io::copy_bidirectional(&mut client, &mut upstream).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_a_connect_and_its_credentials() {
        let request = format!(
            "CONNECT api.anthropic.com:443 HTTP/1.1\r\nHost: api.anthropic.com:443\r\n\
             proxy-authorization: Basic {}\r\n\r\nhello",
            base64::engine::general_purpose::STANDARD.encode("proton:secret:with:colons")
        );
        let mut stream = request.as_bytes();
        let (head, rest) = read_request(&mut stream).await.expect("a request");
        assert_eq!(head.method, "CONNECT");
        assert_eq!(
            head.connect_target(),
            Some(("api.anthropic.com".to_string(), 443))
        );
        assert_eq!(
            head.proxy_credentials(),
            Some(("proton".to_string(), "secret:with:colons".to_string()))
        );
        assert_eq!(rest, b"hello");
        assert_eq!(
            split_host_port("[::1]:8080"),
            Some(("::1".to_string(), 8080))
        );
        assert_eq!(split_host_port(":443"), None);
    }
}
