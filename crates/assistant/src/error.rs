/// Falhas do assistente. O texto para a pessoa fica na UI.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AssistantError {
    #[error("microphone unavailable: {0}")]
    Microphone(String),
    #[error("wake model unavailable: {0}")]
    WakeModel(String),
    /// O ditado livre do Windows exige a opção "Reconhecimento de fala online".
    #[error("online speech recognition is turned off in Windows settings")]
    OnlineSpeechOff,
    #[error("speech: {0}")]
    Speech(String),
    #[error("voice is not supported on this system yet")]
    Unsupported,
    #[error("screen capture: {0}")]
    Screen(String),
    #[error("assistant model: {0}")]
    Brain(String),
    #[error("could not open the app: {0}")]
    OpenApp(String),
}
