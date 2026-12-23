//! Confere o detector com frases sintetizadas, sem usar o microfone nem tocar som.
//! `cargo run -p gsh-assistant --example wake_check -- <pasta dos modelos> [frases]`

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use gsh_assistant::wake::{WakeDetector, CHUNK};
    let mut args = std::env::args().skip(1);
    let dir = args.next().ok_or("models dir")?;
    let phrases: Vec<String> = args.collect();
    let mut detector = WakeDetector::load(dir.as_ref())?;
    let defaults = [
        "hey jarvis",
        "rei djárvis",
        "hey jarvis, abre o navegador",
        "jarvis",
        "bom dia, tudo bem com você hoje?",
        "abre a janela que está calor aqui dentro",
        "o preço do arroz subiu de novo no mercado",
    ]
    .map(str::to_owned);
    for text in if phrases.is_empty() {
        &defaults[..]
    } else {
        &phrases[..]
    } {
        detector.reset();
        let wav = gsh_assistant::speech::speech_wav(text)?;
        let mut audio = vec![0_i16; 24_000];
        audio.extend(
            wav.get(44..)
                .unwrap_or_default()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b)),
        );
        audio.extend([0; 16_000]);
        let started = std::time::Instant::now();
        let mut best = 0.0_f32;
        let mut steps = 0_u32;
        for chunk in audio.as_chunks::<CHUNK>().0 {
            best = best.max(detector.push(chunk)?.unwrap_or(0.0));
            steps += 1;
        }
        println!(
            "{best:.3}  {:.1} ms/passo  {text}",
            started.elapsed().as_secs_f64() * 1000.0 / f64::from(steps)
        );
    }
    Ok(())
}
