//! Drawing the thread's area, and what has the thread's place there while the side panel is
//! closed: the header a subthread has (the project, the thread, which goes back, and what's open), its contents,
//! and the column with the way back over its own list, as wide as the thread's panel. While
//! something fades in, what it replaces is drawn under it.

use gpui::{AnyElement, App, ClickEvent, Context, DragMoveEvent, MouseButton, Window};
use ui::{Tooltip, prelude::*};

use super::super::panel_sizes::MIN_CONVERSATION_BESIDE_PANEL;
use super::super::{Shell, ThreadView};
use super::{KEY_CONTEXT, Shown};
use crate::agent_view::header::{
    MAX_THREAD_CRUMB_WIDTH, MIN_THREAD_CRUMB_WIDTH, render_crumb_slash, render_home_crumb,
    render_thread_crumb,
};
use crate::agent_view::{RESIZE_EDGE_SIZE, TOOLBAR_HEIGHT};
use crate::back_line::render_back_line;
use crate::machines::{ProjectKey, ThreadKey};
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
    /// The thread's area, `width` wide: the active thread, or what has its place.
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
            PanelTab::Own | PanelTab::Thread { .. } => None,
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
                this.key_context(KEY_CONTEXT)
                    .track_focus(&self.panel_focus)
                    .on_action(cx.listener(Self::escape_full_place))
            })
            .on_drag_move(cx.listener(Self::drag_column_edge))
            .child(self.render_place_header(host, tab, width, has_column, cx))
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
            PanelTab::Own | PanelTab::Thread { .. } => None,
        };
        v_flex()
            .debug_selector(|| "full-place-column".into())
            .pt_1()
            .child(
                render_back_line(host, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.leave_full_place(cx))),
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

    /// The breadcrumb a subthread has: the project, the thread, which goes back, then what's
    /// open, and at the right what acts on it. Over a subthread's things its parent is before
    /// it, as in its own header.
    fn render_place_header(
        &mut self,
        host: ThreadKey,
        tab: &PanelTab,
        width: Pixels,
        has_column: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let title_of = |key: ThreadKey, cx: &App| {
            let store = self.machines.read(cx).projects(key.machine, cx)?;
            let title = store.read(cx).thread(key.thread)?.title.clone();
            Some(SharedString::from(title))
        };
        let thread_title = title_of(host, cx).unwrap_or_else(|| "Thread".into());
        let parent = self
            .parent_of(host, cx)
            .and_then(|parent| Some((parent, title_of(parent, cx)?)));
        // The project is the parent's, as in a subthread's own header.
        let top = parent.as_ref().map_or(host, |(parent, _)| *parent);
        let shell = cx.entity().downgrade();
        let store = self.machines.read(cx).projects(top.machine, cx);
        let home = store.and_then(|store| {
            let new_thread = move |project, window: &mut Window, cx: &mut App| {
                let project = ProjectKey {
                    machine: top.machine,
                    project,
                };
                shell
                    .update(cx, |this, cx| this.start_draft(project, None, window, cx))
                    .ok();
            };
            render_home_crumb(&store, top.thread, width, new_thread, cx)
        });
        let parent = parent.map(|(parent, title)| {
            render_thread_crumb("full-place-parent", None, title, cx)
                .min_w(MIN_THREAD_CRUMB_WIDTH)
                .max_w(MAX_THREAD_CRUMB_WIDTH)
                .tooltip(Tooltip::text("Open Parent Thread"))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.open_thread(parent, window, cx)),
                )
        });
        let Name {
            icon,
            title,
            folder,
        } = self.name_of(host, tab, cx);
        let tools = match tab {
            PanelTab::File { .. } => self
                .file_viewer_of(host, tab)
                .cloned()
                .map(|viewer| viewer.update(cx, |viewer, cx| viewer.render_tools(false, cx))),
            PanelTab::Terminal => self
                .agent_view(host)
                .and_then(|view| view.read(cx).terminal_drawer())
                .map(|drawer| drawer.update(cx, |drawer, cx| drawer.render_menu(cx))),
            PanelTab::Own | PanelTab::Changes | PanelTab::Thread { .. } => None,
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
            .children(home)
            .when_some(parent, |header, parent| {
                header.child(parent).child(render_crumb_slash())
            })
            .child(
                render_thread_crumb("full-place-back", None, thread_title, cx)
                    .min_w(MIN_THREAD_CRUMB_WIDTH)
                    .max_w(MAX_THREAD_CRUMB_WIDTH)
                    .tooltip(move |_, cx| {
                        Tooltip::for_action_in("Back to Thread", &menu::Cancel, &focus, cx)
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.leave_full_place(cx))),
            )
            .child(render_crumb_slash())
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
                                PanelTab::Own | PanelTab::File { .. } | PanelTab::Thread { .. } => {
                                    "Files"
                                }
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
                    cx.theme().colors().title_bar_background,
                )
                .into_any_element(),
                title: drawer.active_name(cx),
                folder: None,
            };
        }
        // A picture's viewer may show another of the thread's.
        if let Some(viewer) = self.file_viewer_of(host, tab) {
            let viewer = viewer.read(cx);
            return Name {
                icon: viewer
                    .shown_icon(cx)
                    .size(IconSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
                title: viewer.shown_name(),
                folder: viewer.shown_folder(cx),
            };
        }
        let label = self.panel_tab_label(tab, cx);
        Name {
            icon: label
                .icon
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element(),
            title: label.title,
            folder: None,
        }
    }
}
