//! Open in Editor (`design/open-in-editor/decisions.md`; t3code's OpenInPicker and
//! `launchEditor`): the editors a thread's folder opens in from this Mac, and the button and
//! menu that list them.
//!
//! A folder on this Mac opens through its server ([`Request::OpenInEditor`]), which knows which
//! editors are installed. A folder on another machine opens in an editor on this Mac over SSH:
//! the OS is handed the editor's own link ([`Editor::remote_url`]) and the editor connects by
//! itself; a machine reached only over the network has no SSH target for the link, so its
//! folders open in none. In a browser, as in t3code's web app (`remoteOpen.ts`), a machine reached on this
//! computer opens it in its editors through its server, and others have none: a browser has
//! no SSH target to give an editor's link.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use agentz_protocol::editors::{self, Editor};
use agentz_protocol::{Request, Response};
use anyhow::{Result, anyhow, bail};
use gpui::{AnyElement, App, ClipboardItem, Task, Window, img};
use ui::{
    ButtonLike, ContextMenu, ContextMenuEntry, PopoverMenu, PopoverMenuHandle, Tooltip, prelude::*,
};
use util::ResultExt as _;
use util::paths::PathStyle;

use crate::OpenInEditor;
use crate::app_settings::AppSettingsStore;
use crate::machines::{MachineId, Machines};
use crate::server_client::Transport;
use crate::thread_inspector::rows;

/// Opens the folder in the editor that was picked.
pub type OpenWith = Rc<dyn Fn(&'static Editor, &mut Window, &mut App)>;

/// The icon an editor's rows and buttons show: its own where agentZ has one, else the
/// outward arrow.
pub fn editor_icon(editor: &Editor) -> IconName {
    match editor.id {
        "cursor" => IconName::EditorCursor,
        "vscode" | "vscode-insiders" | "vscodium" => IconName::EditorVsCode,
        "zed" => IconName::AiZed,
        _ if editor.launch == editors::LaunchStyle::LineColumn => IconName::EditorJetBrains,
        _ => IconName::ArrowUpRight,
    }
}

/// The installed editors that can open a folder, last used first and the rest as
/// [`editors::EDITORS`] lists them. A folder on another machine opens only in those with a
/// link for it.
pub fn order(
    installed: &[String],
    last_used: Option<&str>,
    over_ssh: bool,
) -> Vec<&'static Editor> {
    let mut editors: Vec<&'static Editor> = installed
        .iter()
        .filter_map(|id| editors::find(id))
        .filter(|editor| !over_ssh || editor.opens_over_ssh())
        .collect();
    // Stable, so only the last used moves.
    editors.sort_by_key(|editor| Some(editor.id) != last_used);
    editors
}

/// The SSH machine a folder is on.
#[derive(Clone)]
struct Remote {
    /// What this Mac dials for it.
    target: String,
    label: SharedString,
}

/// Where a folder is, for the editors of this Mac.
#[derive(Clone)]
enum Place {
    /// Where the editors are.
    Here,
    OverSsh(Remote),
    /// On this machine, which was paired over the network: no editor reaches it.
    OutOfReach(SharedString),
}

/// What a folder on a machine can be opened in, from this Mac.
#[derive(Clone)]
pub struct Choices {
    machine: MachineId,
    editors: Vec<&'static Editor>,
    place: Place,
    /// Whether a folder has been opened over SSH from here before.
    has_opened_over_ssh: bool,
}

impl Choices {
    pub fn of(machine: MachineId, cx: &App) -> Self {
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let place =
            Machines::global(cx)
                .read(cx)
                .client(machine, cx)
                .map_or(Place::Here, |client| {
                    let client = client.read(cx);
                    match client.transport() {
                        Transport::Ssh(target) => Place::OverSsh(Remote {
                            target: target.clone(),
                            label: client.label().clone(),
                        }),
                        // A browser reaches every machine over the network, and those on this
                        // computer open their own folders.
                        Transport::Network if cfg!(not(target_family = "wasm")) => {
                            Place::OutOfReach(client.label().clone())
                        }
                        Transport::Local | Transport::Network => Place::Here,
                    }
                });
        let editors = match place {
            Place::OutOfReach(_) => Vec::new(),
            Place::Here | Place::OverSsh(_) => order(
                &editors_for(machine, cx),
                settings.last_editor.as_deref(),
                matches!(place, Place::OverSsh(_)),
            ),
        };
        Self {
            machine,
            editors,
            place,
            has_opened_over_ssh: settings.opened_over_ssh,
        }
    }

    /// The editor the button opens: the last used, else the first found.
    pub fn preferred(&self) -> Option<&'static Editor> {
        self.editors.first().copied()
    }

    /// Whether the folder is on another machine, which only an editor can open from here.
    pub fn is_remote(&self) -> bool {
        !matches!(self.place, Place::Here)
    }

    /// The menu's first line for a folder on another machine, until one has been opened over
    /// SSH from here (`design/open-in-editor`, topic 3C).
    pub fn ssh_note(&self) -> Option<String> {
        let Place::OverSsh(remote) = &self.place else {
            return None;
        };
        (!self.has_opened_over_ssh && !self.editors.is_empty())
            .then(|| format!("Opens over SSH. Needs your key on {}", remote.label))
    }

    /// The menu's rows (`design/open-in-editor`, topic 2B): the preferred editor with its key,
    /// the others, then Show in Finder (a folder on this Mac) and Copy Path below a line. For
    /// another machine's folder, a first line says it opens over SSH until one has.
    pub fn add_to_menu(
        &self,
        mut menu: ContextMenu,
        folder: &Path,
        open: &OpenWith,
        cx: &App,
    ) -> ContextMenu {
        if let Some(note) = self.ssh_note() {
            menu = menu.label(note).separator();
        }
        match self.editors.split_first() {
            None => {
                let reason: SharedString = match &self.place {
                    Place::OutOfReach(machine) => {
                        format!("Needs an SSH target for {machine}").into()
                    }
                    Place::Here | Place::OverSsh(_) => "No editor found".into(),
                };
                menu = menu.item(ContextMenuEntry::new(reason).disabled(true));
            }
            Some((&preferred, others)) => {
                menu = menu.item(editor_entry(preferred, preferred.label.into(), true, open));
                if !others.is_empty() {
                    menu = menu.separator();
                    for &editor in others {
                        menu = menu.item(editor_entry(editor, editor.label.into(), false, open));
                    }
                }
            }
        }
        self.add_path_items(menu.separator(), folder, cx)
    }

    /// Show in Finder, for a path on this Mac, and Copy Path.
    pub fn add_path_items(&self, mut menu: ContextMenu, path: &Path, cx: &App) -> ContextMenu {
        if !self.is_remote() && crate::machine_files::can_reveal(self.machine, cx) {
            let path = path.to_path_buf();
            let machine = self.machine;
            menu = menu.item(
                ContextMenuEntry::new(match cx.platform_info().os {
                    gpui::OperatingSystem::Mac => "Show in Finder",
                    gpui::OperatingSystem::Windows => "Show in File Explorer",
                    _ => "Show in File Manager",
                })
                .icon(IconName::FolderOpen)
                .icon_color(Color::Muted)
                .handler(move |_, cx| crate::machine_files::reveal(machine, &path, cx)),
            );
        }
        let path = path.display().to_string();
        menu.item(
            ContextMenuEntry::new("Copy Path")
                .icon(IconName::Copy)
                .icon_color(Color::Muted)
                .handler(move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.clone()))
                }),
        )
    }
}

/// The machine whose server starts the editor: This Mac's on the desktop (a remote folder opens
/// over SSH), or in a browser the folder's own, where it's on this computer.
fn editor_machine(
    machine: MachineId,
    cx: &App,
) -> Option<gpui::Entity<crate::server_client::ServerClient>> {
    if cfg!(target_family = "wasm") {
        Machines::global(cx).read(cx).client(machine, cx)
    } else {
        Some(Machines::local(cx))
    }
}

/// The editors installed where the folder would open.
fn editors_for(machine: MachineId, cx: &App) -> Vec<String> {
    if cfg!(target_family = "wasm") && !crate::machine_files::opens_on_this_device(machine, cx) {
        return Vec::new();
    }
    editor_machine(machine, cx)
        .map(|client| client.read(cx).editors().to_vec())
        .unwrap_or_default()
}

/// Asks the machine whose editors a folder opens in which are installed now, as its menu
/// opens, so an editor installed since is there.
pub fn refresh_editors(machine: MachineId, cx: &mut App) {
    if let Some(client) = editor_machine(machine, cx) {
        client.update(cx, |client, cx| client.refresh_editors(cx));
    }
}

fn editor_entry(
    editor: &'static Editor,
    label: SharedString,
    has_key: bool,
    open: &OpenWith,
) -> ContextMenuEntry {
    let open = open.clone();
    ContextMenuEntry::new(label)
        .icon(editor_icon(editor))
        .icon_color(Color::Muted)
        .when(has_key, |entry| entry.action(Box::new(OpenInEditor)))
        .handler(move |window, cx| open(editor, window, cx))
}

/// The editor's logo in a panel row: in its own colors (t3code PR #25251: "the editor app icon
/// shows its real colors"), the brand's mark in the text's color, or the outward arrow, muted,
/// for an editor agentZ has no mark for.
fn panel_editor_icon(editor: &Editor) -> AnyElement {
    if editor.id == "vscode" {
        return img("images/editor_vs_code.svg")
            .size(IconSize::Medium.rems())
            .flex_none()
            .into_any_element();
    }
    let icon = editor_icon(editor);
    let color = if icon == IconName::ArrowUpRight {
        Color::Muted
    } else {
        Color::Default
    };
    Icon::new(icon)
        .size(IconSize::Medium)
        .color(color)
        .into_any_element()
}

/// The thread panel's row (`design/thread-panel`, topic 3 A), t3code's split row
/// (`OpenInPicker` in the panel): "Open in <editor>", which opens the folder there with one
/// click, its key, and a chevron half for the menu, divided from it only while the row is
/// hovered or its menu is open. With no editor found, "Open In…", which opens the menu too.
pub fn render_panel_row(
    machine: MachineId,
    folder: PathBuf,
    open: OpenWith,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let choices = Choices::of(machine, cx);
    let handle = window
        .use_keyed_state("panel-open-in-editor-menu-handle", cx, |_, _| {
            PopoverMenuHandle::<ContextMenu>::default()
        })
        .read(cx)
        .clone();
    let is_menu_open = handle.is_deployed();
    let hover = rows::row_hover(cx);
    let hairline = rows::hairline(cx);
    let menu = {
        let open = open.clone();
        // Asked again as the menu opens, so an editor installed since is there next time.
        move |window: &mut Window, cx: &mut App| {
            refresh_editors(machine, cx);
            let choices = Choices::of(machine, cx);
            let folder = folder.clone();
            let open = open.clone();
            Some(ContextMenu::build(window, cx, move |menu, _, cx| {
                choices.add_to_menu(menu, &folder, &open, cx)
            }))
        }
    };
    let group: SharedString = "panel-open-split".into();
    let chevron = div().debug_selector(|| "panel-open-menu".into()).child(
        PopoverMenu::new("panel-open-in-editor-menu")
            .menu(menu)
            .with_handle(handle.clone())
            .trigger_with_tooltip(
                ButtonLike::new("panel-open-in-editor-chevron")
                    .style(ButtonStyle::Transparent)
                    .height(rows::ROW_HEIGHT.into())
                    .width(rows::ROW_HEIGHT)
                    // With the button's own 4 px, as far in as the other rows' chevrons.
                    .child(
                        h_flex()
                            .size_full()
                            .justify_end()
                            .pr(rows::ROW_PADDING - px(4.))
                            .child(rows::row_chevron(IconName::ChevronDown)),
                    ),
                Tooltip::text("Open In…"),
            )
            .anchor(gpui::Anchor::TopRight),
    );
    let divider = div()
        .debug_selector(|| "panel-open-divider".into())
        .h_4()
        .w_px()
        .flex_none()
        .map(|divider| {
            if is_menu_open {
                divider.bg(hairline)
            } else {
                divider.group_hover(group.clone(), move |style| style.bg(hairline))
            }
        });
    let primary = rows::row_frame("panel-open-primary")
        .flex_1()
        .rounded_r_none();
    let has_editor = choices.preferred().is_some();
    let primary = match choices.preferred() {
        None => primary
            .cursor_pointer()
            .on_click(move |_, window, cx| handle.show(window, cx))
            .child(rows::row_icon(IconName::ArrowUpRight))
            .child(
                div()
                    .flex_1()
                    .child(rows::row_label("Open In…", cx).color(Color::Muted)),
            ),
        Some(editor) => {
            let label: SharedString = format!("Open in {}", editor.label).into();
            primary
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .tooltip({
                    let label = label.clone();
                    move |_, cx| Tooltip::for_action(label.clone(), &OpenInEditor, cx)
                })
                .on_click(move |_, window, cx| open(editor, window, cx))
                .child(panel_editor_icon(editor))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(rows::row_label(label, cx).truncate()),
                )
                .child(ui::KeyBinding::for_action(&OpenInEditor, cx).size(rems_from_px(11_f32)))
        }
    };
    h_flex()
        .id("panel-open")
        .debug_selector(|| "panel-open".into())
        .group(group)
        .w_full()
        .h(rows::ROW_HEIGHT)
        .rounded_lg()
        // With no editor only the chevron half does anything.
        .when(has_editor, |row| row.hover(move |style| style.bg(hover)))
        .when(is_menu_open, |row| row.bg(hover))
        .child(primary)
        .child(divider)
        .child(
            div()
                .rounded_r_lg()
                .hover(move |style| style.bg(hover))
                .when(is_menu_open, |half| half.bg(hover))
                .child(chevron),
        )
        .into_any_element()
}

/// Opens `path` on `machine` in `editor`, at `line` where the editor takes one, and makes it
/// the editor the button opens next. On this Mac the server starts the editor; for another
/// machine's path the OS is given the editor's link.
pub fn open(
    machine: MachineId,
    path: &Path,
    editor: &'static Editor,
    line: Option<u32>,
    cx: &mut App,
) -> Task<Result<()>> {
    let choices = Choices::of(machine, cx);
    if let Place::OutOfReach(label) = &choices.place {
        return Task::ready(Err(anyhow!("{label} has no SSH target to open it over")));
    }
    AppSettingsStore::global(cx).update(cx, |store, cx| {
        store.update(
            |settings| {
                settings.last_editor = Some(editor.id.to_string());
                if choices.is_remote() {
                    settings.opened_over_ssh = true;
                }
            },
            cx,
        )
    });
    if let Place::OverSsh(remote) = &choices.place {
        let Some(url) = editor.remote_url(&remote.target, &path.to_string_lossy(), line) else {
            return Task::ready(Err(anyhow!(
                "{} can't open a folder on another machine",
                editor.label
            )));
        };
        cx.open_url(&url);
        return Task::ready(Ok(()));
    }
    let Some(client) = editor_machine(machine, cx) else {
        return Task::ready(Err(anyhow!("the machine isn't connected")));
    };
    let response = client.read(cx).request(Request::OpenInEditor {
        editor: editor.id.to_string(),
        path: path.to_path_buf(),
        line,
    });
    cx.spawn(async move |_| match response.await? {
        Response::Ok => Ok(()),
        response => bail!("expected Ok, got {response:?}"),
    })
}

/// Opens as [`open`] does, and logs what goes wrong, for a click with nowhere to show it.
pub fn open_and_log(
    machine: MachineId,
    path: &Path,
    editor: &'static Editor,
    line: Option<u32>,
    cx: &mut App,
) {
    let task = open(machine, path, editor, line, cx);
    cx.spawn(async move |_| {
        task.await.log_err();
    })
    .detach();
}

/// A file a link in a message names, read as t3code's `parseMarkdownFileLink` reads one: a
/// `file:` URL, or a path with no scheme, absolute or from the thread's folder, with an
/// optional `:line[:column]` or `#L<line>`. Agents link files this way (Codex's
/// `[AUDIT.md](/Users/…/AUDIT.md)`), and the OS can't open a bare path as a URL.
#[derive(Debug, PartialEq)]
pub struct FileLink {
    pub path: PathBuf,
    pub line: Option<u32>,
}

impl FileLink {
    pub fn parse(url: &str, folder: Option<&Path>) -> Option<Self> {
        let url = url.trim();
        let url = url
            .strip_prefix('<')
            .and_then(|url| url.strip_suffix('>'))
            .unwrap_or(url);
        if url.is_empty() || url.starts_with('#') || url.starts_with("//") {
            return None;
        }
        let (path, fragment) = if url
            .get(..5)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
        {
            let url = url::Url::parse(url).ok()?;
            let path = crate::file_urls::to_path(&url)?
                .to_string_lossy()
                .into_owned();
            (path, url.fragment().map(str::to_string))
        } else {
            let (path, fragment) = match url.split_once('#') {
                Some((path, fragment)) => (path, Some(fragment.to_string())),
                None => (url, None),
            };
            let path = path.split_once('?').map_or(path, |(path, _)| path);
            let path = percent_encoding::percent_decode_str(path)
                .decode_utf8()
                .map_or_else(|_| path.to_string(), |path| path.into_owned());
            if has_scheme(&path) {
                return None;
            }
            (path, fragment)
        };
        let (path, line) = split_line(&path);
        let line = line.or_else(|| fragment.as_deref().and_then(fragment_line));
        if path.is_empty() {
            return None;
        }
        let path = Path::new(path);
        // Links from Linux and macOS machines keep POSIX roots and separators even when this
        // app runs on Windows, which std::path alone doesn't treat as absolute there.
        let style = if cfg!(windows)
            && (path.as_os_str().as_encoded_bytes().starts_with(b"/")
                || folder
                    .is_some_and(|folder| folder.as_os_str().as_encoded_bytes().starts_with(b"/")))
        {
            PathStyle::Unix
        } else {
            PathStyle::local()
        };
        let path = if style.is_absolute(path) {
            path.to_path_buf()
        } else {
            style.join(folder?, path)
        };
        Some(Self { path, line })
    }
}

/// Whether a link names a scheme, as `https:` or `mailto:` do. A file's `:12` isn't one.
fn has_scheme(link: &str) -> bool {
    let Some((scheme, rest)) = link.split_once(':') else {
        return false;
    };
    let is_scheme = scheme.starts_with(|character: char| character.is_ascii_alphabetic())
        && scheme.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
        });
    is_scheme
        && (rest.starts_with("//")
            || !rest
                .split(':')
                .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())))
}

/// A path's `:line` or `:line:column` suffix, split off.
fn split_line(path: &str) -> (&str, Option<u32>) {
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let Some((rest, last)) = path.rsplit_once(':').filter(|(_, last)| is_number(last)) else {
        return (path, None);
    };
    let (rest, line) = match rest.rsplit_once(':').filter(|(_, line)| is_number(line)) {
        Some((rest, line)) => (rest, line),
        None => (rest, last),
    };
    (rest, line.parse().ok().filter(|line| *line > 0))
}

/// The line of a GitHub-style `#L12`, `#L12C3` or `#L12-L20`.
fn fragment_line(fragment: &str) -> Option<u32> {
    let digits = fragment.strip_prefix(['L', 'l'])?;
    let end = digits
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(digits.len());
    digits[..end].parse().ok().filter(|line| *line > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(editors: Vec<&'static Editor>) -> Vec<&'static str> {
        editors.into_iter().map(|editor| editor.id).collect()
    }

    fn installed(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn a_link_names_a_file_by_its_path_from_the_folder_and_its_line() {
        let folder = Path::new("/work/demo");
        let parse = |url: &str| FileLink::parse(url, Some(folder));
        let file = |path: &str, line: Option<u32>| {
            Some(FileLink {
                path: path.into(),
                line,
            })
        };
        assert_eq!(
            parse("/Users/me/agentZ/AUDIT.md"),
            file("/Users/me/agentZ/AUDIT.md", None)
        );
        assert_eq!(
            parse("/work/demo/src/projects.rs:978"),
            file("/work/demo/src/projects.rs", Some(978))
        );
        assert_eq!(
            parse("src/main.rs:12:5"),
            file("/work/demo/src/main.rs", Some(12))
        );
        assert_eq!(
            parse("README.md#L4-L9"),
            file("/work/demo/README.md", Some(4))
        );
        assert_eq!(parse("./docs"), file("/work/demo/./docs", None));
        assert_eq!(parse("<docs/a b.md>"), file("/work/demo/docs/a b.md", None));
        assert_eq!(
            parse("docs/a%20b.md?plain=1#L3"),
            file("/work/demo/docs/a b.md", Some(3))
        );
        assert_eq!(
            parse("file:///work/demo/a%20b.rs#L7"),
            file("/work/demo/a b.rs", Some(7))
        );
        assert_eq!(parse("Makefile:0"), file("/work/demo/Makefile", None));

        for url in [
            "https://example.com/a.rs",
            "mailto:me@example.com",
            "agentz://handoff",
            "#usage",
            "//example.com/a.rs",
            "",
        ] {
            assert_eq!(parse(url), None, "{url}");
        }
        // A relative path needs the thread's folder.
        assert_eq!(FileLink::parse("src/main.rs", None), None);
        assert_eq!(FileLink::parse("/tmp/a.rs", None), file("/tmp/a.rs", None));
    }

    #[test]
    fn the_last_used_editor_comes_first_and_the_rest_keep_their_order() {
        let found = installed(&["cursor", "vscode", "zed", "webstorm"]);
        assert_eq!(
            ids(order(&found, None, false)),
            ["cursor", "vscode", "zed", "webstorm"]
        );
        assert_eq!(
            ids(order(&found, Some("zed"), false)),
            ["zed", "cursor", "vscode", "webstorm"]
        );
        // One that isn't installed here doesn't take the first place.
        assert_eq!(
            ids(order(&found, Some("rider"), false)),
            ["cursor", "vscode", "zed", "webstorm"]
        );
        assert!(order(&[], Some("zed"), false).is_empty());
    }

    #[test]
    fn a_folder_on_another_machine_opens_only_in_editors_with_a_link_for_it() {
        let found = installed(&["cursor", "vscode", "zed", "webstorm"]);
        assert_eq!(
            ids(order(&found, Some("webstorm"), true)),
            ["cursor", "vscode", "zed"]
        );
    }
}
