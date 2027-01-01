// attach: crates/adapters/tests/websocket_scenarios.rs
//! The real relay service over real `WsRelayStream`s: per-direction buffering
//! stays within B (FV-071) and a silent WebSocket peer is reclaimed with its
//! counterpart and registration (FV-078).

use super::*;

/// SplitMix64.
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

#[derive(Default)]
struct MemState {
    input: Vec<u8>,
    taken: usize,
    eof: bool,
    output: Vec<u8>,
    allowance: usize,
    reader: Option<Waker>,
    writer: Option<Waker>,
}

/// One WebSocket client's socket, held entirely in memory so every byte the
/// relay took or produced is countable.
#[derive(Clone, Default)]
struct Mem(Arc<Mutex<MemState>>);

impl Mem {
    fn feed(&self, bytes: &[u8]) {
        let wake = {
            let mut state = lock(&self.0);
            state.input.extend_from_slice(bytes);
            state.reader.take()
        };
        if let Some(waker) = wake {
            waker.wake();
        }
    }

    fn end(&self) {
        let wake = {
            let mut state = lock(&self.0);
            state.eof = true;
            state.reader.take()
        };
        if let Some(waker) = wake {
            waker.wake();
        }
    }

    fn allow(&self, bytes: usize) {
        let wake = {
            let mut state = lock(&self.0);
            state.allowance = bytes;
            state.writer.take()
        };
        if let Some(waker) = wake {
            waker.wake();
        }
    }
}

impl AsyncRead for Mem {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let mut state = lock(&self.0);
        let start = state.taken;
        let count = buf.remaining().min(state.input.len() - start);
        if count == 0 && !state.eof {
            state.reader = Some(cx.waker().clone());
            return Poll::Pending;
        }
        buf.put_slice(&state.input[start..start + count]);
        state.taken += count;
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Mem {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let mut state = lock(&self.0);
        if state.allowance == 0 {
            state.writer = Some(cx.waker().clone());
            return Poll::Pending;
        }
        let count = bytes.len().min(state.allowance);
        state.output.extend_from_slice(&bytes[..count]);
        state.allowance -= count;
        Poll::Ready(Ok(count))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// Server data payload bytes present in `wire`, including a partial last frame.
fn delivered(mut wire: &[u8]) -> Vec<u8> {
    let mut payload = Vec::new();
    while wire.len() >= 2 {
        let (header, len) = match wire[1] {
            126 if wire.len() >= 4 => (4, usize::from(u16::from_be_bytes([wire[2], wire[3]]))),
            127 if wire.len() >= 10 => (
                10,
                u64::from_be_bytes(wire[2..10].try_into().expect("length")) as usize,
            ),
            126 | 127 => break,
            len => (2, usize::from(len)),
        };
        let end = wire.len().min(header + len);
        if wire[0] == 0x82 {
            payload.extend_from_slice(&wire[header..end]);
        }
        wire = &wire[end..];
    }
    payload
}

/// Lets the session run until neither side moves a byte.
async fn settle(source: &Mem, sink: &Mem) {
    let mut last = (usize::MAX, usize::MAX);
    let mut quiet = 0;
    for _ in 0..1_000_000 {
        tokio::task::yield_now().await;
        let now = (lock(&source.0).taken, lock(&sink.0).output.len());
        quiet = if now == last { quiet + 1 } else { 0 };
        last = now;
        if quiet == 200 {
            return;
        }
    }
    panic!("session never settles");
}

async fn join_memory_pair(
    running: &Running,
    id: &str,
    buffer: usize,
    ends: [&Mem; 2],
) -> Vec<JoinHandle<()>> {
    let mut tasks = Vec::new();
    let first = lock(&running.events.lines).len();
    let mut prepared = Vec::new();
    for (end, entry) in ends
        .into_iter()
        .zip([EntryPoint::WsViewer, EntryPoint::WsServer])
    {
        let now = running.clock.monotonic();
        let addr = SocketAddr::from(([127, 0, 0, 1], 40_000));
        let context = ConnectionContext {
            conn_id: ConnId::next(),
            entry_point: entry,
            peer_ip: PeerIp::from(addr),
            forwarded_ip: None,
            peer_addr: addr,
            accepted_wall: running.clock.wall(),
            accepted_at: now,
            exchange_at: now,
            buffer_bytes: buffer,
            handshake: Duration::from_secs(3),
        };
        let mut hello = masked_header(2, true, HANDSHAKE_REQUEST_LEN);
        hello.extend(
            request(&format!("ID:{id}"))
                .iter()
                .enumerate()
                .map(|(i, byte)| byte ^ [0x13, 0x57, 0x9b, 0xdf][i % 4]),
        );
        end.feed(&hello);
        end.allow(usize::MAX);
        let stream = WsRelayStream::new(
            end.clone(),
            Vec::new(),
            1 << 20,
            buffer,
            Transport::Ws,
            KEEPALIVE,
        );
        let permit = running
            .budget
            .try_acquire(8)
            .unwrap_or_else(|| panic!("admission"));
        prepared.push(
            bounded(running.service.handle_connection(
                stream,
                context,
                None,
                permit,
                running.runtime.lifecycle(),
            ))
            .await
            .unwrap_or_else(|error| panic!("prepared: {error:?}")),
        );
    }
    for connection in prepared {
        let service = Arc::clone(&running.service);
        let runtime = Arc::clone(&running.runtime);
        tasks.push(tokio::spawn(async move {
            service
                .dispatch(connection, &runtime)
                .await
                .unwrap_or_else(|error| panic!("dispatch: {error:?}"));
        }));
    }
    running
        .events
        .wait(|line| {
            line["event"] == "session_started"
                && lock(&running.events.lines)[first..]
                    .iter()
                    .any(|new| new == line)
        })
        .await;
    tasks
}

/// spec: websocket.md:WS-011
#[tokio::test]
async fn fv_frames_session_holds_at_most_b_per_direction() {
    let mut rng = Rng(0x7100);
    let running = Running::start(false).await;
    let cases = if crate::fv::extended() { 120 } else { 16 };
    for case in 0..cases {
        let buffer = [B, 20_000, 65_536][rng.below(3)];
        let (viewer, server) = (Mem::default(), Mem::default());
        let tasks = join_memory_pair(
            &running,
            &format!("71{case:03}"),
            buffer,
            [&viewer, &server],
        )
        .await;
        settle(&viewer, &server).await;
        let to_server = case % 2 == 0;
        let (source, sink) = if to_server {
            (&viewer, &server)
        } else {
            (&server, &viewer)
        };
        let consumed_before = lock(&source.0).taken;
        let output_before = lock(&sink.0).output.len();
        // Frames far larger than B (M = 1 MiB here).
        let mut payload = Vec::new();
        let mut wire = Vec::new();
        // (wire offset of the payload, length)
        let mut frames = Vec::new();
        for _ in 0..1 + rng.below(3) {
            let len = buffer * 2 + 100 + rng.below(buffer * 3);
            let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
            wire.extend(masked_header(2, true, len));
            frames.push((wire.len(), len));
            wire.extend(
                bytes
                    .iter()
                    .enumerate()
                    .map(|(i, byte)| byte ^ [0x13, 0x57, 0x9b, 0xdf][i % 4]),
            );
            payload.extend(bytes);
        }
        // The receiver stops inside the first frame.
        let stop = rng.below(buffer);
        sink.allow(stop);
        source.feed(&wire);
        settle(source, sink).await;
        let consumed = lock(&source.0).taken - consumed_before;
        let taken: usize = frames
            .iter()
            .map(|&(start, len)| consumed.saturating_sub(start).min(len))
            .sum();
        let sent = delivered(&lock(&sink.0).output[output_before..]);
        assert!(payload.starts_with(&sent), "case {case}");
        // 14 bytes: the fixed header buffer may read ahead into the payload.
        assert!(
            taken - sent.len() <= buffer + 14,
            "case {case}: holds {} with B {buffer}",
            taken - sent.len()
        );
        assert!(taken < frames[0].1, "case {case}: backpressure reached");
        if stop > 10 {
            assert!(
                !sent.is_empty(),
                "case {case}: a partial frame is already forwarded"
            );
        }
        // Released in steps, the bound holds at every stall and nothing is lost.
        for _ in 0..3 {
            sink.allow(rng.below(buffer * 2));
            settle(source, sink).await;
            let consumed = lock(&source.0).taken - consumed_before;
            let taken: usize = frames
                .iter()
                .map(|&(start, len)| consumed.saturating_sub(start).min(len))
                .sum();
            let sent = delivered(&lock(&sink.0).output[output_before..]);
            assert!(taken - sent.len() <= buffer + 14, "case {case}");
        }
        sink.allow(usize::MAX);
        settle(source, sink).await;
        assert_eq!(
            delivered(&lock(&sink.0).output[output_before..]),
            payload,
            "case {case}"
        );
        crate::fv::hit("071 071/B1");
        for end in [&viewer, &server] {
            end.end();
        }
        for task in tasks {
            bounded(task)
                .await
                .unwrap_or_else(|error| panic!("session ends: {error}"));
        }
        running.assert_empty();
    }
    running.finish().await;
}

#[derive(Debug, Clone, Copy)]
enum Silent {
    /// Waiting in Mode II before any counterpart.
    Waiting,
    /// An active session against this counterpart.
    Active(Transport),
    /// The same, while data it sent is stuck behind an unread TCP receiver.
    Backlog,
}

/// Reads the live WebSocket counterpart until its Close, answering Pings.
async fn live_close(mut live: Client) {
    let close = control_after_answering_pings(&mut live).await;
    assert_eq!(close.opcode, 8);
    assert_eq!(&close.payload, b"\x0f\xa6dead_connection");
}

/// spec: websocket.md:WS-026
#[tokio::test]
async fn fv_frames_session_reclaims_a_silent_peer() {
    let keepalive = KeepaliveSettings {
        ws_ping: Duration::from_millis(200),
        ws_pong_timeout: Duration::from_millis(1000),
        ..KEEPALIVE
    };
    let mut rng = Rng(0x7801);
    // (silent side is the Server, state)
    let mut cases = vec![
        (false, Silent::Waiting),
        (false, Silent::Active(Transport::Tcp)),
        (true, Silent::Active(Transport::Ws)),
        (false, Silent::Backlog),
    ];
    if crate::fv::extended() {
        for server in [false, true] {
            cases.push((server, Silent::Waiting));
            for counterpart in [Transport::Tcp, Transport::Ws, Transport::Wss] {
                cases.push((server, Silent::Active(counterpart)));
            }
        }
    }
    for (case, (silent_server, state)) in cases.into_iter().enumerate() {
        let secure = crate::fv::extended() && case % 2 == 1;
        let running = Running::start_with_keepalive(false, keepalive, LIMIT).await;
        let silent_transport = if secure {
            Transport::Wss
        } else {
            Transport::Ws
        };
        match state {
            Silent::Waiting => {
                let mut silent = Peer::connect(&running, silent_transport, silent_server).await;
                silent.send(&request("ID:78000")).await;
                let Peer::WebSocket(mut silent) = silent else {
                    panic!("WebSocket peer");
                };
                let started = Instant::now();
                assert!(silent.kw_eof().await > 0);
                assert!(started.elapsed() >= Duration::from_millis(900));
                let removed = running
                    .events
                    .wait(|line| line["event"] == "waiting_removed")
                    .await;
                assert_eq!(removed["reason"], "dead_connection", "case {case}");
                running.assert_empty();
                // The relay ID is free again.
                let mut again = Peer::connect(&running, Transport::Tcp, silent_server).await;
                again.send(&request("ID:78000")).await;
                running
                    .events
                    .wait(|line| {
                        line["event"] == "waiting_registered"
                            && line["conn_id"] != removed["conn_id"]
                    })
                    .await;
                assert_eq!(
                    running
                        .runtime
                        .snapshot(running.clock.as_ref())
                        .waiting
                        .len(),
                    1
                );
            }
            Silent::Active(_) | Silent::Backlog => {
                let other = match state {
                    Silent::Active(other) => other,
                    _ => Transport::Tcp,
                };
                let (viewer_transport, server_transport) = if silent_server {
                    (other, silent_transport)
                } else {
                    (silent_transport, other)
                };
                let (viewer, server, started) =
                    role_pair(&running, viewer_transport, server_transport).await;
                let (silent, counterpart) = if silent_server {
                    (server, viewer)
                } else {
                    (viewer, server)
                };
                let Peer::WebSocket(mut silent) = silent else {
                    panic!("WebSocket peer");
                };
                let live = match counterpart {
                    Peer::WebSocket(client) => (Some(tokio::spawn(live_close(client))), None),
                    Peer::Tcp(stream) => (None, Some(stream)),
                };
                let mut last_answer = Instant::now();
                if matches!(state, Silent::Backlog) {
                    // Send until the unread TCP side pushes back to this socket.
                    let mut data = masked_header(2, true, M);
                    data.extend(std::iter::repeat_n(0, M));
                    let mut blocked = false;
                    for _ in 0..1024 {
                        if time::timeout(Duration::from_millis(100), silent.wire.write_all(&data))
                            .await
                            .is_err()
                        {
                            blocked = true;
                            break;
                        }
                    }
                    assert!(blocked, "case {case}: backpressure reaches the sender");
                } else {
                    // Answer some Pings, then go silent.
                    for _ in 0..1 + rng.below(3) {
                        let ping = silent.frame().await;
                        assert_eq!((ping.opcode, ping.payload.len()), (9, 0));
                        last_answer = Instant::now();
                        silent.send(10, true, b"").await;
                    }
                    silent.kw_eof().await;
                    assert!(
                        last_answer.elapsed() >= Duration::from_millis(950),
                        "case {case}: not before Kw"
                    );
                }
                // Judged while any backlog is still unread.
                running
                    .closed(
                        &started,
                        "dead_connection",
                        if silent_server { "server" } else { "viewer" },
                    )
                    .await;
                if let Some(mut stream) = live.1 {
                    let mut buffer = vec![0; 65_536];
                    loop {
                        match bounded(stream.read(&mut buffer)).await {
                            Ok(0) => break,
                            Ok(_) => {}
                            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => break,
                            Err(error) => panic!("case {case}: {error}"),
                        }
                    }
                }
                if let Some(task) = live.0 {
                    bounded(task)
                        .await
                        .unwrap_or_else(|error| panic!("case {case}: {error}"));
                }
                running.assert_empty();
            }
        }
        running.finish().await;
        crate::fv::hit("078");
    }
}
