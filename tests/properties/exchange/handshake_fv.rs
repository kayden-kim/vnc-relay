// attach: crates/app/src/relay/handshake.rs::tests
//! Generated initial-exchange checks through the real `RelayService::handle_connection`
//! (FV-003, 007, 008, 009, 010, 205). Expected values come from
//! repeater-handshake-v1 §1 and relay.md §3.1, not from the parser.

use super::*;

const SEED: u64 = 0x0003_0008_0205_0001;
const GREETING: &[u8] = b"RFB 000.000\n";

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

/// Splits reads into `chunk` bytes and runs `trip` inside the read that
/// delivers byte number `trip_at` or, with `trip_on_eof`, the end of input.
struct Probe {
    stream: DuplexStream,
    chunk: usize,
    seen: usize,
    trip_at: usize,
    trip_on_eof: bool,
    trip: Option<Box<dyn FnOnce() + Send>>,
    dropped: Arc<AtomicBool>,
}

impl Probe {
    fn new(stream: DuplexStream) -> Self {
        Self {
            stream,
            chunk: 1024,
            seen: 0,
            trip_at: usize::MAX,
            trip_on_eof: false,
            trip: None,
            dropped: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

impl AsyncRead for Probe {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let mut part = [0_u8; 1024];
        let limit = self.chunk.min(buffer.remaining()).min(part.len());
        let mut inner = ReadBuf::new(&mut part[..limit]);
        match Pin::new(&mut self.stream).poll_read(cx, &mut inner) {
            Poll::Ready(Ok(())) => {
                let count = inner.filled().len();
                buffer.put_slice(inner.filled());
                self.seen += count;
                if (count > 0 && self.seen >= self.trip_at) || (count == 0 && self.trip_on_eof) {
                    if let Some(trip) = self.trip.take() {
                        trip();
                    }
                }
                Poll::Ready(Ok(()))
            }
            other => other,
        }
    }
}

impl AsyncWrite for Probe {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

fn connection(harness: &Harness, entry_point: EntryPoint) -> ConnectionContext {
    ConnectionContext {
        conn_id: ConnId::next(),
        entry_point,
        peer_ip: PeerIp::new(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        forwarded_ip: None,
        peer_addr: (Ipv4Addr::LOCALHOST, 12345).into(),
        accepted_wall: harness.clock.wall(),
        accepted_at: harness.clock.monotonic(),
        exchange_at: harness.clock.monotonic(),
        buffer_bytes: 8,
        handshake: H,
    }
}

/// Every byte the relay has already written and the peer can read now.
async fn available(peer: &mut DuplexStream) -> Vec<u8> {
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    let mut out = Vec::new();
    loop {
        let mut part = [0_u8; 64];
        let mut buffer = ReadBuf::new(&mut part);
        let ready =
            future::poll_fn(|cx| Poll::Ready(Pin::new(&mut *peer).poll_read(cx, &mut buffer)))
                .await;
        match ready {
            Poll::Ready(Ok(())) if !buffer.filled().is_empty() => {
                out.extend_from_slice(buffer.filled());
            }
            _ => return out,
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_greeting_reaches_viewers_only() {
    let mut rng = Rng(SEED);
    for case in 0..if crate::fv::extended() { 1200 } else { 150 } {
        let entry_point = EntryPoint::ALL[case % 6];
        let outcome = (case / 6) % 5;
        let disabled = Policy {
            mode1_enabled: false,
            mode2_enabled: false,
        };
        let harness = Harness::new(8, if outcome == 4 { disabled } else { ENABLED });
        let capacity = if rng.below(2) == 0 {
            1 + rng.below(32)
        } else {
            4096
        };
        let (stream, mut peer) = tokio::io::duplex(capacity);
        let task = harness.start(stream, entry_point);
        let viewer = entry_point.role() == Role::Viewer;
        // The viewer greeting must arrive before the peer sends any request byte.
        let mut received = Vec::new();
        if viewer {
            received.resize(GREETING.len(), 0);
            peer.read_exact(&mut received).await.expect("greeting");
        } else {
            received.extend(available(&mut peer).await);
            assert!(received.is_empty(), "case {case}: server got {received:?}");
        }
        let value: &[u8] = match (outcome, viewer) {
            (1, _) => b"ID:x",
            (_, true) if rng.below(2) == 0 => b"192.0.2.1:5901",
            _ => b"ID:7",
        };
        let bytes = request(value);
        let length = if outcome == 2 || outcome == 3 {
            rng.below(HANDSHAKE_REQUEST_LEN)
        } else {
            HANDSHAKE_REQUEST_LEN
        };
        let mut sent = 0;
        let mut chunks = 0;
        while sent < length {
            let size = (1 + rng.below(90)).min(length - sent);
            peer.write_all(&bytes[sent..sent + size])
                .await
                .expect("chunk");
            sent += size;
            chunks += 1;
            if sent < length {
                received.extend(available(&mut peer).await);
                let expected: &[u8] = if viewer { GREETING } else { b"" };
                assert_eq!(received, expected, "case {case} after {sent} bytes");
            }
        }
        if outcome == 2 {
            peer.shutdown().await.expect("half close");
        }
        let result = task.await.expect("task");
        assert_eq!(result.is_ok(), outcome == 0, "case {case}");
        drop(result);
        peer.read_to_end(&mut received).await.expect("closed");
        let expected: &[u8] = if viewer { GREETING } else { b"" };
        assert_eq!(received, expected, "case {case} {entry_point:?}");
        crate::fv::hit("003");
        if !viewer && chunks > 1 {
            crate::fv::hit("003/B1");
        }
    }
}

enum Expect {
    Id(String),
    Target,
    Invalid,
    Disabled(Mode),
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_mode_and_grammar_order() {
    const TARGETS: [&[u8]; 7] = [
        b"192.0.2.30",
        b"192.0.2.30:5901",
        b"pc1.example",
        b"PC1.Example.:1",
        b"[2001:db8::1]:5900",
        b"host:65535",
        b"id:123",
    ];
    const BAD_TARGETS: [&[u8]; 12] = [
        b"",
        b"host:0",
        b"host:05900",
        b"host:65536",
        b"a b",
        b"192.0.2.1-9",
        b"[2001:db8::1]x",
        b"1.2.3",
        b":5900",
        b"host:",
        b"\xff\xfe",
        b"[::1",
    ];
    let mut rng = Rng(SEED ^ 7);
    for case in 0..if crate::fv::extended() { 4000 } else { 600 } {
        let entry_point = EntryPoint::ALL[rng.below(6)];
        let modes = Policy {
            mode1_enabled: rng.below(2) == 0,
            mode2_enabled: rng.below(2) == 0,
        };
        let digits = |rng: &mut Rng, len: usize| -> Vec<u8> {
            (0..len).map(|_| b'0' + rng.below(10) as u8).collect()
        };
        // (value bytes, whether an ID value is valid, whether a target is valid)
        let (value, id_ok, target_ok): (Vec<u8>, bool, bool) = match rng.below(4) {
            0 => {
                let len = match rng.below(4) {
                    0 => 1,
                    1 => 247,
                    _ => 1 + rng.below(247),
                };
                let mut value = b"ID:".to_vec();
                value.extend(digits(&mut rng, len));
                (value, true, false)
            }
            1 => {
                let mut value = b"ID:".to_vec();
                if rng.below(5) != 0 {
                    let len = 1 + rng.below(20);
                    let mut id = digits(&mut rng, len);
                    id[rng.below(len)] = [b'a', b' ', b'-', b'+', 0xff][rng.below(5)];
                    value.extend(id);
                }
                (value, false, false)
            }
            2 => (TARGETS[rng.below(TARGETS.len())].to_vec(), false, true),
            _ => (
                BAD_TARGETS[rng.below(BAD_TARGETS.len())].to_vec(),
                false,
                false,
            ),
        };
        let mut bytes = request(&value);
        // Bytes after the first NUL are padding whatever they hold.
        for byte in bytes.iter_mut().skip(value.len() + 1) {
            *byte = rng.next() as u8;
        }
        let server = entry_point.role() == Role::Server;
        let has_id = value.starts_with(b"ID:");
        let expected = if server && !has_id {
            Expect::Invalid
        } else if has_id {
            if !modes.mode2_enabled {
                Expect::Disabled(Mode::Mode2)
            } else if id_ok {
                Expect::Id(String::from_utf8(value[3..].to_vec()).expect("digits"))
            } else {
                Expect::Invalid
            }
        } else if !modes.mode1_enabled {
            Expect::Disabled(Mode::Mode1)
        } else if target_ok {
            Expect::Target
        } else {
            Expect::Invalid
        };

        let harness = Harness::new(8, modes);
        let (stream, mut peer) = tokio::io::duplex(4096);
        peer.write_all(&bytes).await.expect("request");
        let result = harness.start(stream, entry_point).await.expect("task");
        let shown = String::from_utf8_lossy(&value).into_owned();
        let note = format!("case {case} {entry_point:?} {modes:?} {shown:?}");
        match expected {
            Expect::Id(id) => {
                let prepared = result.unwrap_or_else(|error| panic!("{note}: {error:?}"));
                let parsed = vnc_relay_domain::relay_id::RelayId::parse(&id).expect("digits");
                assert_eq!(
                    prepared.request(),
                    &HandshakeRequest::Mode2(parsed),
                    "{note}"
                );
                assert!(harness.events.snapshot().is_empty(), "{note}");
            }
            Expect::Target => {
                let prepared = result.unwrap_or_else(|error| panic!("{note}: {error:?}"));
                assert!(
                    matches!(prepared.request(), HandshakeRequest::Mode1(_)),
                    "{note}"
                );
                assert!(harness.events.snapshot().is_empty(), "{note}");
            }
            Expect::Invalid => {
                assert_eq!(
                    result.err(),
                    Some(RelayError::Rejected(HandshakeError::Invalid)),
                    "{note}"
                );
                let events = harness.events.snapshot();
                assert_eq!(events.len(), 1, "{note}");
                assert!(
                    matches!(
                        events[0],
                        Event::HandshakeRejected {
                            reason: RejectReason::HandshakeInvalid,
                            mode: None,
                            ..
                        }
                    ),
                    "{note}"
                );
                assert!(harness.budget.try_acquire(1).is_some(), "{note}");
            }
            Expect::Disabled(mode) => {
                assert_eq!(
                    result.err(),
                    Some(RelayError::Rejected(HandshakeError::ModeDisabled(mode))),
                    "{note}"
                );
                let events = harness.events.snapshot();
                assert_eq!(events.len(), 1, "{note}");
                assert!(
                    matches!(
                        events[0],
                        Event::HandshakeRejected {
                            reason: RejectReason::ModeDisabled,
                            mode: Some(actual),
                            ..
                        } if actual == mode
                    ),
                    "{note}"
                );
                assert!(harness.budget.try_acquire(1).is_some(), "{note}");
            }
        }
        crate::fv::hit("007");
        if server && !has_id && (!modes.mode1_enabled || !modes.mode2_enabled) {
            crate::fv::hit("007/B1");
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Trigger {
    Never,
    /// The monotonic clock moves this far without a timer firing.
    Clock(Duration),
    Stop {
        force: bool,
    },
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_deadline_or_stop_never_hands_over() {
    let millisecond = Duration::from_millis(1);
    let mut rng = Rng(SEED ^ 8);
    for case in 0..if crate::fv::extended() { 3000 } else { 500 } {
        let session = match rng.below(4) {
            0 => Some(Duration::from_millis(1000 + rng.below(8000) as u64)),
            1 => Some(H),
            _ => None,
        };
        let earlier = session.filter(|end| *end < H);
        let limit = earlier.unwrap_or(H);
        let trigger = match rng.below(7) {
            0 => Trigger::Never,
            1 => Trigger::Clock(limit - millisecond),
            2 => Trigger::Clock(limit),
            3 => Trigger::Clock(limit + Duration::from_millis(rng.below(20_000) as u64)),
            4 => Trigger::Stop { force: false },
            5 => Trigger::Stop { force: true },
            _ => Trigger::Clock(limit),
        };
        // Byte number whose delivery fires the trigger; 0 fires before the first poll.
        let position = match rng.below(4) {
            0 => 0,
            1 => 1 + rng.below(HANDSHAKE_REQUEST_LEN),
            _ => HANDSHAKE_REQUEST_LEN,
        };
        let expected = match trigger {
            Trigger::Never => None,
            Trigger::Clock(by) => (by >= limit).then_some(if earlier.is_some() {
                AbortReason::SessionExpired
            } else {
                AbortReason::HandshakeTimeout
            }),
            Trigger::Stop { .. } => Some(AbortReason::ServerShutdown),
        };
        let harness = Harness::new(8, ENABLED);
        let (stream, mut peer) = tokio::io::duplex(4096);
        let mut input = request(b"ID:1").to_vec();
        input.extend_from_slice(b"tail");
        peer.write_all(&input).await.expect("request");
        let context = connection(&harness, EntryPoint::TcpServer);
        let ticket = session.map(|end| crate::relay::TicketBinding {
            jti: "fv".to_owned(),
            relay_id: vnc_relay_domain::relay_id::RelayId::parse("1").expect("rid"),
            session_deadline: Some(context.exchange_at + end),
        });
        let owner = harness.clone();
        let fire = move || match trigger {
            Trigger::Never => {}
            Trigger::Clock(by) => owner.clock.jump(by),
            Trigger::Stop { force } => {
                let phase = if force {
                    RelayLifecycle::Force
                } else {
                    RelayLifecycle::Grace {
                        deadline: owner.clock.monotonic() + Duration::from_secs(5),
                    }
                };
                owner.shutdown.send_replace(phase);
            }
        };
        let mut probe = Probe::new(stream);
        let chunk = 1 + rng.below(100);
        probe.chunk = chunk;
        let shutdown = harness.shutdown.subscribe();
        if position == 0 {
            fire();
        } else {
            probe.trip_at = position;
            probe.trip = Some(Box::new(fire));
        }
        let result = harness
            .service
            .handle_connection(
                FakeRelayStream {
                    stream: probe,
                    actions: harness.close_actions.clone(),
                    budget: harness.budget.clone(),
                    block_close: false,
                    failure: None,
                },
                context,
                ticket,
                harness.budget.try_acquire(1).expect("L"),
                shutdown,
            )
            .await;
        let phase = *harness.shutdown.borrow();
        let note = format!(
            "case {case} {trigger:?} at {position}, chunk {chunk}, sx {session:?}, phase {phase:?}"
        );
        match expected {
            None => {
                let mut prepared = result.unwrap_or_else(|error| panic!("{note}: {error:?}"));
                // Bytes after the request are held or still unread, never lost or repeated.
                let mut rest = prepared.trailing_bytes().to_vec();
                peer.shutdown().await.expect("half close");
                prepared
                    .stream
                    .stream
                    .stream
                    .read_to_end(&mut rest)
                    .await
                    .expect("unread");
                assert_eq!(rest, b"tail", "{note}");
                assert!(harness.events.snapshot().is_empty(), "{note}");
            }
            Some(reason) => {
                assert_eq!(result.err(), Some(RelayError::Aborted(reason)), "{note}");
                assert_abort(&harness, reason);
                let last = position == HANDSHAKE_REQUEST_LEN;
                crate::fv::hit("008");
                if reason == AbortReason::HandshakeTimeout {
                    crate::fv::hit("205");
                    if last {
                        crate::fv::hit("008/B1 205/B1");
                    }
                }
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_failures_release_once_and_keep_their_cause() {
    let mut rng = Rng(SEED ^ 9);
    for case in 0..if crate::fv::extended() { 2000 } else { 320 } {
        let kind = case % 8;
        let block_close = (case / 8) % 2 == 1;
        let disabled = Policy {
            mode1_enabled: false,
            mode2_enabled: false,
        };
        let harness = Harness::new(8, if kind == 1 { disabled } else { ENABLED });
        let (stream, mut peer) = tokio::io::duplex(4096);
        let mut probe = Probe::new(stream);
        probe.chunk = 1 + rng.below(100);
        *harness.events.resources.lock().expect("resources") =
            Some((probe.dropped.clone(), harness.budget.clone()));
        let entry_point = [EntryPoint::TcpServer, EntryPoint::WsServer][rng.below(2)];
        let context = connection(&harness, entry_point);
        let part = rng.below(HANDSHAKE_REQUEST_LEN);
        let bytes = request(if kind == 0 { b"invalid" } else { b"ID:1" });
        let length = if kind <= 1 { bytes.len() } else { part };
        peer.write_all(&bytes[..length]).await.expect("input");
        let mut peer = Some(peer);
        let mut ticket = None;
        let mut failure = None;
        let expected = match kind {
            0 => RelayError::Rejected(HandshakeError::Invalid),
            1 => RelayError::Rejected(HandshakeError::ModeDisabled(Mode::Mode2)),
            2 => {
                peer.take();
                RelayError::Aborted(AbortReason::PeerEof)
            }
            3 => RelayError::Aborted(AbortReason::HandshakeTimeout),
            4 => {
                // The read that reports EOF also reaches H.
                peer.take();
                probe.trip_on_eof = true;
                let clock = harness.clock.clone();
                probe.trip = Some(Box::new(move || clock.jump(H)));
                RelayError::Aborted(AbortReason::HandshakeTimeout)
            }
            5 => {
                let sx = Duration::from_millis(1 + rng.below(9999) as u64);
                ticket = Some(crate::relay::TicketBinding {
                    jti: "fv".to_owned(),
                    relay_id: vnc_relay_domain::relay_id::RelayId::parse("1").expect("rid"),
                    session_deadline: Some(context.exchange_at + sx),
                });
                RelayError::Aborted(AbortReason::SessionExpired)
            }
            6 => {
                let error = [
                    ConnectionErrorKind::IoError,
                    ConnectionErrorKind::WsProtocolError,
                    ConnectionErrorKind::WsTextMessage,
                    ConnectionErrorKind::WsMessageTooLarge,
                ][rng.below(4)];
                failure = Some(error);
                RelayError::Aborted(AbortReason::ConnectionError(error))
            }
            _ => {
                let owner = harness.clone();
                let delay = Duration::from_millis(1 + rng.below(5000) as u64);
                let force = rng.below(2) == 0;
                tokio::spawn(async move {
                    time::sleep(delay).await;
                    owner.shutdown.send_replace(if force {
                        RelayLifecycle::Force
                    } else {
                        RelayLifecycle::Grace {
                            deadline: owner.clock.monotonic() + Duration::from_secs(1),
                        }
                    });
                });
                RelayError::Aborted(AbortReason::ServerShutdown)
            }
        };
        let result = harness
            .service
            .handle_connection(
                FakeRelayStream {
                    stream: probe,
                    actions: harness.close_actions.clone(),
                    budget: harness.budget.clone(),
                    block_close,
                    failure,
                },
                context,
                ticket,
                harness.budget.try_acquire(1).expect("L"),
                harness.shutdown.subscribe(),
            )
            .await;
        let note = format!("case {case} kind {kind} part {part} block {block_close}");
        assert_eq!(result.err(), Some(expected), "{note}");
        time::sleep(Duration::from_secs(30)).await;
        let events = harness.events.snapshot();
        assert_eq!(events.len(), 1, "{note}: {events:?}");
        match expected {
            RelayError::Rejected(HandshakeError::ModeDisabled(mode)) => assert!(
                matches!(
                    events[0],
                    Event::HandshakeRejected {
                        reason: RejectReason::ModeDisabled,
                        mode: Some(actual),
                        ..
                    } if actual == mode
                ),
                "{note}: {events:?}"
            ),
            RelayError::Rejected(_) => assert!(
                matches!(
                    events[0],
                    Event::HandshakeRejected {
                        reason: RejectReason::HandshakeInvalid,
                        mode: None,
                        ..
                    }
                ),
                "{note}: {events:?}"
            ),
            RelayError::Aborted(expected) => assert!(
                matches!(
                    events[0],
                    Event::ConnectionAborted {
                        stage: Stage::InitialExchange,
                        reason,
                        ..
                    } if reason == expected
                ),
                "{note}: {events:?}"
            ),
        }
        crate::fv::hit("009 010");
        if kind == 3 {
            crate::fv::hit("205");
        }
        if kind == 4 {
            crate::fv::hit("010/B1");
        }
        if block_close && matches!(kind, 2..=4) {
            crate::fv::hit("009/B1");
        }
    }
}
