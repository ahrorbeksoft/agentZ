//! How a notice over the composer is drawn (`design/consistency`, topic 4): a section on top
//! of the composer's card, inside its outline and corners, as its error is
//! (`design/thread-callouts`, 1 C), several stacked. What takes the composer's place (an
//! agent's own subagent, an archived thread, a machine that's offline) is a card where the
//! composer was, which has them on top of it then. What each notice says is in `notices.rs`
//! and `limit_notice.rs`.

use gpui::{AnyElement, App, Pixels, Window};
use ui::{ButtonStyle, IconButton, Severity, Tooltip, prelude::*};

use super::{AgentView, MAX_CONTENT_WIDTH};

/// The corners of the card in the composer's place (`rounded_xl`), inside its outline.
const PLACE_CARD_INNER_RADIUS: Pixels = px(11.);

/// How much of the thread the notices may take before they scroll, so the message under them
/// stays in view in a small pane or over a phone's keyboard.
const NOTICES_MAX_PART: f32 = 0.5;

/// A notice over the composer, as Zed's callout has it: its severity's icon, a title with
/// buttons and icon buttons at the end of its line, and a description under it.
pub(super) struct ComposerNotice {
    /// What tests find it by.
    selector: SharedString,
    severity: Severity,
    title: SharedString,
    description: Option<AnyElement>,
    buttons: Vec<AnyElement>,
    icon_buttons: Vec<AnyElement>,
}

impl FluentBuilder for ComposerNotice {}

impl ComposerNotice {
    pub(super) fn new(
        selector: impl Into<SharedString>,
        severity: Severity,
        title: impl Into<SharedString>,
    ) -> Self {
        Self {
            selector: selector.into(),
            severity,
            title: title.into(),
            description: None,
            buttons: Vec::new(),
            icon_buttons: Vec::new(),
        }
    }

    pub(super) fn description(mut self, description: impl IntoElement) -> Self {
        self.description = Some(description.into_any_element());
        self
    }

    /// A button at the end of the title's line, after those before it: every notice's are
    /// gray, 22 px with 12 px text, as an error's are (`design/thread-callouts`, 2 A).
    pub(super) fn button(mut self, selector: impl Into<SharedString>, button: Button) -> Self {
        let selector = selector.into();
        self.buttons.push(
            div()
                .debug_selector(move || selector.into())
                .child(notice_button(button))
                .into_any_element(),
        );
        self
    }

    /// An icon at the very end of the title's line, which stays there however long the title
    /// is.
    pub(super) fn icon_button(
        mut self,
        selector: impl Into<SharedString>,
        button: impl IntoElement,
    ) -> Self {
        let selector = selector.into();
        self.icon_buttons.push(
            div()
                .debug_selector(move || selector.into())
                .child(button)
                .into_any_element(),
        );
        self
    }

    /// The gray × that takes the notice away.
    pub(super) fn dismiss(
        self,
        id: impl Into<ElementId>,
        selector: impl Into<SharedString>,
        tooltip: &'static str,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let label = format!("{tooltip}: {}", self.title);
        self.icon_button(
            selector,
            IconButton::new(id, IconName::Close)
                .icon_size(IconSize::Small)
                .icon_color(Color::Muted)
                .aria_label(label)
                .tooltip(Tooltip::text(tooltip))
                .on_click(on_click),
        )
    }

    /// The notice as a section of a card.
    fn render(self, place: SectionPlace, window: &Window, cx: &App) -> AnyElement {
        let status = cx.theme().status();
        // Each keeps its faint tint, as Zed's callouts have it.
        let (icon, icon_color, tint) = match self.severity {
            Severity::Error => (
                IconName::StatusFailed,
                Color::Error,
                status.error.opacity(0.08),
            ),
            Severity::Warning => (
                IconName::Warning,
                Color::Warning,
                status.warning_background.opacity(0.2),
            ),
            Severity::Info | Severity::Success => (
                IconName::Info,
                Color::Muted,
                status.info_background.opacity(0.1),
            ),
        };
        // The title's line, as tall with buttons as without.
        let line_height = window
            .line_height()
            .max(rems_from_px(22_f32).to_pixels(window.rem_size()));
        let selector = self.selector;
        h_flex()
            .debug_selector(move || selector.into())
            .w_full()
            .min_w_0()
            .flex_none()
            .p_2()
            .gap_2()
            .items_start()
            .when_some(place.top_radius, |this, radius| this.rounded_t(radius))
            .when_some(place.bottom_radius, |this, radius| this.rounded_b(radius))
            .when(place.has_line, |this| {
                this.border_b_1().border_color(cx.theme().colors().border)
            })
            .bg(tint)
            .child(
                h_flex()
                    .flex_none()
                    .h(line_height)
                    .child(Icon::new(icon).size(IconSize::Small).color(icon_color)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        // As wide as its words, the title sends the buttons under it only when
                        // both don't fit on its line.
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                // As tall as the icon's line, so it's level with it.
                                h_flex()
                                    .flex_grow_1()
                                    .min_w_0()
                                    .min_h(line_height)
                                    // Text only wraps in what may be narrower than it.
                                    .child(
                                        div()
                                            .min_w_0()
                                            .child(Label::new(self.title).size(LabelSize::Small)),
                                    ),
                            )
                            .when(!self.buttons.is_empty(), |line| {
                                line.child(
                                    h_flex()
                                        .max_w_full()
                                        .flex_wrap()
                                        .gap_1()
                                        .children(self.buttons),
                                )
                            }),
                    )
                    .children(self.description.map(|description| {
                        div()
                            .w_full()
                            .text_ui_sm(cx)
                            .text_color(cx.theme().colors().text_muted)
                            .child(description)
                    })),
            )
            .when(!self.icon_buttons.is_empty(), |this| {
                this.child(
                    h_flex()
                        .flex_none()
                        .h(line_height)
                        .gap_0p5()
                        .children(self.icon_buttons),
                )
            })
            .into_any_element()
    }
}

/// What a section draws by where it is: the card's corners at its top or bottom, and a line
/// to the section under it.
struct SectionPlace {
    top_radius: Option<Pixels>,
    bottom_radius: Option<Pixels>,
    has_line: bool,
}

/// The gray button of a notice, and of the card in the composer's place.
pub(super) fn notice_button(button: Button) -> Button {
    button
        .style(ButtonStyle::Filled)
        .label_size(LabelSize::Small)
}

impl AgentView {
    /// The composer card's top sections: the notices, which scroll once they take half the
    /// thread's height, then its error, next to the message. `radius` is the card's, inside
    /// its outline.
    pub(super) fn render_notice_sections(
        &self,
        notices: Vec<ComposerNotice>,
        error: Option<ComposerNotice>,
        radius: Pixels,
        window: &Window,
        cx: &App,
    ) -> Vec<AnyElement> {
        let mut sections: Vec<AnyElement> = Vec::new();
        sections.extend(self.render_notice_stack(notices, radius, false, window, cx));
        if let Some(error) = error {
            let place = SectionPlace {
                top_radius: sections.is_empty().then_some(radius),
                bottom_radius: None,
                has_line: true,
            };
            sections.push(error.render(place, window, cx));
        }
        sections
    }

    fn render_notice_stack(
        &self,
        notices: Vec<ComposerNotice>,
        radius: Pixels,
        ends_card: bool,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let last = notices.len().checked_sub(1)?;
        let sections = notices
            .into_iter()
            .enumerate()
            .map(|(index, notice)| {
                let place = SectionPlace {
                    top_radius: (index == 0).then_some(radius),
                    bottom_radius: (ends_card && index == last).then_some(radius),
                    has_line: index < last,
                };
                notice.render(place, window, cx)
            })
            .collect::<Vec<_>>();
        Some(
            v_flex()
                .id("composer-notices")
                .debug_selector(|| "composer-notices".into())
                .w_full()
                .flex_none()
                .when(self.view_height > px(0.), |this| {
                    this.max_h(self.view_height * NOTICES_MAX_PART)
                })
                .overflow_y_scroll()
                // The stack's own, so it's there too while the last notice is scrolled out.
                .when(!ends_card, |this| {
                    this.border_b_1().border_color(cx.theme().colors().border)
                })
                .children(sections)
                .into_any_element(),
        )
    }

    /// What takes the composer's place: a card exactly where the composer was, as t3code's
    /// read-only bar (`design/composer-subthreads`, topic 10 A), with the notices on top of
    /// `bar`. A thread with neither runs to the bottom.
    pub(super) fn render_composer_place(
        &self,
        notices: Vec<ComposerNotice>,
        bar: Option<Div>,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let card = self.render_place_card(notices, bar, window, cx)?;
        Some(self.composer_dock(cx).child(card).into_any_element())
    }

    /// The card alone, which a phone has among its waiting requests.
    pub(super) fn render_place_card(
        &self,
        notices: Vec<ComposerNotice>,
        bar: Option<Div>,
        window: &Window,
        cx: &App,
    ) -> Option<Div> {
        if notices.is_empty() && bar.is_none() {
            return None;
        }
        let colors = cx.theme().colors();
        let stack =
            self.render_notice_stack(notices, PLACE_CARD_INNER_RADIUS, bar.is_none(), window, cx);
        Some(
            v_flex()
                .debug_selector(|| "composer-place".into())
                .w_full()
                .max_w(MAX_CONTENT_WIDTH)
                .min_w_0()
                .rounded_xl()
                .border_1()
                .border_color(colors.border)
                .bg(colors.panel_background)
                .children(stack)
                .children(bar),
        )
    }
}

/// The line of the card in the composer's place: an icon, why there's no composer, and what
/// can be done about it at the right.
pub(super) fn composer_place_bar(
    selector: &'static str,
    icon: IconName,
    icon_color: Color,
    text: impl Into<SharedString>,
) -> Div {
    composer_place_bar_with(
        selector,
        Icon::new(icon).size(IconSize::Small).color(icon_color),
        text,
    )
}

/// [`composer_place_bar`] with an icon of another kind, such as what's at work.
pub(super) fn composer_place_bar_with(
    selector: &'static str,
    icon: impl IntoElement,
    text: impl Into<SharedString>,
) -> Div {
    h_flex()
        .debug_selector(move || selector.into())
        .w_full()
        .min_w_0()
        // 44 px with the card's outline.
        .min_h(px(42.))
        .py_1p5()
        .pl_3()
        .pr_1p5()
        .gap_2()
        .child(icon)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Label::new(text).size(LabelSize::Small).color(Color::Muted)),
        )
}
