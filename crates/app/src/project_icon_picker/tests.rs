use agentz_protocol::{FileEntry, FileListing};
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use std::cell::RefCell;

use super::*;
use crate::machines::MachineId;

#[test]
fn icons_are_searched_by_name() {
    assert_eq!(matching_icons(""), POPULAR_ICONS);
    assert!(matching_icons("git branch").contains(&IconName::GitBranch));
    assert!(matching_icons(" Git-Branch ").contains(&IconName::GitBranch));
    assert!(matching_icons("no such icon").is_empty());
    assert!(matching_icons("e").len() <= ICON_SEARCH_LIMIT);
    assert_eq!(icon_label(IconName::GitBranch), "Git Branch");
}

#[test]
fn the_first_emoji_is_taken_from_what_is_pasted() {
    assert_eq!(first_emoji(" 🚀 launch"), Some("🚀"));
    assert_eq!(first_emoji("👩‍💻"), Some("👩‍💻"));
    assert_eq!(first_emoji("🇺🇿"), Some("🇺🇿"));
    assert_eq!(first_emoji("1️⃣"), Some("1️⃣"));
    assert_eq!(first_emoji("1"), None);
    assert_eq!(first_emoji("rocket 🚀"), None);
    assert_eq!(first_emoji(""), None);
}

#[test]
fn a_monogram_is_one_or_two_letters_or_numbers() {
    assert_eq!(valid_monogram(" q7 ").as_deref(), Some("Q7"));
    assert_eq!(valid_monogram("é").as_deref(), Some("É"));
    assert_eq!(valid_monogram("abc"), None);
    assert_eq!(valid_monogram("a!"), None);
    assert_eq!(valid_monogram(""), None);
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn open_icon_picker(
    current: Option<ProjectIcon>,
    cx: &mut TestAppContext,
) -> (
    Entity<ProjectIconPicker>,
    Rc<RefCell<Vec<ProjectIcon>>>,
    &mut VisualTestContext,
) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        init(cx);
    });
    let saved = Rc::new(RefCell::new(Vec::new()));
    let (picker, cx) = cx.add_window_view({
        let saved = saved.clone();
        move |window, cx| {
            ProjectIconPicker::new(
                current.as_ref(),
                "shop-landing",
                move |icon, _, _| saved.borrow_mut().push(icon),
                window,
                cx,
            )
        }
    });
    cx.run_until_parked();
    (picker, saved, cx)
}

#[gpui::test]
fn an_icon_is_searched_for_and_saved_in_a_color(cx: &mut TestAppContext) {
    let (picker, saved, cx) = open_icon_picker(None, cx);
    // The folder icon, in the project's own color, until another is chosen.
    let (_, automatic_color) = automatic_monogram("shop-landing");
    assert_eq!(
        picker.read_with(cx, |picker, cx| picker.chosen(cx)),
        Some(ProjectIcon::Icon {
            name: "folder".into(),
            color: automatic_color.into(),
        })
    );
    assert!(cx.debug_bounds("project-icon-git_branch").is_some());
    assert!(cx.debug_bounds("project-icon-git_commit").is_none());
    picker.update(cx, |picker, cx| {
        picker
            .search
            .update(cx, |input, cx| input.set_text("git commit", cx))
    });
    cx.run_until_parked();
    click("project-icon-git_commit", cx);
    click("project-icon-color-teal", cx);
    click("project-icon-save", cx);
    assert_eq!(
        *saved.borrow(),
        [ProjectIcon::Icon {
            name: "git_commit".into(),
            color: "teal".into(),
        }]
    );
}

#[gpui::test]
fn an_emoji_is_picked_or_pasted(cx: &mut TestAppContext) {
    let (picker, saved, cx) = open_icon_picker(None, cx);
    picker.update_in(cx, |picker, window, cx| {
        picker.set_mode(Mode::Emoji, window, cx)
    });
    cx.run_until_parked();
    // Emoji have no color.
    assert!(cx.debug_bounds("project-icon-color-teal").is_none());
    click("project-emoji-Rocket", cx);
    click("project-icon-save", cx);
    picker.update(cx, |picker, cx| {
        picker
            .custom_emoji
            .update(cx, |input, cx| input.set_text("🦀 crab", cx))
    });
    cx.run_until_parked();
    click("project-icon-save", cx);
    assert_eq!(
        *saved.borrow(),
        [
            ProjectIcon::Emoji {
                emoji: "🚀".into()
            },
            ProjectIcon::Emoji {
                emoji: "🦀".into()
            },
        ]
    );
}

#[gpui::test]
fn a_monogram_opens_as_it_is_and_saves_valid_letters(cx: &mut TestAppContext) {
    let current = ProjectIcon::Monogram {
        text: "XY".into(),
        color: "rose".into(),
    };
    let (picker, saved, cx) = open_icon_picker(Some(current.clone()), cx);
    assert_eq!(
        picker.read_with(cx, |picker, cx| picker.chosen(cx)),
        Some(current)
    );
    assert!(cx.debug_bounds("project-monogram-letters").is_some());
    let set_letters = |letters: &'static str, cx: &mut VisualTestContext| {
        picker.update(cx, |picker, cx| {
            picker
                .letters
                .update(cx, |input, cx| input.set_text(letters, cx))
        });
        cx.run_until_parked();
    };
    set_letters("abc", cx);
    click("project-icon-save", cx);
    assert!(saved.borrow().is_empty());
    set_letters("q7", cx);
    click("project-icon-save", cx);
    assert_eq!(
        *saved.borrow(),
        [ProjectIcon::Monogram {
            text: "Q7".into(),
            color: "rose".into(),
        }]
    );
}

/// The dialog is as tall on every tab and with nothing found, so the tabs stay under the
/// mouse.
#[gpui::test]
fn the_tabs_stay_where_they_are(cx: &mut TestAppContext) {
    let (picker, _, cx) = open_icon_picker(None, cx);
    let heights = [Mode::Icons, Mode::Emoji, Mode::Monogram].map(|mode| {
        picker.update_in(cx, |picker, window, cx| picker.set_mode(mode, window, cx));
        cx.run_until_parked();
        cx.debug_bounds("project-icon-picker")
            .expect("the dialog is shown")
            .size
            .height
    });
    assert_eq!(heights, [heights[0]; 3]);
    picker.update_in(cx, |picker, window, cx| {
        picker.set_mode(Mode::Icons, window, cx);
        picker
            .search
            .update(cx, |input, cx| input.set_text("no such icon", cx));
    });
    cx.run_until_parked();
    let nothing_found = cx.debug_bounds("project-icon-picker").expect("shown");
    assert_eq!(nothing_found.size.height, heights[0]);
}

/// Enter saves what the open tab shows, typed into its field without a click first; an icon
/// chosen before that the search leaves out isn't saved.
#[gpui::test]
fn enter_saves_what_the_tab_shows(cx: &mut TestAppContext) {
    let (picker, saved, cx) = open_icon_picker(None, cx);
    cx.simulate_input("git commit");
    cx.simulate_keystrokes("enter");
    assert!(saved.borrow().is_empty(), "the folder icon isn't shown");

    picker.update_in(cx, |picker, window, cx| {
        picker.set_mode(Mode::Monogram, window, cx)
    });
    cx.run_until_parked();
    cx.simulate_input("q7");
    cx.simulate_keystrokes("enter");
    let texts: Vec<String> = saved
        .borrow()
        .iter()
        .map(|icon| match icon {
            ProjectIcon::Monogram { text, .. } => text.clone(),
            icon => format!("{icon:?}"),
        })
        .collect();
    assert_eq!(texts, ["Q7"]);
}

#[gpui::test]
fn an_image_file_is_picked_from_the_project_s_listing(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        init(cx);
    });
    let client = cx.update(|cx| {
        let client = ServerClient::new_for_test(MachineId::Remote(1), "".into(), cx);
        client.update(cx, |client, _| {
            client.answer_for_test(|request| match request {
                Request::ProjectImageFiles(ProjectId(1)) => Some(Response::Files(FileListing {
                    root: "/srv/demo".into(),
                    entries: [
                        "apps/blog/og-image.png",
                        "assets/logo.png",
                        "public/favicon.svg",
                    ]
                    .map(|path| FileEntry {
                        path: path.into(),
                        is_dir: false,
                    })
                    .into(),
                })),
                _ => None,
            })
        });
        client
    });
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let (picker, cx) = cx.add_window_view({
        let chosen = chosen.clone();
        move |window, cx| {
            ProjectImagePicker::new(
                &client,
                ProjectId(1),
                "demo".into(),
                move |path, _, _| chosen.borrow_mut().push(path),
                None,
                window,
                cx,
            )
        }
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("project-image-assets/logo.png").is_some());
    // Files outside the project are only for this Mac's copies.
    assert!(cx.debug_bounds("project-image-external").is_none());
    // A file named so comes before one with the letters across its folders' names.
    cx.simulate_input("logo");
    cx.run_until_parked();
    picker.read_with(cx, |picker, _| {
        assert_eq!(picker.path(0), Some("assets/logo.png"));
        assert_eq!(picker.path(1), Some("apps/blog/og-image.png"));
    });
    cx.simulate_keystrokes("backspace backspace backspace backspace");
    cx.simulate_input("fav");
    cx.run_until_parked();
    assert!(cx.debug_bounds("project-image-assets/logo.png").is_none());
    assert!(
        cx.debug_bounds("project-image-public/favicon.svg")
            .is_some()
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(*chosen.borrow(), [PathBuf::from("public/favicon.svg")]);
    picker.read_with(cx, |picker, _| assert!(picker.files.is_some()));
}
