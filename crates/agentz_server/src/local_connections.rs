//! The clients connected on the server's own socket or pipe, kept so a restart to update
//! (round topic 8 A in `design/windows/`) can close every one before it starts the new
//! server: Windows can't make a named pipe again while any instance of it is open, the server's
//! end of a client's connection included, and the new server then failed with "Access is
//! denied".

use std::time::Duration;

use agentz_server::ServerHandle;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;
use tokio::task::JoinSet;

/// How long the clients that asked for the restart have to hang up once they've heard it.
const HANG_UP_GRACE: Duration = Duration::from_secs(1);
/// How long closing the rest may take.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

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

    /// Closes every connection, once the clients that heard the restart had a moment to hang
    /// up themselves, and waits until each has let go of its end.
    pub(crate) async fn close_all(mut self) {
        let hung_up = async { while self.tasks.join_next().await.is_some() {} };
        if tokio::time::timeout(HANG_UP_GRACE, hung_up).await.is_ok() {
            return;
        }
        log::info!("closing {} connections to restart", self.tasks.len());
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
