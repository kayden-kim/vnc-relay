// attach: crates/adapters/tests/websocket_relay.rs
//! The same generated payloads over real TCP, WS and WSS transports, and a
//! session whose two endpoints are both WebSocket adapters.

use vnc_relay_adapters::net::TcpRelayStream;
use vnc_relay_adapters::websocket_stream::WsRelayStream;
use vnc_relay_application::relay::ConnectionContext;
use vnc_relay_domain::conn_id::ConnId;
use vnc_relay_domain::peer_ip::PeerIp;
use vnc_relay_domain::session::Transport;

use super::*;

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

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }
}

fn context(running: &Running, entry_point: EntryPoint, peer: SocketAddr) -> ConnectionContext {
    ConnectionContext {
        conn_id: ConnId::next(),
        entry_point,
        peer_ip: PeerIp::new(peer.ip()),
        forwarded_ip: None,
        peer_addr: peer,
        accepted_wall: running.clock.wall(),
        accepted_at: running.clock.monotonic(),
        exchange_at: running.clock.monotonic(),
        buffer_bytes: B,
        handshake: LIMIT,
    }
}

/// Runs a connection through the common service the way an entry point does.
fn dispatch<S>(running: &Running, stream: S, context: ConnectionContext) -> JoinHandle<()>
where
    S: vnc_relay_application::ports::RelayStream + 'static,
{
    let service = Arc::clone(&running.service);
    let runtime = Arc::clone(&running.runtime);
    let permit = running
        .budget
        .try_acquire(running.limit)
        .unwrap_or_else(|| panic!("relay place"));
    tokio::spawn(async move {
        let prepared = service
            .handle_connection(stream, context, None, permit, runtime.lifecycle())
            .await
            .unwrap_or_else(|error| panic!("prepared: {error:?}"));
        service
            .dispatch(prepared, &runtime)
            .await
            .unwrap_or_else(|error| panic!("dispatch: {error}"));
    })
}

async fn recent_bytes(running: &Running, closed: &Value) -> [u64; 2] {
    let snapshot = running.runtime.snapshot(running.clock.as_ref());
    let recent = snapshot
        .recent_closed
        .iter()
        .find(|entry| Some(entry.session_id.as_str()) == closed["session_id"].as_str())
        .unwrap_or_else(|| panic!("recent entry"));
    let logged = [
        closed["bytes_viewer_to_target"].as_u64(),
        closed["bytes_target_to_viewer"].as_u64(),
    ];
    let listed = [recent.bytes_viewer_to_target, recent.bytes_target_to_viewer];
    assert_eq!(logged, listed.map(Some), "log and recent list agree");
    listed
}

/// Sends `bytes` as fragmented binary messages with Ping and Pong in between.
async fn send_fragmented(client: &mut Client, bytes: &[u8], rng: &mut Rng) {
    let mut rest = bytes;
    while !rest.is_empty() {
        let pieces = 1 + rng.below(3);
        for piece in 0..pieces {
            let len = (1 + rng.below(4_000)).min(rest.len());
            let (part, tail) = rest.split_at(len);
            rest = tail;
            let fin = piece + 1 == pieces || rest.is_empty();
            client.send(if piece == 0 { 2 } else { 0 }, fin, part).await;
            if rng.below(3) == 0 {
                client.send(9, true, b"ping-payload").await;
            }
            if rng.below(4) == 0 {
                client.send(10, true, b"unsolicited").await;
            }
            if fin {
                break;
            }
        }
    }
}

/// The next frame that is not a keepalive control frame.
async fn payload_frame(client: &mut Client) -> Frame {
    loop {
        let frame = client.frame().await;
        if !matches!(frame.opcode, 9 | 10) {
            return frame;
        }
    }
}

async fn receive_ws(client: &mut Client, len: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    while bytes.len() < len {
        let frame = payload_frame(client).await;
        assert_eq!(frame.opcode, 2, "only binary data");
        bytes.extend_from_slice(&frame.payload);
    }
    assert_eq!(bytes.len(), len, "no extra relay bytes");
    bytes
}

/// Returns the recorded counters of one Mode II session with a TCP Server and
/// a Viewer of the given transport.
async fn over_websocket(
    secure: bool,
    trailing: &[u8],
    up: &[u8],
    down: &[u8],
    seed: u64,
) -> [u64; 2] {
    let running = Running::start(secure, Settings::default()).await;
    let mut rng = Rng(seed);
    let mut server = bounded(TcpStream::connect(running.server_addr))
        .await
        .unwrap_or_else(|error| panic!("server connects: {error}"));
    server
        .write_all(&request("ID:100"))
        .await
        .unwrap_or_else(|error| panic!("register: {error}"));
    running
        .events
        .wait(|line| line["event"] == "waiting_registered")
        .await;
    let mut client = running.connect().await;
    let mut initial = request("ID:100").to_vec();
    initial.extend_from_slice(trailing);
    client.binary(&initial).await;
    send_fragmented(&mut client, up, &mut rng).await;
    let want = [trailing, up].concat();
    assert_eq!(read_tcp(&mut server, want.len()).await, want);
    bounded(server.write_all(down))
        .await
        .unwrap_or_else(|error| panic!("server payload: {error}"));
    assert_eq!(receive_ws(&mut client, down.len()).await, down);
    client.close(Some(1000)).await;
    assert!(tcp_eof(&mut server).await.is_empty());
    bounded(server.shutdown())
        .await
        .unwrap_or_else(|error| panic!("server half-close: {error}"));
    let last = payload_frame(&mut client).await;
    assert_eq!(last.opcode, 8, "no data after Close");
    let closed = running
        .events
        .wait(|line| line["event"] == "session_closed")
        .await;
    assert_eq!(closed["close_cause"], "peer_eof");
    let bytes = recent_bytes(&running, &closed).await;
    drop(client);
    running.finish().await;
    bytes
}

/// A TCP Viewer whose first bytes are `initial`, up to and including the
/// greeting it gets back.
async fn tcp_viewer(running: &Running, initial: &[u8]) -> (TcpStream, JoinHandle<()>) {
    let listener = target().await;
    let address = listener
        .local_addr()
        .unwrap_or_else(|error| panic!("viewer address: {error}"));
    let (client, accepted) = tokio::join!(TcpStream::connect(address), listener.accept());
    let mut client = client.unwrap_or_else(|error| panic!("viewer connects: {error}"));
    let (accepted, peer) = accepted.unwrap_or_else(|error| panic!("accept: {error}"));
    client
        .write_all(initial)
        .await
        .unwrap_or_else(|error| panic!("request: {error}"));
    let task = dispatch(
        running,
        TcpRelayStream::new(accepted),
        context(running, EntryPoint::TcpViewer, peer),
    );
    let mut greeting = [0; VIEWER_GREETING.len()];
    bounded(client.read_exact(&mut greeting))
        .await
        .unwrap_or_else(|error| panic!("greeting: {error}"));
    (client, task)
}

async fn over_tcp(trailing: &[u8], up: &[u8], down: &[u8]) -> [u64; 2] {
    let running = Running::start(false, Settings::default()).await;
    let mut server = bounded(TcpStream::connect(running.server_addr))
        .await
        .unwrap_or_else(|error| panic!("server connects: {error}"));
    server
        .write_all(&request("ID:100"))
        .await
        .unwrap_or_else(|error| panic!("register: {error}"));
    running
        .events
        .wait(|line| line["event"] == "waiting_registered")
        .await;
    let mut initial = request("ID:100").to_vec();
    initial.extend_from_slice(trailing);
    let (mut client, task) = tcp_viewer(&running, &initial).await;
    client
        .write_all(up)
        .await
        .unwrap_or_else(|error| panic!("viewer payload: {error}"));
    let want = [trailing, up].concat();
    assert_eq!(read_tcp(&mut server, want.len()).await, want);
    bounded(server.write_all(down))
        .await
        .unwrap_or_else(|error| panic!("server payload: {error}"));
    assert_eq!(read_tcp(&mut client, down.len()).await, down);
    client
        .shutdown()
        .await
        .unwrap_or_else(|error| panic!("viewer eof: {error}"));
    server
        .shutdown()
        .await
        .unwrap_or_else(|error| panic!("server eof: {error}"));
    bounded(task)
        .await
        .unwrap_or_else(|error| panic!("viewer owner: {error}"));
    let closed = running
        .events
        .wait(|line| line["event"] == "session_closed")
        .await;
    assert_eq!(closed["close_cause"], "peer_eof");
    let bytes = recent_bytes(&running, &closed).await;
    running.finish().await;
    bytes
}

#[tokio::test]
async fn fv_duplex_wire_tcp_ws_wss_count_the_same_payload_bytes() {
    let mut rng = Rng(0x1000);
    let cases = if crate::fv::extended() { 12 } else { 3 };
    for case in 0..cases {
        let trailing = {
            let len = rng.below(200);
            rng.bytes(len)
        };
        let up = {
            let len = 1 + rng.below(30_000);
            rng.bytes(len)
        };
        let down = {
            let len = 1 + rng.below(30_000);
            rng.bytes(len)
        };
        let seed = rng.next();
        let want = [(trailing.len() + up.len()) as u64, down.len() as u64];
        assert_eq!(over_tcp(&trailing, &up, &down).await, want, "TCP {case}");
        for secure in [false, true] {
            assert_eq!(
                over_websocket(secure, &trailing, &up, &down, seed).await,
                want,
                "case {case} secure={secure}"
            );
        }
        crate::fv::hit("100 100/B1 034 034/B1");
    }
}

/// One WebSocket endpoint over an in-memory transport, through the real
/// adapter, service, and session engine.
fn websocket_endpoint(running: &Running, entry_point: EntryPoint) -> (Client, JoinHandle<()>) {
    let (client, relay) = tokio::io::duplex(256 * 1024);
    let stream = WsRelayStream::new(relay, Vec::new(), M, B, Transport::Ws, KEEPALIVE);
    let peer: SocketAddr = "192.0.2.7:40000"
        .parse()
        .unwrap_or_else(|error| panic!("address: {error}"));
    let task = dispatch(running, stream, context(running, entry_point, peer));
    (
        Client {
            wire: Box::new(client),
            secure: false,
        },
        task,
    )
}

/// E of the sessions below. Reverse data is placed at half of it, so a slow
/// machine has a second to spare.
const CLOSE: Duration = Duration::from_secs(2);

/// One endpoint as its client sees it.
enum End {
    Tcp(TcpStream),
    WebSocket(Client),
}

impl End {
    async fn send(&mut self, bytes: &[u8]) {
        match self {
            Self::Tcp(stream) => bounded(stream.write_all(bytes))
                .await
                .unwrap_or_else(|error| panic!("TCP payload: {error}")),
            Self::WebSocket(client) => client.binary(bytes).await,
        }
    }

    async fn receive(&mut self, len: usize) -> Vec<u8> {
        match self {
            Self::Tcp(stream) => read_tcp(stream, len).await,
            Self::WebSocket(client) => receive_ws(client, len).await,
        }
    }

    /// Ends this side's own direction: FIN on TCP, Close 1000 on WebSocket.
    async fn finish(&mut self) {
        match self {
            Self::Tcp(stream) => bounded(stream.shutdown())
                .await
                .unwrap_or_else(|error| panic!("TCP half-close: {error}")),
            Self::WebSocket(client) => client.close(Some(1000)).await,
        }
    }

    /// The relay ends its direction towards this side, with no data before it.
    async fn sees_end(&mut self) {
        match self {
            Self::Tcp(stream) => {
                let mut byte = [0];
                let count = bounded(stream.read(&mut byte))
                    .await
                    .unwrap_or_else(|error| panic!("TCP end: {error}"));
                assert_eq!(count, 0, "data instead of the end");
            }
            Self::WebSocket(client) => {
                let close = payload_frame(client).await;
                assert_eq!(close.opcode, 8, "data instead of the Close");
                assert_eq!(close.payload, 1000_u16.to_be_bytes());
            }
        }
    }

    /// The relay drops the transport without sending another byte.
    async fn sees_drop(&mut self) {
        let wire: &mut dyn Wire = match self {
            Self::Tcp(stream) => stream,
            Self::WebSocket(client) => &mut *client.wire,
        };
        let mut bytes = Vec::new();
        let ended = time::timeout(CLOSE * 3, wire.read_to_end(&mut bytes)).await;
        assert!(ended.is_ok(), "the session outlives E");
        assert!(bytes.is_empty(), "{} bytes after the end", bytes.len());
    }
}

/// One side ends first and the other never does. The reverse direction of a
/// half-closed TCP side keeps flowing; a WebSocket side that sent Close gets
/// its answer and nothing else. Either way the session ends at E.
async fn second_end_never_comes(transports: [Transport; 2], first: usize, seed: u64) {
    let case = format!("{transports:?} first={first}");
    let mut rng = Rng(seed);
    let settings = Settings {
        close: CLOSE,
        ..Settings::default()
    };
    let running = Running::start(transports[0] == Transport::Wss, settings).await;
    let mut owners = Vec::new();
    let mut server = if transports[1] == Transport::Tcp {
        let stream = bounded(TcpStream::connect(running.server_addr))
            .await
            .unwrap_or_else(|error| panic!("server connects: {error}"));
        End::Tcp(stream)
    } else {
        let (client, owner) = websocket_endpoint(&running, EntryPoint::WsServer);
        owners.push(owner);
        End::WebSocket(client)
    };
    server.send(&request("ID:38")).await;
    running
        .events
        .wait(|line| line["event"] == "waiting_registered")
        .await;
    let viewer = if transports[0] == Transport::Tcp {
        let (stream, owner) = tcp_viewer(&running, &request("ID:38")).await;
        owners.push(owner);
        End::Tcp(stream)
    } else {
        let mut client = running.connect().await;
        client.binary(&request("ID:38")).await;
        End::WebSocket(client)
    };
    let (mut closer, mut other) = if first == 0 {
        (viewer, server)
    } else {
        (server, viewer)
    };
    let mut payload = || {
        let len = 1 + rng.below(4_000);
        rng.bytes(len)
    };
    let (before, mut reverse) = (payload(), payload());
    other.send(&reverse).await;
    assert_eq!(closer.receive(reverse.len()).await, reverse, "{case}");
    closer.send(&before).await;
    let began = time::Instant::now();
    closer.finish().await;
    assert_eq!(other.receive(before.len()).await, before, "{case}");
    other.sees_end().await;
    let half_closed = transports[first] == Transport::Tcp;
    if !half_closed {
        closer.sees_end().await;
    }
    for at in [Duration::ZERO, CLOSE / 2] {
        time::sleep_until(began + at).await;
        let late = payload();
        other.send(&late).await;
        if half_closed {
            assert_eq!(closer.receive(late.len()).await, late, "{case} at {at:?}");
            reverse.extend(late);
        }
    }
    closer.sees_drop().await;
    let elapsed = began.elapsed();
    assert!(elapsed >= CLOSE, "{case}: ended after {elapsed:?}");
    assert!(
        elapsed < CLOSE + Duration::from_secs(3),
        "{case}: ended after {elapsed:?}"
    );
    let closed = running
        .events
        .wait(|line| line["event"] == "session_closed")
        .await;
    assert_eq!(closed["close_cause"], "close_timeout", "{case}");
    assert_eq!(closed["side"], ["viewer", "server"][first], "{case}");
    let bytes = recent_bytes(&running, &closed).await;
    assert_eq!(bytes[first], before.len() as u64, "{case}");
    assert_eq!(bytes[1 - first], reverse.len() as u64, "{case}");
    drop(other);
    for owner in owners {
        bounded(owner)
            .await
            .unwrap_or_else(|error| panic!("{case}: owner: {error}"));
    }
    running.assert_empty();
    running.finish().await;
    crate::fv::hit("038 038/B1");
}

/// Real TCP, WS and WSS adapters, each ending first once. The eight sessions
/// wait for E side by side.
#[tokio::test]
async fn fv_duplex_wire_second_end_is_awaited_until_e() {
    use Transport::{Tcp, Ws, Wss};
    let rounds = if crate::fv::extended() { 4 } else { 1 };
    for round in 0..rounds {
        let run = |viewer: Transport, server: Transport, first: usize, seed: u64| {
            Box::pin(second_end_never_comes(
                [viewer, server],
                first,
                0x0382 + round * 8 + seed,
            ))
        };
        tokio::join!(
            run(Tcp, Tcp, 0, 0),
            run(Tcp, Tcp, 1, 1),
            run(Ws, Tcp, 0, 2),
            run(Ws, Tcp, 1, 3),
            run(Wss, Tcp, 0, 4),
            run(Wss, Tcp, 1, 5),
            run(Ws, Ws, 0, 6),
            run(Ws, Ws, 1, 7),
        );
    }
}

/// Both endpoints are WebSocket. Whichever closes first gets no later data,
/// the peer gets everything sent before the Close and then Close 1000, and the
/// closer's code is echoed back.
#[tokio::test]
async fn fv_duplex_wire_first_close_between_two_websockets() {
    let mut rng = Rng(0x0731);
    let cases = if crate::fv::extended() { 64 } else { 8 };
    for case in 0..cases {
        let server_closes = case % 2 == 0;
        let code = if case % 4 < 2 { 1000 } else { 3001 };
        let running = Running::start(false, Settings::default()).await;
        let (mut server, server_task) = websocket_endpoint(&running, EntryPoint::WsServer);
        let (mut viewer, viewer_task) = websocket_endpoint(&running, EntryPoint::WsViewer);
        server.binary(&request("ID:73")).await;
        running
            .events
            .wait(|line| line["event"] == "waiting_registered")
            .await;
        viewer.binary(&request("ID:73")).await;
        let greeting = viewer.frame().await;
        assert_eq!(greeting.payload, VIEWER_GREETING);
        running
            .events
            .wait(|line| line["event"] == "session_started")
            .await;
        let (mut closer, mut peer) = if server_closes {
            (server, viewer)
        } else {
            (viewer, server)
        };
        let early = {
            let len = rng.below(2_000);
            rng.bytes(len)
        };
        if !early.is_empty() {
            peer.binary(&early).await;
            assert_eq!(receive_ws(&mut closer, early.len()).await, early);
        }
        let before = {
            let len = 1 + rng.below(20_000);
            rng.bytes(len)
        };
        send_fragmented(&mut closer, &before, &mut rng).await;
        closer.close(Some(code)).await;
        assert_eq!(
            receive_ws(&mut peer, before.len()).await,
            before,
            "case {case}"
        );
        let relayed = payload_frame(&mut peer).await;
        assert_eq!(relayed.opcode, 8, "case {case}: Close follows the data");
        assert_eq!(relayed.payload, 1000_u16.to_be_bytes());
        // The peer may still send until it answers; none of it may arrive.
        let late = {
            let len = 1 + rng.below(2_000);
            rng.bytes(len)
        };
        peer.binary(&late).await;
        let answer = payload_frame(&mut closer).await;
        assert_eq!(
            answer.opcode, 8,
            "case {case}: data after the closer's Close"
        );
        assert_eq!(answer.payload, u16::to_be_bytes(code), "case {case}");
        peer.close(Some(1000)).await;
        let closed = running
            .events
            .wait(|line| line["event"] == "session_closed")
            .await;
        assert_eq!(closed["close_cause"], "peer_eof", "case {case}");
        let bytes = recent_bytes(&running, &closed).await;
        let (from_closer, to_closer) = if server_closes {
            (bytes[1], bytes[0])
        } else {
            (bytes[0], bytes[1])
        };
        assert_eq!(from_closer, before.len() as u64, "case {case}");
        assert_eq!(to_closer, early.len() as u64, "case {case}");
        drop(closer);
        drop(peer);
        for task in [server_task, viewer_task] {
            bounded(task)
                .await
                .unwrap_or_else(|error| panic!("owner: {error}"));
        }
        running.finish().await;
        crate::fv::hit("073 100");
        if server_closes {
            crate::fv::hit("073/B1");
        }
    }
}
