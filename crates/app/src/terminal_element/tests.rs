use agentz_protocol::terminal::{
    TerminalColor, TerminalLine, TerminalLink, TerminalPoint, TerminalRange, TerminalRun,
    TerminalSelection, TerminalStyle,
};

use super::colors::{is_app_chosen_exact_color, rgb_for_index};
use super::grid_layout::{
    BackgroundRegion, LayoutPoint, collect_block_element_regions, merge_background_regions,
    run_cells, sextant_char_to_filled_bits,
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
    let merged = merge_background_regions(regions);
    assert_eq!(
        merged,
        vec![BackgroundRegion::with_extents(0, 0, 23, 23, color)]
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
        merge_background_regions(regions),
        vec![BackgroundRegion::with_extents(0, 0, 1, 1, color)]
    );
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
    let cells = run_cells(&wide);
    assert_eq!(cells.len(), 1);
    assert_eq!((cells[0].column, cells[0].columns), (2, 2));

    let combining = run(0, "e\u{301}", TerminalStyle::COMBINING);
    let cells = run_cells(&combining);
    assert_eq!(cells.len(), 1);
    assert_eq!(cells[0].text, "e\u{301}");

    let plain = run(3, "ab", 0);
    let cells = run_cells(&plain);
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
