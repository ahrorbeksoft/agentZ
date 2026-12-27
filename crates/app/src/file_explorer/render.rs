//! The explorer as the thread panel and Full Screen's column show it: its top line, with ‹ where
//! nothing over it goes back, and the rows, Zed's project panel's (`project_panel.rs`: 24 px,
//! `indent_size` 20, folder icons from the icon theme, no chevrons, faint indent guides, names in
//! git's colors).

use std::ops::Range;
use std::path::Path;

use gpui::{AnyElement, App, Context, Focusable as _, Hsla, Stateful, Window, uniform_list};
use theme::GlobalTheme;
use ui::{HighlightedLabel, Tooltip, WithScrollbar as _, prelude::*};

use crate::agent_view::TOOLBAR_HEIGHT;
use crate::sidebar::search_field::{render_new_thread_button, render_search_field, search_toolbar};

use super::{FileExplorer, FileExplorerEvent, KEY_CONTEXT, Row};

const ROW_HEIGHT: Pixels = px(24.);
const INDENT: Pixels = px(20.);
/// The rows' left padding: the top folder's icon lines up with the panel's other rows.
const LEFT_PADDING: Pixels = px(10.);
const ICON_WIDTH: Pixels = px(16.);

impl Render for FileExplorer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .debug_selector(|| "file-explorer".into())
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .size_full()
            .min_h_0()
            .map(|explorer| match self.sidebar_row.clone() {
                Some(row) => explorer
                    .child(self.render_toolbar(window, cx))
                    .child(row(window, cx)),
                None => explorer.child(self.render_top_line(cx)),
            })
            .child(self.render_rows(window, cx))
    }
}

impl FileExplorer {
    fn render_toolbar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        search_toolbar(cx)
            .child(render_search_field(
                "file-explorer-field",
                &self.query,
                window,
                cx,
            ))
            .when(!self.query_text(cx).is_empty(), |toolbar| {
                toolbar.child(
                    IconButton::new("clear-file-search", IconName::Close)
                        .icon_size(IconSize::Small)
                        .tooltip(Tooltip::text("Clear Search"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.query.update(cx, |query, cx| query.set_text("", cx))
                        })),
                )
            })
            .child(render_new_thread_button(cx))
    }

    /// The way back and the search, on one line with a rule under it.
    fn render_top_line(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .flex_none()
            .h(TOOLBAR_HEIGHT)
            .pr(LEFT_PADDING)
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            .map(|line| {
                if self.has_way_back {
                    line.pl(px(6.)).child(
                        div()
                            .debug_selector(|| "file-explorer-back".into())
                            .flex_none()
                            .child(
                                IconButton::new("file-explorer-back", IconName::ChevronLeft)
                                    .icon_color(Color::Muted)
                                    .tooltip(Tooltip::text("Back to Details"))
                                    .on_click(
                                        cx.listener(|_, _, _, cx| cx.emit(FileExplorerEvent::Back)),
                                    ),
                            ),
                    )
                } else {
                    line.pl(LEFT_PADDING)
                }
            })
            .child(
                Icon::new(IconName::MagnifyingGlass)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(
                div()
                    .debug_selector(|| "file-explorer-field".into())
                    .flex_1()
                    .min_w_0()
                    .text_size(rems_from_px(13_f32))
                    .child(self.query.clone()),
            )
    }

    fn render_rows(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let is_looking = self.error.is_none() && self.rows.is_empty() && self.is_loading;
        let message = if let Some(error) = &self.error {
            Some(error.clone())
        } else if is_looking {
            Some("Looking for files…".into())
        } else if self.rows.is_empty() {
            Some(if self.query_text(cx).trim().is_empty() {
                "No files".into()
            } else {
                "No files found".into()
            })
        } else {
            None
        };
        if let Some(message) = message {
            return h_flex()
                .flex_1()
                .justify_center()
                .items_start()
                .py_6()
                .child({
                    let message = Label::new(message)
                        .size(LabelSize::Small)
                        .color(Color::Muted);
                    if is_looking {
                        let selector = "file-explorer-loading";
                        crate::quick_loading::shown_once_slow(selector, selector, message)
                    } else {
                        message.into_any_element()
                    }
                })
                .into_any_element();
        }
        let is_search = !self.query_text(cx).trim().is_empty();
        let first_file = self.first_file();
        let places = self.rows.len() + usize::from(first_file.is_some());
        let render_rows = cx.processor(move |this, range: Range<usize>, _, cx| {
            range
                .filter_map(|place| {
                    let index = match first_file {
                        Some(first_file) if place == first_file => {
                            return Some(files_line(cx));
                        }
                        Some(first_file) if place > first_file => place - 1,
                        _ => place,
                    };
                    let row = this.rows.get(index)?.clone();
                    Some(if is_search {
                        this.render_result(index, &row, cx)
                    } else {
                        this.render_tree_row(index, &row, cx)
                    })
                })
                .collect::<Vec<_>>()
        });
        div()
            .id("file-explorer-scroll")
            .flex_1()
            .min_h_0()
            .child(
                uniform_list("file-explorer-rows", places, render_rows)
                    .size_full()
                    .pt_1()
                    .pb_2()
                    .track_scroll(&self.scroll),
            )
            .vertical_scrollbar_for(&self.scroll, window, cx)
            .into_any_element()
    }

    fn row_frame(&self, index: usize, row: &Row, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors();
        let is_selected = self.selected == Some(index);
        let is_open = self.open_file.as_ref() == Some(&row.path);
        let hover = colors.ghost_element_hover;
        let path = row.path.clone();
        h_flex()
            .id(("file-explorer-row", index))
            .debug_selector(move || format!("file-row-{path}"))
            .h(ROW_HEIGHT)
            .w_full()
            .relative()
            .gap_1p5()
            .pr_2()
            .cursor_pointer()
            .map(|row| {
                if is_open {
                    row.bg(colors.ghost_element_selected)
                } else if is_selected {
                    // With a file open beside the tree, only that one has the full mark.
                    row.bg(if self.open_file.is_some() {
                        hover
                    } else {
                        colors.ghost_element_selected
                    })
                } else {
                    row
                }
            })
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.activate(index, cx);
                window.focus(&this.query.focus_handle(cx), cx);
            }))
    }

    /// A row of the tree: its folders' guides, its icon, and its name in git's color.
    fn render_tree_row(&self, index: usize, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let guide = cx.theme().colors().panel_indent_guide;
        let icon = if row.is_dir {
            folder_icon(row.name(), row.is_expanded, cx)
        } else {
            crate::tool_calls::file_icon(Path::new(&row.path), cx)
        };
        let status = self.status_color(row);
        let color = status.unwrap_or(if row.is_dot_folder() {
            Color::Placeholder
        } else {
            Color::Default
        });
        self.row_frame(index, row, cx)
            .pl(LEFT_PADDING + INDENT * row.depth as f32)
            .children((0..row.depth).map(|level| indent_guide(level, guide)))
            .child(render_icon(icon, status))
            .child(
                div().min_w_0().child(
                    Label::new(row.name().to_string())
                        .size(LabelSize::Small)
                        .color(color)
                        .truncate(),
                ),
            )
            .into_any_element()
    }

    /// A search's result: its name with the matched letters marked, then its folder dimmed.
    fn render_result(&self, index: usize, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let icon = crate::tool_calls::file_icon(Path::new(&row.path), cx);
        let status = self.status_color(row);
        let color = status.unwrap_or(Color::Default);
        let folder = row.folder().to_string();
        self.row_frame(index, row, cx)
            .pl(LEFT_PADDING)
            .child(render_icon(icon, status))
            .child(
                div().flex_none().child(
                    HighlightedLabel::new(row.name().to_string(), row.name_matches.clone())
                        .size(LabelSize::Small)
                        .color(color),
                ),
            )
            .when(!folder.is_empty(), |this| {
                this.child(
                    div().min_w_0().child(
                        HighlightedLabel::new(folder, row.folder_matches.clone())
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
                )
            })
            .into_any_element()
    }
}

/// The line between the top folder's folders and its files.
fn files_line(cx: &App) -> AnyElement {
    h_flex()
        .debug_selector(|| "file-explorer-line".into())
        .h(ROW_HEIGHT)
        .w_full()
        .px(LEFT_PADDING)
        .child(div().h_px().w_full().bg(cx.theme().colors().border))
        .into_any_element()
}

/// A file's or a folder's icon, in git's color if it has one.
fn render_icon(path: Option<SharedString>, status: Option<Color>) -> AnyElement {
    let color = status.unwrap_or(Color::Muted);
    match path {
        Some(path) => Icon::from_path(path)
            .size(IconSize::Small)
            .color(color)
            .into_any_element(),
        None => Icon::new(IconName::File)
            .size(IconSize::Small)
            .color(color)
            .into_any_element(),
    }
}

/// A faint line down a folder's level, through its icon's middle, as Zed's indent guides.
fn indent_guide(level: usize, color: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(LEFT_PADDING + INDENT * level as f32 + ICON_WIDTH / 2.)
        .w_px()
        .bg(color)
}

/// The icon theme's folder icon, by the folder's name first, as Zed's `get_folder_icon`.
fn folder_icon(name: &str, is_expanded: bool, cx: &App) -> Option<SharedString> {
    let icon_theme = GlobalTheme::icon_theme(cx);
    let icons = icon_theme
        .named_directory_icons
        .get(name)
        .unwrap_or(&icon_theme.directory_icons);
    let icon = if is_expanded {
        icons.expanded.clone()
    } else {
        icons.collapsed.clone()
    };
    icon.or_else(|| {
        let default = theme::default_icon_theme();
        if is_expanded {
            default.directory_icons.expanded.clone()
        } else {
            default.directory_icons.collapsed.clone()
        }
    })
}
