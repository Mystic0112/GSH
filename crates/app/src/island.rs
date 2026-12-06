//! Ilha de agentes no topo da janela e painel expansível (`agent_island.dart` e
//! `agent_island_panel.dart` do app Flutter), com motor de movimento estilo
//! entalhe (Dynamic Island):
//!
//! - Pílula no topo, centralizada, desenhada em `iced::widget::canvas` com o
//!   gorila na pose do estado mais prioritário e os contadores por estado.
//! - Motor de forma (`ShapeTween`) interpolando largura, altura, raio e sombra
//!   com mola subamortecida com overshoot (~0,45 s; largura ~25% e altura ~20%
//!   além do alvo; raio e sombra em ease simples).
//! - Coreografia "forma lidera, conteúdo segue" (conteúdo da pílula some em
//!   ~0,2 s; conteúdo expandido aparece em ~0,25 s após atraso de ~0,1 s).
//! - Microinterações de hover/press (0,12–0,15 s), anel de alerta (3 pulsos em
//!   ~0,6 s) e ponto de status pulsando em loop (~1 s quando ativo).
//! - Modo reduzido de acessibilidade: sem overshoot nem pulso, apenas fade curto.
//! - Assinatura de frames (`window::frames`) ligada apenas enquanto houver
//!   animação ativa; ilha parada = zero custo.

pub use gsh_config::island_store::{
    default_island_drawer_dir, default_island_state_path, drawer_dir_for_state_path,
    load_island_state, save_island_state, DrawerFile, DrawerImportError, DueIslandEvent,
    IslandStateDoc, IslandStoreError, IslandTimer, Reminder, ReminderRepeat, SnoozeDuration,
    TimerStatus, DRAWER_DIR_NAME, MAX_DRAWER_FILE_BYTES,
};
use gsh_core::status::{AgentHarness, HookEvent, StatusUpdate, TurnStatus};
use iced::time::{Duration, Instant};
use iced::widget::canvas::{self, Action, Event, Path, Stroke};
use iced::widget::text;
use iced::{
    alignment, border, mouse, window, Color, Element, Length, Point, Rectangle, Renderer, Size,
    Subscription, Theme,
};
use std::path::PathBuf;

#[path = "island_whatsapp.rs"]
mod whatsapp;
use whatsapp::WhatsAppQueue;

use crate::agent_island_panel::{self, IslandPanelData};
use crate::agent_status::{now_epoch_ms, IslandServerError};
use crate::clock;
use crate::gorilla::{draw_gorilla_alpha, GorillaMood, GORILLA_HEIGHT, GORILLA_WIDTH};
use crate::labels;
use crate::theme;

// Paleta da ilha e do painel (reexportada de `crate::theme` — fonte única de tokens).
pub fn color_bg() -> Color {
    theme::palette().bg
}
pub fn color_panel() -> Color {
    theme::palette().panel
}
pub fn color_panel2() -> Color {
    theme::palette().panel2
}
pub fn color_panel3() -> Color {
    theme::palette().panel3
}
pub fn color_border() -> Color {
    theme::palette().border
}
pub fn color_border2() -> Color {
    theme::palette().border2
}
pub fn color_text() -> Color {
    theme::palette().text
}
pub fn color_text2() -> Color {
    theme::palette().text2
}
pub fn color_text3() -> Color {
    theme::palette().text3
}
pub fn color_accent() -> Color {
    theme::palette().accent
}
pub fn color_ok() -> Color {
    theme::palette().ok
}
pub fn color_warn() -> Color {
    theme::palette().warn
}
pub fn color_error() -> Color {
    theme::palette().error
}
pub fn color_online() -> Color {
    theme::palette().online
}
pub const COLOR_SHADOW: Color = theme::SHADOW;

// --- Dimensões calibráveis por estado de tamanho ---

/// Ocioso (pílula na topbar): altura 36, raio 18.
pub const ISLAND_IDLE_HEIGHT: f32 = 36.0;
pub const ISLAND_IDLE_RADIUS: f32 = 18.0;
pub const ISLAND_IDLE_SHADOW_BLUR: f32 = 0.0;
pub const ISLAND_IDLE_SHADOW_OFFSET_Y: f32 = 0.0;
pub const ISLAND_IDLE_SHADOW_ALPHA: f32 = 0.0;

/// Aviso rápido (~470 x 52, cápsula com raio 26).
pub const ISLAND_ALERT_WIDTH: f32 = 470.0;
pub const ISLAND_ALERT_HEIGHT: f32 = 52.0;
pub const ISLAND_ALERT_RADIUS: f32 = 26.0;
pub const ISLAND_ALERT_SHADOW_BLUR: f32 = 14.0;
pub const ISLAND_ALERT_SHADOW_OFFSET_Y: f32 = 4.0;
pub const ISLAND_ALERT_SHADOW_ALPHA: f32 = 0.28;

/// Cartão intermediário (~420–560 x 38–110, raio 24–28).
pub const ISLAND_CARD_MIN_WIDTH: f32 = 420.0;
pub const ISLAND_CARD_MAX_WIDTH: f32 = 560.0;
pub const ISLAND_CARD_DEFAULT_WIDTH: f32 = 480.0;
pub const ISLAND_CARD_MIN_HEIGHT: f32 = 38.0;
pub const ISLAND_CARD_MAX_HEIGHT: f32 = 110.0;
pub const ISLAND_CARD_DEFAULT_HEIGHT: f32 = 76.0;
pub const ISLAND_CARD_MIN_RADIUS: f32 = 24.0;
pub const ISLAND_CARD_MAX_RADIUS: f32 = 28.0;
pub const ISLAND_CARD_DEFAULT_RADIUS: f32 = 26.0;
pub const ISLAND_CARD_SHADOW_BLUR: f32 = 16.0;
pub const ISLAND_CARD_SHADOW_OFFSET_Y: f32 = 5.0;
pub const ISLAND_CARD_SHADOW_ALPHA: f32 = 0.30;

/// Painel aberto (~780 x 300–520, raio 30).
pub const ISLAND_EXPANDED_WIDTH: f32 = 780.0;
pub const ISLAND_EXPANDED_MIN_HEIGHT: f32 = 300.0;
pub const ISLAND_EXPANDED_MAX_HEIGHT: f32 = 520.0;
pub const ISLAND_EXPANDED_DEFAULT_HEIGHT: f32 = 380.0;
pub const ISLAND_EXPANDED_RADIUS: f32 = 30.0;
pub const ISLAND_EXPANDED_SHADOW_BLUR: f32 = 18.0;
pub const ISLAND_EXPANDED_SHADOW_OFFSET_Y: f32 = 0.0;
pub const ISLAND_EXPANDED_SHADOW_ALPHA: f32 = 0.36;

/// Altura da pílula ociosa na topbar.
pub const PILL_HEIGHT: f32 = ISLAND_IDLE_HEIGHT;
/// Raio da borda da pílula ociosa na topbar.
pub const PILL_RADIUS: f32 = ISLAND_IDLE_RADIUS;
/// Altura do canvas da pílula dentro da topbar (`46px` menos a hairline de `1px`),
/// mantendo folga simétrica de `4px` acima e abaixo da pílula de `36px` para o
/// anel de alerta e microinterações sem deslocar o centro vertical (`23px`).
const PILL_CANVAS_HEIGHT: f32 = 44.0;
/// Padding horizontal interno da pílula (`EdgeInsets.symmetric(horizontal: 9)`).
pub const PILL_PADDING_H: f32 = 9.0;
/// Largura base da pílula ociosa (apenas o gorila + paddings horizontais).
pub const PILL_BASE_WIDTH: f32 = PILL_PADDING_H * 2.0 + GORILLA_WIDTH;
/// Largura discreta no modo "só quando há algo" quando não há atividade.
pub const PILL_DISCREET_WIDTH: f32 = PILL_BASE_WIDTH;
/// Teto de largura da pílula ociosa com chips normais.
pub const PILL_IDLE_MAX_WIDTH: f32 = 340.0;
/// Teto maior da pílula ociosa quando há cartão/destaque ativo.
pub const PILL_HIGHLIGHT_MAX_WIDTH: f32 = 420.0;
/// Dimensões da pílula no estado "quente" durante arraste de arquivo por cima.
pub const ISLAND_DROP_HOT_WIDTH: f32 = 240.0;
pub const ISLAND_DROP_HOT_HEIGHT: f32 = 42.0;
pub const ISLAND_DROP_HOT_RADIUS: f32 = 21.0;
/// Duração da troca suave (crossfade) entre chip de relógio e alarme (ms).
pub const CHIP_CROSSFADE_DURATION_MS: f32 = 220.0;
/// Intervalo de alternância automática entre relógio e próximo alarme (segundos).
pub const CLOCK_ALARM_SWAP_INTERVAL_SECS: u64 = 6;
/// Duração do cartão intermediário de confirmação curta antes de fechar sozinho (ms).
pub const CARD_AUTO_DISMISS_MS: u64 = 3_500;
/// Largura nominal do painel aberto.
pub const PANEL_WIDTH: f32 = ISLAND_EXPANDED_WIDTH;

/// Espaço à esquerda de cada contador na pílula (`EdgeInsets.only(left: 8)`).
const COUNT_LEFT_GAP: f32 = 8.0;
/// Diâmetro da bolinha de estado na pílula (`width: 7, height: 7`).
const COUNT_DOT_SIZE: f32 = 7.0;
/// Espaço entre a bolinha e o número (`SizedBox(width: 4)`).
const COUNT_TEXT_GAP: f32 = 4.0;
/// Largura por dígito do contador em `Font::MONOSPACE` 12px.
const COUNT_DIGIT_WIDTH: f32 = 7.5;

// --- Curvas, tempos e efeitos do motor de movimento ---

/// Duração da mola de forma (largura, altura, raio e sombra) em milissegundos (~0,45 s).
pub const SHAPE_ANIM_DURATION_MS: f32 = 450.0;
/// Overshoot da mola de largura (~25% além do alvo).
pub const WIDTH_SPRING_OVERSHOOT: f32 = 0.25;
/// Overshoot da mola de altura (~20% além do alvo).
pub const HEIGHT_SPRING_OVERSHOOT: f32 = 0.20;
/// Piso mínimo seguro de largura durante recolhimento com overshoot.
const MIN_SAFE_WIDTH: f32 = GORILLA_WIDTH + PILL_PADDING_H;
/// Piso mínimo seguro de altura durante recolhimento com overshoot.
const MIN_SAFE_HEIGHT: f32 = GORILLA_HEIGHT + 3.0;

/// Duração do fade-out do conteúdo da pílula ao expandir (~0,2 s).
pub const PILL_CONTENT_FADE_MS: f32 = 200.0;
/// Atraso antes do conteúdo expandido começar a aparecer (~0,1 s).
pub const EXPANDED_CONTENT_DELAY_MS: f32 = 100.0;
/// Duração do fade-in do conteúdo expandido (~0,25 s).
pub const EXPANDED_CONTENT_FADE_MS: f32 = 250.0;

/// Duração do fade curto em modo reduzido de acessibilidade (~0,12 s).
pub const REDUCED_FADE_DURATION_MS: f32 = 120.0;

/// Duração das microinterações de hover (0,12–0,15 s).
pub const HOVER_ANIM_DURATION_MS: f32 = 140.0;
/// Duração das microinterações de clique/press (0,12–0,15 s).
pub const PRESS_ANIM_DURATION_MS: f32 = 120.0;
/// Variação sutil de escala no hover.
pub const HOVER_SCALE_DELTA: f32 = 0.025;
/// Compressão sutil de escala durante o press.
pub const PRESS_SCALE_DELTA: f32 = -0.035;

/// Número de pulsos do anel de alerta.
pub const ALERT_RING_PULSES: u32 = 3;
/// Duração total dos 3 pulsos do anel de alerta (~0,6 s).
pub const ALERT_RING_DURATION_MS: f32 = 600.0;
/// Expansão radial máxima do anel de alerta em pixels lógicos (`36 + 2*4 = 44`).
pub const ALERT_RING_MAX_SPREAD: f32 = 4.0;
/// Opacidade máxima do anel de alerta.
pub const ALERT_RING_MAX_ALPHA: f32 = 0.75;

/// Período do loop de pulso do ponto de status quando ativo (~1 s).
pub const STATUS_DOT_PULSE_PERIOD_MS: f32 = 1_000.0;
/// Amplitude de escala do ponto de status pulsando (`1.0 ± 0.20`).
pub const STATUS_DOT_PULSE_SCALE_AMPLITUDE: f32 = 0.20;
/// Opacidade mínima do ponto de status durante o pulso.
pub const STATUS_DOT_MIN_ALPHA: f32 = 0.55;

/// Duração do festejo (`GorillaMood::Cheer`) quando um agente termina
/// (`Duration(milliseconds: 1400)` em `agent_island.dart`).
pub const CHEER_DURATION_MS: u64 = 1_400;
/// Folga para o cursor cruzar da pílula ao painel, igual ao Flutter.
pub const HOVER_LEAVE_DELAY_MS: u64 = 180;

/// Estado de tamanho/apresentação da ilha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandSizeState {
    /// Pílula compacta ociosa na topbar (`altura 36, raio 18`).
    Idle,
    /// Faixa de aviso rápido (`~470 x 52, raio 26`).
    Alert,
    /// Cartão intermediário (`~420–560 x 38–110, raio 24–28`).
    Card,
    /// Painel aberto completo (`~780 x 300–520, raio 30`).
    Expanded,
}

/// Estado de um agente exibido na ilha, ordenado do menos prioritário para o
/// mais prioritário:
/// `AskingPermission > Waiting > Working > Finished`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum IslandAgentState {
    /// Terminou o turno e ainda não foi visto.
    Finished,
    /// Trabalhando no turno.
    Working,
    /// Esperando resposta ou ação do usuário.
    Waiting,
    /// Pedindo permissão de ferramenta.
    AskingPermission,
}

impl IslandAgentState {
    /// Converte um [`TurnStatus`] e [`HookEvent`] vindos do `gsh-core` no estado
    /// correspondente da ilha, sem reimplementar a máquina de turno.
    pub fn from_turn_status(
        status: TurnStatus,
        event: Option<&HookEvent>,
        unseen_finish: bool,
    ) -> Option<Self> {
        match status {
            TurnStatus::Waiting => {
                if matches!(event, Some(HookEvent::PermissionRequest)) {
                    Some(IslandAgentState::AskingPermission)
                } else {
                    Some(IslandAgentState::Waiting)
                }
            }
            TurnStatus::Working => Some(IslandAgentState::Working),
            TurnStatus::Idle => {
                if unseen_finish {
                    Some(IslandAgentState::Finished)
                } else {
                    None
                }
            }
        }
    }

    /// Converte um [`StatusUpdate`] do `gsh-core` no estado da ilha.
    pub fn from_status_update(update: &StatusUpdate, unseen_finish: bool) -> Option<Self> {
        Self::from_turn_status(update.status, update.event.as_ref(), unseen_finish)
    }
}

/// Decisão tomada pelo usuário num card da seção "Pedem permissão"
/// (`AgentPermissionDecision` no Flutter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    AllowAlways,
    Deny,
    Pass,
}

/// Dados do pedido de permissão de uma ferramenta (`AgentPermissionAsk` no
/// Flutter).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionAsk {
    pub id: String,
    pub tool_name: String,
    pub input_summary: String,
    pub input: serde_json::Value,
    pub always_rule: Option<String>,
}

/// Um agente listado na ilha (`IslandAgent` no Flutter).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IslandAgent {
    pub tab_id: String,
    pub name: String,
    pub workspace: String,
    pub state: IslandAgentState,
    pub harness: Option<AgentHarness>,
    pub ask: Option<PermissionAsk>,
}

impl IslandAgent {
    pub fn new(
        tab_id: impl Into<String>,
        name: impl Into<String>,
        workspace: impl Into<String>,
        state: IslandAgentState,
    ) -> Self {
        Self {
            tab_id: tab_id.into(),
            name: name.into(),
            workspace: workspace.into(),
            state,
            harness: None,
            ask: None,
        }
    }

    pub fn with_harness(mut self, harness: AgentHarness) -> Self {
        self.harness = Some(harness);
        self
    }

    pub fn with_ask(mut self, ask: PermissionAsk) -> Self {
        self.ask = Some(ask);
        self
    }
}

/// Contadores de agentes por estado para a pílula e para o painel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IslandCounts {
    pub asking: usize,
    pub waiting: usize,
    pub working: usize,
    pub finished: usize,
}

impl IslandCounts {
    pub fn from_agents(agents: &[IslandAgent]) -> Self {
        let mut counts = Self::default();
        for agent in agents {
            match agent.state {
                IslandAgentState::AskingPermission => {
                    counts.asking = counts.asking.saturating_add(1);
                }
                IslandAgentState::Waiting => {
                    counts.waiting = counts.waiting.saturating_add(1);
                }
                IslandAgentState::Working => {
                    counts.working = counts.working.saturating_add(1);
                }
                IslandAgentState::Finished => {
                    counts.finished = counts.finished.saturating_add(1);
                }
            }
        }
        counts
    }

    /// Contador âmbar exibido na pílula: soma quem espera por você e quem pede
    /// permissão (`count(waiting) + asks.length` em `agent_island.dart`).
    pub fn waiting_badge(&self) -> usize {
        self.waiting.saturating_add(self.asking)
    }

    /// Indica se há ao menos um agente ativo trabalhando ou esperando ação.
    pub fn has_active_pulse(&self) -> bool {
        self.working > 0 || self.waiting_badge() > 0
    }
}

/// Retorna o estado mais importante presente na lista de agentes, seguindo a
/// prioridade: `AskingPermission > Waiting > Working > Finished`.
pub fn top_agent_state(agents: &[IslandAgent]) -> Option<IslandAgentState> {
    agents.iter().map(|a| a.state).max()
}

/// Escolhe a pose do gorila (`GorillaMood`) pela ordem de prioridade dos
/// estados (`pedindo permissão > esperando você > trabalhando > terminou`) e
/// pelo estado de expansão/festejo (`_mood` em `agent_island.dart`).
pub fn choose_gorilla_mood(agents: &[IslandAgent], expanded: bool, cheering: bool) -> GorillaMood {
    match top_agent_state(agents) {
        Some(IslandAgentState::AskingPermission | IslandAgentState::Waiting) => GorillaMood::Wave,
        Some(_) if cheering => GorillaMood::Cheer,
        Some(IslandAgentState::Working) => GorillaMood::Typing,
        Some(IslandAgentState::Finished) => {
            if expanded {
                GorillaMood::Breathe
            } else {
                GorillaMood::Rest
            }
        }
        None => GorillaMood::Sleep,
    }
}

fn digit_count(n: usize) -> usize {
    if n == 0 {
        return 1;
    }
    let mut count = 0;
    let mut val = n;
    while val > 0 {
        count += 1;
        val /= 10;
    }
    count
}

fn single_counter_width(n: usize) -> f32 {
    COUNT_LEFT_GAP + COUNT_DOT_SIZE + COUNT_TEXT_GAP + (digit_count(n) as f32) * COUNT_DIGIT_WIDTH
}

const PILL_CHIP_MAX_LABEL_CHARS: usize = 20;
const PILL_CHIP_ESTIMATED_CHAR_WIDTH: f32 = 8.0;

fn compact_pill_chip_text(text: &str) -> String {
    let normalized: String = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    let mut chars = normalized.chars();
    let compact: String = chars.by_ref().take(PILL_CHIP_MAX_LABEL_CHARS).collect();
    if chars.next().is_some() {
        format!("{compact}…")
    } else {
        compact
    }
}

fn pill_chip_label_width(text: &str) -> f32 {
    text.chars().count() as f32 * PILL_CHIP_ESTIMATED_CHAR_WIDTH
}

fn media_chip_text(title: &str, artist: &str) -> String {
    let full = if artist.is_empty() || artist == title {
        title.to_owned()
    } else {
        format!("{title} · {artist}")
    };
    compact_pill_chip_text(&full)
}

fn measure_pill_label(value: &str, font: iced::Font) -> f32 {
    use iced::advanced::text::Paragraph as _;

    let paragraph = iced::advanced::graphics::text::Paragraph::with_text(
        iced::advanced::text::Text {
            content: value,
            bounds: Size::new(10_000.0, 100.0),
            size: theme::ISLAND_CHIP_TEXT_SIZE.into(),
            line_height: text::LineHeight::default(),
            font,
            align_x: text::Alignment::Left,
            align_y: alignment::Vertical::Center,
            shaping: text::Shaping::Basic,
            wrapping: text::Wrapping::None,
        },
    );
    paragraph.min_width()
}

fn truncate_media_to_width(text: &str, max_width: f32) -> String {
    let mut result = String::new();
    for character in text.chars() {
        let mut candidate = result.clone();
        candidate.push(character);
        if measure_pill_label(&candidate, theme::FONT_BODY) <= max_width {
            result = candidate;
        } else {
            break;
        }
    }
    if result.chars().count() < text.chars().count() && max_width > 0.0 {
        while !result.is_empty()
            && measure_pill_label(&format!("{result}…"), theme::FONT_BODY) > max_width
        {
            result.pop();
        }
        if measure_pill_label("…", theme::FONT_BODY) <= max_width {
            result.push('…');
        }
    }
    result
}

#[cfg(test)]
fn sequence_chip_rects(widths: &[f32], bounds: Rectangle, scale: f32) -> Vec<Rectangle> {
    let mut x = bounds.x;
    let mut rects = Vec::new();
    for width in widths {
        let scaled_width = *width * scale;
        if x + scaled_width > bounds.x + bounds.width {
            break;
        }
        rects.push(Rectangle {
            x,
            y: bounds.y,
            width: scaled_width,
            height: bounds.height,
        });
        x += scaled_width;
    }
    rects
}

/// Chip funcional exibido na pílula ociosa da ilha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PillChip {
    /// Status de agentes (bolinhas coloridas + contadores por estado).
    AgentStatus(IslandCounts),
    /// Relógio local (`HH:MM`).
    Clock(String),
    /// Próximo alarme/lembrete agendado (ícone + hora local `HH:MM`).
    NextAlarm { time_hhmm: String, label: String },
    /// Timer regressivo em andamento ou pausado.
    Timer { remaining_secs: u64, paused: bool },
    /// Contagem de arquivos guardados na gaveta da ilha (omitido quando vazia).
    DrawerFiles(usize),
    /// Faixa atual do player do sistema.
    Media {
        title: String,
        artist: String,
        playing: bool,
    },
}

/// Calcula a largura em pixels lógicos ocupada por um chip na pílula.
pub fn pill_chip_width(chip: &PillChip) -> f32 {
    match chip {
        PillChip::AgentStatus(counts) => {
            let mut w = 0.0;
            for n in [counts.working, counts.waiting_badge(), counts.finished] {
                if n > 0 {
                    w += single_counter_width(n);
                }
            }
            w
        }
        PillChip::Clock(hhmm) => {
            theme::ISLAND_CHIP_GAP
                + theme::ISLAND_CHIP_ICON_SIZE
                + theme::ISLAND_CHIP_INNER_GAP
                + measure_pill_label(hhmm, theme::FONT_MONO)
        }
        PillChip::NextAlarm { time_hhmm, .. } => {
            theme::ISLAND_CHIP_GAP
                + theme::ISLAND_CHIP_ICON_SIZE
                + theme::ISLAND_CHIP_INNER_GAP
                + measure_pill_label(time_hhmm, theme::FONT_MONO)
        }
        PillChip::Timer { remaining_secs, .. } => {
            let formatted = labels::format_timer_countdown(*remaining_secs);
            theme::ISLAND_CHIP_GAP
                + theme::ISLAND_CHIP_ICON_SIZE
                + theme::ISLAND_CHIP_INNER_GAP
                + measure_pill_label(&formatted, theme::FONT_MONO)
        }
        PillChip::DrawerFiles(count) => {
            theme::ISLAND_CHIP_GAP
                + theme::ISLAND_CHIP_ICON_SIZE
                + theme::ISLAND_CHIP_INNER_GAP
                + measure_pill_label(&count.to_string(), theme::FONT_MONO)
        }
        PillChip::Media { title, artist, .. } => {
            let text = media_chip_text(title, artist);
            theme::ISLAND_CHIP_GAP
                + theme::ISLAND_CHIP_ICON_SIZE
                + theme::ISLAND_CHIP_INNER_GAP
                + measure_pill_label(&text, theme::FONT_BODY)
        }
    }
}

/// Formata o caminho de uma cópia da gaveta para inserção no terminal ativo,
/// envolvendo em aspas quando houver espaço ou aspas no caminho.
pub fn format_path_for_terminal(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy();
    let needs_quotes =
        raw.chars().any(char::is_whitespace) || raw.contains('"') || raw.contains('\'');
    if !needs_quotes {
        return raw.into_owned();
    }
    #[cfg(windows)]
    {
        format!("\"{}\"", raw.replace('"', "\\\""))
    }
    #[cfg(not(windows))]
    {
        let escaped = raw
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('$', "\\$")
            .replace('`', "\\`");
        format!("\"{escaped}\"")
    }
}

/// Calcula a largura ociosa da pílula: base + soma da largura dos chips ativos,
/// com teto (`PILL_IDLE_MAX_WIDTH`, ou `PILL_HIGHLIGHT_MAX_WIDTH` quando há
/// destaque/cartão).
pub fn calculate_idle_pill_width(chips: &[PillChip], has_highlight: bool) -> f32 {
    let chips_sum: f32 = chips.iter().map(pill_chip_width).sum();
    let cap = if has_highlight {
        PILL_HIGHLIGHT_MAX_WIDTH
    } else {
        PILL_IDLE_MAX_WIDTH
    };
    (PILL_BASE_WIDTH + chips_sum).min(cap)
}

/// Calcula a largura alvo da pílula para os contadores atuais.
pub fn target_pill_width(counts: IslandCounts) -> f32 {
    let mut width = PILL_BASE_WIDTH;
    for n in [counts.working, counts.waiting_badge(), counts.finished] {
        if n > 0 {
            width += single_counter_width(n);
        }
    }
    width
}

/// Interpreta duração digitada pelo usuário para um timer:
/// - número simples (`"5"`, `"25"`) = minutos;
/// - sufixo `"s"` / `"m"` (`"45s"`, `"10m"`);
/// - `"MM:SS"` ou `"HH:MM:SS"`.
pub fn parse_timer_duration_secs(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(secs_str) = trimmed
        .strip_suffix('s')
        .or_else(|| trimmed.strip_suffix('S'))
    {
        let secs = secs_str.trim().parse::<u64>().ok()?;
        return (secs > 0).then_some(secs);
    }
    if let Some(mins_str) = trimmed
        .strip_suffix('m')
        .or_else(|| trimmed.strip_suffix('M'))
    {
        let mins = mins_str.trim().parse::<u64>().ok()?;
        return mins.checked_mul(60).filter(|&s| s > 0);
    }
    if trimmed.contains(':') {
        let mut parts = trimmed.split(':');
        let first = parts.next()?.trim().parse::<u64>().ok()?;
        let second = parts.next()?.trim().parse::<u64>().ok()?;
        if let Some(third_str) = parts.next() {
            if parts.next().is_some() {
                return None;
            }
            let third = third_str.trim().parse::<u64>().ok()?;
            if second >= 60 || third >= 60 {
                return None;
            }
            let total = first
                .checked_mul(3_600)?
                .checked_add(second.checked_mul(60)?)?
                .checked_add(third)?;
            return (total > 0).then_some(total);
        }
        if second >= 60 {
            return None;
        }
        let total = first.checked_mul(60)?.checked_add(second)?;
        return (total > 0).then_some(total);
    }
    let mins = trimmed.parse::<u64>().ok()?;
    mins.checked_mul(60).filter(|&s| s > 0)
}

/// Calcula dimensões calibradas para o estado [`IslandSizeState::Card`] dentro
/// das faixas `420–560 x 38–110` e raio `24–28`.
pub fn target_card_metrics(agents: &[IslandAgent], has_server_error: bool) -> (f32, f32, f32) {
    let has_ask = agents
        .iter()
        .any(|a| a.state == IslandAgentState::AskingPermission);
    if has_server_error || has_ask {
        (
            ISLAND_CARD_MAX_WIDTH,
            ISLAND_CARD_MAX_HEIGHT,
            ISLAND_CARD_MAX_RADIUS,
        )
    } else if agents.len() > 1 {
        (
            ISLAND_CARD_DEFAULT_WIDTH,
            ISLAND_CARD_DEFAULT_HEIGHT,
            ISLAND_CARD_DEFAULT_RADIUS,
        )
    } else {
        (
            ISLAND_CARD_MIN_WIDTH,
            ISLAND_CARD_MIN_HEIGHT,
            ISLAND_CARD_MIN_RADIUS,
        )
    }
}

/// Calcula a altura alvo do estado [`IslandSizeState::Expanded`] dentro da faixa
/// `300–520` de acordo com o volume de seções e agentes presentes.
pub fn target_expanded_height(agents: &[IslandAgent], has_server_error: bool) -> f32 {
    let counts = IslandCounts::from_agents(agents);
    let mut est = 24.0;
    if has_server_error {
        est += 26.0 + 54.0;
    }
    if counts.asking > 0 {
        est += 26.0 + (counts.asking as f32) * 118.0;
    }
    if counts.waiting > 0 {
        est += 26.0 + (counts.waiting as f32) * 36.0;
    }
    if counts.finished > 0 {
        est += 26.0 + (counts.finished as f32) * 36.0;
    }
    if counts.working > 0 {
        est += 26.0 + (counts.working as f32) * 30.0;
    }
    if agents.is_empty() && !has_server_error {
        est = ISLAND_EXPANDED_MIN_HEIGHT;
    }
    est.clamp(ISLAND_EXPANDED_MIN_HEIGHT, ISLAND_EXPANDED_MAX_HEIGHT)
}

/// Forma geométrica e sombra interpoláveis da ilha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IslandShape {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub shadow_blur: f32,
    pub shadow_offset_y: f32,
    pub shadow_alpha: f32,
}

impl IslandShape {
    /// Forma ociosa (pílula na topbar: altura 36, raio 18, sem sombra).
    pub fn idle(pill_width: f32) -> Self {
        Self {
            width: pill_width,
            height: ISLAND_IDLE_HEIGHT,
            radius: ISLAND_IDLE_RADIUS,
            shadow_blur: ISLAND_IDLE_SHADOW_BLUR,
            shadow_offset_y: ISLAND_IDLE_SHADOW_OFFSET_Y,
            shadow_alpha: ISLAND_IDLE_SHADOW_ALPHA,
        }
    }

    /// Forma de aviso rápido (`~470 x 52`, raio `26`).
    pub fn alert() -> Self {
        Self {
            width: ISLAND_ALERT_WIDTH,
            height: ISLAND_ALERT_HEIGHT,
            radius: ISLAND_ALERT_RADIUS,
            shadow_blur: ISLAND_ALERT_SHADOW_BLUR,
            shadow_offset_y: ISLAND_ALERT_SHADOW_OFFSET_Y,
            shadow_alpha: ISLAND_ALERT_SHADOW_ALPHA,
        }
    }

    /// Forma de cartão intermediário (`~420–560 x 38–110`, raio `24–28`).
    pub fn card(agents: &[IslandAgent], has_server_error: bool) -> Self {
        let (width, height, radius) = target_card_metrics(agents, has_server_error);
        Self {
            width,
            height,
            radius,
            shadow_blur: ISLAND_CARD_SHADOW_BLUR,
            shadow_offset_y: ISLAND_CARD_SHADOW_OFFSET_Y,
            shadow_alpha: ISLAND_CARD_SHADOW_ALPHA,
        }
    }

    /// Forma do painel aberto (`~780 x 300–520`, raio `30`).
    pub fn expanded(agents: &[IslandAgent], has_server_error: bool) -> Self {
        Self {
            width: ISLAND_EXPANDED_WIDTH,
            height: target_expanded_height(agents, has_server_error),
            radius: ISLAND_EXPANDED_RADIUS,
            shadow_blur: ISLAND_EXPANDED_SHADOW_BLUR,
            shadow_offset_y: ISLAND_EXPANDED_SHADOW_OFFSET_Y,
            shadow_alpha: ISLAND_EXPANDED_SHADOW_ALPHA,
        }
    }

    /// Calcula a forma alvo para o estado de tamanho e lista de agentes informados.
    pub fn for_state(
        size_state: IslandSizeState,
        agents: &[IslandAgent],
        has_server_error: bool,
    ) -> Self {
        match size_state {
            IslandSizeState::Idle => {
                Self::idle(target_pill_width(IslandCounts::from_agents(agents)))
            }
            IslandSizeState::Alert => Self::alert(),
            IslandSizeState::Card => Self::card(agents, has_server_error),
            IslandSizeState::Expanded => Self::expanded(agents, has_server_error),
        }
    }

    fn approx_eq(self, other: Self) -> bool {
        (self.width - other.width).abs() <= 0.05
            && (self.height - other.height).abs() <= 0.05
            && (self.radius - other.radius).abs() <= 0.05
            && (self.shadow_blur - other.shadow_blur).abs() <= 0.05
            && (self.shadow_offset_y - other.shadow_offset_y).abs() <= 0.05
            && (self.shadow_alpha - other.shadow_alpha).abs() <= 0.005
    }
}

/// Curva `Curves.easeOutCubic` (`1 - (1 - t)^3`) para transição suave sem overshoot.
pub fn ease_out_cubic(t: f32) -> f32 {
    let clamped = t.clamp(0.0, 1.0);
    let inv = 1.0 - clamped;
    1.0 - inv * inv * inv
}

/// Interpolação linear simples entre `from` e `to`.
fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// Interpola linearmente duas cores RGBA para `t` em `0.0..=1.0`.
pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let f = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * f,
        g: a.g + (b.g - a.g) * f,
        b: a.b + (b.b - a.b) * f,
        a: a.a + (b.a - a.a) * f,
    }
}

/// Escala a opacidade de uma cor preservando os canais RGB.
pub fn scale_color_alpha(color: Color, factor: f32) -> Color {
    Color {
        a: (color.a * factor.clamp(0.0, 1.0)).clamp(0.0, 1.0),
        ..color
    }
}

/// Interpola um escalar entre `from` e `to` para o progresso normalizado
/// `progress` (`0.0..=1.0`) usando `ease_out_cubic`.
pub fn interpolate_width(from: f32, to: f32, progress: f32) -> f32 {
    let eased = ease_out_cubic(progress);
    lerp(from, to, eased)
}

/// Curva de mola subamortecida normalizada (`0.0` em `t = 0`, pico de
/// `~1.0 + overshoot` em `t = 0.40`, e `1.0` exato em `t = 1.0` sem sobra).
///
/// Para `overshoot <= 0.0`, recai suavemente em [`ease_out_cubic`].
pub fn spring_overshoot(t: f32, overshoot: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    if overshoot <= 1e-4 {
        return ease_out_cubic(t);
    }
    let mp = overshoot.clamp(1e-4, 0.95);
    let omega_d = 2.5 * std::f32::consts::PI;
    let alpha = -mp.ln() / std::f32::consts::PI;
    let raw = |u: f32| -> f32 {
        let phase = omega_d * u;
        let decay = (-alpha * phase).exp();
        1.0 - decay * (phase.cos() + alpha * phase.sin())
    };
    let end_residual = 1.0 - raw(1.0);
    raw(t) + end_residual * (t * t * t)
}

/// Interpola uma dimensão (`width` ou `height`) com mola e overshoot seguro:
/// ao expandir aplica o overshoot integral; ao encolher limita o overshoot
/// efetivo para nunca invadir `min_floor`.
pub fn interpolate_spring(
    from: f32,
    to: f32,
    progress: f32,
    overshoot: f32,
    min_floor: f32,
) -> f32 {
    if progress <= 0.0 {
        return from;
    }
    if progress >= 1.0 {
        return to;
    }
    let delta = to - from;
    if delta.abs() <= f32::EPSILON {
        return to;
    }
    let eff_overshoot = if delta < 0.0 {
        let headroom = (to - min_floor).max(0.0);
        overshoot.min(headroom / (-delta))
    } else {
        overshoot
    };
    let factor = spring_overshoot(progress, eff_overshoot);
    from + delta * factor
}

/// Controlador generalizado de interpolação por frame da forma da ilha
/// (largura, altura, raio e sombra).
///
/// - Modo normal: mola de `~0,45 s` com overshoot de `~25%` na largura e
///   `~20%` na altura; raio e sombra usam `ease_out_cubic` simples.
/// - Modo reduzido: `ease_out_cubic` curto (`~0,12 s`) sem overshoot.
/// - Ao final do tempo, trava exatamente no alvo (`current == target`, sem sobra).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeTween {
    from: IslandShape,
    current: IslandShape,
    target: IslandShape,
    elapsed_ms: f32,
    duration_ms: f32,
    reduced_motion: bool,
}

impl ShapeTween {
    pub fn new(initial: IslandShape) -> Self {
        Self {
            from: initial,
            current: initial,
            target: initial,
            elapsed_ms: SHAPE_ANIM_DURATION_MS,
            duration_ms: SHAPE_ANIM_DURATION_MS,
            reduced_motion: false,
        }
    }

    pub fn current(&self) -> IslandShape {
        self.current
    }

    pub fn target(&self) -> IslandShape {
        self.target
    }

    pub fn is_animating(&self) -> bool {
        self.elapsed_ms < self.duration_ms
    }

    /// Define um novo alvo de forma. Se idêntico ao alvo atual, não reinicia.
    pub fn set_target(&mut self, next_target: IslandShape, reduced_motion: bool) {
        if self.target.approx_eq(next_target) {
            return;
        }
        self.from = self.current;
        self.target = next_target;
        self.elapsed_ms = 0.0;
        self.reduced_motion = reduced_motion;
        self.duration_ms = if reduced_motion {
            REDUCED_FADE_DURATION_MS
        } else {
            SHAPE_ANIM_DURATION_MS
        };
    }

    /// Avança a interpolação em `dt_ms` milissegundos e devolve a forma atual.
    pub fn step(&mut self, dt_ms: f32) -> IslandShape {
        if !self.is_animating() {
            self.current = self.target;
            return self.current;
        }
        let dt = dt_ms.max(0.0);
        self.elapsed_ms = (self.elapsed_ms + dt).min(self.duration_ms);
        if self.elapsed_ms >= self.duration_ms || self.duration_ms <= 0.0 {
            self.elapsed_ms = self.duration_ms;
            self.current = self.target;
            return self.current;
        }

        let progress = self.elapsed_ms / self.duration_ms;
        let eased = ease_out_cubic(progress);
        let (width, height) = if self.reduced_motion {
            (
                lerp(self.from.width, self.target.width, eased),
                lerp(self.from.height, self.target.height, eased),
            )
        } else {
            (
                interpolate_spring(
                    self.from.width,
                    self.target.width,
                    progress,
                    WIDTH_SPRING_OVERSHOOT,
                    MIN_SAFE_WIDTH,
                ),
                interpolate_spring(
                    self.from.height,
                    self.target.height,
                    progress,
                    HEIGHT_SPRING_OVERSHOOT,
                    MIN_SAFE_HEIGHT,
                ),
            )
        };
        let radius =
            lerp(self.from.radius, self.target.radius, eased).clamp(0.0, (height / 2.0).max(0.0));
        let shadow_blur = lerp(self.from.shadow_blur, self.target.shadow_blur, eased).max(0.0);
        let shadow_offset_y = lerp(
            self.from.shadow_offset_y,
            self.target.shadow_offset_y,
            eased,
        )
        .max(0.0);
        let shadow_alpha =
            lerp(self.from.shadow_alpha, self.target.shadow_alpha, eased).clamp(0.0, 1.0);

        self.current = IslandShape {
            width,
            height,
            radius,
            shadow_blur,
            shadow_offset_y,
            shadow_alpha,
        };
        self.current
    }
}

/// Interpolador escalar simples (`ease_out_cubic`) para microinterações.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ScalarTween {
    from: f32,
    current: f32,
    target: f32,
    elapsed_ms: f32,
    duration_ms: f32,
}

impl ScalarTween {
    fn new(initial: f32) -> Self {
        Self {
            from: initial,
            current: initial,
            target: initial,
            elapsed_ms: 0.0,
            duration_ms: 0.0,
        }
    }

    fn current(&self) -> f32 {
        self.current
    }

    fn target(&self) -> f32 {
        self.target
    }

    fn is_animating(&self) -> bool {
        self.elapsed_ms < self.duration_ms
    }

    fn set_target(&mut self, next_target: f32, duration_ms: f32) {
        if (next_target - self.target).abs() <= 0.001 {
            return;
        }
        self.from = self.current;
        self.target = next_target;
        self.elapsed_ms = 0.0;
        self.duration_ms = duration_ms.max(0.0);
        if self.duration_ms <= 0.0 {
            self.current = next_target;
        }
    }

    fn step(&mut self, dt_ms: f32) -> f32 {
        if !self.is_animating() {
            self.current = self.target;
            return self.current;
        }
        self.elapsed_ms = (self.elapsed_ms + dt_ms.max(0.0)).min(self.duration_ms);
        if self.elapsed_ms >= self.duration_ms || self.duration_ms <= 0.0 {
            self.elapsed_ms = self.duration_ms;
            self.current = self.target;
            return self.current;
        }
        let eased = ease_out_cubic(self.elapsed_ms / self.duration_ms);
        self.current = lerp(self.from, self.target, eased);
        self.current
    }
}

/// Estado interpolado de microinteração (hover 140 ms, press 120 ms).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MicroInteraction {
    hover: ScalarTween,
    press: ScalarTween,
}

impl Default for MicroInteraction {
    fn default() -> Self {
        Self::new()
    }
}

impl MicroInteraction {
    pub fn new() -> Self {
        Self {
            hover: ScalarTween::new(0.0),
            press: ScalarTween::new(0.0),
        }
    }

    pub fn set_hovered(&mut self, hovered: bool) {
        let target = if hovered { 1.0 } else { 0.0 };
        self.hover.set_target(target, HOVER_ANIM_DURATION_MS);
    }

    pub fn set_pressed(&mut self, pressed: bool) {
        let target = if pressed { 1.0 } else { 0.0 };
        self.press.set_target(target, PRESS_ANIM_DURATION_MS);
    }

    pub fn is_pressed(&self) -> bool {
        self.press.target() > 0.5
    }

    pub fn hover_progress(&self) -> f32 {
        self.hover.current()
    }

    pub fn press_progress(&self) -> f32 {
        self.press.current()
    }

    pub fn is_animating(&self) -> bool {
        self.hover.is_animating() || self.press.is_animating()
    }

    pub fn step(&mut self, dt_ms: f32) {
        self.hover.step(dt_ms);
        self.press.step(dt_ms);
    }

    /// Fator de escala para hover/press (`1.0` fixo em modo reduzido).
    pub fn scale_factor(&self, reduced_motion: bool) -> f32 {
        if reduced_motion {
            return 1.0;
        }
        1.0 + self.hover.current() * HOVER_SCALE_DELTA + self.press.current() * PRESS_SCALE_DELTA
    }
}

/// Coreografia "forma lidera, conteúdo segue":
/// - Ao abrir: conteúdo da pílula some em `~0,2 s`; conteúdo expandido espera
///   `~0,1 s` e aparece em `~0,25 s`.
/// - Ao fechar: conteúdo expandido some em `~0,2 s`; conteúdo da pílula espera
///   `~0,1 s` e reaparece em `~0,25 s`.
/// - Em modo reduzido: crossfade curto (`~0,12 s`) sem atraso.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContentChoreography {
    showing_expanded: bool,
    pill_from: f32,
    pill_current: f32,
    pill_target: f32,
    expanded_from: f32,
    expanded_current: f32,
    expanded_target: f32,
    elapsed_ms: f32,
    total_duration_ms: f32,
    reduced_motion: bool,
}

impl ContentChoreography {
    pub fn new(showing_expanded: bool) -> Self {
        let pill = if showing_expanded { 0.0 } else { 1.0 };
        let expanded = if showing_expanded { 1.0 } else { 0.0 };
        Self {
            showing_expanded,
            pill_from: pill,
            pill_current: pill,
            pill_target: pill,
            expanded_from: expanded,
            expanded_current: expanded,
            expanded_target: expanded,
            elapsed_ms: 0.0,
            total_duration_ms: 0.0,
            reduced_motion: false,
        }
    }

    pub fn pill_opacity(&self) -> f32 {
        self.pill_current
    }

    pub fn expanded_opacity(&self) -> f32 {
        self.expanded_current
    }

    pub fn is_animating(&self) -> bool {
        self.elapsed_ms < self.total_duration_ms
    }

    /// Inicia transição entre modo compacto (pílula) e expandido.
    /// Chamadas repetidas para o mesmo lado são ignoradas para não reiniciar
    /// animações nem piscar o conteúdo (ex.: durante alertas).
    pub fn transition(&mut self, show_expanded: bool, reduced_motion: bool) {
        if show_expanded == self.showing_expanded {
            return;
        }
        self.showing_expanded = show_expanded;
        self.pill_from = self.pill_current;
        self.pill_target = if show_expanded { 0.0 } else { 1.0 };
        self.expanded_from = self.expanded_current;
        self.expanded_target = if show_expanded { 1.0 } else { 0.0 };
        self.elapsed_ms = 0.0;
        self.reduced_motion = reduced_motion;
        self.total_duration_ms = if reduced_motion {
            REDUCED_FADE_DURATION_MS
        } else {
            (EXPANDED_CONTENT_DELAY_MS + EXPANDED_CONTENT_FADE_MS).max(PILL_CONTENT_FADE_MS)
        };
    }

    pub fn step(&mut self, dt_ms: f32) {
        if !self.is_animating() {
            self.pill_current = self.pill_target;
            self.expanded_current = self.expanded_target;
            return;
        }
        self.elapsed_ms = (self.elapsed_ms + dt_ms.max(0.0)).min(self.total_duration_ms);
        if self.elapsed_ms >= self.total_duration_ms || self.total_duration_ms <= 0.0 {
            self.elapsed_ms = self.total_duration_ms;
            self.pill_current = self.pill_target;
            self.expanded_current = self.expanded_target;
            return;
        }

        if self.reduced_motion {
            let p = ease_out_cubic(self.elapsed_ms / self.total_duration_ms);
            self.pill_current = lerp(self.pill_from, self.pill_target, p);
            self.expanded_current = lerp(self.expanded_from, self.expanded_target, p);
            return;
        }

        if self.showing_expanded {
            let pill_p = ease_out_cubic(self.elapsed_ms / PILL_CONTENT_FADE_MS);
            self.pill_current = lerp(self.pill_from, self.pill_target, pill_p);

            let exp_raw = (self.elapsed_ms - EXPANDED_CONTENT_DELAY_MS) / EXPANDED_CONTENT_FADE_MS;
            let exp_p = if exp_raw <= 0.0 {
                0.0
            } else {
                ease_out_cubic(exp_raw)
            };
            self.expanded_current = lerp(self.expanded_from, self.expanded_target, exp_p);
        } else {
            let exp_p = ease_out_cubic(self.elapsed_ms / PILL_CONTENT_FADE_MS);
            self.expanded_current = lerp(self.expanded_from, self.expanded_target, exp_p);

            let pill_raw = (self.elapsed_ms - EXPANDED_CONTENT_DELAY_MS) / EXPANDED_CONTENT_FADE_MS;
            let pill_p = if pill_raw <= 0.0 {
                0.0
            } else {
                ease_out_cubic(pill_raw)
            };
            self.pill_current = lerp(self.pill_from, self.pill_target, pill_p);
        }
    }
}

/// Amostra instantânea do anel de alerta pulsando ao redor da ilha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlertRingSample {
    /// Índice do pulso corrente (`0`, `1` ou `2`).
    pub pulse_index: u32,
    /// Expansão radial externa em pixels lógicos.
    pub spread: f32,
    /// Opacidade atual do traço do anel (`0.0..=ALERT_RING_MAX_ALPHA`).
    pub alpha: f32,
}

/// Controlador do anel de alerta: pulsa 3x em ~0,6 s (desligado em modo reduzido).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlertRingPulse {
    active: bool,
    elapsed_ms: f32,
    generation: u64,
}

impl Default for AlertRingPulse {
    fn default() -> Self {
        Self::new()
    }
}

impl AlertRingPulse {
    pub fn new() -> Self {
        Self {
            active: false,
            elapsed_ms: ALERT_RING_DURATION_MS,
            generation: 0,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn trigger(&mut self, reduced_motion: bool) {
        self.generation = self.generation.saturating_add(1);
        if reduced_motion {
            self.active = false;
            self.elapsed_ms = ALERT_RING_DURATION_MS;
        } else {
            self.active = true;
            self.elapsed_ms = 0.0;
        }
    }

    pub fn cancel(&mut self) {
        self.active = false;
        self.elapsed_ms = ALERT_RING_DURATION_MS;
    }

    pub fn step(&mut self, dt_ms: f32) {
        if !self.active {
            return;
        }
        self.elapsed_ms = (self.elapsed_ms + dt_ms.max(0.0)).min(ALERT_RING_DURATION_MS);
        if self.elapsed_ms >= ALERT_RING_DURATION_MS {
            self.active = false;
        }
    }

    pub fn sample(&self) -> Option<AlertRingSample> {
        if !self.active {
            return None;
        }
        let total = (self.elapsed_ms / ALERT_RING_DURATION_MS).clamp(0.0, 1.0);
        let scaled = total * (ALERT_RING_PULSES as f32);
        let pulse_index = (scaled.floor() as u32).min(ALERT_RING_PULSES.saturating_sub(1));
        let cycle = (scaled - (pulse_index as f32)).clamp(0.0, 1.0);
        let spread = ease_out_cubic(cycle) * ALERT_RING_MAX_SPREAD;
        let envelope = 1.0 - 0.25 * total;
        let alpha = (cycle * std::f32::consts::PI).sin().max(0.0) * ALERT_RING_MAX_ALPHA * envelope;
        Some(AlertRingSample {
            pulse_index,
            spread,
            alpha,
        })
    }
}

/// Controlador do ponto de status pulsando em loop (~1 s quando ativo; estático
/// em modo reduzido ou quando inativo).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StatusDotPulse {
    active: bool,
    elapsed_ms: f32,
}

impl StatusDotPulse {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn set_active(&mut self, active: bool, reduced_motion: bool) {
        let next = active && !reduced_motion;
        if next == self.active {
            return;
        }
        self.active = next;
        if !next {
            self.elapsed_ms = 0.0;
        }
    }

    pub fn step(&mut self, dt_ms: f32) {
        if !self.active {
            return;
        }
        self.elapsed_ms = (self.elapsed_ms + dt_ms.max(0.0)) % STATUS_DOT_PULSE_PERIOD_MS;
    }

    /// Escala instantânea do ponto (`1.0` no repouso ou em modo reduzido).
    pub fn scale(&self) -> f32 {
        if !self.active {
            return 1.0;
        }
        let phase = (self.elapsed_ms / STATUS_DOT_PULSE_PERIOD_MS) * 2.0 * std::f32::consts::PI;
        1.0 + STATUS_DOT_PULSE_SCALE_AMPLITUDE * phase.sin()
    }

    /// Opacidade instantânea do ponto (`1.0` no repouso ou em modo reduzido).
    pub fn alpha(&self) -> f32 {
        if !self.active {
            return 1.0;
        }
        let phase = (self.elapsed_ms / STATUS_DOT_PULSE_PERIOD_MS) * 2.0 * std::f32::consts::PI;
        let half_range = (1.0 - STATUS_DOT_MIN_ALPHA) / 2.0;
        let mid = STATUS_DOT_MIN_ALPHA + half_range;
        mid + half_range * phase.cos()
    }
}

/// Controla a troca suave (crossfade) entre o chip de relógio (`0.0`) e o chip
/// de próximo alarme (`1.0`). Só exige ticks de frame durante a transição.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChipCrossfade {
    tween: ScalarTween,
    showing_alarm: bool,
    hold_secs: u64,
}

impl Default for ChipCrossfade {
    fn default() -> Self {
        Self::new()
    }
}

impl ChipCrossfade {
    pub fn new() -> Self {
        Self {
            tween: ScalarTween::new(0.0),
            showing_alarm: false,
            hold_secs: 0,
        }
    }

    pub fn alarm_weight(&self) -> f32 {
        self.tween.current().clamp(0.0, 1.0)
    }

    pub fn clock_weight(&self) -> f32 {
        (1.0 - self.alarm_weight()).clamp(0.0, 1.0)
    }

    pub fn showing_alarm(&self) -> bool {
        self.showing_alarm
    }

    pub fn is_animating(&self) -> bool {
        self.tween.is_animating()
    }

    pub fn set_showing_alarm(&mut self, show_alarm: bool, reduced_motion: bool) {
        if show_alarm == self.showing_alarm {
            return;
        }
        self.showing_alarm = show_alarm;
        self.hold_secs = 0;
        let duration = if reduced_motion {
            REDUCED_FADE_DURATION_MS
        } else {
            CHIP_CROSSFADE_DURATION_MS
        };
        self.tween
            .set_target(if show_alarm { 1.0 } else { 0.0 }, duration);
    }

    pub fn tick_second(&mut self, has_clock: bool, has_alarm: bool, reduced_motion: bool) {
        match (has_clock, has_alarm) {
            (true, true) => {
                self.hold_secs = self.hold_secs.saturating_add(1);
                if self.hold_secs >= CLOCK_ALARM_SWAP_INTERVAL_SECS {
                    self.set_showing_alarm(!self.showing_alarm, reduced_motion);
                }
            }
            (false, true) => {
                self.set_showing_alarm(true, reduced_motion);
            }
            _ => {
                self.set_showing_alarm(false, reduced_motion);
            }
        }
    }

    pub fn step(&mut self, dt_ms: f32) {
        self.tween.step(dt_ms);
    }
}

/// Estado agregado do motor de movimento da ilha.
#[derive(Debug, Clone)]
pub struct IslandMotion {
    shape_tween: ShapeTween,
    choreography: ContentChoreography,
    micro: MicroInteraction,
    alert_ring: AlertRingPulse,
    status_dot: StatusDotPulse,
    chip_fade: ChipCrossfade,
    last_frame_at: Option<Instant>,
}

impl IslandMotion {
    pub fn new(
        initial_shape: IslandShape,
        status_pulse_active: bool,
        reduced_motion: bool,
    ) -> Self {
        let mut status_dot = StatusDotPulse::new();
        status_dot.set_active(status_pulse_active, reduced_motion);
        Self {
            shape_tween: ShapeTween::new(initial_shape),
            choreography: ContentChoreography::new(false),
            micro: MicroInteraction::new(),
            alert_ring: AlertRingPulse::new(),
            status_dot,
            chip_fade: ChipCrossfade::new(),
            last_frame_at: None,
        }
    }

    pub fn shape(&self) -> IslandShape {
        self.shape_tween.current()
    }

    pub fn shape_tween(&self) -> &ShapeTween {
        &self.shape_tween
    }

    pub fn choreography(&self) -> &ContentChoreography {
        &self.choreography
    }

    pub fn micro(&self) -> &MicroInteraction {
        &self.micro
    }

    pub fn alert_ring(&self) -> &AlertRingPulse {
        &self.alert_ring
    }

    pub fn status_dot(&self) -> &StatusDotPulse {
        &self.status_dot
    }

    pub fn chip_fade(&self) -> &ChipCrossfade {
        &self.chip_fade
    }

    pub fn pill_opacity(&self) -> f32 {
        self.choreography.pill_opacity()
    }

    pub fn expanded_opacity(&self) -> f32 {
        self.choreography.expanded_opacity()
    }

    /// Indica se algum tween, coreografia, microinteração, anel, pulso ou
    /// crossfade exige ticks de frame.
    pub fn is_animating(&self) -> bool {
        self.shape_tween.is_animating()
            || self.choreography.is_animating()
            || self.micro.is_animating()
            || self.alert_ring.is_active()
            || self.status_dot.is_active()
            || self.chip_fade.is_animating()
    }

    /// Atualiza apenas o alvo de forma (sem mexer na coreografia de conteúdo).
    pub fn set_target_shape(&mut self, next_shape: IslandShape, reduced_motion: bool) {
        let was_animating = self.is_animating();
        self.shape_tween.set_target(next_shape, reduced_motion);
        if !was_animating && self.is_animating() {
            self.last_frame_at = None;
        }
    }

    /// Transiciona forma e coreografia entre compacto e expandido.
    pub fn transition_to(
        &mut self,
        next_shape: IslandShape,
        show_expanded: bool,
        reduced_motion: bool,
    ) {
        let was_animating = self.is_animating();
        self.shape_tween.set_target(next_shape, reduced_motion);
        self.choreography.transition(show_expanded, reduced_motion);
        if !was_animating && self.is_animating() {
            self.last_frame_at = None;
        }
    }

    /// Dispara o anel de alerta (3x em ~0,6 s) sem reiniciar a coreografia nem
    /// redesenhar/piscar o conteúdo.
    pub fn trigger_alert(&mut self, reduced_motion: bool) {
        let was_animating = self.is_animating();
        self.alert_ring.trigger(reduced_motion);
        if !was_animating && self.is_animating() {
            self.last_frame_at = None;
        }
    }

    pub fn set_status_pulse(&mut self, active: bool, reduced_motion: bool) {
        let was_animating = self.is_animating();
        self.status_dot.set_active(active, reduced_motion);
        if !was_animating && self.is_animating() {
            self.last_frame_at = None;
        }
        if !self.is_animating() {
            self.last_frame_at = None;
        }
    }

    pub fn set_hovered(&mut self, hovered: bool) {
        let was_animating = self.is_animating();
        self.micro.set_hovered(hovered);
        if !was_animating && self.is_animating() {
            self.last_frame_at = None;
        }
    }

    pub fn set_pressed(&mut self, pressed: bool) {
        let was_animating = self.is_animating();
        self.micro.set_pressed(pressed);
        if !was_animating && self.is_animating() {
            self.last_frame_at = None;
        }
    }

    pub fn set_chip_showing_alarm(&mut self, show_alarm: bool, reduced_motion: bool) {
        let was_animating = self.is_animating();
        self.chip_fade.set_showing_alarm(show_alarm, reduced_motion);
        if !was_animating && self.is_animating() {
            self.last_frame_at = None;
        }
    }

    pub fn tick_chip_crossfade(&mut self, has_clock: bool, has_alarm: bool, reduced_motion: bool) {
        let was_animating = self.is_animating();
        self.chip_fade
            .tick_second(has_clock, has_alarm, reduced_motion);
        if !was_animating && self.is_animating() {
            self.last_frame_at = None;
        }
    }

    /// Avança todo o motor em `dt_ms` milissegundos (determinístico para testes).
    pub fn step(&mut self, dt_ms: f32) -> IslandShape {
        let dt = dt_ms.max(0.0);
        let shape = self.shape_tween.step(dt);
        self.choreography.step(dt);
        self.micro.step(dt);
        self.alert_ring.step(dt);
        self.status_dot.step(dt);
        self.chip_fade.step(dt);
        if !self.is_animating() {
            self.last_frame_at = None;
        }
        shape
    }

    /// Avança o motor usando o timestamp de frame do `window::frames()`.
    pub fn tick_at(&mut self, now: Instant) -> IslandShape {
        let dt_ms = match self.last_frame_at {
            Some(prev) => {
                (now.saturating_duration_since(prev).as_secs_f32() * 1000.0).clamp(0.0, 100.0)
            }
            None => 0.0,
        };
        self.last_frame_at = Some(now);
        self.step(dt_ms)
    }
}

/// Snapshot do estado animado enviado pela ilha para o painel expandido.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IslandPanelMotion {
    pub size_state: IslandSizeState,
    pub shape: IslandShape,
    pub content_opacity: f32,
    pub status_dot_scale: f32,
    pub status_dot_alpha: f32,
    pub alert_ring: Option<AlertRingSample>,
}

impl IslandPanelMotion {
    /// Snapshot já assentado no estado expandido (útil para render estático).
    pub fn settled_expanded(agents: &[IslandAgent], has_server_error: bool) -> Self {
        Self {
            size_state: IslandSizeState::Expanded,
            shape: IslandShape::expanded(agents, has_server_error),
            content_opacity: 1.0,
            status_dot_scale: 1.0,
            status_dot_alpha: 1.0,
            alert_ring: None,
        }
    }
}

/// Aba selecionada dentro do painel aberto da ilha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IslandPanelTab {
    #[default]
    Agents,
    Reminders,
    Files,
}

/// Origem de um aviso ativo na faixa `Alert` da ilha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlertSource {
    Reminder { id: String },
    Timer { id: String },
}

/// Aviso rápido exibido no estado [`IslandSizeState::Alert`] (`~470 x 52`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IslandAlert {
    pub id: String,
    pub source: AlertSource,
    pub title: String,
    pub body: String,
    pub can_snooze: bool,
}

impl IslandAlert {
    pub fn from_due_event(event: DueIslandEvent) -> Self {
        match event {
            DueIslandEvent::Reminder(rem) => Self {
                id: format!("reminder:{}", rem.id),
                source: AlertSource::Reminder { id: rem.id },
                title: labels::ISLAND_ALERT_REMINDER_TITLE.to_owned(),
                body: rem.text,
                can_snooze: true,
            },
            DueIslandEvent::Timer(timer) => Self {
                id: format!("timer:{}", timer.id),
                source: AlertSource::Timer { id: timer.id },
                title: labels::ISLAND_ALERT_TIMER_TITLE.to_owned(),
                body: if timer.label.trim().is_empty() {
                    labels::ISLAND_TIMER_DEFAULT_LABEL.to_owned()
                } else {
                    timer.label
                },
                can_snooze: true,
            },
        }
    }
}

/// Resposta curta exibida no estado [`IslandSizeState::Card`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IslandCardNotice {
    pub title: String,
    pub body: String,
    pub expires_at_ms: u64,
    pub is_warning: bool,
}

/// Estado do formulário de criação/edição de lembrete na aba "Lembretes".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderFormState {
    pub editing_id: Option<String>,
    pub text: String,
    pub date: String,
    pub time: String,
    pub repeat: ReminderRepeat,
    pub alarm: bool,
    pub error: Option<&'static str>,
}

impl Default for ReminderFormState {
    fn default() -> Self {
        Self {
            editing_id: None,
            text: String::new(),
            date: String::new(),
            time: String::new(),
            repeat: ReminderRepeat::None,
            alarm: true,
            error: None,
        }
    }
}

/// Estado do formulário de criação de timer na aba "Lembretes".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimerFormState {
    pub label: String,
    pub duration: String,
    pub error: Option<&'static str>,
}

/// Mensagens emitidas pela ilha e pelo painel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IslandMsg {
    /// Clique na pílula: abre ou fecha o painel.
    TogglePanel,
    /// Cursor entrou na pílula ou no painel.
    HoverEntered,
    /// Cursor saiu da pílula ou painel; aguarda a folga antes de recolher.
    HoverLeft,
    /// Expiração da folga do hover.
    HoverLeaveTimeout,
    /// Janela perdeu foco: remove o pin manual da ilha.
    WindowUnfocused,
    /// Clique fora do painel: fecha o painel se estiver aberto.
    ClosePanel,
    /// Clique numa linha de agente: vai até a aba e fecha o painel.
    RevealTab(String),
    /// Clique num botão de permissão ("Permitir", "Sempre", "Negar", "No terminal").
    DecidePermission {
        ask_id: String,
        decision: PermissionDecision,
    },
    WhatsAppPending(Vec<gsh_ipc::whatsapp::PendingSend>),
    WhatsAppDecide {
        id: String,
        send: bool,
    },
    WhatsAppDecided {
        id: String,
        ok: bool,
    },
    /// Quadro entregue por `window::frames()` enquanto houver animação ativa.
    FrameTick(Instant),
    /// Tick de 1 segundo (ligado apenas enquanto houver relógio/timer/lembrete visível).
    ClockTick,
    MediaUpdated(Option<crate::media_session::MediaTrack>),
    MediaPlayPause,
    MediaNext,
    MediaPrevious,
    MediaCommandFinished,
    /// Troca de aba no painel aberto da ilha ("Agentes" / "Lembretes").
    SelectPanelTab(IslandPanelTab),
    /// Edição dos campos do formulário de lembrete.
    ReminderTextChanged(String),
    ReminderDateChanged(String),
    ReminderTimeChanged(String),
    ReminderRepeatSelected(ReminderRepeat),
    ReminderAlarmToggled(bool),
    ReminderSubmit,
    ReminderStartEdit(String),
    ReminderCancelEdit,
    ReminderDelete(String),
    ReminderSnooze {
        id: String,
        duration: SnoozeDuration,
    },
    ReminderComplete(String),
    /// Edição e ações de timers.
    TimerLabelChanged(String),
    TimerDurationChanged(String),
    TimerSubmit,
    TimerQuickStart(u64),
    TimerTogglePause(String),
    TimerCancel(String),
    /// Ações nos avisos (`Alert`) e cartões (`Card`).
    AlertSnooze {
        alert_id: String,
        duration: SnoozeDuration,
    },
    AlertComplete(String),
    DismissCard,
    /// Arquivo arrastado sobre a janela/ilha (liga estado "quente").
    FileDragEntered,
    /// Arraste de arquivo saiu da janela sem soltar (desliga estado "quente").
    FileDragLeft,
    /// Arquivo solto na ilha para guardar uma cópia na gaveta.
    FileDropped(PathBuf),
    /// Anexa a cópia do arquivo da gaveta ao chat ativo.
    DrawerAttachToChat(String),
    /// Insere o caminho da cópia do arquivo da gaveta no terminal ativo.
    DrawerAttachToTerminal(String),
    /// Copia o caminho da cópia do arquivo da gaveta para a área de transferência.
    DrawerCopyPath(String),
    /// Remove o registro da gaveta e apaga a cópia em disco.
    DrawerRemove(String),
}

/// Estado completo da ilha de agentes no app.
#[derive(Debug, Clone)]
pub struct AgentIsland {
    agents: Vec<IslandAgent>,
    whatsapp: WhatsAppQueue,
    size_state: IslandSizeState,
    hover_active: bool,
    hover_leave_pending: bool,
    pinned: bool,
    panel_tab: IslandPanelTab,
    cheering: bool,
    reduced_motion: bool,
    only_when_active: bool,
    clock_enabled: bool,
    media_enabled: bool,
    media: Option<crate::media_session::MediaTrack>,
    media_artwork: Option<iced::widget::image::Handle>,
    media_highlight_until_ms: Option<u64>,
    now_ms: u64,
    motion: IslandMotion,
    active_tab_id: Option<String>,
    /// Conta quantas vezes agentes em `Working` passaram a terminar, para o
    /// canvas disparar a janela de `CHEER_DURATION_MS` (1400 ms).
    cheer_generation: u64,
    /// Erro tipado do `StatusServer` caso o socket de status tenha falhado ao iniciar.
    server_error: Option<IslandServerError>,
    /// Lembretes, timers e gaveta de arquivos persistidos em disco.
    store: IslandStateDoc,
    store_path: Option<PathBuf>,
    drawer_dir: Option<PathBuf>,
    /// Estado visual "quente" enquanto um arquivo é arrastado por cima da ilha.
    file_drag_hot: bool,
    /// Fila de avisos ativos exibidos no estado [`IslandSizeState::Alert`].
    active_alerts: Vec<IslandAlert>,
    /// Cartão breve de confirmação exibido no estado [`IslandSizeState::Card`].
    card_notice: Option<IslandCardNotice>,
    reminder_form: ReminderFormState,
    timer_form: TimerFormState,
}

impl Default for AgentIsland {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

/// Lista de demonstração de agentes (usada em testes unitários da ilha).
pub fn demo_agents() -> Vec<IslandAgent> {
    vec![
        IslandAgent::new(
            labels::DEMO_TAB_1_ID,
            labels::DEMO_TAB_1_NAME,
            labels::DEMO_TAB_1_WORKSPACE,
            IslandAgentState::AskingPermission,
        )
        .with_harness(AgentHarness::Claude)
        .with_ask(PermissionAsk {
            id: labels::DEMO_ASK_1_ID.to_string(),
            tool_name: labels::DEMO_ASK_1_TOOL.to_string(),
            input_summary: labels::DEMO_ASK_1_INPUT.to_string(),
            input: serde_json::Value::Null,
            always_rule: Some(labels::DEMO_ASK_1_RULE.to_string()),
        }),
        IslandAgent::new(
            labels::DEMO_TAB_2_ID,
            labels::DEMO_TAB_2_NAME,
            labels::DEMO_TAB_2_WORKSPACE,
            IslandAgentState::Working,
        )
        .with_harness(AgentHarness::Codex),
        IslandAgent::new(
            labels::DEMO_TAB_3_ID,
            labels::DEMO_TAB_3_NAME,
            labels::DEMO_TAB_3_WORKSPACE,
            IslandAgentState::Finished,
        )
        .with_harness(AgentHarness::Claude),
    ]
}

impl AgentIsland {
    pub fn new(agents: Vec<IslandAgent>) -> Self {
        let counts = IslandCounts::from_agents(&agents);
        let initial_shape = IslandShape::idle(target_pill_width(counts));
        let motion = IslandMotion::new(initial_shape, counts.has_active_pulse(), false);
        Self {
            agents,
            whatsapp: WhatsAppQueue::default(),
            size_state: IslandSizeState::Idle,
            hover_active: false,
            hover_leave_pending: false,
            pinned: false,
            panel_tab: IslandPanelTab::Agents,
            cheering: false,
            reduced_motion: false,
            only_when_active: false,
            clock_enabled: false,
            media_enabled: true,
            media: None,
            media_artwork: None,
            media_highlight_until_ms: None,
            now_ms: now_epoch_ms(),
            motion,
            active_tab_id: None,
            cheer_generation: 0,
            server_error: None,
            store: IslandStateDoc::default(),
            store_path: None,
            drawer_dir: None,
            file_drag_hot: false,
            active_alerts: Vec::new(),
            card_notice: None,
            reminder_form: ReminderFormState::default(),
            timer_form: TimerFormState::default(),
        }
    }

    /// Carrega lembretes e timers do caminho padrão no diretório de dados do app
    /// e transforma timers/lembretes vencidos durante o app fechado em avisos.
    pub fn load_default(now_ms: u64) -> Self {
        let path = default_island_state_path().ok();
        Self::load_from(path, now_ms)
    }

    /// Leitura usada pelo subprocesso: compartilha o arquivo de timers e
    /// lembretes, mas não reconcilia nem persiste alterações vencidas.
    pub fn load_overlay_read_only(now_ms: u64) -> Self {
        let path = default_island_state_path().ok();
        let store = path
            .as_deref()
            .and_then(|path| load_island_state(path).ok())
            .unwrap_or_default();
        let mut island = Self::new(Vec::new());
        island.now_ms = now_ms;
        island.clock_enabled = true;
        island.store = store;
        island
    }

    /// Carrega lembretes e timers de `path` (ou em memória se `None`),
    /// reconciliando itens vencidos em `now_ms`.
    pub fn load_from(path: Option<PathBuf>, now_ms: u64) -> Self {
        let store = path
            .as_deref()
            .and_then(|p| load_island_state(p).ok())
            .unwrap_or_default();
        let mut island = Self::new(Vec::new());
        island.now_ms = now_ms;
        island.clock_enabled = true;
        island.store = store;
        island.drawer_dir = path.as_deref().map(drawer_dir_for_state_path);
        island.store_path = path;
        let due = island.store.collect_due_events(now_ms);
        if !due.is_empty() {
            island.persist_store();
            for event in due {
                island.push_due_alert(event);
            }
        }
        island.sync_idle_chip_crossfade();
        island.sync_target_shape();
        island
    }

    /// Builder para ligar o modo reduzido (acessibilidade) desde a construção.
    pub fn with_reduced_motion(mut self, reduced_motion: bool) -> Self {
        self.set_reduced_motion(reduced_motion);
        self
    }

    /// Builder para ligar/desligar o chip de relógio na pílula.
    pub fn with_clock_enabled(mut self, enabled: bool) -> Self {
        self.set_clock_enabled(enabled);
        self
    }

    /// Builder para configurar o modo "só quando há algo".
    pub fn with_only_when_active(mut self, only_when_active: bool) -> Self {
        self.set_only_when_active(only_when_active);
        self
    }

    /// Builder para configurar a pasta da gaveta de arquivos (útil em testes).
    pub fn with_drawer_dir(mut self, dir: PathBuf) -> Self {
        self.drawer_dir = Some(dir);
        self
    }

    /// Define a pasta da gaveta de arquivos onde as cópias são gravadas.
    pub fn set_drawer_dir(&mut self, dir: PathBuf) {
        self.drawer_dir = Some(dir);
    }

    /// Indica se a pílula está no estado "quente" recebendo arraste de arquivo.
    pub fn is_file_drag_hot(&self) -> bool {
        self.file_drag_hot
    }

    /// Liga ou desliga o estado "quente" de arraste de arquivo, animando a
    /// forma da pílula pelo [`ShapeTween`].
    pub fn set_file_drag_hot(&mut self, hot: bool) {
        if self.file_drag_hot == hot {
            return;
        }
        self.file_drag_hot = hot;
        self.sync_idle_chip_crossfade();
        self.sync_target_shape();
    }

    /// Lista de arquivos atualmente guardados na gaveta da ilha.
    pub fn drawer_files(&self) -> &[DrawerFile] {
        &self.store.drawer_files
    }

    /// Busca um arquivo da gaveta pelo ID.
    pub fn drawer_file(&self, id: &str) -> Option<&DrawerFile> {
        self.store.drawer_file(id)
    }

    /// Flag de modo reduzido (acessibilidade): sem overshoot nem pulso, só fade curto.
    pub fn reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    /// Ativa ou desativa o modo reduzido de acessibilidade.
    pub fn set_reduced_motion(&mut self, reduced_motion: bool) {
        self.reduced_motion = reduced_motion;
        if reduced_motion {
            self.motion.alert_ring.cancel();
        }
        let pulse_active = self.counts().has_active_pulse();
        self.motion.set_status_pulse(pulse_active, reduced_motion);
    }

    /// Flag do modo "só quando há algo".
    pub fn only_when_active(&self) -> bool {
        self.only_when_active
    }

    /// Ativa ou desativa o modo "só quando há algo" (ilha discreta sem chips
    /// enquanto nada acontece).
    pub fn set_only_when_active(&mut self, only_when_active: bool) {
        if self.only_when_active == only_when_active {
            return;
        }
        self.only_when_active = only_when_active;
        self.sync_idle_chip_crossfade();
        self.sync_target_shape();
    }

    /// Indica se o chip de relógio está habilitado.
    pub fn clock_enabled(&self) -> bool {
        self.clock_enabled
    }

    /// Liga ou desliga o chip de relógio na pílula ociosa.
    pub fn set_clock_enabled(&mut self, enabled: bool) {
        if self.clock_enabled == enabled {
            return;
        }
        self.clock_enabled = enabled;
        self.sync_idle_chip_crossfade();
        self.sync_target_shape();
    }

    pub fn set_media_enabled(&mut self, enabled: bool) {
        if self.media_enabled == enabled {
            return;
        }
        self.media_enabled = enabled;
        if !enabled {
            self.media = None;
            self.media_artwork = None;
            let was_media_highlight = self.media_highlight_until_ms.take().is_some();
            if was_media_highlight
                && self.size_state == IslandSizeState::Alert
                && self.active_alerts.is_empty()
                && self.card_notice.is_none()
                && self.server_error.is_none()
            {
                self.set_size_state(IslandSizeState::Idle);
            }
        }
        self.sync_target_shape();
    }

    pub fn media_enabled(&self) -> bool {
        self.media_enabled
    }

    /// Define o timestamp atual (útil em testes determinísticos).
    pub fn set_now_ms(&mut self, now_ms: u64) {
        self.now_ms = now_ms;
    }

    /// Indica se há alguma atividade visível (agente, erro, timer, aviso,
    /// cartão, arraste quente, gaveta preenchida ou painel aberto).
    pub fn has_activity(&self) -> bool {
        !self.agents.is_empty()
            || self.server_error.is_some()
            || self
                .store
                .timers
                .iter()
                .any(|t| t.status != TimerStatus::Finished)
            || !self.active_alerts.is_empty()
            || self.card_notice.is_some()
            || self.file_drag_hot
            || !self.store.drawer_files.is_empty()
            || self.size_state != IslandSizeState::Idle
    }

    /// No modo "só quando há algo" sem atividade, a ilha fica discreta
    /// (mínima, sem chips).
    pub fn is_discreet(&self) -> bool {
        self.only_when_active && !self.has_activity()
    }

    pub fn panel_tab(&self) -> IslandPanelTab {
        self.panel_tab
    }

    pub fn reminders(&self) -> &[Reminder] {
        &self.store.reminders
    }

    pub fn timers(&self) -> &[IslandTimer] {
        &self.store.timers
    }

    pub fn active_alert(&self) -> Option<&IslandAlert> {
        self.active_alerts.first()
    }

    pub fn card_notice(&self) -> Option<&IslandCardNotice> {
        self.card_notice.as_ref()
    }

    pub fn agents(&self) -> &[IslandAgent] {
        &self.agents
    }

    pub fn store_doc(&self) -> &IslandStateDoc {
        &self.store
    }

    /// Substitui os dados persistidos enviados pelo processo principal sem
    /// permitir que o subprocesso overlay grave o arquivo compartilhado.
    pub fn set_overlay_store(&mut self, store: IslandStateDoc, now_ms: u64) {
        self.store = store;
        self.now_ms = now_ms;
        self.sync_idle_chip_crossfade();
        self.sync_target_shape();
    }

    /// Aplica alterações do subprocesso pela thread do app principal, que é a
    /// única autorizada a persistir o arquivo compartilhado.
    pub fn replace_store_from_overlay(&mut self, mut store: IslandStateDoc) -> bool {
        if store.reminders.len() > 256
            || store.timers.len() > 128
            || store
                .reminders
                .iter()
                .any(|item| item.id.is_empty() || item.id.len() > 128 || item.text.len() > 2_048)
            || store.timers.iter().any(|item| {
                item.id.is_empty()
                    || item.id.len() > 128
                    || item.label.len() > 256
                    || item.total_secs == 0
                    || item.total_secs > 31_536_000
                    || item.remaining_secs > item.total_secs
            })
        {
            return false;
        }
        let reminder_ids = store
            .reminders
            .iter()
            .map(|item| &item.id)
            .collect::<std::collections::BTreeSet<_>>();
        let timer_ids = store
            .timers
            .iter()
            .map(|item| &item.id)
            .collect::<std::collections::BTreeSet<_>>();
        if reminder_ids.len() != store.reminders.len() || timer_ids.len() != store.timers.len() {
            return false;
        }
        store.version = gsh_config::island_store::ISLAND_STATE_VERSION;
        self.store = store;
        self.persist_store();
        self.sync_idle_chip_crossfade();
        self.sync_target_shape();
        true
    }

    pub fn set_overlay_warnings(&mut self, warnings: &[String]) {
        self.active_alerts.clear();
        if let Some(body) = warnings.first() {
            self.active_alerts.push(IslandAlert {
                id: String::from("overlay-warning"),
                source: AlertSource::Timer {
                    id: String::from("overlay-warning"),
                },
                title: labels::ISLAND_ALERT_TIMER_TITLE.to_owned(),
                body: body.clone(),
                can_snooze: false,
            });
            if self.size_state == IslandSizeState::Idle {
                self.set_size_state(IslandSizeState::Alert);
            }
        } else if self.size_state == IslandSizeState::Alert {
            self.set_size_state(IslandSizeState::Idle);
        }
        self.sync_target_shape();
    }

    pub fn server_error(&self) -> Option<&IslandServerError> {
        self.server_error.as_ref()
    }

    pub fn set_server_error(&mut self, error: Option<IslandServerError>) {
        let newly_errored = self.server_error.is_none() && error.is_some();
        self.server_error = error;
        self.sync_target_shape();
        if newly_errored {
            self.motion.trigger_alert(self.reduced_motion);
        }
    }

    pub fn size_state(&self) -> IslandSizeState {
        self.size_state
    }

    /// Transiciona a ilha entre os estados de tamanho (`Idle`, `Alert`, `Card`, `Expanded`).
    pub fn set_size_state(&mut self, next: IslandSizeState) {
        if next == self.size_state {
            return;
        }
        self.size_state = next;
        let target_shape = self.target_shape_for(next);
        self.motion.transition_to(
            target_shape,
            next != IslandSizeState::Idle,
            self.reduced_motion,
        );
    }

    pub fn is_expanded(&self) -> bool {
        self.pinned
            || self.hover_active
            || !self.whatsapp.pending().is_empty()
            || self
                .agents
                .iter()
                .any(|agent| agent.state == IslandAgentState::AskingPermission)
    }

    /// Indica se o overlay de painel/aviso/cartão deve permanecer montado
    /// (ativo ou concluindo a transição de recolhimento).
    pub fn is_panel_visible(&self) -> bool {
        self.size_state != IslandSizeState::Idle
            || self.motion.expanded_opacity() > 0.01
            || (!self.file_drag_hot
                && self.motion.shape_tween().is_animating()
                && self.motion.shape().height > ISLAND_DROP_HOT_HEIGHT + 2.0)
    }

    pub fn active_tab_id(&self) -> Option<&str> {
        self.active_tab_id.as_deref()
    }

    pub fn counts(&self) -> IslandCounts {
        let mut counts = IslandCounts::from_agents(&self.agents);
        counts.asking = counts.asking.saturating_add(self.whatsapp.pending().len());
        counts
    }

    /// Chips atualmente ativos na pílula ociosa (vazio no modo discreto sem atividade).
    pub fn active_chips(&self) -> Vec<PillChip> {
        if self.is_discreet() {
            return Vec::new();
        }
        let mut chips = Vec::new();
        let counts = self.counts();
        if counts.working > 0 || counts.waiting_badge() > 0 || counts.finished > 0 {
            chips.push(PillChip::AgentStatus(counts));
        }
        if let Some((timer, rem)) = self.store.primary_timer(self.now_ms) {
            chips.push(PillChip::Timer {
                remaining_secs: rem,
                paused: timer.status == TimerStatus::Paused,
            });
        }
        let next_alarm = self.store.next_upcoming_reminder();
        let show_alarm = next_alarm.is_some()
            && (!self.clock_enabled || self.motion.chip_fade().showing_alarm());
        if show_alarm {
            if let Some(rem) = next_alarm {
                chips.push(PillChip::NextAlarm {
                    time_hhmm: clock::hhmm(rem.due_at_ms),
                    label: rem.text.clone(),
                });
            }
        } else if self.clock_enabled {
            chips.push(PillChip::Clock(clock::hhmm(self.now_ms)));
        }
        if !self.store.drawer_files.is_empty() {
            chips.push(PillChip::DrawerFiles(self.store.drawer_files.len()));
        }
        if let Some(media) = self.media.as_ref().filter(|_| self.media_enabled) {
            chips.push(PillChip::Media {
                title: media.title.clone(),
                artist: media.artist.clone(),
                playing: media.playing,
            });
        }
        chips
    }

    fn has_pill_highlight(&self) -> bool {
        self.counts().waiting_badge() > 0
            || self.server_error.is_some()
            || !self.active_alerts.is_empty()
            || self.card_notice.is_some()
            || self.file_drag_hot
            || self
                .media_highlight_until_ms
                .is_some_and(|until| self.now_ms < until)
    }

    /// Largura visível alvo da pílula, usada pela topbar para esconder a ilha
    /// quando centrada na janela invadiria os grupos laterais.
    pub fn pill_width(&self) -> f32 {
        if self.is_discreet() {
            return PILL_DISCREET_WIDTH;
        }
        let chips = self.active_chips();
        let base = calculate_idle_pill_width(&chips, self.has_pill_highlight());
        if self.file_drag_hot {
            base.max(ISLAND_DROP_HOT_WIDTH)
        } else {
            base
        }
    }

    pub fn mood(&self) -> GorillaMood {
        choose_gorilla_mood(&self.agents, self.is_expanded(), self.cheering)
    }

    pub fn motion(&self) -> &IslandMotion {
        &self.motion
    }

    pub fn shape_tween(&self) -> &ShapeTween {
        self.motion.shape_tween()
    }

    /// Avança o motor de movimento em `dt_ms` milissegundos.
    pub fn step_motion(&mut self, dt_ms: f32) -> IslandShape {
        self.motion.step(dt_ms)
    }

    /// Dispara o anel de alerta (3 pulsos em ~0,6 s) sem reiniciar o conteúdo.
    pub fn trigger_alert(&mut self) {
        self.motion.trigger_alert(self.reduced_motion);
    }

    /// Indica se há qualquer animação ativa na ilha exigindo ticks de frame.
    pub fn needs_animation_frames(&self) -> bool {
        self.motion.is_animating()
    }

    /// Indica se o tick de 1 segundo deve ficar ativo:
    /// apenas quando há timer rodando, relógio visível, alarme pendente ou
    /// cartão aguardando auto-fechamento. Ilha parada sem chips/timers = zero custo.
    pub fn needs_clock_tick(&self) -> bool {
        let has_running_timer = self
            .store
            .timers
            .iter()
            .any(|t| t.status == TimerStatus::Running);
        let has_pending_alarm = self
            .store
            .reminders
            .iter()
            .any(|r| !r.completed && r.alarm && r.fired_for_due_ms != Some(r.due_at_ms));
        let clock_visible = self.clock_enabled && !self.is_discreet();
        let has_card = self.card_notice.is_some();
        has_running_timer
            || has_pending_alarm
            || clock_visible
            || has_card
            || self
                .media_highlight_until_ms
                .is_some_and(|until| self.now_ms < until)
    }

    pub fn subscription(&self) -> Subscription<IslandMsg> {
        Subscription::batch([self.ui_subscription(), self.whatsapp.subscription()])
    }

    /// Frames, relógio e espera de hover só ficam ativos enquanto a UI precisa deles.
    fn ui_subscription(&self) -> Subscription<IslandMsg> {
        let core = match (self.needs_animation_frames(), self.needs_clock_tick()) {
            (false, false) => Subscription::none(),
            (true, false) => window::frames().map(IslandMsg::FrameTick),
            (false, true) => {
                iced::time::every(Duration::from_secs(1)).map(|_| IslandMsg::ClockTick)
            }
            (true, true) => Subscription::batch([
                window::frames().map(IslandMsg::FrameTick),
                iced::time::every(Duration::from_secs(1)).map(|_| IslandMsg::ClockTick),
            ]),
        };
        let hover = if self.hover_leave_pending {
            iced::time::every(Duration::from_millis(HOVER_LEAVE_DELAY_MS))
                .map(|_| IslandMsg::HoverLeaveTimeout)
        } else {
            Subscription::none()
        };
        Subscription::batch([core, hover])
    }

    fn target_shape_for(&self, state: IslandSizeState) -> IslandShape {
        match state {
            IslandSizeState::Idle => {
                if self.file_drag_hot {
                    IslandShape {
                        width: self.pill_width().max(ISLAND_DROP_HOT_WIDTH),
                        height: ISLAND_DROP_HOT_HEIGHT,
                        radius: ISLAND_DROP_HOT_RADIUS,
                        shadow_blur: 8.0,
                        shadow_offset_y: 2.0,
                        shadow_alpha: 0.20,
                    }
                } else {
                    IslandShape::idle(self.pill_width())
                }
            }
            IslandSizeState::Alert => IslandShape::alert(),
            IslandSizeState::Card => {
                if self.card_notice.is_some() {
                    IslandShape {
                        width: ISLAND_CARD_MIN_WIDTH,
                        height: 66.0,
                        radius: ISLAND_CARD_DEFAULT_RADIUS,
                        shadow_blur: ISLAND_CARD_SHADOW_BLUR,
                        shadow_offset_y: ISLAND_CARD_SHADOW_OFFSET_Y,
                        shadow_alpha: ISLAND_CARD_SHADOW_ALPHA,
                    }
                } else {
                    IslandShape::card(&self.agents, self.server_error.is_some())
                }
            }
            IslandSizeState::Expanded => {
                let height = match self.panel_tab {
                    IslandPanelTab::Agents => {
                        let base =
                            target_expanded_height(&self.agents, self.server_error.is_some());
                        (base + 34.0 + self.whatsapp.pending().len() as f32 * 118.0)
                            .clamp(ISLAND_EXPANDED_MIN_HEIGHT, ISLAND_EXPANDED_MAX_HEIGHT)
                    }
                    IslandPanelTab::Reminders => {
                        let est = 250.0
                            + (self.store.timers.len() as f32) * 38.0
                            + (self.store.reminders.len() as f32) * 44.0;
                        est.clamp(ISLAND_EXPANDED_MIN_HEIGHT, ISLAND_EXPANDED_MAX_HEIGHT)
                    }
                    IslandPanelTab::Files => {
                        let est = 128.0 + (self.store.drawer_files.len() as f32) * 48.0;
                        est.clamp(ISLAND_EXPANDED_MIN_HEIGHT, ISLAND_EXPANDED_MAX_HEIGHT)
                    }
                };
                IslandShape {
                    width: ISLAND_EXPANDED_WIDTH,
                    height,
                    radius: ISLAND_EXPANDED_RADIUS,
                    shadow_blur: ISLAND_EXPANDED_SHADOW_BLUR,
                    shadow_offset_y: ISLAND_EXPANDED_SHADOW_OFFSET_Y,
                    shadow_alpha: ISLAND_EXPANDED_SHADOW_ALPHA,
                }
            }
        }
    }

    fn sync_target_shape(&mut self) {
        let next_shape = self.target_shape_for(self.size_state);
        self.motion
            .set_target_shape(next_shape, self.reduced_motion);
    }

    fn sync_idle_chip_crossfade(&mut self) {
        let has_clock = self.clock_enabled && !self.is_discreet();
        let has_alarm = self.store.next_upcoming_reminder().is_some() && !self.is_discreet();
        match (has_clock, has_alarm) {
            (false, true) => self
                .motion
                .set_chip_showing_alarm(true, self.reduced_motion),
            (_, false) => self
                .motion
                .set_chip_showing_alarm(false, self.reduced_motion),
            (true, true) => {}
        }
    }

    fn persist_store(&self) {
        if let Some(path) = self.store_path.as_deref() {
            let _ = save_island_state(path, &self.store);
        }
    }

    /// Adiciona um lembrete programaticamente (usado pela UI e testes).
    pub fn add_reminder(
        &mut self,
        text: String,
        due_at_ms: u64,
        repeat: ReminderRepeat,
        alarm: bool,
    ) -> Reminder {
        let rem = self.store.add_reminder(text, due_at_ms, repeat, alarm);
        self.persist_store();
        self.sync_idle_chip_crossfade();
        self.sync_target_shape();
        rem
    }

    /// Atualiza um lembrete existente.
    pub fn update_reminder(
        &mut self,
        id: &str,
        text: String,
        due_at_ms: u64,
        repeat: ReminderRepeat,
        alarm: bool,
    ) -> Option<Reminder> {
        let updated = self
            .store
            .update_reminder(id, text, due_at_ms, repeat, alarm);
        if updated.is_some() {
            self.persist_store();
            self.sync_idle_chip_crossfade();
            self.sync_target_shape();
        }
        updated
    }

    /// Remove um lembrete e dispensa eventual aviso ativo dele.
    pub fn remove_reminder(&mut self, id: &str) -> bool {
        let removed = self.store.remove_reminder(id);
        if removed {
            self.active_alerts
                .retain(|a| !matches!(&a.source, AlertSource::Reminder { id: rid } if rid == id));
            if self.size_state == IslandSizeState::Alert && self.active_alerts.is_empty() {
                self.set_size_state(IslandSizeState::Idle);
            }
            self.persist_store();
            self.sync_idle_chip_crossfade();
            self.sync_target_shape();
        }
        removed
    }

    /// Adia um lembrete por `duration` e dispensa o aviso ativo correspondente.
    pub fn snooze_reminder(
        &mut self,
        id: &str,
        duration: SnoozeDuration,
        now_ms: u64,
    ) -> Option<Reminder> {
        let updated = self.store.snooze_reminder(id, duration, now_ms)?;
        self.active_alerts
            .retain(|a| !matches!(&a.source, AlertSource::Reminder { id: rid } if rid == id));
        self.persist_store();
        self.sync_idle_chip_crossfade();
        if self.active_alerts.is_empty() {
            self.show_card(
                labels::ISLAND_CARD_SNOOZED_TITLE.to_owned(),
                labels::format_snoozed_body(duration.minutes(), &updated.text),
                now_ms,
            );
        } else {
            self.sync_target_shape();
        }
        Some(updated)
    }

    /// Conclui um lembrete (avançando para a próxima ocorrência se repetir).
    pub fn complete_reminder(&mut self, id: &str, now_ms: u64) -> Option<Reminder> {
        let updated = self.store.complete_reminder(id, now_ms)?;
        self.active_alerts
            .retain(|a| !matches!(&a.source, AlertSource::Reminder { id: rid } if rid == id));
        self.persist_store();
        self.sync_idle_chip_crossfade();
        if self.active_alerts.is_empty() {
            self.show_card(
                labels::ISLAND_CARD_COMPLETED_TITLE.to_owned(),
                updated.text.clone(),
                now_ms,
            );
        } else {
            self.sync_target_shape();
        }
        Some(updated)
    }

    /// Cria e inicia um novo timer regressivo.
    pub fn start_timer(&mut self, label: String, duration_secs: u64, now_ms: u64) -> IslandTimer {
        self.now_ms = now_ms;
        let final_label = if label.trim().is_empty() {
            labels::ISLAND_TIMER_DEFAULT_LABEL.to_owned()
        } else {
            label.trim().to_owned()
        };
        let timer = self.store.add_timer(final_label, duration_secs, now_ms);
        self.persist_store();
        self.sync_target_shape();
        timer
    }

    /// Pausa ou retoma um timer existente.
    pub fn toggle_timer_pause(&mut self, id: &str, now_ms: u64) -> Option<IslandTimer> {
        self.now_ms = now_ms;
        let updated = self.store.toggle_timer_pause(id, now_ms)?;
        self.persist_store();
        self.sync_target_shape();
        Some(updated)
    }

    /// Cancela e remove um timer.
    pub fn cancel_timer(&mut self, id: &str) -> bool {
        let removed = self.store.cancel_timer(id);
        if removed {
            self.active_alerts
                .retain(|a| !matches!(&a.source, AlertSource::Timer { id: tid } if tid == id));
            if self.size_state == IslandSizeState::Alert && self.active_alerts.is_empty() {
                self.set_size_state(IslandSizeState::Idle);
            }
            self.persist_store();
            self.sync_target_shape();
        }
        removed
    }

    /// Adia/reinicia um timer por `duration` a partir de `now_ms`.
    pub fn snooze_timer(
        &mut self,
        id: &str,
        duration: SnoozeDuration,
        now_ms: u64,
    ) -> Option<IslandTimer> {
        self.now_ms = now_ms;
        let updated = self.store.snooze_timer(id, duration, now_ms)?;
        self.active_alerts
            .retain(|a| !matches!(&a.source, AlertSource::Timer { id: tid } if tid == id));
        self.persist_store();
        if self.active_alerts.is_empty() {
            self.show_card(
                labels::ISLAND_CARD_SNOOZED_TITLE.to_owned(),
                labels::format_snoozed_body(duration.minutes(), &updated.label),
                now_ms,
            );
        } else {
            self.sync_target_shape();
        }
        Some(updated)
    }

    /// Conclui e remove um timer vencido.
    pub fn complete_timer(&mut self, id: &str, now_ms: u64) -> bool {
        let label = self
            .store
            .timers
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.label.clone())
            .unwrap_or_else(|| labels::ISLAND_TIMER_DEFAULT_LABEL.to_owned());
        let removed = self.store.cancel_timer(id);
        self.active_alerts
            .retain(|a| !matches!(&a.source, AlertSource::Timer { id: tid } if tid == id));
        if removed {
            self.persist_store();
        }
        if self.active_alerts.is_empty() {
            self.show_card(
                labels::ISLAND_CARD_COMPLETED_TITLE.to_owned(),
                label,
                now_ms,
            );
        } else {
            self.sync_target_shape();
        }
        removed
    }

    /// Coloca um evento vencido como aviso visual da ilha (`IslandSizeState::Alert`).
    pub fn push_due_alert(&mut self, event: DueIslandEvent) {
        let alert = IslandAlert::from_due_event(event);
        if !self.active_alerts.iter().any(|a| a.id == alert.id) {
            self.active_alerts.push(alert);
        }
        self.card_notice = None;
        if self.size_state != IslandSizeState::Expanded {
            self.set_size_state(IslandSizeState::Alert);
        }
        self.motion.trigger_alert(self.reduced_motion);
    }

    /// Recebe um arquivo solto na ilha, copia para a pasta da gaveta (sem tocar
    /// no original) e exibe confirmação ou aviso curto em caso de recusa.
    pub fn drop_file(
        &mut self,
        source: &std::path::Path,
        now_ms: u64,
    ) -> Result<DrawerFile, DrawerImportError> {
        self.drop_file_with_limit(source, now_ms, MAX_DRAWER_FILE_BYTES)
    }

    /// Variante de [`Self::drop_file`] com limite explícito de tamanho em bytes.
    pub fn drop_file_with_limit(
        &mut self,
        source: &std::path::Path,
        now_ms: u64,
        max_bytes: u64,
    ) -> Result<DrawerFile, DrawerImportError> {
        self.set_file_drag_hot(false);
        let drawer_dir = match &self.drawer_dir {
            Some(dir) => dir.clone(),
            None => match default_island_drawer_dir() {
                Ok(dir) => dir,
                Err(_) => {
                    let err = DrawerImportError::Io {
                        path: source.to_owned(),
                        source: std::io::Error::new(
                            std::io::ErrorKind::NotFound,
                            "application data directory unavailable",
                        ),
                    };
                    self.show_warning_card(
                        labels::ISLAND_DRAWER_ERR_TITLE.to_owned(),
                        labels::ISLAND_DRAWER_ERR_COPY.to_owned(),
                        now_ms,
                    );
                    return Err(err);
                }
            },
        };
        match self
            .store
            .import_drawer_file_with_limit(source, &drawer_dir, now_ms, max_bytes)
        {
            Ok(item) => {
                self.persist_store();
                self.sync_idle_chip_crossfade();
                if self.size_state == IslandSizeState::Expanded {
                    self.panel_tab = IslandPanelTab::Files;
                }
                self.show_card(
                    labels::ISLAND_CARD_FILE_SAVED_TITLE.to_owned(),
                    item.name.clone(),
                    now_ms,
                );
                Ok(item)
            }
            Err(err) => {
                let body = match &err {
                    DrawerImportError::IsDirectory { .. } => {
                        labels::ISLAND_DRAWER_ERR_DIR.to_owned()
                    }
                    DrawerImportError::TooLarge {
                        name, max_bytes, ..
                    } => labels::format_drawer_too_large(name, *max_bytes),
                    DrawerImportError::NotAFile { .. }
                    | DrawerImportError::InvalidFileName { .. }
                    | DrawerImportError::InvalidStoredPath { .. }
                    | DrawerImportError::Io { .. } => labels::ISLAND_DRAWER_ERR_COPY.to_owned(),
                };
                self.show_warning_card(labels::ISLAND_DRAWER_ERR_TITLE.to_owned(), body, now_ms);
                Err(err)
            }
        }
    }

    /// Remove um arquivo da gaveta (apaga a cópia em disco e o registro).
    pub fn remove_drawer_file(
        &mut self,
        id: &str,
    ) -> Result<Option<DrawerFile>, DrawerImportError> {
        let drawer_dir = match &self.drawer_dir {
            Some(dir) => dir.clone(),
            None => default_island_drawer_dir().map_err(|_| DrawerImportError::Io {
                path: PathBuf::new(),
                source: std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "application data directory unavailable",
                ),
            })?,
        };
        let Some(removed) = self.store.remove_drawer_file(id, &drawer_dir)? else {
            return Ok(None);
        };
        self.persist_store();
        self.sync_idle_chip_crossfade();
        self.sync_target_shape();
        Ok(Some(removed))
    }

    /// Exibe uma resposta curta no estado [`IslandSizeState::Card`] por
    /// [`CARD_AUTO_DISMISS_MS`] ms.
    pub fn show_card(&mut self, title: String, body: String, now_ms: u64) {
        self.show_card_inner(title, body, now_ms, false);
    }

    /// Exibe um aviso curto de recusa/erro no estado [`IslandSizeState::Card`]
    /// por [`CARD_AUTO_DISMISS_MS`] ms.
    pub fn show_warning_card(&mut self, title: String, body: String, now_ms: u64) {
        self.show_card_inner(title, body, now_ms, true);
    }

    fn show_card_inner(&mut self, title: String, body: String, now_ms: u64, is_warning: bool) {
        self.now_ms = now_ms;
        self.card_notice = Some(IslandCardNotice {
            title,
            body,
            expires_at_ms: now_ms.saturating_add(CARD_AUTO_DISMISS_MS),
            is_warning,
        });
        if self.size_state != IslandSizeState::Expanded {
            self.set_size_state(IslandSizeState::Card);
        } else {
            self.sync_target_shape();
        }
    }

    /// Avança o relógio interno em `now_ms`, sincroniza timers, crossfade de
    /// chips e auto-fechamento de cartão, devolvendo os eventos que venceram
    /// agora para o chamador decidir entre aviso na ilha ou notificação do SO.
    pub fn tick_clock_at(&mut self, now_ms: u64) -> Vec<DueIslandEvent> {
        self.now_ms = now_ms;
        if self
            .media_highlight_until_ms
            .is_some_and(|until| now_ms >= until)
        {
            self.media_highlight_until_ms = None;
            if self.active_alerts.is_empty()
                && self.size_state == IslandSizeState::Alert
                && self.card_notice.is_none()
                && self.server_error.is_none()
            {
                self.set_size_state(IslandSizeState::Idle);
            }
        }
        if self
            .card_notice
            .as_ref()
            .is_some_and(|card| now_ms >= card.expires_at_ms)
        {
            self.card_notice = None;
            if self.size_state == IslandSizeState::Card {
                if !self.active_alerts.is_empty() {
                    self.set_size_state(IslandSizeState::Alert);
                } else {
                    self.set_size_state(IslandSizeState::Idle);
                }
            }
        }
        let due = self.store.collect_due_events(now_ms);
        if !due.is_empty() {
            self.persist_store();
        }
        let has_clock = self.clock_enabled && !self.is_discreet();
        let has_alarm = self.store.next_upcoming_reminder().is_some() && !self.is_discreet();
        self.motion
            .tick_chip_crossfade(has_clock, has_alarm, self.reduced_motion);
        self.sync_target_shape();
        due
    }

    /// Conveniência para avançar o relógio e entregar os eventos vencidos
    /// diretamente como avisos na ilha.
    pub fn tick_clock_with_island_alerts(&mut self, now_ms: u64) -> Vec<DueIslandEvent> {
        let due = self.tick_clock_at(now_ms);
        for event in due.iter().cloned() {
            self.push_due_alert(event);
        }
        due
    }

    /// Substitui a lista de agentes, detectando:
    /// - se algum agente em `Working` terminou (aciona `GorillaMood::Cheer`),
    /// - se surgiu um novo pedido de permissão ou espera (aciona o anel de
    ///   alerta sem reiniciar a coreografia nem piscar o conteúdo).
    pub fn set_agents(&mut self, next_agents: Vec<IslandAgent>) {
        let finished_now = self.agents.iter().any(|old| {
            old.state == IslandAgentState::Working
                && !next_agents.iter().any(|n| {
                    n.tab_id == old.tab_id
                        && matches!(
                            n.state,
                            IslandAgentState::Working
                                | IslandAgentState::Waiting
                                | IslandAgentState::AskingPermission
                        )
                })
        });
        let new_alert = next_agents.iter().any(|next| {
            matches!(
                next.state,
                IslandAgentState::AskingPermission | IslandAgentState::Waiting
            ) && !self.agents.iter().any(|old| {
                old.tab_id == next.tab_id
                    && matches!(
                        old.state,
                        IslandAgentState::AskingPermission | IslandAgentState::Waiting
                    )
            })
        });
        if finished_now {
            self.cheering = true;
            self.cheer_generation = self.cheer_generation.saturating_add(1);
        }
        self.agents = next_agents;
        self.sync_expansion();

        let counts = self.counts();
        self.motion
            .set_status_pulse(counts.has_active_pulse(), self.reduced_motion);
        self.sync_idle_chip_crossfade();
        self.sync_target_shape();
        if new_alert {
            self.motion.trigger_alert(self.reduced_motion);
        }
    }

    pub fn update(&mut self, msg: IslandMsg) {
        match msg {
            IslandMsg::TogglePanel => {
                if self.pinned {
                    self.pinned = false;
                    self.sync_expansion();
                } else {
                    self.pinned = true;
                    self.set_size_state(IslandSizeState::Expanded);
                }
            }
            IslandMsg::HoverEntered => {
                self.hover_active = true;
                self.hover_leave_pending = false;
                self.sync_expansion();
            }
            IslandMsg::HoverLeft => {
                self.hover_leave_pending = true;
            }
            IslandMsg::HoverLeaveTimeout => {
                if self.hover_leave_pending {
                    self.hover_leave_pending = false;
                    self.hover_active = false;
                    self.sync_expansion();
                }
            }
            IslandMsg::WindowUnfocused => {
                self.pinned = false;
                self.hover_active = false;
                self.hover_leave_pending = false;
                self.sync_expansion();
            }
            IslandMsg::ClosePanel => {
                self.pinned = false;
                self.hover_active = false;
                self.hover_leave_pending = false;
                self.sync_expansion();
            }
            IslandMsg::RevealTab(tab_id) => {
                self.set_size_state(IslandSizeState::Idle);
                self.pinned = false;
                self.hover_active = false;
                self.hover_leave_pending = false;
                self.active_tab_id = Some(tab_id.clone());
                let mut next = self.agents.clone();
                next.retain(|a| !(a.tab_id == tab_id && a.state == IslandAgentState::Finished));
                self.set_agents(next);
            }
            IslandMsg::DecidePermission { .. } => {}
            IslandMsg::WhatsAppPending(pending) => {
                if self.whatsapp.replace(pending) {
                    self.panel_tab = IslandPanelTab::Agents;
                    self.trigger_alert();
                }
                self.refresh_whatsapp_panel();
            }
            IslandMsg::WhatsAppDecide { id, send } => self.whatsapp.decide(id, send),
            IslandMsg::WhatsAppDecided { id, ok } => {
                if self.whatsapp.complete(&id, ok) {
                    self.refresh_whatsapp_panel();
                    if !ok {
                        self.show_warning_card(
                            labels::WHATSAPP_PENDING_TITLE.to_owned(),
                            labels::WHATSAPP_DECISION_ERROR.to_owned(),
                            now_epoch_ms(),
                        );
                    }
                }
            }
            IslandMsg::FrameTick(now) => {
                self.motion.tick_at(now);
            }
            IslandMsg::ClockTick => {
                let now_ms = now_epoch_ms();
                let _ = self.tick_clock_with_island_alerts(now_ms);
                if self
                    .media_highlight_until_ms
                    .is_some_and(|until| now_ms >= until)
                {
                    self.media_highlight_until_ms = None;
                    if self.active_alerts.is_empty()
                        && self.size_state == IslandSizeState::Alert
                        && self.card_notice.is_none()
                        && self.server_error.is_none()
                    {
                        self.set_size_state(IslandSizeState::Idle);
                    }
                    self.sync_target_shape();
                }
            }
            IslandMsg::MediaUpdated(track) => {
                if !self.media_enabled {
                    return;
                }
                let changed = self.media.as_ref().is_some_and(|previous| {
                    track.as_ref().is_some_and(|next| {
                        previous.title != next.title || previous.artist != next.artist
                    })
                });
                let artwork = track.as_ref().and_then(|media| media.artwork.as_ref());
                let previous_artwork = self.media.as_ref().and_then(|media| media.artwork.as_ref());
                if artwork != previous_artwork {
                    self.media_artwork = artwork
                        .cloned()
                        .map(iced::widget::image::Handle::from_bytes);
                }
                self.media = track;
                if changed {
                    let now_ms = now_epoch_ms();
                    let was_media_highlight = self
                        .media_highlight_until_ms
                        .is_some_and(|until| now_ms < until);
                    self.media_highlight_until_ms = Some(now_ms.saturating_add(3_000));
                    if self.active_alerts.is_empty()
                        && self.card_notice.is_none()
                        && self.server_error.is_none()
                        && (self.size_state == IslandSizeState::Idle
                            || (self.size_state == IslandSizeState::Alert && was_media_highlight))
                    {
                        self.set_size_state(IslandSizeState::Alert);
                    }
                    self.motion.trigger_alert(self.reduced_motion);
                }
                self.sync_target_shape();
            }
            IslandMsg::MediaPlayPause
            | IslandMsg::MediaNext
            | IslandMsg::MediaPrevious
            | IslandMsg::MediaCommandFinished => {}
            IslandMsg::SelectPanelTab(tab) => {
                self.panel_tab = tab;
                self.sync_target_shape();
            }
            IslandMsg::ReminderTextChanged(value) => {
                self.reminder_form.text = value;
                self.reminder_form.error = None;
            }
            IslandMsg::ReminderDateChanged(value) => {
                self.reminder_form.date = value;
                self.reminder_form.error = None;
            }
            IslandMsg::ReminderTimeChanged(value) => {
                self.reminder_form.time = value;
                self.reminder_form.error = None;
            }
            IslandMsg::ReminderRepeatSelected(repeat) => {
                self.reminder_form.repeat = repeat;
                self.reminder_form.error = None;
            }
            IslandMsg::ReminderAlarmToggled(alarm) => {
                self.reminder_form.alarm = alarm;
            }
            IslandMsg::ReminderSubmit => {
                let text = self.reminder_form.text.trim().to_owned();
                if text.is_empty() {
                    self.reminder_form.error = Some(labels::ISLAND_REMINDER_ERR_TEXT);
                    return;
                }
                let now_ms = now_epoch_ms();
                let Some(due_at_ms) = clock::parse_local_date_time(
                    &self.reminder_form.date,
                    &self.reminder_form.time,
                    now_ms,
                ) else {
                    self.reminder_form.error = Some(labels::ISLAND_REMINDER_ERR_DATETIME);
                    return;
                };
                let repeat = self.reminder_form.repeat;
                let alarm = self.reminder_form.alarm;
                if let Some(edit_id) = self.reminder_form.editing_id.take() {
                    let _ = self.update_reminder(&edit_id, text, due_at_ms, repeat, alarm);
                } else {
                    let _ = self.add_reminder(text, due_at_ms, repeat, alarm);
                }
                self.reminder_form = ReminderFormState::default();
            }
            IslandMsg::ReminderStartEdit(id) => {
                if let Some(rem) = self.store.reminders.iter().find(|r| r.id == id).cloned() {
                    self.reminder_form = ReminderFormState {
                        editing_id: Some(rem.id),
                        text: rem.text,
                        date: clock::format_local_date(rem.due_at_ms),
                        time: clock::hhmm(rem.due_at_ms),
                        repeat: rem.repeat,
                        alarm: rem.alarm,
                        error: None,
                    };
                    self.panel_tab = IslandPanelTab::Reminders;
                    self.sync_target_shape();
                }
            }
            IslandMsg::ReminderCancelEdit => {
                self.reminder_form = ReminderFormState::default();
            }
            IslandMsg::ReminderDelete(id) => {
                if self.reminder_form.editing_id.as_deref() == Some(id.as_str()) {
                    self.reminder_form = ReminderFormState::default();
                }
                let _ = self.remove_reminder(&id);
            }
            IslandMsg::ReminderSnooze { id, duration } => {
                let now_ms = now_epoch_ms();
                let _ = self.snooze_reminder(&id, duration, now_ms);
            }
            IslandMsg::ReminderComplete(id) => {
                let now_ms = now_epoch_ms();
                let _ = self.complete_reminder(&id, now_ms);
            }
            IslandMsg::TimerLabelChanged(value) => {
                self.timer_form.label = value;
                self.timer_form.error = None;
            }
            IslandMsg::TimerDurationChanged(value) => {
                self.timer_form.duration = value;
                self.timer_form.error = None;
            }
            IslandMsg::TimerSubmit => {
                let Some(secs) = parse_timer_duration_secs(&self.timer_form.duration) else {
                    self.timer_form.error = Some(labels::ISLAND_TIMER_ERR_DURATION);
                    return;
                };
                let label = self.timer_form.label.clone();
                let now_ms = now_epoch_ms();
                let _ = self.start_timer(label, secs, now_ms);
                self.timer_form = TimerFormState::default();
            }
            IslandMsg::TimerQuickStart(secs) => {
                let label = self.timer_form.label.clone();
                let now_ms = now_epoch_ms();
                let _ = self.start_timer(label, secs, now_ms);
                self.timer_form.label.clear();
                self.timer_form.error = None;
            }
            IslandMsg::TimerTogglePause(id) => {
                let now_ms = now_epoch_ms();
                let _ = self.toggle_timer_pause(&id, now_ms);
            }
            IslandMsg::TimerCancel(id) => {
                let _ = self.cancel_timer(&id);
            }
            IslandMsg::AlertSnooze { alert_id, duration } => {
                let now_ms = now_epoch_ms();
                let source = self
                    .active_alerts
                    .iter()
                    .find(|a| a.id == alert_id)
                    .map(|a| a.source.clone());
                match source {
                    Some(AlertSource::Reminder { id }) => {
                        let _ = self.snooze_reminder(&id, duration, now_ms);
                    }
                    Some(AlertSource::Timer { id }) => {
                        let _ = self.snooze_timer(&id, duration, now_ms);
                    }
                    None => {}
                }
            }
            IslandMsg::AlertComplete(alert_id) => {
                let now_ms = now_epoch_ms();
                let source = self
                    .active_alerts
                    .iter()
                    .find(|a| a.id == alert_id)
                    .map(|a| a.source.clone());
                match source {
                    Some(AlertSource::Reminder { id }) => {
                        let _ = self.complete_reminder(&id, now_ms);
                    }
                    Some(AlertSource::Timer { id }) => {
                        let _ = self.complete_timer(&id, now_ms);
                    }
                    None => {
                        self.active_alerts.retain(|a| a.id != alert_id);
                        if self.active_alerts.is_empty()
                            && self.size_state == IslandSizeState::Alert
                        {
                            self.set_size_state(IslandSizeState::Idle);
                        }
                    }
                }
            }
            IslandMsg::DismissCard => {
                self.card_notice = None;
                if self.size_state == IslandSizeState::Card {
                    if !self.active_alerts.is_empty() {
                        self.set_size_state(IslandSizeState::Alert);
                    } else {
                        self.set_size_state(IslandSizeState::Idle);
                    }
                }
            }
            IslandMsg::FileDragEntered => {
                self.set_file_drag_hot(true);
            }
            IslandMsg::FileDragLeft => {
                self.set_file_drag_hot(false);
            }
            IslandMsg::FileDropped(path) => {
                let now_ms = now_epoch_ms();
                let _ = self.drop_file(&path, now_ms);
            }
            IslandMsg::DrawerAttachToChat(_)
            | IslandMsg::DrawerAttachToTerminal(_)
            | IslandMsg::DrawerCopyPath(_) => {}
            IslandMsg::DrawerRemove(id) => {
                if self.remove_drawer_file(&id).is_err() {
                    self.show_warning_card(
                        labels::ISLAND_DRAWER_ERR_TITLE.to_owned(),
                        labels::ISLAND_DRAWER_ERR_REMOVE.to_owned(),
                        now_epoch_ms(),
                    );
                }
            }
        }
    }

    fn refresh_whatsapp_panel(&mut self) {
        self.sync_expansion();
        let pulse = self.counts().has_active_pulse();
        self.motion.set_status_pulse(pulse, self.reduced_motion);
        self.sync_idle_chip_crossfade();
        self.sync_target_shape();
    }

    fn sync_expansion(&mut self) {
        if self.is_expanded() {
            self.set_size_state(IslandSizeState::Expanded);
        } else if !self.active_alerts.is_empty() {
            self.set_size_state(IslandSizeState::Alert);
        } else {
            self.set_size_state(IslandSizeState::Idle);
        }
    }

    /// Snapshot do estado animado consumido por `agent_island_panel`.
    pub fn panel_motion(&self) -> IslandPanelMotion {
        IslandPanelMotion {
            size_state: self.size_state,
            shape: self.motion.shape(),
            content_opacity: self.motion.expanded_opacity(),
            status_dot_scale: self.motion.status_dot().scale(),
            status_dot_alpha: self.motion.status_dot().alpha(),
            alert_ring: self.motion.alert_ring().sample(),
        }
    }

    /// Renderiza a pílula da ilha em canvas no topo da janela.
    pub fn view_pill(&self) -> Element<'_, IslandMsg> {
        let (program, canvas_width) = self.pill_program();
        let counts = program.counts;
        let pill = iced::widget::mouse_area(
            canvas::Canvas::new(program)
                .width(Length::Fixed(canvas_width))
                .height(Length::Fixed(PILL_CANVAS_HEIGHT)),
        )
        .on_enter(IslandMsg::HoverEntered)
        .on_exit(IslandMsg::HoverLeft);
        iced::widget::tooltip(
            pill,
            text::Text::new(labels::island_summary(
                counts.working,
                counts.waiting_badge(),
                counts.finished,
            )),
            iced::widget::tooltip::Position::Bottom,
        )
        .into()
    }

    fn pill_program(&self) -> (IslandPillProgram, f32) {
        let counts = self.counts();
        let discreet = self.is_discreet();
        let target_w = self.pill_width();
        let (pill_w, pill_h, pill_r) = if self.is_panel_visible() {
            if self.file_drag_hot {
                (
                    target_w.max(ISLAND_DROP_HOT_WIDTH),
                    ISLAND_DROP_HOT_HEIGHT,
                    ISLAND_DROP_HOT_RADIUS,
                )
            } else {
                (target_w, ISLAND_IDLE_HEIGHT, ISLAND_IDLE_RADIUS)
            }
        } else {
            let s = self.motion.shape();
            (
                s.width.max(MIN_SAFE_WIDTH),
                s.height.clamp(MIN_SAFE_HEIGHT, PILL_CANVAS_HEIGHT),
                s.radius.clamp(0.0, PILL_CANVAS_HEIGHT / 2.0),
            )
        };
        let timer_chip = if discreet {
            None
        } else {
            self.store
                .primary_timer(self.now_ms)
                .map(|(timer, rem)| PillTimerChip {
                    text: labels::format_timer_countdown(rem),
                    paused: timer.status == TimerStatus::Paused,
                    urgent: timer.status == TimerStatus::Running && rem <= 10,
                })
        };
        let clock_text = if !discreet && self.clock_enabled {
            Some(clock::hhmm(self.now_ms))
        } else {
            None
        };
        let alarm_text = if !discreet {
            self.store
                .next_upcoming_reminder()
                .map(|rem| clock::hhmm(rem.due_at_ms))
        } else {
            None
        };
        let (clock_alpha, alarm_alpha) = match (&clock_text, &alarm_text) {
            (Some(_), Some(_)) => (
                self.motion.chip_fade().clock_weight(),
                self.motion.chip_fade().alarm_weight(),
            ),
            (Some(_), None) => (1.0, 0.0),
            (None, Some(_)) => (0.0, 1.0),
            (None, None) => (0.0, 0.0),
        };
        // Largura fixa do canvas acomoda a pílula com overshoot e anel de alerta
        // sem deslocar o layout vizinho na topbar.
        let canvas_width = pill_w.max(target_w).max(160.0) + 32.0;
        let program = IslandPillProgram {
            counts,
            base_mood: if self.file_drag_hot {
                GorillaMood::Wave
            } else {
                choose_gorilla_mood(&self.agents, self.is_expanded(), false)
            },
            cheer_generation: self.cheer_generation,
            pill_width: pill_w,
            pill_height: pill_h,
            pill_radius: pill_r,
            pill_opacity: self.motion.pill_opacity(),
            status_dot_scale: self.motion.status_dot().scale(),
            status_dot_alpha: self.motion.status_dot().alpha(),
            alert_ring: self.motion.alert_ring().sample(),
            has_server_error: self.server_error.is_some(),
            reduced_motion: self.reduced_motion,
            discreet,
            file_drag_hot: self.file_drag_hot,
            drawer_count: if discreet {
                0
            } else {
                self.store.drawer_files.len()
            },
            timer_chip,
            media_chip: self.media.as_ref().map(|media| PillMediaChip {
                text: media_chip_text(&media.title, &media.artist),
                artwork: self.media_artwork.clone(),
            }),
            clock_text,
            alarm_text,
            clock_alpha,
            alarm_alpha,
        };
        (program, canvas_width)
    }

    /// Renderiza o painel (ou aviso/cartão) com forma, sombra e opacidade
    /// conduzidos pelo motor de movimento.
    pub fn view_panel(&self) -> Element<'_, IslandMsg> {
        iced::widget::mouse_area(agent_island_panel::view_panel_full(
            IslandPanelData {
                agents: &self.agents,
                whatsapp: self.whatsapp.pending(),
                whatsapp_busy: self.whatsapp.is_busy(),
                server_error: self.server_error.as_ref(),
                active_tab: self.panel_tab,
                active_alert: self.active_alerts.first(),
                card_notice: self.card_notice.as_ref(),
                reminders: &self.store.reminders,
                timers: &self.store.timers,
                drawer_files: &self.store.drawer_files,
                reminder_form: Some(&self.reminder_form),
                timer_form: Some(&self.timer_form),
                media: self.media.as_ref(),
                media_artwork: self.media_artwork.as_ref(),
                now_ms: self.now_ms,
            },
            self.panel_motion(),
        ))
        .on_enter(IslandMsg::HoverEntered)
        .on_exit(IslandMsg::HoverLeft)
        .into()
    }
}

/// Estado interno do `canvas::Program` da pílula, persistido entre quadros.
#[derive(Debug, Default)]
struct PillCanvasState {
    initialized: bool,
    micro: MicroInteraction,
    last_frame_at: Option<Instant>,
    gorilla_tick: u64,
    last_pose_step_at: Option<Instant>,
    last_mood: Option<GorillaMood>,
    seen_cheer_generation: u64,
    cheer_until: Option<Instant>,
}

impl PillCanvasState {
    fn effective_mood(&self, base_mood: GorillaMood, now: Option<Instant>) -> GorillaMood {
        if base_mood == GorillaMood::Wave {
            return GorillaMood::Wave;
        }
        let cheering = match (self.cheer_until, now) {
            (Some(until), Some(t)) => t < until,
            (Some(_), None) => true,
            (None, _) => false,
        };
        if cheering {
            GorillaMood::Cheer
        } else {
            base_mood
        }
    }
}

struct PillTimerChip {
    text: String,
    paused: bool,
    urgent: bool,
}

struct PillMediaChip {
    text: String,
    artwork: Option<iced::widget::image::Handle>,
}

struct IslandPillProgram {
    counts: IslandCounts,
    base_mood: GorillaMood,
    cheer_generation: u64,
    pill_width: f32,
    pill_height: f32,
    pill_radius: f32,
    pill_opacity: f32,
    status_dot_scale: f32,
    status_dot_alpha: f32,
    alert_ring: Option<AlertRingSample>,
    has_server_error: bool,
    reduced_motion: bool,
    discreet: bool,
    file_drag_hot: bool,
    drawer_count: usize,
    timer_chip: Option<PillTimerChip>,
    media_chip: Option<PillMediaChip>,
    clock_text: Option<String>,
    alarm_text: Option<String>,
    clock_alpha: f32,
    alarm_alpha: f32,
}

impl IslandPillProgram {
    fn pill_rect(&self, bounds: Rectangle, scale: f32) -> Rectangle {
        let w = (self.pill_width * scale).min(bounds.width);
        let h = (self.pill_height * scale).min(bounds.height);
        let x = ((bounds.width - w) / 2.0).max(0.0);
        let y = ((bounds.height - h) / 2.0).max(0.0);
        Rectangle {
            x,
            y,
            width: w,
            height: h,
        }
    }

    fn global_pill_rect(&self, bounds: Rectangle, scale: f32) -> Rectangle {
        let pill = self.pill_rect(bounds, scale);
        Rectangle {
            x: bounds.x + pill.x,
            y: bounds.y + pill.y,
            width: pill.width,
            height: pill.height,
        }
    }
}

impl canvas::Program<IslandMsg> for IslandPillProgram {
    type State = PillCanvasState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<IslandMsg>> {
        if !state.initialized {
            state.initialized = true;
            state.seen_cheer_generation = self.cheer_generation;
        }

        let scale = state.micro.scale_factor(self.reduced_motion);
        let global_pill = self.global_pill_rect(bounds, scale);

        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let was_animating = state.micro.is_animating();
                state.micro.set_hovered(cursor.is_over(global_pill));
                if !was_animating && state.micro.is_animating() {
                    state.last_frame_at = None;
                }
                state.micro.is_animating().then(Action::request_redraw)
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                let was_animating = state.micro.is_animating();
                state.micro.set_hovered(false);
                state.micro.set_pressed(false);
                if !was_animating && state.micro.is_animating() {
                    state.last_frame_at = None;
                }
                state.micro.is_animating().then(Action::request_redraw)
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if cursor.is_over(global_pill) {
                    state.micro.set_pressed(true);
                    state.last_frame_at = None;
                    return Some(Action::publish(IslandMsg::TogglePanel).and_capture());
                }
                None
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.micro.is_pressed() {
                    state.micro.set_pressed(false);
                    state.last_frame_at = None;
                    return Some(Action::request_redraw());
                }
                None
            }
            // Recebe eventos de arquivo direto no canvas da pílula (zero subscription ociosa).
            Event::Window(window::Event::FileHovered(_)) => {
                if !self.file_drag_hot {
                    return Some(Action::publish(IslandMsg::FileDragEntered));
                }
                None
            }
            Event::Window(window::Event::FilesHoveredLeft) => {
                Some(Action::publish(IslandMsg::FileDragLeft))
            }
            Event::Window(window::Event::FileDropped(path)) => {
                Some(Action::publish(IslandMsg::FileDropped(path.clone())))
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if self.cheer_generation > state.seen_cheer_generation {
                    state.seen_cheer_generation = self.cheer_generation;
                    state.cheer_until = Some(*now + Duration::from_millis(CHEER_DURATION_MS));
                }
                if state.cheer_until.is_some_and(|until| *now >= until) {
                    state.cheer_until = None;
                }

                if state.micro.is_animating() {
                    let dt_ms = state
                        .last_frame_at
                        .map(|prev| now.saturating_duration_since(prev).as_secs_f32() * 1000.0)
                        .unwrap_or(16.0)
                        .clamp(1.0, 100.0);
                    state.last_frame_at = Some(*now);
                    state.micro.step(dt_ms);
                    if !state.micro.is_animating() {
                        state.last_frame_at = None;
                    }
                } else {
                    state.last_frame_at = None;
                }

                let mood = state.effective_mood(self.base_mood, Some(*now));
                if state.last_mood != Some(mood) {
                    state.last_mood = Some(mood);
                    state.gorilla_tick = 0;
                    state.last_pose_step_at = Some(*now);
                }

                let mut next_redraw: Option<Instant> = state.cheer_until;

                if let Some(interval_ms) = mood.frame_interval_ms() {
                    let interval = Duration::from_millis(interval_ms);
                    let last_step = state.last_pose_step_at.unwrap_or(*now);
                    if now.saturating_duration_since(last_step) >= interval {
                        state.gorilla_tick = state.gorilla_tick.saturating_add(1);
                        state.last_pose_step_at = Some(*now);
                    }
                    let pose_deadline = state.last_pose_step_at.unwrap_or(*now) + interval;
                    next_redraw = Some(match next_redraw {
                        Some(existing) if existing < pose_deadline => existing,
                        _ => pose_deadline,
                    });
                }

                if state.micro.is_animating() {
                    Some(Action::request_redraw())
                } else {
                    next_redraw.map(Action::request_redraw_at)
                }
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let scale = state.micro.scale_factor(self.reduced_motion);
        let pill = self.pill_rect(bounds, scale);

        let global_pill = Rectangle {
            x: bounds.x + pill.x,
            y: bounds.y + pill.y,
            width: pill.width,
            height: pill.height,
        };
        let hovered_now = cursor.is_over(global_pill);
        let hover_t = if state.micro.is_animating() || state.micro.hover_progress() > 0.0 {
            state.micro.hover_progress()
        } else if hovered_now {
            1.0
        } else {
            0.0
        };
        let press_t = state.micro.press_progress();

        let discreet_alpha = if self.discreet { 0.55 } else { 1.0 };
        let base_bg = if self.file_drag_hot {
            lerp_color(color_panel3(), color_accent(), 0.16)
        } else {
            lerp_color(color_panel2(), color_panel3(), hover_t)
        };
        let bg_color = scale_color_alpha(
            lerp_color(base_bg, color_panel(), press_t * 0.35),
            if self.discreet {
                0.55 + hover_t * 0.45
            } else {
                1.0
            },
        );

        let waiting_total = self.counts.waiting_badge();
        let border_color = scale_color_alpha(
            if self.file_drag_hot {
                color_accent()
            } else if self.has_server_error {
                color_error()
            } else if waiting_total > 0 {
                color_warn()
            } else {
                lerp_color(color_border(), color_border2(), hover_t.max(press_t))
            },
            if self.discreet {
                0.55 + hover_t * 0.45
            } else {
                1.0
            },
        );

        let radius = self.pill_radius.clamp(0.0, pill.height / 2.0);

        // Anel de alerta externo (3 pulsos em ~0,6 s; ausente em modo reduzido).
        if let Some(ring) = self.alert_ring.filter(|ring| ring.alpha > 0.01) {
            let alert_tint = if self.has_server_error {
                color_error()
            } else {
                color_warn()
            };
            let ring_x = (pill.x - ring.spread).max(0.5);
            let ring_y = (pill.y - ring.spread).max(0.5);
            let ring_w = (pill.width + ring.spread * 2.0).min(bounds.width - ring_x * 2.0);
            let ring_h = (pill.height + ring.spread * 2.0).min(bounds.height - ring_y * 2.0);
            if ring_w > 1.0 && ring_h > 1.0 {
                let ring_r = (radius + ring.spread).min(ring_h / 2.0);
                let ring_path = Path::rounded_rectangle(
                    Point::new(ring_x, ring_y),
                    Size::new(ring_w, ring_h),
                    border::Radius::from(ring_r),
                );
                frame.stroke(
                    &ring_path,
                    Stroke::default()
                        .with_color(scale_color_alpha(alert_tint, ring.alpha))
                        .with_width(1.5),
                );
            }
        }

        let pill_path = Path::rounded_rectangle(
            Point::new(pill.x, pill.y),
            Size::new(pill.width, pill.height),
            border::Radius::from(radius),
        );
        frame.fill(&pill_path, bg_color);

        let content_alpha = self.pill_opacity.clamp(0.0, 1.0)
            * if self.discreet {
                discreet_alpha + hover_t * (1.0 - discreet_alpha)
            } else {
                1.0
            };
        if content_alpha > 0.01 {
            let mood = state.effective_mood(self.base_mood, state.last_pose_step_at);
            let tick = state.gorilla_tick;

            // Desenha no mesmo `frame` (após o fundo da pílula e antes da borda) usando
            // coordenadas relativas a `pill.x`/`pill.y`. Evita `with_clip`, que em
            // `iced_wgpu` insere os meshes do sub-frame antes do buffer do frame pai
            // (deixando o gorila atrás da pílula) e não translada a origem para `pill.x`.
            let gorilla_rect = gorilla_bounds_in_pill(pill);
            draw_gorilla_alpha(
                &mut frame,
                gorilla_rect.position(),
                mood,
                tick,
                color_warn(),
                color_bg(),
                content_alpha,
            );

            let mut cursor_x = gorilla_rect.x + GORILLA_WIDTH;
            let center_y = pill.y + pill.height / 2.0;
            let max_right = pill.x + pill.width - PILL_PADDING_H + 0.5;

            if self.file_drag_hot {
                let drop_x = cursor_x + theme::ISLAND_CHIP_GAP;
                let avail = (max_right - drop_x).max(0.0);
                if avail >= theme::ISLAND_CHIP_ICON_SIZE + 8.0 {
                    frame.fill_text(canvas::Text {
                        content: labels::ICON_FOLDER_OPEN.to_owned(),
                        position: Point::new(drop_x, center_y),
                        max_width: 20.0,
                        color: scale_color_alpha(color_accent(), content_alpha),
                        size: 15.0_f32.into(),
                        line_height: text::LineHeight::default(),
                        font: theme::FONT_ICON,
                        align_x: text::Alignment::Left,
                        align_y: alignment::Vertical::Center,
                        shaping: text::Shaping::Advanced,
                    });
                    let text_x = drop_x + 15.0 + 5.0;
                    let text_max = (max_right - text_x).max(0.0);
                    if text_max > 12.0 {
                        frame.fill_text(canvas::Text {
                            content: labels::ISLAND_DROP_HINT.to_owned(),
                            position: Point::new(text_x, center_y),
                            max_width: text_max,
                            color: scale_color_alpha(color_text(), content_alpha),
                            size: 12.0_f32.into(),
                            line_height: text::LineHeight::default(),
                            font: theme::FONT_TITLE,
                            align_x: text::Alignment::Left,
                            align_y: alignment::Vertical::Center,
                            shaping: text::Shaping::Basic,
                        });
                    }
                }
            } else if !self.discreet {
                for (n, dot_color, pulses) in [
                    (self.counts.working, color_accent(), true),
                    (waiting_total, color_warn(), true),
                    (self.counts.finished, color_online(), false),
                ] {
                    if n == 0 {
                        continue;
                    }
                    let item_w = single_counter_width(n);
                    if cursor_x + item_w > max_right {
                        break;
                    }
                    cursor_x += COUNT_LEFT_GAP;
                    let dot_scale = if pulses { self.status_dot_scale } else { 1.0 };
                    let dot_alpha = if pulses {
                        self.status_dot_alpha * content_alpha
                    } else {
                        content_alpha
                    };
                    let dot_radius = (COUNT_DOT_SIZE / 2.0) * dot_scale;
                    let dot_center = Point::new(cursor_x + COUNT_DOT_SIZE / 2.0, center_y);
                    let dot = Path::circle(dot_center, dot_radius);
                    frame.fill(&dot, scale_color_alpha(dot_color, dot_alpha));
                    cursor_x += COUNT_DOT_SIZE + COUNT_TEXT_GAP;

                    frame.fill_text(canvas::Text {
                        content: n.to_string(),
                        position: Point::new(cursor_x, center_y),
                        max_width: 48.0,
                        color: scale_color_alpha(color_text2(), content_alpha),
                        size: theme::SIZE_LABEL.into(),
                        line_height: text::LineHeight::default(),
                        font: theme::FONT_MONO,
                        align_x: text::Alignment::Left,
                        align_y: alignment::Vertical::Center,
                        shaping: text::Shaping::Basic,
                    });

                    cursor_x += (digit_count(n) as f32) * COUNT_DIGIT_WIDTH;
                }

                // Chip de timer em andamento / pausado
                if let Some(timer) = &self.timer_chip {
                    let chip_w = theme::ISLAND_CHIP_GAP
                        + theme::ISLAND_CHIP_ICON_SIZE
                        + theme::ISLAND_CHIP_INNER_GAP
                        + measure_pill_label(&timer.text, theme::FONT_MONO);
                    if cursor_x + chip_w <= max_right {
                        cursor_x += theme::ISLAND_CHIP_GAP;
                        let icon_color = if timer.paused {
                            color_text3()
                        } else if timer.urgent {
                            color_warn()
                        } else {
                            color_accent()
                        };
                        let text_color = if timer.paused {
                            color_text3()
                        } else if timer.urgent {
                            color_warn()
                        } else {
                            color_text()
                        };
                        draw_pill_icon_chip(
                            &mut frame,
                            cursor_x,
                            center_y,
                            labels::ICON_TIMER,
                            &timer.text,
                            scale_color_alpha(icon_color, content_alpha),
                            scale_color_alpha(text_color, content_alpha),
                        );
                        cursor_x += chip_w - theme::ISLAND_CHIP_GAP;
                    }
                }

                // Slot de relógio <-> próximo alarme com crossfade suave.
                // Ele ocupa uma única faixa, mesmo durante o crossfade.
                let slot_chars = self
                    .clock_text
                    .as_ref()
                    .map(|s| s.chars().count())
                    .unwrap_or(0)
                    .max(
                        self.alarm_text
                            .as_ref()
                            .map(|s| s.chars().count())
                            .unwrap_or(0),
                    );
                if slot_chars > 0 {
                    let slot_text_width = self
                        .clock_text
                        .as_deref()
                        .map(|value| measure_pill_label(value, theme::FONT_MONO))
                        .unwrap_or(0.0)
                        .max(
                            self.alarm_text
                                .as_deref()
                                .map(|value| measure_pill_label(value, theme::FONT_MONO))
                                .unwrap_or(0.0),
                        );
                    let slot_w = theme::ISLAND_CHIP_GAP
                        + theme::ISLAND_CHIP_ICON_SIZE
                        + theme::ISLAND_CHIP_INNER_GAP
                        + slot_text_width;
                    if cursor_x + slot_w <= max_right {
                        let slot_x = cursor_x + theme::ISLAND_CHIP_GAP;
                        if let Some(clock_str) = &self.clock_text {
                            let alpha = self.clock_alpha.clamp(0.0, 1.0) * content_alpha;
                            if alpha > 0.01 {
                                draw_pill_icon_chip(
                                    &mut frame,
                                    slot_x,
                                    center_y,
                                    labels::ICON_SCHEDULE,
                                    clock_str,
                                    scale_color_alpha(color_text3(), alpha),
                                    scale_color_alpha(color_text2(), alpha),
                                );
                            }
                        }
                        if let Some(alarm_str) = &self.alarm_text {
                            let alpha = self.alarm_alpha.clamp(0.0, 1.0) * content_alpha;
                            if alpha > 0.01 {
                                draw_pill_icon_chip(
                                    &mut frame,
                                    slot_x,
                                    center_y,
                                    labels::ICON_ALARM,
                                    alarm_str,
                                    scale_color_alpha(color_warn(), alpha),
                                    scale_color_alpha(color_warn(), alpha),
                                );
                            }
                        }
                        cursor_x += slot_w;
                    }
                }

                // Chip de contagem de arquivos guardados na gaveta
                if self.drawer_count > 0 {
                    let count_text = self.drawer_count.to_string();
                    let chip_w = theme::ISLAND_CHIP_GAP
                        + theme::ISLAND_CHIP_ICON_SIZE
                        + theme::ISLAND_CHIP_INNER_GAP
                        + measure_pill_label(&count_text, theme::FONT_MONO);
                    if cursor_x + chip_w <= max_right {
                        cursor_x += theme::ISLAND_CHIP_GAP;
                        draw_pill_icon_chip(
                            &mut frame,
                            cursor_x,
                            center_y,
                            labels::ICON_FOLDER,
                            &count_text,
                            scale_color_alpha(color_accent(), content_alpha),
                            scale_color_alpha(color_text2(), content_alpha),
                        );
                        cursor_x += chip_w - theme::ISLAND_CHIP_GAP;
                    }
                }
                if let Some(media) = &self.media_chip {
                    let requested_w = theme::ISLAND_CHIP_GAP
                        + theme::ISLAND_CHIP_ICON_SIZE
                        + theme::ISLAND_CHIP_INNER_GAP
                        + measure_pill_label(&media.text, theme::FONT_BODY);
                    let available = (max_right - cursor_x - theme::ISLAND_CHIP_GAP).max(0.0);
                    let chip_w = requested_w.min(available + theme::ISLAND_CHIP_GAP);
                    if chip_w >= theme::ISLAND_CHIP_GAP + theme::ISLAND_CHIP_ICON_SIZE + 8.0 {
                        cursor_x += theme::ISLAND_CHIP_GAP;
                        let text_width = (chip_w
                            - theme::ISLAND_CHIP_GAP
                            - theme::ISLAND_CHIP_ICON_SIZE
                            - theme::ISLAND_CHIP_INNER_GAP)
                            .max(0.0);
                        let display_text = truncate_media_to_width(&media.text, text_width);
                        if let Some(handle) = media.artwork.as_ref() {
                            let art_bounds = Rectangle {
                                x: cursor_x,
                                y: center_y - theme::ISLAND_CHIP_ICON_SIZE / 2.0,
                                width: theme::ISLAND_CHIP_ICON_SIZE,
                                height: theme::ISLAND_CHIP_ICON_SIZE,
                            };
                            frame.draw_image(art_bounds, handle);
                            frame.fill_text(canvas::Text {
                                content: display_text.clone(),
                                position: Point::new(
                                    cursor_x
                                        + theme::ISLAND_CHIP_ICON_SIZE
                                        + theme::ISLAND_CHIP_INNER_GAP,
                                    center_y,
                                ),
                                max_width: (chip_w
                                    - theme::ISLAND_CHIP_GAP - theme::ISLAND_CHIP_ICON_SIZE
                                    - theme::ISLAND_CHIP_INNER_GAP).max(0.0),
                                color: scale_color_alpha(color_text(), content_alpha),
                                size: theme::ISLAND_CHIP_TEXT_SIZE.into(),
                                line_height: text::LineHeight::default(),
                                font: theme::FONT_BODY,
                                align_x: text::Alignment::Left,
                                align_y: alignment::Vertical::Center,
                                shaping: text::Shaping::Basic,
                            });
                        } else {
                            draw_pill_icon_chip(
                                &mut frame,
                                cursor_x,
                                center_y,
                                labels::ICON_MUSIC_NOTE,
                                &display_text,
                                scale_color_alpha(color_accent(), content_alpha),
                                scale_color_alpha(color_text(), content_alpha),
                            );
                        }
                        cursor_x += chip_w - theme::ISLAND_CHIP_GAP;
                    }
                }
            }
        }

        let border_width = if self.file_drag_hot { 1.75 } else { 1.0 };
        frame.stroke(
            &pill_path,
            Stroke::default()
                .with_color(border_color)
                .with_width(border_width),
        );

        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let scale = state.micro.scale_factor(self.reduced_motion);
        let global_pill = self.global_pill_rect(bounds, scale);
        if cursor.is_over(global_pill) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

/// Calcula o retângulo (`32 x 25`) ocupado pelo gorila dentro do retângulo da pílula.
pub fn gorilla_bounds_in_pill(pill: Rectangle) -> Rectangle {
    Rectangle {
        x: pill.x + PILL_PADDING_H,
        y: pill.y + (pill.height - GORILLA_HEIGHT) / 2.0,
        width: GORILLA_WIDTH,
        height: GORILLA_HEIGHT,
    }
}

fn draw_pill_icon_chip(
    frame: &mut canvas::Frame,
    x: f32,
    center_y: f32,
    icon: &'static str,
    label: &str,
    icon_color: Color,
    text_color: Color,
) {
    frame.fill_text(canvas::Text {
        content: icon.to_owned(),
        position: Point::new(x, center_y),
        max_width: theme::ISLAND_CHIP_ICON_SIZE + 4.0,
        color: icon_color,
        size: theme::ISLAND_CHIP_ICON_SIZE.into(),
        line_height: text::LineHeight::default(),
        font: theme::FONT_ICON,
        align_x: text::Alignment::Left,
        align_y: alignment::Vertical::Center,
        shaping: text::Shaping::Advanced,
    });
    let text_x = x + theme::ISLAND_CHIP_ICON_SIZE + theme::ISLAND_CHIP_INNER_GAP;
    draw_pill_chip_text(
        frame,
        label,
        Point::new(text_x, center_y),
        pill_chip_label_width(label),
        text_color,
        theme::FONT_MONO,
    );
}

fn draw_pill_chip_text(
    frame: &mut canvas::Frame,
    content: &str,
    position: Point,
    width: f32,
    color: Color,
    font: iced::Font,
) {
    let line_height = theme::ISLAND_CHIP_TEXT_SIZE * 1.5;
    frame.with_clip(
        Rectangle {
            x: position.x,
            y: position.y - line_height / 2.0,
            width: width.max(0.0),
            height: line_height,
        },
        |clipped| {
            clipped.fill_text(canvas::Text {
                content: content.to_owned(),
                position,
                max_width: f32::INFINITY,
                color,
                size: theme::ISLAND_CHIP_TEXT_SIZE.into(),
                line_height: text::LineHeight::default(),
                font,
                align_x: text::Alignment::Left,
                align_y: alignment::Vertical::Center,
                shaping: text::Shaping::Basic,
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gorilla::{clawd_hd, frame_spec, zed_sprite};

    #[test]
    fn texto_de_midia_e_chip_permanece_em_uma_linha_e_com_limite() {
        let title = "Teclado FULL Size Magnetico - Co... título longo\ncom quebra";
        let label = media_chip_text(title, "artista igualmente longo");

        assert!(label.chars().count() <= PILL_CHIP_MAX_LABEL_CHARS + 1);
        assert!(!label.chars().any(char::is_control));
        assert!(label.ends_with('…'));

        let chip = PillChip::Media {
            title: title.to_owned(),
            artist: "artista igualmente longo".to_owned(),
            playing: true,
        };
        let expected_text_width = pill_chip_label_width(&label);
        let actual_chip_width = pill_chip_width(&chip)
            - theme::ISLAND_CHIP_GAP
            - theme::ISLAND_CHIP_ICON_SIZE
            - theme::ISLAND_CHIP_INNER_GAP;
        assert_eq!(actual_chip_width, expected_text_width);
    }

    fn agent(id: &str, state: IslandAgentState) -> IslandAgent {
        IslandAgent::new(id, format!("Agent {id}"), "GSH", state)
    }

    #[test]
    fn hover_abre_e_recolhe_com_folga_cancelavel() {
        let mut island = AgentIsland::default();
        island.update(IslandMsg::HoverEntered);
        assert!(island.is_expanded());
        island.update(IslandMsg::HoverLeft);
        assert!(island.is_expanded());
        island.update(IslandMsg::HoverEntered);
        island.update(IslandMsg::HoverLeaveTimeout);
        assert!(island.is_expanded());
        island.update(IslandMsg::HoverLeft);
        island.update(IslandMsg::HoverLeaveTimeout);
        assert!(!island.is_expanded());
    }

    #[test]
    fn clique_fixa_e_perda_de_foco_desafixa_painel() {
        let mut island = AgentIsland::default();
        island.update(IslandMsg::TogglePanel);
        assert!(island.is_expanded());
        island.update(IslandMsg::WindowUnfocused);
        assert!(!island.is_expanded());
    }

    #[test]
    fn pedido_de_permissao_mantem_painel_aberto_ate_ser_resolvido() {
        let mut island = AgentIsland::default();
        island.set_agents(vec![agent("t1", IslandAgentState::AskingPermission)]);
        assert!(island.is_expanded());
        island.update(IslandMsg::ClosePanel);
        assert!(island.is_expanded());
        island.set_agents(Vec::new());
        assert!(!island.is_expanded());
    }

    #[test]
    fn resumo_acessivel_da_ilha_inclui_os_tres_contadores() {
        assert_eq!(
            labels::island_summary(2, 1, 3),
            "2 trabalhando · 1 esperando você · 3 terminaram"
        );
        assert_eq!(
            labels::island_workspace_label("workspace-curto"),
            "workspace-curto"
        );
        assert!(labels::island_workspace_label("workspace-com-nome-muito-longo").ends_with('…'));
    }

    #[test]
    fn prioridade_dos_estados_segue_permissao_esperando_trabalhando_terminou() {
        assert!(IslandAgentState::AskingPermission > IslandAgentState::Waiting);
        assert!(IslandAgentState::Waiting > IslandAgentState::Working);
        assert!(IslandAgentState::Working > IslandAgentState::Finished);

        // Todos juntos -> AskingPermission vence
        let all = vec![
            agent("1", IslandAgentState::Finished),
            agent("2", IslandAgentState::Working),
            agent("3", IslandAgentState::Waiting),
            agent("4", IslandAgentState::AskingPermission),
        ];
        assert_eq!(
            top_agent_state(&all),
            Some(IslandAgentState::AskingPermission)
        );
        assert_eq!(choose_gorilla_mood(&all, false, false), GorillaMood::Wave);
        assert_eq!(choose_gorilla_mood(&all, true, true), GorillaMood::Wave);

        // Sem AskingPermission -> Waiting vence Working e Finished
        let without_ask = vec![
            agent("1", IslandAgentState::Finished),
            agent("2", IslandAgentState::Working),
            agent("3", IslandAgentState::Waiting),
        ];
        assert_eq!(
            top_agent_state(&without_ask),
            Some(IslandAgentState::Waiting)
        );
        assert_eq!(
            choose_gorilla_mood(&without_ask, false, false),
            GorillaMood::Wave
        );

        // Sem Waiting -> Working vence Finished
        let working_and_finished = vec![
            agent("1", IslandAgentState::Finished),
            agent("2", IslandAgentState::Working),
        ];
        assert_eq!(
            top_agent_state(&working_and_finished),
            Some(IslandAgentState::Working)
        );
        assert_eq!(
            choose_gorilla_mood(&working_and_finished, false, false),
            GorillaMood::Typing
        );
        // Se um agente acabou de terminar enquanto outro trabalha, comemora por 1400ms
        assert_eq!(
            choose_gorilla_mood(&working_and_finished, false, true),
            GorillaMood::Cheer
        );

        // Só Finished -> Rest (fechada), Breathe (aberta) ou Cheer (recém-terminado)
        let only_finished = vec![agent("1", IslandAgentState::Finished)];
        assert_eq!(
            top_agent_state(&only_finished),
            Some(IslandAgentState::Finished)
        );
        assert_eq!(
            choose_gorilla_mood(&only_finished, false, false),
            GorillaMood::Rest
        );
        assert_eq!(
            choose_gorilla_mood(&only_finished, true, false),
            GorillaMood::Breathe
        );
        assert_eq!(
            choose_gorilla_mood(&only_finished, false, true),
            GorillaMood::Cheer
        );

        // Lista vazia -> None / Sleep
        let empty: Vec<IslandAgent> = Vec::new();
        assert_eq!(top_agent_state(&empty), None);
        assert_eq!(
            choose_gorilla_mood(&empty, false, false),
            GorillaMood::Sleep
        );
    }

    #[test]
    fn mapeia_status_do_core_para_estado_da_ilha() {
        let ask_update = StatusUpdate {
            pane_id: "t1".into(),
            status: TurnStatus::Waiting,
            event: Some(HookEvent::PermissionRequest),
            session_id: None,
            transcript_path: None,
            harness: Some(AgentHarness::Claude),
            files: Vec::new(),
        };
        assert_eq!(
            IslandAgentState::from_status_update(&ask_update, false),
            Some(IslandAgentState::AskingPermission)
        );

        let wait_update = StatusUpdate {
            event: Some(HookEvent::Notification),
            ..ask_update.clone()
        };
        assert_eq!(
            IslandAgentState::from_status_update(&wait_update, false),
            Some(IslandAgentState::Waiting)
        );

        let work_update = StatusUpdate {
            status: TurnStatus::Working,
            event: Some(HookEvent::PreToolUse),
            ..ask_update.clone()
        };
        assert_eq!(
            IslandAgentState::from_status_update(&work_update, false),
            Some(IslandAgentState::Working)
        );

        let idle_update = StatusUpdate {
            status: TurnStatus::Idle,
            event: Some(HookEvent::Stop),
            ..ask_update
        };
        assert_eq!(
            IslandAgentState::from_status_update(&idle_update, true),
            Some(IslandAgentState::Finished)
        );
        assert_eq!(
            IslandAgentState::from_status_update(&idle_update, false),
            None
        );
    }

    #[test]
    fn interpolacao_da_largura_da_pilula_e_suave_e_monotonica_em_modo_reduzido() {
        let empty_w = target_pill_width(IslandCounts::default());
        let one_w = target_pill_width(IslandCounts {
            working: 1,
            ..Default::default()
        });
        let two_w = target_pill_width(IslandCounts {
            working: 1,
            waiting: 1,
            ..Default::default()
        });
        let three_w = target_pill_width(IslandCounts {
            working: 1,
            waiting: 1,
            finished: 1,
            asking: 1,
        });

        assert!(empty_w < one_w);
        assert!(one_w < two_w);
        assert!(two_w < three_w);

        // Extremos e clamp da função pura
        assert!((interpolate_width(50.0, 110.0, -0.5) - 50.0).abs() < f32::EPSILON);
        assert!((interpolate_width(50.0, 110.0, 0.0) - 50.0).abs() < f32::EPSILON);
        assert!((interpolate_width(50.0, 110.0, 1.0) - 110.0).abs() < f32::EPSILON);
        assert!((interpolate_width(50.0, 110.0, 1.5) - 110.0).abs() < f32::EPSILON);

        // Em t = 0.5 com ease_out_cubic (1 - 0.5^3 = 0.875), já avançou 87.5% do percurso
        let mid = interpolate_width(50.0, 130.0, 0.5);
        assert!((mid - 120.0).abs() < 0.01);

        // Simulação frame a frame com ShapeTween em modo reduzido (sem overshoot, monotônico)
        let mut tween = ShapeTween::new(IslandShape::idle(empty_w));
        assert!(!tween.is_animating());

        let target_three = IslandShape::idle(three_w);
        tween.set_target(target_three, true);
        assert!(tween.is_animating());

        let mut last = tween.current().width;
        for _ in 0..16 {
            let next = tween.step(10.0).width;
            assert!(
                next >= last,
                "largura em modo reduzido deve crescer monotonicamente"
            );
            assert!(
                next <= three_w + f32::EPSILON,
                "modo reduzido não pode ter overshoot"
            );
            last = next;
        }
        assert!(!tween.is_animating());
        assert_eq!(tween.current().width.to_bits(), three_w.to_bits());

        // Encolhendo de volta para 1 contador
        let target_one = IslandShape::idle(one_w);
        tween.set_target(target_one, true);
        assert!(tween.is_animating());
        let mut last = tween.current().width;
        for _ in 0..16 {
            let next = tween.step(10.0).width;
            assert!(
                next <= last,
                "largura em modo reduzido deve diminuir monotonicamente"
            );
            assert!(
                next >= one_w - f32::EPSILON,
                "modo reduzido não pode ter undershoot"
            );
            last = next;
        }
        assert!(!tween.is_animating());
        assert_eq!(tween.current().width.to_bits(), one_w.to_bits());
    }

    #[test]
    fn shape_tween_tem_overshoot_de_largura_25pct_altura_20pct_raio_simples_e_fim_exato() {
        let start = IslandShape::idle(80.0);
        let target = IslandShape {
            width: ISLAND_EXPANDED_WIDTH,
            height: 336.0,
            radius: ISLAND_EXPANDED_RADIUS,
            shadow_blur: ISLAND_EXPANDED_SHADOW_BLUR,
            shadow_offset_y: ISLAND_EXPANDED_SHADOW_OFFSET_Y,
            shadow_alpha: ISLAND_EXPANDED_SHADOW_ALPHA,
        };
        let mut tween = ShapeTween::new(start);
        tween.set_target(target, false);
        assert!(tween.is_animating());

        let mut max_w = start.width;
        let mut max_h = start.height;
        let mut last_radius = start.radius;
        let mut last_shadow = start.shadow_blur;

        // 450 ms / 15 ms = 30 passos exatos
        for _ in 0..30 {
            let s = tween.step(15.0);
            if s.width > max_w {
                max_w = s.width;
            }
            if s.height > max_h {
                max_h = s.height;
            }
            // Raio e sombra devem usar ease simples (monotônicos, sem overshoot).
            assert!(
                s.radius >= last_radius - 1e-4 && s.radius <= target.radius + 1e-4,
                "raio não pode ter overshoot: prev={last_radius}, curr={}, target={}",
                s.radius,
                target.radius
            );
            assert!(
                s.shadow_blur >= last_shadow - 1e-4 && s.shadow_blur <= target.shadow_blur + 1e-4,
                "sombra não pode ter overshoot"
            );
            last_radius = s.radius;
            last_shadow = s.shadow_blur;
        }

        // Overshoot de largura ~25% além do alvo (delta = 700 -> pico ~780 + 175 = 955).
        let width_overshoot_ratio = (max_w - target.width) / (target.width - start.width);
        assert!(
            (0.22..=0.28).contains(&width_overshoot_ratio),
            "esperava overshoot de largura ~25%, obteve {:.3}",
            width_overshoot_ratio
        );

        // Overshoot de altura ~20% além do alvo (delta = 300 -> pico ~336 + 60 = 396).
        let height_overshoot_ratio = (max_h - target.height) / (target.height - start.height);
        assert!(
            (0.17..=0.23).contains(&height_overshoot_ratio),
            "esperava overshoot de altura ~20%, obteve {:.3}",
            height_overshoot_ratio
        );

        // Fim da animação: parado e valor final bit-a-bit exato, sem sobra.
        assert!(!tween.is_animating());
        let final_shape = tween.current();
        assert_eq!(final_shape.width.to_bits(), target.width.to_bits());
        assert_eq!(final_shape.height.to_bits(), target.height.to_bits());
        assert_eq!(final_shape.radius.to_bits(), target.radius.to_bits());
        assert_eq!(
            final_shape.shadow_blur.to_bits(),
            target.shadow_blur.to_bits()
        );
        assert_eq!(
            final_shape.shadow_offset_y.to_bits(),
            target.shadow_offset_y.to_bits()
        );
        assert_eq!(
            final_shape.shadow_alpha.to_bits(),
            target.shadow_alpha.to_bits()
        );

        // Recolhimento grande (780x336 -> 50x36) nunca pode produzir largura/altura negativa.
        let collapse_target = IslandShape::idle(50.0);
        tween.set_target(collapse_target, false);
        for _ in 0..30 {
            let s = tween.step(15.0);
            assert!(
                s.width >= MIN_SAFE_WIDTH - 0.5,
                "largura colapsou abaixo do piso: {}",
                s.width
            );
            assert!(
                s.height >= MIN_SAFE_HEIGHT - 0.5,
                "altura colapsou abaixo do piso: {}",
                s.height
            );
        }
        assert!(!tween.is_animating());
        assert_eq!(
            tween.current().width.to_bits(),
            collapse_target.width.to_bits()
        );
        assert_eq!(
            tween.current().height.to_bits(),
            collapse_target.height.to_bits()
        );
    }

    #[test]
    fn estados_de_tamanho_seguem_constantes_calibradas() {
        let agents = demo_agents();

        let idle = IslandShape::for_state(IslandSizeState::Idle, &agents, false);
        assert_eq!(idle.height.to_bits(), ISLAND_IDLE_HEIGHT.to_bits());
        assert_eq!(idle.radius.to_bits(), ISLAND_IDLE_RADIUS.to_bits());

        let alert = IslandShape::for_state(IslandSizeState::Alert, &agents, false);
        assert_eq!(alert.width.to_bits(), ISLAND_ALERT_WIDTH.to_bits());
        assert_eq!(alert.height.to_bits(), ISLAND_ALERT_HEIGHT.to_bits());

        let card = IslandShape::for_state(IslandSizeState::Card, &agents, false);
        assert!((ISLAND_CARD_MIN_WIDTH..=ISLAND_CARD_MAX_WIDTH).contains(&card.width));
        assert!((ISLAND_CARD_MIN_HEIGHT..=ISLAND_CARD_MAX_HEIGHT).contains(&card.height));
        assert!((ISLAND_CARD_MIN_RADIUS..=ISLAND_CARD_MAX_RADIUS).contains(&card.radius));

        let expanded = IslandShape::for_state(IslandSizeState::Expanded, &agents, false);
        assert_eq!(expanded.width.to_bits(), ISLAND_EXPANDED_WIDTH.to_bits());
        assert!(
            (ISLAND_EXPANDED_MIN_HEIGHT..=ISLAND_EXPANDED_MAX_HEIGHT).contains(&expanded.height)
        );
        assert_eq!(expanded.radius.to_bits(), ISLAND_EXPANDED_RADIUS.to_bits());
    }

    #[test]
    fn coreografia_forma_lidera_conteudo_segue_e_alerta_nao_reinicia_conteudo() {
        let mut island = AgentIsland::new(vec![agent("t1", IslandAgentState::Finished)]);
        assert_eq!(island.motion().pill_opacity().to_bits(), 1.0_f32.to_bits());
        assert_eq!(
            island.motion().expanded_opacity().to_bits(),
            0.0_f32.to_bits()
        );

        // Abre painel: forma lidera, pílula some em 200ms, expandido espera 100ms
        // e aparece em 250ms.
        island.update(IslandMsg::TogglePanel);
        assert_eq!(island.size_state(), IslandSizeState::Expanded);

        // Aos 50ms: pílula já está sumindo, expandido ainda invisível (dentro do atraso de 100ms).
        island.step_motion(50.0);
        assert!(island.motion().pill_opacity() < 1.0);
        assert_eq!(
            island.motion().expanded_opacity().to_bits(),
            0.0_f32.to_bits()
        );

        // Aos 200ms: pílula sumiu por completo; expandido já está entrando.
        island.step_motion(150.0);
        assert_eq!(island.motion().pill_opacity().to_bits(), 0.0_f32.to_bits());
        assert!(island.motion().expanded_opacity() > 0.0);
        assert!(island.motion().expanded_opacity() < 1.0);

        // Aos 350ms: expandido totalmente visível.
        island.step_motion(150.0);
        assert_eq!(
            island.motion().expanded_opacity().to_bits(),
            1.0_f32.to_bits()
        );

        // Disparar alerta enquanto aberto NÃO pode reiniciar a coreografia nem piscar o conteúdo.
        island.trigger_alert();
        assert!(island.motion().alert_ring().is_active());
        assert_eq!(
            island.motion().expanded_opacity().to_bits(),
            1.0_f32.to_bits()
        );
        island.step_motion(100.0);
        assert_eq!(
            island.motion().expanded_opacity().to_bits(),
            1.0_f32.to_bits()
        );
    }

    #[test]
    fn microinteracoes_anel_de_alerta_3x_e_ponto_pulsando_respeitam_modo_reduzido() {
        // Microinteração de hover (~140ms) e press (~120ms)
        let mut micro = MicroInteraction::new();
        micro.set_hovered(true);
        assert!(micro.is_animating());
        micro.step(70.0);
        assert!(micro.hover_progress() > 0.5 && micro.hover_progress() < 1.0);
        assert!(micro.scale_factor(false) > 1.0);
        assert_eq!(micro.scale_factor(true).to_bits(), 1.0_f32.to_bits());
        micro.step(70.0);
        assert!(!micro.is_animating());
        assert_eq!(micro.hover_progress().to_bits(), 1.0_f32.to_bits());

        micro.set_pressed(true);
        micro.step(120.0);
        assert!(!micro.is_animating());
        assert!(micro.scale_factor(false) < 1.0);

        // Anel de alerta: 3 pulsos em 600ms (picos em ~100ms, ~300ms, ~500ms)
        let mut ring = AlertRingPulse::new();
        ring.trigger(false);
        assert!(ring.is_active());
        ring.step(100.0);
        let p0 = ring.sample().expect("pulso 1 ativo");
        assert_eq!(p0.pulse_index, 0);
        assert!(p0.alpha > 0.4);
        ring.step(200.0);
        let p1 = ring.sample().expect("pulso 2 ativo");
        assert_eq!(p1.pulse_index, 1);
        assert!(p1.alpha > 0.3);
        ring.step(200.0);
        let p2 = ring.sample().expect("pulso 3 ativo");
        assert_eq!(p2.pulse_index, 2);
        assert!(p2.alpha > 0.2);
        ring.step(100.0);
        assert!(!ring.is_active());
        assert!(ring.sample().is_none());

        // Em modo reduzido o anel não pulsa.
        ring.trigger(true);
        assert!(!ring.is_active());
        assert!(ring.sample().is_none());

        // Ponto de status pulsando em loop (~1s) quando ativo; desligado em modo reduzido.
        let mut dot = StatusDotPulse::new();
        dot.set_active(true, false);
        assert!(dot.is_active());
        dot.step(250.0);
        assert!(dot.scale() > 1.15);
        dot.step(500.0);
        assert!(dot.scale() < 0.85);
        dot.set_active(true, true);
        assert!(!dot.is_active());
        assert_eq!(dot.scale().to_bits(), 1.0_f32.to_bits());
        assert_eq!(dot.alpha().to_bits(), 1.0_f32.to_bits());
    }

    #[test]
    fn sem_tween_ativo_assinatura_de_frames_nao_e_criada() {
        // Ilha vazia e parada: nenhuma assinatura de frames criada.
        let mut island = AgentIsland::new(Vec::new());
        assert!(!island.needs_animation_frames());
        assert_eq!(island.ui_subscription().units(), 0);

        // Ao abrir o painel, liga a assinatura de frames enquanto anima.
        island.update(IslandMsg::TogglePanel);
        assert!(island.needs_animation_frames());
        assert!(island.ui_subscription().units() > 0);

        // Quando o tween e a coreografia terminam (~450ms), desliga novamente.
        island.step_motion(SHAPE_ANIM_DURATION_MS + 10.0);
        assert!(!island.needs_animation_frames());
        assert_eq!(island.ui_subscription().units(), 0);

        // Em modo reduzido com agente trabalhando, após o fade curto não fica em loop.
        island.set_reduced_motion(true);
        island.set_agents(vec![agent("t1", IslandAgentState::Working)]);
        island.step_motion(REDUCED_FADE_DURATION_MS + 10.0);
        assert!(!island.needs_animation_frames());
        assert_eq!(island.ui_subscription().units(), 0);
    }

    #[test]
    fn transicoes_entre_estados_no_simulador_iced_test() {
        use iced::{Settings, Size};
        use iced_test::simulator::Simulator;

        theme::set_active(theme::ThemeVariant::Dark);
        std::env::set_var("ICED_TEST_BACKEND", "tiny-skia");

        let settings = Settings {
            fonts: theme::EMBEDDED_FONTS
                .iter()
                .map(|font| (*font).into())
                .collect(),
            default_font: theme::FONT_BODY,
            ..Default::default()
        };
        let temp_dir = tempfile::tempdir().expect("tempdir");

        let render_shot = |name: &str, view: Element<'_, IslandMsg>| -> image::RgbaImage {
            let mut sim = Simulator::with_size(settings.clone(), Size::new(1024.0, 620.0), view);
            let target = temp_dir.path().join(name);
            let generated = target.with_file_name(format!(
                "{}-tiny-skia.png",
                target
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .expect("file stem")
            ));
            sim.snapshot(&iced::Theme::Dark)
                .expect("snapshot render")
                .matches_image(&target)
                .expect("snapshot write");
            image::open(&generated)
                .expect("open generated png")
                .to_rgba8()
        };

        let mut island = AgentIsland::new(demo_agents());

        // 1. Ocioso: clique no centro da pílula emite TogglePanel.
        let pill_centered: Element<'_, IslandMsg> = iced::widget::container(island.view_pill())
            .width(iced::Fill)
            .height(iced::Fill)
            .center_x(iced::Fill)
            .center_y(iced::Fill)
            .into();
        let mut pill_sim = Simulator::with_size(
            settings.clone(),
            Size::new(260.0, PILL_CANVAS_HEIGHT),
            pill_centered,
        );
        pill_sim.point_at(Point::new(130.0, PILL_CANVAS_HEIGHT / 2.0));
        let _ = pill_sim.simulate(iced_test::simulator::click());
        let pill_msgs: Vec<IslandMsg> = pill_sim.into_messages().collect();
        assert_eq!(
            pill_msgs,
            vec![IslandMsg::TogglePanel, IslandMsg::HoverEntered]
        );

        // 2. Transição Ocioso -> Aviso (~470x52).
        island.set_size_state(IslandSizeState::Alert);
        island.step_motion(SHAPE_ANIM_DURATION_MS);
        let alert_img = render_shot("island-alert.png", island.view_panel());
        assert!(alert_img.width() > 0 && alert_img.height() > 0);

        // 3. Transição Aviso -> Cartão (~420-560 x 38-110).
        island.set_size_state(IslandSizeState::Card);
        island.step_motion(SHAPE_ANIM_DURATION_MS);
        let card_img = render_shot("island-card.png", island.view_panel());
        assert!(card_img.width() > 0 && card_img.height() > 0);

        // 4. Transição Ocioso -> Aberto: durante o atraso (50ms), forma lidera e
        // o botão "Permitir" ainda não apareceu; após 450ms aparece e é clicável.
        island.set_size_state(IslandSizeState::Idle);
        island.step_motion(SHAPE_ANIM_DURATION_MS);
        island.update(IslandMsg::TogglePanel);
        island.step_motion(50.0);
        let mut early_sim = Simulator::with_size(
            settings.clone(),
            Size::new(1024.0, 620.0),
            island.view_panel(),
        );
        assert!(
            early_sim.find(labels::ACTION_ALLOW).is_err(),
            "durante o atraso de 100ms, conteúdo expandido não deve aparecer ainda"
        );
        drop(early_sim);

        // Avança até o fim da mola (450ms): conteúdo visível e interativo.
        island.step_motion(400.0);
        let expanded_img = render_shot("island-expanded.png", island.view_panel());
        assert!(expanded_img.width() > 0 && expanded_img.height() > 0);

        let mut open_sim =
            Simulator::with_size(settings, Size::new(1024.0, 620.0), island.view_panel());
        open_sim
            .click(labels::ACTION_ALLOW)
            .expect("botão Permitir clicável no painel aberto");
        let panel_msgs: Vec<IslandMsg> = open_sim.into_messages().collect();
        assert_eq!(
            panel_msgs,
            vec![IslandMsg::DecidePermission {
                ask_id: labels::DEMO_ASK_1_ID.to_string(),
                decision: PermissionDecision::Allow,
            }]
        );
    }

    #[test]
    fn media_chip_reuses_artwork_between_views_until_bytes_change() {
        let mut island = AgentIsland::new(Vec::new());
        let mut track = crate::media_session::MediaTrack {
            title: "Faixa".into(),
            artist: "Artista".into(),
            playing: true,
            artwork: Some(vec![1, 2, 3]),
        };
        let artwork_id = |island: &AgentIsland| {
            island
                .pill_program()
                .0
                .media_chip
                .and_then(|chip| chip.artwork)
                .map(|handle| handle.id())
        };

        island.update(IslandMsg::MediaUpdated(Some(track.clone())));
        let first = artwork_id(&island).expect("capa inicial");
        assert_eq!(artwork_id(&island), Some(first));

        track.playing = false;
        island.update(IslandMsg::MediaUpdated(Some(track.clone())));
        assert_eq!(artwork_id(&island), Some(first));

        track.artwork = Some(vec![4, 5, 6]);
        island.update(IslandMsg::MediaUpdated(Some(track)));
        let second = artwork_id(&island).expect("capa nova");
        assert_ne!(first, second);

        island.update(IslandMsg::MediaUpdated(None));
        assert!(island.media_artwork.is_none());
    }

    #[test]
    fn media_chip_fake_controls_setting_and_highlight_lifecycle() {
        use crate::media_session::MediaTrack;

        struct FakeMediaBackend;
        impl FakeMediaBackend {
            fn emit(island: &mut AgentIsland, track: Option<MediaTrack>) {
                island.update(IslandMsg::MediaUpdated(track));
            }
        }

        let track = MediaTrack {
            title: "Faixa de teste".into(),
            artist: "Artista de teste".into(),
            playing: true,
            artwork: None,
        };
        let mut island = AgentIsland::new(Vec::new());
        assert!(island.active_chips().is_empty());
        FakeMediaBackend::emit(&mut island, Some(track.clone()));
        assert!(island.active_chips().contains(&PillChip::Media {
            title: track.title.clone(),
            artist: track.artist.clone(),
            playing: true,
        }));
        FakeMediaBackend::emit(&mut island, None);
        assert!(!island
            .active_chips()
            .iter()
            .any(|chip| matches!(chip, PillChip::Media { .. })));
        FakeMediaBackend::emit(&mut island, Some(track.clone()));
        FakeMediaBackend::emit(
            &mut island,
            Some(MediaTrack {
                title: "Faixa seguinte".into(),
                ..track.clone()
            }),
        );
        assert!(island.media_highlight_until_ms.is_some());

        island.set_media_enabled(false);
        assert!(!island
            .active_chips()
            .iter()
            .any(|chip| matches!(chip, PillChip::Media { .. })));
        FakeMediaBackend::emit(&mut island, Some(track.clone()));
        assert!(island.media.is_none());

        island.set_media_enabled(true);
        FakeMediaBackend::emit(&mut island, Some(track));
        FakeMediaBackend::emit(
            &mut island,
            Some(MediaTrack {
                title: "Outra faixa".into(),
                artist: "Artista de teste".into(),
                playing: true,
                artwork: None,
            }),
        );
        let until = island
            .media_highlight_until_ms
            .expect("destaque ao iniciar faixa");
        island.tick_clock_at(until.saturating_sub(1));
        assert!(island.media_highlight_until_ms.is_some());
        island.tick_clock_at(until);
        assert!(island.media_highlight_until_ms.is_none());
        assert_eq!(island.size_state(), IslandSizeState::Idle);
    }

    #[test]
    fn botao_midia_no_destaque_emite_mensagem_de_controle() {
        use iced::{Settings, Size};
        use iced_test::simulator::Simulator;
        let mut island = AgentIsland::new(Vec::new());
        let track = crate::media_session::MediaTrack {
            title: "Faixa".into(),
            artist: "Artista".into(),
            playing: true,
            artwork: None,
        };
        island.update(IslandMsg::MediaUpdated(Some(track.clone())));
        island.update(IslandMsg::MediaUpdated(Some(
            crate::media_session::MediaTrack {
                title: "Faixa seguinte".into(),
                ..track
            },
        )));
        island.step_motion(SHAPE_ANIM_DURATION_MS);
        let mut simulator = Simulator::with_size(
            Settings::default(),
            Size::new(ISLAND_ALERT_WIDTH, ISLAND_ALERT_HEIGHT),
            island.view_panel(),
        );
        simulator
            .click(labels::ICON_SKIP_NEXT)
            .expect("próxima faixa clicável");
        simulator
            .click(labels::ICON_PAUSE)
            .expect("pausar clicável");
        simulator
            .click(labels::ICON_SKIP_PREVIOUS)
            .expect("faixa anterior clicável");
        let messages: Vec<IslandMsg> = simulator.into_messages().collect();
        assert_eq!(
            messages,
            vec![
                IslandMsg::MediaNext,
                IslandMsg::MediaPlayPause,
                IslandMsg::MediaPrevious,
            ]
        );
    }

    #[test]
    fn poses_do_gorila_tem_ritmo_e_sprites_fieis_ao_flutter() {
        assert_eq!(GorillaMood::Sleep.frame_interval_ms(), None);
        assert_eq!(GorillaMood::Rest.frame_interval_ms(), None);
        assert_eq!(GorillaMood::Breathe.frame_interval_ms(), Some(650));
        assert_eq!(GorillaMood::Typing.frame_interval_ms(), Some(140));
        assert_eq!(GorillaMood::Wave.frame_interval_ms(), Some(280));
        assert_eq!(GorillaMood::Cheer.frame_interval_ms(), Some(90));

        for mood in [
            GorillaMood::Sleep,
            GorillaMood::Rest,
            GorillaMood::Breathe,
            GorillaMood::Typing,
            GorillaMood::Wave,
            GorillaMood::Cheer,
        ] {
            let spec = frame_spec(mood, 1);
            let pix = clawd_hd(spec);
            assert!(pix.filled_count() > 200, "pose {mood:?} vazia");
        }
        assert!(zed_sprite().filled_count() > 10);
    }

    #[test]
    fn gorila_fica_inteiro_dentro_do_contorno_da_pilula_em_todas_as_poses() {
        let counts = IslandCounts {
            asking: 1,
            working: 1,
            finished: 1,
            waiting: 0,
        };
        let target_width = target_pill_width(counts);
        let program = IslandPillProgram {
            counts,
            base_mood: GorillaMood::Wave,
            cheer_generation: 0,
            pill_width: target_width,
            pill_height: PILL_HEIGHT,
            pill_radius: PILL_RADIUS,
            pill_opacity: 1.0,
            status_dot_scale: 1.0,
            status_dot_alpha: 1.0,
            alert_ring: None,
            has_server_error: false,
            reduced_motion: false,
            discreet: false,
            file_drag_hot: false,
            drawer_count: 0,
            timer_chip: None,
            media_chip: None,
            clock_text: None,
            alarm_text: None,
            clock_alpha: 0.0,
            alarm_alpha: 0.0,
        };
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: PILL_CANVAS_HEIGHT,
        };
        let pill = program.pill_rect(bounds, 1.0);
        let g = gorilla_bounds_in_pill(pill);

        assert!(g.x >= pill.x + PILL_PADDING_H - f32::EPSILON);
        assert!(g.x + g.width <= pill.x + pill.width - PILL_PADDING_H + f32::EPSILON);
        assert!(g.y >= pill.y);
        assert!(g.y + g.height <= pill.y + pill.height);

        for mood in [
            GorillaMood::Sleep,
            GorillaMood::Rest,
            GorillaMood::Breathe,
            GorillaMood::Typing,
            GorillaMood::Wave,
            GorillaMood::Cheer,
        ] {
            for tick in 0..20 {
                let spec = frame_spec(mood, tick);
                let top_y = g.y + 1.0 + spec.dy;
                let bottom_y = g.y + (GORILLA_HEIGHT - 1.0) + spec.dy;
                assert!(
                    top_y >= pill.y,
                    "pose {mood:?} tick {tick} vazou pelo topo: {top_y} < {}",
                    pill.y
                );
                assert!(
                    bottom_y <= pill.y + pill.height,
                    "pose {mood:?} tick {tick} vazou por baixo: {bottom_y} > {}",
                    pill.y + pill.height
                );
            }
        }
    }

    #[test]
    fn largura_ociosa_calcula_0_1_2_3_chips_e_respeita_teto() {
        let w0 = calculate_idle_pill_width(&[], false);
        assert_eq!(w0.to_bits(), PILL_BASE_WIDTH.to_bits());

        let c_clock = PillChip::Clock("14:30".into());
        let c_timer = PillChip::Timer {
            remaining_secs: 90,
            paused: false,
        };
        let c_agent = PillChip::AgentStatus(IslandCounts {
            working: 2,
            waiting: 1,
            finished: 1,
            asking: 0,
        });

        let w1 = calculate_idle_pill_width(std::slice::from_ref(&c_clock), false);
        let w2 = calculate_idle_pill_width(&[c_agent.clone(), c_clock.clone()], false);
        let w3 =
            calculate_idle_pill_width(&[c_agent.clone(), c_timer.clone(), c_clock.clone()], false);
        assert!(w0 < w1);
        assert!(w1 < w2);
        assert!(w2 < w3);
        assert!(w3 <= PILL_IDLE_MAX_WIDTH);

        // Excesso de chips respeita o teto normal e libera teto maior com destaque/cartão.
        let many = vec![
            c_agent,
            c_timer.clone(),
            c_timer.clone(),
            c_timer.clone(),
            c_timer,
            PillChip::NextAlarm {
                time_hhmm: "15:00".into(),
                label: "Reunião".into(),
            },
            c_clock,
        ];
        let capped_normal = calculate_idle_pill_width(&many, false);
        let capped_highlight = calculate_idle_pill_width(&many, true);
        assert_eq!(capped_normal.to_bits(), PILL_IDLE_MAX_WIDTH.to_bits());
        assert_eq!(
            capped_highlight.to_bits(),
            PILL_HIGHLIGHT_MAX_WIDTH.to_bits()
        );
        assert!(capped_highlight > capped_normal);

        // Ao adicionar/remover chips na AgentIsland, o ShapeTween anima a mudança de largura.
        let t0 = 1_767_261_600_000;
        let mut island = AgentIsland::new(Vec::new());
        island.set_now_ms(t0);
        let initial_w = island.pill_width();
        assert!(!island.shape_tween().is_animating());

        island.set_clock_enabled(true);
        assert!(island.pill_width() > initial_w);
        assert!(island.shape_tween().is_animating());
        island.step_motion(SHAPE_ANIM_DURATION_MS + 10.0);
        assert!(!island.shape_tween().is_animating());
        assert_eq!(
            island.shape_tween().current().width.to_bits(),
            island.pill_width().to_bits()
        );

        let timer = island.start_timer("Build".into(), 120, t0);
        assert!(island.shape_tween().is_animating());
        island.step_motion(SHAPE_ANIM_DURATION_MS + 10.0);
        let with_timer_w = island.pill_width();
        assert!(with_timer_w > initial_w);

        island.cancel_timer(&timer.id);
        assert!(island.shape_tween().is_animating());
        assert!(island.pill_width() < with_timer_w);
    }

    #[test]
    fn retangulos_de_chips_em_sequencia_nao_sobrepoem_nem_vazam_em_escalas_comuns() {
        let timer = PillChip::Timer {
            remaining_secs: 2,
            paused: false,
        };
        let media = PillChip::Media {
            title: "Nomade".into(),
            artist: "Jean Tassy".into(),
            playing: true,
        };
        let files = PillChip::DrawerFiles(3);
        let clock = PillChip::Clock("14:30".into());
        let alarm = PillChip::NextAlarm {
            time_hhmm: "14:45".into(),
            label: "Reunião".into(),
        };
        let combinations = [
            vec![timer.clone(), media.clone()],
            vec![timer, media.clone(), files],
            vec![clock, alarm, media],
        ];

        for chips in combinations {
            let widths: Vec<f32> = chips.iter().map(pill_chip_width).collect();
            let logical_width: f32 = widths.iter().sum();
            for scale in [1.0_f32, 1.25, 1.5, 2.0] {
                let bounds = Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: logical_width * scale,
                    height: PILL_HEIGHT * scale,
                };
                let rects = sequence_chip_rects(&widths, bounds, scale);
                assert_eq!(rects.len(), chips.len());
                for (index, rect) in rects.iter().enumerate() {
                    assert!(rect.x >= bounds.x);
                    assert!(rect.x + rect.width <= bounds.x + bounds.width + f32::EPSILON);
                    for other in rects.iter().skip(index + 1) {
                        let intersects = rect.x < other.x + other.width
                            && other.x < rect.x + rect.width;
                        assert!(!intersects, "chips se sobrepõem em escala {scale}");
                    }
                }
            }
        }
    }

    #[test]
    fn crossfade_suave_entre_relogio_e_alarme_e_fluxo_alert_para_card() {
        let t0 = 1_767_261_600_000;
        let mut island = AgentIsland::new(Vec::new()).with_clock_enabled(true);
        island.set_now_ms(t0);
        let rem = island.add_reminder("Standup".into(), t0 + 60_000, ReminderRepeat::Daily, true);
        assert!(!island.motion().chip_fade().showing_alarm());

        // Após CLOCK_ALARM_SWAP_INTERVAL_SECS ticks de 1s, inicia fade suave para o alarme.
        for s in 1..=CLOCK_ALARM_SWAP_INTERVAL_SECS {
            let _ = island.tick_clock_at(t0 + s * 1_000);
        }
        assert!(island.motion().chip_fade().showing_alarm());
        assert!(island.motion().chip_fade().is_animating());
        island.step_motion(CHIP_CROSSFADE_DURATION_MS / 2.0);
        let mid_w = island.motion().chip_fade().alarm_weight();
        assert!(mid_w > 0.0 && mid_w < 1.0);
        island.step_motion(CHIP_CROSSFADE_DURATION_MS);
        assert!(!island.motion().chip_fade().is_animating());
        assert_eq!(
            island.motion().chip_fade().alarm_weight().to_bits(),
            1.0_f32.to_bits()
        );

        // Na hora do alarme, dispara Alert (~470x52).
        let due = island.tick_clock_with_island_alerts(t0 + 60_000);
        assert_eq!(due.len(), 1);
        assert_eq!(island.size_state(), IslandSizeState::Alert);
        assert_eq!(
            island.shape_tween().target().width.to_bits(),
            ISLAND_ALERT_WIDTH.to_bits()
        );
        assert_eq!(
            island.shape_tween().target().height.to_bits(),
            ISLAND_ALERT_HEIGHT.to_bits()
        );

        // Adiar (snooze 10 min) gera resposta curta no estado Card e reagenda o lembrete.
        let snoozed = island
            .snooze_reminder(&rem.id, SnoozeDuration::Min10, t0 + 61_000)
            .expect("lembrete adiado");
        assert_eq!(
            snoozed.due_at_ms,
            t0 + 61_000 + SnoozeDuration::Min10.as_ms()
        );
        assert_eq!(island.size_state(), IslandSizeState::Card);
        assert!(island.card_notice().is_some());

        // Após CARD_AUTO_DISMISS_MS, o cartão fecha automaticamente de volta para Idle.
        let _ = island.tick_clock_at(t0 + 61_000 + CARD_AUTO_DISMISS_MS);
        assert!(island.card_notice().is_none());
        assert_eq!(island.size_state(), IslandSizeState::Idle);
    }

    #[test]
    fn modo_so_quando_ha_algo_esconde_e_mostra_com_atividade() {
        let t0 = 1_767_261_600_000;
        let mut island = AgentIsland::new(Vec::new())
            .with_clock_enabled(true)
            .with_only_when_active(true);
        island.set_now_ms(t0);
        island.step_motion(SHAPE_ANIM_DURATION_MS + 10.0);

        // Sem atividade: modo discreto, sem chips, largura mínima e sem ticks da UI.
        assert!(island.is_discreet());
        assert!(island.active_chips().is_empty());
        assert_eq!(island.pill_width().to_bits(), PILL_DISCREET_WIDTH.to_bits());
        assert!(!island.needs_clock_tick());
        assert!(!island.needs_animation_frames());
        assert_eq!(island.ui_subscription().units(), 0);

        // Quando um timer inicia, sai do modo discreto, mostra chips e liga tick de 1s.
        let timer = island.start_timer("Foco".into(), 60, t0);
        assert!(!island.is_discreet());
        assert!(!island.active_chips().is_empty());
        assert!(island.pill_width() > PILL_DISCREET_WIDTH);
        assert!(island.needs_clock_tick());
        assert!(island.ui_subscription().units() > 0);

        // Ao cancelar o timer, volta a ficar discreta e zera o custo após a animação.
        island.cancel_timer(&timer.id);
        island.step_motion(SHAPE_ANIM_DURATION_MS + 10.0);
        assert!(island.is_discreet());
        assert!(island.active_chips().is_empty());
        assert!(!island.needs_clock_tick());
        assert_eq!(island.ui_subscription().units(), 0);

        // Quando um agente começa a trabalhar, também reaparece.
        island.set_agents(vec![agent("a1", IslandAgentState::Working)]);
        assert!(!island.is_discreet());
        assert!(!island.active_chips().is_empty());
    }

    #[test]
    fn load_from_persiste_round_trip_e_timers_vencidos_viram_alert_ao_abrir() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("island_state.json");
        let t0 = 1_767_261_600_000;

        {
            let mut island = AgentIsland::load_from(Some(path.clone()), t0);
            let _ = island.add_reminder(
                "Revisar PR".into(),
                t0 + 600_000,
                ReminderRepeat::Weekly,
                true,
            );
            let _ = island.start_timer("Chá".into(), 30, t0);
        }

        // Reabre 2 minutos depois: o timer de 30s venceu enquanto o app estava fechado.
        let reopened = AgentIsland::load_from(Some(path), t0 + 120_000);
        assert_eq!(reopened.reminders().len(), 1);
        assert_eq!(reopened.size_state(), IslandSizeState::Alert);
        let alert = reopened.active_alert().expect("aviso do timer vencido");
        assert!(matches!(alert.source, AlertSource::Timer { .. }));
        assert_eq!(alert.body, "Chá");
    }

    #[test]
    fn parse_timer_duration_aceita_minutos_segundos_e_mm_ss() {
        assert_eq!(parse_timer_duration_secs("5"), Some(300));
        assert_eq!(parse_timer_duration_secs("45s"), Some(45));
        assert_eq!(parse_timer_duration_secs("10m"), Some(600));
        assert_eq!(parse_timer_duration_secs("02:30"), Some(150));
        assert_eq!(parse_timer_duration_secs("1:05:10"), Some(3_910));
        assert_eq!(parse_timer_duration_secs("0"), None);
        assert_eq!(parse_timer_duration_secs("00:65"), None);
        assert_eq!(parse_timer_duration_secs("abc"), None);
    }

    #[test]
    fn format_path_for_terminal_coloca_aspas_quando_ha_espaco() {
        let simple = std::path::Path::new("/tmp/island_drawer/file-1-notas.txt");
        assert_eq!(
            format_path_for_terminal(simple),
            "/tmp/island_drawer/file-1-notas.txt"
        );

        let spaced = std::path::Path::new("/tmp/island_drawer/file-2-meu arquivo.txt");
        assert_eq!(
            format_path_for_terminal(spaced),
            "\"/tmp/island_drawer/file-2-meu arquivo.txt\""
        );
    }

    #[test]
    fn estado_quente_liga_e_desliga_com_hover_de_arquivo_e_anima_shape_tween() {
        let mut island = AgentIsland::new(Vec::new());
        island.step_motion(SHAPE_ANIM_DURATION_MS + 10.0);
        let idle_width = island.pill_width();
        assert!(!island.is_file_drag_hot());
        assert!(!island.needs_animation_frames());
        assert_eq!(island.ui_subscription().units(), 0);

        // Hover liga "quente": ShapeTween cresce largura e altura até o alvo quente.
        island.update(IslandMsg::FileDragEntered);
        assert!(island.is_file_drag_hot());
        assert!(island.needs_animation_frames());
        assert!(!island.is_panel_visible());
        assert!(island.shape_tween().target().width >= ISLAND_DROP_HOT_WIDTH);
        assert_eq!(
            island.shape_tween().target().height.to_bits(),
            ISLAND_DROP_HOT_HEIGHT.to_bits()
        );

        // Avança mola até assentar: para de pedir frames quando estável.
        island.step_motion(SHAPE_ANIM_DURATION_MS + 10.0);
        assert!(!island.needs_animation_frames());
        assert!(!island.is_panel_visible());
        assert_eq!(
            island.shape_tween().current().width.to_bits(),
            ISLAND_DROP_HOT_WIDTH.to_bits()
        );
        assert_eq!(
            island.shape_tween().current().height.to_bits(),
            ISLAND_DROP_HOT_HEIGHT.to_bits()
        );

        // Ao sair o arraste, volta ao normal e zera custo quando terminar.
        island.update(IslandMsg::FileDragLeft);
        assert!(!island.is_file_drag_hot());
        assert!(island.needs_animation_frames());
        island.step_motion(SHAPE_ANIM_DURATION_MS + 10.0);
        assert!(!island.needs_animation_frames());
        assert_eq!(
            island.shape_tween().current().width.to_bits(),
            idle_width.to_bits()
        );
        assert_eq!(
            island.shape_tween().current().height.to_bits(),
            ISLAND_IDLE_HEIGHT.to_bits()
        );
        assert_eq!(island.ui_subscription().units(), 0);
    }

    #[test]
    fn gaveta_chip_na_pilula_drop_e_remocao_mantem_zero_custo_parado() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state_path = dir.path().join("island_state.json");
        let src_file = dir.path().join("anexo.rs");
        std::fs::write(&src_file, b"fn main() {}\n").expect("write source");
        let src_dir = dir.path().join("subpasta");
        std::fs::create_dir_all(&src_dir).expect("mkdir");
        let t0 = 1_767_261_600_000;

        let mut island =
            AgentIsland::load_from(Some(state_path.clone()), t0).with_clock_enabled(false);
        island.step_motion(SHAPE_ANIM_DURATION_MS + 10.0);
        assert!(island.drawer_files().is_empty());
        assert_eq!(island.ui_subscription().units(), 0);

        // Recusa diretório com cartão de aviso curto.
        assert!(island.drop_file(&src_dir, t0).is_err());
        assert!(island.drawer_files().is_empty());
        assert!(island.card_notice().is_some_and(|n| n.is_warning));

        // Recusa arquivo acima do limite com aviso curto.
        assert!(island.drop_file_with_limit(&src_file, t0, 4).is_err());
        assert!(island.drawer_files().is_empty());
        assert!(island.card_notice().is_some_and(|n| n.is_warning));

        // Drop válido guarda cópia, liga chip na pílula e persiste.
        let saved = island.drop_file(&src_file, t0 + 100).expect("drop file");
        assert_eq!(island.drawer_files().len(), 1);
        assert!(island
            .active_chips()
            .iter()
            .any(|c| matches!(c, PillChip::DrawerFiles(1))));
        assert!(saved.stored_path.exists());
        assert_eq!(
            std::fs::read(&saved.stored_path).unwrap(),
            b"fn main() {}\n"
        );

        // Após expirar o cartão de confirmação e concluir a mola, custo parado volta a zero.
        let _ = island.tick_clock_at(t0 + 100 + CARD_AUTO_DISMISS_MS);
        island.step_motion(SHAPE_ANIM_DURATION_MS + 10.0);
        assert!(!island.needs_animation_frames());
        assert!(!island.needs_clock_tick());
        assert_eq!(island.ui_subscription().units(), 0);

        // Round-trip ao reabrir o app preserva a gaveta.
        let mut reopened =
            AgentIsland::load_from(Some(state_path), t0 + 10_000).with_clock_enabled(false);
        assert_eq!(reopened.drawer_files().len(), 1);
        assert_eq!(reopened.drawer_files()[0].id, saved.id);

        // Remover apaga a cópia em disco e limpa o chip.
        reopened.update(IslandMsg::DrawerRemove(saved.id));
        assert!(reopened.drawer_files().is_empty());
        assert!(!saved.stored_path.exists());
        assert!(src_file.exists());
        assert!(!reopened
            .active_chips()
            .iter()
            .any(|c| matches!(c, PillChip::DrawerFiles(_))));
    }

    #[test]
    fn gaveta_de_arquivos_emite_mensagens_de_anexar_copiar_e_remover_no_iced_test() {
        use iced::{Settings, Size};
        use iced_test::simulator::Simulator;

        theme::set_active(theme::ThemeVariant::Dark);
        std::env::set_var("ICED_TEST_BACKEND", "tiny-skia");

        let settings = Settings {
            fonts: theme::EMBEDDED_FONTS
                .iter()
                .map(|font| (*font).into())
                .collect(),
            default_font: theme::FONT_BODY,
            ..Default::default()
        };

        let dir = tempfile::tempdir().expect("tempdir");
        let src_file = dir.path().join("spec projeto.md");
        std::fs::write(&src_file, b"# Spec\n").expect("write source");
        let t0 = 1_767_261_600_000;

        let mut island =
            AgentIsland::new(Vec::new()).with_drawer_dir(dir.path().join(DRAWER_DIR_NAME));

        // 1. Eventos de arquivo na pílula emitem FileDragEntered / FileDragLeft / FileDropped.
        let mut pill_sim = Simulator::with_size(
            settings.clone(),
            Size::new(320.0, PILL_CANVAS_HEIGHT),
            island.view_pill(),
        );
        let _ = pill_sim.simulate(vec![
            iced::Event::Window(window::Event::FileHovered(src_file.clone())),
            iced::Event::Window(window::Event::FilesHoveredLeft),
            iced::Event::Window(window::Event::FileDropped(src_file.clone())),
        ]);
        let pill_msgs: Vec<IslandMsg> = pill_sim.into_messages().collect();
        assert_eq!(
            pill_msgs,
            vec![
                IslandMsg::FileDragEntered,
                IslandMsg::FileDragLeft,
                IslandMsg::FileDropped(src_file.clone()),
            ]
        );

        // 2. Popula a gaveta, abre o painel na aba "Arquivos" e testa os botões de ação.
        let saved = island.drop_file(&src_file, t0).expect("drop file");
        island.set_size_state(IslandSizeState::Expanded);
        island.update(IslandMsg::SelectPanelTab(IslandPanelTab::Files));
        island.step_motion(SHAPE_ANIM_DURATION_MS + 10.0);

        let click_action = |label: &str| -> Vec<IslandMsg> {
            let mut sim = Simulator::with_size(
                settings.clone(),
                Size::new(1024.0, 620.0),
                island.view_panel(),
            );
            sim.click(label)
                .unwrap_or_else(|e| panic!("botão {label:?} clicável na gaveta: {e:?}"));
            sim.into_messages().collect()
        };

        assert_eq!(
            click_action(labels::ISLAND_DRAWER_ACTION_CHAT),
            vec![IslandMsg::DrawerAttachToChat(saved.id.clone())]
        );
        assert_eq!(
            click_action(labels::ISLAND_DRAWER_ACTION_TERMINAL),
            vec![IslandMsg::DrawerAttachToTerminal(saved.id.clone())]
        );
        assert_eq!(
            click_action(labels::ISLAND_DRAWER_ACTION_COPY_PATH),
            vec![IslandMsg::DrawerCopyPath(saved.id.clone())]
        );
        assert_eq!(
            click_action(labels::ISLAND_DRAWER_ACTION_REMOVE),
            vec![IslandMsg::DrawerRemove(saved.id)]
        );
    }
}
