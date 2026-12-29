//! The clients connected on the server's own socket or pipe, kept so a restart to update
//! (round topic 8 A in `design/windows/`) can close every one before it starts the new
//! server: Windows can't make a named pipe again while any instance of it is open, the server's
//! end of a client's connection included, and the new server then failed with "Access is
//! denied". A server that stops for good closes them the same way, so the client that asked
//! for it gets its answer.

use std::time::Duration;

use agentz_server::ServerHandle;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;
use tokio::task::JoinSet;

/// How long the clients have to hang up once they've heard that the server stops or restarts.
pub(crate) const HANG_UP_GRACE: Duration = Duration::from_secs(1);
/// How long the connections of a server that stops for good have to write what they still had.
pub(crate) const LAST_ANSWERS: Duration = Duration::from_millis(200);
/// How long closing the rest may take.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a server that handed off waits for its connections to write their last answers.
const FINISH_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) struct LocalConnections {
    tasks: JoinSet<()>,
    close: watch::Sender<bool>,
}

impl LocalConnections {
    pub(crate) fn new() -> Self {
        Self {
            tasks: JoinSet::new(),
            close: watch::Sender::new(false),
        }
    }

    /// Serves a client that connected on the socket until either side closes it, or
    /// [`Self::close_all`].
    pub(crate) fn serve(
        &mut self,
        server: &ServerHandle,
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
    ) {
        // Those that ended, so the set doesn't grow with every connection.
        while self.tasks.try_join_next().is_some() {}
        let mut close = self.close.subscribe();
        self.tasks.spawn(server.serve_until(stream, async move {
            close.wait_for(|close| *close).await.ok();
        }));
    }

    /// Waits until every connection has ended by itself, for at most [`FINISH_TIMEOUT`], then
    /// ends the rest. A server that stopped holds no client's sender any more, so a connection
    /// ends once it has written what was queued for it, and a client of the bare protocol hangs
    /// up once it has its answer. Returning sooner drops the runtime with the connections'
    /// writes in it: `update` then heard nothing of the handoff that had worked, and failed
    /// with "the server closed the connection before it answered".
    pub(crate) async fn finish(mut self) {
        let ended = async { while self.tasks.join_next().await.is_some() {} };
        if tokio::time::timeout(FINISH_TIMEOUT, ended).await.is_err() {
            log::warn!(
                "{} connections didn't end in time; ending them",
                self.tasks.len()
            );
            self.tasks.shutdown().await;
        }
    }

    /// Closes every connection of a server that stops or restarts, once each has written its
    /// last answer and the clients had `grace` to hang up themselves, and waits until each has
    /// let go of its end.
    pub(crate) async fn close_all(mut self, grace: Duration) {
        let hung_up = async { while self.tasks.join_next().await.is_some() {} };
        if tokio::time::timeout(grace, hung_up).await.is_ok() {
            return;
        }
        log::info!("closing the {} connections left", self.tasks.len());
        self.close.send_replace(true);
        let closed = async { while self.tasks.join_next().await.is_some() {} };
        if tokio::time::timeout(CLOSE_TIMEOUT, closed).await.is_err() {
            log::warn!(
                "{} connections didn't close in time; ending them",
                self.tasks.len()
            );
            self.tasks.shutdown().await;
        }
    }
}
