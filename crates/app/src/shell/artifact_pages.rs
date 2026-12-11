//! Published artifacts opened from the shell: the page in the browser, with the theme the
//! page takes from the app's.

use agentz_protocol::artifacts::{Artifact, PageTheme};
use gpui::{App, Context, Entity, Hsla, Window};
use ui::prelude::*;

use super::{MainView, Shell};
use crate::app_settings::{AppSettingsStore, ArtifactAutoOpen};
use crate::machines::{MachineId, Machines};
use crate::window_background;

impl Shell {
    /// The app's theme for every machine's pages server: pushed as it changes and as machines
    /// connect, so a restart or a new machine still gets it.
    pub(super) fn push_page_theme(&self, cx: &mut Context<Self>) {
        push_page_theme(&self.machines, cx);
    }

    /// Opens a publish's page as the setting says (`design/artifacts`, topic 3): while its
    /// thread is on screen and agentZ is in front, or a page's first publish, or never.
    pub(super) fn open_published_artifact(
        &mut self,
        machine: MachineId,
        artifact: &Artifact,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let opens_it = match AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .artifact_auto_open
        {
            ArtifactAutoOpen::Never => false,
            ArtifactAutoOpen::FirstPublish => artifact.latest() == 1,
            ArtifactAutoOpen::WhenInThread => {
                window.is_window_active()
                    && self.view == MainView::Agents
                    && self.active_thread.is_some_and(|key| {
                        key.machine == machine && artifact.thread_id == Some(key.thread)
                    })
            }
        };
        if !opens_it {
            return;
        }
        if let Some(link) = self
            .machines
            .read(cx)
            .artifact_link(machine, &artifact.id, None, cx)
        {
            cx.open_url(&link);
        }
    }
}

/// Gives the machines the app's theme, which they send each server once it's changed or the
/// server has connected since.
pub(super) fn push_page_theme(machines: &Entity<Machines>, cx: &mut App) {
    let theme = page_theme(cx);
    machines.update(cx, |machines, cx| machines.set_page_theme(theme, cx));
}

/// The app's theme as the pages' CSS variables (`design/artifacts`, topic 10): the shell's
/// colors, under the names a page's CSS uses. With a picture behind the window, the pages show
/// it too, under the same see-through colors (`design/appearance`).
fn page_theme(cx: &App) -> PageTheme {
    let theme = cx.theme();
    let colors = theme.colors();
    let picture = window_background::shown_picture(cx);
    // The see-through editor color is clear, so text on a fill and a cover over a thumbnail
    // take the solid one, and menus over the page are its panel's color at the user's
    // opacity, as the app's menus are their own.
    let solid = window_background::solid_theme(cx).unwrap_or_else(|| theme.clone());
    let solid_background = solid.colors().editor_background;
    let (tint, elevated) = match &picture {
        Some(picture) => (
            picture.tint(),
            solid.colors().panel_background.opacity(picture.tint().a),
        ),
        None => (gpui::transparent_black(), colors.panel_background),
    };
    let css = |color: Hsla| {
        let rgb = color.to_rgb();
        if color.a >= 1.0 {
            format!(
                "#{:02x}{:02x}{:02x}",
                (rgb.r * 255.0).round() as u8,
                (rgb.g * 255.0).round() as u8,
                (rgb.b * 255.0).round() as u8
            )
        } else {
            format!(
                "#{:02x}{:02x}{:02x}{:02x}",
                (rgb.r * 255.0).round() as u8,
                (rgb.g * 255.0).round() as u8,
                (rgb.b * 255.0).round() as u8,
                (color.a * 255.0).round() as u8
            )
        }
    };
    PageTheme {
        dark: !theme.appearance().is_light(),
        variables: vec![
            ("--background".to_string(), css(colors.editor_background)),
            ("--surface".to_string(), css(colors.surface_background)),
            ("--panel".to_string(), css(colors.panel_background)),
            ("--text".to_string(), css(colors.text)),
            ("--muted".to_string(), css(colors.text_muted)),
            ("--border".to_string(), css(colors.border)),
            ("--accent".to_string(), css(colors.text_accent)),
            ("--accent-foreground".to_string(), css(solid_background)),
            ("--solid-background".to_string(), css(solid_background)),
            ("--elevated".to_string(), css(elevated)),
            ("--tint".to_string(), css(tint)),
            ("--hover".to_string(), css(colors.ghost_element_hover)),
            ("--selected".to_string(), css(colors.element_selected)),
            ("--placeholder".to_string(), css(colors.text_placeholder)),
            ("--border-variant".to_string(), css(colors.border)),
            ("--success".to_string(), css(theme.status().success)),
            ("--warning".to_string(), css(theme.status().warning)),
            // Quotes aren't let through to the page's style, so only unquoted family names.
            (
                "--font-sans".to_string(),
                "system-ui, -apple-system, Inter, sans-serif".to_string(),
            ),
            (
                "--font-mono".to_string(),
                "ui-monospace, Menlo, Consolas, monospace".to_string(),
            ),
        ],
        picture: picture.and_then(|picture| picture.file_name()),
        chats: Machines::chats_enabled(cx),
    }
}
