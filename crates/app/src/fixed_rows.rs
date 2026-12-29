//! Rows inside something that scrolls, of which only those in view are made, so a list of
//! thousands costs no more than what's seen of it: rows of one height ([`fixed_rows`]), and
//! ones whose height was measured before ([`known_row`]). Unlike `uniform_list` they don't
//! scroll by themselves: they're as tall as all the rows and go in a card with other things.

use std::ops::Range;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement as _, LayoutId, ParentElement as _, Pixels, Style, Styled as _,
    Window, point, px, relative, size,
};
use ui::v_flex;

/// Whether a test measures what making every row takes.
fn makes_all() -> bool {
    #[cfg(test)]
    return !crate::view_part::IS_ON.get();
    #[cfg(not(test))]
    false
}

type RenderRow = Box<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;

/// `count` rows of `row_height`, each made by `render_row` while it's in view.
pub(crate) fn fixed_rows(
    count: usize,
    row_height: Pixels,
    render_row: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
) -> FixedRows {
    FixedRows {
        count,
        row_height,
        render_row: Box::new(render_row),
    }
}

/// A row that was `height` tall when it was last drawn, made while it's in view. `on_height`
/// hears the height it has then, if it's another.
pub(crate) fn known_row(
    height: Pixels,
    render: impl FnOnce(&mut Window, &mut App) -> AnyElement + 'static,
    on_height: impl FnOnce(Pixels, &mut App) + 'static,
) -> KnownRow {
    KnownRow {
        height,
        render: Some(Box::new(render)),
        on_height: Some(Box::new(on_height)),
    }
}

pub(crate) struct KnownRow {
    height: Pixels,
    render: Option<Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>>,
    on_height: Option<Box<dyn FnOnce(Pixels, &mut App)>>,
}

impl Element for KnownRow {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = self.height.into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if !window.content_mask().bounds.intersects(&bounds) && !makes_all() {
            return None;
        }
        // In a column, for the row to be as wide as it would be among the others.
        let row = self.render.take()?(window, cx);
        let mut row = v_flex().w_full().child(row).into_any_element();
        let space = size(
            AvailableSpace::Definite(bounds.size.width),
            AvailableSpace::MinContent,
        );
        let height = row.layout_as_root(space, window, cx).height;
        if (height - self.height).abs() >= px(0.5)
            && let Some(on_height) = self.on_height.take()
        {
            on_height(height, cx);
        }
        row.prepaint_at(bounds.origin, window, cx);
        Some(row)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _layout: &mut Self::RequestLayoutState,
        row: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(row) = row {
            row.paint(window, cx);
        }
    }
}

pub(crate) struct FixedRows {
    count: usize,
    row_height: Pixels,
    render_row: RenderRow,
}

/// The rows from `top` to `bottom`, measured from the first row's top.
fn rows_between(top: Pixels, bottom: Pixels, row_height: Pixels, count: usize) -> Range<usize> {
    if row_height <= px(0.) || bottom <= top {
        return 0..0;
    }
    let first = (top.max(px(0.)) / row_height).floor() as usize;
    let last = (bottom.max(px(0.)) / row_height).ceil() as usize;
    first.min(count)..last.min(count)
}

impl Element for FixedRows {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = (self.row_height * self.count as f32).into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let mask = window.content_mask().bounds;
        let rows = if makes_all() {
            0..self.count
        } else {
            rows_between(
                mask.top() - bounds.top(),
                mask.bottom() - bounds.top(),
                self.row_height,
                self.count,
            )
        };
        let space = size(
            AvailableSpace::Definite(bounds.size.width),
            AvailableSpace::Definite(self.row_height),
        );
        rows.map(|row| {
            let mut element = (self.render_row)(row, window, cx);
            let origin = bounds.origin + point(px(0.), self.row_height * row as f32);
            element.prepaint_as_root(origin, space, window, cx);
            element
        })
        .collect()
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _layout: &mut Self::RequestLayoutState,
        rows: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        for row in rows {
            row.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_rows_in_view_are_made() {
        let rows = |top: f32, bottom: f32| rows_between(px(top), px(bottom), px(22.), 100);
        assert_eq!(rows(0., 44.), 0..2);
        assert_eq!(rows(-300., 45.), 0..3);
        assert_eq!(rows(33., 60.), 1..3);
        assert_eq!(rows(2_190., 4_000.), 99..100);
        assert_eq!(rows(-90., -10.), 0..0);
        assert_eq!(rows(5_000., 6_000.), 100..100);
    }
}
