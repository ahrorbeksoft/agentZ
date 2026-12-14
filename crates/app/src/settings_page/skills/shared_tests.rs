//! Settings › Skills' tests of a machine's skill going to Shared (design/skills-sharing topic
//! 11 A) and Shared's question for a machine with its own skill of a name (topic 12 B).

use agentz_protocol::skills::SkillFile;
use agentz_protocol::{Request, Response};
use gpui::TestAppContext;

use super::super::Section;
use super::super::sharing::tests::{DEVBOX, click, shared};
use super::*;
use crate::shared_settings::SkillConflictChoice;

fn own_skill(name: &str, folder: &str) -> Skill {
    Skill {
        name: name.into(),
        description: "Reviews a change.".into(),
        path: format!("{folder}/{name}/SKILL.md").into(),
        skipped: Vec::new(),
        kept_off: Vec::new(),
        source: None,
        update: None,
    }
}

/// Devbox 1's own review moves to Shared from its ⋯ menu: its files, read there, become
/// Shared's, and Devbox 1's copy is the one Shared gave it. This Mac, with a review of its
/// own, is then asked about once on Shared's row; Use Shared's notes the answer.
#[gpui::test]
fn a_machines_skill_moves_to_shared_and_others_are_asked(cx: &mut TestAppContext) {
    use base64::Engine as _;

    let (local, devbox) = super::super::tests::machines_with_copies(cx);
    cx.update(|cx| super::super::init(cx));
    let files = vec![SkillFile {
        path: "SKILL.md".into(),
        data: base64::engine::general_purpose::STANDARD
            .encode("---\nname: review\ndescription: Reviews a change.\n---\nRead the diff.\n"),
        executable: false,
    }];
    devbox.update(cx, |client, cx| {
        let files = files.clone();
        client.answer_for_test(move |request| match request {
            Request::ReadSkill(name) if name == "review" => {
                Some(Response::SkillFiles(files.clone()))
            }
            _ => None,
        });
        client.set_skills_for_test(vec![own_skill("review", "/root/.agentz/skills")], cx);
        client.set_session_loaded_for_test(cx);
    });
    local.update(cx, |client, cx| {
        client.set_skills_for_test(vec![own_skill("review", "/tmp/agentz-test/skills")], cx);
        client.set_session_loaded_for_test(cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Skills, window, cx)
    });
    page.update(cx, |page, cx| {
        page.show_lists(MachineScope::Machine(DEVBOX), cx)
    });
    cx.run_until_parked();

    click("skill-menu-0", cx);
    click("MENU_ITEM-Move to Shared", cx);
    let after_move = shared(cx);
    let names: Vec<&str> = after_move
        .skills
        .iter()
        .map(|skill| skill.name.as_str())
        .collect();
    assert_eq!(names, ["review"]);
    let revision = after_move.skills[0].revision;
    assert_eq!(
        after_move
            .sharing(DEVBOX)
            .and_then(|sharing| sharing.skills_given.get("review")),
        Some(&revision)
    );
    let folder = cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .shared_skills_folder()
            .join("review")
    });
    assert!(folder.join("SKILL.md").exists());
    // Now Shared's on Devbox 1, it has no menu there.
    assert!(cx.debug_bounds("skill-menu-0").is_none());

    // This Mac has its own review: Shared's row asks once, for This Mac only.
    page.update(cx, |page, cx| page.show_lists(MachineScope::Shared, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("skill-conflict-0-0").is_some());
    assert!(cx.debug_bounds("skill-conflict-0-1").is_none());
    click("skill-conflict-use-0-0", cx);
    assert_eq!(
        shared(cx)
            .sharing(MachineId::Local)
            .and_then(|sharing| sharing.skill_conflicts.get("review").copied()),
        Some(SkillConflictChoice::UseShared)
    );
    assert!(cx.debug_bounds("skill-conflict-0-0").is_none());

    // Keep, asked again after Shared's review is taken out and added back.
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.shared.remove_skill("review"), cx)
        })
    });
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings
                        .shared
                        .put_skill(crate::shared_settings::SharedSkill {
                            name: "review".into(),
                            description: "Reviews a change.".into(),
                            revision: revision + 1,
                        })
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
    click("skill-conflict-keep-0-0", cx);
    assert_eq!(
        shared(cx)
            .sharing(MachineId::Local)
            .and_then(|sharing| sharing.skill_conflicts.get("review").copied()),
        Some(SkillConflictChoice::KeepOwn)
    );
    assert!(cx.debug_bounds("skill-conflict-0-0").is_none());
}
