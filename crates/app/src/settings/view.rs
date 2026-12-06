//! Interface da aba de configurações.
use super::{claude, Error, Message, Section, Settings};
use crate::scheduled_automations::{RunStatus, WEEKDAYS};
use crate::{labels, theme};
use gsh_config::schema::{AppFeature, AppThemeMode, HarnessKind, TranscriptWidth};
use iced::widget::{button, column, container, pick_list, row, text, text_editor, text_input};
use iced::{Alignment, Background, Border, Element, Fill, Theme};

pub(super) fn choice<M: Clone + 'static>(
    label: &'static str,
    selected: bool,
    message: M,
) -> Element<'static, M> {
    button(
        text(labels::settings_text(label))
            .font(if selected {
                theme::font_body_medium()
            } else {
                theme::font_body()
            })
            .size(theme::SETTINGS_SEGMENT_TEXT),
    )
    .padding([
        theme::SETTINGS_SEGMENT_VERTICAL,
        theme::SETTINGS_SEGMENT_HORIZONTAL,
    ])
    .on_press(message)
    .style(move |_, status| {
        let p = theme::palette();
        button::Style {
            background: if selected {
                Some(p.panel3.into())
            } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                Some(p.panel.into())
            } else {
                None
            },
            text_color: if selected { p.text } else { p.text2 },
            border: Border {
                color: p.border2,
                width: if selected { 1.0 } else { 0.0 },
                radius: crate::tokens::Radius::Px6.px().into(),
            },
            ..Default::default()
        }
    })
    .into()
}

fn theme_choices(selected: AppThemeMode) -> Element<'static, Message> {
    segmented(row![
        choice(
            labels::SETTINGS_LOCALE_SYSTEM,
            selected == AppThemeMode::System,
            Message::ThemeSelected(AppThemeMode::System)
        ),
        choice(
            labels::SETTINGS_LIGHT,
            selected == AppThemeMode::Light,
            Message::ThemeSelected(AppThemeMode::Light)
        ),
        choice(
            labels::SETTINGS_DARK,
            selected == AppThemeMode::Dark,
            Message::ThemeSelected(AppThemeMode::Dark)
        )
    ])
}

fn theme_picker(s: &Settings) -> Element<'static, Message> {
    let themes = crate::settings::claude::themes::load_themes(&s.claude.home);
    let choices = themes
        .iter()
        .map(|entry| {
            let duplicate_name = themes
                .iter()
                .filter(|other| other.name == entry.name)
                .count()
                > 1;
            let label = if duplicate_name {
                format!("{} · {}", entry.name, entry.id)
            } else {
                entry.name.clone()
            };
            (label, entry.id.clone())
        })
        .collect::<Vec<_>>();
    let selected = themes
        .iter()
        .find(|entry| entry.id == s.current.theme_id)
        .and_then(|selected| {
            choices
                .iter()
                .find(|(_, id)| id == &selected.id)
                .map(|(label, _)| label.clone())
        });
    let options = choices
        .iter()
        .map(|(label, _)| label.clone())
        .collect::<Vec<_>>();
    pick_list(options, selected, move |label| {
        choices
            .iter()
            .find(|(candidate, _)| candidate == &label)
            .map(|(_, id)| Message::Claude(claude::Message::SelectTheme(id.clone())))
            .unwrap_or(Message::Select(Section::Appearance))
    })
    .into()
}

fn theme_file_row(s: &Settings) -> Element<'static, Message> {
    let imported = !crate::settings::claude::themes::is_built_in_theme(&s.current.theme_id);
    let mut controls = row![
        button(text(labels::settings_text(labels::SETTINGS_THEME_IMPORT)))
            .padding([6, 10])
            .on_press(Message::Claude(claude::Message::ImportThemePick))
            .style(theme::ghost_button),
        button(text(labels::settings_text(labels::SETTINGS_THEME_EXPORT)))
            .padding([6, 10])
            .on_press_maybe(imported.then_some(Message::Claude(claude::Message::ExportThemePick)))
            .style(theme::ghost_button),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if imported {
        controls = controls.push(
            button(text(labels::settings_text(labels::SETTINGS_THEME_REMOVE)))
                .padding([6, 10])
                .on_press(Message::Claude(claude::Message::DeleteTheme(
                    s.current.theme_id.clone(),
                )))
                .style(theme::ghost_button),
        );
    }
    setting_row_desc(
        labels::SETTINGS_THEME_FILE,
        labels::SETTINGS_THEME_FILE_DESC,
        controls.into(),
    )
}

fn theme_preview() -> Element<'static, Message> {
    let p = theme::palette();
    let preview = container(
        column![
            text(labels::settings_text(labels::SETTINGS_THEME_PREVIEW_TEXT)).color(p.text),
            text(labels::settings_text(labels::SETTINGS_THEME_PREVIEW_CODE))
                .font(theme::FONT_MONO)
                .color(p.accent),
            container(
                text(labels::settings_text(
                    labels::SETTINGS_THEME_PREVIEW_TERMINAL
                ))
                .font(theme::FONT_MONO)
                .color(theme::terminal_fg())
            )
            .padding(10)
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(theme::terminal_bg().into()),
                border: Border {
                    radius: crate::tokens::Radius::Px7.px().into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
        ]
        .spacing(8),
    )
    .padding(12)
    .style(move |_| container::Style {
        background: Some(p.panel2.into()),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: crate::tokens::Radius::Px10.px().into(),
        },
        ..Default::default()
    });
    column![
        text(labels::settings_text(labels::SETTINGS_THEME_PREVIEW))
            .font(theme::font_body_semibold())
            .size(theme::SETTINGS_SECTION_TITLE_SIZE)
            .color(p.text2),
        preview,
    ]
    .spacing(8)
    .into()
}

fn diagnostics_view() -> Element<'static, Message> {
    let path = crate::diagnostics::current_file()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| labels::SETTINGS_DIAGNOSTICS_UNAVAILABLE.to_owned());
    let reveal_enabled = crate::diagnostics::directory().is_some();
    column![
        text(labels::settings_text(labels::SETTINGS_DIAGNOSTICS))
            .font(theme::font_body_semibold())
            .size(theme::SETTINGS_SECTION_TITLE_SIZE)
            .color(theme::palette().text),
        setting_row_desc_owned(
            labels::SETTINGS_DIAGNOSTICS_LOG,
            labels::settings_diagnostics_log_desc(&path, crate::diagnostics::RETENTION_DAYS),
            button(text(labels::settings_text(
                labels::SETTINGS_DIAGNOSTICS_REVEAL
            )))
            .padding([6, 10])
            .on_press_maybe(reveal_enabled.then_some(Message::RevealDiagnosticLog))
            .style(theme::ghost_button)
            .into(),
        ),
        setting_row_desc(
            labels::SETTINGS_DIAGNOSTICS_REPORT,
            labels::SETTINGS_DIAGNOSTICS_REPORT_DESC,
            button(text(labels::settings_text(
                labels::SETTINGS_DIAGNOSTICS_REPORT_BUTTON
            )))
            .padding([6, 10])
            .on_press(Message::ReportProblem)
            .style(theme::ghost_button)
            .into(),
        ),
    ]
    .spacing(theme::SETTINGS_SECTION_TITLE_GAP)
    .into()
}

pub(super) fn segmented<'a, M: 'a>(choices: iced::widget::Row<'a, M>) -> Element<'a, M> {
    container(choices)
        .padding(theme::SETTINGS_SEGMENT_PADDING)
        .style(|_| container::Style {
            background: Some(theme::palette().panel2.into()),
            border: Border {
                radius: crate::tokens::Radius::Px8.px().into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

/// `Switch` do shadcn (também usado nos diálogos de outras abas).
pub fn switch<M: Clone + 'static>(value: bool, message: M) -> Element<'static, M> {
    let p = theme::palette();
    let knob = container(
        iced::widget::Space::new()
            .width(theme::SETTINGS_SWITCH_KNOB)
            .height(theme::SETTINGS_SWITCH_KNOB),
    )
    .width(theme::SETTINGS_SWITCH_KNOB)
    .height(theme::SETTINGS_SWITCH_KNOB)
    .style(move |_| container::Style {
        background: Some(if value { p.bg } else { p.text2 }.into()),
        border: Border {
            radius: theme::SETTINGS_SWITCH_KNOB.into(),
            ..Default::default()
        },
        ..Default::default()
    });
    button(
        container(knob)
            .width(theme::SETTINGS_SWITCH_WIDTH)
            .height(theme::SETTINGS_SWITCH_HEIGHT)
            .align_x(if value {
                iced::alignment::Horizontal::Right
            } else {
                iced::alignment::Horizontal::Left
            })
            .align_y(iced::alignment::Vertical::Center)
            .padding(theme::SETTINGS_SWITCH_PADDING),
    )
    .width(theme::SETTINGS_SWITCH_WIDTH)
    .height(theme::SETTINGS_SWITCH_HEIGHT)
    .padding(0)
    .on_press(message)
    .style(move |_, status| button::Style {
        background: Some(
            if value {
                p.accent
            } else if matches!(status, button::Status::Hovered) {
                p.panel3
            } else {
                p.panel2
            }
            .into(),
        ),
        border: Border {
            color: p.border2,
            width: 1.0,
            radius: theme::SETTINGS_SWITCH_HEIGHT.into(),
        },
        ..Default::default()
    })
    .into()
}

pub fn view(s: &Settings) -> Element<'_, Message> {
    view_with_remote_status(s, &std::collections::BTreeMap::new())
}

pub fn view_with_remote_status<'a>(
    s: &'a Settings,
    remote_status: &std::collections::BTreeMap<String, bool>,
) -> Element<'a, Message> {
    let selected = s.theme_mode;
    let navigation = navigation(s);
    let content = match s.section {
        Section::General => column![
            text(labels::settings_text(labels::SETTINGS_GSH_DESKTOP))
                .font(theme::font_body_semibold())
                .size(theme::SETTINGS_SECTION_TITLE_SIZE)
                .color(theme::palette().text),
            setting_row_desc(
                labels::SETTINGS_SHOW_GSH,
                labels::SETTINGS_SHOW_GSH_DESC,
                switch(
                    s.current.show_gsh,
                    Message::ShowGshChanged(!s.current.show_gsh)
                )
            ),
            setting_row(
                labels::SETTINGS_EDITOR_ENGINE,
                pick_list(
                    labels::SETTINGS_EDITOR_ENGINES.as_slice(),
                    Some(
                        if s.current.editor.engine == gsh_config::schema::FileEditorEngine::Neovim {
                            labels::SETTINGS_EDITOR_ENGINE_NEOVIM
                        } else {
                            labels::SETTINGS_EDITOR_ENGINE_GSH
                        }
                    ),
                    |value| Message::EditorEngineChanged(
                        if value == labels::SETTINGS_EDITOR_ENGINE_NEOVIM {
                            gsh_config::schema::FileEditorEngine::Neovim
                        } else {
                            gsh_config::schema::FileEditorEngine::Gsh
                        }
                    ),
                )
                .into()
            ),
            setting_row_desc(
                labels::SETTINGS_UPDATE_FREQUENCY,
                labels::SETTINGS_UPDATE_FREQUENCY_DESC,
                pick_list(
                    labels::SETTINGS_UPDATE_FREQUENCIES.as_slice(),
                    Some(match s.current.update_check_frequency {
                        gsh_config::schema::UpdateCheckFrequency::Daily =>
                            labels::SETTINGS_UPDATE_DAILY,
                        gsh_config::schema::UpdateCheckFrequency::Weekly =>
                            labels::SETTINGS_UPDATE_WEEKLY,
                        gsh_config::schema::UpdateCheckFrequency::Monthly =>
                            labels::SETTINGS_UPDATE_MONTHLY,
                        gsh_config::schema::UpdateCheckFrequency::Never =>
                            labels::SETTINGS_UPDATE_NEVER,
                    }),
                    |value| Message::UpdateCheckChanged(match value {
                        labels::SETTINGS_UPDATE_WEEKLY =>
                            gsh_config::schema::UpdateCheckFrequency::Weekly,
                        labels::SETTINGS_UPDATE_MONTHLY =>
                            gsh_config::schema::UpdateCheckFrequency::Monthly,
                        labels::SETTINGS_UPDATE_NEVER =>
                            gsh_config::schema::UpdateCheckFrequency::Never,
                        _ => gsh_config::schema::UpdateCheckFrequency::Daily,
                    })
                )
                .into()
            ),
            setting_row(
                labels::SETTINGS_LOCALE,
                {
                    let system = labels::settings_text(labels::SETTINGS_LOCALE_SYSTEM);
                    let english = labels::settings_text(labels::SETTINGS_LOCALE_EN);
                    let spanish = labels::settings_text(labels::SETTINGS_LOCALE_ES);
                    let portuguese = labels::settings_text(labels::SETTINGS_LOCALE_PT);
                    let options = vec![
                        system.clone(),
                        english.clone(),
                        spanish.clone(),
                        portuguese.clone(),
                    ];
                    let selected = match s.locale.as_str() {
                        "en" => english.clone(),
                        "es" => spanish.clone(),
                        "pt-BR" => portuguese.clone(),
                        _ => system.clone(),
                    };
                    pick_list(options, Some(selected), move |value| {
                        Message::LocaleChanged(match value.as_str() {
                            value if value == english => String::from("en"),
                            value if value == spanish => String::from("es"),
                            value if value == portuguese => String::from("pt-BR"),
                            _ => String::new(),
                        })
                    })
                }
                .style(locale_style)
                .menu_style(|_| {
                    let p = theme::palette();
                    iced::widget::overlay::menu::Style {
                        text_color: p.text,
                        background: p.panel2.into(),
                        border: Border {
                            color: p.border2,
                            width: 1.0,
                            radius: crate::tokens::Radius::Px7.px().into(),
                        },
                        selected_text_color: p.text,
                        selected_background: p.panel3.into(),
                        shadow: Default::default(),
                    }
                })
                .into()
            ),
            diagnostics_view()
        ],
        Section::Appearance => column![
            text(labels::settings_text(labels::SETTINGS_APPEARANCE))
                .font(theme::font_title())
                .size(theme::SIZE_TITLE)
                .color(theme::palette().text),
            setting_row_desc(
                labels::SETTINGS_SWAP_PANELS,
                labels::SETTINGS_SWAP_PANELS_DESC,
                switch(
                    s.current.swap_side_panels,
                    Message::SwapSidePanelsChanged(!s.current.swap_side_panels)
                )
            ),
            setting_row_desc(
                labels::SETTINGS_THEME,
                labels::SETTINGS_THEME_DESC,
                theme_picker(s)
            ),
            setting_row_desc(
                labels::SETTINGS_THEME_MODE,
                labels::SETTINGS_THEME_MODE_DESC,
                theme_choices(selected)
            ),
            theme_file_row(s),
            theme_preview(),
            setting_row(
                labels::SETTINGS_INTERFACE_SIZE,
                stepper(
                    s.interface_size.clone(),
                    11,
                    22,
                    Message::InterfaceSizeStep(-1),
                    Message::InterfaceSizeStep(1)
                )
            ),
            setting_row_desc(
                labels::SETTINGS_INTERFACE_FONT,
                labels::SETTINGS_INTERFACE_FONT_DESC,
                crate::settings::claude::fonts::font_field(
                    s.current.interface_font.as_deref(),
                    labels::SETTINGS_INTERFACE_FONT_HINT,
                    crate::settings::claude::fonts::FontTarget::Interface,
                )
                .map(Message::Claude)
            ),
            setting_row_desc(
                labels::SETTINGS_CODE_FONT,
                labels::SETTINGS_CODE_FONT_DESC,
                crate::settings::claude::fonts::font_field(
                    s.current.code_font.as_deref(),
                    labels::SETTINGS_CODE_FONT_HINT,
                    crate::settings::claude::fonts::FontTarget::GshCode,
                )
                .map(Message::Claude)
            ),
            setting_row(
                labels::SETTINGS_CODE_SIZE,
                stepper(
                    s.current.code_size.to_string(),
                    9,
                    20,
                    Message::CodeSizeStep(-1),
                    Message::CodeSizeStep(1)
                )
            ),
            setting_row_desc(
                labels::SETTINGS_TERMINAL_FONT,
                labels::SETTINGS_TERMINAL_FONT_DESC,
                crate::settings::claude::fonts::font_field(
                    s.current.terminal_font.as_deref(),
                    labels::SETTINGS_TERMINAL_FONT_HINT,
                    crate::settings::claude::fonts::FontTarget::GshTerminal,
                )
                .map(Message::Claude)
            ),
            setting_row_desc(
                labels::SETTINGS_TERMINAL_SIZE,
                labels::SETTINGS_TERMINAL_SIZE_DESC,
                stepper(
                    s.current
                        .terminal_size
                        .unwrap_or(s.current.code_size)
                        .to_string(),
                    9,
                    24,
                    Message::TerminalSizeStep(-1),
                    Message::TerminalSizeStep(1)
                )
            ),
            setting_row_desc(
                labels::SETTINGS_TERMINAL_WEIGHT,
                labels::SETTINGS_TERMINAL_WEIGHT_DESC,
                pick_list(
                    labels::SETTINGS_TERMINAL_WEIGHTS.as_slice(),
                    Some(match s.current.terminal_font_weight {
                        gsh_config::schema::TerminalFontWeight::Auto =>
                            labels::SETTINGS_TERMINAL_WEIGHT_AUTO,
                        gsh_config::schema::TerminalFontWeight::Light =>
                            labels::SETTINGS_TERMINAL_WEIGHT_LIGHT,
                        gsh_config::schema::TerminalFontWeight::Normal =>
                            labels::SETTINGS_TERMINAL_WEIGHT_NORMAL,
                        gsh_config::schema::TerminalFontWeight::Medium =>
                            labels::SETTINGS_TERMINAL_WEIGHT_MEDIUM,
                        gsh_config::schema::TerminalFontWeight::SemiBold =>
                            labels::SETTINGS_TERMINAL_WEIGHT_SEMIBOLD,
                    }),
                    |value| Message::TerminalFontWeightChanged(match value {
                        labels::SETTINGS_TERMINAL_WEIGHT_LIGHT =>
                            gsh_config::schema::TerminalFontWeight::Light,
                        labels::SETTINGS_TERMINAL_WEIGHT_NORMAL =>
                            gsh_config::schema::TerminalFontWeight::Normal,
                        labels::SETTINGS_TERMINAL_WEIGHT_MEDIUM =>
                            gsh_config::schema::TerminalFontWeight::Medium,
                        labels::SETTINGS_TERMINAL_WEIGHT_SEMIBOLD =>
                            gsh_config::schema::TerminalFontWeight::SemiBold,
                        _ => gsh_config::schema::TerminalFontWeight::Auto,
                    })
                )
                .into()
            ),
            setting_row_desc(
                labels::SETTINGS_PIN_USER_MESSAGE,
                labels::SETTINGS_PIN_USER_MESSAGE_DESC,
                switch(
                    s.current.pin_user_message,
                    Message::PinUserMessageChanged(!s.current.pin_user_message)
                )
            ),
            text(labels::settings_text(labels::SETTINGS_ADVANCED))
                .font(theme::font_body_semibold())
                .size(theme::SIZE_SECTION_HEADER),
            setting_row(
                labels::SETTINGS_TRANSCRIPT_WIDTH,
                segmented(row![
                    choice(
                        labels::SETTINGS_WIDTH_NARROW,
                        s.transcript_width == TranscriptWidth::Narrow,
                        Message::TranscriptWidthChanged(TranscriptWidth::Narrow)
                    ),
                    choice(
                        labels::SETTINGS_WIDTH_MEDIUM,
                        s.transcript_width == TranscriptWidth::Medium,
                        Message::TranscriptWidthChanged(TranscriptWidth::Medium)
                    ),
                    choice(
                        labels::SETTINGS_WIDTH_WIDE,
                        s.transcript_width == TranscriptWidth::Wide,
                        Message::TranscriptWidthChanged(TranscriptWidth::Wide)
                    )
                ])
            ),
            setting_row_desc(
                labels::SETTINGS_REDUCED_MOTION,
                labels::SETTINGS_REDUCED_MOTION_DESC,
                switch(
                    s.current.island.reduced_motion,
                    Message::IslandReducedMotionChanged(!s.current.island.reduced_motion),
                )
            ),
            setting_row_desc(
                labels::SETTINGS_ISLAND_OVERLAY,
                labels::SETTINGS_ISLAND_OVERLAY_DESC,
                switch(
                    s.current.island.overlay,
                    Message::IslandOverlayChanged(!s.current.island.overlay),
                )
            ),
            setting_row(
                labels::SETTINGS_ISLAND_MONITOR,
                text_input(
                    labels::SETTINGS_ISLAND_MONITOR_HINT,
                    &s.island_monitor_input
                )
                .on_input(Message::IslandMonitorChanged)
                .style(input_style)
                .width(160)
                .into()
            ),
            setting_row(
                labels::SETTINGS_ISLAND_OFFSET,
                text_input(labels::SETTINGS_ISLAND_OFFSET_HINT, &s.island_offset_input)
                    .on_input(Message::IslandOffsetChanged)
                    .style(input_style)
                    .width(160)
                    .into()
            )
        ],
        Section::Terminal => column![
            text(labels::settings_text(labels::SETTINGS_TERMINAL))
                .font(theme::font_title())
                .size(theme::SIZE_TITLE)
                .color(theme::palette().text),
            text(labels::settings_text(labels::SETTINGS_TERMINAL_BEHAVIOR))
                .font(theme::font_body_semibold())
                .size(theme::SIZE_SECTION_HEADER),
            setting_row_desc(
                labels::SETTINGS_CLOSE_SHELL_EXIT,
                labels::SETTINGS_CLOSE_SHELL_EXIT_DESC,
                switch(
                    s.current.close_tab_on_shell_exit,
                    Message::CloseTabOnShellExitChanged(!s.current.close_tab_on_shell_exit)
                )
            ),
            text(labels::settings_text(labels::SETTINGS_TERMINAL_ADVANCED))
                .font(theme::font_body_semibold())
                .size(theme::SIZE_SECTION_HEADER),
            setting_row(
                labels::SETTINGS_SHELL,
                text_input(labels::SETTINGS_SHELL, &s.shell)
                    .on_input(Message::ShellChanged)
                    .style(input_style)
                    .width(240)
                    .into()
            ),
            setting_row(
                labels::SETTINGS_SCROLLBACK,
                text_input(labels::SETTINGS_SCROLLBACK, &s.scrollback)
                    .on_input(Message::ScrollbackChanged)
                    .style(input_style)
                    .width(240)
                    .into()
            ),
            setting_row(
                labels::SETTINGS_TERMINAL_SIZE,
                text_input(labels::SETTINGS_TERMINAL_SIZE, &s.terminal_size)
                    .on_input(Message::TerminalSizeChanged)
                    .style(input_style)
                    .width(240)
                    .into()
            ),
            text(labels::settings_text(labels::SETTINGS_TERMINAL_RESTART)),
        ],
        Section::Editor => column![
            text(labels::settings_text(labels::SETTINGS_EDITOR))
                .font(theme::font_title())
                .size(theme::SIZE_TITLE)
                .color(theme::palette().text),
            setting_row(
                labels::SETTINGS_TAB_SIZE,
                text_input(labels::SETTINGS_TAB_SIZE, &s.tab_size)
                    .on_input(Message::TabSizeChanged)
                    .style(input_style)
                    .width(240)
                    .into()
            ),
            setting_row(
                labels::SETTINGS_HIGHLIGHT,
                switch(s.highlight, Message::HighlightChanged(!s.highlight))
            ),
            setting_row(
                labels::SETTINGS_WRAP,
                switch(s.wrap, Message::WrapChanged(!s.wrap))
            )
        ],
        Section::Notifications => {
            column![
                text(labels::settings_text(labels::SETTINGS_NOTIFICATIONS))
                    .font(theme::font_title())
                    .size(theme::SIZE_TITLE)
                    .color(theme::palette().text),
                settings_section(
                    labels::SETTINGS_NOTIFICATIONS_SECTION,
                    settings_card(setting_row_desc(
                        labels::SETTINGS_NOTIFICATIONS_ENABLED,
                        labels::SETTINGS_NOTIFICATIONS_ENABLED_DESC,
                        switch(
                            s.notifications,
                            Message::NotificationsChanged(!s.notifications)
                        )
                    ))
                ),
                settings_section(
                    labels::SETTINGS_NOTIFICATIONS_SOUNDS,
                    settings_card(
                        column![
                            setting_row(
                                labels::SETTINGS_SOUND_VOLUME,
                                row![
                                    iced::widget::slider(
                                        0.0..=100.0,
                                        s.current.sound.volume.clamp(0.0, 100.0),
                                        Message::SoundVolumeChanged
                                    )
                                    .step(1.0)
                                    .width(220),
                                    text(format!("{}%", s.current.sound.volume.round()))
                                        .size(theme::SIZE_LABEL),
                                ]
                                .spacing(10)
                                .align_y(Alignment::Center)
                                .into()
                            ),
                            setting_row_desc(
                                labels::SETTINGS_SOUND_TURN_DONE,
                                labels::SETTINGS_SOUND_TURN_DONE_DESC,
                                sound_event_controls(
                                    s,
                                    gsh_config::schema::SoundEvent::TurnDone,
                                    Message::TurnDoneSoundChanged(!s.current.sound_enabled_for(
                                        gsh_config::schema::SoundEvent::TurnDone
                                    ))
                                )
                            ),
                            setting_row_desc(
                                labels::SETTINGS_SOUND_ACTION,
                                labels::SETTINGS_SOUND_ACTION_DESC,
                                sound_event_controls(
                                    s,
                                    gsh_config::schema::SoundEvent::ActionRequired,
                                    Message::PermissionSoundChanged(!s.permission_sound)
                                )
                            )
                        ]
                        .width(Fill)
                        .into()
                    )
                )
            ]
        }
        Section::Team => column![team_settings(s)],
        Section::LocalSend => column![super::localsend::view(&s.localsend)],
        Section::Automations => {
            let ws_placeholder = s
                .claude
                .workspace
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| labels::SETTINGS_ROUTINE_WORKSPACE_HINT.to_owned());
            let mut col = column![
                text(labels::settings_text(labels::SETTINGS_AUTOMATIONS))
                    .font(theme::font_title())
                    .size(theme::SIZE_TITLE)
                    .color(theme::palette().text),
                settings_card(
                    column![
                        text(labels::settings_text(labels::SETTINGS_AUTOMATION_SECTION))
                            .font(theme::font_body_semibold()),
                        automation_harness_row(s),
                        setting_row_desc(
                            labels::SETTINGS_AUTOMATION_MODEL,
                            automation_model_description(s),
                            automation_model_control(s),
                        ),
                        setting_row_desc(
                            labels::SETTINGS_AUTOMATION_GENERATE,
                            labels::SETTINGS_AUTOMATION_GENERATE_DESC,
                            text(labels::settings_text(labels::SETTINGS_AUTOMATION_GENERATE))
                                .into(),
                        ),
                    ]
                    .width(Fill)
                    .into()
                ),
                text(labels::settings_text(labels::SETTINGS_ROUTINES_TITLE))
                    .font(theme::font_title())
                    .size(theme::SIZE_SECTION_HEADER)
                    .color(theme::palette().text),
                text(labels::settings_text(labels::SETTINGS_ROUTINES_DESC))
                    .font(theme::font_body())
                    .size(theme::SIZE_LABEL)
                    .color(theme::palette().text3),
                row![
                    text_input(labels::SETTINGS_ROUTINE_NAME_HINT, &s.routine_name)
                        .on_input(Message::RoutineNameChanged)
                        .style(input_style)
                        .width(180),
                    text_input(labels::SETTINGS_ROUTINE_TIME_HINT, &s.routine_time)
                        .on_input(Message::RoutineTimeChanged)
                        .style(input_style)
                        .width(110),
                    pick_list(
                        &crate::scheduled_automations::ALLOWED_ROUTINE_HARNESSES[..],
                        Some(s.routine_harness.as_str()),
                        |val| Message::RoutineHarnessChanged(val.to_owned()),
                    ),
                ]
                .spacing(8),
                WEEKDAYS
                    .into_iter()
                    .zip(s.routine_weekdays)
                    .enumerate()
                    .fold(
                        row![text(labels::settings_text(
                            labels::SETTINGS_ROUTINE_WEEKDAYS
                        ))]
                        .spacing(4),
                        |days, (index, (day, selected))| {
                            days.push(choice(day, selected, Message::RoutineWeekdayToggled(index)))
                        }
                    ),
                text_input(&ws_placeholder, &s.routine_workspace)
                    .on_input(Message::RoutineWorkspaceChanged)
                    .style(input_style),
                row![
                    text_input(labels::SETTINGS_ROUTINE_PROMPT_HINT, &s.routine_prompt)
                        .on_input(Message::RoutinePromptChanged)
                        .on_submit(Message::RoutineAdd)
                        .style(input_style),
                    button(
                        text(labels::settings_text(labels::SETTINGS_ROUTINE_ADD))
                            .size(theme::SIZE_LABEL)
                    )
                    .padding([7, 12])
                    .on_press(Message::RoutineAdd)
                    .style(theme::ghost_button),
                ]
                .spacing(8),
            ]
            .spacing(10);
            if let Some(err) = &s.routine_error {
                col = col.push(
                    text(err)
                        .font(theme::font_body())
                        .size(theme::SIZE_LABEL)
                        .color(theme::palette().error),
                );
            }
            if s.routines.routines().is_empty() {
                col = col.push(
                    text(labels::settings_text(labels::SETTINGS_ROUTINES_EMPTY))
                        .font(theme::font_body())
                        .size(theme::SIZE_LABEL)
                        .color(theme::palette().text3),
                );
            } else {
                for routine in s.routines.routines() {
                    let last = routine
                        .last_run_date
                        .as_deref()
                        .unwrap_or("ainda não rodou");
                    let summary = format!(
                        "[{} · {}] {} · {} · {} (último disparo agendado: {last})\n{}",
                        routine.time_hhmm,
                        WEEKDAYS
                            .into_iter()
                            .zip(routine.weekdays)
                            .filter_map(|(day, selected)| selected.then_some(day))
                            .collect::<Vec<_>>()
                            .join(", "),
                        routine.name,
                        routine.harness,
                        routine.workspace,
                        routine.prompt
                    );
                    let id_toggle = routine.id.clone();
                    let id_run = routine.id.clone();
                    let id_rm = routine.id.clone();
                    col = col.push(
                        row![
                            text(summary)
                                .font(theme::font_body())
                                .size(theme::SIZE_LABEL)
                                .color(theme::palette().text)
                                .width(iced::Fill),
                            switch(
                                routine.enabled,
                                Message::RoutineToggle(id_toggle, !routine.enabled),
                            ),
                            button(
                                text(labels::settings_text(labels::SETTINGS_ROUTINE_RUN_NOW))
                                    .size(theme::SIZE_BADGE)
                            )
                            .padding([4, 8])
                            .on_press_maybe(
                                (!s.routines.is_running(&id_run))
                                    .then_some(Message::RoutineRunNow(id_run))
                            )
                            .style(theme::ghost_button),
                            button(
                                text(labels::settings_text(labels::SETTINGS_ROUTINE_REMOVE))
                                    .size(theme::SIZE_BADGE)
                            )
                            .padding([4, 8])
                            .on_press(Message::RoutineRemove(id_rm))
                            .style(theme::ghost_button),
                        ]
                        .spacing(8)
                        .align_y(iced::Alignment::Center),
                    );
                }
            }
            if !s.routines.runs().is_empty() {
                col = col.push(
                    text(labels::settings_text(labels::SETTINGS_ROUTINE_HISTORY))
                        .font(theme::font_body_semibold()),
                );
                for run in s.routines.runs().iter().rev() {
                    col = col.push(
                        row![
                            text(run.summary()).size(theme::SIZE_LABEL).width(Fill),
                            button(
                                text(labels::settings_text(labels::SETTINGS_ROUTINE_OPEN_LOG))
                                    .size(theme::SIZE_BADGE)
                            )
                            .padding([4, 8])
                            .on_press_maybe(
                                (run.status != RunStatus::Running)
                                    .then(|| Message::RoutineOpenLog(run.log()))
                            )
                            .style(theme::ghost_button),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    );
                }
            }
            col
        }
        Section::LanguageServers => column![language_settings(s)],
        Section::Features => {
            let features = [
                (
                    AppFeature::Chat,
                    labels::SETTINGS_FEATURE_CHAT,
                    labels::SETTINGS_FEATURE_CHAT_DESC,
                ),
                (
                    AppFeature::Farm,
                    labels::SETTINGS_FEATURE_FARM,
                    labels::SETTINGS_FEATURE_FARM_DESC,
                ),
                (
                    AppFeature::Harness,
                    labels::SETTINGS_FEATURE_HARNESS,
                    labels::SETTINGS_FEATURE_HARNESS_DESC,
                ),
                (
                    AppFeature::AgentGraph,
                    labels::SETTINGS_FEATURE_GRAPH,
                    labels::SETTINGS_FEATURE_GRAPH_DESC,
                ),
                (
                    AppFeature::Browser,
                    labels::SETTINGS_FEATURE_BROWSER,
                    labels::SETTINGS_FEATURE_BROWSER_DESC,
                ),
                (
                    AppFeature::AgentIsland,
                    labels::SETTINGS_FEATURE_ISLAND,
                    labels::SETTINGS_FEATURE_ISLAND_DESC,
                ),
            ];
            let mut rows = column![text(labels::settings_text(labels::SETTINGS_FEATURES))
                .font(theme::font_title())
                .size(theme::SIZE_TITLE)
                .color(theme::palette().text)];
            for (feature, label, description) in features {
                rows = rows.push(setting_row_desc(
                    label,
                    description,
                    switch(
                        s.current.shows_feature(feature),
                        Message::FeatureVisibilityChanged(
                            feature,
                            !s.current.shows_feature(feature),
                        ),
                    ),
                ));
                if feature == AppFeature::Farm && s.current.shows_feature(AppFeature::Farm) {
                    rows = rows.push(setting_row_desc(
                        labels::SETTINGS_FARM_SCENERY,
                        labels::SETTINGS_FARM_SCENERY_DESC,
                        segmented(row![
                            choice(
                                labels::SETTINGS_SCENERY_FARM,
                                s.current.farm.scenery == gsh_config::schema::FarmScenery::Farm,
                                Message::FarmSceneryChanged(gsh_config::schema::FarmScenery::Farm)
                            ),
                            choice(
                                labels::SETTINGS_SCENERY_OFFICE,
                                s.current.farm.scenery == gsh_config::schema::FarmScenery::Office,
                                Message::FarmSceneryChanged(
                                    gsh_config::schema::FarmScenery::Office
                                )
                            )
                        ]),
                    ));
                }
            }
            if s.current.shows_feature(AppFeature::Farm) {
                rows = rows.push(team_settings(s));
            }
            if s.current.shows_feature(AppFeature::AgentIsland) {
                rows = rows.push(setting_row_desc(
                    labels::SETTINGS_ISLAND_MEDIA,
                    labels::SETTINGS_ISLAND_MEDIA_DESC,
                    switch(
                        s.current.island.media,
                        Message::IslandMediaChanged(!s.current.island.media),
                    ),
                ));
                rows = rows.push(setting_row_desc(
                    labels::SETTINGS_ISLAND_ONLY_WHEN_ACTIVE,
                    labels::SETTINGS_ISLAND_ONLY_WHEN_ACTIVE_DESC,
                    switch(
                        s.current.island.only_when_active,
                        Message::IslandOnlyWhenActiveChanged(!s.current.island.only_when_active),
                    ),
                ));
            }
            rows
        }
        Section::Shortcuts => column![shortcuts_view(s)],
        Section::RemoteHosts => {
            let auth_key = labels::settings_text(labels::SETTINGS_REMOTE_HOST_KEY);
            let auth_password = labels::settings_text(labels::SETTINGS_REMOTE_HOST_PASSWORD);
            let auth_options = vec![auth_key.clone(), auth_password.clone()];
            let auth_selected = if s.remote_host_auth == gsh_config::schema::RemoteHostAuth::Key {
                auth_key.clone()
            } else {
                auth_password.clone()
            };
            let mut hosts = column![
                text(labels::settings_text(labels::SETTINGS_REMOTE_HOSTS))
                    .font(theme::font_title())
                    .size(theme::SIZE_TITLE),
                text(labels::settings_text(
                    labels::SETTINGS_REMOTE_HOST_HELP_TITLE
                ))
                .font(theme::font_body_semibold()),
                text(labels::settings_text(labels::SETTINGS_REMOTE_HOST_HELP))
                    .size(theme::SIZE_LABEL)
                    .color(theme::palette().text3),
                row![
                    text_input(labels::SETTINGS_REMOTE_HOST_NAME, &s.remote_host_name)
                        .on_input(Message::RemoteHostNameChanged)
                        .style(input_style)
                        .width(180),
                    text_input(labels::SETTINGS_REMOTE_HOST_TARGET, &s.remote_host_target)
                        .on_input(Message::RemoteHostTargetChanged)
                        .style(input_style)
                        .width(230),
                    text_input(labels::SETTINGS_REMOTE_HOST_PORT, &s.remote_host_port)
                        .on_input(Message::RemoteHostPortChanged)
                        .style(input_style)
                        .width(70),
                ]
                .spacing(8),
                setting_row(
                    labels::SETTINGS_REMOTE_HOST_AUTH,
                    pick_list(auth_options, Some(auth_selected), move |choice| {
                        Message::RemoteHostAuthChanged(if choice == auth_password {
                            gsh_config::schema::RemoteHostAuth::Password
                        } else {
                            gsh_config::schema::RemoteHostAuth::Key
                        })
                    },)
                    .into()
                ),
                row![
                    button(text(labels::settings_text(
                        labels::SETTINGS_REMOTE_HOST_IDENTITY
                    )))
                    .on_press(Message::ChooseRemoteHostIdentity)
                    .style(theme::ghost_button),
                    text(s.remote_host_identity.as_deref().unwrap_or("")).size(theme::SIZE_LABEL),
                    button(text(labels::settings_text(
                        if s.remote_host_edit_id.is_some() {
                            labels::SETTINGS_REMOTE_HOST_SAVE
                        } else {
                            labels::SETTINGS_REMOTE_HOST_ADD
                        }
                    )))
                    .on_press(Message::RemoteHostSave)
                    .style(theme::ghost_button),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(10);
            if s.current.remote_hosts.is_empty() {
                hosts = hosts.push(
                    text(labels::settings_text(labels::SETTINGS_REMOTE_HOST_EMPTY))
                        .color(theme::palette().text3),
                );
            } else {
                for host in &s.current.remote_hosts {
                    hosts = hosts.push(
                        row![
                            text(format!("{} · {}:{}", host.name, host.ssh_target, host.port))
                                .width(Fill),
                            text(labels::settings_text(
                                if remote_status
                                    .get(&host.id)
                                    .copied()
                                    .is_some_and(|connected| connected)
                                {
                                    labels::SETTINGS_REMOTE_HOST_STATUS_CONNECTED
                                } else {
                                    labels::SETTINGS_REMOTE_HOST_STATUS_IDLE
                                }
                            ))
                            .size(theme::SIZE_BADGE)
                            .color(theme::palette().text3),
                            button(text(labels::settings_text(
                                labels::SETTINGS_REMOTE_HOST_CONNECT
                            )))
                            .on_press(Message::RemoteHostConnect(host.id.clone()))
                            .style(theme::ghost_button),
                            button(text(labels::settings_text(
                                labels::SETTINGS_REMOTE_HOST_EDIT
                            )))
                            .on_press(Message::RemoteHostEdit(host.id.clone()))
                            .style(theme::ghost_button),
                            button(text(labels::settings_text(
                                labels::SETTINGS_REMOTE_HOST_REMOVE
                            )))
                            .on_press(Message::RemoteHostRemove(host.id.clone()))
                            .style(theme::ghost_button),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    );
                }
            }
            column![settings_card(hosts.into())]
        }
    }
    .spacing(theme::SETTINGS_SECTION_TITLE_GAP)
    .width(Fill);
    let mut content = if s.nav_claude {
        column![claude::view::panel(s).map(Message::Claude)].width(Fill)
    } else {
        content
    };
    if let Some(error) = &s.error {
        let message = match error {
            Error::InvalidLocale => labels::SETTINGS_INVALID_LOCALE,
            Error::InvalidInterfaceSize => labels::SETTINGS_INVALID_INTERFACE_SIZE,
            Error::InvalidTheme => labels::SETTINGS_INVALID_THEME,
            Error::InvalidShell => labels::SETTINGS_INVALID_SHELL,
            Error::InvalidScrollback => labels::SETTINGS_INVALID_SCROLLBACK,
            Error::InvalidTerminalSize => labels::SETTINGS_INVALID_TERMINAL_SIZE,
            Error::InvalidTabSize => labels::SETTINGS_INVALID_TAB_SIZE,
            Error::InvalidLocalSendLimit => labels::SETTINGS_INVALID_LOCALSEND_LIMIT,
            Error::InvalidLspSettings => labels::SETTINGS_LSP_INVALID,
            Error::InvalidAutomation => labels::SETTINGS_AUTOMATION_INVALID,
            Error::InvalidRemoteHost => labels::SETTINGS_REMOTE_HOST_INVALID,
            Error::InvalidSection | Error::Config(_) | Error::Io(_) | Error::Document(_) => {
                labels::SETTINGS_CONFIG_ERROR
            }
        };
        content = content.push(text(labels::settings_text(message)).color(theme::palette().warn));
    }
    let panel = container(content)
        .max_width(theme::SETTINGS_PANEL_MAX_WIDTH)
        .width(Fill);
    let panel = container(panel)
        .width(Fill)
        .center_x(Fill)
        .padding(iced::Padding {
            top: f32::from(theme::SETTINGS_PANEL_TOP),
            right: f32::from(theme::SETTINGS_PANEL_HORIZONTAL),
            bottom: f32::from(theme::SETTINGS_PANEL_BOTTOM),
            left: f32::from(theme::SETTINGS_PANEL_HORIZONTAL),
        });
    let nav_border =
        container(iced::widget::Space::new().width(1).height(Fill)).style(|_| container::Style {
            background: Some(theme::palette().border.into()),
            ..Default::default()
        });
    let body = row![
        navigation,
        nav_border,
        iced::widget::scrollable(panel).width(Fill).height(Fill)
    ]
    .height(Fill);
    let page = container(column![
        row![
            button(
                container(
                    text(labels::ICON_BACK)
                        .font(theme::FONT_ICON)
                        .size(theme::SETTINGS_HEADER_ICON),
                )
                .center_x(Fill)
                .center_y(Fill)
            )
            .width(theme::SETTINGS_HEADER_BUTTON)
            .height(theme::SETTINGS_HEADER_BUTTON)
            .padding(0)
            .on_press(Message::Back)
            .style(header_button),
            text(labels::settings_text(labels::SETTINGS_TITLE))
                .font(theme::font_title())
                .size(theme::SIZE_TOPBAR_TITLE)
                .color(theme::palette().text)
        ]
        .spacing(theme::SETTINGS_HEADER_GAP)
        .padding([0, theme::SETTINGS_NAV_PADDING])
        .align_y(Alignment::Center),
        crate::panel_widgets::hairline_h(),
        body
    ])
    .width(Fill)
    .height(Fill)
    .into();
    claude::view::overlay(&s.claude, page)
}

fn matches_search(label: &str, query: &str) -> bool {
    label.to_lowercase().contains(&query.trim().to_lowercase())
}

const GSH_NAV_ENTRIES: [(&str, &str, Section); 10] = [
    (
        labels::ICON_SETTINGS,
        labels::SETTINGS_GENERAL,
        Section::General,
    ),
    (
        labels::ICON_WIDGETS,
        labels::SETTINGS_FEATURES,
        Section::Features,
    ),
    (
        labels::ICON_APPEARANCE,
        labels::SETTINGS_APPEARANCE,
        Section::Appearance,
    ),
    (
        labels::ICON_TERMINAL,
        labels::SETTINGS_TERMINAL,
        Section::Terminal,
    ),
    (
        labels::ICON_DATA_OBJECT,
        labels::SETTINGS_LANGUAGE_SERVERS,
        Section::LanguageServers,
    ),
    (
        labels::ICON_AUTO_AWESOME,
        labels::SETTINGS_AUTOMATIONS,
        Section::Automations,
    ),
    (
        labels::ICON_KEYBOARD,
        labels::SETTINGS_SHORTCUTS,
        Section::Shortcuts,
    ),
    (
        labels::ICON_NOTIFICATIONS,
        labels::SETTINGS_NOTIFICATIONS,
        Section::Notifications,
    ),
    (
        labels::ICON_CLOUD,
        labels::SETTINGS_REMOTE_HOSTS,
        Section::RemoteHosts,
    ),
    (
        labels::ICON_FILE_ITEM,
        labels::LOCALSEND_TITLE,
        Section::LocalSend,
    ),
];

fn navigation(s: &Settings) -> Element<'_, Message> {
    let mut nav_list = column![];
    let mut found = false;
    if s.nav_claude {
        let tab_groups: [(&str, &[claude::Tab]); 3] = [
            (labels::SETTINGS_CLAUDE_GROUP, &claude::Tab::GROUP_SETTINGS),
            (
                labels::SETTINGS_CLAUDE_GROUP_COMPUTER,
                &claude::Tab::GROUP_COMPUTER,
            ),
            (
                labels::SETTINGS_CLAUDE_GROUP_PERSONALIZATION,
                &claude::Tab::GROUP_PERSONALIZATION,
            ),
        ];
        for (title, tabs) in tab_groups {
            let shown: Vec<claude::Tab> = tabs
                .iter()
                .copied()
                .filter(|t| matches_search(t.label(), &s.nav_search))
                .collect();
            if shown.is_empty() {
                continue;
            }
            nav_list = nav_list.push(group_heading(title, !found));
            found = true;
            let mut group_items = column![].spacing(theme::SETTINGS_NAV_ITEM_SPACING);
            for tab in shown {
                group_items = group_items.push(nav_entry(
                    tab.icon(),
                    tab.label(),
                    tab == s.claude.tab,
                    false,
                    Message::Claude(claude::Message::Select(tab)),
                ));
            }
            nav_list = nav_list.push(group_items);
        }
        if matches_search(labels::SETTINGS_NAV_API_KEYS, &s.nav_search) {
            nav_list = nav_list.push(group_heading(
                labels::SETTINGS_CLAUDE_GROUP_PLATFORM,
                !found,
            ));
            found = true;
            nav_list = nav_list.push(nav_entry(
                labels::ICON_VPN_KEY,
                labels::SETTINGS_NAV_API_KEYS,
                false,
                true,
                Message::Claude(claude::Message::OpenUrl(String::from(labels::API_KEYS_URL))),
            ));
        }
        if !found {
            nav_list = nav_list.push(group_heading(labels::SETTINGS_NAV_NO_RESULTS, true));
        }
    } else {
        let mut items = column![].spacing(theme::SETTINGS_NAV_ITEM_SPACING);
        for (icon, label, section) in GSH_NAV_ENTRIES {
            if matches_search(label, &s.nav_search) {
                found = true;
                items = items.push(nav_item(icon, label, section, s.section));
            }
        }
        let group = if found {
            labels::SETTINGS_GSH_DESKTOP
        } else {
            labels::SETTINGS_NAV_NO_RESULTS
        };
        nav_list = nav_list.push(group_heading(group, true)).push(items);
    }
    let search = text_input(labels::SETTINGS_NAV_SEARCH, &s.nav_search)
        .icon(text_input::Icon {
            font: theme::FONT_ICON,
            code_point: labels::ICON_SEARCH,
            size: Some(iced::Pixels(theme::SETTINGS_NAV_ICON_SIZE)),
            spacing: theme::SETTINGS_NAV_SEARCH_ICON_GAP,
            side: text_input::Side::Left,
        })
        .on_input(Message::SearchChanged)
        .padding([
            theme::SETTINGS_NAV_SEARCH_VERTICAL,
            theme::SETTINGS_NAV_SEARCH_HORIZONTAL,
        ])
        .size(theme::SETTINGS_NAV_TEXT_SIZE)
        .style(nav_search_style);
    let segments = container(row![
        segment(labels::SETTINGS_GSH_DESKTOP, false, s.nav_claude),
        segment(labels::SETTINGS_NAV_CLAUDE, true, s.nav_claude)
    ])
    .padding(theme::SETTINGS_NAV_SEGMENT_PADDING)
    .style(|_| container::Style {
        background: Some(theme::palette().panel2.into()),
        border: Border {
            radius: crate::tokens::Radius::Px8.px().into(),
            ..Default::default()
        },
        ..Default::default()
    });
    let list =
        iced::widget::scrollable(nav_list.padding([0, theme::SETTINGS_NAV_PADDING])).height(Fill);
    container(column![
        container(segments).padding(iced::Padding {
            top: f32::from(theme::SETTINGS_NAV_PADDING),
            right: f32::from(theme::SETTINGS_NAV_PADDING),
            bottom: theme::SETTINGS_NAV_SEGMENT_BOTTOM,
            left: f32::from(theme::SETTINGS_NAV_PADDING)
        }),
        container(search).padding(iced::Padding {
            top: 0.0,
            right: f32::from(theme::SETTINGS_NAV_PADDING),
            bottom: theme::SETTINGS_NAV_SEARCH_BOTTOM,
            left: f32::from(theme::SETTINGS_NAV_PADDING)
        }),
        list,
        container(
            text(concat!("GSH Desktop ", env!("CARGO_PKG_VERSION")))
                .font(theme::font_body())
                .size(theme::SIZE_LABEL)
                .color(theme::palette().text4)
        )
        .padding([
            theme::SETTINGS_NAV_FOOTER_VERTICAL,
            theme::SETTINGS_NAV_FOOTER_HORIZONTAL
        ])
    ])
    .width(theme::SETTINGS_NAV_WIDTH)
    .height(Fill)
    .style(|_| container::Style {
        background: Some(theme::palette().bg.into()),
        ..Default::default()
    })
    .into()
}

fn shortcuts_view(s: &Settings) -> Element<'_, Message> {
    let mut content = column![text(labels::settings_text(labels::SETTINGS_SHORTCUTS))
        .font(theme::font_title())
        .size(theme::SIZE_TITLE)
        .color(theme::palette().text),];
    for group in [
        labels::SETTINGS_SHORTCUT_APPLICATION,
        labels::SETTINGS_SHORTCUT_WORKSPACE,
        labels::SETTINGS_SHORTCUT_NAVIGATION,
        labels::SETTINGS_SHORTCUT_EDITOR,
        labels::SETTINGS_SHORTCUT_VIEW,
    ] {
        let mut rows = column![];
        let mut has_rows = false;
        for entry in crate::app_menu_model::ENTRIES {
            if entry.shortcut.is_none() || labels::settings_shortcut_group(entry.id) != group {
                continue;
            }
            has_rows = true;
            let binding =
                crate::app_menu_model::binding(entry, &s.current.shortcuts).unwrap_or_default();
            let recording = s.shortcut_capture.as_deref() == Some(entry.id);
            let controls = row![
                text(if recording {
                    labels::SETTINGS_SHORTCUT_RECORDING
                } else {
                    binding
                })
                .font(theme::FONT_MONO)
                .size(theme::SIZE_LABEL)
                .color(theme::palette().text2),
                button(text(labels::settings_text(
                    labels::SETTINGS_SHORTCUT_RECORD
                )))
                .padding([5, 9])
                .on_press(Message::ShortcutCapture(entry.id.to_owned()))
                .style(theme::ghost_button),
                button(text(labels::settings_text(
                    labels::SETTINGS_SHORTCUT_RESTORE
                )))
                .padding([5, 9])
                .on_press(Message::ShortcutRestore(entry.id.to_owned()))
                .style(theme::ghost_button),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            rows = rows.push(setting_row(
                labels::settings_shortcut_label(entry.id),
                controls.into(),
            ));
        }
        if has_rows {
            content = content
                .push(text(group).font(theme::font_body_semibold()))
                .push(rows);
        }
    }
    if s.shortcut_conflict {
        content = content.push(
            text(labels::settings_text(labels::SETTINGS_SHORTCUT_CONFLICT))
                .color(theme::palette().warn),
        );
    }
    content.into()
}

fn team_settings(s: &Settings) -> Element<'_, Message> {
    let team = &s.current.farm.team;
    let toggle = switch(team.enabled, Message::TeamEnabledChanged(!team.enabled));
    let enabled_row = if cfg!(target_os = "windows") {
        let description = labels::settings_text(labels::SETTINGS_TEAM_ENABLE_DESC);
        let note = labels::settings_text(labels::WINDOWS_LAN_FIREWALL_NOTE);
        setting_row_desc_owned(
            labels::SETTINGS_TEAM_ENABLE,
            format!("{description}\n{note}"),
            toggle,
        )
    } else {
        setting_row_desc(
            labels::SETTINGS_TEAM_ENABLE,
            labels::SETTINGS_TEAM_ENABLE_DESC,
            toggle,
        )
    };
    let mut rows = column![
        text(labels::settings_text(labels::SETTINGS_TEAM))
            .font(theme::font_body_semibold())
            .size(theme::SIZE_SECTION_HEADER)
            .color(theme::palette().text),
        enabled_row,
    ];
    if team.enabled {
        rows = rows
            .push(setting_row_desc(
                labels::SETTINGS_TEAM_NAME,
                labels::SETTINGS_TEAM_NAME_DESC,
                text_input(labels::SETTINGS_TEAM_NAME_HINT, &team.name)
                    .on_input(Message::TeamNameChanged)
                    .style(input_style)
                    .width(240)
                    .into(),
            ))
            .push(setting_row_desc(
                labels::SETTINGS_TEAM_ME,
                labels::SETTINGS_TEAM_ME_DESC,
                text_input(
                    option_env!("USER")
                        .or(option_env!("USERNAME"))
                        .unwrap_or(""),
                    &team.me,
                )
                .on_input(Message::TeamDisplayNameChanged)
                .style(input_style)
                .width(240)
                .into(),
            ))
            .push(setting_row_desc(
                labels::SETTINGS_TEAM_SHOW_TITLES,
                labels::SETTINGS_TEAM_SHOW_TITLES_DESC,
                switch(
                    team.show_titles,
                    Message::TeamShowTitlesChanged(!team.show_titles),
                ),
            ))
            .push(setting_row_desc(
                labels::SETTINGS_TEAM_SECRET,
                labels::SETTINGS_TEAM_SECRET_DESC,
                text_input(labels::SETTINGS_TEAM_SECRET_HINT, &team.secret)
                    .secure(true)
                    .on_input(Message::TeamSecretChanged)
                    .style(input_style)
                    .width(240)
                    .into(),
            ));
        if !team.secret.is_empty() {
            rows = rows
                .push(setting_row_desc(
                    labels::SETTINGS_TEAM_DOOR_ALLOW,
                    labels::SETTINGS_TEAM_DOOR_ALLOW_DESC,
                    text_input(labels::SETTINGS_TEAM_DOOR_ALLOW_HINT, &team.door_allow)
                        .on_input(Message::TeamDoorAllowChanged)
                        .style(input_style)
                        .width(240)
                        .into(),
                ))
                .push(setting_row_desc(
                    labels::SETTINGS_TEAM_DOOR_ASK,
                    labels::SETTINGS_TEAM_DOOR_ASK_DESC,
                    switch(team.door_ask, Message::TeamDoorAskChanged(!team.door_ask)),
                ));
        }
        rows = rows.push(setting_row_desc(
            labels::SETTINGS_TEAM_NETWORK,
            labels::SETTINGS_TEAM_NETWORK_DESC,
            text_input(labels::SETTINGS_TEAM_NETWORK_HINT, &team.network)
                .on_input(Message::TeamNetworkChanged)
                .style(input_style)
                .width(240)
                .into(),
        ));
    }
    rows.into()
}

fn harness_label(harness: Option<HarnessKind>) -> &'static str {
    match harness {
        None => labels::SETTINGS_AUTOMATION_DISABLED,
        Some(HarnessKind::Antigravity) => labels::SETTINGS_HARNESS_ANTIGRAVITY,
        Some(HarnessKind::ClaudeCode) => labels::SETTINGS_HARNESS_CLAUDE_CODE,
        Some(HarnessKind::Codex) => labels::SETTINGS_HARNESS_CODEX,
        Some(HarnessKind::Cursor) => labels::SETTINGS_HARNESS_CURSOR,
        Some(HarnessKind::GitHubCopilot) => labels::SETTINGS_HARNESS_GITHUB_COPILOT,
        Some(HarnessKind::OpenCode) => labels::SETTINGS_HARNESS_OPENCODE,
        Some(HarnessKind::Pi) => labels::SETTINGS_HARNESS_PI,
    }
}

fn settings_editor_style(_: &Theme, _: text_editor::Status) -> text_editor::Style {
    text_editor::Style {
        background: theme::palette().panel.into(),
        border: Border::default(),
        placeholder: theme::palette().text4,
        value: theme::palette().text,
        selection: theme::TERM_SELECTION_BG,
    }
}

fn segment(label: &'static str, claude: bool, current: bool) -> Element<'static, Message> {
    let selected = claude == current;
    button(
        text(label)
            .font(if selected {
                theme::font_body_medium()
            } else {
                theme::font_body()
            })
            .size(theme::SETTINGS_NAV_SEGMENT_TEXT),
    )
    .padding([
        theme::SETTINGS_NAV_SEGMENT_VERTICAL,
        theme::SETTINGS_NAV_SEGMENT_HORIZONTAL,
    ])
    .on_press(Message::SideChanged(claude))
    .style(move |_, status| button::Style {
        background: if selected {
            Some(theme::palette().panel3.into())
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            Some(theme::palette().panel.into())
        } else {
            None
        },
        text_color: if selected {
            theme::palette().text
        } else {
            theme::palette().text2
        },
        border: Border {
            color: if selected {
                theme::palette().border2
            } else {
                theme::palette().panel2
            },
            width: if selected { 1.0 } else { 0.0 },
            radius: crate::tokens::Radius::Px6.px().into(),
        },
        ..Default::default()
    })
    .into()
}

fn nav_search_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = input_style(theme, status);
    style.border.radius = crate::tokens::Radius::Px8.px().into();
    style
}

fn group_heading(title: &'static str, first: bool) -> Element<'static, Message> {
    container(
        text(title)
            .font(theme::font_body())
            .size(theme::SETTINGS_NAV_GROUP_SIZE)
            .color(theme::palette().text3),
    )
    .padding(iced::Padding {
        top: if first {
            theme::SETTINGS_NAV_GROUP_TOP
        } else {
            theme::SETTINGS_NAV_GROUP_NEXT_TOP
        },
        right: f32::from(theme::SETTINGS_NAV_ITEM_HORIZONTAL),
        bottom: theme::SETTINGS_NAV_GROUP_BOTTOM,
        left: f32::from(theme::SETTINGS_NAV_ITEM_HORIZONTAL),
    })
    .into()
}

fn nav_item(
    icon: &'static str,
    label: &'static str,
    section: Section,
    current: Section,
) -> Element<'static, Message> {
    nav_entry(
        icon,
        label,
        section == current,
        false,
        Message::Select(section),
    )
}

fn nav_entry(
    icon: &'static str,
    label: &'static str,
    selected: bool,
    external: bool,
    on_press: Message,
) -> Element<'static, Message> {
    let mut line = row![
        text(icon)
            .font(theme::FONT_ICON)
            .size(theme::SETTINGS_NAV_ICON_SIZE),
        text(labels::settings_text(label))
            .font(if selected {
                theme::font_body_semibold()
            } else {
                theme::font_body()
            })
            .size(theme::SETTINGS_NAV_TEXT_SIZE)
            .width(Fill),
    ]
    .spacing(theme::SETTINGS_NAV_ITEM_GAP)
    .align_y(Alignment::Center);
    if external {
        line = line.push(
            text(labels::ICON_NORTH_EAST)
                .font(theme::FONT_ICON)
                .size(crate::tokens::TypeRole::Px15.size())
                .color(theme::palette().text3),
        );
    }
    button(line)
        .width(Fill)
        .padding([
            theme::SETTINGS_NAV_ITEM_VERTICAL,
            theme::SETTINGS_NAV_ITEM_HORIZONTAL,
        ])
        .on_press(on_press)
        .style(move |_, status| button::Style {
            background: if selected
                || matches!(status, button::Status::Hovered | button::Status::Pressed)
            {
                Some(Background::Color(theme::palette().panel3))
            } else {
                None
            },
            text_color: if selected {
                theme::palette().text
            } else {
                theme::palette().text2
            },
            border: Border {
                radius: crate::tokens::Radius::Px7.px().into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

fn header_button(_: &Theme, status: button::Status) -> button::Style {
    button::Style {
        background: if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            Some(theme::palette().panel3.into())
        } else {
            None
        },
        text_color: theme::palette().text2,
        border: Border {
            radius: crate::tokens::Radius::Px6.px().into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(super) fn input_style(_: &Theme, status: text_input::Status) -> text_input::Style {
    let p = theme::palette();
    text_input::Style {
        background: Background::Color(p.panel2),
        border: Border {
            color: if matches!(status, text_input::Status::Focused { .. }) {
                p.accent
            } else {
                p.border2
            },
            width: 1.0,
            radius: crate::tokens::Radius::Px7.px().into(),
        },
        icon: p.text3,
        placeholder: p.text3,
        value: p.text,
        selection: p.accent_soft,
    }
}

fn automation_harness_row(s: &Settings) -> Element<'static, Message> {
    let disabled = labels::settings_text(labels::SETTINGS_AUTOMATION_DISABLED);
    let mut options = vec![disabled.clone()];
    options.extend(
        s.automation_harnesses
            .iter()
            .copied()
            .map(|kind| harness_label(Some(kind)).to_owned()),
    );
    if let Some(configured) = s.current.automation.harness_id {
        if !s.automation_harnesses.contains(&configured) {
            options.push(harness_label(Some(configured)).to_owned());
        }
    }
    let selected = s.current.automation.harness_id.map_or_else(
        || disabled.clone(),
        |kind| harness_label(Some(kind)).to_owned(),
    );
    let description = if s.automation_discovering {
        labels::SETTINGS_AUTOMATION_DISCOVERING.to_owned()
    } else if s.automation_harnesses.is_empty() {
        labels::SETTINGS_AUTOMATION_NONE_FOUND.to_owned()
    } else if s
        .current
        .automation
        .harness_id
        .is_some_and(|kind| !s.automation_harnesses.contains(&kind))
    {
        format!(
            "{} {}",
            selected,
            labels::SETTINGS_AUTOMATION_CONFIGURED_UNAVAILABLE
        )
    } else if s.current.automation.harness_id.is_none() {
        labels::SETTINGS_AUTOMATION_CHOOSE.to_owned()
    } else {
        s.automation_harnesses
            .iter()
            .find(|kind| Some(**kind) == s.current.automation.harness_id)
            .and_then(|kind| super::automation_models::executable(*kind))
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| labels::SETTINGS_AUTOMATION_CONFIGURED_UNAVAILABLE.to_owned())
    };
    setting_row_desc_owned(
        labels::SETTINGS_AUTOMATION_HARNESS,
        description,
        row![
            pick_list(options, Some(selected), move |value| {
                Message::AutomationHarnessChanged(if value == disabled {
                    String::from("Desativado")
                } else {
                    value
                })
            })
            .width(220),
            button(text(labels::settings_text(if s.automation_discovering {
                labels::SETTINGS_AUTOMATION_DISCOVERING
            } else {
                labels::SETTINGS_AUTOMATION_REFRESH
            })))
            .on_press_maybe(
                (!s.automation_discovering).then_some(Message::RefreshAutomationHarnesses)
            )
            .style(theme::ghost_button),
        ]
        .spacing(8)
        .into(),
    )
}

fn automation_model_description(s: &Settings) -> &'static str {
    match s.current.automation.harness_id {
        Some(HarnessKind::GitHubCopilot) => labels::SETTINGS_AUTOMATION_MODEL_AUTO,
        Some(HarnessKind::ClaudeCode) => labels::SETTINGS_AUTOMATION_MODEL_CLI_DEFAULT,
        Some(_) if s.automation_models.is_empty() => labels::SETTINGS_AUTOMATION_MODEL_CLI_DEFAULT,
        Some(_) => labels::SETTINGS_AUTOMATION_MODEL_AVAILABLE,
        None => labels::SETTINGS_AUTOMATION_MODEL_UNAVAILABLE,
    }
}

fn automation_model_control(s: &Settings) -> Element<'_, Message> {
    if s.automation_models.is_empty() {
        let selected = s
            .current
            .automation
            .model_id
            .as_deref()
            .map_or("", |value| value);
        return text_input(labels::SETTINGS_AUTOMATION_MODEL_HINT, selected)
            .on_input(Message::AutomationModelChanged)
            .style(input_style)
            .width(240)
            .into();
    }
    let cli_default = labels::settings_text(labels::SETTINGS_AUTOMATION_MODEL_CLI_DEFAULT);
    let mut options = vec![cli_default.clone()];
    let query = s.automation_model_search.trim().to_lowercase();
    options.extend(
        s.automation_models
            .iter()
            .filter(|model| model.to_lowercase().contains(&query))
            .cloned(),
    );
    let selected = s
        .current
        .automation
        .model_id
        .as_deref()
        .map_or_else(|| cli_default.clone(), str::to_owned);
    column![
        text_input(
            labels::SETTINGS_AUTOMATION_MODEL_SEARCH,
            &s.automation_model_search
        )
        .on_input(Message::AutomationModelSearchChanged)
        .style(input_style)
        .width(240),
        pick_list(options, Some(selected), move |value| {
            Message::AutomationModelChanged(if value == cli_default {
                String::new()
            } else {
                value
            })
        })
        .width(240),
    ]
    .spacing(6)
    .into()
}

fn language_settings(s: &Settings) -> Element<'_, Message> {
    let mut languages = column![].width(Fill);
    for definition in super::automation_models::language_definitions() {
        let id = definition.id;
        let extensions = definition
            .extensions
            .iter()
            .map(|extension| format!(".{extension}"))
            .collect::<Vec<_>>()
            .join(" · ");
        let status = match s.lsp_status.get(id).copied().flatten() {
            Some(true) => labels::SETTINGS_LSP_STATUS_READY,
            Some(false) => labels::SETTINGS_LSP_STATUS_MISSING,
            None => labels::SETTINGS_LSP_STATUS_CHECKING,
        };
        let language_id = id.to_owned();
        languages = languages.push(
            row![
                button(text(format!("{}  ·  {}", definition.label, extensions)))
                    .on_press(Message::LspToggle(language_id.clone()))
                    .style(theme::ghost_button)
                    .width(Fill),
                text(labels::settings_text(status))
                    .size(theme::SIZE_BADGE)
                    .color(theme::palette().text3),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .padding([10, 12]),
        );
        if s.lsp_expanded.as_deref() == Some(id) {
            let command = s
                .lsp_command_drafts
                .get(id)
                .or_else(|| s.current.lsp_commands.get(id))
                .map_or(definition.command, String::as_str);
            let formatter = s
                .lsp_formatter_drafts
                .get(id)
                .or_else(|| s.current.lsp_formatters.get(id))
                .map_or("", String::as_str);
            let command_id = id.to_owned();
            let formatter_id = id.to_owned();
            let dirty =
                s.lsp_command_drafts.contains_key(id) || s.lsp_formatter_drafts.contains_key(id);
            languages = languages.push(
                column![
                    text(labels::settings_text(labels::SETTINGS_LSP_SERVER_COMMAND))
                        .size(theme::SIZE_BADGE)
                        .color(theme::palette().text3),
                    text_input(definition.command, command)
                        .on_input(move |value| Message::LspCommandChanged(
                            command_id.clone(),
                            value
                        ))
                        .style(input_style),
                    text(labels::settings_text(
                        labels::SETTINGS_LSP_FORMATTER_COMMAND
                    ))
                    .size(theme::SIZE_BADGE)
                    .color(theme::palette().text3),
                    text_input(labels::SETTINGS_LSP_FORMATTER_EXAMPLE, formatter)
                        .on_input(move |value| Message::LspFormatterChanged(
                            formatter_id.clone(),
                            value
                        ))
                        .style(input_style),
                    text(labels::settings_text(labels::SETTINGS_LSP_FORMATTER_HINT))
                        .size(theme::SIZE_BADGE)
                        .color(theme::palette().text3),
                    row![
                        button(text(labels::settings_text(labels::SETTINGS_LSP_RESET)))
                            .on_press(Message::LspReset(id.to_owned()))
                            .style(theme::ghost_button),
                        button(text(labels::settings_text(
                            labels::SETTINGS_LSP_SAVE_RESTART
                        )))
                        .on_press_maybe(dirty.then_some(Message::LspSave(id.to_owned())))
                        .style(theme::ghost_button),
                    ]
                    .spacing(8),
                ]
                .spacing(6)
                .padding(iced::Padding {
                    top: 0.0,
                    right: 16.0,
                    bottom: 14.0,
                    left: 42.0,
                }),
            );
        }
        languages = languages.push(crate::panel_widgets::hairline_h());
    }
    let controls = column![
        settings_section(
            labels::SETTINGS_LSP_FORMATTING,
            settings_card(setting_row_desc(
                labels::SETTINGS_LSP_FORMAT_ON_SAVE,
                labels::SETTINGS_LSP_FORMAT_ON_SAVE_DESC,
                switch(
                    s.current.format_on_save,
                    Message::FormatOnSaveChanged(!s.current.format_on_save)
                ),
            ))
        ),
        settings_section(
            labels::SETTINGS_LSP_SERVERS,
            settings_card(languages.into())
        ),
        settings_card(
            column![
                text(labels::settings_text(labels::SETTINGS_LSP_HELP))
                    .size(theme::SIZE_LABEL)
                    .color(theme::palette().text3),
                setting_row(
                    labels::SETTINGS_LSP_COMMANDS,
                    text_editor(&s.lsp_commands)
                        .on_action(Message::LspCommandsAction)
                        .font(theme::FONT_MONO)
                        .size(theme::SIZE_MONO)
                        .height(120)
                        .style(settings_editor_style)
                        .into(),
                ),
                setting_row(
                    labels::SETTINGS_LSP_FORMATTERS,
                    text_editor(&s.lsp_formatters)
                        .on_action(Message::LspFormattersAction)
                        .font(theme::FONT_MONO)
                        .size(theme::SIZE_MONO)
                        .height(120)
                        .style(settings_editor_style)
                        .into(),
                ),
            ]
            .width(Fill)
            .into()
        ),
        text(labels::settings_text(labels::SETTINGS_LSP_FOOTER))
            .size(theme::SIZE_LABEL)
            .color(theme::palette().text3),
    ]
    .spacing(12)
    .width(Fill);
    controls.into()
}

fn sound_event_controls(
    s: &Settings,
    event: gsh_config::schema::SoundEvent,
    enabled_message: Message,
) -> Element<'static, Message> {
    let mut controls = row![
        button(text(labels::settings_text(labels::SETTINGS_SOUND_PREVIEW)))
            .on_press(Message::PreviewSound(event))
            .style(theme::ghost_button),
        button(text(labels::settings_text(labels::SETTINGS_SOUND_CHOOSE)))
            .on_press(Message::ChooseSound(event))
            .style(theme::ghost_button),
    ];
    if let Some(path) = s.current.sound.files.get(&event) {
        let filename = std::path::Path::new(path)
            .file_name()
            .map_or(path.as_str(), |name| {
                name.to_str().map_or(path.as_str(), |value| value)
            })
            .to_owned();
        controls = controls.push(text(filename).size(theme::SIZE_BADGE)).push(
            button(text(labels::settings_text(labels::SETTINGS_SOUND_RESET)))
                .on_press(Message::ResetSound(event))
                .style(theme::ghost_button),
        );
    }
    controls
        .push(switch(s.current.sound_enabled_for(event), enabled_message))
        .push(text(labels::settings_text(labels::SETTINGS_SOUND_ON_ACTIVE)).size(theme::SIZE_BADGE))
        .push(switch(
            s.current.sound_on_active_tab_for(event),
            Message::SoundOnActiveChanged(event, !s.current.sound_on_active_tab_for(event)),
        ))
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
}

pub(super) fn locale_style(_: &Theme, _: pick_list::Status) -> pick_list::Style {
    let p = theme::palette();
    pick_list::Style {
        text_color: p.text,
        placeholder_color: p.text3,
        handle_color: p.text3,
        background: p.panel2.into(),
        border: Border {
            color: p.border2,
            width: 1.0,
            radius: crate::tokens::Radius::Px7.px().into(),
        },
    }
}

fn setting_row<'a>(label: &'static str, control: Element<'a, Message>) -> Element<'a, Message> {
    column![
        row![
            text(labels::settings_text(label))
                .font(theme::font_body())
                .size(theme::SETTINGS_NAV_TEXT_SIZE)
                .color(theme::palette().text)
                .width(Fill),
            iced::widget::Space::new().width(theme::SETTINGS_ROW_GAP),
            control
        ]
        .width(Fill)
        .align_y(Alignment::Center)
        .padding([theme::SETTINGS_ROW_VERTICAL, 0]),
        crate::panel_widgets::hairline_h()
    ]
    .width(Fill)
    .into()
}

fn stepper(
    value: String,
    min: i32,
    max: i32,
    decrement: Message,
    increment: Message,
) -> Element<'static, Message> {
    let current = value.parse::<f64>().ok();
    row![
        button(text("−"))
            .width(32)
            .padding([5, 8])
            .on_press_maybe(current.filter(|n| *n > f64::from(min)).map(|_| decrement))
            .style(theme::ghost_button),
        text(format!("{value} px"))
            .font(theme::FONT_MONO)
            .size(theme::SIZE_LABEL)
            .width(50)
            .align_x(iced::alignment::Horizontal::Center),
        button(text("+"))
            .width(32)
            .padding([5, 8])
            .on_press_maybe(current.filter(|n| *n < f64::from(max)).map(|_| increment))
            .style(theme::ghost_button),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}

pub(super) fn setting_row_desc<'a>(
    label: &'static str,
    description: &'static str,
    control: Element<'a, Message>,
) -> Element<'a, Message> {
    column![
        row![
            column![
                text(labels::settings_text(label))
                    .font(theme::font_body())
                    .size(theme::SETTINGS_NAV_TEXT_SIZE)
                    .color(theme::palette().text),
                text(labels::settings_text(description))
                    .size(crate::tokens::TypeRole::Px12.size())
                    .color(theme::palette().text3),
            ]
            .width(Fill),
            iced::widget::Space::new().width(theme::SETTINGS_ROW_GAP),
            control
        ]
        .align_y(Alignment::Center)
        .padding([theme::SETTINGS_ROW_VERTICAL, 0]),
        crate::panel_widgets::hairline_h()
    ]
    .into()
}

fn setting_row_desc_owned<'a>(
    label: &'static str,
    description: String,
    control: Element<'a, Message>,
) -> Element<'a, Message> {
    column![
        row![
            column![
                text(labels::settings_text(label))
                    .font(theme::font_body())
                    .size(theme::SETTINGS_NAV_TEXT_SIZE)
                    .color(theme::palette().text),
                text(labels::settings_text(&description))
                    .size(crate::tokens::TypeRole::Px12.size())
                    .color(theme::palette().text3),
            ]
            .width(Fill),
            iced::widget::Space::new().width(theme::SETTINGS_ROW_GAP),
            control
        ]
        .align_y(Alignment::Center)
        .padding([theme::SETTINGS_ROW_VERTICAL, 0]),
        crate::panel_widgets::hairline_h()
    ]
    .into()
}

fn settings_card<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    let palette = theme::palette();
    container(content)
        .width(Fill)
        .padding([4, 10])
        .style(move |_| container::Style {
            background: Some(palette.panel2.into()),
            border: Border {
                color: palette.border,
                width: 1.0,
                radius: crate::tokens::Radius::Px10.px().into(),
            },
            ..Default::default()
        })
        .into()
}

fn settings_section<'a>(
    label: &'static str,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    column![
        text(labels::settings_text(label))
            .font(theme::font_body_semibold())
            .size(theme::SETTINGS_SECTION_TITLE_SIZE)
            .color(theme::palette().text3),
        content,
    ]
    .spacing(8)
    .width(Fill)
    .into()
}

#[cfg(test)]
mod nav_tests {
    use super::{matches_search, GSH_NAV_ENTRIES};
    use crate::labels;
    use crate::settings::{claude, Message, Settings};
    use crate::theme;
    use iced::{Element, Point, Size};
    use iced_test::simulator::{click, Simulator};

    fn simulator<'a, M>(size: Size, element: impl Into<Element<'a, M>>) -> Simulator<'a, M> {
        std::env::set_var("ICED_TEST_BACKEND", "tiny-skia");
        let settings = iced::Settings {
            fonts: theme::EMBEDDED_FONTS
                .iter()
                .map(|font| (*font).into())
                .collect(),
            default_font: theme::font_body(),
            ..Default::default()
        };
        Simulator::with_size(settings, size, element)
    }

    #[test]
    fn filter_matches_case_insensitively_and_trims_query() {
        assert!(matches_search("Aparência", "  ARÊN  "));
        assert!(matches_search("Terminal", "  "));
        assert!(!matches_search("Terminal", "editor"));
        for tab in claude::Tab::ALL {
            assert!(matches_search(tab.label(), &tab.label().to_uppercase()));
        }
    }

    #[test]
    fn gsh_navigation_keeps_flutter_order_and_localsend_at_the_end() {
        let labels_in_order = GSH_NAV_ENTRIES.map(|(_, label, _)| label);
        assert_eq!(
            labels_in_order,
            [
                labels::SETTINGS_GENERAL,
                labels::SETTINGS_FEATURES,
                labels::SETTINGS_APPEARANCE,
                labels::SETTINGS_TERMINAL,
                labels::SETTINGS_LANGUAGE_SERVERS,
                labels::SETTINGS_AUTOMATIONS,
                labels::SETTINGS_SHORTCUTS,
                labels::SETTINGS_NOTIFICATIONS,
                labels::SETTINGS_REMOTE_HOSTS,
                labels::LOCALSEND_TITLE,
            ]
        );
        assert_eq!(
            GSH_NAV_ENTRIES.first().map(|(_, _, section)| *section),
            Some(crate::settings::Section::General)
        );
        assert_eq!(
            GSH_NAV_ENTRIES.last().map(|(_, _, section)| *section),
            Some(crate::settings::Section::LocalSend)
        );
    }

    #[test]
    fn settings_open_on_claude_general() {
        let settings = Settings::default();
        assert!(settings.nav_claude);
        assert_eq!(settings.claude.tab, claude::Tab::General);
        assert_eq!(settings.section, crate::settings::Section::General);
    }

    #[test]
    fn claude_tabs_and_overlays_build_without_error() {
        let mut s = Settings::default();
        s.claude.home = std::path::PathBuf::new();
        let _ = s.update(Message::SideChanged(true));
        for tab in claude::Tab::ALL {
            let _ = s.update(Message::Claude(claude::Message::Select(tab)));
            let _ = super::view(&s);
        }
        let _ = s.update(Message::Claude(claude::Message::LogoutAsk));
        s.claude.show_no_workspace();
        let _ = super::view(&s);
    }

    #[test]
    fn general_tab_renders_and_clicks_switches() {
        let mut s = Settings::default();
        s.claude.home = std::path::PathBuf::new();
        let _ = s.update(Message::SideChanged(true));
        let _ = s.update(Message::Claude(claude::Message::Select(
            claude::Tab::General,
        )));

        let mut ui = simulator(Size::new(1100.0, 900.0), super::view(&s));
        let click_row_switch =
            |ui: &mut Simulator<'_, Message>, title: &'static str, desc: &'static str| {
                let title_bounds = ui.find(title).unwrap().visible_bounds().unwrap();
                let desc_bounds = ui.find(desc).unwrap().visible_bounds().unwrap();
                let switch_x = title_bounds.x
                    + title_bounds.width
                    + theme::SETTINGS_ROW_GAP
                    + theme::SETTINGS_SWITCH_WIDTH * 0.5;
                let switch_y = (title_bounds.y + desc_bounds.y + desc_bounds.height) * 0.5;
                ui.point_at(Point::new(switch_x, switch_y));
                let _ = ui.simulate(click());
            };
        click_row_switch(
            &mut ui,
            labels::SETTINGS_GC_REDUCED_MOTION,
            labels::SETTINGS_GC_REDUCED_MOTION_DESC,
        );
        click_row_switch(
            &mut ui,
            labels::SETTINGS_GC_NOTIFY_TURN_DONE,
            labels::SETTINGS_GC_NOTIFY_TURN_DONE_DESC,
        );
        click_row_switch(
            &mut ui,
            labels::SETTINGS_GC_PUSH_INPUT_NEEDED,
            labels::SETTINGS_GC_PUSH_INPUT_NEEDED_DESC,
        );
        let messages: Vec<Message> = ui.into_messages().collect();
        assert!(
            messages.iter().any(|m| matches!(
                m,
                Message::Claude(claude::Message::Switch(claude::Switch::ReducedMotion, true))
            )),
            "esperava clique no switch de Movimento reduzido, veio: {messages:?}"
        );
        assert!(
            messages.iter().any(|m| matches!(
                m,
                Message::Claude(claude::Message::Pref(claude::Pref::Notifications(_)))
            )),
            "esperava clique no switch de notificações de conclusão, veio: {messages:?}"
        );
        assert!(
            messages.iter().any(|m| matches!(
                m,
                Message::Claude(claude::Message::Switch(
                    claude::Switch::PushInputNeeded,
                    true
                ))
            )),
            "esperava clique no switch de push no celular, veio: {messages:?}"
        );
    }

    #[test]
    fn catalog_headers_keep_add_button_visible_and_clickable_in_900px_pane() {
        for tab in [
            claude::Tab::Connectors,
            claude::Tab::Skills,
            claude::Tab::Plugins,
        ] {
            let mut s = Settings::default();
            s.claude.home = std::path::PathBuf::new();
            let _ = s.update(Message::SideChanged(true));
            let _ = s.update(Message::Claude(claude::Message::Select(tab)));

            let mut ui = simulator(Size::new(900.0, 600.0), super::view(&s));
            let add_btn = ui.find(labels::SETTINGS_CAT_ADD).unwrap();
            let bounds = add_btn.visible_bounds().unwrap();
            assert!(
                bounds.x + bounds.width <= 900.0,
                "{tab:?}: botão '+ Adicionar' estourou 900px: {bounds:?}"
            );
            let _ = ui.click(labels::SETTINGS_CAT_ADD).unwrap();
            let messages: Vec<Message> = ui.into_messages().collect();
            assert!(
                !messages.is_empty(),
                "{tab:?}: clique em '+ Adicionar' não emitiu mensagem"
            );
        }
    }

    #[test]
    fn usage_tab_renders_logged_out_note_and_subscription_bars() {
        let mut s = Settings::default();
        s.claude.home = std::path::PathBuf::new();
        let _ = s.update(Message::SideChanged(true));
        let _ = s.update(Message::Claude(claude::Message::Select(claude::Tab::Usage)));

        // Estado não-logado / sem limites de plano (`rate_limits_available: false`):
        let _ = s.update(Message::Claude(claude::Message::UsageLoaded(
            0,
            Ok(claude::cli::Usage {
                available: false,
                subscription_type: None,
                windows: Vec::new(),
                extra: None,
            }),
        )));
        {
            let mut ui = simulator(Size::new(900.0, 600.0), super::view(&s));
            assert!(ui.find(labels::SETTINGS_USAGE_UNAVAILABLE).is_ok());
        }

        // Estado logado por assinatura (`rate_limits_available: true`):
        let _ = s.update(Message::Claude(claude::Message::UsageLoaded(
            0,
            Ok(claude::cli::Usage {
                available: true,
                subscription_type: Some(String::from("team")),
                windows: vec![
                    claude::cli::UsageWindow {
                        kind: claude::cli::UsageWindowKind::Session,
                        label: None,
                        percent: Some(4.0),
                        resets_at: Some(2_000_000_000),
                    },
                    claude::cli::UsageWindow {
                        kind: claude::cli::UsageWindowKind::Weekly,
                        label: None,
                        percent: Some(63.0),
                        resets_at: Some(2_000_100_000),
                    },
                    claude::cli::UsageWindow {
                        kind: claude::cli::UsageWindowKind::WeeklyModel,
                        label: Some(String::from("Fable")),
                        percent: Some(37.0),
                        resets_at: Some(2_000_100_000),
                    },
                ],
                extra: None,
            }),
        )));
        {
            let mut ui = simulator(Size::new(900.0, 600.0), super::view(&s));
            assert!(ui.find(labels::SETTINGS_USAGE_PLAN_TEAM).is_ok());
            assert!(ui.find(labels::SETTINGS_USAGE_WINDOW_SESSION).is_ok());
            assert!(ui.find(labels::SETTINGS_USAGE_WINDOW_WEEKLY).is_ok());
            assert!(ui.find("Fable").is_ok());
            assert!(ui.find("4% usado").is_ok());
            assert!(ui.find("63% usado").is_ok());
            assert!(ui.find("37% usado").is_ok());
        }
    }
}
