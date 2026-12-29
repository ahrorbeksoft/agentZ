//! What the web app keeps in the browser, and where (the user's decision of December 16, 2026,
//! for public computers). Signed in with Remember me, agentZ keeps its data in the page's
//! `localStorage`, as it always has. Signed in without it, the tab keeps everything in memory
//! from then on: the account session, the vault's keys and cache, the synced machines, every
//! device token and the browser's own pairings while signed in that way. Nothing it writes then
//! outlives the tab, and `localStorage` keeps only what was there before signing in.
//!
//! Memory rather than `sessionStorage`: browsers bring a tab's `sessionStorage` back when a
//! closed tab is reopened (Ctrl-Shift-T) or a session is restored, which on a shared computer
//! hands the next person the session. A reload signs such a tab out, which costs typing the
//! password again.
//!
//! Delete local data (and a session the account ended) removes every agentZ key from
//! `localStorage` and `sessionStorage`. Cache Storage stays on purpose: it holds only the app's
//! code (`site/web/sw.js`'s content-hashed assets, the unpacked module) and dictation's
//! downloaded models, so the app is downloaded once. Here is the logic, over [`StorageArea`]s
//! so it's tested natively; `web_storage.rs` runs it on the page's.

use std::collections::BTreeMap;

use anyhow::Result;

/// The prefix of every key agentZ keeps in `localStorage` or `sessionStorage`.
pub(crate) const KEY_PREFIX: &str = "agentZ:";

/// Set while a tab deletes the browser's data, so the app's other tabs do too: each would
/// otherwise write its settings back as it signs out.
pub(crate) const DELETING_KEY: &str = "agentZ:deleting-local-data";

/// Whether a key is one of agentZ's.
pub(crate) fn is_agentz_key(key: &str) -> bool {
    key.starts_with(KEY_PREFIX)
}

/// A browser's `localStorage` or `sessionStorage`.
pub(crate) trait StorageArea {
    fn get(&self, key: &str) -> Result<Option<String>>;
    fn set(&self, key: &str, value: &str) -> Result<()>;
    fn remove(&self, key: &str) -> Result<()>;
    fn keys(&self) -> Result<Vec<String>>;
}

/// Where agentZ's keys are kept now.
#[derive(Debug, PartialEq)]
enum Keeping {
    /// In `localStorage`.
    Remembered,
    /// In this tab's memory, starting from what `localStorage` had.
    InMemory(BTreeMap<String, String>),
}

pub(crate) struct BrowserData<Area> {
    local: Area,
    session: Area,
    keeping: Keeping,
}

impl<Area: StorageArea> BrowserData<Area> {
    pub(crate) fn new(local: Area, session: Area) -> Self {
        Self {
            local,
            session,
            keeping: Keeping::Remembered,
        }
    }

    /// Whether what's written now outlives the tab.
    pub(crate) fn is_remembered(&self) -> bool {
        self.keeping == Keeping::Remembered
    }

    pub(crate) fn get(&self, key: &str) -> Result<Option<String>> {
        match &self.keeping {
            Keeping::Remembered => self.local.get(key),
            Keeping::InMemory(keys) => Ok(keys.get(key).cloned()),
        }
    }

    pub(crate) fn keys(&self) -> Result<Vec<String>> {
        match &self.keeping {
            Keeping::Remembered => self.local.keys(),
            Keeping::InMemory(keys) => Ok(keys.keys().cloned().collect()),
        }
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) -> Result<()> {
        match &mut self.keeping {
            Keeping::Remembered => self.local.set(key, value),
            Keeping::InMemory(keys) => {
                keys.insert(key.to_string(), value.to_string());
                Ok(())
            }
        }
    }

    pub(crate) fn remove(&mut self, key: &str) -> Result<()> {
        match &mut self.keeping {
            Keeping::Remembered => self.local.remove(key),
            Keeping::InMemory(keys) => {
                keys.remove(key);
                Ok(())
            }
        }
    }

    /// Signing in without Remember me: from now on this tab keeps agentZ's keys in memory,
    /// starting with a copy of what `localStorage` has (the browser's settings and its own
    /// pairings from before), which stays as it is.
    pub(crate) fn keep_in_memory(&mut self) -> Result<()> {
        if !self.is_remembered() {
            return Ok(());
        }
        let mut keys = BTreeMap::new();
        for key in self.local.keys()? {
            if is_agentz_key(&key)
                && let Some(value) = self.local.get(&key)?
            {
                keys.insert(key, value);
            }
        }
        self.keeping = Keeping::InMemory(keys);
        Ok(())
    }

    /// Delete local data: removes every agentZ key from `localStorage` and `sessionStorage`,
    /// and from then on keeps nothing, so nothing the app writes before the page reloads comes
    /// back. With `announce`, the app's other tabs hear of it through [`DELETING_KEY`] and
    /// delete theirs, without announcing it again, which would have the tabs delete and reload
    /// each other for ever.
    pub(crate) fn delete_all(&mut self, announce: bool) -> Result<()> {
        self.keeping = Keeping::InMemory(BTreeMap::new());
        let is_unheard = announce && self.local.set(DELETING_KEY, "1").is_err();
        let mut first_error = None;
        for area in [&self.local, &self.session] {
            let keys = match area.keys() {
                Ok(keys) => keys,
                Err(error) => {
                    first_error.get_or_insert(error);
                    continue;
                }
            };
            for key in keys.into_iter().filter(|key| is_agentz_key(key)) {
                if let Err(error) = area.remove(&key) {
                    first_error.get_or_insert(error);
                }
            }
        }
        // A full storage had no room to tell the other tabs until now.
        if is_unheard
            && let Err(error) = self
                .local
                .set(DELETING_KEY, "1")
                .and_then(|()| self.local.remove(DELETING_KEY))
        {
            first_error.get_or_insert(error);
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    /// A storage area in memory, shared so a test can look at it after handing it over.
    #[derive(Clone, Default)]
    struct Area(Rc<RefCell<BTreeMap<String, String>>>);

    impl Area {
        fn with(entries: &[(&str, &str)]) -> Self {
            let area = Self::default();
            for (key, value) in entries {
                area.0
                    .borrow_mut()
                    .insert(key.to_string(), value.to_string());
            }
            area
        }

        fn snapshot(&self) -> BTreeMap<String, String> {
            self.0.borrow().clone()
        }
    }

    impl StorageArea for Area {
        fn get(&self, key: &str) -> Result<Option<String>> {
            Ok(self.0.borrow().get(key).cloned())
        }
        fn set(&self, key: &str, value: &str) -> Result<()> {
            self.0.borrow_mut().insert(key.into(), value.into());
            Ok(())
        }
        fn remove(&self, key: &str) -> Result<()> {
            self.0.borrow_mut().remove(key);
            Ok(())
        }
        fn keys(&self) -> Result<Vec<String>> {
            Ok(self.0.borrow().keys().cloned().collect())
        }
    }

    #[test]
    fn remembered_writes_go_to_local_storage() {
        let local = Area::default();
        let session = Area::default();
        let mut data = BrowserData::new(local.clone(), session.clone());
        assert!(data.is_remembered());
        data.set("agentZ:account-session.json", "session").unwrap();
        data.set("agentZ:device-tokens", "tokens").unwrap();
        assert_eq!(
            local.snapshot().get("agentZ:account-session.json").cloned(),
            Some("session".to_string())
        );
        assert_eq!(local.snapshot().len(), 2);
        assert_eq!(
            data.keys().unwrap(),
            ["agentZ:account-session.json", "agentZ:device-tokens"]
        );
        assert!(session.snapshot().is_empty());
    }

    #[test]
    fn signed_in_without_remember_me_nothing_reaches_storage() {
        let local = Area::with(&[
            ("agentZ:settings.json", "before"),
            ("agentZ:device-tokens", "own pairing"),
            ("someone-else", "kept"),
        ]);
        let session = Area::default();
        let mut data = BrowserData::new(local.clone(), session.clone());
        let before = local.snapshot();

        data.keep_in_memory().unwrap();
        assert!(!data.is_remembered());
        // What was there reads the same.
        assert_eq!(
            data.get("agentZ:settings.json").unwrap().as_deref(),
            Some("before")
        );
        assert_eq!(data.get("someone-else").unwrap(), None);

        data.set("agentZ:account-session.json", "session token")
            .unwrap();
        data.set("agentZ:device-tokens", "vault's tokens").unwrap();
        data.set("agentZ:settings.json", "synced machines").unwrap();
        data.remove("agentZ:settings.json").unwrap();
        assert_eq!(
            data.get("agentZ:account-session.json").unwrap().as_deref(),
            Some("session token")
        );
        assert_eq!(data.get("agentZ:settings.json").unwrap(), None);
        assert_eq!(
            data.keys().unwrap(),
            ["agentZ:account-session.json", "agentZ:device-tokens"]
        );

        // Neither storage changed.
        assert_eq!(local.snapshot(), before);
        assert!(session.snapshot().is_empty());
    }

    #[test]
    fn delete_all_clears_agentz_keys_from_both_storages_and_keeps_nothing_after() {
        let local = Area::with(&[
            ("agentZ:account-session.json", "session"),
            ("agentZ:device-tokens", "tokens"),
            ("agentZ:settings.json", "machines"),
            ("agentZ:machines/viewed-devbox.json", "viewed"),
            ("agentZ:web-theme", "theme"),
            ("not-ours", "kept"),
        ]);
        let session = Area::with(&[("agentZ:anything", "x"), ("other", "kept")]);
        let mut data = BrowserData::new(local.clone(), session.clone());

        data.delete_all(true).unwrap();
        let expected: BTreeMap<String, String> =
            [("not-ours".to_string(), "kept".to_string())].into();
        assert_eq!(local.snapshot(), expected);
        let expected: BTreeMap<String, String> = [("other".to_string(), "kept".to_string())].into();
        assert_eq!(session.snapshot(), expected);

        // What the app writes until the page reloads stays in memory.
        data.set("agentZ:settings.json", "written while signing out")
            .unwrap();
        assert!(!local.snapshot().contains_key("agentZ:settings.json"));
        assert!(!data.is_remembered());
    }

    /// A storage area with no room for anything more.
    struct Full(Area);

    impl StorageArea for Full {
        fn get(&self, key: &str) -> Result<Option<String>> {
            self.0.get(key)
        }
        fn set(&self, key: &str, value: &str) -> Result<()> {
            anyhow::ensure!(self.0.snapshot().is_empty(), "the quota is used up");
            self.0.set(key, value)
        }
        fn remove(&self, key: &str) -> Result<()> {
            self.0.remove(key)
        }
        fn keys(&self) -> Result<Vec<String>> {
            self.0.keys()
        }
    }

    #[test]
    fn delete_all_clears_a_full_storage() {
        let local = Area::with(&[
            ("agentZ:account-session.json", "session"),
            ("agentZ:device-tokens", "tokens"),
        ]);
        let mut data = BrowserData::new(Full(local.clone()), Full(Area::default()));
        data.delete_all(true).unwrap();
        assert!(local.snapshot().is_empty());
    }

    #[test]
    fn delete_all_from_a_tab_kept_in_memory_clears_local_storage_too() {
        let local = Area::with(&[("agentZ:settings.json", "from before")]);
        let mut data = BrowserData::new(local.clone(), Area::default());
        data.keep_in_memory().unwrap();
        data.delete_all(true).unwrap();
        assert!(local.snapshot().is_empty());
    }

    #[test]
    fn keys_that_are_agentzs() {
        assert!(is_agentz_key(DELETING_KEY));
        assert!(!is_agentz_key("agentz-lowercase"));
    }
}
