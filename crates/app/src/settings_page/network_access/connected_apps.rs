//! Sharing's Connected apps switch: whether the apps the user let in through their agentZ
//! account may use this machine. They come through Cloud Relay, so it's greyed while that's
//! off. The machine's own server holds to it, whatever the account's says.

use agentz_protocol::network::NetworkStatus;
use gpui::{AnyElement, Context, Entity};
use ui::{Switch, prelude::*};

use super::{SharingPart, network_switch};
use crate::server_client::ServerClient;
use crate::settings_page::SettingsPage;
use crate::settings_page::rows::render_row_with_status;
use crate::user_account::UserAccountStore;

impl SettingsPage {
    /// The switch, once the account's server lets apps in.
    pub(super) fn render_connected_apps_row(
        &self,
        client: &Entity<ServerClient>,
        status: &NetworkStatus,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        UserAccountStore::try_global(cx)?
            .read(cx)
            .connected_apps()?;
        let is_on = status.settings.connected_apps;
        let control = if status.relay.enabled {
            network_switch(
                &cx.entity().downgrade(),
                client,
                status.settings,
                SharingPart::ConnectedApps,
                "sharing-connected-apps",
                is_on,
                |settings, on| settings.connected_apps = on,
            )
        } else {
            div()
                .debug_selector(|| "sharing-connected-apps".into())
                .child(Switch::new("sharing-connected-apps", is_on.into()).disabled(true))
                .into_any_element()
        };
        let error = self
            .sharing_page
            .error_in(SharingPart::ConnectedApps)
            .map(|error| (error, Color::Error));
        Some(render_row_with_status(
            "Connected apps",
            "Apps you connected to your account may use this machine.",
            error,
            control,
            cx,
        ))
    }
}
