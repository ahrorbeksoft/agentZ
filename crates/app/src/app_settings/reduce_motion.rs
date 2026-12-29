//! Settings › Appearance › Reduce motion: follow the system's own setting, or say it for
//! agentZ alone. What moves asks one function, `App::reduce_motion`, which this decides.

use gpui::App;
use serde::{Deserialize, Serialize};

use super::{AppSettings, AppSettingsStore};

/// Whether non-essential motion holds still (`design/december-29`, topic 33).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", from = "SavedReduceMotion")]
pub enum ReduceMotion {
    /// Follow the system's own setting.
    #[default]
    System,
    On,
    Off,
}

impl ReduceMotion {
    pub const ALL: [Self; 3] = [Self::System, Self::On, Self::Off];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::On => "On",
            Self::Off => "Off",
        }
    }

    fn apply(self, cx: &mut App) {
        let reduce_motion = match self {
            Self::System => cx.system_reduce_motion(),
            Self::On => true,
            Self::Off => false,
        };
        cx.set_reduce_motion(reduce_motion);
    }
}

/// How `reduce_motion` is written in files: a choice, or the switch it was before, whose off
/// was only its default and so follows the system now.
#[derive(Deserialize)]
#[serde(untagged)]
enum SavedReduceMotion {
    Switch(bool),
    Choice(ReduceMotionChoice),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ReduceMotionChoice {
    System,
    On,
    Off,
}

impl From<SavedReduceMotion> for ReduceMotion {
    fn from(saved: SavedReduceMotion) -> Self {
        match saved {
            SavedReduceMotion::Switch(true) | SavedReduceMotion::Choice(ReduceMotionChoice::On) => {
                Self::On
            }
            SavedReduceMotion::Switch(false)
            | SavedReduceMotion::Choice(ReduceMotionChoice::System) => Self::System,
            SavedReduceMotion::Choice(ReduceMotionChoice::Off) => Self::Off,
        }
    }
}

/// Applies the setting, and again whenever the system's own changes.
pub(super) fn init(settings: &AppSettings, cx: &mut App) {
    apply(settings, cx);
    cx.on_system_reduce_motion_change(|cx| {
        if let Some(store) = AppSettingsStore::try_global(cx) {
            let choice = store.read(cx).settings().reduce_motion;
            choice.apply(cx);
        }
    })
    .detach();
}

pub(super) fn apply(settings: &AppSettings, cx: &mut App) {
    settings.reduce_motion.apply(cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    /// The switch it was before was off only by default, so it follows the system now.
    #[test]
    fn an_older_files_switch_still_loads() {
        let read = |json: &str| {
            serde_json::from_str::<AppSettings>(json)
                .expect("the settings load")
                .reduce_motion
        };
        assert_eq!(read(r#"{"reduce_motion": true}"#), ReduceMotion::On);
        assert_eq!(read(r#"{"reduce_motion": false}"#), ReduceMotion::System);
        assert_eq!(read("{}"), ReduceMotion::System);
        for choice in ReduceMotion::ALL {
            let saved = serde_json::to_string(&choice).expect("a choice saves");
            assert_eq!(read(&format!(r#"{{"reduce_motion": {saved}}}"#)), choice);
        }
    }

    #[gpui::test]
    fn system_follows_the_systems_setting_as_it_changes(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        let choose = |choice, cx: &mut TestAppContext| {
            cx.update(|cx| {
                AppSettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(|settings| settings.reduce_motion = choice, cx)
                })
            })
        };
        let reduced = |cx: &mut TestAppContext| cx.update(|cx| cx.reduce_motion());

        assert!(!reduced(cx));
        cx.simulate_system_reduce_motion(true);
        assert!(reduced(cx), "the change shows while the app runs");

        choose(ReduceMotion::Off, cx);
        assert!(!reduced(cx));
        choose(ReduceMotion::On, cx);
        cx.simulate_system_reduce_motion(false);
        assert!(reduced(cx), "On stays on whatever the system says");
        choose(ReduceMotion::System, cx);
        assert!(!reduced(cx));
    }
}
