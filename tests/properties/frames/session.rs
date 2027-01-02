// attach: crates/adapters/tests/websocket_scenarios.rs
//! The real relay service over real TCP, WS and WSS adapters: what the adapter
//! and the session buffer hold together stays within B (FV-035, FV-071) and a
//! silent WebSocket peer is reclaimed with its counterpart and registration
//! (FV-078).

use tokio::io::{ReadHalf, WriteHalf};
use vnc_relay_adapters::net::TcpRelayStream;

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

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(len + 8);
        while bytes.len() < len {
            bytes.extend(self.next().to_le_bytes());
        }
        bytes.truncate(len);
        bytes
    }
}

const TRANSPORTS: [Transport; 3] = [Transport::Tcp, Transport::Ws, Transport::Wss];

/// M of the observed WebSocket endpoints, far above every B used here.
const LARGE_M: usize = 1 << 20;

/// What one connection may hold besides B: sockets, TLS and task state
/// (operations.md section 6).
const CONNECTION_ALLOWANCE: usize = 64 * 1024;

/// Finds the data payload in one direction of a WebSocket byte stream,
/// whatever pieces it arrives in.
#[derive(Default)]
struct Frames {
    header: Vec<u8>,
    rest: usize,
    data: bool,
}

impl Frames {
    fn feed(&mut self, mut bytes: &[u8], mut payload: impl FnMut(&[u8])) {
        while let Some(&first) = bytes.first() {
            if self.rest > 0 {
                let (part, tail) = bytes.split_at(self.rest.min(bytes.len()));
                if self.data {
                    payload(part);
                }
                self.rest -= part.len();
                bytes = tail;
                continue;
            }
            self.header.push(first);
            bytes = &bytes[1..];
            if let Some(len) = payload_len(&self.header) {
                self.rest = len;
                self.data = self.header[0] & 8 == 0;
                self.header.clear();
            }
        }
    }
}

/// The payload length once `header` is complete (RFC 6455 section 5.2).
fn payload_len(header: &[u8]) -> Option<usize> {
    let second = *header.get(1)?;
    let extended = match second & 0x7f {
        126 => 2,
        127 => 8,
        _ => 0,
    };
    let mask = if second & 0x80 == 0 { 0 } else { 4 };
    if header.len() < 2 + extended + mask {
        return None;
    }
    Some(if extended == 0 {
        usize::from(second & 0x7f)
    } else {
        header[2..2 + extended]
            .iter()
            .fold(0, |len, &byte| (len << 8) | usize::from(byte))
    })
}

/// Stream bytes at both transports of one session, updated on every poll.
/// Index 0 is the viewer and 1 the server.
///
/// The counters sit directly below the adapters, so `taken - accepted` covers
/// the adapter and the session buffer together, including payload read ahead
/// with a header. Frame headers and control frames are fixed-size protocol
/// state outside B (websocket-stream.md section 3.2). Kernel socket buffers and
/// the TLS library lie below the counters.
struct Flow {
    counting: bool,
    taken: [usize; 2],
    accepted: [usize; 2],
    /// The most the relay held of each endpoint's data.
    peak: [usize; 2],
    readable: [bool; 2],
    /// Wire bytes each endpoint still accepts.
    allowance: [usize; 2],
    /// A write found no allowance since the last change.
    blocked: [bool; 2],
    readers: [Option<Waker>; 2],
    writers: [Option<Waker>; 2],
}

impl Flow {
    fn held(&self, source: usize) -> usize {
        self.taken[source].saturating_sub(self.accepted[1 - source])
    }
}

struct Observed {
    flow: Mutex<Flow>,
    changed: Notify,
}

impl Observed {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            flow: Mutex::new(Flow {
                counting: false,
                taken: [0; 2],
                accepted: [0; 2],
                peak: [0; 2],
                readable: [true; 2],
                allowance: [usize::MAX; 2],
                blocked: [false; 2],
                readers: [None, None],
                writers: [None, None],
            }),
            changed: Notify::new(),
        })
    }

    fn change(&self, change: impl FnOnce(&mut Flow)) {
        let wakers = {
            let mut flow = lock(&self.flow);
            change(&mut flow);
            flow.blocked = [false; 2];
            [
                flow.readers[0].take(),
                flow.readers[1].take(),
                flow.writers[0].take(),
                flow.writers[1].take(),
            ]
        };
        for waker in wakers.into_iter().flatten() {
            waker.wake();
        }
    }

    async fn wait(&self, condition: impl Fn(&Flow) -> bool) {
        bounded(async {
            loop {
                let changed = self.changed.notified();
                if condition(&lock(&self.flow)) {
                    return;
                }
                changed.await;
            }
        })
        .await;
    }

    /// Both receivers refuse more while the relay still holds data for them.
    async fn stalled(&self) {
        self.wait(|flow| (0..2).all(|sink| flow.blocked[sink] && flow.held(1 - sink) > 0))
            .await;
    }

    /// Waits until the relay holds data of `source` and takes no more of it.
    async fn quiet(&self, source: usize) {
        bounded(async {
            let mut last = 0;
            let mut unchanged = 0;
            loop {
                tokio::task::yield_now().await;
                let (taken, held) = {
                    let flow = lock(&self.flow);
                    (flow.taken[source], flow.held(source))
                };
                unchanged = if taken == last { unchanged + 1 } else { 0 };
                last = taken;
                if held > 0 && unchanged >= 200 {
                    return;
                }
            }
        })
        .await;
    }
}

/// A transport under a real adapter. It forwards everything to `inner` and
/// only counts, or holds back, what the relay reads and writes.
struct SpyEndpoint<S> {
    inner: S,
    side: usize,
    observed: Arc<Observed>,
    /// Frames the relay reads and writes; `None` for a plain TCP stream.
    frames: Option<[Frames; 2]>,
}

impl<S> SpyEndpoint<S> {
    fn stream_bytes(&mut self, way: usize, bytes: &[u8]) -> usize {
        match &mut self.frames {
            Some(frames) => {
                let mut count = 0;
                frames[way].feed(bytes, |payload| count += payload.len());
                count
            }
            None => bytes.len(),
        }
    }

    fn accept(&self, written: usize, stream_bytes: usize) {
        let mut flow = lock(&self.observed.flow);
        if flow.allowance[self.side] != usize::MAX {
            flow.allowance[self.side] -= written;
        }
        if flow.counting {
            flow.accepted[self.side] += stream_bytes;
        }
        drop(flow);
        self.observed.changed.notify_one();
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for SpyEndpoint<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        {
            let mut flow = lock(&this.observed.flow);
            if !flow.readable[this.side] {
                flow.readers[this.side] = Some(cx.waker().clone());
                return Poll::Pending;
            }
        }
        let start = buf.filled().len();
        let result = Pin::new(&mut this.inner).poll_read(cx, buf);
        let count = this.stream_bytes(0, &buf.filled()[start..]);
        {
            let mut flow = lock(&this.observed.flow);
            if flow.counting {
                flow.taken[this.side] += count;
                flow.peak[this.side] = flow.peak[this.side].max(flow.held(this.side));
            }
        }
        this.observed.changed.notify_one();
        result
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for SpyEndpoint<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let allowed = {
            let mut flow = lock(&this.observed.flow);
            let allowance = flow.allowance[this.side];
            if allowance == 0 {
                flow.blocked[this.side] = true;
                flow.writers[this.side] = Some(cx.waker().clone());
                this.observed.changed.notify_one();
                return Poll::Pending;
            }
            allowance.min(bytes.len())
        };
        let result = Pin::new(&mut this.inner).poll_write(cx, &bytes[..allowed]);
        if let Poll::Ready(Ok(written)) = result {
            let count = this.stream_bytes(1, &bytes[..written]);
            this.accept(written, count);
        }
        result
    }

    /// Header and payload stay one write, as in production, unless the
    /// allowance cuts them.
    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        parts: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let total: usize = parts.iter().map(|part| part.len()).sum();
        let allowance = lock(&this.observed.flow).allowance[this.side];
        if allowance < total {
            let first = parts.iter().find(|part| !part.is_empty());
            return Pin::new(this).poll_write(cx, first.map_or(&[][..], |part| &**part));
        }
        let result = Pin::new(&mut this.inner).poll_write_vectored(cx, parts);
        if let Poll::Ready(Ok(written)) = result {
            let mut rest = written;
            let mut count = 0;
            for part in parts {
                let len = rest.min(part.len());
                count += this.stream_bytes(1, &part[..len]);
                rest -= len;
            }
            this.accept(written, count);
        }
        result
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

impl RelayStream for SpyEndpoint<TcpRelayStream> {
    fn transport(&self) -> Transport {
        self.inner.transport()
    }

    fn pending_write_len(&self) -> usize {
        self.inner.pending_write_len()
    }

    fn poll_close(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        action: RelayCloseAction,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_close(cx, action)
    }
}

type Writer = WriteHalf<Box<dyn Wire>>;
type Reader = ReadHalf<Box<dyn Wire>>;

/// The client's side of one observed endpoint.
struct ObservedClient {
    writer: Writer,
    reader: Reader,
    /// A second handle of the relay's TCP socket, to see what has arrived.
    arrived: Option<std::net::TcpStream>,
}

struct ObservedSession {
    observed: Arc<Observed>,
    transports: [Transport; 2],
    started: Value,
    owners: [JoinHandle<()>; 2],
}

fn masked_frame(opcode: u8, fin: bool, bytes: &[u8]) -> Vec<u8> {
    let mut frame = masked_header(opcode, fin, bytes.len());
    frame.extend(
        bytes
            .iter()
            .enumerate()
            .map(|(i, byte)| byte ^ [0x13, 0x57, 0x9b, 0xdf][i % 4]),
    );
    frame
}

/// Runs one connection through the common service as an entry point does.
fn own_connection<S: RelayStream + 'static>(
    running: &Running,
    stream: S,
    entry_point: EntryPoint,
    buffer: usize,
) -> JoinHandle<()> {
    let now = running.clock.monotonic();
    let addr = SocketAddr::from(([127, 0, 0, 1], 40_000));
    let context = ConnectionContext {
        conn_id: ConnId::next(),
        entry_point,
        peer_ip: PeerIp::from(addr),
        forwarded_ip: None,
        peer_addr: addr,
        accepted_wall: running.clock.wall(),
        accepted_at: now,
        exchange_at: now,
        buffer_bytes: buffer,
        handshake: Duration::from_secs(3),
    };
    let permit = running
        .budget
        .try_acquire(8)
        .unwrap_or_else(|| panic!("admission"));
    let service = Arc::clone(&running.service);
    let runtime = Arc::clone(&running.runtime);
    tokio::spawn(async move {
        let prepared = service
            .handle_connection(stream, context, None, permit, runtime.lifecycle())
            .await
            .unwrap_or_else(|error| panic!("prepared: {error:?}"));
        service
            .dispatch(prepared, &runtime)
            .await
            .unwrap_or_else(|error| panic!("dispatch: {error:?}"));
    })
}

/// Connects one endpoint: TCP over a real socket, WS and WSS over a memory
/// pipe of `pipe` bytes each way, WSS with real TLS on both ends.
async fn connect_observed(
    running: &Running,
    observed: &Arc<Observed>,
    transport: Transport,
    side: usize,
    id: &str,
    buffer: usize,
    pipe: usize,
) -> (ObservedClient, JoinHandle<()>) {
    let entry_point = match (transport, side) {
        (Transport::Tcp, 0) => EntryPoint::TcpViewer,
        (Transport::Tcp, _) => EntryPoint::TcpServer,
        (Transport::Ws, 0) => EntryPoint::WsViewer,
        (Transport::Ws, _) => EntryPoint::WsServer,
        (Transport::Wss, 0) => EntryPoint::WssViewer,
        (Transport::Wss, _) => EntryPoint::WssServer,
    };
    let hello = request(&format!("ID:{id}"));
    let (mut client, owner, arrived): (Box<dyn Wire>, _, _) = if transport == Transport::Tcp {
        let listener = target().await;
        let address = listener
            .local_addr()
            .unwrap_or_else(|error| panic!("observed address: {error}"));
        let (client, accepted) =
            bounded(async { tokio::join!(TcpStream::connect(address), listener.accept()) }).await;
        let client = client.unwrap_or_else(|error| panic!("TCP client: {error}"));
        let (accepted, _) = accepted.unwrap_or_else(|error| panic!("TCP accept: {error}"));
        let socket = accepted
            .into_std()
            .unwrap_or_else(|error| panic!("accepted socket: {error}"));
        let arrived = socket
            .try_clone()
            .unwrap_or_else(|error| panic!("second handle: {error}"));
        arrived
            .set_nonblocking(true)
            .unwrap_or_else(|error| panic!("nonblocking handle: {error}"));
        let socket = TcpStream::from_std(socket)
            .unwrap_or_else(|error| panic!("registered socket: {error}"));
        let inner = TcpRelayStream::with_keepalive(socket, &KEEPALIVE)
            .unwrap_or_else(|error| panic!("TCP keepalive: {error}"));
        let stream = SpyEndpoint {
            inner,
            side,
            observed: Arc::clone(observed),
            frames: None,
        };
        let owner = own_connection(running, stream, entry_point, buffer);
        (Box::new(client), owner, Some(arrived))
    } else {
        let (client, relay) = tokio::io::duplex(pipe);
        let (client, relay): (Box<dyn Wire>, Box<dyn Wire>) = if transport == Transport::Wss {
            let name = ServerName::try_from("localhost")
                .unwrap_or_else(|error| panic!("TLS name: {error}"));
            let (client, relay) = bounded(async {
                tokio::join!(connector().connect(name, client), acceptor().accept(relay))
            })
            .await;
            (
                Box::new(client.unwrap_or_else(|error| panic!("client TLS: {error}"))),
                Box::new(relay.unwrap_or_else(|error| panic!("relay TLS: {error}"))),
            )
        } else {
            (Box::new(client), Box::new(relay))
        };
        let wire = SpyEndpoint {
            inner: relay,
            side,
            observed: Arc::clone(observed),
            frames: Some([Frames::default(), Frames::default()]),
        };
        let stream = WsRelayStream::new(wire, Vec::new(), LARGE_M, buffer, transport, KEEPALIVE);
        let owner = own_connection(running, stream, entry_point, buffer);
        (client, owner, None)
    };
    let hello = if transport == Transport::Tcp {
        hello.to_vec()
    } else {
        masked_frame(2, true, &hello)
    };
    bounded(async {
        client.write_all(&hello).await?;
        client.flush().await
    })
    .await
    .unwrap_or_else(|error| panic!("initial request: {error}"));
    let (reader, writer) = tokio::io::split(client);
    let client = ObservedClient {
        writer,
        reader,
        arrived,
    };
    (client, owner)
}

/// One active Mode II session whose counters start at zero.
async fn observed_session(
    running: &Running,
    transports: [Transport; 2],
    id: &str,
    buffers: [usize; 2],
    pipes: [usize; 2],
) -> (ObservedSession, [ObservedClient; 2]) {
    let observed = Observed::new();
    let first = lock(&running.events.lines).len();
    let (viewer, viewer_owner) = connect_observed(
        running,
        &observed,
        transports[0],
        0,
        id,
        buffers[0],
        pipes[0],
    )
    .await;
    let (server, server_owner) = connect_observed(
        running,
        &observed,
        transports[1],
        1,
        id,
        buffers[1],
        pipes[1],
    )
    .await;
    let started = running
        .events
        .wait(|line| {
            line["event"] == "session_started"
                && lock(&running.events.lines)[first..]
                    .iter()
                    .any(|new| new == line)
        })
        .await;
    observed.change(|flow| flow.counting = true);
    let session = ObservedSession {
        observed,
        transports,
        started,
        owners: [viewer_owner, server_owner],
    };
    (session, [viewer, server])
}

/// Three frames of at least `frame` bytes in one to three messages, with a
/// full-size Ping after some of them. TCP sends the same bytes unframed.
fn payload_and_wire(rng: &mut Rng, transport: Transport, frame: usize) -> (Vec<u8>, Vec<u8>) {
    let mut payload = Vec::new();
    let mut wire = Vec::new();
    let mut starts = true;
    for index in 0..3 {
        let len = frame + rng.below(frame * 2 / 3);
        let bytes = rng.bytes(len);
        let fin = index == 2 || rng.below(2) == 0;
        if transport == Transport::Tcp {
            wire.extend_from_slice(&bytes);
        } else {
            wire.extend(masked_frame(if starts { 2 } else { 0 }, fin, &bytes));
            if rng.below(2) == 0 {
                wire.extend(masked_frame(9, true, &[0x5a; 125]));
            }
        }
        starts = fin;
        payload.extend(bytes);
    }
    (payload, wire)
}

/// Sends in the background: a stalled relay must be able to stop the client.
fn send(mut writer: Writer, wire: Vec<u8>) -> JoinHandle<Writer> {
    tokio::spawn(async move {
        writer
            .write_all(&wire)
            .await
            .unwrap_or_else(|error| panic!("client sends: {error}"));
        writer
            .flush()
            .await
            .unwrap_or_else(|error| panic!("client flushes: {error}"));
        writer
    })
}

/// Every stream byte the client gets until its transport ends.
fn receive(mut reader: Reader, transport: Transport) -> JoinHandle<Vec<u8>> {
    tokio::spawn(async move {
        let mut frames = Frames::default();
        let mut stream = Vec::new();
        let mut bytes = vec![0; 16 * 1024];
        loop {
            match reader.read(&mut bytes).await {
                Ok(0) => return stream,
                Ok(count) if transport == Transport::Tcp => {
                    stream.extend_from_slice(&bytes[..count]);
                }
                Ok(count) => frames.feed(&bytes[..count], |payload| {
                    stream.extend_from_slice(payload);
                }),
                // The relay may drop a finished transport without more ado.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionReset | io::ErrorKind::UnexpectedEof
                    ) =>
                {
                    return stream;
                }
                Err(error) => panic!("client reads: {error}"),
            }
        }
    })
}

impl ObservedSession {
    /// Waits for the last byte, closes both ends normally and compares what
    /// each client got, and what the relay counted, with what was sent.
    async fn finish(
        self,
        running: &Running,
        senders: [JoinHandle<Writer>; 2],
        readers: [JoinHandle<Vec<u8>>; 2],
        sent: [Vec<u8>; 2],
        case: &str,
    ) {
        self.observed
            .wait(|flow| (0..2).all(|source| flow.accepted[1 - source] >= sent[source].len()))
            .await;
        let mut writers = Vec::new();
        for (sender, transport) in senders.into_iter().zip(self.transports) {
            let mut writer = bounded(sender)
                .await
                .unwrap_or_else(|error| panic!("{case}: sender: {error}"));
            bounded(async {
                if transport == Transport::Tcp {
                    return writer.shutdown().await;
                }
                let close = masked_frame(8, true, &1000_u16.to_be_bytes());
                writer.write_all(&close).await?;
                writer.flush().await
            })
            .await
            .unwrap_or_else(|error| panic!("{case}: client closes: {error}"));
            writers.push(writer);
        }
        for owner in self.owners {
            bounded(owner)
                .await
                .unwrap_or_else(|error| panic!("{case}: owner: {error}"));
        }
        let mut got = Vec::new();
        for reader in readers {
            got.push(
                bounded(reader)
                    .await
                    .unwrap_or_else(|error| panic!("{case}: reader: {error}")),
            );
        }
        assert!(got[1] == sent[0], "{case}: viewer data changed on its way");
        assert!(got[0].starts_with(VIEWER_GREETING), "{case}");
        assert!(
            got[0][VIEWER_GREETING.len()..] == sent[1],
            "{case}: server data changed on its way"
        );
        let closed = running
            .events
            .wait(|line| {
                line["event"] == "session_closed"
                    && line["session_id"] == self.started["session_id"]
            })
            .await;
        assert_eq!(closed["close_cause"], "peer_eof", "{case}");
        assert_eq!(closed["bytes_viewer_to_target"], sent[0].len(), "{case}");
        assert_eq!(closed["bytes_target_to_viewer"], sent[1].len(), "{case}");
        running.assert_empty();
    }
}

/// Every pairing of TCP, WS and WSS with both receivers slow at once. Each
/// direction fills B, stalls inside a message, resumes in steps and never
/// holds more than the B of the connection its data came from.
#[tokio::test]
async fn fv_frames_session_holds_at_most_b_per_direction() {
    let mut rng = Rng(0x7100);
    let running = Running::start(false).await;
    let rounds = if crate::fv::extended() { 8 } else { 2 };
    for case in 0..9 * rounds {
        let transports = [TRANSPORTS[case % 3], TRANSPORTS[case / 3 % 3]];
        let buffers = transports.map(|transport| match transport {
            // Small enough to arrive whole in any default socket buffer.
            Transport::Tcp => [B, 20_000][rng.below(2)],
            Transport::Ws => [B, 20_000, 65_536][rng.below(3)],
            // One read returns at most one 16 KiB TLS record.
            Transport::Wss => B,
        });
        let case = format!("case {case} {transports:?} B={buffers:?}");
        let (session, clients) = observed_session(
            &running,
            transports,
            &format!("71{:05}", rng.below(100_000)),
            buffers,
            [4 << 20; 2],
        )
        .await;
        let observed = Arc::clone(&session.observed);
        // The first stop lies inside the first B of each receiver's data.
        let stops = [rng.below(buffers[1]), rng.below(buffers[0])];
        observed.change(|flow| {
            flow.readable = [false; 2];
            flow.allowance = stops;
        });
        let (viewer_data, viewer_wire) = payload_and_wire(&mut rng, transports[0], buffers[0] * 3);
        let (server_data, server_wire) = payload_and_wire(&mut rng, transports[1], buffers[1] * 3);
        let sent = [viewer_data, server_data];
        let [viewer, server] = clients;
        let readers = [
            receive(viewer.reader, transports[0]),
            receive(server.reader, transports[1]),
        ];
        let senders = [
            send(viewer.writer, viewer_wire),
            send(server.writer, server_wire),
        ];
        // Both transports can give a full B before the relay may read.
        for (source, arrived) in [viewer.arrived, server.arrived].into_iter().enumerate() {
            let mut bytes = vec![0; buffers[source]];
            bounded(async {
                loop {
                    let ready = match &arrived {
                        Some(socket) => socket
                            .peek(&mut bytes)
                            .is_ok_and(|count| count == buffers[source]),
                        None => senders[source].is_finished(),
                    };
                    if ready {
                        return;
                    }
                    time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await;
        }
        observed.change(|flow| flow.readable = [true; 2]);
        for step in 0..4 {
            if step > 0 {
                let more = [1 + rng.below(buffers[1] * 2), 1 + rng.below(buffers[0] * 2)];
                observed.change(|flow| flow.allowance = more);
            }
            observed.stalled().await;
            let (taken, accepted, peak) = {
                let flow = lock(&observed.flow);
                (flow.taken, flow.accepted, flow.peak)
            };
            for source in 0..2 {
                assert!(
                    peak[source] <= buffers[source],
                    "{case} step {step}: held {} bytes of endpoint {source}",
                    peak[source]
                );
                assert!(
                    taken[source] < sent[source].len(),
                    "{case} step {step}: endpoint {source} was not held back"
                );
                if step == 0 {
                    assert!(
                        accepted[1 - source] < buffers[source],
                        "{case}: the receiver stops inside the first B"
                    );
                }
            }
        }
        observed.change(|flow| flow.allowance = [usize::MAX; 2]);
        session
            .finish(&running, senders, readers, sent, &case)
            .await;
        // Never above B, and every direction did fill it.
        assert_eq!(lock(&observed.flow).peak, buffers, "{case}");
        crate::fv::hit(
            if transports.iter().any(|transport| transport.is_websocket()) {
                "035 035/B1 071 071/B1"
            } else {
                "035 035/B1"
            },
        );
    }
    running.finish().await;
}

/// A WebSocket client that stops reading, with no gate in between: the TLS
/// library fills up as well, the sender is stopped, and the other direction
/// keeps flowing. TLS buffers are not part of B but must stay within the
/// per-connection allowance.
#[tokio::test]
async fn fv_frames_session_unread_websocket_receiver_stops_the_sender() {
    let mut rng = Rng(0x7101);
    let running = Running::start(false).await;
    let rounds = if crate::fv::extended() { 5 } else { 1 };
    for case in 0..12 * rounds {
        let sink = case % 2;
        let source = 1 - sink;
        let mut transports = [TRANSPORTS[1 + case / 2 % 2]; 2];
        transports[source] = TRANSPORTS[case / 4 % 3];
        let buffers = [0; 2].map(|_| [B, 20_000, 65_536][rng.below(3)]);
        let mut pipes = [128 * 1024; 2];
        pipes[sink] = 2_048 + rng.below(8_192);
        let case = format!("case {case} {transports:?} unread={sink} B={buffers:?}");
        let (session, clients) = observed_session(
            &running,
            transports,
            &format!("72{:05}", rng.below(100_000)),
            buffers,
            pipes,
        )
        .await;
        let observed = Arc::clone(&session.observed);
        let (data, wire) = payload_and_wire(&mut rng, transports[source], 200_000);
        let reverse = {
            let len = 1 + rng.below(4_000);
            rng.bytes(len)
        };
        let [viewer, server] = clients;
        let (from, unread) = if sink == 1 {
            (viewer, server)
        } else {
            (server, viewer)
        };
        drop(from.arrived);
        let reader = receive(from.reader, transports[source]);
        let sender = send(from.writer, wire);
        let other_sender = send(unread.writer, masked_frame(2, true, &reverse));
        observed
            .wait(|flow| flow.accepted[source] >= reverse.len())
            .await;
        observed.quiet(source).await;
        // Room for a hidden queue to show itself.
        time::sleep(Duration::from_millis(20)).await;
        let (taken, peak) = {
            let flow = lock(&observed.flow);
            (flow.taken[source], flow.peak)
        };
        for side in 0..2 {
            assert!(
                peak[side] <= buffers[side],
                "{case}: held {} bytes of endpoint {side}",
                peak[side]
            );
        }
        let tls = if transports[sink] == Transport::Wss {
            CONNECTION_ALLOWANCE
        } else {
            0
        };
        assert!(
            taken <= buffers[source] + tls + pipes[sink],
            "{case}: took {taken} bytes for a client that reads nothing"
        );
        if transports[source].is_websocket() {
            assert!(!sender.is_finished(), "{case}: the sender was not stopped");
        }
        let other_reader = receive(unread.reader, transports[sink]);
        let (senders, readers, sent) = if source == 0 {
            (
                [sender, other_sender],
                [reader, other_reader],
                [data, reverse],
            )
        } else {
            (
                [other_sender, sender],
                [other_reader, reader],
                [reverse, data],
            )
        };
        session
            .finish(&running, senders, readers, sent, &case)
            .await;
        let peak = lock(&observed.flow).peak;
        assert!(
            peak[0] <= buffers[0] && peak[1] <= buffers[1],
            "{case}: {peak:?} held while resuming"
        );
        crate::fv::hit(if transports[source].is_websocket() {
            "035 071 071/B1"
        } else {
            "035 071"
        });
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

#[tokio::test]
async fn fv_frames_session_reclaims_a_silent_peer() {
    let keepalive = KeepaliveSettings {
        ws_ping: Duration::from_millis(200),
        ws_pong_timeout: Duration::from_millis(1000),
        ..KEEPALIVE
    };
    // Independent listeners: exercise the same idle intervals on both wires.
    tokio::join!(
        silent_cases(Transport::Ws, keepalive),
        silent_cases(Transport::Wss, keepalive)
    );
}

async fn silent_cases(silent_transport: Transport, keepalive: KeepaliveSettings) {
    let mut rng = Rng(0x7801);
    for silent_server in [false, true] {
        for state in [
            Silent::Waiting,
            Silent::Active(Transport::Tcp),
            Silent::Active(Transport::Ws),
            Silent::Active(Transport::Wss),
            Silent::Backlog,
        ] {
            if matches!(state, Silent::Backlog) && silent_server && !crate::fv::extended() {
                continue;
            }
            let case = format!("{silent_transport:?} server={silent_server} {state:?}");
            let running = Running::start_with_keepalive(false, keepalive, LIMIT).await;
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
                            if time::timeout(
                                Duration::from_millis(100),
                                silent.wire.write_all(&data),
                            )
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
                                Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {
                                    break;
                                }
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
}
