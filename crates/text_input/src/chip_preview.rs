//! What hovering a chip shows: its text, or its image fitted to a size.

use gpui::{
    Anchor, AnyElement, App, Context, ImageSource, Img, Pixels, Size, Window, anchored, deferred,
    div, img, point, prelude::*, px, size,
};
use theme::ActiveTheme as _;

use crate::{CHIP_IMAGE_PREVIEW_SIZE, ChipPreview, TextInput};

/// An image at its own size, or smaller to fit in `max`, keeping its shape. A plain `img` takes
/// the image's size and then limits its width and height each on its own, which crops or
/// stretches an image larger than both limits.
#[derive(IntoElement)]
pub struct FittedImage {
    source: ImageSource,
    max: Size<Pixels>,
    image: Img,
}

impl FittedImage {
    pub fn new(source: ImageSource, max: Size<Pixels>) -> Self {
        Self {
            image: img(source.clone()),
            source,
            max,
        }
    }

    /// Styles the image element, as with its loading and fallback elements.
    pub fn map_image(mut self, map: impl FnOnce(Img) -> Img) -> Self {
        self.image = map(self.image);
        self
    }
}

impl RenderOnce for FittedImage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(size) = image_size(&self.source, window, cx) else {
            // Loading or failed: the image element shows its loading or fallback element.
            return self.image.max_w(self.max.width).max_h(self.max.height);
        };
        let scale = (self.max.width / size.width)
            .min(self.max.height / size.height)
            .min(1.);
        self.image.w(size.width * scale).h(size.height * scale)
    }
}

/// The size of an image that's loaded, as an `img` of it lays out.
pub fn image_size(source: &ImageSource, window: &mut Window, cx: &mut App) -> Option<Size<Pixels>> {
    let image = match source {
        ImageSource::Custom(load) => load(window, cx)?.ok()?,
        ImageSource::Image(image) => image.clone().use_render_image(window, cx)?,
        ImageSource::Render(image) => image.clone(),
        ImageSource::Resource(_) => return None,
    };
    let pixels = image.size(0);
    (pixels.width.0 > 0 && pixels.height.0 > 0)
        .then(|| size(px(pixels.width.0 as f32), px(pixels.height.0 as f32)))
}

impl TextInput {
    /// What hovering a chip shows, above it.
    pub(super) fn render_chip_preview(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, bounds) = self.hovered_chip?;
        let chip = self.chips.iter().find(|chip| chip.id == id)?;
        let colors = cx.theme().colors();
        let content = match &chip.preview {
            ChipPreview::Text(text) => div()
                .px_2()
                .py_1()
                .text_sm()
                .text_color(colors.text)
                .child(text.clone())
                .into_any_element(),
            ChipPreview::Image(image) => div()
                .p_1()
                .child(FittedImage::new(image.clone(), CHIP_IMAGE_PREVIEW_SIZE))
                .into_any_element(),
        };
        Some(
            deferred(
                anchored()
                    .position(point(bounds.left(), bounds.top() - px(4.)))
                    .anchor(Anchor::BottomLeft)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .bg(colors.elevated_surface_background)
                            .border_1()
                            .border_color(colors.border)
                            .rounded_md()
                            .shadow_md()
                            .child(content),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
