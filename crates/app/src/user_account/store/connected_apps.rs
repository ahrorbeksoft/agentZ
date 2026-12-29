//! The account's connected apps: Claude Code, Codex, claude.ai and others the user let use
//! agentZ on all their machines, listed and removed here. One is let in only on the account's
//! own page, with its password (`site/web/oauth`).

use gpui::Context;

use super::UserAccountStore;
use crate::user_account::api::{ConnectedApps, is_unauthorized};

/// What the store knows of the account's connected apps.
#[derive(Default)]
pub(super) struct AppsState {
    /// `None` until they're read.
    pub(super) read: Option<AppsRead>,
    /// Why the last read or removal failed.
    pub(super) error: Option<String>,
}

pub(super) enum AppsRead {
    /// The account's server lets none in, so nothing of them is shown.
    NotOffered,
    Offered(ConnectedApps),
}

impl UserAccountStore {
    /// The account's apps, once read from a server that lets any in.
    pub(crate) fn connected_apps(&self) -> Option<&ConnectedApps> {
        match &self.apps.read {
            Some(AppsRead::Offered(apps)) => Some(apps),
            Some(AppsRead::NotOffered) | None => None,
        }
    }

    pub(crate) fn connected_apps_error(&self) -> Option<&str> {
        self.apps.error.as_deref()
    }

    /// Whether the account's server is known to let no apps in.
    pub(crate) fn offers_no_apps(&self) -> bool {
        matches!(self.apps.read, Some(AppsRead::NotOffered))
    }

    /// What apps are given to connect with.
    pub(crate) fn apps_address(&self) -> String {
        match self.connected_apps() {
            Some(apps) => apps.address.clone(),
            None => format!("{}/mcp", self.base_url()),
        }
    }

    /// Whether the account's server is known to let apps in, or nobody is signed in to ask it.
    pub(crate) fn may_offer_apps(&self) -> bool {
        !self.is_signed_in() || self.connected_apps().is_some()
    }

    /// Reads them if they weren't yet.
    pub(crate) fn learn_connected_apps(&mut self, cx: &mut Context<Self>) {
        if self.apps.read.is_none() {
            self.refresh_connected_apps(cx);
        }
    }

    pub(crate) fn refresh_connected_apps(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.session.as_ref().map(|s| s.session_token.clone()) else {
            return;
        };
        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let result = api.list_connected_apps(&token).await;
            this.update(cx, |this, cx| {
                // Another sign-in's, or none's any more.
                if this.session.as_ref().map(|s| &s.session_token) != Some(&token) {
                    return;
                }
                match result {
                    Ok(Some(apps)) => {
                        this.apps = AppsState {
                            read: Some(AppsRead::Offered(apps)),
                            error: None,
                        }
                    }
                    Ok(None) => {
                        this.apps = AppsState {
                            read: Some(AppsRead::NotOffered),
                            error: None,
                        }
                    }
                    // The devices, read beside them, end the session.
                    Err(error) if is_unauthorized(&error) => {}
                    Err(error) => {
                        log::warn!("failed to load the account's connected apps: {error:#}");
                        this.apps.error = Some(format!("Couldn't read them: {error:#}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Ends what the app may do, from its next call on. What it started goes on.
    pub(crate) fn remove_connected_app(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(token) = self.session.as_ref().map(|s| s.session_token.clone()) else {
            return;
        };
        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let result = api.remove_connected_app(&token, &id).await;
            this.update(cx, |this, cx| {
                // Another sign-in's list, or none's any more.
                if this.session.as_ref().map(|s| &s.session_token) != Some(&token) {
                    return;
                }
                match result {
                    Ok(()) => {
                        this.apps.error = None;
                        if let Some(AppsRead::Offered(apps)) = &mut this.apps.read {
                            apps.apps.retain(|app| app.id != id);
                        }
                    }
                    Err(error) if is_unauthorized(&error) => {
                        this.handle_session_expired(&token, format!("{error:#}"), cx);
                    }
                    Err(error) => {
                        this.apps.error = Some(format!("Couldn't remove it: {error:#}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
