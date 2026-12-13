//! Settings › General › Updates (`design/updates/` topic 5 D, Zed's and t3code's update rows):
//! the app's version with how its update stands and Check Now, and whether it checks and
//! downloads by itself.

use std::time::SystemTime;

use gpui::{AnyElement, Context};
use ui::{Switch, prelude::*};

use super::SettingsPage;
use super::rows::{render_row, render_row_with_status, render_section};
use crate::server_client::VERSION;
use crate::updates::{AppUpdate, Updates};

impl SettingsPage {
    pub(super) fn render_updates(&self, cx: &mut Context<Self>) -> AnyElement {
        render_section(
            "Updates",
            // The web app is updated where it's served, so it downloads nothing.
            if cfg!(target_family = "wasm") {
                vec![self.render_app_version_row(cx)]
            } else {
                vec![
                    self.render_app_version_row(cx),
                    self.render_download_updates_row(cx),
                ]
            },
            cx,
        )
    }

    fn render_app_version_row(&self, cx: &mut Context<Self>) -> AnyElement {
        if cfg!(target_family = "wasm") {
            return render_row(
                format!("agentZ {VERSION}"),
                "Updated where it's served: reload the page for a new release.",
                div().into_any_element(),
                cx,
            );
        }
        let updates = Updates::global(cx);
        let status = update_status(updates.read(cx), crate::clock::now());
        render_row_with_status(
            format!("agentZ {VERSION}"),
            "",
            Some(status),
            div()
                .debug_selector(|| "check-for-updates".to_string())
                .child(
                    Button::new("check-for-updates", "Check Now")
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::Small)
                        .disabled(updates.read(cx).is_checking())
                        .on_click(move |_, _, cx| {
                            updates.update(cx, |updates, cx| updates.check(true, cx))
                        }),
                )
                .into_any_element(),
            cx,
        )
    }

    fn render_download_updates_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.app_settings.read(cx).settings().download_updates;
        let app_settings = self.app_settings.clone();
        render_row(
            "Download updates automatically",
            "Checks GitHub hourly and downloads a new release, ready for Restart to Update.",
            div()
                .debug_selector(|| "download-updates".to_string())
                .child(Switch::new("download-updates", enabled.into()).on_click(
                    move |state, _, cx| {
                        let enabled = *state == ToggleState::Selected;
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.download_updates = enabled, cx)
                        })
                    },
                ))
                .into_any_element(),
            cx,
        )
    }
}

/// How the app's update stands, under its version: "Up to date · checked 2 minutes ago".
pub(super) fn update_status(updates: &Updates, now: SystemTime) -> (SharedString, Color) {
    if updates.is_checking() {
        return ("Checking for updates…".into(), Color::Muted);
    }
    let text = match updates.app() {
        AppUpdate::Downloading {
            version,
            percent: Some(percent),
        } => format!("Downloading agentZ {version}… {percent}%"),
        AppUpdate::Downloading { version, .. } => format!("Downloading agentZ {version}…"),
        AppUpdate::Installing { version } => format!("Installing agentZ {version}…"),
        AppUpdate::Ready { version } => {
            return (
                format!("agentZ {version} is ready: Update in the title bar restarts into it")
                    .into(),
                Color::Accent,
            );
        }
        AppUpdate::Available { version, reason } => {
            return (
                format!("agentZ {version} is out. {reason}").into(),
                Color::Warning,
            );
        }
        AppUpdate::Failed { error } => return (error.clone().into(), Color::Error),
        AppUpdate::None => match updates.checked_at() {
            Some(checked_at) => format!("Up to date · checked {}", checked_ago(checked_at, now)),
            None => updates
                .not_installable()
                .unwrap_or("Not checked yet")
                .to_string(),
        },
    };
    (text.into(), Color::Muted)
}

/// "just now", "2 minutes ago", "3 hours ago".
fn checked_ago(checked_at: SystemTime, now: SystemTime) -> String {
    let seconds = now.duration_since(checked_at).unwrap_or_default().as_secs();
    let (count, unit) = match seconds {
        0..60 => return "just now".to_string(),
        60..3600 => (seconds / 60, "minute"),
        3600..86400 => (seconds / 3600, "hour"),
        _ => (seconds / 86400, "day"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn says_when_it_last_checked() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let ago = |seconds| checked_ago(now - Duration::from_secs(seconds), now);
        assert_eq!(ago(5), "just now");
        assert_eq!(ago(60), "1 minute ago");
        assert_eq!(ago(150), "2 minutes ago");
        assert_eq!(ago(7200), "2 hours ago");
        assert_eq!(ago(3 * 86400), "3 days ago");
    }
}
