//! The viewer's header (the file's name, its folder, what the thread added to it, the lines
//! selected with Add to Prompt and Copy, then Find, Open in and the rest in a menu), its find
//! field, a Markdown file's preview, and what shows in place of a file without lines.

use std::path::{Path, PathBuf};

use gpui::{
    Action, AnyElement, Context, FocusHandle, Focusable as _, MouseButton, MouseDownEvent, Window,
    container_query,
};
use markdown::MarkdownElement;
use projects::{ProjectStore, ThreadId};
use ui::{
    ContextMenu, ContextMenuEntry, KeyBinding, PopoverMenu, Tooltip, WithScrollbar as _, prelude::*,
};

use crate::agent_view::TOOLBAR_HEIGHT;
use crate::quick_loading::{loading_line, shown_once_slow};

use super::find::{FIND_KEY_CONTEXT, FindMode};
use super::media::MEDIA_KEY_CONTEXT;
use super::{
    AddToPrompt, Content, CopyLines, FileViewer, Find, GoToLine, KEY_CONTEXT, TogglePreview,
};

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
                        .h(TOOLBAR_HEIGHT)
                        .child(container_query(move |size, _, cx| {
                            viewer.update(cx, |this, cx| {
                                this.render_header(size.width, cx).into_any_element()
                            })
                        })),
                )
            })
            .children(self.render_find(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_menu(None, event.position, false, window, cx);
                        }),
                    )
                    .child(body),
            )
            .children(self.render_open_menu())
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
    pub(super) fn selected_lines(&self) -> Option<String> {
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
                this.when(!is_crowded, |this| {
                    this.child(
                        Label::new(selected)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .single_line(),
                    )
                })
                .child(
                    div()
                        .debug_selector(|| "file-viewer-add-to-prompt".into())
                        .flex_none()
                        .child({
                            let add = cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                                this.add_to_prompt(&AddToPrompt, window, cx)
                            });
                            let id = "file-viewer-add-to-prompt";
                            if is_crowded {
                                let focus = focus.clone();
                                IconButton::new(id, IconName::Quote)
                                    .icon_size(IconSize::Small)
                                    .tooltip(move |_, cx| {
                                        Tooltip::for_action_in(
                                            "Add to Prompt",
                                            &AddToPrompt,
                                            &focus,
                                            cx,
                                        )
                                    })
                                    .on_click(add)
                                    .into_any_element()
                            } else {
                                Button::new(id, "Add to Prompt")
                                    .label_size(LabelSize::Small)
                                    .key_binding(
                                        KeyBinding::for_action_in(&AddToPrompt, &focus, cx)
                                            .size(rems_from_px(12_f32)),
                                    )
                                    .on_click(add)
                                    .into_any_element()
                            }
                        }),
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
        let preview = (has_lines && self.has_preview()).then(|| {
            if self.is_preview() {
                ("Show Source", IconName::Code)
            } else {
                ("Show Preview", IconName::Eye)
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
                            .context(focus.clone())
                            .when_some(preview, |menu, (label, icon)| {
                                menu.item(action_entry(label, icon, &TogglePreview, &focus))
                            })
                            .when(has_lines, |menu| {
                                let icon = IconName::Hash;
                                menu.item(action_entry("Go to Line…", icon, &GoToLine, &focus))
                            })
                            .when(can_open, |menu| {
                                menu.item(
                                    ContextMenuEntry::new("Open in Default App")
                                        .icon(IconName::ArrowUpRight)
                                        .icon_color(Color::Muted)
                                        .handler(move |_, cx| {
                                            crate::machine_files::open_and_log(machine, &opened, cx)
                                        }),
                                )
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

    /// The field of Find and Go to Line. Find's is the thread's (`AgentView::render_find_bar`):
    /// ‹ ›, then the count, and the query in red when nothing matches.
    fn render_find(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let find = self.find.as_ref()?;
        let focus = find.query.focus_handle(cx);
        let query = find.query.read(cx).plain_text();
        let has_matches = !find.matches.is_empty();
        let is_text = find.mode == FindMode::Text;
        let is_missing = is_text && !query.is_empty() && !has_matches;
        let count = match find.mode {
            FindMode::Line => format!("of {}", self.line_count()),
            FindMode::Text => find.count(&query),
        };
        // A click acts as the key would in the field.
        let button = |id: &'static str,
                      icon: IconName,
                      tooltip: &'static str,
                      action: &'static dyn Action,
                      is_enabled: bool| {
            let clicked = focus.clone();
            let focus = focus.clone();
            IconButton::new(id, icon)
                .shape(ui::IconButtonShape::Square)
                .icon_size(IconSize::Small)
                .disabled(!is_enabled)
                .tooltip(move |_, cx| Tooltip::for_action_in(tooltip, action, &focus, cx))
                .on_click(move |_, window, cx| {
                    window.focus(&clicked, cx);
                    window.dispatch_action(action.boxed_clone(), cx);
                })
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
                .w_full()
                .p_1p5()
                .gap_2()
                .border_b_1()
                .border_color(colors.border)
                .child(
                    h_flex()
                        .debug_selector(|| "file-viewer-find-field".into())
                        .flex_1()
                        .min_w_0()
                        .min_h_8()
                        .px_2p5()
                        .rounded_md()
                        .border_1()
                        .border_color(colors.border)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .when(is_missing, |this| this.text_color(Color::Error.color(cx)))
                                .child(find.query.clone()),
                        ),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .gap_1()
                        .when(is_text, |this| {
                            this.child(button(
                                "file-viewer-find-previous",
                                IconName::ChevronLeft,
                                "Previous Match",
                                &super::find::FindPrevious,
                                has_matches,
                            ))
                            .child(button(
                                "file-viewer-find-next",
                                IconName::ChevronRight,
                                "Next Match",
                                &super::find::FindNext,
                                has_matches,
                            ))
                        })
                        .child(
                            // Kept while it says nothing, so the field keeps its width.
                            div().ml_1().min_w(rems(2.5)).child(
                                Label::new(count)
                                    .size(LabelSize::Small)
                                    .when(!has_matches, |count| count.color(Color::Muted)),
                            ),
                        )
                        .child(button(
                            "file-viewer-find-close",
                            IconName::Close,
                            "Close Search",
                            &super::find::CloseFind,
                            true,
                        )),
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
        let viewer = cx.entity();
        div()
            .size_full()
            .child(
                div()
                    .id("file-viewer-preview")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.preview_scroll)
                    .p_4()
                    .child(
                        MarkdownElement::new(markdown.clone(), style).on_context_menu(
                            move |request, window, cx| {
                                let selected =
                                    markdown.read(cx).context_menu_selected_text().cloned();
                                viewer.update(cx, |this, cx| {
                                    this.open_menu(
                                        selected,
                                        request.position,
                                        request.from_touch,
                                        window,
                                        cx,
                                    )
                                });
                            },
                        ),
                    ),
            )
            .vertical_scrollbar_for(&self.preview_scroll, window, cx)
            .into_any_element()
    }
}

/// An entry that does what `action`'s key does in the viewer, with an icon.
fn action_entry(
    label: &'static str,
    icon: IconName,
    action: &dyn Action,
    focus: &FocusHandle,
) -> ContextMenuEntry {
    let (action, focus) = (action.boxed_clone(), focus.clone());
    ContextMenuEntry::new(label)
        .icon(icon)
        .icon_color(Color::Muted)
        .action(action.boxed_clone())
        .handler(move |window, cx| {
            window.focus(&focus, cx);
            window.dispatch_action(action.boxed_clone(), cx);
        })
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
