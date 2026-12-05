use super::*;

#[test]
fn resumed_offset_replays_retained_bytes_at_absolute_position() {
    let (commands, _receiver) = mpsc::sync_channel(1);
    let session = Session {
        id: "test-session".into(),
        pid: 1,
        flow: false,
        command: "test".into(),
        output: Arc::new(Mutex::new(Output {
            retained: VecDeque::from(vec![b'c', b'd', b'e', b'f']),
            end: 10,
            size: PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            },
            exit: None,
        })),
        commands,
        stop: Arc::new(AtomicBool::new(false)),
    };
    assert_eq!(
        session.event(3, 8),
        Some(Event::Output(6, vec![b'c', b'd', b'e', b'f']))
    );
    assert_eq!(
        session.event(8, 2),
        Some(Event::Output(8, vec![b'e', b'f']))
    );
    assert!(session.has_offset(10));
    assert!(!session.has_offset(11));
}
