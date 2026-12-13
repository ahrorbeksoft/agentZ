//! Adding a server found on the network (round topics 2 A and 3 D): the dialog asks for the
//! code its Settings › Sharing or `agentz-server pair` shows, pairs over the route it was found
//! on, keeps the device token with the certificate's fingerprint (as trust over SSH does), and
//! saves the machine with no SSH target, reached over the network alone.

use agentz_protocol::ClientKind;
use agentz_protocol::network::{DeviceGrant, DeviceKind, NetworkHello};
use anyhow::{Context as _, Result};
use gpui::{Context, DismissEvent, Task};
use ui::prelude::*;

use super::MachineModal;
use crate::discovery::FoundMachine;
use crate::server_client::{VERSION, keep_token, this_mac_name};

/// The found server being added, and the pairing under way.
pub(super) struct Pairing {
    pub(super) found: FoundMachine,
    pub(super) task: Option<Task<()>>,
}

impl MachineModal {
    /// Pairs with the code typed, then saves the machine.
    pub(super) fn pair(&mut self, code: String, cx: &mut Context<Self>) {
        let Some(pairing) = &mut self.pairing else {
            return;
        };
        if pairing.task.is_some() {
            return;
        }
        let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        if code.is_empty() {
            self.error = Some("Enter the code it shows.".into());
            cx.notify();
            return;
        }
        let found = pairing.found.clone();
        let runtime = reqwest_client::runtime().handle().clone();
        let paired = runtime.spawn(pair_over_routes(found.clone(), code));
        pairing.task = Some(cx.spawn(async move |this, cx| {
            let paired = match paired.await {
                Ok(paired) => paired,
                Err(error) => Err(anyhow::anyhow!("pairing ended: {error}")),
            };
            this.update(cx, |this, cx| {
                if let Some(pairing) = &mut this.pairing {
                    pairing.task = None;
                }
                match paired {
                    Ok(addresses) => {
                        this.save_found(&found, addresses, cx);
                        cx.emit(DismissEvent);
                    }
                    Err(error) => {
                        this.error = Some(SharedString::from(format!("{error:#}")));
                        cx.notify();
                    }
                }
            })
            .ok();
        }));
        self.error = None;
        cx.notify();
    }

    /// The dialog for a found server: its code, and where it was found.
    pub(super) fn render_pairing(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let divider = cx.theme().colors().border;
        let (name, place, pairing) = match &self.pairing {
            Some(pairing) => (
                pairing.found.name(),
                pairing
                    .found
                    .routes
                    .first()
                    .map(|route| format!("{} {}", route.kind.label(), route.shown))
                    .unwrap_or_default(),
                pairing.task.is_some(),
            ),
            None => Default::default(),
        };
        let version = self
            .pairing
            .as_ref()
            .map(|pairing| pairing.found.identity.version.clone())
            .unwrap_or_default();
        let has_code = !self.target_input.read(cx).text().trim().is_empty();
        let (note, note_color): (SharedString, Color) = match &self.error {
            Some(error) => (error.clone(), Color::Error),
            None => (format!("{place} · agentZ {version}").into(), Color::Muted),
        };
        v_flex()
            .key_context(super::KEY_CONTEXT)
            .debug_selector(|| "machine-pairing".into())
            .w(rems(32.))
            .elevation_3(cx)
            .overflow_hidden()
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(
                v_flex()
                    .px_4()
                    .pt_3()
                    .pb_2()
                    .gap_0p5()
                    .child(Label::new(format!("Add {name}")))
                    .child(
                        Label::new(format!(
                            "Pair with the code Pair a Device shows in {name}’s Settings › \
                             Sharing, or `agentz-server pair` there."
                        ))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                    ),
            )
            .child(v_flex().px_4().py_2().child(self.render_field(
                "Code",
                "Six digits, good once for 10 minutes.",
                self.target_input.clone(),
                cx,
            )))
            .child(
                h_flex()
                    .mt_2()
                    .px_4()
                    .py_2()
                    .gap_2()
                    .border_t_1()
                    .border_color(divider)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(note).size(LabelSize::Small).color(note_color)),
                    )
                    .child(
                        Button::new("machine-pairing-cancel", "Cancel")
                            .style(ButtonStyle::Subtle)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                    )
                    .child(
                        Button::new(
                            "machine-pairing-add",
                            if pairing { "Pairing…" } else { "Add" },
                        )
                        .style(ButtonStyle::Filled)
                        .disabled(!has_code || pairing)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.confirm(&menu::Confirm, window, cx)
                        })),
                    ),
            )
    }

    fn save_found(&self, found: &FoundMachine, addresses: Vec<String>, cx: &mut Context<Self>) {
        let label = found.name();
        let machine_id = found.identity.machine_id.clone();
        self.app_settings.update(cx, |store, cx| {
            store.update(
                |settings| {
                    let id = settings.add_machine(label, String::new());
                    if let Some(profile) = settings
                        .machines
                        .iter_mut()
                        .find(|profile| profile.id == id)
                    {
                        profile.machine_id = Some(machine_id);
                        profile.addresses = addresses;
                    }
                },
                cx,
            )
        });
    }
}

/// Pairs over the first route that takes the code, keeping the token; the routes' addresses,
/// to save. Call it on the runtime.
async fn pair_over_routes(found: FoundMachine, code: String) -> Result<Vec<String>> {
    let mut last_error = None;
    for route in &found.routes {
        let hello = NetworkHello::Pair {
            code: code.clone(),
            name: this_mac_name(),
            kind: DeviceKind::App,
        };
        let connected = agentz_client::network::connect(
            &tokio::runtime::Handle::current(),
            &route.address,
            Some(&found.fingerprint),
            hello,
            ClientKind::App,
            VERSION.to_string(),
        )
        .await;
        match connected {
            Ok(connected) => {
                connected.connection.close();
                let token = connected.token.context("the server gave no token")?;
                keep_token(
                    &found.identity.machine_id,
                    DeviceGrant {
                        device: connected.device,
                        token: Some(token),
                        fingerprint: connected.fingerprint,
                    },
                    None,
                )?;
                return Ok(found
                    .routes
                    .iter()
                    .map(|route| route.address.clone())
                    .collect());
            }
            // A wrong code is refused the same on every route.
            Err(error) if format!("{error:#}").contains("code") => return Err(error),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("{} has no route to pair over", found.name())))
}
