//! The viewer's toolbar (the file's path, the lines selected with Add to Prompt and Copy,
//! Read-only, the preview's toggle, Find and Open in), its find field, and its lines: numbered,
//! not wrapped, scrolling sideways, the selected ones in the theme's selection color.

use std::ops::Range;

use gpui::{
    AnyElement, Context, Focusable as _, ListHorizontalSizingBehavior, MouseButton, Window,
    uniform_list,
};
use markdown::MarkdownElement;
use ui::{KeyBinding, Tooltip, WithScrollbar as _, prelude::*};

use crate::quick_loading::shown_once_slow;

use super::find::{FIND_KEY_CONTEXT, FindMode};
use super::{AddToPrompt, Content, CopyLines, FileViewer, Find, KEY_CONTEXT, TAB, TogglePreview};

const TOOLBAR_HEIGHT: Pixels = px(32.);

/// A line's height, which grows with the text size as the text in it does.
pub(super) fn line_height(window: &Window) -> Pixels {
    rems_from_px(18_f32).to_pixels(window.rem_size())
}

impl Render for FileViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.content {
            // A file is mostly read within a frame or two.
            Content::Loading => in_place_of_the_file(shown_once_slow(
                "file-viewer-loading",
                "file-viewer-loading",
                message_words("Reading the file…"),
            )),
            Content::Binary => self.render_binary(cx),
            Content::Error(error) => message(error.clone()),
            Content::Text(_) if self.is_preview() => self.render_preview(window, cx),
            Content::Text(_) => self.render_lines(window, cx),
        };
        v_flex()
            .debug_selector(|| "file-viewer".into())
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::add_to_prompt))
            .on_action(cx.listener(Self::copy_lines))
            .on_action(cx.listener(Self::select_all_lines))
            .on_action(cx.listener(Self::toggle_preview))
            .on_action(cx.listener(Self::find))
            .on_action(cx.listener(Self::go_to_line_field))
            .size_full()
            .min_h_0()
            .bg(cx.theme().colors().editor_background)
            .when(!self.is_in_place, |viewer| {
                viewer.child(self.render_toolbar(cx))
            })
            .children(self.render_find(cx))
            .child(div().flex_1().min_h_0().child(body))
    }
}

impl FileViewer {
    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .flex_none()
            .h(TOOLBAR_HEIGHT)
            .px_2()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(self.path.to_string_lossy().into_owned())
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate_start(),
                ),
            )
            .child(self.render_tools(cx))
    }

    /// What acts on the file, for the toolbar, or for the header over it in Full Screen: the
    /// lines selected with Add to Prompt and Copy, the preview's toggle, Find and Open in.
    pub(crate) fn render_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let focus = self.focus_handle.clone();
        let selected = self
            .selection
            .filter(|_| !self.is_preview())
            .map(|selection| {
                let range = selection.range();
                if range.start() == range.end() {
                    format!("Line {}", range.start() + 1)
                } else {
                    format!("Lines {}–{}", range.start() + 1, range.end() + 1)
                }
            });
        let machine = self.client.read(cx).machine();
        let editor = crate::open_in_editor::Choices::of(machine, cx).preferred();
        let has_preview = self.markdown.is_some();
        let is_preview = self.is_preview();
        h_flex()
            .flex_none()
            .gap_1()
            .when_some(selected, |this, selected| {
                this.child(
                    Label::new(selected)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    div()
                        .debug_selector(|| "file-viewer-add-to-prompt".into())
                        .child(
                            Button::new("file-viewer-add-to-prompt", "Add to Prompt")
                                .label_size(LabelSize::Small)
                                .key_binding(
                                    KeyBinding::for_action_in(&AddToPrompt, &focus, cx)
                                        .size(rems_from_px(12_f32)),
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.add_to_prompt(&AddToPrompt, window, cx)
                                })),
                        ),
                )
                .child(
                    IconButton::new("file-viewer-copy", IconName::Copy)
                        .icon_size(IconSize::Small)
                        .tooltip({
                            let focus = focus.clone();
                            move |_, cx| {
                                Tooltip::for_action_in("Copy Lines", &CopyLines, &focus, cx)
                            }
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.copy_lines(&CopyLines, window, cx)
                        })),
                )
            })
            .when(!self.is_in_place, |this| {
                this.child(
                    Label::new("Read-only")
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                )
            })
            .when(has_preview, |this| {
                this.child(
                    IconButton::new("file-viewer-preview", IconName::Eye)
                        .icon_size(IconSize::Small)
                        .toggle_state(is_preview)
                        .tooltip({
                            let focus = focus.clone();
                            move |_, cx| {
                                let label = if is_preview {
                                    "Show Source"
                                } else {
                                    "Show Preview"
                                };
                                Tooltip::for_action_in(label, &TogglePreview, &focus, cx)
                            }
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_preview(&TogglePreview, window, cx)
                        })),
                )
            })
            .child(
                IconButton::new("file-viewer-find", IconName::MagnifyingGlass)
                    .icon_size(IconSize::Small)
                    .tooltip(move |_, cx| Tooltip::for_action_in("Find", &Find, &focus, cx))
                    .on_click(cx.listener(|this, _, window, cx| this.find(&Find, window, cx))),
            )
            .when_some(editor, |this, editor| {
                let tooltip: SharedString = format!("Open in {}", editor.label).into();
                this.child(
                    IconButton::new(
                        "file-viewer-open-in",
                        crate::open_in_editor::editor_icon(editor),
                    )
                    .icon_size(IconSize::Small)
                    .tooltip(Tooltip::text(tooltip))
                    .on_click(cx.listener(|this, _, window, cx| this.open_in_editor(window, cx))),
                )
            })
            .into_any_element()
    }

    fn render_find(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let find = self.find.as_ref()?;
        let focus = find.query.focus_handle(cx);
        let count = match find.mode {
            FindMode::Line => format!("of {}", self.lines().len()),
            FindMode::Text if find.matches.is_empty() => "No matches".to_string(),
            FindMode::Text => format!(
                "{} of {}",
                find.current.map_or(0, |current| current + 1),
                find.matches.len()
            ),
        };
        let colors = cx.theme().colors();
        Some(
            h_flex()
                .debug_selector(|| "file-viewer-find".into())
                .key_context(FIND_KEY_CONTEXT)
                .on_action(cx.listener(Self::find_next))
                .on_action(cx.listener(Self::find_previous))
                .on_action(cx.listener(Self::close_find))
                .flex_none()
                .h(TOOLBAR_HEIGHT)
                .px_2()
                .gap_1()
                .border_b_1()
                .border_color(colors.border)
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .h_6()
                        .px_1p5()
                        .rounded_md()
                        .border_1()
                        .border_color(colors.border)
                        .child(div().flex_1().min_w_0().child(find.query.clone())),
                )
                .child(Label::new(count).size(LabelSize::Small).color(Color::Muted))
                .when(find.mode == FindMode::Text, |this| {
                    this.child(
                        IconButton::new("file-viewer-find-previous", IconName::ChevronUp)
                            .tooltip({
                                let focus = focus.clone();
                                move |_, cx| {
                                    Tooltip::for_action_in(
                                        "Previous Match",
                                        &super::find::FindPrevious,
                                        &focus,
                                        cx,
                                    )
                                }
                            })
                            .icon_size(IconSize::Small)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.find_previous(&super::find::FindPrevious, window, cx)
                            })),
                    )
                    .child(
                        IconButton::new("file-viewer-find-next", IconName::ChevronDown)
                            .tooltip({
                                let focus = focus.clone();
                                move |_, cx| {
                                    Tooltip::for_action_in(
                                        "Next Match",
                                        &super::find::FindNext,
                                        &focus,
                                        cx,
                                    )
                                }
                            })
                            .icon_size(IconSize::Small)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.find_next(&super::find::FindNext, window, cx)
                            })),
                    )
                })
                .child(
                    IconButton::new("file-viewer-find-close", IconName::Close)
                        .tooltip(move |_, cx| {
                            Tooltip::for_action_in(
                                "Close Search",
                                &super::find::CloseFind,
                                &focus,
                                cx,
                            )
                        })
                        .icon_size(IconSize::Small)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_find(&super::find::CloseFind, window, cx)
                        })),
                )
                .into_any_element(),
        )
    }

    /// A file that isn't text, as a link to a picture or a recording names: it opens with the
    /// system, as such links did before the viewer.
    fn render_binary(&self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .size_full()
            .items_center()
            .py_6()
            .gap_2()
            .child(
                Label::new("This file isn't text")
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .child(
                Button::new("file-viewer-open-default", "Open in Default App")
                    .label_size(LabelSize::Small)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let machine = this.client.read(cx).machine();
                        crate::machine_files::open_and_log(machine, &this.path, cx);
                    })),
            )
            .into_any_element()
    }

    fn render_preview(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(markdown) = self.markdown.clone() else {
            return message("Nothing to preview");
        };
        let style = crate::agent_view::chat_markdown_style(window, cx);
        div()
            .size_full()
            .child(
                div()
                    .id("file-viewer-preview")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.preview_scroll)
                    .p_4()
                    .child(MarkdownElement::new(markdown, style)),
            )
            .vertical_scrollbar_for(&self.preview_scroll, window, cx)
            .into_any_element()
    }

    fn render_lines(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let count = self.lines().len();
        let gutter = rems_from_px(8. * count.max(1).to_string().len() as f32 + 20.)
            .to_pixels(window.rem_size());
        let line_height = line_height(window);
        let render_rows = cx.processor(move |this, range: Range<usize>, _, cx| {
            range
                .map(|index| this.render_line(index, gutter, line_height, cx))
                .collect::<Vec<_>>()
        });
        div()
            .id("file-viewer-scroll")
            .size_full()
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.end_selection()),
            )
            .child(
                uniform_list("file-viewer-lines", count, render_rows)
                    .size_full()
                    .py_1()
                    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                    .with_width_from_item(self.longest_line)
                    .track_scroll(&self.scroll),
            )
            .vertical_scrollbar_for(&self.scroll, window, cx)
            .into_any_element()
    }

    fn render_line(
        &self,
        index: usize,
        gutter: Pixels,
        line_height: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let is_selected = self
            .selection
            .is_some_and(|selection| selection.range().contains(&index));
        let selection = cx.theme().players().local().selection;
        let line = self.lines().get(index).cloned().unwrap_or_default();
        let (text, found) = display_line(&line, self.matches_on(index));
        h_flex()
            .id(("file-viewer-line", index))
            .debug_selector(move || format!("file-line-{}", index + 1))
            .h(line_height)
            .min_w_full()
            .font_buffer(cx)
            .text_size(rems_from_px(12_f32))
            .line_height(line_height)
            .when(is_selected, |row| row.bg(selection))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    this.start_selection(index, event.modifiers.shift, cx);
                }),
            )
            .on_mouse_move(
                cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        this.extend_selection(index, cx);
                    } else {
                        this.end_selection();
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.end_selection()),
            )
            .child(
                div()
                    .flex_none()
                    .w(gutter)
                    .pr_3()
                    .text_right()
                    .text_color(if is_selected {
                        colors.editor_active_line_number
                    } else {
                        colors.editor_line_number
                    })
                    .child((index + 1).to_string()),
            )
            .child(
                div()
                    .flex_none()
                    .pr_4()
                    .whitespace_nowrap()
                    .text_color(colors.editor_foreground)
                    .child(crate::agent_view::found_text(text, found, cx)),
            )
            .into_any_element()
    }
}

/// A line as shown, its tabs as spaces, with its matches moved to match.
fn display_line(
    line: &str,
    found: Vec<(Range<usize>, bool)>,
) -> (SharedString, Vec<(Range<usize>, bool)>) {
    if !line.contains('\t') {
        return (line.to_string().into(), found);
    }
    let shift = |at: usize| at + line[..at].matches('\t').count() * (TAB.len() - 1);
    let found = found
        .into_iter()
        .map(|(range, is_current)| (shift(range.start)..shift(range.end), is_current))
        .collect();
    (line.replace('\t', TAB).into(), found)
}

fn message(text: impl Into<SharedString>) -> AnyElement {
    in_place_of_the_file(message_words(text))
}

fn message_words(text: impl Into<SharedString>) -> Label {
    Label::new(text).size(LabelSize::Small).color(Color::Muted)
}

fn in_place_of_the_file(words: impl IntoElement) -> AnyElement {
    h_flex()
        .size_full()
        .justify_center()
        .items_start()
        .px_4()
        .py_6()
        .child(
            // Wraps where the panel is narrower than an error with its path, rather than drawing
            // over the thread.
            div()
                .debug_selector(|| "file-viewer-message".into())
                .min_w_0()
                .text_center()
                .child(words),
        )
        .into_any_element()
}
