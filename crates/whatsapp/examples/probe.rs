use gsh_whatsapp::{linked_device, render_qr_terminal, sanitize_untrusted, BoxError, Event};
use std::{sync::Arc, time::Instant};
use whatsapp_rust::{Client, Jid, Server};

const TEST_GROUP: &str = "SDQ";
const TEST_TEXT: &str = "Mensagem de teste do GSH.";

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let args: Vec<_> = args
        .iter()
        .map(|arg| arg.to_str().unwrap_or_default())
        .collect();
    let send_test = test_requested(&args)?;
    let directory = tempfile::tempdir()?;
    let started = Instant::now();
    let (mut events, bot) = linked_device(None, &directory.path().join("probe.sqlite")).await?;
    let mut handle = bot.spawn();
    let client = handle.client();
    let result = tokio::select! {
        () = whatsapp_rust::prelude::shutdown_signal() => Ok(()),
        outcome = &mut handle => return Err(format!("WhatsApp client stopped: {outcome:?}").into()),
        result = observe(&mut events, &client, started, send_test) => result,
    };
    let _report = handle.shutdown().await;
    result
}

async fn observe(
    events: &mut tokio::sync::mpsc::Receiver<Event>,
    client: &Arc<Client>,
    started: Instant,
    mut send_test: bool,
) -> Result<(), BoxError> {
    while let Some(event) = events.recv().await {
        match event {
            Event::Connected => {
                println!("connected in {:?}", started.elapsed());
                if std::mem::take(&mut send_test) {
                    let groups = client.groups().list_participating().await?;
                    let group = resolve_test_group(
                        groups
                            .iter()
                            .map(|group| (group.subject.as_deref(), &group.id)),
                    )?;
                    client.send_text(group.clone(), TEST_TEXT).await?;
                    println!("test message sent to {TEST_GROUP}");
                }
            }
            Event::MessageReceived { chat, sender, text } => {
                println!(
                    "{} in {}: {}",
                    sanitize_untrusted(&sender),
                    sanitize_untrusted(&chat),
                    sanitize_untrusted(&text)
                );
            }
            Event::Qr { value, .. } => println!("{}", render_qr_terminal(&value)?),
            Event::PairCode { value } => println!("pair code: {value}"),
            Event::Disconnected { reason } => eprintln!("disconnected: {reason}"),
        }
    }
    Ok(())
}

fn test_requested(args: &[&str]) -> Result<bool, BoxError> {
    match args {
        [] => Ok(false),
        ["--send-test-to-group", TEST_GROUP] => Ok(true),
        _ => Err("usage: probe [--send-test-to-group SDQ]".into()),
    }
}

fn resolve_test_group<'a>(
    groups: impl IntoIterator<Item = (Option<&'a str>, &'a Jid)>,
) -> Result<&'a Jid, BoxError> {
    let mut matches = groups
        .into_iter()
        .filter_map(|(name, jid)| (name == Some(TEST_GROUP)).then_some(jid));
    let jid = matches.next().ok_or("no group named exactly SDQ")?;
    if matches.next().is_some() {
        return Err("more than one group is named SDQ".into());
    }
    if jid.server != Server::Group
        || jid.user.is_empty()
        || jid.device != 0
        || jid.agent != 0
        || jid.integrator != 0
    {
        return Err("SDQ did not resolve to a group address".into());
    }
    Ok(jid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_send_requires_exact_explicit_opt_in() {
        assert!(!test_requested(&[]).unwrap());
        assert!(test_requested(&["--send-test-to-group", "SDQ"]).unwrap());
        for dest in ["sdq", "SDQ ", "another group", "123@s.whatsapp.net"] {
            assert!(test_requested(&["--send-test-to-group", dest]).is_err());
        }
    }

    #[test]
    fn resolves_one_exact_group_and_rejects_ambiguity_or_a_contact() {
        let first = "123@g.us".parse().unwrap();
        let second = "456@g.us".parse().unwrap();
        let contact = "123@s.whatsapp.net".parse().unwrap();
        assert_eq!(
            resolve_test_group([(Some("SDQ"), &first), (Some("sdq"), &second)]).unwrap(),
            &first
        );
        assert!(resolve_test_group([(Some("SDQ"), &first), (Some("SDQ"), &second)]).is_err());
        assert!(resolve_test_group([(Some("sdq"), &second)]).is_err());
        assert!(resolve_test_group([(Some("SDQ"), &contact)]).is_err());
    }
}
