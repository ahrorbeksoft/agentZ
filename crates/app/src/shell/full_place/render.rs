//! Drawing the thread's area, and in Full Screen what has the thread's place there: the header
//! a subthread has (the thread, which goes back, then what's open), its contents, and the
//! column with the way back over its own list, as wide as the thread's panel. While something
//! fades in, what it replaces is drawn under it.

use gpui::{AnyElement, App, ClickEvent, Context, DragMoveEvent, MouseButton, Window};
use ui::{ContextMenu, PopoverMenu, Tooltip, prelude::*};

use super::super::panel_sizes::MIN_CONVERSATION_BESIDE_PANEL;
use super::super::{Shell, ThreadView};
use super::Shown;
use crate::agent_view::{RESIZE_EDGE_SIZE, TOOLBAR_HEIGHT};
use crate::back_line::{BackTo, render_back_line};
use crate::layout_mode::FULL_PLACE_KEY_CONTEXT;
use crate::machines::ThreadKey;
use crate::panel_layouts::{MIN_AGENT_PANEL_WIDTH, PanelLayouts, ThreadPanel};
use crate::subthread_rows::render_agent_avatar;
use crate::tabbed_panel::PanelTab;
use crate::thread_inspector::{INSPECTOR_GAP, inspector_width};

/// The column's left edge, being dragged to resize it.
pub(in crate::shell) struct DraggedColumnEdge;

/// What the header says is open.
struct Name {
    icon: AnyElement,
    title: SharedString,
    /// A file's folder, dim after its name.
    folder: Option<SharedString>,
}

impl Shell {
    /// The thread's area, `width` wide: the active thread, or in Full Screen what has its
    /// place.
    pub(in crate::shell) fn render_thread_area(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let background = cx.theme().colors().editor_background;
        let shown = self
            .full_place
            .drawn
            .clone()
            .or_else(|| self.active_thread.map(Shown::Thread));
        let now = cx.background_executor().now();
        let under = self
            .full_place
            .fade
            .as_ref()
            .map(|fade| (fade.from.clone(), fade.opacity(now)));
        let area = match &shown {
            Some(shown) => self.render_shown(shown, width, window, cx),
            None => None,
        };
        let area = match area {
            Some(area) => area,
            None => self.render_no_thread(cx).into_any_element(),
        };
        let Some((under, opacity)) = under else {
            return area;
        };
        div()
            .relative()
            .size_full()
            .children(
                self.render_shown(&under, width, window, cx)
                    .map(|under| div().absolute().inset_0().child(under)),
            )
            .child(
                div()
                    .debug_selector(|| "full-place-fade".into())
                    .absolute()
                    .inset_0()
                    // What's going takes no more clicks.
                    .occlude()
                    .bg(background)
                    .opacity(opacity)
                    .child(area),
            )
            .into_any_element()
    }

    fn render_shown(
        &mut self,
        shown: &Shown,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        match shown {
            Shown::Thread(thread) => {
                self.open_threads
                    .get(thread)
                    .map(|open_thread| match &open_thread.view {
                        ThreadView::Agent(view) => view.clone().into_any_element(),
                        ThreadView::Terminal(view) => view.clone().into_any_element(),
                    })
            }
            Shown::Thing(host, tab) => Some(self.render_thing(*host, tab, width, window, cx)),
        }
    }

    fn render_thing(
        &mut self,
        host: ThreadKey,
        tab: &PanelTab,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let is_open = self.full_place.open.as_ref() == Some(&(host, tab.clone()));
        let has_column = width >= MIN_CONVERSATION_BESIDE_PANEL + MIN_AGENT_PANEL_WIDTH;
        let is_floating = !has_column && self.full_place.is_column_floating && is_open;
        let content = match tab {
            PanelTab::Changes => self
                .changes_panel_of(host, cx)
                .map(|panel| panel.into_any_element()),
            PanelTab::Terminal => self
                .agent_view(host)
                .and_then(|view| view.read(cx).terminal_drawer())
                .map(|drawer| drawer.into_any_element()),
            PanelTab::File { .. } => self
                .file_viewer_of(host, tab)
                .map(|viewer| viewer.clone().into_any_element()),
            // A thread takes the place as itself.
            PanelTab::Thread { .. } => None,
        };
        let focus = self
            .panel_group_focus
            .values()
            .next()
            .filter(|_| is_open)
            .cloned();
        v_flex()
            .debug_selector(|| "full-place".into())
            .size_full()
            .bg(colors.editor_background)
            .when(is_open, |this| {
                this.key_context(FULL_PLACE_KEY_CONTEXT)
                    .track_focus(&self.panel_focus)
                    .on_action(cx.listener(Self::escape_full_place))
            })
            .on_drag_move(cx.listener(Self::drag_column_edge))
            .child(self.render_place_header(host, tab, has_column, cx))
            .child(
                h_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .debug_selector(|| "full-place-content".into())
                            .when_some(focus, |this, focus| this.track_focus(&focus))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .when(is_floating, |this| {
                                this.capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                                    this.full_place.is_column_floating = false;
                                    cx.notify();
                                }))
                            })
                            .children(content),
                    )
                    .when(has_column, |row| {
                        let column = self.render_column(host, tab, window, cx);
                        row.child(
                            column
                                .relative()
                                .flex_none()
                                .h_full()
                                .w(self.column_width(host, width, window, cx))
                                .border_l_1()
                                .border_color(colors.border)
                                .bg(colors.panel_background)
                                .when(!crate::responsive::is_touch_layout(window), |column| {
                                    column.child(self.render_column_edge(host, cx))
                                }),
                        )
                    })
                    // Over the content as the thread's panel is over a narrow conversation,
                    // until a click outside.
                    .when(is_floating, |row| {
                        let column = self.render_column(host, tab, window, cx);
                        let mut background = colors.elevated_surface_background;
                        background.a = 1.;
                        row.child(
                            column
                                .occlude()
                                .absolute()
                                .top(INSPECTOR_GAP)
                                .right(INSPECTOR_GAP)
                                .bottom(INSPECTOR_GAP)
                                .w(inspector_width(window.rem_size()))
                                .rounded_xl()
                                .border_1()
                                .border_color(colors.border)
                                .bg(background)
                                .shadow_md()
                                .overflow_hidden(),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The column's way back and what `tab` lists, for its caller to place.
    fn render_column(
        &mut self,
        host: ThreadKey,
        tab: &PanelTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let list = match tab {
            PanelTab::File { .. } => self
                .place_explorer(host, cx)
                .map(|explorer| explorer.into_any_element()),
            PanelTab::Changes => self
                .changes_panel_of(host, cx)
                .and_then(|panel| panel.update(cx, |panel, cx| panel.render_file_list(window, cx))),
            PanelTab::Terminal => self
                .agent_view(host)
                .and_then(|view| view.read(cx).terminal_drawer())
                .map(|drawer| drawer.update(cx, |drawer, cx| drawer.render_list(cx))),
            PanelTab::Thread { .. } => None,
        };
        v_flex()
            .debug_selector(|| "full-place-column".into())
            .pt_1()
            .child(
                render_back_line(host, cx).on_click(cx.listener(|this, _, _, cx| {
                    this.leave_full_place(cx);
                })),
            )
            .child(div().flex_1().min_h_0().w_full().children(list))
    }

    /// As wide as the thread's panel, which it stands in for.
    fn column_width(&self, host: ThreadKey, area: Pixels, window: &Window, cx: &App) -> Pixels {
        PanelLayouts::width(host, ThreadPanel::Agent, cx)
            .unwrap_or_else(|| inspector_width(window.rem_size()))
            .min(area - MIN_CONVERSATION_BESIDE_PANEL)
            .max(MIN_AGENT_PANEL_WIDTH)
    }

    /// The strip over the column's left border: it sets the thread's panel's width, as the
    /// panel's own edge does, and a double-click puts it back.
    fn render_column_edge(&self, host: ThreadKey, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("full-place-column-edge")
            .debug_selector(|| "full-place-column-edge".into())
            .absolute()
            .left(-RESIZE_EDGE_SIZE / 2.)
            .top_0()
            .h_full()
            .w(RESIZE_EDGE_SIZE)
            .cursor_col_resize()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    PanelLayouts::set_width(host, ThreadPanel::Agent, None, cx);
                    cx.notify();
                }
            }))
            .on_drag(DraggedColumnEdge, |_, _, _, cx| cx.new(|_| gpui::Empty))
    }

    fn drag_column_edge(
        &mut self,
        event: &DragMoveEvent<DraggedColumnEdge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((host, _)) = self.thing_in_place(cx) else {
            return;
        };
        let area = event.bounds.size.width;
        let most = (area - MIN_CONVERSATION_BESIDE_PANEL).max(MIN_AGENT_PANEL_WIDTH);
        let width = (event.bounds.right() - event.event.position.x)
            .clamp(MIN_AGENT_PANEL_WIDTH, most)
            .round();
        if width != self.column_width(host, area, window, cx) {
            PanelLayouts::set_width(host, ThreadPanel::Agent, Some(width), cx);
            cx.notify();
        }
    }

    /// The breadcrumb a subthread has: the thread, which goes back, then what's open, and at
    /// the right what acts on it.
    fn render_place_header(
        &mut self,
        host: ThreadKey,
        tab: &PanelTab,
        has_column: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let hover = colors.ghost_element_hover;
        let back = BackTo::thread(host, cx);
        let thread_title = back.title.clone();
        let Name {
            icon,
            title,
            folder,
        } = self.name_of(host, tab, cx);
        let tools = match tab {
            PanelTab::File { .. } => self.file_viewer_of(host, tab).cloned().map(|viewer| {
                h_flex()
                    .flex_none()
                    .gap_1()
                    .child(viewer.update(cx, |viewer, cx| viewer.render_tools(cx)))
                    .children(render_path_menu(tab))
                    .into_any_element()
            }),
            PanelTab::Terminal => self
                .agent_view(host)
                .and_then(|view| view.read(cx).terminal_drawer())
                .map(|drawer| drawer.update(cx, |drawer, cx| drawer.render_menu(cx))),
            PanelTab::Changes | PanelTab::Thread { .. } => None,
        };
        let is_floating = self.full_place.is_column_floating;
        let focus = self.panel_focus.clone();
        h_flex()
            .debug_selector(|| "full-place-header".into())
            .h(TOOLBAR_HEIGHT)
            .flex_none()
            .px_2()
            .gap_1()
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.title_bar_background)
            .child(
                h_flex()
                    .id("full-place-back")
                    .debug_selector(|| "full-place-back".into())
                    .min_w(px(48.))
                    .pl_0p5()
                    .pr_1()
                    .py_0p5()
                    .gap(px(7.))
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .child(
                        Icon::new(IconName::ChevronLeft)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .child(back.render_agent(cx))
                    .child(
                        div().min_w_0().child(
                            Label::new(thread_title)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                    )
                    .tooltip(move |_, cx| {
                        Tooltip::for_action_in("Back to Thread", &menu::Cancel, &focus, cx)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.leave_full_place(cx);
                    })),
            )
            .child(Label::new("/").size(LabelSize::Small).color(Color::Muted))
            .child(
                h_flex()
                    .debug_selector(|| "full-place-name".into())
                    .flex_1()
                    .min_w(px(48.))
                    .px_1()
                    .gap_1p5()
                    .child(icon)
                    .child(
                        div()
                            .min_w_0()
                            .child(Label::new(title).size(LabelSize::Small).truncate()),
                    )
                    .children(folder.map(|folder| {
                        div().flex_1().min_w_0().child(
                            Label::new(folder)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder)
                                .truncate(),
                        )
                    })),
            )
            .children(tools)
            .when(!has_column, |header| {
                header.child(
                    div().debug_selector(|| "full-place-details".into()).child(
                        IconButton::new("toggle-full-place-column", IconName::SquareMenu)
                            .icon_size(IconSize::Small)
                            .toggle_state(is_floating)
                            .tooltip(Tooltip::text(match tab {
                                PanelTab::Changes => "Changed Files",
                                PanelTab::Terminal => "Terminals",
                                PanelTab::File { .. } | PanelTab::Thread { .. } => "Files",
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.full_place.is_column_floating = !is_floating;
                                cx.notify();
                            })),
                    ),
                )
            })
    }

    fn name_of(&self, host: ThreadKey, tab: &PanelTab, cx: &App) -> Name {
        let drawer = match tab {
            PanelTab::Terminal => self
                .agent_view(host)
                .and_then(|view| view.read(cx).terminal_drawer()),
            _ => None,
        };
        if let Some(drawer) = drawer {
            let drawer = drawer.read(cx);
            return Name {
                icon: render_agent_avatar(
                    Icon::new(IconName::Terminal).color(Color::Muted),
                    drawer.is_active_running(cx),
                    IconSize::Small,
                    cx,
                )
                .into_any_element(),
                title: drawer.active_name(cx),
                folder: None,
            };
        }
        let label = self.panel_tab_label(tab, cx);
        // From the thread's folder, as the explorer beside it shows it.
        let folder = tab.file_place().and_then(|(machine, path)| {
            let root = self
                .machines
                .read(cx)
                .projects(host.machine, cx)
                .filter(|_| machine == host.machine)
                .and_then(|store| store.read(cx).thread_folder(host.thread));
            let folder = path.parent()?;
            let folder = root
                .and_then(|root| folder.strip_prefix(root).ok())
                .unwrap_or(folder);
            let folder = folder.to_string_lossy().into_owned();
            (!folder.is_empty()).then(|| SharedString::from(folder))
        });
        Name {
            icon: label.icon,
            title: label.title,
            folder,
        }
    }
}

/// The header's ⋯ over a file: Show in Finder, on this Mac, and Copy Path.
fn render_path_menu(tab: &PanelTab) -> Option<AnyElement> {
    let (machine, path) = tab.file_place()?;
    Some(
        div()
            .debug_selector(|| "full-place-menu".into())
            .child(
                PopoverMenu::new("full-place-menu")
                    .trigger(
                        IconButton::new("full-place-menu-button", IconName::Ellipsis)
                            .icon_size(IconSize::Small),
                    )
                    .anchor(gpui::Anchor::TopRight)
                    .menu(move |window, cx| {
                        let choices = crate::open_in_editor::Choices::of(machine, cx);
                        let path = path.clone();
                        Some(ContextMenu::build(window, cx, move |menu, _, cx| {
                            choices.add_path_items(menu, &path, cx)
                        }))
                    }),
            )
            .into_any_element(),
    )
}
