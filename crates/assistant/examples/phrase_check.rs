//! Ouve por alguns segundos só as frases de ativação, com o reconhecedor local do Windows, e
//! diz se alguma foi reconhecida. Não grava. `-- <nome> <segundos>`

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "Jarvis".into());
    let seconds = args.next().and_then(|s| s.parse().ok()).unwrap_or(5);
    let started = std::time::Instant::now();
    let heard = gsh_assistant::speech::hear(
        gsh_assistant::speech::Listen::Phrases(&gsh_assistant::runtime::wake_phrases(&name)),
        std::time::Duration::from_secs(seconds),
        &std::sync::atomic::AtomicBool::new(false),
        &|| println!("ouvindo"),
    )?;
    println!("{heard:?} em {:.1} s", started.elapsed().as_secs_f32());
    Ok(())
}
