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

#[cfg(windows)]
#[test]
fn conpty_publishes_final_output_before_exit() {
    let dir = tempfile::tempdir().unwrap();
    let session = Session::open(
        Open {
            cmd: "cmd.exe".into(),
            args: ["/d", "/q", "/c", "echo gsh-conpty-tail"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            cwd: Some(dir.path().to_owned()),
            env: BTreeMap::new(),
            rows: rows(),
            cols: cols(),
            flow: false,
        },
        true,
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    // O ConPTY do Windows 11 recente pergunta a posição do cursor (ESC[6n) e só inicia o filho
    // depois da resposta; num cliente real quem responde é o emulador de terminal.
    let mut answered = false;
    while session.finished().is_none() {
        assert!(Instant::now() < deadline, "ConPTY did not exit");
        if !answered {
            if let Some(Event::Output(_, bytes)) = session.event(0, HISTORY_BYTES) {
                if bytes.windows(4).any(|window| window == b"[6n") {
                    session.input(b"[1;1R".to_vec()).unwrap();
                    answered = true;
                }
            }
        }
        thread::sleep(TICK);
    }
    let Some(Event::Output(start, bytes)) = session.event(0, HISTORY_BYTES) else {
        panic!("ConPTY exit arrived without the final output");
    };
    assert!(String::from_utf8_lossy(&bytes).contains("gsh-conpty-tail"));
    assert_eq!(
        session.event(start + bytes.len() as u64, 1),
        Some(Event::Exit(0))
    );
}
