//! The explorer as the thread panel shows it: a "‹ Details" header that goes back, the field,
//! and the rows, Zed's project panel's (`project_panel.rs`: 24 px, `indent_size` 20, folder
//! icons from the icon theme, no chevrons, faint indent guides, names in git's colors).

use std::ops::Range;
use std::path::Path;

use gpui::{AnyElement, App, Context, Focusable as _, Hsla, Stateful, Window, uniform_list};
use theme::GlobalTheme;
use ui::{HighlightedLabel, WithScrollbar as _, prelude::*};

use super::{FileExplorer, FileExplorerEvent, KEY_CONTEXT, Row};
use crate::thread_inspector::rows;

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
            .child(self.render_header(cx))
            .child(self.render_field(cx))
            .child(self.render_rows(window, cx))
    }
}

impl FileExplorer {
    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        rows::row_frame("file-explorer-back")
            .debug_selector(|| "file-explorer-back".into())
            .flex_none()
            .cursor_pointer()
            .hover({
                let hover = rows::row_hover(cx);
                move |style| style.bg(hover)
            })
            .on_click(cx.listener(|_, _, _, cx| cx.emit(FileExplorerEvent::Back)))
            .child(rows::row_icon(IconName::ChevronLeft))
            .child(rows::row_label("Details", cx))
    }

    fn render_field(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        h_flex()
            .flex_none()
            .mx(px(6.))
            .mb_1()
            .h_7()
            .px_1p5()
            .gap_1()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor_background)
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
        let render_rows = cx.processor(move |this, range: Range<usize>, _, cx| {
            range
                .filter_map(|index| {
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
                uniform_list("file-explorer-rows", self.rows.len(), render_rows)
                    .size_full()
                    .pb_2()
                    .track_scroll(&self.scroll),
            )
            .vertical_scrollbar_for(&self.scroll, window, cx)
            .into_any_element()
    }

    fn row_frame(&self, index: usize, row: &Row, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors();
        let is_selected = self.selected == Some(index);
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
            .when(is_selected, |row| row.bg(colors.ghost_element_selected))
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
        let color = self.status_color(row).unwrap_or(Color::Default);
        self.row_frame(index, row, cx)
            .pl(LEFT_PADDING + INDENT * row.depth as f32)
            .children((0..row.depth).map(|level| indent_guide(level, guide)))
            .child(render_icon(icon, color))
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
        let color = self.status_color(row).unwrap_or(Color::Default);
        let folder = row.folder().to_string();
        self.row_frame(index, row, cx)
            .pl(LEFT_PADDING)
            .child(render_icon(icon, color))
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

fn render_icon(path: Option<SharedString>, color: Color) -> AnyElement {
    let color = if color == Color::Default {
        Color::Muted
    } else {
        color
    };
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
