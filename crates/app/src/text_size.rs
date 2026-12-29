//! The size of the app's text (`design/composer-subthreads` topic 17), as Zed's Increase,
//! Decrease and Reset UI Font Size: Cmd-+ (and Cmd-=) and Cmd-- step every text in the app by
//! a pixel, from 10 to 24, and Cmd-0 puts it back (Ctrl on Linux). A pill says the new size for
//! a moment. The size is kept in the app's settings, and Settings › Appearance steps it too.
//!
//! The app's text is sized in rems, so the window's rem grows with the size (GPUI's 16 px at
//! the default 14 px), and the UI and code font sizes, which menus, markdown and code read in
//! pixels, follow. Terminals follow in step, 2 px under the text, as t3code's 12 px terminal
//! sits beside its 14 px text: one size for the whole app, with nothing of their own to keep.

#[cfg(target_family = "wasm")]
mod system_scale;

use std::time::Duration;

use gpui::{AnyElement, App, Global, KeyBinding, Pixels, Window, actions, px};
use text_input::secondary;
use ui::prelude::*;

use crate::app_settings::AppSettingsStore;

pub const DEFAULT_TEXT_SIZE: f32 = 14.;
pub const MIN_TEXT_SIZE: f32 = 10.;
pub const MAX_TEXT_SIZE: f32 = 24.;
/// GPUI's rem, which every rem-sized element was laid out for, at the default text size.
const DEFAULT_REM_SIZE: f32 = 16.;
/// Code beside the text, as it was: Lilex reads larger than IBM Plex Sans.
const CODE_SIZE_OFFSET: f32 = -0.5;
/// Terminals beside the text, as t3code's.
const TERMINAL_SIZE_OFFSET: f32 = -2.;
/// How long the pill shows after the last change.
const PILL_DURATION: Duration = Duration::from_millis(1500);

actions!(
    text_size,
    [
        /// Makes every text in the app a pixel bigger.
        IncreaseFontSize,
        /// Makes every text in the app a pixel smaller.
        DecreaseFontSize,
        /// Puts the app's text back to its default size.
        ResetFontSize,
    ]
);

/// Zed's keys for its UI font size, in `context`.
pub fn bind_keys(context: Option<&str>, cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(secondary!("="), IncreaseFontSize, context),
        KeyBinding::new(secondary!("+"), IncreaseFontSize, context),
        KeyBinding::new(secondary!("-"), DecreaseFontSize, context),
        KeyBinding::new(secondary!("0"), ResetFontSize, context),
    ]);
}

/// The app's text size in pixels: the user's, within bounds.
pub fn text_size(cx: &App) -> f32 {
    AppSettingsStore::try_global(cx)
        .map_or(DEFAULT_TEXT_SIZE, |store| {
            store.read(cx).settings().text_size
        })
        .clamp(MIN_TEXT_SIZE, MAX_TEXT_SIZE)
}

/// The app's text size as it's drawn: on a phone, larger or smaller with the system's.
fn drawn_text_size(cx: &App) -> f32 {
    #[cfg(target_family = "wasm")]
    return text_size(cx) * system_scale::get();
    #[cfg(not(target_family = "wasm"))]
    text_size(cx)
}

/// Follows the text size a phone's system is set to.
#[cfg(target_family = "wasm")]
pub fn watch_system_scale(cx: &mut App) {
    system_scale::watch(cx);
}

/// The UI font's size, which the theme's settings give menus and markdown.
pub fn ui_font_size(cx: &App) -> Pixels {
    px(drawn_text_size(cx))
}

/// The code font's size, beside the text.
pub fn code_font_size(cx: &App) -> Pixels {
    px(drawn_text_size(cx) + CODE_SIZE_OFFSET)
}

/// The terminals' font size, beside the text.
pub fn terminal_font_size(cx: &App) -> Pixels {
    px(drawn_text_size(cx) + TERMINAL_SIZE_OFFSET)
}

/// The window's rem for the text size.
pub fn rem_size(cx: &App) -> Pixels {
    px(DEFAULT_REM_SIZE * drawn_text_size(cx) / DEFAULT_TEXT_SIZE)
}

/// Sizes the window's rems for the text size. The shell calls it as it renders, as Zed's
/// workspace sets its UI font.
pub fn apply(window: &mut Window, cx: &App) {
    let rem_size = rem_size(cx);
    if window.rem_size() != rem_size {
        window.set_rem_size(rem_size);
    }
}

/// Steps the text size by `step` pixels, or puts it back to the default, and shows the pill.
pub fn change(step: Option<f32>, cx: &mut App) {
    let size = match step {
        Some(step) => (text_size(cx) + step).clamp(MIN_TEXT_SIZE, MAX_TEXT_SIZE),
        None => DEFAULT_TEXT_SIZE,
    };
    AppSettingsStore::global(cx).update(cx, |store, cx| {
        store.update(|settings| settings.text_size = size, cx)
    });
    show_pill(cx);
    // Every view sizes its text from the window's rem.
    cx.refresh_windows();
}

pub fn increase(_: &IncreaseFontSize, _: &mut Window, cx: &mut App) {
    change(Some(1.), cx);
}

pub fn decrease(_: &DecreaseFontSize, _: &mut Window, cx: &mut App) {
    change(Some(-1.), cx);
}

pub fn reset(_: &ResetFontSize, _: &mut Window, cx: &mut App) {
    change(None, cx);
}

/// Whether the pill shows, and which change showed it last, so only that one's timer hides it.
#[derive(Default)]
struct Pill {
    shown: bool,
    generation: u64,
}

impl Global for Pill {}

fn show_pill(cx: &mut App) {
    let pill = cx.default_global::<Pill>();
    pill.shown = true;
    pill.generation += 1;
    let generation = pill.generation;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(PILL_DURATION).await;
        cx.update(|cx| {
            let pill = cx.default_global::<Pill>();
            if pill.generation == generation {
                pill.shown = false;
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

/// The pill, "Text size 15 px", `top` from the top of the window for a moment after a change.
pub fn render_pill(top: Pixels, cx: &App) -> Option<AnyElement> {
    if !cx.try_global::<Pill>().is_some_and(|pill| pill.shown) {
        return None;
    }
    let colors = cx.theme().colors();
    let size = text_size(cx);
    Some(
        h_flex()
            .absolute()
            .top(top)
            .left_0()
            .right_0()
            .justify_center()
            .child(
                div()
                    .debug_selector(|| "text-size-pill".into())
                    .px_3()
                    .py(px(5.))
                    .rounded_full()
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.elevated_surface_background)
                    .shadow_md()
                    .child(Label::new(format!("Text size {size} px")).size(LabelSize::Small)),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests;
