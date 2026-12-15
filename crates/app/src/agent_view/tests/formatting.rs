//! Tests of the view's small pieces read on their own: the working shimmer, settings choices,
//! durations, times and model switch labels.

use super::*;
use crate::agent_view::format::humanize_token_count;

struct Shimmer {
    renders: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Render for Shimmer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        shimmering_label("shimmer", "Working for 12s", gpui::black(), cx)
    }
}

/// The shimmer draws on a timer, `LOOPING_ANIMATION_FPS` times a second, not on every frame.
#[gpui::test]
fn the_shimmer_redraws_at_the_looping_rate(cx: &mut TestAppContext) {
    cx.update(crate::init_for_test);
    let renders = std::rc::Rc::new(std::cell::Cell::new(0));
    cx.open_window(gpui::size(px(200.), px(40.)), {
        let renders = renders.clone();
        move |_, _| Shimmer { renders }
    });
    cx.run_until_parked();
    let before = renders.get();
    for _ in 0..100 {
        cx.executor().advance_clock(Duration::from_millis(10));
        cx.run_until_parked();
    }
    let drawn = renders.get() - before;
    let expected = LOOPING_ANIMATION_FPS as usize;
    assert!(
        drawn.abs_diff(expected) <= 2,
        "drew {drawn} times in a second, expected about {expected}"
    );
}

/// The band moves at a steady pace: a short label still sweeps in t3code's 2.2 s, and on a
/// long command it moves under two characters a frame rather than racing across.
#[test]
fn the_shimmer_moves_at_a_steady_pace() {
    let (_, period) = shimmer_sweep("Thinking".len());
    assert_eq!(period.as_millis(), 2200);
    for characters in [60, 130, 400] {
        let (distance, period) = shimmer_sweep(characters);
        let per_frame = distance / period.as_secs_f32() / LOOPING_ANIMATION_FPS;
        assert!(
            per_frame < 2.,
            "{characters}: {per_frame} characters a frame"
        );
        assert!(period <= Duration::from_secs(7), "{characters}: {period:?}");
    }
}

/// With Reduce motion on, the shimmer is plain text and asks for no more frames.
#[gpui::test]
fn the_shimmer_holds_still_with_reduced_motion(cx: &mut TestAppContext) {
    cx.update(crate::init_for_test);
    cx.update(|cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.reduce_motion = true, cx)
        })
    });
    assert!(cx.update(|cx| cx.reduce_motion()));
    let renders = std::rc::Rc::new(std::cell::Cell::new(0));
    cx.open_window(gpui::size(px(200.), px(40.)), {
        let renders = renders.clone();
        move |_, _| Shimmer { renders }
    });
    cx.run_until_parked();
    let before = renders.get();
    for _ in 0..100 {
        cx.executor().advance_clock(Duration::from_millis(10));
        cx.run_until_parked();
    }
    assert_eq!(renders.get(), before);
}

#[test]
fn a_settings_choices_are_listed_with_their_groups_and_found_by_value() {
    let ungrouped: acp::SessionConfigSelectOptions = serde_json::from_value(
        serde_json::json!([{"value": "fast", "name": "Fast"}, {"value": "deep", "name": "Deep"}]),
    )
    .expect("ungrouped options");
    let grouped: acp::SessionConfigSelectOptions = serde_json::from_value(serde_json::json!([
        {"group": "claude", "name": "Claude", "options": [{"value": "opus", "name": "Opus"}]},
        {"group": "gpt", "name": "GPT", "options": [{"value": "five", "name": "Five"}]},
    ]))
    .expect("grouped options");
    let listed = |options: &acp::SessionConfigSelectOptions| {
        select_choices(options)
            .into_iter()
            .map(|(group, value, name)| {
                (
                    group.map(|group| group.to_string()),
                    value.0.to_string(),
                    name.to_string(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        listed(&ungrouped),
        [
            (None, "fast".to_string(), "Fast".to_string()),
            (None, "deep".to_string(), "Deep".to_string()),
        ]
    );
    assert_eq!(
        listed(&grouped),
        [
            (
                Some("Claude".to_string()),
                "opus".to_string(),
                "Opus".to_string()
            ),
            (
                Some("GPT".to_string()),
                "five".to_string(),
                "Five".to_string()
            ),
        ]
    );
    let name = |options: &acp::SessionConfigSelectOptions, value: &str| {
        select_choice_name(options, &acp::SessionConfigValueId::new(value))
            .map(|name| name.to_string())
    };
    assert_eq!(name(&ungrouped, "deep").as_deref(), Some("Deep"));
    assert_eq!(name(&grouped, "five").as_deref(), Some("Five"));
    assert_eq!(name(&grouped, "unknown"), None);
}

#[test]
fn durations_read_like_t3codes() {
    let cases = [
        (Duration::from_millis(0), "1ms"),
        (Duration::from_millis(420), "420ms"),
        (Duration::from_millis(8_040), "8.0s"),
        (Duration::from_millis(9_960), "10s"),
        (Duration::from_secs(22), "22s"),
        (Duration::from_secs(60), "1m"),
        (Duration::from_secs(72), "1m 12s"),
        (Duration::from_secs(3_780), "1h 3m"),
    ];
    for (duration, expected) in cases {
        assert_eq!(format_duration(duration), expected);
    }
    assert_eq!(format_elapsed(Duration::from_millis(8_900)), "8s");
    assert_eq!(format_elapsed(Duration::from_secs(72)), "1m 12s");
}

#[test]
fn message_times_name_the_day_when_not_today() {
    use chrono::TimeZone as _;
    let local = |year, month, day, hour, minute| -> SystemTime {
        chrono::Local
            .with_ymd_and_hms(year, month, day, hour, minute, 0)
            .single()
            .expect("a local time")
            .into()
    };
    let now = local(2026, 10, 5, 15, 0);
    assert_eq!(day_aware_time(local(2026, 10, 5, 9, 7), now), "09:07");
    assert_eq!(
        day_aware_time(local(2026, 10, 4, 23, 30), now),
        "yesterday at 23:30"
    );
    assert_eq!(
        day_aware_time(local(2026, 8, 13, 12, 34), now),
        "8/13 12:34"
    );
    assert_eq!(
        day_aware_time(local(2025, 12, 31, 8, 0), now),
        "12/31/2025 08:00"
    );
}

#[test]
fn work_durations_read_as_t3codes() {
    assert_eq!(format_work_duration(Duration::from_secs(42)), "42s");
    assert_eq!(format_work_duration(Duration::from_secs(420)), "7m 0s");
    assert_eq!(format_work_duration(Duration::from_secs(72)), "1m 12s");
    assert_eq!(format_work_duration(Duration::from_secs(3_780)), "1h 3m");
}

/// t3code's model switch divider names only what changed.
#[test]
fn a_model_switch_names_what_changed() {
    use agentz_protocol::thread::ModelChoice;
    let choice = |model: &str, effort: &str| ModelChoice {
        model: Some(model.into()),
        effort: Some(effort.into()),
    };
    assert_eq!(
        model_switch_label(&choice("Sonnet 5.5", "High"), &choice("Opus 5.5", "High")),
        Some("Sonnet 5.5 → Opus 5.5".into())
    );
    assert_eq!(
        model_switch_label(&choice("Opus 5.5", "High"), &choice("Opus 5.5", "Low")),
        Some("High → Low".into())
    );
    assert_eq!(
        model_switch_label(&choice("Opus 5.5", "High"), &choice("Opus 5.5", "High")),
        None
    );

    assert_eq!(
        turn_model_tooltip(&choice("Sonnet 5.5", "High"), &choice("Sonnet 5.5", "High")),
        Some("Sonnet 5.5 · High".into())
    );
    assert_eq!(
        turn_model_tooltip(&choice("Sonnet 5.5", "High"), &choice("Opus 5.5", "Low")),
        Some("Started on Sonnet 5.5 · High · switched to Opus 5.5 · Low".into())
    );
}

#[test]
fn token_counts() {
    assert_eq!(humanize_token_count(950), "950");
    assert_eq!(humanize_token_count(1_234), "1.2k");
    assert_eq!(humanize_token_count(45_400), "45k");
    assert_eq!(humanize_token_count(200_000), "200k");
    assert_eq!(humanize_token_count(1_500_000), "1.5M");
}
