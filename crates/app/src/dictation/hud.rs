//! The small floating transcript shown while push-to-talk is dictating into another app.

use std::sync::{Arc, Mutex, MutexGuard};

use gpui::{
    App, Bounds, Context, Global, Render, Subscription, Window, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, point, px, size,
};
use ui::prelude::*;

use super::session::DictationSession;

struct HudState {
    handle: Option<gpui::AnyWindowHandle>,
    opening: bool,
    generation: u64,
}

struct HudWindow {
    inner: Arc<Mutex<HudState>>,
}

impl Global for HudWindow {}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn inner(cx: &App) -> Arc<Mutex<HudState>> {
    cx.global::<HudWindow>().inner.clone()
}

pub(crate) fn init(cx: &mut App) {
    if cx.try_global::<HudWindow>().is_some() {
        return;
    }
    cx.set_global(HudWindow {
        inner: Arc::new(Mutex::new(HudState {
            handle: None,
            opening: false,
            generation: 0,
        })),
    });
}

/// Shows the HUD under the notch, without focusing it or activating agentZ over the app the
/// words are for.
pub(crate) fn show(cx: &mut App) {
    if cx.is_test() {
        return;
    }
    let inner = inner(cx);
    let generation = {
        let mut state = lock(&inner);
        state.generation += 1;
        if state.handle.is_some() || state.opening {
            return;
        }
        state.opening = true;
        state.generation
    };
    let width = px(460.);
    let height = px(42.);
    let display_bounds = cx
        .primary_display()
        .map(|display| display.bounds())
        .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1440.), px(900.))));
    let origin = point(
        display_bounds.origin.x + (display_bounds.size.width - width) / 2.,
        display_bounds.origin.y + px(34.),
    );
    let opening = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                origin,
                size(width, height),
            ))),
            titlebar: None,
            focus: false,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Blurred,
            ..Default::default()
        },
        |_, cx| cx.new(DictationHud::new),
    );
    cx.spawn({
        let inner = inner.clone();
        async move |cx| match opening.await {
            Ok(handle) => {
                let outdated = {
                    let mut state = lock(&inner);
                    state.opening = false;
                    state.handle = Some(handle.into());
                    state.generation != generation
                };
                if outdated {
                    cx.update(hide);
                }
            }
            Err(error) => {
                lock(&inner).opening = false;
                log::info!("couldn't open dictation's floating transcript: {error:#}");
            }
        }
    })
    .detach();
}

pub(crate) fn hide(cx: &mut App) {
    if cx.is_test() {
        return;
    }
    let inner = inner(cx);
    let handle = {
        let mut state = lock(&inner);
        state.generation += 1;
        state.opening = false;
        state.handle.take()
    };
    if let Some(handle) = handle {
        if let Err(error) = handle.update(cx, |_, window, _| window.remove_window()) {
            log::info!("couldn't close dictation's floating transcript: {error:#}");
        }
    }
}

/// The HUD's contents. It only observes the one session; `show` and `hide` own the window.
struct DictationHud {
    _session: Subscription,
}

impl DictationHud {
    fn new(cx: &mut Context<Self>) -> Self {
        let session = DictationSession::global(cx);
        Self {
            _session: cx.observe(&session, |_, _, cx| cx.notify()),
        }
    }
}

impl Render for DictationHud {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = DictationSession::global(cx);
        let session = session.read(cx);
        let colors = cx.theme().colors();
        let wave = h_flex()
            .h(px(14.))
            .items_center()
            .gap(px(2.))
            .flex_none()
            .children((0..14).map(|index| {
                let missing = 14usize.saturating_sub(session.levels().len());
                let level = if index >= missing {
                    session.levels()[session.levels().len() + index - 14]
                } else {
                    0.08
                };
                div()
                    .w(px(2.))
                    .h(px((2. + level * 12.).max(2.)))
                    .rounded_full()
                    .bg(colors.text.opacity(0.35 + 0.65 * (index as f32 / 13.)))
            }));
        let (committed, tentative) = session
            .heard()
            .map(|heard| (heard.committed.clone(), heard.tentative.clone()))
            .unwrap_or_default();
        let words = if committed.is_empty() && tentative.is_empty() {
            div()
                .min_w_0()
                .child(
                    Label::new("Listening…")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element()
        } else {
            let settled_len = committed.len();
            let text = format!("{committed}{tentative}");
            let highlights = (!tentative.is_empty())
                .then(|| {
                    vec![(
                        settled_len..text.len(),
                        gpui::HighlightStyle {
                            color: Some(colors.text_muted),
                            ..Default::default()
                        },
                    )]
                })
                .unwrap_or_default();
            div()
                .min_w_0()
                .text_ui_sm(cx)
                .truncate()
                .child(gpui::StyledText::new(text).with_highlights(highlights))
                .into_any_element()
        };
        h_flex()
            .size_full()
            .items_center()
            .gap_2()
            .px_3()
            .rounded_xl()
            .bg(colors.elevated_surface_background.opacity(0.92))
            .border_1()
            .border_color(colors.border)
            .child(wave)
            .child(words)
    }
}
