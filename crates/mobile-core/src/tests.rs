use std::{future::ready, sync::Mutex, time::Duration};

use gsh_link::{MobileEndpoint, PairingTicket};
use gsh_mobile::{
    decode_line, encode_line, serve_iroh, Command, FramePacer, MobileHub, MobileMessage,
    PermissionDecision,
};
use tokio::time::{sleep, timeout};

use crate::{
    pairing::Device,
    parse_pairing_qr,
    session::{self, Backoff, Pairing},
    state::{is_valid_command, Shared, COMMAND_CAPACITY},
    BrowserFrame, ClientError, ConnectionState, Event, Failure, PendingRequest, SecureStore,
    SecureStoreError,
};

fn ticket() -> PairingTicket {
    PairingTicket::new(
        iroh::SecretKey::generate().public().to_string(),
        Duration::from_secs(60),
    )
    .unwrap()
}

#[derive(Default)]
struct MemoryStore(Mutex<Option<Vec<u8>>>);

impl SecureStore for MemoryStore {
    fn load(&self) -> Result<Option<Vec<u8>>, SecureStoreError> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn save(&self, value: Vec<u8>) -> Result<(), SecureStoreError> {
        *self.0.lock().unwrap() = Some(value);
        Ok(())
    }

    fn delete(&self) -> Result<(), SecureStoreError> {
        self.0.lock().unwrap().take();
        Ok(())
    }
}

#[test]
fn saved_identity_survives_repairing_same_host_but_not_unpairing() {
    let store = MemoryStore::default();
    let original = ticket();
    let first = Device::prepare(&store, &original).unwrap();
    let reloaded = Device::load(&store).unwrap().unwrap();
    assert_eq!(reloaded.key().public(), first.key().public());

    let same_host = PairingTicket::new(original.node_id, Duration::from_secs(60)).unwrap();
    assert_eq!(
        Device::prepare(&store, &same_host).unwrap().key().public(),
        first.key().public()
    );
    assert!(matches!(
        Device::prepare(&store, &ticket()),
        Err(Failure::AlreadyPairedToAnotherHost)
    ));

    store.delete().unwrap();
    assert!(Device::load(&store).unwrap().is_none());
}

#[test]
fn parses_only_valid_current_qr_tickets() {
    let mut valid = ticket();
    valid.addresses.push("192.168.1.8:12345".parse().unwrap());
    let qr = parse_pairing_qr(format!(" {}\n", valid.encode().unwrap())).unwrap();
    assert_eq!(qr.node_id, valid.node_id);
    assert_eq!(qr.expires_at, valid.expires_at);
    assert_eq!(qr.addresses, vec!["192.168.1.8:12345"]);
    assert!(matches!(
        parse_pairing_qr("not a QR".into()),
        Err(ClientError::InvalidTicket)
    ));
    valid.expires_at = 1;
    assert!(matches!(
        parse_pairing_qr(valid.encode().unwrap()),
        Err(ClientError::ExpiredTicket)
    ));
    valid.secret = "short".into();
    assert!(matches!(
        parse_pairing_qr(valid.encode().unwrap()),
        Err(ClientError::InvalidTicket)
    ));
}

fn ping() -> Command {
    Command::Ping {
        nonce: "probe".into(),
    }
}

fn subscription() -> Command {
    Command::SubscribeFrames {
        agent_id: "agent".into(),
        max_fps: 10,
        quality: 75,
    }
}

#[test]
fn connection_transitions_drop_stale_commands_and_restore_only_subscriptions() {
    let (shared, _) = Shared::new();
    assert_eq!(shared.snapshot().connection, ConnectionState::Disconnected);
    shared.transition(ConnectionState::Connecting, None);
    assert!(matches!(
        shared.enqueue(ping()),
        Err(ClientError::NotConnected)
    ));
    let (old_queue, restore) = shared.connected();
    assert!(restore.is_empty());
    assert_eq!(shared.snapshot().connection, ConnectionState::Connected);
    shared.enqueue(subscription()).unwrap();
    shared.enqueue(ping()).unwrap();
    shared.transition(ConnectionState::Reconnecting, Some(Failure::Network));
    assert!(old_queue.is_closed());
    assert_eq!(shared.snapshot().last_failure, Some(Failure::Network));
    let (mut new_queue, restore) = shared.connected();
    assert_eq!(restore, vec![subscription()]);
    assert!(new_queue.try_recv().is_err());
    assert_eq!(shared.snapshot().last_failure, None);
    shared.transition(ConnectionState::Unauthorized, Some(Failure::Unauthorized));
    assert_eq!(shared.snapshot().connection, ConnectionState::Unauthorized);
    assert!(matches!(
        shared.enqueue(ping()),
        Err(ClientError::NotConnected)
    ));
    assert!(shared.connected().1.is_empty());
}

#[test]
fn decisions_require_a_pending_request_with_the_requested_option() {
    let (shared, _) = Shared::new();
    let (mut queue, _) = shared.connected();
    let approve = Command::PermissionDecision {
        request_id: "request".into(),
        decision: PermissionDecision::Approve,
    };
    assert!(matches!(
        shared.enqueue(approve.clone()),
        Err(ClientError::RequestUnavailable)
    ));
    shared.apply(Event::Request {
        request: PendingRequest::Permission {
            request_id: "request".into(),
            agent_id: "agent".into(),
            tool: "tool".into(),
            input_json: "null".into(),
            description: None,
            always_rule: None,
            options: vec!["approve".into()],
        },
    });
    let always_allow = Command::PermissionDecision {
        request_id: "request".into(),
        decision: PermissionDecision::AlwaysAllow,
    };
    assert!(matches!(
        shared.enqueue(always_allow),
        Err(ClientError::RequestUnavailable)
    ));
    shared.enqueue(approve.clone()).unwrap();
    assert_eq!(queue.try_recv().unwrap(), approve);
    shared.apply(Event::RequestCleared {
        request_id: "request".into(),
    });
    assert!(matches!(
        shared.enqueue(approve),
        Err(ClientError::RequestUnavailable)
    ));
}

#[test]
fn bounded_command_queue_and_latest_frame_follow_subscription_pacing() {
    let (shared, _observations) = Shared::new();
    let (mut commands, _) = shared.connected();
    shared.enqueue(subscription()).unwrap();
    for _ in 1..COMMAND_CAPACITY {
        shared.enqueue(ping()).unwrap();
    }
    assert!(matches!(
        shared.enqueue(ping()),
        Err(ClientError::QueueFull)
    ));
    shared.enqueue(subscription()).unwrap();
    assert_eq!(commands.try_recv().unwrap(), subscription());

    let mut pacer = FramePacer::new(10).unwrap();
    for tick in 0u64..30 {
        if pacer.should_send(tick * 10) {
            shared.apply(Event::BrowserFrame {
                frame: BrowserFrame {
                    agent_id: "agent".into(),
                    sequence: tick,
                    mime: "image/jpeg".into(),
                    bytes: vec![1],
                    width: 1,
                    height: 1,
                },
            });
        }
    }
    assert_eq!(
        shared
            .snapshot()
            .frames
            .get("agent")
            .map(|frame| frame.sequence),
        Some(20)
    );
    shared
        .enqueue(Command::UnsubscribeFrames {
            agent_id: "agent".into(),
        })
        .unwrap();
    assert!(shared.snapshot().frames.is_empty());
}

#[test]
fn all_command_variants_round_trip_on_the_wire() {
    for decision in [
        PermissionDecision::Approve,
        PermissionDecision::Deny,
        PermissionDecision::AlwaysAllow,
    ] {
        round_trip(Command::PermissionDecision {
            request_id: "request".into(),
            decision,
        });
    }
    for command in [
        Command::AnswerQuestion {
            request_id: "request".into(),
            answer: serde_json::json!({"choice": 2}),
        },
        Command::PlanDecision {
            request_id: "request".into(),
            decision: gsh_mobile::PlanDecision::Approve,
        },
        Command::PlanDecision {
            request_id: "request".into(),
            decision: gsh_mobile::PlanDecision::Adjust {
                text: "adjust".into(),
            },
        },
        Command::ChatMessage {
            agent_id: "agent".into(),
            text: "hello\nworld".into(),
        },
        Command::TerminalInput {
            agent_id: "agent".into(),
            text: "text".into(),
            enter: true,
        },
        subscription(),
        Command::UnsubscribeFrames {
            agent_id: "agent".into(),
        },
        ping(),
    ] {
        round_trip(command);
    }
}

fn round_trip(command: Command) {
    assert!(is_valid_command(&command));
    let message = MobileMessage::Command(command);
    let line = encode_line(message.clone()).unwrap();
    assert_eq!(decode_line(&line).unwrap().message, message);
}

#[tokio::test]
async fn reconnect_backoff_caps_and_resets_using_an_injected_clock() {
    let mut backoff = Backoff::default();
    let mut elapsed = Duration::ZERO;
    for expected in [250, 500, 1_000, 2_000, 4_000, 8_000, 16_000, 30_000, 30_000] {
        let before = elapsed;
        backoff
            .wait(|delay| {
                elapsed += delay;
                ready(())
            })
            .await;
        assert_eq!(elapsed - before, Duration::from_millis(expected));
    }
    backoff.reset();
    backoff
        .wait(|delay| {
            assert_eq!(delay, Duration::from_millis(250));
            ready(())
        })
        .await;
}

#[tokio::test]
async fn official_iroh_host_pairs_exchanges_commands_and_rejects_revoked_device() {
    let temp = tempfile::tempdir().unwrap();
    let endpoint = MobileEndpoint::bind_in(temp.path().to_owned())
        .await
        .unwrap();
    let ticket = endpoint.pairing_ticket().unwrap();
    let device = Device::prepare(&MemoryStore::default(), &ticket).unwrap();
    let device_id = device.key().public().to_string();
    let (hub, incoming_commands) = MobileHub::new();
    hub.publish(gsh_mobile::Event::Snapshot {
        workspaces: vec![gsh_mobile::Workspace {
            id: "workspace".into(),
            name: "Workspace".into(),
            agents: vec![],
        }],
    });
    let (shared, _) = Shared::new();
    shared.transition(ConnectionState::Connecting, None);
    let server = tokio::spawn({
        let endpoint = endpoint.clone();
        async move { serve_iroh(&endpoint, &hub).await }
    });
    let client = tokio::spawn({
        let shared = shared.clone();
        async move {
            session::run(
                &shared,
                &device,
                Some(Pairing {
                    ticket,
                    name: "Phone".into(),
                }),
            )
            .await
        }
    });
    timeout(Duration::from_secs(15), async {
        while shared.snapshot().connection != ConnectionState::Connected {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        shared.snapshot().workspaces.first().unwrap().id,
        "workspace"
    );
    let command = Command::ChatMessage {
        agent_id: "agent".into(),
        text: "hello".into(),
    };
    shared.enqueue(command.clone()).unwrap();
    let received =
        tokio::task::spawn_blocking(move || incoming_commands.recv_timeout(Duration::from_secs(3)))
            .await
            .unwrap()
            .unwrap();
    assert_eq!(received.command, command);
    endpoint.devices().revoke(&device_id).unwrap();
    timeout(Duration::from_secs(15), client)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(shared.snapshot().connection, ConnectionState::Unauthorized);
    endpoint.close().await;
    server.await.unwrap();
}
