//! Zed's Create a Skill form: a skill's name, description and body, checked as they're
//! edited, and saved to the machine or to Shared. Apart from the list it's opened from.

use agentz_protocol::Request;
use agentz_protocol::skills::{validate_description, validate_name};
use gpui::{AnyElement, App, Context, Entity, Focusable, Subscription, Task, Window};
use text_input::{TextInput, TextInputEvent};
use ui::{Divider, prelude::*};
use util::ResultExt as _;

use super::super::kept_forms::KeptForms;
use super::super::sharing::MachineScope;
use super::super::{SettingsPage, new_text_input};
use super::{SkillsPage, render_error};
use crate::controls::{ActionButton, ActionStyle, field_frame, field_label, text_field};
use crate::shared_settings::{SharedSection, skill_files};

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
    pub(super) fn fields(&self) -> [&Entity<TextInput>; 3] {
        [&self.name, &self.description, &self.body]
    }

    /// Whether anything typed in it would be lost with it.
    pub(in super::super) fn is_changed(&self, cx: &App) -> bool {
        self.saving.is_none()
            && self
                .fields()
                .iter()
                .any(|field| !field.read(cx).text().is_empty())
    }

    /// Lets go of the page it was open on, to be kept until it's opened again.
    pub(in super::super) fn detach(&mut self) {
        self._subscriptions.clear();
    }

    fn attach(&mut self, cx: &mut Context<SettingsPage>) {
        self._subscriptions = [
            (&self.name, SkillField::Name),
            (&self.description, SkillField::Description),
            (&self.body, SkillField::Body),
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
        let scope = self.lists_view(SharedSection::Skills, cx);
        let kept = cx.default_global::<KeptForms>().skill.take();
        let mut form = kept.unwrap_or_else(|| SkillForm {
            scope,
            name: new_text_input("my-new-skill", "", cx),
            description: new_text_input(
                "e.g., Fill the PR description following this template.",
                "",
                cx,
            ),
            body: cx.new(|cx| TextInput::new("Add skill content…", cx).multi_line(BODY_MAX_LINES)),
            name_error: None,
            description_error: None,
            body_error: None,
            save_error: None,
            saving: None,
            _subscriptions: Vec::new(),
        });
        form.scope = scope;
        form.attach(cx);
        window.focus(&form.name.focus_handle(cx), cx);
        self.skills_page = SkillsPage::Create(form);
        self.skill_error = None;
        cx.notify();
    }

    /// Cancel, which throws what was typed away.
    fn cancel_skill_form(&mut self, cx: &mut Context<Self>) {
        self.skills_page = SkillsPage::List;
        cx.notify();
    }

    pub(in super::super) fn save_skill_form(&mut self, cx: &mut Context<Self>) {
        let client = self.agents_client(cx);
        let store = self.app_settings.clone();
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
                        .update(|cx| skill_files::create(&name, &description, &body, cx))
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
                            // A press beside the text; Tab goes to the text itself.
                            .skip_tab_scope()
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
            .gap_2()
            .child(
                div().debug_selector(|| "skill-cancel".into()).child(
                    ActionButton::new("skill-cancel", "Cancel")
                        .style(ActionStyle::Ghost)
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_skill_form(cx))),
                ),
            )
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
