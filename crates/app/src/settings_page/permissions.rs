//! Settings › Permissions, on macOS (`design/composer-subthreads` topic 15, t3code's
//! `SnapShotSetupDialog` rows): Screen Recording and Accessibility with macOS's icons, what each
//! lets agents do, and Granted or Open System Settings.
//!
//! Agents' commands run in this Mac's server's terminals, which share the server's grants, so
//! the page asks the server ([`Request::MacPermissions`]) rather than checking the app. Open
//! System Settings asks macOS for the permission there, which adds agentZ to its list, then
//! opens its pane, as t3code does. The page reads them again when the app comes back to the
//! front, as the user returns from System Settings.

use agentz_protocol::mac_permissions::{MacPermission, MacPermissions};
use agentz_protocol::{Request, Response};
use anyhow::anyhow;
use gpui::{AnyElement, Context, Subscription, Task, Window, img};
use ui::prelude::*;
use util::ResultExt as _;

use super::rows::{
    render_row_description, render_row_title, render_section, render_section_with_note,
};
use super::search::searchable;
use super::{Section, SettingsPage};
use crate::machines::MachineId;

/// t3code's `MAC_PERMISSION_SETTINGS_URLS`.
fn settings_url(permission: MacPermission) -> &'static str {
    match permission {
        MacPermission::ScreenRecording => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        }
        MacPermission::Accessibility => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        }
    }
}

/// macOS's icon for the permission, t3code's `MacScreenRecordingIcon` and
/// `MacAccessibilityIcon`.
fn icon_path(permission: MacPermission) -> &'static str {
    match permission {
        MacPermission::ScreenRecording => "images/mac_screen_recording.svg",
        MacPermission::Accessibility => "images/mac_accessibility.svg",
    }
}

fn title(permission: MacPermission) -> &'static str {
    match permission {
        MacPermission::ScreenRecording => "Screen Recording",
        MacPermission::Accessibility => "Accessibility",
    }
}

fn description(permission: MacPermission) -> &'static str {
    match permission {
        MacPermission::ScreenRecording => {
            "Lets agents take screenshots of windows and the screen (screencapture), for UI \
             work and checks."
        }
        MacPermission::Accessibility => "Lets agents click and type in other apps, for UI tests.",
    }
}

fn selector(permission: MacPermission) -> &'static str {
    match permission {
        MacPermission::ScreenRecording => "screen-recording",
        MacPermission::Accessibility => "accessibility",
    }
}

/// What the page knows of the permissions.
#[derive(Default)]
pub(super) struct PermissionsState {
    /// The server's last answer; `None` until it gives one.
    permissions: Option<MacPermissions>,
    /// Why it didn't.
    pub(super) error: Option<SharedString>,
    reading: Option<Task<()>>,
    /// Reads them again as the window comes back to the front.
    activation: Option<Subscription>,
}

impl SettingsPage {
    /// Opening the page reads the permissions, and watches for the app coming back to the
    /// front to read them again.
    pub(super) fn open_permissions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.permissions.activation.is_none() {
            self.permissions.activation =
                Some(cx.observe_window_activation(window, |this, window, cx| {
                    if window.is_window_active() && this.section == Section::Permissions {
                        this.read_permissions(None, cx);
                    }
                }));
        }
        self.read_permissions(None, cx);
    }

    /// Asks this Mac's server for the permissions, after asking macOS for `ask`.
    fn read_permissions(&mut self, ask: Option<MacPermission>, cx: &mut Context<Self>) {
        let request = self
            .machines
            .read(cx)
            .client(MachineId::Local, cx)
            .map(|client| client.read(cx).request(Request::MacPermissions { ask }));
        self.permissions.reading = Some(cx.spawn(async move |this, cx| {
            let answer = match request {
                Some(request) => match request.await {
                    Ok(Response::MacPermissions(permissions)) => Ok(permissions),
                    Ok(response) => Err(anyhow!("unexpected response: {response:?}")),
                    Err(error) => Err(error),
                },
                None => Err(anyhow!("This Mac's server isn't connected")),
            };
            this.update(cx, |this, cx| {
                match answer {
                    Ok(permissions) => {
                        this.permissions.permissions = Some(permissions);
                        this.permissions.error = None;
                    }
                    Err(error) => {
                        log::error!("reading macOS permissions failed: {error:#}");
                        this.permissions.error = Some(format!("{error:#}").into());
                    }
                }
                this.permissions.reading = None;
                cx.notify();
            })
            .log_err();
        }));
    }

    /// Asks macOS for the permission, which adds agentZ to its list, and opens its pane.
    fn open_system_settings(&mut self, permission: MacPermission, cx: &mut Context<Self>) {
        self.read_permissions(Some(permission), cx);
        cx.open_url(settings_url(permission));
    }

    pub(super) fn render_permissions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let rows = [MacPermission::ScreenRecording, MacPermission::Accessibility]
            .into_iter()
            .map(|permission| self.render_permission_row(permission, cx))
            .collect();
        vec![match &self.permissions.error {
            Some(error) => render_section_with_note(
                "macOS permissions",
                rows,
                format!("Couldn't read them: {error}"),
                cx,
            ),
            None => render_section("macOS permissions", rows, cx),
        }]
    }

    fn render_permission_row(
        &self,
        permission: MacPermission,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let granted = self
            .permissions
            .permissions
            .map(|permissions| permissions.granted(permission));
        let control = match granted {
            Some(true) => h_flex()
                .debug_selector(move || format!("{}-granted", selector(permission)))
                .gap_1()
                .child(
                    Icon::new(IconName::Check)
                        .size(IconSize::Small)
                        .color(Color::Success),
                )
                .child(
                    Label::new("Granted")
                        .size(LabelSize::Small)
                        .color(Color::Success),
                )
                .into_any_element(),
            // Offered until an answer says it's granted, so the page works even when the
            // server can't tell.
            Some(false) | None => div()
                .debug_selector(move || format!("{}-open-settings", selector(permission)))
                .child(
                    Button::new(selector(permission), "Open System Settings")
                        .style(ButtonStyle::Outlined)
                        .label_size(LabelSize::Small)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_system_settings(permission, cx)
                        })),
                )
                .into_any_element(),
        };
        let row = h_flex()
            .px_4()
            .py_3()
            .gap_3()
            .child(img(icon_path(permission)).size(px(28.)).flex_none())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(render_row_title(title(permission)))
                    .child(render_row_description(description(permission))),
            )
            .child(div().flex_none().child(control))
            .into_any_element();
        searchable(&[title(permission), description(permission)], row, cx)
    }
}
