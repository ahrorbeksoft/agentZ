//! Announcing the server over Bonjour while This network is on (round topic 2 A): its
//! machine id, name, version and certificate's fingerprint in `_agentz._tcp`'s TXT record,
//! so apps on this network find it ([`agentz_client::bonjour`]).

use agentz_client::bonjour::{self, Announcement};

use super::{Network, addresses};

impl Network {
    /// Announces the server while This network listens on every address, on the port it
    /// listens on; stops otherwise. A listener on 127.0.0.1 alone (tests) isn't announced.
    pub(super) fn sync_announcement(&self) {
        let wanted = {
            let state = self.inner.state.lock();
            state
                .listening
                .first()
                .filter(|listening| {
                    state.settings.switches.this_network && listening.address.ip().is_unspecified()
                })
                .map(|listening| listening.address.port())
        };
        let current = self
            .inner
            .state
            .lock()
            .announcement
            .as_ref()
            .map(|(port, _)| *port);
        if wanted == current {
            return;
        }
        // Dropping the registration says goodbye.
        self.inner.state.lock().announcement = None;
        let Some(port) = wanted else {
            return;
        };
        let (Some(identity), Ok(fingerprint)) = (self.server_identity(), self.identity()) else {
            return;
        };
        let announcement = Announcement {
            identity,
            fingerprint: fingerprint.fingerprint,
            port,
            addresses: addresses::this_network(),
        };
        match bonjour::announce(&announcement) {
            Ok(registration) => {
                log::info!(
                    "announcing {} over Bonjour on port {port}",
                    announcement.instance()
                );
                self.inner.state.lock().announcement = Some((port, registration));
            }
            Err(error) => log::warn!("couldn't announce the server over Bonjour: {error:#}"),
        }
    }
}
