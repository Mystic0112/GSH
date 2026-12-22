use super::lots::hash_str;
use super::{
    agents::{Agent, AgentState, Pose},
    anim::{Actor, Anim, Critter, Kind, Mood, PlotSpot, View},
    camera::Camera,
    clawd::{self, Pose as ClawdPose},
    layout::PLOT_W,
    world::Prop,
};
use crate::{labels, theme};
use gsh_team::{Activity, FarmLoop};
use iced::advanced::image::{FilterMethod, Image};
use iced::{
    widget::canvas::{self, Text},
    Point, Rectangle, Size,
};

/// Posto de cada agente: um por canteiro ou mesa, repetindo as linhas.
pub(super) fn position(agent: &Agent, posts: &[Prop]) -> Point {
    let n = posts.len().max(1);
    let Some(post) = posts.get(agent.slot % n) else {
        return Point::ORIGIN;
    };
    Point::new(
        post.x as f32 - 8.0,
        post.y as f32 + 8.0 + (agent.slot / n) as f32 * 10.0,
    )
}
pub fn hit<'a>(
    agents: &'a [Agent],
    posts: &[Prop],
    camera: Camera,
    point: Point,
) -> Option<&'a Agent> {
    let world = camera.to_world(point);
    agents.iter().rev().find(|agent| {
        let p = position(agent, posts);
        Rectangle {
            x: p.x,
            y: p.y,
            width: 10.0,
            height: 12.0,
        }
        .contains(world)
    })
}
/// Pose de repouso do Clawd para o estado do agente (`Pose` de agents.rs): dormindo, digitando,
/// alerta ou comemorando. É a do quadro antes do primeiro tick da animação; depois dele a pose
/// vem de [`Anim::view`] (braços digitando, piscar, olhar, pulinho).
fn clawd_pose(pose: Pose) -> ClawdPose {
    let base = ClawdPose {
        look: 0,
        legs: 0,
        blink: false,
        sleep: false,
        arms: 0,
        happy: false,
    };
    match pose {
        Pose::Sleeping => ClawdPose {
            sleep: true,
            ..base
        },
        Pose::Typing => ClawdPose { arms: 2, ..base },
        Pose::Alert => ClawdPose { arms: 1, ..base },
        Pose::Happy => ClawdPose {
            arms: 1,
            happy: true,
            ..base
        },
    }
}

/// A pose do quadro e quanto o bicho sobe e some, vindos da animação; antes dela conhecer o
/// agente (primeiro tick), a pose de repouso do estado.
fn main_look(anim: &Anim, agent: &Agent) -> (ClawdPose, f32, f32) {
    match anim.view(&agent.input.pane_id) {
        Some(view) => (view_pose(view), view.bob, view.fade),
        None => (clawd_pose(agent.input.state.pose()), 0.0, 1.0),
    }
}

fn view_pose(view: View) -> ClawdPose {
    ClawdPose {
        look: view.look,
        legs: 0,
        blink: view.blink,
        sleep: view.sleep,
        arms: view.arms,
        happy: view.happy,
    }
}

/// Arredonda para a grade HD (meio pixel de mundo), como o `_hx` do painter do Flutter.
fn hx(v: f32) -> f32 {
    (v * 2.0).round() / 2.0
}

/// Quadrado de `size` (mundo) com o canto em `at` (mundo), na câmera.
fn world_square(camera: Camera, at: Point, size: f32) -> Rectangle {
    let p = camera.to_screen(at);
    let side = size * camera.scale();
    Rectangle {
        x: p.x,
        y: p.y,
        width: side,
        height: side,
    }
}

/// O Clawd de cada agente: 16 x 18 de mundo, com os pés em `position`. A pose, o pulinho e o
/// fade vêm de [`Anim`]; `farm` liga o laptop (no escritório o trabalho aparece no monitor).
pub fn draw(
    frame: &mut canvas::Frame,
    agents: &[Agent],
    posts: &[Prop],
    camera: Camera,
    loops: &[FarmLoop],
    anim: &Anim,
    farm: bool,
) {
    for agent in agents {
        let rect = sprite_rect(agent, posts, camera);
        let z = camera.scale();
        let pose = agent.input.state.pose();
        let (sprite_pose, bob, fade) = main_look(anim, agent);
        frame.draw_image(
            Rectangle {
                y: rect.y + bob * z,
                ..rect
            },
            Image::new(clawd::frame(sprite_pose))
                .filter_method(FilterMethod::Nearest)
                .opacity(fade),
        );
        let p = Point::new(rect.x + 8.0 * z, rect.y + 17.0 * z);
        let feet = position(agent, posts);
        if let Some(critter) = anim.critter(&agent.input.pane_id) {
            draw_props(frame, camera, critter, feet, anim, farm, fade);
        }
        let title: String = agent.input.name.chars().take(18).collect();
        let title_width = (title.chars().count() as f32 * 3.2 + 4.0) * z;
        frame.fill_rectangle(
            Point::new(p.x - title_width / 2.0, p.y + 1.0 * z),
            Size::new(title_width, 6.0 * z),
            theme::scene::HUD_BG,
        );
        frame.fill_text(Text {
            content: title,
            position: Point::new(p.x - title_width / 2.0 + 2.0 * z, p.y + 1.0 * z),
            color: theme::scene::HUD_TEXT,
            size: iced::Pixels(4.0 * z),
            ..Text::default()
        });
        if pose == Pose::Alert {
            // o balão de alerta fica ao lado do Clawd, para não sumir atrás dele; pula junto
            frame.fill_rectangle(
                Point::new(p.x + 8.0 * z, p.y + (bob - 17.0) * z),
                Size::new(4.0 * z, 6.0 * z),
                theme::palette().warn,
            );
            frame.fill_text(Text {
                content: labels::FARM_ALERT.into(),
                position: Point::new(p.x + 8.0 * z, p.y + (bob - 22.0) * z),
                color: theme::scene::MONITOR,
                size: iced::Pixels(5.0 * z),
                ..Text::default()
            });
        }
        if let Some(key) = agent.input.pane_id.strip_prefix("external:") {
            let loop_ = key.split_once(':').and_then(|(harness, id)| {
                loops
                    .iter()
                    .find(|item| item.id == id && item.harness == harness)
            });
            if let Some(item) = loop_ {
                if let Some(tool) = item.tool.as_deref() {
                    let label = tool.chars().take(18).collect::<String>();
                    frame.fill_rectangle(
                        Point::new(p.x + 6.0 * z, p.y - 25.0 * z),
                        Size::new((label.chars().count() as f32 * 3.6 + 5.0) * z, 7.0 * z),
                        theme::scene::HUD_BG,
                    );
                    frame.fill_text(Text {
                        content: label,
                        position: Point::new(p.x + 8.0 * z, p.y - 24.0 * z),
                        color: theme::scene::HUD_TEXT,
                        size: iced::Pixels(4.0 * z),
                        ..Text::default()
                    });
                }
                if item.context_tokens > 0 {
                    let fill = (item.context_tokens as f32 / item.context_window.max(1) as f32)
                        .clamp(0.0, 1.0);
                    frame.fill_rectangle(
                        Point::new(p.x + 3.0 * z, p.y - 21.0 * z),
                        Size::new(10.0 * z, 1.5 * z),
                        theme::scene::HUD_INK,
                    );
                    frame.fill_rectangle(
                        Point::new(p.x + 3.0 * z, p.y - 21.0 * z),
                        Size::new(10.0 * z * fill, 1.5 * z),
                        if fill >= 0.85 {
                            theme::palette().warn
                        } else {
                            theme::palette().online
                        },
                    );
                }
            }
        }
    }
}

/// Retângulo em tela passado ao painter para desenhar o sprite de um agente.
pub fn sprite_rect(agent: &Agent, posts: &[Prop], camera: Camera) -> Rectangle {
    feet_rect(position(agent, posts), camera)
}

/// O retângulo do Clawd (16 x 18 de mundo) com os pés em `feet`.
fn feet_rect(feet: Point, camera: Camera) -> Rectangle {
    let p = camera.to_screen(feet);
    let z = camera.scale();
    Rectangle {
        x: p.x - 8.0 * z,
        y: p.y - 17.0 * z,
        width: 16.0 * z,
        height: 18.0 * z,
    }
}

/// O que acompanha o bicho no quadro: o laptop de quem digita (só na fazenda; no escritório o
/// trabalho aparece no monitor da ilha) e os "z" de quem dorme.
fn draw_props(
    frame: &mut canvas::Frame,
    camera: Camera,
    critter: &Critter,
    feet: Point,
    anim: &Anim,
    farm: bool,
    fade: f32,
) {
    let (x, y) = (hx(feet.x), hx(feet.y));
    match critter.mood {
        Mood::Work if farm => {
            let p = camera.to_screen(Point::new(x + 4.0, y - 6.0));
            let z = camera.scale();
            frame.draw_image(
                Rectangle {
                    x: p.x,
                    y: p.y,
                    width: 9.0 * z,
                    height: 7.0 * z,
                },
                Image::new(clawd::laptop(critter.typing_frame(anim.t())))
                    .filter_method(FilterMethod::Nearest)
                    .opacity(fade),
            );
        }
        Mood::Sleep => {
            for k in 0..2 {
                let ph = critter.z_phase(anim.calm(), k);
                let at = Point::new(
                    hx(x + 5.0 + ph * 4.0 + (ph * 6.0 + k as f32).sin() * 1.5),
                    hx(y - 14.0 - ph * 11.0),
                );
                frame.draw_image(
                    world_square(camera, at, 3.0),
                    Image::new(clawd::zed())
                        .filter_method(FilterMethod::Nearest)
                        .opacity(fade * ((1.0 - ph) * 1.6).min(1.0)),
                );
            }
        }
        _ => {}
    }
}

/// Os gorilas que acabaram de sair, apagando no lugar onde estavam (sem nome nem balão).
pub fn draw_leaving(frame: &mut canvas::Frame, camera: Camera, anim: &Anim) {
    let z = camera.scale();
    for (critter, view) in anim.leaving() {
        if critter.kind != Kind::Main {
            continue;
        }
        let rect = feet_rect(Point::new(critter.feet.0, critter.feet.1), camera);
        frame.draw_image(
            Rectangle {
                y: rect.y + view.bob * z,
                ..rect
            },
            Image::new(clawd::frame(view_pose(view)))
                .filter_method(FilterMethod::Nearest)
                .opacity(view.fade),
        );
    }
}

/// Estado do agente na animação (a pose `Sleeping` de quem não trabalha vem de `AgentState`).
fn mood_of(state: AgentState) -> Mood {
    match state {
        AgentState::Idle => Mood::Sleep,
        AgentState::Working => Mood::Work,
        AgentState::Waiting => Mood::Wait,
        AgentState::Done => Mood::Done,
    }
}

/// Estado do subagente na animação (`want` de `FarmScene.sync` para os minis).
fn mini_mood(activity: Activity) -> Mood {
    match activity {
        Activity::Done => Mood::Done,
        Activity::Waiting => Mood::Wait,
        Activity::Idle | Activity::Sleeping => Mood::Sleep,
        _ => Mood::Work,
    }
}

/// Chave de um mini na animação (separada das dos agentes).
fn mini_key(id: &str) -> String {
    format!("mini:{id}")
}

/// Quem a animação precisa conhecer neste tick: os agentes (com o canteiro, de onde saem as
/// faíscas de quem trabalha) e os minis, cada um com os pés onde são desenhados.
pub fn actors(agents: &[Agent], subs: &[FarmLoop], posts: &[Prop]) -> Vec<Actor> {
    let mut out: Vec<Actor> = agents
        .iter()
        .map(|agent| {
            let feet = position(agent, posts);
            Actor {
                key: agent.input.pane_id.clone(),
                kind: Kind::Main,
                mood: mood_of(agent.input.state),
                feet: (feet.x, feet.y),
                plot: posts
                    .get(agent.slot % posts.len().max(1))
                    .map(|post| PlotSpot {
                        left: post.x as f32,
                        top: post.y as f32,
                        width: PLOT_W as f32,
                    }),
            }
        })
        .collect();
    out.extend(minis(subs, agents, posts).into_iter().map(|mini| Actor {
        key: mini_key(&mini.sub.id),
        kind: Kind::Mini,
        mood: mini_mood(mini.sub.activity),
        feet: (mini.feet.x, mini.feet.y),
        plot: None,
    }));
    out
}

/// Um subagente no lugar onde o mini dele fica (`subSpots`, em volta do canteiro do pai).
struct MiniAt<'a> {
    sub: &'a FarmLoop,
    feet: Point,
}

/// Os minis a desenhar: até 8 por pai, quem trabalha primeiro.
fn minis<'a>(subs: &'a [FarmLoop], agents: &[Agent], posts: &[Prop]) -> Vec<MiniAt<'a>> {
    const SPOTS: [(f32, f32); 8] = [
        (5.0, -2.0),
        (25.0, -2.0),
        (5.0, 25.0),
        (25.0, 25.0),
        (15.0, -2.0),
        (15.0, 25.0),
        (37.0, 5.0),
        (37.0, 17.0),
    ];
    let mut out = Vec::new();
    for parent in agents {
        let parent_id = parent
            .input
            .pane_id
            .strip_prefix("external:")
            .and_then(|key| key.split_once(':').map(|(_, id)| id))
            .unwrap_or(&parent.input.pane_id);
        let mut children: Vec<&FarmLoop> = subs
            .iter()
            .filter(|sub| sub.parent_id.as_deref() == Some(parent_id))
            .collect();
        children.sort_by_key(|sub| match sub.activity {
            Activity::Waiting => 1,
            Activity::Idle | Activity::Sleeping => 2,
            Activity::Done => 3,
            _ => 0,
        });
        let Some(post) = posts.get(parent.slot % posts.len().max(1)) else {
            continue;
        };
        for (sub, (dx, dy)) in children.into_iter().zip(SPOTS) {
            out.push(MiniAt {
                sub,
                feet: Point::new(post.x as f32 + dx, post.y as f32 + dy),
            });
        }
    }
    out
}

/// Minis dos subagentes remotos, posicionados ao redor do canteiro do pai como `subSpots`.
/// Os braços, o piscar, o pulinho e o fade vêm de [`Anim`]; as pernas seguem o relógio dela.
pub fn draw_minis(
    frame: &mut canvas::Frame,
    subs: &[FarmLoop],
    agents: &[Agent],
    posts: &[Prop],
    camera: Camera,
    anim: &Anim,
) {
    const COLORS: [u32; 8] = [
        0xff3b82f6, 0xff10b981, 0xfff59e0b, 0xfff43f5e, 0xff8b5cf6, 0xff06b6d4, 0xfff97316,
        0xffec4899,
    ];
    let z = camera.scale();
    let time = anim.t();
    for MiniAt { sub, feet } in minis(subs, agents, posts) {
        let color = COLORS
            .get((hash_str(sub.agent_type.as_deref().unwrap_or(&sub.id)) as usize) % COLORS.len())
            .copied()
            .unwrap_or(0xff3b82f6);
        let mood = mini_mood(sub.activity);
        let phase = ((time / 0.11).floor() as u64 % 4) as usize;
        let legs = if mood == Mood::Work {
            match phase {
                0 => 1,
                2 => 2,
                _ => 0,
            }
        } else {
            0
        };
        // antes do primeiro tick a animação não conhece o mini: pose de repouso
        let view = anim.view(&mini_key(&sub.id));
        let (arms, blink, bob, fade, cheering) = view
            .map_or((0, mood == Mood::Sleep, 0.0, 1.0, false), |v| {
                (v.arms, v.blink, v.bob, v.fade, v.cheering)
            });
        let color = if mood == Mood::Done && !cheering {
            0xff9aa3b2
        } else {
            color
        };
        let image = Image::new(super::clawd::mini_frame(color, legs, arms, blink))
            .filter_method(FilterMethod::Nearest)
            .opacity(fade);
        let at = camera.to_screen(feet);
        frame.draw_image(
            Rectangle {
                x: at.x - 5.0 * z,
                y: at.y + (bob - 8.0) * z,
                width: 10.0 * z,
                height: 8.0 * z,
            },
            image,
        );
    }
}
