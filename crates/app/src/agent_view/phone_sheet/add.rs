//! The Add sheet (`design/mobile-view`, topic 9, mock `pickers-A`): what the desktop composer's
//! + menu offers, as a phone's bottom sheet — Photos, Files and the Camera as tiles, then the
//! mention kinds. Every choice closes the sheet first, then acts; the composer ends up focused.

use gpui::{AnyElement, Context, Div, SharedString, Window, px};
use ui::prelude::*;

use crate::machines::Machines;
use crate::mention_menu::MentionKind;

use super::super::AgentView;
use super::{sheet_row, sheet_section_header};

impl AgentView {
    pub(super) fn render_add_sheet(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors();
        let supports_images = self.thread.read(cx).supports_images();
        fn tile(
            selector: &'static str,
            icon: IconName,
            label: &'static str,
            enabled: bool,
            colors: &theme::ThemeColors,
            on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
        ) -> AnyElement {
            let tile = div()
                .id(selector)
                .debug_selector(move || selector.into())
                .flex_1()
                .h(px(84.))
                .rounded(px(14.))
                .bg(colors.element_hover)
                .border_1()
                .border_color(colors.border)
                .child(
                    v_flex()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .child(Icon::new(icon).size(IconSize::Medium).color(Color::Default))
                        .child(div().text_size(rems_from_px(14_f32)).child(label)),
                );
            if enabled {
                tile.cursor_pointer().on_click(on_click)
            } else {
                tile.opacity(0.4)
            }
            .into_any_element()
        }
        let pick_photos = cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
            this.close_phone_sheet(cx);
            this.pick_images(window, cx);
        });
        let pick_files = cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
            this.close_phone_sheet(cx);
            this.pick_files(window, cx);
        });
        let mut tiles = h_flex().gap(px(10.)).px(px(16.)).py(px(8.));
        tiles = tiles.child(tile(
            "phone-sheet-add-photos",
            IconName::Image,
            "Photos",
            supports_images,
            colors,
            pick_photos,
        ));
        tiles = tiles.child(tile(
            "phone-sheet-add-files",
            IconName::Paperclip,
            "Files",
            true,
            colors,
            pick_files,
        ));
        #[cfg(target_family = "wasm")]
        {
            let pick_camera = cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                this.close_phone_sheet(cx);
                this.pick_camera(window, cx);
            });
            tiles = tiles.child(tile(
                "phone-sheet-add-camera",
                IconName::Camera,
                "Camera",
                supports_images,
                colors,
                pick_camera,
            ));
        }

        // The mention kinds, as the desktop's + menu lists them.
        let project_name = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .and_then(|thread| {
                let project = self.store.read(cx).project(thread.project_id)?;
                Some(project.custom_name.clone().unwrap_or_else(|| {
                    project
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| project.path.display().to_string())
                }))
            });
        let file_label = match project_name {
            Some(name) => format!("File in {name}…"),
            None => {
                let machine = self.client.read(cx).machine();
                let label = Machines::global(cx).read(cx).label(machine, cx);
                format!("File on {label}…")
            }
        };
        let no_images = (!supports_images).then(|| {
            div()
                .debug_selector(|| "phone-sheet-no-images".into())
                .px(px(16.))
                .pb(px(4.))
                .child(
                    Label::new(format!(
                        "{} takes no images. A picture can go as a file.",
                        self.agent_name(cx)
                    ))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                )
        });
        v_flex()
            .child(tiles)
            .children(no_images)
            .child(sheet_section_header("Context", false, cx))
            .child(self.render_add_context_row(
                "phone-sheet-add-file",
                IconName::File,
                file_label,
                MentionKind::Files,
                cx,
            ))
            .child(self.render_add_context_row(
                "phone-sheet-add-thread",
                IconName::Thread,
                "Another thread…",
                MentionKind::Threads,
                cx,
            ))
            .child(self.render_add_context_row(
                "phone-sheet-add-artifact",
                IconName::Layers,
                "An artifact…",
                MentionKind::Artifacts,
                cx,
            ))
    }

    /// One of the CONTEXT rows: its icon, then what it mentions.
    fn render_add_context_row(
        &self,
        selector: &'static str,
        icon: IconName,
        label: impl Into<SharedString>,
        kind: MentionKind,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        sheet_row(selector, cx)
            .min_h(px(48.))
            .debug_selector(move || selector.into())
            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                this.close_phone_sheet(cx);
                this.start_mention(kind, window, cx);
            }))
            .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(rems_from_px(15_f32))
                    .text_color(colors.text)
                    .child(label.into()),
            )
            .into_any_element()
    }
}
