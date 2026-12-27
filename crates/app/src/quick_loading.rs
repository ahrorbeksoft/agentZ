//! What says that something loads (design/consistency, topic 9): an open ring that turns,
//! before gray words that end in …, blank for its first moment where most of it is there
//! within a frame or two, and "Loading…" only blinked before it. And ↻, what asks again
//! (Refresh, Retry, Reconnect, Check, Fetch, Restart), which turns while it does. What turns
//! is agentZ loading; an agent's work doesn't.

use std::time::Duration;

use gpui::{Animation, AnimationExt as _, AnyElement, ClickEvent};
use ui::{ButtonLike, CommonAnimationExt as _, Tooltip, prelude::*};

/// How long something loads before the app says so.
pub(crate) const LOADING_SHOWS_AFTER: Duration = Duration::from_millis(300);

/// `loading` in its place from the start, but drawn only once it has been there for
/// [`LOADING_SHOWS_AFTER`].
pub(crate) fn shown_once_slow(
    id: impl Into<ElementId>,
    selector: &'static str,
    loading: impl IntoElement,
) -> AnyElement {
    div()
        .child(loading)
        .with_animation(
            id,
            Animation::new(LOADING_SHOWS_AFTER),
            move |this, progress| {
                if progress < 1. {
                    this.invisible()
                } else {
                    this.debug_selector(move || selector.into())
                }
            },
        )
        .into_any_element()
}

/// The ring itself, for where no words follow it: 14 px, or 12 in a row of the agent panel.
pub(crate) fn loading_ring(size: IconSize) -> Icon {
    Icon::new(IconName::LoadCircle)
        .size(size)
        .color(Color::Muted)
        .with_rotate_animation(2)
}

/// "Reading the repository…" after its ring.
pub(crate) fn loading_line(words: impl Into<SharedString>) -> LoadingLine {
    LoadingLine {
        words: words.into(),
        label_size: LabelSize::Small,
        ring_size: IconSize::Small,
    }
}

#[derive(IntoElement)]
pub(crate) struct LoadingLine {
    words: SharedString,
    label_size: LabelSize,
    ring_size: IconSize,
}

impl LoadingLine {
    pub(crate) fn label_size(mut self, size: LabelSize) -> Self {
        self.label_size = size;
        self
    }

    /// In a row of the agent panel, whose icons beside words are smaller.
    pub(crate) fn in_panel(mut self) -> Self {
        self.ring_size = IconSize::XSmall;
        self
    }
}

impl RenderOnce for LoadingLine {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        h_flex()
            .min_w_0()
            .gap_1p5()
            .child(loading_ring(self.ring_size))
            .child(
                div().min_w_0().child(
                    Label::new(self.words)
                        .size(self.label_size)
                        .color(Color::Muted),
                ),
            )
    }
}

/// ↻ for a button with words, turning while what it asked for comes in.
pub(crate) fn ask_again_icon(size: IconSize, is_asking: bool) -> Icon {
    let icon = Icon::new(IconName::RotateCw).size(size).color(Color::Muted);
    if is_asking {
        icon.with_rotate_animation(2)
    } else {
        icon
    }
}

/// t3code's Refresh, ↻ alone: a 22 px button, Zed's default icon button, with the 14 px icon
/// (`design/usage-3` topic 3 B).
pub(crate) fn ask_again_button(
    id: impl Into<SharedString>,
    tooltip: impl Into<SharedString>,
    is_asking: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let id = id.into();
    div()
        .debug_selector({
            let id = id.clone();
            move || id.to_string()
        })
        .flex_none()
        .child(
            ButtonLike::new(id)
                .size(ButtonSize::Default)
                .width(ButtonSize::Default.rems())
                .disabled(is_asking)
                .child(ask_again_icon(IconSize::Small, is_asking))
                .tooltip(Tooltip::text(tooltip.into()))
                .on_click(on_click),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{TestAppContext, px, size};

    use super::*;

    struct Ring {
        renders: Rc<Cell<usize>>,
    }

    impl Render for Ring {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            loading_ring(IconSize::Small)
        }
    }

    /// The ring turns as the window presents its last frame again, with no render (Zed's timed
    /// transformations), where it once rendered its view 60 times a second, and the main thread
    /// with it.
    #[gpui::test]
    fn the_ring_turns_without_rendering_its_view_again(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        let renders = Rc::new(Cell::new(0));
        cx.open_window(size(px(100.), px(100.)), {
            let renders = renders.clone();
            move |_, _| Ring { renders }
        });
        cx.run_until_parked();
        let before = renders.get();
        for _ in 0..100 {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
        }
        assert_eq!(
            renders.get() - before,
            0,
            "the ring rendered its view again"
        );
    }
}
