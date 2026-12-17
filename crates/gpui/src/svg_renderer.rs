use crate::{
    AssetSource, DevicePixels, IsZero, RenderImage, Result, SharedString, Size, size,
    swap_rgba_pa_to_bgra,
};
use gpui_util::collections::FxHashMap;
use icu_properties::{CodePointSetData, props::EmojiPresentation};
use image::Frame;
use parking_lot::Mutex;
use resvg::tiny_skia::Pixmap;
use smallvec::SmallVec;
use std::{
    hash::Hash,
    path::Path,
    sync::{Arc, LazyLock, OnceLock},
};

#[cfg(target_os = "macos")]
const EMOJI_FONT_FAMILIES: &[&str] = &["Apple Color Emoji", ".AppleColorEmojiUI"];

#[cfg(target_os = "windows")]
const EMOJI_FONT_FAMILIES: &[&str] = &["Segoe UI Emoji", "Segoe UI Symbol"];

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
const EMOJI_FONT_FAMILIES: &[&str] = &[
    "Noto Color Emoji",
    "Emoji One",
    "Twitter Color Emoji",
    "JoyPixels",
];

#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "linux",
    target_os = "freebsd",
)))]
const EMOJI_FONT_FAMILIES: &[&str] = &[];

fn is_emoji_presentation(c: char) -> bool {
    CodePointSetData::new::<EmojiPresentation>().contains(c)
}

fn font_has_char(db: &usvg::fontdb::Database, id: usvg::fontdb::ID, ch: char) -> bool {
    db.with_face_data(id, |font_data, face_index| {
        ttf_parser::Face::parse(font_data, face_index)
            .ok()
            .and_then(|face| face.glyph_index(ch))
            .is_some()
    })
    .unwrap_or(false)
}

fn select_emoji_font(
    ch: char,
    fonts: &[usvg::fontdb::ID],
    db: &usvg::fontdb::Database,
    families: &[&str],
) -> Option<usvg::fontdb::ID> {
    for family_name in families {
        let query = usvg::fontdb::Query {
            families: &[usvg::fontdb::Family::Name(family_name)],
            weight: usvg::fontdb::Weight(400),
            stretch: usvg::fontdb::Stretch::Normal,
            style: usvg::fontdb::Style::Normal,
        };

        let Some(id) = db.query(&query) else {
            continue;
        };

        if fonts.contains(&id) || !font_has_char(db, id, ch) {
            continue;
        }

        return Some(id);
    }

    None
}

/// Scale used when supersampling SVGs.
pub const SMOOTH_SVG_SCALE_FACTOR: f32 = 2.;

#[derive(Clone, PartialEq, Hash, Eq)]
#[expect(missing_docs)]
pub struct RenderSvgParams {
    pub path: SharedString,
    pub size: Size<DevicePixels>,
}

#[derive(Clone)]
/// A struct holding everything necessary to render SVGs.
pub struct SvgRenderer {
    asset_source: Arc<dyn AssetSource>,
    usvg_options: Arc<usvg::Options<'static>>,
}

/// A parsed SVG document that can be rasterized at any scale.
///
/// Produced by [`SvgRenderer::parse_svg`] and rasterized by
/// [`SvgRenderer::render_parsed`]. Parsing resolves fonts and converts text
/// to paths, so callers that need to rasterize the same SVG at multiple
/// scales should retain this value to avoid re-paying the parse cost.
pub struct ParsedSvg {
    tree: usvg::Tree,
    contains_raster_image: bool,
}

/// The font of an SVG `<text>` element, as the values of its presentation attributes.
#[derive(Clone, Copy, Debug)]
pub struct SvgTextFont<'a> {
    /// The `font-family` list.
    pub family: &'a str,
    /// The `font-size`, in pixels.
    pub size: f32,
    /// The `font-weight`.
    pub weight: &'a str,
    /// The `font-style`.
    pub style: &'a str,
}

/// The size in which to rasterize the SVG.
#[derive(Clone, Copy)]
pub enum SvgSize {
    /// A width in device pixels. The SVG retains its aspect ratio.
    Size(Size<DevicePixels>),
    /// An exact width and height in device pixels.
    ExactSize(Size<DevicePixels>),
    /// A logical scaling factor to apply to the size provided by the SVG.
    ScaleFactor(f32),
}

impl From<f32> for SvgSize {
    fn from(scale_factor: f32) -> Self {
        Self::ScaleFactor(scale_factor)
    }
}

impl SvgRenderer {
    /// Creates a new SVG renderer with the provided asset source.
    pub fn new(asset_source: Arc<dyn AssetSource>) -> Self {
        static SYSTEM_FONT_DB: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            Arc::new(db)
        });

        // Build the enriched font DB lazily on first SVG render rather than
        // eagerly at construction time. This avoids the expensive deep-clone
        // of the system font database for code paths that never render SVGs
        // (e.g. tests).
        let enriched_fontdb = Arc::new(OnceLock::<Mutex<FontDatabase>>::new());

        let default_font_resolver = usvg::FontResolver::default_font_selector();
        let font_resolver = Box::new({
            let asset_source = asset_source.clone();
            let enriched_fontdb = enriched_fontdb.clone();
            move |font: &usvg::Font, db: &mut Arc<usvg::fontdb::Database>| {
                let fontdb = enriched_fontdb.get_or_init(|| {
                    let mut db = (**SYSTEM_FONT_DB).clone();
                    load_bundled_fonts(&*asset_source, &mut db);
                    fix_generic_font_families(&mut db);
                    Mutex::new(FontDatabase {
                        database: Arc::new(db),
                        owned_faces: FxHashMap::default(),
                        remaining_owned_bytes: MAX_OWNED_FONT_BYTES,
                        fallback_faces: FxHashMap::default(),
                    })
                });
                if db.is_empty() {
                    *db = fontdb.lock().database.clone();
                }
                let id = default_font_resolver(font, db).or_else(|| {
                    // fontdb doesn't recognize CSS system font keywords like "system-ui"
                    // or "ui-sans-serif", so fall back to sans-serif before any face.
                    let sans_query = usvg::fontdb::Query {
                        families: &[usvg::fontdb::Family::SansSerif],
                        ..Default::default()
                    };
                    db.query(&sans_query)
                        .or_else(|| db.faces().next().map(|f| f.id))
                })?;
                Some(fontdb.lock().owned_face(db, id))
            }
        });
        let default_fallback_selection = usvg::FontResolver::default_fallback_selector();
        let fallback_selection = Box::new(
            move |ch: char, fonts: &[usvg::fontdb::ID], db: &mut Arc<usvg::fontdb::Database>| {
                let mut select = |fonts: &[usvg::fontdb::ID]| {
                    if is_emoji_presentation(ch) {
                        if let Some(id) =
                            select_emoji_font(ch, fonts, db.as_ref(), EMOJI_FONT_FAMILIES)
                        {
                            return Some(id);
                        }
                    }

                    default_fallback_selection(ch, fonts, db)
                };
                let Some(fontdb) = enriched_fontdb.get() else {
                    return select(fonts);
                };
                let face = cached_fallback_face(fontdb, ch, fonts, select)?;
                let owned_face = fontdb.lock().owned_face(db, face);
                Some(if fonts.contains(&owned_face) {
                    face
                } else {
                    owned_face
                })
            },
        );
        let options = usvg::Options {
            font_resolver: usvg::FontResolver {
                select_font: font_resolver,
                select_fallback: fallback_selection,
            },
            ..Default::default()
        };
        Self {
            asset_source,
            usvg_options: Arc::new(options),
        }
    }

    /// Parses SVG data into a [`ParsedSvg`] that can be rasterized at any scale.
    pub fn parse_svg(&self, bytes: &[u8]) -> Result<ParsedSvg, usvg::Error> {
        let tree = usvg::Tree::from_data(bytes, &self.usvg_options)?;
        let contains_raster_image = contains_raster_image(tree.root());
        Ok(ParsedSvg {
            tree,
            contains_raster_image,
        })
    }

    /// Returns the advance of `text` drawn by this renderer as a single line of SVG `<text>`.
    pub fn measure_text_width(
        &self,
        text: &str,
        font: &SvgTextFont<'_>,
    ) -> Result<f32, usvg::Error> {
        let mut svg = String::from(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><text xml:space="preserve" text-decoration="underline" font-family=""#,
        );
        push_xml_escaped(&mut svg, font.family);
        svg.push_str(r#"" font-weight=""#);
        push_xml_escaped(&mut svg, font.weight);
        svg.push_str(r#"" font-style=""#);
        push_xml_escaped(&mut svg, font.style);
        let size = font.size;
        svg.push_str(&format!(r#"" font-size="{size}">"#));
        push_xml_escaped(&mut svg, text);
        svg.push_str("</text></svg>");

        let tree = usvg::Tree::from_str(&svg, &self.usvg_options)?;
        Ok(underline_width(tree.root()))
    }

    /// Rasterizes a previously parsed SVG into an image buffer.
    pub fn render_parsed(
        &self,
        svg: &ParsedSvg,
        size: impl Into<SvgSize>,
    ) -> Result<Arc<RenderImage>, usvg::Error> {
        rasterize_image(&svg.tree, size.into()).map(Arc::new)
    }

    /// Renders the given bytes into an image buffer.
    ///
    /// Vector-only SVGs are rasterized again at their painted size. SVGs containing
    /// raster images reuse the initial bitmap to avoid decoding them during paint.
    pub fn render_single_frame(
        &self,
        bytes: &[u8],
        scale_factor: f32,
    ) -> Result<Arc<RenderImage>, usvg::Error> {
        self.parse_svg(bytes)?.into_image(scale_factor)
    }

    pub(crate) fn render_alpha_mask(
        &self,
        params: &RenderSvgParams,
        bytes: Option<&[u8]>,
    ) -> Result<Option<(Size<DevicePixels>, Vec<u8>)>> {
        anyhow::ensure!(!params.size.is_zero(), "can't render at a zero size");

        let render_pixmap = |bytes| {
            let pixmap = self.render_pixmap(bytes, SvgSize::Size(params.size))?;

            // Convert the pixmap's pixels into an alpha mask.
            let size = Size::new(
                DevicePixels(pixmap.width() as i32),
                DevicePixels(pixmap.height() as i32),
            );
            let alpha_mask = pixmap
                .pixels()
                .iter()
                .map(|p| p.alpha())
                .collect::<Vec<_>>();

            Ok(Some((size, alpha_mask)))
        };

        if let Some(bytes) = bytes {
            render_pixmap(bytes)
        } else if let Some(bytes) = self.asset_source.load(&params.path)? {
            render_pixmap(&bytes)
        } else {
            Ok(None)
        }
    }

    fn render_pixmap(&self, bytes: &[u8], size: SvgSize) -> Result<Pixmap, usvg::Error> {
        let tree = usvg::Tree::from_data(bytes, &self.usvg_options)?;
        rasterize_tree(&tree, size)
    }
}

impl ParsedSvg {
    pub(crate) fn into_image(self, scale_factor: f32) -> Result<Arc<RenderImage>, usvg::Error> {
        let mut image = rasterize_image(&self.tree, SvgSize::ScaleFactor(scale_factor))?;
        if !self.contains_raster_image {
            image.svg = Some(Arc::new(self));
        }
        Ok(Arc::new(image))
    }

    /// Dimensions of the atlas tile, limited to 64 MiB and the pixmap side limit.
    pub(crate) fn paint_raster_size(requested_size: Size<DevicePixels>) -> Size<DevicePixels> {
        const MAX_PAINT_PIXELS: f64 = 4096.0 * 4096.0;
        let pixels = f64::from(requested_size.width.0) * f64::from(requested_size.height.0);
        let requested_size = if pixels > MAX_PAINT_PIXELS {
            let scale = (MAX_PAINT_PIXELS / pixels).sqrt();
            requested_size.map(|length| DevicePixels((f64::from(length.0) * scale).max(1.0) as i32))
        } else {
            requested_size
        };
        let (width, height) = cap_pixmap_sides(
            requested_size.width.0 as f32,
            requested_size.height.0 as f32,
        );
        size(DevicePixels(width as i32), DevicePixels(height as i32))
    }

    /// Rasterizes in straight BGRA for the image atlas.
    pub(crate) fn rasterize_for_paint(
        &self,
        requested_size: Size<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>), usvg::Error> {
        const MAX_SUPERSAMPLED_PIXELS: i64 = 256 * 256;
        let requested_size = Self::paint_raster_size(requested_size);
        let pixels = i64::from(requested_size.width.0) * i64::from(requested_size.height.0);
        let factor = SMOOTH_SVG_SCALE_FACTOR as i32;
        let supersample = pixels <= MAX_SUPERSAMPLED_PIXELS
            && requested_size.width.0.max(requested_size.height.0) <= MAX_SIZE as i32 / factor;
        let sample_size = if supersample {
            requested_size.map(|length| DevicePixels(length.0 * factor))
        } else {
            requested_size
        };
        let pixmap = rasterize_tree(&self.tree, SvgSize::ExactSize(sample_size))?;
        let mut bytes = if supersample {
            downsample_premultiplied(pixmap.data(), pixmap.width() as usize)
        } else {
            pixmap.take()
        };
        convert_to_bgra(&mut bytes);
        Ok((requested_size, bytes))
    }
}

/// Whether the tree draws a bitmap anywhere, including in masks, clip paths, filters and
/// patterns, which would have to be decoded again whenever the tree is rasterized.
fn contains_raster_image(group: &usvg::Group) -> bool {
    let in_clip_paths = std::iter::successors(group.clip_path(), |clip| clip.clip_path())
        .any(|clip| contains_raster_image(clip.root()));
    let in_masks = std::iter::successors(group.mask(), |mask| mask.mask())
        .any(|mask| contains_raster_image(mask.root()));
    let in_filters = group
        .filters()
        .iter()
        .flat_map(|filter| filter.primitives())
        .any(|primitive| match primitive.kind() {
            usvg::filter::Kind::Image(image) => contains_raster_image(image.root()),
            _ => false,
        });
    in_clip_paths
        || in_masks
        || in_filters
        || group.children().iter().any(|node| match node {
            usvg::Node::Group(group) => contains_raster_image(group),
            usvg::Node::Image(image) => match image.kind() {
                usvg::ImageKind::SVG(tree) => contains_raster_image(tree.root()),
                usvg::ImageKind::JPEG(_)
                | usvg::ImageKind::PNG(_)
                | usvg::ImageKind::GIF(_)
                | usvg::ImageKind::WEBP(_) => true,
            },
            usvg::Node::Path(path) => [
                path.fill().map(usvg::Fill::paint),
                path.stroke().map(usvg::Stroke::paint),
            ]
            .into_iter()
            .flatten()
            .any(|paint| match paint {
                usvg::Paint::Pattern(pattern) => contains_raster_image(pattern.root()),
                _ => false,
            }),
            usvg::Node::Text(text) => contains_raster_image(text.flattened()),
        })
}

fn rasterize_image(tree: &usvg::Tree, size: SvgSize) -> Result<RenderImage, usvg::Error> {
    let (size, image_scale_factor) = match size {
        SvgSize::Size(size) => (SvgSize::Size(size), 1.0),
        SvgSize::ExactSize(size) => (SvgSize::ExactSize(size), 1.0),
        SvgSize::ScaleFactor(scale_factor) => (
            SvgSize::ScaleFactor(scale_factor * SMOOTH_SVG_SCALE_FACTOR),
            SMOOTH_SVG_SCALE_FACTOR,
        ),
    };
    let pixmap = rasterize_tree(tree, size)?;
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut rgba = pixmap.take();
    convert_to_bgra(&mut rgba);
    let buffer =
        image::ImageBuffer::from_raw(width, height, rgba).ok_or(usvg::Error::InvalidSize)?;
    let mut image = RenderImage::new(SmallVec::from_const([Frame::new(buffer)]));
    image.scale_factor = image_scale_factor;
    Ok(image)
}

/// Averages each 2x2 block of premultiplied RGBA pixels into one pixel.
///
/// Averaging premultiplied values weighs each color by its coverage, so transparent pixels
/// don't darken the edge and two colors separated by a gap don't muddy each other.
fn downsample_premultiplied(rgba: &[u8], width: usize) -> Vec<u8> {
    const { assert!(SMOOTH_SVG_SCALE_FACTOR == 2.) }
    let row = width * 4;
    let mut out = vec![0; rgba.len() / 4];
    for (rows, out_row) in rgba
        .chunks_exact(row * 2)
        .zip(out.chunks_exact_mut(row / 2))
    {
        let (top, bottom) = rows.split_at(row);
        for ((top, bottom), pixel) in top
            .chunks_exact(8)
            .zip(bottom.chunks_exact(8))
            .zip(out_row.chunks_exact_mut(4))
        {
            for channel in 0..4 {
                let sum = u16::from(top[channel])
                    + u16::from(top[channel + 4])
                    + u16::from(bottom[channel])
                    + u16::from(bottom[channel + 4]);
                pixel[channel] = ((sum + 2) / 4) as u8;
            }
        }
    }
    out
}

fn convert_to_bgra(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        swap_rgba_pa_to_bgra(pixel);
    }
}

/// Limit pixmap dimensions to avoid texture allocation panics (zed#56466).
const MAX_SIZE: f32 = 8192.0;

/// Scales sides over the limit down, flooring each so the transform doesn't push content off
/// the pixmap's far edge, and keeping each at least one pixel so a thin side stays visible.
fn cap_pixmap_sides(width: f32, height: f32) -> (f32, f32) {
    if width.max(height) <= MAX_SIZE || width <= 0.0 || height <= 0.0 {
        return (width, height);
    }
    let scale = MAX_SIZE / width.max(height);
    (
        (width * scale).floor().max(1.0),
        (height * scale).floor().max(1.0),
    )
}

fn rasterize_tree(tree: &usvg::Tree, size: SvgSize) -> Result<Pixmap, usvg::Error> {
    let svg_size = tree.size();
    let (width, height) = match size {
        SvgSize::Size(size) => {
            let scale = i32::from(size.width) as f32 / svg_size.width();
            (svg_size.width() * scale, svg_size.height() * scale)
        }
        SvgSize::ExactSize(size) => (i32::from(size.width) as f32, i32::from(size.height) as f32),
        SvgSize::ScaleFactor(scale) => (svg_size.width() * scale, svg_size.height() * scale),
    };

    if width > MAX_SIZE {
        log::warn!("Attempted to render pixmap where width ({width}) > MAX_SIZE ({MAX_SIZE})");
    }
    if height > MAX_SIZE {
        log::warn!("Attempted to render pixmap where height ({height}) > MAX_SIZE ({MAX_SIZE})");
    }
    let (width, height) = cap_pixmap_sides(width, height);

    // Render the SVG to a pixmap with the specified width and height.
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width as u32, height as u32)
        .ok_or(usvg::Error::InvalidSize)?;

    let transform = resvg::tiny_skia::Transform::from_scale(
        width / svg_size.width(),
        height / svg_size.height(),
    );

    resvg::render(tree, transform, &mut pixmap.as_mut());

    Ok(pixmap)
}

const MAX_OWNED_FONT_BYTES: u64 = 64 * 1024 * 1024;

struct FontDatabase {
    database: Arc<usvg::fontdb::Database>,
    owned_faces: FxHashMap<usvg::fontdb::ID, usvg::fontdb::ID>,
    remaining_owned_bytes: u64,
    fallback_faces: FxHashMap<(usvg::fontdb::ID, char), Option<usvg::fontdb::ID>>,
}

impl FontDatabase {
    fn owned_face(
        &mut self,
        db: &mut Arc<usvg::fontdb::Database>,
        id: usvg::fontdb::ID,
    ) -> usvg::fontdb::ID {
        let Some(usvg::fontdb::Source::File(path)) = db.face(id).map(|face| face.source.clone())
        else {
            return id;
        };
        if !self.owned_faces.contains_key(&id) {
            self.own_font_file(&path);
        }
        *db = self.database.clone();
        self.owned_faces.get(&id).copied().unwrap_or(id)
    }

    fn own_font_file(&mut self, path: &Path) {
        let file_faces = self
            .database
            .faces()
            .filter(|face| {
                matches!(&face.source, usvg::fontdb::Source::File(face_path) if face_path == path)
            })
            .map(|face| (face.id, face.index))
            .collect::<Vec<_>>();
        let remaining_owned_bytes = self.remaining_owned_bytes;
        let data = std::fs::metadata(path).and_then(|metadata| {
            (metadata.len() <= remaining_owned_bytes)
                .then(|| std::fs::read(path))
                .transpose()
        });
        let owned_ids = match data {
            Ok(Some(data)) if data.len() as u64 <= remaining_owned_bytes => {
                let size = data.len() as u64;
                let owned_ids = Arc::make_mut(&mut self.database)
                    .load_font_source(usvg::fontdb::Source::Binary(Arc::new(data)));
                if !owned_ids.is_empty() {
                    self.remaining_owned_bytes -= size;
                }
                owned_ids
            }
            Ok(_) => Default::default(),
            Err(error) => {
                log::warn!("Failed to read font {path:?}: {error}");
                Default::default()
            }
        };
        for (id, index) in file_faces {
            let owned_id = owned_ids
                .iter()
                .copied()
                .find(|owned_id| {
                    self.database
                        .face(*owned_id)
                        .is_some_and(|face| face.index == index)
                })
                .unwrap_or(id);
            self.owned_faces.insert(id, owned_id);
        }
    }
}

const MAX_CACHED_FALLBACK_FACES: usize = 16 * 1024;

fn cached_fallback_face(
    fontdb: &Mutex<FontDatabase>,
    ch: char,
    fonts: &[usvg::fontdb::ID],
    mut select: impl FnMut(&[usvg::fontdb::ID]) -> Option<usvg::fontdb::ID>,
) -> Option<usvg::fontdb::ID> {
    let Some(base) = fonts.first() else {
        return select(fonts);
    };
    let key = (*base, ch);
    let cached_face = fontdb.lock().fallback_faces.get(&key).copied();
    let face = match cached_face {
        Some(face) => face,
        None => {
            let face = select(&fonts[..1]);
            let fallback_faces = &mut fontdb.lock().fallback_faces;
            if fallback_faces.len() < MAX_CACHED_FALLBACK_FACES {
                fallback_faces.insert(key, face);
            }
            face
        }
    };
    match face {
        Some(face) if fonts.contains(&face) => select(fonts),
        face => face,
    }
}

fn underline_width(group: &usvg::Group) -> f32 {
    group.children().iter().fold(0., |width, node| {
        width
            + match node {
                usvg::Node::Text(text) => text
                    .layouted()
                    .iter()
                    .filter_map(|span| span.underline.as_ref())
                    .fold(0., |width, underline| {
                        width + underline.data().bounds().width()
                    }),
                usvg::Node::Group(group) => underline_width(group),
                usvg::Node::Path(_) | usvg::Node::Image(_) => 0.,
            }
    })
}

fn push_xml_escaped(xml: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '&' => xml.push_str("&amp;"),
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '"' => xml.push_str("&quot;"),
            '\t' | '\n' | '\r' => xml.push(character),
            '\u{0}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            _ => xml.push(character),
        }
    }
}

fn load_bundled_fonts(asset_source: &dyn AssetSource, db: &mut usvg::fontdb::Database) {
    let font_paths = [
        "fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf",
        "fonts/lilex/Lilex-Regular.ttf",
    ];
    for path in font_paths {
        match asset_source.load(path) {
            Ok(Some(data)) => db.load_font_data(data.into_owned()),
            Ok(None) => log::warn!("Bundled font not found: {path}"),
            Err(error) => log::warn!("Failed to load bundled font {path}: {error}"),
        }
    }
}

// fontdb defaults generic families to Microsoft fonts ("Arial", "Times New Roman")
// which aren't installed on most Linux systems. fontconfig normally overrides these,
// but when it fails the defaults remain and all generic family queries return None.
fn fix_generic_font_families(db: &mut usvg::fontdb::Database) {
    use usvg::fontdb::{Family, Query};

    let families_and_fallbacks: &[(Family<'_>, &str)] = &[
        (Family::SansSerif, "IBM Plex Sans"),
        // No serif font bundled; use sans-serif as best available fallback.
        (Family::Serif, "IBM Plex Sans"),
        (Family::Monospace, "Lilex"),
        (Family::Cursive, "IBM Plex Sans"),
        (Family::Fantasy, "IBM Plex Sans"),
    ];

    for (family, fallback_name) in families_and_fallbacks {
        let query = Query {
            families: &[*family],
            ..Default::default()
        };
        if db.query(&query).is_none() {
            match family {
                Family::SansSerif => db.set_sans_serif_family(*fallback_name),
                Family::Serif => db.set_serif_family(*fallback_name),
                Family::Monospace => db.set_monospace_family(*fallback_name),
                Family::Cursive => db.set_cursive_family(*fallback_name),
                Family::Fantasy => db.set_fantasy_family(*fallback_name),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context as _;
    use std::{borrow::Cow, cell::Cell};
    use usvg::fontdb::{Database, Family, Query};

    const IBM_PLEX_REGULAR: &[u8] =
        include_bytes!("../../../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf");
    const LILEX_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/lilex/Lilex-Regular.ttf");

    #[test]
    fn renders_parsed_svg_at_requested_size() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let svg = renderer.parse_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="24pt" height="12pt"></svg>"#,
        )?;
        let requested_size = Size::new(DevicePixels(24), DevicePixels(12));
        let image = renderer.render_parsed(&svg, SvgSize::ExactSize(requested_size))?;

        assert_eq!(image.size(0), requested_size);
        Ok(())
    }

    #[test]
    fn svg_raster_averages_colors_by_coverage() -> Result<()> {
        // Red and blue each cover a quarter of the one pixel; the rest is transparent.
        let image = SvgRenderer::new(Arc::new(())).render_single_frame(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="1" height="1" fill="#ff0000"/><rect x="1" width="1" height="1" fill="#0000ff"/></svg>"##,
            1.0,
        )?;
        let (_, pixel) = image
            .svg
            .as_ref()
            .context("a vector-only SVG keeps its document")?
            .rasterize_for_paint(Size::new(DevicePixels(1), DevicePixels(1)))?;

        // An even mix of red and blue at half alpha, in BGRA: not darkened by the
        // transparent half.
        assert!(
            pixel[0].abs_diff(128) <= 1 && pixel[1] == 0 && pixel[2].abs_diff(128) <= 1,
            "{pixel:?}"
        );
        assert_eq!(pixel[3], 128);
        Ok(())
    }

    #[test]
    fn wide_svg_supersamples_within_the_pixel_budget() -> Result<()> {
        let svg = SvgRenderer::new(Arc::new(())).parse_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="512" height="128"><rect width=".5" height=".5"/><rect x=".5" y=".5" width=".5" height=".5"/></svg>"#,
        )?;
        let target = Size::new(DevicePixels(512), DevicePixels(128));
        let (dimensions, bytes) = svg.rasterize_for_paint(target)?;
        assert_eq!(dimensions, target);
        assert_eq!(bytes[3], 128);
        Ok(())
    }

    #[test]
    fn large_svg_raster_has_the_requested_size() -> Result<()> {
        // Large rasters skip supersampling, so they take a different path than icons.
        let image = SvgRenderer::new(Arc::new(())).render_single_frame(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="1" height="2" fill="#ff0000"/></svg>"##,
            1.0,
        )?;
        let size = Size::new(DevicePixels(257), DevicePixels(300));
        let (raster_size, bytes) = image
            .svg
            .as_ref()
            .context("a vector-only SVG keeps its document")?
            .rasterize_for_paint(size)?;

        assert_eq!(raster_size, size);
        assert_eq!(&bytes[..4], [0, 0, 255, 255], "left half is red");
        Ok(())
    }

    #[test]
    fn svg_with_a_bitmap_anywhere_drops_its_document() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let bitmap = r#"<image width="8" height="8" href="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw=="/>"#;
        for (content, has_bitmap) in [
            (String::from(r#"<rect width="8" height="8"/>"#), false),
            (format!(r#"<g opacity=".8">{bitmap}</g>"#), true),
            (
                format!(
                    r#"<defs>
                    <mask id="a" mask="url(#b)"><rect width="8" height="8" fill="white"/></mask>
                    <mask id="b" mask="url(#c)"><rect width="8" height="8" fill="white"/></mask>
                    <mask id="c">{bitmap}</mask>
                </defs><rect width="8" height="8" mask="url(#a)"/>"#
                ),
                true,
            ),
            (
                format!(
                    r#"<defs><pattern id="p" width="8" height="8" patternUnits="userSpaceOnUse">{bitmap}</pattern></defs>
                    <rect width="8" height="8" fill="url(#p)"/>"#
                ),
                true,
            ),
        ] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">{content}</svg>"#
            );
            let image = renderer.render_single_frame(svg.as_bytes(), 1.)?;
            assert_eq!(image.svg.is_none(), has_bitmap, "{content}");
        }
        Ok(())
    }

    #[test]
    fn capping_large_svg_rasters_preserves_the_thin_side() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let svg = renderer
            .parse_svg(br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>"#)?;
        let invalid = Size::new(DevicePixels(0), DevicePixels(10_000));
        assert!(matches!(
            renderer.render_parsed(&svg, SvgSize::ExactSize(invalid)),
            Err(usvg::Error::InvalidSize)
        ));
        for ((width, height), (expected_width, expected_height)) in
            [((1, 10_000), (1, 8192)), ((10_000, 1), (8192, 1))]
        {
            let size = Size::new(DevicePixels(width), DevicePixels(height));
            let image = renderer.render_parsed(&svg, SvgSize::ExactSize(size))?;
            assert_eq!(
                image.size(0),
                Size::new(DevicePixels(expected_width), DevicePixels(expected_height))
            );
        }
        Ok(())
    }

    #[test]
    fn capped_svg_raster_keeps_the_far_edge() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let svg = renderer.parse_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="10000">
                <rect x="1.3" width="0.7" height="10000"/>
            </svg>"#,
        )?;
        let size = Size::new(DevicePixels(2), DevicePixels(10_000));
        let image = renderer.render_parsed(&svg, SvgSize::ExactSize(size))?;

        assert_eq!(
            image.size(0),
            Size::new(DevicePixels(1), DevicePixels(8192))
        );
        let alpha = image.as_bytes(0).map(|bytes| bytes[3]);
        assert!(
            alpha.is_some_and(|alpha| alpha > 0),
            "the only column should include the right edge"
        );
        Ok(())
    }

    #[test]
    fn preserves_aspect_ratio_for_width_constrained_size() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let svg = renderer.parse_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="24pt" height="12pt"></svg>"#,
        )?;
        let image = renderer.render_parsed(
            &svg,
            SvgSize::Size(Size::new(DevicePixels(24), DevicePixels(24))),
        )?;

        assert_eq!(image.size(0), Size::new(DevicePixels(24), DevicePixels(12)));
        Ok(())
    }

    #[test]
    fn displacement_map_with_layer_wider_than_filter_region_does_not_panic() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let image = renderer.render_single_frame(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="533.333"><filter id="f" x="-5" y="-5" width="100%" height="100%" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB"><feFlood flood-color="#808080" result="map"/><feDisplacementMap in="SourceGraphic" in2="map" scale="5" xChannelSelector="R" yChannelSelector="G"/></filter><rect width="8" height="8" transform="translate(557.05 436.333)" filter="url(#f)"/></svg>"##,
            1.,
        )?;

        let size = image.size(0);
        assert_eq!(size, Size::new(DevicePixels(1600), DevicePixels(1066)));
        let rect_center_alpha = (880 * size.width.0 as usize + 1122) * 4 + 3;
        assert_eq!(
            image.as_bytes(0).map(|bytes| bytes[rect_center_alpha]),
            Some(255)
        );
        Ok(())
    }

    #[test]
    fn renders_gzip_compressed_svg() -> Result<()> {
        let svgz = [
            0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xb3, 0x29, 0x2e, 0x4b,
            0x57, 0xa8, 0xc8, 0xcd, 0xc9, 0x2b, 0xb6, 0x55, 0xca, 0x28, 0x29, 0x29, 0xb0, 0xd2,
            0xd7, 0x2f, 0x2f, 0x2f, 0xd7, 0x2b, 0x37, 0xd6, 0xcb, 0x2f, 0x4a, 0xd7, 0x37, 0x32,
            0x30, 0x30, 0xd0, 0x07, 0xaa, 0x50, 0x52, 0x28, 0xcf, 0x4c, 0x29, 0xc9, 0xb0, 0x55,
            0x32, 0x56, 0x52, 0xc8, 0x48, 0xcd, 0x4c, 0xcf, 0x28, 0xb1, 0x55, 0x32, 0x52, 0xd2,
            0xb7, 0x03, 0x00, 0x25, 0x08, 0xdc, 0x66, 0x3e, 0x00, 0x00, 0x00,
        ];
        let image = SvgRenderer::new(Arc::new(())).render_single_frame(&svgz, 1.)?;

        assert_eq!(image.size(0), Size::new(DevicePixels(6), DevicePixels(4)));
        Ok(())
    }

    #[test]
    fn measured_text_width_matches_rasterized_advance() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(BundledFonts));
        let font = SvgTextFont {
            family: "IBM Plex Sans",
            size: 40.,
            weight: "normal",
            style: "normal",
        };
        let frame_width = rasterized_text_width(&renderer, "MM")?;
        assert!(frame_width > 0.);

        for text in ["MMMM", " ", "   ", "\u{a0}", "\u{200b}", "M\u{200b}"] {
            let measured = renderer.measure_text_width(text, &font)?;
            let rasterized = rasterized_text_width(&renderer, &format!("M{text}M"))? - frame_width;
            assert!(
                (measured - rasterized).abs() <= 1.,
                "{text:?} measured {measured}px, rasterized {rasterized}px"
            );
        }
        assert_eq!(
            renderer.measure_text_width("M\u{200b}", &font)?,
            renderer.measure_text_width("M", &font)?
        );
        assert!(renderer.measure_text_width("<&\"\u{1}>", &font)? > 0.);
        Ok(())
    }

    #[test]
    fn owns_font_bytes_within_budget() -> Result<()> {
        let font_path = |name| {
            std::env::temp_dir().join(format!(
                "gpui-svg-renderer-{}-{name}.ttf",
                std::process::id()
            ))
        };
        let (plex_path, lilex_path) = (font_path("plex"), font_path("lilex"));
        std::fs::write(&plex_path, IBM_PLEX_REGULAR)?;
        std::fs::write(&lilex_path, LILEX_REGULAR)?;
        let mut database = Database::new();
        database.load_font_file(&plex_path)?;
        database.load_font_file(&lilex_path)?;
        let mut fonts = FontDatabase {
            database: Arc::new(database),
            owned_faces: FxHashMap::default(),
            remaining_owned_bytes: IBM_PLEX_REGULAR.len() as u64,
            fallback_faces: FxHashMap::default(),
        };
        let mut db = fonts.database.clone();
        let face_ids = db.faces().map(|face| face.id).collect::<Vec<_>>();
        let (plex_id, lilex_id) = (face_ids[0], face_ids[1]);

        let owned_plex_id = fonts.owned_face(&mut db, plex_id);
        let owned_lilex_id = fonts.owned_face(&mut db, lilex_id);
        std::fs::write(&plex_path, b"changed")?;
        let data_len = |id| db.with_face_data(id, |data, _| data.len());
        let data_lens = (data_len(plex_id), data_len(owned_plex_id));
        std::fs::remove_file(&plex_path)?;
        std::fs::remove_file(&lilex_path)?;

        assert_eq!(data_lens, (Some(7), Some(IBM_PLEX_REGULAR.len())));
        assert_eq!(owned_lilex_id, lilex_id);
        assert_eq!(fonts.remaining_owned_bytes, 0);
        assert_eq!(fonts.owned_face(&mut db, plex_id), owned_plex_id);
        Ok(())
    }

    #[test]
    fn fallback_faces_are_remembered_until_excluded() {
        let database = db_with_bundled_fonts();
        let face_ids = database.faces().map(|face| face.id).collect::<Vec<_>>();
        let (base, fallback) = (face_ids[0], face_ids[1]);
        let fontdb = Mutex::new(FontDatabase {
            database: Arc::new(database),
            owned_faces: FxHashMap::default(),
            remaining_owned_bytes: 0,
            fallback_faces: FxHashMap::default(),
        });
        let selections = Cell::new(0);
        let fallback_face = |ch, fonts: &[usvg::fontdb::ID]| {
            cached_fallback_face(&fontdb, ch, fonts, |excluded| {
                selections.set(selections.get() + 1);
                (!excluded.contains(&fallback)).then_some(fallback)
            })
        };

        assert_eq!(fallback_face('x', &[base]), Some(fallback));
        assert_eq!(fallback_face('x', &[base]), Some(fallback));
        assert_eq!(selections.get(), 1);
        assert_eq!(fallback_face('x', &[base, fallback]), None);
        assert_eq!(selections.get(), 2);
        assert_eq!(fallback_face('y', &[base, fallback]), None);
        assert_eq!(selections.get(), 4);
        assert_eq!(fallback_face('y', &[base]), Some(fallback));
        assert_eq!(selections.get(), 4);
    }

    fn db_with_bundled_fonts() -> Database {
        let mut db = Database::new();
        db.load_font_data(IBM_PLEX_REGULAR.to_vec());
        db.load_font_data(LILEX_REGULAR.to_vec());
        db
    }

    #[test]
    fn text_with_split_glyph_clusters_in_mixed_fonts_does_not_panic() {
        let mut db = Database::new();
        db.load_font_data(IBM_PLEX_REGULAR.to_vec());
        db.load_font_data(LILEX_REGULAR.to_vec());
        let options = usvg::Options {
            fontdb: std::sync::Arc::new(db),
            ..Default::default()
        };

        // A base letter followed by a stack of combining marks. Under HarfBuzz's
        // default cluster merging every mark glyph shares the base's byte index,
        // which is the "glyph splitting" condition that triggered the panic. The
        // chunk must use two different fonts so the buggy merge path runs.
        let zalgo = "e\u{0301}\u{0302}\u{0303}\u{0304}\u{0306}\u{0307}\u{0308}\u{030a}";
        let svg = format!(
            r#"<svg viewBox="0 0 200 200" xmlns="http://www.w3.org/2000/svg"><text font-family="Lilex" font-size="32">{zalgo}<tspan font-family="IBM Plex Sans">{zalgo}</tspan></text></svg>"#
        );

        // Before the fix this aborts via panic with a message like
        // "removal index (is 5) should be < len (is 5)".
        usvg::Tree::from_data(svg.as_bytes(), &options)
            .expect("SVG with mixed-font text should parse");
    }

    #[test]
    fn test_is_emoji_presentation() {
        let cases = [
            ("a", false),
            ("Z", false),
            ("1", false),
            ("#", false),
            ("*", false),
            ("漢", false),
            ("中", false),
            ("カ", false),
            ("©", false),
            ("♥", false),
            ("😀", true),
            ("✅", true),
            ("🇺🇸", true),
            // SVG fallback is not cluster-aware yet
            ("©️", false),
            ("♥️", false),
            ("1️⃣", false),
        ];
        for (s, expected) in cases {
            assert_eq!(
                is_emoji_presentation(s.chars().next().unwrap()),
                expected,
                "for char {:?}",
                s
            );
        }
    }

    #[test]
    fn fix_generic_font_families_sets_all_families() {
        let mut db = db_with_bundled_fonts();
        fix_generic_font_families(&mut db);

        let families = [
            Family::SansSerif,
            Family::Serif,
            Family::Monospace,
            Family::Cursive,
            Family::Fantasy,
        ];

        for family in families {
            let query = Query {
                families: &[family],
                ..Default::default()
            };
            assert!(
                db.query(&query).is_some(),
                "Expected generic family {family:?} to resolve after fix_generic_font_families"
            );
        }
    }

    #[test]
    fn test_select_emoji_font_skips_family_without_glyph() {
        let db = db_with_bundled_fonts();

        let ibm_plex_sans = db
            .query(&usvg::fontdb::Query {
                families: &[usvg::fontdb::Family::Name("IBM Plex Sans")],
                weight: usvg::fontdb::Weight(400),
                stretch: usvg::fontdb::Stretch::Normal,
                style: usvg::fontdb::Style::Normal,
            })
            .unwrap();
        let lilex = db
            .query(&usvg::fontdb::Query {
                families: &[usvg::fontdb::Family::Name("Lilex")],
                weight: usvg::fontdb::Weight(400),
                stretch: usvg::fontdb::Stretch::Normal,
                style: usvg::fontdb::Style::Normal,
            })
            .unwrap();
        let selected = select_emoji_font('│', &[], &db, &["IBM Plex Sans", "Lilex"]).unwrap();

        assert_eq!(selected, lilex);
        assert!(!font_has_char(&db, ibm_plex_sans, '│'));
        assert!(font_has_char(&db, selected, '│'));
    }

    #[test]
    fn fix_generic_font_families_monospace_resolves_to_lilex() {
        let mut db = db_with_bundled_fonts();
        fix_generic_font_families(&mut db);

        let query = Query {
            families: &[Family::Monospace],
            ..Default::default()
        };
        let id = db.query(&query).expect("Monospace should resolve");
        let face = db.face(id).expect("Face should exist");
        assert!(
            face.families.iter().any(|(name, _)| name.contains("Lilex")),
            "Monospace should map to Lilex, got {:?}",
            face.families
        );
    }

    struct BundledFonts;

    impl AssetSource for BundledFonts {
        fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
            Ok(match path {
                "fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf" => {
                    Some(Cow::Borrowed(IBM_PLEX_REGULAR))
                }
                "fonts/lilex/Lilex-Regular.ttf" => Some(Cow::Borrowed(LILEX_REGULAR)),
                _ => None,
            })
        }

        fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
            Ok(Vec::new())
        }
    }

    fn rasterized_text_width(renderer: &SvgRenderer, text: &str) -> Result<f32> {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="60"><text xml:space="preserve" x="10" y="45" font-family="IBM Plex Sans" font-size="40">{text}</text></svg>"#
        );
        let pixmap = renderer.render_pixmap(svg.as_bytes(), SvgSize::ScaleFactor(1.))?;
        let width = pixmap.width() as usize;
        let inked_columns = (0..width)
            .filter(|column| {
                pixmap
                    .pixels()
                    .iter()
                    .skip(*column)
                    .step_by(width)
                    .any(|pixel| pixel.alpha() > 0)
            })
            .collect::<Vec<_>>();
        Ok(match (inked_columns.first(), inked_columns.last()) {
            (Some(first), Some(last)) => (last - first + 1) as f32,
            _ => 0.,
        })
    }
}
