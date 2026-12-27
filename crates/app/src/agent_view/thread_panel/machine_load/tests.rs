use agentz_protocol::machine_load::{MachineDisk, MachineLoad, MachinePressure, PressureLevel};
use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{
    Entity, Render, TestAppContext, VisualTestContext, WeakEntity, WindowVisibility, point,
};
use ui::prelude::*;

use super::{Tone, cpu_tone, render_machine_load};
use crate::machines::MachineId;
use crate::server_client::{MachineLoadFeed, ServerClient};

const GB: u64 = 1 << 30;

/// A panel's foot, drawing the rows while `shown`.
struct Foot {
    client: Entity<ServerClient>,
    shown: bool,
}

impl Render for Foot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self
            .shown
            .then(|| render_machine_load(&self.client, window, cx))
            .flatten();
        v_flex().w(px(280.)).children(rows)
    }
}

fn load() -> MachineLoad {
    MachineLoad {
        cpu_utilization: Some(0.02),
        cpu_count: 8,
        available_memory_bytes: 38 * GB,
        total_memory_bytes: 62 * GB,
        used_swap_bytes: 0,
        disk_free_bytes: Some(700 * GB),
        disk_total_bytes: Some(1_536 * GB),
        disks: vec![
            MachineDisk {
                mount: "/".into(),
                label: None,
                free_bytes: 700 * GB,
                total_bytes: 1_536 * GB,
                is_agentz_storage: true,
            },
            MachineDisk {
                mount: "/Volumes/Backup".into(),
                label: Some("Backup".into()),
                free_bytes: 100 * GB,
                total_bytes: 500 * GB,
                is_agentz_storage: false,
            },
        ],
        pressure: MachinePressure {
            disk: PressureLevel::Elevated,
            ..MachinePressure::default()
        },
    }
}

fn open_foot(
    cx: &mut TestAppContext,
) -> (Entity<ServerClient>, Entity<Foot>, &mut VisualTestContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (foot, cx) = cx.add_window_view(|_, _| Foot {
        client: client.clone(),
        shown: true,
    });
    cx.run_until_parked();
    (client, foot, cx)
}

/// The feed the rows hold, if any: taken weakly, so the test doesn't hold it too.
fn held_feed(
    client: &Entity<ServerClient>,
    cx: &mut VisualTestContext,
) -> Option<WeakEntity<MachineLoadFeed>> {
    cx.update(|_, cx| client.read(cx).machine_load_feed_for_test())
}

#[gpui::test]
fn shows_the_machines_load_once_sampled_and_follows_while_drawn(cx: &mut TestAppContext) {
    let (client, foot, cx) = open_foot(cx);
    // Nothing until the server sends a sample, but the feed is followed.
    assert!(cx.debug_bounds("panel-machine-load").is_none());
    let feed = held_feed(&client, cx).expect("the rows hold the feed");
    feed.update(cx, |feed, cx| feed.set_load_for_test(load(), cx))
        .expect("the feed");
    cx.run_until_parked();
    for row in [
        "panel-machine-load-cpu",
        "panel-machine-load-memory",
        "panel-machine-load-disk",
    ] {
        assert!(cx.debug_bounds(row).is_some(), "{row} is drawn");
    }
    // The bars end together, whatever each value's width.
    let cpu = cx
        .debug_bounds("panel-machine-load-cpu-track")
        .expect("CPU bar");
    let disk = cx
        .debug_bounds("panel-machine-load-disk-track")
        .expect("disk bar");
    assert_eq!(cpu.right(), disk.right());
    // 2% fills its minimum, so it shows.
    let fill = cx
        .debug_bounds("panel-machine-load-cpu-fill")
        .expect("CPU fill");
    assert_eq!(fill.size.width, px(6.));

    // Hidden, the window stops following; shown again, it follows anew.
    cx.simulate_visibility_change(WindowVisibility::Hidden);
    cx.run_until_parked();
    assert!(held_feed(&client, cx).is_none());
    cx.simulate_visibility_change(WindowVisibility::Visible);
    cx.run_until_parked();
    assert!(held_feed(&client, cx).is_some());
    // Its rows are there with the last sample, not gone until the next.
    assert!(cx.debug_bounds("panel-machine-load").is_some());

    // A sample from before the connection dropped is too old to start with.
    client.update(cx, |client, cx| client.drop_for_test(cx));
    cx.simulate_visibility_change(WindowVisibility::Hidden);
    cx.run_until_parked();
    cx.simulate_visibility_change(WindowVisibility::Visible);
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-machine-load").is_none());

    // Once the rows aren't drawn, nothing holds the feed, which unsubscribes. A window keeps
    // the frame before the one it drew, element state and all, until it draws again.
    foot.update(cx, |foot, cx| {
        foot.shown = false;
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(held_feed(&client, cx).is_none());
}

#[test]
fn the_cpu_turns_at_the_context_bars_marks() {
    let tones = [79, 80, 89, 90, 100].map(cpu_tone);
    assert_eq!(
        tones,
        [
            Tone::Calm,
            Tone::Warning,
            Tone::Warning,
            Tone::Error,
            Tone::Error
        ]
    );
}

/// Memory's swap takes no row: it goes on after the memory on the same bar, which never runs
/// out of its row, however much there is.
#[gpui::test]
fn swap_goes_on_along_memorys_bar(cx: &mut TestAppContext) {
    let (client, _foot, cx) = open_foot(cx);
    let feed = held_feed(&client, cx).expect("the rows hold the feed");
    let sample = |used_swap_bytes: u64, cx: &mut VisualTestContext| {
        let load = MachineLoad {
            available_memory_bytes: 0,
            used_swap_bytes,
            ..load()
        };
        feed.update(cx, |feed, cx| feed.set_load_for_test(load, cx))
            .expect("the feed");
        cx.run_until_parked();
    };
    sample(0, cx);
    assert!(cx.debug_bounds("panel-machine-load-memory-swap").is_none());
    let bounds = |name: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(name)
            .unwrap_or_else(|| panic!("{name} is drawn"))
    };
    let track = bounds("panel-machine-load-memory-track", cx);
    assert_eq!(
        bounds("panel-machine-load-memory-fill", cx).right(),
        track.right(),
        "a full memory fills the bar"
    );
    for swap in [GB, 10 * GB, 200 * GB] {
        sample(swap, cx);
        let track = bounds("panel-machine-load-memory-track", cx);
        let memory = bounds("panel-machine-load-memory-fill", cx);
        let swap = bounds("panel-machine-load-memory-swap", cx);
        assert_eq!(swap.left(), memory.right() + px(2.), "{memory:?} {swap:?}");
        assert!(swap.size.width >= px(6.), "{swap:?}");
        assert!(swap.right() <= track.right(), "{swap:?} in {track:?}");
    }
}

#[gpui::test]
fn the_disk_rows_tooltip_lists_the_disks(cx: &mut TestAppContext) {
    let (client, _foot, cx) = open_foot(cx);
    let feed = held_feed(&client, cx).expect("the rows hold the feed");
    feed.update(cx, |feed, cx| feed.set_load_for_test(load(), cx))
        .expect("the feed");
    cx.run_until_parked();
    let disk = cx
        .debug_bounds("panel-machine-load-disk")
        .expect("disk row");
    cx.simulate_mouse_move(disk.center(), None, gpui::Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("panel-machine-load-disk-tooltip").is_some(),
        "hovering the row shows its tooltip"
    );
    // Away from the rows, it goes.
    cx.simulate_mouse_move(point(px(270.), px(400.)), None, gpui::Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-machine-load-disk-tooltip").is_none());
}
