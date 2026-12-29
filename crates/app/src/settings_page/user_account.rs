//! Settings › Account (`design/user-account`, topic 7 A): profile header, Change Password / Sign
//! Out, end-to-end encrypted Cloud Sync status & per-category switches, connected apps
//! (`connected_apps`), and signed-in devices.

mod connected_apps;

use std::time::{Duration, UNIX_EPOCH};

use gpui::{AnyElement, App, Context, Window};
use ui::{Switch, ToggleState, prelude::*};

use super::rows::{
    render_loading_row, render_row, render_section, render_section_with_actions, render_status_row,
};
use super::{SettingsPage, SettingsPageEvent};
use crate::controls::avatar;
use crate::quick_loading::ask_again_icon;
use crate::settings_page::rows::row_button;
use crate::status_marks::render_failed_icon;
use crate::times::format_ago;
use crate::user_account::{DeviceSession, SyncStatus, UserAccountStore, sign_out_or_confirm};
use crate::user_account_modal::UserAccountModalMode;

impl SettingsPage {
    pub(super) fn render_user_account(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(store) = UserAccountStore::try_global(cx) else {
            return Vec::new();
        };

        let account = store.read(cx);
        if !account.is_signed_in() {
            let (title, description) = match account.status() {
                SyncStatus::SessionExpired(reason) => (
                    "Signed out".to_string(),
                    format!("{reason} Sign in again to go on syncing."),
                ),
                _ => (
                    "Sync".to_string(),
                    "Your machines and settings on every device, encrypted before they leave this one.".to_string(),
                ),
            };
            return vec![render_section(
                "agentZ account",
                vec![render_row(
                    title,
                    description,
                    h_flex()
                        .gap_2()
                        .child(
                            row_button("account-page-create", "Create Account").on_click(
                                cx.listener(|_, _, _, cx| {
                                    cx.emit(SettingsPageEvent::OpenUserAccount(
                                        UserAccountModalMode::CreateAccount,
                                    ));
                                }),
                            ),
                        )
                        .child(
                            row_button("account-page-signin", "Sign In").on_click(cx.listener(
                                |_, _, _, cx| {
                                    cx.emit(SettingsPageEvent::OpenUserAccount(
                                        UserAccountModalMode::SignIn,
                                    ));
                                },
                            )),
                        )
                        .into_any_element(),
                    cx,
                )],
                cx,
            )];
        }

        let username = account.username().unwrap_or_default().to_string();
        let host = account
            .base_url()
            .trim_start_matches("https://")
            .to_string();
        let status = account.status().clone();
        let categories = account.categories();
        let sessions: Vec<DeviceSession> = account.sessions().to_vec();
        let loading_sessions = account.is_loading_sessions();
        let ending_session = account.is_ending_session();
        let devices_error = account.devices_error().cloned();
        let last_synced = account.last_synced_at();

        let mut sections = Vec::new();

        // The first sign-in's question if still undecided: its dialog says what each answer
        // replaces, which can't be undone.
        if let SyncStatus::NeedsFirstSyncChoice(pending) = &status {
            let description = format!(
                "This device has {} and your account has {}. Nothing syncs until you choose how \
                 to combine them.",
                machine_count(pending.local_machines),
                machine_count(pending.cloud_machines)
            );
            sections.push(render_section(
                "Action required",
                vec![render_row(
                    "Combine local and cloud setup",
                    description,
                    // The dialog says what each way does to both sides.
                    row_button("account-first-sync", "Choose…")
                        .on_click(cx.listener(|_, _, _, cx| {
                            // Unless it was answered on another device meanwhile.
                            if UserAccountStore::try_global(cx)
                                .is_some_and(|store| store.read(cx).pending_first_sync().is_some())
                            {
                                cx.emit(SettingsPageEvent::OpenUserAccount(
                                    UserAccountModalMode::SignIn,
                                ));
                            }
                        }))
                        .into_any_element(),
                    cx,
                )],
                cx,
            ));
        }

        // Profile section.
        let sign_out_store = store.clone();
        let profile_row = h_flex()
            .w_full()
            .flex_wrap()
            .justify_between()
            .items_center()
            .px_4()
            .py_3()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(avatar(&username, None, px(34.), cx))
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(Label::new(format!("@{username}")))
                            .child(Label::new(host).size(LabelSize::Small).color(Color::Muted)),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        row_button("account-change-password", "Change Password…").on_click(
                            cx.listener(|_, _, _, cx| {
                                cx.emit(SettingsPageEvent::OpenUserAccount(
                                    UserAccountModalMode::ChangePassword,
                                ));
                            }),
                        ),
                    )
                    .child(
                        row_button("account-sign-out", "Sign Out").on_click(cx.listener(
                            move |_, _, _, cx| {
                                if let Some(request) = sign_out_or_confirm(&sign_out_store, cx) {
                                    cx.emit(SettingsPageEvent::Confirm(request));
                                }
                            },
                        )),
                    ),
            )
            .into_any_element();
        sections.push(render_section("Profile", vec![profile_row], cx));

        // Cloud Sync section with status + Sync Now + 4 category switches (topic 4 A, B, D, C).
        let sync_now_store = store.clone();
        let is_syncing = matches!(status, SyncStatus::Syncing);
        let sync_action = Button::new(
            "account-sync-now",
            if is_syncing { "Syncing…" } else { "Sync Now" },
        )
        .start_icon(ask_again_icon(IconSize::Small, is_syncing))
        .style(ButtonStyle::Subtle)
        .size(ButtonSize::Compact)
        .disabled(is_syncing)
        .on_click(move |_, _, cx| {
            sync_now_store.update(cx, |s, cx| s.sync_now(cx));
        })
        .into_any_element();

        let switch_row = |id: &'static str,
                          title: &'static str,
                          desc: &'static str,
                          checked: bool,
                          on_toggle: Box<dyn Fn(bool, &mut App) + 'static>,
                          cx: &App| {
            let state = if checked {
                ToggleState::Selected
            } else {
                ToggleState::Unselected
            };
            render_row(
                title,
                desc,
                Switch::new(id, state)
                    .on_click(move |next, _, cx| {
                        on_toggle(*next == ToggleState::Selected, cx);
                    })
                    .into_any_element(),
                cx,
            )
        };

        let s_machines = store.clone();
        let s_prefs = store.clone();
        let s_defaults = store.clone();
        let s_shared = store.clone();

        let sync_rows = vec![
            render_sync_status(&status, last_synced, cx),
            switch_row(
                "sync-cat-machines",
                "Machines, routes & tokens",
                "The machines you saved and how to reach them.",
                categories.machines,
                Box::new(move |val, cx| {
                    s_machines.update(cx, |s, cx| s.set_category(|c| c.machines = val, cx));
                }),
                cx,
            ),
            switch_row(
                "sync-cat-preferences",
                "Appearance & preferences",
                "Theme, accent color, text size, sidebar, layouts, favorite models, sounds and notifications.",
                categories.preferences,
                Box::new(move |val, cx| {
                    s_prefs.update(cx, |s, cx| s.set_category(|c| c.preferences = val, cx));
                }),
                cx,
            ),
            switch_row(
                "sync-cat-agent-defaults",
                "Model preferences",
                "The models you hid and their order, for machines you add.",
                categories.agent_defaults,
                Box::new(move |val, cx| {
                    s_defaults.update(cx, |s, cx| s.set_category(|c| c.agent_defaults = val, cx));
                }),
                cx,
            ),
            switch_row(
                "sync-cat-shared-setup",
                "Skills, instructions & MCP",
                "The skills, instructions and MCP servers your machines share.",
                categories.shared_setup,
                Box::new(move |val, cx| {
                    s_shared.update(cx, |s, cx| s.set_category(|c| c.shared_setup = val, cx));
                }),
                cx,
            ),
        ];
        sections.push(render_section_with_actions(
            "Sync",
            sync_rows,
            sync_action,
            cx,
        ));

        sections.extend(self.render_connected_apps(&store, cx));

        // Signed-in devices section.
        let refresh_store = store.clone();
        let refresh_btn = Button::new("account-refresh-devices", "Refresh")
            .style(ButtonStyle::Subtle)
            .size(ButtonSize::Compact)
            .start_icon(ask_again_icon(IconSize::Small, loading_sessions))
            .disabled(loading_sessions)
            .on_click(move |_, _, cx| {
                refresh_store.update(cx, |s, cx| s.refresh_sessions(cx));
            })
            .into_any_element();

        // This device is always one of them, so none means that they haven't been read.
        let mut device_rows: Vec<AnyElement> = if sessions.is_empty() && devices_error.is_none() {
            vec![render_loading_row("Loading devices…")]
        } else {
            sessions
                .into_iter()
                .enumerate()
                .map(|(index, session)| {
                    let detail = session_detail(&session);
                    let control: AnyElement = if session.current {
                        // Its line says that it's this device; Sign Out is above.
                        div().into_any_element()
                    } else {
                        let revoke_store = store.clone();
                        let session_id = session.id.clone();
                        // Ends that session: its next request fails, and a browser then deletes
                        // what it kept of the account.
                        div()
                            .debug_selector(move || format!("end-session-{index}"))
                            .child(
                                row_button(("end-session", index), "Sign Out")
                                    // The next device moves up once it's gone: a double click
                                    // would sign that one out too.
                                    .disabled(ending_session)
                                    .on_click(move |event, _, cx| {
                                        if event.click_count() > 1 {
                                            return;
                                        }
                                        revoke_store.update(cx, |s, cx| {
                                            s.revoke_session(session_id.clone(), cx)
                                        });
                                    }),
                            )
                            .into_any_element()
                    };
                    render_row(session.device_name, detail, control, cx)
                })
                .collect()
        };
        device_rows.extend(devices_error.map(|(failed, error)| {
            div()
                .debug_selector(|| "account-devices-error".into())
                .child(render_status_row(
                    render_failed_icon().into_any_element(),
                    failed.into(),
                    Some((error.into(), Color::Error)),
                    Vec::new(),
                ))
                .into_any_element()
        }));
        sections.push(render_section_with_actions(
            "Signed-in devices",
            device_rows,
            refresh_btn,
            cx,
        ));

        sections
    }
}

/// A signed-in device's row under its name: what it is, when it signed in and when it was last
/// seen, or that it's this one.
fn session_detail(session: &DeviceSession) -> String {
    let kind = if session.device_kind == "browser" {
        "Browser"
    } else {
        "Desktop"
    };
    let signed_in = format!("Signed in {}", unix_seconds_ago(session.created_at));
    if session.current {
        format!("{kind} · This device · {signed_in}")
    } else {
        format!(
            "{kind} · {signed_in} · Last seen {}",
            unix_seconds_ago(session.last_seen_at)
        )
    }
}

pub(crate) fn sync_status_short(status: &SyncStatus, last_synced: Option<i64>) -> String {
    match status {
        SyncStatus::SignedOut => "Signed out".into(),
        SyncStatus::SessionExpired(_) => "Session expired".into(),
        SyncStatus::Syncing => "Syncing…".into(),
        SyncStatus::NeedsFirstSyncChoice(_) => "Choose how to sync".into(),
        SyncStatus::Error(_) => "Sync error".into(),
        SyncStatus::Synced { at } => format!("Synced {}", unix_seconds_ago(*at)),
        SyncStatus::Idle => match last_synced {
            Some(at) => format!("Synced {}", unix_seconds_ago(at)),
            None => "Ready to sync".into(),
        },
    }
}

fn machine_count(count: usize) -> String {
    match count {
        1 => "1 machine".into(),
        count => format!("{count} machines"),
    }
}

/// How the sync stands, at the top of its section.
fn render_sync_status(status: &SyncStatus, last_synced: Option<i64>, cx: &App) -> AnyElement {
    let (title, description): (SharedString, SharedString) = match status {
        SyncStatus::Syncing => (
            "Syncing…".into(),
            "Your changes are encrypted before they leave this device.".into(),
        ),
        SyncStatus::Error(error) => {
            return render_status_row(
                render_failed_icon().into_any_element(),
                "Sync paused".into(),
                Some((error.clone().into(), Color::Error)),
                Vec::new(),
            );
        }
        SyncStatus::NeedsFirstSyncChoice(_) => (
            "Waiting for your choice".into(),
            "Choose how to combine this device and your account above, and syncing starts.".into(),
        ),
        SyncStatus::Synced { at } => (
            format!("Synced {}", unix_seconds_ago(*at)).into(),
            "Changes go to your other devices by themselves.".into(),
        ),
        // Signed out, the page shows none of this.
        SyncStatus::Idle | SyncStatus::SignedOut | SyncStatus::SessionExpired(_) => (
            match last_synced {
                Some(at) => format!("Last synced {}", unix_seconds_ago(at)).into(),
                None => "Sync is on".into(),
            },
            "Your changes are encrypted before they leave this device.".into(),
        ),
    };
    render_row(title, description, div().into_any_element(), cx)
}

/// [`format_ago`] for the seconds since the epoch the account server sends.
fn unix_seconds_ago(seconds: i64) -> String {
    let time = UNIX_EPOCH + Duration::from_secs(u64::try_from(seconds).unwrap_or_default());
    format_ago(time, crate::clock::now())
}
