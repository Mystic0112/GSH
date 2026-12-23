//! Abre o microfone por 5 s com o detector ligado e mostra só o volume e a nota. Não grava.
//! `cargo run -p gsh-assistant --example mic_check -- <pasta dos modelos>`

use gsh_assistant::mic::Microphone;
use gsh_assistant::wake::{WakeDetector, CHUNK};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args().nth(1).ok_or("models dir")?;
    let mut detector = WakeDetector::load(dir.as_ref())?;
    let microphone = Microphone::open()?;
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let (mut pending, mut total, mut peak, mut best) = (Vec::new(), 0_usize, 0_u16, 0.0_f32);
    while std::time::Instant::now() < end {
        let samples = microphone
            .audio
            .recv_timeout(std::time::Duration::from_secs(2))?;
        total += samples.len();
        peak = samples
            .iter()
            .map(|s| s.unsigned_abs())
            .fold(peak, u16::max);
        pending.extend(samples);
        while let Some(chunk) = pending.first_chunk::<CHUNK>() {
            best = best.max(detector.push(chunk)?.unwrap_or(0.0));
            pending.drain(..CHUNK);
        }
    }
    println!("amostras/s: {}  pico: {peak}  nota: {best:.3}", total / 5);
    Ok(())
}
