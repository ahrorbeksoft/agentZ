use agentz_protocol::terminal::{
    TerminalColor, TerminalLine, TerminalLink, TerminalPoint, TerminalRange, TerminalRun,
    TerminalSelection, TerminalStyle,
};

use super::colors::{is_app_chosen_exact_color, rgb_for_index};
use super::grid_layout::{
    BackgroundRegion, LayoutPoint, collect_block_element_regions, merge_background_rows,
    merge_block_regions, run_cells, sextant_char_to_filled_bits,
};
use super::overlays::{character_at, match_rects, selection_rects};
use super::*;

#[test]
fn test_sextant_char_to_filled_bits() {
    assert_eq!(sextant_char_to_filled_bits('\u{1FB00}'), Some(0b000001));
    assert_eq!(sextant_char_to_filled_bits('\u{1FB13}'), Some(0b010100));
    // U+1FB14 skips ▌ (0b010101).
    assert_eq!(sextant_char_to_filled_bits('\u{1FB14}'), Some(0b010110));
    // U+1FB28 skips ▐ (0b101010).
    assert_eq!(sextant_char_to_filled_bits('\u{1FB28}'), Some(0b101011));
    assert_eq!(sextant_char_to_filled_bits('\u{1FB3B}'), Some(0b111110));
    assert_eq!(sextant_char_to_filled_bits('\u{1FB3C}'), None);
    assert_eq!(sextant_char_to_filled_bits('█'), None);
}

#[test]
fn test_block_element_rects_merge_across_adjacent_full_blocks() {
    let color = gpui::red();
    let mut regions = Vec::new();
    for column in 0..3 {
        assert!(collect_block_element_regions(
            LayoutPoint::new(0, column),
            '█',
            color,
            &mut regions,
        ));
    }
    let merged = merge_block_regions(regions);
    assert_eq!(
        merged,
        vec![BackgroundRegion::with_extents(0, 0, 23, 23, color)]
    );
}

/// A screenful of block characters in many colors, as a picture in a terminal is, is painted as
/// it was given, in fewer rectangles than cells and as soon as a frame needs it: comparing each
/// rectangle with every other took this one a quarter of a second in a release build.
#[test]
fn a_picture_of_block_characters_is_merged_in_one_pass() {
    const COLUMNS: i32 = 200;
    const LINES: i32 = 60;
    let mut seed = 7u32;
    let mut random = move |range: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) as usize % range
    };
    let mut regions = Vec::new();
    for line in 0..LINES {
        for column in 0..COLUMNS {
            // Half blocks, a quadrant and sextants, which are several rectangles a cell.
            let character = ['▀', '▄', '█', '▚', '\u{1FB13}', '\u{1FB0B}'][random(6)];
            let color = gpui::hsla(random(6) as f32 / 6., 0.5, 0.5, 1.);
            let point = LayoutPoint::new(line, column);
            assert!(collect_block_element_regions(
                point,
                character,
                color,
                &mut regions
            ));
        }
    }
    let paint = |regions: &[BackgroundRegion]| {
        let (width, height) = (COLUMNS as usize * 8, LINES as usize * 24);
        let mut picture = vec![None; width * height];
        for region in regions {
            for line in region.start_line..=region.end_line {
                for column in region.start_col..=region.end_col {
                    let painted = &mut picture[line as usize * width + column as usize];
                    assert_eq!(*painted, None, "no part is painted twice");
                    *painted = Some(region.color);
                }
            }
        }
        picture
    };
    let given = paint(&regions);
    let count = regions.len();
    let start = std::time::Instant::now();
    let merged = merge_block_regions(regions);
    // Some 20 ms unoptimized, where the pairs took over 10 seconds.
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
    assert!(merged.len() < count, "{} of {count}", merged.len());
    assert!(paint(&merged) == given, "the same picture");
}

/// Sextants are pushed line by line within a cell, so a row of them is joined by the merge
/// alone.
#[test]
fn sextants_side_by_side_are_one_rectangle() {
    let color = gpui::red();
    let mut regions = Vec::new();
    for column in 0..3 {
        // All but the last line of the cell, which are the two upper thirds.
        assert!(collect_block_element_regions(
            LayoutPoint::new(0, column),
            '\u{1FB0E}',
            color,
            &mut regions,
        ));
    }
    assert_eq!(
        merge_block_regions(regions),
        vec![BackgroundRegion::with_extents(0, 0, 15, 23, color)]
    );
}

#[test]
fn test_background_region_merge() {
    let color = gpui::red();
    let regions = vec![
        BackgroundRegion::new(0, 0, color),
        BackgroundRegion::new(0, 1, color),
        BackgroundRegion::new(1, 0, color),
        BackgroundRegion::new(1, 1, color),
    ];
    assert_eq!(
        merge_block_regions(regions),
        vec![BackgroundRegion::with_extents(0, 0, 1, 1, color)]
    );
}

/// Zed's `merge_background_regions`, which compares each region with every other.
fn zeds_merge(mut merged: Vec<BackgroundRegion>) -> Vec<BackgroundRegion> {
    let can_merge = |one: &BackgroundRegion, other: &BackgroundRegion| {
        if one.color != other.color {
            return false;
        }
        if one.start_line == other.start_line && one.end_line == other.end_line {
            return one.end_col + 1 == other.start_col || other.end_col + 1 == one.start_col;
        }
        one.start_col == other.start_col
            && one.end_col == other.end_col
            && (one.end_line + 1 == other.start_line || other.end_line + 1 == one.start_line)
    };
    let mut changed = true;
    while changed {
        changed = false;
        let mut i = 0;
        while i < merged.len() {
            let mut j = i + 1;
            while j < merged.len() {
                if can_merge(&merged[i], &merged[j]) {
                    let other = merged.remove(j);
                    let region = &mut merged[i];
                    region.start_line = region.start_line.min(other.start_line);
                    region.start_col = region.start_col.min(other.start_col);
                    region.end_line = region.end_line.max(other.end_line);
                    region.end_col = region.end_col.max(other.end_col);
                    changed = true;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
    }
    merged
}

/// The one-pass merge of background rows gives what Zed's merge gives, in the same order, for
/// spans as the layout builds them: each cell extends the span before it on its row.
#[test]
fn background_rows_merge_as_zeds_merge_does() {
    let colors = [gpui::red(), gpui::blue(), gpui::green()];
    let mut seed = 7u32;
    let mut random = move |range: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) % range
    };
    for _ in 0..200 {
        let mut spans: Vec<BackgroundRegion> = Vec::new();
        let lines = 1 + random(8) as i32;
        for line in 0..lines {
            // Some rows have nothing on a background, which breaks the rows above from below.
            if random(5) == 0 {
                continue;
            }
            let mut column = 0;
            while column < 24 {
                let width = 1 + random(4) as i32;
                let color = random(4);
                if let Some(&color) = colors.get(color as usize) {
                    for col in column..column + width {
                        match spans.last_mut() {
                            Some(last)
                                if last.color == color
                                    && last.start_line == line
                                    && last.end_col + 1 == col =>
                            {
                                last.end_col = col;
                            }
                            _ => spans.push(BackgroundRegion::new(line, col, color)),
                        }
                    }
                }
                column += width;
            }
        }
        assert_eq!(merge_background_rows(spans.clone()), zeds_merge(spans));
    }
}

#[test]
fn test_is_app_chosen_exact_color() {
    assert!(is_app_chosen_exact_color(TerminalColor::Rgb(1, 2, 3)));
    assert!(is_app_chosen_exact_color(TerminalColor::Indexed(16)));
    assert!(!is_app_chosen_exact_color(TerminalColor::Indexed(15)));
    assert!(!is_app_chosen_exact_color(TerminalColor::Named(1)));
}

#[test]
fn rgb_cube_matches_xterm() {
    assert_eq!(rgb_for_index(16), (0, 0, 0));
    assert_eq!(rgb_for_index(231), (5, 5, 5));
    assert_eq!(rgb_for_index(16 + 36 + 6 + 1), (1, 1, 1));
}

fn run(column: u16, text: &str, flags: u16) -> TerminalRun {
    TerminalRun {
        column,
        text: text.to_string(),
        style: TerminalStyle {
            flags,
            ..TerminalStyle::default()
        },
    }
}

fn frame(lines: Vec<TerminalLine>) -> TerminalFrame {
    TerminalFrame {
        full: true,
        columns: 10,
        screen_lines: lines.len() as u16,
        lines: lines
            .into_iter()
            .enumerate()
            .map(|(row, line)| (row as u16, line))
            .collect(),
        ..TerminalFrame::default()
    }
}

#[test]
fn wide_and_combining_runs_are_one_cell() {
    let wide = run(2, "漢", TerminalStyle::WIDE);
    let cells: Vec<_> = run_cells(&wide).collect();
    assert_eq!(cells.len(), 1);
    assert_eq!((cells[0].column, cells[0].columns), (2, 2));

    let combining = run(0, "e\u{301}", TerminalStyle::COMBINING);
    let cells: Vec<_> = run_cells(&combining).collect();
    assert_eq!(cells.len(), 1);
    assert_eq!(cells[0].text, "e\u{301}");

    let plain = run(3, "ab", 0);
    let cells: Vec<_> = run_cells(&plain).collect();
    assert_eq!(
        cells
            .iter()
            .map(|cell| (cell.column, cell.text))
            .collect::<Vec<_>>(),
        vec![(3, "a"), (4, "b")]
    );
}

#[test]
fn character_at_finds_the_cell_under_a_column() {
    let frame = frame(vec![TerminalLine {
        runs: vec![run(0, "ab", 0), run(2, "漢", TerminalStyle::WIDE)],
        ..TerminalLine::default()
    }]);
    assert_eq!(character_at(&frame, 0, 1), Some(("b".to_string(), 1)));
    assert_eq!(character_at(&frame, 0, 3), Some(("漢".to_string(), 2)));
    assert_eq!(character_at(&frame, 0, 5), None);
}

#[test]
fn a_link_under_the_mouse_takes_the_rows_it_wraps_across() {
    let line = |links: &[(u16, u16, &str)]| TerminalLine {
        links: links
            .iter()
            .map(|&(start, end, url)| TerminalLink {
                start,
                end,
                url: url.to_string(),
                explicit: false,
            })
            .collect(),
        ..TerminalLine::default()
    };
    let wrapped = "https://example.com/a";
    let frame = frame(vec![
        line(&[(0, 10, "https://other.dev")]),
        line(&[(3, 10, wrapped)]),
        line(&[(0, 10, wrapped)]),
        line(&[(0, 4, wrapped), (5, 10, "https://next.dev")]),
    ]);
    let parts = vec![(1, 3..10), (2, 0..10), (3, 0..4)];
    for (row, column) in [(1, 3), (2, 5), (3, 0)] {
        let link = link_at(&frame, row, column).expect("a link");
        assert_eq!((link.url.as_str(), &link.parts), (wrapped, &parts));
    }
    assert_eq!(link_at(&frame, 1, 2), None);
    assert_eq!(
        link_at(&frame, 3, 6).map(|link| link.parts),
        Some(vec![(3, 5..10)])
    );
}

#[test]
fn inline_rows_end_at_the_last_output() {
    let mut frame = frame(vec![
        TerminalLine {
            runs: vec![run(0, "one", 0)],
            ..TerminalLine::default()
        },
        TerminalLine {
            runs: vec![run(0, "two", 0)],
            ..TerminalLine::default()
        },
        TerminalLine::default(),
        TerminalLine::default(),
    ]);
    assert_eq!(inline_rows(&frame, 10), 0..2);
    assert_eq!(inline_rows(&frame, 1), 1..2);
    frame.lines.clear();
    frame.screen_lines = 4;
    assert_eq!(inline_rows(&frame, 10), 0..1);
}

#[test]
fn selection_covers_whole_middle_lines() {
    let mut frame = frame(vec![TerminalLine::default(); 4]);
    frame.selection = Some(TerminalSelection {
        start: TerminalPoint { line: 0, column: 3 },
        end: TerminalPoint { line: 2, column: 1 },
        is_block: false,
    });
    let dimensions = TerminalBounds {
        cell_width: px(10.),
        line_height: px(20.),
        bounds: Bounds::new(point(px(0.), px(0.)), size(px(100.), px(80.))),
    };
    let rects = selection_rects(&frame, 0, 4, &dimensions);
    assert_eq!(rects.len(), 3);
    assert_eq!(rects[0].origin.x, px(30.));
    assert_eq!(rects[1].size.width, px(100.));
    assert_eq!(rects[2].size.width, px(20.));
}

#[test]
fn matches_in_the_history_show_once_scrolled_to() {
    let mut frame = frame(vec![TerminalLine::default(); 4]);
    let dimensions = TerminalBounds {
        cell_width: px(10.),
        line_height: px(20.),
        bounds: Bounds::new(point(px(0.), px(0.)), size(px(100.), px(80.))),
    };
    let range = |line, start, end| TerminalRange {
        start: TerminalPoint {
            line,
            column: start,
        },
        end: TerminalPoint { line, column: end },
    };
    let matches = [range(-3, 2, 4), range(1, 0, 1), range(5, 0, 1)];
    // At the prompt, only the match on the screen shows.
    let rects = match_rects(&matches, &frame, 0, 4, &dimensions);
    assert_eq!(
        rects,
        [Bounds::new(point(px(0.), px(20.)), size(px(20.), px(20.)))]
    );
    // Three lines back, the history's match is on the top row and the other moved down.
    frame.display_offset = 3;
    let rects = match_rects(&matches, &frame, 0, 4, &dimensions);
    assert_eq!(
        rects,
        [Bounds::new(point(px(20.), px(0.)), size(px(30.), px(20.)))]
    );
}

/// A busy 200×60 screen: on each row, runs of five cells in many colors, most on a colored
/// background whose spans repeat down the screen, with block characters and wide ones.
fn busy_frame() -> TerminalFrame {
    let lines = (0..60u16)
        .map(|row| {
            let mut runs = Vec::new();
            for index in 0..40u16 {
                let column = index * 5;
                let (text, flags) = match index % 9 {
                    7 => ("█▀▄▌▐".to_string(), 0),
                    8 => ("漢".to_string(), TerminalStyle::WIDE),
                    _ => (format!("r{:02}c{}", row % 100, index % 10), 0),
                };
                let background = if index % 4 == 0 {
                    TerminalColor::BACKGROUND
                } else {
                    TerminalColor::Indexed(((index / 2 + row / 6) % 16) as u8)
                };
                runs.push(TerminalRun {
                    column,
                    text,
                    style: TerminalStyle {
                        foreground: TerminalColor::Indexed(((index + row) % 16) as u8),
                        background,
                        flags: flags
                            | if index % 5 == 0 {
                                TerminalStyle::BOLD
                            } else {
                                0
                            },
                    },
                });
            }
            TerminalLine {
                runs,
                links: Vec::new(),
            }
        })
        .collect();
    TerminalFrame {
        columns: 200,
        ..frame(lines)
    }
}

/// Times laying out a busy screen, copying its frame and applying a one-line change, and
/// writes the layout out to compare before and after a change (`LAYOUT_DUMP`). Run with
/// `--ignored --nocapture`.
#[gpui::test]
#[ignore]
fn layout_benchmark(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let theme = cx.theme().clone();
        let grid_style = GridStyle {
            font: gpui::font("Lilex"),
            minimum_contrast: MINIMUM_CONTRAST,
        };
        let frame = busy_frame();
        let link = HoveredLink {
            url: "https://example.com".into(),
            explicit: false,
            parts: vec![(3, 10..30), (4, 0..12)],
        };
        let link_color = gpui::blue();
        let layout = layout_grid(
            &frame,
            0..60,
            &grid_style,
            &theme,
            Some((&link, link_color)),
        );
        if let Ok(path) = std::env::var("LAYOUT_DUMP") {
            std::fs::write(path, format!("{layout:#?}")).expect("dump");
        }
        let iterations = 50;
        let started = web_time::Instant::now();
        for _ in 0..iterations {
            std::hint::black_box(layout_grid(
                &frame,
                0..60,
                &grid_style,
                &theme,
                Some((&link, link_color)),
            ));
        }
        let per_layout = started.elapsed() / iterations;
        let started = web_time::Instant::now();
        for _ in 0..iterations {
            std::hint::black_box(frame.clone());
        }
        let per_clone = started.elapsed() / iterations;
        let mut copy = frame.clone();
        let change = TerminalFrame {
            full: false,
            lines: vec![(5, frame.lines[6].1.clone())],
            ..frame.clone()
        };
        let started = web_time::Instant::now();
        for _ in 0..iterations {
            copy.apply(change.clone());
        }
        let per_apply = started.elapsed() / iterations;
        println!(
            "layout_grid: {per_layout:?}; frame clone: {per_clone:?}; apply one line: {per_apply:?}"
        );
    });
}
