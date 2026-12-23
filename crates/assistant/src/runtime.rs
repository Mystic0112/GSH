//! A thread do assistente: espera a ativação, conversa e devolve eventos para a UI.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::apps::{self, App, Match};
use crate::brain::Brain;
use crate::error::AssistantError;
use crate::intent::{self, Intent};
use crate::mic::Microphone;
use crate::screen;
use crate::speech::{self, Hearing, Listen};
use crate::wake::{WakeDetector, CHUNK, THRESHOLD};

/// Sem resposta neste tempo, a ação é negada.
pub const APPROVAL_TIMEOUT: Duration = Duration::from_secs(60);
/// Espera pela próxima frase dentro da mesma conversa.
const MAX_TURNS: usize = 20;
/// Tentativas seguidas sem entender antes de voltar a esperar pelo nome.
const MAX_MISSES: usize = 2;
/// Silêncio máximo de cada escuta do reconhecedor do Windows durante a espera.
const PHRASE_SILENCE: Duration = Duration::from_secs(30);
/// Meio segundo de áudio por leitura de volume.
const LEVEL_WINDOW: usize = 8_000;

#[derive(Debug, Clone)]
pub struct Options {
    /// Nome escolhido pela pessoa.
    pub name: String,
    /// Pasta com os modelos do detector local.
    pub models: PathBuf,
    pub claude: PathBuf,
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Esperando a palavra de ativação.
    Waiting,
    Listening,
    Thinking,
    Speaking,
    /// Parado num pedido de aprovação.
    Approval,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    State(State),
    /// Volume do microfone durante a espera, de 0 a 5. Só quando muda.
    Level(u8),
    Heard(String),
    Said(String),
    /// Abrir este aplicativo? Responder com [`Command::Answer`] e o mesmo número.
    AskOpen {
        id: u64,
        app: String,
    },
    /// O pedido foi respondido ou venceu.
    AskClosed,
    /// A UI responde com [`Command::Say`].
    AgentStatus,
    Problem(AssistantError),
    /// A thread acabou e o microfone está fechado.
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Começa a conversa sem a palavra de ativação.
    Talk,
    Answer {
        id: u64,
        allow: bool,
    },
    Say(String),
}

/// Assistente ligado. Soltar o handle desliga e fecha o microfone.
pub struct Handle {
    commands: Sender<Command>,
    pub events: Receiver<Event>,
    stop: Arc<AtomicBool>,
}

impl Handle {
    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn start(options: Options, wake_ui: impl Fn() + Send + 'static) -> Handle {
    let (commands, command_rx) = channel();
    let (event_tx, events) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let mut worker = Worker {
        brain: Brain::new(
            options.claude.clone(),
            options.env.clone(),
            options.name.clone(),
        ),
        options,
        commands: command_rx,
        events: event_tx,
        stop: Arc::clone(&stop),
        wake_ui: Box::new(wake_ui),
        apps: Vec::new(),
        next_id: 1,
    };
    std::thread::spawn(move || {
        if let Err(error) = worker.run() {
            worker.emit(Event::Problem(error));
        }
        worker.emit(Event::Stopped);
    });
    Handle {
        commands,
        events,
        stop,
    }
}

/// Frases de ativação do reconhecedor do Windows para um nome qualquer.
pub fn wake_phrases(name: &str) -> Vec<String> {
    ["", "Ei ", "Hey ", "Oi "]
        .iter()
        .map(|greeting| format!("{greeting}{name}"))
        .collect()
}

/// Volume de um trecho, de 0 (silêncio) a 5 (voz forte).
fn level(samples: &[i16]) -> u8 {
    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    match peak {
        0..=199 => 0,
        200..=599 => 1,
        600..=1_499 => 2,
        1_500..=3_999 => 3,
        4_000..=9_999 => 4,
        _ => 5,
    }
}

/// Comandos que funcionam sem o ditado livre.
fn offline_phrases(apps: &[App]) -> Vec<String> {
    let mut phrases: Vec<String> = [
        "pare",
        "tchau",
        "leia a tela",
        "o que tem na tela",
        "status dos agentes",
        "como estão os agentes",
    ]
    .map(str::to_owned)
    .to_vec();
    // O Windows limita o tamanho das listas.
    for app in apps.iter().take(200) {
        phrases.push(format!("abre o {}", app.name));
        phrases.push(format!("abre a {}", app.name));
        // Ninguém diz "abre o Google Chrome".
        for maker in ["Google ", "Microsoft "] {
            if let Some(short) = app.name.strip_prefix(maker) {
                phrases.push(format!("abre o {short}"));
            }
        }
    }
    phrases
}

fn retry_message(missed: &Hearing, free: bool) -> &'static str {
    match (missed, free) {
        (Hearing::Silence, _) => "Não ouvi nada. Pode repetir?",
        (_, true) => "Não entendi. Pode repetir?",
        (_, false) => {
            "Não entendi. Por enquanto só conheço comandos prontos, como: abre a calculadora."
        }
    }
}

struct Worker {
    options: Options,
    commands: Receiver<Command>,
    events: Sender<Event>,
    stop: Arc<AtomicBool>,
    wake_ui: Box<dyn Fn() + Send>,
    brain: Brain,
    apps: Vec<App>,
    next_id: u64,
}

impl Worker {
    fn emit(&self, event: Event) {
        let _ = self.events.send(event);
        (self.wake_ui)();
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn talk_requested(&self) -> bool {
        self.commands
            .try_iter()
            .any(|command| command == Command::Talk)
    }

    fn run(&mut self) -> Result<(), AssistantError> {
        if !cfg!(windows) {
            return Err(AssistantError::Unsupported);
        }
        self.apps = apps::installed();
        // O modelo local só conhece "hey jarvis"; outro nome usa o reconhecedor do Windows.
        let mut detector = (intent::normalize(&self.options.name) == "jarvis"
            && WakeDetector::available(&self.options.models))
        .then(|| WakeDetector::load(&self.options.models))
        .transpose()?;
        while !self.stopped() {
            self.emit(Event::State(State::Waiting));
            let woke = match detector.as_mut() {
                Some(detector) => self.wait_model(detector)?,
                None => self.wait_phrase()?,
            };
            if woke {
                self.conversation()?;
            }
        }
        Ok(())
    }

    /// O detector só conhece a pronúncia inglesa; o reconhecedor do Windows ouve junto e pega
    /// "Ei Járvis". Vale quem reconhecer primeiro. Os dois são locais.
    fn wait_model(&self, detector: &mut WakeDetector) -> Result<bool, AssistantError> {
        let done = AtomicBool::new(false);
        let heard = AtomicBool::new(false);
        // Sem o nome solto: "Jarvis" no meio de uma conversa não acorda.
        let phrases: Vec<String> = wake_phrases(&self.options.name).split_off(1);
        let events = self.events.clone();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    match speech::hear(Listen::Phrases(&phrases), PHRASE_SILENCE, &done, &|| {}) {
                        Ok(Hearing::Text(_)) => {
                            heard.store(true, Ordering::Relaxed);
                            return;
                        }
                        Ok(_) => {}
                        // O detector segue sozinho.
                        Err(error) => {
                            let _ = events.send(Event::Problem(error));
                            return;
                        }
                    }
                }
            });
            let result = self.listen_model(detector, &heard);
            done.store(true, Ordering::Relaxed);
            result
        })
    }

    fn listen_model(
        &self,
        detector: &mut WakeDetector,
        heard: &AtomicBool,
    ) -> Result<bool, AssistantError> {
        detector.reset();
        let mut shown = None;
        let mut window: Vec<i16> = Vec::new();
        let microphone = Microphone::open()?;
        let mut pending: Vec<i16> = Vec::new();
        let mut last_audio = Instant::now();
        loop {
            if self.stopped() {
                return Ok(false);
            }
            if heard.load(Ordering::Relaxed) || self.talk_requested() {
                return Ok(true);
            }
            match microphone.audio.recv_timeout(Duration::from_millis(100)) {
                Ok(samples) => {
                    last_audio = Instant::now();
                    window.extend(&samples);
                    if window.len() >= LEVEL_WINDOW {
                        let now = level(&window);
                        window.clear();
                        if shown.replace(now) != Some(now) {
                            self.emit(Event::Level(now));
                        }
                    }
                    pending.extend(samples);
                }
                Err(RecvTimeoutError::Timeout) if last_audio.elapsed().as_secs() < 5 => {}
                Err(_) => return Err(AssistantError::Microphone("no audio".into())),
            }
            while let Some(chunk) = pending.first_chunk::<CHUNK>() {
                let score = detector.push(chunk)?;
                pending.drain(..CHUNK);
                if score.is_some_and(|score| score >= THRESHOLD) {
                    return Ok(true);
                }
            }
        }
    }

    fn wait_phrase(&self) -> Result<bool, AssistantError> {
        let phrases = wake_phrases(&self.options.name);
        loop {
            if self.stopped() {
                return Ok(false);
            }
            if self.talk_requested() {
                return Ok(true);
            }
            let heard = speech::hear(
                Listen::Phrases(&phrases),
                Duration::from_secs(3),
                &self.stop,
                &|| {},
            )?;
            if matches!(heard, Hearing::Text(_)) {
                return Ok(true);
            }
        }
    }

    /// `free` vira falso quando o Windows recusa a conversa livre; aí valem só os comandos.
    fn hear(&self, free: &mut bool) -> Result<Hearing, AssistantError> {
        // "Pode falar" só aparece quando o microfone já está ouvindo.
        let ready = || self.emit(Event::State(State::Listening));
        if *free {
            match speech::hear(Listen::Free, speech::START_SILENCE, &self.stop, &ready) {
                Err(AssistantError::OnlineSpeechOff) => {
                    self.emit(Event::Problem(AssistantError::OnlineSpeechOff));
                    *free = false;
                }
                other => return other,
            }
        }
        speech::hear(
            Listen::Phrases(&offline_phrases(&self.apps)),
            speech::START_SILENCE,
            &self.stop,
            &ready,
        )
    }

    fn say(&self, text: &str) -> Result<(), AssistantError> {
        if self.stopped() || text.is_empty() {
            return Ok(());
        }
        self.emit(Event::Said(text.to_owned()));
        self.emit(Event::State(State::Speaking));
        speech::say(text, &self.stop)
    }

    fn conversation(&mut self) -> Result<(), AssistantError> {
        self.say("Oi, pode falar.")?;
        let mut free = true;
        let mut misses = 0;
        for _ in 0..MAX_TURNS {
            if self.stopped() {
                return Ok(());
            }
            let heard = match self.hear(&mut free)? {
                Hearing::Text(heard) => heard,
                missed => {
                    misses += 1;
                    if self.stopped() {
                        return Ok(());
                    }
                    if misses >= MAX_MISSES {
                        return self.say("Vou ficar esperando. É só me chamar.");
                    }
                    self.say(retry_message(&missed, free))?;
                    continue;
                }
            };
            misses = 0;
            self.emit(Event::Heard(heard.clone()));
            let reply = match intent::parse(&heard, &self.options.name) {
                Intent::Empty => "Oi.".to_owned(),
                Intent::Stop => return self.say("Até já."),
                Intent::OpenApp(app) => self.open_app(&app),
                Intent::ControlScreen => {
                    "Ainda não clico nem digito por você. Isso vem numa próxima fase.".to_owned()
                }
                Intent::AgentStatus => self.agent_status(),
                Intent::ReadScreen => match screen::capture_foreground() {
                    Ok(png) => self.think(
                        "Descreva o que está nesta janela da minha tela e o que é importante.",
                        Some(png),
                    ),
                    Err(error) => {
                        self.emit(Event::Problem(error));
                        "Não consegui ver a tela.".to_owned()
                    }
                },
                Intent::Chat(text) => self.think(&text, None),
            };
            self.say(&reply)?;
        }
        Ok(())
    }

    fn think(&mut self, text: &str, screen: Option<Vec<u8>>) -> String {
        self.emit(Event::State(State::Thinking));
        match self.brain.ask(text, screen, &self.stop) {
            Ok(reply) => reply,
            Err(error) => {
                self.emit(Event::Problem(error));
                "Não consegui pensar numa resposta agora.".to_owned()
            }
        }
    }

    fn agent_status(&self) -> String {
        self.emit(Event::AgentStatus);
        let deadline = Instant::now() + Duration::from_secs(3);
        while let Ok(command) = self
            .commands
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            if let Command::Say(text) = command {
                return text;
            }
        }
        "Não consegui ver os agentes.".to_owned()
    }

    fn open_app(&mut self, wanted: &str) -> String {
        let app = match apps::find(&self.apps, wanted) {
            Match::None => return format!("Não achei o aplicativo {wanted}."),
            Match::Exact(app) => app,
            Match::Ask(app) => {
                if !self.approve(&app.name) {
                    return "Tudo bem, não abri.".to_owned();
                }
                app
            }
        };
        match apps::open(&app) {
            Ok(()) => format!("Abrindo {}.", app.name),
            Err(error) => {
                self.emit(Event::Problem(error));
                format!("Não consegui abrir {}.", app.name)
            }
        }
    }

    /// Só o clique na UI aprova; a voz não.
    fn approve(&mut self, app: &str) -> bool {
        let id = self.next_id;
        self.next_id += 1;
        let _ = self.say(&format!(
            "Você confirma abrir {app}? Clique em permitir no GSH."
        ));
        self.emit(Event::State(State::Approval));
        self.emit(Event::AskOpen {
            id,
            app: app.to_owned(),
        });
        let allowed = wait_answer(&self.commands, id, APPROVAL_TIMEOUT, &self.stop);
        self.emit(Event::AskClosed);
        allowed
    }
}

fn wait_answer(
    commands: &Receiver<Command>,
    wanted: u64,
    timeout: Duration,
    stop: &AtomicBool,
) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
        match commands.recv_timeout(Duration::from_millis(50)) {
            Ok(Command::Answer { id, allow }) if id == wanted => return allow,
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_needs_the_matching_click_and_expires_as_denied() {
        let (sender, receiver) = channel();
        let stop = AtomicBool::new(false);
        let short = Duration::from_millis(120);
        sender.send(Command::Answer { id: 1, allow: true }).unwrap();
        sender.send(Command::Talk).unwrap();
        assert!(!wait_answer(&receiver, 2, short, &stop));
        sender.send(Command::Answer { id: 2, allow: true }).unwrap();
        assert!(wait_answer(&receiver, 2, short, &stop));
        sender
            .send(Command::Answer {
                id: 3,
                allow: false,
            })
            .unwrap();
        assert!(!wait_answer(&receiver, 3, short, &stop));
    }

    #[test]
    fn level_goes_from_silence_to_loud_voice() {
        assert_eq!(level(&[]), 0);
        assert_eq!(level(&[0, -1_000]), 2);
        assert_eq!(level(&[i16::MIN]), 5);
    }

    #[test]
    fn offline_list_accepts_the_short_app_name() {
        let app = App {
            name: "Google Chrome".into(),
            target: PathBuf::new(),
        };
        let phrases = offline_phrases(&[app]);
        assert!(phrases.contains(&"abre o Chrome".to_owned()));
        assert!(phrases.contains(&"abre o Google Chrome".to_owned()));
    }

    #[test]
    fn a_miss_always_has_an_answer() {
        assert!(retry_message(&Hearing::Silence, false).contains("Não ouvi"));
        assert!(retry_message(&Hearing::Unclear, false).contains("calculadora"));
        assert!(!retry_message(&Hearing::Unclear, true).contains("calculadora"));
    }

    #[test]
    fn wake_phrases_follow_the_name() {
        assert!(wake_phrases("Gorila").contains(&"Ei Gorila".to_owned()));
    }
}
