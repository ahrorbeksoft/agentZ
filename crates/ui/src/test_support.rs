//! Test setup for components that need a theme: Zed's `settings` and `theme_settings` crates
//! aren't part of agentZ's lean port, so the tests register the theme crate's provider directly.

use gpui::{App, Font, Pixels, px};

struct TestThemeSettings {
    font: Font,
}

impl theme::ThemeSettingsProvider for TestThemeSettings {
    fn ui_font<'a>(&'a self, _: &'a App) -> &'a Font {
        &self.font
    }

    fn buffer_font<'a>(&'a self, _: &'a App) -> &'a Font {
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

pub(crate) fn init_test_theme(cx: &mut App) {
    theme::init(theme::LoadThemes::JustBase, cx);
    theme::set_theme_settings_provider(
        Box::new(TestThemeSettings {
            font: gpui::font("Helvetica"),
        }),
        cx,
    );
}
