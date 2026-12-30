//! Tests of the settings every machine gets: sounds and their volume, thread titles, auto
//! archive, the subthread limit, agents' own subagents, ACP v2, prompt suggestions and the text
//! size.

use super::*;
use crate::settings_page::sharing::MachineScope;
use crate::shared_settings::SharedSection;
use crate::text_size;

#[gpui::test]
fn picking_when_a_sound_plays_plays_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Notifications, window, cx)
    });
    cx.run_until_parked();
    let pick = |dropdown: &'static str, item: &'static str, cx: &mut gpui::VisualTestContext| {
        let dropdown = cx.debug_bounds(dropdown).expect("the sound has a dropdown");
        cx.simulate_click(dropdown.center(), gpui::Modifiers::none());
        let item = cx.debug_bounds(item).expect("the menu lists the value");
        cx.simulate_click(item.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let settings = page.read_with(cx, |page, cx| page.app_settings.read(cx).settings().clone());
        let played = cx.update(|_, cx| sound::take_played_for_test(cx));
        (
            settings.play_sound_when_finished,
            settings.play_sound_when_input_needed,
            played,
        )
    };

    assert_eq!(
        pick("sound-when-finished", "MENU_ITEM-Always", cx),
        (PlaySound::Always, PlaySound::Always, vec![Sound::Finished])
    );
    assert_eq!(
        pick(
            "sound-when-input-needed",
            "MENU_ITEM-When in another thread",
            cx
        ),
        (
            PlaySound::Always,
            PlaySound::WhenInAnotherThread,
            vec![Sound::NeedsInput]
        )
    );
    assert_eq!(
        pick("sound-when-finished", "MENU_ITEM-When in another app", cx),
        (
            PlaySound::WhenInAnotherApp,
            PlaySound::WhenInAnotherThread,
            vec![Sound::Finished]
        )
    );
    assert_eq!(
        pick("sound-when-finished", "MENU_ITEM-Never", cx),
        (PlaySound::Never, PlaySound::WhenInAnotherThread, Vec::new())
    );
}

/// Only when a thread needs you is off by default; on, it's saved and the finished sound's row
/// dims, its dropdown off.
#[gpui::test]
fn only_when_a_thread_needs_you_dims_the_finished_sound(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Notifications, window, cx)
    });
    cx.run_until_parked();
    let only_when_needed = |cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, cx| {
            page.app_settings
                .read(cx)
                .settings()
                .notify_only_when_needed
        })
    };
    assert!(!only_when_needed(cx));

    let switch = cx
        .debug_bounds("notify-only-when-needed")
        .expect("System notifications has the switch");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(only_when_needed(cx));

    // The finished sound can't be picked while it's on.
    let dropdown = cx
        .debug_bounds("sound-when-finished")
        .expect("the finished sound keeps its row");
    cx.simulate_click(dropdown.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("MENU_ITEM-Always").is_none());

    // The finished row's shorter words move the switch up.
    let switch = cx
        .debug_bounds("notify-only-when-needed")
        .expect("the switch");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!only_when_needed(cx));
}

/// Thread titles are off until they're turned on; then the CLI, its model and the model's
/// reasoning effort can be picked, and each pick goes to the machine's server.
#[gpui::test]
fn thread_titles_pick_a_cli_its_model_and_effort(cx: &mut TestAppContext) {
    use agentz_protocol::title_generation::{TitleGenerationState, TitleModel, TitleProviderInfo};

    let model = |id: &str, name: &str, efforts: &[&str]| TitleModel {
        id: id.into(),
        name: name.into(),
        efforts: efforts.iter().map(|effort| effort.to_string()).collect(),
    };
    let state = TitleGenerationState {
        settings: TitleGeneration::default(),
        providers: vec![
            TitleProviderInfo {
                provider: TitleProvider::Codex,
                installed: true,
                models: vec![
                    model("gpt-6-luna", "GPT-6-Luna", &["low", "high"]),
                    model("gpt-mini", "GPT-Mini", &[]),
                ],
            },
            TitleProviderInfo {
                provider: TitleProvider::Claude,
                installed: false,
                models: vec![model(
                    "claude-haiku-5-5",
                    "Claude Haiku 5.5",
                    &["low", "high"],
                )],
            },
        ],
    };
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| {
            client.set_title_generation_for_test(state, cx)
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::ThreadTitles, window, cx)
    });
    cx.run_until_parked();
    let click = |name: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("{name} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let last_sent = |cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| client.sent_for_test().last().cloned())
    };
    let sent = |settings: TitleGeneration| Some(Request::SetTitleGeneration(settings));

    assert!(cx.debug_bounds("title-provider").is_none());
    click("generate-titles", cx);
    let enabled = TitleGeneration {
        enabled: true,
        ..TitleGeneration::default()
    };
    assert_eq!(last_sent(cx), sent(enabled.clone()));

    // Codex's default model offers its efforts.
    click("title-effort", cx);
    click("MENU_ITEM-High", cx);
    assert_eq!(
        last_sent(cx),
        sent(TitleGeneration {
            effort: Some("high".into()),
            ..enabled.clone()
        })
    );

    // A model without efforts drops the effort, and its row.
    click("title-model", cx);
    click("MENU_ITEM-GPT-Mini", cx);
    assert_eq!(
        last_sent(cx),
        sent(TitleGeneration {
            model: Some("gpt-mini".into()),
            ..enabled.clone()
        })
    );
    assert!(cx.debug_bounds("title-effort").is_none());

    // Another CLI starts at its own default model, and one that isn't installed says so.
    click("title-provider", cx);
    click("MENU_ITEM-Claude (not installed)", cx);
    assert_eq!(
        last_sent(cx),
        sent(TitleGeneration {
            provider: TitleProvider::Claude,
            ..enabled
        })
    );
}

#[gpui::test]
fn letting_go_of_the_volume_saves_it_and_plays_the_finished_sound(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Notifications, window, cx)
    });
    cx.run_until_parked();
    let volume = |cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, cx| {
            page.app_settings.read(cx).settings().sound_volume
        })
    };
    let played =
        |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| sound::take_played_for_test(cx));
    assert_eq!(volume(cx), 1.);
    let slider = cx
        .debug_bounds("sound-volume")
        .expect("the volume has a slider");
    let at = |fraction: f32| {
        gpui::point(
            slider.left() + gpui::px(7.) + (slider.size.width - gpui::px(14.)) * fraction,
            slider.center().y,
        )
    };
    let none = gpui::Modifiers::none();

    // Dragging moves the knob without saving or playing anything.
    cx.simulate_mouse_down(at(1.), gpui::MouseButton::Left, none);
    cx.simulate_mouse_move(at(0.5), gpui::MouseButton::Left, none);
    cx.run_until_parked();
    assert_eq!(volume(cx), 1.);
    assert_eq!(played(cx), []);

    // Past the slider's end, it stops at silent, and letting go anywhere saves it.
    let below = gpui::point(
        slider.left() - gpui::px(40.),
        slider.bottom() + gpui::px(30.),
    );
    cx.simulate_mouse_move(below, gpui::MouseButton::Left, none);
    cx.simulate_mouse_up(below, gpui::MouseButton::Left, none);
    cx.run_until_parked();
    assert_eq!(volume(cx), 0.);
    assert_eq!(played(cx), [Sound::Finished]);

    // A press on the track sets the level there.
    cx.simulate_click(at(0.25), none);
    cx.run_until_parked();
    assert!((volume(cx) - 0.25).abs() < 0.01, "{}", volume(cx));
    assert_eq!(played(cx), [Sound::Finished]);

    // Moving the mouse afterwards changes nothing.
    cx.simulate_mouse_move(at(0.9), None, none);
    cx.run_until_parked();
    assert!((volume(cx) - 0.25).abs() < 0.01);
    assert_eq!(played(cx), []);
}

/// Auto-archive goes through Shared to machines that follow it, without overwriting servers on
/// connect.
#[gpui::test]
fn the_auto_archive_choice_goes_to_every_machine(cx: &mut TestAppContext) {
    let (local, devbox) = machines_with_copies(cx);
    cx.update(|cx| {
        for client in [&local, &devbox] {
            client.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        }
    });
    cx.run_until_parked();
    let last_sent = |client: &Entity<ServerClient>, cx: &mut TestAppContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .rev()
                .find_map(|request| match request {
                    Request::SetAutoArchive(days) => Some(days),
                    _ => None,
                })
        })
    };
    assert_eq!(last_sent(&local, cx), None);
    assert_eq!(last_sent(&devbox, cx), None);

    cx.update(|cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.shared.auto_archive = Some(crate::shared_settings::SharedAutoArchive {
                        days: AutoArchive::AfterThreeDays.days(),
                    })
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
    for client in [&local, &devbox] {
        assert_eq!(last_sent(client, cx), Some(Some(3)));
    }
}

/// The number of subthreads a thread runs at once goes through Shared to machines that follow it,
/// without pushing defaults on connect.
#[gpui::test]
fn the_subthread_limit_goes_to_every_machine(cx: &mut TestAppContext) {
    let (local, devbox) = machines_with_copies(cx);
    cx.update(|cx| {
        for client in [&local, &devbox] {
            client.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        }
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(2000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Subthreads, window, cx)
    });
    cx.run_until_parked();
    let last_sent = |client: &Entity<ServerClient>, cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .rev()
                .find_map(|request| match request {
                    Request::SetSubthreadLimit(limit) => Some(limit),
                    _ => None,
                })
        })
    };
    assert_eq!(last_sent(&local, cx), None);
    assert_eq!(last_sent(&devbox, cx), None);

    let bounds = cx
        .debug_bounds("more-subthreads")
        .expect("the stepper is shown");
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    for client in [&local, &devbox] {
        assert_eq!(
            last_sent(client, cx),
            Some(Some(agentz_protocol::DEFAULT_SUBTHREAD_LIMIT + 1))
        );
    }
}

/// The stepper goes from 1 to 16, then No limit, which every following server is sent; − from No
/// limit goes back to 16.
#[gpui::test]
fn the_subthread_limit_steps_past_16_to_no_limit(cx: &mut TestAppContext) {
    let (local, devbox) = machines_with_copies(cx);
    cx.update(|cx| {
        for client in [&local, &devbox] {
            client.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        }
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(2000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Subthreads, window, cx)
    });
    cx.run_until_parked();
    let limit = |cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, cx| {
            page.app_settings
                .read(cx)
                .settings()
                .shared
                .subthreads
                .unwrap_or_default()
                .subthread_limit
        })
    };
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx.debug_bounds(selector).expect("the stepper is shown");
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let narrow = cx
        .debug_bounds("subthread-limit-value")
        .expect("the value")
        .size
        .width;
    for _ in agentz_protocol::DEFAULT_SUBTHREAD_LIMIT..16 {
        click("more-subthreads", cx);
    }
    assert_eq!(limit(cx), Some(16));
    click("more-subthreads", cx);
    assert_eq!(limit(cx), None);
    // "No limit" takes more room than a number.
    assert!(
        cx.debug_bounds("subthread-limit-value")
            .expect("the value")
            .size
            .width
            > narrow
    );
    let sent_no_limit = local.read_with(cx, |client, _| {
        client
            .sent_for_test()
            .into_iter()
            .any(|request| matches!(request, Request::SetSubthreadLimit(None)))
    });
    assert!(sent_no_limit);
    // + stops at No limit; − goes back to 16.
    click("more-subthreads", cx);
    assert_eq!(limit(cx), None);
    click("fewer-subthreads", cx);
    assert_eq!(limit(cx), Some(16));
}

/// Suggest next prompt is off until switched on in General's Experimental section, and goes through Shared to
/// machines that follow it without pushing defaults on connect.
#[gpui::test]
fn the_next_prompt_switch_goes_to_every_machine(cx: &mut TestAppContext) {
    let (local, devbox) = machines_with_copies(cx);
    cx.update(|cx| {
        for client in [&local, &devbox] {
            client.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        }
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(3000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::General, window, cx)
    });
    cx.run_until_parked();
    let last_sent = |client: &Entity<ServerClient>, cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .rev()
                .find_map(|request| match request {
                    Request::SetPromptSuggestions(suggests) => Some(suggests),
                    _ => None,
                })
        })
    };
    assert_eq!(last_sent(&local, cx), None);
    assert_eq!(last_sent(&devbox, cx), None);

    let bounds = cx
        .debug_bounds("prompt-suggestions")
        .expect("the switch is shown");
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    for client in [&local, &devbox] {
        assert_eq!(last_sent(client, cx), Some(true));
    }
}

/// Suggest next prompt is off until switched on in General's Experimental section, and goes
/// through Shared to machines that follow it without pushing defaults on connect.
#[gpui::test]
fn the_prompt_suggestions_switch_goes_to_every_machine(cx: &mut TestAppContext) {
    let (local, devbox) = machines_with_copies(cx);
    cx.update(|cx| {
        for client in [&local, &devbox] {
            client.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        }
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(3000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::General, window, cx)
    });
    cx.run_until_parked();
    let last_sent = |client: &Entity<ServerClient>, cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .rev()
                .find_map(|request| match request {
                    Request::SetPromptSuggestions(enabled) => Some(enabled),
                    _ => None,
                })
        })
    };
    assert_eq!(last_sent(&local, cx), None);
    assert_eq!(last_sent(&devbox, cx), None);

    let bounds = cx
        .debug_bounds("prompt-suggestions")
        .expect("the switch is shown");
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    for client in [&local, &devbox] {
        assert_eq!(last_sent(client, cx), Some(true));
    }
}

/// Continue threads after restarts is on until switched off in General's Server section, and goes
/// through Shared to machines that follow it without pushing defaults on connect.
#[gpui::test]
fn the_continue_after_restarts_switch_goes_to_every_machine(cx: &mut TestAppContext) {
    let (local, devbox) = machines_with_copies(cx);
    cx.update(|cx| {
        for client in [&local, &devbox] {
            client.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        }
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(3000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::General, window, cx)
    });
    cx.run_until_parked();
    let last_sent = |client: &Entity<ServerClient>, cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .rev()
                .find_map(|request| match request {
                    Request::SetContinueAfterRestarts(enabled) => Some(enabled),
                    _ => None,
                })
        })
    };
    assert_eq!(last_sent(&local, cx), None);
    assert_eq!(last_sent(&devbox, cx), None);

    let bounds = cx
        .debug_bounds("continue-after-restarts")
        .expect("the switch is shown");
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    for client in [&local, &devbox] {
        assert_eq!(last_sent(client, cx), Some(false));
    }
}

/// Approve everything in Bypass permissions is off until switched on in General's Server section,
/// and goes through Shared to machines that follow it without pushing defaults on connect.
#[gpui::test]
fn the_approve_in_bypass_switch_goes_to_every_machine(cx: &mut TestAppContext) {
    let (local, devbox) = machines_with_copies(cx);
    cx.update(|cx| {
        for client in [&local, &devbox] {
            client.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        }
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(3000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::General, window, cx)
    });
    cx.run_until_parked();
    let last_sent = |client: &Entity<ServerClient>, cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .rev()
                .find_map(|request| match request {
                    Request::SetApproveInBypass(enabled) => Some(enabled),
                    _ => None,
                })
        })
    };
    assert_eq!(last_sent(&local, cx), None);
    assert_eq!(last_sent(&devbox, cx), None);

    let bounds = cx
        .debug_bounds("approve-in-bypass")
        .expect("the switch is shown");
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    for client in [&local, &devbox] {
        assert_eq!(last_sent(client, cx), Some(true));
    }
}

/// Settings › Subthreads' "Agents use their own subagents" turns the setting off through Shared
/// on every following machine, without pushing defaults on connect.
#[gpui::test]
fn the_native_subagents_switch_turns_them_off_on_every_machine(cx: &mut TestAppContext) {
    let (local, devbox) = machines_with_copies(cx);
    cx.update(|cx| {
        for client in [&local, &devbox] {
            client.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        }
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Subthreads, window, cx)
    });
    cx.run_until_parked();
    let enabled = |cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, cx| {
            page.app_settings
                .read(cx)
                .settings()
                .shared
                .subthreads
                .unwrap_or_default()
                .native_subagents
        })
    };
    assert!(enabled(cx));
    let switch = cx
        .debug_bounds("native-subagents")
        .expect("the switch is shown");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!enabled(cx));
    for client in [&local, &devbox] {
        let sent = client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .rev()
                .find_map(|request| match request {
                    Request::SetNativeSubagents(enabled) => Some(enabled),
                    _ => None,
                })
        });
        assert_eq!(sent, Some(false));
    }
}

/// Settings › Appearance's Text size steps the app's text by a pixel within its bounds, and
/// Reset puts it back.
#[gpui::test]
fn the_text_size_stepper_steps_and_resets(cx: &mut TestAppContext) {
    machines_with_copies(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(2000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Appearance, window, cx)
    });
    cx.run_until_parked();
    let size = |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| text_size::text_size(cx));
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx.debug_bounds(selector).expect("the stepper is shown");
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    assert!(cx.debug_bounds("reset-to-default-Text size").is_none());
    click("larger-text", cx);
    assert_eq!(size(cx), 15.);
    click("smaller-text", cx);
    click("smaller-text", cx);
    assert_eq!(size(cx), 13.);
    click("reset-to-default-Text size", cx);
    assert_eq!(size(cx), text_size::DEFAULT_TEXT_SIZE);
    for _ in 0..5 {
        click("smaller-text", cx);
    }
    assert_eq!(size(cx), text_size::MIN_TEXT_SIZE);
}

/// Surface cards take the same width, in a full row and in a last one that isn't.
#[gpui::test]
fn dark_and_light_surface_cards_share_their_width(cx: &mut TestAppContext) {
    machines_with_copies(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Appearance, window, cx)
    });
    cx.run_until_parked();
    let mut width = |card| cx.debug_bounds(card).expect("the card").size.width;
    let first = width("surface-neutral-dark");
    for last in [
        "surface-claude-warm",
        "surface-warm-paper",
        "surface-one-light",
    ] {
        assert_eq!(width(last), first, "{last}");
    }
}

/// Every settings stepper is the same control: its frame is as high and its ends as big on
/// one page as on another, however wide what each shows is.
#[gpui::test]
fn settings_steppers_share_their_frame_and_buttons(cx: &mut TestAppContext) {
    machines_with_copies(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(2000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Appearance, window, cx)
    });
    cx.run_until_parked();
    let text_stepper = cx.debug_bounds("text-size").expect("the text size stepper");
    let smaller = cx
        .debug_bounds("smaller-text")
        .expect("its decrease button");
    let larger = cx.debug_bounds("larger-text").expect("its increase button");

    // Icon-only stepper buttons say what they do under the pointer.
    assert!(cx.debug_bounds("tooltip-Decrease").is_none());
    cx.simulate_mouse_move(smaller.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tooltip-Decrease").is_some());

    page.update_in(cx, |page, window, cx| {
        page.select(Section::Subthreads, window, cx)
    });
    cx.run_until_parked();
    let limit_stepper = cx
        .debug_bounds("subthread-limit")
        .expect("the subthread limit stepper");
    let fewer = cx
        .debug_bounds("fewer-subthreads")
        .expect("its decrease button");
    let more = cx
        .debug_bounds("more-subthreads")
        .expect("its increase button");

    assert_eq!(text_stepper.size.height, px(28.));
    assert_eq!(text_stepper.size.height, limit_stepper.size.height);
    assert_eq!(smaller.size, fewer.size);
    assert_eq!(larger.size, more.size);
}

/// Settings › General › Shell (`design/windows` decision 10 A) lists the shells this
/// computer's server found, with Default, and a pick goes to the server; with none found (a Mac
/// or Linux), there's no row.
#[gpui::test]
fn the_shell_row_picks_from_the_shells_the_server_found(cx: &mut TestAppContext) {
    use std::rc::Rc;

    use agentz_protocol::terminal::{TerminalShell, TerminalShells};

    let shell = |label: &str, path: &str| TerminalShell {
        label: label.into(),
        path: path.into(),
        args: Vec::new(),
    };
    let found = vec![
        shell(
            "Windows PowerShell",
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
        ),
        shell("Command Prompt", r"C:\Windows\System32\cmd.exe"),
        TerminalShell {
            args: vec!["-i".into(), "-l".into()],
            ..shell("Git Bash", r"C:\Program Files\Git\bin\bash.exe")
        },
    ];
    let shells = Rc::new(RefCell::new(TerminalShells {
        found: found.clone(),
        chosen: None,
    }));
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This PC".into(), cx);
        let answered = shells.clone();
        client.update(cx, |client, _| {
            client.answer_for_test(move |request| {
                let mut shells = answered.borrow_mut();
                match request {
                    Request::TerminalShells => {}
                    Request::SetTerminalShell(chosen) => shells.chosen = chosen.clone(),
                    _ => return None,
                }
                Some(Response::TerminalShells(shells.clone()))
            })
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.run_until_parked();
    let click = |name: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("{name} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };

    click("terminal-shell", cx);
    assert!(cx.debug_bounds("terminal-shell-default").is_some());
    click("terminal-shell-git-bash", cx);
    assert_eq!(shells.borrow().chosen, Some(found[2].clone()));
    page.read_with(cx, |page, _| {
        assert_eq!(
            page.shell
                .shells
                .as_ref()
                .and_then(|shells| shells.chosen.clone()),
            Some(found[2].clone())
        )
    });

    click("terminal-shell", cx);
    click("terminal-shell-default", cx);
    assert_eq!(shells.borrow().chosen, None);

    // A server that finds none, as a Mac's or Linux's, has no row.
    shells.borrow_mut().found.clear();
    page.update_in(cx, |page, window, cx| {
        page.select(Section::General, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("terminal-shell").is_none());
    drop(client);
}

/// The machine picked on one page is the one every page shows, and General's Keep running,
/// which is this computer's service, isn't offered as another machine's.
#[gpui::test]
fn the_machine_picked_stays_from_page_to_page(cx: &mut TestAppContext) {
    let (_local, devbox) = machines_with_copies(cx);
    let devbox = devbox.read_with(cx, |client, _| client.machine());
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(3000.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("keep-running").is_some());

    page.update(cx, |page, cx| {
        page.show_scope(MachineScope::Machine(devbox), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("keep-running").is_none());
    assert!(cx.debug_bounds("use-shared-general").is_some());
    assert!(cx.debug_bounds("use-shared-experimental").is_some());
    for section in [
        Section::ThreadTitles,
        Section::Skills,
        Section::Agents,
        Section::Storage,
    ] {
        page.update_in(cx, |page, window, cx| {
            page.select(section, window, cx);
            assert_eq!(page.behavior_view(cx), MachineScope::Machine(devbox));
            assert_eq!(page.storage_view(cx), MachineScope::Machine(devbox));
            assert_eq!(
                page.lists_view(SharedSection::Skills, cx),
                MachineScope::Machine(devbox)
            );
            assert_eq!(page.agents_machine, devbox);
        });
    }
}
