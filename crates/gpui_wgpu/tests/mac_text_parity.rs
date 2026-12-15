//! Measures how CoreGraphics draws the app's fonts on macOS at each of GPUI's font-smoothing
//! dilation levels against swash, with and without hinting and over a range of embolden
//! strengths. `GlyphRasterization::Smoothed`'s constants (`cosmic_text_system.rs`) were fitted
//! to `fit_core_graphics`' output; run it again when a font or macOS changes how text looks.
//!
//!   AZ_BOX=mac remote cargo test -p gpui_wgpu --test mac_text_parity -- --ignored --nocapture
//!
//! `write_sample_strips` writes pictures of a sample line to `AZ_STRIPS_DIR` (default
//! `/tmp/az-mac-text`); the others print tables.
#![cfg(target_os = "macos")]

use gpui::{
    DevicePixels, Font, FontWeight, GlyphId, PlatformTextSystem, RenderGlyphParams, font, px,
};
use gpui_apple::AppleTextSystem;
use std::borrow::Cow;
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source, StrikeWith, image::Image},
    zeno::{Format, Vector},
};

const SPECIMEN: &str =
    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.,;:!?()[]{}-+=/";
const SAMPLE: &str = "Hamburgefonstiv 0123 illness -> != fi";

/// A coverage bitmap placed relative to the glyph origin (x right, y down).
struct Mask {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    data: Vec<u8>,
}

impl Mask {
    fn sum(&self) -> f64 {
        self.data.iter().map(|&a| a as f64).sum::<f64>() / 255.0
    }

    fn at(&self, x: i32, y: i32) -> f64 {
        let (x, y) = (x - self.left, y - self.top);
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return 0.0;
        }
        self.data[(y * self.width + x) as usize] as f64 / 255.0
    }

    fn centroid_x(&self) -> f64 {
        let mut weighted = 0.0;
        let mut total = 0.0;
        for y in 0..self.height {
            for x in 0..self.width {
                let a = self.data[(y * self.width + x) as usize] as f64;
                weighted += a * (x + self.left) as f64;
                total += a;
            }
        }
        if total == 0.0 { 0.0 } else { weighted / total }
    }

    fn centroid_y(&self) -> f64 {
        let mut weighted = 0.0;
        let mut total = 0.0;
        for y in 0..self.height {
            for x in 0..self.width {
                let a = self.data[(y * self.width + x) as usize] as f64;
                weighted += a * (y + self.top) as f64;
                total += a;
            }
        }
        if total == 0.0 { 0.0 } else { weighted / total }
    }
}

/// Sum of absolute differences over the union of the two masks.
fn sad(a: &Mask, b: &Mask) -> f64 {
    let left = a.left.min(b.left);
    let top = a.top.min(b.top);
    let right = (a.left + a.width).max(b.left + b.width);
    let bottom = (a.top + a.height).max(b.top + b.height);
    let mut total = 0.0;
    for y in top..bottom {
        for x in left..right {
            total += (a.at(x, y) - b.at(x, y)).abs();
        }
    }
    total
}

fn core_graphics_mask(
    system: &AppleTextSystem,
    font_id: gpui::FontId,
    glyph_id: GlyphId,
    size: f32,
    scale: f32,
    dilation: u8,
    variant_x: u8,
) -> Mask {
    let params = RenderGlyphParams {
        font_id,
        glyph_id,
        font_size: px(size),
        subpixel_variant: gpui::point(variant_x, 0),
        scale_factor: scale,
        is_emoji: false,
        subpixel_rendering: false,
        dilation,
    };
    let bounds = system.glyph_raster_bounds(&params).expect("bounds");
    if bounds.size.width == DevicePixels(0) || bounds.size.height == DevicePixels(0) {
        return Mask {
            left: 0,
            top: 0,
            width: 0,
            height: 0,
            data: Vec::new(),
        };
    }
    let (bitmap_size, data) = system.rasterize_glyph(&params, bounds).expect("raster");
    Mask {
        left: bounds.origin.x.0,
        top: bounds.origin.y.0,
        width: bitmap_size.width.0,
        height: bitmap_size.height.0,
        data,
    }
}

fn swash_mask(
    context: &mut ScaleContext,
    font: FontRef<'_>,
    glyph_id: u16,
    size: f32,
    scale: f32,
    hint: bool,
    embolden: f32,
    offset_x: f32,
) -> Mask {
    let mut scaler = context.builder(font).size(size * scale).hint(hint).build();
    let mut renderer = Render::new(&[Source::Bitmap(StrikeWith::ExactSize), Source::Outline]);
    renderer
        .format(Format::Alpha)
        .offset(Vector::new(offset_x, 0.0))
        .embolden(embolden);
    let image: Option<Image> = renderer.render(&mut scaler, glyph_id);
    match image {
        Some(image) => Mask {
            left: image.placement.left,
            top: -image.placement.top,
            width: image.placement.width as i32,
            height: image.placement.height as i32,
            data: image.data,
        },
        None => Mask {
            left: 0,
            top: 0,
            width: 0,
            height: 0,
            data: Vec::new(),
        },
    }
}

struct Face {
    name: &'static str,
    descriptor: Font,
    bytes: &'static [u8],
}

fn faces() -> Vec<Face> {
    vec![
        Face {
            name: "PlexSans-Regular",
            descriptor: font("IBM Plex Sans"),
            bytes: include_bytes!("../../../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf"),
        },
        Face {
            name: "PlexSans-SemiBold",
            descriptor: Font {
                weight: FontWeight::SEMIBOLD,
                ..font("IBM Plex Sans")
            },
            bytes: include_bytes!("../../../assets/fonts/ibm-plex-sans/IBMPlexSans-SemiBold.ttf"),
        },
        Face {
            name: "Lilex-Regular",
            descriptor: font("Lilex"),
            bytes: include_bytes!("../../../assets/fonts/lilex/Lilex-Regular.ttf"),
        },
    ]
}

fn apple_system() -> AppleTextSystem {
    let system = AppleTextSystem::new();
    system
        .add_fonts(
            faces()
                .into_iter()
                .map(|face| Cow::Borrowed(face.bytes))
                .collect(),
        )
        .expect("add fonts");
    system
}

const EMBOLDEN_STEPS: usize = 41;
fn embolden_at(step: usize) -> f32 {
    step as f32 * 0.02
}

#[test]
#[ignore]
fn measure_core_graphics_against_swash() {
    let apple = apple_system();
    let mut context = ScaleContext::new();
    println!(
        "face size scale dilation | cg_cov | hinted_cov hinted_sad% | unhinted_cov unhinted_sad% | best_e_by_cov cov | best_e_by_sad sad% | centroid dx,dy at best sad"
    );
    for face in faces() {
        let font_id = apple.font_id(&face.descriptor).expect("font id");
        let swash_font = FontRef::from_index(face.bytes, 0).expect("swash font");
        let charmap = swash_font.charmap();
        for &size in &[11.0_f32, 12.0, 13.0, 14.0, 15.0, 16.0, 20.0, 28.0] {
            for &scale in &[1.0_f32, 1.5, 2.0, 3.0] {
                for dilation in 0..=4u8 {
                    let mut cg_cov = 0.0;
                    let mut hinted_cov = 0.0;
                    let mut hinted_sad = 0.0;
                    let mut cov = [0.0f64; EMBOLDEN_STEPS];
                    let mut sads = [0.0f64; EMBOLDEN_STEPS];
                    let mut dx = [0.0f64; EMBOLDEN_STEPS];
                    let mut dy = [0.0f64; EMBOLDEN_STEPS];
                    let mut count = 0.0;
                    for character in SPECIMEN.chars() {
                        let glyph_id = apple
                            .glyph_for_char(font_id, character)
                            .expect("apple glyph");
                        let swash_glyph = charmap.map(character);
                        assert_eq!(glyph_id.0, swash_glyph as u32, "glyph ids differ");
                        let cg =
                            core_graphics_mask(&apple, font_id, glyph_id, size, scale, dilation, 0);
                        cg_cov += cg.sum();
                        let hinted = swash_mask(
                            &mut context,
                            swash_font,
                            swash_glyph,
                            size,
                            scale,
                            true,
                            0.0,
                            0.0,
                        );
                        hinted_cov += hinted.sum();
                        hinted_sad += sad(&cg, &hinted);
                        for step in 0..EMBOLDEN_STEPS {
                            let mask = swash_mask(
                                &mut context,
                                swash_font,
                                swash_glyph,
                                size,
                                scale,
                                false,
                                embolden_at(step),
                                0.0,
                            );
                            cov[step] += mask.sum();
                            sads[step] += sad(&cg, &mask);
                            dx[step] += mask.centroid_x() - cg.centroid_x();
                            dy[step] += mask.centroid_y() - cg.centroid_y();
                        }
                        count += 1.0;
                    }
                    let best_cov = (0..EMBOLDEN_STEPS)
                        .min_by(|a, b| {
                            (cov[*a] - cg_cov)
                                .abs()
                                .total_cmp(&(cov[*b] - cg_cov).abs())
                        })
                        .unwrap_or(0);
                    let best_sad = (0..EMBOLDEN_STEPS)
                        .min_by(|a, b| sads[*a].total_cmp(&sads[*b]))
                        .unwrap_or(0);
                    println!(
                        "{} {size} {scale} d{dilation} | {cg_cov:.1} | {hinted_cov:.1} {:.1}% | {:.1} {:.1}% | e={:.2} {:.1} | e={:.2} {:.1}% | {:+.3},{:+.3}",
                        face.name,
                        100.0 * hinted_sad / cg_cov,
                        cov[0],
                        100.0 * sads[0] / cg_cov,
                        embolden_at(best_cov),
                        cov[best_cov],
                        embolden_at(best_sad),
                        100.0 * sads[best_sad] / cg_cov,
                        dx[best_sad] / count,
                        dy[best_sad] / count,
                    );
                }
            }
        }
    }
}

/// Whether swash's raster offset is in device pixels: the centroid of a glyph drawn half a
/// device pixel to the right should move by 0.5, whatever the scale factor.
#[test]
#[ignore]
fn measure_subpixel_offsets() {
    let apple = apple_system();
    let mut context = ScaleContext::new();
    let face = &faces()[0];
    let font_id = apple.font_id(&face.descriptor).expect("font id");
    let swash_font = FontRef::from_index(face.bytes, 0).expect("swash font");
    let glyph = swash_font.charmap().map('l');
    for &scale in &[1.0_f32, 1.5, 2.0] {
        let cg0 = core_graphics_mask(&apple, font_id, GlyphId(glyph as u32), 14.0, scale, 0, 0);
        let cg2 = core_graphics_mask(&apple, font_id, GlyphId(glyph as u32), 14.0, scale, 0, 2);
        let s0 = swash_mask(
            &mut context,
            swash_font,
            glyph,
            14.0,
            scale,
            false,
            0.0,
            0.0,
        );
        let s_device = swash_mask(
            &mut context,
            swash_font,
            glyph,
            14.0,
            scale,
            false,
            0.0,
            0.5,
        );
        let s_current = swash_mask(
            &mut context,
            swash_font,
            glyph,
            14.0,
            scale,
            false,
            0.0,
            0.5 / scale,
        );
        println!(
            "scale {scale}: CG variant 2 moves 'l' by {:+.3} px; swash offset 0.5 moves it {:+.3}; swash offset 0.5/scale (current code) moves it {:+.3}",
            cg2.centroid_x() - cg0.centroid_x(),
            s_device.centroid_x() - s0.centroid_x(),
            s_current.centroid_x() - s0.centroid_x(),
        );
    }
}

fn blit(
    canvas: &mut image::GrayImage,
    mask: &Mask,
    pen_x: i32,
    baseline: i32,
    light_on_dark: bool,
) {
    for y in 0..mask.height {
        for x in 0..mask.width {
            let (cx, cy) = (pen_x + mask.left + x, baseline + mask.top + y);
            if cx < 0 || cy < 0 || cx >= canvas.width() as i32 || cy >= canvas.height() as i32 {
                continue;
            }
            let a = mask.data[(y * mask.width + x) as usize] as f32 / 255.0;
            let pixel = canvas.get_pixel_mut(cx as u32, cy as u32);
            // Plain alpha blending in display space, as the Metal renderer does.
            let (fg, bg) = if light_on_dark {
                (235.0, pixel.0[0] as f32)
            } else {
                (20.0, pixel.0[0] as f32)
            };
            pixel.0[0] = (fg * a + bg * (1.0 - a)).round() as u8;
        }
    }
}

/// Strips of a sample line: CoreGraphics at each dilation, swash hinted (today's web), and
/// swash unhinted at a few embolden strengths, dark on light and light on dark.
#[test]
#[ignore]
fn write_sample_strips() {
    let out = std::env::var("AZ_STRIPS_DIR").unwrap_or_else(|_| "/tmp/az-mac-text".into());
    std::fs::create_dir_all(&out).expect("out dir");
    let apple = apple_system();
    let mut context = ScaleContext::new();
    for face in faces() {
        let font_id = apple.font_id(&face.descriptor).expect("font id");
        let swash_font = FontRef::from_index(face.bytes, 0).expect("swash font");
        let charmap = swash_font.charmap();
        for &(size, scale) in &[(14.0_f32, 1.0_f32), (14.0, 2.0), (12.0, 1.0), (12.0, 2.0)] {
            let ppem = size * scale;
            let glyph_metrics = swash_font.glyph_metrics(&[]).scale(ppem);
            let line_height = (ppem * 1.6).ceil() as i32;
            let rows: Vec<(String, Box<dyn Fn(&mut ScaleContext, u16) -> Mask>)> = vec![
                (
                    "cg d0".into(),
                    Box::new(|_, g| {
                        core_graphics_mask(&apple, font_id, GlyphId(g as u32), size, scale, 0, 0)
                    }),
                ),
                (
                    "cg d1".into(),
                    Box::new(|_, g| {
                        core_graphics_mask(&apple, font_id, GlyphId(g as u32), size, scale, 1, 0)
                    }),
                ),
                (
                    "cg d2".into(),
                    Box::new(|_, g| {
                        core_graphics_mask(&apple, font_id, GlyphId(g as u32), size, scale, 2, 0)
                    }),
                ),
                (
                    "cg d3".into(),
                    Box::new(|_, g| {
                        core_graphics_mask(&apple, font_id, GlyphId(g as u32), size, scale, 3, 0)
                    }),
                ),
                (
                    "cg d4".into(),
                    Box::new(|_, g| {
                        core_graphics_mask(&apple, font_id, GlyphId(g as u32), size, scale, 4, 0)
                    }),
                ),
                (
                    "swash hinted".into(),
                    Box::new(|c, g| swash_mask(c, swash_font, g, size, scale, true, 0.0, 0.0)),
                ),
                (
                    "swash e0".into(),
                    Box::new(|c, g| swash_mask(c, swash_font, g, size, scale, false, 0.0, 0.0)),
                ),
                (
                    "swash e.1".into(),
                    Box::new(|c, g| swash_mask(c, swash_font, g, size, scale, false, 0.1, 0.0)),
                ),
                (
                    "swash e.2".into(),
                    Box::new(|c, g| swash_mask(c, swash_font, g, size, scale, false, 0.2, 0.0)),
                ),
                (
                    "swash e.3".into(),
                    Box::new(|c, g| swash_mask(c, swash_font, g, size, scale, false, 0.3, 0.0)),
                ),
                (
                    "swash e.4".into(),
                    Box::new(|c, g| swash_mask(c, swash_font, g, size, scale, false, 0.4, 0.0)),
                ),
            ];
            for light_on_dark in [false, true] {
                let width = (ppem * 0.62 * SAMPLE.len() as f32) as u32 + 16;
                let height = (line_height * rows.len() as i32 + 8) as u32;
                let mut canvas = image::GrayImage::from_pixel(
                    width,
                    height,
                    image::Luma([if light_on_dark { 24 } else { 250 }]),
                );
                for (row, (_, render)) in rows.iter().enumerate() {
                    let baseline = line_height * row as i32 + (ppem * 1.15) as i32;
                    let mut pen = 8.0_f32;
                    for character in SAMPLE.chars() {
                        let glyph = charmap.map(character);
                        let mask = render(&mut context, glyph);
                        blit(
                            &mut canvas,
                            &mask,
                            pen.round() as i32,
                            baseline,
                            light_on_dark,
                        );
                        pen += glyph_metrics.advance_width(glyph);
                    }
                }
                let path = format!(
                    "{out}/{}-{size}px-{scale}x-{}.png",
                    face.name,
                    if light_on_dark { "dark" } else { "light" }
                );
                canvas.save(&path).expect("save strip");
                println!(
                    "{path}: rows {:?}",
                    rows.iter()
                        .map(|(name, _)| name.as_str())
                        .collect::<Vec<_>>()
                );
            }
        }
    }
}

/// Rasterizes an unhinted outline emboldened by `(ex, ey)` (swash grows each stem by twice the
/// strength and moves it by the strength), drawn at `offset` (x right, y up).
fn outline_mask(
    context: &mut ScaleContext,
    font: FontRef<'_>,
    glyph_id: u16,
    ppem: f32,
    embolden: (f32, f32),
    offset: (f32, f32),
) -> Mask {
    use swash::zeno::{Mask as ZenoMask, Origin};
    let mut scaler = context.builder(font).size(ppem).hint(false).build();
    let Some(mut outline) = scaler.scale_outline(glyph_id) else {
        return Mask {
            left: 0,
            top: 0,
            width: 0,
            height: 0,
            data: Vec::new(),
        };
    };
    if embolden != (0.0, 0.0) {
        outline.embolden(embolden.0, embolden.1);
    }
    let offset = Vector::new(offset.0, offset.1);
    let (data, placement) = ZenoMask::new(outline.path())
        .format(Format::Alpha)
        .origin(Origin::BottomLeft)
        .offset(offset)
        .render_offset(offset)
        // `placement` needs the mask's size, which only `inspect` computes.
        .inspect(|_, _, _| {})
        .render();
    Mask {
        left: placement.left,
        top: -placement.top,
        width: placement.width as i32,
        height: placement.height as i32,
        data,
    }
}

fn curve(mask: &Mask, gamma: f32) -> Mask {
    Mask {
        left: mask.left,
        top: mask.top,
        width: mask.width,
        height: mask.height,
        data: mask
            .data
            .iter()
            .map(|&a| ((1.0 - (1.0 - a as f32 / 255.0).powf(gamma)) * 255.0).round() as u8)
            .collect(),
    }
}

/// Basic facts the fit relies on: which way swash's offset and embolden move a glyph.
#[test]
#[ignore]
fn measure_swash_conventions() {
    let mut context = ScaleContext::new();
    let face = &faces()[0];
    let swash_font = FontRef::from_index(face.bytes, 0).expect("swash font");
    let apple = apple_system();
    let font_id = apple.font_id(&face.descriptor).expect("font id");
    for character in ['l', 'o', 'H'] {
        let glyph = swash_font.charmap().map(character);
        let base = outline_mask(
            &mut context,
            swash_font,
            glyph,
            28.0,
            (0.0, 0.0),
            (0.0, 0.0),
        );
        let moved = outline_mask(
            &mut context,
            swash_font,
            glyph,
            28.0,
            (0.0, 0.0),
            (0.5, 0.5),
        );
        let bold = outline_mask(
            &mut context,
            swash_font,
            glyph,
            28.0,
            (0.2, 0.2),
            (0.0, 0.0),
        );
        let via_render = swash_mask(&mut context, swash_font, glyph, 28.0, 1.0, false, 0.0, 0.0);
        println!(
            "'{character}': offset (0.5, 0.5) moves centroid ({:+.3}, {:+.3}) raster; embolden 0.2 moves it ({:+.3}, {:+.3}) and coverage {:.1} -> {:.1}; Render and zeno agree: {}",
            moved.centroid_x() - base.centroid_x(),
            moved.centroid_y() - base.centroid_y(),
            bold.centroid_x() - base.centroid_x(),
            bold.centroid_y() - base.centroid_y(),
            base.sum(),
            bold.sum(),
            sad(&base, &via_render) == 0.0,
        );
        for &(size, scale) in &[
            (12.0_f32, 1.0_f32),
            (14.0, 1.0),
            (16.0, 1.0),
            (14.0, 2.0),
            (16.0, 3.0),
        ] {
            let cg = core_graphics_mask(&apple, font_id, GlyphId(glyph as u32), size, scale, 0, 0);
            let plain = outline_mask(
                &mut context,
                swash_font,
                glyph,
                size * scale,
                (0.0, 0.0),
                (0.0, 0.0),
            );
            println!(
                "    {size}px x{scale}: CG d0 centroid minus swash unhinted: ({:+.3}, {:+.3}); bounds CG l{} t{} w{} h{} / swash l{} t{} w{} h{}",
                cg.centroid_x() - plain.centroid_x(),
                cg.centroid_y() - plain.centroid_y(),
                cg.left,
                cg.top,
                cg.width,
                cg.height,
                plain.left,
                plain.top,
                plain.width,
                plain.height,
            );
        }
    }
}

/// For each face, pixel size and dilation level: the emboldening (and coverage curve) of an
/// unhinted, re-centred swash outline that is closest to CoreGraphics, by the sum of absolute
/// differences over the specimen.
#[test]
#[ignore]
fn fit_core_graphics() {
    let apple = apple_system();
    let mut context = ScaleContext::new();
    const STEPS: usize = 18;
    const RATIOS: [f32; 2] = [1.0, 1.25];
    const GAMMAS: [f32; 3] = [1.0, 1.2, 1.4];
    const SHIFTS: [f32; 4] = [0.0, 0.1, 0.2, 0.3];
    println!(
        "face ppem dilation | cg_cov | plain sad% | best: ex ratio gamma up sad% cov | best with ratio 1 gamma 1: ex up sad% cov"
    );
    for face in faces() {
        let font_id = apple.font_id(&face.descriptor).expect("font id");
        let swash_font = FontRef::from_index(face.bytes, 0).expect("swash font");
        let charmap = swash_font.charmap();
        for &(size, scale) in &[
            (11.0_f32, 1.0_f32),
            (12.0, 1.0),
            (13.0, 1.0),
            (14.0, 1.0),
            (15.0, 1.0),
            (16.0, 1.0),
            (12.0, 1.5),
            (14.0, 1.5),
            (16.0, 1.5),
            (12.0, 2.0),
            (13.0, 2.0),
            (14.0, 2.0),
            (16.0, 2.0),
            (12.0, 3.0),
            (14.0, 3.0),
            (16.0, 3.0),
            (28.0, 2.0),
            (28.0, 3.0),
        ] {
            let ppem = size * scale;
            // sads[step][ratio][gamma][shift]
            let mut sads = vec![[[[0.0f64; SHIFTS.len()]; GAMMAS.len()]; RATIOS.len()]; STEPS * 5];
            let mut covs = vec![[[[0.0f64; SHIFTS.len()]; GAMMAS.len()]; RATIOS.len()]; STEPS * 5];
            let mut cg_cov = [0.0f64; 5];
            for character in SPECIMEN.chars() {
                let glyph = charmap.map(character);
                let cg: Vec<Mask> = (0..=4u8)
                    .map(|d| {
                        core_graphics_mask(
                            &apple,
                            font_id,
                            GlyphId(glyph as u32),
                            size,
                            scale,
                            d,
                            0,
                        )
                    })
                    .collect();
                for d in 0..5 {
                    cg_cov[d] += cg[d].sum();
                }
                for step in 0..STEPS {
                    let ex = step as f32 * 0.02;
                    for (r, ratio) in RATIOS.iter().enumerate() {
                        let ey = ex * ratio;
                        for (s, shift) in SHIFTS.iter().enumerate() {
                            // Undo embolden's shift (right and up by the strength), then move
                            // up by `shift` device pixels.
                            let mask = outline_mask(
                                &mut context,
                                swash_font,
                                glyph,
                                ppem,
                                (ex, ey),
                                (-ex, -ey + shift),
                            );
                            for (g, gamma) in GAMMAS.iter().enumerate() {
                                let curved = if *gamma == 1.0 {
                                    None
                                } else {
                                    Some(curve(&mask, *gamma))
                                };
                                let mask = curved.as_ref().unwrap_or(&mask);
                                for d in 0..5 {
                                    sads[d * STEPS + step][r][g][s] += sad(&cg[d], mask);
                                    covs[d * STEPS + step][r][g][s] += mask.sum();
                                }
                            }
                        }
                    }
                }
            }
            for d in 0..5 {
                let mut best = (f64::MAX, 0, 0, 0, 0);
                let mut best_simple = (f64::MAX, 0, 0);
                for step in 0..STEPS {
                    for r in 0..RATIOS.len() {
                        for g in 0..GAMMAS.len() {
                            for s in 0..SHIFTS.len() {
                                let value = sads[d * STEPS + step][r][g][s];
                                if value < best.0 {
                                    best = (value, step, r, g, s);
                                }
                                if r == 0 && g == 0 && value < best_simple.0 {
                                    best_simple = (value, step, s);
                                }
                            }
                        }
                    }
                }
                println!(
                    "{} {ppem} d{d} | {:.1} | {:.1}% | ex={:.2} r={} g={} up={} {:.1}% {:.1} | ex={:.2} up={} {:.1}% {:.1}",
                    face.name,
                    cg_cov[d],
                    100.0 * sads[d * STEPS][0][0][0] / cg_cov[d],
                    best.1 as f32 * 0.02,
                    RATIOS[best.2],
                    GAMMAS[best.3],
                    SHIFTS[best.4],
                    100.0 * best.0 / cg_cov[d],
                    covs[d * STEPS + best.1][best.2][best.3][best.4],
                    best_simple.1 as f32 * 0.02,
                    SHIFTS[best_simple.2],
                    100.0 * best_simple.0 / cg_cov[d],
                    covs[d * STEPS + best_simple.1][0][0][best_simple.2],
                );
            }
        }
    }
}

/// The coverage of each row and column of a few glyphs, to see where CoreGraphics puts ink
/// that an exact-area rasterizer doesn't.
#[test]
#[ignore]
fn dump_rows() {
    let apple = apple_system();
    let mut context = ScaleContext::new();
    let face = &faces()[0];
    let font_id = apple.font_id(&face.descriptor).expect("font id");
    let swash_font = FontRef::from_index(face.bytes, 0).expect("swash font");
    for character in ['H', 'l', 'x', 'o'] {
        let glyph = swash_font.charmap().map(character);
        for &size in &[12.0_f32, 13.0, 14.0, 15.0, 16.0, 18.0, 21.0, 24.0, 28.0] {
            let cg = core_graphics_mask(&apple, font_id, GlyphId(glyph as u32), size, 1.0, 0, 0);
            let plain = outline_mask(
                &mut context,
                swash_font,
                glyph,
                size,
                (0.0, 0.0),
                (0.0, 0.0),
            );
            let rows = |mask: &Mask| -> String {
                (-(size as i32) - 1..5)
                    .map(|y| {
                        let sum: f64 = (mask.left..mask.left + mask.width)
                            .map(|x| mask.at(x, y))
                            .sum();
                        format!("{y}:{sum:.2}")
                    })
                    .filter(|entry| !entry.ends_with(":0.00"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let columns = |mask: &Mask| -> String {
                (mask.left - 1..mask.left + mask.width + 1)
                    .map(|x| {
                        let sum: f64 = (mask.top..mask.top + mask.height)
                            .map(|y| mask.at(x, y))
                            .sum();
                        format!("{x}:{sum:.2}")
                    })
                    .filter(|entry| !entry.ends_with(":0.00"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let hinted = swash_mask(&mut context, swash_font, glyph, size, 1.0, true, 0.0, 0.0);
            println!(
                "'{character}' {size}px\n  CG     rows {}\n  swash  rows {}\n  hinted rows {}\n  CG     cols {}\n  swash  cols {}\n  hinted cols {}",
                rows(&cg),
                rows(&plain),
                rows(&hinted),
                columns(&cg),
                columns(&plain),
                columns(&hinted)
            );
        }
    }
}
