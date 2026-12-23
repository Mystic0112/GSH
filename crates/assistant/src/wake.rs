//! Detector local de "hey jarvis".
//!
//! O encadeamento (melspectrograma, embedding e classificador, com janelas de 76 quadros
//! e 16 embeddings) foi reescrito em Rust a partir de `openwakeword/utils.py` e
//! `openwakeword/model.py`, do projeto openWakeWord, Copyright David Scripka, Apache-2.0
//! (`third_party/openwakeword/LICENSE`). Modificado: só o modo contínuo, com `tract`.
//!
//! Os modelos NÃO vão no repositório nem no pacote do GSH: a licença deles é
//! CC BY-NC-SA 4.0 (uso não comercial). Ficam na pasta do usuário.

use std::collections::VecDeque;
use std::path::Path;

use tract_onnx::prelude::*;

use crate::error::AssistantError;

/// Amostras por passo: 80 ms em 16 kHz.
pub const CHUNK: usize = 1280;
/// Contexto extra que o melspectrograma precisa do passo anterior.
const OVERLAP: usize = 480;
const MEL_BINS: usize = 32;
const MEL_WINDOW: usize = 76;
const EMBEDDING: usize = 96;
const EMBEDDING_WINDOW: usize = 16;
/// Limiar recomendado pelo openWakeWord.
pub const THRESHOLD: f32 = 0.5;

pub const MODEL_FILES: [&str; 3] = [
    "melspectrogram.onnx",
    "embedding_model.onnx",
    "hey_jarvis_v0.1.onnx",
];

type Model = std::sync::Arc<TypedRunnableModel>;

pub struct WakeDetector {
    mel: Model,
    embedding: Model,
    classifier: Model,
    samples: VecDeque<f32>,
    mel_frames: VecDeque<f32>,
    embeddings: VecDeque<f32>,
}

fn load(path: &Path, shape: &[usize]) -> Result<Model, AssistantError> {
    tract_onnx::onnx()
        .model_for_path(path)
        .and_then(|model| model.with_input_fact(0, f32::fact(shape).into()))
        .and_then(|model| model.into_optimized())
        .and_then(|model| model.into_runnable())
        .map_err(|error| AssistantError::WakeModel(format!("{}: {error:#}", path.display())))
}

fn run(model: &Model, shape: &[usize], data: Vec<f32>) -> Result<Vec<f32>, AssistantError> {
    let fail = |error: TractError| AssistantError::WakeModel(format!("{error:#}"));
    let input = tract_ndarray::ArrayD::from_shape_vec(shape, data)
        .map_err(|error| AssistantError::WakeModel(error.to_string()))?;
    let output = model.run(tvec!(input.into_tensor().into())).map_err(fail)?;
    let first = output
        .first()
        .ok_or_else(|| AssistantError::WakeModel("no output".into()))?;
    Ok(first
        .to_plain_array_view::<f32>()
        .map_err(fail)?
        .iter()
        .copied()
        .collect())
}

fn keep_last(buffer: &mut VecDeque<f32>, len: usize) {
    let extra = buffer.len().saturating_sub(len);
    buffer.drain(..extra);
}

impl WakeDetector {
    pub fn available(dir: &Path) -> bool {
        MODEL_FILES.iter().all(|file| dir.join(file).is_file())
    }

    pub fn load(dir: &Path) -> Result<Self, AssistantError> {
        let [mel, embedding, classifier] = MODEL_FILES;
        let mut detector = Self {
            mel: load(&dir.join(mel), &[1, CHUNK + OVERLAP])?,
            embedding: load(&dir.join(embedding), &[1, MEL_WINDOW, MEL_BINS, 1])?,
            classifier: load(&dir.join(classifier), &[1, EMBEDDING_WINDOW, EMBEDDING])?,
            samples: VecDeque::new(),
            mel_frames: VecDeque::new(),
            embeddings: VecDeque::new(),
        };
        detector.reset();
        Ok(detector)
    }

    /// Esquece o áudio anterior (depois de o próprio assistente falar, por exemplo).
    pub fn reset(&mut self) {
        self.samples = std::iter::repeat_n(0.0, OVERLAP).collect();
        self.mel_frames = std::iter::repeat_n(1.0, MEL_WINDOW * MEL_BINS).collect();
        self.embeddings.clear();
    }

    /// Avalia um passo de [`CHUNK`] amostras de 16 bits. `None` enquanto não há áudio
    /// suficiente (primeiros 1,3 s).
    pub fn push(&mut self, chunk: &[i16; CHUNK]) -> Result<Option<f32>, AssistantError> {
        self.samples.extend(chunk.iter().map(|&s| f32::from(s)));
        keep_last(&mut self.samples, CHUNK + OVERLAP);
        let mel = run(
            &self.mel,
            &[1, CHUNK + OVERLAP],
            self.samples.iter().copied().collect(),
        )?;
        self.mel_frames.extend(mel.iter().map(|v| v / 10.0 + 2.0));
        keep_last(&mut self.mel_frames, MEL_WINDOW * MEL_BINS);
        let embedding = run(
            &self.embedding,
            &[1, MEL_WINDOW, MEL_BINS, 1],
            self.mel_frames.iter().copied().collect(),
        )?;
        self.embeddings.extend(embedding);
        keep_last(&mut self.embeddings, EMBEDDING_WINDOW * EMBEDDING);
        if self.embeddings.len() < EMBEDDING_WINDOW * EMBEDDING {
            return Ok(None);
        }
        let score = run(
            &self.classifier,
            &[1, EMBEDDING_WINDOW, EMBEDDING],
            self.embeddings.iter().copied().collect(),
        )?;
        Ok(score.first().copied())
    }
}
