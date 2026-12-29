use std::rc::Rc;

use crate::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, StyleRefinement, Window,
};

/// Makes everything in `child` that can be clicked, and every text field, a stop of its own
/// Tab order, which [`Window::focus_next_in_scope`] goes round: a dialog's or a page's
/// controls need nothing each. The one the keyboard is on takes `focus_style`, and Enter or
/// Space clicks it. Pressing one with the mouse leaves the focus where it is.
///
/// Elements drawn over it with [`crate::deferred`], as menus are, aren't part of it.
pub fn tab_scope(focus_style: StyleRefinement, child: impl IntoElement) -> TabScope {
    TabScope {
        focus_style: Rc::new(focus_style),
        child: child.into_any_element(),
    }
}

/// See [`tab_scope`].
pub struct TabScope {
    focus_style: Rc<StyleRefinement>,
    child: AnyElement,
}

impl Element for TabScope {
    type RequestLayoutState = ();
    type PrepaintState = ();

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
    ) -> (LayoutId, ()) {
        let layout_id = window.with_tab_scope(Some(self.focus_style.clone()), |window| {
            self.child.request_layout(window, cx)
        });
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // A list lays its rows out here.
        window.with_tab_scope(Some(self.focus_style.clone()), |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.next_frame.tab_stops.begin_scope();
        self.child.paint(window, cx);
        window.next_frame.tab_stops.end_scope();
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use crate::{
        Context, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, Render, ScrollHandle,
        TestAppContext, VisualTestContext, Window, deferred, div, prelude::*, px, tab_scope,
    };

    struct Page {
        root: FocusHandle,
        behind: FocusHandle,
        scroll: ScrollHandle,
        clicks: Rc<RefCell<Vec<&'static str>>>,
    }

    impl Page {
        fn button(&self, name: &'static str) -> crate::Stateful<crate::Div> {
            let clicks = self.clicks.clone();
            div()
                .id(name)
                .debug_selector(move || name.into())
                .h(px(20.))
                .flex_none()
                .on_click(move |_, _, _| clicks.borrow_mut().push(name))
        }
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(div().track_focus(&self.behind).child(self.button("behind")))
                .child(tab_scope(
                    crate::StyleRefinement::default(),
                    div()
                        .track_focus(&self.root)
                        .flex()
                        .flex_col()
                        .child(self.button("first"))
                        .child(self.button("skipped").skip_tab_scope())
                        .child(deferred(self.button("menu")))
                        .child(
                            div()
                                .id("scroll")
                                .h(px(30.))
                                .flex()
                                .flex_col()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .child(self.button("second"))
                                .child(div().h(px(100.)).flex_none())
                                .child(self.button("third")),
                        ),
                ))
        }
    }

    fn press(key: &'static str, cx: &mut VisualTestContext) {
        let keystroke = Keystroke::parse(key).expect("a key");
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(KeyUpEvent { keystroke });
    }

    /// Tab stays among the scope's controls, skips a menu's and those that ask to be skipped,
    /// scrolls to the one it reaches, and Enter clicks it. A press with the mouse doesn't take
    /// the focus.
    #[crate::test]
    fn goes_round_what_can_be_clicked(cx: &mut TestAppContext) {
        let clicks = Rc::new(RefCell::new(Vec::new()));
        let (page, cx) = cx.add_window_view(|window, cx| {
            let root = cx.focus_handle();
            window.focus(&root, cx);
            Page {
                root,
                behind: cx.focus_handle(),
                scroll: ScrollHandle::new(),
                clicks: clicks.clone(),
            }
        });
        for _ in 0..4 {
            cx.update(|window, cx| window.focus_next_in_scope(true, cx));
            press("enter", cx);
        }
        assert_eq!(*clicks.borrow(), ["first", "second", "third", "first"]);
        cx.update(|window, cx| window.focus_next_in_scope(false, cx));
        press("space", cx);
        assert_eq!(clicks.borrow().last(), Some(&"third"));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let offset = page.read_with(cx, |page, _| page.scroll.offset().y);
        assert_eq!(offset, px(-110.), "the third is scrolled into view");

        let root = page.read_with(cx, |page, _| page.root.clone());
        cx.update(|window, cx| window.focus(&root, cx));
        cx.run_until_parked();
        let first = cx.debug_bounds("first").expect("the button");
        cx.simulate_click(first.center(), Modifiers::none());
        assert_eq!(clicks.borrow().last(), Some(&"first"));
        cx.update(|window, _| assert!(root.is_focused(window)));

        let behind = page.read_with(cx, |page, _| page.behind.clone());
        cx.update(|window, cx| window.focus(&behind, cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.focus_next_in_scope(true, cx));
        cx.update(|window, _| assert!(behind.is_focused(window)));
    }
}
