//! The mouse in the terminal, as Zed's `Terminal` handles it: selecting, links opened with Cmd
//! (Ctrl) or a plain click, the wheel, and reports to a program that takes the mouse.

use agentz_protocol::terminal::{
    TerminalModes, TerminalScroll, TerminalSelectionKind, TerminalSelectionUpdate,
};
use gpui::{
    App, Bounds, Context, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollEvent, TouchPhase, Window, px,
};

use super::TerminalView;
use crate::terminal_element::{self, HoveredLink};
use crate::terminal_mouse::{
    SelectionSide, alt_scroll, grid_point, grid_point_and_side, mouse_button_report,
    mouse_moved_report, scroll_report,
};

/// How far the pointer moves before a press becomes a selection, as gpui's `div` drags.
const SELECTION_DRAG_THRESHOLD: f64 = 2.0;

impl TerminalView {
    fn display_offset(&self, cx: &App) -> usize {
        self.terminal
            .read(cx)
            .frame()
            .map_or(0, |frame| frame.display_offset as usize)
    }

    /// Whether mouse events go to the program: it asked for them, and shift isn't held to
    /// select instead.
    pub(crate) fn mouse_mode(&self, shift: bool, cx: &App) -> bool {
        self.modes(cx).intersects(TerminalModes::MOUSE_MODE) && !shift
    }

    fn point_and_side(
        &self,
        position: Point<Pixels>,
        cx: &App,
    ) -> Option<(agentz_protocol::terminal::TerminalPoint, SelectionSide)> {
        let bounds = self.grid?.mouse_bounds();
        Some(grid_point_and_side(
            position - bounds.bounds.origin,
            bounds,
            self.display_offset(cx),
        ))
    }

    fn point(
        &self,
        position: Point<Pixels>,
        cx: &App,
    ) -> Option<agentz_protocol::terminal::TerminalPoint> {
        let bounds = self.grid?.mouse_bounds();
        Some(grid_point(
            position - bounds.bounds.origin,
            bounds,
            self.display_offset(cx),
        ))
    }

    fn update_selection(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some((point, side)) = self.point_and_side(position, cx) {
            self.terminal.update(cx, |terminal, cx| {
                terminal.select(
                    Some(TerminalSelectionUpdate {
                        point,
                        right_half: side == SelectionSide::Right,
                        start: None,
                    }),
                    cx,
                )
            });
        }
    }

    pub(crate) fn selection_started(&self) -> bool {
        self.selecting
    }

    pub(crate) fn hovered_link(&self) -> Option<&HoveredLink> {
        self.hovered_link.as_ref()
    }

    /// The link at a position in the window, if the grid is drawn there.
    pub(super) fn link_at(&self, position: Point<Pixels>, cx: &App) -> Option<HoveredLink> {
        if !self.grid?.bounds.bounds.contains(&position) {
            return None;
        }
        let point = self.point(position, cx)?;
        let row = u16::try_from(point.line + self.display_offset(cx) as i32).ok()?;
        terminal_element::link_at(self.terminal.read(cx).frame()?, row, point.column)
    }

    /// Zed's `schedule_find_hyperlink`: a link shows under the mouse while Cmd (Ctrl) is held,
    /// and not while selecting.
    fn hover_link(
        &mut self,
        modifiers: Modifiers,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let link = (modifiers.secondary(cx) && !self.selecting)
            .then(|| self.link_at(position, cx))
            .flatten();
        self.link_position = link.is_some().then_some(position);
        if self.hovered_link != link {
            self.hovered_link = link;
            cx.notify();
        }
    }

    pub(crate) fn modifiers_changed(
        &mut self,
        modifiers: Modifiers,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.hover_link(modifiers, window.mouse_position(), cx);
    }

    pub(crate) fn leave_link(&mut self, cx: &mut Context<Self>) {
        self.link_position = None;
        if self.hovered_link.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn mouse_down(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        // As Zed's `open_links_in_mouse_mode`, on by default, also while the program takes the
        // mouse: the press isn't reported to it.
        if event.button == MouseButton::Left && event.modifiers.secondary(cx) {
            self.mouse_down_link = self.link_at(event.position, cx);
            if self.mouse_down_link.is_some() {
                return;
            }
        }
        if self.mouse_mode(event.modifiers.shift, cx) {
            let Some(point) = self.point(event.position, cx) else {
                return;
            };
            let modes = self.modes(cx);
            if let Some(bytes) =
                mouse_button_report(point, event.button, event.modifiers, true, modes)
            {
                self.write(bytes, cx);
            }
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        self.mouse_down_position = Some(event.position);
        let Some((point, side)) = self.point_and_side(event.position, cx) else {
            return;
        };
        let kind = match event.click_count {
            0 => return,
            1 => TerminalSelectionKind::Simple,
            2 => TerminalSelectionKind::Semantic,
            3 => TerminalSelectionKind::Lines,
            _ => return,
        };
        let has_selection = self.terminal.read(cx).has_selection();
        if kind == TerminalSelectionKind::Simple && event.modifiers.shift && has_selection {
            // Shift+click extends the existing selection to this point.
            self.update_selection(event.position, cx);
            return;
        }
        self.terminal.update(cx, |terminal, cx| {
            terminal.select(
                Some(TerminalSelectionUpdate {
                    point,
                    right_half: side == SelectionSide::Right,
                    start: Some(kind),
                }),
                cx,
            )
        });
    }

    pub(crate) fn mouse_drag(
        &mut self,
        event: &MouseMoveEvent,
        region: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.mouse_mode(event.modifiers.shift, cx) {
            return;
        }
        let on_pressed_link = self
            .mouse_down_link
            .as_ref()
            .map(|link| self.link_at(event.position, cx).as_ref() == Some(link));
        match on_pressed_link {
            Some(true) => return,
            Some(false) => self.mouse_down_link = None,
            None => {}
        }
        // Ignore tiny pointer movements so that a click that jitters by a
        // pixel or two (e.g. the window-focusing click) does not begin a
        // selection.
        if !self.selecting
            && let Some(mouse_down_position) = self.mouse_down_position
            && (event.position - mouse_down_position).magnitude() <= SELECTION_DRAG_THRESHOLD
        {
            return;
        }
        self.selecting = true;
        self.update_selection(event.position, cx);

        // Doesn't make sense to scroll the alt screen
        if !self.modes(cx).contains(TerminalModes::ALT_SCREEN)
            && let Some(lines) = self.drag_line_delta(event, region)
        {
            self.terminal.update(cx, |terminal, cx| {
                terminal.scroll(TerminalScroll::Lines(lines), cx)
            });
        }
    }

    fn drag_line_delta(&self, event: &MouseMoveEvent, region: Bounds<Pixels>) -> Option<i32> {
        let line_height = self.grid?.bounds.line_height;
        let top = region.origin.y;
        let bottom = region.bottom_left().y;
        let scroll_lines = if event.position.y < top {
            let scroll_delta = (top - event.position.y).pow(1.1);
            (scroll_delta / line_height).ceil() as i32
        } else if event.position.y > bottom {
            let scroll_delta = -((event.position.y - bottom).pow(1.1));
            (scroll_delta / line_height).floor() as i32
        } else {
            return None;
        };
        Some(scroll_lines.clamp(-3, 3))
    }

    pub(crate) fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.mouse_mode(event.modifiers.shift, cx) {
            self.hover_link(event.modifiers, event.position, cx);
            return;
        }
        // The program never saw the press on a link, so it sees none of that click.
        if self.mouse_down_link.is_some() {
            return;
        }
        let Some((point, side)) = self.point_and_side(event.position, cx) else {
            return;
        };
        if self.last_mouse == Some((point, side)) {
            return;
        }
        self.last_mouse = Some((point, side));
        let modes = self.modes(cx);
        if let Some(bytes) = mouse_moved_report(point, event.pressed_button, event.modifiers, modes)
        {
            self.write(bytes, cx);
        }
    }

    pub(crate) fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let mouse_mode = self.mouse_mode(event.modifiers.shift, cx);
        if let Some(pressed) = self.mouse_down_link.take() {
            let on_link = self.link_at(event.position, cx).as_ref() == Some(&pressed);
            if on_link {
                cx.open_url(&pressed.url);
            }
            if on_link || mouse_mode {
                self.end_click();
                return;
            }
        }
        if mouse_mode {
            if let Some(point) = self.point(event.position, cx) {
                let modes = self.modes(cx);
                if let Some(bytes) =
                    mouse_button_report(point, event.button, event.modifiers, false, modes)
                {
                    self.write(bytes, cx);
                }
            }
        } else if event.button == MouseButton::Left
            && !self.selecting
            && let Some(link) = self.link_at(event.position, cx)
            && (link.explicit || event.modifiers.secondary(cx))
        {
            // Zed opens a link the program set with a plain click.
            cx.open_url(&link.url);
        }
        self.end_click();
    }

    fn end_click(&mut self) {
        self.selecting = false;
        self.last_mouse = None;
        self.mouse_down_position = None;
    }

    pub(crate) fn scroll_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(grid) = self.grid else {
            return;
        };
        let line_height = grid.bounds.line_height;
        let lines = match event.touch_phase {
            TouchPhase::Started => {
                self.scroll_px = px(0.);
                return;
            }
            TouchPhase::Moved => {
                let old_offset = (self.scroll_px / line_height) as i32;
                self.scroll_px += event.delta.pixel_delta(line_height).y;
                let new_offset = (self.scroll_px / line_height) as i32;
                // Whenever we hit the edges, reset our stored scroll to 0
                // so we can respond to changes in direction quickly
                self.scroll_px %= grid.bounds.height();
                new_offset - old_offset
            }
            TouchPhase::Ended | TouchPhase::Cancelled => return,
        };
        if lines == 0 {
            return;
        }
        // What it scrolls comes back from the machine later; a fling goes on only while its
        // steps ask for a frame.
        cx.notify();
        let modes = self.modes(cx);
        if self.mouse_mode(event.shift, cx) {
            let Some(point) = self.point(event.position, cx) else {
                return;
            };
            if let Some(reports) = scroll_report(point, lines, event, modes) {
                self.write(reports.flatten().collect(), cx);
            }
        } else if modes.contains(TerminalModes(
            TerminalModes::ALT_SCREEN.0 | TerminalModes::ALTERNATE_SCROLL.0,
        )) && !event.shift
        {
            self.write(alt_scroll(lines), cx);
        } else {
            self.terminal.update(cx, |terminal, cx| {
                terminal.scroll(TerminalScroll::Lines(lines), cx)
            });
        }
    }
}
