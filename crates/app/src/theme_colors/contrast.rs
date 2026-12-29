//! How a color is made to read on what's behind it (`design/december-29`, topic 4): it gets
//! lighter on dark grounds and darker on light ones, its hue kept, until it has the contrast.
//! `assets/themes/src/curated.py` does the same to the surfaces' own colors as it builds them.

use gpui::{Hsla, Rgba};

/// WCAG's contrast for text.
pub(crate) const WORDS: f32 = 4.5;
/// WCAG's contrast for what isn't a word: a control's edge, an icon, a bar.
pub(crate) const MARKS: f32 = 3.;

/// How far a color's lightness moves at a time.
const STEP: f32 = 0.005;

/// WCAG's contrast of two solid colors, from 1 to 21.
pub(crate) fn contrast(one: Hsla, other: Hsla) -> f32 {
    let (one, other) = (luminance(one) + 0.05, luminance(other) + 0.05);
    one.max(other) / one.min(other)
}

fn luminance(color: Hsla) -> f32 {
    let color = color.to_rgb();
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

/// Which way a color moves away from its grounds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Toward {
    Lighter,
    Darker,
}

/// `color`, moved until it has `needed` contrast with every one of `grounds`, which are solid.
/// One that has it already stays as it is.
pub(crate) fn until_it_reads(
    color: Hsla,
    grounds: impl IntoIterator<Item = Hsla>,
    needed: f32,
    toward: Toward,
) -> Hsla {
    // The ground nearest to where the color goes is the one it has the least contrast with.
    let grounds = grounds.into_iter().map(luminance);
    let needed_luminance = match toward {
        Toward::Lighter => needed * (grounds.fold(0., f32::max) + 0.05) - 0.05,
        Toward::Darker => (grounds.fold(1., f32::min) + 0.05) / needed - 0.05,
    };
    let mut color = Hsla { a: 1., ..color };
    loop {
        let luminance = luminance(color);
        match toward {
            Toward::Lighter if luminance < needed_luminance && color.l < 1. => {
                color.l = (color.l + STEP).min(1.)
            }
            Toward::Darker if luminance > needed_luminance && color.l > 0. => {
                color.l = (color.l - STEP).max(0.)
            }
            _ => return color,
        }
    }
}

/// `color` at `share` over `base`, solid.
pub(crate) fn mix(color: Hsla, base: Hsla, share: f32) -> Hsla {
    let (color, base) = (color.to_rgb(), base.to_rgb());
    let channel = |color: f32, base: f32| color * share + base * (1. - share);
    Rgba {
        r: channel(color.r, base.r),
        g: channel(color.g, base.g),
        b: channel(color.b, base.b),
        a: 1.,
    }
    .into()
}
