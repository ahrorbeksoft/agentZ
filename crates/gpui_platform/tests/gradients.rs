//! Draws linear gradients with the platform's headless renderer (Metal on macOS, wgpu on
//! Linux) and checks them against CSS: the angle doesn't change with the box's shape, colors
//! interpolate between the stops, and stops at or before the first one make a hard edge.
//!
//!   cargo test -p gpui_platform --features test-support --test gradients
//!
//! (with `runtime_shaders` too on a Mac without Xcode).

use anyhow::{Context as _, Result};
use gpui::{
    Background, Bounds, ContentMask, DevicePixels, Hsla, PlatformHeadlessRenderer, Point, Quad,
    Scene, Size, linear_color_stop, linear_gradient,
};
use image::RgbaImage;

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn headless_renderer() -> Result<Box<dyn PlatformHeadlessRenderer>> {
    gpui_platform::current_headless_renderer()?.context("this platform has no headless renderer")
}

fn quad(width: i32, height: i32, background: Background) -> Quad {
    let bounds = Bounds {
        origin: Point::default(),
        size: Size {
            width: (width as f32).into(),
            height: (height as f32).into(),
        },
    };
    Quad {
        bounds,
        content_mask: ContentMask { bounds },
        background,
        ..Default::default()
    }
}

/// Draws `layers` over each other, each filling a `width` by `height` image.
fn render(
    renderer: &mut dyn PlatformHeadlessRenderer,
    width: i32,
    height: i32,
    layers: impl IntoIterator<Item = Background>,
) -> Result<RgbaImage> {
    let mut scene = Scene::default();
    for background in layers {
        scene.insert_primitive(quad(width, height, background));
    }
    scene.finish();
    renderer.render_scene_to_image(
        &scene,
        Size {
            width: DevicePixels(width),
            height: DevicePixels(height),
        },
    )
}

fn pixel(image: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
    image.get_pixel(x, y).0
}

/// Channels may differ by this much (the gradient's dither among it), so the assertions hold
/// across GPUs without pinning their exact output.
fn assert_pixel(image: &RgbaImage, x: u32, y: u32, expected: [u8; 4]) {
    let actual = pixel(image, x, y);
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(actual, expected)| actual.abs_diff(expected) <= 3),
        "pixel ({x}, {y}) was {actual:?}, expected {expected:?}"
    );
}

#[test]
fn gradient_angle_is_independent_of_aspect_ratio() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let background = linear_gradient(
        45.,
        linear_color_stop(gpui::red(), 0.),
        linear_color_stop(gpui::blue(), 1.),
    );
    for (width, height, dx, dy) in [(81, 23, 21, 5), (23, 81, 5, 21)] {
        let image = render(renderer.as_mut(), width, height, [background])?;
        let (x, y) = (width as u32 / 2, height as u32 / 2);
        // Along the 45° line through the center the color doesn't change.
        assert_pixel(&image, x + 5, y + 5, [128, 0, 128, 255]);
        assert_pixel(&image, x + dx, y - dy, [64, 0, 191, 255]);
        // The gradient line spans the box's projection onto it, corner to corner.
        assert_pixel(&image, 0, height as u32 - 1, [253, 0, 2, 255]);
        assert_pixel(&image, width as u32 - 1, 0, [2, 0, 253, 255]);
    }
    Ok(())
}

#[test]
fn gradient_interpolates_between_stop_positions() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let background = linear_gradient(
        90.,
        linear_color_stop(gpui::red(), 0.125),
        linear_color_stop(gpui::blue(), 0.625),
    );
    let image = render(renderer.as_mut(), 68, 5, [background])?;
    assert_pixel(&image, 0, 2, RED);
    assert_pixel(&image, 8, 2, RED);
    assert_pixel(&image, 25, 2, [128, 0, 128, 255]);
    assert_pixel(&image, 42, 2, BLUE);
    assert_pixel(&image, 67, 2, BLUE);
    Ok(())
}

#[test]
fn gradient_preserves_hard_stop_order() -> Result<()> {
    let mut renderer = headless_renderer()?;
    for to in [0.625, 0.25] {
        let background = linear_gradient(
            90.,
            linear_color_stop(gpui::red(), 0.625),
            linear_color_stop(gpui::blue(), to),
        );
        let image = render(renderer.as_mut(), 68, 5, [background])?;
        assert_pixel(&image, 41, 2, RED);
        assert_pixel(&image, 42, 2, BLUE);
        assert_pixel(&image, 43, 2, BLUE);
    }
    Ok(())
}

/// The sidebar's thread card covers its title's end with a fade from clear to the card's
/// color, 24 px wide (`sidebar/thread_card.rs`), its stops in increasing order.
#[test]
fn a_fade_from_clear_to_a_color_fades_across_its_width() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let cover: Hsla = gpui::blue();
    let fade = linear_gradient(
        90.,
        linear_color_stop(cover.opacity(0.), 0.),
        linear_color_stop(cover, 1.),
    );
    let image = render(renderer.as_mut(), 24, 40, [gpui::red().into(), fade])?;
    let blues: Vec<u8> = (0..24).map(|x| pixel(&image, x, 20)[2]).collect();
    assert!(blues[0] < 16, "the fade starts clear: {blues:?}");
    assert!(blues[23] > 239, "the fade ends in the cover: {blues:?}");
    assert!(
        blues.windows(2).all(|pair| pair[1] + 3 >= pair[0]),
        "the cover grows across the fade: {blues:?}"
    );
    assert!(
        (96..=160).contains(&blues[12]),
        "halfway is half covered: {blues:?}"
    );

    // The same stops in decreasing order are a hard edge at the first stop, the fade's far
    // end, so the cover would hide all of it.
    let reversed = linear_gradient(
        90.,
        linear_color_stop(cover, 1.),
        linear_color_stop(cover.opacity(0.), 0.),
    );
    let image = render(renderer.as_mut(), 24, 40, [gpui::red().into(), reversed])?;
    assert_pixel(&image, 0, 20, BLUE);
    assert_pixel(&image, 12, 20, BLUE);
    Ok(())
}
