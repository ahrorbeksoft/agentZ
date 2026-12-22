//! What a call that's no file or command opens to (`design/small-and-wide`, topics 10 A, 32 C
//! and 35 A): lines of a dim name and its value, a list one item a line, a search's pages,
//! each opening in the browser, and a text drawn; at the foot, what an MCP call asked for.

use std::rc::Rc;

use agentz_protocol::thread::ToolCall;
use gpui::{AnyElement, App, Context, FontWeight, SharedString, TextStyleRefinement, Window};
use markdown::{HeadingLevelStyles, MarkdownStyle};
use ui::prelude::*;

use crate::animated_height::animated_height;
use crate::fixed_rows::fixed_rows;
use crate::tool_calls::{
    Block, Described, Fact, FactValue, Item, Page, RequestLine, without_scheme,
};

use super::AgentView;
use super::described_calls::request_motion_key;
use super::format::one_line;
use super::rendered_markdown::{as_code_block, prose_style};
use super::tool_call::card_output_style;
use super::work_groups::work_row_color;

/// The width of the facts' names: the drawn one, up to the longest name's.
const NAME_WIDTH: f32 = 84.;
const MOST_NAME_WIDTH: f32 = 150.;
/// About a character's width in the 12 px font, enough to size the names' column by.
const CHARACTER_WIDTH: f32 = 6.4;
const ITEM_HEIGHT: f32 = 22.;
const PAGE_HEIGHT: f32 = 26.;
/// The longest a line of the request is shown; What the Agent Sent has it whole.
const REQUEST_CHARACTERS: usize = 4_000;

impl AgentView {
    /// The markdown of a described call's text parts, each as its block draws it.
    pub(super) fn sync_described_markdown(
        &mut self,
        index: usize,
        tool_call: &ToolCall,
        cx: &mut Context<Self>,
    ) {
        let Some(call) = self.described_call(tool_call, cx) else {
            return;
        };
        for block in &call.blocks {
            match block {
                Block::Markdown(part) => {
                    let text = self.described_markdown(tool_call, *part);
                    self.sync_markdown((index, part + 1), &text, cx);
                }
                Block::Printed(part) => {
                    if let Some(text) = tool_call.text.get(*part) {
                        self.sync_markdown((index, part + 1), &as_code_block(text), cx);
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn render_described(
        &self,
        index: usize,
        tool_call: &ToolCall,
        call: &Described,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut output = Vec::new();
        for (position, block) in call.blocks.iter().enumerate() {
            let is_first = position == 0;
            match block {
                Block::Facts(facts) => output.push(render_facts(index, facts, is_first, cx)),
                Block::Items(items) => {
                    output.push(render_items(index, items, is_first, window, cx))
                }
                Block::Pages(pages) => output.push(render_pages(index, pages, window)),
                Block::Words(words) => output.push(
                    div()
                        .debug_selector(move || format!("tool-call-words-{index}"))
                        .px(px(12.))
                        .py(px(8.))
                        .text_size(rems_from_px(12_f32))
                        .line_height(rems_from_px(18_f32))
                        .text_color(cx.theme().colors().text_muted)
                        .child(words.clone())
                        .into_any_element(),
                ),
                Block::Markdown(part) => {
                    let markdown = self.markdown((index, part + 1), answer_style(window, cx), cx);
                    output.extend(markdown.map(|markdown| {
                        div()
                            .debug_selector(move || format!("tool-call-prose-{index}"))
                            .px(px(12.))
                            .py(px(8.))
                            // The list numbers are drawn beside the text, in its parent's style.
                            .text_size(rems_from_px(13_f32))
                            .line_height(rems_from_px(20_f32))
                            .text_color(cx.theme().colors().text)
                            .child(markdown)
                            .into_any_element()
                    }));
                    if self.is_markdown_cut(tool_call, *part) {
                        output.push(self.render_show_all(index, cx));
                    }
                }
                Block::Printed(part) => {
                    let markdown =
                        self.markdown((index, part + 1), card_output_style(true, window, cx), cx);
                    output.extend(
                        markdown.map(|markdown| div().text_xs().child(markdown).into_any_element()),
                    );
                }
            }
        }
        output
    }

    /// The end of a long text cut short, which goes on to all of it.
    fn render_show_all(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .px(px(8.))
            .pb(px(6.))
            .child(
                div()
                    .debug_selector(move || format!("tool-call-show-all-{index}"))
                    .child(
                        Button::new(("tool-call-show-all", index), "Show All")
                            .label_size(LabelSize::Small)
                            .color(Color::Muted)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.show_whole_answer(index, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    /// "Request" at the foot of an MCP call's card, unfolding to what it asked for. With no
    /// answer to show yet, what it asked for is all there is.
    pub(super) fn render_request(
        &self,
        index: usize,
        tool_call: &ToolCall,
        call: &Described,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if call.request.is_empty() {
            return None;
        }
        if call.blocks.is_empty() {
            return Some(render_request_lines(
                index,
                &call.request,
                px(12.),
                px(8.),
                cx,
            ));
        }
        let colors = cx.theme().colors();
        let id = tool_call.id.clone();
        let is_open = self.described_calls.opened_requests.contains(&id);
        let motion_key = request_motion_key(&id);
        let motion = self.content_motion(&motion_key, is_open);
        let lines = (is_open || self.is_closing(&motion_key))
            .then(|| render_request_lines(index, &call.request, px(32.), px(0.), cx));
        let foot = h_flex()
            .id(("tool-call-request", index))
            .debug_selector(move || format!("tool-call-request-{index}"))
            .h(px(28.))
            .px(px(12.))
            .gap_1p5()
            .cursor_pointer()
            .text_size(rems_from_px(12_f32))
            .text_color(colors.text_placeholder)
            .hover(|style| style.text_color(colors.text_muted))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_request(index, id.clone(), cx);
            }))
            .child(
                Icon::new(if is_open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size(IconSize::XSmall)
                .color(Color::Muted),
            )
            .child("Request");
        Some(
            v_flex()
                .border_t_1()
                .border_color(Self::tool_card_border_color(cx))
                .child(foot)
                .child(animated_height(
                    ("tool-call-request-motion", index),
                    motion,
                    div().children(lines),
                ))
                .into_any_element(),
        )
    }
}

fn render_facts(index: usize, facts: &[Fact], is_first: bool, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let longest = facts
        .iter()
        .map(|fact| fact.name.chars().count())
        .max()
        .unwrap_or_default();
    let name_width = (longest as f32 * CHARACTER_WIDTH).clamp(NAME_WIDTH, MOST_NAME_WIDTH);
    v_flex()
        .debug_selector(move || format!("tool-call-facts-{index}"))
        .px(px(12.))
        .pb(px(8.))
        .when(is_first, |this| this.pt(px(8.)))
        .gap(px(3.))
        .text_size(rems_from_px(12_f32))
        .line_height(rems_from_px(18_f32))
        .children(facts.iter().enumerate().map(|(position, fact)| {
            let value = div()
                .debug_selector(move || format!("tool-call-fact-{index}-{position}"))
                .flex_1()
                .min_w_0()
                .text_color(colors.text_muted);
            h_flex()
                .items_start()
                .gap(px(12.))
                .child(
                    div()
                        .flex_none()
                        .w(px(name_width))
                        .text_color(colors.text_placeholder)
                        .child(fact.name.clone()),
                )
                .child(match &fact.value {
                    FactValue::Words(text) => value.child(text.clone()),
                    FactValue::Code(text) => value
                        .font_buffer(cx)
                        .text_size(rems_from_px(11.5_f32))
                        .child(text.clone()),
                    FactValue::Link(url) => {
                        let url = url.clone();
                        value
                            .child(
                                div()
                                    .id(SharedString::from(format!(
                                        "tool-call-fact-link-{index}-{position}"
                                    )))
                                    .debug_selector(move || {
                                        format!("tool-call-fact-link-{index}-{position}")
                                    })
                                    // Only the address opens it, not the space after it.
                                    .w_auto()
                                    .max_w_full()
                                    .self_start()
                                    .cursor_pointer()
                                    .text_color(colors.text_accent)
                                    .hover(|style| style.underline())
                                    .child(without_scheme(&url))
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        cx.open_url(&url);
                                    }),
                            )
                            .flex()
                    }
                })
        }))
        .into_any_element()
}

fn render_items(
    index: usize,
    items: &Rc<Vec<Item>>,
    is_first: bool,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let height = rems_from_px(ITEM_HEIGHT).to_pixels(window.rem_size());
    let count = items.len();
    let items = items.clone();
    v_flex()
        .debug_selector(move || format!("tool-call-items-{index}"))
        .pb(px(6.))
        .when(is_first, |this| this.pt(px(6.)))
        .text_size(rems_from_px(12_f32))
        .text_color(cx.theme().colors().text_muted)
        .child(fixed_rows(count, height, move |position, _, cx| {
            let item = &items[position];
            h_flex()
                .debug_selector(move || format!("tool-call-item-{index}-{position}"))
                .size_full()
                .px(px(12.))
                .gap_1p5()
                .child(div().min_w_0().truncate().child(one_line(&item.name)))
                .when(!item.details.is_empty(), |this| {
                    this.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(cx.theme().colors().text_placeholder)
                            .child(one_line(&item.details)),
                    )
                })
                .into_any_element()
        }))
        .into_any_element()
}

/// A search's pages. No site's icon is fetched for them: nothing the app does already gets
/// one, and asking the sites would tell them what was searched for, so each has a globe.
fn render_pages(index: usize, pages: &Rc<Vec<Page>>, window: &Window) -> AnyElement {
    let height = rems_from_px(PAGE_HEIGHT).to_pixels(window.rem_size());
    let count = pages.len();
    let pages = pages.clone();
    v_flex()
        .debug_selector(move || format!("tool-call-pages-{index}"))
        .py_1()
        .text_size(rems_from_px(12_f32))
        .child(fixed_rows(count, height, move |position, _, cx| {
            let colors = cx.theme().colors();
            let page = &pages[position];
            let url = page.url.clone();
            h_flex()
                .id(SharedString::from(format!(
                    "tool-call-page-{index}-{position}"
                )))
                .debug_selector(move || format!("tool-call-page-{index}-{position}"))
                .size_full()
                .px(px(12.))
                .gap_2()
                .cursor_pointer()
                .hover(|style| style.bg(colors.ghost_element_hover))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    cx.open_url(&url);
                })
                .child(
                    Icon::new(IconName::ToolWeb)
                        .size(IconSize::Small)
                        .color(Color::Custom(work_row_color(cx))),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(colors.text_muted)
                        .child(one_line(&page.title)),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(colors.text_placeholder)
                        .child(page.site.clone()),
                )
                .into_any_element()
        }))
        .into_any_element()
}

fn render_request_lines(
    index: usize,
    lines: &[RequestLine],
    indent: Pixels,
    top: Pixels,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    v_flex()
        .id(("tool-call-request-lines", index))
        .debug_selector(move || format!("tool-call-request-lines-{index}"))
        .max_h(rems(14.))
        .overflow_y_scroll()
        .pl(indent)
        .pr(px(12.))
        .pt(top)
        .pb(px(8.))
        .gap(px(2.))
        .font_buffer(cx)
        .text_size(rems_from_px(11.5_f32))
        .line_height(rems_from_px(18_f32))
        .text_color(colors.text_muted)
        .children(lines.iter().map(|line| {
            let value: String = line.value.chars().take(REQUEST_CHARACTERS).collect();
            h_flex()
                .items_start()
                .gap_2()
                .children(line.name.clone().map(|name| {
                    div()
                        .flex_none()
                        .text_color(colors.text_placeholder)
                        .child(name)
                }))
                .child(div().flex_1().min_w_0().child(value))
        }))
        .into_any_element()
}

/// An answer's text: as a message's, with headings that only are bold, since the card is one
/// step of the work and not a page of its own.
fn answer_style(window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = prose_style(window, cx);
    let heading = Some(TextStyleRefinement {
        font_size: Some(rems_from_px(13_f32).into()),
        line_height: Some(rems_from_px(20_f32).into()),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    });
    style.heading_level_styles = Some(HeadingLevelStyles {
        h1: heading.clone(),
        h2: heading.clone(),
        h3: heading.clone(),
        h4: heading.clone(),
        h5: heading.clone(),
        h6: heading,
    });
    style.heading.margin.top = Some(px(4.).into());
    style.heading.margin.bottom = Some(px(4.).into());
    style
}
