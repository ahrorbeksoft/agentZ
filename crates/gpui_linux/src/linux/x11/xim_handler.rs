use std::default::Default;

use gpui::PlatformInputHandler;
use x11rb::protocol::{Event, xproto};
use xim::{AHashMap, AttributeName, Client, ClientError, ClientHandler, InputStyle};

pub enum XimCallbackEvent {
    XimXEvent(x11rb::protocol::Event),
    XimPreeditEvent(xproto::Window, String),
    XimCommitEvent(xproto::Window, String),
}

pub struct XimHandler {
    pub im_id: u16,
    pub ic_id: u16,
    pub connected: bool,
    pub window: xproto::Window,
    pub last_callback_event: Option<XimCallbackEvent>,
}

impl XimHandler {
    pub fn new() -> Self {
        Self {
            im_id: Default::default(),
            ic_id: Default::default(),
            connected: false,
            window: Default::default(),
            last_callback_event: None,
        }
    }
}

impl<C: Client<XEvent = xproto::KeyPressEvent>> ClientHandler<C> for XimHandler {
    fn handle_connect(&mut self, client: &mut C) -> Result<(), ClientError> {
        client.open("C")
    }

    fn handle_open(&mut self, client: &mut C, input_method_id: u16) -> Result<(), ClientError> {
        self.im_id = input_method_id;

        client.get_im_values(input_method_id, &[AttributeName::QueryInputStyle])
    }

    fn handle_get_im_values(
        &mut self,
        client: &mut C,
        input_method_id: u16,
        _attributes: AHashMap<AttributeName, Vec<u8>>,
    ) -> Result<(), ClientError> {
        let ic_attributes = client
            .build_ic_attributes()
            .push(AttributeName::InputStyle, InputStyle::PREEDIT_CALLBACKS)
            .push(AttributeName::ClientWindow, self.window)
            .push(AttributeName::FocusWindow, self.window)
            .build();
        client.create_ic(input_method_id, ic_attributes)
    }

    fn handle_create_ic(
        &mut self,
        _client: &mut C,
        _input_method_id: u16,
        input_context_id: u16,
    ) -> Result<(), ClientError> {
        self.connected = true;
        self.ic_id = input_context_id;
        Ok(())
    }

    fn handle_commit(
        &mut self,
        _client: &mut C,
        _input_method_id: u16,
        _input_context_id: u16,
        text: &str,
    ) -> Result<(), ClientError> {
        self.last_callback_event = Some(XimCallbackEvent::XimCommitEvent(
            self.window,
            String::from(text),
        ));
        Ok(())
    }

    fn handle_forward_event(
        &mut self,
        _client: &mut C,
        _input_method_id: u16,
        _input_context_id: u16,
        _flag: xim::ForwardEventFlag,
        xev: C::XEvent,
    ) -> Result<(), ClientError> {
        match xev.response_type {
            x11rb::protocol::xproto::KEY_PRESS_EVENT => {
                self.last_callback_event = Some(XimCallbackEvent::XimXEvent(Event::KeyPress(xev)));
            }
            x11rb::protocol::xproto::KEY_RELEASE_EVENT => {
                self.last_callback_event =
                    Some(XimCallbackEvent::XimXEvent(Event::KeyRelease(xev)));
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_close(&mut self, client: &mut C, _input_method_id: u16) -> Result<(), ClientError> {
        client.disconnect()
    }

    fn handle_preedit_draw(
        &mut self,
        _client: &mut C,
        _input_method_id: u16,
        _input_context_id: u16,
        _caret: i32,
        _chg_first: i32,
        _chg_len: i32,
        _status: xim::PreeditDrawStatus,
        preedit_string: &str,
        _feedbacks: Vec<xim::Feedback>,
    ) -> Result<(), ClientError> {
        // XIMReverse: 1, XIMPrimary: 8, XIMTertiary: 32: selected text
        // XIMUnderline: 2, XIMSecondary: 16: underlined text
        // XIMHighlight: 4: normal text
        // XIMVisibleToForward: 64, XIMVisibleToBackward: 128, XIMVisibleCenter: 256: text align position
        // XIMPrimary, XIMHighlight, XIMSecondary, XIMTertiary are not specified,
        // but interchangeable as above
        // Currently there's no way to support these.
        self.last_callback_event = Some(XimCallbackEvent::XimPreeditEvent(
            self.window,
            String::from(preedit_string),
        ));
        Ok(())
    }
}

/// Shows the text being composed. An empty preedit can arrive after a pointer press has ended the
/// composition, and the field may have a selection by then, which replacing with nothing would
/// delete: it empties the marked text only.
pub(super) fn show_preedit(handler: &mut PlatformInputHandler, text: &str) {
    if !text.is_empty() || handler.marked_text_range().is_some() {
        handler.replace_and_mark_text_in_range(None, text, None);
    }
}

#[cfg(test)]
mod tests {
    use super::show_preedit;
    use gpui::{
        App, Bounds, Empty, InputHandler, Pixels, PlatformInputHandler, Point, TestAppContext,
        UTF16Selection, Window,
    };
    use std::{cell::RefCell, ops::Range, rc::Rc};

    /// An ASCII field, so that bytes and UTF-16 units agree.
    #[derive(Clone, Debug, PartialEq)]
    struct Field {
        text: String,
        selected: Range<usize>,
        marked: Option<Range<usize>>,
    }

    #[derive(Debug, PartialEq)]
    enum Edit {
        Replace,
        ReplaceAndMark,
    }

    #[derive(Clone)]
    struct Handler {
        field: Rc<RefCell<Field>>,
        edits: Rc<RefCell<Vec<Edit>>>,
    }

    impl Handler {
        fn replace(&self, range: Option<Range<usize>>, text: &str, mark: bool) {
            let mut field = self.field.borrow_mut();
            let range = range
                .or(field.marked.take())
                .unwrap_or(field.selected.clone());
            field.text.replace_range(range.clone(), text);
            let end = range.start + text.len();
            field.selected = end..end;
            field.marked = (mark && !text.is_empty()).then_some(range.start..end);
        }
    }

    impl InputHandler for Handler {
        fn selected_text_range(
            &mut self,
            _: bool,
            _: &mut Window,
            _: &mut App,
        ) -> Option<UTF16Selection> {
            Some(UTF16Selection {
                range: self.field.borrow().selected.clone(),
                reversed: false,
            })
        }

        fn marked_text_range(&mut self, _: &mut Window, _: &mut App) -> Option<Range<usize>> {
            self.field.borrow().marked.clone()
        }

        fn text_for_range(
            &mut self,
            range: Range<usize>,
            _: &mut Option<Range<usize>>,
            _: &mut Window,
            _: &mut App,
        ) -> Option<String> {
            self.field.borrow().text.get(range).map(Into::into)
        }

        fn replace_text_in_range(
            &mut self,
            range: Option<Range<usize>>,
            text: &str,
            _: &mut Window,
            _: &mut App,
        ) {
            self.edits.borrow_mut().push(Edit::Replace);
            self.replace(range, text, false);
        }

        fn replace_and_mark_text_in_range(
            &mut self,
            range: Option<Range<usize>>,
            text: &str,
            _: Option<Range<usize>>,
            _: &mut Window,
            _: &mut App,
        ) {
            self.edits.borrow_mut().push(Edit::ReplaceAndMark);
            self.replace(range, text, true);
        }

        fn unmark_text(&mut self, _: &mut Window, _: &mut App) {
            self.field.borrow_mut().marked = None;
        }

        fn bounds_for_range(
            &mut self,
            _: Range<usize>,
            _: &mut Window,
            _: &mut App,
        ) -> Option<Bounds<Pixels>> {
            None
        }

        fn character_index_for_point(
            &mut self,
            _: Point<Pixels>,
            _: &mut Window,
            _: &mut App,
        ) -> Option<usize> {
            None
        }
    }

    fn handler(cx: &mut TestAppContext, field: Field) -> (PlatformInputHandler, Handler) {
        let handler = Handler {
            field: Rc::new(RefCell::new(field)),
            edits: Rc::default(),
        };
        let window = cx.add_window(|_, _| Empty);
        let cx = window
            .update(cx, |_, window, cx| window.to_async(cx))
            .unwrap();
        (
            PlatformInputHandler::new(cx, Box::new(handler.clone())),
            handler,
        )
    }

    fn composing() -> Field {
        Field {
            text: "kanaABCDE".into(),
            selected: 4..4,
            marked: Some(0..4),
        }
    }

    #[gpui::test]
    fn clearing_the_preedit_after_a_press_keeps_the_selection(cx: &mut TestAppContext) {
        let (mut platform, handler) = handler(cx, composing());
        // A shift-click while composing: the press unmarks, the click selects,
        // and then the input method's answer to the reset arrives.
        platform.unmark_text();
        handler.field.borrow_mut().selected = 4..9;
        show_preedit(&mut platform, "");
        let expected = Field {
            text: "kanaABCDE".into(),
            selected: 4..9,
            marked: None,
        };
        assert_eq!(*handler.field.borrow(), expected);
        assert_eq!(*handler.edits.borrow(), []);
    }

    /// Fields may report `replace_text_in_range` as an edit of the document,
    /// which cancelling a composition is not.
    #[gpui::test]
    fn clearing_the_preedit_removes_the_marked_text(cx: &mut TestAppContext) {
        let (mut platform, handler) = handler(cx, composing());
        show_preedit(&mut platform, "kan");
        assert_eq!(handler.field.borrow().marked, Some(0..3));
        show_preedit(&mut platform, "");
        let expected = Field {
            text: "ABCDE".into(),
            selected: 0..0,
            marked: None,
        };
        assert_eq!(*handler.field.borrow(), expected);
        assert_eq!(
            *handler.edits.borrow(),
            [Edit::ReplaceAndMark, Edit::ReplaceAndMark]
        );
    }
}
