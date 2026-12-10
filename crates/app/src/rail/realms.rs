use gsh_core::workspace::{WorkspaceList, DEFAULT_REALM_ID};
use iced::widget::{button, column, container, row, text, Space};
use iced::{Alignment, Background, Border, Element, Fill, Length, Theme};

use crate::{app_menu, glass, labels, material, panel_widgets, theme};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RealmAction {
    Toggle,
    Dismiss,
    Switch(String),
    New,
    Manage,
    Input(String),
    Save,
    Cancel,
    Rename(String),
    Delete(String),
    ConfirmDelete,
    CancelDelete,
}

pub(super) struct RealmSelectorState<'a> {
    pub(super) open: bool,
    pub(super) manager: bool,
    pub(super) editor: bool,
    pub(super) name: &'a str,
    pub(super) is_rename: bool,
    pub(super) name_error: bool,
    pub(super) pending_delete: Option<&'a str>,
}

pub(super) fn realm_selector<'a, M: Clone + 'a>(
    list: &'a WorkspaceList,
    state: RealmSelectorState<'a>,
    action: fn(RealmAction) -> M,
) -> Element<'a, M> {
    let RealmSelectorState {
        open,
        manager,
        editor,
        name,
        is_rename,
        name_error,
        pending_delete,
    } = state;
    let active = list.active_realm();
    let active_name = active.map_or("Default", |realm| realm.name.as_str());
    let trigger = button(
        row![
            online_dot(),
            text(active_name)
                .font(theme::font_body())
                .size(theme::SIZE_LABEL)
                .color(theme::palette().text2),
            text(labels::ICON_EXPAND_MORE)
                .font(theme::FONT_ICON)
                .size(14.0)
                .color(theme::palette().text3),
        ]
        .spacing(6.0)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .height(Length::Fixed(26.0))
    .padding([0, 6])
    .on_press(action(RealmAction::Toggle))
    .style(|_: &Theme, status| {
        let solid = button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then_some(Background::Color(theme::palette().panel3)),
            border: Border {
                radius: theme::RADIUS_BUTTON.into(),
                ..Default::default()
            },
            ..Default::default()
        };
        glass::button_style(glass::GlassButton::Plain, status, solid)
    });
    let menu = open.then(|| {
        let mut items = list
            .realms()
            .iter()
            .map(|realm| {
                app_menu::Item::Entry(
                    app_menu::Entry::new(
                        realm.name.clone(),
                        action(RealmAction::Switch(realm.id.clone())),
                    )
                    .leading(app_menu::Leading::Glyph(labels::ICON_PUBLIC))
                    .selected(realm.id == list.active_realm_id()),
                )
            })
            .collect::<Vec<_>>();
        items.push(app_menu::Item::Divider);
        items.push(app_menu::Item::Entry(
            app_menu::Entry::new(labels::realm_text("Novo realm…"), action(RealmAction::New))
                .leading(app_menu::Leading::Glyph(labels::ICON_PLUS)),
        ));
        items.push(app_menu::Item::Entry(app_menu::Entry::new(
            labels::realm_text("Gerenciar realms…"),
            action(RealmAction::Manage),
        )));
        if material::active() == material::Material::Glass {
            glass::glass_popup(
                app_menu::menu_content(items, 180.0).into(),
                glass::GlassLevel::E2,
                crate::tokens::Radius::Px7,
            )
        } else {
            app_menu::menu(items, 180.0)
        }
    });
    let popup: Option<Element<'a, M>> = if editor {
        Some(realm_form(
            column![
                text(labels::realm_text(if is_rename {
                    "Renomear realm"
                } else {
                    "Novo realm"
                })),
                iced::widget::text_input(labels::realm_name_placeholder(), name)
                    .on_input(move |value| action(RealmAction::Input(value))),
                name_error.then(
                    || text(labels::realm_text("Já existe um realm com esse nome."))
                        .size(theme::SIZE_LABEL)
                ),
                row![
                    button(text(labels::realm_text(if is_rename {
                        "Renomear"
                    } else {
                        "Criar"
                    })))
                    .on_press(action(RealmAction::Save)),
                    button(text(labels::realm_text("Cancelar")))
                        .on_press(action(RealmAction::Cancel)),
                ]
                .spacing(6),
            ]
            .spacing(8),
        ))
    } else if manager && pending_delete.is_some() {
        let realm = list
            .realms()
            .iter()
            .find(|realm| Some(realm.id.as_str()) == pending_delete);
        let prompt = realm.map_or_else(String::new, |realm| {
            labels::realm_delete_message(&realm.name, list.workspace_count_in_realm(&realm.id))
        });
        Some(realm_form(
            column![
                text(labels::realm_text("Excluir realm")),
                text(prompt).size(theme::SIZE_LABEL),
                button(text(labels::realm_text("Excluir")))
                    .on_press(action(RealmAction::ConfirmDelete)),
                button(text(labels::realm_text("Cancelar")))
                    .on_press(action(RealmAction::CancelDelete)),
            ]
            .spacing(8),
        ))
    } else if manager {
        let mut rows = column![].spacing(5);
        rows = rows.push(text(labels::realm_text("Gerenciar realms")));
        for realm in list.realms() {
            let mut controls = row![
                text(realm.name.clone()).width(Fill),
                button(text(labels::realm_text("Renomear")))
                    .on_press(action(RealmAction::Rename(realm.id.clone())))
            ]
            .spacing(5);
            if realm.id != DEFAULT_REALM_ID {
                controls = controls.push(
                    button(text(labels::realm_text("Excluir")))
                        .on_press(action(RealmAction::Delete(realm.id.clone()))),
                );
            }
            rows = rows.push(controls.align_y(Alignment::Center));
        }
        rows = rows.push(panel_widgets::hairline_h());
        rows = rows.push(
            button(text(labels::realm_text("Novo realm…"))).on_press(action(RealmAction::New)),
        );
        rows = rows.push(
            button(text(labels::realm_text("Cancelar"))).on_press(action(RealmAction::Cancel)),
        );
        Some(realm_form(rows))
    } else {
        menu
    };
    crate::anchored::Anchored::new(trigger, popup, action(RealmAction::Dismiss))
        .on_escape(action(RealmAction::Dismiss))
        .into()
}

fn realm_form<'a, M: 'a>(content: iced::widget::Column<'a, M>) -> Element<'a, M> {
    let panel = container(content).padding(10);
    let radius = crate::tokens::Radius::Px7;
    if material::active() == material::Material::Glass {
        glass::glass_popup(panel.into(), glass::GlassLevel::E2, radius)
    } else {
        panel
            .style(move |_: &Theme| container::Style {
                background: Some(Background::Color(theme::palette().panel)),
                border: Border {
                    color: theme::palette().border,
                    width: 1.0,
                    radius: radius.px().into(),
                },
                ..Default::default()
            })
            .into()
    }
}

fn online_dot<'a, M: 'a>() -> Element<'a, M> {
    container(Space::new().width(7.0).height(7.0))
        .width(7.0)
        .height(7.0)
        .style(|_: &Theme| container::Style {
            background: Some(Background::Color(theme::palette().online)),
            border: Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            shadow: iced::Shadow {
                color: theme::palette().online.scale_alpha(0.48),
                offset: iced::Vector::ZERO,
                blur_radius: 5.0,
            },
            ..Default::default()
        })
        .into()
}
