//! End-to-end fence highlighting tests.

use gpui::TestAppContext;
use ui::prelude::*;

use crate::{LanguageRegistry, Markdown};

struct TestThemeSettings {
    font: gpui::Font,
}

impl theme::ThemeSettingsProvider for TestThemeSettings {
    fn ui_font<'a>(&'a self, _: &'a App) -> &'a gpui::Font {
        &self.font
    }

    fn buffer_font<'a>(&'a self, _: &'a App) -> &'a gpui::Font {
        &self.font
    }

    fn ui_font_size(&self, _: &App) -> Pixels {
        px(14.)
    }

    fn buffer_font_size(&self, _: &App) -> Pixels {
        px(14.)
    }

    fn ui_density(&self, _: &App) -> theme::UiDensity {
        theme::UiDensity::Default
    }
}

fn ensure_theme_initialized(cx: &mut TestAppContext) {
    cx.update(|cx| {
        if !cx.has_global::<theme::GlobalTheme>() {
            theme::init(theme::LoadThemes::JustBase, cx);
            theme::set_theme_settings_provider(
                Box::new(TestThemeSettings {
                    font: gpui::font("Lilex"),
                }),
                cx,
            );
        }
    });
}

fn highlight_run_counts(source: &str, cx: &mut TestAppContext) -> (usize, usize) {
    ensure_theme_initialized(cx);
    let syntax_theme = cx.update(|cx| cx.theme().syntax().clone());
    let markdown = cx.new(|cx| {
        Markdown::new(
            source.to_string().into(),
            Some(LanguageRegistry::global(cx)),
            None,
            cx,
        )
    });
    cx.run_until_parked();
    markdown.read_with(cx, |markdown, _| {
        markdown
            .parsed_markdown()
            .code_block_highlights
            .values()
            .fold((0, 0), |(runs, colored), highlights| {
                (
                    runs + highlights.runs.len(),
                    colored
                        + highlights
                            .runs
                            .iter()
                            .filter(|(_, highlight_id)| {
                                syntax_theme
                                    .get(*highlight_id)
                                    .is_some_and(|style| style.color.is_some())
                            })
                            .count(),
                )
            })
    })
}

#[gpui::test]
fn rust_fences_get_syntax_runs(cx: &mut TestAppContext) {
    let (_, colored) = highlight_run_counts(
        "```rust\nfn main() {\n    let answer: usize = 42;\n    println!(\"{answer}\");\n}\n```",
        cx,
    );
    assert!(colored > 0, "rust fence had no colored syntax runs");
}

#[gpui::test]
fn tsx_fences_get_syntax_runs(cx: &mut TestAppContext) {
    let (_, colored) = highlight_run_counts(
        "```tsx\nexport function Hello({ name }: { name: string }) {\n  return <h1>Hello {name}</h1>;\n}\n```",
        cx,
    );
    assert!(colored > 0, "tsx fence had no colored syntax runs");
}

#[gpui::test]
fn unknown_fences_stay_plain(cx: &mut TestAppContext) {
    let (runs, colored) = highlight_run_counts("```not-a-real-language\nfn colored() {}\n```", cx);
    assert_eq!((runs, colored), (0, 0));
}
