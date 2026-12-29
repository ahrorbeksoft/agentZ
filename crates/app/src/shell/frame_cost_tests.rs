//! What drawing the window costs, measured in a full one: a long thread beside a long list of
//! threads, with the thread's panel and Changes. Run it by itself, in one thread:
//! `cargo test -p app --bin agentz what_a_frame_costs -- --ignored --nocapture`.

use std::collections::BTreeMap;
use std::time::Duration;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Entry, FileDiff, ToolCall, TurnTime};
use gpui::{AssetSource as _, EntityId, TestAppContext, VisualTestContext, point};
use projects::{ProjectsSnapshot, Thread};

use super::full_place::tests::{bounds, open_five, view};
use super::modal_tests::demo_project;
use super::panel_tests::set_panel;
use super::*;
use crate::tabbed_panel::PanelState;

const REPLY: &str = "The totals went wrong because `round` ran **before** the tax was added.\n\n\
- `src/total.ts` now adds the tax first\n- `src/pay.ts` reads the rounded total\n\n\
```ts\nconst total = round(sum + tax);\n```\n\nThe tests pass, and the page shows the right \
total for every currency that has no cents.";

/// A turn: a message, some work and a reply.
fn turn(index: usize) -> Vec<Entry> {
    let call = |name: &str, title: String, kind, text: Vec<String>, diffs| {
        Entry::ToolCall(ToolCall {
            text: text.into_iter().map(Into::into).collect(),
            diffs,
            ..ToolCall::new(
                acp::ToolCallId::new(format!("{name}-{index}")),
                title,
                kind,
                acp::ToolCallStatus::Completed,
            )
        })
    };
    let run = call(
        "run",
        "`npm test`".into(),
        acp::ToolKind::Execute,
        vec!["PASS src/total.test.ts\n".repeat(12)],
        Vec::new(),
    );
    let edit = call(
        "edit",
        "Edit src/total.ts".into(),
        acp::ToolKind::Edit,
        Vec::new(),
        vec![FileDiff {
            path: "/tmp/demo/src/total.ts".into(),
            old_text: Some("const total = round(sum);\n".into()),
            new_text: "const total = round(sum + tax);\n".into(),
            start_line: Some(4),
        }],
    );
    vec![
        Entry::UserMessage(format!("Message {index}: why is the total off by one?")),
        run,
        edit,
        Entry::AgentMessage(REPLY.into()),
    ]
}

/// The window of [`open_five`] with 80 threads in its sidebar and 60 turns in the open one.
pub(super) fn open_full(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    let (shell, cx) = open_five(cx);
    let store = cx.update(|_, cx| Machines::local(cx).read(cx).projects().clone());
    store.update(cx, |store, cx| {
        let mut threads = store.snapshot().threads;
        threads.extend((100..180).map(|id| -> Thread {
            serde_json::from_value(serde_json::json!({
                "id": id,
                "project_id": 1 + id % 4,
                "title": format!("Work out why the total of order {id} is off by one"),
                "agent_id": "mock",
                "session_id": format!("session-{id}"),
            }))
            .expect("a thread")
        }));
        store.set_snapshot(
            ProjectsSnapshot {
                projects: (1..=4)
                    .map(|id| demo_project(id, &format!("/tmp/demo{id}")))
                    .collect(),
                threads,
                ..Default::default()
            },
            cx,
        );
    });
    let thread = view(&shell, cx).read_with(cx, |view, _| view.thread_for_test());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test((0..60).flat_map(turn).collect(), cx);
        thread.update_state_for_test(
            |state| {
                state.finished_turns = (0..60)
                    .map(|index| TurnTime {
                        entries_start: index * 4 + 1,
                        entries_end: index * 4 + 4,
                        duration: Duration::from_secs(48),
                        agent: None,
                        model: None,
                        effort: None,
                        model_changes: Vec::new(),
                        outcome: Default::default(),
                        ended_at: Some(crate::clock::now()),
                        failure: None,
                    })
                    .collect()
            },
            cx,
        );
    });
    cx.run_until_parked();
    (shell, cx)
}

/// Every view the window draws, by name.
pub(super) fn views(
    shell: &Entity<Shell>,
    cx: &mut VisualTestContext,
) -> BTreeMap<&'static str, EntityId> {
    let agent_view = view(shell, cx);
    let composer = agent_view.read_with(cx, |view, _| view.composer_for_test().entity_id());
    let shell_id = shell.entity_id();
    shell.read_with(cx, |shell, cx| {
        let mut views = BTreeMap::from([
            ("shell", shell_id),
            ("sidebar", shell.sidebar.entity_id()),
            ("thread", agent_view.entity_id()),
            ("composer", composer),
        ]);
        views.extend(agent_view.read(cx).parts_for_test());
        views.insert("title bar", shell.title_bar.entity_id());
        views.extend(
            shell
                .diff_panel
                .as_ref()
                .map(|panel| ("changes", panel.entity_id())),
        );
        views
    })
}

/// Runs `change` `count` times, each drawing a frame, and says what one took and which views
/// it rendered.
fn cost(
    name: &str,
    count: usize,
    shell: &Entity<Shell>,
    cx: &mut VisualTestContext,
    mut change: impl FnMut(usize, &mut VisualTestContext),
) {
    let views = views(shell, cx);
    let renders = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            views
                .iter()
                .map(|(name, id)| (*name, window.view_render_count(*id)))
                .collect::<Vec<_>>()
        })
    };
    change(0, cx);
    let before = renders(cx);
    cx.update(|window, _| window.take_view_costs());
    let started = cpu_time();
    for index in 1..=count {
        change(index, cx);
    }
    let per_frame = |time: Duration| time.as_secs_f64() * 1000. / count as f64;
    let took = per_frame(cpu_time() - started);
    let costs: Vec<String> = cx
        .update(|window, _| window.take_view_costs())
        .into_iter()
        .map(|(view, cost)| (view, per_frame(cost)))
        .filter(|(_, cost)| *cost >= 0.1)
        .map(|(view, cost)| {
            let view = view.split('<').next().unwrap_or(view);
            format!("{} {cost:.1}", view.rsplit("::").next().unwrap_or(view))
        })
        .collect();
    let rendered: Vec<String> = renders(cx)
        .into_iter()
        .zip(before)
        .filter(|((_, now), (_, before))| now > before)
        .map(|((name, now), (_, before))| {
            format!("{name} {:.1}", (now - before) as f32 / count as f32)
        })
        .collect();
    println!("{name:<28} {took:>6.2} ms  drew {}", rendered.join(", "));
    println!("{:<28} {:>9}  by view: {}", "", "", costs.join(", "));
}

/// This thread's processor time, which other work on the machine doesn't add to. The system
/// counts it in ticks, so it's for many frames at once.
fn cpu_time() -> Duration {
    let ran = std::fs::read_to_string("/proc/thread-self/schedstat");
    let ran = ran.ok().and_then(|ran| ran.split(' ').next()?.parse().ok());
    Duration::from_nanos(ran.expect("Linux says how long a thread ran"))
}

/// The window's cost for what it does most: the cursor's blink, a letter typed, a streamed
/// chunk, a step of scrolling and the working line's shimmer.
#[test]
#[ignore = "measures how long frames take; run it by itself with --nocapture"]
fn what_a_frame_costs() {
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = TestAppContext::build_with_text_system(
        gpui::TestDispatcher::new(0),
        Some("what_a_frame_costs"),
        text_system,
    );
    cx.update(|cx| {
        let fonts = assets::Assets.list("fonts").expect("the app's fonts");
        let fonts = fonts
            .iter()
            .filter(|path| path.ends_with(".ttf"))
            .filter_map(|path| assets::Assets.load(path).ok().flatten())
            .collect();
        cx.text_system().add_fonts(fonts)
    })
    .expect("the fonts load");
    let (shell, cx) = open_full(&mut cx);
    let cases = [PanelState::Closed, PanelState::Open]
        .into_iter()
        .flat_map(|panel| [(panel, false), (panel, true)]);
    for (panel, keeps_parts) in cases {
        crate::view_part::IS_ON.set(keeps_parts);
        set_panel(&shell, panel, cx);
        if panel == PanelState::Open {
            cx.simulate_resize(gpui::size(px(1920.), px(1080.)));
        }
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let drawing = if keeps_parts {
            "what changed"
        } else {
            "everything"
        };
        println!("-- side panel {panel:?}, drawing {drawing}");
        let agent_view = view(&shell, cx);
        let (thread, composer) = agent_view.read_with(cx, |view, _| {
            (view.thread_for_test(), view.composer_for_test())
        });
        cost("everything (window.refresh)", 40, &shell, cx, |_, cx| {
            cx.update(|window, _| window.refresh())
        });
        cost("blink of the cursor", 40, &shell, cx, |_, cx| {
            composer.update(cx, |_, cx| cx.notify())
        });
        cost("a letter typed", 40, &shell, cx, |index, cx| {
            agent_view.update(cx, |view, cx| {
                view.type_for_test(&"typing ".repeat(1 + index / 7), cx)
            })
        });
        let last = thread.read_with(cx, |thread, _| thread.entries().len() - 1);
        thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
        cost("a streamed chunk", 40, &shell, cx, |index, cx| {
            let text = format!("{REPLY}{}", " and more of it".repeat(index));
            thread.update(cx, |thread, cx| {
                thread.replace_entry_for_test(last, Entry::AgentMessage(text.into()), cx)
            });
        });
        cost("the next frame of animations", 20, &shell, cx, |_, cx| {
            cx.executor().advance_clock(Duration::from_millis(70));
            cx.update(|window, cx| window.simulate_next_frame(cx));
        });
        thread.update(cx, |thread, cx| thread.set_working_for_test(false, cx));
        cx.run_until_parked();
        let over = bounds("agent-conversation", cx).center();
        cost("a step of scrolling", 40, &shell, cx, |index, cx| {
            let delta = if index < 30 { 60. } else { -60. };
            cx.simulate_event(gpui::ScrollEvent {
                position: over,
                delta: gpui::ScrollDelta::Pixels(point(px(0.), px(delta))),
                ..Default::default()
            })
        });
    }
}
