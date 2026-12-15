//! The canvas backing size in device pixels, from the ResizeObserver entry and the device
//! pixel ratio.

/// The canvas's size in device pixels: the browser's own count when it gives one
/// (`devicePixelContentBoxSize`), else the CSS size times the device pixel ratio. DevTools'
/// device emulation raises `devicePixelRatio` but reports the CSS size as the device-pixel
/// box, which would draw at 1x and stretch it, so a box that disagrees with the ratio by more
/// than a pixel is not believed.
pub(crate) fn physical_size(
    device_pixel_box: Option<(f64, f64)>,
    css_size: (f64, f64),
    device_pixel_ratio: f64,
) -> (u32, u32) {
    let from_ratio = (
        (css_size.0 * device_pixel_ratio).round() as u32,
        (css_size.1 * device_pixel_ratio).round() as u32,
    );
    if let Some((box_width, box_height)) = device_pixel_box {
        let agrees = (box_width - css_size.0 * device_pixel_ratio).abs() <= 1.0
            && (box_height - css_size.1 * device_pixel_ratio).abs() <= 1.0;
        if agrees {
            return (box_width.round() as u32, box_height.round() as u32);
        }
    }
    from_ratio
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_agreeing_with_the_ratio_is_used() {
        assert_eq!(
            physical_size(Some((1921.0, 1200.0)), (1280.5, 800.0), 1.5),
            (1921, 1200)
        );
    }

    #[test]
    fn devtools_emulation_is_not_believed() {
        assert_eq!(
            physical_size(Some((390.0, 660.0)), (390.0, 660.0), 3.0),
            (1170, 1980)
        );
    }

    #[test]
    fn without_a_box_the_ratio_decides() {
        assert_eq!(physical_size(None, (1280.5, 800.0), 1.5), (1921, 1200));
        assert_eq!(physical_size(None, (1280.0, 800.0), 1.0), (1280, 800));
    }

    #[test]
    fn dpr_one_is_untouched() {
        assert_eq!(
            physical_size(Some((1280.0, 800.0)), (1280.0, 800.0), 1.0),
            (1280, 800)
        );
    }
}
