//! Which of an account's limits a model spends (`design/usage-panel`, topic 3 A), written once
//! so the thread panel, the model picker's pool headings and its rail tabs always agree, and
//! the tiers' colors, which the panel's meters and the Usage sheet's bars share.
//!
//! An account's limits come in pools when its models have separate allowances: Antigravity
//! reports "Gemini Models" and "Claude and GPT models". A pool is matched by its name: a
//! Gemini model spends "Gemini Models", Claude Opus "Claude and GPT models". A window named
//! for a model, as Claude's "Weekly · Fable", limits only that model, beside the account's
//! shared 5-hour and weekly windows.

use std::time::SystemTime;

use agentz_protocol::accounts::{AccountStatus, LimitWindow, Pace, pace};
use gpui::{App, Hsla};
use theme::ActiveTheme as _;
use ui::Color;

use super::{CRITICAL_PERCENT, LOW_PERCENT, is_resetting};

/// What a model is known by: its value in the agent's model setting and its name there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ModelRef<'a> {
    pub id: &'a str,
    pub name: &'a str,
}

impl ModelRef<'_> {
    /// Whether the model's id or name has `word` in it, in any case.
    fn mentions(&self, word: &str) -> bool {
        let word = word.to_lowercase();
        !word.is_empty()
            && (self.id.to_lowercase().contains(&word) || self.name.to_lowercase().contains(&word))
    }
}

/// One of an account's pools of limits. `label` is `None` for an account with one pool.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pool<'a> {
    pub label: Option<&'a str>,
    pub windows: &'a [LimitWindow],
}

/// The account's pools: its first (`windows`, under `pool`), then its others.
pub(crate) fn pools(status: &AccountStatus) -> Vec<Pool<'_>> {
    std::iter::once(Pool {
        label: status.pool.as_deref(),
        windows: &status.windows,
    })
    .chain(status.other_pools.iter().map(|pool| Pool {
        label: Some(&pool.label),
        windows: &pool.windows,
    }))
    .collect()
}

/// Words of a pool's name that say which models it's for: "Claude and GPT models" is for
/// "claude" and "gpt".
fn pool_words(label: &str) -> impl Iterator<Item = &str> {
    label
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| {
            !word.is_empty() && !["models", "model", "and"].contains(&word.to_lowercase().as_str())
        })
}

/// The pool the model spends, by index in [`pools`]: the one whose name mentions it. A model
/// none names spends the first pool other than the account's first, as Antigravity's
/// third-party models do; without a model, the account's first.
pub(crate) fn pool_index(pools: &[Pool], model: Option<ModelRef>) -> usize {
    let Some(model) = model.filter(|_| pools.len() > 1) else {
        return 0;
    };
    pools
        .iter()
        .position(|pool| {
            pool.label
                .is_some_and(|label| pool_words(label).any(|word| model.mentions(word)))
        })
        .unwrap_or(1)
}

/// The model a window is for, from its label ("Weekly · Fable" is Fable's), or `None` for a
/// window every model spends.
pub(crate) fn window_model(window: &LimitWindow) -> Option<&str> {
    window
        .label
        .split_once(" · ")
        .map(|(_, model)| model.trim())
        .filter(|model| !model.is_empty())
}

/// Whether the window limits the model: a shared window always, a model's own only that model.
pub(crate) fn limits_model(window: &LimitWindow, model: Option<ModelRef>) -> bool {
    match window_model(window) {
        None => true,
        Some(name) => model.is_some_and(|model| model.mentions(name)),
    }
}

/// The limits a model spends on an account.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ModelLimits {
    /// The pool's name, when the account has several.
    pub pool: Option<String>,
    pub windows: Vec<LimitWindow>,
    /// The account's other pools, by name, for the pool chip's tooltip.
    pub other_pools: Vec<(String, Vec<LimitWindow>)>,
}

pub(crate) fn model_limits(status: &AccountStatus, model: Option<ModelRef>) -> ModelLimits {
    let pools = pools(status);
    let index = pool_index(&pools, model);
    let several = pools.len() > 1;
    let windows = pools
        .get(index)
        .map(|pool| {
            pool.windows
                .iter()
                .filter(|window| limits_model(window, model))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    ModelLimits {
        pool: pools
            .get(index)
            .and_then(|pool| pool.label)
            .filter(|_| several)
            .map(str::to_string),
        windows,
        other_pools: pools
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .map(|(_, pool)| {
                (
                    pool.label.unwrap_or_default().to_string(),
                    pool.windows.to_vec(),
                )
            })
            .collect(),
    }
}

/// The window closest to running out, as the rail's tab shows it (topic 7 A). One past its
/// reset is left out, its last read being out of date.
pub(crate) fn tightest<'a>(
    windows: impl IntoIterator<Item = &'a LimitWindow>,
    now: SystemTime,
) -> Option<&'a LimitWindow> {
    windows
        .into_iter()
        .filter(|window| !is_resetting(window, now))
        .min_by_key(|window| window.left_percent())
}

/// A pool's name in a chip: "Claude & GPT" for "Claude and GPT models", "Gemini" for "Gemini
/// Models".
pub(crate) fn pool_short_name(label: &str) -> String {
    let words: Vec<&str> = label
        .split_whitespace()
        .filter(|word| !word.eq_ignore_ascii_case("models"))
        .map(|word| if word == "and" { "&" } else { word })
        .collect();
    if words.is_empty() {
        label.to_string()
    } else {
        words.join(" ")
    }
}

/// How a window's bar or % is drawn, the same tiers in the panel, the picker's headings and
/// its rail: critical when used up or at 10% or less, low at 15% or less or when spending
/// ahead of its pace, healthy otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UsageTone {
    Healthy,
    Low,
    Critical,
}

pub(crate) fn usage_tone(window: &LimitWindow, now: SystemTime) -> UsageTone {
    tone_of(
        window.left_percent(),
        matches!(
            pace(window, now),
            Some(Pace::Close { .. } | Pace::RunsOut { .. })
        ),
    )
}

/// The tier for what's left and whether it's spent ahead of pace, for a figure that isn't
/// one window, as the Usage sheet's pooled percentages.
pub(crate) fn tone_of(left: u8, ahead_of_pace: bool) -> UsageTone {
    if left <= CRITICAL_PERCENT {
        UsageTone::Critical
    } else if left <= LOW_PERCENT || ahead_of_pace {
        UsageTone::Low
    } else {
        UsageTone::Healthy
    }
}

impl UsageTone {
    /// The fill's color everywhere: the rows' text while there's room, the theme's amber or
    /// red only when it warns, so the thread panel and the Usage sheet never disagree.
    pub(crate) fn hsla(self, cx: &App) -> Hsla {
        let status = cx.theme().status();
        match self {
            UsageTone::Healthy => crate::thread_inspector::rows::row_text(cx),
            UsageTone::Low => status.warning,
            UsageTone::Critical => status.error,
        }
    }

    /// The tier as text: `healthy` while there's room, so only a warning stands out.
    pub(crate) fn text_color(self, healthy: Color) -> Color {
        match self {
            UsageTone::Healthy => healthy,
            UsageTone::Low => Color::Warning,
            UsageTone::Critical => Color::Error,
        }
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::accounts::LimitPool;

    use super::*;

    fn window(label: &str, used_percent: f64) -> LimitWindow {
        LimitWindow {
            label: label.into(),
            used_percent,
            resets_at: None,
            length: None,
        }
    }

    fn antigravity() -> AccountStatus {
        AccountStatus {
            pool: Some("Gemini Models".into()),
            windows: vec![window("5-hour", 22.), window("Weekly", 66.)],
            other_pools: vec![LimitPool {
                label: "Claude and GPT models".into(),
                windows: vec![window("5-hour", 0.), window("Weekly", 50.)],
            }],
            ..AccountStatus::default()
        }
    }

    fn model<'a>(id: &'a str, name: &'a str) -> Option<ModelRef<'a>> {
        Some(ModelRef { id, name })
    }

    fn lefts(limits: &ModelLimits) -> Vec<(String, u8)> {
        limits
            .windows
            .iter()
            .map(|window| (window.label.clone(), window.left_percent()))
            .collect()
    }

    #[test]
    fn a_model_spends_the_pool_its_name_is_in() {
        let status = antigravity();
        let opus = model_limits(&status, model("claude-opus-4-6", "Claude Opus 4.6"));
        assert_eq!(opus.pool.as_deref(), Some("Claude and GPT models"));
        assert_eq!(
            lefts(&opus),
            [("5-hour".to_string(), 100), ("Weekly".to_string(), 50)]
        );
        assert_eq!(opus.other_pools[0].0, "Gemini Models");
        let gemini = model_limits(&status, model("gemini-3-pro", "Gemini 3 Pro"));
        assert_eq!(gemini.pool.as_deref(), Some("Gemini Models"));
        assert_eq!(lefts(&gemini)[0], ("5-hour".to_string(), 78));
        // GPT is named too; a model none names is a third-party one.
        assert_eq!(
            model_limits(&status, model("gpt-oss", "GPT-OSS 120B"))
                .pool
                .as_deref(),
            Some("Claude and GPT models")
        );
        assert_eq!(
            model_limits(&status, model("argon", "Argon"))
                .pool
                .as_deref(),
            Some("Claude and GPT models")
        );
        // Without a model, the account's first.
        assert_eq!(
            model_limits(&status, None).pool.as_deref(),
            Some("Gemini Models")
        );
        assert_eq!(
            tightest(&opus.windows, crate::clock::now()).map(|window| window.left_percent()),
            Some(50)
        );
    }

    #[test]
    fn a_models_own_window_limits_only_that_model() {
        let status = AccountStatus {
            windows: vec![
                window("Session", 37.),
                window("Weekly", 72.),
                window("Weekly · Fable", 7.),
            ],
            ..AccountStatus::default()
        };
        let opus = model_limits(&status, model("opus", "Opus 5.5"));
        assert_eq!(opus.pool, None);
        assert_eq!(opus.windows.len(), 2);
        let fable = model_limits(&status, model("fable", "Fable 5.2"));
        assert_eq!(fable.windows.len(), 3);
        assert_eq!(
            tightest(&opus.windows, crate::clock::now()).map(|window| window.left_percent()),
            Some(28)
        );
        assert_eq!(window_model(&status.windows[2]), Some("Fable"));
        assert_eq!(window_model(&status.windows[0]), None);
    }

    #[test]
    fn short_names() {
        assert_eq!(pool_short_name("Claude and GPT models"), "Claude & GPT");
        assert_eq!(pool_short_name("Gemini Models"), "Gemini");
    }

    /// The Usage sheet's pooled figures take the panel's tiers.
    #[test]
    fn pooled_figures_take_the_panels_tiers() {
        assert_eq!(tone_of(10, false), UsageTone::Critical);
        assert_eq!(tone_of(15, false), UsageTone::Low);
        assert_eq!(tone_of(60, true), UsageTone::Low);
        assert_eq!(tone_of(60, false), UsageTone::Healthy);
        assert_eq!(
            UsageTone::Healthy.text_color(Color::Default),
            Color::Default
        );
        assert_eq!(UsageTone::Low.text_color(Color::Muted), Color::Warning);
    }
}
