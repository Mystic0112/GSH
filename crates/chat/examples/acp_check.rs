//! Conversa de verdade com o Antigravity, negando toda permissão. Gasta cota da conta.
//! `cargo run -p gsh-chat --example acp_check -- <pasta> <modelo> <mensagem>`

use std::time::{Duration, Instant};

use gsh_chat::{ChatAgent, ChatConfig, ChatEngine, ChatEvent, LaunchOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(dir), Some(model), Some(text)) = (args.next(), args.next(), args.next()) else {
        return Err("uso: <pasta> <modelo> <mensagem>".into());
    };
    let agent = ChatAgent::Antigravity;
    let engine = ChatEngine::spawn(ChatConfig {
        agent,
        cwd: Some(dir.into()),
        launch: LaunchOptions {
            model: Some(model),
            ..LaunchOptions::default()
        },
        ..ChatConfig::new(gsh_chat::resolve_executable(agent.binary()))
    })?;
    engine.set_permission_mode("default");
    engine.send(&text, &[])?;
    let end = Instant::now() + Duration::from_secs(50);
    while Instant::now() < end {
        match engine.recv_timeout(Duration::from_millis(200)) {
            None => {}
            Some(ChatEvent::Models(models)) => println!("{} modelos", models.len()),
            Some(ChatEvent::Commands(commands)) => println!("{} comandos", commands.len()),
            Some(ChatEvent::PermissionAsk {
                request_id,
                description,
                ..
            }) => {
                println!("PERMISSÃO (negada): {description:?}");
                engine.answer_permission(&request_id, false, false, None, None);
            }
            Some(event) => {
                println!("{event:?}");
                if matches!(
                    event,
                    ChatEvent::TurnEnd { .. } | ChatEvent::EngineFailed { .. }
                ) {
                    return Ok(());
                }
            }
        }
    }
    Err("sem fim de turno em 50 s".into())
}
