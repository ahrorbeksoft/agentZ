//! A pane's own tabs (`design/small-and-wide`, topic 23 B): with Tabs in Panes on, every pane
//! has a bar of what shares its place, drawn as the tabbed panel's, and the workspace has none
//! at its top. A tab is held as a pane is (`places.rs`).

use agentz_protocol::layout::{NavDirection, PaneId};
use agentz_protocol::spaces::{Pane, Tab};
use gpui::{AnyElement, App, ClickEvent, Context, ScrollHandle, Window};
use ui::{Tooltip, prelude::*};

use super::pane_views::PaneView;
use super::places::{DraggedPane, PaneTarget};
use super::tabs::render_insertion_line;
use super::{NewTab, PaneKey, RenameTarget, SpacesView, SplitRight, TabKey};
use crate::followed_tab::FollowedTab;
use crate::sidebar::status_color;
use crate::tab_line::{LineTab, TabLine};

/// A pane's tab bar: how far it's scrolled, and its shown tab, kept in view.
#[derive(Default)]
pub(super) struct PaneTabBar {
    scroll: ScrollHandle,
    followed: FollowedTab<PaneId>,
}

impl SpacesView {
    /// Whether the panes at `place` show as tabs: with the setting on, or while several share
    /// it, on a phone too.
    pub(super) fn has_own_tabs(&self, tab: &Tab, place: PaneId, cx: &App) -> bool {
        self.tabs_in_panes(cx) || tab.sharing(place).count() > 1
    }

    /// Before a tab's panes are drawn: a bar for each place, with its shown tab in view.
    pub(super) fn follow_pane_tabs(&mut self, tab_key: TabKey, tab: &Tab) {
        let machine = tab_key.machine;
        for place in tab.root.pane_ids() {
            let shown = self.shown_in(machine, tab, place);
            let index = tab.sharing(place).position(|pane| pane.id == shown);
            let bar = self
                .pane_tab_bars
                .entry(PaneKey {
                    machine,
                    pane: place,
                })
                .or_default();
            bar.followed
                .follow(&bar.scroll, shown, index.unwrap_or_default());
        }
    }

    /// What a pane's tab is called: a name the user gave it wins.
    pub(super) fn pane_tab_title(&self, key: PaneKey, pane: &Pane, cx: &App) -> SharedString {
        match &pane.name {
            Some(name) => name.clone().into(),
            None => self.pane_title(key, pane, Color::Muted, cx).title,
        }
    }

    /// The bar over a pane, with where its tabs are and how many. `shown` is the pane that
    /// shows, with its view.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_pane_tabs(
        &self,
        tab_key: TabKey,
        tab: &Tab,
        place: PaneId,
        shown: PaneKey,
        view: &Option<PaneView>,
        is_zoomed: bool,
        cx: &mut Context<Self>,
    ) -> (AnyElement, (ScrollHandle, usize)) {
        let machine = tab_key.machine;
        let scroll = self
            .pane_tab_bars
            .get(&PaneKey {
                machine,
                pane: place,
            })
            .map(|bar| bar.scroll.clone())
            .unwrap_or_default();
        let tabs: Vec<LineTab> = tab
            .sharing(place)
            .map(|pane| {
                let key = PaneKey {
                    machine,
                    pane: pane.id,
                };
                self.render_pane_tab(key, pane, key == shown, is_zoomed, cx)
            })
            .collect();
        let count = tabs.len();
        // With no bar at the top, the workspaces' menu is in the first pane's.
        let menu = (self.has_menu_in_panes()
            && (is_zoomed || self.is_phone || tab.root.first_pane() == place))
            .then(|| self.active_space)
            .flatten()
            .and_then(|key| Some((key, self.space(key, cx)?)))
            .map(|(key, space)| self.render_workspace_menu(key, &space, cx));
        let has_others = tab.root.pane_ids().len() > 1;
        let buttons = h_flex()
            .gap_1()
            .children(self.render_pane_tools(view, false, cx))
            .child(
                div()
                    .debug_selector(|| format!("pane-new-tab-{}", place.0))
                    .child(
                        IconButton::new(shown.element_id("pane-new-tab"), IconName::Plus)
                            .icon_size(IconSize::Small)
                            .tooltip(|_, cx| Tooltip::for_action("New Tab", &NewTab, cx))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.new_tab_beside(shown, window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| format!("pane-split-right-{}", shown.pane.0))
                    .child(
                        IconButton::new(shown.element_id("pane-split-right"), IconName::Split)
                            .icon_size(IconSize::Small)
                            .tooltip(|_, cx| Tooltip::for_action("Split Right", &SplitRight, cx))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.split(shown, NavDirection::Right, window, cx)
                            })),
                    ),
            )
            .when(has_others, |buttons| {
                buttons.child(self.render_zoom_button(shown, is_zoomed, cx))
            });
        let insertion = match self.target {
            Some(PaneTarget::With(target, index)) if target == shown.pane && index < count => {
                Some(render_insertion_line(
                    &scroll,
                    self.pane_bounds
                        .borrow()
                        .get(&place)
                        .map(|drawn| drawn.bounds),
                    index,
                    cx,
                ))
            }
            _ => None,
        };
        let bar = div()
            .debug_selector(|| format!("pane-tabs-{}", place.0))
            .relative()
            .flex_none()
            .child(
                TabLine::new(shown.element_id("pane-tabs"), &scroll, tabs)
                    .start(menu)
                    .end(buttons),
            )
            .children(insertion)
            .into_any_element();
        (bar, (scroll, count))
    }

    fn render_pane_tab(
        &self,
        key: PaneKey,
        pane: &Pane,
        is_selected: bool,
        is_zoomed: bool,
        cx: &mut Context<Self>,
    ) -> LineTab {
        let title = self.pane_tab_title(key, pane, cx);
        let shown = self.pane_title(key, pane, Color::Muted, cx);
        let state = self
            .pane_status(key.machine, pane, cx)
            .map(|status| status_color(status).color(cx));
        let rename =
            (self.renaming == Some(RenameTarget::Pane(key))).then(|| self.render_rename_input(cx));
        LineTab::new(
            key.element_id("pane-tab"),
            format!("pane-tab-{}", key.pane.0),
            shown.icon.into_icon(),
            title.clone(),
        )
        .state(state)
        .subthread(shown.subthread)
        .rename(rename)
        .toggle_state(is_selected)
        .on_close(cx.listener(move |this, _, window, cx| this.close_pane(key, window, cx)))
        .tooltip(Tooltip::text(title))
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            if event.click_count() == 2 {
                this.rename_pane(key, window, cx);
            } else {
                this.focus_pane(key, window, cx);
            }
        }))
        .on_drag(DraggedPane(key), |dragged, _, _, cx| cx.new(|_| *dragged))
        .menu(self.pane_menu(key, pane, is_zoomed, cx))
    }

    /// An empty tab after `pane`, among those where it is.
    fn new_tab_beside(&mut self, pane: PaneKey, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.place_after(pane.machine, pane.pane, cx);
        self.open_at(pane.machine, &super::PaneItem::Empty, at, window, cx);
    }
}
