use super::*;

#[test]
fn backpressure_keeps_only_newest_events() {
    let (hub, _) = MobileHub::with_capacity(2);
    let client = hub.connect("phone", |_| true).unwrap();
    for sequence in 1..=3 {
        hub.publish(Event::TurnFinished {
            agent_id: "a".into(),
            result: sequence.to_string(),
        });
    }
    let first = client
        .subscriber
        .recv_timeout(Duration::ZERO)
        .unwrap()
        .unwrap();
    let MobileMessage::Event(Event::TurnFinished { result, .. }) = first.message else {
        panic!("unexpected event")
    };
    assert_eq!(result, "2");
}

#[test]
fn a_new_client_receives_the_latest_snapshot() {
    let (hub, _) = MobileHub::new();
    hub.publish(Event::Snapshot {
        workspaces: Vec::new(),
    });
    let client = hub.connect("phone", |_| true).unwrap();
    assert!(matches!(
        client
            .subscriber
            .recv_timeout(Duration::ZERO)
            .unwrap()
            .map(|frame| frame.message),
        Some(MobileMessage::Event(Event::Snapshot { .. }))
    ));
}

#[test]
fn only_authorized_devices_can_connect() {
    let (hub, _) = MobileHub::new();
    assert!(matches!(
        hub.connect("stranger", |_| false),
        Err(HubError::Unauthorized)
    ));
    assert!(hub
        .connect("paired-device", |id| id == "paired-device")
        .is_ok());
}

#[test]
fn authorized_commands_reach_the_app_channel_with_device_identity() {
    let (hub, commands) = MobileHub::new();
    let client = hub.connect("paired", |_| true).unwrap();
    client
        .send(Command::TerminalInput {
            agent_id: "t7".into(),
            text: "ls".into(),
            enter: true,
        })
        .unwrap();
    let command = commands.try_recv().unwrap();
    assert_eq!(command.device_id, "paired");
    assert!(matches!(command.command, Command::TerminalInput { agent_id, .. } if agent_id == "t7"));
}

#[test]
fn pacing_and_quality_inputs_are_bounded() {
    assert!(validate_command(&Command::SubscribeFrames {
        agent_id: "a".into(),
        max_fps: 31,
        quality: 80
    })
    .is_err());
    assert!(validate_command(&Command::SubscribeFrames {
        agent_id: "a".into(),
        max_fps: 12,
        quality: 80
    })
    .is_ok());
}

#[test]
fn frame_pacer_limits_frequency_without_drifting_after_delays() {
    let mut pacer = FramePacer::new(10).unwrap();
    assert!(pacer.should_send(100));
    assert!(!pacer.should_send(199));
    assert!(pacer.should_send(200));
    assert!(pacer.should_send(450));
}

#[test]
fn frame_subscription_is_private_and_replacement_cancels_its_previous_capture() {
    let (hub, commands) = MobileHub::new();
    // Mesmo dispositivo pode reconectar antes de a conexão anterior terminar.
    let first = hub.connect("phone", |_| true).unwrap();
    let second = hub.connect("phone", |_| true).unwrap();
    let subscribe = Command::SubscribeFrames {
        agent_id: "t2".into(),
        max_fps: 12,
        quality: 75,
    };
    first.send(subscribe.clone()).unwrap();
    let original = commands.try_recv().unwrap().frames.unwrap();
    first.send(subscribe).unwrap();
    let current = commands.try_recv().unwrap().frames.unwrap();

    let frame = BrowserFrame {
        agent_id: String::new(),
        sequence: 1,
        mime: "image/jpeg".into(),
        bytes: vec![1, 2, 3],
        width: 1,
        height: 1,
    };
    assert!(!original.is_active());
    assert!(!original.publish(frame.clone()));
    assert!(current.publish(frame.clone()));
    assert!(current.publish(BrowserFrame {
        sequence: 2,
        ..frame.clone()
    }));
    let received = first
        .subscriber
        .recv_timeout(Duration::ZERO)
        .unwrap()
        .unwrap();
    assert!(matches!(received.message,
        MobileMessage::Event(Event::BrowserFrame { frame }) if frame.agent_id == "t2" && frame.sequence == 2));
    assert!(second
        .subscriber
        .recv_timeout(Duration::ZERO)
        .unwrap()
        .is_none());

    assert!(current.publish(frame.clone()));
    first
        .send(Command::UnsubscribeFrames {
            agent_id: "t2".into(),
        })
        .unwrap();
    assert!(!current.publish(frame));
    assert!(first
        .subscriber
        .recv_timeout(Duration::ZERO)
        .unwrap()
        .is_none());
}

#[test]
fn hub_close_and_client_drop_invalidate_capture_handles() {
    let (hub, commands) = MobileHub::new();
    let subscribe = Command::SubscribeFrames {
        agent_id: "t2".into(),
        max_fps: 30,
        quality: 80,
    };
    let first = hub.connect("phone", |_| true).unwrap();
    let second = hub.connect("tablet", |_| true).unwrap();
    first.send(subscribe.clone()).unwrap();
    second.send(subscribe).unwrap();
    let first_capture = commands.try_recv().unwrap().frames.unwrap();
    let second_capture = commands.try_recv().unwrap().frames.unwrap();
    assert!(first_capture.is_active());
    assert!(second_capture.is_active());
    drop(first);
    assert!(!first_capture.is_active());
    hub.close();
    assert!(!second_capture.is_active());
    assert!(matches!(
        second.subscriber.recv_timeout(Duration::ZERO),
        Err(HubError::Closed)
    ));
    assert!(hub.connect("phone", |_| true).is_ok());
}

#[test]
fn frame_subscription_rejects_zero_fps() {
    let (hub, commands) = MobileHub::new();
    let client = hub.connect("phone", |_| true).unwrap();
    assert!(matches!(
        client.send(Command::SubscribeFrames {
            agent_id: "t1".into(),
            max_fps: 0,
            quality: 80
        }),
        Err(HubError::InvalidCommand)
    ));
    assert!(commands.try_recv().is_err());
}
