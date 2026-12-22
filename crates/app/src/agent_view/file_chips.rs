//! Files named in messages as small chips in the text (`design/small-and-wide`, topic 26 A):
//! the file's icon and name, with the line if the agent gave one, and the folder on hover. A
//! link whose text says something else than the file keeps it, as do links to folders.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{Anchor, AnyElement, App, Context, Pixels, Point, Task, anchored, deferred};
use markdown::{LinkChip, LinkChipLook};
use ui::prelude::*;
use util::ResultExt as _;

use super::{AgentView, MarkdownKey};
use crate::open_in_editor::FileLink;

/// How long the mouse rests on a file before its folder shows, as a tooltip's.
const FOLDER_SHOWS_AFTER: Duration = Duration::from_millis(500);

/// The file link under the mouse, whose folder shows above it.
pub(super) struct HoveredFile {
    key: MarkdownKey,
    url: SharedString,
    folder: SharedString,
    /// Where the mouse came onto the link, so the folder stays put on it.
    position: Point<Pixels>,
    is_shown: bool,
    _show: Task<()>,
}

/// A link to a file, with its text the file's name or path, as a chip.
pub(super) fn file_chip(
    url: &str,
    text: &str,
    folder: Option<&Path>,
    cx: &App,
) -> Option<LinkChip> {
    if agentz_protocol::parse_secret_uri(url).is_some() || url.trim_end().ends_with('/') {
        return None;
    }
    let link = FileLink::parse(url, folder)?;
    let line = names_file(text, &link.path)?;
    let icon = crate::tool_calls::file_icon(&link.path, cx)
        .unwrap_or_else(|| IconName::File.path().into());
    Some(LinkChip {
        icon,
        label: crate::file_viewer::file_name(&link.path),
        detail: link.line.or(line).map(|line| format!(":{line}").into()),
        look: LinkChipLook::Filled,
        copy_text: text.to_string().into(),
    })
}

/// Whether a link's text is the file's name or the end of its path, and the line it has, if
/// any: `pay.ts`, `src/pay.ts:8`, or `@pay.ts` as the user mentions one.
fn names_file(text: &str, path: &Path) -> Option<Option<u32>> {
    let text = text.trim();
    let named = |text: &str| {
        // From a root, so a relative path is read too.
        let named = FileLink::parse(text, Some(Path::new("/")))?;
        let end: PathBuf = named
            .path
            .components()
            .filter(|part| matches!(part, std::path::Component::Normal(_)))
            .collect();
        (!end.as_os_str().is_empty() && path.ends_with(&end)).then_some(named.line)
    };
    named(text).or_else(|| named(text.strip_prefix('@')?))
}

impl AgentView {
    /// Follows the file link the mouse is on in one of the messages, as `hover_image_link`
    /// does an image's.
    pub(super) fn hover_file_link(
        &mut self,
        key: MarkdownKey,
        url: Option<SharedString>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let hovered = self.hovered_file.as_ref();
        if hovered.is_some_and(|hovered| hovered.key == key && Some(&hovered.url) == url.as_ref()) {
            return;
        }
        let found = url.and_then(|url| {
            let folder = self.linked_folder(&url, cx)?;
            Some((url, folder))
        });
        let Some((url, folder)) = found else {
            if hovered.is_some_and(|hovered| hovered.key == key) {
                self.hovered_file = None;
                cx.notify();
            }
            return;
        };
        let show = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FOLDER_SHOWS_AFTER).await;
            this.update(cx, |this, cx| {
                if let Some(hovered) = &mut this.hovered_file {
                    hovered.is_shown = true;
                    cx.notify();
                }
            })
            .log_err();
        });
        self.hovered_file = Some(HoveredFile {
            key,
            url,
            folder,
            position,
            is_shown: false,
            _show: show,
        });
        cx.notify();
    }

    /// The folder of the file a link names: from the project's root, or that root itself.
    fn linked_folder(&self, url: &str, cx: &App) -> Option<SharedString> {
        if agentz_protocol::parse_secret_uri(url).is_some() {
            return None;
        }
        let store = self.store.read(cx);
        let root = store.thread_folder(self.thread_id);
        let path = FileLink::parse(url, root.as_deref())?.path;
        crate::file_viewer::shown_folder(&path, Some(self.thread_id), store)
            .or_else(|| Some(path.parent()?.to_string_lossy().into_owned().into()))
    }

    pub(super) fn render_file_hover(&self, cx: &App) -> Option<AnyElement> {
        let hovered = self
            .hovered_file
            .as_ref()
            .filter(|hovered| hovered.is_shown)?;
        let colors = cx.theme().colors();
        Some(
            deferred(
                anchored()
                    .position(hovered.position - gpui::point(px(0.), px(12.)))
                    .anchor(Anchor::BottomLeft)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .debug_selector(|| "file-hover-folder".into())
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .border_1()
                            .border_color(colors.border)
                            .bg(colors.elevated_surface_background)
                            .shadow_md()
                            .font_ui(cx)
                            .child(Label::new(hovered.folder.clone()).size(LabelSize::Small)),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_names_its_file_by_name_or_path() {
        let path = Path::new("/demo/src/lib/pay.ts");
        assert_eq!(names_file("pay.ts", path), Some(None));
        assert_eq!(names_file("./src/lib/pay.ts:8", path), Some(Some(8)));
        assert_eq!(names_file("/demo/src/lib/pay.ts#L12", path), Some(Some(12)));
        assert_eq!(names_file("@pay.ts", path), Some(None));
        assert_eq!(names_file("the request", path), None);
        assert_eq!(names_file("cart.ts", path), None);
        assert_eq!(names_file("", path), None);
    }
}
