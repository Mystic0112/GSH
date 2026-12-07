//! Rail de projetos/workspaces à esquerda (`projects_rail.dart` do Flutter).

use gsh_core::workspace::{Realm, Workspace, WorkspaceKind, WorkspaceList};
use iced::widget::{button, column, container, row, scrollable, text, tooltip, Space};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length, Padding, Theme};

use crate::{glass, labels, material, panel_widgets, theme};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceMenuAction {
    Configure,
    CopyId,
    Close,
    Toggle,
    Dismiss,
    MoveTo(String),
}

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

/// Ações do menu do "+" do cabeçalho (`newWorkspaceMenu` do Flutter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewWorkspaceMenuAction {
    Toggle,
    Dismiss,
    Local,
    Remote,
}

/// Estado visual do botão de manter acordado no rodapé do rail.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeepAwakeStatus {
    pub active: bool,
    pub on_battery: bool,
}

pub fn keep_awake_tooltip(status: KeepAwakeStatus) -> &'static str {
    match (status.active, status.on_battery) {
        (false, _) => concat!(
            "Manter este computador acordado para acesso remoto. Desliga sozinho quando o GSH Desktop reinicia.\n",
            "Fechar a tampa do notebook continua colocando-o para dormir."
        ),
        (true, false) => concat!(
            "Mantendo este computador acordado para acesso remoto. Clique para deixá-lo dormir de novo.\n",
            "Fechar a tampa do notebook continua colocando-o para dormir."
        ),
        (true, true) => concat!(
            "Mantendo este computador acordado para acesso remoto. Clique para deixá-lo dormir de novo.\n",
            "Acordado na bateria. Isso consome a bateria.\n",
            "Fechar a tampa do notebook continua colocando-o para dormir."
        ),
    }
}

/// Lista inicial de workspaces do shell: apenas o workspace de sistema "GSH Desktop"
/// (terminal-only, sem pasta e sem workspaces de exemplo, espelhando o Flutter).
pub fn default_workspace_list() -> WorkspaceList {
    WorkspaceList::new(vec![Workspace::system("gsh", labels::WORKSPACE_GSH, None)])
}

/// Estado visual e callbacks do rodapé/avisos do rail lateral.
pub struct RailActions<'a, M> {
    pub show_gsh: bool,
    pub keep_awake: KeepAwakeStatus,
    pub update_version: Option<&'a str>,
    pub new_workspace_menu_open: bool,
    pub on_new_workspace_menu: fn(NewWorkspaceMenuAction) -> M,
    pub on_toggle_keep_awake: M,
    pub on_download_update: M,
    pub on_dismiss_update: M,
    pub on_settings: M,
    pub workspace_menu_open: Option<usize>,
    pub on_workspace_menu: fn(usize, WorkspaceMenuAction) -> M,
    pub realm_menu_open: bool,
    pub realm_manager_open: bool,
    pub realm_editor_open: bool,
    pub realm_name: &'a str,
    pub realm_is_rename: bool,
    pub realm_name_error: bool,
    pub pending_realm_delete: Option<&'a str>,
    pub on_realm_action: fn(RealmAction) -> M,
}

/// Renderiza o rail lateral de workspaces com o botão "+" de abrir projeto.
pub fn view<'a, M: Clone + 'a>(
    workspaces: &'a WorkspaceList,
    on_select: impl Fn(usize) -> M,
    actions: RailActions<'a, M>,
) -> Element<'a, M> {
    let RailActions {
        show_gsh,
        keep_awake,
        update_version,
        new_workspace_menu_open,
        on_new_workspace_menu,
        on_toggle_keep_awake,
        on_download_update,
        on_dismiss_update,
        on_settings,
        workspace_menu_open,
        on_workspace_menu,
        realm_menu_open,
        realm_manager_open,
        realm_editor_open,
        realm_name,
        realm_is_rename,
        realm_name_error,
        pending_realm_delete,
        on_realm_action,
    } = actions;
    let header = container(
        row![
            text(labels::ICON_LAYERS)
                .font(theme::FONT_ICON)
                .size(theme::SIZE_ICON)
                .color(theme::palette().text2),
            Space::new().width(9.0),
            text(labels::WORKSPACES_HEADER)
                .font(theme::font_title())
                .size(theme::SIZE_TITLE)
                .color(theme::palette().text),
            Space::new().width(Fill),
            new_workspace_button(new_workspace_menu_open, on_new_workspace_menu),
        ]
        .align_y(Alignment::Center),
    )
    .padding(Padding {
        top: 16.0,
        right: 12.0,
        bottom: 12.0,
        left: 16.0,
    });

    let selected_idx = workspaces.selected_index();
    let gsh_slot = show_gsh
        .then(|| {
            workspaces
                .items()
                .iter()
                .enumerate()
                .find(|(_, ws)| ws.kind == WorkspaceKind::SystemTerminal)
                .map(|(idx, _)| gsh_slot_view(idx == selected_idx, on_select(idx)))
        })
        .flatten();

    let mut projects = workspaces
        .visible_indices()
        .into_iter()
        .filter_map(|idx| {
            workspaces
                .items()
                .get(idx)
                .map(|workspace| (idx, workspace))
        })
        .filter(|(_, workspace)| workspace.kind != WorkspaceKind::SystemTerminal)
        .peekable();
    let projects_area: Element<'a, M> = if projects.peek().is_none() {
        empty_rail()
    } else {
        let mut list = column![].spacing(2.0).padding([0, 8]);
        for (idx, workspace) in projects {
            list = list.push(workspace_row(
                workspace,
                workspaces.realms(),
                idx == selected_idx,
                on_select(idx),
                workspace_menu_open == Some(idx),
                idx,
                on_workspace_menu,
            ));
        }
        scrollable(column![list]).width(Fill).height(Fill).into()
    };

    let bolt_color = if !keep_awake.active {
        theme::palette().text3
    } else if keep_awake.on_battery {
        theme::palette().warn
    } else {
        theme::palette().accent
    };
    let bolt_tip = keep_awake_tooltip(keep_awake);
    let keep_awake_btn = tooltip(
        footer_icon_button_colored(labels::ICON_BOLT, bolt_color, on_toggle_keep_awake),
        crate::pane_chrome::tip_bubble(bolt_tip),
        tooltip::Position::Top,
    );
    let settings_btn = tooltip(
        footer_icon_button(labels::ICON_SETTINGS, on_settings),
        crate::pane_chrome::tip_bubble(labels::RAIL_SETTINGS_TOOLTIP),
        tooltip::Position::Top,
    );
    let footer = container(
        row![
            realm_selector(
                workspaces,
                RealmSelectorState {
                    open: realm_menu_open,
                    manager: realm_manager_open,
                    editor: realm_editor_open,
                    name: realm_name,
                    is_rename: realm_is_rename,
                    name_error: realm_name_error,
                    pending_delete: pending_realm_delete,
                },
                on_realm_action
            ),
            Space::new().width(Fill),
            keep_awake_btn,
            settings_btn,
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .height(Length::Fixed(theme::FOOTER_HEIGHT))
    .center_y(Length::Fixed(theme::FOOTER_HEIGHT))
    .padding([0, 12]);

    let mut main_col = column![header];
    if let Some(slot) = gsh_slot {
        main_col = main_col.push(slot);
    }
    main_col = main_col.push(projects_area);
    if let Some(version) = update_version {
        main_col = main_col.push(update_card(version, on_download_update, on_dismiss_update));
    }
    main_col = main_col
        .push(if material::active() == material::Material::Glass {
            glass::glass_hairline_h()
        } else {
            panel_widgets::hairline_h()
        })
        .push(footer);

    let is_glass = material::active() == material::Material::Glass;
    let body = container(main_col)
        .width(Length::Fixed(theme::RAIL_WIDTH - 1.0))
        .height(Fill)
        .style(move |_: &Theme| {
            if is_glass {
                container::Style::default()
            } else {
                container::Style {
                    background: Some(Background::Color(theme::palette().bg)),
                    ..Default::default()
                }
            }
        });

    if is_glass {
        container(glass::glass_panel(
            container(body).width(Fill).height(Fill).into(),
            glass::GlassLevel::E2,
            crate::tokens::Radius::Px16,
        ))
        .padding(crate::tokens::Space::S2.px())
        .width(Length::Fixed(theme::RAIL_WIDTH))
        .height(Fill)
        .into()
    } else {
        row![body, panel_widgets::hairline_v()]
            .width(Length::Fixed(theme::RAIL_WIDTH))
            .height(Fill)
            .into()
    }
}

/// Slot fixo do workspace de sistema "GSH Desktop" (`_GshSlot` em `projects_rail.dart`).
fn gsh_slot_view<'a, M: Clone + 'a>(selected: bool, on_press: M) -> Element<'a, M> {
    let icon_box = container(
        text(labels::ICON_TERMINAL)
            .font(theme::FONT_ICON)
            .size(crate::tokens::TypeRole::Px17.size())
            .color(theme::palette().text2),
    )
    .width(Length::Fixed(theme::WORKSPACE_AVATAR_SIZE))
    .height(Length::Fixed(theme::WORKSPACE_AVATAR_SIZE))
    .center_x(Length::Fixed(theme::WORKSPACE_AVATAR_SIZE))
    .center_y(Length::Fixed(theme::WORKSPACE_AVATAR_SIZE))
    .style(|_: &Theme| container::Style {
        background: Some(Background::Color(theme::palette().panel)),
        border: Border {
            color: theme::palette().border,
            width: 1.0,
            radius: crate::tokens::Radius::Px7.px().into(),
        },
        ..Default::default()
    });

    let slot = button(
        row![
            icon_box,
            text(labels::WORKSPACE_GSH)
                .font(if selected {
                    theme::font_body_medium()
                } else {
                    theme::font_body()
                })
                .size(theme::SIZE_RAIL_ITEM)
                .color(theme::palette().text),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding(Padding {
        top: 7.0,
        right: 9.0,
        bottom: 7.0,
        left: 9.0,
    })
    .on_press(on_press)
    .style(move |_: &Theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = if selected {
            Some(Background::Color(theme::palette().panel2))
        } else if hovered {
            Some(Background::Color(theme::palette().panel3))
        } else {
            None
        };
        button::Style {
            background: bg,
            text_color: theme::palette().text,
            border: Border {
                radius: crate::tokens::Radius::Px7.px().into(),
                ..Default::default()
            },
            ..Default::default()
        }
    });

    container(slot)
        .padding(Padding {
            top: 0.0,
            right: 8.0,
            bottom: 4.0,
            left: 8.0,
        })
        .width(Fill)
        .into()
}

/// Estado vazio da lista de workspaces (`_EmptyRail` em `projects_rail.dart`).
fn empty_rail<'a, M: 'a>() -> Element<'a, M> {
    container(
        text(labels::RAIL_NO_WORKSPACES)
            .font(theme::font_body())
            .size(theme::SIZE_LABEL)
            .color(theme::palette().text3)
            .align_x(iced::alignment::Horizontal::Center),
    )
    .padding(16)
    .width(Fill)
    .height(Fill)
    .center_x(Fill)
    .center_y(Fill)
    .into()
}

fn workspace_row<'a, M: Clone + 'a>(
    item: &'a Workspace,
    realms: &'a [Realm],
    selected: bool,
    on_press: M,
    menu_open: bool,
    index: usize,
    on_menu: fn(usize, WorkspaceMenuAction) -> M,
) -> Element<'a, M> {
    let avatar_color = item.color.map_or(theme::palette().panel, |value| {
        iced::Color::from_rgba8(
            (value >> 16) as u8,
            (value >> 8) as u8,
            value as u8,
            ((value >> 24) as u8) as f32 / 255.0,
        )
    });
    let avatar_text_color = item
        .color
        .map_or(theme::palette().text, |_| theme::on_color(avatar_color));
    let avatar_content: Element<'a, M> =
        match item.image_path.as_ref().filter(|path| path.is_file()) {
            Some(path) => iced::widget::image(iced::widget::image::Handle::from_path(path))
                .width(Length::Fixed(theme::WORKSPACE_AVATAR_SIZE))
                .height(Length::Fixed(theme::WORKSPACE_AVATAR_SIZE))
                .into(),
            None => text(item.initial())
                .font(theme::font_title())
                .size(theme::WORKSPACE_AVATAR_SIZE * theme::WORKSPACE_AVATAR_INITIAL_SCALE)
                .color(avatar_text_color)
                .into(),
        };
    let avatar = container(avatar_content)
        .width(Length::Fixed(theme::WORKSPACE_AVATAR_SIZE))
        .height(Length::Fixed(theme::WORKSPACE_AVATAR_SIZE))
        .center_x(Length::Fixed(theme::WORKSPACE_AVATAR_SIZE))
        .center_y(Length::Fixed(theme::WORKSPACE_AVATAR_SIZE))
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(avatar_color)),
            border: Border {
                radius: crate::tokens::Radius::Px7.px().into(),
                ..Default::default()
            },
            ..Default::default()
        });

    let mut details = column![text(&item.name)
        .font(if selected {
            theme::font_body_medium()
        } else {
            theme::font_body()
        })
        .size(theme::SIZE_RAIL_ITEM)
        .color(theme::palette().text),]
    .spacing(4);

    if let Some(branch) = &item.git_branch {
        let branch_badge = container(
            row![
                text(labels::ICON_GIT_BRANCH)
                    .font(theme::FONT_ICON)
                    .size(theme::GIT_BADGE_ICON_SIZE)
                    .color(theme::palette().text3),
                text(branch)
                    .font(theme::FONT_MONO)
                    .size(theme::SIZE_BADGE)
                    .color(theme::palette().text3)
            ]
            .spacing(theme::GIT_BADGE_ICON_GAP)
            .align_y(Alignment::Center),
        )
        .padding(Padding {
            top: 1.0,
            right: 5.0,
            bottom: 1.0,
            left: 4.0,
        })
        .style(|_: &Theme| container::Style {
            background: Some(Background::Color(theme::palette().panel3)),
            border: Border {
                radius: crate::tokens::Radius::Px4.px().into(),
                ..Default::default()
            },
            ..Default::default()
        });
        details = details.push(branch_badge);
    }

    if item.kind == WorkspaceKind::RemoteProject {
        details = details.push(
            container(
                text(labels::REMOTE_WORKSPACE_BADGE)
                    .font(theme::FONT_MONO)
                    .size(crate::tokens::TypeRole::Px9.size())
                    .color(theme::palette().accent),
            )
            .padding([1, 5])
            .style(|_: &Theme| container::Style {
                background: Some(Background::Color(theme::palette().accent_soft)),
                border: Border {
                    radius: crate::tokens::Radius::Px4.px().into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
        );
    }

    let select = button(
        row![avatar, container(details).width(Fill)]
            .spacing(10)
            .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding(Padding {
        top: 7.0,
        right: 5.0,
        bottom: 7.0,
        left: 9.0,
    })
    .on_press(on_press)
    .style(move |_: &Theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = if selected {
            Some(Background::Color(theme::palette().panel2))
        } else if hovered {
            Some(Background::Color(theme::palette().panel3))
        } else {
            None
        };
        button::Style {
            background: bg,
            text_color: theme::palette().text,
            border: Border {
                radius: crate::tokens::Radius::Px7.px().into(),
                ..Default::default()
            },
            ..Default::default()
        }
    });
    let trigger: Element<'a, M> = if item.kind != WorkspaceKind::SystemTerminal {
        button(
            text("⋮")
                .size(crate::tokens::TypeRole::Px18.size())
                .color(theme::palette().text3),
        )
        .padding([4, 8])
        .on_press(on_menu(index, WorkspaceMenuAction::Toggle))
        .style(|_: &Theme, _| button::Style {
            background: None,
            text_color: theme::palette().text,
            ..Default::default()
        })
        .into()
    } else {
        Space::new().width(0).into()
    };
    let base = iced::widget::mouse_area(row![select, trigger].align_y(Alignment::Center))
        .on_right_press(on_menu(index, WorkspaceMenuAction::Toggle));
    let menu = (menu_open && item.kind != WorkspaceKind::SystemTerminal).then(|| {
        let mut items = Vec::new();
        if item.kind == WorkspaceKind::Project {
            items.push(crate::app_menu::Item::Entry(crate::app_menu::Entry::new(
                labels::WORKSPACE_MENU_CONFIGURE,
                on_menu(index, WorkspaceMenuAction::Configure),
            )));
        }
        items.push(crate::app_menu::Item::Entry(crate::app_menu::Entry::new(
            labels::WORKSPACE_MENU_COPY_ID,
            on_menu(index, WorkspaceMenuAction::CopyId),
        )));
        let other_realms = realms
            .iter()
            .filter(|realm| realm.id != item.realm_id)
            .collect::<Vec<_>>();
        if !other_realms.is_empty() {
            items.push(crate::app_menu::Item::Divider);
        }
        for realm in other_realms {
            items.push(crate::app_menu::Item::Entry(crate::app_menu::Entry::new(
                format!("{} {}", labels::realm_text("Mover para"), realm.name),
                on_menu(index, WorkspaceMenuAction::MoveTo(realm.id.clone())),
            )));
        }
        items.push(crate::app_menu::Item::Divider);
        items.push(crate::app_menu::Item::Entry(
            crate::app_menu::Entry::new(
                labels::WORKSPACE_CLOSE_CONFIRM,
                on_menu(index, WorkspaceMenuAction::Close),
            )
            .danger(),
        ));
        crate::app_menu::menu(items, 190.0)
    });
    crate::anchored::Anchored::new(base, menu, on_menu(index, WorkspaceMenuAction::Dismiss))
        .side()
        .on_escape(on_menu(index, WorkspaceMenuAction::Dismiss))
        .into()
}

struct RealmSelectorState<'a> {
    open: bool,
    manager: bool,
    editor: bool,
    name: &'a str,
    is_rename: bool,
    name_error: bool,
    pending_delete: Option<&'a str>,
}

fn realm_selector<'a, M: Clone + 'a>(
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
                crate::app_menu::Item::Entry(
                    crate::app_menu::Entry::new(
                        realm.name.clone(),
                        action(RealmAction::Switch(realm.id.clone())),
                    )
                    .leading(crate::app_menu::Leading::Glyph(labels::ICON_PUBLIC))
                    .selected(realm.id == list.active_realm_id()),
                )
            })
            .collect::<Vec<_>>();
        items.push(crate::app_menu::Item::Divider);
        items.push(crate::app_menu::Item::Entry(
            crate::app_menu::Entry::new(
                labels::realm_text("Novo realm…"),
                action(RealmAction::New),
            )
            .leading(crate::app_menu::Leading::Glyph(labels::ICON_PLUS)),
        ));
        items.push(crate::app_menu::Item::Entry(crate::app_menu::Entry::new(
            labels::realm_text("Gerenciar realms…"),
            action(RealmAction::Manage),
        )));
        crate::app_menu::menu(items, 180.0)
    });
    let popup: Option<Element<'a, M>> = if editor {
        Some(
            container(
                column![
                    text(labels::realm_text(if is_rename {
                        "Renomear realm"
                    } else {
                        "Novo realm"
                    })),
                    iced::widget::text_input(labels::realm_name_placeholder(), name)
                        .on_input(move |value| action(RealmAction::Input(value))),
                    name_error.then(|| text(labels::realm_text(
                        "Já existe um realm com esse nome."
                    ))
                    .size(theme::SIZE_LABEL)),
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
            )
            .padding(10)
            .style(|_: &Theme| container::Style {
                background: Some(Background::Color(theme::palette().panel)),
                border: Border {
                    color: theme::palette().border,
                    width: 1.0,
                    radius: crate::tokens::Radius::Px7.px().into(),
                },
                ..Default::default()
            })
            .into(),
        )
    } else if manager && pending_delete.is_some() {
        let realm = list
            .realms()
            .iter()
            .find(|realm| Some(realm.id.as_str()) == pending_delete);
        let prompt = realm.map_or_else(String::new, |realm| {
            labels::realm_delete_message(&realm.name, list.workspace_count_in_realm(&realm.id))
        });
        Some(
            container(
                column![
                    text(labels::realm_text("Excluir realm")),
                    text(prompt).size(theme::SIZE_LABEL),
                    button(text(labels::realm_text("Excluir")))
                        .on_press(action(RealmAction::ConfirmDelete)),
                    button(text(labels::realm_text("Cancelar")))
                        .on_press(action(RealmAction::CancelDelete)),
                ]
                .spacing(8),
            )
            .padding(10)
            .style(|_: &Theme| container::Style {
                background: Some(Background::Color(theme::palette().panel)),
                border: Border {
                    color: theme::palette().border,
                    width: 1.0,
                    radius: crate::tokens::Radius::Px7.px().into(),
                },
                ..Default::default()
            })
            .into(),
        )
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
            if realm.id != "default" {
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
        Some(
            container(rows)
                .padding(10)
                .style(|_: &Theme| container::Style {
                    background: Some(Background::Color(theme::palette().panel)),
                    border: Border {
                        color: theme::palette().border,
                        width: 1.0,
                        radius: crate::tokens::Radius::Px7.px().into(),
                    },
                    ..Default::default()
                })
                .into(),
        )
    } else {
        menu
    };
    let popup = popup.map(|element| {
        glass::glass_popup(element, glass::GlassLevel::E2, crate::tokens::Radius::Px7)
    });
    crate::anchored::Anchored::new(trigger, popup, action(RealmAction::Dismiss))
        .on_escape(action(RealmAction::Dismiss))
        .into()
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

/// "+" do cabeçalho: abre o menu Local/Remoto ancorado no botão.
fn new_workspace_button<'a, M: Clone + 'a>(
    open: bool,
    on_menu: fn(NewWorkspaceMenuAction) -> M,
) -> Element<'a, M> {
    let base = footer_icon_button(labels::ICON_PLUS, on_menu(NewWorkspaceMenuAction::Toggle));
    let menu = open.then(|| {
        crate::app_menu::menu(
            vec![
                crate::app_menu::Item::Entry(
                    crate::app_menu::Entry::new(
                        labels::NEW_WORKSPACE_LOCAL,
                        on_menu(NewWorkspaceMenuAction::Local),
                    )
                    .leading(crate::app_menu::Leading::Glyph(labels::ICON_FOLDER)),
                ),
                crate::app_menu::Item::Entry(
                    crate::app_menu::Entry::new(
                        labels::NEW_WORKSPACE_REMOTE,
                        on_menu(NewWorkspaceMenuAction::Remote),
                    )
                    .leading(crate::app_menu::Leading::Glyph(labels::ICON_CLOUD)),
                ),
            ],
            140.0,
        )
    });
    tooltip(
        crate::anchored::Anchored::new(base, menu, on_menu(NewWorkspaceMenuAction::Dismiss))
            .on_escape(on_menu(NewWorkspaceMenuAction::Dismiss)),
        crate::pane_chrome::tip_bubble(labels::NEW_WORKSPACE_TOOLTIP),
        tooltip::Position::Bottom,
    )
    .into()
}

/// Botão pequeno do rodapé (`_SmallIcon` de `projects_rail.dart`): 26×26,
/// ícone 16 em `text3`, raio 5, hover `panel3`.
fn footer_icon_button<'a, M: Clone + 'a>(glyph: &'static str, on_press: M) -> Element<'a, M> {
    footer_icon_button_colored(glyph, theme::palette().text3, on_press)
}

fn footer_icon_button_colored<'a, M: Clone + 'a>(
    glyph: &'static str,
    color: Color,
    on_press: M,
) -> Element<'a, M> {
    button(
        container(
            text(glyph)
                .font(theme::FONT_ICON)
                .size(theme::SIZE_ICON)
                .color(color),
        )
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill),
    )
    .width(Length::Fixed(26.0))
    .height(Length::Fixed(26.0))
    .padding(0)
    .on_press(on_press)
    .style(move |_: &Theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let solid = button::Style {
            background: if hovered {
                Some(Background::Color(theme::palette().panel3))
            } else {
                None
            },
            text_color: color,
            border: Border {
                radius: crate::tokens::Radius::Px5.px().into(),
                ..Default::default()
            },
            ..Default::default()
        };
        glass::button_style(glass::GlassButton::Plain, status, solid)
    })
    .into()
}

fn update_card<'a, M: Clone + 'a>(
    version: &'a str,
    on_download: M,
    on_dismiss: M,
) -> Element<'a, M> {
    let subtitle = format!("v{version} — {}", labels::UPDATE_CARD_CLICK_TO_DOWNLOAD);
    let download_btn = button(
        column![
            text(labels::UPDATE_CARD_TITLE)
                .font(theme::font_body_semibold())
                .size(theme::SIZE_LABEL)
                .color(theme::palette().text),
            text(subtitle)
                .font(theme::font_body())
                .size(theme::SIZE_LABEL)
                .color(theme::palette().text3),
        ]
        .spacing(1.0)
        .width(Fill),
    )
    .width(Fill)
    .padding(0)
    .on_press(on_download)
    .style(|_: &Theme, _| button::Style {
        background: None,
        text_color: theme::palette().text,
        ..Default::default()
    });
    let dismiss_btn = tooltip(
        footer_icon_button(labels::ICON_CLOSE, on_dismiss),
        crate::pane_chrome::tip_bubble(labels::UPDATE_CARD_DISMISS_TOOLTIP),
        tooltip::Position::Top,
    );
    container(
        container(
            row![download_btn, dismiss_btn]
                .spacing(6.0)
                .align_y(Alignment::Center),
        )
        .padding([8, 10])
        .width(Fill)
        .style(|_: &Theme| container::Style {
            background: Some(Background::Color(theme::palette().panel2)),
            border: Border {
                color: theme::palette().accent,
                width: 1.0,
                radius: crate::tokens::Radius::Px7.px().into(),
            },
            ..Default::default()
        }),
    )
    .padding(Padding {
        top: 0.0,
        right: 12.0,
        bottom: 8.0,
        left: 12.0,
    })
    .width(Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_workspace_list_has_only_gsh_system_slot_without_fake_examples() {
        let mut list = default_workspace_list();
        assert_eq!(list.items().len(), 1);
        let gsh = list.active().expect("gsh system workspace");
        assert_eq!(gsh.id, "gsh");
        assert_eq!(gsh.name, labels::WORKSPACE_GSH);
        assert_eq!(gsh.kind, WorkspaceKind::SystemTerminal);
        assert!(gsh.path.is_none());
        assert!(gsh.git_branch.is_none());

        let idx = list.open_folder("/tmp/novo-projeto");
        assert_eq!(idx, 1);
        assert_eq!(list.active().map(|w| w.name.as_str()), Some("novo-projeto"));
    }

    #[test]
    fn empty_rail_shows_gsh_slot_and_flutter_empty_message() {
        let workspaces = default_workspace_list();
        let view = view(
            &workspaces,
            |_| (),
            RailActions {
                show_gsh: true,
                keep_awake: KeepAwakeStatus::default(),
                update_version: None,
                new_workspace_menu_open: false,
                on_new_workspace_menu: |_| (),
                on_toggle_keep_awake: (),
                on_download_update: (),
                on_dismiss_update: (),
                on_settings: (),
                workspace_menu_open: None,
                on_workspace_menu: |_, _| (),
                realm_menu_open: false,
                realm_manager_open: false,
                realm_editor_open: false,
                realm_name: "",
                realm_is_rename: false,
                realm_name_error: false,
                pending_realm_delete: None,
                on_realm_action: |_| (),
            },
        );
        let mut ui = iced_test::simulator(view);
        assert!(ui.find(labels::WORKSPACE_GSH).is_ok());
        assert!(ui.find(labels::RAIL_NO_WORKSPACES).is_ok());
        assert!(ui.find("Projeto de exemplo").is_err());
    }

    #[test]
    fn realm_dropdown_has_only_single_realm_choices_and_flutter_actions() {
        let mut workspaces = default_workspace_list();
        assert!(workspaces.create_realm("work".into(), "Work".into()));
        let view = view(
            &workspaces,
            |_| (),
            RailActions {
                show_gsh: true,
                keep_awake: KeepAwakeStatus::default(),
                update_version: None,
                new_workspace_menu_open: false,
                on_new_workspace_menu: |_| (),
                on_toggle_keep_awake: (),
                on_download_update: (),
                on_dismiss_update: (),
                on_settings: (),
                workspace_menu_open: None,
                on_workspace_menu: |_, _| (),
                realm_menu_open: true,
                realm_manager_open: false,
                realm_editor_open: false,
                realm_name: "",
                realm_is_rename: false,
                realm_name_error: false,
                pending_realm_delete: None,
                on_realm_action: |_| (),
            },
        );
        let mut ui = iced_test::simulator(view);
        assert!(ui.find("Default").is_ok());
        assert!(ui.find("Work").is_ok());
        assert!(ui.find("Novo realm…").is_ok());
        assert!(ui.find("Gerenciar realms…").is_ok());
    }

    #[test]
    fn keep_awake_tooltip_includes_battery_warning_only_when_active_on_battery() {
        let off = keep_awake_tooltip(KeepAwakeStatus {
            active: false,
            on_battery: true,
        });
        assert!(off.contains(labels::RAIL_KEEP_AWAKE_OFF));
        assert!(!off.contains(labels::RAIL_KEEP_AWAKE_BATTERY));
        assert!(off.contains(labels::RAIL_KEEP_AWAKE_LID));

        let on_ac = keep_awake_tooltip(KeepAwakeStatus {
            active: true,
            on_battery: false,
        });
        assert!(on_ac.contains(labels::RAIL_KEEP_AWAKE_ON));
        assert!(!on_ac.contains(labels::RAIL_KEEP_AWAKE_BATTERY));

        let on_bat = keep_awake_tooltip(KeepAwakeStatus {
            active: true,
            on_battery: true,
        });
        assert!(on_bat.contains(labels::RAIL_KEEP_AWAKE_ON));
        assert!(on_bat.contains(labels::RAIL_KEEP_AWAKE_BATTERY));
        assert!(on_bat.contains(labels::RAIL_KEEP_AWAKE_LID));
    }
}
