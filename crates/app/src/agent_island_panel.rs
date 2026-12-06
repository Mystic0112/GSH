//! Painel expandido da ilha de agentes (`agent_island_panel.dart` no Flutter)
//! com faixa de aviso (`Alert`), cartão breve (`Card`) e abas "Agentes",
//! "Lembretes" (lembretes com repetição/adiamento + timers regressivos) e
//! "Arquivos" (gaveta de cópias recebidas por drag-and-drop).
//!
//! Na aba "Agentes", exibe as seções na ordem exata do Flutter:
//! 1. Erro tipado do servidor de status (se o `StatusServer` falhou ao subir)
//! 2. "Pedem permissão" (`IslandAgentState::AskingPermission`)
//! 3. "Esperando você" (`IslandAgentState::Waiting`)
//! 4. "Terminaram" (`IslandAgentState::Finished`)
//! 5. "Trabalhando" (`IslandAgentState::Working`)
//!
//! Dimensões, raio, sombra e opacidade do conteúdo vêm do motor de movimento
//! ([`IslandPanelMotion`]) para que a forma lidere e o conteúdo siga sem piscar.

use iced::widget::{
    button, column, container, mouse_area, row, scrollable, svg, text, text_input, tooltip, Space,
};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length, Shrink, Theme, Vector};

use crate::agent_status::IslandServerError;
use crate::clock;
use crate::file_icons;
use crate::island::{
    color_accent, color_border2, color_error, color_online, color_panel, color_panel2,
    color_panel3, color_text, color_text2, color_text3, color_warn, lerp_color, scale_color_alpha,
    AlertSource, DrawerFile, IslandAgent, IslandAgentState, IslandAlert, IslandCardNotice,
    IslandMsg, IslandPanelMotion, IslandPanelTab, IslandSizeState, IslandTimer, PermissionDecision,
    Reminder, ReminderFormState, ReminderRepeat, SnoozeDuration, TimerFormState, TimerStatus,
};
use crate::{labels, theme};
use gsh_core::status::AgentHarness;
use gsh_ipc::whatsapp::PendingSend;

/// Dados completos consumidos para renderizar o painel/aviso/cartão da ilha.
#[derive(Debug, Clone, Copy)]
pub struct IslandPanelData<'a> {
    pub agents: &'a [IslandAgent],
    pub whatsapp: &'a [PendingSend],
    pub whatsapp_busy: bool,
    pub server_error: Option<&'a IslandServerError>,
    pub active_tab: IslandPanelTab,
    pub active_alert: Option<&'a IslandAlert>,
    pub card_notice: Option<&'a IslandCardNotice>,
    pub reminders: &'a [Reminder],
    pub timers: &'a [IslandTimer],
    pub drawer_files: &'a [DrawerFile],
    pub reminder_form: Option<&'a ReminderFormState>,
    pub timer_form: Option<&'a TimerFormState>,
    pub media: Option<&'a crate::media_session::MediaTrack>,
    pub media_artwork: Option<&'a iced::widget::image::Handle>,
    pub now_ms: u64,
}

/// Estilo de opacidade e pulso propagado para os itens internos do painel.
#[derive(Debug, Clone, Copy)]
struct ContentPaint {
    opacity: f32,
    dot_scale: f32,
    dot_alpha: f32,
}

impl ContentPaint {
    fn from_motion(motion: IslandPanelMotion) -> Self {
        Self {
            opacity: motion.content_opacity.clamp(0.0, 1.0),
            dot_scale: motion.status_dot_scale,
            dot_alpha: motion.status_dot_alpha,
        }
    }

    fn fade(self, color: Color) -> Color {
        scale_color_alpha(color, self.opacity)
    }
}

/// Renderiza o painel aberto da ilha já assentado (compatibilidade direta com
/// chamadas sem estado animado).
pub fn view_panel<'a>(
    agents: &'a [IslandAgent],
    server_error: Option<&'a IslandServerError>,
) -> Element<'a, IslandMsg> {
    view_panel_with_motion(
        agents,
        server_error,
        IslandPanelMotion::settled_expanded(agents, server_error.is_some()),
    )
}

/// Renderiza o painel (ou faixa de aviso / cartão) com dados apenas de agentes
/// (compatibilidade com chamadas do F1).
pub fn view_panel_with_motion<'a>(
    agents: &'a [IslandAgent],
    server_error: Option<&'a IslandServerError>,
    motion: IslandPanelMotion,
) -> Element<'a, IslandMsg> {
    view_panel_full(
        IslandPanelData {
            agents,
            whatsapp: &[],
            whatsapp_busy: false,
            server_error,
            active_tab: IslandPanelTab::Agents,
            active_alert: None,
            card_notice: None,
            reminders: &[],
            timers: &[],
            drawer_files: &[],
            reminder_form: None,
            timer_form: None,
            media: None,
            media_artwork: None,
            now_ms: 0,
        },
        motion,
    )
}

/// Renderiza o painel completo (ou faixa de aviso / cartão) aplicando geometria,
/// sombra, anel de alerta e opacidade do motor de movimento.
pub fn view_panel_full<'a>(
    data: IslandPanelData<'a>,
    motion: IslandPanelMotion,
) -> Element<'a, IslandMsg> {
    let paint = ContentPaint::from_motion(motion);
    let shape = motion.shape;
    let has_server_error = data.server_error.is_some();

    let inner: Element<'a, IslandMsg> = if paint.opacity <= 0.01 {
        Space::new().width(Fill).height(Fill).into()
    } else {
        match motion.size_state {
            IslandSizeState::Alert => view_alert_content(data, paint),
            IslandSizeState::Card => view_card_content(data, paint),
            IslandSizeState::Expanded | IslandSizeState::Idle => view_expanded_content(data, paint),
        }
    };

    let width = shape.width.max(1.0);
    let height = shape.height.max(1.0);
    let radius = shape.radius.clamp(0.0, height / 2.0);
    let alert_ring = motion.alert_ring;
    let has_alert_border = (data.active_alert.is_some()
        && motion.size_state == IslandSizeState::Alert)
        || (data.card_notice.is_some_and(|n| n.is_warning)
            && motion.size_state == IslandSizeState::Card);

    let panel_box = container(inner)
        .width(Length::Fixed(width))
        .height(Length::Fixed(height))
        .style(move |_: &Theme| {
            let (border_color, border_width) = match alert_ring {
                Some(ring) if ring.alpha > 0.01 => {
                    let tint = if has_server_error {
                        color_error()
                    } else {
                        color_warn()
                    };
                    (lerp_color(color_border2(), tint, ring.alpha), 1.5)
                }
                _ if has_alert_border => (color_warn(), 1.25),
                _ => (color_border2(), 1.0),
            };
            let shadow_base = theme::palette().shadow;
            container::Style {
                background: Some(Background::Color(color_panel())),
                border: Border {
                    color: border_color,
                    width: border_width,
                    radius: radius.into(),
                },
                shadow: crate::tokens::shadow(
                    Color {
                        a: shape.shadow_alpha.clamp(0.0, 1.0),
                        ..shadow_base
                    },
                    Vector::new(0.0, shape.shadow_offset_y.max(0.0)),
                    shape.shadow_blur.max(0.0),
                ),
                ..Default::default()
            }
        });

    // Absorve cliques dentro do painel para não acionar o fechamento do backdrop.
    mouse_area(panel_box).into()
}

/// Conteúdo compacto da faixa de aviso (`~470 x 52`).
fn view_alert_content<'a>(
    data: IslandPanelData<'a>,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    if let Some(err) = data.server_error {
        let line = row![
            status_dot(color_error(), true, paint),
            container(
                text(err.display_message())
                    .size(theme::SIZE_LABEL)
                    .color(paint.fade(color_text()))
            )
            .width(Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        return container(line)
            .width(Fill)
            .height(Fill)
            .padding([0, 14])
            .center_y(Fill)
            .into();
    }

    if let Some(alert) = data.active_alert {
        return container(alert_banner_row(alert, paint))
            .width(Fill)
            .height(Fill)
            .padding([0, 14])
            .center_y(Fill)
            .into();
    }

    if let Some(media) = data.media {
        return container(media_controls(media, data.media_artwork, paint))
            .width(Fill)
            .height(Fill)
            .padding([0, 12])
            .center_y(Fill)
            .into();
    }

    let featured = data.agents.iter().max_by_key(|a| a.state);

    let body: Element<'a, IslandMsg> = if let Some(agent) = featured {
        let (dot_color, pulses, show_go) = match agent.state {
            IslandAgentState::AskingPermission | IslandAgentState::Waiting => {
                (color_warn(), true, true)
            }
            IslandAgentState::Working => (color_accent(), true, false),
            IslandAgentState::Finished => (color_online(), false, false),
        };
        agent_row(agent, dot_color, show_go, false, pulses, paint)
    } else {
        text(labels::ISLAND_EMPTY)
            .size(crate::tokens::TypeRole::Px13.size())
            .color(paint.fade(color_text3()))
            .into()
    };

    container(body)
        .width(Fill)
        .height(Fill)
        .padding([0, 12])
        .center_y(Fill)
        .into()
}

fn media_controls<'a>(
    media: &'a crate::media_session::MediaTrack,
    artwork: Option<&iced::widget::image::Handle>,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let artwork: Element<'a, IslandMsg> = if let Some(handle) = artwork {
        iced::widget::image(handle.clone())
            .width(38)
            .height(38)
            .into()
    } else {
        container(
            text(labels::ICON_MUSIC_NOTE)
                .font(theme::FONT_ICON)
                .size(crate::tokens::TypeRole::Px18.size())
                .color(paint.fade(color_accent())),
        )
        .width(38)
        .height(38)
        .center_x(Fill)
        .center_y(Fill)
        .style(|_| container::Style {
            background: Some(color_panel2().into()),
            border: Border {
                radius: crate::tokens::Radius::Px6.px().into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
    };
    let identity = column![
        text(media.title.clone())
            .size(crate::tokens::TypeRole::Px12.size())
            .color(paint.fade(color_text())),
        text(media.artist.clone())
            .size(crate::tokens::TypeRole::Px11.size())
            .color(paint.fade(color_text3())),
    ]
    .spacing(2)
    .width(Fill);
    let controls = row![
        icon_action_button(labels::ICON_SKIP_PREVIOUS, IslandMsg::MediaPrevious, paint),
        icon_action_button(
            if media.playing {
                labels::ICON_PAUSE
            } else {
                labels::ICON_PLAY_ARROW
            },
            IslandMsg::MediaPlayPause,
            paint
        ),
        icon_action_button(labels::ICON_SKIP_NEXT, IslandMsg::MediaNext, paint),
    ]
    .spacing(2)
    .align_y(Alignment::Center);
    row![artwork, identity, controls]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
}

/// Linha de aviso de lembrete/timer com texto e botões Adiar (5/10/30m) + Concluir.
fn alert_banner_row<'a>(alert: &'a IslandAlert, paint: ContentPaint) -> Element<'a, IslandMsg> {
    let icon = match alert.source {
        AlertSource::Reminder { .. } => labels::ICON_ALARM,
        AlertSource::Timer { .. } => labels::ICON_TIMER,
    };
    let summary = if alert.body.is_empty() {
        alert.title.clone()
    } else {
        format!("{}: {}", alert.title, alert.body)
    };
    let mut r = row![
        text(icon)
            .font(theme::FONT_ICON)
            .size(crate::tokens::TypeRole::Px16.size())
            .color(paint.fade(color_warn())),
        container(
            text(summary)
                .size(crate::tokens::TypeRole::Px12_5.size())
                .color(paint.fade(color_text()))
        )
        .width(Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if alert.can_snooze {
        r = r
            .push(action_button(
                labels::ISLAND_ACTION_SNOOZE,
                IslandMsg::AlertSnooze {
                    alert_id: alert.id.clone(),
                    duration: SnoozeDuration::Min5,
                },
                AskButtonKind::Outline,
                paint,
            ))
            .push(compact_chip_button(
                labels::ISLAND_SNOOZE_10M_SHORT,
                IslandMsg::AlertSnooze {
                    alert_id: alert.id.clone(),
                    duration: SnoozeDuration::Min10,
                },
                paint,
            ))
            .push(compact_chip_button(
                labels::ISLAND_SNOOZE_30M_SHORT,
                IslandMsg::AlertSnooze {
                    alert_id: alert.id.clone(),
                    duration: SnoozeDuration::Min30,
                },
                paint,
            ));
    }

    r = r.push(action_button(
        labels::ISLAND_ACTION_COMPLETE,
        IslandMsg::AlertComplete(alert.id.clone()),
        AskButtonKind::Primary,
        paint,
    ));

    r.into()
}

/// Conteúdo do cartão intermediário (`~420–560 x 38–110`).
fn view_card_content<'a>(data: IslandPanelData<'a>, paint: ContentPaint) -> Element<'a, IslandMsg> {
    if let Some(notice) = data.card_notice {
        let (notice_icon, icon_color) = if notice.is_warning {
            (labels::ICON_WARNING_AMBER, color_warn())
        } else {
            (labels::ICON_CHECK_CIRCLE, color_online())
        };
        let content = row![
            text(notice_icon)
                .font(theme::FONT_ICON)
                .size(crate::tokens::TypeRole::Px17.size())
                .color(paint.fade(icon_color)),
            column![
                text(notice.title.clone())
                    .font(theme::font_title())
                    .size(crate::tokens::TypeRole::Px12.size())
                    .color(paint.fade(color_text())),
                text(notice.body.clone())
                    .size(crate::tokens::TypeRole::Px12.size())
                    .color(paint.fade(color_text2())),
            ]
            .spacing(2)
            .width(Fill),
            icon_action_button(labels::ICON_CLOSE, IslandMsg::DismissCard, paint),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        return container(content)
            .width(Fill)
            .height(Fill)
            .padding([8, 14])
            .center_y(Fill)
            .into();
    }

    let mut items: Vec<Element<'a, IslandMsg>> = Vec::new();
    if let Some(err) = data.server_error {
        items.push(error_card(err, paint));
    } else if let Some(asking) = data
        .agents
        .iter()
        .find(|a| a.state == IslandAgentState::AskingPermission)
    {
        items.push(ask_card(asking, paint));
    } else if !data.agents.is_empty() {
        for agent in data.agents.iter().take(2) {
            let (dot_color, pulses, show_go) = match agent.state {
                IslandAgentState::AskingPermission | IslandAgentState::Waiting => {
                    (color_warn(), true, true)
                }
                IslandAgentState::Working => (color_accent(), true, false),
                IslandAgentState::Finished => (color_online(), false, false),
            };
            items.push(agent_row(agent, dot_color, show_go, true, pulses, paint));
        }
    } else {
        items.push(
            container(
                text(labels::ISLAND_EMPTY)
                    .size(crate::tokens::TypeRole::Px13.size())
                    .color(paint.fade(color_text3())),
            )
            .padding([4, 8])
            .into(),
        );
    }

    scrollable(column(items).spacing(4).padding([6, 10]))
        .width(Fill)
        .height(Fill)
        .into()
}

/// Conteúdo completo do painel expandido (`~780 x 300–520`) com abas "Agentes",
/// "Lembretes" e "Arquivos".
fn view_expanded_content<'a>(
    data: IslandPanelData<'a>,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let active_reminders = data.reminders.iter().filter(|r| !r.completed).count();
    let active_timers = data
        .timers
        .iter()
        .filter(|t| t.status != TimerStatus::Finished)
        .count();
    let tab_bar = view_tab_bar(
        data.active_tab,
        data.agents.len(),
        active_reminders.saturating_add(active_timers),
        data.drawer_files.len(),
        paint,
    );

    let body: Element<'a, IslandMsg> = match data.active_tab {
        IslandPanelTab::Agents => view_agents_tab(data, paint),
        IslandPanelTab::Reminders => view_reminders_tab(data, paint),
        IslandPanelTab::Files => view_files_tab(data, paint),
    };

    let mut content = column![];
    if let Some(media) = data.media {
        content = content.push(media_controls(media, data.media_artwork, paint));
    }
    content
        .push(tab_bar)
        .push(body)
        .spacing(4)
        .width(Fill)
        .height(Fill)
        .padding([8, 10])
        .into()
}

fn view_tab_bar<'a>(
    active_tab: IslandPanelTab,
    agent_count: usize,
    reminder_count: usize,
    file_count: usize,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let agents_label = labels::format_island_tab_count(labels::ISLAND_TAB_AGENTS, agent_count);
    let reminders_label =
        labels::format_island_tab_count(labels::ISLAND_TAB_REMINDERS, reminder_count);
    let files_label = labels::format_island_tab_count(labels::ISLAND_TAB_FILES, file_count);

    let bar = row![
        tab_pill_button(
            agents_label,
            active_tab == IslandPanelTab::Agents,
            IslandMsg::SelectPanelTab(IslandPanelTab::Agents),
            paint,
        ),
        tab_pill_button(
            reminders_label,
            active_tab == IslandPanelTab::Reminders,
            IslandMsg::SelectPanelTab(IslandPanelTab::Reminders),
            paint,
        ),
        tab_pill_button(
            files_label,
            active_tab == IslandPanelTab::Files,
            IslandMsg::SelectPanelTab(IslandPanelTab::Files),
            paint,
        ),
        Space::new().width(Fill),
        icon_action_button(labels::ICON_CLOSE, IslandMsg::ClosePanel, paint),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    container(bar).width(Fill).padding([0, 2]).into()
}

fn tab_pill_button<'a>(
    label: String,
    active: bool,
    msg: IslandMsg,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    button(
        text(label)
            .font(theme::font_title())
            .size(crate::tokens::TypeRole::Px11_5.size())
            .color(paint.fade(if active { color_text() } else { color_text3() })),
    )
    .padding([5, 10])
    .on_press(msg)
    .style(move |_: &Theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = if active {
            Some(Background::Color(paint.fade(color_panel3())))
        } else if hovered {
            Some(Background::Color(paint.fade(color_panel2())))
        } else {
            None
        };
        button::Style {
            background: bg,
            text_color: paint.fade(if active { color_text() } else { color_text3() }),
            border: Border {
                color: if active {
                    paint.fade(color_border2())
                } else {
                    Color::TRANSPARENT
                },
                width: if active { 1.0 } else { 0.0 },
                radius: crate::tokens::Radius::Px7.px().into(),
            },
            ..Default::default()
        }
    })
    .into()
}

/// Aba "Agentes" na ordem exata do Flutter.
fn view_agents_tab<'a>(data: IslandPanelData<'a>, paint: ContentPaint) -> Element<'a, IslandMsg> {
    let asking: Vec<&IslandAgent> = data
        .agents
        .iter()
        .filter(|a| a.state == IslandAgentState::AskingPermission)
        .collect();
    let waiting: Vec<&IslandAgent> = data
        .agents
        .iter()
        .filter(|a| a.state == IslandAgentState::Waiting)
        .collect();
    let finished: Vec<&IslandAgent> = data
        .agents
        .iter()
        .filter(|a| a.state == IslandAgentState::Finished)
        .collect();
    let working: Vec<&IslandAgent> = data
        .agents
        .iter()
        .filter(|a| a.state == IslandAgentState::Working)
        .collect();

    let mut sections: Vec<Element<'a, IslandMsg>> = Vec::new();

    if let Some(alert) = data.active_alert {
        sections.push(
            container(alert_banner_row(alert, paint))
                .width(Fill)
                .padding([8, 10])
                .style(move |_: &Theme| container::Style {
                    background: Some(Background::Color(paint.fade(color_panel2()))),
                    border: Border {
                        color: paint.fade(theme::WARN_BORDER),
                        width: 1.0,
                        radius: crate::tokens::Radius::Px8.px().into(),
                    },
                    ..Default::default()
                })
                .into(),
        );
    }

    if let Some(err) = data.server_error {
        sections.push(section_header(
            labels::SECTION_STATUS_ERROR,
            color_error(),
            paint,
        ));
        sections.push(error_card(err, paint));
    }

    if !asking.is_empty() || !data.whatsapp.is_empty() {
        sections.push(section_header(labels::SECTION_ASKS, color_warn(), paint));
        for pending in data.whatsapp {
            sections.push(whatsapp_ask_card(pending, data.whatsapp_busy, paint));
        }
        for agent in asking {
            sections.push(ask_card(agent, paint));
        }
    }

    if !waiting.is_empty() {
        sections.push(section_header(labels::SECTION_WAITING, color_warn(), paint));
        for agent in waiting {
            sections.push(agent_row(agent, color_warn(), true, false, true, paint));
        }
    }

    if !finished.is_empty() {
        sections.push(section_header(
            labels::SECTION_FINISHED,
            color_online(),
            paint,
        ));
        for agent in finished {
            sections.push(agent_row(agent, color_online(), false, false, false, paint));
        }
    }

    if !working.is_empty() {
        sections.push(section_header(
            labels::SECTION_WORKING,
            color_accent(),
            paint,
        ));
        for agent in working {
            sections.push(agent_row(agent, color_accent(), false, true, true, paint));
        }
    }

    if sections.is_empty() {
        sections.push(
            container(
                text(labels::ISLAND_EMPTY)
                    .size(crate::tokens::TypeRole::Px13.size())
                    .color(paint.fade(color_text3())),
            )
            .padding(8)
            .into(),
        );
    }

    scrollable(column(sections).spacing(2).padding([2, 0]))
        .width(Fill)
        .height(Fill)
        .into()
}

/// Aba "Lembretes": criação/controle de timers e CRUD completo de lembretes.
fn view_reminders_tab<'a>(
    data: IslandPanelData<'a>,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let mut sections: Vec<Element<'a, IslandMsg>> = Vec::new();

    if let Some(alert) = data.active_alert {
        sections.push(
            container(alert_banner_row(alert, paint))
                .width(Fill)
                .padding([8, 10])
                .style(move |_: &Theme| container::Style {
                    background: Some(Background::Color(paint.fade(color_panel2()))),
                    border: Border {
                        color: paint.fade(theme::WARN_BORDER),
                        width: 1.0,
                        radius: crate::tokens::Radius::Px8.px().into(),
                    },
                    ..Default::default()
                })
                .into(),
        );
    }

    // --- Seção Timers ---
    sections.push(section_header(
        labels::ISLAND_SECTION_TIMERS,
        color_accent(),
        paint,
    ));
    sections.push(view_timer_creator(data.timer_form, paint));
    if data.timers.is_empty() {
        sections.push(
            container(
                text(labels::ISLAND_TIMER_EMPTY)
                    .size(crate::tokens::TypeRole::Px12.size())
                    .color(paint.fade(color_text3())),
            )
            .padding([4, 8])
            .into(),
        );
    } else {
        for timer in data.timers {
            sections.push(view_timer_row(timer, data.now_ms, paint));
        }
    }

    // --- Seção Lembretes ---
    sections.push(section_header(
        labels::ISLAND_SECTION_REMINDERS,
        color_warn(),
        paint,
    ));
    sections.push(view_reminder_form(data.reminder_form, paint));
    if data.reminders.is_empty() {
        sections.push(
            container(
                text(labels::ISLAND_REMINDER_EMPTY)
                    .size(crate::tokens::TypeRole::Px12.size())
                    .color(paint.fade(color_text3())),
            )
            .padding([4, 8])
            .into(),
        );
    } else {
        for rem in data.reminders {
            sections.push(view_reminder_row(rem, paint));
        }
    }

    scrollable(column(sections).spacing(6).padding([2, 0]))
        .width(Fill)
        .height(Fill)
        .into()
}

/// Aba "Arquivos": gaveta de cópias recebidas por drag-and-drop na ilha.
///
/// Limite conhecido do winit: o backend de janela não suporta arrastar arquivo
/// de volta daqui para outro aplicativo; a saída dos itens é feita por clique
/// (anexar ao chat ativo, inserir caminho no terminal ativo ou copiar caminho).
fn view_files_tab<'a>(data: IslandPanelData<'a>, paint: ContentPaint) -> Element<'a, IslandMsg> {
    let mut sections: Vec<Element<'a, IslandMsg>> = Vec::new();

    if let Some(notice) = data.card_notice {
        sections.push(card_notice_banner(notice, paint));
    }

    sections.push(section_header(
        labels::ISLAND_SECTION_FILES,
        color_accent(),
        paint,
    ));

    if data.drawer_files.is_empty() {
        let empty = row![
            text(labels::ICON_FOLDER_OPEN)
                .font(theme::FONT_ICON)
                .size(crate::tokens::TypeRole::Px18.size())
                .color(paint.fade(color_text3())),
            column![
                text(labels::ISLAND_DRAWER_EMPTY)
                    .size(crate::tokens::TypeRole::Px12_5.size())
                    .color(paint.fade(color_text2())),
                text(labels::ISLAND_DRAWER_EMPTY_HINT)
                    .size(crate::tokens::TypeRole::Px11.size())
                    .color(paint.fade(color_text3())),
            ]
            .spacing(2)
            .width(Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        sections.push(
            container(empty)
                .width(Fill)
                .padding([12, 12])
                .style(move |_: &Theme| container::Style {
                    background: Some(Background::Color(paint.fade(color_panel2()))),
                    border: Border {
                        color: paint.fade(color_border2()),
                        width: 1.0,
                        radius: crate::tokens::Radius::Px8.px().into(),
                    },
                    ..Default::default()
                })
                .into(),
        );
    } else {
        for file in data.drawer_files {
            sections.push(view_drawer_file_row(file, paint));
        }
    }

    scrollable(column(sections).spacing(6).padding([2, 0]))
        .width(Fill)
        .height(Fill)
        .into()
}

fn card_notice_banner<'a>(
    notice: &'a IslandCardNotice,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let (icon, icon_color, border_color) = if notice.is_warning {
        (labels::ICON_WARNING_AMBER, color_warn(), theme::WARN_BORDER)
    } else {
        (labels::ICON_CHECK_CIRCLE, color_online(), color_border2())
    };
    let content = row![
        text(icon)
            .font(theme::FONT_ICON)
            .size(crate::tokens::TypeRole::Px15.size())
            .color(paint.fade(icon_color)),
        container(
            text(format!("{}: {}", notice.title, notice.body))
                .size(crate::tokens::TypeRole::Px12.size())
                .color(paint.fade(color_text()))
        )
        .width(Fill),
        icon_action_button(labels::ICON_CLOSE, IslandMsg::DismissCard, paint),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    container(content)
        .width(Fill)
        .padding([6, 10])
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(paint.fade(color_panel2()))),
            border: Border {
                color: paint.fade(border_color),
                width: 1.0,
                radius: crate::tokens::Radius::Px8.px().into(),
            },
            ..Default::default()
        })
        .into()
}

fn view_drawer_file_row<'a>(file: &'a DrawerFile, paint: ContentPaint) -> Element<'a, IslandMsg> {
    let icon = file_icons::view_sized_opacity(&file.name, false, false, 16.0, paint.opacity);
    let size_text = labels::format_drawer_file_size(file.size_bytes);
    let date_text = clock::format_short_date_time(file.added_at_ms);
    let meta = format!("{size_text} · {date_text}");

    let info = column![
        text(file.name.clone())
            .size(crate::tokens::TypeRole::Px12_5.size())
            .color(paint.fade(color_text())),
        text(meta)
            .font(theme::FONT_MONO)
            .size(crate::tokens::TypeRole::Px11.size())
            .color(paint.fade(color_text3())),
    ]
    .spacing(2)
    .width(Fill);

    let actions = row![
        icon_label_action_button(
            labels::ICON_CHAT,
            labels::ISLAND_DRAWER_ACTION_CHAT,
            IslandMsg::DrawerAttachToChat(file.id.clone()),
            AskButtonKind::Primary,
            paint,
        ),
        icon_label_action_button(
            labels::ICON_TERMINAL,
            labels::ISLAND_DRAWER_ACTION_TERMINAL,
            IslandMsg::DrawerAttachToTerminal(file.id.clone()),
            AskButtonKind::Outline,
            paint,
        ),
        icon_label_action_button(
            labels::ICON_CONTENT_COPY,
            labels::ISLAND_DRAWER_ACTION_COPY_PATH,
            IslandMsg::DrawerCopyPath(file.id.clone()),
            AskButtonKind::Outline,
            paint,
        ),
        icon_label_action_button(
            labels::ICON_DELETE,
            labels::ISLAND_DRAWER_ACTION_REMOVE,
            IslandMsg::DrawerRemove(file.id.clone()),
            AskButtonKind::Ghost,
            paint,
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    let line = row![icon, info, actions]
        .spacing(8)
        .align_y(Alignment::Center);

    container(line)
        .width(Fill)
        .padding([6, 10])
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(paint.fade(color_panel2()))),
            border: Border {
                color: paint.fade(color_border2()),
                width: 1.0,
                radius: crate::tokens::Radius::Px8.px().into(),
            },
            ..Default::default()
        })
        .into()
}

fn view_timer_creator<'a>(
    form: Option<&'a TimerFormState>,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let label_val: &'a str = form.map_or("", |f| f.label.as_str());
    let dur_val: &'a str = form.map_or("", |f| f.duration.as_str());

    let presets = row![
        compact_chip_button(
            labels::ISLAND_TIMER_PRESET_1M,
            IslandMsg::TimerQuickStart(60),
            paint
        ),
        compact_chip_button(
            labels::ISLAND_TIMER_PRESET_5M,
            IslandMsg::TimerQuickStart(5 * 60),
            paint
        ),
        compact_chip_button(
            labels::ISLAND_TIMER_PRESET_10M,
            IslandMsg::TimerQuickStart(10 * 60),
            paint
        ),
        compact_chip_button(
            labels::ISLAND_TIMER_PRESET_15M,
            IslandMsg::TimerQuickStart(15 * 60),
            paint
        ),
        compact_chip_button(
            labels::ISLAND_TIMER_PRESET_25M,
            IslandMsg::TimerQuickStart(25 * 60),
            paint
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let inputs = row![
        text_input(labels::ISLAND_TIMER_LABEL_HINT, label_val)
            .on_input(IslandMsg::TimerLabelChanged)
            .on_submit(IslandMsg::TimerSubmit)
            .size(crate::tokens::TypeRole::Px12.size())
            .padding([5, 8])
            .width(Fill)
            .style(move |t, s| panel_input_style(t, s, paint)),
        text_input(labels::ISLAND_TIMER_DURATION_HINT, dur_val)
            .on_input(IslandMsg::TimerDurationChanged)
            .on_submit(IslandMsg::TimerSubmit)
            .size(crate::tokens::TypeRole::Px12.size())
            .padding([5, 8])
            .width(Length::Fixed(110.0))
            .style(move |t, s| panel_input_style(t, s, paint)),
        action_button(
            labels::ISLAND_TIMER_START,
            IslandMsg::TimerSubmit,
            AskButtonKind::Primary,
            paint,
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut box_col = column![presets, inputs].spacing(6);
    if let Some(err) = form.and_then(|f| f.error) {
        box_col = box_col.push(
            text(err)
                .size(crate::tokens::TypeRole::Px11_5.size())
                .color(paint.fade(color_error())),
        );
    }

    container(box_col)
        .width(Fill)
        .padding([8, 10])
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(paint.fade(color_panel2()))),
            border: Border {
                color: paint.fade(color_border2()),
                width: 1.0,
                radius: crate::tokens::Radius::Px8.px().into(),
            },
            ..Default::default()
        })
        .into()
}

fn view_timer_row<'a>(
    timer: &'a IslandTimer,
    now_ms: u64,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let rem_secs = timer.remaining_at(now_ms);
    let countdown = labels::format_timer_countdown(rem_secs);
    let paused = timer.status == TimerStatus::Paused;
    let finished = timer.status == TimerStatus::Finished;

    let mut line = row![
        text(labels::ICON_TIMER)
            .font(theme::FONT_ICON)
            .size(crate::tokens::TypeRole::Px15.size())
            .color(paint.fade(if finished {
                color_warn()
            } else if paused {
                color_text3()
            } else {
                color_accent()
            })),
        container(
            text(timer.label.clone())
                .size(crate::tokens::TypeRole::Px12_5.size())
                .color(paint.fade(if paused { color_text2() } else { color_text() }))
        )
        .width(Fill),
        text(countdown)
            .font(theme::FONT_MONO)
            .size(crate::tokens::TypeRole::Px12_5.size())
            .color(paint.fade(if finished {
                color_warn()
            } else if paused {
                color_text3()
            } else {
                color_text()
            })),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if paused {
        line = line.push(
            text(labels::ISLAND_TIMER_PAUSED_TAG)
                .size(crate::tokens::TypeRole::Px11.size())
                .color(paint.fade(color_text3())),
        );
    }

    if !finished {
        let toggle_label = if paused {
            labels::ISLAND_TIMER_RESUME
        } else {
            labels::ISLAND_TIMER_PAUSE
        };
        line = line.push(action_button(
            toggle_label,
            IslandMsg::TimerTogglePause(timer.id.clone()),
            AskButtonKind::Outline,
            paint,
        ));
    }

    line = line.push(action_button(
        labels::ISLAND_TIMER_CANCEL,
        IslandMsg::TimerCancel(timer.id.clone()),
        AskButtonKind::Ghost,
        paint,
    ));

    container(line)
        .width(Fill)
        .padding([6, 10])
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(paint.fade(color_panel2()))),
            border: Border {
                color: paint.fade(if finished {
                    theme::WARN_BORDER
                } else {
                    color_border2()
                }),
                width: 1.0,
                radius: crate::tokens::Radius::Px8.px().into(),
            },
            ..Default::default()
        })
        .into()
}

fn view_reminder_form<'a>(
    form: Option<&'a ReminderFormState>,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let text_val: &'a str = form.map_or("", |f| f.text.as_str());
    let date_val: &'a str = form.map_or("", |f| f.date.as_str());
    let time_val: &'a str = form.map_or("", |f| f.time.as_str());
    let repeat = form.map_or(ReminderRepeat::None, |f| f.repeat);
    let alarm = form.is_none_or(|f| f.alarm);
    let editing = form.is_some_and(|f| f.editing_id.is_some());

    let line1 = row![
        text_input(labels::ISLAND_REMINDER_TEXT_HINT, text_val)
            .on_input(IslandMsg::ReminderTextChanged)
            .on_submit(IslandMsg::ReminderSubmit)
            .size(crate::tokens::TypeRole::Px12.size())
            .padding([5, 8])
            .width(Fill)
            .style(move |t, s| panel_input_style(t, s, paint)),
        text_input(labels::ISLAND_REMINDER_DATE_HINT, date_val)
            .on_input(IslandMsg::ReminderDateChanged)
            .on_submit(IslandMsg::ReminderSubmit)
            .size(crate::tokens::TypeRole::Px12.size())
            .padding([5, 8])
            .width(Length::Fixed(130.0))
            .style(move |t, s| panel_input_style(t, s, paint)),
        text_input(labels::ISLAND_REMINDER_TIME_HINT, time_val)
            .on_input(IslandMsg::ReminderTimeChanged)
            .on_submit(IslandMsg::ReminderSubmit)
            .size(crate::tokens::TypeRole::Px12.size())
            .padding([5, 8])
            .width(Length::Fixed(72.0))
            .style(move |t, s| panel_input_style(t, s, paint)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut line2 = row![
        toggle_chip_button(
            labels::ISLAND_REPEAT_NONE,
            repeat == ReminderRepeat::None,
            IslandMsg::ReminderRepeatSelected(ReminderRepeat::None),
            paint,
        ),
        toggle_chip_button(
            labels::ISLAND_REPEAT_DAILY,
            repeat == ReminderRepeat::Daily,
            IslandMsg::ReminderRepeatSelected(ReminderRepeat::Daily),
            paint,
        ),
        toggle_chip_button(
            labels::ISLAND_REPEAT_WEEKLY,
            repeat == ReminderRepeat::Weekly,
            IslandMsg::ReminderRepeatSelected(ReminderRepeat::Weekly),
            paint,
        ),
        toggle_chip_button(
            labels::ISLAND_REMINDER_ALARM,
            alarm,
            IslandMsg::ReminderAlarmToggled(!alarm),
            paint,
        ),
        Space::new().width(Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if editing {
        line2 = line2.push(action_button(
            labels::ISLAND_REMINDER_CANCEL_EDIT,
            IslandMsg::ReminderCancelEdit,
            AskButtonKind::Ghost,
            paint,
        ));
    }
    line2 = line2.push(action_button(
        if editing {
            labels::ISLAND_REMINDER_SAVE
        } else {
            labels::ISLAND_REMINDER_ADD
        },
        IslandMsg::ReminderSubmit,
        AskButtonKind::Primary,
        paint,
    ));

    let mut form_col = column![line1, line2].spacing(6);
    if let Some(err) = form.and_then(|f| f.error) {
        form_col = form_col.push(
            text(err)
                .size(crate::tokens::TypeRole::Px11_5.size())
                .color(paint.fade(color_error())),
        );
    }

    container(form_col)
        .width(Fill)
        .padding([8, 10])
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(paint.fade(color_panel2()))),
            border: Border {
                color: paint.fade(color_border2()),
                width: 1.0,
                radius: crate::tokens::Radius::Px8.px().into(),
            },
            ..Default::default()
        })
        .into()
}

fn view_reminder_row<'a>(rem: &'a Reminder, paint: ContentPaint) -> Element<'a, IslandMsg> {
    let icon = if rem.alarm {
        labels::ICON_ALARM
    } else {
        labels::ICON_SCHEDULE
    };
    let icon_color = if rem.completed {
        color_text3()
    } else if rem.alarm {
        color_warn()
    } else {
        color_text2()
    };
    let repeat_label = match rem.repeat {
        ReminderRepeat::None => None,
        ReminderRepeat::Daily => Some(labels::ISLAND_REPEAT_DAILY),
        ReminderRepeat::Weekly => Some(labels::ISLAND_REPEAT_WEEKLY),
    };
    let when = clock::format_short_date_time(rem.due_at_ms);

    let mut meta = row![text(when)
        .font(theme::FONT_MONO)
        .size(crate::tokens::TypeRole::Px11.size())
        .color(paint.fade(color_text3()))]
    .spacing(6)
    .align_y(Alignment::Center);

    if let Some(rep) = repeat_label {
        meta = meta
            .push(
                text(labels::ICON_REPEAT)
                    .font(theme::FONT_ICON)
                    .size(crate::tokens::TypeRole::Px12.size())
                    .color(paint.fade(color_text3())),
            )
            .push(
                text(rep)
                    .size(crate::tokens::TypeRole::Px11.size())
                    .color(paint.fade(color_text3())),
            );
    }

    let info = column![
        text(rem.text.clone())
            .size(crate::tokens::TypeRole::Px12_5.size())
            .color(paint.fade(if rem.completed {
                color_text3()
            } else {
                color_text()
            })),
        meta,
    ]
    .spacing(2)
    .width(Fill);

    let mut actions = row![].spacing(4).align_y(Alignment::Center);
    if !rem.completed {
        actions = actions
            .push(compact_chip_button(
                labels::ISLAND_SNOOZE_5M_SHORT,
                IslandMsg::ReminderSnooze {
                    id: rem.id.clone(),
                    duration: SnoozeDuration::Min5,
                },
                paint,
            ))
            .push(compact_chip_button(
                labels::ISLAND_SNOOZE_10M_SHORT,
                IslandMsg::ReminderSnooze {
                    id: rem.id.clone(),
                    duration: SnoozeDuration::Min10,
                },
                paint,
            ))
            .push(compact_chip_button(
                labels::ISLAND_SNOOZE_30M_SHORT,
                IslandMsg::ReminderSnooze {
                    id: rem.id.clone(),
                    duration: SnoozeDuration::Min30,
                },
                paint,
            ))
            .push(icon_action_button(
                labels::ICON_CHECK,
                IslandMsg::ReminderComplete(rem.id.clone()),
                paint,
            ));
    }
    actions = actions
        .push(icon_action_button(
            labels::ICON_EDIT,
            IslandMsg::ReminderStartEdit(rem.id.clone()),
            paint,
        ))
        .push(icon_action_button(
            labels::ICON_DELETE,
            IslandMsg::ReminderDelete(rem.id.clone()),
            paint,
        ));

    let line = row![
        text(icon)
            .font(theme::FONT_ICON)
            .size(crate::tokens::TypeRole::Px15.size())
            .color(paint.fade(icon_color)),
        info,
        actions,
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    container(line)
        .width(Fill)
        .padding([6, 10])
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(paint.fade(color_panel2()))),
            border: Border {
                color: paint.fade(color_border2()),
                width: 1.0,
                radius: crate::tokens::Radius::Px8.px().into(),
            },
            ..Default::default()
        })
        .into()
}

fn panel_input_style(
    _: &Theme,
    status: text_input::Status,
    paint: ContentPaint,
) -> text_input::Style {
    let focused = matches!(status, text_input::Status::Focused { .. });
    text_input::Style {
        background: Background::Color(paint.fade(color_panel())),
        border: Border {
            color: paint.fade(if focused {
                color_accent()
            } else {
                color_border2()
            }),
            width: 1.0,
            radius: crate::tokens::Radius::Px6.px().into(),
        },
        icon: paint.fade(color_text3()),
        placeholder: paint.fade(color_text3()),
        value: paint.fade(color_text()),
        selection: paint.fade(theme::palette().accent_soft),
    }
}

fn toggle_chip_button<'a>(
    label: &'static str,
    selected: bool,
    msg: IslandMsg,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    button(text(label).size(crate::tokens::TypeRole::Px11_5.size()))
        .width(Shrink)
        .padding([3, 8])
        .on_press(msg)
        .style(move |_: &Theme, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(paint.fade(if selected {
                    color_accent()
                } else if hovered {
                    color_panel3()
                } else {
                    color_panel()
                }))),
                text_color: paint.fade(if selected {
                    theme::ON_ACCENT
                } else {
                    color_text2()
                }),
                border: Border {
                    color: paint.fade(if selected {
                        color_accent()
                    } else {
                        color_border2()
                    }),
                    width: 1.0,
                    radius: crate::tokens::Radius::Px6.px().into(),
                },
                ..Default::default()
            }
        })
        .into()
}

fn compact_chip_button<'a>(
    label: &'static str,
    msg: IslandMsg,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    button(
        text(label)
            .font(theme::FONT_MONO)
            .size(crate::tokens::TypeRole::Px11.size()),
    )
    .width(Shrink)
    .padding([3, 7])
    .on_press(msg)
    .style(move |_: &Theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(paint.fade(if hovered {
                color_panel3()
            } else {
                color_panel()
            }))),
            text_color: paint.fade(color_text2()),
            border: Border {
                color: paint.fade(color_border2()),
                width: 1.0,
                radius: crate::tokens::Radius::Px6.px().into(),
            },
            ..Default::default()
        }
    })
    .into()
}

fn icon_action_button<'a>(
    icon: &'static str,
    msg: IslandMsg,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    button(
        text(icon)
            .font(theme::FONT_ICON)
            .size(crate::tokens::TypeRole::Px14.size())
            .color(paint.fade(color_text2())),
    )
    .width(Shrink)
    .padding([4, 6])
    .on_press(msg)
    .style(move |_: &Theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: hovered.then(|| Background::Color(paint.fade(color_panel3()))),
            text_color: paint.fade(color_text2()),
            border: Border {
                radius: crate::tokens::Radius::Px6.px().into(),
                ..Default::default()
            },
            ..Default::default()
        }
    })
    .into()
}

/// Card de erro tipado do servidor de status na ilha (`theme::palette().error`).
fn error_card<'a>(error: &IslandServerError, paint: ContentPaint) -> Element<'a, IslandMsg> {
    let line = row![
        status_dot(color_error(), true, paint),
        container(
            text(error.display_message())
                .size(theme::SIZE_LABEL)
                .color(paint.fade(color_text2()))
        )
        .width(Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    container(line)
        .width(Fill)
        .padding([8, 10])
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(paint.fade(color_panel2()))),
            border: Border {
                color: paint.fade(color_error()),
                width: 1.0,
                radius: crate::tokens::Radius::Px8.px().into(),
            },
            ..Default::default()
        })
        .into()
}

/// Cabeçalho de seção do painel (`_Header` em `agent_island_panel.dart`).
fn section_header<'a>(label: &str, color: Color, paint: ContentPaint) -> Element<'a, IslandMsg> {
    container(
        text(label.to_uppercase())
            .font(theme::font_title())
            .size(crate::tokens::TypeRole::Px10_5.size())
            .color(paint.fade(color)),
    )
    .padding([5, 8])
    .into()
}

/// Bolinha de estado à esquerda do nome do agente (`_Leading` em
/// `agent_island_panel.dart`), com pulso opcional de ~1 s quando ativo.
fn status_dot<'a>(color: Color, pulses: bool, paint: ContentPaint) -> Element<'a, IslandMsg> {
    let scale = if pulses { paint.dot_scale } else { 1.0 };
    let alpha = if pulses {
        paint.dot_alpha * paint.opacity
    } else {
        paint.opacity
    };
    let diameter = (7.0 * scale).clamp(4.0, 12.0);
    let dot_color = scale_color_alpha(color, alpha);
    let dot = container(Space::new().width(diameter).height(diameter)).style(move |_: &Theme| {
        container::Style {
            background: Some(Background::Color(dot_color)),
            border: Border {
                radius: (diameter / 2.0).into(),
                ..Default::default()
            },
            ..Default::default()
        }
    });
    container(dot)
        .width(Length::Fixed(16.0))
        .height(Length::Fixed(16.0))
        .center_x(Length::Fixed(16.0))
        .center_y(Length::Fixed(16.0))
        .into()
}

fn harness_mark<'a>(
    harness: Option<AgentHarness>,
    color: Color,
    pulses: bool,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let asset: Option<&'static [u8]> = match harness {
        Some(AgentHarness::Claude) => {
            Some(include_bytes!("../assets/harness_icons/claudecode.svg"))
        }
        Some(AgentHarness::Codex) => Some(include_bytes!("../assets/harness_icons/codex.svg")),
        Some(AgentHarness::Pi) => Some(include_bytes!("../assets/harness_icons/pi.svg")),
        None => None,
    };
    let mark: Element<'a, IslandMsg> = if let Some(bytes) = asset {
        svg(crate::file_icons::embedded_svg(bytes))
            .width(Length::Fixed(14.0))
            .height(Length::Fixed(14.0))
            .into()
    } else {
        status_dot(color, pulses, paint)
    };
    container(mark)
        .width(Length::Fixed(16.0))
        .height(Length::Fixed(16.0))
        .center_x(Length::Fixed(16.0))
        .center_y(Length::Fixed(16.0))
        .into()
}

/// Linha com nome do agente e workspace (`_Title` em `agent_island_panel.dart`).
fn title_row<'a>(
    title: &str,
    workspace: &str,
    compact: bool,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let title_size = if compact { 12.5 } else { 13.0 };
    let title_color = paint.fade(if compact { color_text2() } else { color_text() });
    let mut r =
        row![container(text(title.to_string()).size(title_size).color(title_color)).width(Fill)]
            .align_y(Alignment::Center);

    if !workspace.is_empty() {
        r = r.push(
            container(
                text(labels::island_workspace_label(workspace))
                    .size(crate::tokens::TypeRole::Px11_5.size())
                    .wrapping(text::Wrapping::None)
                    .color(paint.fade(color_text3())),
            )
            .width(Length::Fixed(120.0))
            .padding([0, 4]),
        );
    }
    r.into()
}

/// Linha clicável de agente nas seções "Esperando você", "Terminaram" e
/// "Trabalhando" (`_AgentRow` em `agent_island_panel.dart`).
fn agent_row<'a>(
    agent: &IslandAgent,
    color: Color,
    show_go_to_tab: bool,
    compact: bool,
    pulses: bool,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let mut line = row![
        harness_mark(agent.harness, color, pulses, paint),
        title_row(&agent.name, &agent.workspace, compact, paint),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if show_go_to_tab {
        line = line.push(
            text(labels::ACTION_GO_TO_TAB)
                .size(crate::tokens::TypeRole::Px12.size())
                .color(paint.fade(color_warn())),
        );
    }

    let v_pad = if compact { 4 } else { 7 };
    button(line)
        .width(Fill)
        .padding([v_pad, 8])
        .on_press(IslandMsg::RevealTab(agent.tab_id.clone()))
        .style(move |_: &Theme, status| {
            let bg = match status {
                button::Status::Hovered | button::Status::Pressed => {
                    Some(Background::Color(paint.fade(color_panel3())))
                }
                _ => None,
            };
            button::Style {
                background: bg,
                text_color: paint.fade(color_text()),
                border: Border {
                    radius: crate::tokens::Radius::Px7.px().into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        })
        .into()
}

/// Card de pedido de permissão na seção "Pedem permissão" (`_AskCard` em
/// `agent_island_panel.dart`).
fn ask_card<'a>(agent: &IslandAgent, paint: ContentPaint) -> Element<'a, IslandMsg> {
    let header = row![
        harness_mark(agent.harness, color_warn(), true, paint),
        title_row(&agent.name, &agent.workspace, false, paint),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut card = column![header].spacing(8);
    let mut actions = row![].spacing(6).align_y(Alignment::Center);
    let terminal = if let Some(ask) = &agent.ask {
        let tool_line = labels::format_tool_line(&ask.tool_name, &ask.input_summary);
        card = card.push(permission_preview(tool_line, paint));
        let decide = |decision| IslandMsg::DecidePermission {
            ask_id: ask.id.clone(),
            decision,
        };
        actions = actions.push(action_button(
            labels::ACTION_ALLOW,
            decide(PermissionDecision::Allow),
            AskButtonKind::Primary,
            paint,
        ));
        if let Some(rule) = &ask.always_rule {
            card = card.push(
                text(format!("{}: {rule}", labels::ACTION_ALWAYS))
                    .size(theme::SIZE_LABEL)
                    .color(paint.fade(color_text2())),
            );
            actions = actions.push(tooltip(
                action_button(
                    labels::ACTION_ALWAYS,
                    decide(PermissionDecision::AllowAlways),
                    AskButtonKind::Outline,
                    paint,
                ),
                text(format!("{}{rule}", labels::ALWAYS_TOOLTIP_PREFIX))
                    .size(crate::tokens::TypeRole::Px11.size()),
                tooltip::Position::Bottom,
            ));
        }
        actions = actions.push(action_button(
            labels::ACTION_DENY,
            decide(PermissionDecision::Deny),
            AskButtonKind::Outline,
            paint,
        ));
        decide(PermissionDecision::Pass)
    } else {
        IslandMsg::RevealTab(agent.tab_id.clone())
    };
    card = card.push(actions.push(tooltip(
        action_button(
            labels::ACTION_IN_TERMINAL,
            terminal,
            AskButtonKind::Ghost,
            paint,
        ),
        text(labels::ACTION_IN_TERMINAL_TOOLTIP).size(crate::tokens::TypeRole::Px11.size()),
        tooltip::Position::Bottom,
    )));

    permission_card(card, paint)
}

fn whatsapp_ask_card<'a>(
    ask: &'a PendingSend,
    busy: bool,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let header = row![
        status_dot(color_warn(), true, paint),
        title_row(labels::WHATSAPP_PENDING_TITLE, "", false, paint),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let decide = |send| {
        (!busy).then(|| IslandMsg::WhatsAppDecide {
            id: ask.id.clone(),
            send,
        })
    };
    let actions = row![
        action_button(
            labels::CHAT_SEND,
            decide(true),
            AskButtonKind::Primary,
            paint
        ),
        action_button(
            labels::ACTION_DENY,
            decide(false),
            AskButtonKind::Outline,
            paint
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    permission_card(
        column![
            header,
            text(labels::whatsapp_destination(&ask.chat))
                .size(theme::SIZE_LABEL)
                .color(paint.fade(color_text2())),
            permission_preview(ask.text.clone(), paint),
            actions,
        ]
        .spacing(8),
        paint,
    )
}

fn permission_preview<'a>(value: String, paint: ContentPaint) -> Element<'a, IslandMsg> {
    container(
        text(value)
            .font(theme::FONT_MONO)
            .size(theme::SIZE_LABEL)
            .wrapping(text::Wrapping::WordOrGlyph)
            .color(paint.fade(color_text2())),
    )
    .width(Fill)
    .padding([6, 8])
    .style(move |_: &Theme| container::Style {
        background: Some(Background::Color(paint.fade(color_panel3()))),
        border: Border {
            radius: crate::tokens::Radius::Px6.px().into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .into()
}

fn permission_card<'a>(
    card: iced::widget::Column<'a, IslandMsg>,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    container(card)
        .width(Fill)
        .padding(10)
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(paint.fade(color_panel2()))),
            border: Border {
                color: paint.fade(theme::WARN_BORDER),
                width: 1.0,
                radius: crate::tokens::Radius::Px9.px().into(),
            },
            ..Default::default()
        })
        .into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AskButtonKind {
    Primary,
    Outline,
    Ghost,
}

fn icon_label_action_button<'a>(
    icon: &'static str,
    label: &'static str,
    msg: IslandMsg,
    kind: AskButtonKind,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    let content = row![
        text(icon)
            .font(theme::FONT_ICON)
            .size(crate::tokens::TypeRole::Px13.size()),
        text(label).size(crate::tokens::TypeRole::Px11_5.size()),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    button(content)
        .width(Shrink)
        .padding([4, 8])
        .on_press(msg)
        .style(move |_: &Theme, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            match kind {
                AskButtonKind::Primary => button::Style {
                    background: Some(Background::Color(paint.fade(if hovered {
                        theme::ACCENT_HOVER
                    } else {
                        color_accent()
                    }))),
                    text_color: paint.fade(theme::ON_ACCENT),
                    border: Border {
                        radius: crate::tokens::Radius::Px6.px().into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                AskButtonKind::Outline => button::Style {
                    background: Some(Background::Color(paint.fade(if hovered {
                        color_panel3()
                    } else {
                        color_panel()
                    }))),
                    text_color: paint.fade(color_text()),
                    border: Border {
                        color: paint.fade(color_border2()),
                        width: 1.0,
                        radius: crate::tokens::Radius::Px6.px().into(),
                    },
                    ..Default::default()
                },
                AskButtonKind::Ghost => button::Style {
                    background: if hovered {
                        Some(Background::Color(paint.fade(color_panel3())))
                    } else {
                        None
                    },
                    text_color: paint.fade(color_text2()),
                    border: Border {
                        radius: crate::tokens::Radius::Px6.px().into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            }
        })
        .into()
}

fn action_button<'a>(
    label: &'static str,
    msg: impl Into<Option<IslandMsg>>,
    kind: AskButtonKind,
    paint: ContentPaint,
) -> Element<'a, IslandMsg> {
    button(text(label).size(theme::SIZE_LABEL))
        .width(Shrink)
        .padding([4, 10])
        .on_press_maybe(msg.into())
        .style(move |_: &Theme, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            if status == button::Status::Disabled {
                return button::Style {
                    text_color: paint.fade(color_text3()),
                    ..Default::default()
                };
            }
            match kind {
                AskButtonKind::Primary => button::Style {
                    background: Some(Background::Color(paint.fade(if hovered {
                        theme::ACCENT_HOVER
                    } else {
                        color_accent()
                    }))),
                    text_color: paint.fade(theme::ON_ACCENT),
                    border: Border {
                        radius: crate::tokens::Radius::Px6.px().into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                AskButtonKind::Outline => button::Style {
                    background: Some(Background::Color(paint.fade(if hovered {
                        color_panel3()
                    } else {
                        color_panel2()
                    }))),
                    text_color: paint.fade(color_text()),
                    border: Border {
                        color: paint.fade(color_border2()),
                        width: 1.0,
                        radius: crate::tokens::Radius::Px6.px().into(),
                    },
                    ..Default::default()
                },
                AskButtonKind::Ghost => button::Style {
                    background: if hovered {
                        Some(Background::Color(paint.fade(color_panel3())))
                    } else {
                        None
                    },
                    text_color: paint.fade(color_text2()),
                    border: Border {
                        radius: crate::tokens::Radius::Px6.px().into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            }
        })
        .into()
}
