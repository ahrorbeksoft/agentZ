use crate::{
    AtlasKey, AtlasTextureId, AtlasTile, DevicePixels, ImageId, ParsedSvg, PlatformAtlas,
    RenderImage, RenderImageParams, Size, Window,
};
use anyhow::Result;
use gpui_util::{ResultExt, collections::FxHashMap};
use std::{borrow::Cow, sync::Arc};

pub(super) const MAX_INACTIVE_IMAGE_ATLAS_BYTES: usize = 64 * 1024 * 1024;

/// Identifies an image tile in [`WindowImageAtlasCache`].
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum ImageTileKey {
    Frame(RenderImageParams),
    Svg(SvgRasterKey),
}

impl ImageTileKey {
    fn image_id(self) -> ImageId {
        match self {
            Self::Frame(params) => params.image_id,
            Self::Svg(key) => key.image_id,
        }
    }
}

/// An SVG image rasterized at the size it is painted at.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct SvgRasterKey {
    image_id: ImageId,
    size: Size<DevicePixels>,
}

struct ResidentImageTile {
    /// Where the tile is stored in the sprite atlas.
    params: RenderImageParams,
    texture_id: AtlasTextureId,
    bytes: usize,
    last_used_frame: u64,
    evict_when_inactive: bool,
}

#[derive(Default)]
struct InactiveTextureGroup {
    has_active: bool,
    max_last_used_frame: u64,
    tile_bytes_sum: usize,
    inactive_keys: Vec<ImageTileKey>,
}

pub(super) struct WindowImageAtlasCache {
    frame_counter: u64,
    max_inactive_bytes: usize,
    resident_tiles: FxHashMap<ImageTileKey, ResidentImageTile>,
    live_images: FxHashMap<ImageId, std::sync::Weak<RenderImage>>,
}

impl WindowImageAtlasCache {
    pub(super) fn new(max_inactive_bytes: usize) -> Self {
        Self {
            frame_counter: 0,
            max_inactive_bytes,
            resident_tiles: FxHashMap::default(),
            live_images: FxHashMap::default(),
        }
    }

    fn record_tile(
        &mut self,
        data: &Arc<RenderImage>,
        key: ImageTileKey,
        params: RenderImageParams,
        sprite_atlas: &dyn PlatformAtlas,
        tile: AtlasTile,
    ) {
        let size = tile.bounds.size;
        let tile_bytes = (size.width.0.max(0) as usize)
            .saturating_mul(size.height.0.max(0) as usize)
            .saturating_mul(4);
        let bytes = if size.width.0 > 512 || size.height.0 > 512 {
            sprite_atlas.texture_bytes(tile.texture_id).max(tile_bytes)
        } else {
            tile_bytes
        };
        self.live_images
            .entry(data.id)
            .or_insert_with(|| Arc::downgrade(data));
        let frame_count = data.frame_count();
        let evict_when_inactive =
            frame_count > 1 && bytes.saturating_mul(frame_count) > self.max_inactive_bytes;
        self.resident_tiles.insert(
            key,
            ResidentImageTile {
                params,
                texture_id: tile.texture_id,
                bytes,
                last_used_frame: self.frame_counter,
                evict_when_inactive,
            },
        );
    }

    fn svg_tile(
        &mut self,
        key: SvgRasterKey,
        sprite_atlas: &dyn PlatformAtlas,
    ) -> Option<(ImageTileKey, RenderImageParams, AtlasTile)> {
        let key = ImageTileKey::Svg(key);
        let params = self.resident_tiles.get(&key)?.params;
        let tile = sprite_atlas
            .get_or_insert_with(AtlasKey::from(params), &mut || Ok(None))
            .log_err()
            .flatten();
        if tile.is_none() {
            self.resident_tiles.remove(&key);
        }
        Some((key, params, tile?))
    }

    fn request_drop(
        &mut self,
        data: &RenderImage,
        sprite_atlas: &dyn PlatformAtlas,
        rendered_painted: &[ImageTileKey],
        next_painted: &[ImageTileKey],
    ) {
        for frame_index in 0..data.frame_count() {
            let params = RenderImageParams {
                image_id: data.id,
                frame_index,
            };
            let key = ImageTileKey::Frame(params);
            if rendered_painted.contains(&key) || next_painted.contains(&key) {
                if let Some(tile) = self.resident_tiles.get_mut(&key) {
                    tile.evict_when_inactive = true;
                }
            } else {
                self.resident_tiles.remove(&key);
                sprite_atlas.remove(&AtlasKey::from(params));
            }
        }
        if data.svg.is_some() {
            self.resident_tiles.retain(|key, tile| {
                if !matches!(key, ImageTileKey::Svg(key) if key.image_id == data.id) {
                    return true;
                }
                if rendered_painted.contains(key) || next_painted.contains(key) {
                    tile.evict_when_inactive = true;
                    return true;
                }
                sprite_atlas.remove(&AtlasKey::from(tile.params));
                false
            });
        }
        self.prune_dead_live_images();
    }

    pub(super) fn finish_frame(
        &mut self,
        sprite_atlas: &dyn PlatformAtlas,
        rendered_painted: &[ImageTileKey],
    ) {
        self.frame_counter = self.frame_counter.wrapping_add(1);
        if self.resident_tiles.is_empty() {
            return;
        }
        let current_frame = self.frame_counter;

        for key in rendered_painted {
            if let Some(tile) = self.resident_tiles.get_mut(key) {
                tile.last_used_frame = current_frame;
            }
        }

        let live_images = &self.live_images;
        let mut has_inactive = false;
        self.resident_tiles.retain(|key, tile| {
            if tile.last_used_frame == current_frame {
                return true;
            }
            let image_dropped = live_images
                .get(&key.image_id())
                .is_some_and(|weak| weak.strong_count() == 0);
            if tile.evict_when_inactive || image_dropped {
                sprite_atlas.remove(&AtlasKey::from(tile.params));
                return false;
            }
            has_inactive = true;
            true
        });

        if has_inactive {
            let mut texture_groups = FxHashMap::<AtlasTextureId, InactiveTextureGroup>::default();
            for (key, tile) in &self.resident_tiles {
                let group = texture_groups.entry(tile.texture_id).or_default();
                if tile.last_used_frame == current_frame {
                    group.has_active = true;
                } else {
                    group.max_last_used_frame = group.max_last_used_frame.max(tile.last_used_frame);
                    group.tile_bytes_sum = group.tile_bytes_sum.saturating_add(tile.bytes);
                    group.inactive_keys.push(*key);
                }
            }

            let mut total_inactive_bytes = 0usize;
            let mut inactive_groups = Vec::new();
            for (texture_id, group) in texture_groups {
                if group.inactive_keys.is_empty() {
                    continue;
                }
                let retained_bytes = if group.has_active {
                    group.tile_bytes_sum
                } else {
                    match sprite_atlas.texture_bytes(texture_id) {
                        0 => group.tile_bytes_sum,
                        bytes => bytes,
                    }
                };
                total_inactive_bytes = total_inactive_bytes.saturating_add(retained_bytes);
                inactive_groups.push((
                    group.max_last_used_frame,
                    retained_bytes,
                    group.inactive_keys,
                ));
            }

            if total_inactive_bytes > self.max_inactive_bytes {
                inactive_groups.sort_unstable_by_key(|(last_used_frame, _, _)| *last_used_frame);
                for (_, retained_bytes, keys) in inactive_groups {
                    if total_inactive_bytes <= self.max_inactive_bytes {
                        break;
                    }
                    for key in keys {
                        if let Some(tile) = self.resident_tiles.remove(&key) {
                            sprite_atlas.remove(&AtlasKey::from(tile.params));
                        }
                    }
                    total_inactive_bytes = total_inactive_bytes.saturating_sub(retained_bytes);
                }
            }
        }

        self.prune_dead_live_images();
    }

    fn reap_dropped_images(
        &mut self,
        sprite_atlas: &dyn PlatformAtlas,
        rendered_painted: &[ImageTileKey],
        next_painted: &[ImageTileKey],
    ) {
        if !self
            .live_images
            .values()
            .any(|weak| weak.strong_count() == 0)
        {
            return;
        }
        let live_images = &self.live_images;
        self.resident_tiles.retain(|key, tile| {
            let image_dropped = live_images
                .get(&key.image_id())
                .is_some_and(|weak| weak.strong_count() == 0);
            if !image_dropped || rendered_painted.contains(key) || next_painted.contains(key) {
                return true;
            }
            sprite_atlas.remove(&AtlasKey::from(tile.params));
            false
        });
        self.prune_dead_live_images();
    }

    fn prune_dead_live_images(&mut self) {
        let resident_tiles = &self.resident_tiles;
        self.live_images.retain(|image_id, weak| {
            weak.strong_count() > 0 || resident_tiles.keys().any(|key| key.image_id() == *image_id)
        });
    }
}

impl Window {
    pub(super) fn image_tile_for_paint(
        &mut self,
        image: &Arc<RenderImage>,
        frame_index: usize,
        svg_size: Option<Size<DevicePixels>>,
    ) -> Result<Option<AtlasTile>> {
        let raster = svg_size.and_then(|size| self.svg_raster(image, size));
        let (key, params, tile) = match raster {
            Some(raster) => raster,
            None => {
                let params = RenderImageParams {
                    image_id: image.id,
                    frame_index,
                };
                let tile = self
                    .sprite_atlas
                    .get_or_insert_with(params.into(), &mut || {
                        let bytes = image
                            .as_bytes(frame_index)
                            .expect("It's the caller's job to pass a valid frame index");
                        Ok(Some((image.size(frame_index), Cow::Borrowed(bytes))))
                    })?;
                let Some(tile) = tile else {
                    return Ok(None);
                };
                (ImageTileKey::Frame(params), params, tile)
            }
        };
        if tile.bounds.is_empty() {
            return Ok(None);
        }
        self.next_frame.painted_images.push(key);
        self.image_atlas_cache
            .record_tile(image, key, params, self.sprite_atlas.as_ref(), tile);
        Ok(Some(tile))
    }

    fn svg_raster(
        &mut self,
        image: &Arc<RenderImage>,
        size: Size<DevicePixels>,
    ) -> Option<(ImageTileKey, RenderImageParams, AtlasTile)> {
        let sprite_atlas = self.sprite_atlas.as_ref();
        let cache = &mut self.image_atlas_cache;
        let key = SvgRasterKey {
            image_id: image.id,
            size: ParsedSvg::paint_raster_size(size),
        };
        if let Some(raster) = cache.svg_tile(key, sprite_atlas) {
            return Some(raster);
        }
        let svg = image.svg.as_ref()?;
        let (size, bytes) = svg.rasterize_for_paint(key.size).log_err()?;
        let params = RenderImageParams {
            image_id: ImageId::next(),
            frame_index: 0,
        };
        let tile = sprite_atlas
            .get_or_insert_with(AtlasKey::from(params), &mut || {
                Ok(Some((size, Cow::Borrowed(&bytes))))
            })
            .log_err()
            .flatten()?;
        Some((ImageTileKey::Svg(key), params, tile))
    }

    /// The images the last frame drawn shows, those of views drawn from their cache too.
    pub fn painted_images(&self) -> impl Iterator<Item = ImageId> + '_ {
        let painted = self.rendered_frame.painted_images.iter();
        painted.map(|key| key.image_id())
    }

    /// Removes an image from the sprite atlas.
    pub fn drop_image(&mut self, data: Arc<RenderImage>) -> Result<()> {
        self.image_atlas_cache.request_drop(
            &data,
            self.sprite_atlas.as_ref(),
            &self.rendered_frame.painted_images,
            &self.next_frame.painted_images,
        );

        Ok(())
    }

    pub(crate) fn reap_dropped_images(&mut self) {
        self.image_atlas_cache.reap_dropped_images(
            self.sprite_atlas.as_ref(),
            &self.rendered_frame.painted_images,
            &self.next_frame.painted_images,
        );
    }

    #[cfg(test)]
    pub(crate) fn set_max_inactive_image_atlas_bytes(&mut self, max_bytes: usize) {
        self.image_atlas_cache.max_inactive_bytes = max_bytes;
    }

    #[cfg(test)]
    pub(crate) fn has_atlas_key(&self, key: &AtlasKey) -> bool {
        self.sprite_atlas.contains(key)
    }

    #[cfg(any(test, feature = "test-support"))]
    #[expect(missing_docs)]
    pub fn has_image_frame_atlas_entry(&self, image_id: ImageId, frame_index: usize) -> bool {
        let contains = |params: RenderImageParams| self.sprite_atlas.contains(&params.into());
        contains(RenderImageParams {
            image_id,
            frame_index,
        }) || frame_index == 0
            && self
                .image_atlas_cache
                .resident_tiles
                .iter()
                .any(|(key, tile)| {
                    matches!(key, ImageTileKey::Svg(key) if key.image_id == image_id)
                        && contains(tile.params)
                })
    }

    /// Returns whether every frame of an image is present in the sprite atlas.
    #[cfg(any(test, feature = "test-support"))]
    pub fn has_image_atlas_entry(&self, data: &RenderImage) -> bool {
        data.frame_count() > 0
            && (0..data.frame_count()).all(|frame| self.has_image_frame_atlas_entry(data.id, frame))
    }
}

#[cfg(test)]
mod tests {
    use crate::window::tests::PaintTestView;
    use crate::{
        AppContext as _, AtlasKey, Bounds, ContentMask, Context, Corners, DevicePixels, Entity,
        FontId, GlyphId, IntoElement, ParentElement, Pixels, PlatformAtlas as _, Point, Render,
        RenderGlyphParams, RenderImage, RenderSvgParams, ScaledPixels, SharedString, Styled,
        TestAppContext, Window, canvas, div, point, prelude::FluentBuilder as _, px, size,
    };
    use smallvec::SmallVec;
    use std::{borrow::Cow, cell::Cell, rc::Rc, sync::Arc};

    #[gpui::test]
    fn image_crop_skips_empty_source_tile(cx: &mut TestAppContext) {
        let image = make_test_render_image(1, 4, 4);
        let (_, cx) = cx.add_window_view(|window, _| {
            let params = crate::RenderImageParams {
                image_id: image.id,
                frame_index: 0,
            };
            let tile = window
                .sprite_atlas
                .get_or_insert_with(AtlasKey::from(params), &mut || {
                    Ok(Some((
                        size(DevicePixels(0), DevicePixels(4)),
                        Cow::Borrowed(&[]),
                    )))
                })
                .unwrap()
                .expect("headless atlas should return a tile");
            assert!(tile.bounds.is_empty());
            AtlasTestView {
                image: Some(image),
                frame_index: Rc::new(Cell::new(0)),
                cached_child: None,
            }
        });

        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.rendered_frame.scene.polychrome_sprites.is_empty());
        });
    }

    #[gpui::test]
    fn test_large_animated_image_evicts_inactive_frames(cx: &mut TestAppContext) {
        let animation = make_test_render_image(3, 16, 16);
        let animation_id = animation.id;
        let active_frame = Rc::new(Cell::new(0usize));

        let (view, cx) = cx.add_window_view(|window, _| {
            window.set_max_inactive_image_atlas_bytes(2048);
            AtlasTestView {
                image: Some(animation.clone()),
                frame_index: active_frame.clone(),
                cached_child: None,
            }
        });

        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 0)));
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 1)));

        active_frame.set(1);
        view.update(cx, |_, cx| cx.notify());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 0)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 1)));

        active_frame.set(2);
        view.update(cx, |_, cx| cx.notify());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 0)));
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 1)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 2)));
    }

    #[gpui::test]
    fn test_small_animated_image_retains_frames_within_budget(cx: &mut TestAppContext) {
        let animation = make_test_render_image(3, 4, 4);
        let animation_id = animation.id;
        let active_frame = Rc::new(Cell::new(0usize));

        let (view, cx) = cx.add_window_view(|window, _| {
            window.set_max_inactive_image_atlas_bytes(4096);
            AtlasTestView {
                image: Some(animation.clone()),
                frame_index: active_frame.clone(),
                cached_child: None,
            }
        });

        for frame_index in 0..3 {
            active_frame.set(frame_index);
            view.update(cx, |_, cx| cx.notify());
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }

        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 0)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 1)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 2)));
    }

    #[gpui::test]
    fn test_inactive_static_images_evict_lru_above_budget(cx: &mut TestAppContext) {
        let image_a = make_test_render_image(1, 16, 16);
        let image_b = make_test_render_image(1, 16, 16);
        let image_c = make_test_render_image(1, 16, 16);
        let frame_index = Rc::new(Cell::new(0usize));

        let (view, cx) = cx.add_window_view(|window, _| {
            window.set_max_inactive_image_atlas_bytes(1024);
            AtlasTestView {
                image: Some(image_a.clone()),
                frame_index: frame_index.clone(),
                cached_child: None,
            }
        });

        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_a.id, 0)));

        view.update(cx, |view, cx| {
            view.image = Some(image_b.clone());
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_a.id, 0)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_b.id, 0)));

        view.update(cx, |view, cx| {
            view.image = Some(image_c.clone());
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(image_a.id, 0)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_b.id, 0)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_c.id, 0)));
    }

    #[gpui::test]
    fn test_fully_clipped_images_skip_atlas_and_paint_recording(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| {
            PaintTestView(Rc::new(|window| {
                let mask = ContentMask {
                    bounds: Bounds::new(point(px(0.), px(0.)), size(px(16.), px(16.))),
                };
                window.with_content_mask(Some(mask), |window| {
                    for (left, visible) in [(12., true), (16., false), (20., false)] {
                        let image = make_test_render_image(1, 8, 8);
                        let image_id = image.id;
                        let bounds = Bounds::new(point(px(left), px(0.)), size(px(8.), px(8.)));
                        let painted_images = window.next_frame.painted_images.len();
                        let sprites = window.next_frame.scene.polychrome_sprites.len();

                        window
                            .paint_image(bounds, bounds, Corners::default(), image, 0, false)
                            .unwrap();

                        assert_eq!(
                            window.has_image_frame_atlas_entry(image_id, 0),
                            visible,
                            "atlas entry at x={left}"
                        );
                        assert_eq!(
                            window.next_frame.painted_images.len() - painted_images,
                            usize::from(visible),
                            "paint record at x={left}"
                        );
                        assert_eq!(
                            window.next_frame.scene.polychrome_sprites.len() - sprites,
                            usize::from(visible),
                            "sprite at x={left}"
                        );
                    }
                });
            }))
        });

        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    #[gpui::test]
    fn test_dropping_last_render_image_arc_reaps_atlas_entry(cx: &mut TestAppContext) {
        let image = make_test_render_image(1, 8, 8);
        let image_id = image.id;
        let frame_index = Rc::new(Cell::new(0usize));

        let (view, cx) = cx.add_window_view(|_, _| AtlasTestView {
            image: Some(image.clone()),
            frame_index: frame_index.clone(),
            cached_child: None,
        });

        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));

        view.update(cx, |view, cx| {
            view.image = None;
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));

        drop(image);
        cx.update(|_, _| {});
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));
    }

    #[gpui::test]
    fn test_app_drop_image_with_none_reaches_current_window_and_respects_cached_paint(
        cx: &mut TestAppContext,
    ) {
        let image = make_test_render_image(1, 8, 8);
        let image_id = image.id;
        let frame_index = Rc::new(Cell::new(0usize));
        let child_render_count = Rc::new(Cell::new(0usize));

        let (view, cx) = cx.add_window_view(|_, cx| {
            let cached_child = cx.new(|_| CachedImageChild {
                image: Some(image.clone()),
                render_count: child_render_count.clone(),
            });
            AtlasTestView {
                image: None,
                frame_index: frame_index.clone(),
                cached_child: Some(cached_child),
            }
        });

        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(child_render_count.get(), 1);
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));

        cx.update(|_, cx| cx.drop_image(image.clone(), None));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));

        view.update(cx, |_, cx| cx.notify());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(child_render_count.get(), 1);
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));

        view.update(cx, |view, cx| {
            view.cached_child = None;
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));
        drop(image);
    }

    #[gpui::test]
    fn test_scale_factor_change_evicts_stale_glyphs_and_svgs(cx: &mut TestAppContext) {
        let image = make_test_render_image(1, 8, 8);
        let image_id = image.id;
        let frame_index = Rc::new(Cell::new(0usize));

        let (_view, cx) = cx.add_window_view(|_, _| AtlasTestView {
            image: Some(image.clone()),
            frame_index: frame_index.clone(),
            cached_child: None,
        });

        let initial_scale = cx.update(|window, _| window.scale_factor());
        let stale_glyph = AtlasKey::Glyph(RenderGlyphParams {
            font_id: FontId(0),
            glyph_id: GlyphId(1),
            font_size: px(14.),
            subpixel_variant: Point::default(),
            scale_factor: initial_scale,
            is_emoji: false,
            subpixel_rendering: false,
            dilation: 0,
        });
        let stale_svg = AtlasKey::Svg(RenderSvgParams {
            path: SharedString::from("icons/test.svg"),
            size: size(DevicePixels(32), DevicePixels(32)),
        });

        cx.update(|window, cx| {
            window
                .sprite_atlas
                .get_or_insert_with(stale_glyph.clone(), &mut || {
                    Ok(Some((
                        size(DevicePixels(8), DevicePixels(8)),
                        Cow::Owned(vec![255; 64]),
                    )))
                })
                .unwrap();
            window
                .sprite_atlas
                .get_or_insert_with(stale_svg.clone(), &mut || {
                    Ok(Some((
                        size(DevicePixels(32), DevicePixels(32)),
                        Cow::Owned(vec![255; 32 * 32]),
                    )))
                })
                .unwrap();
            window.draw(cx).clear(cx);
        });

        assert!(cx.update(|window, _| window.has_atlas_key(&stale_glyph)));
        assert!(cx.update(|window, _| window.has_atlas_key(&stale_svg)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));

        cx.update(|window, cx| {
            window.set_scale_factor(initial_scale + 1.0);
            window.draw(cx).clear(cx);
        });

        assert!(!cx.update(|window, _| window.has_atlas_key(&stale_glyph)));
        assert!(!cx.update(|window, _| window.has_atlas_key(&stale_svg)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));
    }

    fn test_svg_image(cx: &TestAppContext) -> Arc<RenderImage> {
        cx.read(crate::App::svg_renderer)
            .render_single_frame(
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>"#,
                1.0,
            )
            .unwrap()
    }

    struct CroppedSvg {
        image: Arc<RenderImage>,
        clip: Bounds<Pixels>,
        full: Bounds<Pixels>,
    }

    impl Render for CroppedSvg {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let Self { image, clip, full } = self;
            let (image, clip, full) = (image.clone(), *clip, *full);
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    window
                        .paint_image(clip, full, Corners::default(), image, 0, false)
                        .unwrap();
                },
            )
            .size_full()
        }
    }

    #[gpui::test]
    fn exact_svg_crop_stays_inside_the_fractional_image_edge(cx: &mut TestAppContext) {
        let image = test_svg_image(cx);
        let window = cx.add_empty_window();
        window.simulate_scale_factor_change(1.25);
        let full = Bounds::new(Point::default(), size(px(10.8), px(8.)));
        let view = window.update(|window, cx| {
            window.replace_root(cx, |_, _| CroppedSvg {
                image,
                clip: full,
                full,
            })
        });
        window.run_until_parked();
        window.update(|window, cx| {
            let tile = window.rendered_frame.scene.polychrome_sprites[0].tile;
            assert_eq!(tile.bounds.size, size(DevicePixels(13), DevicePixels(10)));
            view.update(cx, |view, _| {
                view.clip = Bounds::new(point(px(2.1), px(0.)), size(px(20.), px(8.)));
            });
            window.draw(cx).clear(cx);
            let crop = window.rendered_frame.scene.polychrome_sprites[0];
            assert_eq!(crop.tile.bounds.bottom_right(), tile.bounds.bottom_right());
            assert_eq!(
                crop.bounds.origin,
                point(ScaledPixels(3.), ScaledPixels(0.))
            );
            assert_eq!(
                crop.tile.bounds.size,
                size(DevicePixels(10), DevicePixels(10))
            );
            assert_eq!(
                crop.bounds.size.map(DevicePixels::from),
                crop.tile.bounds.size
            );
        });
    }

    #[gpui::test]
    fn capped_svg_crops_include_the_last_texel(cx: &mut TestAppContext) {
        let image = cx.read(crate::App::svg_renderer).render_single_frame(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect x="65" width="35" height="100"/></svg>"#,
            1.,
        ).unwrap();
        let window = cx.add_empty_window();
        window.simulate_scale_factor_change(1.);
        let full = Bounds::new(point(px(-1.), px(-9999.)), size(px(2.), px(10000.)));
        let atlas = Arc::new(ImageUploadAtlas::default());
        let view = window.update(|window, cx| {
            window.sprite_atlas = atlas.clone();
            window.replace_root(cx, |_, _| CroppedSvg {
                image,
                clip: full,
                full,
            })
        });
        window.run_until_parked();
        window.update(|window, cx| {
            let tile = window.rendered_frame.scene.polychrome_sprites[0].tile;
            assert_eq!(tile.bounds.size, size(DevicePixels(1), DevicePixels(8192)));
            assert!(atlas.uploads.lock().contains(&(tile.bounds.size, true)));
            view.update(cx, |view, _| {
                view.clip = Bounds::new(Point::default(), size(px(1.), px(1.)));
            });
            window.draw(cx).clear(cx);
            let crop = window.rendered_frame.scene.polychrome_sprites[0].tile;
            assert_eq!(crop.bounds.size, size(DevicePixels(1), DevicePixels(1)));
            assert_eq!(crop.bounds.bottom_right(), tile.bounds.bottom_right());
        });
    }

    #[gpui::test]
    fn equivalent_capped_svg_sizes_reuse_the_raster(cx: &mut TestAppContext) {
        let image = test_svg_image(cx);
        for ((w, h), (w2, h2), (width, height)) in [
            ((5120, 5120), (6144, 6144), (4096, 4096)),
            ((1, 10000), (1, 12000), (1, 8192)),
        ] {
            let window = cx.add_empty_window();
            window.simulate_scale_factor_change(1.);
            let full = Bounds::new(Point::default(), size(px(w as f32), px(h as f32)));
            let view = window.update(|window, cx| {
                window.replace_root(cx, |_, _| CroppedSvg {
                    image: image.clone(),
                    clip: full,
                    full,
                })
            });
            window.run_until_parked();
            window.update(|window, cx| {
                let tile = window.rendered_frame.scene.polychrome_sprites[0].tile;
                assert_eq!(
                    tile.bounds.size,
                    size(DevicePixels(width), DevicePixels(height))
                );
                view.update(cx, |view, _| {
                    view.full.size = size(px(w2 as f32), px(h2 as f32));
                    view.clip = view.full;
                });
                window.draw(cx).clear(cx);
                let sprite = window.rendered_frame.scene.polychrome_sprites[0];
                assert_eq!(
                    sprite.bounds.size.map(DevicePixels::from),
                    size(DevicePixels(w2), DevicePixels(h2))
                );
                assert_eq!(sprite.tile, tile);
            });
        }
    }

    #[derive(Default)]
    struct ImageUploadAtlas {
        atlas: crate::HeadlessAtlas,
        reject: Option<crate::Size<DevicePixels>>,
        uploads: parking_lot::Mutex<Vec<(crate::Size<DevicePixels>, bool)>>,
    }

    impl crate::PlatformAtlas for ImageUploadAtlas {
        fn get_or_insert_with<'a>(
            &self,
            key: AtlasKey,
            build: &mut dyn FnMut() -> anyhow::Result<
                Option<(crate::Size<DevicePixels>, Cow<'a, [u8]>)>,
            >,
        ) -> anyhow::Result<Option<crate::AtlasTile>> {
            self.atlas.get_or_insert_with(key, &mut || {
                let Some((size, bytes)) = build()? else {
                    return Ok(None);
                };
                let covered = bytes.chunks_exact(4).any(|pixel| pixel[3] > 0);
                self.uploads.lock().push((size, covered));
                Ok((self.reject != Some(size)).then_some((size, bytes)))
            })
        }

        fn remove(&self, key: &AtlasKey) {
            self.atlas.remove(key);
        }

        fn remove_where(&self, predicate: &mut dyn FnMut(&AtlasKey) -> bool) {
            self.atlas.remove_where(predicate);
        }

        fn texture_bytes(&self, texture_id: crate::AtlasTextureId) -> usize {
            self.atlas.texture_bytes(texture_id)
        }

        fn take_glyphs_invalidated(&self) -> bool {
            self.atlas.take_glyphs_invalidated()
        }
    }

    #[gpui::test]
    fn fully_clipped_svg_skips_requests_and_releases_active_tiles(cx: &mut TestAppContext) {
        struct MaskedImage(Arc<RenderImage>, bool);

        impl Render for MaskedImage {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let image = self.0.clone();
                let clipped = self.1;
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let mask = ContentMask {
                            bounds: Bounds::new(bounds.top_right(), bounds.size),
                        };
                        window.with_content_mask(clipped.then_some(mask), |window| {
                            window
                                .paint_image(bounds, bounds, Corners::default(), image, 0, false)
                                .unwrap();
                        });
                    },
                )
                .size(px(32.))
            }
        }

        let image = test_svg_image(cx);
        let (root, cx) = cx.add_window_view(|_, _| MaskedImage(image.clone(), true));
        cx.update(|window, _| {
            window.set_max_inactive_image_atlas_bytes(0);
            assert!(!window.has_image_atlas_entry(&image));
        });
        for clipped in [false, true] {
            root.update(cx, |root, cx| {
                root.1 = clipped;
                cx.notify();
            });
            cx.run_until_parked();
            cx.update(|window, _| {
                assert_eq!(window.has_image_atlas_entry(&image), !clipped);
                assert_eq!(window.rendered_frame.painted_images.is_empty(), clipped);
            });
        }
    }

    #[gpui::test]
    fn test_paint_image_skips_missing_atlas_tile(cx: &mut TestAppContext) {
        let image = make_test_render_image(1, 8, 8);
        let params = crate::RenderImageParams {
            image_id: image.id,
            frame_index: 0,
        };
        let atlas = Arc::new(FixedTextureBytesAtlas::new(0));
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            window.sprite_atlas = atlas.clone();
            window.replace_root(cx, |_, _| AtlasTestView {
                image: Some(image),
                frame_index: Rc::new(Cell::new(0)),
                cached_child: None,
            });

            window.draw(cx).clear(cx);
            assert!(window.rendered_frame.scene.polychrome_sprites.is_empty());
            assert!(window.rendered_frame.painted_images.is_empty());

            atlas.insert_image_on_texture(params, 0).unwrap();
            window.draw(cx).clear(cx);
            assert_eq!(window.rendered_frame.scene.polychrome_sprites.len(), 1);
        });
    }

    #[test]
    fn test_inactive_budget_accounts_for_retained_texture_bytes() {
        const TEXTURE_BYTES: usize = 4 * 1024 * 1024;
        let atlas = FixedTextureBytesAtlas::new(TEXTURE_BYTES);
        let mut cache = super::WindowImageAtlasCache::new(TEXTURE_BYTES);

        let image_a = make_test_render_image(1, 8, 8);
        let image_b = make_test_render_image(1, 8, 8);
        let params_a = crate::RenderImageParams {
            image_id: image_a.id,
            frame_index: 0,
        };
        let params_b = crate::RenderImageParams {
            image_id: image_b.id,
            frame_index: 0,
        };

        let tile_a = atlas
            .insert_image_on_texture(params_a, 0)
            .expect("tile a inserted");
        let key_a = super::ImageTileKey::Frame(params_a);
        cache.record_tile(&image_a, key_a, params_a, &atlas, tile_a);
        cache.finish_frame(&atlas, &[key_a]);

        let tile_b = atlas
            .insert_image_on_texture(params_b, 1)
            .expect("tile b inserted");
        let key_b = super::ImageTileKey::Frame(params_b);
        cache.record_tile(&image_b, key_b, params_b, &atlas, tile_b);
        cache.finish_frame(&atlas, &[key_b]);

        assert!(atlas.contains(&AtlasKey::from(params_a)));
        assert!(atlas.contains(&AtlasKey::from(params_b)));

        cache.finish_frame(&atlas, &[]);

        assert!(!atlas.contains(&AtlasKey::from(params_a)));
        assert!(atlas.contains(&AtlasKey::from(params_b)));
    }

    #[test]
    fn test_large_animated_frame_is_charged_for_its_whole_texture() {
        const TEXTURE_BYTES: usize = 4 * 1024 * 1024;
        let atlas = FixedTextureBytesAtlas::new(TEXTURE_BYTES);
        let mut cache = super::WindowImageAtlasCache::new(TEXTURE_BYTES);

        // The frames' own pixels fit the budget, but their two textures don't.
        let image = make_test_render_image(2, 513, 1);
        let params = crate::RenderImageParams {
            image_id: image.id,
            frame_index: 0,
        };
        let mut tile = atlas
            .insert_image_on_texture(params, 0)
            .expect("tile inserted");
        tile.bounds.size = image.size(0);
        let key = super::ImageTileKey::Frame(params);
        cache.record_tile(&image, key, params, &atlas, tile);
        cache.finish_frame(&atlas, &[key]);
        assert!(atlas.contains(&AtlasKey::from(params)));

        cache.finish_frame(&atlas, &[]);
        assert!(!atlas.contains(&AtlasKey::from(params)));
    }

    struct FixedTextureBytesAtlas {
        texture_bytes: usize,
        keys: parking_lot::Mutex<super::FxHashMap<AtlasKey, crate::AtlasTile>>,
    }

    impl FixedTextureBytesAtlas {
        fn new(texture_bytes: usize) -> Self {
            Self {
                texture_bytes,
                keys: parking_lot::Mutex::new(super::FxHashMap::default()),
            }
        }

        fn insert_image_on_texture(
            &self,
            params: crate::RenderImageParams,
            texture_index: u32,
        ) -> Option<crate::AtlasTile> {
            let tile = crate::AtlasTile {
                texture_id: crate::AtlasTextureId {
                    index: texture_index,
                    kind: crate::AtlasTextureKind::Polychrome,
                },
                tile_id: crate::TileId(texture_index + 1),
                padding: 0,
                bounds: Bounds {
                    origin: Point::default(),
                    size: size(DevicePixels(8), DevicePixels(8)),
                },
            };
            self.keys.lock().insert(AtlasKey::from(params), tile);
            Some(tile)
        }
    }

    impl crate::PlatformAtlas for FixedTextureBytesAtlas {
        fn get_or_insert_with<'a>(
            &self,
            key: AtlasKey,
            _build: &mut dyn FnMut() -> anyhow::Result<
                Option<(crate::Size<DevicePixels>, Cow<'a, [u8]>)>,
            >,
        ) -> anyhow::Result<Option<crate::AtlasTile>> {
            Ok(self.keys.lock().get(&key).copied())
        }

        fn remove(&self, key: &AtlasKey) {
            self.keys.lock().remove(key);
        }

        fn remove_where(&self, predicate: &mut dyn FnMut(&AtlasKey) -> bool) {
            self.keys.lock().retain(|key, _| !predicate(key));
        }

        fn texture_bytes(&self, texture_id: crate::AtlasTextureId) -> usize {
            let has_tile = self
                .keys
                .lock()
                .values()
                .any(|tile| tile.texture_id == texture_id);
            if has_tile { self.texture_bytes } else { 0 }
        }

        fn take_glyphs_invalidated(&self) -> bool {
            false
        }

        fn contains(&self, key: &AtlasKey) -> bool {
            self.keys.lock().contains_key(key)
        }
    }

    struct AtlasTestView {
        image: Option<Arc<RenderImage>>,
        frame_index: Rc<Cell<usize>>,
        cached_child: Option<Entity<CachedImageChild>>,
    }

    impl Render for AtlasTestView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let image = self.image.clone();
            let frame_index = self.frame_index.get();
            div()
                .size(px(64.))
                .when_some(image, |element, image| {
                    element.child(
                        crate::canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _| {
                                window
                                    .paint_image(
                                        bounds,
                                        bounds,
                                        Corners::default(),
                                        image,
                                        frame_index,
                                        false,
                                    )
                                    .unwrap();
                            },
                        )
                        .size(px(64.)),
                    )
                })
                .when_some(self.cached_child.clone(), |element, child| {
                    element.child(child.cached(crate::StyleRefinement::default().size(px(32.))))
                })
        }
    }

    struct CachedImageChild {
        image: Option<Arc<RenderImage>>,
        render_count: Rc<Cell<usize>>,
    }

    impl Render for CachedImageChild {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            self.render_count.set(self.render_count.get() + 1);
            let image = self.image.clone();
            div().size(px(32.)).when_some(image, |element, image| {
                element.child(
                    crate::canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            window
                                .paint_image(bounds, bounds, Corners::default(), image, 0, false)
                                .unwrap();
                        },
                    )
                    .size(px(32.)),
                )
            })
        }
    }

    fn make_test_render_image(frame_count: usize, width: u32, height: u32) -> Arc<RenderImage> {
        let frames = (0..frame_count)
            .map(|_| image::Frame::new(image::RgbaImage::new(width, height)))
            .collect::<SmallVec<[image::Frame; 1]>>();
        Arc::new(RenderImage::new(frames))
    }
}
