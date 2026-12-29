//! The web app's tabs on one browser's settings: each changes them as they're stored now, not
//! as it read them when it opened, and takes over what the others change. Which project and
//! machines a tab shows, and whether its sidebar is hidden, stay that tab's own.

use util::ResultExt as _;

use super::{AppSettings, AppSettingsStore, MachineProfile, read_settings, write_settings};

impl AppSettingsStore {
    /// The settings to make a change to: those stored, where another tab may have saved since,
    /// or the ones held when nothing readable is.
    pub(super) fn newest(&self) -> AppSettings {
        if !self.shares_storage {
            return self.settings.clone();
        }
        match read_settings(&self.path).log_err().flatten() {
            Some(stored) => with_own(stored, &self.settings),
            None => self.settings.clone(),
        }
    }

    /// Keeps the machines that are gone from what's `stored`, as only another tab can have
    /// removed them.
    pub(super) fn note_removed_elsewhere(&mut self, stored: &AppSettings) {
        for machine in &self.settings.machines {
            if !stored.machines.iter().any(|other| other.id == machine.id) {
                self.removed_elsewhere.push(machine.clone());
            }
        }
    }

    /// The machines another tab removed, once: the account isn't told of them again.
    pub(crate) fn take_removed_elsewhere(&mut self) -> Vec<MachineProfile> {
        std::mem::take(&mut self.removed_elsewhere)
    }

    /// Written at once, as the next change starts from what's stored.
    pub(super) fn save_shared(&mut self) {
        let result = write_settings(&self.path, &self.settings);
        if result.log_err().is_none() {
            // The browser has no room: what's stored misses this change from now on, so the
            // copy here is the one to go by.
            self.shares_storage = false;
        }
    }

    /// Takes over what another tab saved. It never writes, or two tabs would answer each other
    /// for ever.
    #[cfg(any(target_family = "wasm", test))]
    pub(crate) fn follow_other_tabs(&mut self, cx: &mut gpui::Context<Self>) {
        let settings = self.newest();
        if settings != self.settings {
            self.settings = settings;
            self.show(cx);
        }
    }

    /// Keeps the settings in the file at `path`, as one of the tabs that share it.
    #[cfg(test)]
    pub(crate) fn share_for_test(&mut self, path: std::path::PathBuf) {
        self.path = path;
        self.shares_storage = true;
    }
}

/// The stored settings with what's a tab's own as `own` has it.
fn with_own(stored: AppSettings, own: &AppSettings) -> AppSettings {
    AppSettings {
        scope: own.scope.clone(),
        thread_machines: own.thread_machines.clone(),
        is_sidebar_hidden: own.is_sidebar_hidden,
        ..stored
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::{AppContext as _, Entity, TestAppContext};

    use super::*;
    use crate::app_settings::ThemeMode;
    use crate::machines::Scope;

    fn open_tab(path: &Path, cx: &mut TestAppContext) -> Entity<AppSettingsStore> {
        cx.new(|_| AppSettingsStore {
            settings: AppSettings::default(),
            path: path.to_path_buf(),
            shared_skills_folder: path.with_file_name("shared-skills"),
            shares_storage: true,
            removed_elsewhere: Vec::new(),
            writes: projects::OrderedWrites::default(),
            _save: None,
        })
    }

    fn change(
        tab: &Entity<AppSettingsStore>,
        change: impl FnOnce(&mut AppSettings),
        cx: &mut TestAppContext,
    ) {
        tab.update(cx, |store, cx| store.update(change, cx));
    }

    fn settings(tab: &Entity<AppSettingsStore>, cx: &mut TestAppContext) -> AppSettings {
        tab.read_with(cx, |store, _| store.settings().clone())
    }

    /// Each tab's change is made to what the other saved, not to the copy it opened with, and
    /// both are there for the next tab. What a tab shows isn't changed by the other.
    #[gpui::test]
    fn two_tabs_keep_each_others_changes(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("settings.json");
        let first = open_tab(&path, cx);
        let second = open_tab(&path, cx);

        change(
            &first,
            |settings| {
                settings.add_machine("devbox1".into(), "root@devbox1".into());
                settings.scope = Scope::Chats;
                settings.is_sidebar_hidden = true;
            },
            cx,
        );
        change(
            &second,
            |settings| settings.theme_mode = ThemeMode::Dark,
            cx,
        );
        change(
            &second,
            |settings| {
                settings.add_machine("studio".into(), "studio.local".into());
            },
            cx,
        );

        let of_second = settings(&second, cx);
        let ids: Vec<u64> = of_second
            .machines
            .iter()
            .map(|machine| machine.id)
            .collect();
        assert_eq!(ids, [1, 2]);
        assert_eq!(of_second.scope, Scope::All);
        assert!(!of_second.is_sidebar_hidden);
        let stored = read_settings(&path)
            .expect("the settings parse")
            .expect("the settings are there");
        assert_eq!(stored, of_second);
    }

    /// Hearing of the other tab's change takes it over, but for what's a tab's own, and
    /// leaves the file as that tab wrote it.
    #[gpui::test]
    fn a_tab_follows_the_other_without_writing(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("settings.json");
        let first = open_tab(&path, cx);
        let second = open_tab(&path, cx);
        change(&first, |settings| settings.scope = Scope::Chats, cx);
        change(
            &second,
            |settings| {
                settings.theme_mode = ThemeMode::Light;
                settings.is_sidebar_hidden = true;
            },
            cx,
        );
        let written = std::fs::read(&path).expect("the file");

        first.update(cx, |store, cx| store.follow_other_tabs(cx));
        cx.run_until_parked();
        let of_first = settings(&first, cx);
        assert_eq!(of_first.theme_mode, ThemeMode::Light);
        assert_eq!(of_first.scope, Scope::Chats);
        assert!(!of_first.is_sidebar_hidden);
        assert_eq!(std::fs::read(&path).expect("the file"), written);
    }

    /// Settings that are gone or can't be read leave a tab with its own, which its next change
    /// saves whole.
    #[gpui::test]
    fn unreadable_settings_dont_reset_a_tab(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("settings.json");
        let tab = open_tab(&path, cx);
        change(&tab, |settings| settings.show_thinking = true, cx);

        std::fs::write(&path, "{").expect("writes the file");
        tab.update(cx, |store, cx| store.follow_other_tabs(cx));
        assert!(settings(&tab, cx).show_thinking);
        std::fs::remove_file(&path).expect("removes the file");
        change(&tab, |settings| settings.chats = false, cx);
        let stored = read_settings(&path)
            .expect("the settings parse")
            .expect("the settings are there");
        assert!(stored.show_thinking && !stored.chats);
    }
}
