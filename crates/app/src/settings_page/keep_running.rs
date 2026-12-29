//! Settings › General › Keep running (`design/standalone-server` topic 7 A): this Mac's boot
//! service, installed by the switch and read from `agentz-server service status`, so one set up
//! from a shell shows on, with a line saying how it runs.

use agentz_protocol::{Request, Response};
use gpui::{AnyElement, Context};
use ui::{Switch, prelude::*};
use util::ResultExt as _;

use super::restart_updates::restart_stops_message;
use super::rows::render_row_with_status;
use super::{SettingsPage, SettingsPageEvent};
use crate::boot_service::{self, ServiceHost};
use crate::confirm_dialog::ConfirmRequest;
use crate::machines::MachineId;

/// What turning the service off asks while something runs, on this computer and in a machine's
/// dialog alike.
pub(crate) const TURN_OFF_TITLE: &str = "Turn off Keep running?";
pub(crate) const TURN_OFF_MESSAGE: &str = "Removing the service restarts the server.";
pub(crate) const TURN_OFF_LABEL: &str = "Turn Off";

impl SettingsPage {
    /// Reads the service's state, and since when this Mac's server runs.
    pub(super) fn read_keep_running(&mut self, cx: &mut Context<Self>) {
        self.keep_running.error = None;
        self.read_boot_service(cx);
    }

    /// Reads it without clearing why a change failed, which the read after one would wipe
    /// before it's seen: `service status` works even when installing didn't.
    fn read_boot_service(&mut self, cx: &mut Context<Self>) {
        // A browser has no server of its own, and doesn't show the row.
        if cfg!(target_family = "wasm") || self.keep_running.changing_to.is_some() {
            return;
        }
        let read = boot_service::read(ServiceHost::Local, cx);
        self.keep_running.task = Some(cx.spawn(async move |this, cx| {
            let status = read.await;
            let up_since = this
                .update(cx, |this, cx| this.local_server_started_at(cx))
                .ok()
                .flatten();
            let up_since = match up_since {
                Some(request) => request.await,
                None => None,
            };
            this.update(cx, |this, cx| {
                match status {
                    Ok(status) => {
                        this.keep_running.status = Some(status);
                    }
                    Err(error) => {
                        log::error!("reading the boot service failed: {error:#}");
                        this.keep_running
                            .error
                            .get_or_insert_with(|| format!("{error:#}").into());
                    }
                }
                this.keep_running.up_since = up_since;
                this.keep_running.task = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Asks this Mac's server since when it runs.
    fn local_server_started_at(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl Future<Output = Option<u64>> + use<>> {
        let request = self
            .machines
            .read(cx)
            .client(MachineId::Local, cx)?
            .read(cx)
            .request(Request::ServerStatus);
        Some(async move {
            match request.await {
                Ok(Response::ServerStatus(status)) => Some(status.started_at),
                _ => None,
            }
        })
    }

    /// Installs or removes the service. Removing it stops the server, which the app starts
    /// again as it reconnects.
    fn set_keep_running(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.keep_running.changing_to = Some(enabled);
        self.keep_running.error = None;
        let set = boot_service::set(ServiceHost::Local, enabled, cx);
        self.keep_running.task = Some(cx.spawn(async move |this, cx| {
            let result = set.await;
            this.update(cx, |this, cx| {
                this.keep_running.changing_to = None;
                match result {
                    Ok(status) => this.keep_running.status = Some(status),
                    Err(error) => {
                        log::error!("changing the boot service failed: {error:#}");
                        this.keep_running.error = Some(format!("{error:#}").into());
                    }
                }
                this.keep_running.task = None;
                this.read_boot_service(cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The switch. Removing the service stops the server with everything in it, which asks
    /// first; with nothing running it goes at once.
    fn choose_keep_running(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let stops = (!enabled)
            .then(|| {
                let client = self.machines.read(cx).client(MachineId::Local, cx)?;
                restart_stops_message(client.read(cx), cx)
            })
            .flatten();
        let Some(stops) = stops else {
            self.set_keep_running(enabled, cx);
            return;
        };
        let page = cx.weak_entity();
        cx.emit(SettingsPageEvent::Confirm(ConfirmRequest::restart_server(
            TURN_OFF_TITLE,
            format!("{TURN_OFF_MESSAGE} {stops}"),
            TURN_OFF_LABEL,
            move |_, cx| {
                page.update(cx, |page, cx| page.set_keep_running(false, cx))
                    .log_err();
            },
        )));
    }

    /// `names_computer` says whose server it is, where the page is of every machine.
    pub(super) fn render_keep_running_row(
        &self,
        names_computer: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let keep_running = &self.keep_running;
        let description = if cfg!(windows) {
            "Starts the server when you log in, so scripts and other devices reach it with \
             agentZ closed."
        } else if boot_service::starts_at_boot(keep_running.status.as_ref()) {
            "Starts the server at boot and starts it again if it stops, so scripts and other \
             devices reach it with agentZ closed."
        } else {
            "Starts the server when you log in and starts it again if it stops, so scripts and \
             other devices reach it with agentZ closed."
        };
        let description = if names_computer {
            description.replacen("the server", "this computer's server", 1)
        } else {
            description.to_string()
        };
        let status = match keep_running.changing_to {
            Some(true) => Some(("Installing the service…".into(), Color::Muted)),
            Some(false) => Some(("Removing the service…".into(), Color::Muted)),
            None => keep_running
                .error
                .clone()
                .map(|error| (error, Color::Error))
                .or_else(|| {
                    keep_running
                        .problem(None)
                        .map(|problem| (problem, Color::Warning))
                })
                .or_else(|| {
                    keep_running
                        .running_line()
                        .map(|line| (line, Color::Success))
                }),
        };
        render_row_with_status(
            "Keep running",
            description,
            status,
            div()
                .debug_selector(|| "keep-running".into())
                .child(
                    Switch::new("keep-running", keep_running.is_on().into())
                        .disabled(keep_running.changing_to.is_some())
                        .on_click(cx.listener(|this, state, _, cx| {
                            this.choose_keep_running(*state == ToggleState::Selected, cx)
                        })),
                )
                .into_any_element(),
            cx,
        )
    }
}
