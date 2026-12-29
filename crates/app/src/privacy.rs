//! Privacy mode: hides email addresses behind what looks like text out of focus: a blurred
//! `BoxShadow` for each letter, over the invisible text so layout width stays exact. The shapes
//! come from a fixed pattern, never the email's letters, so a screenshot tells only how long it
//! is. Clicking an obscured email reveals only that instance; clicking again hides it.
//! Non-interactive tooltips mask emails as `a•••••b@domain`.

use std::collections::HashSet;
use std::ops::Range;

use gpui::{AnyElement, App, BoxShadow, Div, Global, Hsla, MouseButton, SharedString, relative};
use ui::{Label, prelude::*};

use crate::app_settings::AppSettingsStore;

/// Per-instance keys currently clicked open while Privacy Mode is on. Not persisted, and cleared
/// whenever Privacy Mode is turned off.
#[derive(Default)]
struct RevealedEmails(HashSet<SharedString>);

impl Global for RevealedEmails {}

/// Whether Privacy Mode is currently enabled.
pub(crate) fn enabled(cx: &App) -> bool {
    AppSettingsStore::try_global(cx).is_some_and(|store| store.read(cx).settings().privacy_mode)
}

/// Clears every individually revealed email (called when Privacy Mode is switched off).
pub(crate) fn clear_revealed(cx: &mut App) {
    if cx.has_global::<RevealedEmails>() {
        cx.global_mut::<RevealedEmails>().0.clear();
    }
}

/// Whether `key` is currently revealed while Privacy Mode is enabled.
pub(crate) fn is_revealed(key: &str, cx: &App) -> bool {
    cx.try_global::<RevealedEmails>()
        .is_some_and(|revealed| revealed.0.contains(key))
}

/// Toggles whether `key` is currently revealed.
pub(crate) fn toggle_revealed(key: SharedString, cx: &mut App) {
    if !cx.has_global::<RevealedEmails>() {
        cx.set_global(RevealedEmails::default());
    }
    let revealed = cx.global_mut::<RevealedEmails>();
    if !revealed.0.remove(&key) {
        revealed.0.insert(key);
    }
}

/// Returns the trimmed email if `text` is a single email-shaped string (`local@domain`).
/// Also reused by `usage_view::accounts` when grouping email-labeled accounts across machines.
pub(crate) fn email_label(text: Option<&str>) -> Option<&str> {
    let trimmed = text?.trim();
    is_email_token(trimmed).then_some(trimmed)
}

fn is_email_token(token: &str) -> bool {
    let Some((local, domain)) = token.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && !token.chars().any(char::is_whitespace)
}

/// Masks an email as `a•••••b@domain` (first char + dots + last char of local part + `@domain`).
/// Two-character local parts become `a•@domain`; single-character local parts become `•@domain`.
pub(crate) fn mask_email(email: &str) -> String {
    let Some((local, domain)) = email.split_once('@') else {
        return email.to_string();
    };
    let chars: Vec<char> = local.chars().collect();
    let masked_local = match chars.as_slice() {
        [] => return email.to_string(),
        [_] => "•".to_string(),
        [first, _] => format!("{first}•"),
        [first, middle @ .., last] => {
            let mut out = String::with_capacity(local.len() + 4);
            out.push(*first);
            for _ in middle {
                out.push('•');
            }
            out.push(*last);
            out
        }
    };
    format!("{masked_local}@{domain}")
}

/// Replaces every email-shaped token in `text` with [`mask_email`] when Privacy Mode is on.
pub(crate) fn mask_emails_in(text: &str, cx: &App) -> String {
    if !enabled(cx) {
        return text.to_string();
    }
    mask_emails_always(text)
}

fn mask_emails_always(text: &str) -> String {
    let spans = email_ranges(text);
    if spans.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + spans.len() * 8);
    let mut cursor = 0;
    for range in spans {
        out.push_str(&text[cursor..range.start]);
        out.push_str(&mask_email(&text[range.clone()]));
        cursor = range.end;
    }
    out.push_str(&text[cursor..]);
    out
}

/// Finds byte ranges of email-shaped tokens inside `text`, stripping surrounding punctuation
/// (quotes, parentheses, trailing periods/commas) and `'s` possessives.
fn email_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if start == i {
            break;
        }
        let mut token_start = start;
        let mut token_end = i;
        while token_start < token_end {
            let ch = text[token_start..token_end]
                .chars()
                .next()
                .unwrap_or_default();
            if matches!(ch, '(' | '[' | '{' | '<' | '"' | '\'' | '“' | '‘') {
                token_start += ch.len_utf8();
            } else {
                break;
            }
        }
        while token_start < token_end {
            if text[token_start..token_end].ends_with("'s")
                || text[token_start..token_end].ends_with("’s")
            {
                let suffix = if text[token_start..token_end].ends_with("'s") {
                    2
                } else {
                    '’'.len_utf8() + 1
                };
                token_end -= suffix;
                continue;
            }
            let ch = text[token_start..token_end]
                .chars()
                .next_back()
                .unwrap_or_default();
            if matches!(
                ch,
                ')' | ']' | '}' | '>' | '"' | '\'' | '”' | '’' | '.' | ',' | ';' | ':' | '!' | '?'
            ) {
                token_end -= ch.len_utf8();
            } else {
                break;
            }
        }
        if token_start < token_end && is_email_token(&text[token_start..token_end]) {
            ranges.push(token_start..token_end);
        }
    }
    ranges
}

/// A blurred letter's shape, whichever letter it stands for.
struct LetterShape {
    /// Its width beside the others'.
    width: f32,
    /// Its top and bottom, as shares of the line's height from its top and bottom.
    top: f32,
    bottom: f32,
    /// How much of its box its strokes fill.
    ink: f32,
}

const fn letter_shape(width: f32, top: f32, bottom: f32, ink: f32) -> LetterShape {
    LetterShape {
        width,
        top,
        bottom,
        ink,
    }
}

/// Where lowercase letters start and end in a line, those that rise above the rest, and those
/// that go below the baseline.
const LETTER_TOP: f32 = 0.37;
const LETTER_BOTTOM: f32 = 0.27;
const TALL_LETTER_TOP: f32 = 0.24;
const DEEP_LETTER_BOTTOM: f32 = 0.16;

/// Repeated over an email's length, so it's as uneven as words are.
const LETTER_SHAPES: &[LetterShape] = &[
    letter_shape(1.0, LETTER_TOP, LETTER_BOTTOM, 1.0),
    letter_shape(1.1, TALL_LETTER_TOP, LETTER_BOTTOM, 0.9),
    letter_shape(0.9, LETTER_TOP, LETTER_BOTTOM, 0.8),
    letter_shape(1.5, LETTER_TOP, LETTER_BOTTOM, 1.0),
    letter_shape(0.5, TALL_LETTER_TOP, LETTER_BOTTOM, 0.9),
    letter_shape(1.0, LETTER_TOP, LETTER_BOTTOM, 0.85),
    letter_shape(1.0, LETTER_TOP, DEEP_LETTER_BOTTOM, 1.0),
    letter_shape(0.6, TALL_LETTER_TOP, LETTER_BOTTOM, 0.8),
    letter_shape(1.1, LETTER_TOP, LETTER_BOTTOM, 1.0),
    letter_shape(0.9, LETTER_TOP, LETTER_BOTTOM, 0.75),
    letter_shape(1.0, TALL_LETTER_TOP, LETTER_BOTTOM, 0.95),
];

/// The gap on each side of a letter, beside an ordinary letter's width of 1.
const LETTER_GAP: f32 = 0.12;

/// The letters' blur, wide enough that they run into each other.
const LETTER_BLUR: Pixels = px(3.2);

/// The letters' color beside the text's own: between it and muted text's, as emails are in both.
const LETTER_OPACITY: f32 = 0.72;

/// `count` blurred letters filling their parent.
fn blurred_letters(count: usize, color: Hsla) -> impl Iterator<Item = Div> {
    let letters = move || LETTER_SHAPES.iter().cycle().take(count);
    let line: f32 = letters().map(|letter| letter.width).sum();
    letters().scan(0., move |start, letter| {
        let left = *start + LETTER_GAP;
        *start += letter.width;
        // Only its shadow is drawn: a fill of its own would have a hard edge.
        Some(
            div()
                .absolute()
                .left(relative(left / line))
                .w(relative((letter.width - 2. * LETTER_GAP) / line))
                .top(relative(letter.top))
                .bottom(relative(letter.bottom))
                .rounded(px(2.))
                .shadow(vec![
                    BoxShadow::new(px(0.), px(0.), color.opacity(LETTER_OPACITY * letter.ink))
                        .blur_radius(LETTER_BLUR),
                ]),
        )
    })
}

/// Wraps `element`, which shows `email`, in a click-to-reveal blur when Privacy Mode is on and
/// `key` is not revealed. Clicking stops propagation so an enclosing clickable row does not
/// activate.
fn blur_email(
    key: impl Into<SharedString>,
    email: &str,
    element: impl IntoElement,
    cx: &App,
) -> AnyElement {
    if !enabled(cx) {
        return element.into_any_element();
    }
    let key: SharedString = key.into();
    let revealed = is_revealed(&key, cx);
    let colors = cx.theme().colors();
    let click_key = key.clone();
    let id = SharedString::from(format!("privacy-email-{key}"));
    let inner = div()
        .debug_selector(|| id.to_string())
        .id(id)
        .relative()
        .min_w_0()
        .max_w_full()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            toggle_revealed(click_key.clone(), cx);
            window.refresh();
        });
    let pill = if revealed {
        inner
            .child(
                div()
                    .absolute()
                    .top(px(-1.))
                    .bottom(px(-1.))
                    .left(px(-4.))
                    .right(px(-4.))
                    .rounded(px(4.))
                    .bg(colors.border_focused.opacity(0.10))
                    .border_1()
                    .border_color(colors.border_focused.opacity(0.32)),
            )
            .child(element)
    } else {
        // Keep the real element laid out at opacity 0 so width, height, and baseline stay exact.
        inner
            .child(div().min_w_0().opacity(0.).child(element))
            .children(blurred_letters(email.chars().count(), colors.text))
    };
    // Shrink-wrap `pill` to the email's width inside both `v_flex` and `h_flex` parents.
    h_flex()
        .min_w_0()
        .max_w_full()
        .child(pill)
        .into_any_element()
}

/// Wraps `element` in [`blur_email`] only when `text` is an email address.
pub(crate) fn blur_if_email(
    key: impl Into<SharedString>,
    text: &str,
    element: impl IntoElement,
    cx: &App,
) -> AnyElement {
    if enabled(cx) && email_label(Some(text)).is_some() {
        blur_email(key, text, element, cx)
    } else {
        element.into_any_element()
    }
}

/// Renders `text` inside an `h_flex`, wrapping only email-shaped substrings in [`blur_email`]
/// (so `"Pro · dana@example.com"` or `"Logged in as dana@example.com"` leaves non-email text
/// readable). When Privacy Mode is off or `text` contains no emails, renders a single label.
pub(crate) fn blur_emails_in_text(
    key: &str,
    text: impl Into<SharedString>,
    render_part: impl Fn(SharedString) -> Label,
    cx: &App,
) -> AnyElement {
    let text: SharedString = text.into();
    if !enabled(cx) {
        return render_part(text).into_any_element();
    }
    let spans = email_ranges(&text);
    if spans.is_empty() {
        return render_part(text).into_any_element();
    }
    if spans.len() == 1 && spans[0].start == 0 && spans[0].end == text.len() {
        return blur_email(key.to_string(), &text, render_part(text.clone()), cx);
    }
    let mut row = h_flex().min_w_0().max_w_full().flex_wrap();
    let mut cursor = 0;
    for (index, range) in spans.into_iter().enumerate() {
        if range.start > cursor {
            row = row.child(render_part(text[cursor..range.start].to_string().into()));
        }
        let email = SharedString::from(text[range.clone()].to_string());
        row = row.child(blur_email(
            format!("{key}-{index}"),
            &email,
            render_part(email.clone()),
            cx,
        ));
        cursor = range.end;
    }
    if cursor < text.len() {
        row = row.child(render_part(text[cursor..].to_string().into()));
    }
    row.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_emails_with_first_and_last_local_chars() {
        assert_eq!(mask_email("alexu3b@gmail.com"), "a•••••b@gmail.com");
        assert_eq!(mask_email("abc@example.com"), "a•c@example.com");
        assert_eq!(mask_email("al@example.com"), "a•@example.com");
        assert_eq!(mask_email("a@example.com"), "•@example.com");
        assert_eq!(mask_email("not-an-email"), "not-an-email");
    }

    #[test]
    fn masks_only_email_tokens_in_sentences() {
        assert_eq!(
            mask_emails_always("Logged in as dana@northwind.dev."),
            "Logged in as d••a@northwind.dev."
        );
        assert_eq!(
            mask_emails_always("This clears alexu3b@gmail.com's 5-hour limit (Pro)."),
            "This clears a•••••b@gmail.com's 5-hour limit (Pro)."
        );
        assert_eq!(
            mask_emails_always("Claude · alex@example.com"),
            "Claude · a••x@example.com"
        );
        assert_eq!(
            mask_emails_always("Work account @local"),
            "Work account @local"
        );
    }

    #[test]
    fn email_label_validates_single_address() {
        assert_eq!(
            email_label(Some(" alex@example.com ")),
            Some("alex@example.com")
        );
        assert_eq!(email_label(Some("Work")), None);
        assert_eq!(email_label(Some("@example.com")), None);
        assert_eq!(email_label(Some("alex@")), None);
        assert_eq!(email_label(Some("a@b@c.com")), None);
        assert_eq!(email_label(Some("a @b.com")), None);
        assert_eq!(email_label(None), None);
    }
}
