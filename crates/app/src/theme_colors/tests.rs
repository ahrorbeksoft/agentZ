//! Every surface with every accent, read as the app draws it.

use gpui::TestAppContext;
use theme::ThemeRegistry;

use super::*;

/// What's wrong with a surface's colors in an accent, each said in a line.
struct Reading {
    look: String,
    failures: Vec<String>,
}

impl Reading {
    fn check(&mut self, what: &str, color: Hsla, grounds: &[Hsla], needed: f32) {
        for (index, ground) in grounds.iter().enumerate() {
            let contrast = contrast(ground.blend(color), *ground);
            if contrast < needed {
                self.failures.push(format!(
                    "{}: {what} has {contrast:.2}:1 of {needed}:1 on ground {index}",
                    self.look
                ));
            }
        }
    }
}

/// The heart of the themes: whichever surface and accent are picked, words have 4.5:1 and marks
/// 3:1 on everything they lie on. A surface or accent added later is in the lists this goes
/// through, so one that doesn't read fails here.
#[gpui::test]
fn every_surface_reads_with_every_accent(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let registry = ThemeRegistry::global(cx);
        let mut offered: Vec<_> = DARK_SURFACES
            .iter()
            .chain(LIGHT_SURFACES)
            .copied()
            .collect();
        offered.sort_unstable();
        assert_eq!(
            registry.list_names(),
            offered,
            "a surface isn't loaded, or one that's loaded can't be picked"
        );

        let mut failures = Vec::new();
        for appearance in [Appearance::Dark, Appearance::Light] {
            for name in surfaces(appearance) {
                let surface = registry.get(name).expect("a surface");
                assert_eq!(surface.appearance, appearance, "{name}");
                for accent in AccentColor::ALL {
                    let theme = apply_accent(surface.clone(), accent, cx);
                    theme::GlobalTheme::update_theme(cx, theme.clone());
                    let mut reading = Reading {
                        look: format!("{name} in {}", accent.label()),
                        failures: Vec::new(),
                    };
                    read_words(&mut reading, &theme);
                    read_controls(&mut reading, &theme, cx);
                    failures.append(&mut reading.failures);
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

fn read_words(reading: &mut Reading, theme: &Theme) {
    let (colors, status) = (theme.colors(), theme.status());
    let all = grounds(theme);
    for (what, color) in [
        ("text", colors.text),
        ("muted text", colors.text_muted),
        ("a placeholder", colors.text_placeholder),
        ("disabled text", colors.text_disabled),
        ("the accent in words", colors.text_accent),
        ("a link", colors.link_text_hover),
        ("error", status.error),
        ("warning", status.warning),
        ("success", status.success),
        ("info", status.info),
        ("conflict", status.conflict),
        ("created", status.created),
        ("deleted", status.deleted),
        ("modified", status.modified),
        (
            "Awaiting Input",
            theme.players().color_for_participant(2).cursor,
        ),
    ] {
        reading.check(what, color, &all, WORDS);
    }

    let canvas = [colors.editor_background];
    reading.check("a line number", colors.editor_line_number, &canvas, WORDS);
    let active_line = colors.editor_active_line_number;
    reading.check("the active line's number", active_line, &canvas, WORDS);
    let syntax = theme.syntax();
    for (index, style) in (0_usize..).map_while(|index| Some((index, syntax.get(index)?))) {
        if let Some(color) = style.color {
            let name = syntax.get_capture_name(index).unwrap_or_default();
            reading.check(&format!("{name} in code"), color, &canvas, WORDS);
        }
    }
    // On a dark surface they're One Dark's, with black and its likes meant to sink in.
    if theme.appearance == Appearance::Light {
        let grounds = [colors.editor_background, colors.terminal_background];
        for (what, color) in [
            ("red", colors.terminal_ansi_red),
            ("green", colors.terminal_ansi_green),
            ("yellow", colors.terminal_ansi_yellow),
            ("bright yellow", colors.terminal_ansi_bright_yellow),
            ("blue", colors.terminal_ansi_blue),
            ("magenta", colors.terminal_ansi_magenta),
            ("cyan", colors.terminal_ansi_cyan),
            ("bright cyan", colors.terminal_ansi_bright_cyan),
            ("white", colors.terminal_ansi_white),
            ("bright white", colors.terminal_ansi_bright_white),
        ] {
            reading.check(&format!("{what} in a terminal"), color, &grounds, WORDS);
        }
    }
}

fn read_controls(reading: &mut Reading, theme: &Theme, cx: &App) {
    let plain = plain_grounds(theme);
    let (main, danger, control) = (main_fill(cx), danger_fill(cx), ui::control_accent(cx));
    reading.check("a control's edge", control.edge, &plain, MARKS);
    reading.check("the picked accent", control.fill, &plain, MARKS);
    reading.check("a check", control.mark, &[control.fill], MARKS);
    for (what, fill) in [("the main button", main), ("a deleting one", danger)] {
        let fills = [fill.background, fill.hover, fill.pressed];
        reading.check(what, fill.foreground, &fills, WORDS);
    }
    assert_ne!(main.background, danger.background, "{}", reading.look);

    for (index, color) in theme.accents().0.iter().enumerate() {
        let card = [theme.colors().panel_background];
        reading.check(&format!("chart color {}", index + 1), *color, &card, MARKS);
    }

    // Badges, and projects' letters.
    let status = theme.status();
    let statuses = [status.error, status.warning, status.success, status.info];
    let projects = projects::MONOGRAM_COLORS
        .map(|(_, light, dark)| crate::project_info::monogram_swatch(light, dark, cx));
    let tinted = [control.fill].into_iter().chain(statuses).chain(projects);
    for (index, color) in tinted.enumerate() {
        const TINT: f32 = 0.16;
        let tints = grounds(theme).map(|ground| ground.blend(color.opacity(TINT)));
        let words = words_on_tint(color, TINT, cx);
        reading.check(&format!("words on tint {index}"), words, &tints, WORDS);
    }
}

/// Words get a shade that reads, and what's filled or outlined keeps the accent as it's picked.
#[gpui::test]
fn an_accent_is_everywhere_a_surface_had_its_own(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let surface = ThemeRegistry::global(cx)
            .get("Warm Paper")
            .expect("a surface");
        let info = surface.status().info;
        let own = surface.colors().border_focused;

        let theme = apply_accent(surface.clone(), AccentColor::Blue, cx);
        let accent = AccentColor::Blue.on(&surface);
        assert_eq!(theme.colors().border_focused, accent);
        assert_eq!(theme.colors().icon_accent, accent);
        assert_eq!(theme.status().info_background, accent.opacity(0.16));
        assert_eq!(theme.status().info_border, accent);
        assert_eq!(theme.status().info, info, "a status isn't the accent's");
        assert!(
            theme.colors().text_accent.l < accent.l,
            "words are darker than the accent on a light surface"
        );

        // Its own is what the bundled theme has, whichever accent was applied before.
        let theme = apply_accent(surface, AccentColor::Theme, cx);
        assert_eq!(theme.colors().border_focused, own);
    });
}

/// The main button's and Send's colors follow the theme on the screen, applied by settings or
/// not.
#[gpui::test]
fn control_colors_are_the_theme_on_the_screens(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let registry = ThemeRegistry::global(cx);
        let grove = registry.get("Grove").expect("a surface");
        let applied = apply_accent(grove, AccentColor::Theme, cx);
        theme::GlobalTheme::update_theme(cx, applied);
        let green = main_fill(cx).background;
        assert_eq!(control_accent(cx).fill, green);

        let ember = registry.get("Ember").expect("a surface");
        theme::GlobalTheme::update_theme(cx, ember.clone());
        assert_ne!(main_fill(cx).background, green);
        assert_eq!(control_accent(cx).fill, ember.colors().border_focused);
        cx.remove_global::<AppliedTheme>();
        assert_eq!(control_accent(cx).fill, ember.colors().border_focused);
    });
}

/// Neither white nor dark words read on JetBrains' own blue: it gets the smaller change.
#[gpui::test]
fn a_main_buttons_words_take_the_smaller_change(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        for (name, words) in [("JetBrains Dark", gpui::white()), ("Ocean", dark_words())] {
            let surface = ThemeRegistry::global(cx).get(name).expect("a surface");
            let theme = apply_accent(surface, AccentColor::Theme, cx);
            theme::GlobalTheme::update_theme(cx, theme);
            assert_eq!(main_fill(cx).foreground, words, "{name}");
        }
    });
}

#[test]
fn a_name_that_went_falls_back_to_the_first_surface() {
    assert_eq!(surface_or_default("Ocean", Appearance::Dark), "Ocean");
    assert_eq!(surface_or_default("Ocean", Appearance::Light), "Warm Paper");
    assert_eq!(
        surface_or_default("T3 Chat Dark", Appearance::Dark),
        "Neutral Dark"
    );
}

#[gpui::test]
fn a_count_of_zero_is_muted(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let added = diff_colors(cx).added;
        assert_eq!(diff_count_color(3, added, cx), added);
        assert_eq!(
            diff_count_color(0, added, cx),
            cx.theme().colors().text_muted
        );
    });
}
