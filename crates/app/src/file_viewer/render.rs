//! The viewer's header (the file's name, its folder, what the thread added to it, the lines
//! selected with Add to Prompt and Copy, then Find, Open in and the rest in a menu), its find
//! field, a Markdown file's preview, and what shows in place of a file without lines.

use std::path::{Path, PathBuf};

use gpui::{Action as _, AnyElement, Context, Focusable as _, Window, container_query};
use markdown::MarkdownElement;
use projects::{ProjectStore, ThreadId};
use ui::{ContextMenu, KeyBinding, PopoverMenu, Tooltip, WithScrollbar as _, prelude::*};

use crate::quick_loading::{loading_line, shown_once_slow};

use super::find::{FIND_KEY_CONTEXT, FindMode};
use super::media::MEDIA_KEY_CONTEXT;
use super::{
    AddToPrompt, Content, CopyLines, FileViewer, Find, GoToLine, KEY_CONTEXT, TogglePreview,
};

const HEADER_HEIGHT: Pixels = px(34.);
const FIND_HEIGHT: Pixels = px(32.);
/// The narrowest header with room for all it has while lines are selected.
const CROWDED_WIDTH: Pixels = px(480.);

impl Render for FileViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shows_media = self.shows_media();
        let body = match &self.content {
            _ if shows_media => self.render_media(window, cx),
            // A file is mostly read within a frame or two.
            Content::Loading => in_place_of_the_file(shown_once_slow(
                "file-viewer-loading",
                "file-viewer-loading",
                loading_line("Reading the file…"),
            )),
            Content::Binary => self.render_binary(cx),
            Content::Error(error) => message(error.clone()),
            Content::Media => gpui::Empty.into_any_element(),
            Content::Text(_) if self.is_preview() => self.render_preview(window, cx),
            Content::Text(_) => self.render_lines(window, cx),
        };
        v_flex()
            .debug_selector(|| "file-viewer".into())
            .key_context({
                let mut context = gpui::KeyContext::new_with_defaults(cx.platform_info().os);
                context.add(KEY_CONTEXT);
                if shows_media {
                    context.add(MEDIA_KEY_CONTEXT);
                }
                context
            })
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::add_to_prompt))
            .on_action(cx.listener(Self::copy_lines))
            .on_action(cx.listener(Self::select_all_lines))
            .on_action(cx.listener(Self::toggle_preview))
            .on_action(cx.listener(Self::next_media))
            .on_action(cx.listener(Self::previous_media))
            .on_action(cx.listener(Self::find))
            .on_action(cx.listener(Self::go_to_line_field))
            .size_full()
            .min_h_0()
            .bg(cx.theme().colors().editor_background)
            .when(!self.is_in_place, |page| {
                let viewer = cx.entity();
                page.child(
                    div()
                        .flex_none()
                        .w_full()
                        .h(HEADER_HEIGHT)
                        .child(container_query(move |size, _, cx| {
                            viewer.update(cx, |this, cx| {
                                this.render_header(size.width, cx).into_any_element()
                            })
                        })),
                )
            })
            .children(self.render_find(cx))
            .child(div().flex_1().min_h_0().child(body))
    }
}

impl FileViewer {
    pub(crate) fn shown_icon(&self, cx: &gpui::App) -> Icon {
        self.shown_path()
            .map_or_else(|| Icon::new(IconName::Image), |path| file_icon(path, cx))
    }

    fn render_header(&self, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        // The selected lines' buttons leave a narrow panel room for little more than the name.
        let is_crowded = self.selected_lines().is_some() && width < CROWDED_WIDTH;
        let folder = self.shown_folder(cx).filter(|_| !is_crowded);
        let additions = self.render_additions(cx).filter(|_| !is_crowded);
        h_flex()
            .debug_selector(|| "file-viewer-header".into())
            .size_full()
            .pl(px(14.))
            .pr_2()
            .gap_2()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            .child(
                self.shown_icon(cx)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .overflow_hidden()
                    .child(
                        div()
                            .debug_selector(|| "file-viewer-name".into())
                            .min_w_0()
                            .child(
                                Label::new(self.shown_name())
                                    .weight(gpui::FontWeight::MEDIUM)
                                    .single_line()
                                    .truncate(),
                            ),
                    )
                    .children(folder.map(|folder| {
                        // Gives way before the name does.
                        div()
                            .debug_selector(|| "file-viewer-folder".into())
                            .min_w_0()
                            .flex_shrink(1000.)
                            .child(
                                Label::new(folder)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .single_line()
                                    .truncate_start(),
                            )
                    }))
                    .children(additions),
            )
            .child(self.render_tools(is_crowded, cx))
    }

    /// The folder of the file shown, from the project's root.
    pub(crate) fn shown_folder(&self, cx: &gpui::App) -> Option<SharedString> {
        let store = self.client.read(cx).projects().read(cx);
        shown_folder(self.shown_path()?, self.thread_id, store)
    }

    /// How many lines the thread added to the file.
    fn render_additions(&self, cx: &gpui::App) -> Option<AnyElement> {
        let additions = self
            .changes
            .as_ref()
            .filter(|changes| changes.additions > 0 && !self.shows_media())?
            .additions;
        Some(
            div()
                .debug_selector(|| "file-viewer-additions".into())
                .flex_none()
                .child(
                    Label::new(format!("+{additions}"))
                        .size(LabelSize::Small)
                        .color(Color::Custom(cx.theme().colors().version_control_added)),
                )
                .into_any_element(),
        )
    }

    /// "Lines 3–8", while the lines show.
    fn selected_lines(&self) -> Option<String> {
        let shows_lines = self.text().is_some() && !self.shows_media() && !self.is_preview();
        let range = self.selection.filter(|_| shows_lines)?.range();
        Some(if range.start() == range.end() {
            format!("Line {}", range.start() + 1)
        } else {
            format!("Lines {}–{}", range.start() + 1, range.end() + 1)
        })
    }

    /// What acts on the file, for its header, or for the one over it in the thread's place: the lines
    /// selected with Add to Prompt and Copy, Find, Open in, and a menu with the rest.
    pub(crate) fn render_tools(&self, is_crowded: bool, cx: &mut Context<Self>) -> AnyElement {
        let focus = self.focus_handle.clone();
        let shows_media = self.shows_media();
        let path = self.shown_path().map(Path::to_path_buf);
        let machine = self.client.read(cx).machine();
        let editor = crate::open_in_editor::Choices::of(machine, cx)
            .preferred()
            .filter(|_| !shows_media);
        let additions = self.render_additions(cx).filter(|_| self.is_in_place);
        h_flex()
            .flex_none()
            .gap_2()
            .children(additions)
            .when_some(self.selected_lines(), |this, selected| {
                this.child(
                    Label::new(selected)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .single_line(),
                )
                .child(
                    div()
                        .debug_selector(|| "file-viewer-add-to-prompt".into())
                        .flex_none()
                        .child(
                            Button::new("file-viewer-add-to-prompt", "Add to Prompt")
                                .label_size(LabelSize::Small)
                                .map(|button| {
                                    if is_crowded {
                                        let focus = focus.clone();
                                        button.tooltip(move |_, cx| {
                                            Tooltip::for_action_in(
                                                "Add to Prompt",
                                                &AddToPrompt,
                                                &focus,
                                                cx,
                                            )
                                        })
                                    } else {
                                        button.key_binding(
                                            KeyBinding::for_action_in(&AddToPrompt, &focus, cx)
                                                .size(rems_from_px(12_f32)),
                                        )
                                    }
                                })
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
            .child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .when(self.text().is_some() && !shows_media, |this| {
                        let focus = focus.clone();
                        this.child(
                            IconButton::new("file-viewer-find", IconName::MagnifyingGlass)
                                .icon_size(IconSize::Small)
                                .tooltip(move |_, cx| {
                                    Tooltip::for_action_in("Find", &Find, &focus, cx)
                                })
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.find(&Find, window, cx)),
                                ),
                        )
                    })
                    .when_some(editor, |this, editor| {
                        let tooltip: SharedString = format!("Open in {}", editor.label).into();
                        this.child(
                            IconButton::new(
                                "file-viewer-open-in",
                                crate::open_in_editor::editor_icon(editor),
                            )
                            .icon_size(IconSize::Small)
                            .tooltip(Tooltip::text(tooltip))
                            .on_click(cx.listener(|this, _, _, cx| this.open_in_editor(cx))),
                        )
                    })
                    .children(path.map(|path| self.render_menu(path, cx))),
            )
            .into_any_element()
    }

    /// What the header has no room to show: the preview's switch, Go to Line, and where the
    /// file is.
    fn render_menu(&self, path: PathBuf, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus_handle.clone();
        let has_lines = self.text().is_some() && self.shows_own_file();
        let preview_label = (has_lines && self.has_preview()).then(|| {
            if self.is_preview() {
                "Show Source"
            } else {
                "Show Preview"
            }
        });
        let machine = self.client.read(cx).machine();
        let choices = crate::open_in_editor::Choices::of(machine, cx);
        let can_open = self.shows_media() && crate::machine_files::can_open(machine, cx);
        div().debug_selector(|| "file-viewer-more".into()).child(
            PopoverMenu::new("file-viewer-more")
                .menu(move |window, cx| {
                    let focus = focus.clone();
                    let path = path.clone();
                    let choices = choices.clone();
                    Some(ContextMenu::build(window, cx, move |menu, _, cx| {
                        let opened = path.clone();
                        let menu = menu
                            .context(focus)
                            .when_some(preview_label, |menu, label| {
                                menu.action(label, TogglePreview.boxed_clone())
                            })
                            .when(has_lines, |menu| {
                                menu.action("Go to Line…", GoToLine.boxed_clone())
                            })
                            .when(can_open, |menu| {
                                menu.entry("Open in Default App", None, move |_, cx| {
                                    crate::machine_files::open_and_log(machine, &opened, cx)
                                })
                            })
                            .when(has_lines || can_open, |menu| menu.separator());
                        choices.add_path_items(menu, &path, cx)
                    }))
                })
                .trigger_with_tooltip(
                    IconButton::new("file-viewer-more-trigger", IconName::Ellipsis)
                        .icon_size(IconSize::Small),
                    Tooltip::text("More"),
                )
                .anchor(gpui::Anchor::TopRight),
        )
    }

    /// Opens a file the viewer can't show, as links to it did before there was one. Nothing
    /// here can open one on another machine.
    pub(super) fn render_open_in_default_app(
        &self,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let machine = self.client.read(cx).machine();
        if !crate::machine_files::can_open(machine, cx) {
            return message_words("It's on another machine, so no app here can open it.")
                .into_any_element();
        }
        div()
            .debug_selector(|| "file-viewer-open-default".into())
            .child(
                Button::new("file-viewer-open-default", "Open in Default App")
                    .label_size(LabelSize::Small)
                    .on_click(move |_, _, cx| {
                        crate::machine_files::open_and_log(machine, &path, cx);
                    }),
            )
            .into_any_element()
    }

    fn render_find(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let find = self.find.as_ref()?;
        let focus = find.query.focus_handle(cx);
        let count = match find.mode {
            FindMode::Line => format!("of {}", self.line_count()),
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
                .h(FIND_HEIGHT)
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
            .child(self.render_open_in_default_app(self.path.clone(), cx))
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
}

/// The folder a file is in, from the root of what the thread works in or of a project's: one
/// elsewhere has its whole path. Nothing for a file at that root.
pub(crate) fn shown_folder(
    path: &Path,
    thread_id: Option<ThreadId>,
    store: &ProjectStore,
) -> Option<SharedString> {
    let folder = path.parent()?;
    let thread_folder = thread_id.and_then(|thread_id| store.thread_folder(thread_id));
    let in_project = store
        .projects()
        .iter()
        .filter_map(|project| folder.strip_prefix(&project.path).ok())
        .min_by_key(|inside| inside.as_os_str().len());
    let inside = thread_folder
        .as_deref()
        .and_then(|root| folder.strip_prefix(root).ok())
        .or(in_project)
        .unwrap_or(folder);
    (!inside.as_os_str().is_empty()).then(|| inside.to_string_lossy().into_owned().into())
}

/// The icon of the file's type.
pub(crate) fn file_icon(path: &Path, cx: &gpui::App) -> Icon {
    crate::tool_calls::file_icon(path, cx)
        .map_or_else(|| Icon::new(IconName::File), Icon::from_path)
}

pub(crate) fn file_name(path: &Path) -> SharedString {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned()
        .into()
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
