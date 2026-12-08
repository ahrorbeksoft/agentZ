//! What's done to a provider's machines from Settings › Machines: starting, stopping and
//! deleting them through the provider's CLI (asking first when that charges), Add Machine's
//! menu, saving one in agentZ, and creating one. Apart from the rows that draw them.

use std::rc::Rc;

use agentz_protocol::cloud::{CloudMachine, CreateMachine, Lifecycle, Provider};
use agentz_protocol::{Request, Response};
use anyhow::anyhow;
use gpui::{AnyElement, Context, DismissEvent, SharedString, WeakEntity, Window};
use ui::{ContextMenu, ContextMenuEntry, PopoverMenu, prelude::*};
use util::ResultExt as _;

use super::super::new_cloud_machine::NewCloudMachine;
use super::super::{SettingsPage, SettingsPageEvent, on_page};
use crate::app_settings::CloudLink;
use crate::cloud_machines::{charge_question, charges, lifecycle_label, noun_title, provider_icon};
use crate::confirm_dialog::{ConfirmCheckbox, ConfirmRequest};
use crate::machines::Machines;

impl SettingsPage {
    /// Changes the machine through its provider's CLI, asking first when that starts a charge,
    /// until "Don't ask again" for its account (topic 5 C).
    pub(in super::super) fn change_cloud_machine(
        &mut self,
        provider: Provider,
        machine: String,
        name: SharedString,
        change: Lifecycle,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let on_confirm: Rc<dyn Fn(&mut Window, &mut App)> = {
            let page = cx.weak_entity();
            let machine = machine.clone();
            Rc::new(move |_, cx| {
                page.update(cx, |page, cx| {
                    page.send_cloud_change(provider, machine.clone(), change, cx)
                })
                .log_err();
            })
        };
        let verb = lifecycle_label(change);
        let question = charges(provider, change).and_then(|charge| {
            charge_question(
                provider,
                charge,
                format!("{verb} {name}?"),
                verb,
                on_confirm,
                cx,
            )
        });
        match question {
            Some(question) => cx.emit(SettingsPageEvent::Confirm(question)),
            None => self.send_cloud_change(provider, machine, change, cx),
        }
    }

    fn send_cloud_change(
        &mut self,
        provider: Provider,
        machine: String,
        change: Lifecycle,
        cx: &mut Context<Self>,
    ) {
        self.cloud_errors.remove(&provider);
        let request = Machines::local(cx)
            .read(cx)
            .request(Request::ChangeCloudMachine {
                provider,
                machine,
                change,
            });
        cx.spawn(async move |this, cx| {
            if let Err(error) = request.await {
                this.update(cx, |this, cx| {
                    this.cloud_errors
                        .insert(provider, format!("{error:#}").into());
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        cx.notify();
    }

    /// Add Machine's menu (topic 4 C): an SSH machine, a new machine from each signed-in
    /// provider, and the machines its accounts have that agentZ hasn't saved.
    pub(in super::super) fn render_add_machine_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let cloud = Machines::local(cx).read(cx).cloud().clone();
        let settings = self.app_settings.read(cx).settings();
        let signed_in: Vec<Provider> = Provider::ALL
            .into_iter()
            .filter(|provider| {
                cloud
                    .provider(*provider)
                    .is_some_and(|state| state.status.is_signed_in())
            })
            .collect();
        let existing: Vec<(Provider, CloudMachine)> = signed_in
            .iter()
            .filter_map(|provider| Some((*provider, cloud.provider(*provider)?)))
            .flat_map(|(provider, state)| {
                state
                    .machines
                    .iter()
                    .filter(move |machine| settings.cloud_machine(provider, &machine.id).is_none())
                    .map(move |machine| (provider, machine.clone()))
            })
            .collect();
        let page = cx.weak_entity();
        let menu = PopoverMenu::new("machines-add-menu")
            .menu(move |window, cx| {
                let page = page.clone();
                let signed_in = signed_in.clone();
                let existing = existing.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    menu = menu.item(
                        ContextMenuEntry::new("SSH Machine…")
                            .icon(IconName::Server)
                            .icon_color(Color::Muted)
                            .handler(on_page(&page, |_, _, cx| {
                                cx.emit(SettingsPageEvent::EditMachine(None))
                            })),
                    );
                    if !signed_in.is_empty() {
                        menu = menu.separator().header("New");
                    }
                    for provider in signed_in {
                        let description = provider.description();
                        menu = menu.item(
                            ContextMenuEntry::new(format!(
                                "{} {}…",
                                description.name,
                                noun_title(provider)
                            ))
                            .icon(provider_icon(provider))
                            .icon_color(Color::Muted)
                            .handler(on_page(
                                &page,
                                move |page, window, cx| {
                                    page.open_new_cloud_machine(provider, window, cx)
                                },
                            )),
                        );
                    }
                    if !existing.is_empty() {
                        menu = menu.separator().header("Add existing");
                    }
                    for (provider, machine) in existing {
                        menu = menu.item(
                            ContextMenuEntry::new(format!(
                                "{}: {}",
                                provider.description().name,
                                machine.name
                            ))
                            .icon(IconName::Link)
                            .icon_color(Color::Muted)
                            .handler(on_page(
                                &page,
                                move |page, _, cx| {
                                    page.save_cloud_machine(
                                        provider,
                                        &machine.id,
                                        &machine.name,
                                        cx,
                                    )
                                },
                            )),
                        );
                    }
                    menu
                }))
            })
            .trigger(
                Button::new("machines-add", "Add Machine")
                    .style(ButtonStyle::Subtle)
                    .label_size(LabelSize::Small)
                    .color(Color::Muted)
                    .start_icon(
                        Icon::new(IconName::Plus)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    ),
            )
            .anchor(gpui::Anchor::TopRight)
            .offset(gpui::point(px(0.), px(4.)));
        div()
            .debug_selector(|| "machines-add".into())
            .child(menu)
            .into_any_element()
    }

    /// Saves a provider's machine, switched on, under the name it has there.
    pub(super) fn save_cloud_machine(
        &mut self,
        provider: Provider,
        machine: &str,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let link = CloudLink {
            provider,
            machine: machine.to_string(),
        };
        let name = name.to_string();
        self.app_settings.update(cx, |store, cx| {
            store.update(
                |settings| {
                    if settings.cloud_machine(provider, &link.machine).is_none() {
                        settings.add_cloud_machine(name, link);
                    }
                },
                cx,
            )
        });
    }

    /// The provider's New Machine dialog, in the shell's modal layer.
    pub(in super::super) fn open_new_cloud_machine(
        &mut self,
        provider: Provider,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = cx.weak_entity();
        let dialog = cx.new(|cx| NewCloudMachine::new(provider, page, window, cx));
        cx.emit(SettingsPageEvent::NewCloudMachine(dialog));
    }

    /// Makes the machine the dialog describes, asking first when making it charges, until
    /// "Don't ask again" for its account (topic 5 C). Whether it's being made now; otherwise
    /// the dialog stays under the question, and closes once it's answered yes.
    pub(in super::super) fn create_cloud_machine(
        &mut self,
        provider: Provider,
        machine: CreateMachine,
        dialog: WeakEntity<NewCloudMachine>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let on_confirm: Rc<dyn Fn(&mut Window, &mut App)> = {
            let page = cx.weak_entity();
            let machine = machine.clone();
            Rc::new(move |_, cx| {
                page.update(cx, |page, cx| {
                    page.send_cloud_create(provider, machine.clone(), cx)
                })
                .log_err();
                dialog.update(cx, |_, cx| cx.emit(DismissEvent)).log_err();
            })
        };
        let question = provider.description().charge.and_then(|charge| {
            charge_question(
                provider,
                charge,
                format!("Create {}?", machine.name),
                "Create",
                on_confirm,
                cx,
            )
        });
        match question {
            Some(question) => {
                cx.emit(SettingsPageEvent::Confirm(question));
                false
            }
            None => {
                self.send_cloud_create(provider, machine, cx);
                true
            }
        }
    }

    /// Makes the machine through its provider's CLI, and saves it once it's made, so agentZ
    /// connects to it. Its row says it's being made meanwhile.
    fn send_cloud_create(
        &mut self,
        provider: Provider,
        machine: CreateMachine,
        cx: &mut Context<Self>,
    ) {
        self.cloud_errors.remove(&provider);
        let name = machine.name.clone();
        let request = Machines::local(cx)
            .read(cx)
            .request(Request::CreateCloudMachine { provider, machine });
        let app_settings = self.app_settings.clone();
        cx.spawn(async move |this, cx| {
            let created = match request.await {
                Ok(Response::CloudMachineCreated(created)) => Ok(created),
                Ok(_) => Err(anyhow!("its server didn't say which machine it made")),
                Err(error) => Err(error),
            };
            match created {
                // Saved even if Settings closed meanwhile.
                Ok(created) => app_settings.update(cx, |store, cx| {
                    store.update(
                        |settings| {
                            if settings.cloud_machine(provider, &created.id).is_none() {
                                settings.add_cloud_machine(
                                    created.name.clone(),
                                    CloudLink {
                                        provider,
                                        machine: created.id.clone(),
                                    },
                                );
                            }
                        },
                        cx,
                    )
                }),
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.cloud_errors
                            .insert(provider, format!("Couldn't make {name}: {error:#}").into());
                        cx.notify();
                    })
                    .ok();
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// One Remove… (topic 9 B): agentZ forgets the machine, and with the box ticked, its
    /// provider deletes it with its disk once its name is typed.
    pub(in super::super) fn confirm_remove_cloud_machine(
        &mut self,
        provider: Provider,
        profile: u64,
        label: SharedString,
        deletable: Option<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        let description = provider.description();
        let page = cx.weak_entity();
        let app_settings = self.app_settings.clone();
        cx.emit(SettingsPageEvent::Confirm(ConfirmRequest {
            icon: IconName::Trash,
            title: format!("Remove {label} from agentZ?").into(),
            message: format!(
                "agentZ stops connecting to it. It stays at {}, and you can add it back.",
                description.name
            )
            .into(),
            confirm_label: "Remove".into(),
            on_confirm: Rc::new(move |_, cx| {
                app_settings.update(cx, |store, cx| {
                    store.update(
                        |settings| settings.machines.retain(|saved| saved.id != profile),
                        cx,
                    )
                })
            }),
            checkbox: deletable.map(|(machine, name)| ConfirmCheckbox {
                label: format!("Also delete it at {}, with its disk", description.name).into(),
                type_to_confirm: Some(name.into()),
                on_confirm_ticked: Rc::new(move |cx| {
                    page.update(cx, |page, cx| {
                        page.send_cloud_change(provider, machine.clone(), Lifecycle::Delete, cx)
                    })
                    .log_err();
                }),
            }),
            is_charge: false,
        }));
    }

    pub(super) fn set_asks_before_charging(
        &mut self,
        provider: Provider,
        account: &str,
        asks: bool,
        cx: &mut Context<Self>,
    ) {
        self.app_settings.update(cx, |store, cx| {
            store.update(
                |settings| settings.set_asks_before_charging(provider, account, asks),
                cx,
            )
        });
    }
}
