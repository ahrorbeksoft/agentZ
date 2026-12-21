//! Settings › Dictation › Vocabulary (`design/upstream-features`, topic 9 B): a term a row, its
//! Written field and its Sounds like (optional, several separated by commas), with Add Term and
//! a × on each, saved as they're typed. What [`crate::dictation::vocabulary`] can't apply is
//! listed under them, as Dictator lists it ("Not applied: …").

use gpui::{AnyElement, App, Context, Entity, Focusable as _, Subscription, Window, px};
use text_input::{TextInput, TextInputEvent};
use ui::{Tooltip, prelude::*};

use super::super::SettingsPage;
use super::super::rows::{render_row_description, render_section};
use super::super::search::wrap_section;
use crate::app_settings::DictationTerm;
use crate::controls::text_field;
use crate::dictation::vocabulary::Vocabulary;

/// As many reasons as Dictator shows before "+N".
const REJECTIONS_SHOWN: usize = 3;

/// A term's row: its two fields, which save as they change.
pub(in crate::settings_page) struct TermRow {
    pub(in crate::settings_page) written: Entity<TextInput>,
    pub(in crate::settings_page) heard: Entity<TextInput>,
    _subscriptions: [Subscription; 2],
}

impl TermRow {
    /// The term the row holds, if it has a written word.
    fn term(&self, cx: &App) -> Option<DictationTerm> {
        let written = self.written.read(cx).text().trim().to_string();
        if written.is_empty() {
            return None;
        }
        let heard = self
            .heard
            .read(cx)
            .text()
            .split(',')
            .map(str::trim)
            .filter(|heard| !heard.is_empty())
            .map(str::to_string)
            .collect();
        Some(DictationTerm { written, heard })
    }
}

fn new_input(placeholder: &str, text: &str, cx: &mut App) -> Entity<TextInput> {
    cx.new(|cx| {
        let mut input = TextInput::new(placeholder.to_string(), cx);
        input.set_text(text.to_string(), cx);
        input
    })
}

impl SettingsPage {
    fn new_term_row(&self, term: &DictationTerm, cx: &mut Context<Self>) -> TermRow {
        let written = new_input("", &term.written, cx);
        let heard = new_input("Optional", &term.heard.join(", "), cx);
        let save = |this: &mut Self, _, event: &TextInputEvent, cx: &mut Context<Self>| {
            if let TextInputEvent::Changed = event {
                this.save_vocabulary(cx);
            }
        };
        TermRow {
            _subscriptions: [cx.subscribe(&written, save), cx.subscribe(&heard, save)],
            written,
            heard,
        }
    }

    /// A row for each of the vocabulary's terms.
    pub(in crate::settings_page) fn term_rows(&self, cx: &mut Context<Self>) -> Vec<TermRow> {
        let terms = self
            .app_settings
            .read(cx)
            .settings()
            .dictation
            .vocabulary
            .clone();
        terms
            .iter()
            .map(|term| self.new_term_row(term, cx))
            .collect()
    }

    /// Keeps the rows' terms as the vocabulary; a row with no written word isn't one yet.
    fn save_vocabulary(&mut self, cx: &mut Context<Self>) {
        let terms: Vec<DictationTerm> = self
            .vocabulary_rows
            .iter()
            .filter_map(|row| row.term(cx))
            .collect();
        if self.app_settings.read(cx).settings().dictation.vocabulary != terms {
            self.app_settings.update(cx, |store, cx| {
                store.update(|settings| settings.dictation.vocabulary = terms, cx)
            });
        }
        cx.notify();
    }

    pub(super) fn render_dictation_vocabulary(
        &self,
        terms: &[DictationTerm],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut rows = Vec::new();
        if !self.vocabulary_rows.is_empty() {
            rows.push(
                h_flex()
                    .px_4()
                    .py_2()
                    .gap_3()
                    .child(div().w(px(200.)).child(column_label("Written")))
                    .child(column_label("Sounds like"))
                    .into_any_element(),
            );
        }
        rows.extend(
            self.vocabulary_rows
                .iter()
                .enumerate()
                .map(|(index, row)| self.render_term_row(index, row, window, cx)),
        );
        rows.push(
            div()
                .px_3()
                .py_1p5()
                .debug_selector(|| "dictation-vocabulary-add".into())
                .child(
                    Button::new("dictation-vocabulary-add", "Add Term")
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::Small)
                        .color(Color::Muted)
                        .start_icon(
                            Icon::new(IconName::Plus)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            let row = this.new_term_row(&DictationTerm::default(), cx);
                            window.focus(&row.written.focus_handle(cx), cx);
                            this.vocabulary_rows.push(row);
                            cx.notify();
                        })),
                )
                .into_any_element(),
        );
        let rejected = Vocabulary::new(terms).rejected;
        let note = "With clean-up on, the written words are sent with the text to its CLI.";
        wrap_section(render_section("Vocabulary", rows, cx), |section| {
            v_flex()
                .gap_2()
                .child(section)
                .when(!rejected.is_empty(), |this| {
                    this.child(
                        div()
                            .debug_selector(|| "dictation-vocabulary-rejected".into())
                            .child(
                                Label::new(not_applied(&rejected))
                                    .size(LabelSize::Small)
                                    .color(Color::Warning),
                            ),
                    )
                })
                .child(render_row_description(note))
                .into_any_element()
        })
    }

    fn render_term_row(
        &self,
        index: usize,
        row: &TermRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .debug_selector(move || format!("dictation-term-{index}"))
            .px_4()
            .py_1p5()
            .gap_3()
            .child(
                div()
                    .w(px(200.))
                    .child(text_field(&row.written, false, window, cx)),
            )
            .child(
                div()
                    .w(px(300.))
                    .child(text_field(&row.heard, false, window, cx)),
            )
            .child(div().flex_1())
            .child(
                div()
                    .debug_selector(move || format!("dictation-term-remove-{index}"))
                    .child(
                        IconButton::new(("dictation-term-remove", index), IconName::Close)
                            .icon_size(IconSize::XSmall)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text("Remove Term"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if index < this.vocabulary_rows.len() {
                                    this.vocabulary_rows.remove(index);
                                }
                                this.save_vocabulary(cx);
                            })),
                    ),
            )
            .into_any_element()
    }
}

fn column_label(text: &'static str) -> Label {
    Label::new(text).size(LabelSize::XSmall).color(Color::Muted)
}

/// Dictator's line for what isn't applied: the first three with why, and how many more.
pub(in crate::settings_page) fn not_applied(
    rejected: &[(String, crate::dictation::vocabulary::Rejection)],
) -> String {
    let shown = rejected
        .iter()
        .take(REJECTIONS_SHOWN)
        .map(|(line, reason)| format!("{line} – {}", reason.label()))
        .collect::<Vec<_>>()
        .join("; ");
    let more = rejected.len().saturating_sub(REJECTIONS_SHOWN);
    if more > 0 {
        format!("Not applied: {shown} +{more}")
    } else {
        format!("Not applied: {shown}")
    }
}
