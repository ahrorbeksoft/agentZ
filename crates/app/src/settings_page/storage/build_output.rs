//! Deleting pastures' build output and keeping the pastures (design/planned-ui, cow's
//! `clean`): Cleaning up's Clean build output for every pasture, and the broom on a pasture's
//! row for that one. The server skips a pasture whose thread is working.

use gpui::{AnyElement, Context, Entity};
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use super::super::{SettingsPage, render_row};
use super::{CheckoutKey, CheckoutWork, ROW_GROUP, format_size};
use crate::machines::MachineId;
use crate::server_client::ServerClient;

impl SettingsPage {
    /// "Clean build output", with the room it takes now, or what the last Clean Now freed.
    pub(super) fn render_clean_build_output(
        &self,
        machine: MachineId,
        client: &Entity<ServerClient>,
        build_bytes: u64,
        cx: &Context<Self>,
    ) -> AnyElement {
        let is_cleaning = self.storage_page.cleaning_build_output.contains(&machine);
        let description = match self.storage_page.build_output_freed.get(&machine) {
            Some(freed) => format!("Freed {}.", format_size(*freed)),
            None => format!(
                "Deletes target, .build, DerivedData and .turbo in every pasture, keeping the \
                 pastures. {} now.",
                format_size(build_bytes)
            ),
        };
        let client = client.clone();
        let button =
            div()
                .debug_selector(|| "clean-build-output".into())
                .child(
                    Button::new(
                        "clean-build-output",
                        if is_cleaning {
                            "Cleaning…"
                        } else {
                            "Clean Now"
                        },
                    )
                    .style(ButtonStyle::Outlined)
                    .size(ButtonSize::Compact)
                    .label_size(LabelSize::Small)
                    .disabled(is_cleaning)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.clean_every_pasture(machine, &client, cx)
                    })),
                )
                .into_any_element();
        render_row("Clean build output", description, button, cx)
    }

    fn clean_every_pasture(
        &mut self,
        machine: MachineId,
        client: &Entity<ServerClient>,
        cx: &mut Context<Self>,
    ) {
        self.storage_page.error = None;
        self.storage_page.cleaning_build_output.insert(machine);
        let cleaned = client.read(cx).clean_build_output(None, cx);
        cx.spawn(async move |this, cx| {
            let result = cleaned.await;
            this.update(cx, |this, cx| {
                let page = &mut this.storage_page;
                page.cleaning_build_output.remove(&machine);
                match result {
                    Ok(freed) => {
                        page.build_output_freed.insert(machine, freed);
                    }
                    Err(error) => {
                        page.error = Some(format!("Couldn't clean build output: {error:#}").into())
                    }
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }

    /// The broom a pasture's row shows on hover (always on a touch screen), beside the trash.
    pub(super) fn render_clean_pasture_button(
        &self,
        client: &Entity<ServerClient>,
        pasture: CheckoutKey,
        name: SharedString,
        build_bytes: u64,
        is_touch: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let selector = format!("storage-clean-checkout-{name}");
        let client = client.clone();
        div()
            .debug_selector({
                let selector = selector.clone();
                move || selector
            })
            .when(!is_touch, |button| button.visible_on_hover(ROW_GROUP))
            .child(
                IconButton::new(SharedString::from(selector), IconName::Broom)
                    .icon_size(IconSize::Small)
                    .tooltip(Tooltip::text(format!(
                        "Clean Build Output ({})",
                        format_size(build_bytes)
                    )))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.clean_pasture(&client, pasture.clone(), name.clone(), cx)
                    })),
            )
            .into_any_element()
    }

    fn clean_pasture(
        &mut self,
        client: &Entity<ServerClient>,
        pasture: CheckoutKey,
        name: SharedString,
        cx: &mut Context<Self>,
    ) {
        let cleaned = client
            .read(cx)
            .clean_build_output(Some(pasture.1.clone()), cx);
        let failure = async move {
            let error = cleaned.await.err()?;
            Some(SharedString::from(format!(
                "Couldn't clean the build output of {name}: {error:#}"
            )))
        };
        self.track_checkout_work(pasture, CheckoutWork::Cleaning, failure, cx);
    }
}
