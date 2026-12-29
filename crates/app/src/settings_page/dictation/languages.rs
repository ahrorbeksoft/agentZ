//! Settings › Dictation › Languages (`design/dictation-2`, topics 6 A and 7 A, from Ovoz's
//! picks and Telegram's `SpeechSettingsActivity`): Auto-Detect, then the user's languages
//! (each ✓ once its pack is here, its writing system as a menu, ⋯ to remove; ticked to hear
//! with Auto-Detect off), then a row that opens to every other alphabetically, with its pack's size and
//! Download, or Select when its pack is here already. A download shows a progress bar.

use gpui::{AnyElement, Context, Window, px};
use speech::{Pack, languages, variants};
use ui::{
    Checkbox, ContextMenu, DropdownMenu, IconPosition, PopoverMenu, ProgressBar, Switch, Tooltip,
    prelude::*,
};

use super::super::SettingsPage;
use super::super::rows::{
    SettingsSelect as _, render_row, render_row_description, render_row_title,
    render_row_with_note, render_rows, render_section_with_note, row_button,
};
use super::super::search::{is_searching, searchable, searched_section, section_rows};
use crate::app_settings::DictationSettings;
use crate::controls::fold_arrow;
use crate::dictation::models::{DictationModels, PackStatus};
use crate::machines::LOCAL_MACHINE_IN_SENTENCE;

/// A download's size as Finder writes it.
fn megabytes(bytes: u64) -> String {
    format!("{:.0} MB", bytes as f64 / 1_000_000.)
}

impl SettingsPage {
    pub(super) fn render_dictation_languages(
        &self,
        settings: &DictationSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let models = DictationModels::global(cx);
        let packs = settings.packs();
        let app_settings = self.app_settings.clone();
        let auto_detect = render_row(
            "Auto-detect",
            if settings.auto_detect {
                "Tells which of your languages you are speaking."
            } else {
                "Only the languages you ticked are recognized."
            },
            div()
                .debug_selector(|| "dictation-auto-detect".into())
                .child(
                    Switch::new("dictation-auto-detect", settings.auto_detect.into()).on_click(
                        move |state, _, cx| {
                            let on = *state == ToggleState::Selected;
                            app_settings.update(cx, |store, cx| {
                                store.update(
                                    |settings| {
                                        let dictation = &mut settings.dictation;
                                        dictation.auto_detect = on;
                                        if !on && dictation.ticked.is_empty() {
                                            dictation.ticked = dictation.languages.clone();
                                        }
                                    },
                                    cx,
                                )
                            })
                        },
                    ),
                )
                .into_any_element(),
            cx,
        );

        let mut mine = Vec::new();
        let mut others = Vec::new();
        for code in languages::all() {
            let pack = packs
                .iter()
                .filter_map(|id| speech::packs::pack(id))
                .find(|pack| pack.has(code))
                .or_else(|| languages::first_pack(code));
            let Some(pack) = pack else {
                continue;
            };
            if settings.languages.iter().any(|language| language == code) {
                let status = models.as_ref().map_or(PackStatus::NotSelected, |models| {
                    models.read(cx).status(pack)
                });
                mine.push(self.render_language_row(code, pack, status, settings, window, cx));
                continue;
            }
            let here = packs.iter().any(|id| id == pack.id)
                || models
                    .as_ref()
                    .is_some_and(|models| models.read(cx).has(pack));
            others.push((code, pack, here));
        }

        let mut sections = vec![render_section_with_note(
            "Languages",
            vec![auto_detect],
            if cfg!(target_family = "wasm") {
                "Speech is recognized in this browser with Telegram's tinyasr models, kept by the browser."
                    .to_string()
            } else {
                format!(
                    "Speech is recognized on {LOCAL_MACHINE_IN_SENTENCE} with Telegram's tinyasr \
                     models."
                )
            },
            cx,
        )];
        if !mine.is_empty() {
            sections.push(render_section_with_note(
                "Your languages",
                mine,
                "Removing a language removes its model once no other of yours needs it.",
                cx,
            ));
        }
        sections.extend(self.render_other_languages(
            others,
            models.is_some_and(|models| models.read(cx).has_shared_files()),
            cx,
        ));
        sections
    }

    /// Every other language, behind one row that opens to them (`design/december-29`, topic
    /// 6d), or open while the search is on, which then finds one by its name.
    fn render_other_languages(
        &self,
        others: Vec<(&'static str, &'static Pack, bool)>,
        has_shared_files: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let sizes = others.iter().map(|(_, pack, _)| pack.file.size);
        let (smallest, largest) = (sizes.clone().min()?, sizes.max()?);
        let is_searching = is_searching(cx);
        let is_open = self.shows_all_languages || is_searching;
        let mut description = format!(
            "Pick the ones you speak. {} to choose from, {:.0} to {} each.",
            others.len(),
            smallest as f64 / 1_000_000.,
            megabytes(largest),
        );
        if is_open && !has_shared_files {
            description.push_str(" The first also brings 6.5 MB they all share.");
        }
        let rows = if is_open {
            others
                .into_iter()
                .map(|(code, pack, here)| self.render_other_language_row(code, pack, here, cx))
                .collect()
        } else {
            Vec::new()
        };
        const TITLE: &str = "All languages";
        let rows = section_rows(&format!("{TITLE} {description}"), rows, cx).map(|rows| {
            let head = h_flex()
                .id("dictation-all-languages")
                .debug_selector(|| "dictation-all-languages".into())
                .px_4()
                .py_3()
                .gap(px(10.))
                .cursor_pointer()
                .child(div().flex_none().child(fold_arrow(is_open)))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(render_row_title(TITLE))
                        .child(render_row_description(description.clone())),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.shows_all_languages = !this.shows_all_languages;
                    cx.notify();
                }))
                .into_any_element();
            render_rows(std::iter::once(head).chain(rows).collect(), cx)
        });
        Some(searched_section(rows, cx))
    }

    fn render_language_row(
        &self,
        code: &'static str,
        pack: &'static Pack,
        status: PackStatus,
        settings: &DictationSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let detail: SharedString = match &status {
            PackStatus::Failed(error) => error.clone(),
            PackStatus::Downloading { .. } => format!("Downloading {}", pack.title).into(),
            _ => pack.title.into(),
        };
        let state: AnyElement = match status {
            PackStatus::Downloading { done, total } => div()
                .w(px(120.))
                .debug_selector(move || format!("dictation-language-{code}-progress"))
                .child(ProgressBar::new(
                    SharedString::from(format!("progress-{code}")),
                    done as f32,
                    total.max(1) as f32,
                    cx,
                ))
                .into_any_element(),
            PackStatus::Failed(_) => {
                row_button(SharedString::from(format!("retry-{code}")), "Retry")
                    .on_click(|_, _, cx| {
                        if let Some(models) = DictationModels::global(cx) {
                            models.update(cx, |models, cx| models.retry(cx));
                        }
                    })
                    .into_any_element()
            }
            PackStatus::Ready => div()
                .debug_selector(move || format!("dictation-language-{code}-ready"))
                .child(
                    Icon::new(IconName::Check)
                        .size(IconSize::Small)
                        .color(Color::Success),
                )
                .into_any_element(),
            PackStatus::NotSelected => div().into_any_element(),
        };

        let writing = self.render_writing_system_menu(code, settings, window, cx);
        let app_settings = self.app_settings.clone();
        let tick = (!settings.auto_detect).then(|| {
            let ticked_languages = settings.ticked_languages();
            let ticked = ticked_languages.iter().any(|language| language == code);
            let is_last = ticked && ticked_languages.len() == 1;
            let app_settings = app_settings.clone();
            Checkbox::new(
                SharedString::from(format!("dictation-tick-{code}")),
                ToggleState::from(ticked),
            )
            .disabled(is_last)
            .when(is_last, |tick| {
                tick.tooltip(Tooltip::text("At least one language stays ticked"))
            })
            .on_click(move |state, _, cx| {
                let on = *state == ToggleState::Selected;
                app_settings.update(cx, |store, cx| {
                    store.update(|settings| settings.dictation.tick(code, on), cx)
                })
            })
        });
        let more = PopoverMenu::new(SharedString::from(format!("dictation-more-{code}")))
            .trigger_with_tooltip(
                IconButton::new(
                    SharedString::from(format!("dictation-more-{code}-button")),
                    IconName::Ellipsis,
                )
                .icon_size(IconSize::Small),
                Tooltip::text("More"),
            )
            .menu(move |window, cx| {
                let app_settings = app_settings.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, _| {
                    menu.entry("Remove", None, move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(
                                |settings| {
                                    let dictation = &mut settings.dictation;
                                    dictation.languages.retain(|language| language != code);
                                    dictation.ticked.retain(|language| language != code);
                                },
                                cx,
                            )
                        })
                    })
                }))
            });
        let name = languages::name(code);
        render_row_with_note(
            name,
            tick.map(IntoElement::into_any_element),
            detail,
            h_flex()
                .debug_selector(move || format!("dictation-language-{code}"))
                .gap_2()
                .children(writing)
                .child(state)
                .child(
                    div()
                        .debug_selector(move || format!("dictation-more-{code}"))
                        .child(more),
                )
                .into_any_element(),
            cx,
        )
    }

    /// The menu of `code`'s writing systems, with a sample of each; none when it has one.
    fn render_writing_system_menu(
        &self,
        code: &'static str,
        settings: &DictationSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let picked = settings.writing_systems.get(code).map(String::as_str);
        let current = variants::current(code, picked)?;
        if variants::variants(code).len() < 2 {
            return None;
        }
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            menu = menu.header("Writing system");
            for variant in variants::variants(code) {
                let label = if variant.sample.is_empty() {
                    variant.name.to_string()
                } else {
                    format!("{} — {}", variant.name, variant.sample)
                };
                let chosen = variant.code;
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    label,
                    variant.code == current.code,
                    IconPosition::Start,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(
                                |settings| {
                                    settings
                                        .dictation
                                        .writing_systems
                                        .insert(code.to_string(), chosen.to_string());
                                },
                                cx,
                            )
                        })
                    },
                );
            }
            menu
        });
        Some(
            DropdownMenu::new(
                SharedString::from(format!("dictation-writing-{code}")),
                current.name,
                menu,
            )
            .settings_select()
            .into_any_element(),
        )
    }

    fn render_other_language_row(
        &self,
        code: &'static str,
        pack: &'static Pack,
        here: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app_settings = self.app_settings.clone();
        let label = if here {
            "Select".to_string()
        } else {
            format!("Download · {}", megabytes(pack.file.size))
        };
        let add = row_button(SharedString::from(format!("dictation-add-{code}")), label).on_click(
            move |_, _, cx| {
                app_settings.update(cx, |store, cx| {
                    store.update(
                        |settings| {
                            let dictation = &mut settings.dictation;
                            if !dictation.languages.iter().any(|language| language == code) {
                                dictation.languages.push(code.to_string());
                            }
                            if !dictation.auto_detect {
                                dictation.tick(code, true);
                            }
                        },
                        cx,
                    )
                })
            },
        );
        let name = languages::name(code);
        // Its name in line with the row's that opens them, past its arrow.
        let row = h_flex()
            .pl(px(38.))
            .pr_4()
            .py(px(9.5))
            .gap_6()
            .justify_between()
            .child(div().min_w_0().child(render_row_title(name).truncate()))
            .child(
                div()
                    .flex_none()
                    .debug_selector(move || format!("dictation-add-{code}"))
                    .child(add),
            )
            .into_any_element();
        searchable(&[name], row, cx)
    }
}
