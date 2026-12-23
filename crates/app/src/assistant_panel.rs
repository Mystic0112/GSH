//! Painel do assistente de voz: ligar o microfone, nome, estado e aprovações.
//!
//! O microfone começa sempre desligado e só abre quando a pessoa clica em "Ligar microfone".

use gsh_assistant::{AssistantError, Command, Event, Handle, Options, State};
use iced::widget::{column, row, text, text_input};
use iced::{Alignment, Element, Subscription};

use crate::pane_close_dialog::{self, ButtonKind};
use crate::ui_wake::Wake;
use crate::{labels, theme};

const NAME_MAX: usize = 32;
const WIDTH: f32 = 420.0;

#[derive(Debug, Clone)]
pub enum Message {
    Open,
    Close,
    NameChanged(String),
    Start,
    Stop,
    Talk,
    Answer(bool),
    /// Abre a tela "Fala" das configurações do Windows. Quem liga a opção é a pessoa.
    OpenSpeechSettings,
    /// Abre a tela "Som", para aumentar o volume do microfone.
    OpenSoundSettings,
    /// A thread do assistente mandou eventos.
    Events,
    Noop,
}

/// Só recebe endereços fixos deste arquivo.
fn open_windows_settings(page: &'static str) {
    if cfg!(windows) {
        let _ = std::process::Command::new("explorer").arg(page).spawn();
    }
}

#[derive(Default)]
pub struct Assistant {
    pub open: bool,
    name: String,
    handle: Option<Handle>,
    wake: Wake,
    state: Option<State>,
    level: Option<u8>,
    heard: String,
    said: String,
    problem: Option<AssistantError>,
    ask: Option<(u64, String)>,
}

impl Assistant {
    pub fn listening(&self) -> bool {
        self.handle.is_some()
    }

    pub fn set_name(&mut self, name: &str) {
        self.name = name.to_owned();
    }

    pub fn subscription(&self) -> Subscription<Message> {
        if self.handle.is_some() {
            self.wake.subscription().map(|()| Message::Events)
        } else {
            Subscription::none()
        }
    }

    pub fn start(&mut self) {
        self.problem = None;
        self.heard.clear();
        self.said.clear();
        self.handle = Some(gsh_assistant::start(
            Options {
                name: self.name.clone(),
                models: dirs::home_dir()
                    .unwrap_or_default()
                    .join(".gsh/assistant/models"),
                claude: gsh_chat::resolve_executable(gsh_chat::DEFAULT_CLAUDE_BINARY),
                env: Vec::new(),
            },
            self.wake.callback(),
        ));
    }

    /// Solta a thread: ela para de falar e fecha o microfone.
    pub fn stop(&mut self) {
        self.handle = None;
        self.state = None;
        self.level = None;
        self.ask = None;
    }

    /// Devolve o nome a salvar, quando ele muda.
    pub fn update(&mut self, message: Message, agents: impl FnOnce() -> String) -> Option<String> {
        match message {
            Message::Open => self.open = true,
            Message::Close => {
                // Fechar o painel com um pedido aberto é um não.
                self.answer(false);
                self.open = false;
            }
            Message::NameChanged(name) if self.handle.is_none() => {
                self.name = name
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(NAME_MAX)
                    .collect();
            }
            Message::Start if self.handle.is_none() => {
                self.name = self.name.trim().to_owned();
                if self.name.is_empty() {
                    self.name = gsh_config::schema::Assistant::default().name;
                }
                self.start();
                return Some(self.name.clone());
            }
            Message::Stop => self.stop(),
            Message::Talk => self.send(Command::Talk),
            Message::Answer(allow) => self.answer(allow),
            Message::OpenSpeechSettings => open_windows_settings("ms-settings:privacy-speech"),
            Message::OpenSoundSettings => open_windows_settings("ms-settings:sound"),
            Message::Events => {
                let events: Vec<Event> = self
                    .handle
                    .as_ref()
                    .map(|handle| handle.events.try_iter().collect())
                    .unwrap_or_default();
                let mut agents = Some(agents);
                for event in events {
                    if event == Event::AgentStatus {
                        if let Some(agents) = agents.take() {
                            self.send(Command::Say(agents()));
                        }
                    } else {
                        self.apply(event);
                    }
                }
            }
            Message::NameChanged(_) | Message::Start | Message::Noop => {}
        }
        None
    }

    fn send(&self, command: Command) {
        if let Some(handle) = &self.handle {
            handle.send(command);
        }
    }

    fn answer(&mut self, allow: bool) {
        if let Some((id, _)) = self.ask.take() {
            self.send(Command::Answer { id, allow });
        }
    }

    fn apply(&mut self, event: Event) {
        match event {
            Event::State(state) => {
                // Conversa nova: um aviso antigo só volta se o problema continuar.
                if self.state == Some(State::Waiting) && state != State::Waiting {
                    self.problem = None;
                }
                self.state = Some(state);
            }
            Event::Level(level) => self.level = Some(level),
            Event::Heard(text) => self.heard = text,
            Event::Said(text) => self.said = text,
            Event::AskOpen { id, app } => {
                self.ask = Some((id, app));
                self.open = true;
            }
            Event::AskClosed => self.ask = None,
            Event::Problem(error) => self.problem = Some(error),
            Event::Stopped => self.stop(),
            Event::AgentStatus => {}
        }
    }

    pub fn view(&self) -> Option<Element<'_, Message>> {
        if !self.open {
            return None;
        }
        let title = text(if self.name.is_empty() {
            labels::ASSISTANT_TITLE.to_owned()
        } else {
            self.name.clone()
        })
        .font(theme::font_title())
        .size(theme::DIALOG_TITLE_SIZE)
        .color(theme::palette().text);
        let line = |value: String, color| {
            text(value)
                .font(theme::font_body())
                .size(theme::DIALOG_MESSAGE_SIZE)
                .color(color)
        };
        let mut name = text_input(labels::ASSISTANT_NAME, &self.name);
        if self.handle.is_none() {
            name = name.on_input(Message::NameChanged);
        }
        let mut body = column![
            row![
                line(labels::ASSISTANT_NAME.to_owned(), theme::palette().text2),
                name
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            line(
                labels::assistant_state(self.handle.is_some(), self.state, &self.name),
                theme::palette().text,
            ),
        ]
        .spacing(10)
        .width(WIDTH);
        if let (Some(level), Some(State::Waiting)) = (self.level, self.state) {
            body = body.push(line(labels::assistant_level(level), theme::palette().text2));
            if (1..=2).contains(&level) {
                body = body.push(pane_close_dialog::action(
                    labels::ASSISTANT_OPEN_SOUND,
                    ButtonKind::Outline,
                    Some(Message::OpenSoundSettings),
                ));
            }
        }
        if !self.heard.is_empty() {
            body = body.push(line(
                labels::assistant_heard(&self.heard),
                theme::palette().text2,
            ));
        }
        if !self.said.is_empty() {
            body = body.push(line(
                labels::assistant_said(&self.name, &self.said),
                theme::palette().text2,
            ));
        }
        if let Some(problem) = &self.problem {
            body = body.push(line(
                labels::assistant_problem(problem),
                theme::palette().warn,
            ));
            if *problem == AssistantError::OnlineSpeechOff {
                body = body.push(pane_close_dialog::action(
                    labels::ASSISTANT_OPEN_SPEECH,
                    ButtonKind::Outline,
                    Some(Message::OpenSpeechSettings),
                ));
            }
        }
        if let Some((_, app)) = &self.ask {
            body = body.push(line(labels::assistant_ask_open(app), theme::palette().warn));
        }
        body = body.push(line(
            labels::ASSISTANT_PRIVACY.to_owned(),
            theme::palette().text3,
        ));

        let action = pane_close_dialog::action;
        let actions = if self.ask.is_some() {
            row![
                action(
                    labels::ASSISTANT_DENY,
                    ButtonKind::Outline,
                    Some(Message::Answer(false))
                ),
                action(
                    labels::ASSISTANT_ALLOW,
                    ButtonKind::Primary,
                    Some(Message::Answer(true))
                ),
            ]
        } else if self.handle.is_some() {
            row![
                action(
                    labels::ASSISTANT_STOP,
                    ButtonKind::Outline,
                    Some(Message::Stop)
                ),
                action(
                    labels::ASSISTANT_TALK,
                    ButtonKind::Primary,
                    (self.state == Some(State::Waiting)).then_some(Message::Talk)
                ),
            ]
        } else {
            row![
                action(
                    labels::DIALOG_CANCEL,
                    ButtonKind::Outline,
                    Some(Message::Close)
                ),
                action(
                    labels::ASSISTANT_START,
                    ButtonKind::Primary,
                    Some(Message::Start)
                ),
            ]
        }
        .spacing(theme::DIALOG_ACTIONS_GAP);
        Some(pane_close_dialog::form(
            title.into(),
            body.into(),
            actions.into(),
            None,
            Message::Close,
            Message::Noop,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pending_request_opens_the_panel_and_closing_it_denies() {
        let mut assistant = Assistant::default();
        assistant.apply(Event::AskOpen {
            id: 7,
            app: "Google Chrome".into(),
        });
        assert!(assistant.open);
        assert!(assistant.view().is_some());
        assistant.update(Message::Close, String::new);
        assert!(assistant.ask.is_none() && !assistant.open);
    }

    #[test]
    fn the_name_is_free_text_with_a_limit_and_the_microphone_starts_off() {
        let mut assistant = Assistant::default();
        assistant.update(Message::NameChanged("Jarvis\n".into()), String::new);
        assert_eq!(assistant.name, "Jarvis");
        assistant.update(Message::NameChanged("x".repeat(99)), String::new);
        assert_eq!(assistant.name.chars().count(), NAME_MAX);
        assert!(!assistant.listening());
    }

    #[test]
    fn an_old_warning_leaves_when_a_new_conversation_starts() {
        let mut assistant = Assistant::default();
        assistant.apply(Event::Problem(AssistantError::OnlineSpeechOff));
        assistant.apply(Event::State(State::Waiting));
        assert!(assistant.problem.is_some());
        assistant.apply(Event::State(State::Speaking));
        assert!(assistant.problem.is_none());
    }

    #[test]
    fn a_failure_turns_the_assistant_off_and_stays_visible() {
        let mut assistant = Assistant {
            open: true,
            ..Assistant::default()
        };
        assistant.apply(Event::State(State::Waiting));
        assistant.apply(Event::Problem(AssistantError::OnlineSpeechOff));
        assistant.apply(Event::Stopped);
        assert_eq!(assistant.state, None);
        assert_eq!(assistant.problem, Some(AssistantError::OnlineSpeechOff));
    }
}
