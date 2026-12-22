// Ported from clodfarm (github.com/matank001/clodfarm), MIT License, see third_party/clodfarm/LICENSE.
//! A animação da cena, sem desenho nem I/O: o `Critter.update`/`sprite`/`bob` de
//! farm_critter.dart e o `FarmScene.sync`/`update` de farm_scene.dart (faíscas, poeirinha,
//! quem chega e quem sai), reduzidos ao que existe aqui: o bicho fica no posto, não passeia.
//!
//! O estado só anda em [`Anim::update`] (com o `dt` do tick); quem desenha apenas lê. Um
//! relógio só ([`Anim::t`]) serve a cena inteira: bichos, minis, telas e bichinhos.

use super::lots::hash_str;
use super::raster::Mulberry32;
use std::collections::HashMap;

/// O maior `dt` que um tick pode avançar (s). Aba escondida não tica; ao voltar, o primeiro
/// tick chega com um intervalo enorme e não pode saltar a cena nem soltar uma rajada de faíscas.
/// O Dart limita a 0,1 s porque tica a cada 83 ms; aqui o tick calmo é de 140 ms, então 0,1
/// deixaria o relógio mais lento que o real.
pub const MAX_DT: f32 = 0.2;
/// Faíscas na cena de uma vez (`sparks.length > 400` do Dart).
pub const SPARK_LIMIT: usize = 400;
/// Poeirinhas na cena de uma vez.
pub const PUFF_LIMIT: usize = 40;
/// Quanto dura a poeirinha de nascer/sumir (s).
pub const PUFF_LIFE: f32 = 0.6;
/// Chance por segundo de um canteiro de quem trabalha soltar faíscas.
const PLOT_SPARK_RATE: f32 = 0.35;
/// Aceleração da faísca para baixo (mundo/s²).
const GRAVITY: f32 = 40.0;
/// Quanto comemora quem acabou de terminar, e quem acabou de chegar (s).
const CHEER_DONE: f32 = 2.5;
const CHEER_BORN: f32 = 1.8;
/// Tempo de aparecer e de sumir (s).
const FADE_IN: f32 = 0.35;
const FADE_OUT: f32 = 0.5;
/// Folga para o bicho sumido ainda ser desenhado até o fim do fade.
const GONE_KEEP: f32 = 0.52;

/// O que o bicho faz no posto (o `CritterMode`, sem o passeio: `wander` não existe aqui).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    /// Digitando.
    Work,
    /// Parado esperando o dono.
    Wait,
    /// Dormindo (parado sem trabalho).
    Sleep,
    /// Terminou.
    Done,
}

/// Gorila de um agente ou mini de um subagente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Main,
    Mini,
}

/// O canteiro de um agente (mundo): de onde saem as faíscas de quem trabalha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlotSpot {
    pub left: f32,
    pub top: f32,
    pub width: f32,
}

/// Retrato de um bicho que a cena precisa mostrar agora; a animação reconcilia o estado dela
/// com a lista disso a cada tick (quem apareceu nasce, quem sumiu some).
#[derive(Debug, Clone, PartialEq)]
pub struct Actor {
    /// Identifica o bicho de um tick para o outro.
    pub key: String,
    pub kind: Kind,
    pub mood: Mood,
    /// Os pés, em pixels de mundo.
    pub feet: (f32, f32),
    pub plot: Option<PlotSpot>,
}

/// Estrelinha que cai piscando (`FarmSpark`).
#[derive(Debug, Clone, PartialEq)]
pub struct Spark {
    pub x: f32,
    pub y: f32,
    vx: f32,
    vy: f32,
    pub life: f32,
    /// Qual dos 4 sprites de brilho.
    pub k: usize,
}

/// A poeirinha de nascer ou sumir (`FarmPuff`): coluna de luz e anel de poeira.
#[derive(Debug, Clone, PartialEq)]
pub struct Puff {
    pub x: f32,
    pub y: f32,
    t0: f32,
    pub born: bool,
    pub mini: bool,
}

impl Puff {
    /// Quanto da vida já passou, de 0 a 1.
    pub fn progress(&self, t: f32) -> f32 {
        ((t - self.t0) / PUFF_LIFE).clamp(0.0, 1.0)
    }
}

/// Como o bicho aparece neste quadro (o que `Critter.sprite`/`bob`/`fade` decidem).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub look: i64,
    pub blink: bool,
    pub sleep: bool,
    pub arms: i64,
    pub happy: bool,
    /// Quanto sobe, em pixels de mundo (meios: a grade HD). Negativo = sobe.
    pub bob: f32,
    /// Opacidade de nascer, sumir ou terminado.
    pub fade: f32,
    pub cheering: bool,
}

/// O estado de animação de um bicho (o `Critter` do Dart, sem a parte do passeio).
#[derive(Debug, Clone)]
pub struct Critter {
    pub kind: Kind,
    pub mood: Mood,
    pub feet: (f32, f32),
    seed: f32,
    born: f32,
    gone: Option<f32>,
    cheer_until: Option<f32>,
    blink_t: f32,
    blink: f32,
    look_t: f32,
    look: i64,
    hop: f32,
}

/// `floor(x)` ímpar: o compasso de quem alterna entre dois quadros.
fn odd(x: f32) -> bool {
    (x.floor() as i64).rem_euclid(2) == 1
}

impl Critter {
    fn new(actor: &Actor, born: f32, rng: &mut Mulberry32) -> Self {
        let mut rnd = || rng.next_f64() as f32;
        Self {
            kind: actor.kind,
            mood: actor.mood,
            feet: actor.feet,
            seed: (hash_str(&actor.key) % 97) as f32 / 7.0,
            born,
            gone: None,
            cheer_until: None,
            blink_t: 2.0 + rnd() * 3.0,
            blink: 0.0,
            look_t: 1.0 + rnd() * 4.0,
            look: 0,
            hop: 0.0,
        }
    }

    /// Pisca, olha em volta e pula (esperando): o que `Critter.update` faz parado.
    fn update(&mut self, dt: f32, rng: &mut Mulberry32) {
        let mut rnd = || rng.next_f64() as f32;
        self.blink_t -= dt;
        if self.blink_t < 0.0 {
            self.blink = 0.14;
            self.blink_t = 2.0 + rnd() * 4.0;
        }
        self.blink = (self.blink - dt).max(0.0);
        self.look_t -= dt;
        if self.look_t < 0.0 {
            self.look = if self.look != 0 {
                0
            } else if rnd() < 0.5 {
                -1
            } else {
                1
            };
            self.look_t = if self.look != 0 {
                0.8 + rnd()
            } else {
                (if self.mood == Mood::Wait { 0.6 } else { 2.0 }) + rnd() * 4.0
            };
        }
        if self.mood == Mood::Wait {
            self.hop = (self.hop + dt * 4.0).rem_euclid(std::f32::consts::TAU);
        }
    }

    /// Comemorando: acabou de terminar ou acabou de chegar.
    pub fn cheering(&self, now: f32) -> bool {
        self.cheer_until.is_some_and(|until| now < until) || now - self.born < CHEER_BORN
    }

    /// Quadro do laptop (e do led do mini) digitando.
    pub fn typing_frame(&self, t: f32) -> usize {
        (t * 3.0 + self.seed).floor() as usize % 2
    }

    /// Fase (0..1) do k-ésimo "z" de quem dorme, no relógio lento.
    pub fn z_phase(&self, calm: f32, k: usize) -> f32 {
        (calm * 0.4 + k as f32 * 0.5 + self.seed).rem_euclid(1.0)
    }

    /// Opacidade de nascer/sumir/terminado.
    fn fade(&self, t: f32) -> f32 {
        let mut f = match self.gone {
            Some(gone) => (1.0 - (t - gone) / FADE_OUT).clamp(0.0, 1.0),
            None => ((t - self.born) / FADE_IN).clamp(0.0, 1.0),
        };
        // o mini que terminou apaga depois de comemorar; o gorila Done daqui segue vivo
        if self.kind == Kind::Mini && self.mood == Mood::Done && !self.cheering(t) {
            f *= 0.45;
        }
        f
    }

    /// Quanto ele sobe neste quadro (`Critter.bob`): pulinho esperando, salto comemorando,
    /// respirar parado. [`calm`] é o relógio lento da cena.
    fn bob(&self, t: f32, calm: f32) -> f32 {
        if self.mood == Mood::Wait {
            return -(self.hop.sin().abs() * 2.5 * 2.0).round() / 2.0;
        }
        if self.cheering(t) {
            return -((t * 8.0).sin().abs() * 5.0).round() / 2.0;
        }
        if self.kind == Kind::Mini {
            return 0.0;
        }
        if self.mood == Mood::Sleep {
            return if (calm * 1.6 + self.seed).sin() > 0.2 {
                0.5
            } else {
                0.0
            };
        }
        if (calm * 2.0 + self.seed).sin() > 0.7 {
            -0.5
        } else {
            0.0
        }
    }

    /// A pose do quadro (`Critter.sprite`). O gorila digitando olha para o laptop e alterna os
    /// braços 2/3; comemorando alterna 1/0; senão fica na pose de repouso do estado.
    pub fn view(&self, t: f32, calm: f32) -> View {
        let cheer = self.cheering(t);
        let blinking = self.blink > 0.0;
        let sleep = self.mood == Mood::Sleep;
        let (look, blink, arms, happy) = match self.kind {
            Kind::Mini => {
                let arms = (self.mood == Mood::Work && odd(t * 6.0 + self.seed))
                    || (self.mood == Mood::Done && cheer && odd(t * 5.0));
                (0, blinking || sleep, i64::from(arms), false)
            }
            Kind::Main => {
                let typing = self.mood == Mood::Work;
                let rest = i64::from(matches!(self.mood, Mood::Wait | Mood::Done));
                let arms = if typing {
                    if odd(t * 7.0 + self.seed) {
                        2
                    } else {
                        3
                    }
                } else if cheer {
                    i64::from(odd(t * 5.0))
                } else {
                    rest
                };
                (
                    if typing { 1 } else { self.look },
                    // dormindo os olhos já estão fechados: piscar não muda o quadro
                    blinking && !sleep,
                    arms,
                    (cheer && !sleep) || self.mood == Mood::Done,
                )
            }
        };
        View {
            look,
            blink,
            sleep: sleep && self.kind == Kind::Main,
            arms,
            happy,
            bob: self.bob(t, calm),
            fade: self.fade(t),
            cheering: cheer,
        }
    }
}

/// A animação da cena: os bichos, as faíscas e as poeirinhas, com um relógio e um gerador
/// de números semeado (mesma semente, mesma cena: dá para testar).
#[derive(Debug, Clone)]
pub struct Anim {
    t: f32,
    rng: Mulberry32,
    /// Já houve a primeira carga: quem estava lá antes dela não solta nada ao aparecer.
    ready: bool,
    critters: HashMap<String, Critter>,
    sparks: Vec<Spark>,
    puffs: Vec<Puff>,
}

impl Anim {
    pub fn new(seed: u32) -> Self {
        Self {
            t: 0.0,
            rng: Mulberry32::new(seed),
            ready: false,
            critters: HashMap::new(),
            sparks: Vec::new(),
            puffs: Vec::new(),
        }
    }

    /// Relógio da cena em segundos.
    pub fn t(&self) -> f32 {
        self.t
    }

    /// Relógio lento (degraus de 1/4 s): respiração, "z" de quem dorme.
    pub fn calm(&self) -> f32 {
        (self.t * 4.0).floor() / 4.0
    }

    pub fn sparks(&self) -> &[Spark] {
        &self.sparks
    }

    pub fn puffs(&self) -> &[Puff] {
        &self.puffs
    }

    pub fn critter(&self, key: &str) -> Option<&Critter> {
        self.critters.get(key)
    }

    /// A pose do bicho neste quadro; `None` se a animação ainda não o conhece (antes do
    /// primeiro tick).
    pub fn view(&self, key: &str) -> Option<View> {
        self.critters
            .get(key)
            .map(|critter| critter.view(self.t, self.calm()))
    }

    /// Os bichos que saíram e ainda estão apagando.
    pub fn leaving(&self) -> impl Iterator<Item = (&Critter, View)> {
        self.critters
            .values()
            .filter(|critter| critter.gone.is_some())
            .map(|critter| (critter, critter.view(self.t, self.calm())))
    }

    /// Há movimento que pede o tick rápido: alguém trabalhando, esperando ou comemorando,
    /// faíscas, poeirinhas ou bicho apagando. Só ociosos e bichinhos não pedem.
    pub fn is_busy(&self) -> bool {
        !self.sparks.is_empty()
            || !self.puffs.is_empty()
            || self.critters.values().any(|critter| {
                critter.gone.is_some()
                    || matches!(critter.mood, Mood::Work | Mood::Wait)
                    || critter.cheering(self.t)
            })
    }

    /// Solta `n` faíscas em (x, y), para todo lado (`FarmScene.sparkle`).
    fn sparkle(&mut self, x: f32, y: f32, n: usize) {
        if self.sparks.len() > SPARK_LIMIT {
            return;
        }
        for i in 0..n {
            let a = self.rnd() * std::f32::consts::TAU;
            let s = 10.0 + self.rnd() * 26.0;
            let life = 0.7 + self.rnd() * 0.5;
            self.sparks.push(Spark {
                x,
                y,
                vx: a.cos() * s,
                vy: a.sin() * s - 12.0,
                life,
                k: i % 4,
            });
        }
    }

    fn puff(&mut self, x: f32, y: f32, born: bool, mini: bool) {
        // aba escondida não anda o relógio: não deixa a fila crescer à toa
        if self.puffs.len() < PUFF_LIMIT {
            self.puffs.push(Puff {
                x,
                y,
                t0: self.t,
                born,
                mini,
            });
        }
    }

    fn rnd(&mut self) -> f32 {
        self.rng.next_f64() as f32
    }

    /// Põe a cena de acordo com quem está aí (`FarmScene.sync`). [`loaded`] diz que a fonte dos
    /// bichos já respondeu uma vez: até lá, e na primeira carga, quem aparece já estava
    /// lá e não nasce com festa.
    fn reconcile(&mut self, actors: &[Actor], loaded: bool) {
        let silent = !self.ready;
        for actor in actors {
            match self.critters.get_mut(&actor.key) {
                None => {
                    let born = if silent { self.t - 5.0 } else { self.t };
                    let critter = Critter::new(actor, born, &mut self.rng);
                    self.critters.insert(actor.key.clone(), critter);
                    if !silent {
                        let mini = actor.kind == Kind::Mini;
                        self.puff(actor.feet.0, actor.feet.1, true, mini);
                        self.sparkle(actor.feet.0, actor.feet.1 - 8.0, if mini { 3 } else { 6 });
                    }
                }
                Some(critter) => {
                    let finished = critter.mood != Mood::Done && actor.mood == Mood::Done;
                    critter.gone = None;
                    critter.mood = actor.mood;
                    critter.feet = actor.feet;
                    if finished {
                        critter.cheer_until = Some(self.t + CHEER_DONE);
                        self.sparkle(actor.feet.0, actor.feet.1 - 6.0, 10);
                    }
                }
            }
        }
        let t = self.t;
        let mut left = Vec::new();
        for (key, critter) in &mut self.critters {
            if critter.gone.is_none() && !actors.iter().any(|actor| &actor.key == key) {
                critter.gone = Some(t);
                left.push((critter.feet, critter.kind == Kind::Mini));
            }
        }
        for ((x, y), mini) in left {
            self.puff(x, y, false, mini);
        }
        if loaded && !actors.is_empty() {
            self.ready = true;
        }
    }

    /// Avança a cena [dt] segundos (`FarmScene.update`). O `dt` é limitado a [`MAX_DT`].
    pub fn update(&mut self, dt: f32, actors: &[Actor], loaded: bool) {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_DT)
        } else {
            0.0
        };
        self.t += dt;
        self.reconcile(actors, loaded);
        for critter in self.critters.values_mut() {
            critter.update(dt, &mut self.rng);
        }
        // o canteiro de quem trabalha brilha: uma faísca de vez em quando
        for actor in actors {
            let (Kind::Main, Mood::Work, Some(plot)) = (actor.kind, actor.mood, actor.plot) else {
                continue;
            };
            if self.rnd() < dt * PLOT_SPARK_RATE {
                let x = plot.left + self.rnd() * plot.width;
                self.sparkle(x, plot.top + 4.0, 3);
            }
        }
        let t = self.t;
        self.critters
            .retain(|_, critter| critter.gone.is_none_or(|gone| t - gone <= GONE_KEEP));
        self.sparks.retain_mut(|spark| {
            spark.life -= dt;
            spark.life > 0.0
        });
        self.puffs.retain(|puff| t - puff.t0 <= PUFF_LIFE);
        for spark in &mut self.sparks {
            spark.x += spark.vx * dt;
            spark.y += spark.vy * dt;
            spark.vy += GRAVITY * dt;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(key: &str, kind: Kind, mood: Mood) -> Actor {
        Actor {
            key: key.into(),
            kind,
            mood,
            feet: (50.0, 40.0),
            plot: (kind == Kind::Main).then_some(PlotSpot {
                left: 60.0,
                top: 30.0,
                width: 30.0,
            }),
        }
    }

    /// Anda a cena `secs` segundos em ticks de 50 ms.
    fn run(anim: &mut Anim, actors: &[Actor], secs: f32) {
        for _ in 0..(secs / 0.05).round() as usize {
            anim.update(0.05, actors, true);
        }
    }

    #[test]
    fn typing_arms_alternate_between_two_and_three() {
        let mut anim = Anim::new(1);
        let who = [actor("a", Kind::Main, Mood::Work)];
        anim.update(0.05, &who, true);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..40 {
            anim.update(0.05, &who, true);
            if let Some(view) = anim.view("a") {
                seen.insert(view.arms);
                // olha para o laptop, sem fechar os olhos para dormir
                assert_eq!(view.look, 1);
                assert!(!view.sleep);
            }
        }
        assert_eq!(seen, std::collections::BTreeSet::from([2, 3]));
    }

    #[test]
    fn rest_poses_keep_the_old_static_arms() {
        let mut anim = Anim::new(1);
        let who = [
            actor("w", Kind::Main, Mood::Wait),
            actor("d", Kind::Main, Mood::Done),
            actor("s", Kind::Main, Mood::Sleep),
        ];
        anim.update(0.05, &who, true);
        anim.update(0.05, &who, true);
        assert_eq!(anim.view("w").map(|v| v.arms), Some(1));
        assert_eq!(anim.view("d").map(|v| (v.arms, v.happy)), Some((1, true)));
        assert_eq!(anim.view("s").map(|v| (v.arms, v.sleep)), Some((0, true)));
    }

    #[test]
    fn critters_blink_and_look_around_over_time() {
        let mut anim = Anim::new(7);
        let who = [actor("a", Kind::Main, Mood::Sleep)];
        let who_wait = [actor("b", Kind::Main, Mood::Wait)];
        anim.update(0.05, &who_wait, true);
        let (mut blinked, mut looked) = (false, false);
        for _ in 0..400 {
            anim.update(0.05, &who_wait, true);
            if let Some(view) = anim.view("b") {
                blinked |= view.blink;
                looked |= view.look != 0;
            }
        }
        assert!(blinked && looked);
        // dormindo o olho já está fechado: piscar não muda o quadro
        let mut anim = Anim::new(7);
        for _ in 0..400 {
            anim.update(0.05, &who, true);
            assert_eq!(anim.view("a").map(|v| v.blink), Some(false));
        }
    }

    #[test]
    fn waiting_hops_and_idle_breathes_in_half_pixels() {
        let mut anim = Anim::new(3);
        let who = [
            actor("w", Kind::Main, Mood::Wait),
            actor("i", Kind::Main, Mood::Sleep),
        ];
        anim.update(0.05, &who, true);
        let (mut hopped, mut breathed) = (false, false);
        for _ in 0..400 {
            anim.update(0.05, &who, true);
            hopped |= anim.view("w").is_some_and(|v| v.bob <= -1.0);
            breathed |= anim.view("i").is_some_and(|v| v.bob == 0.5);
        }
        assert!(hopped && breathed);
    }

    #[test]
    fn nothing_is_born_from_idle_ones_or_on_first_load() {
        let mut anim = Anim::new(1);
        // quem estava na primeira carga não solta nada, nem trabalhando de fato
        let who = [
            actor("a", Kind::Main, Mood::Sleep),
            actor("m", Kind::Mini, Mood::Sleep),
            actor("d", Kind::Main, Mood::Done),
        ];
        run(&mut anim, &who, 20.0);
        assert!(anim.sparks().is_empty());
        assert!(anim.puffs().is_empty());
        assert!(!anim.is_busy());
        // nem a carga antes da fonte responder conta como chegada
        let mut anim = Anim::new(1);
        let busy = [actor("a", Kind::Main, Mood::Work)];
        anim.update(0.05, &busy, false);
        assert!(anim.puffs().is_empty() && anim.sparks().is_empty());
    }

    #[test]
    fn working_plot_sparks_and_they_die_after_their_life() {
        let mut anim = Anim::new(5);
        let who = [actor("a", Kind::Main, Mood::Work)];
        // em um minuto, com chance de 0,35/s, sai ao menos uma leva de 3 (no canteiro dele)
        let mut spawned = false;
        for _ in 0..1200 {
            anim.update(0.05, &who, true);
            spawned |= !anim.sparks().is_empty();
        }
        assert!(spawned);
        // sem ninguém trabalhando elas somem em até 1,2 s (vida máxima)
        let idle = [actor("a", Kind::Main, Mood::Sleep)];
        run(&mut anim, &idle, 1.3);
        assert!(anim.sparks().is_empty());
    }

    #[test]
    fn spark_physics_follows_gravity_and_blinks_out() {
        let mut anim = Anim::new(2);
        anim.sparkle(10.0, 10.0, 4);
        assert_eq!(anim.sparks().len(), 4);
        let start: Vec<_> = anim.sparks().iter().map(|s| (s.vy, s.life)).collect();
        for s in anim.sparks() {
            assert!((0.7..1.2).contains(&s.life));
        }
        anim.update(0.1, &[], true);
        for (s, (vy, life)) in anim.sparks().iter().zip(start) {
            assert!((s.vy - (vy + 4.0)).abs() < 1e-4);
            assert!((s.life - (life - 0.1)).abs() < 1e-4);
        }
    }

    #[test]
    fn spark_limit_is_four_hundred() {
        let mut anim = Anim::new(2);
        for _ in 0..200 {
            anim.sparkle(0.0, 0.0, 10);
        }
        assert!(anim.sparks().len() <= SPARK_LIMIT + 10);
        assert!(anim.sparks().len() > SPARK_LIMIT);
    }

    #[test]
    fn arrivals_after_the_first_load_spark_and_puff() {
        let mut anim = Anim::new(9);
        let first = [actor("a", Kind::Main, Mood::Sleep)];
        anim.update(0.05, &first, true);
        assert!(anim.sparks().is_empty() && anim.puffs().is_empty());
        let next = [
            actor("a", Kind::Main, Mood::Sleep),
            actor("b", Kind::Main, Mood::Sleep),
            actor("m", Kind::Mini, Mood::Sleep),
        ];
        anim.update(0.05, &next, true);
        // 6 (gorila) + 3 (mini), e uma poeirinha de cada
        assert_eq!(anim.sparks().len(), 9);
        assert_eq!(anim.puffs().len(), 2);
        assert!(anim.puffs().iter().all(|p| p.born));
        // chegou comemorando, pulando
        assert_eq!(anim.view("b").map(|v| v.cheering), Some(true));
    }

    #[test]
    fn finishing_releases_ten_and_cheers() {
        let mut anim = Anim::new(4);
        let working = [actor("a", Kind::Main, Mood::Sleep)];
        anim.update(0.05, &working, true);
        let done = [actor("a", Kind::Main, Mood::Done)];
        anim.update(0.05, &done, true);
        assert_eq!(anim.sparks().len(), 10);
        // continuar Done não solta de novo
        anim.update(0.05, &done, true);
        assert_eq!(anim.sparks().len(), 10);
        assert!(anim.view("a").is_some_and(|v| v.cheering));
        run(&mut anim, &done, 3.0);
        assert!(anim.view("a").is_some_and(|v| !v.cheering));
    }

    #[test]
    fn leaving_puffs_dust_fades_out_and_is_forgotten() {
        let mut anim = Anim::new(4);
        let who = [actor("a", Kind::Main, Mood::Sleep)];
        anim.update(0.05, &who, true);
        anim.update(0.05, &[], true);
        assert_eq!(anim.puffs().len(), 1);
        assert!(anim.puffs().iter().all(|p| !p.born));
        assert_eq!(anim.leaving().count(), 1);
        assert!(anim.is_busy());
        run(&mut anim, &[], 1.0);
        assert_eq!(anim.leaving().count(), 0);
        assert!(anim.puffs().is_empty());
        assert!(!anim.is_busy());
    }

    #[test]
    fn puffs_are_capped_and_expire() {
        let mut anim = Anim::new(4);
        for i in 0..100 {
            anim.puff(i as f32, 0.0, true, false);
        }
        assert_eq!(anim.puffs().len(), PUFF_LIMIT);
        run(&mut anim, &[], 0.7);
        assert!(anim.puffs().is_empty());
    }

    #[test]
    fn dt_is_clamped_after_a_long_gap() {
        let mut anim = Anim::new(1);
        let who = [actor("a", Kind::Main, Mood::Work)];
        anim.update(0.05, &who, true);
        let before = anim.t();
        // aba escondida por uma hora: o primeiro tick não pode saltar nem rajar faíscas
        anim.update(3600.0, &who, true);
        assert!((anim.t() - before - MAX_DT).abs() < 1e-5);
        assert!(anim.sparks().len() <= 3);
        anim.update(f32::NAN, &who, true);
        anim.update(-5.0, &who, true);
        assert!((anim.t() - before - MAX_DT).abs() < 1e-5);
    }

    #[test]
    fn busy_only_with_motion_that_needs_the_fast_tick() {
        let mut anim = Anim::new(1);
        let calm = [
            actor("a", Kind::Main, Mood::Sleep),
            actor("m", Kind::Mini, Mood::Done),
        ];
        run(&mut anim, &calm, 5.0);
        assert!(!anim.is_busy());
        for mood in [Mood::Work, Mood::Wait] {
            let mut anim = Anim::new(1);
            run(&mut anim, &[actor("a", Kind::Main, mood)], 0.5);
            assert!(anim.is_busy());
        }
    }

    #[test]
    fn same_seed_same_scene() {
        let who = [actor("a", Kind::Main, Mood::Work)];
        let mut a = Anim::new(11);
        let mut b = Anim::new(11);
        run(&mut a, &who, 30.0);
        run(&mut b, &who, 30.0);
        assert_eq!(a.sparks(), b.sparks());
        assert_eq!(a.view("a"), b.view("a"));
    }

    #[test]
    fn mini_dims_after_finishing_but_the_main_stays_bright() {
        let mut anim = Anim::new(1);
        let who = [
            actor("m", Kind::Mini, Mood::Done),
            actor("d", Kind::Main, Mood::Done),
        ];
        run(&mut anim, &who, 5.0);
        assert_eq!(anim.view("m").map(|v| v.fade), Some(0.45));
        assert_eq!(anim.view("d").map(|v| v.fade), Some(1.0));
    }

    #[test]
    fn mulberry_is_the_same_generator_as_the_closure() {
        let mut closure = super::super::raster::mulberry32(7);
        let mut value = Mulberry32::new(7);
        for _ in 0..8 {
            assert_eq!(closure(), value.next_f64());
        }
    }
}
