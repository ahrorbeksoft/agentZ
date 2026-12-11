//! Zed's Create a Skill form: a skill's name, description and body, checked as they're
//! edited, and saved to the machine or to Shared. Apart from the list it's opened from.

use agentz_protocol::Request;
use agentz_protocol::skills::{validate_description, validate_name};
use gpui::{AnyElement, App, Context, Entity, Focusable, Subscription, Task, Window};
use text_input::{TextInput, TextInputEvent};
use ui::{Divider, prelude::*};
use util::ResultExt as _;

use super::super::sharing::MachineScope;
use super::super::{SettingsPage, new_text_input};
use super::{SkillsPage, render_error};
use crate::controls::{ActionButton, ActionStyle, field_frame, field_label, text_field};
use crate::shared_settings::{self, SharedSection};

/// The key context of Create a Skill's body, where Enter starts a new line (bound in
/// [`super::init`]).
const SKILL_BODY_KEY_CONTEXT: &str = "SkillBody";
const BODY_MAX_LINES: usize = 24;

pub(in super::super) struct SkillForm {
    /// Where the skill goes: Shared, or the machine it was opened on.
    pub(super) scope: MachineScope,
    pub(super) name: Entity<TextInput>,
    pub(super) description: Entity<TextInput>,
    pub(super) body: Entity<TextInput>,
    pub(super) name_error: Option<&'static str>,
    pub(super) description_error: Option<&'static str>,
    pub(super) body_error: Option<&'static str>,
    save_error: Option<SharedString>,
    saving: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone, Copy)]
enum SkillField {
    Name,
    Description,
    Body,
}

impl SkillForm {
    /// Its fields in the order they show, which Tab goes through, from the body too, as in
    /// Zed's skill creator.
    pub(in super::super) fn fields(&self) -> [&Entity<TextInput>; 3] {
        [&self.name, &self.description, &self.body]
    }

    /// Zed's checks of a field, as it's edited and on save.
    fn check(&mut self, field: SkillField, cx: &App) {
        match field {
            SkillField::Name => self.name_error = validate_name(self.name.read(cx).text()).err(),
            SkillField::Description => {
                self.description_error =
                    validate_description(self.description.read(cx).text()).err()
            }
            SkillField::Body => {
                self.body_error = self
                    .body
                    .read(cx)
                    .text()
                    .trim()
                    .is_empty()
                    .then_some("Body is required.")
            }
        }
        self.save_error = None;
    }
}

impl SettingsPage {
    pub(in super::super) fn open_skill_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = new_text_input("my-new-skill", "", cx);
        let description = new_text_input(
            "e.g., Fill the PR description following this template.",
            "",
            cx,
        );
        let body = cx.new(|cx| TextInput::new("Add skill content…", cx).multi_line(BODY_MAX_LINES));
        let subscriptions = [
            (&name, SkillField::Name),
            (&description, SkillField::Description),
            (&body, SkillField::Body),
        ]
        .into_iter()
        .map(|(input, field)| {
            cx.subscribe(input, move |this, _, event: &TextInputEvent, cx| {
                if let TextInputEvent::Changed = event
                    && let SkillsPage::Create(form) = &mut this.skills_page
                {
                    form.check(field, cx);
                    cx.notify();
                }
            })
        })
        .collect();
        window.focus(&name.focus_handle(cx), cx);
        self.skills_page = SkillsPage::Create(SkillForm {
            scope: self.lists_view(SharedSection::Skills, cx),
            name,
            description,
            body,
            name_error: None,
            description_error: None,
            body_error: None,
            save_error: None,
            saving: None,
            _subscriptions: subscriptions,
        });
        self.skill_error = None;
        cx.notify();
    }

    pub(in super::super) fn close_skill_form(&mut self, cx: &mut Context<Self>) {
        self.skills_page = SkillsPage::List;
        cx.notify();
    }

    fn save_skill_form(&mut self, cx: &mut Context<Self>) {
        let client = self.agents_client(cx);
        let store = self.app_settings.clone();
        let root = store.read(cx).shared_skills_folder().clone();
        let SkillsPage::Create(form) = &mut self.skills_page else {
            return;
        };
        for field in [SkillField::Name, SkillField::Description, SkillField::Body] {
            form.check(field, cx);
        }
        let is_valid = form.name_error.is_none()
            && form.description_error.is_none()
            && form.body_error.is_none();
        if !is_valid || form.saving.is_some() {
            cx.notify();
            return;
        }
        let name = form.name.read(cx).text().to_string();
        let description = form.description.read(cx).text().to_string();
        let body = form.body.read(cx).text().to_string();
        let scope = form.scope;
        form.saving = Some(cx.spawn(async move |this, cx| {
            let saved = match scope {
                MachineScope::Machine(_) => {
                    let request = client.read_with(cx, |client, _| {
                        client.request(Request::CreateSkill {
                            name,
                            description,
                            body,
                        })
                    });
                    request.await.map(|_| ())
                }
                MachineScope::Shared => {
                    let created = cx
                        .background_spawn(async move {
                            shared_settings::create_skill(&root, &name, &description, &body)
                        })
                        .await;
                    created.map(|skill| {
                        store.update(cx, |store, cx| {
                            store.update(|settings| settings.shared.put_skill(skill), cx)
                        })
                    })
                }
            };
            this.update(cx, |this, cx| {
                let SkillsPage::Create(form) = &mut this.skills_page else {
                    return;
                };
                form.saving = None;
                match saved {
                    Ok(_) => this.skills_page = SkillsPage::List,
                    Err(error) => form.save_error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    /// Zed's Create a Skill: the front-matter's name and description, the skill's content, and
    /// Save Skill.
    pub(super) fn render_skill_form(
        &self,
        form: &SkillForm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let field = |label: &'static str,
                     input: &Entity<TextInput>,
                     error: Option<&'static str>,
                     cx: &App| {
            v_flex()
                .gap_1()
                .child(field_label(label))
                .child(text_field(input, error.is_some(), window, cx))
                .children(
                    error.map(|error| Label::new(error).size(LabelSize::Small).color(Color::Error)),
                )
        };
        let front_matter = v_flex()
            .gap_2()
            .child(Label::new("Front-matter"))
            .child(field("Name", &form.name, form.name_error, cx))
            .child(field(
                "Description",
                &form.description,
                form.description_error,
                cx,
            ))
            .into_any_element();
        let body = form.body.clone();
        let is_body_focused = body.read(cx).focus_handle(cx).is_focused(window);
        let content = v_flex()
            .gap_2()
            .child(Label::new("Skill Content"))
            .child(
                div()
                    .key_context(SKILL_BODY_KEY_CONTEXT)
                    .debug_selector(|| "skill-body".into())
                    .child(
                        field_frame(is_body_focused, form.body_error.is_some(), cx)
                            .id("skill-body")
                            .h_auto()
                            .min_h(px(160.))
                            .py_1p5()
                            .items_start()
                            .cursor_text()
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let SkillsPage::Create(form) = &this.skills_page {
                                    window.focus(&form.body.focus_handle(cx), cx);
                                }
                            }))
                            .child(div().flex_1().min_w_0().child(body)),
                    ),
            )
            .children(
                form.body_error
                    .map(|error| Label::new(error).size(LabelSize::Small).color(Color::Error)),
            )
            .into_any_element();
        let is_saving = form.saving.is_some();
        let footer = h_flex()
            .justify_end()
            .child(
                div().debug_selector(|| "skill-save".into()).child(
                    ActionButton::new(
                        "skill-save",
                        if is_saving { "Saving…" } else { "Save Skill" },
                    )
                    .style(ActionStyle::Primary)
                    .disabled(is_saving)
                    .on_click(cx.listener(|this, _, _, cx| this.save_skill_form(cx))),
                ),
            )
            .into_any_element();
        let error = form
            .save_error
            .clone()
            .map(|error| render_error(error, "skill-save-error"));
        [
            front_matter,
            Divider::horizontal().into_any_element(),
            content,
        ]
        .into_iter()
        .chain(error)
        .chain([footer])
        .collect()
    }
}
