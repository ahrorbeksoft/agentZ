//! Announcing the server over Bonjour while This network is on (round topic 2 A): its
//! machine id, name, version and certificate's fingerprint in `_agentz._tcp`'s TXT record,
//! so apps on this network find it ([`agentz_client::bonjour`]).

use agentz_client::bonjour::{self, Announcement};

use super::{Network, addresses};

impl Network {
    /// Announces the server while This network listens on every address, on the port it
    /// listens on and with the addresses the machine has now; stops otherwise. A listener on 127.0.0.1 alone (tests) isn't announced.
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
        // Read as they are now, but on a Mac, whose own responder follows them.
        let wanted = wanted.map(|port| {
            let addresses = match cfg!(target_os = "macos") {
                true => Vec::new(),
                false => addresses::this_network(),
            };
            (port, addresses)
        });
        let previous = {
            let mut state = self.inner.state.lock();
            let current = state.announcement.as_ref().map(|(announced, _)| announced);
            if wanted.as_ref() == current {
                return;
            }
            state.announcement.take()
        };
        // Dropping the registration says goodbye, which can take half a second.
        drop(previous);
        let Some((port, addresses)) = wanted else {
            return;
        };
        let (Some(identity), Ok(fingerprint)) = (self.server_identity(), self.identity()) else {
            return;
        };
        let announcement = Announcement {
            identity,
            fingerprint: fingerprint.fingerprint,
            port,
            addresses: addresses.clone(),
        };
        match bonjour::announce(&announcement) {
            Ok(registration) => {
                log::info!(
                    "announcing {} over Bonjour on port {port}",
                    announcement.instance()
                );
                self.inner.state.lock().announcement = Some(((port, addresses), registration));
                self.inner.state.lock().announcement_failed = false;
            }
            Err(error) => {
                // Tried again every 30 seconds, and offline that fails each time.
                let failed_before =
                    std::mem::replace(&mut self.inner.state.lock().announcement_failed, true);
                if !failed_before {
                    log::warn!("couldn't announce the server over Bonjour: {error:#}");
                }
            }
        }
    }
}
