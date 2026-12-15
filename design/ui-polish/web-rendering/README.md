# The web app's drawing against the desktop app's

The user's report, December 14, 2026: on the web (agent.1lc.uz, the app built for wasm on
`crates/gpui_web`) "things look emulated" beside the desktop app, and text and everything else
should look the same everywhere. This is what was compared, what differed and why, and what
was changed, with crops in `img/crops/` (each is the same region of two or three captures,
enlarged without smoothing so single device pixels show).

**In short:** on Linux the page and the app already drew the same pixels, except for LCD
subpixel text. The "emulated" look is a Mac's: there the app draws text with CoreText and
CoreGraphics (unhinted outlines, thickened by font smoothing, blended plainly), while the
page drew the Linux app's text (hinted outlines, no thickening, DirectWrite-style gamma and
contrast) and, in a browser with WebGPU, with LCD color fringes that macOS itself gave up
years ago. Text in a Mac's browser was 14 to 21% lighter than in the app. The page now picks
its text style by the browser's operating system, and in a Mac's browser draws within about
3% of the app's weight.

## What was compared

| Pair | How | Size and scales |
| --- | --- | --- |
| Linux app against Chrome on Linux | The app under Xvfb and headless Chrome 156 (WebGL2 on SwiftShader; headless Chrome there has no WebGPU) on a build box, one scratch `agentz-server` with the mock agent behind both, the same thread (`demo`), Settings, composer, model picker and selection, theme Neutral Dark | 1280×800 at 1x, 1.5x and 2x |
| The page in Chrome on macOS, before and after | Headless Chrome 154 on the Mac box (macOS 26) with real WebGPU on Metal, the same screens and server | 1280×800 at 1x and 2x |
| The macOS app's text and renderer against the web's | One view (a thread with markdown and code beside a sidebar, dark and light) drawn three ways on the Mac box by `crates/gpui_wgpu/tests/mac_app_parity.rs`: with the macOS app's text system and Metal renderer, with the web's text system and renderer as they were, and as they are now | 640×440 at 1x and 2x |
| CoreGraphics against swash, glyph by glyph | `crates/gpui_wgpu/tests/mac_text_parity.rs`: 78 glyphs of IBM Plex Sans (Regular, SemiBold) and Lilex at 11 to 84 pixels per em, at each of GPUI's five dilation levels | — |

The macOS app itself couldn't be screenshotted: `screencapture` on the Mac box has no Screen
Recording permission ("could not create image from display"), and the box has too little
disk for a build of the app. The third row stands in for it: it is the app's own text system
and renderer, drawing the app's fonts, sizes and colors, but not the app's screens.

## What differed, and what was done

| Checked | Found | Now |
| --- | --- | --- |
| Hinting | The page drew swash's hinted outlines everywhere, as the Linux app does. CoreText doesn't hint, so on a Mac stems, x-heights and crossbars sat on other pixels than the app's. | Unhinted in a Mac's and an iPhone's or iPad's browser (`GlyphRasterization`). |
| Weight | CoreGraphics thickens glyphs (font smoothing), more for lighter text; GPUI passes the level as `dilation`, which the web's rasterizer ignored. Fitted against CoreGraphics, the thickening is 1.3% of the font size for dark text up to 3.5% for white, at most 0.64 px, evenly to both sides but only upwards from the baseline. | The same thickening in a Mac's browser (`GlyphRasterization::Smoothed`), with the app's own rule for the level. |
| Gamma and contrast | The web's shader corrects glyph (and icon) coverage with gamma 1.8 and enhanced contrast, as DirectWrite does; GPUI's Metal renderer uses the coverage as the alpha. | The coverage as the alpha in a Mac's and an iOS browser (`GlyphBlending::Linear`), for glyphs and icons alike. |
| Subpixel or grayscale antialiasing | With WebGPU's dual-source blending (Chrome on a Mac has it) the page drew LCD subpixel text; the macOS app draws grayscale. On phones it would too, where panels have no RGB stripes. | Grayscale on Macs, iOS and touch devices; LCD only on desktop Linux and Windows browsers that can blend it, as the Linux app does. |
| Glyph positions at scales above 1 | A bug in the shared rasterizer: the subpixel offset was divided by the scale factor, though swash takes it in device pixels. At 2x a glyph laid out half a pixel over moved 0.22 px, so letter spacing was uneven on HiDPI, in the Linux app too. | Fixed for the web and the Linux app. |
| Baseline, line height, letter spacing | The same. The web's layout (cosmic-text) puts every line where CoreText puts it: the closest whole-pixel alignment of the two pictures is no move at all. | — |
| devicePixelRatio, canvas size against CSS size | Right where the ratio is the display's own: the canvas backing is the browser's device-pixel box (1280×800 CSS drew 1920×1200 at 1.5x and 2560×1600 at 2x, 390×660 drew 1170×1980 at 3x). Under DevTools' device emulation the browser raises the ratio but reports the CSS size as that box, so an emulated phone at ratio 3 was laid out a third as wide and drawn three times too large, cut off, with taps landing elsewhere (below). | A box that disagrees with CSS size × ratio by more than a pixel isn't believed (`canvas_size.rs`). |
| Icons and SVG | The same rasterizer (resvg) and positions: on Linux the page's icons are the app's to within one level of 255. On a Mac only their blending differed (above). | Fixed with the blending. |
| Colors, alpha blending | The same values on Linux (backgrounds, borders, fills and icons to within one level of 255), and between Metal and the web's renderer on the Mac box. | — |
| Shadows, corner radii, borders | The same: without its text, the test view drawn by the web's renderer and by Metal is the same picture, with no pixel differing (1x and 2x, dark and light), and the page's popover, shadow and corners are the Linux app's. | — |
| Cursor shapes | The two diagonal resize cursors were swapped (`nesw-resize` for a north-west to south-east edge). The rest map as on the desktop. | Fixed (`cursor.rs`). |
| Wheel and trackpad scrolling | A trackpad's pixel deltas, with the system's momentum, were passed on as they came, which is smooth. A mouse wheel's notch (100 px in Chrome, 3 lines in Firefox) jumped at once, where the browser's own pages animate it. Page-mode deltas were taken as pixels. | Notches are spread over about a quarter of a second, easing out (`wheel.rs`); trackpads and Macs (macOS smooths wheels itself) are left alone. |
| Selection, focus rings, carets | The same code and the same pixels. | — |
| Font fallback | The page has no system fonts: missing glyphs come from the browser's own fonts through a canvas (`CanvasFontFallback::All`), and prompt symbols from JuliaMono. Not changed. | — |

Not changed, and why:

- **LCD text in Chrome on Linux.** Where the page only gets WebGL2 it can't blend LCD text
  (no dual-source blending), so it's grayscale beside the Linux app's LCD text (the Linux
  crops below). The glyphs are otherwise the same.
- **Small text on a 1x Mac display.** At 11 to 18 pixels per em CoreGraphics also fits some
  heights to the pixel grid, differently at each size, which one rule doesn't reproduce: the
  page's 1x text is as heavy as the app's but 10% of its ink sits on other pixels (3 to 4%
  at 2x).
- **Wide-gamut displays.** The macOS app's layer has no color space of its own, the page's
  canvas is sRGB. Whether that shows on a P3 display couldn't be checked: the Mac box has no
  display to look at.
- **Android and Windows.** No app to compare with; they keep the Linux style (Windows with
  LCD text where the browser can).

## Ratio 3 on a phone: emulation, not phones

Two other subthreads saw the page about three times too large at Chrome's phone emulation
(390×660, ratio 3; `design/ui-polish/touch/dpr3-zoom.png`), cut off, with taps missing, and
asked whether real phones, which are ratio 3, have it too. They don't: it was the emulation,
and the change above already covers it. `tools/dpr3-probe.js` in headless Chrome 159, on a
build without the change and on this one:

| | `devicePixelRatio` | Device-pixel box the browser reports | Canvas before | Canvas after |
| --- | --- | --- | --- | --- |
| Emulated ratio 3 (`Emulation.setDeviceMetricsOverride`) | 3 | 390×660, the CSS size | 390×660: laid out 130×220, drawn at 3x | 1170×1980 |
| A real ratio of 3 (`--force-device-scale-factor=3`) | 3 | 1170×1980 | 1170×1980 | 1170×1980 |

The page took its size in device pixels from the box and its scale from the ratio. A display
whose ratio really is 3 reports a box three times the CSS size, so the two agree; the
emulation raises the ratio alone. Safari, which reports no box, always had CSS size × ratio.
With the change the page draws the same under emulation as at a real ratio of 3, and a tap
lands where it's aimed:

![](img/crops/dpr3-canvas.png)
![](img/crops/dpr3-tap.png)

A real phone wasn't used: the real ratio here is desktop Chrome told its display is 3x.

## The numbers

The macOS app's text system and renderer against the web's, on the Mac box
(`mac_app_parity.rs`). Ink is how much the text changes the picture; distance is how much of
the app's ink the web's picture puts elsewhere.

| | Ink before | Ink after | Distance before | Distance after |
| --- | --- | --- | --- | --- |
| Dark, 2x | 82.0% of the app's | 99.0% | 23.5% | 3.9% |
| Dark, 1x | 78.7% | 98.5% | 27.8% | 9.5% |
| Light, 2x | 85.7% | 99.9% | 21.5% | 3.3% |
| Light, 1x | 83.9% | 96.8% | 27.2% | 11.2% |

"Before" there is drawn without LCD fringes (a test window has none), so the page in a real
Chrome on a Mac was further off than these say.

CoreGraphics against swash, glyph by glyph (`mac_text_parity.rs`), IBM Plex Sans Regular,
difference as a share of CoreGraphics' coverage. The second column is the best thickening
found for that size alone; the page uses one rule fitted across the sizes, which the table
above measures as a whole.

| Pixels per em | Hinted, as before | Unhinted and thickened, best fit |
| --- | --- | --- |
| 14 (14 px at 1x), dark text | 24% | 10% |
| 14, white text | 36% | 7% |
| 28 (14 px at 2x), dark text | 20% | 3% |
| 28, white text | 28% | 4% |

## Crops

### A Mac: the app's text and renderer, the web's before and after

Dark, 2x:

![](img/crops/mac-dark-2x-text.png)
![](img/crops/mac-dark-2x-code.png)
![](img/crops/mac-dark-2x-sidebar.png)

Dark, 1x:

![](img/crops/mac-dark-1x-text.png)
![](img/crops/mac-dark-1x-code.png)

Light, 2x and 1x:

![](img/crops/mac-light-2x-text.png)
![](img/crops/mac-light-2x-code.png)
![](img/crops/mac-light-1x-text.png)

### The page in Chrome on macOS, before and after

Before: hinted, thin, with LCD fringes. After: grayscale, as heavy as the app.

![](img/crops/mac-chrome-thread-2x-text.png)
![](img/crops/mac-chrome-thread-1x-text.png)
![](img/crops/mac-chrome-thread-2x-sidebar.png)
![](img/crops/mac-chrome-settings-2x.png)

The same build told it runs on a Mac, in Chrome on Linux (no WebGPU, so no fringes before):

![](img/crops/as-mac-thread-2x-text.png)
![](img/crops/as-mac-thread-1x-text.png)
![](img/crops/as-mac-thread-2x-sidebar.png)

### Linux: the app, the page before and after

The same glyphs, colors, icons, radii and shadows; the app's text is LCD, the page's
grayscale (WebGL2).

![](img/crops/linux-thread-1x-text.png)
![](img/crops/linux-thread-1.5x-text.png)
![](img/crops/linux-thread-2x-text.png)
![](img/crops/linux-thread-2x-titlebar.png)
![](img/crops/linux-menu-2x-popover.png)
![](img/crops/linux-menu-1x-popover.png)
![](img/crops/linux-composer-2x.png)
![](img/crops/linux-selection-2x.png)
![](img/crops/linux-settings-1x.png)

The Linux app at 2x, before and after glyphs sit at the subpixel position they were laid out
at:

![](img/crops/linux-native-2x-positions.png)

### CoreGraphics' dilation levels against swash

Rows, top to bottom: CoreGraphics at dilation 0 to 4, swash hinted (the page before), swash
unhinted at embolden strengths 0, 0.1, 0.2, 0.3 and 0.4. IBM Plex Sans, 14 px.

![](img/mac/glyphs-PlexSans-Regular-14px-1x-dark.png)
![](img/mac/glyphs-PlexSans-Regular-14px-2x-dark.png)

## Where the changes are

- `crates/gpui_wgpu/src/cosmic_text_system.rs`: `GlyphRasterization` (`Hinted`, the default
  and the Linux app's; `Unhinted`; `Smoothed`), the thickening and its dilation level, and
  the subpixel offset in device pixels.
- `crates/gpui_wgpu/src/wgpu_renderer.rs`: `GlyphBlending` (`GammaCorrected`, the default;
  `Linear`) and `set_glyph_blending`.
- `crates/gpui_web/src/text_style.rs`: the style by the browser's operating system, used by
  `platform.rs`, `text_system.rs` and `window.rs`.
- `crates/gpui_web/src/canvas_size.rs`, `cursor.rs`, `wheel.rs`: the canvas size, the cursor
  names and the wheel.

## Running it again

- `tools/capture.sh <label>` captures the Linux app and the page on a build box into
  `img/<label>/` (`box-setup.sh`, `box-capture.sh`, `native-capture.sh`, `web-capture.js`,
  `seed-data.js`, `tls_server.py`; `WEBCAP_HOST_MAC=1` has the page believe it's in a Mac's
  browser); `tools/teardown.sh [box]` stops what it started. `tools/mac-matrix.sh` captures the
  page in Chrome on the Mac box (`mac-capture.sh`, `mac-capture.js`, `mac-pairdump.js`).
  `tools/wheel-check.js` measures a wheel notch, and `tools/dpr3-probe.js` reads the canvas
  size at ratio 3, emulated and real.
- `python3 tools/make-crops.py` cuts the crops. Only the 1x captures are kept here, so it
  skips the crops whose captures are gone.
- On a Mac with a GPU: `cargo test -p gpui_wgpu --features test-support --test
  mac_app_parity -- --ignored --nocapture` draws the three pictures of `img/mac/` and prints
  the first table; `cargo test -p gpui_wgpu --test mac_text_parity -- --ignored --nocapture`
  prints the glyph measurements the thickening was fitted to.

## Not verified

- The macOS app's own window (no Screen Recording permission on the Mac box), a real
  display of any kind (all captures are headless), a wide-gamut display.
- Safari, Firefox, Windows, Android and a real phone.
- The wheel in a browser, beyond this: driven through the DevTools protocol in headless
  Chrome, a 37 px delta moved the page exactly 37 px at once, and a 100 px notch moved it,
  but the box was too slow to catch the frames in between or measure where it stopped
  (`tools/wheel-check.js`). The spreading itself (the steps shrink, sum to the notch and end)
  is covered by `wheel.rs`'s tests. Nobody has felt it by hand, and the protocol's wheel
  events always say `wheelDeltaY` ±120, unlike a real trackpad's.
