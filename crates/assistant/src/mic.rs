//! Microfone padrão do sistema, entregue em 16 kHz mono de 16 bits. Só memória.

use std::sync::mpsc::{sync_channel, Receiver, SyncSender};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};

use crate::error::AssistantError;

const TARGET_RATE: f64 = 16_000.0;

/// Reduz para 16 kHz pela média das amostras de cada intervalo.
struct Resampler {
    step: f64,
    position: f64,
    sum: f32,
    count: u32,
}

impl Resampler {
    fn new(rate: u32) -> Self {
        Self {
            step: TARGET_RATE / f64::from(rate.max(1)),
            position: 0.0,
            sum: 0.0,
            count: 0,
        }
    }

    fn push(&mut self, sample: f32, out: &mut Vec<i16>) {
        self.sum += sample;
        self.count += 1;
        self.position += self.step;
        while self.position >= 1.0 {
            self.position -= 1.0;
            let mean = self.sum / self.count.max(1) as f32;
            out.push((mean.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16);
            if self.position < 1.0 {
                self.sum = 0.0;
                self.count = 0;
            }
        }
    }
}

/// Microfone aberto. Fecha quando sai de escopo.
pub struct Microphone {
    _stream: cpal::Stream,
    pub audio: Receiver<Vec<i16>>,
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    sender: SyncSender<Vec<i16>>,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels.max(1));
    let mut resampler = Resampler::new(config.sample_rate.0);
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let mut out = Vec::with_capacity(data.len() / channels);
            for frame in data.chunks(channels) {
                let sum: f32 = frame.iter().map(|&s| f32::from_sample(s)).sum();
                resampler.push(sum / frame.len().max(1) as f32, &mut out);
            }
            // Fila cheia: perde áudio em vez de segurar o driver.
            let _ = sender.try_send(out);
        },
        |_| {},
        None,
    )
}

impl Microphone {
    pub fn open() -> Result<Self, AssistantError> {
        let fail = |error: String| AssistantError::Microphone(error);
        let device = cpal::default_host()
            .default_input_device()
            .ok_or_else(|| fail("no input device".into()))?;
        let supported = device
            .default_input_config()
            .map_err(|error| fail(error.to_string()))?;
        let config = supported.config();
        let (sender, audio) = sync_channel(64);
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, &config, sender),
            cpal::SampleFormat::I16 => build::<i16>(&device, &config, sender),
            cpal::SampleFormat::I32 => build::<i32>(&device, &config, sender),
            cpal::SampleFormat::U16 => build::<u16>(&device, &config, sender),
            other => return Err(fail(format!("unsupported format {other}"))),
        }
        .map_err(|error| fail(error.to_string()))?;
        stream.play().map_err(|error| fail(error.to_string()))?;
        Ok(Self {
            _stream: stream,
            audio,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_common_rates_to_16_khz() {
        for rate in [8_000_u32, 16_000, 44_100, 48_000] {
            let mut resampler = Resampler::new(rate);
            let mut out = Vec::new();
            for _ in 0..rate {
                resampler.push(0.5, &mut out);
            }
            assert!(
                (15_999..=16_001).contains(&out.len()),
                "{rate}: {}",
                out.len()
            );
            assert!(
                out.iter().all(|&s| (16_382..=16_384).contains(&s)),
                "{rate}"
            );
        }
    }
}
