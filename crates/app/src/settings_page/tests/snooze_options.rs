//! Settings › Threads › Snooze: the options' rows.

use super::*;
use crate::app_settings::{SnoozeDay, SnoozeOption, default_snooze_options};

fn click(selector: &'static str, cx: &mut gpui::VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn options(page: &Entity<SettingsPage>, cx: &mut gpui::VisualTestContext) -> Vec<SnoozeOption> {
    page.read_with(cx, |page, cx| {
        page.app_settings.read(cx).settings().snooze_options.clone()
    })
}

fn set_options(
    options: Vec<SnoozeOption>,
    page: &Entity<SettingsPage>,
    cx: &mut gpui::VisualTestContext,
) {
    page.update(cx, |page, cx| {
        page.app_settings.update(cx, |store, cx| {
            store.update(|settings| settings.snooze_options = options, cx)
        })
    });
    cx.run_until_parked();
}

fn open_threads(cx: &mut TestAppContext) -> (Entity<SettingsPage>, &mut gpui::VisualTestContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(1600.)));
    page.update_in(cx, |page, window, cx| {
        // Fields hear of losing focus only in the active window.
        window.activate_window();
        page.show_section(Section::Threads, window, cx)
    });
    cx.run_until_parked();
    (page, cx)
}

/// Each row saves as it's typed, an amount or a time that isn't one keeps the option as it
/// was, and once focus leaves the rows they're in the order the menu has.
#[gpui::test]
fn the_rows_edit_the_options(cx: &mut TestAppContext) {
    let (page, cx) = open_threads(cx);
    assert!(cx.debug_bounds("snooze-option-4").is_some());
    assert!(cx.debug_bounds("snooze-option-5").is_none());

    set_options(
        vec![
            SnoozeOption::After { minutes: 60 },
            SnoozeOption::After { minutes: 120 },
            SnoozeOption::After { minutes: 48 * 60 },
        ],
        &page,
        cx,
    );
    assert!(cx.debug_bounds("snooze-option-2").is_some());
    assert!(cx.debug_bounds("snooze-option-3").is_none());

    // 1 hour, then 5 days: past the others.
    click("snooze-option-amount-0", cx);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("5");
    assert_eq!(options(&page, cx)[0], SnoozeOption::After { minutes: 300 });
    // Its menu takes the keys, and the row stays where it is, before the sooner one.
    click("snooze-option-unit-0", cx);
    assert_eq!(options(&page, cx)[0], SnoozeOption::After { minutes: 300 });
    click("MENU_ITEM-days", cx);
    let five_days = SnoozeOption::After {
        minutes: 5 * 24 * 60,
    };
    assert_eq!(options(&page, cx)[0], five_days);
    assert!(options(&page, cx).contains(&SnoozeOption::After { minutes: 120 }));
    // The keys are back in its field.
    cx.simulate_input("soon");
    assert_eq!(options(&page, cx)[0], five_days, "not an amount");
    let shown = |page: &Entity<SettingsPage>, cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, _| page.snooze_row_options())
    };
    assert_eq!(
        shown(&page, cx)[0],
        five_days,
        "in its place while it's edited"
    );

    cx.update(|window, cx| window.blur(cx));
    cx.run_until_parked();
    assert_eq!(shown(&page, cx)[2], five_days, "soonest first");

    // Of another kind, it's the time that's typed.
    click("snooze-option-when-0", cx);
    click("MENU_ITEM-Tomorrow", cx);
    cx.simulate_input("7:45");
    assert!(options(&page, cx).contains(&SnoozeOption::At {
        day: SnoozeDay::Tomorrow,
        time: "07:45".parse().expect("a time"),
    }));
}

/// Add Option adds one that isn't there, up to as many as a menu has room for, × removes its
/// row, and Reset brings the defaults back.
#[gpui::test]
fn options_are_added_removed_and_reset(cx: &mut TestAppContext) {
    let (page, cx) = open_threads(cx);
    assert!(cx.debug_bounds("reset-to-default-Snooze options").is_none());
    for count in 6..=8 {
        click("snooze-option-add", cx);
        assert_eq!(options(&page, cx).len(), count);
    }
    let all = options(&page, cx);
    assert!(
        all.iter()
            .all(|option| { all.iter().filter(|other| *other == option).count() == 1 })
    );
    click("snooze-option-add", cx);
    assert_eq!(options(&page, cx).len(), 8, "no more");

    let first = page.read_with(cx, |page, _| page.snooze_row_options()[0]);
    click("snooze-option-remove-0", cx);
    assert_eq!(options(&page, cx).len(), 7);
    assert!(!options(&page, cx).contains(&first));

    click("reset-to-default-Snooze options", cx);
    assert_eq!(options(&page, cx), default_snooze_options());
    assert!(cx.debug_bounds("snooze-option-4").is_some());
    assert!(cx.debug_bounds("snooze-option-5").is_none());
}
