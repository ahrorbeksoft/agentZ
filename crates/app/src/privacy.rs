//! Privacy mode: hides email addresses behind a segmented soft blur (overlapping blurred
//! `BoxShadow` puffs over invisible text, so layout width stays exact and no glyphs can leak in
//! screenshots). Clicking an obscured email reveals only that instance; clicking again hides it.
//! Non-interactive tooltips mask emails as `a•••••b@domain`.

use std::collections::HashSet;
use std::ops::Range;

use gpui::{AnyElement, App, BoxShadow, Global, MouseButton, SharedString, relative};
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

/// Overlapping segment ratios `(left, right, top, bottom, opacity_scale)` for the segmented soft
/// blur overlay.
const SEGMENTS: &[(f32, f32, f32, f32, f32)] = &[
    (0.00, 0.23, 0.16, 0.16, 0.95),
    (0.18, 0.35, 0.24, 0.20, 0.78),
    (0.30, 0.56, 0.12, 0.22, 1.00),
    (0.51, 0.77, 0.22, 0.14, 0.85),
    (0.73, 1.00, 0.14, 0.22, 0.95),
];

/// Wraps `element` in a click-to-reveal segmented soft blur when Privacy Mode is on and `key` is
/// not revealed. Clicking stops propagation so an enclosing clickable row does not activate.
pub(crate) fn blur_email(
    key: impl Into<SharedString>,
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
                    .bg(colors.text_accent.opacity(0.10))
                    .border_1()
                    .border_color(colors.text_accent.opacity(0.32)),
            )
            .child(element)
    } else {
        let base = colors.text;
        let overlay = SEGMENTS.iter().fold(
            div().absolute().inset_0(),
            |overlay, &(left, right, top, bottom, scale)| {
                overlay.child(
                    div()
                        .absolute()
                        .left(relative(left))
                        .right(relative(1.0 - right))
                        .top(relative(top))
                        .bottom(relative(bottom))
                        .rounded(px(5.))
                        .bg(base.opacity(0.32 * scale))
                        .shadow(vec![
                            BoxShadow::new(px(0.), px(0.), base.opacity(0.68 * scale))
                                .blur_radius(px(4.5))
                                .spread_radius(px(0.5)),
                        ]),
                )
            },
        );
        // Keep the real element laid out at opacity 0 so width, height, and baseline stay exact.
        inner
            .child(div().min_w_0().opacity(0.).child(element))
            .child(overlay)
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
        blur_email(key, element, cx)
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
        return blur_email(key.to_string(), render_part(text), cx);
    }
    let mut row = h_flex().min_w_0().max_w_full().flex_wrap();
    let mut cursor = 0;
    for (index, range) in spans.into_iter().enumerate() {
        if range.start > cursor {
            row = row.child(render_part(text[cursor..range.start].to_string().into()));
        }
        let email = SharedString::from(text[range.clone()].to_string());
        row = row.child(blur_email(format!("{key}-{index}"), render_part(email), cx));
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
