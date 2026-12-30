//! `agentz-server`: the background process that runs agents for agentZ. It listens on a socket
//! in the data directory; the app starts it with `start`, clients on other machines reach it
//! through `proxy` over SSH, and `service install` has the system start it at boot.

use std::collections::BTreeMap;
#[cfg(unix)]
use std::io::IsTerminal as _;
#[cfg(unix)]
use std::os::fd::{AsFd as _, AsRawFd as _};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentz_protocol::agents::AgentId;
use agentz_protocol::{ClientKind, Request, Response, ToolCaller};
#[cfg(unix)]
use agentz_server::handoff::{HandedOver, Takeover};
use agentz_server::service::launcher::RESTART_DELAY;
use agentz_server::service::{self, ServiceDefinition};
use agentz_server::{AgentControl, CustomAgent, ServerConfig};
use anyhow::{Context as _, Result, bail};
use clap::{Parser, Subcommand};
use futures::FutureExt as _;
use projects::ThreadId;
use reqwest_client::ReqwestClient;
#[cfg(unix)]
use tokio::net::UnixListener;
use util::ResultExt as _;

#[cfg(target_os = "macos")]
mod helper_app;
mod local_connections;
#[cfg(windows)]
mod local_ipc;
mod mcp_bridge;
#[cfg(windows)]
mod outside_job;
mod pair_command;
mod proxy;
mod restart_command;
mod server_requests;
mod service_commands;
mod status;
mod update_command;
#[cfg(windows)]
mod windows_conpty;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const START_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a server waits for another that's starting: less than [`START_TIMEOUT`], so whoever
/// started this one hears why it didn't.
const LOCK_TIMEOUT: Duration = Duration::from_secs(8);
/// How long the pipe of a server that restarted into this one may still answer.
#[cfg(windows)]
const PIPE_CLOSES_WITHIN: Duration = Duration::from_secs(2);
/// How long a server started by a restart keeps trying to bind the pipe while the server
/// before lets go of it ([`restart_command`]).
#[cfg(windows)]
const BIND_RETRY_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Parser)]
#[command(
    name = "agentz-server",
    version,
    about = "Runs agents for agentZ in the background"
)]
struct Arguments {
    #[command(subcommand)]
    command: Option<Command>,
    /// Run in the app's helper by `open`, which can't return the exit status, so it's written
    /// to this file (`helper_app`).
    #[arg(long, hide = true, global = true)]
    in_helper: Option<std::path::PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Serves in the foreground. The default.
    Run {
        /// Takes over from the server that started this one, which hands over its socket and
        /// terminals on stdin.
        #[arg(long, hide = true)]
        handoff: bool,
        /// Started by a server that stopped to restart into this binary, whose clients may
        /// take a moment to let go of the socket (round topic 8 A in `design/windows/`).
        #[arg(long, hide = true)]
        restarted: bool,
    },
    /// Starts the server in the background unless it's running, through the boot service when
    /// it's installed, and returns once it accepts connections.
    Start,
    /// Shows whether the server runs, what runs in it, the boot service and the log, with each
    /// problem and the command that fixes it. Exits 0 when it runs with no problems, 1 when it
    /// isn't running and 2 when it runs with problems.
    Status {
        /// Prints it as one JSON object.
        #[arg(long)]
        json: bool,
    },
    /// The boot service, which starts the server at boot (Linux, with lingering) or login
    /// (macOS) and again if it stops.
    Service {
        #[command(subcommand)]
        command: service_commands::ServiceCommand,
    },
    /// Stops the server and removes the boot service, the installed binary and its link in
    /// ~/.local/bin. Keeps the data directory: threads, accounts and logins.
    Uninstall,
    /// Connects stdin and stdout to the server, starting it if needed.
    Proxy,
    /// Asks the running server to stop its agents and exit, through the boot service when it's
    /// installed, so the service doesn't start it again until `start`, the next boot or login.
    Stop,
    /// Asks the running server to hand its terminals and agents to the binary installed at its
    /// path now and exit, as Update Server does in the app. When handing off fails, the old
    /// server keeps running. A server that can't hand off (Windows) restarts into the new
    /// binary instead, continuing its turns; when that doesn't start, the binary before is put
    /// back and started.
    Update {
        /// Stops turns that can't be handed over instead of refusing to update; for a server
        /// that restarts, its turns (continued after) and terminals.
        #[arg(long)]
        stop_running_turns: bool,
        /// First has the server download the newest release's server (or VERSION's), check it
        /// against the release's SHA256SUMS and install it at its path. With no server
        /// running, installs it over this binary.
        #[arg(long, value_name = "VERSION", num_args = 0..=1)]
        latest: Option<Option<String>>,
    },
    /// Prints a code, a link and its QR code that let a browser or app in on this machine's
    /// network listener (Settings › Sharing), and waits until a device uses it. Works once,
    /// for 10 minutes.
    Pair {
        /// First turns on This network: listening on this network's addresses.
        #[arg(long)]
        this_network: bool,
        /// First turns on Tailscale: listening on this machine's tailnet address.
        #[arg(long)]
        tailscale: bool,
        /// First turns on Browsers: pages at https://agent.1lc.uz, through `tailscale serve`.
        #[arg(long)]
        browsers: bool,
    },
    /// Lists the devices let in on the network listener, or revokes one.
    Devices {
        #[command(subcommand)]
        command: Option<pair_command::DevicesCommand>,
    },
    /// Serves the agent-control tools to an agent over MCP's stdio transport. agentZ gives it
    /// to every agent session, with its credential in `AGENTZ_MCP_TOKEN`. `--server <name>`
    /// instead bridges to one remote MCP server through the session's loopback relay (the
    /// `AGENTZ_MCP_*` variables carry the credential and port).
    McpBridge {
        /// A remote MCP server's name: the session's route on the pages port.
        #[arg(long)]
        server: Option<String>,
    },
    /// Prints the agent-control tools, as MCP tool definitions in JSON.
    Tools,
    /// Calls an agent-control tool and prints its JSON result, for agents without MCP and for
    /// scripts. Calls run as the session `AGENTZ_TOOL_TOKEN` names (set for agentZ's agents,
    /// which the setup catalog takes for changes); else the tools manage the threads of the
    /// caller's project: the thread in `AGENTZ_THREAD_ID` (set for agentZ's agents), or else
    /// the project containing the current directory. A thread id reaches its thread in any
    /// project, and the thread tools take `project` (an id, name or path from
    /// `agentz_project_list`) to list or start threads in another.
    Call {
        /// A tool name from `tools`, such as `agentz_thread_list`.
        tool: String,
        /// The tool's arguments as a JSON object.
        arguments: Option<String>,
        /// Call as this thread instead of `AGENTZ_THREAD_ID`.
        #[arg(long)]
        thread: Option<u64>,
    },
    /// Stands in for `program` (`xdg-open`, …) for agents on a machine reached over SSH: while
    /// the agent logs in, the page goes to agentZ's clients, to open where the user is.
    /// Otherwise it runs the real program, the next one on `PATH` outside `skip`.
    #[command(hide = true)]
    OpenUrl {
        #[arg(long)]
        program: String,
        #[arg(long)]
        skip: std::path::PathBuf,
        #[arg(last = true)]
        arguments: Vec<String>,
    },
}

fn main() {
    // The login-shell environment capture re-runs this binary with `--printenv`.
    if std::env::args().any(|argument| argument == "--printenv") {
        util::shell_env::print_env();
        return;
    }
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    // Agents' `BROWSER` on Windows runs this binary by another name (`browser.rs`).
    #[cfg(windows)]
    if let Some(skip) = run_as_browser() {
        if let Err(error) = open_url("browser", &skip, std::env::args().skip(1).collect()) {
            log::error!("{error:#}");
            std::process::exit(1);
        }
        return;
    }
    // Claude Agent runs this binary as its Claude Code, with the real one named here.
    if let Some(real_cli) = std::env::var_os(agentz_server::claude_steering::REAL_CLI_VARIABLE) {
        if let Err(error) = agentz_server::claude_steering::run(real_cli) {
            log::error!("{error:#}");
            std::process::exit(1);
        }
        return;
    }
    let arguments = Arguments::parse();
    #[cfg(target_os = "macos")]
    if let Some(status_file) = arguments.in_helper.clone() {
        helper_app::note_in_helper(status_file);
    }
    let result = match arguments.command.unwrap_or(Command::Run {
        handoff: false,
        restarted: false,
    }) {
        Command::Run { handoff, restarted } => run(handoff, restarted),
        Command::Start => start(),
        Command::Proxy => start().and_then(|()| proxy::run()),
        Command::Status { json } => block_on(status::run(json)),
        Command::Service { command } => service_commands::run(command),
        Command::Uninstall => block_on(service_commands::uninstall()),
        Command::Stop => block_on(server_requests::stop()),
        Command::Update {
            stop_running_turns,
            latest,
        } => block_on(update_command::update(stop_running_turns, latest)),
        Command::Pair {
            this_network,
            tailscale,
            browsers,
        } => start().and_then(|()| block_on(pair_command::pair(this_network, tailscale, browsers))),
        Command::Devices { command } => {
            start().and_then(|()| block_on(pair_command::devices(command)))
        }
        Command::McpBridge { server } => match server {
            Some(name) => block_on(mcp_bridge::run_upstream(&name)),
            None => block_on(mcp_bridge::run()),
        },
        Command::Tools => block_on(tools()),
        Command::Call {
            tool,
            arguments,
            thread,
        } => block_on(call(tool, arguments, thread)),
        Command::OpenUrl {
            program,
            skip,
            arguments,
        } => open_url(&program, &skip, arguments),
    };
    let code = match result {
        Ok(()) => 0,
        Err(error) => {
            log::error!("{error:#}");
            1
        }
    };
    #[cfg(target_os = "macos")]
    helper_app::report_exit(code);
    if code != 0 {
        std::process::exit(code);
    }
}

/// This binary. On macOS followed through `Contents/MacOS/agentz-server`'s link to the
/// helper's (`helper_app`), so the server, its handoffs and its self-updates name that file and
/// never replace the link.
pub(crate) fn own_executable() -> Result<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    return service::current_executable();
    #[cfg(not(target_os = "macos"))]
    std::env::current_exe().context("finding this executable")
}

pub(crate) fn block_on(future: impl Future<Output = Result<()>>) -> Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("starting the runtime")?
        .block_on(future)
}

/// What the server before this one handed over.
#[cfg(unix)]
struct Handoff {
    listener: std::os::unix::net::UnixListener,
    handed_over: HandedOver,
    takeover: Takeover,
}

#[cfg(windows)]
type Handoff = ();

/// The local endpoint clients connect to: a Unix socket there, a Windows named pipe here.
enum LocalListener {
    #[cfg(unix)]
    Unix(UnixListener),
    #[cfg(windows)]
    Windows(local_ipc::LocalListener),
}

impl LocalListener {
    #[cfg(unix)]
    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        match self {
            Self::Unix(listener) => listener.as_raw_fd(),
        }
    }

    async fn accept(&mut self) -> std::io::Result<agentz_client::BoxedByteStream> {
        #[cfg(unix)]
        match self {
            Self::Unix(listener) => listener
                .accept()
                .await
                .map(|(stream, _)| Box::new(stream) as agentz_client::BoxedByteStream),
        }
        #[cfg(windows)]
        match self {
            Self::Windows(listener) => listener
                .accept()
                .await
                .map(|stream| Box::new(stream) as agentz_client::BoxedByteStream),
        }
    }

    /// Stops listening; on Windows every instance of the pipe is closed once it returns.
    async fn close(self) {
        match self {
            #[cfg(unix)]
            Self::Unix(listener) => drop(listener),
            #[cfg(windows)]
            Self::Windows(listener) => listener.close().await,
        }
    }
}

fn run(handoff: bool, restarted: bool) -> Result<()> {
    #[cfg(windows)]
    windows_conpty::install();
    let data_dir = paths::data_dir();
    let custom_agents = agentz_server::load_custom_agents(data_dir);
    // Every agent, terminal and newer server this one starts inherits its environment.
    for variable in agentz_server::inherited_account_variables(data_dir, &custom_agents) {
        log::info!("leaving out {variable}, which an account's agent passed on");
        // SAFETY: no other thread runs yet.
        unsafe { std::env::remove_var(&variable) };
    }
    // SAFETY: no other thread runs yet.
    unsafe { agentz_protocol::agents::forget_launch() };
    let socket = paths::server_socket();
    #[cfg(windows)]
    if handoff {
        bail!("Windows servers restart instead of taking over a live handoff");
    }
    if restarted {
        log::info!("starting in place of the server before, to update it");
    }
    // Held until this server listens. One that's handed the socket listens already.
    let starting = match handoff {
        true => None,
        false => lock_start()?,
    };
    #[cfg(unix)]
    let handoff = if handoff {
        let connection = std::io::stdin()
            .as_fd()
            .try_clone_to_owned()
            .context("reading the handoff")?;
        let (listener, handed_over, takeover) =
            agentz_server::handoff::receive(std::os::unix::net::UnixStream::from(connection))?;
        Some(Handoff {
            listener,
            handed_over,
            takeover,
        })
    } else {
        prepare_socket_path(&socket)?;
        None
    };
    #[cfg(windows)]
    let handoff = {
        // The server before closes its pipe as it restarts into this one, so it may still
        // answer for a moment. What answers after that started meanwhile.
        let deadline = Instant::now() + PIPE_CLOSES_WITHIN;
        while restarted && local_ipc::probe(&socket) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        prepare_socket_path(&socket)?;
        None
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("starting the runtime")?;
    let result = runtime.block_on(serve(&socket, handoff, custom_agents, starting));
    // The agents still running stop with the runtime, and what they left running after them:
    // nothing would look for it once this process is gone. Those another server took over go
    // on.
    drop(runtime);
    #[cfg(unix)]
    agent_thread::end_left_running();
    result
}

async fn serve(
    socket: &Path,
    handoff: Option<Handoff>,
    custom_agents: BTreeMap<AgentId, CustomAgent>,
    starting: Option<std::fs::File>,
) -> Result<()> {
    #[cfg(unix)]
    let (mut listener, handed_over, takeover) = match handoff {
        Some(handoff) => {
            handoff
                .listener
                .set_nonblocking(true)
                .context("taking over the socket")?;
            let listener =
                UnixListener::from_std(handoff.listener).context("taking over the socket")?;
            (
                LocalListener::Unix(listener),
                Some(handoff.handed_over),
                Some(handoff.takeover),
            )
        }
        None => {
            // Before the socket: `start` returns once it accepts a connection, and whoever
            // started it reads the pid file then.
            write_pid_file()?;
            let listener = UnixListener::bind(socket)
                .with_context(|| format!("listening on {}", socket.display()))
                .inspect_err(|_| remove_own_pid_file())?;
            std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))
                .with_context(|| format!("restricting {}", socket.display()))?;
            drop(starting);
            (LocalListener::Unix(listener), None, None)
        }
    };
    #[cfg(windows)]
    if handoff.is_some() {
        bail!("Windows servers restart instead of taking over a live handoff");
    }
    #[cfg(windows)]
    let (mut listener, _takeover) = {
        write_pid_file()?;
        let listener = local_ipc::LocalListener::bind_when_free(socket)
            .await
            .with_context(|| format!("listening on {}", socket.display()))
            .inspect_err(|_| remove_own_pid_file())?;
        drop(starting);
        (LocalListener::Windows(listener), None::<()>)
    };

    // Started from the app or by SSH, the environment lacks the user's `PATH`.
    #[cfg(unix)]
    let started_from_terminal = std::io::stdout().is_terminal();
    let shell_environment_ready = tokio::spawn(async move {
        #[cfg(unix)]
        if !started_from_terminal && let Err(error) = util::load_login_shell_environment().await {
            log::error!("failed to load the login shell environment: {error:#}");
        }
    })
    .map(|_| ())
    .boxed()
    .shared();
    let http_client = match ReqwestClient::user_agent(&format!("agentZ/{VERSION}")) {
        Ok(client) => Arc::new(client),
        Err(error) => {
            log::error!("failed to create the HTTP client: {error:#}");
            Arc::new(ReqwestClient::new())
        }
    };
    let executable = own_executable()?;
    let server = agentz_server::start(
        tokio::runtime::Handle::current(),
        ServerConfig {
            data_dir: paths::data_dir().clone(),
            version: VERSION.to_string(),
            http_client,
            releases_url: releases::releases_url(),
            machine_app: agentz_server::self_update::MachineApp::installed(paths::data_dir()),
            shell_environment_ready,
            custom_agents,
            agent_control: Some(AgentControl {
                executable: executable.clone(),
                socket: socket.to_path_buf(),
            }),
            hands_pages_to_clients: agentz_server::browser::hands_pages_to_clients(),
            terminal_shell: None,
            agent_cli_home: None,
            title_generation_path: None,
            keep_awake: agentz_server::KeepAwakeCommand::system(),
            // Where it can't hand off, its `run` below starts the new server.
            restarts_to_update: true,
            #[cfg(unix)]
            listener: Some(listener.as_raw_fd()),
            #[cfg(unix)]
            handed_over,
        },
    )?;
    let clients_held = server.hold_clients()?;
    #[cfg(unix)]
    if let Some(takeover) = takeover {
        let ready = tokio::task::spawn_blocking(move || takeover.ready())
            .await
            .map_err(anyhow::Error::from)
            .and_then(|ready| ready);
        if let Err(error) = ready {
            log::error!("failed to take over from the server before: {error:#}");
            // At once, without dropping the terminals: their processes are the old server's
            // again.
            std::process::exit(1);
        }
        log::info!("took over from the server before");
        server.taken_over();
        write_pid_file()?;
    }
    log::info!(
        "agentz-server {VERSION} listening on {} (pid {})",
        socket.display(),
        std::process::id()
    );
    // The binary an update set aside, which the server before ran from (round topic 8 A in
    // `design/windows/`).
    agentz_server::previous_binary::remove_when_unused(executable);

    #[cfg(unix)]
    let mut terminate = {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .context("handling SIGTERM")?;
        async move {
            terminate.recv().await;
        }
        // Fused, as the loop goes on after it while the server saves, and a finished future
        // asked again panics.
        .boxed()
        .fuse()
    };
    #[cfg(windows)]
    let mut terminate = futures::future::pending::<()>().boxed().fuse();
    let mut connections = local_connections::LocalConnections::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                // The server it handed over to takes who connects now. Its version may be
                // another, and an app this one answered would think it needs an update still.
                Ok(stream) if server.handed_off() => drop(stream),
                Ok(stream) => connections.serve(&server, stream),
                Err(error) => {
                    log::error!("failed to accept a connection: {error}");
                    // Out of descriptors, say: don't spin.
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            },
            _ = server.stopped() => break,
            _ = tokio::signal::ctrl_c() => server.shut_down(),
            _ = &mut terminate => server.shut_down(),
        }
    }

    // A server that can't hand off restarts to update: with its socket let go of, its
    // binary starts the new one (round topic 8 A in `design/windows/`).
    if let Some(mut restart) = server.take_restart() {
        // While it still listens, as a server that starts once it doesn't writes its own.
        remove_own_pid_file();
        // Every instance of the pipe closed, those waiting for a client and those connected,
        // or Windows refuses to make it again for the new server.
        // The socket's file goes first: a server started in between would take it for one left
        // behind and make its own, which this would then remove.
        #[cfg(unix)]
        std::fs::remove_file(socket).log_err();
        listener.close().await;
        restart.answer_restarting();
        drop(clients_held);
        connections
            .close_all(local_connections::HANG_UP_GRACE)
            .await;
        restart_command::carry_out(restart, socket).await;
        log::info!("stopped");
        return Ok(());
    }
    // A server that took over listens on it now, and writes its own pid file: checking the
    // file's pid before removing it would race with that write and remove the new one's.
    if server.handed_off() {
        // It takes those that connect again.
        listener.close().await;
        drop(clients_held);
        // The client that asked for the handoff hears that it worked.
        connections.finish().await;
    } else {
        remove_own_pid_file();
        #[cfg(unix)]
        std::fs::remove_file(socket).log_err();
        listener.close().await;
        drop(clients_held);
        // The client that asked for the stop hears that it worked: exiting drops what the
        // connections still had to write. Only briefly for the rest, as the agents stop with
        // this process, and a new server may have started already.
        connections.close_all(local_connections::LAST_ANSWERS).await;
    }
    log::info!("stopped");
    Ok(())
}

/// Written before clients can connect, which `start` waits for, aside and renamed into place,
/// so a reader never finds it missing, empty or half-written.
fn write_pid_file() -> Result<()> {
    let pid_file = paths::server_pid_file();
    let written = pid_file.with_extension(format!("pid.{}", std::process::id()));
    std::fs::write(&written, std::process::id().to_string())
        .and_then(|()| std::fs::rename(&written, &pid_file))
        .with_context(|| format!("writing {}", pid_file.display()))
}

/// Removes the pid file this server wrote, when it couldn't listen after all or as it stops,
/// unless it names a server that started since.
fn remove_own_pid_file() {
    let pid_file = paths::server_pid_file();
    if std::fs::read_to_string(&pid_file).ok().as_deref() == Some(&std::process::id().to_string()) {
        std::fs::remove_file(&pid_file).log_err();
    }
}

/// Taken by a server from before it looks for another one until it listens: two that found the
/// socket of one that died would each remove it and listen, the later one having removed the
/// other's, and both would run on the same data. On Windows the pipe is made only once, but
/// each would write its pid over the other's first.
///
/// A folder that takes no locks (some network ones) is no reason to run no server, so there it
/// starts without.
fn lock_start() -> Result<Option<std::fs::File>> {
    let data_dir = paths::data_dir();
    std::fs::create_dir_all(data_dir)
        .with_context(|| format!("creating {}", data_dir.display()))?;
    let path = data_dir.join("server.lock");
    let deadline = Instant::now() + LOCK_TIMEOUT;
    let locked = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .and_then(|file| {
            loop {
                match file.try_lock() {
                    Ok(()) => return Ok(Some(file)),
                    Err(std::fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
                    Err(std::fs::TryLockError::Error(error)) => return Err(error),
                }
            }
        });
    match locked {
        Ok(Some(file)) => Ok(Some(file)),
        Ok(None) => bail!(
            "another server has been starting on {} for {} seconds without listening",
            data_dir.display(),
            LOCK_TIMEOUT.as_secs()
        ),
        Err(error) => {
            log::warn!("starting without locking {}: {error}", path.display());
            Ok(None)
        }
    }
}

/// Removes a socket left behind by a server that died, and refuses to start next to a live one
/// (herdr's `prepare_socket_path`).
#[cfg(unix)]
fn prepare_socket_path(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    if !path.exists() {
        return Ok(());
    }
    match std::os::unix::net::UnixStream::connect(path) {
        Ok(_) => bail!("a server is already listening on {}", path.display()),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::ConnectionRefused
                    | std::io::ErrorKind::NotFound
                    | std::io::ErrorKind::TimedOut
            ) => {}
        Err(error) => {
            return Err(error).with_context(|| format!("connecting to {}", path.display()));
        }
    }
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("removing {}", path.display())),
    }
}

/// A named pipe disappears with its server, so there is no stale endpoint to remove. The data
/// directory is still created for the pid and log files.
#[cfg(windows)]
fn prepare_socket_path(path: &Path) -> Result<()> {
    std::fs::create_dir_all(paths::data_dir())
        .with_context(|| format!("creating {}", paths::data_dir().display()))?;
    if local_ipc::probe(path) {
        bail!("a server is already listening on {}", path.display());
    }
    Ok(())
}

#[cfg(unix)]
fn server_listening(socket: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(socket).is_ok()
}

#[cfg(windows)]
fn server_listening(socket: &Path) -> bool {
    local_ipc::probe(socket)
}

/// Starts the server in the background unless one is listening, and waits until it is. With
/// the boot service installed, the service starts it, so it's kept running.
#[allow(
    clippy::disallowed_methods,
    reason = "runs before any async runtime, so there's nothing to block"
)]
fn start() -> Result<()> {
    // Started at login from the Run entry, Windows gave `start` a console window of its own:
    // let go of it at once, so it closes, rather than showing until the server is up.
    #[cfg(windows)]
    leave_own_console();
    // SAFETY: no other thread runs yet.
    unsafe { agentz_protocol::agents::forget_launch() };
    let socket = paths::server_socket();
    if server_listening(&socket) {
        return Ok(());
    }
    // As the app's helper, outside the app that runs this (`helper_app`).
    #[cfg(target_os = "macos")]
    if let Some(helper) = helper_app::helper_to_run_in() {
        match helper_app::run_in(&helper, &["start"]) {
            Ok(0) => return Ok(()),
            // It said why.
            Ok(code) => std::process::exit(code),
            Err(error) => log::warn!(
                "couldn't start the server in {}, so it starts here: {error:#}",
                helper.display()
            ),
        }
    }
    let log_path = paths::server_log_file();
    let definition = ServiceDefinition::current()?;
    if service::is_installed(&definition) {
        match block_on(service::start(&definition)) {
            // A launcher waiting to start the server again after a crash takes this long.
            Ok(()) => match wait_for_socket(&socket, START_TIMEOUT + RESTART_DELAY, || Ok(())) {
                Ok(()) => return Ok(()),
                Err(error) => log::warn!("the service didn't start the server: {error:#}"),
            },
            Err(error) => log::warn!("couldn't start the service: {error:#}"),
        }
        log::warn!("starting the server by itself");
    }
    let executable = own_executable()?;
    // Under sshd, whose job would end the server with the session (decision 15 A).
    #[cfg(windows)]
    if outside_job::job_kills_on_close() {
        let pid = outside_job::start_server(&executable, &paths::data_dir())?;
        log::info!("started `agentz-server start` outside this job (pid {pid})");
        return wait_for_socket(&socket, START_TIMEOUT, || Ok(()));
    }
    let mut child = spawn_server(&executable, false)?;
    wait_for_socket(&socket, START_TIMEOUT, || {
        match child.try_wait().context("waiting for the server")? {
            Some(status) => bail!("the server exited ({status}); see {}", log_path.display()),
            None => Ok(()),
        }
    })
}

/// Starts `executable run` in the background, its output going to the log.
#[allow(
    clippy::disallowed_methods,
    reason = "runs before any async runtime (`start`) or on a blocking thread (a restart)"
)]
fn spawn_server(executable: &Path, restarted: bool) -> Result<ServerChild> {
    let log = service::open_log(&paths::server_log_file())?;
    let mut arguments = vec!["run"];
    if restarted {
        arguments.push("--restarted");
    }
    // With only the log and nothing to read: see `windows_spawn` for why Windows needs its
    // own way to say so.
    #[cfg(windows)]
    return agentz_server::windows_spawn::spawn(executable, &arguments, &log, &[]);
    #[cfg(unix)]
    {
        let mut command = std::process::Command::new(executable);
        command
            .args(arguments)
            .stdin(std::process::Stdio::null())
            .stdout(log.try_clone().context("opening the log")?)
            .stderr(log);
        // Its own process group, so signals for the app's or the terminal's don't reach it.
        command.process_group(0);
        command
            .spawn()
            .with_context(|| format!("starting {} run", executable.display()))
    }
}

/// The server `spawn_server` started.
#[cfg(unix)]
type ServerChild = std::process::Child;
#[cfg(windows)]
use agentz_server::windows_spawn::ServerChild;

/// Frees the console when no other process shares it: one Windows opened for this process
/// alone (a Run entry, a double-click), not the terminal it was run from.
#[cfg(windows)]
fn leave_own_console() {
    use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
    let mut processes = [0u32; 2];
    // SAFETY: the buffer holds as many ids as the length given.
    let sharing = unsafe { GetConsoleProcessList(processes.as_mut_ptr(), processes.len() as u32) };
    if sharing == 1 {
        // SAFETY: nothing here holds the console's handles past this point.
        unsafe { FreeConsole() };
    }
}

/// Waits for a server to listen on the socket, checking `check` meanwhile.
fn wait_for_socket(
    socket: &Path,
    timeout: Duration,
    mut check: impl FnMut() -> Result<()>,
) -> Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        if server_listening(socket) {
            return Ok(());
        }
        if let Err(error) = check() {
            // It found another that began to listen since this looked, and exited for that.
            if server_listening(socket) {
                return Ok(());
            }
            return Err(error);
        }
        if Instant::now() >= deadline {
            bail!(
                "the server didn't start listening within {} seconds; see {}",
                timeout.as_secs(),
                paths::server_log_file().display()
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The socket of the server the tools come from: the one that started the calling agent, or
/// else this user's.
fn control_socket() -> std::path::PathBuf {
    std::env::var_os("AGENTZ_SOCKET")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(paths::server_socket)
}

pub(crate) async fn connect_for_tools(
    client_kind: ClientKind,
) -> Result<agentz_client::Connection> {
    connect_to(&control_socket(), client_kind).await
}

/// Connects to the server on `socket`, taking its events so its answers come.
pub(crate) async fn connect_to(
    socket: &Path,
    client_kind: ClientKind,
) -> Result<agentz_client::Connection> {
    let (connection, mut events) = agentz_client::connect_local(
        &tokio::runtime::Handle::current(),
        socket,
        client_kind,
        VERSION.to_string(),
    )
    .await
    .context("agentZ's server isn't running")?;
    // Answers are delivered while the events are taken.
    tokio::spawn(async move { while events.next().await.is_some() {} });
    Ok(connection)
}

async fn tools() -> Result<()> {
    let connection = connect_for_tools(ClientKind::Cli).await?;
    match connection
        .request(Request::ListTools { caller: None })
        .await?
    {
        Response::Tools(tools) => print_json(&tools),
        response => bail!("unexpected response: {response:?}"),
    }
}

async fn call(tool: String, arguments: Option<String>, thread: Option<u64>) -> Result<()> {
    let arguments = match arguments {
        Some(arguments) => {
            serde_json::from_str(&arguments).context("the arguments must be a JSON object")?
        }
        None => serde_json::Value::Object(Default::default()),
    };
    // The session's credential wins: a caller with it is that thread, and `--thread` or
    // `AGENTZ_THREAD_ID` can't make it another's.
    let caller = match std::env::var(agentz_protocol::TOOL_TOKEN_VARIABLE) {
        Ok(token) if !token.is_empty() => ToolCaller::Session(token),
        _ => {
            let thread = match thread {
                Some(thread) => Some(thread),
                None => match std::env::var("AGENTZ_THREAD_ID") {
                    Ok(thread) => Some(
                        thread
                            .parse()
                            .context("AGENTZ_THREAD_ID isn't a thread id")?,
                    ),
                    Err(_) => None,
                },
            };
            match thread {
                Some(thread) => ToolCaller::Thread(ThreadId(thread)),
                None => ToolCaller::Directory(
                    std::env::current_dir().context("finding the current directory")?,
                ),
            }
        }
    };
    let connection = connect_for_tools(ClientKind::Cli).await?;
    let response = connection
        .request(Request::CallTool {
            caller,
            name: tool,
            arguments,
        })
        .await?;
    match response {
        Response::ToolResult(result) => {
            print_json(&result.value)?;
            if result.is_error {
                std::process::exit(1);
            }
            Ok(())
        }
        response => bail!("unexpected response: {response:?}"),
    }
}

/// The folder of agents' browser programs, when this binary runs as `BROWSER` there.
#[cfg(windows)]
fn run_as_browser() -> Option<std::path::PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let name = executable.file_name()?.to_str()?;
    name.eq_ignore_ascii_case(agentz_server::browser::WINDOWS_PROGRAM)
        .then(|| executable.parent().map(Path::to_path_buf))
        .flatten()
}

// A browser shim is a short-lived synchronous command here, before any async runtime runs.
#[cfg_attr(windows, allow(clippy::disallowed_methods))]
fn open_url(program: &str, skip: &Path, arguments: Vec<String>) -> Result<()> {
    if let Some(url) = agentz_server::browser::page_to_hand_over(&arguments) {
        let connection = std::env::var(agentz_server::browser::CONNECTION_ENV_VAR)
            .ok()
            .and_then(|text| agentz_server::browser::connection_from_string(&text));
        if let Some(connection) = connection {
            let url = url.to_string();
            let handed_over = block_on(async move {
                let response = connect_for_tools(ClientKind::Cli)
                    .await?
                    .request(Request::OpenLoginPage { connection, url })
                    .await?;
                match response {
                    Response::Ok => Ok(()),
                    response => bail!("unexpected response: {response:?}"),
                }
            });
            match handed_over {
                Ok(()) => return Ok(()),
                // Not logging in, or logging in where pages open on this machine: the page is
                // the real program's to open.
                Err(error) => log::debug!("not handing the page to agentZ: {error:#}"),
            }
        }
    }
    #[cfg(unix)]
    {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let Some(real) = agentz_server::browser::real_program(program, skip, &path) else {
            eprintln!("{program}: no program to open {}", arguments.join(" "));
            // xdg-open's code for a missing tool.
            std::process::exit(3);
        };
        let error = std::process::Command::new(&real)
            .arg0(program)
            .args(&arguments)
            .exec();
        Err(error).with_context(|| format!("running {}", real.display()))
    }
    // No program stands in for another here: the page opens as the shell opens it, in the
    // default browser.
    #[cfg(windows)]
    {
        log::debug!(
            "{program} in {} opens {} with the system",
            skip.display(),
            arguments.join(" ")
        );
        for page in &arguments {
            std::process::Command::new("explorer")
                .arg(page)
                .status()
                .with_context(|| format!("opening {page}"))?;
        }
        Ok(())
    }
}

fn print_json(value: &serde_json::Value) -> Result<()> {
    let text = serde_json::to_string_pretty(value).context("encoding the result")?;
    println!("{text}");
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// The server `start` started can find that another began to listen just after `start`
    /// looked, and exit: the one that listens is what was asked for.
    #[test]
    fn a_server_that_exits_for_another_is_no_failure() {
        let folder = tempfile::tempdir().expect("temp dir");
        let socket = folder.path().join("server.sock");
        let mut other = None;
        wait_for_socket(&socket, Duration::from_secs(5), || {
            other = Some(std::os::unix::net::UnixListener::bind(&socket)?);
            bail!("the server exited")
        })
        .expect("the other listens");
        drop(other);
        assert!(
            wait_for_socket(&socket, Duration::from_secs(5), || bail!("it exited")).is_err(),
            "nothing listens"
        );
    }
}
