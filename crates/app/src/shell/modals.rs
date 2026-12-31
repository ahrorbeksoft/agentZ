//! The modals and overlays over the shell (New Thread, Add Project, machines, confirmations,
//! accounts, the shortcut sheet, command palette, Go To, custom snooze, Update), and giving
//! focus back when they close.

use std::path::Path;

use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, PathPromptOptions,
    PromptLevel, Window,
};
use ui::prelude::*;
use util::ResultExt as _;

use super::{Overlay, OverlayKind, Shell, ThreadView, reveal_project};
use crate::add_project_modal::{AddProjectModal, AddProjectModalEvent};
use crate::agent_login::LoginDialog;
use crate::app_settings::MachineProfile;
use crate::clone_project::{CloneProjectDialog, ProjectCloned};
use crate::command_palette::CommandPalette;
use crate::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::connect_app_modal::ConnectAppModal;
use crate::dialog_layout::PhoneDialog;
use crate::go_to_picker::{GoToPicker, thread_places};
#[cfg(not(target_family = "wasm"))]
use crate::machine_modal::MachineModal;
use crate::machines::{MachineId, Machines, ProjectKey, ThreadKey};
use crate::mcp_sign_in::McpSignInDialog;
use crate::message_secret::AddSecretDialog;
use crate::settings_page::{AccountDialog, AddFromGitHubDialog};
use crate::shortcut_sheet::ShortcutSheet;
use crate::snooze::{CustomSnoozeModal, EditSnoozeOptions};
use crate::updates::UpdateDialog;
use crate::user_account::UserAccountStore;
use crate::user_account_modal::{UserAccountModal, UserAccountModalMode};
use crate::{
    AddProject, CloneRepository, GoTo, ShowShortcuts, ToggleCommandPalette, ToggleProjectSwitcher,
};

impl OverlayKind {
    /// A dialog, centered, rather than a picker near the window's top.
    pub(super) fn is_dialog(self) -> bool {
        match self {
            Self::CloneProject
            | Self::Machine
            | Self::ImportSkills
            | Self::AddSecret
            | Self::ProjectIcon
            | Self::GitHubSkills
            | Self::MoveThread
            | Self::CustomSnooze
            | Self::UpdateDialog
            | Self::UserAccount
            | Self::ConnectApp => true,
            Self::NewThread
            | Self::AddProject
            | Self::ShortcutSheet
            | Self::CommandPalette
            | Self::GoTo
            | Self::ProjectIconFile => false,
        }
    }

    /// How it shows on a phone.
    pub(super) fn on_phone(self) -> PhoneDialog {
        match self {
            Self::NewThread | Self::AddProject | Self::Machine => PhoneDialog::FullSheet,
            _ if self.is_dialog() => PhoneDialog::BottomSheet,
            _ => PhoneDialog::Card,
        }
    }

    /// Whether only Settings opens it, so it goes with it.
    pub(super) fn belongs_to_settings(self) -> bool {
        matches!(
            self,
            Self::ImportSkills | Self::GitHubSkills | Self::ProjectIcon | Self::ProjectIconFile
        )
    }
}

impl Overlay {
    /// Has a press beside the overlay leave it open while `holds_draft` says something is
    /// typed in it.
    fn keep_draft<V: 'static>(&mut self, view: Entity<V>, holds_draft: fn(&V, &App) -> bool) {
        self.holds_draft = Some(Box::new(move |cx| holds_draft(view.read(cx), cx)));
    }
}

impl Shell {
    /// Closes the modal shown, giving back the focus: a question over another dialog gives that
    /// one back, and the others go together.
    pub(super) fn dismiss_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm_dialog.take().is_some() {
            let focus = self.focus_under_confirm.take();
            match self.shown_modal(cx) {
                Some(under) => window.focus(&focus.unwrap_or(under.focus_handle), cx),
                None => self.focus_main(window, cx),
            }
            if let Some(next) = self.waiting_questions.pop_front() {
                self.open_confirm_dialog(next, window, cx);
            }
            cx.notify();
            return;
        }
        let had_dialog = self.account_dialog.take().is_some();
        let had_dialog = self.drop_shown_logins(cx) || had_dialog;
        let overlay = self.overlay.take();
        if !had_dialog && overlay.is_none() {
            return;
        }
        // Another thread may have opened under it meanwhile.
        match overlay
            .and_then(|overlay| overlay.previous_focus)
            .filter(|focus| focus.is_rendered(window))
        {
            Some(focus) => window.focus(&focus, cx),
            None => self.focus_main(window, cx),
        }
        cx.notify();
    }

    /// Whether a question or a login is open, which nothing opens unseen under.
    fn has_question(&self) -> bool {
        self.confirm_dialog.is_some()
            || self.account_dialog.is_some()
            || self.mcp_sign_in.is_some()
            || self.shown_login().is_some()
    }

    /// Whether a dialog is open: one with something to answer or fill in, which nothing under
    /// it takes the keys from. A picker isn't one; it gives way.
    fn has_dialog(&self) -> bool {
        self.has_question()
            || self.overlay_kind().is_some_and(|kind| {
                kind.is_dialog() || matches!(kind, OverlayKind::NewThread | OverlayKind::AddProject)
            })
    }

    /// Closes the picker that's open, for what is about to change under it. Returns `false`
    /// with a dialog open, which stays.
    pub(super) fn clear_way(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.has_dialog() {
            return false;
        }
        if self.overlay.is_some() {
            self.dismiss_modal(window, cx);
        }
        true
    }

    /// The handler of an action on what's under the dialogs. Their keys reach the shell too, so
    /// without this a shortcut would change it out of sight and take the focus.
    pub(super) fn under_dialogs<A: 'static>(
        handler: fn(&mut Self, &A, &mut Window, &mut Context<Self>),
    ) -> impl Fn(&mut Self, &A, &mut Window, &mut Context<Self>) + 'static {
        move |this, action, window, cx| {
            if this.clear_way(window, cx) {
                handler(this, action, window, cx);
            }
        }
    }

    /// Whether an overlay of `kind` may open. Its key closes it when it's open, and it takes
    /// another's place, focus given back first, as Zed's modals replace each other. A picker,
    /// which a key opens from anywhere, never takes a dialog's place.
    pub(super) fn make_room_for(
        &mut self,
        kind: OverlayKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.has_question() {
            return false;
        }
        match self.overlay_kind() {
            Some(open) if open.is_dialog() && !kind.is_dialog() => false,
            Some(open) => {
                self.dismiss_modal(window, cx);
                open != kind || kind.is_dialog()
            }
            None => true,
        }
    }

    pub(super) fn open_overlay<V: Focusable + Render + EventEmitter<DismissEvent>>(
        &mut self,
        kind: OverlayKind,
        view: Entity<V>,
        previous_focus: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> &mut Overlay {
        let subscription =
            cx.subscribe_in(&view, window, |this, _, _: &DismissEvent, window, cx| {
                this.dismiss_modal(window, cx);
            });
        cx.notify();
        self.overlay.insert(Overlay {
            kind,
            focus_handle: view.focus_handle(cx),
            view: view.into(),
            previous_focus,
            holds_draft: None,
            _subscriptions: vec![subscription],
        })
    }

    /// Sign In, Create Account and the account's other forms.
    pub(super) fn open_user_account_modal(
        &mut self,
        mode: UserAccountModalMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_user_account_modal(mode, window, cx);
    }

    /// The account's dialog, unless it can't show now.
    fn show_user_account_modal(
        &mut self,
        mode: UserAccountModalMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<UserAccountModal>> {
        if !self.make_room_for(OverlayKind::UserAccount, window, cx) {
            return None;
        }
        let previous = window.focused(cx);
        let modal = cx.new(|cx| UserAccountModal::new(mode, window, cx));
        self.open_overlay(
            OverlayKind::UserAccount,
            modal.clone(),
            previous,
            window,
            cx,
        )
        .keep_draft(modal.clone(), UserAccountModal::holds_draft);
        Some(modal)
    }

    /// Connect an App, after signing in where nobody is.
    pub(super) fn connect_app(
        &mut self,
        _: &crate::ConnectApp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_signed_in =
            |cx: &App| UserAccountStore::try_global(cx).is_some_and(|a| a.read(cx).is_signed_in());
        if !is_signed_in(cx) {
            let Some(modal) =
                self.show_user_account_modal(UserAccountModalMode::SignIn, window, cx)
            else {
                return;
            };
            // Gone once it's closed, however it was: only signed in does it go on.
            cx.observe_release_in(&modal, window, move |this, _, window, cx| {
                if is_signed_in(cx) {
                    this.connect_app(&crate::ConnectApp, window, cx);
                }
            })
            .detach();
            return;
        }
        if !self.make_room_for(OverlayKind::ConnectApp, window, cx) {
            return;
        }
        let previous = window.focused(cx);
        let modal = cx.new(|cx| ConnectAppModal::new(window, cx));
        self.open_overlay(OverlayKind::ConnectApp, modal, previous, window, cx);
    }

    /// A dialog or picker the settings page made, which gives focus back to the page as it
    /// closes.
    pub(super) fn open_settings_overlay<V: Focusable + Render + EventEmitter<DismissEvent>>(
        &mut self,
        kind: OverlayKind,
        view: Entity<V>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.make_room_for(kind, window, cx) {
            return;
        }
        let previous_focus = self
            .settings_page
            .as_ref()
            .map(|(page, _)| page.focus_handle(cx));
        self.open_overlay(kind, view, previous_focus, window, cx);
    }

    /// Add Skill's Add from GitHub….
    pub(super) fn open_github_skills(
        &mut self,
        dialog: Entity<AddFromGitHubDialog>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings_overlay(OverlayKind::GitHubSkills, dialog.clone(), window, cx);
        if let Some(overlay) = &mut self.overlay {
            overlay.keep_draft(dialog, AddFromGitHubDialog::holds_draft);
        }
    }

    /// The title bar's Update: what it reaches, before it starts (`design/updates/` topic 3 A).
    pub(super) fn open_update_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.make_room_for(OverlayKind::UpdateDialog, window, cx) {
            return;
        }
        let previous_focus = window.focused(cx);
        let dialog = cx.new(|cx| UpdateDialog::new(window, cx));
        self.open_overlay(
            OverlayKind::UpdateDialog,
            dialog,
            previous_focus,
            window,
            cx,
        );
    }

    pub(super) fn overlay_kind(&self) -> Option<OverlayKind> {
        self.overlay.as_ref().map(|overlay| overlay.kind)
    }

    /// How many favorite models the composer with the cursor picks from with ⌘1–⌘9.
    pub(super) fn focused_composer_favorites(&self, window: &Window, cx: &App) -> usize {
        self.open_threads
            .values()
            .find_map(|open_thread| match &open_thread.view {
                ThreadView::Agent(view) => {
                    let view = view.read(cx);
                    view.focus_handle(cx)
                        .is_focused(window)
                        .then(|| view.favorite_count(cx))
                }
                ThreadView::Terminal(_) => None,
            })
            .unwrap_or_default()
    }

    /// Opens the shortcut sheet for what's focused, or closes it.
    pub(super) fn toggle_shortcuts(
        &mut self,
        _: &ShowShortcuts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.make_room_for(OverlayKind::ShortcutSheet, window, cx) {
            return;
        }
        let context_stack = window.context_stack();
        let favorites = self.focused_composer_favorites(window, cx);
        let previous_focus = window.focused(cx);
        let sheet = cx.new(|cx| ShortcutSheet::new(context_stack, favorites, window, cx));
        self.open_overlay(
            OverlayKind::ShortcutSheet,
            sheet,
            previous_focus,
            window,
            cx,
        );
    }

    /// Opens the command palette for what's focused, or closes it.
    pub(super) fn toggle_command_palette(
        &mut self,
        _: &ToggleCommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.make_room_for(OverlayKind::CommandPalette, window, cx) {
            return;
        }
        let Some(previous_focus) = window.focused(cx) else {
            return;
        };
        let palette = {
            let previous_focus = previous_focus.clone();
            cx.new(|cx| CommandPalette::new(previous_focus, window, cx))
        };
        self.open_overlay(
            OverlayKind::CommandPalette,
            palette,
            Some(previous_focus),
            window,
            cx,
        );
    }

    /// Opens Go To, or closes it.
    pub(super) fn toggle_go_to(&mut self, _: &GoTo, window: &mut Window, cx: &mut Context<Self>) {
        if !self.make_room_for(OverlayKind::GoTo, window, cx) {
            return;
        }
        let places = thread_places(cx);
        let previous_focus = window.focused(cx);
        let shell = cx.entity().downgrade();
        let picker = cx.new(|cx| {
            GoToPicker::new(
                places,
                move |place, window, cx| {
                    shell
                        .update(cx, |shell, cx| shell.go_to(place, window, cx))
                        .ok();
                },
                window,
                cx,
            )
        });
        self.open_overlay(OverlayKind::GoTo, picker, previous_focus, window, cx);
    }

    /// Custom… from a snooze menu: how long the thread should be away.
    pub(super) fn open_custom_snooze(
        &mut self,
        threads: Vec<ThreadKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.make_room_for(OverlayKind::CustomSnooze, window, cx) {
            return;
        }
        let modal = cx.new(|cx| CustomSnoozeModal::new(threads, window, cx));
        // It lasts as long as the dialog.
        cx.subscribe_in(
            &modal,
            window,
            |this, _, _: &EditSnoozeOptions, window, cx| {
                this.dismiss_modal(window, cx);
                this.open_snooze_settings(window, cx);
            },
        )
        .detach();
        // What has focus is the menu, which is gone once it closes.
        self.open_overlay(OverlayKind::CustomSnooze, modal, None, window, cx);
    }

    /// With other machines, asks which machine the project is on first.
    pub(super) fn open_folder(
        &mut self,
        _: &AddProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.machines.read(cx).has_remotes() {
            self.open_add_project_modal(None, window, cx);
        } else if cfg!(target_family = "wasm") {
            // A browser has no folders of its own: a project is on a machine it pairs with.
            self.open_machine_modal(None, window, cx);
        } else {
            self.pick_local_folders(window, cx);
        }
    }

    pub(super) fn clone_repository(
        &mut self,
        _: &CloneRepository,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.machines.read(cx).clients().is_empty() {
            // A browser with no machine yet has nowhere to clone to.
            self.open_machine_modal(None, window, cx);
        } else {
            self.open_clone_dialog(None, None, window, cx);
        }
    }

    /// The dialog that clones a repository, with what was pasted in Add Project.
    fn open_clone_dialog(
        &mut self,
        machine: Option<MachineId>,
        typed: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.make_room_for(OverlayKind::CloneProject, window, cx) {
            return;
        }
        let dialog = cx.new(|cx| CloneProjectDialog::new(machine, typed, cx));
        window.focus(&dialog.focus_handle(cx), cx);
        let cloned = cx.subscribe_in(&dialog, window, |this, _, event, window, cx| {
            let ProjectCloned(project) = event;
            this.dismiss_modal(window, cx);
            reveal_project(&this.machines, *project, cx);
        });
        let overlay =
            self.open_overlay(OverlayKind::CloneProject, dialog.clone(), None, window, cx);
        overlay._subscriptions.push(cloned);
        overlay.keep_draft(dialog, CloneProjectDialog::holds_draft);
    }

    fn open_add_project_modal(
        &mut self,
        machine: Option<MachineId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.make_room_for(OverlayKind::AddProject, window, cx) {
            return;
        }
        let modal = cx.new(|cx| AddProjectModal::new(machine, window, cx));
        self.show_add_project_modal(modal, window, cx);
    }

    /// Add Project at this Mac's folders, with why `path` wasn't added, or, without one, why
    /// the system's picker didn't open: a path can be typed there instead. Over a dialog
    /// opened meanwhile, only why.
    fn open_add_project_error(
        &mut self,
        path: Option<&Path>,
        error: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_dialog() || !self.make_room_for(OverlayKind::AddProject, window, cx) {
            drop(window.prompt(PromptLevel::Critical, &error, None, &["OK"], cx));
            return;
        }
        let modal = cx.new(|cx| {
            AddProjectModal::new(Some(MachineId::Local), window, cx).with_error(path, error, cx)
        });
        self.show_add_project_modal(modal, window, cx);
    }

    fn show_add_project_modal(
        &mut self,
        modal: Entity<AddProjectModal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chosen = cx.subscribe_in(&modal, window, |this, _, event, window, cx| match event {
            AddProjectModalEvent::ProjectAdded(project) => {
                this.dismiss_modal(window, cx);
                reveal_project(&this.machines, *project, cx);
            }
            AddProjectModalEvent::ChooseLocalFolder => {
                this.dismiss_modal(window, cx);
                this.pick_local_folders(window, cx);
            }
            AddProjectModalEvent::Clone { machine, typed } => {
                this.dismiss_modal(window, cx);
                this.open_clone_dialog(*machine, Some(typed.clone()), window, cx);
            }
        });
        self.open_overlay(OverlayKind::AddProject, modal, None, window, cx)
            ._subscriptions
            .push(chosen);
    }

    pub(super) fn open_machine_modal(
        &mut self,
        profile: Option<&MachineProfile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Decision 13 B: a browser adds machines by pairing with them, and there's nothing to
        // edit in one it paired with.
        #[cfg(target_family = "wasm")]
        if profile.is_none() {
            self.open_browser_pairing(None, window, cx);
        }
        #[cfg(not(target_family = "wasm"))]
        {
            if !self.make_room_for(OverlayKind::Machine, window, cx) {
                return;
            }
            let modal = cx.new(|cx| MachineModal::new(profile, window, cx));
            self.show_machine_modal(modal, window, cx);
        }
    }

    #[cfg(not(target_family = "wasm"))]
    fn show_machine_modal(
        &mut self,
        modal: Entity<MachineModal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asks = cx.subscribe_in(
            &modal,
            window,
            |this, _, request: &ConfirmRequest, window, cx| {
                this.open_confirm_dialog(request.clone(), window, cx)
            },
        );
        let overlay = self.open_overlay(OverlayKind::Machine, modal.clone(), None, window, cx);
        overlay._subscriptions.push(asks);
        overlay.keep_draft(modal, MachineModal::holds_draft);
    }

    /// The web app's Add Machine, filled in from a pairing link when it's given one.
    #[cfg(target_family = "wasm")]
    pub(crate) fn open_browser_pairing(
        &mut self,
        pairing: Option<crate::pairing::Pairing>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.make_room_for(OverlayKind::Machine, window, cx) {
            return;
        }
        let modal = cx.new(|cx| {
            let modal = crate::pair_modal::PairModal::new(window, cx);
            match pairing {
                Some(found) => modal.with_pairing(found, cx),
                None => modal,
            }
        });
        self.open_overlay(OverlayKind::Machine, modal.clone(), None, window, cx)
            .keep_draft(modal, crate::pair_modal::PairModal::holds_draft);
    }

    /// Found's Add: the machine dialog, asking for the found server's code.
    pub(super) fn open_pair_modal(
        &mut self,
        found: crate::discovery::FoundMachine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A browser pairs at the found server's `tailscale serve` name.
        #[cfg(target_family = "wasm")]
        {
            let address = found
                .routes
                .first()
                .map(|route| route.address.clone())
                .unwrap_or_default();
            let pairing = crate::pairing::Pairing {
                address,
                code: String::new(),
            };
            self.open_browser_pairing(Some(pairing), window, cx);
        }
        #[cfg(not(target_family = "wasm"))]
        {
            if !self.make_room_for(OverlayKind::Machine, window, cx) {
                return;
            }
            let modal = cx.new(|cx| MachineModal::for_found(found, window, cx));
            self.show_machine_modal(modal, window, cx);
        }
    }

    /// A question that opens by itself waits for the one on screen, which would otherwise go
    /// unanswered.
    pub(super) fn ask_in_turn(
        &mut self,
        request: ConfirmRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.confirm_dialog.is_some() {
            self.waiting_questions.push_back(request);
        } else {
            self.open_confirm_dialog(request, window, cx);
        }
    }

    pub(super) fn open_confirm_dialog(
        &mut self,
        request: ConfirmRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The first of two questions keeps what had focus under it.
        if self.confirm_dialog.is_none() {
            self.focus_under_confirm = self.shown_modal(cx).and_then(|_| window.focused(cx));
        }
        let dialog = cx.new(|cx| ConfirmDialog::new(request, window, cx));
        let subscription =
            cx.subscribe_in(&dialog, window, |this, _, _: &DismissEvent, window, cx| {
                this.dismiss_modal(window, cx);
            });
        self.confirm_dialog = Some((dialog, subscription));
        cx.notify();
    }

    /// A server's sign-in, from a card's Sign In or a settings row's Authenticate: over
    /// whatever is under it, focused on the paste field.
    pub(super) fn open_mcp_sign_in(
        &mut self,
        dialog: Entity<McpSignInDialog>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscription =
            cx.subscribe_in(&dialog, window, |this, _, _: &DismissEvent, window, cx| {
                this.dismiss_modal(window, cx);
            });
        self.mcp_sign_in = Some((dialog.clone(), subscription));
        window.focus(&dialog.focus_handle(cx), cx);
        cx.notify();
    }

    /// A composer's Add a secret, over its thread, focused on the value's field. Dismissing
    /// it gives the focus back to the thread.
    pub(super) fn open_add_secret(
        &mut self,
        dialog: Entity<AddSecretDialog>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.make_room_for(OverlayKind::AddSecret, window, cx) {
            return;
        }
        window.focus(&dialog.focus_handle(cx), cx);
        self.open_overlay(OverlayKind::AddSecret, dialog.clone(), None, window, cx)
            .keep_draft(dialog, AddSecretDialog::holds_draft);
    }

    /// A thread's login, from its "needs a login" line, focused by its step.
    pub(super) fn open_login_dialog(
        &mut self,
        thread: ThreadKey,
        dialog: Entity<LoginDialog>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscription =
            cx.subscribe_in(&dialog, window, |this, _, _: &DismissEvent, window, cx| {
                this.dismiss_modal(window, cx);
            });
        self.drop_login_dialog(cx);
        self.login_dialog = Some((thread, dialog, subscription));
        cx.notify();
    }

    /// The login dialog, while its thread is on screen: a key can open another thread with a
    /// login still waiting for the browser, which goes on until the user comes back to it.
    pub(super) fn shown_login(&self) -> Option<&Entity<LoginDialog>> {
        let (thread, dialog, _) = self.login_dialog.as_ref()?;
        self.drawn_threads.contains(thread).then_some(dialog)
    }

    /// Ends a login whose thread's view closed.
    pub(super) fn sync_login_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some((thread, ..)) = &self.login_dialog
            && self.agent_view(*thread).is_none()
        {
            self.drop_login_dialog(cx);
        }
    }

    fn drop_login_dialog(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((_, dialog, _)) = self.login_dialog.take() else {
            return false;
        };
        dialog.update(cx, |dialog, cx| dialog.will_dismiss(cx));
        true
    }

    /// Drops the sign-in's dialog, ending an attempt still waiting for its browser step.
    /// Returns whether one was open, for the focus it had.
    pub(super) fn drop_mcp_sign_in(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((dialog, _)) = self.mcp_sign_in.take() else {
            return false;
        };
        dialog.update(cx, |dialog, cx| dialog.will_dismiss(cx));
        true
    }

    fn drop_shown_logins(&mut self, cx: &mut Context<Self>) -> bool {
        let had_login = self.shown_login().is_some() && self.drop_login_dialog(cx);
        self.drop_mcp_sign_in(cx) || had_login
    }

    /// The settings page's account dialog, which the page focuses as it opens it.
    pub(super) fn open_account_dialog(
        &mut self,
        dialog: Entity<AccountDialog>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscription =
            cx.subscribe_in(&dialog, window, |this, _, _: &DismissEvent, window, cx| {
                this.dismiss_modal(window, cx);
            });
        self.account_dialog = Some((dialog, subscription));
        cx.notify();
    }

    fn pick_local_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("Open".into()),
        });
        // The folder picker shows this Mac's folders.
        let store = Machines::local(cx).read(cx).projects().clone();
        cx.spawn_in(window, async move |this, cx| {
            let paths = match paths.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => {
                    log::error!("failed to pick folders: {error:#}");
                    let error = format!("Couldn't open the folder picker: {error:#}").into();
                    this.update_in(cx, |this, window, cx| {
                        this.open_add_project_error(None, error, window, cx)
                    })
                    .log_err();
                    return;
                }
            };
            let mut last_added = None;
            let mut first_failed = None;
            for path in paths {
                let added = store.update(cx, |store, cx| store.add_project(path.clone(), cx));
                match added.await {
                    Ok(id) => last_added = Some(id),
                    Err(error) => {
                        log::error!("failed to add the project: {error:#}");
                        first_failed.get_or_insert((path, error));
                    }
                }
            }
            this.update_in(cx, |this, window, cx| {
                if let Some(project) = last_added {
                    let project = ProjectKey {
                        machine: MachineId::Local,
                        project,
                    };
                    reveal_project(&this.machines, project, cx);
                }
                if let Some((path, error)) = first_failed {
                    let error = format!("Couldn't add the project: {error:#}").into();
                    this.open_add_project_error(Some(&path), error, window, cx);
                }
            })
            .log_err();
        })
        .detach();
    }

    pub(super) fn toggle_project_switcher(
        &mut self,
        _: &ToggleProjectSwitcher,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switcher_handle.toggle(window, cx);
    }
}
