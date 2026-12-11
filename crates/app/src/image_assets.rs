//! A bound on GPUI's decoded image assets. Attachments, files, web images and remote icons
//! load through `window.use_asset`, whose cache otherwise keeps every uncompressed image until
//! the app quits.

use std::sync::Arc;

use gpui::{App, Global, ImgResourceLoader, RenderImage, Resource};
use lru::LruCache;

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

struct TrackedImages {
    entries: LruCache<ImageAssetKey, usize>,
    bytes: usize,
    capacity: usize,
}

impl Default for TrackedImages {
    fn default() -> Self {
        Self {
            entries: LruCache::unbounded(),
            bytes: 0,
            capacity: IMAGE_ASSET_CAP,
        }
    }
}

impl Global for TrackedImages {}

impl TrackedImages {
    fn track(&mut self, key: ImageAssetKey, image: &Arc<RenderImage>) -> Vec<ImageAssetKey> {
        // A source's decoded image doesn't change; using it only makes it recent again.
        if self.entries.get_mut(&key).is_some() {
            return Vec::new();
        }
        let bytes = image_bytes(image);
        self.entries.put(key, bytes);
        self.bytes = self.bytes.saturating_add(bytes);
        let mut evictions = Vec::new();
        while self.bytes > self.capacity && self.entries.len() > 1 {
            let Some((evicted, bytes)) = self.entries.pop_lru() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(bytes);
            evictions.push(evicted);
        }
        evictions
    }
}

/// Remembers a loaded image and evicts the least recently used assets over the cap. The image
/// just used is kept even when it alone is larger than the cap: evicting what is on screen
/// would decode it again on the next frame, and the next image evicts it.
pub(crate) fn note_image_asset(key: ImageAssetKey, image: &Arc<RenderImage>, cx: &mut App) {
    let evictions = cx.default_global::<TrackedImages>().track(key, image);
    for evicted in evictions {
        match evicted {
            ImageAssetKey::Attachment(request) => cx.remove_asset::<AttachmentLoader>(&request),
            ImageAssetKey::Web(resource) => cx.remove_asset::<ImgResourceLoader>(&resource),
            ImageAssetKey::Favicon(request) => cx.remove_asset::<RemoteFaviconLoader>(&request),
        }
    }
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

    use gpui::{ImgResourceLoader, SharedUri, TestAppContext};

    use super::*;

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

    /// The cache counts decoded bytes, evicts the least recently used image, and keeps the
    /// image just used even when it is over the cap by itself.
    #[test]
    fn images_over_the_cap_evict_the_least_recently_used() {
        let mut images = TrackedImages {
            capacity: 8,
            ..Default::default()
        };
        let tiny = image(1, 1);
        assert_eq!(image_bytes(&tiny), 4);

        assert!(images.track(key(0), &tiny).is_empty());
        assert!(images.track(key(1), &tiny).is_empty());
        assert_eq!(images.track(key(2), &tiny), [key(0)]);
        assert_eq!(images.bytes, 8);

        // Using key 1 again makes key 2 the one to go.
        assert!(images.track(key(1), &tiny).is_empty());
        assert_eq!(images.track(key(0), &tiny), [key(2)]);

        let mut one = TrackedImages {
            capacity: 1,
            ..Default::default()
        };
        assert!(one.track(key(3), &tiny).is_empty());
        assert_eq!(one.bytes, 4);
        assert_eq!(one.track(key(4), &tiny), [key(3)]);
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

    /// Evicting an image removes it from GPUI's asset cache too, so its pixels can be freed.
    #[gpui::test]
    fn eviction_removes_the_cached_asset(cx: &mut TestAppContext) {
        let temporary = tempfile::tempdir().expect("a temporary folder");
        let resources: Vec<Resource> = (0..3)
            .map(|index| png(&temporary.path().join(format!("{index}.png")), index as u8))
            .collect();
        cx.update(|cx| {
            cx.default_global::<TrackedImages>().capacity = 8;
        });

        for resource in &resources {
            assert!(
                cx.update(|cx| cx.fetch_asset::<ImgResourceLoader>(resource))
                    .is_none()
            );
            cx.run_until_parked();
            let image = cx.update(|cx| cx.fetch_asset::<ImgResourceLoader>(resource));
            let Some(Ok(image)) = image else {
                panic!("the test image loaded");
            };
            cx.update(|cx| note_image_asset(ImageAssetKey::Web(resource.clone()), &image, cx));
        }

        assert!(!cx.update(|cx| cx.has_asset::<ImgResourceLoader>(&resources[0])));
        assert!(cx.update(|cx| cx.has_asset::<ImgResourceLoader>(&resources[1])));
        assert!(cx.update(|cx| cx.has_asset::<ImgResourceLoader>(&resources[2])));
    }
}
