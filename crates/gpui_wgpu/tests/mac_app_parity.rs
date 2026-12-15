//! Draws one GPUI view three ways on a Mac and compares them: as the macOS app draws it
//! (CoreText and the Metal renderer), as the web app drew it before the browser's operating
//! system picked its text style (swash's hinted outlines, gamma-corrected blending), and as it
//! draws it in a Mac's browser now (smoothed outlines, the coverage as the alpha). The web
//! pipelines here are the web app's own text system and renderer, on the Mac's GPU instead of
//! the browser's canvas.
//!
//!   AZ_BOX=mac remote cargo test -p gpui_wgpu --features test-support \
//!     --test mac_app_parity -- --ignored --nocapture
//!
//! Writes `<theme>-<scale>x-{native,web-before,web-after}.png` to `AZ_PARITY_DIR` (default
//! `/tmp/az-mac-app-parity`) and prints how much ink each draws and how far each is from native.
#![cfg(target_os = "macos")]

use anyhow::{Context as _, Result};
use gpui::{
    AnyWindowHandle, Context, FontWeight, HeadlessAppContext, Hsla, IntoElement,
    PlatformHeadlessRenderer, PlatformTextSystem, Render, Rgba, Window, div, prelude::*, px, rgb,
    rgba, size,
};
use gpui_apple::{AppleTextSystem, metal_renderer::MetalHeadlessRenderer};
use gpui_wgpu::{CosmicTextSystem, GlyphBlending, GlyphRasterization, WgpuHeadlessRenderer};
use image::RgbaImage;
use std::{borrow::Cow, sync::Arc};

const PLEX_REGULAR: &[u8] =
    include_bytes!("../../../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf");
const PLEX_SEMIBOLD: &[u8] =
    include_bytes!("../../../assets/fonts/ibm-plex-sans/IBMPlexSans-SemiBold.ttf");
const LILEX_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/lilex/Lilex-Regular.ttf");

const WIDTH: f32 = 640.0;
const HEIGHT: f32 = 440.0;

/// The colors of the app's Neutral Dark theme, and a light counterpart.
#[derive(Clone, Copy)]
struct Palette {
    background: Rgba,
    panel: Rgba,
    surface: Rgba,
    elevated: Rgba,
    border: Rgba,
    text: Rgba,
    muted: Rgba,
    placeholder: Rgba,
    accent: Rgba,
    success: Rgba,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            background: rgb(0x191b1f),
            panel: rgb(0x131417),
            surface: rgb(0x21242a),
            elevated: rgb(0x272b33),
            border: rgba(0xf1f3f716),
            text: rgb(0xf1f3f7),
            muted: rgb(0xb6bcc8),
            placeholder: rgb(0x868d9c),
            accent: rgb(0x4f86f7),
            success: rgb(0x5fc17a),
        }
    } else {
        Palette {
            background: rgb(0xf9f8f5),
            panel: rgb(0xf1efe9),
            surface: rgb(0xffffff),
            elevated: rgb(0xffffff),
            border: rgba(0x1c1b181c),
            text: rgb(0x1c1b18),
            muted: rgb(0x6d6a62),
            placeholder: rgb(0x8f8c84),
            accent: rgb(0x3b6ce2),
            success: rgb(0x2f8f4e),
        }
    }
}

/// A thread with markdown and code beside a sidebar, as the app lays one out, from plain
/// elements. With `ink` off the text is transparent, which leaves the picture ink is measured
/// against.
struct Sample {
    dark: bool,
    ink: bool,
}

impl Render for Sample {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let colors = palette(self.dark);
        let ink = self.ink;
        let color = move |color: Rgba| -> Hsla {
            if ink {
                color.into()
            } else {
                gpui::transparent_black()
            }
        };
        let label = move |text: &'static str, size: f32, text_color: Rgba| {
            div()
                .text_size(px(size))
                .text_color(color(text_color))
                .child(text)
        };
        let code = move |text: &'static str| {
            div()
                .font_family("Lilex")
                .text_size(px(13.0))
                .text_color(color(colors.text))
                .child(text)
        };

        let sidebar = div()
            .w(px(210.0))
            .h_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(12.0))
            .bg(colors.panel)
            .border_r_1()
            .border_color(colors.border)
            .child(label("All projects", 13.0, colors.text).font_weight(FontWeight::SEMIBOLD))
            .child(label("Search...", 14.0, colors.placeholder))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(8.0))
                    .child(label("project", 12.0, colors.muted))
                    .child(label("hello", 14.0, colors.text))
                    .child(label("This Computer", 12.0, colors.muted)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .bg(colors.surface)
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(label("project", 12.0, colors.muted))
                            .child(label("Completed", 12.0, colors.success)),
                    )
                    .child(label("Checkout page with pay button", 14.0, colors.text))
                    .child(label("This Computer", 12.0, colors.muted)),
            )
            .child(label("Settings", 14.0, colors.muted))
            .child(label("Usage 0123456789", 11.0, colors.muted));

        let thread = div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(16.0))
            .child(label("Worked for 0s", 13.0, colors.muted))
            .child(label("Checkout page", 18.0, colors.text).font_weight(FontWeight::SEMIBOLD))
            .child(label(
                "The page builds. I split the work into:",
                14.0,
                colors.text,
            ))
            .child(
                div()
                    .flex()
                    .gap(px(4.0))
                    .child(label("a", 14.0, colors.text))
                    .child(
                        label("cart summary", 14.0, colors.text).font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(label("component", 14.0, colors.text)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(label("the", 14.0, colors.text))
                    .child(
                        div()
                            .px(px(4.0))
                            .rounded(px(4.0))
                            .bg(colors.surface)
                            .child(code("POST /api/orders")),
                    )
                    .child(label("route", 14.0, colors.text)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(colors.panel)
                    .border_1()
                    .border_color(colors.border)
                    .child(code("export default function Checkout() {"))
                    .child(code("  const cart = useCart()"))
                    .child(code("  return <CheckoutLayout cart={cart} />"))
                    .child(code("}")),
            )
            .child(label(
                "Next I'll wire the pay button and add end-to-end tests.",
                14.0,
                colors.text,
            ))
            .child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .child(label("20:21", 11.0, colors.muted))
                    .child(label("Sonnet · Medium", 12.0, colors.accent))
                    .child(label(
                        "The quick brown fox jumps over the lazy dog",
                        16.0,
                        colors.text,
                    )),
            )
            .child(
                div()
                    .w(px(200.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(8.0))
                    .rounded(px(8.0))
                    .bg(colors.elevated)
                    .border_1()
                    .border_color(colors.border)
                    .shadow_lg()
                    .child(label("Opus", 13.0, colors.text))
                    .child(label("Sonnet", 13.0, colors.text))
                    .child(label("Haiku", 13.0, colors.muted)),
            );

        div()
            .size_full()
            .flex()
            .bg(colors.background)
            .font_family("IBM Plex Sans")
            .child(sidebar)
            .child(thread)
    }
}

type RendererFactory = Box<dyn Fn() -> Result<Option<Box<dyn PlatformHeadlessRenderer>>>>;

fn fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(PLEX_REGULAR),
        Cow::Borrowed(PLEX_SEMIBOLD),
        Cow::Borrowed(LILEX_REGULAR),
    ]
}

/// The text system and renderer of one of the three ways.
fn pipeline(name: &str) -> Result<(Arc<dyn PlatformTextSystem>, RendererFactory)> {
    Ok(match name {
        "native" => {
            let text_system = Arc::new(AppleTextSystem::new());
            text_system.add_fonts(fonts())?;
            (
                text_system,
                Box::new(|| {
                    Ok(Some(Box::new(MetalHeadlessRenderer::new()?)
                        as Box<dyn PlatformHeadlessRenderer>))
                }),
            )
        }
        "web-before" | "web-after" => {
            let (rasterization, blending) = if name == "web-before" {
                (GlyphRasterization::Hinted, GlyphBlending::GammaCorrected)
            } else {
                (GlyphRasterization::Smoothed, GlyphBlending::Linear)
            };
            let text_system = Arc::new(
                CosmicTextSystem::new_without_system_fonts("IBM Plex Sans")
                    .with_glyph_rasterization(rasterization),
            );
            text_system.add_fonts(fonts())?;
            (
                text_system,
                Box::new(move || {
                    let mut renderer = WgpuHeadlessRenderer::new()?;
                    renderer.set_glyph_blending(blending);
                    Ok(Some(Box::new(renderer) as Box<dyn PlatformHeadlessRenderer>))
                }),
            )
        }
        other => anyhow::bail!("unknown pipeline {other}"),
    })
}

/// The view drawn by `pipeline_name` at `scale`, with its text and without.
fn draw(pipeline_name: &str, dark: bool, scale: f32) -> Result<(RgbaImage, RgbaImage)> {
    let mut images = Vec::new();
    for ink in [true, false] {
        let (text_system, renderer_factory) = pipeline(pipeline_name)?;
        let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), renderer_factory);
        let window = cx.open_window(size(px(WIDTH), px(HEIGHT)), |_, cx| {
            cx.new(|_| Sample { dark, ink })
        })?;
        let window: AnyWindowHandle = window.into();
        cx.simulate_window_scale_factor_change(window, scale);
        cx.update_window(window, |_, window, _| window.refresh())?;
        cx.run_until_parked();
        let image = cx.capture_screenshot(window)?;
        anyhow::ensure!(
            image.width() == (WIDTH * scale) as u32 && image.height() == (HEIGHT * scale) as u32,
            "{pipeline_name} drew {}x{} at scale {scale}",
            image.width(),
            image.height()
        );
        images.push(image);
    }
    let blank = images.pop().context("no blank image")?;
    let inked = images.pop().context("no inked image")?;
    Ok((inked, blank))
}

fn luma(pixel: &image::Rgba<u8>) -> f64 {
    0.2126 * pixel.0[0] as f64 + 0.7152 * pixel.0[1] as f64 + 0.0722 * pixel.0[2] as f64
}

/// How much the text changes the picture: the summed difference from the same picture without
/// its text, in units of fully changed pixels.
fn ink(inked: &RgbaImage, blank: &RgbaImage) -> f64 {
    inked
        .pixels()
        .zip(blank.pixels())
        .map(|(a, b)| (luma(a) - luma(b)).abs())
        .sum::<f64>()
        / 255.0
}

/// The summed difference of `b` moved by `(dx, dy)` from `a`, in units of fully changed pixels.
fn distance(a: &RgbaImage, b: &RgbaImage, dx: i32, dy: i32) -> f64 {
    let mut total = 0.0;
    for y in 2..a.height() as i32 - 2 {
        for x in 2..a.width() as i32 - 2 {
            let other = b.get_pixel((x - dx) as u32, (y - dy) as u32);
            total += (luma(a.get_pixel(x as u32, y as u32)) - luma(other)).abs();
        }
    }
    total / 255.0
}

/// The whole-pixel move of `b` that brings it closest to `a`, and the distance there.
fn closest(a: &RgbaImage, b: &RgbaImage) -> ((i32, i32), f64) {
    let mut best = ((0, 0), f64::MAX);
    for dy in -2..=2 {
        for dx in -2..=2 {
            let value = distance(a, b, dx, dy);
            if value < best.1 {
                best = ((dx, dy), value);
            }
        }
    }
    best
}

#[test]
#[ignore]
fn compare_the_mac_app_with_the_web_pipelines() -> Result<()> {
    let out = std::env::var("AZ_PARITY_DIR").unwrap_or_else(|_| "/tmp/az-mac-app-parity".into());
    std::fs::create_dir_all(&out)?;
    println!(
        "theme scale | ink: native, web-before (of native), web-after (of native) | distance from native at no move (of native ink): web-before, web-after | closest whole-pixel move and distance there: web-before, web-after"
    );
    for dark in [true, false] {
        for scale in [1.0_f32, 2.0] {
            let theme = if dark { "dark" } else { "light" };
            let mut drawn = Vec::new();
            for name in ["native", "web-before", "web-after"] {
                let (inked, blank) = draw(name, dark, scale)?;
                inked.save(format!("{out}/{theme}-{scale}x-{name}.png"))?;
                drawn.push((inked, blank));
            }
            // Without text, what is left is the renderers' own work: fills, borders, rounded
            // corners and the shadow.
            println!(
                "{theme} {scale}x without text: the web's picture is {:.2} fully changed pixels from native's",
                distance(&drawn[0].1, &drawn[2].1, 0, 0)
            );
            drawn[0]
                .1
                .save(format!("{out}/{theme}-{scale}x-native-blank.png"))?;
            drawn[2]
                .1
                .save(format!("{out}/{theme}-{scale}x-web-blank.png"))?;
            let inks: Vec<f64> = drawn
                .iter()
                .map(|(inked, blank)| ink(inked, blank))
                .collect();
            let native = &drawn[0].0;
            let before = distance(native, &drawn[1].0, 0, 0);
            let after = distance(native, &drawn[2].0, 0, 0);
            let closest_before = closest(native, &drawn[1].0);
            let closest_after = closest(native, &drawn[2].0);
            println!(
                "{theme} {scale}x | {:.0}, {:.0} ({:.1}%), {:.0} ({:.1}%) | {:.1}%, {:.1}% | {:?} {:.1}%, {:?} {:.1}%",
                inks[0],
                inks[1],
                100.0 * inks[1] / inks[0],
                inks[2],
                100.0 * inks[2] / inks[0],
                100.0 * before / inks[0],
                100.0 * after / inks[0],
                closest_before.0,
                100.0 * closest_before.1 / inks[0],
                closest_after.0,
                100.0 * closest_after.1 / inks[0],
            );
        }
    }
    Ok(())
}
