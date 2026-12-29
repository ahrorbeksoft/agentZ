//! Tests of a project's page: combined copies, removing one, its icon and design defaults.

use super::*;

#[gpui::test]
fn a_combined_project_is_one_row_whose_page_picks_the_copy(cx: &mut TestAppContext) {
    machines_with_copies(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.run_until_parked();
    let this_mac = ProjectKey {
        machine: MachineId::Local,
        project: ProjectId(1),
    };
    let devbox = ProjectKey {
        machine: MachineId::Remote(1),
        project: ProjectId(1),
    };

    // The three checkouts are one row, which opens This Mac's first. The folders keep
    // their own rows.
    let row = cx
        .debug_bounds("settings-nav-project-local-1")
        .expect("the combined project is listed");
    for copy in [
        "settings-nav-project-local-2",
        "settings-nav-project-remote-1-1",
    ] {
        assert!(cx.debug_bounds(copy).is_none(), "{copy} has no row");
    }
    assert!(cx.debug_bounds("settings-nav-project-local-3").is_some());
    assert!(cx.debug_bounds("settings-nav-project-remote-1-2").is_some());
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(shown_section(&page, cx), Section::Project(this_mac));
    assert!(cx.debug_bounds("project-copy-local-1").is_some());

    // The machine picker's menu lists each copy, and tells the two on This Mac apart by
    // folder.
    let (labels, kept) = page.update(cx, |page, cx| {
        let copies = page.group_members(this_mac, cx);
        let labels: Vec<SharedString> = copies
            .iter()
            .map(|(copy, _)| copy_label(*copy, &copies, cx))
            .collect();
        let kept = [this_mac, devbox].map(|copy| kept_copies(copy, &copies, cx));
        (labels, kept)
    });
    assert_eq!(
        labels,
        [
            "This Mac · /work/agentz",
            "This Mac · /work/agentz-2",
            "Devbox 1"
        ]
    );
    assert_eq!(
        kept,
        ["The other copies stay.", "This Mac keeps its copies."]
    );
    let picker = cx
        .debug_bounds("project-copy-picker")
        .expect("a combined project has a machine picker");
    cx.simulate_click(picker.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    for option in ["project-copy-option-local-1", "project-copy-option-local-2"] {
        assert!(cx.debug_bounds(option).is_some(), "{option} is listed");
    }
    let devbox_option = cx
        .debug_bounds("project-copy-option-remote-1-1")
        .expect("Devbox 1's copy is listed");
    cx.simulate_click(devbox_option.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(shown_section(&page, cx), Section::Project(devbox));
    assert!(cx.debug_bounds("project-copy-remote-1-1").is_some());
    assert!(cx.debug_bounds("project-copy-local-1").is_none());
    // Still one row, standing for the copy shown.
    assert!(cx.debug_bounds("settings-nav-project-remote-1-1").is_some());
    assert!(cx.debug_bounds("settings-nav-project-local-1").is_none());

    // A thread's Project Settings opens on its copy.
    page.update_in(cx, |page, window, cx| {
        page.select(Section::General, window, cx);
        page.show_project(devbox, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(shown_section(&page, cx), Section::Project(devbox));

    // A project with one copy has nothing to pick.
    let notes = cx
        .debug_bounds("settings-nav-project-local-3")
        .expect("the folder is listed");
    cx.simulate_click(notes.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("project-copy-local-3").is_some());
    assert!(cx.debug_bounds("project-copy-picker").is_none());
}

#[gpui::test]
fn removing_a_copy_leaves_the_others_and_shows_the_next(cx: &mut TestAppContext) {
    let (local, devbox) = machines_with_copies(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    // Tall enough for Danger, below the project's Skills section, to be on screen.
    cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(2000.)));
    let on_devbox = ProjectKey {
        machine: MachineId::Remote(1),
        project: ProjectId(1),
    };
    page.update_in(cx, |page, window, cx| {
        page.show_project(on_devbox, window, cx)
    });
    cx.run_until_parked();

    let remove = cx
        .debug_bounds("remove-project")
        .expect("the copy can be removed");
    cx.simulate_click(remove.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    let removes = |client: &Entity<ServerClient>, cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter(|request| matches!(request, Request::RemoveProject(_)))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        removes(&devbox, cx),
        vec![Request::RemoveProject(ProjectId(1))]
    );
    assert!(removes(&local, cx).is_empty());

    // Once Devbox 1's server has removed it, the page shows the next copy: the one before
    // it, the last being gone.
    devbox.update(cx, |client, cx| {
        client.projects().clone().update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![folder(2, "/home/me/scratch")],
                    ..Default::default()
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
    assert_eq!(
        shown_section(&page, cx),
        Section::Project(ProjectKey {
            machine: MachineId::Local,
            project: ProjectId(2),
        })
    );
    assert!(cx.debug_bounds("project-copy-local-2").is_some());
}

/// `design/artifacts-2` topic 21 B: Settings › Artifacts' Shared design defaults go to every
/// machine that follows Shared, and a project's own, once "Use Artifacts defaults" is off, goes
/// only to that project's server.
#[gpui::test]
fn design_defaults_go_to_every_machine_and_a_projects_to_its_copies(cx: &mut TestAppContext) {
    let (local, devbox) = machines_with_copies(cx);
    cx.update(|cx| {
        for client in [&local, &devbox] {
            client.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        }
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(2000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Artifacts, window, cx)
    });
    cx.run_until_parked();
    let click = |name: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("{name} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let last_sent = |client: &Entity<ServerClient>, cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .rev()
                .find_map(|request| match request {
                    Request::SetDesignDefaults(settings) => Some(settings),
                    _ => None,
                })
        })
    };
    let sent =
        |general, projects| Some(agentz_protocol::artifacts::DesignSettings { general, projects });
    let general = DesignDefaults::default();
    // Connecting does not push default design settings to any server.
    assert_eq!(last_sent(&local, cx), None);
    assert_eq!(last_sent(&devbox, cx), None);

    click("design-more-variants", cx);
    let general = DesignDefaults {
        variants: 4,
        ..general
    };
    for client in [&local, &devbox] {
        assert_eq!(last_sent(client, cx), sent(general, Vec::new()));
    }

    page.update_in(cx, |page, window, cx| {
        page.show_project(
            ProjectKey {
                machine: MachineId::Local,
                project: ProjectId(1),
            },
            window,
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("project-design-variants").is_none());
    click("project-design-use-general", cx);
    click("project-design-fewer-variants", cx);
    let own = DesignDefaults {
        variants: 3,
        ..general
    };
    assert_eq!(
        last_sent(&local, cx),
        sent(general, vec![(ProjectId(1), own)])
    );
    // Changing This Mac's copy leaves Devbox's server untouched.
    assert_eq!(last_sent(&devbox, cx), sent(general, Vec::new()));

    click("project-design-use-general", cx);
    assert!(cx.debug_bounds("project-design-variants").is_none());
    assert_eq!(last_sent(&local, cx), sent(general, Vec::new()));
}

/// `design/live-preview` topic 3 A: Sizes size the pictures. With live pages alone the
/// row is greyed and says why, and a click on it changes nothing.
#[gpui::test]
fn sizes_do_nothing_while_variants_are_live_pages_alone(cx: &mut TestAppContext) {
    let (local, devbox) = machines_with_copies(cx);
    cx.update(|cx| {
        for client in [&local, &devbox] {
            client.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        }
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(2000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Artifacts, window, cx)
    });
    let variants_as = |variants_as, cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| {
            AppSettingsStore::global(cx).update(cx, |store, cx| {
                store.update(
                    |settings| {
                        let mut defaults = settings.shared.design_defaults.unwrap_or_default();
                        defaults.variants_as = variants_as;
                        settings.shared.design_defaults = Some(defaults);
                    },
                    cx,
                )
            })
        });
        cx.run_until_parked();
    };
    let click_phone = |cx: &mut gpui::VisualTestContext| {
        // The middle of Desktop · Phone · Both is Phone.
        let bounds = cx.debug_bounds("design-sizes").expect("Sizes is shown");
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        cx.update(|_, cx| {
            AppSettingsStore::global(cx)
                .read(cx)
                .settings()
                .shared
                .design_defaults
                .unwrap_or_default()
                .sizes
        })
    };

    variants_as(VariantsAs::LivePages, cx);
    assert_eq!(click_phone(cx), DesignSizes::Desktop);
    variants_as(VariantsAs::Both, cx);
    assert_eq!(click_phone(cx), DesignSizes::Phone);
}

/// The icon chosen is the whole project's, a file inside it too; a file picked outside it
/// is on This Mac, so only This Mac's copies take it.
#[gpui::test]
fn a_project_icon_is_every_copy_s(cx: &mut TestAppContext) {
    let (local, devbox) = machines_with_copies(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    let this_mac = ProjectKey {
        machine: MachineId::Local,
        project: ProjectId(1),
    };
    page.update_in(cx, |page, window, cx| {
        page.show_project(this_mac, window, cx)
    });
    cx.run_until_parked();
    let opened = Rc::new(RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| match event {
            SettingsPageEvent::ChooseIcon(_) => opened.borrow_mut().push("icon"),
            SettingsPageEvent::ChooseIconFile(_) => opened.borrow_mut().push("file"),
            _ => {}
        })
        .detach()
    });
    for button in ["choose-icon", "choose-icon-file"] {
        let bounds = cx.debug_bounds(button).expect("the icon can be chosen");
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    }
    assert_eq!(*opened.borrow(), ["icon", "file"]);

    let icons = |client: &Entity<ServerClient>, cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter_map(|request| match request {
                    Request::SetProjectIcon { project_id, icon } => Some((project_id, icon)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    };
    let rocket = Some(ProjectIcon::Emoji {
        emoji: "🚀".into()
    });
    let inside = Some(ProjectIcon::Image {
        path: "public/logo.png".into(),
    });
    #[cfg(not(windows))]
    let outside_path = "/Users/me/logo.png";
    #[cfg(windows)]
    let outside_path = r"C:\Users\me\logo.png";
    let outside = Some(ProjectIcon::Image {
        path: outside_path.into(),
    });
    for (icon, file_on) in [
        (&rocket, None),
        (&inside, None),
        (&outside, Some(MachineId::Local)),
    ] {
        page.update(cx, |page, cx| {
            page.set_group_icon(this_mac, icon.clone(), file_on, cx)
        });
    }
    assert_eq!(
        icons(&local, cx),
        [
            (ProjectId(1), rocket.clone()),
            (ProjectId(2), rocket.clone()),
            (ProjectId(1), inside.clone()),
            (ProjectId(2), inside.clone()),
            (ProjectId(1), outside.clone()),
            (ProjectId(2), outside),
        ]
    );
    assert_eq!(
        icons(&devbox, cx),
        [(ProjectId(1), rocket), (ProjectId(1), inside)]
    );
}

#[test]
fn the_next_copy_follows_the_removed_one() {
    let this_mac = |id| ProjectKey {
        machine: MachineId::Local,
        project: ProjectId(id),
    };
    let copies = [this_mac(1), this_mac(2), this_mac(3)];
    assert_eq!(next_copy(&copies, this_mac(2), |_| true), Some(this_mac(3)));
    assert_eq!(next_copy(&copies, this_mac(3), |_| true), Some(this_mac(2)));
    assert_eq!(
        next_copy(&copies, this_mac(1), |copy| copy == this_mac(3)),
        Some(this_mac(3))
    );
    assert_eq!(next_copy(&copies[..1], this_mac(1), |_| true), None);
}
