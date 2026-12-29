//! Whether the running `cloudflared` has a connection to Cloudflare, asked of the metrics it
//! serves on 127.0.0.1: it goes on trying for ever without saying so otherwise.

use std::time::Instant;

use super::cloudflared::is_connected;
use super::{CONNECTED_POLL, CONNECTING_POLL, RESTART_UNCONNECTED, UNANSWERED_CONNECTS};

pub(super) enum TunnelChange {
    Connected,
    /// No connection, or none any more.
    Lost,
    /// No connection for [`RESTART_UNCONNECTED`].
    GaveUp,
}

pub(super) struct TunnelConnection {
    /// Where its metrics are, or `None` when no port was free for them.
    port: Option<u16>,
    started: Instant,
    connected: bool,
    /// Whether it ever said whether it's connected.
    answered: bool,
    told_lost: bool,
    /// Since when it has had no connection.
    without_since: Instant,
}

impl TunnelConnection {
    pub(super) fn new(port: Option<u16>) -> Self {
        let now = Instant::now();
        Self {
            port,
            started: now,
            connected: false,
            answered: false,
            told_lost: false,
            without_since: now,
        }
    }

    /// Waits for what to show or do next. Safe to drop and call again.
    pub(super) async fn next_change(&mut self) -> TunnelChange {
        loop {
            tokio::time::sleep(if self.connected {
                CONNECTED_POLL
            } else {
                CONNECTING_POLL
            })
            .await;
            let answer = match self.port {
                Some(port) => is_connected(port).await,
                None => None,
            };
            if let Some(change) = self.note(answer) {
                return change;
            }
        }
    }

    fn note(&mut self, answer: Option<bool>) -> Option<TunnelChange> {
        // One that answered before and doesn't now has hung.
        let answer = answer.or(self.answered.then_some(false));
        self.answered |= answer.is_some();
        match answer {
            Some(true) if !self.connected => {
                self.connected = true;
                self.told_lost = false;
                Some(TunnelChange::Connected)
            }
            Some(false) => {
                if self.connected {
                    self.connected = false;
                    self.without_since = Instant::now();
                }
                if self.without_since.elapsed() >= RESTART_UNCONNECTED {
                    return Some(TunnelChange::GaveUp);
                }
                // It takes a moment to connect as it starts, which is no loss.
                let lost = self.without_since > self.started
                    || self.started.elapsed() >= UNANSWERED_CONNECTS;
                (lost && !std::mem::replace(&mut self.told_lost, true))
                    .then_some(TunnelChange::Lost)
            }
            // One that never answers may well work: it's taken for connected, as nothing says
            // otherwise.
            None if !self.answered
                && !self.connected
                && self.started.elapsed() >= UNANSWERED_CONNECTS =>
            {
                self.connected = true;
                Some(TunnelChange::Connected)
            }
            Some(true) | None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_stops_answering_is_lost_and_one_that_never_did_is_not() {
        let mut hung = TunnelConnection::new(None);
        assert!(matches!(
            hung.note(Some(true)),
            Some(TunnelChange::Connected)
        ));
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(matches!(hung.note(None), Some(TunnelChange::Lost)));

        let mut silent = TunnelConnection::new(None);
        std::thread::sleep(UNANSWERED_CONNECTS);
        assert!(matches!(silent.note(None), Some(TunnelChange::Connected)));
        assert!(silent.note(None).is_none());
    }
}
