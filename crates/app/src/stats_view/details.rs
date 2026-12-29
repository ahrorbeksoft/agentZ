//! A breakdown row's dialog over the sheet (topic 10 A, t3code's `UsageModelDialog`): the row
//! with its agent or kind and its share, then Cost, Tokens, Per 1M tokens and Cache hit, and
//! Cost by type and Tokens by type. A model with tokens it couldn't price, or a price set,
//! has Set price (topic 18 C, t3code's `UsagePriceOverrides`): per million input, output,
//! cache read and cache write tokens, or priced as another model, kept on each machine whose
//! figures have it.

use agentz_protocol::usage_stats::ModelPrice;
use gpui::{
    AnyElement, Context, Entity, FocusHandle, Focusable as _, KeyBinding, MouseButton,
    Subscription, Task, Window,
};
use text_input::{TextInput, TextInputEvent};
use ui::{ContextMenu, DropdownMenu, DropdownStyle, Tooltip, prelude::*};
use util::ResultExt as _;

use super::StatsView;
use super::breakdown::{Line, line_share, lines};
use super::figures::{render_figure, render_share, type_segments};
use super::filters::{StatsFilters, StatsMetric};
use super::format::{self, Names};
use crate::controls::dialog_frame;
use crate::machines::Machines;
use crate::settings_page::{render_row_description, render_section_title};
use crate::usage_stats::MergedStats;

const KEY_CONTEXT: &str = "StatsDetails";

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
    ]);
}

pub(super) struct Details {
    pub line: Line,
    focus_handle: FocusHandle,
    pub(super) price: Option<PriceForm>,
}

pub(super) struct PriceForm {
    /// Per million input, output, cache read and cache write tokens.
    pub(super) inputs: [Entity<TextInput>; 4],
    /// Priced as this model instead.
    same_as: Option<String>,
    error: Option<SharedString>,
    saving: Option<Task<()>>,
    /// A price typed takes the place of "Priced as …".
    _typing: Vec<Subscription>,
}

const PRICE_LABELS: [&str; 4] = ["Input", "Output", "Cache read", "Cache write"];

impl PriceForm {
    /// The price the form says, or why it says none.
    fn price(&self, cx: &App) -> Result<ModelPrice, &'static str> {
        if let Some(model) = &self.same_as {
            return Ok(ModelPrice::SameAs(model.clone()));
        }
        let [input, output, cache_read, cache_write] = self.inputs.each_ref().map(|input| {
            let text = input
                .read(cx)
                .text()
                .trim()
                .trim_start_matches('$')
                .to_string();
            (!text.is_empty()).then(|| text.parse::<f64>().ok().filter(|value| *value >= 0.))
        });
        let number = |value: Option<Option<f64>>| match value {
            Some(None) => Err("Prices are dollars per million tokens, like 3 or 0.30."),
            Some(Some(value)) => Ok(Some(value)),
            None => Ok(None),
        };
        match (number(input)?, number(output)?) {
            (Some(input), Some(output)) => Ok(ModelPrice::PerMillion {
                input,
                output,
                cache_read: number(cache_read)?,
                cache_write: number(cache_write)?,
            }),
            _ => Err("Enter the input and output prices, or price it as another model."),
        }
    }
}

impl StatsView {
    pub(super) fn open_details(&mut self, line: Line, window: &mut Window, cx: &mut Context<Self>) {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        self.body.details = Some(Details {
            line,
            focus_handle,
            price: None,
        });
        cx.notify();
    }

    pub(super) fn close_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.body.details.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    /// The price set for the dialog's model on a machine its figures come from.
    fn set_price(&self, line: &Line, cx: &App) -> Option<ModelPrice> {
        let model = line.model.as_ref()?;
        self.body
            .store
            .read(cx)
            .machines()
            .iter()
            .filter(|stats| line.machines.contains(&stats.machine))
            .find_map(|stats| stats.answer.as_ref()?.prices.set.get(&model.model).cloned())
    }

    fn open_price_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(details) = &self.body.details else {
            return;
        };
        let set = self.set_price(&details.line, cx);
        let inputs = PRICE_LABELS.map(|label| {
            cx.new(|cx| {
                TextInput::new(
                    if label.starts_with("Cache") {
                        "Same as input"
                    } else {
                        "$ per 1M"
                    },
                    cx,
                )
            })
        });
        let mut same_as = None;
        match set {
            Some(ModelPrice::PerMillion {
                input,
                output,
                cache_read,
                cache_write,
            }) => {
                for (field, value) in
                    inputs
                        .iter()
                        .zip([Some(input), Some(output), cache_read, cache_write])
                {
                    if let Some(value) = value {
                        field.update(cx, |field, cx| field.set_text(value.to_string(), cx));
                    }
                }
            }
            Some(ModelPrice::SameAs(model)) => same_as = Some(model),
            _ => {}
        }
        let typing = inputs
            .iter()
            .map(|input| {
                cx.subscribe(input, |view, _, event, cx| {
                    if matches!(event, TextInputEvent::Changed) {
                        view.set_same_as(None, cx);
                    }
                })
            })
            .collect();
        window.focus(&inputs[0].focus_handle(cx), cx);
        if let Some(details) = &mut self.body.details {
            details.price = Some(PriceForm {
                inputs,
                same_as,
                error: None,
                saving: None,
                _typing: typing,
            });
        }
        cx.notify();
    }

    fn set_same_as(&mut self, model: Option<String>, cx: &mut Context<Self>) {
        if let Some(form) = self
            .body
            .details
            .as_mut()
            .and_then(|details| details.price.as_mut())
        {
            form.same_as = model;
            form.error = None;
            cx.notify();
        }
    }

    /// Save, or Enter in a field: sets the price the form says, or says what it lacks.
    fn save_price(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self
            .body
            .details
            .as_mut()
            .and_then(|details| details.price.as_mut())
            .filter(|form| form.saving.is_none())
        else {
            return;
        };
        match form.price(cx) {
            Ok(price) => self.send_price(Some(price), window, cx),
            Err(error) => {
                form.error = Some(error.into());
                cx.notify();
            }
        }
    }

    /// Closes the form. The dialog takes the focus back, or Escape and the app's shortcuts
    /// would have nothing to go to once the field that had it is gone.
    fn close_price_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(details) = &mut self.body.details
            && details.price.is_some()
        {
            if details.focus_handle.contains_focused(window, cx) {
                window.focus(&details.focus_handle, cx);
            }
            details.price = None;
            cx.notify();
        }
    }

    /// Sends the price, or `None` to take the one set away, to every machine whose figures have
    /// the model, then asks again.
    fn send_price(
        &mut self,
        price: Option<ModelPrice>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(details) = &mut self.body.details else {
            return;
        };
        let (Some(model), Some(form)) = (details.line.model.clone(), details.price.as_mut()) else {
            return;
        };
        let doing = if price.is_some() { "set" } else { "remove" };
        let machines = Machines::global(cx).read(cx);
        let requests: Vec<_> = details
            .line
            .machines
            .iter()
            .filter_map(|machine| {
                let client = machines.client(*machine, cx)?;
                let client = client.read(cx);
                Some((
                    client.label().clone(),
                    client.set_model_price(model.model.clone(), price.clone()),
                ))
            })
            .collect();
        form.error = None;
        form.saving = Some(cx.spawn_in(window, async move |this, cx| {
            let mut failed = None;
            for (machine, request) in requests {
                if let Err(error) = request.await {
                    failed = Some(format!(
                        "Couldn't {doing} the price on {machine}: {error:#}"
                    ));
                }
            }
            this.update_in(cx, |view, window, cx| {
                if let Some(form) = view
                    .body
                    .details
                    .as_mut()
                    .and_then(|details| details.price.as_mut())
                {
                    form.saving = None;
                    match failed {
                        Some(error) => form.error = Some(error.into()),
                        None => view.close_price_form(window, cx),
                    }
                }
                view.body
                    .store
                    .update(cx, |store, cx| store.ask_again_now(false, cx));
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    pub(super) fn render_details(
        &self,
        details: &Details,
        merged: &MergedStats,
        filters: &StatsFilters,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let metric = filters.metric;
        // The row as the latest answers have it, after Set price or a scan.
        let names = Names::new(merged, cx);
        let line = &lines(filters.breakdown, merged, &names, cx)
            .into_iter()
            .find(|line| line.key == details.line.key)
            .unwrap_or_else(|| details.line.clone());
        let figures = &line.figures;
        let unpriced = figures.cost_usd == 0. && figures.unpriced_tokens > 0;
        // An unpriced model has no share of the cost (t3code's dialog leaves it out too).
        let share = if unpriced && metric == StatsMetric::Cost {
            line.kind.to_string()
        } else {
            format!(
                "{} · {} of {}",
                line.kind,
                format::percent(line_share(line, merged, metric)),
                metric.label().to_lowercase()
            )
        };
        let can_set_price = line.model.is_some()
            && (figures.unpriced_tokens > 0 || self.set_price(line, cx).is_some());
        let price = match &details.price {
            Some(form) => Some(self.render_price_form(form, merged, line, window, cx)),
            None if can_set_price => Some(
                h_flex()
                    .child(
                        div().debug_selector(|| "stats-set-price".into()).child(
                            Button::new("stats-set-price", "Set Price")
                                .style(ButtonStyle::Outlined)
                                .label_size(LabelSize::Small)
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.open_price_form(window, cx)
                                })),
                        ),
                    )
                    .into_any_element(),
            ),
            None => None,
        };
        // The app's dialog frame, as Add Account's. It's held to the sheet's height and
        // scrolls: at a large text size its cards outgrew the window, and the backdrop's
        // centering pushed its name and Close above the top.
        let card = dialog_frame(cx)
            .id("stats-details")
            .max_h_full()
            .overflow_y_scroll()
            .debug_selector(|| "stats-details".into())
            .key_context(KEY_CONTEXT)
            .track_focus(&details.focus_handle)
            .on_action(
                cx.listener(|view, _: &menu::Cancel, window, cx| view.close_details(window, cx)),
            )
            .when(details.price.is_some(), |card| {
                card.on_action(
                    cx.listener(|view, _: &menu::Confirm, window, cx| view.save_price(window, cx)),
                )
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .w(px(580.))
            .max_w_full()
            .p_4()
            .gap_4()
            .child(
                v_flex()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .children(line.icon.clone().map(|icon| icon.size(IconSize::Medium)))
                            .child(crate::privacy::blur_if_email(
                                format!("stats-detail-{}", line.name),
                                &line.name,
                                render_section_title(line.name.clone()),
                                cx,
                            ))
                            .child(div().flex_1())
                            .child(
                                IconButton::new("stats-details-close", IconName::Close)
                                    .icon_size(IconSize::Small)
                                    .tooltip(Tooltip::text("Close"))
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.close_details(window, cx)
                                    })),
                            ),
                    )
                    .child(render_row_description(share)),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_x(px(30.))
                    .gap_y_2()
                    .child(render_figure(
                        "Cost",
                        if unpriced {
                            "Unpriced".into()
                        } else {
                            format::money(figures.cost_usd)
                        },
                        HeadlineSize::Medium,
                        cx,
                    ))
                    .child(render_figure(
                        "Tokens",
                        format::tokens(figures.tokens.total()),
                        HeadlineSize::Medium,
                        cx,
                    ))
                    .children(figures.cost_per_million_tokens().map(|per_million| {
                        render_figure(
                            "Per 1M tokens",
                            format::money(per_million),
                            HeadlineSize::Medium,
                            cx,
                        )
                    }))
                    .child(render_figure(
                        "Cache hit",
                        figures
                            .cache_hit_rate()
                            .map_or("—".to_string(), format::percent),
                        HeadlineSize::Medium,
                        cx,
                    )),
            )
            .when(figures.cost_usd > 0., |card| {
                card.child(render_share(
                    "Cost by type",
                    type_segments(StatsMetric::Cost, figures, cx),
                    cx,
                ))
            })
            .child(render_share(
                "Tokens by type",
                type_segments(StatsMetric::Tokens, figures, cx),
                cx,
            ))
            .children(price);
        div()
            .id("stats-details-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            // As the shell's modal backdrop.
            .bg(gpui::black().opacity(0.25))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, cx| view.close_details(window, cx)),
            )
            .child(card)
            .into_any_element()
    }

    fn render_price_form(
        &self,
        form: &PriceForm,
        merged: &MergedStats,
        line: &Line,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let current = line.model.as_ref().map(|model| model.model.clone());
        let mut others: Vec<String> = merged
            .models
            .iter()
            .filter(|row| row.figures.agentz.cost_usd > 0.)
            .map(|row| row.key.model.clone())
            .filter(|model| Some(model) != current.as_ref())
            .collect();
        others.sort();
        others.dedup();
        let view = cx.entity().downgrade();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            let pick = |model: Option<String>| {
                let view = view.clone();
                move |_: &mut Window, cx: &mut App| {
                    view.update(cx, |view, cx| view.set_same_as(model.clone(), cx))
                        .log_err();
                }
            };
            menu = menu.entry("Its own price", None, pick(None)).separator();
            for model in &others {
                menu = menu.entry(model.clone(), None, pick(Some(model.clone())));
            }
            menu
        });
        let same_as_label: SharedString = match &form.same_as {
            Some(model) => format!("Priced as {model}").into(),
            None => "Price as another model".into(),
        };
        let fields = form.inputs.iter().zip(PRICE_LABELS).map(|(input, label)| {
            v_flex()
                .flex_1()
                .gap_1()
                .child(Label::new(label).size(LabelSize::Small).color(Color::Muted))
                .child(
                    div()
                        .h(px(28.))
                        .px_2()
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .rounded_md()
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.editor_background)
                        .child(input.clone()),
                )
        });
        v_flex()
            .debug_selector(|| "stats-price-form".into())
            .gap_3()
            .pt_3()
            .border_t_1()
            .border_color(colors.border)
            .child(
                Label::new("Set price, per million tokens")
                    .size(LabelSize::Small)
                    .weight(gpui::FontWeight::MEDIUM),
            )
            .child(
                h_flex()
                    .gap_2()
                    .when(form.same_as.is_some(), |row| row.opacity(0.5))
                    .children(fields),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(Label::new("or").size(LabelSize::Small).color(Color::Muted))
                    .child(
                        DropdownMenu::new("stats-price-same-as", same_as_label, menu)
                            .style(DropdownStyle::Bordered)
                            .trigger_icon(IconName::ChevronDown),
                    ),
            )
            .children(
                form.error
                    .clone()
                    .map(|error| Label::new(error).size(LabelSize::Small).color(Color::Error)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .when(self.set_price(line, cx).is_some(), |buttons| {
                        // Back to the published price, or to none for a model without one.
                        buttons.child(
                            div().debug_selector(|| "stats-price-remove".into()).child(
                                Button::new("stats-price-remove", "Remove Price")
                                    .label_size(LabelSize::Small)
                                    .disabled(form.saving.is_some())
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.send_price(None, window, cx)
                                    })),
                            ),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        div().debug_selector(|| "stats-price-cancel".into()).child(
                            Button::new("stats-price-cancel", "Cancel")
                                .label_size(LabelSize::Small)
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.close_price_form(window, cx)
                                })),
                        ),
                    )
                    .child(
                        div().debug_selector(|| "stats-price-save".into()).child(
                            Button::new("stats-price-save", "Save")
                                .style(ButtonStyle::Filled)
                                .label_size(LabelSize::Small)
                                .disabled(form.saving.is_some())
                                .on_click(
                                    cx.listener(|view, _, window, cx| view.save_price(window, cx)),
                                ),
                        ),
                    ),
            )
            .into_any_element()
    }
}
