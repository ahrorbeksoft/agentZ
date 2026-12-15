//! The CSS cursor keywords GPUI's cursor styles map to, kept apart so native tests can pin
//! the diagonal resize cursors against the platforms' mapping.

use gpui::CursorStyle;

pub(crate) fn css_cursor(style: CursorStyle) -> &'static str {
    match style {
        CursorStyle::Arrow => "default",
        CursorStyle::IBeam => "text",
        CursorStyle::Crosshair => "crosshair",
        CursorStyle::ClosedHand => "grabbing",
        CursorStyle::OpenHand => "grab",
        CursorStyle::PointingHand => "pointer",
        CursorStyle::ResizeLeft | CursorStyle::ResizeRight | CursorStyle::ResizeLeftRight => {
            "ew-resize"
        }
        CursorStyle::ResizeUp | CursorStyle::ResizeDown | CursorStyle::ResizeUpDown => "ns-resize",
        CursorStyle::ResizeUpLeftDownRight => "nwse-resize",
        CursorStyle::ResizeUpRightDownLeft => "nesw-resize",
        CursorStyle::ResizeColumn => "col-resize",
        CursorStyle::ResizeRow => "row-resize",
        CursorStyle::IBeamCursorForVerticalLayout => "vertical-text",
        CursorStyle::OperationNotAllowed => "not-allowed",
        CursorStyle::DragLink => "alias",
        CursorStyle::DragCopy => "copy",
        CursorStyle::ContextualMenu => "context-menu",
        CursorStyle::ZoomIn => "zoom-in",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagonal_resize_cursors_match_the_platforms() {
        assert_eq!(
            css_cursor(CursorStyle::ResizeUpLeftDownRight),
            "nwse-resize"
        );
        assert_eq!(
            css_cursor(CursorStyle::ResizeUpRightDownLeft),
            "nesw-resize"
        );
    }
}
