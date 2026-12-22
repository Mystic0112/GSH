mod agents;
mod anim;
mod backdrop;
mod camera;
mod characters;
mod clawd;
mod courier;
pub mod crops;
mod dart_sort;
mod hud;
pub mod icons;
mod layout;
pub mod lots;
pub mod office;
mod office_paint;
mod paint;
mod pets;
mod pix;
mod raster;
mod world;
mod world_paint;
mod world_props;

use crate::{labels, theme};
use agents::Agents;
pub use agents::{resume_command, transcript_loops};
pub use agents::{AgentInput, AgentState, FarmCounts};
use anim::Anim;
use backdrop::{Backdrop, ScreenState};
use camera::Camera;
use gsh_team::Knock;
use gsh_team::KnockKind;
use iced::advanced::mouse::{click, Click};
use iced::widget::image::Handle;
use iced::widget::{
    button,
    canvas::{self, Action, Event},
    column, container, row, stack, text,
};
use iced::{
    mouse, touch, window, Background, Border, Element, Fill, Point, Rectangle, Renderer, Size,
    Theme, Vector,
};
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::time::Duration;
use world::{Mode, Prop};

/// Ritmo do `Animate` com movimento (20 quadros/s, o `_busyEvery` do Flutter) e sem (os
/// ociosos e os bichinhos andam devagar). O Flutter também usa um Timer e não um quadro por
/// vsync: cada quadro composto custa CPU e a aba pode ficar aberta por horas.
pub(crate) const FAST_TICK: Duration = Duration::from_millis(50);
pub(crate) const CALM_TICK: Duration = Duration::from_millis(140);
/// Semente da animação da minha cena (a dos colegas vem do id deles).
const ANIM_SEED: u32 = 0x6672_6d31;

fn spent_tokens(loops: &[gsh_team::FarmLoop]) -> u64 {
    loops.iter().fold(0_u64, |total, loop_| {
        total
            .saturating_add(loop_.input_tokens.max(0) as u64)
            .saturating_add(loop_.cache_read_tokens.max(0) as u64)
            .saturating_add(loop_.output_tokens.max(0) as u64)
    })
}

/// Zoom por pixel de rolagem (`exp(-dy * 0.0018)` do Flutter) e quantos pixels vale uma
/// linha da roda (o Flutter no Linux reporta 53 por clique).
const ZOOM_PER_PIXEL: f64 = 0.0018;
const WHEEL_LINE_PIXELS: f64 = 53.0;

#[derive(Debug, Clone)]
pub struct CourierFlight {
    pub from: Point,
    pub to: Point,
    pub path: Vec<Point>,
    pub bubble_at: Point,
    pub kind: KnockKind,
}

#[derive(Debug, Clone)]
pub enum Message {
    Focus(String),
    Office,
    Farm,
    MovePlot(usize, usize),
    ResetPlots,
    Pet(Point),
    Animate,
    Center,
    Pan(Vector),
    /// Ponto da janela, tamanho da janela e fator de zoom.
    Zoom(Point, iced::Size, f64),
    Resized(Size),
    AcceptKnock(String),
    RefuseKnock(String),
}

pub struct FarmPane {
    agents: Agents,
    local_loops: Vec<gsh_team::FarmLoop>,
    plot_positions: BTreeMap<String, usize>,
    pet_at: Option<(Point, std::time::Instant)>,
    peers: Vec<lots::Lot>,
    couriers: Vec<courier::Courier>,
    team_knocks: Vec<Knock>,
    door_targets: HashMap<String, String>,
    mode: Mode,
    camera: Camera,
    cache: canvas::Cache,
    /// Última janela conhecida: o fundo é refeito quando ela muda.
    view_size: Option<Size>,
    backdrop: Option<Backdrop>,
    /// A chama do HUD, rasterizada uma vez.
    flame: Handle,
    /// A animação da cena (relógio, bichos, purpurina, poeirinha); só anda no `Animate`.
    anim: Anim,
    /// O último `Animate`, para medir o `dt` (limitado em `Anim::update`).
    last_tick: Option<std::time::Instant>,
    /// A leitura dos transcripts já respondeu uma vez: antes disso quem aparece não é chegada.
    loops_seen: bool,
}
impl Default for FarmPane {
    fn default() -> Self {
        Self {
            agents: Agents::default(),
            peers: Vec::new(),
            couriers: Vec::new(),
            team_knocks: Vec::new(),
            door_targets: HashMap::new(),
            mode: Mode::Farm,
            local_loops: Vec::new(),
            plot_positions: BTreeMap::new(),
            pet_at: None,
            camera: Camera::default(),
            cache: canvas::Cache::new(),
            view_size: None,
            backdrop: None,
            flame: hud::flame(),
            anim: Anim::new(ANIM_SEED),
            last_tick: None,
            loops_seen: false,
        }
    }
}
impl FarmPane {
    /// De quanto em quanto o `Animate` precisa chegar com a fazenda à vista; `None` = nada se
    /// mexe (sem cenário montado). O tick rápido só existe com movimento que o peça: alguém
    /// trabalhando, esperando ou comemorando (eu ou um colega), purpurina, poeirinha, bicho
    /// apagando ou mensageiro andando. Só com ociosos e bichinhos, o tick calmo basta.
    pub(crate) fn tick_every(&self) -> Option<Duration> {
        let moving = |agents: &Agents, anim: &Anim| {
            anim.is_busy()
                || agents
                    .items
                    .iter()
                    .any(|a| matches!(a.input.state, AgentState::Working | AgentState::Waiting))
        };
        if !self.couriers.is_empty()
            || moving(&self.agents, &self.anim)
            || self
                .peers
                .iter()
                .any(|peer| moving(&peer.agents, &peer.anim))
        {
            Some(FAST_TICK)
        } else if self.backdrop.is_some() {
            // Cada cenário montado tem um mascote animado, mesmo sem agentes.
            Some(CALM_TICK)
        } else {
            None
        }
    }

    /// Anda a animação da cena (e a dos colegas) `dt` segundos. Sem fundo montado não há posto
    /// onde sentar: nada anda.
    fn advance(&mut self, dt: f32) {
        if let Some(backdrop) = &self.backdrop {
            let actors =
                characters::actors(&self.agents.items, &self.local_loops, &backdrop.posts());
            self.anim.update(dt, &actors, self.loops_seen);
        }
        for peer in &mut self.peers {
            let Some(backdrop) = &peer.backdrop else {
                continue;
            };
            let actors = characters::actors(&peer.agents.items, &peer.subagents, &backdrop.posts());
            peer.anim.update(dt, &actors, true);
        }
    }

    pub fn set_scenery(&mut self, scenery: gsh_config::schema::FarmScenery) {
        let mode = match scenery {
            gsh_config::schema::FarmScenery::Farm => Mode::Farm,
            gsh_config::schema::FarmScenery::Office => Mode::Office,
        };
        if self.mode != mode {
            self.mode = mode;
            self.relayout();
            self.cache.clear();
        }
    }

    #[cfg(test)]
    pub fn agent_states(&self) -> Vec<AgentState> {
        self.agents
            .items
            .iter()
            .map(|agent| agent.input.state)
            .collect()
    }
    pub fn counts(&self) -> FarmCounts {
        self.agents.counts()
    }
    pub fn plot_positions(&self) -> BTreeMap<String, usize> {
        self.plot_positions.clone()
    }
    pub fn waiting_queue(&self) -> Vec<String> {
        let mut groups: BTreeMap<String, Vec<&gsh_team::FarmLoop>> = BTreeMap::new();
        for item in self
            .local_loops
            .iter()
            .filter(|item| item.activity == gsh_team::Activity::Waiting)
        {
            groups
                .entry(
                    item.parent_id
                        .as_deref()
                        .map_or_else(|| item.id.clone(), str::to_owned),
                )
                .or_default()
                .push(item);
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| {
                duration.as_millis().min(i64::MAX as u128) as i64
            });
        let mut queue: Vec<(i64, String)> = groups
            .into_iter()
            .filter_map(|(id, waiting)| {
                let main = self
                    .local_loops
                    .iter()
                    .find(|item| item.id == id)
                    .or_else(|| waiting.first().copied())?;
                let oldest = waiting
                    .iter()
                    .map(|item| item.last_seen_ms)
                    .min()
                    .unwrap_or(main.last_seen_ms);
                let subagents: Vec<String> = waiting
                    .iter()
                    .filter(|item| item.parent_id.is_some())
                    .map(|item| {
                        item.agent_type
                            .as_deref()
                            .or(item.teammate.as_deref())
                            .map_or(item.title.as_str(), |name| name)
                            .to_owned()
                    })
                    .collect();
                let project = std::path::Path::new(&main.project)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map_or(main.project.as_str(), |name| name);
                let waited = now_ms.saturating_sub(oldest).max(0) as u64 / 1000;
                Some((
                    oldest,
                    labels::farm_queue_item(&main.title, project, waited, &subagents),
                ))
            })
            .collect();
        queue.sort_by_key(|(since, _)| *since);
        queue.into_iter().map(|(_, item)| item).collect()
    }
    pub fn set_plot_positions(&mut self, positions: BTreeMap<String, usize>) {
        if self.plot_positions == positions {
            return;
        }
        self.plot_positions = positions;
        if self.plot_positions.is_empty() {
            for (slot, agent) in self.agents.items.iter_mut().enumerate() {
                agent.slot = slot;
            }
        }
        self.apply_plot_positions();
        self.relayout();
        self.cache.clear();
    }
    fn apply_plot_positions(&mut self) {
        for agent in &mut self.agents.items {
            let Some(key) = agent.input.pane_id.strip_prefix("external:") else {
                continue;
            };
            let Some((harness, id)) = key.split_once(':') else {
                continue;
            };
            let Some(loop_) = self
                .local_loops
                .iter()
                .find(|item| item.harness == harness && item.id == id)
            else {
                continue;
            };
            if let Some(slot) = self.plot_positions.get(&loop_.project) {
                if self
                    .backdrop
                    .as_ref()
                    .is_none_or(|backdrop| *slot < backdrop.capacity())
                {
                    agent.slot = *slot;
                }
            }
        }
    }
    pub fn loop_target(&self, pane_id: &str) -> Option<(&str, &str, &str, bool)> {
        let key = pane_id.strip_prefix("external:")?;
        let (harness, id) = key.split_once(':')?;
        let loop_ = self
            .local_loops
            .iter()
            .find(|item| item.harness == harness && item.id == id)?;
        let stopped = matches!(
            loop_.activity,
            gsh_team::Activity::Idle | gsh_team::Activity::Sleeping | gsh_team::Activity::Done
        );
        Some((&loop_.harness, &loop_.id, &loop_.project, stopped))
    }
    pub fn sync_agents(&mut self, inputs: Vec<AgentInput>) {
        let inputs = inputs.into_iter().chain(self.transcript_agents()).collect();
        if self.agents.sync(inputs) {
            self.apply_plot_positions();
            self.relayout();
            self.cache.clear();
        }
    }
    pub fn sync_local_loops(&mut self, loops: Vec<gsh_team::FarmLoop>) {
        // a primeira leitura (mesmo vazia) é a "primeira carga": quem já estava lá não nasce com festa
        self.loops_seen = true;
        if self.local_loops == loops {
            return;
        }
        self.local_loops = loops;
        let local = self
            .agents
            .items
            .iter()
            .filter(|agent| !agent.input.pane_id.starts_with("external:"))
            .map(|agent| agent.input.clone())
            .collect();
        self.sync_agents(local);
    }

    fn transcript_agents(&self) -> impl Iterator<Item = AgentInput> + '_ {
        self.local_loops
            .iter()
            .filter(|l| l.parent_id.is_none())
            .map(|l| AgentInput {
                pane_id: format!("external:{}:{}", l.harness, l.id),
                name: l.title.clone(),
                state: match l.activity {
                    gsh_team::Activity::Waiting => AgentState::Waiting,
                    gsh_team::Activity::Idle
                    | gsh_team::Activity::Sleeping
                    | gsh_team::Activity::Done => AgentState::Idle,
                    _ => AgentState::Working,
                },
            })
    }

    pub(crate) fn transcript_subscription(&self) -> iced::Subscription<Vec<gsh_team::FarmLoop>> {
        iced::Subscription::run(|| {
            iced::futures::stream::unfold((None, true), |(mut seen, mut first)| async move {
                loop {
                    if !first {
                        tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                    }
                    first = false;
                    let result = tokio::task::spawn_blocking(|| {
                        let now =
                            i64::try_from(crate::agent_status::now_epoch_ms()).unwrap_or(i64::MAX);
                        agents::transcript_loops(now)
                    })
                    .await;
                    if let Ok(loops) = result {
                        if seen.as_ref() != Some(&loops) {
                            seen = Some(loops.clone());
                            return Some((loops, (seen, first)));
                        }
                    }
                }
            })
        })
    }
    pub fn sync_peers(&mut self, inputs: &[lots::PeerInput]) {
        if !lots::sync(&mut self.peers, inputs) {
            return;
        }
        if let Some(mine) = self.backdrop.as_mut() {
            for peer in &mut self.peers {
                peer.rebuild(mine, self.mode);
            }
            mine.extent.team = lots::team_bounds(
                mine,
                &mut self.peers,
                self.mode == Mode::Office,
                (mine.view.w, mine.view.h),
            );
            if self.camera.auto {
                self.camera.fit(&mine.extent, &mine.view);
            }
        }
        self.cache.clear();
    }
    pub fn sync_knocks(&mut self, knocks: Vec<Knock>, targets: HashMap<String, String>) {
        if self.team_knocks != knocks {
            self.team_knocks = knocks;
        }
        if self.door_targets != targets {
            self.door_targets = targets;
        }
    }
    pub fn door_overlay(&self) -> Element<'_, Message> {
        let cards = visible_door_cards(&self.team_knocks)
            .iter()
            .fold(column![].spacing(8), |cards, knock| {
                cards.push(team_door_card(knock, &self.door_targets))
            });
        container(row![iced::widget::Space::new().width(Fill), cards])
            .width(Fill)
            .height(Fill)
            .align_y(iced::alignment::Vertical::Bottom)
            .padding(iced::Padding {
                top: 0.0,
                right: 16.0,
                bottom: 16.0,
                left: 0.0,
            })
            .into()
    }
    pub fn add_courier(&mut self, flight: CourierFlight) {
        let now = std::time::Instant::now();
        self.couriers.retain(|courier| !courier.finished(now));
        self.couriers.push(courier::Courier::new(
            flight.from,
            flight.to,
            flight.path,
            flight.bubble_at,
            flight.kind,
        ));
        self.cache.clear();
    }
    pub fn courier_endpoints(
        &self,
        peer_id: &str,
        session_id: Option<&str>,
        local_tab: &str,
        outgoing: bool,
    ) -> Option<(Point, Point, Vec<Point>, Point)> {
        let mine = self.backdrop.as_ref()?;
        let peer = self.peers.iter().find(|lot| lot.id == peer_id)?;
        let peer_backdrop = peer.backdrop.as_ref()?;
        let agent_point = |items: &[agents::Agent], posts: &[world::Prop], id: &str| {
            items.iter().find(|a| a.input.pane_id == id).map(|a| {
                let p = characters::position(a, posts);
                Point::new(p.x - 11.0, p.y + 1.0)
            })
        };
        let peer_tab = session_id
            .and_then(|sid| {
                peer.contacts
                    .iter()
                    .find(|agent| agent.session_id.as_deref() == Some(sid))
            })
            .map_or(session_id.unwrap_or_default(), |agent| {
                agent.tab_id.as_str()
            });
        let remote_agent = agent_point(&peer.agents.items, &peer_backdrop.posts(), peer_tab)
            .map(|point| Point::new(point.x + peer.at.0 as f32, point.y + peer.at.1 as f32));
        let remote_at = remote_agent.unwrap_or_else(|| {
            let (x, y) = peer_backdrop.door;
            Point::new(x + peer.at.0 as f32, y + peer.at.1 as f32)
        });
        let local_agent = agent_point(&self.agents.items, &self.posts(), local_tab);
        let local_at = local_agent.unwrap_or_else(|| Point::new(mine.door.0, mine.door.1));
        let remote_bubble = remote_agent
            .map_or(Point::new(remote_at.x, remote_at.y - 25.0), |point| {
                Point::new(point.x + 18.0, point.y - 26.0)
            });
        let local_bubble = local_agent.map_or(Point::new(local_at.x, local_at.y - 25.0), |point| {
            Point::new(point.x + 18.0, point.y - 26.0)
        });
        let local_inside = Point::new(mine.door.0, mine.play.bottom as f32 - 4.0);
        let local_outside = Point::new(mine.door.0, mine.play.bottom as f32 + 8.0);
        let peer_inside = Point::new(
            peer_backdrop.door.0 + peer.at.0 as f32,
            peer.at.1 as f32 + peer_backdrop.play.bottom as f32 - 4.0,
        );
        let peer_outside = Point::new(
            peer_backdrop.door.0 + peer.at.0 as f32,
            peer.at.1 as f32 + peer_backdrop.play.bottom as f32 + 8.0,
        );
        Some(if outgoing {
            (
                local_at,
                remote_at,
                vec![
                    local_at,
                    local_inside,
                    local_outside,
                    peer_outside,
                    peer_inside,
                    remote_at,
                ],
                remote_bubble,
            )
        } else {
            (
                remote_at,
                local_at,
                vec![
                    remote_at,
                    peer_inside,
                    peer_outside,
                    local_outside,
                    local_inside,
                    local_at,
                ],
                local_bubble,
            )
        })
    }
    pub fn update(&mut self, message: Message) {
        let animate = matches!(&message, Message::Animate);
        match message {
            Message::Focus(_) => {}
            Message::AcceptKnock(id) | Message::RefuseKnock(id) => {
                self.team_knocks.retain(|knock| knock.id != id);
            }
            Message::Office => {
                self.mode = Mode::Office;
                self.relayout();
            }
            Message::Farm => {
                self.mode = Mode::Farm;
                self.relayout();
            }
            Message::MovePlot(from, to) => {
                if from != to {
                    let projects_at =
                        |slot: usize, agents: &[agents::Agent], loops: &[gsh_team::FarmLoop]| {
                            agents
                                .iter()
                                .find(|agent| agent.slot == slot)
                                .and_then(|agent| {
                                    let key = agent.input.pane_id.strip_prefix("external:")?;
                                    let (harness, id) = key.split_once(':')?;
                                    loops
                                        .iter()
                                        .find(|item| item.harness == harness && item.id == id)
                                        .map(|item| item.project.clone())
                                })
                        };
                    if let Some(source) = projects_at(from, &self.agents.items, &self.local_loops) {
                        let target = projects_at(to, &self.agents.items, &self.local_loops);
                        self.plot_positions.insert(source, to);
                        if let Some(target) = target {
                            self.plot_positions.insert(target, from);
                        }
                        self.apply_plot_positions();
                    }
                }
            }
            Message::ResetPlots => {
                self.plot_positions.clear();
                for (slot, agent) in self.agents.items.iter_mut().enumerate() {
                    agent.slot = slot;
                }
                self.apply_plot_positions();
            }
            Message::Pet(point) => self.pet_at = Some((point, std::time::Instant::now())),
            Message::Animate => {
                let now = std::time::Instant::now();
                self.couriers.retain(|courier| !courier.finished(now));
                if self
                    .pet_at
                    .is_some_and(|(_, at)| now.duration_since(at).as_secs_f32() >= 1.2)
                {
                    self.pet_at = None;
                }
                // o dt é o tempo real desde o último tick; depois de a aba ficar escondida ele
                // vem enorme e a animação o limita (sem salto nem rajada de faíscas)
                let dt = self
                    .last_tick
                    .replace(now)
                    .map_or(0.0, |last| now.duration_since(last).as_secs_f32());
                self.advance(dt);
            }
            Message::Center => {
                if let Some(b) = &self.backdrop {
                    self.camera.fit(&b.extent, &b.view);
                }
            }
            Message::Pan(delta) => {
                if let (Some(b), Some(size)) = (&self.backdrop, self.view_size) {
                    self.camera.pan(delta, &b.extent, size);
                }
            }
            Message::Zoom(at, view, factor) => {
                if let Some(b) = &self.backdrop {
                    self.camera.zoom_at(at, factor, &b.extent, view);
                }
            }
            Message::Resized(size) => {
                self.view_size = Some(size);
                self.relayout();
            }
        }
        if !animate {
            self.cache.clear();
        }
    }
    /// Refaz o mundo se a janela, o cenário ou o que ele precisa comportar mudaram
    /// (`_rebuild` do Flutter). Câmera enquadrada enquadra de novo; a que o usuário
    /// mexeu fica onde está, sem sair do mundo.
    /// ponytail: síncrono; assíncrono com debounce se a janela ficar lenta.
    fn relayout(&mut self) {
        let Some(size) = self.view_size else {
            return;
        };
        let need = self.agents.need();
        let mode = self.mode;
        if !self
            .backdrop
            .as_ref()
            .is_none_or(|b| b.size != size || b.mode != mode || b.outgrown(need))
        {
            return;
        }
        let first = self.backdrop.is_none();
        let backdrop = Backdrop::build(size, mode, need);
        self.agents.reslot(backdrop.capacity());
        let mut backdrop = backdrop;
        for peer in &mut self.peers {
            peer.rebuild(&backdrop, mode);
        }
        backdrop.extent.team = lots::team_bounds(
            &backdrop,
            &mut self.peers,
            mode == Mode::Office,
            (f64::from(size.width), f64::from(size.height)),
        );
        if self.camera.auto || first {
            self.camera.fit(&backdrop.extent, &backdrop.view);
        } else {
            self.camera.z = self.camera.z.max(backdrop.extent.z);
            self.camera.clamp_to(&backdrop.extent, size);
        }
        self.backdrop = Some(backdrop);
    }
    /// Postos dos agentes: canteiros na fazenda, ilhas no escritório (mesmo layout).
    fn posts(&self) -> Vec<Prop> {
        self.backdrop
            .as_ref()
            .map_or_else(Vec::new, Backdrop::posts)
    }
    /// Estado da tela de cada ilha: o agente que senta nela (slot = índice da ilha).
    fn screen_states(&self) -> Vec<ScreenState> {
        let count = self.posts().len();
        (0..count)
            .map(|i| {
                match self
                    .agents
                    .items
                    .iter()
                    .find(|a| a.slot == i)
                    .map(|a| a.input.state)
                {
                    Some(AgentState::Working) => ScreenState::Working,
                    Some(AgentState::Waiting) => ScreenState::Waiting,
                    _ => ScreenState::Off,
                }
            })
            .collect()
    }
    pub fn view(&self) -> Element<'_, Message> {
        // Fazenda | Escritório: pílula no canto da cena (_SceneryToggle em farm_hud.dart).
        let option = |label: &'static str, msg, active| {
            let (fg, bg) = if active {
                (theme::scene::HUD_TEXT, Some(theme::scene::HUD_INK))
            } else {
                (theme::scene::HUD_MUTED, None)
            };
            button(
                text(label.to_uppercase())
                    .font(theme::FONT_MONO_BOLD)
                    .size(theme::scene::TOGGLE_TEXT_SIZE)
                    .line_height(text::LineHeight::Relative(theme::scene::TOGGLE_LINE_HEIGHT)),
            )
            .padding(theme::scene::TOGGLE_PADDING)
            .on_press_maybe((!active).then_some(msg))
            .style(move |_: &Theme, _| button::Style {
                background: bg.map(Background::Color),
                text_color: fg,
                ..button::Style::default()
            })
        };
        let toggle = hud::hud_box(
            row![
                option(labels::FARM_FARM, Message::Farm, self.mode == Mode::Farm),
                option(
                    labels::FARM_OFFICE,
                    Message::Office,
                    self.mode == Mode::Office
                )
            ]
            .spacing(theme::scene::TOGGLE_GAP),
        );
        let stats = hud::Stats {
            tokens: spent_tokens(&self.local_loops),
            agents: self.agents.items.len(),
            subagents: self
                .local_loops
                .iter()
                .filter(|l| l.parent_id.is_some())
                .count(),
            counts: self.counts(),
        };
        let mut scene = stack![
            canvas::Canvas::new(Program(self)).width(Fill).height(Fill),
            container(hud::hud(&self.flame, &stats)).padding(theme::scene::HUD_MARGIN),
            container(toggle)
                .width(Fill)
                .align_right(Fill)
                .padding(theme::scene::HUD_MARGIN)
        ];
        if !self.plot_positions.is_empty() {
            scene = scene.push(
                container(
                    button(
                        text(labels::FARM_RESET_PLOTS)
                            .font(theme::font_body_medium())
                            .size(crate::tokens::TypeRole::Px11.size()),
                    )
                    .padding([5, 8])
                    .on_press(Message::ResetPlots),
                )
                .width(Fill)
                .height(Fill)
                .align_x(iced::alignment::Horizontal::Left)
                .align_y(iced::alignment::Vertical::Bottom)
                .padding(theme::scene::HUD_MARGIN),
            );
        }
        if self.agents.items.is_empty() && self.peers.is_empty() {
            scene = scene.push(hud::empty());
        }
        scene.width(Fill).height(Fill).into()
    }
}

struct Program<'a>(&'a FarmPane);

fn team_door_card<'a>(
    knock: &'a Knock,
    targets: &'a HashMap<String, String>,
) -> Element<'a, Message> {
    let palette = theme::palette();
    let target = targets
        .get(&knock.to_tab_id)
        .map_or(knock.to_tab_id.as_str(), String::as_str);
    let head = if knock.kind == KnockKind::File {
        labels::farm_team_door_file(
            &knock.from_name,
            &knock.from_agent,
            knock.file_name.as_deref().unwrap_or_default(),
            target,
        )
    } else {
        labels::farm_team_door_message(&knock.from_name, &knock.from_agent, target)
    };
    let mut body = column![
        text(labels::FARM_TEAM_DOOR_TITLE)
            .font(theme::font_body_medium())
            .size(crate::tokens::TypeRole::Px12.size())
            .color(palette.warn),
        iced::widget::Space::new().height(4),
        text(head)
            .font(theme::font_body())
            .size(crate::tokens::TypeRole::Px13_5.size())
            .color(palette.text),
    ]
    .spacing(4);
    let preview = knock.text.trim();
    if !preview.is_empty() {
        body = body.push(iced::widget::Space::new().height(2));
        body = body.push(
            text(preview)
                .font(theme::font_body_medium())
                .size(crate::tokens::TypeRole::Px12.size())
                .wrapping(iced::widget::text::Wrapping::Word)
                .height(iced::Length::Fixed(56.0))
                .color(palette.text2),
        );
    }
    let actions = row![
        iced::widget::Space::new().width(Fill),
        door_button(
            labels::FARM_TEAM_DOOR_REFUSE,
            false,
            Message::RefuseKnock(knock.id.clone())
        ),
        door_button(
            labels::FARM_TEAM_DOOR_OPEN,
            true,
            Message::AcceptKnock(knock.id.clone())
        ),
    ]
    .spacing(8);
    body = body.push(iced::widget::Space::new().height(10));
    body = body.push(actions);
    container(body)
        .width(Fill)
        .max_width(380)
        .padding(12)
        .style(move |_| container::Style {
            background: Some(palette.panel2.into()),
            border: Border {
                color: palette.warn,
                width: 1.0,
                radius: crate::tokens::Radius::Px8.px().into(),
            },
            ..container::Style::default()
        })
        .into()
}

fn visible_door_cards(knocks: &[Knock]) -> &[Knock] {
    let end = knocks.len().min(3);
    knocks.get(..end).unwrap_or_default()
}

fn door_button(
    label: &'static str,
    primary: bool,
    message: Message,
) -> iced::widget::Button<'static, Message> {
    let palette = theme::palette();
    button(
        text(label)
            .font(theme::font_body_medium())
            .size(crate::tokens::TypeRole::Px13.size()),
    )
    .padding([6, 10])
    .on_press(message)
    .style(move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: if primary {
                Some(
                    if hovered {
                        palette.panel3
                    } else {
                        palette.accent
                    }
                    .into(),
                )
            } else if hovered {
                Some(palette.panel3.into())
            } else {
                None
            },
            text_color: if primary { palette.bg } else { palette.text },
            border: Border {
                color: if primary {
                    palette.accent
                } else {
                    palette.border2
                },
                width: if primary { 0.0 } else { 1.0 },
                radius: crate::tokens::Radius::Px8.px().into(),
            },
            ..button::Style::default()
        }
    })
}

#[derive(Default)]
struct State {
    last: Option<Point>,
    pressed: Option<Point>,
    dragged: bool,
    click: Option<Click>,
    fingers: HashMap<touch::Finger, Point>,
    pinch_distance: Option<f32>,
    plot_drag: Option<usize>,
    plot_target: Option<usize>,
}
impl canvas::Program<Message> for Program<'_> {
    type State = State;
    fn update(
        &self,
        state: &mut State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        // a janela avisa o tamanho a cada quadro; se mudou, o fundo é refeito
        if matches!(event, Event::Window(window::Event::RedrawRequested(_)))
            && self.0.view_size != Some(bounds.size())
        {
            return Some(Action::publish(Message::Resized(bounds.size())));
        }
        match event {
            Event::Touch(touch::Event::FingerPressed { id, position }) => {
                let at = Point::new(position.x - bounds.x, position.y - bounds.y);
                state.fingers.insert(*id, at);
                if state.fingers.len() == 1 {
                    state.last = Some(at);
                    state.pressed = Some(at);
                    state.dragged = false;
                } else {
                    state.dragged = true;
                    state.pinch_distance = pinch_points(&state.fingers).map(|(a, b)| a.distance(b));
                }
                Some(Action::request_redraw().and_capture())
            }
            Event::Touch(touch::Event::FingerMoved { id, position }) => {
                let at = Point::new(position.x - bounds.x, position.y - bounds.y);
                if let Some(previous) = state.fingers.insert(*id, at) {
                    if state.fingers.len() >= 2 {
                        if let Some((a, b)) = pinch_points(&state.fingers) {
                            let distance = a.distance(b);
                            if let Some(old) = state.pinch_distance.filter(|old| *old > 0.0) {
                                let center = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
                                state.pinch_distance = Some(distance);
                                return Some(
                                    Action::publish(Message::Zoom(
                                        center,
                                        bounds.size(),
                                        f64::from(distance / old),
                                    ))
                                    .and_capture(),
                                );
                            }
                            state.pinch_distance = Some(distance);
                        }
                    } else {
                        state.last = Some(at);
                        if state.pressed.is_some_and(|start| start.distance(at) >= 4.0) {
                            state.dragged = true;
                        }
                        return Some(Action::publish(Message::Pan(at - previous)).and_capture());
                    }
                }
                Some(Action::request_redraw().and_capture())
            }
            Event::Touch(touch::Event::FingerLifted { id, position })
            | Event::Touch(touch::Event::FingerLost { id, position }) => {
                let at = Point::new(position.x - bounds.x, position.y - bounds.y);
                state.fingers.remove(id);
                state.pinch_distance = None;
                if state.fingers.is_empty() {
                    state.last = None;
                    let pressed = state.pressed.take();
                    if !state.dragged && pressed.is_some_and(|start| start.distance(at) < 4.0) {
                        if let Some(backdrop) = self.0.backdrop.as_ref() {
                            let world = self.0.camera.to_world(at);
                            if let Some(pet) =
                                pets::hit(backdrop.mode == Mode::Farm, backdrop.play, world)
                            {
                                return Some(Action::publish(Message::Pet(pet)).and_capture());
                            }
                        }
                        if let Some(agent) = characters::hit(
                            &self.0.agents.items,
                            &self.0.posts(),
                            self.0.camera,
                            at,
                        ) {
                            return Some(
                                Action::publish(Message::Focus(agent.input.pane_id.clone()))
                                    .and_capture(),
                            );
                        }
                    }
                    state.dragged = false;
                }
                Some(Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.last = cursor.position_in(bounds);
                state.pressed = state.last;
                state.dragged = false;
                // duplo clique recentraliza a câmera (onDoubleTap em farm_view.dart)
                let at = state.last?;
                state.plot_drag = plot_at(&self.0.posts(), self.0.camera, at);
                state.plot_target = state.plot_drag;
                let click = Click::new(at, mouse::Button::Left, state.click);
                state.click = Some(click);
                if click.kind() == click::Kind::Double {
                    return Some(Action::publish(Message::Center).and_capture());
                }
                Some(Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.last = None;
                let pressed = state.pressed.take();
                let from = state.plot_drag.take();
                let to = state.plot_target.take();
                if state.dragged {
                    if let (Some(from), Some(to)) = (from, to) {
                        if from != to {
                            return Some(
                                Action::publish(Message::MovePlot(from, to)).and_capture(),
                            );
                        }
                    }
                    return Some(Action::request_redraw().and_capture());
                }
                if !state.dragged {
                    if let (Some(start), Some(at)) = (pressed, cursor.position_in(bounds)) {
                        if (at.x - start.x).hypot(at.y - start.y) < 4.0 {
                            if let Some(backdrop) = self.0.backdrop.as_ref() {
                                let world = self.0.camera.to_world(at);
                                if let Some(pet) =
                                    pets::hit(backdrop.mode == Mode::Farm, backdrop.play, world)
                                {
                                    return Some(Action::publish(Message::Pet(pet)).and_capture());
                                }
                            }
                            if let Some(agent) = characters::hit(
                                &self.0.agents.items,
                                &self.0.posts(),
                                self.0.camera,
                                at,
                            ) {
                                return Some(
                                    Action::publish(Message::Focus(agent.input.pane_id.clone()))
                                        .and_capture(),
                                );
                            }
                        }
                    }
                }
                None
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let Some(previous) = state.last else {
                    return Some(Action::request_redraw());
                };
                let next = Point::new(position.x - bounds.x, position.y - bounds.y);
                state.last = Some(next);
                if state.plot_drag.is_some()
                    && state
                        .pressed
                        .is_some_and(|p| (next.x - p.x).hypot(next.y - p.y) >= 4.0)
                {
                    state.dragged = true;
                    state.plot_target = plot_at(&self.0.posts(), self.0.camera, next);
                    return Some(Action::request_redraw().and_capture());
                }
                if state
                    .pressed
                    .is_some_and(|p| (next.x - p.x).hypot(next.y - p.y) >= 4.0)
                {
                    state.dragged = true;
                }
                Some(Action::publish(Message::Pan(next - previous)).and_capture())
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let at = cursor.position_in(bounds)?;
                // iced: y > 0 = rolar para cima = aproximar (no Flutter, dy < 0)
                let pixels = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => f64::from(*y) * WHEEL_LINE_PIXELS,
                    mouse::ScrollDelta::Pixels { y, .. } => f64::from(*y),
                };
                if pixels == 0.0 {
                    return None;
                }
                let factor = (pixels * ZOOM_PER_PIXEL).exp();
                Some(Action::publish(Message::Zoom(at, bounds.size(), factor)).and_capture())
            }
            _ => None,
        }
    }
    fn draw(
        &self,
        _state: &State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let (size, camera) = (bounds.size(), self.0.camera);
        let posts = self.0.posts();
        // o canvas desenha as imagens por cima das formas de um mesmo geometry: cada camada vai no seu
        let base = self.0.cache.draw(renderer, size, |frame| {
            if let Some(backdrop) = &self.0.backdrop {
                paint::draw_backdrop(frame, camera, backdrop);
            }
        });
        let mut layers = vec![base];
        // telas acesas no escritório: entre o fundo e os agentes
        if let Some(backdrop) = self.0.backdrop.as_ref().filter(|b| b.mode == Mode::Office) {
            let mut screens = canvas::Frame::new(renderer, size);
            paint::draw_screens(
                &mut screens,
                camera,
                backdrop,
                &self.0.screen_states(),
                self.0.anim.t(),
            );
            layers.push(screens.into_geometry());
        }
        for peer in &self.0.peers {
            let Some(backdrop) = peer.backdrop.as_ref() else {
                continue;
            };
            let peer_camera = Camera {
                x: camera.x - peer.at.0,
                y: camera.y - peer.at.1,
                ..camera
            };
            let mut peer_layer = canvas::Frame::new(renderer, size);
            let clip_left = if backdrop.mode == Mode::Office && peer.clip > 0.0 {
                peer_camera
                    .to_screen(Point::new(peer.clip as f32, 0.0))
                    .x
                    .max(0.0)
            } else {
                0.0
            };
            let clip = Rectangle {
                x: clip_left,
                y: 0.0,
                width: (size.width - clip_left).max(0.0),
                height: size.height,
            };
            peer_layer.with_clip(clip, |layer| {
                paint::draw_backdrop(layer, peer_camera, backdrop);
                if backdrop.mode == Mode::Farm {
                    let label = labels::farm_peer_banner(&peer.name);
                    let center = peer_camera.to_screen(Point::new(backdrop.extent.cx as f32, 8.0));
                    let width = label.chars().count() as f32 * 6.0 + 12.0;
                    layer.fill_rectangle(
                        Point::new(center.x - width / 2.0, center.y),
                        Size::new(width, 13.0),
                        theme::scene::HUD_BG,
                    );
                    layer.fill_text(canvas::Text {
                        content: label,
                        position: Point::new(center.x - width / 2.0 + 5.0, center.y + 2.0),
                        color: theme::scene::HUD_TEXT,
                        size: iced::Pixels(8.0),
                        ..canvas::Text::default()
                    });
                }
                if backdrop.mode == Mode::Office {
                    let states: Vec<_> = (0..peer.backdrop.as_ref().map_or(0, Backdrop::capacity))
                        .map(|i| {
                            peer.agents.items.iter().find(|a| a.slot == i).map_or(
                                ScreenState::Off,
                                |a| match a.input.state {
                                    AgentState::Working => ScreenState::Working,
                                    AgentState::Waiting => ScreenState::Waiting,
                                    _ => ScreenState::Off,
                                },
                            )
                        })
                        .collect();
                    paint::draw_screens(layer, peer_camera, backdrop, &states, peer.anim.t());
                }
                characters::draw_leaving(layer, peer_camera, &peer.anim);
                characters::draw(
                    layer,
                    &peer.agents.items,
                    &backdrop.posts(),
                    peer_camera,
                    &peer.subagents,
                    &peer.anim,
                    backdrop.mode == Mode::Farm,
                );
                characters::draw_minis(
                    layer,
                    &peer.subagents,
                    &peer.agents.items,
                    &backdrop.posts(),
                    peer_camera,
                    &peer.anim,
                );
                paint::draw_puffs(layer, peer_camera, &peer.anim);
                if backdrop.mode == Mode::Farm {
                    paint::draw_front(layer, peer_camera, backdrop);
                }
                paint::draw_sparks(layer, peer_camera, &peer.anim);
            });
            layers.push(peer_layer.into_geometry());
        }
        let mut agents = canvas::Frame::new(renderer, size);
        let anim = &self.0.anim;
        characters::draw_leaving(&mut agents, camera, anim);
        characters::draw(
            &mut agents,
            &self.0.agents.items,
            &posts,
            camera,
            &self.0.local_loops,
            anim,
            self.0
                .backdrop
                .as_ref()
                .is_some_and(|backdrop| backdrop.mode == Mode::Farm),
        );
        characters::draw_minis(
            &mut agents,
            &self.0.local_loops,
            &self.0.agents.items,
            &posts,
            camera,
            anim,
        );
        if let Some(backdrop) = self.0.backdrop.as_ref() {
            // o mesmo relógio da cena: bichinhos e gorilas andam juntos, só no `Animate`
            let now = anim.t();
            let heart = self
                .0
                .pet_at
                .filter(|(_, at)| at.elapsed().as_secs_f32() < 1.2)
                .map(|(point, _)| point);
            pets::draw(
                &mut agents,
                backdrop.mode == Mode::Farm,
                backdrop.play,
                &posts,
                camera,
                now,
                heart,
            );
        }
        paint::draw_puffs(&mut agents, camera, anim);
        layers.push(agents.into_geometry());
        // a faixa da frente da fazenda passa por cima dos bichos
        if let Some(backdrop) = self.0.backdrop.as_ref().filter(|b| b.mode == Mode::Farm) {
            let mut front = canvas::Frame::new(renderer, size);
            paint::draw_front(&mut front, camera, backdrop);
            layers.push(front.into_geometry());
        }
        // a purpurina cai por cima de tudo, até das árvores da frente
        if !anim.sparks().is_empty() {
            let mut sparks = canvas::Frame::new(renderer, size);
            paint::draw_sparks(&mut sparks, camera, anim);
            layers.push(sparks.into_geometry());
        }
        let mut overlay = canvas::Frame::new(renderer, bounds.size());
        let now = std::time::Instant::now();
        for courier in &self.0.couriers {
            let pose = courier.pose(now);
            if pose.stage == courier::Stage::Done {
                continue;
            }
            let point = self.0.camera.to_screen(pose.at);
            let z = self.0.camera.scale();
            let pose_data = clawd::Pose {
                look: pose.direction,
                legs: pose.legs,
                blink: false,
                sleep: false,
                arms: if pose.stage == courier::Stage::Walk {
                    1
                } else {
                    0
                },
                happy: false,
            };
            let sprite = clawd::courier_frame(pose_data);
            overlay.draw_image(
                Rectangle {
                    x: point.x - 8.0 * z,
                    y: point.y - 17.0 * z + pose.hop * z,
                    width: 16.0 * z,
                    height: 18.0 * z,
                },
                iced::advanced::image::Image::new(sprite)
                    .filter_method(iced::advanced::image::FilterMethod::Nearest)
                    .opacity(pose.fade),
            );
            if pose.stage == courier::Stage::Walk {
                overlay.draw_image(
                    Rectangle {
                        x: point.x - 2.5 * z,
                        y: point.y - 20.0 * z + pose.hop * z,
                        width: 5.0 * z,
                        height: 5.0 * z,
                    },
                    iced::advanced::image::Image::new(icons::mail_icon(courier.kind))
                        .filter_method(iced::advanced::image::FilterMethod::Nearest),
                );
            }
            if pose.stage == courier::Stage::Deliver {
                let anchor = self.0.camera.to_screen(courier.bubble_at);
                let unit = if z >= 3.0 { 2.0 } else { 1.0 };
                let width = 16.0 * unit;
                let height = 16.0 * unit;
                let left = (anchor.x - width / 2.0).round();
                let top = anchor.y - height - 3.0 * unit;
                let center = anchor.x.round();
                let ink = iced::Color::from_rgb8(0x1f, 0x2a, 0x44);
                let fill = iced::Color::from_rgb8(0xff, 0xf8, 0xe8);
                overlay.fill_rectangle(
                    Point::new(left + unit, top),
                    Size::new(width - 2.0 * unit, height),
                    ink,
                );
                overlay.fill_rectangle(
                    Point::new(left, top + unit),
                    Size::new(width, height - 2.0 * unit),
                    ink,
                );
                overlay.fill_rectangle(
                    Point::new(center - 2.0 * unit, top + height - unit),
                    Size::new(4.0 * unit, 2.0 * unit),
                    ink,
                );
                overlay.fill_rectangle(
                    Point::new(center - unit, top + height + unit),
                    Size::new(2.0 * unit, unit),
                    ink,
                );
                overlay.fill_rectangle(
                    Point::new(left + unit, top + unit),
                    Size::new(width - 2.0 * unit, height - 2.0 * unit),
                    fill,
                );
                overlay.fill_rectangle(
                    Point::new(center - unit, top + height - unit),
                    Size::new(2.0 * unit, unit),
                    fill,
                );
                overlay.draw_image(
                    Rectangle {
                        x: left + 3.0 * unit,
                        y: top + 3.0 * unit,
                        width: 10.0 * unit,
                        height: 10.0 * unit,
                    },
                    iced::advanced::image::Image::new(icons::mail_icon(courier.kind))
                        .filter_method(iced::advanced::image::FilterMethod::Nearest),
                );
            }
            if pose.stage == courier::Stage::Vanish {
                let spread = 1.0 - pose.fade;
                for i in 0..4 {
                    let angle = i as f32 * std::f32::consts::FRAC_PI_2 + 0.6;
                    let at = Point::new(
                        pose.at.x - 1.75 + angle.cos() * (3.0 + spread * 9.0),
                        pose.at.y - 11.75 + angle.sin() * (3.0 + spread * 7.0),
                    );
                    let at = self.0.camera.to_screen(at);
                    overlay.draw_image(
                        Rectangle {
                            x: at.x,
                            y: at.y,
                            width: 3.5 * z,
                            height: 3.5 * z,
                        },
                        iced::advanced::image::Image::new(clawd::sparkle(i))
                            .filter_method(iced::advanced::image::FilterMethod::Nearest)
                            .opacity(pose.fade),
                    );
                }
            }
        }
        if let Some(point) = cursor.position_in(bounds) {
            if let Some(agent) =
                characters::hit(&self.0.agents.items, &self.0.posts(), self.0.camera, point)
            {
                let mut lines = vec![agent.input.name.clone()];
                if let Some(key) = agent.input.pane_id.strip_prefix("external:") {
                    if let Some((harness, id)) = key.split_once(':') {
                        if let Some(loop_) = self
                            .0
                            .local_loops
                            .iter()
                            .find(|item| item.id == id && item.harness == harness)
                        {
                            let project = std::path::Path::new(&loop_.project)
                                .file_name()
                                .and_then(|name| name.to_str())
                                .filter(|name| !name.is_empty())
                                .unwrap_or(&loop_.project);
                            lines.push(labels::farm_loop_identity(
                                project,
                                labels::farm_harness(&loop_.harness),
                            ));
                            if let Some(agent_type) = loop_.agent_type.as_deref() {
                                lines.push(agent_type.to_owned());
                            }
                            if let Some(parent_id) = loop_.parent_id.as_deref() {
                                if let Some(parent) =
                                    self.0.local_loops.iter().find(|item| item.id == parent_id)
                                {
                                    lines.push(labels::farm_teammate_of(&parent.title));
                                }
                            } else {
                                let children = self
                                    .0
                                    .local_loops
                                    .iter()
                                    .filter(|item| {
                                        item.parent_id.as_deref() == Some(loop_.id.as_str())
                                    })
                                    .count();
                                if children > 0 {
                                    lines.push(labels::farm_leads_team(children));
                                }
                            }
                            let activity = loop_.tool.as_deref().map_or_else(
                                || labels::farm_activity(loop_.activity).to_owned(),
                                |tool| {
                                    format!("{} · {tool}", labels::farm_activity(loop_.activity))
                                },
                            );
                            lines.push(activity);
                            let spent = spent_tokens(std::slice::from_ref(loop_));
                            lines.push(labels::farm_spent_tooltip(&hud::grouped(spent)));
                            lines.push(labels::farm_spent_detail(
                                &hud::grouped(loop_.input_tokens.max(0) as u64),
                                &hud::grouped(loop_.cache_read_tokens.max(0) as u64),
                                &hud::grouped(loop_.output_tokens.max(0) as u64),
                            ));
                            if loop_.context_tokens > 0 && loop_.context_window > 0 {
                                let pct = (loop_.context_tokens.saturating_mul(100)
                                    / loop_.context_window)
                                    .clamp(0, 100)
                                    as usize;
                                lines.push(labels::farm_loop_context(
                                    &hud::grouped(loop_.context_tokens.max(0) as u64),
                                    &hud::grouped(loop_.context_window.max(0) as u64),
                                    pct,
                                ));
                            } else {
                                lines.push(labels::FARM_CONTEXT_UNAVAILABLE.to_owned());
                            }
                            lines.push(labels::FARM_CLICK_TO_OPEN.to_owned());
                        }
                    }
                }
                let width = lines
                    .iter()
                    .map(|line| line.chars().count())
                    .max()
                    .unwrap_or(0) as f32
                    * 7.0
                    + 12.0;
                let height = lines.len() as f32 * 16.0 + 6.0;
                let pos = Point::new(
                    (point.x + 10.0).min((bounds.width - width).max(0.0)),
                    (point.y - height - 4.0).max(0.0),
                );
                overlay.fill_rectangle(pos, iced::Size::new(width, height), theme::palette().panel);
                for (index, line) in lines.into_iter().enumerate() {
                    overlay.fill_text(canvas::Text {
                        content: line,
                        position: Point::new(pos.x + 6.0, pos.y + 3.0 + index as f32 * 16.0),
                        color: theme::palette().text,
                        size: iced::Pixels(if index == 0 { 13.0 } else { 11.0 }),
                        ..canvas::Text::default()
                    });
                }
            }
        }
        layers.push(overlay.into_geometry());
        layers
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if cursor.position_in(bounds).is_some_and(|point| {
            characters::hit(&self.0.agents.items, &self.0.posts(), self.0.camera, point).is_some()
                || plot_at(&self.0.posts(), self.0.camera, point).is_some()
        }) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
}

fn pinch_points(points: &HashMap<touch::Finger, Point>) -> Option<(Point, Point)> {
    let mut fingers: Vec<_> = points.iter().collect();
    fingers.sort_by_key(|(id, _)| id.0);
    let first = fingers.first().map(|(_, point)| **point)?;
    let second = fingers.get(1).map(|(_, point)| **point)?;
    Some((first, second))
}

fn plot_at(posts: &[Prop], camera: Camera, point: Point) -> Option<usize> {
    let world = camera.to_world(point);
    posts.iter().enumerate().find_map(|(slot, post)| {
        Rectangle {
            x: post.x as f32 - 2.0,
            y: post.y as f32 - 2.0,
            width: 34.0,
            height: 27.0,
        }
        .contains(world)
        .then_some(slot)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinch_uses_a_stable_pair_of_fingers() {
        let points = HashMap::from([
            (touch::Finger(7), Point::new(30.0, 40.0)),
            (touch::Finger(2), Point::new(10.0, 20.0)),
            (touch::Finger(9), Point::new(90.0, 90.0)),
        ]);
        assert_eq!(
            pinch_points(&points),
            Some((Point::new(10.0, 20.0), Point::new(30.0, 40.0)))
        );
    }

    fn pane(size: Size) -> FarmPane {
        let mut pane = FarmPane::default();
        pane.update(Message::Resized(size));
        pane
    }

    #[test]
    fn settings_scenery_changes_the_farm_view_mode() {
        let mut farm = FarmPane::default();
        farm.update(Message::Farm);
        assert_eq!(farm.mode, Mode::Farm);
        farm.update(Message::Office);
        assert_eq!(farm.mode, Mode::Office);
    }

    #[test]
    fn clique_localiza_sessao_e_distingue_parada_de_ativa() {
        let mut farm = FarmPane::default();
        let mut loop_ = gsh_team::FarmLoop {
            id: "session-1".into(),
            parent_id: None,
            teammate: None,
            harness: "claude".into(),
            project: "/work/project".into(),
            title: "project".into(),
            agent_type: None,
            activity: gsh_team::Activity::Idle,
            tool: None,
            output_tokens: 0,
            context_tokens: 0,
            input_tokens: 0,
            cache_read_tokens: 0,
            context_window: 0,
            last_seen_ms: 0,
        };
        farm.sync_local_loops(vec![loop_.clone()]);
        assert_eq!(
            farm.loop_target("external:claude:session-1"),
            Some(("claude", "session-1", "/work/project", true))
        );
        loop_.activity = gsh_team::Activity::Waiting;
        farm.sync_local_loops(vec![loop_]);
        assert_eq!(
            farm.loop_target("external:claude:session-1"),
            Some(("claude", "session-1", "/work/project", false))
        );
    }

    #[test]
    fn mover_canteiro_persiste_a_troca_por_pasta_e_redefinir_limpa() {
        let make_loop = |id: &str, project: &str| gsh_team::FarmLoop {
            id: id.into(),
            parent_id: None,
            teammate: None,
            harness: "claude".into(),
            project: project.into(),
            title: id.into(),
            agent_type: None,
            activity: gsh_team::Activity::Thinking,
            tool: None,
            output_tokens: 0,
            context_tokens: 0,
            input_tokens: 0,
            cache_read_tokens: 0,
            context_window: 0,
            last_seen_ms: 0,
        };
        let mut farm = FarmPane::default();
        farm.sync_local_loops(vec![make_loop("a", "/work/a"), make_loop("b", "/work/b")]);
        farm.update(Message::MovePlot(0, 1));
        assert_eq!(farm.plot_positions().get("/work/a"), Some(&1));
        assert_eq!(farm.plot_positions().get("/work/b"), Some(&0));
        farm.update(Message::ResetPlots);
        assert!(farm.plot_positions().is_empty());
    }

    #[test]
    fn fila_agrupa_subagente_no_loop_principal_com_pasta_e_nome() {
        let main = gsh_team::FarmLoop {
            id: "session".into(),
            parent_id: None,
            teammate: None,
            harness: "claude".into(),
            project: "/work/farm".into(),
            title: "Revisar".into(),
            agent_type: None,
            activity: gsh_team::Activity::Thinking,
            tool: None,
            output_tokens: 0,
            context_tokens: 0,
            input_tokens: 0,
            cache_read_tokens: 0,
            context_window: 0,
            last_seen_ms: 1,
        };
        let mut child = main.clone();
        child.id = "subagent".into();
        child.parent_id = Some(main.id.clone());
        child.agent_type = Some("Explore".into());
        child.activity = gsh_team::Activity::Waiting;
        let mut farm = FarmPane::default();
        farm.sync_local_loops(vec![main.clone(), child]);
        let queue = farm.waiting_queue();
        assert_eq!(queue.len(), 1);
        assert!(queue.first().is_some_and(|entry| entry.contains("Revisar")
            && entry.contains("farm")
            && entry.contains("Explore")));
    }

    #[test]
    fn fazenda_e_o_cenario_inicial() {
        assert!(matches!(FarmPane::default().mode, Mode::Farm));
        assert_eq!(labels::FARM_TAB_TITLE, "Fazenda");
        let mut pane = FarmPane::default();
        pane.set_scenery(gsh_config::schema::FarmScenery::Office);
        assert!(matches!(pane.mode, Mode::Office));
        pane.set_scenery(gsh_config::schema::FarmScenery::Farm);
        assert!(matches!(pane.mode, Mode::Farm));
    }

    #[test]
    fn hud_soma_entrada_cache_e_saida_sem_overflow() {
        let mut loop_ = gsh_team::FarmLoop {
            id: "session".into(),
            parent_id: None,
            teammate: None,
            harness: "codex".into(),
            project: "/work/demo".into(),
            title: "demo".into(),
            agent_type: None,
            activity: gsh_team::Activity::Idle,
            tool: None,
            output_tokens: 7,
            context_tokens: 0,
            input_tokens: 11,
            cache_read_tokens: 13,
            context_window: 0,
            last_seen_ms: 0,
        };
        assert_eq!(spent_tokens(std::slice::from_ref(&loop_)), 31);
        loop_.input_tokens = -1;
        assert_eq!(spent_tokens(std::slice::from_ref(&loop_)), 20);
        loop_.input_tokens = i64::MAX;
        loop_.output_tokens = i64::MAX;
        loop_.cache_read_tokens = i64::MAX;
        assert_eq!(spent_tokens(std::slice::from_ref(&loop_)), u64::MAX);
    }

    #[test]
    fn colega_remoto_com_agente_working_tem_sprite_e_rotulo_no_lote() {
        for mode in [Mode::Farm, Mode::Office] {
            let size = Size::new(1100.0, 700.0);
            let mut farm = pane(size);
            farm.mode = mode;
            farm.relayout();
            farm.sync_peers(&[lots::PeerInput {
                id: "beta-id".into(),
                name: "beta".into(),
                agents: vec![AgentInput {
                    pane_id: "session-beta".into(),
                    name: "Terminal beta".into(),
                    state: AgentState::Working,
                }],
                subagents: Vec::new(),
                contacts: Vec::new(),
                address: None,
                mail_port: None,
            }]);

            let lot = farm.peers.first().expect("lote beta");
            let backdrop = lot.backdrop.as_ref().expect("fundo do lote beta");
            assert_eq!(lot.name, "beta");
            assert_eq!(lot.agents.items.len(), 1);
            assert_eq!(
                lot.agents.items.first().map(|a| a.input.state),
                Some(AgentState::Working)
            );
            assert_eq!(labels::farm_peer_banner(&lot.name), "Fazenda de beta");

            let camera = Camera {
                x: farm.camera.x - lot.at.0,
                y: farm.camera.y - lot.at.1,
                ..farm.camera
            };
            let rect = characters::sprite_rect(
                lot.agents.items.first().expect("agente beta"),
                &backdrop.posts(),
                camera,
            );
            assert!(rect.width > 0.0 && rect.height > 0.0);
            assert!(rect.x.is_finite() && rect.y.is_finite());
        }
    }

    #[test]
    fn envio_loopback_vira_knock_e_cartao_de_porta() {
        use gsh_team::{Mail, TeamConfig};
        use std::net::{IpAddr, Ipv4Addr};
        use std::thread;
        use std::time::Duration;

        let config = TeamConfig {
            enabled: true,
            team: "loopback-team".into(),
            secret: "shared-secret".into(),
            ..TeamConfig::default()
        };
        let receiver = Mail::start(&config)
            .expect("mail starts")
            .expect("mail enabled");
        let knock = Knock {
            id: "cli-send-loopback".into(),
            kind: KnockKind::Message,
            from_machine: "alpha-machine".into(),
            from_name: "alpha".into(),
            from_agent: "alpha-agent".into(),
            from_session_id: Some("alpha-session".into()),
            to_tab_id: "beta-agent-tab".into(),
            text: "hello from gsh send".into(),
            file_name: None,
            file_bytes: None,
        };
        Mail::send(
            &config,
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            receiver.port(),
            &knock,
        )
        .expect("CLI send transport succeeds");
        let received = (0..100)
            .find_map(|_| {
                let next = receiver.try_recv();
                if next.is_none() {
                    thread::sleep(Duration::from_millis(10));
                }
                next
            })
            .expect("mail produces pending knock");
        assert_eq!(received, knock);

        let mut farm = FarmPane::default();
        farm.sync_knocks(
            vec![received],
            HashMap::from([("beta-agent-tab".into(), "beta agent".into())]),
        );
        let cards = visible_door_cards(&farm.team_knocks);
        assert_eq!(cards.len(), 1);
        assert_eq!(
            cards.first().map(|card| card.id.as_str()),
            Some("cli-send-loopback")
        );
        assert!(
            labels::farm_team_door_message("alpha", "alpha-agent", "beta agent")
                .contains("beta agent")
        );
    }

    /// O mundo enquadrado cobre a janela inteira (sem margem vazia), no cenário largo e no alto.
    #[test]
    fn mundo_cobre_a_janela_largo_e_alto() {
        for (w, h) in [
            (1100.0, 700.0),
            (1600.0, 900.0),
            (560.0, 800.0),
            (420.0, 900.0),
        ] {
            let size = Size::new(w, h);
            let pane = pane(size);
            let b = pane.backdrop.as_ref().expect("fundo");
            let z = f64::from(pane.camera.scale());
            let (left, top) = (-pane.camera.x * z, -pane.camera.y * z);
            assert!(left <= 0.0 && top <= 0.0, "{w}x{h}");
            assert!(left + b.extent.w * z >= f64::from(w) - 1e-6, "{w}x{h}");
            assert!(top + b.extent.h * z >= f64::from(h) - 1e-6, "{w}x{h}");
        }
    }

    /// Arrastar e afastar o zoom não deixam margem: a câmera pára nas bordas do mundo.
    #[test]
    fn pan_e_zoom_nao_revelam_margem() {
        let size = Size::new(1100.0, 700.0);
        let mut pane = pane(size);
        pane.update(Message::Zoom(Point::new(500.0, 300.0), size, 0.001));
        pane.update(Message::Pan(Vector::new(5000.0, -5000.0)));
        let b = pane.backdrop.as_ref().expect("fundo");
        let z = f64::from(pane.camera.scale());
        let (left, top) = (-pane.camera.x * z, -pane.camera.y * z);
        assert!(left <= 1e-6 && top <= 1e-6);
        assert!(left + b.extent.w * z >= f64::from(size.width) - 1e-6);
        assert!(top + b.extent.h * z >= f64::from(size.height) - 1e-6);
    }

    /// Largo: HUD ao lado (left 240, top 8); alto: em cima (top 150).
    #[test]
    fn viewport_do_hud() {
        let wide = backdrop::viewport(Size::new(1100.0, 700.0));
        assert_eq!(
            (wide.left, wide.top, wide.right, wide.bottom),
            (240.0, 8.0, 12.0, 12.0)
        );
        let tall = backdrop::viewport(Size::new(560.0, 800.0));
        assert_eq!(
            (tall.left, tall.top, tall.right, tall.bottom),
            (0.0, 150.0, 12.0, 12.0)
        );
    }

    /// A cena cresce com os agentes (`outgrown`): 10 agentes pedem mais canteiros que o vazio.
    #[test]
    fn cena_cresce_com_os_agentes() {
        let mut pane = pane(Size::new(1100.0, 700.0));
        let empty = pane.backdrop.as_ref().map(Backdrop::capacity);
        let inputs = (0..10)
            .map(|i| AgentInput {
                pane_id: format!("p{i}"),
                name: format!("p{i}"),
                state: AgentState::Working,
            })
            .collect();
        pane.sync_agents(inputs);
        let grown = pane.backdrop.as_ref().map(Backdrop::capacity);
        assert!(grown > empty, "{empty:?} -> {grown:?}");
        assert!(grown >= Some(10));
    }

    fn input(id: &str, state: AgentState) -> AgentInput {
        AgentInput {
            pane_id: id.into(),
            name: id.into(),
            state,
        }
    }

    /// Uma fazenda já com a primeira carga feita: ninguém ali conta como chegada.
    fn loaded_pane(first: Vec<AgentInput>) -> FarmPane {
        let mut pane = pane(Size::new(1100.0, 700.0));
        pane.sync_local_loops(Vec::new());
        pane.sync_agents(first);
        pane.advance(0.05);
        pane
    }

    #[test]
    fn tick_rapido_so_com_movimento_que_precisa_dele() {
        // sem cenário montado nada se mexe
        assert_eq!(FarmPane::default().tick_every(), None);
        // ociosos e bichinhos: o tick calmo de 140 ms
        let mut farm = loaded_pane(vec![input("a", AgentState::Idle)]);
        farm.advance(0.05);
        assert_eq!(farm.tick_every(), Some(CALM_TICK));
        // trabalhando ou esperando você: o rápido
        farm.sync_agents(vec![input("a", AgentState::Working)]);
        assert_eq!(farm.tick_every(), Some(FAST_TICK));
        farm.sync_agents(vec![input("a", AgentState::Waiting)]);
        assert_eq!(farm.tick_every(), Some(FAST_TICK));
        // parou: volta ao calmo quando o pulinho de esperar já acabou na animação
        farm.sync_agents(vec![input("a", AgentState::Idle)]);
        for _ in 0..4 {
            farm.advance(0.05);
        }
        assert_eq!(farm.tick_every(), Some(CALM_TICK));
    }

    #[test]
    fn purpurina_so_de_quem_trabalha_chega_ou_termina() {
        let mut farm = loaded_pane(vec![input("a", AgentState::Idle)]);
        // trinta segundos só com ocioso: nada nasce, nem na primeira carga
        for _ in 0..600 {
            farm.advance(0.05);
        }
        assert!(farm.anim.sparks().is_empty() && farm.anim.puffs().is_empty());

        // chega alguém trabalhando: 6 de boas-vindas e a poeirinha
        farm.sync_agents(vec![
            input("a", AgentState::Idle),
            input("b", AgentState::Working),
        ]);
        farm.advance(0.05);
        assert!(farm.anim.sparks().len() >= 6);
        assert_eq!(farm.anim.puffs().len(), 1);

        // quem acabou solta 10
        farm.sync_agents(vec![
            input("a", AgentState::Done),
            input("b", AgentState::Idle),
        ]);
        let before = farm.anim.sparks().len();
        farm.advance(0.05);
        assert!(farm.anim.sparks().len() >= before + 10);

        // quem sai deixa poeirinha e, parada a cena, tudo some depois da vida
        farm.sync_agents(vec![input("a", AgentState::Idle)]);
        for _ in 0..60 {
            farm.advance(0.05);
        }
        assert!(farm.anim.sparks().is_empty() && farm.anim.puffs().is_empty());
        assert_eq!(farm.tick_every(), Some(CALM_TICK));
    }

    #[test]
    fn animate_depois_de_muito_tempo_escondida_nao_salta() {
        let mut farm = loaded_pane(vec![input("a", AgentState::Working)]);
        let before = farm.anim.t();
        // o primeiro Animate depois de uma hora de aba escondida
        farm.advance(3600.0);
        assert!(farm.anim.t() - before <= anim::MAX_DT + 1e-5);
        assert!(farm.anim.sparks().len() <= 6);
        // o Animate real mede o tempo pelo relógio: o primeiro tick não tem de onde medir
        farm.update(Message::Animate);
        farm.update(Message::Animate);
        assert!(farm.anim.t() - before <= 2.0 * anim::MAX_DT + 1e-5);
    }

    #[test]
    fn colega_trabalhando_anima_no_mesmo_tick() {
        let mut farm = pane(Size::new(1100.0, 700.0));
        farm.sync_peers(&[lots::PeerInput {
            id: "beta-id".into(),
            name: "beta".into(),
            agents: vec![input("s1", AgentState::Idle)],
            subagents: Vec::new(),
            contacts: Vec::new(),
            address: None,
            mail_port: None,
        }]);
        farm.advance(0.05);
        assert_eq!(farm.tick_every(), Some(CALM_TICK));
        farm.sync_peers(&[lots::PeerInput {
            id: "beta-id".into(),
            name: "beta".into(),
            agents: vec![input("s1", AgentState::Working)],
            subagents: Vec::new(),
            contacts: Vec::new(),
            address: None,
            mail_port: None,
        }]);
        assert_eq!(farm.tick_every(), Some(FAST_TICK));
        farm.advance(0.05);
        assert!(farm.peers.first().is_some_and(|lot| lot.anim.is_busy()));
    }
}
