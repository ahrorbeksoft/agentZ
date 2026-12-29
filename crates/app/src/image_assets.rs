//! A bound on GPUI's decoded image assets. Attachments, files, web images and remote icons
//! load through `window.use_asset`, whose cache otherwise keeps every uncompressed image until
//! the app quits.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::{App, Global, ImageId, ImgResourceLoader, RenderImage, Resource};
use lru::LruCache;
use util::ResultExt as _;

use crate::attachment_image::{AttachmentLoader, AttachmentRequest};
use crate::project_info::{RemoteFavicon, RemoteFaviconLoader};

/// Decoded pixels are kept once in memory and usually again on the GPU. Fifty full-screen
/// screenshots approach a gigabyte before textures, so the cache keeps only a working set.
const IMAGE_ASSET_CAP: usize = 128 * 1024 * 1024;

/// An image cached by GPUI outside its per-window image cache, by the loader key that removes it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ImageAssetKey {
    Attachment(AttachmentRequest),
    Web(Resource),
    Favicon(RemoteFavicon),
}

struct TrackedEntry {
    image: ImageId,
    bytes: usize,
    last_used_generation: u64,
}

struct TrackedImages {
    entries: LruCache<ImageAssetKey, TrackedEntry>,
    bytes: usize,
    capacity: usize,
    /// Advances at the end of each cycle that adds or prunes images, so images drawn in the
    /// current frame are never evicted out from under each other.
    generation: u64,
    prune_scheduled: bool,
}

impl Default for TrackedImages {
    fn default() -> Self {
        Self {
            entries: LruCache::unbounded(),
            bytes: 0,
            capacity: IMAGE_ASSET_CAP,
            generation: 0,
            prune_scheduled: false,
        }
    }
}

impl Global for TrackedImages {}

impl TrackedImages {
    /// Records a use of `key` in the current generation. Returns `true` when `key` was newly
    /// inserted, so the caller schedules an end-of-cycle prune.
    fn record(&mut self, key: ImageAssetKey, image: &Arc<RenderImage>) -> bool {
        // A source's decoded image doesn't change; using it only makes it recent again.
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used_generation = self.generation;
            return false;
        }
        let bytes = image_bytes(image);
        self.entries.put(
            key,
            TrackedEntry {
                image: image.id,
                bytes,
                last_used_generation: self.generation,
            },
        );
        self.bytes = self.bytes.saturating_add(bytes);
        true
    }

    /// Evicts the least recently used inactive entries above `capacity` and starts the next
    /// generation. Entries touched during `current` stay cached so a single frame whose visible
    /// images exceed `capacity` never thrashes by evicting itself. So do those `shown` in a part
    /// of the window that stays as it was drawn (`view_part.rs`), which doesn't use them again.
    fn finish_frame(&mut self, shown: &HashSet<ImageId>) -> Vec<ImageAssetKey> {
        let current = self.generation;
        self.generation = self.generation.wrapping_add(1);
        self.prune_scheduled = false;
        let mut evictions = Vec::new();
        while self.bytes > self.capacity && self.entries.len() > 1 {
            let Some((_, entry)) = self.entries.peek_lru() else {
                break;
            };
            // `LruCache` moves every touch to the MRU end, so `last_used_generation` is
            // non-decreasing from the LRU tail.
            if entry.last_used_generation == current {
                break;
            }
            let Some((evicted, mut entry)) = self.entries.pop_lru() else {
                break;
            };
            if shown.contains(&entry.image) {
                entry.last_used_generation = current;
                self.entries.put(evicted, entry);
                continue;
            }
            self.bytes = self.bytes.saturating_sub(entry.bytes);
            evictions.push(evicted);
        }
        evictions
    }
}

/// Remembers a loaded image and schedules eviction of least recently used inactive assets over
/// the cap at the end of the current effect cycle. Deferring eviction until the frame finishes
/// keeps all images drawn in the same frame from evicting and reloading each other.
pub(crate) fn note_image_asset(key: ImageAssetKey, image: &Arc<RenderImage>, cx: &mut App) {
    let tracked = cx.default_global::<TrackedImages>();
    let inserted = tracked.record(key, image);
    if inserted && !tracked.prune_scheduled {
        tracked.prune_scheduled = true;
        cx.defer(finish_image_frame);
    }
}

/// Schedules a deferred eviction pass when cached image bytes exceed the cap, such as when a
/// thread view closes and its images are no longer drawn.
pub(crate) fn prune_image_assets(cx: &mut App) {
    let tracked = cx.default_global::<TrackedImages>();
    if tracked.bytes > tracked.capacity && !tracked.prune_scheduled {
        tracked.prune_scheduled = true;
        cx.defer(finish_image_frame);
    }
}

fn finish_image_frame(cx: &mut App) {
    let tracked = cx.default_global::<TrackedImages>();
    let mut shown = HashSet::new();
    if tracked.bytes > tracked.capacity {
        for window in cx.windows() {
            window
                .update(cx, |_, window, _| shown.extend(window.painted_images()))
                .log_err();
        }
    }
    let evictions = cx.default_global::<TrackedImages>().finish_frame(&shown);
    for evicted in evictions {
        match evicted {
            ImageAssetKey::Attachment(request) => cx.remove_asset::<AttachmentLoader>(&request),
            ImageAssetKey::Web(resource) => cx.remove_asset::<ImgResourceLoader>(&resource),
            ImageAssetKey::Favicon(request) => cx.remove_asset::<RemoteFaviconLoader>(&request),
        }
    }
}

#[cfg(test)]
pub(crate) fn set_image_asset_cap_for_test(capacity: usize, cx: &mut App) {
    cx.default_global::<TrackedImages>().capacity = capacity;
}

fn image_bytes(image: &RenderImage) -> usize {
    (0..image.frame_count())
        .filter_map(|frame| image.as_bytes(frame))
        .map(<[u8]>::len)
        .sum()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::{
        AppContext as _, Context, Entity, ImgResourceLoader, IntoElement, ParentElement as _,
        Render, SharedUri, Styled as _, TestAppContext, Window, div, img, px,
    };

    use super::*;
    use crate::view_part::still;

    fn key(index: usize) -> ImageAssetKey {
        ImageAssetKey::Web(Resource::Uri(SharedUri::from(format!(
            "https://example.com/{index}.png"
        ))))
    }

    fn image(width: u32, height: u32) -> Arc<RenderImage> {
        Arc::new(RenderImage::new(vec![image::Frame::new(
            image::RgbaImage::new(width, height),
        )]))
    }

    /// The cache counts decoded bytes, evicts the least recently used inactive images at frame
    /// end, and never evicts images that were used in the current frame.
    #[test]
    fn images_over_the_cap_evict_the_least_recently_used() {
        let mut images = TrackedImages {
            capacity: 8,
            ..Default::default()
        };
        let none = HashSet::new();
        let tiny = image(1, 1);
        assert_eq!(image_bytes(&tiny), 4);

        assert!(images.record(key(0), &tiny));
        assert!(images.finish_frame(&none).is_empty());
        assert!(images.record(key(1), &tiny));
        assert!(images.finish_frame(&none).is_empty());
        assert!(images.record(key(2), &tiny));
        assert_eq!(images.finish_frame(&none), [key(0)]);
        assert_eq!(images.bytes, 8);

        // Using key 1 again in this frame makes key 2 the inactive entry to go.
        assert!(!images.record(key(1), &tiny));
        assert!(images.record(key(0), &tiny));
        assert_eq!(images.finish_frame(&none), [key(2)]);

        // Multiple images used in the same frame stay cached even when together they exceed
        // the cap, so a single frame never thrashes by evicting its own visible images.
        assert!(!images.record(key(0), &tiny));
        assert!(!images.record(key(1), &tiny));
        assert!(images.record(key(3), &tiny));
        assert!(images.record(key(4), &tiny));
        assert!(images.finish_frame(&none).is_empty());
        assert_eq!(images.bytes, 16);

        // Once the older ones stop being drawn, the next frame evicts them down to the cap.
        assert!(!images.record(key(4), &tiny));
        assert!(images.record(key(5), &tiny));
        assert_eq!(images.finish_frame(&none), [key(0), key(1), key(3)]);
        assert_eq!(images.bytes, 8);

        let mut one = TrackedImages {
            capacity: 1,
            ..Default::default()
        };
        assert!(one.record(key(3), &tiny));
        assert!(one.finish_frame(&none).is_empty());
        assert_eq!(one.bytes, 4);
        assert!(one.record(key(4), &tiny));
        assert_eq!(one.finish_frame(&none), [key(3)]);
        assert_eq!(one.bytes, 4);
    }

    fn png(path: &Path, red: u8) -> Resource {
        image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_pixel(
            1,
            1,
            image::Rgba([red, 0, 0, 255]),
        )
        .save(path)
        .expect("write the test image");
        Resource::from(path.to_path_buf())
    }

    /// Images drawn in the same frame stay cached even when their combined size exceeds the
    /// cap, and are reclaimed once a later frame no longer uses them.
    #[gpui::test]
    fn active_frame_images_are_not_evicted_mid_frame(cx: &mut TestAppContext) {
        let temporary = tempfile::tempdir().expect("a temporary folder");
        let resources: Vec<Resource> = (0..4)
            .map(|index| png(&temporary.path().join(format!("{index}.png")), index as u8))
            .collect();
        cx.update(|cx| {
            cx.default_global::<TrackedImages>().capacity = 8;
        });

        let mut loaded = Vec::new();
        for resource in &resources {
            assert!(
                cx.update(|cx| cx.fetch_asset::<ImgResourceLoader>(resource))
                    .is_none()
            );
            cx.run_until_parked();
            let Some(Ok(image)) = cx.update(|cx| cx.fetch_asset::<ImgResourceLoader>(resource))
            else {
                panic!("the test image loaded");
            };
            loaded.push(image);
        }

        // Frame 1: draw resources 0, 1, and 2 together (12 bytes > 8 byte cap).
        cx.update(|cx| {
            for index in 0..3 {
                note_image_asset(
                    ImageAssetKey::Web(resources[index].clone()),
                    &loaded[index],
                    cx,
                );
            }
        });
        cx.run_until_parked();
        for resource in &resources[..3] {
            assert!(cx.update(|cx| cx.has_asset::<ImgResourceLoader>(resource)));
        }

        // Frame 2: only resource 3 is drawn, so inactive resources 0 and 1 are evicted.
        cx.update(|cx| {
            note_image_asset(ImageAssetKey::Web(resources[3].clone()), &loaded[3], cx);
        });
        cx.run_until_parked();
        assert!(!cx.update(|cx| cx.has_asset::<ImgResourceLoader>(&resources[0])));
        assert!(!cx.update(|cx| cx.has_asset::<ImgResourceLoader>(&resources[1])));
        assert!(cx.update(|cx| cx.has_asset::<ImgResourceLoader>(&resources[2])));
        assert!(cx.update(|cx| cx.has_asset::<ImgResourceLoader>(&resources[3])));
    }

    struct Picture(Arc<RenderImage>);

    impl Render for Picture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(img(self.0.clone()).size(px(10.)))
        }
    }

    struct Beside(Entity<Picture>);

    impl Render for Beside {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(still(&self.0))
        }
    }

    /// A picture in a part that stays as it was drawn isn't used on each frame, but it shows:
    /// dropped for the pictures opened beside it, it would be blank, and asked for again, as
    /// its part is next drawn.
    #[gpui::test]
    fn a_picture_that_shows_is_not_evicted(cx: &mut TestAppContext) {
        let temporary = tempfile::tempdir().expect("a temporary folder");
        let resources: Vec<Resource> = (0..4)
            .map(|index| png(&temporary.path().join(format!("{index}.png")), index as u8))
            .collect();
        cx.update(|cx| {
            crate::init_for_test(cx);
            set_image_asset_cap_for_test(8, cx);
        });
        let load = |index: usize, cx: &mut TestAppContext| {
            let resource = resources[index].clone();
            cx.update(|cx| cx.fetch_asset::<ImgResourceLoader>(&resource));
            cx.run_until_parked();
            let image = cx.update(|cx| cx.fetch_asset::<ImgResourceLoader>(&resource));
            let Some(Ok(image)) = image else {
                panic!("the test image loaded");
            };
            cx.update(|cx| note_image_asset(ImageAssetKey::Web(resource), &image, cx));
            cx.run_until_parked();
            image
        };
        let shown = load(0, cx);
        let (_, cx) = cx.add_window_view(|_, cx| Beside(cx.new(|_| Picture(shown))));
        for index in 1..4 {
            load(index, cx);
        }
        let is_kept = |index: usize, cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| cx.has_asset::<ImgResourceLoader>(&resources[index]))
        };
        assert!(is_kept(0, cx), "it shows");
        assert!(!is_kept(1, cx), "opened first, and gone since");
        assert!(is_kept(3, cx));
    }
}
