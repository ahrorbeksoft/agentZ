//! Rows of one height inside something that scrolls, of which only those in view are made, so a
//! list of thousands costs no more than what's seen of it. Unlike `uniform_list` it doesn't
//! scroll by itself: it's as tall as all its rows and goes in a card with other things.

use std::ops::Range;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Style, Window, point, px, relative, size,
};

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
        let rows = rows_between(
            mask.top() - bounds.top(),
            mask.bottom() - bounds.top(),
            self.row_height,
            self.count,
        );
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
