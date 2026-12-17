//! The Apple text system's tests: fonts, layout and rasterization through Core Text.

use super::MAX_SIZED_FONTS;
use crate::AppleTextSystem;
use core_foundation::base::TCFType;
use gpui::{FontFallbacks, FontFeatures, FontId, FontRun, GlyphId, PlatformTextSystem, font, px};
use std::sync::Arc;

#[test]
fn color_glyph_support_is_detected_from_tables() {
    let fonts = AppleTextSystem::new();
    fonts
        .add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/lilex/Lilex-Regular.ttf"
            )),
            std::borrow::Cow::Borrowed(include_bytes!(
                "../../../gpui/test_fonts/GpuiTestColor.ttf"
            )),
        ])
        .unwrap();

    let monochrome_id = fonts.font_id(&font("Lilex")).unwrap();
    let color_id = fonts.font_id(&font("GpuiTestColor")).unwrap();
    let state = fonts.0.read();
    assert!(!state.is_emoji(monochrome_id));
    assert!(state.is_emoji(color_id));
}

#[test]
fn test_reload_family_with_features_and_fallbacks() {
    let fonts = AppleTextSystem::new();
    let mut font = font("Helvetica");
    let original_id = fonts.font_id(&font).unwrap();
    font.features = FontFeatures::disable_ligatures();
    font.fallbacks = Some(FontFallbacks(Arc::new(vec!["Times".into()])));
    let configured_id = fonts.font_id(&font).unwrap();
    assert_ne!(original_id, configured_id);
    assert_eq!(fonts.font_id(&font).unwrap(), configured_id);
    assert!(fonts.glyph_for_char(configured_id, 'm').is_some());
    let layout = fonts.layout_line(
        "office",
        px(16.),
        &[FontRun {
            font_id: configured_id,
            len: 6,
        }],
    );
    assert_eq!(layout.len, 6);
    assert!(!layout.runs.is_empty());
}

#[test]
fn test_layout_line_sets_a_lone_run_at_its_exact_size() {
    use core_foundation::attributed_string::CFMutableAttributedString;
    use core_foundation::base::{CFRange, TCFType};
    use core_foundation::string::CFString;
    use core_text::line::CTLine;
    use core_text::string_attributes::kCTFontAttributeName;

    let fonts = AppleTextSystem::new();
    let font_id = fonts.font_id(&font(".SystemUIFont")).unwrap();
    let text = "Hamburgefonstiv 0123 Wafer";
    let bom = "\u{feff}";
    let with_bom = format!("{bom}{text}");
    for size in [11., 17., 22.] {
        let exact = fonts.0.read().fonts[font_id.0]
            .native_font()
            .clone_with_font_size(size as f64);
        let mut string = CFMutableAttributedString::new();
        string.replace_str(&CFString::new(text), CFRange::init(0, 0));
        let range = CFRange::init(0, string.char_len());
        unsafe { string.set_attribute(range, kCTFontAttributeName, &exact) };
        let line = CTLine::new_with_attributed_string(string.as_concrete_TypeRef());
        let width = line.get_typographic_bounds().width as f32;

        let layout = fonts.layout_line(
            text,
            px(size),
            &[FontRun {
                font_id,
                len: text.len(),
            }],
        );
        assert_eq!(f32::from(layout.width), width, "{size} px");

        // replace_str drops a leading BOM, so its run must not count as the previous run.
        let layout = fonts.layout_line(
            &with_bom,
            px(size),
            &[
                FontRun {
                    font_id,
                    len: bom.len(),
                },
                FontRun {
                    font_id,
                    len: text.len(),
                },
            ],
        );
        assert_eq!(f32::from(layout.width), width, "{size} px after a BOM run");
    }
}

#[test]
fn test_tab_paragraph_styles_are_cached_by_font_and_size() {
    let fonts = AppleTextSystem::new();
    let font_ids = [
        fonts.font_id(&font("Helvetica")).unwrap(),
        fonts.font_id(&font("Times")).unwrap(),
    ];
    let mut entry_count = 0;
    for font_id in font_ids {
        for font_size in [px(12.), px(24.)] {
            fonts.layout_line("abc", font_size, &[FontRun { font_id, len: 3 }]);
            entry_count += 1;
            let style = {
                let state = fonts.0.read();
                assert_eq!(state.tab_paragraph_styles.len(), entry_count);
                state
                    .tab_paragraph_styles
                    .get(&(font_id, font_size))
                    .map(|style| style.0.as_CFTypeRef())
            };
            assert!(style.is_some());
            for text in ["def", "\t", "a\tb"] {
                fonts.layout_line(
                    text,
                    font_size,
                    &[FontRun {
                        font_id,
                        len: text.len(),
                    }],
                );
                let state = fonts.0.read();
                assert_eq!(state.tab_paragraph_styles.len(), entry_count);
                assert_eq!(
                    state
                        .tab_paragraph_styles
                        .get(&(font_id, font_size))
                        .map(|style| style.0.as_CFTypeRef()),
                    style
                );
            }
        }
    }
}

#[test]
fn test_layout_line_tabs_use_four_space_intervals_at_font_size() {
    let fonts = AppleTextSystem::new();
    let font_id = fonts.font_id(&font("Helvetica")).unwrap();
    for size in [12., 24.] {
        let space = fonts.layout_line(" ", px(size), &[FontRun { font_id, len: 1 }]);
        let interval = 4. * f32::from(space.width);
        let position_after_tabs = |text: &str| {
            let layout = fonts.layout_line(
                text,
                px(size),
                &[FontRun {
                    font_id,
                    len: text.len(),
                }],
            );
            let marker_index = text.find('X').unwrap();
            let marker = layout
                .runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .find(|glyph| glyph.index == marker_index)
                .unwrap();
            f32::from(marker.position.x)
        };
        assert!((position_after_tabs("\tX") - interval).abs() < 0.01);
        assert!((position_after_tabs("\t\tX") - 2. * interval).abs() < 0.01);
        assert!((position_after_tabs(" \tX") - interval).abs() < 0.01);

        let trailing = fonts.layout_line("\t\t", px(size), &[FontRun { font_id, len: 2 }]);
        assert!((f32::from(trailing.width) - 2. * interval).abs() < 0.01);
    }
}

#[test]
fn test_layout_line_tabs_use_initial_font_across_runs() {
    let fonts = AppleTextSystem::new();
    let first = fonts.font_id(&font("Helvetica")).unwrap();
    let second = fonts.font_id(&font("Times")).unwrap();
    let size = px(18.);
    let first_space = fonts.layout_line(
        " ",
        size,
        &[FontRun {
            font_id: first,
            len: 1,
        }],
    );
    let second_space = fonts.layout_line(
        " ",
        size,
        &[FontRun {
            font_id: second,
            len: 1,
        }],
    );
    assert!((f32::from(first_space.width) - f32::from(second_space.width)).abs() > 0.01);

    let text = " \t\tX";
    let layout = fonts.layout_line(
        text,
        size,
        &[
            FontRun {
                font_id: first,
                len: 1,
            },
            FontRun {
                font_id: second,
                len: text.len() - 1,
            },
        ],
    );
    let marker = layout
        .runs
        .iter()
        .flat_map(|run| &run.glyphs)
        .find(|glyph| glyph.index == text.find('X').unwrap())
        .unwrap();
    assert!((f32::from(marker.position.x) - 8. * f32::from(first_space.width)).abs() < 0.01);
}

#[test]
fn test_layout_line_breaks_ligatures_between_runs() {
    let fonts = AppleTextSystem::new();
    fonts
        .add_fonts(vec![
            include_bytes!("../../../../assets/fonts/lilex/Lilex-Regular.ttf")
                .as_slice()
                .into(),
        ])
        .unwrap();
    let glyphs = |text: &str, runs: &[(FontId, usize)]| -> Vec<GlyphId> {
        let runs = runs
            .iter()
            .map(|&(font_id, len)| FontRun { font_id, len })
            .collect::<Vec<_>>();
        fonts
            .layout_line(text, px(16.), &runs)
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.id))
            .collect()
    };

    let lilex = fonts.font_id(&font("Lilex")).unwrap();
    let gt = glyphs(">", &[(lilex, 1)])[0];
    assert_ne!(glyphs(">>>", &[(lilex, 3)]), vec![gt; 3], ">>> as one run");
    assert_eq!(
        glyphs(">>>", &[(lilex, 1), (lilex, 1), (lilex, 1)]),
        vec![gt; 3]
    );
    let mut split = glyphs(">>", &[(lilex, 2)]);
    split.push(gt);
    assert_eq!(glyphs(">>>", &[(lilex, 2), (lilex, 1)]), split);
    let mut split = vec![gt];
    split.extend(glyphs(">>", &[(lilex, 2)]));
    assert_eq!(glyphs(">>>", &[(lilex, 1), (lilex, 2)]), split);

    // Distinct font ids that resolve to the same font.
    let zed_mono = fonts.font_id(&font(".ZedMono")).unwrap();
    let mut no_fallbacks = font("Lilex");
    no_fallbacks.fallbacks = Some(FontFallbacks(Arc::new(Vec::new())));
    let no_fallbacks = fonts.font_id(&no_fallbacks).unwrap();
    for other in [zed_mono, no_fallbacks] {
        assert_ne!(lilex, other);
        assert_eq!(
            glyphs(">>>", &[(lilex, 1), (other, 1), (lilex, 1)]),
            vec![gt; 3]
        );
    }

    // Empty runs between two runs of one font.
    let times = fonts.font_id(&font("Times")).unwrap();
    let helvetica = fonts.font_id(&font("Helvetica")).unwrap();
    let system = fonts.font_id(&font(".SystemUIFont")).unwrap();
    let mut split = glyphs("f", &[(times, 1)]);
    split.extend(glyphs("i", &[(times, 1)]));
    assert_ne!(glyphs("fi", &[(times, 2)]), split, "fi as one run");
    assert_eq!(
        glyphs("fi", &[(times, 1), (helvetica, 0), (system, 0), (times, 1)]),
        split
    );

    // Runs of different fonts that both fall back to Geeza Pro for Arabic.
    assert_eq!(glyphs("لا", &[(helvetica, 4)]).len(), 1, "لا as one run");
    assert_eq!(glyphs("لا", &[(helvetica, 2), (times, 2)]).len(), 2);
}

#[test]
fn test_layout_line_reuses_sized_fonts() {
    let fonts = AppleTextSystem::new();
    let font_id = fonts.font_id(&font("Helvetica")).unwrap();
    let runs = [FontRun { font_id, len: 2 }, FontRun { font_id, len: 3 }];
    fonts.layout_line("fi fl", px(16.), &runs);
    let first = fonts.0.read().sized_fonts.clone();
    fonts.layout_line("fi fl", px(16.), &runs);
    let second = fonts.0.read().sized_fonts.clone();

    // The exact size and its `next_up()` neighbour for the second run.
    assert_eq!(first.len(), 2);
    for (key, font) in &first {
        // `CTFont`'s `==` is `CFEqual`, which holds for a rebuilt copy too.
        assert_eq!(
            font.as_concrete_TypeRef(),
            second[key].as_concrete_TypeRef()
        );
    }
}

#[test]
fn test_layout_line_bounds_its_sized_fonts() {
    let fonts = AppleTextSystem::new();
    let font_id = fonts.font_id(&font("Helvetica")).unwrap();
    for step in 0..MAX_SIZED_FONTS + 10 {
        let size = px(10. + step as f32 / 64.);
        fonts.layout_line("a", size, &[FontRun { font_id, len: 1 }]);
    }
    assert!(fonts.0.read().sized_fonts.len() <= MAX_SIZED_FONTS);
}

#[test]
fn test_layout_line_bom_char() {
    let fonts = AppleTextSystem::new();
    let font_id = fonts.font_id(&font("Helvetica")).unwrap();
    let line = "\u{feff}";
    let mut style = FontRun {
        font_id,
        len: line.len(),
    };

    let layout = fonts.layout_line(line, px(16.), &[style]);
    assert_eq!(layout.len, line.len());
    assert!(layout.runs.is_empty());

    let line = "a\u{feff}b";
    style.len = line.len();
    let layout = fonts.layout_line(line, px(16.), &[style]);
    assert_eq!(layout.len, line.len());
    assert_eq!(layout.runs.len(), 1);
    assert_eq!(layout.runs[0].glyphs.len(), 2);
    assert_eq!(layout.runs[0].glyphs[0].id, GlyphId(68u32)); // a
    // There's no glyph for \u{feff}
    assert_eq!(layout.runs[0].glyphs[1].id, GlyphId(69u32)); // b

    let line = "\u{feff}ab";
    let font_runs = &[
        FontRun {
            len: "\u{feff}".len(),
            font_id,
        },
        FontRun {
            len: "ab".len(),
            font_id,
        },
    ];
    let layout = fonts.layout_line(line, px(16.), font_runs);
    assert_eq!(layout.len, line.len());
    assert_eq!(layout.runs.len(), 1);
    assert_eq!(layout.runs[0].glyphs.len(), 2);
    // There's no glyph for \u{feff}
    assert_eq!(layout.runs[0].glyphs[0].id, GlyphId(68u32)); // a
    assert_eq!(layout.runs[0].glyphs[1].id, GlyphId(69u32)); // b
}

#[test]
fn test_layout_line_zwnj_insertion() {
    let fonts = AppleTextSystem::new();
    let font_id = fonts.font_id(&font("Helvetica")).unwrap();

    let text = "hello world";
    let font_runs = &[
        FontRun { font_id, len: 5 }, // "hello"
        FontRun { font_id, len: 6 }, // " world"
    ];

    let layout = fonts.layout_line(text, px(16.), font_runs);
    assert_eq!(layout.len, text.len());

    for run in &layout.runs {
        for glyph in &run.glyphs {
            assert!(
                glyph.index < text.len(),
                "Glyph index {} is out of bounds for text length {}",
                glyph.index,
                text.len()
            );
        }
    }

    // Test with different font runs - should not insert ZWNJ
    let font_id2 = fonts.font_id(&font("Times")).unwrap_or(font_id);
    let font_runs_different = &[
        FontRun { font_id, len: 5 }, // "hello"
        // " world"
        FontRun {
            font_id: font_id2,
            len: 6,
        },
    ];

    let layout2 = fonts.layout_line(text, px(16.), font_runs_different);
    assert_eq!(layout2.len, text.len());

    for run in &layout2.runs {
        for glyph in &run.glyphs {
            assert!(
                glyph.index < text.len(),
                "Glyph index {} is out of bounds for text length {}",
                glyph.index,
                text.len()
            );
        }
    }
}

#[test]
fn test_layout_line_zwnj_edge_cases() {
    let fonts = AppleTextSystem::new();
    let font_id = fonts.font_id(&font("Helvetica")).unwrap();

    let text = "hello";
    let font_runs = &[FontRun { font_id, len: 5 }];
    let layout = fonts.layout_line(text, px(16.), font_runs);
    assert_eq!(layout.len, text.len());

    let text = "abc";
    let font_runs = &[
        FontRun { font_id, len: 1 }, // "a"
        FontRun { font_id, len: 1 }, // "b"
        FontRun { font_id, len: 1 }, // "c"
    ];
    let layout = fonts.layout_line(text, px(16.), font_runs);
    assert_eq!(layout.len, text.len());

    for run in &layout.runs {
        for glyph in &run.glyphs {
            assert!(
                glyph.index < text.len(),
                "Glyph index {} is out of bounds for text length {}",
                glyph.index,
                text.len()
            );
        }
    }

    // Test with empty text
    let text = "";
    let font_runs = &[];
    let layout = fonts.layout_line(text, px(16.), font_runs);
    assert_eq!(layout.len, 0);
    assert!(layout.runs.is_empty());
}
