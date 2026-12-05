use gsh_whatsapp::{linked_device, Event};
use std::{path::PathBuf, time::Instant};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let path=std::env::var_os("GSH_DATA_DIR").map(PathBuf::from).map_or_else(|| dirs::data_local_dir().map_or_else(|| std::env::temp_dir().join("gsh"),|dir|dir.join("gsh")),|path|path);
    std::fs::create_dir_all(&path)?;
    let started=Instant::now();
    let (mut events,bot)=linked_device(None,&path.join("whatsapp-rust.sqlite")).await?;
    let handle=bot.spawn();
    while let Some(event)=events.recv().await { match event { Event::Connected=>println!("connected in {:?}",started.elapsed()), Event::MessageReceived{chat,sender,text}=>println!("{sender} in {chat}: {text}"), Event::Qr{value,..}=>println!("{value}"), Event::PairCode{value}=>println!("pair code: {value}"), Event::Disconnected{reason}=>eprintln!("disconnected: {reason}") } }
    let _=handle.shutdown().await;
    Ok(())
}
