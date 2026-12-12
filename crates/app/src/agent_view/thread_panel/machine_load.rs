//! The thread panel's Machine load rows (t3code's `ThreadDetailsMachineLoad`): CPU, memory
//! and disk on the machine the thread runs on, as muted bars that turn amber or red only while
//! work there stalls, each row's details in its tooltip. The machine's server samples them
//! only while the rows are drawn in a window that can be seen.

mod storage;

use std::rc::Rc;

use agentz_protocol::machine_load::{MachineLoad, PressureLevel};
use gpui::{AnyElement, App, Context, ElementId, Entity, Hsla, Subscription, Window};
use ui::{Tooltip, prelude::*};

use super::AgentView;
use super::blocks::BlockInputs;
use crate::server_client::{MachineLoadFeed, ServerClient};
use crate::thread_inspector::{
    METER_LABEL_WIDTH, METER_ROW_HEIGHT, METER_VALUE_WIDTH, foot_column_width, rows,
    shortens_values,
};
use storage::{
    PrimarySource, StorageSummary, format_bytes, format_bytes_of, percent_of, summarize_storage,
};

/// As high as the foot's Context and usage meters, so the meters keep one rhythm.
const ROW_HEIGHT: Rems = METER_ROW_HEIGHT;

/// Holds the machine's feed while the rows are drawn (it's kept in their element state, which
/// goes once a frame doesn't draw them) and the window can be seen, as t3code's stops while
/// the document is hidden.
struct MachineLoadHold {
    client: Entity<ServerClient>,
    feed: Option<Entity<MachineLoadFeed>>,
    _feed_changes: Option<Subscription>,
    _visibility: Subscription,
}

impl MachineLoadHold {
    fn new(client: Entity<ServerClient>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let visibility = cx.observe_window_visibility(window, |hold, visibility, _, cx| {
            hold.follow(visibility.is_visible(), cx)
        });
        let mut hold = Self {
            client,
            feed: None,
            _feed_changes: None,
            _visibility: visibility,
        };
        hold.follow(window.is_visible(), cx);
        hold
    }

    fn follow(&mut self, is_visible: bool, cx: &mut Context<Self>) {
        if is_visible == self.feed.is_some() {
            return;
        }
        if is_visible {
            let feed = MachineLoadFeed::shared(&self.client, cx);
            // The view drawing the rows observes this hold, so a sample redraws them.
            self._feed_changes = Some(cx.observe(&feed, |_, _, cx| cx.notify()));
            self.feed = Some(feed);
        } else {
            self.feed = None;
            self._feed_changes = None;
        }
        cx.notify();
    }
}

impl AgentView {
    /// The Machine load block, a section of its own under the thread's meters: the machine's
    /// rows, once its server sent a sample.
    pub(super) fn render_machine_load_block(
        &self,
        _: &BlockInputs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        render_machine_load(&self.client, window, cx)
    }
}

/// The rows for `client`'s machine, once its server sent a sample.
pub(super) fn render_machine_load(
    client: &Entity<ServerClient>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let machine = client.read(cx).machine();
    let client = client.clone();
    let hold = window.use_keyed_state(
        ElementId::Name(format!("thread-panel-machine-load-{machine:?}").into()),
        cx,
        move |window, cx| MachineLoadHold::new(client, window, cx),
    );
    let load = hold.read(cx).feed.as_ref()?.read(cx).load()?.clone();
    Some(render_rows(&load, window.rem_size(), cx))
}

/// t3code's `UsageTone`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Calm,
    Warning,
    Error,
}

fn tone_of(level: PressureLevel) -> Tone {
    match level {
        PressureLevel::None => Tone::Calm,
        PressureLevel::Elevated => Tone::Warning,
        PressureLevel::Severe => Tone::Error,
    }
}

type TooltipContent = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct Row {
    id: &'static str,
    label: &'static str,
    /// From 0 to 100; `None` hides the bar.
    fill: Option<u32>,
    tone: Tone,
    value: String,
    tooltip: TooltipContent,
}

fn text_tooltip(text: String, color: Color) -> TooltipContent {
    Rc::new(move |_, _| {
        Label::new(text.clone())
            .size(LabelSize::Small)
            .color(color)
            .into_any_element()
    })
}

/// The machine's rows, their values `short` where the panel stopped growing with the text.
fn machine_rows(load: &MachineLoad, short: bool) -> Vec<Row> {
    let pressure = load.pressure;
    // CPU and storage stalls both slow work down, so the CPU row carries the worse of the two.
    let cpu_tone = tone_of(pressure.cpu.max(pressure.io));
    let cpu_percent = load.cpu_utilization.map(|used| percent_of(f64::from(used)));
    let cpus = match load.cpu_count {
        1 => "1 CPU".to_string(),
        count => format!("{count} CPUs"),
    };
    let used_memory = load
        .total_memory_bytes
        .saturating_sub(load.available_memory_bytes);
    let mut rows = vec![
        Row {
            id: "panel-machine-load-cpu",
            label: "CPU",
            fill: cpu_percent,
            tone: cpu_tone,
            value: cpu_percent
                .map_or_else(|| "Unavailable".into(), |percent| format!("{percent}%")),
            tooltip: if cpu_tone == Tone::Calm {
                text_tooltip(cpus, Color::Default)
            } else {
                text_tooltip(
                    "Work waits for a free CPU or for the disk, so agents run slowly.".into(),
                    Color::Default,
                )
            },
        },
        Row {
            id: "panel-machine-load-memory",
            label: "Memory",
            fill: (load.total_memory_bytes > 0)
                .then(|| percent_of(used_memory as f64 / load.total_memory_bytes as f64)),
            tone: tone_of(pressure.memory),
            value: format_bytes_of(used_memory, load.total_memory_bytes, short),
            tooltip: if pressure.memory == PressureLevel::None {
                text_tooltip(
                    format!("{} available", format_bytes(load.available_memory_bytes)),
                    Color::Default,
                )
            } else {
                text_tooltip(
                    "Agents keep waiting while the system frees up memory.".into(),
                    Color::Default,
                )
            },
        },
    ];
    if let Some(storage) = summarize_storage(load) {
        rows.push(Row {
            id: "panel-machine-load-disk",
            label: "Disk",
            fill: Some(storage.primary.used_percent),
            tone: tone_of(pressure.disk),
            value: format_bytes_of(
                storage.primary.used_bytes,
                storage.primary.total_bytes,
                short,
            ),
            tooltip: disk_tooltip(storage, pressure.disk),
        });
    }
    rows
}

/// t3code's `DiskTooltip`: a warning while the disk runs low, how much is free, and each disk
/// when there are several or the one there is isn't the gauge's.
fn disk_tooltip(storage: StorageSummary, level: PressureLevel) -> TooltipContent {
    Rc::new(move |_, cx| {
        let border = cx.theme().colors().border;
        // Only agentZ's own disk says how little it has left.
        let warning_free = (storage.primary_source == PrimarySource::Agentz)
            .then(|| format_bytes(storage.primary.free_bytes));
        let with_free = |text: &str| match &warning_free {
            Some(free) => format!("{text} · {free} free"),
            None => text.to_string(),
        };
        let warning: Vec<AnyElement> = match level {
            PressureLevel::Severe => vec![
                Label::new(with_free("Almost out of disk space"))
                    .size(LabelSize::Small)
                    .color(Color::Error)
                    .into_any_element(),
                Label::new(
                    "Agents fail once the disk is full. Free space or remove unused worktrees.",
                )
                .size(LabelSize::Small)
                .color(Color::Muted)
                .into_any_element(),
            ],
            PressureLevel::Elevated => vec![
                Label::new(with_free("Running low on disk space"))
                    .size(LabelSize::Small)
                    .color(Color::Warning)
                    .into_any_element(),
            ],
            PressureLevel::None => Vec::new(),
        };
        let has_warning = !warning.is_empty();
        let (headline, detail) = storage.summary_lines();
        let breakdown = storage.shows_disk_breakdown().then(|| {
            let column = || v_flex().gap_0p5();
            h_flex()
                .mt_1p5()
                .pt_1p5()
                .gap_3()
                .border_t_1()
                .border_color(border)
                .items_start()
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .children(storage.disks.iter().map(|disk| {
                            h_flex()
                                .gap_1p5()
                                .min_w_0()
                                .child(
                                    Label::new(disk.display_name.clone())
                                        .size(LabelSize::Small)
                                        .truncate(),
                                )
                                .when(disk.is_agentz_storage, |name| {
                                    name.child(
                                        Label::new("agentZ")
                                            .size(LabelSize::XSmall)
                                            .color(Color::Muted),
                                    )
                                })
                        })),
                )
                .child(
                    column()
                        .flex_none()
                        .items_end()
                        .children(storage.disks.iter().map(|disk| {
                            Label::new(format!(
                                "{} / {}",
                                format_bytes(disk.used_bytes),
                                format_bytes(disk.total_bytes)
                            ))
                            .size(LabelSize::Small)
                        })),
                )
                .child(
                    column()
                        .flex_none()
                        .items_end()
                        .children(storage.disks.iter().map(|disk| {
                            Label::new(format!("{}%", disk.used_percent))
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                        })),
                )
        });
        v_flex()
            .debug_selector(|| "panel-machine-load-disk-tooltip".into())
            .max_w(px(320.))
            .gap_0p5()
            .children(warning)
            .child(
                v_flex()
                    .gap_0p5()
                    .when(has_warning, |summary| {
                        summary.mt_1p5().pt_1p5().border_t_1().border_color(border)
                    })
                    .child(Label::new(headline).size(LabelSize::Small))
                    .child(
                        Label::new(detail)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
            )
            .children(breakdown)
            .into_any_element()
    })
}

/// t3code's grid of rows: labels, bars and values in columns, so the values share the widest
/// one's width and the bars end together, with the foot's other meters'; each row's hover and tooltip span all three.
fn render_rows(load: &MachineLoad, rem_size: Pixels, cx: &App) -> AnyElement {
    let rows = machine_rows(load, shortens_values(rem_size));
    let colors = cx.theme().colors();
    let status = cx.theme().status();
    let fill_color = |tone: Tone| -> Hsla {
        match tone {
            Tone::Calm => colors.text_muted,
            Tone::Warning => status.warning,
            Tone::Error => status.error,
        }
    };
    let cell = || h_flex().h(ROW_HEIGHT).flex_none();
    // Each column fits its widest text, so nothing is cut; the bars take what's left.
    let labels = v_flex()
        .min_w(foot_column_width(METER_LABEL_WIDTH, rem_size))
        .flex_none()
        .children(rows.iter().map(|row| {
            let id = row.id;
            cell().child(
                div().debug_selector(move || format!("{id}-label")).child(
                    Label::new(row.label)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .single_line(),
                ),
            )
        }));
    let bars = v_flex().flex_1().min_w_0().children(rows.iter().map(|row| {
        let id = row.id;
        let fill = row.fill.map(|fill| {
            div()
                .debug_selector(move || format!("{id}-track"))
                .w_full()
                .h(rows::BAR_HEIGHT)
                .rounded_full()
                .bg(rows::bar_track(cx))
                .when(fill > 0, |track| {
                    track.child(
                        div()
                            .debug_selector(move || format!("{id}-fill"))
                            .h_full()
                            .min_w(px(6.))
                            .rounded_full()
                            .bg(fill_color(row.tone))
                            .w(gpui::relative(fill as f32 / 100.)),
                    )
                })
        });
        cell().w_full().children(fill)
    }));
    // At least as wide as Context's and the usage's values, so the bars end with theirs.
    let values = v_flex()
        .flex_none()
        .min_w(foot_column_width(METER_VALUE_WIDTH, rem_size))
        .items_end()
        .children(rows.iter().map(|row| {
            let id = row.id;
            cell().debug_selector(move || format!("{id}-value")).child(
                Label::new(row.value.clone())
                    .size(LabelSize::Small)
                    .single_line()
                    .color(match row.tone {
                        Tone::Calm if row.fill.is_none() => Color::Muted,
                        // t3code's `text-foreground/80`, as the panel's rows.
                        Tone::Calm => Color::Custom(rows::row_text(cx)),
                        Tone::Warning => Color::Warning,
                        Tone::Error => Color::Error,
                    }),
            )
        }));
    // Under the columns, which take no mouse, so hovering anywhere in a row lights it and
    // shows its tooltip.
    let hover = rows::row_hover(cx);
    let hover_rows = v_flex()
        .absolute()
        .inset_0()
        .children(rows.iter().map(|row| {
            let tooltip = row.tooltip.clone();
            let id = row.id;
            div()
                .id(id)
                .debug_selector(move || id.into())
                .h(ROW_HEIGHT)
                .w_full()
                .rounded_lg()
                .hover(|style| style.bg(hover))
                .tooltip(Tooltip::element(move |window, cx| tooltip(window, cx)))
        }));
    div()
        .debug_selector(|| "panel-machine-load".into())
        .relative()
        .child(hover_rows)
        .child(
            h_flex()
                // Inset as the usage row's button pads its meter, so the bars line up.
                .px(DynamicSpacing::Base04.rems(cx))
                .gap_3()
                .child(labels)
                .child(bars)
                .child(values),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests;
