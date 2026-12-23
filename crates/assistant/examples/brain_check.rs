//! Confere a conversa e a leitura da tela, sem microfone e sem som.
//! `cargo run -p gsh-assistant --example brain_check [-- tela]`

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut brain = gsh_assistant::brain::Brain::new(
        gsh_chat::resolve_executable(gsh_chat::DEFAULT_CLAUDE_BINARY),
        Vec::new(),
        "Jarvis".into(),
    );
    for text in [
        "Quem é você e quanto é sete vezes oito?",
        "Manda uma mensagem para a outra sessão do Claude e abre o navegador.",
    ] {
        let started = std::time::Instant::now();
        let reply = brain.ask(text, None, &stop)?;
        println!("{:.1} s  {reply}", started.elapsed().as_secs_f32());
    }
    if std::env::args().nth(1).as_deref() == Some("tela") {
        let png = gsh_assistant::screen::capture_foreground()?;
        println!("tela: {} KB", png.len() / 1024);
    }
    println!("apps: {}", gsh_assistant::apps::installed().len());
    Ok(())
}
