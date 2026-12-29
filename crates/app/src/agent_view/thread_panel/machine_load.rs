//! The thread panel's Machine load rows (t3code's `ThreadDetailsMachineLoad`): CPU, memory
//! with its swap, and disk on the machine the thread runs on, as percentages with muted bars,
//! the amounts in each row's tooltip. Each turns amber or red by what matters for it
//! (`design/december-26`, topics 9 C and 10 A): the CPU by how busy it was over the last 15
//! seconds, memory when the system says it's short, the disk when little room is left. The
//! machine's server samples them only while the rows are drawn in a window that can be seen.

mod memory;
mod storage;

use std::rc::Rc;

use agentz_protocol::machine_load::{MachineLoad, PressureLevel};
use gpui::{AnyElement, App, Context, ElementId, Entity, Hsla, Subscription, Window};
use ui::{Tooltip, prelude::*};

use super::AgentView;
use super::blocks::BlockInputs;
use crate::server_client::{MachineLoadFeed, ServerClient};
use crate::sizes::format_size;
use crate::thread_inspector::{
    METER_ERROR, METER_LABEL_WIDTH, METER_ROW_HEIGHT, METER_WARNING, USAGE_VALUE_WIDTH,
    foot_column_width, rows,
};
use memory::{memory_amounts, summarize_memory};
use storage::{PrimarySource, StorageSummary, percent_of, summarize_storage};

/// As high as the foot's Context and usage meters, so the meters keep one rhythm.
const ROW_HEIGHT: Rems = METER_ROW_HEIGHT;
/// The least a bar's fill shows of what there is, t3code's `max(fill%, 6px)`.
const MIN_FILL: Pixels = px(6.);
/// Between Memory's fill and its swap's.
const SWAP_GAP: Pixels = px(2.);
/// The swap's share of Memory's tone.
const SWAP_SHARE: f32 = 0.5;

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

/// The CPU's, at the Context bar's marks. `percent` is the row's own number, so the two never
/// disagree about where a mark is.
fn cpu_tone(percent: u32) -> Tone {
    let busy = percent as f32 / 100.;
    if busy >= METER_ERROR {
        Tone::Error
    } else if busy >= METER_WARNING {
        Tone::Warning
    } else {
        Tone::Calm
    }
}

type TooltipContent = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// How far a row's bar is filled, as shares of it.
#[derive(Clone, Copy)]
struct Fill {
    used: f32,
    /// Memory's swap, after what's used of it.
    swap: Option<f32>,
}

struct Row {
    id: &'static str,
    label: &'static str,
    /// `None` hides the bar.
    fill: Option<Fill>,
    tone: Tone,
    value: String,
    tooltip: TooltipContent,
}

fn percent_fill(percent: u32) -> Fill {
    Fill {
        used: percent as f32 / 100.,
        swap: None,
    }
}

/// A line for each of `lines`, the ones after the first muted.
fn text_tooltip(lines: Vec<String>) -> TooltipContent {
    Rc::new(move |_, _| {
        v_flex()
            .gap_0p5()
            .children(lines.iter().enumerate().map(|(index, line)| {
                Label::new(line.clone())
                    .size(LabelSize::Small)
                    .color(if index == 0 {
                        Color::Default
                    } else {
                        Color::Muted
                    })
            }))
            .into_any_element()
    })
}

fn machine_rows(load: &MachineLoad) -> Vec<Row> {
    let unavailable = || "Unavailable".to_string();
    let cpu_percent = load.cpu_utilization.map(|used| percent_of(f64::from(used)));
    let cpus = match load.cpu_count {
        1 => "1 CPU".to_string(),
        count => format!("{count} CPUs"),
    };
    let memory = summarize_memory(load);
    let mut memory_tooltip = match load.pressure.memory {
        PressureLevel::None => Vec::new(),
        _ => vec!["Agents keep waiting while the system frees up memory.".to_string()],
    };
    memory_tooltip.extend(memory_amounts(load));
    let mut rows = vec![
        Row {
            id: "panel-machine-load-cpu",
            label: "CPU",
            fill: cpu_percent.map(percent_fill),
            tone: cpu_percent.map_or(Tone::Calm, cpu_tone),
            value: cpu_percent.map_or_else(unavailable, |percent| format!("{percent}%")),
            tooltip: text_tooltip(vec![cpus]),
        },
        Row {
            id: "panel-machine-load-memory",
            label: "Memory",
            fill: memory.as_ref().map(|memory| Fill {
                used: memory.fill,
                swap: memory.swap,
            }),
            tone: tone_of(load.pressure.memory),
            value: memory.map_or_else(unavailable, |memory| memory.value),
            tooltip: text_tooltip(memory_tooltip),
        },
    ];
    if let Some(storage) = summarize_storage(load) {
        rows.push(Row {
            id: "panel-machine-load-disk",
            label: "Disk",
            fill: Some(percent_fill(storage.primary.used_percent)),
            tone: tone_of(load.pressure.disk),
            value: format!("{}%", storage.primary.used_percent),
            tooltip: disk_tooltip(storage, load.pressure.disk),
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
            .then(|| format_size(storage.primary.free_bytes));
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
                                format_size(disk.used_bytes),
                                format_size(disk.total_bytes)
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

/// A row's bar: what's used, and Memory's swap after it, dimmer and cut off at the bar's end
/// where there's more than fits.
fn render_bar(id: &'static str, fill: Fill, color: Hsla, cx: &App) -> AnyElement {
    let part = || div().h_full().min_w(MIN_FILL).bg(color);
    div()
        .debug_selector(move || format!("{id}-track"))
        .flex()
        .w_full()
        .h(rows::BAR_HEIGHT)
        .rounded_full()
        .bg(rows::bar_track(cx))
        .when(fill.used > 0., |track| {
            track.child(
                part()
                    .debug_selector(move || format!("{id}-fill"))
                    .flex_none()
                    .w(gpui::relative(fill.used))
                    .map(|part| match fill.swap {
                        Some(_) => part.rounded_l_full(),
                        None => part.rounded_full(),
                    }),
            )
        })
        .when_some(fill.swap, |track, swap| {
            track.child(
                part()
                    .debug_selector(move || format!("{id}-swap"))
                    .ml(SWAP_GAP)
                    .w(gpui::relative(swap))
                    .rounded_r_full()
                    .opacity(SWAP_SHARE),
            )
        })
        .into_any_element()
}

/// t3code's rows: the labels in a column, so the bars start together, with the foot's other
/// meters'. They end with the usage's too, a "100%"'s room from the edge, but for one whose
/// value is longer (Memory's with swap); each row's hover and tooltip span all three.
fn render_rows(load: &MachineLoad, rem_size: Pixels, cx: &App) -> AnyElement {
    let rows = machine_rows(load);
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
    // It fits the widest label, so none is cut; the bars take what's left.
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
    let bars_and_values = v_flex().flex_1().min_w_0().children(rows.iter().map(|row| {
        let id = row.id;
        let bar = row
            .fill
            .map(|fill| render_bar(id, fill, fill_color(row.tone), cx));
        let value = Label::new(row.value.clone())
            .size(LabelSize::Small)
            .single_line()
            .color(match row.tone {
                Tone::Calm if row.fill.is_none() => Color::Muted,
                // t3code's `text-foreground/80`, as the panel's rows.
                Tone::Calm => Color::Custom(rows::row_text(cx)),
                Tone::Warning => Color::Warning,
                Tone::Error => Color::Error,
            });
        cell()
            .w_full()
            .gap_3()
            .child(div().flex_1().min_w_0().children(bar))
            .child(
                cell()
                    .debug_selector(move || format!("{id}-value"))
                    .min_w(foot_column_width(USAGE_VALUE_WIDTH, rem_size))
                    .justify_end()
                    .child(value),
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
                .child(bars_and_values),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests;
