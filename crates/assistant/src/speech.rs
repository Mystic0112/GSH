//! Fala do sistema. Windows: reconhecimento e voz do próprio Windows, em pt-BR.
//!
//! - [`Listen::Phrases`]: lista fechada, offline.
//! - [`Listen::Free`]: ditado livre. O Windows manda o áudio dessa frase à Microsoft e só
//!   aceita se a pessoa ligou o "Reconhecimento de fala online" nos ajustes dele.

use std::time::Duration;

/// O que aceitar na escuta.
#[derive(Debug, Clone, Copy)]
pub enum Listen<'a> {
    Phrases(&'a [String]),
    Free,
}

/// O que saiu de uma escuta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hearing {
    Text(String),
    /// Houve fala, mas sem confiança suficiente.
    Unclear,
    Silence,
}

/// Quanto esperar a pessoa começar a falar.
pub const START_SILENCE: Duration = Duration::from_secs(6);

#[cfg(windows)]
pub use windows_speech::{hear, say};

#[cfg(windows)]
mod windows_speech {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use windows::core::{HRESULT, HSTRING, PCWSTR};
    use windows::Foundation::TimeSpan;
    use windows::Globalization::Language;
    use windows::Media::SpeechRecognition::{
        SpeechRecognitionConfidence, SpeechRecognitionListConstraint,
        SpeechRecognitionResultStatus, SpeechRecognizer,
    };
    use windows::Media::SpeechSynthesis::SpeechSynthesizer;
    use windows::Storage::Streams::DataReader;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    use windows_collections::IIterable;

    use super::{Hearing, Listen};
    use crate::error::AssistantError;

    /// "A política de privacidade de fala não foi aceita".
    const PRIVACY_NOT_ACCEPTED: HRESULT = HRESULT(0x8004_5509_u32 as i32);
    const LOCALE: &str = "pt-BR";
    const POLL: Duration = Duration::from_millis(40);

    fn fail(error: windows::core::Error) -> AssistantError {
        if error.code() == PRIVACY_NOT_ACCEPTED {
            AssistantError::OnlineSpeechOff
        } else {
            AssistantError::Speech(error.message().to_string())
        }
    }

    fn span(duration: Duration) -> TimeSpan {
        TimeSpan {
            Duration: i64::try_from(duration.as_nanos() / 100).unwrap_or(i64::MAX),
        }
    }

    /// Ouve uma frase. `ready` avisa que o microfone já está valendo: antes disso a fala se
    /// perde. `stop` ligado conta como silêncio.
    pub fn hear(
        listen: Listen<'_>,
        start: Duration,
        stop: &AtomicBool,
        ready: &dyn Fn(),
    ) -> Result<Hearing, AssistantError> {
        let language = Language::CreateLanguage(&HSTRING::from(LOCALE)).map_err(fail)?;
        let recognizer = SpeechRecognizer::Create(&language).map_err(fail)?;
        if let Listen::Phrases(phrases) = listen {
            let phrases: IIterable<HSTRING> = phrases
                .iter()
                .map(|phrase| HSTRING::from(phrase.as_str()))
                .collect::<Vec<_>>()
                .into();
            let list = SpeechRecognitionListConstraint::Create(&phrases).map_err(fail)?;
            recognizer
                .Constraints()
                .and_then(|constraints| constraints.Append(&list))
                .map_err(fail)?;
        }
        let compiled = recognizer
            .CompileConstraintsAsync()
            .and_then(|operation| operation.join())
            .and_then(|result| result.Status())
            .map_err(fail)?;
        if compiled != SpeechRecognitionResultStatus::Success {
            return Err(AssistantError::Speech(format!("grammar {}", compiled.0)));
        }
        let timeouts = recognizer.Timeouts().map_err(fail)?;
        timeouts
            .SetInitialSilenceTimeout(span(start))
            .and_then(|()| timeouts.SetEndSilenceTimeout(span(Duration::from_millis(900))))
            .map_err(fail)?;
        let operation = recognizer.RecognizeAsync().map_err(fail)?;
        ready();
        let deadline = Instant::now() + start + Duration::from_secs(20);
        while operation.Status().map_err(fail)? == windows_future::AsyncStatus::Started {
            if stop.load(Ordering::Relaxed) || Instant::now() > deadline {
                let _ = operation.Cancel();
                let _ = recognizer.Close();
                return Ok(Hearing::Silence);
            }
            std::thread::sleep(POLL);
        }
        let result = operation.GetResults().map_err(fail)?;
        let status = result.Status().map_err(fail)?;
        let confidence = result.Confidence().map_err(fail)?;
        let text = result.Text().map_err(fail)?.to_string();
        let _ = recognizer.Close();
        // A lista fechada casa com qualquer barulho em confiança baixa.
        let trusted = match listen {
            Listen::Phrases(_) => {
                confidence == SpeechRecognitionConfidence::High
                    || confidence == SpeechRecognitionConfidence::Medium
            }
            Listen::Free => confidence != SpeechRecognitionConfidence::Rejected,
        };
        Ok(match status {
            SpeechRecognitionResultStatus::Success if trusted && !text.is_empty() => {
                Hearing::Text(text)
            }
            // Silêncio também volta como sucesso, sem texto.
            SpeechRecognitionResultStatus::Success if !text.is_empty() => Hearing::Unclear,
            _ => Hearing::Silence,
        })
    }

    fn synthesize(text: &str) -> windows::core::Result<Vec<u8>> {
        let synthesizer = SpeechSynthesizer::new()?;
        for voice in SpeechSynthesizer::AllVoices()? {
            if voice.Language()?.to_string().eq_ignore_ascii_case(LOCALE) {
                synthesizer.SetVoice(&voice)?;
                break;
            }
        }
        let stream = synthesizer
            .SynthesizeTextToStreamAsync(&HSTRING::from(text))?
            .join()?;
        let size = u32::try_from(stream.Size()?).unwrap_or(0);
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.join()?;
        let mut wav = vec![0; size as usize];
        reader.ReadBytes(&mut wav)?;
        Ok(wav)
    }

    /// WAV da frase, em memória.
    #[doc(hidden)]
    pub fn speech_wav(text: &str) -> Result<Vec<u8>, AssistantError> {
        synthesize(text).map_err(fail)
    }

    fn duration(wav: &[u8]) -> Duration {
        let rate = wav
            .get(28..32)
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(32_000, u32::from_le_bytes)
            .max(1);
        Duration::from_secs_f64(wav.len().saturating_sub(44) as f64 / f64::from(rate))
    }

    /// Fala e espera terminar; `stop` corta na hora.
    pub fn say(text: &str, stop: &AtomicBool) -> Result<(), AssistantError> {
        let wav = speech_wav(text)?;
        let end = Instant::now() + duration(&wav) + Duration::from_millis(150);
        // SAFETY: com SND_MEMORY o ponteiro aponta para o WAV inteiro, que vive até depois do
        // PlaySound nulo lá embaixo, que encerra a reprodução assíncrona.
        let played = unsafe {
            PlaySoundW(
                PCWSTR(wav.as_ptr().cast()),
                None,
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            )
        };
        while played.as_bool() && Instant::now() < end && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(POLL);
        }
        // SAFETY: nome nulo só interrompe o som em curso deste processo.
        let _ = unsafe { PlaySoundW(PCWSTR::null(), None, SND_ASYNC) };
        if played.as_bool() {
            Ok(())
        } else {
            Err(AssistantError::Speech("playback failed".into()))
        }
    }
}

#[cfg(windows)]
#[doc(hidden)]
pub use windows_speech::speech_wav;

#[cfg(not(windows))]
pub fn hear(
    _listen: Listen<'_>,
    _start: Duration,
    _stop: &std::sync::atomic::AtomicBool,
    _ready: &dyn Fn(),
) -> Result<Hearing, crate::AssistantError> {
    Err(crate::AssistantError::Unsupported)
}

#[cfg(not(windows))]
pub fn say(
    _text: &str,
    _stop: &std::sync::atomic::AtomicBool,
) -> Result<(), crate::AssistantError> {
    Err(crate::AssistantError::Unsupported)
}
