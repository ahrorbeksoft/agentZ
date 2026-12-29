//! The project page's Skills section's tests (design/skills-sharing topics 3 B and 13 B):
//! the checkout's skills asked of the copy's machine afresh, the "Give every agent this
//! project's skills" switch, and a switch per agentZ skill.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::skills::{ProjectSkill, ProjectSkills, Skill};

use super::*;

/// The section asks the copy's machine for the skills afresh, and its switches send
/// `SetProjectSkills` and `SetProjectSkillKeptOff` there — never to the other machine. It says
/// why the machine couldn't link them.
#[gpui::test]
fn project_skills_come_from_the_copy_and_the_switches_write_it(cx: &mut TestAppContext) {
    let asked: Rc<RefCell<Vec<(MachineId, Request)>>> = Rc::default();
    let (local, devbox) = machines_with_copies(cx);
    let devbox_id = MachineId::Remote(1);
    for (client, machine) in [
        (local.clone(), MachineId::Local),
        (devbox.clone(), devbox_id),
    ] {
        client.update(cx, |client, _| {
            let asked = asked.clone();
            client.answer_for_test(move |request| {
                if matches!(request, Request::ProjectSkills(_)) {
                    asked.borrow_mut().push((machine, request.clone()));
                }
                match request {
                    Request::ProjectSkills(_) => Some(Response::ProjectSkills(ProjectSkills {
                        skills: vec![ProjectSkill {
                            folder: ".claude/skills".into(),
                            name: "deploy".into(),
                            description: "Ships it.".into(),
                            agents: vec![AgentId::new("claude-acp")],
                        }],
                        error: (machine == devbox_id).then(|| "not a git repository".into()),
                    })),
                    _ => None,
                }
            });
        });
    }
    local.update(cx, |client, cx| {
        client.set_skills_for_test(
            vec![Skill {
                name: "review".into(),
                description: "Reviews a change.".into(),
                path: "/home/me/.agentz/skills/review/SKILL.md".into(),
                skipped: Vec::new(),
                kept_off: Vec::new(),
                source: None,
                update: None,
            }],
            cx,
        )
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    let this_mac = ProjectKey {
        machine: MachineId::Local,
        project: ProjectId(1),
    };
    page.update_in(cx, |page, window, cx| {
        page.show_project(this_mac, window, cx)
    });
    cx.run_until_parked();
    let sent =
        |cx: &mut gpui::VisualTestContext| local.read_with(cx, |client, _| client.sent_for_test());
    let devbox_sent =
        |cx: &mut gpui::VisualTestContext| devbox.read_with(cx, |client, _| client.sent_for_test());
    let click = |name: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("{name} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };

    // Asked of This Mac afresh, not of Devbox 1.
    assert_eq!(
        asked.borrow().as_slice(),
        [(MachineId::Local, Request::ProjectSkills(ProjectId(1)))],
    );
    assert!(cx.debug_bounds("share-project-skills").is_some());
    assert!(cx.debug_bounds("project-skill-switch-review").is_some());
    assert!(cx.debug_bounds("project-skills-error").is_none());

    click("share-project-skills", cx);
    assert!(sent(cx).contains(&Request::SetProjectSkills {
        project_id: ProjectId(1),
        on: true,
    }));
    assert!(devbox_sent(cx).is_empty());

    // A skill off in the project is the switch going off.
    click("project-skill-switch-review", cx);
    assert!(sent(cx).contains(&Request::SetProjectSkillKeptOff {
        project_id: ProjectId(1),
        name: "review".into(),
        off: true,
    }));
    assert!(devbox_sent(cx).is_empty());

    // A different copy's page asks its own machine.
    let on_devbox = ProjectKey {
        machine: devbox_id,
        project: ProjectId(1),
    };
    page.update_in(cx, |page, window, cx| {
        page.show_project(on_devbox, window, cx)
    });
    cx.run_until_parked();
    assert!(
        asked
            .borrow()
            .contains(&(devbox_id, Request::ProjectSkills(ProjectId(1))))
    );
    assert!(cx.debug_bounds("project-skills-error").is_some());
}
