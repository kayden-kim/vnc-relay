//! Exhaustive bounded exploration of one active Mode II session.
//!
//! Every ordered sequence of environment actions up to [`DEPTH`] runs against
//! the unmodified `RelayService`, `RelayRuntime` and `WsRelayStream`. Only the
//! sockets and the clock are scripted, so a failing sequence is a real schedule
//! of the product code. The futures are polled by hand: a poll happens only
//! after the waker the product registered has fired, as with a real reactor.
//!
//! `VNC_RELAY_STATE_SPACE_DEPTH` raises the bound for a longer local run.

use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, SystemTime};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::Instant;
use vnc_relay_adapters::config_file;
use vnc_relay_adapters::crypto::{RelayIdKey, SessionIdKey};
use vnc_relay_adapters::websocket_stream::WsRelayStream;
use vnc_relay_application::events::Event;
use vnc_relay_application::metrics::Metrics;
use vnc_relay_application::ports::{
    Clock, EventSink, RelayCloseAction, RelaySessionControl, RelayStream, TargetError,
    TargetGateway,
};
use vnc_relay_application::relay::{
    ConnectionContext, RelayRuntime, RelayRuntimeConfig, RelayService,
};
use vnc_relay_application::reload::ports::RuntimeSettingsSource;
use vnc_relay_application::reload::snapshot::{self, ReloadSnapshot};
use vnc_relay_application::reload::{ConfigCandidate, ConfigPresence};
use vnc_relay_application::settings::KeepaliveSettings;
use vnc_relay_domain::account::Name;
use vnc_relay_domain::budget::ConnectionBudget;
use vnc_relay_domain::conn_id::ConnId;
use vnc_relay_domain::entry_point::EntryPoint;
use vnc_relay_domain::handshake::{HANDSHAKE_REQUEST_LEN, Policy, VIEWER_GREETING};
use vnc_relay_domain::peer_ip::PeerIp;
use vnc_relay_domain::session::{CloseCause, Side, State, Transport};

/// Longest action sequence the regular test run explores.
const DEPTH: usize = 3;
const E: Duration = Duration::from_secs(10);
const GRACE: Duration = Duration::from_secs(30);
const BUFFER: usize = 16_384;
const MESSAGE: usize = 65_536;
/// Longer than any explored schedule, so only actions can end a session.
const KEEPALIVE: KeepaliveSettings = KeepaliveSettings {
    tcp_idle: Duration::from_secs(60),
    tcp_interval: Duration::from_secs(10),
    tcp_probes: 6,
    ws_ping: Duration::from_secs(300),
    ws_pong_timeout: Duration::from_secs(300),
};
/// Polls that one settled environment may need. Reaching it is a livelock.
const POLL_BOUND: usize = 200;
const CHUNK: usize = 5;
/// Accepts a frame header and one payload byte, then blocks.
const CHOKED: usize = 3;
const VIEWER: usize = 0;
const SERVER: usize = 1;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---------------------------------------------------------------- scripted IO

#[derive(Default)]
struct Socket {
    input: VecDeque<u8>,
    eof: bool,
    reset: bool,
    /// Remaining bytes the peer accepts; `None` never blocks.
    credit: Option<usize>,
    output: Vec<u8>,
    shutdown: bool,
    dropped: bool,
    reader: Option<Waker>,
    writer: Option<Waker>,
}

impl Socket {
    fn wake_reader(&mut self) {
        if let Some(waker) = self.reader.take() {
            waker.wake();
        }
    }

    fn wake_writer(&mut self) {
        if let Some(waker) = self.writer.take() {
            waker.wake();
        }
    }
}

struct ScriptedIo(Arc<Mutex<Socket>>);

impl Drop for ScriptedIo {
    fn drop(&mut self) {
        lock(&self.0).dropped = true;
    }
}

impl AsyncRead for ScriptedIo {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let mut socket = lock(&self.0);
        if socket.reset {
            return Poll::Ready(Err(io::ErrorKind::ConnectionReset.into()));
        }
        if socket.input.is_empty() && !socket.eof {
            socket.reader = Some(cx.waker().clone());
            return Poll::Pending;
        }
        let count = socket.input.len().min(buffer.remaining());
        for byte in socket.input.drain(..count) {
            buffer.put_slice(&[byte]);
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for ScriptedIo {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let mut socket = lock(&self.0);
        if socket.reset {
            return Poll::Ready(Err(io::ErrorKind::ConnectionReset.into()));
        }
        assert!(!socket.shutdown, "write after shutdown");
        let count = bytes.len().min(socket.credit.unwrap_or(usize::MAX));
        if count == 0 && !bytes.is_empty() {
            socket.writer = Some(cx.waker().clone());
            return Poll::Pending;
        }
        if let Some(credit) = &mut socket.credit {
            *credit -= count;
        }
        socket.output.extend_from_slice(&bytes[..count]);
        Poll::Ready(Ok(count))
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let mut socket = lock(&self.0);
        if socket.reset {
            return Poll::Ready(Err(io::ErrorKind::NotConnected.into()));
        }
        socket.shutdown = true;
        Poll::Ready(Ok(()))
    }
}

/// Mirrors `TcpRelayStream`, whose socket type cannot be scripted.
struct ScriptedTcp(ScriptedIo);

impl AsyncRead for ScriptedTcp {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buffer)
    }
}

impl AsyncWrite for ScriptedTcp {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

impl RelayStream for ScriptedTcp {
    fn transport(&self) -> Transport {
        Transport::Tcp
    }

    fn pending_write_len(&self) -> usize {
        0
    }

    fn poll_close(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        _action: RelayCloseAction,
    ) -> Poll<io::Result<()>> {
        self.poll_shutdown(cx)
    }
}

struct NoTargets;

impl TargetGateway for NoTargets {
    type Stream = ScriptedTcp;

    async fn resolve(&self, _name: &str) -> Result<Vec<IpAddr>, TargetError> {
        unreachable!("the explorer registers Mode II only")
    }

    async fn connect(&self, _address: SocketAddr) -> Result<Self::Stream, TargetError> {
        unreachable!("the explorer registers Mode II only")
    }
}

// ------------------------------------------------------------ clock and events

struct PausedClock(Instant);

impl Clock for PausedClock {
    fn monotonic(&self) -> Duration {
        self.0.elapsed()
    }

    fn wall(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000) + self.0.elapsed()
    }
}

#[derive(Default)]
struct Events(Mutex<Recorded>);

#[derive(Default)]
struct Recorded {
    started: u32,
    closed: Vec<Closed>,
}

#[derive(Clone, Copy)]
struct Closed {
    cause: CloseCause,
    side: Option<Side>,
    bytes: [u64; 2],
}

impl EventSink for Events {
    fn record(&self, event: &Event) {
        let mut recorded = lock(&self.0);
        match event {
            Event::SessionStarted { .. } => recorded.started += 1,
            Event::SessionClosed {
                close_cause,
                side,
                bytes_viewer_to_target,
                bytes_target_to_viewer,
                ..
            } => recorded.closed.push(Closed {
                cause: *close_cause,
                side: *side,
                bytes: [*bytes_viewer_to_target, *bytes_target_to_viewer],
            }),
            _ => {}
        }
    }
}

struct Flag(AtomicBool);

impl Wake for Flag {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Relaxed);
    }
}

type Task = Pin<Box<dyn Future<Output = ()> + Send>>;

struct Driven {
    future: Option<Task>,
    woken: Arc<Flag>,
    waker: Waker,
}

impl Driven {
    fn new(future: Task) -> Self {
        let woken = Arc::new(Flag(AtomicBool::new(true)));
        Self {
            future: Some(future),
            waker: Waker::from(Arc::clone(&woken)),
            woken,
        }
    }

    fn poll(&mut self) {
        if let Some(future) = &mut self.future
            && future
                .as_mut()
                .poll(&mut Context::from_waker(&self.waker))
                .is_ready()
        {
            self.future = None;
        }
    }
}

// --------------------------------------------------------------------- actions

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    /// Five payload bytes arrive from this side.
    Data(usize),
    /// A WebSocket Close, or a TCP EOF, arrives from this side.
    End(usize),
    /// Both directions of this socket fail.
    Reset(usize),
    /// A text frame arrives from this WebSocket side.
    Text(usize),
    /// A Ping arrives from this WebSocket side.
    Ping(usize),
    /// This side stops reading after a few more bytes.
    Choke(usize),
    /// This side reads again.
    Release(usize),
    Admin,
    /// First shutdown request starts G, the second forces.
    Shutdown,
    /// E elapses.
    Tick,
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, side) = match self {
            Self::Data(side) => ("Data", Some(side)),
            Self::End(side) => ("End", Some(side)),
            Self::Reset(side) => ("Reset", Some(side)),
            Self::Text(side) => ("Text", Some(side)),
            Self::Ping(side) => ("Ping", Some(side)),
            Self::Choke(side) => ("Choke", Some(side)),
            Self::Release(side) => ("Release", Some(side)),
            Self::Admin => ("Admin", None),
            Self::Shutdown => ("Shutdown", None),
            Self::Tick => ("Tick", None),
        };
        match side {
            Some(&VIEWER) => write!(f, "{name}(viewer)"),
            Some(_) => write!(f, "{name}(server)"),
            None => f.write_str(name),
        }
    }
}

const ACTIONS: [Action; 17] = [
    Action::Data(VIEWER),
    Action::Data(SERVER),
    Action::End(VIEWER),
    Action::End(SERVER),
    Action::Reset(VIEWER),
    Action::Reset(SERVER),
    Action::Text(VIEWER),
    Action::Text(SERVER),
    Action::Ping(VIEWER),
    Action::Ping(SERVER),
    Action::Choke(VIEWER),
    Action::Choke(SERVER),
    Action::Release(VIEWER),
    Action::Release(SERVER),
    Action::Admin,
    Action::Shutdown,
    Action::Tick,
];

fn masked(opcode: u8, payload: &[u8]) -> Vec<u8> {
    const MASK: [u8; 4] = [0x11, 0x22, 0x33, 0x44];
    assert!(payload.len() < 65_536);
    let mut frame = vec![0x80 | opcode];
    if payload.len() < 126 {
        frame.push(0x80 | payload.len() as u8);
    } else {
        frame.push(0x80 | 126);
        frame.extend((payload.len() as u16).to_be_bytes());
    }
    frame.extend(MASK);
    frame.extend(payload.iter().zip(MASK.iter().cycle()).map(|(b, m)| b ^ m));
    frame
}

/// Server-to-client wire content after the last whole frame.
#[derive(Default)]
struct Parsed {
    payload: Vec<u8>,
    close: Option<u16>,
    /// A frame header or payload that never finished.
    partial: bool,
}

/// Parses whole frames strictly; anything after a Close is a violation.
fn parse_frames(mut bytes: &[u8]) -> Result<Parsed, String> {
    let mut parsed = Parsed::default();
    while !bytes.is_empty() {
        if parsed.close.is_some() {
            return Err("bytes after Close".into());
        }
        if bytes.len() < 2 {
            parsed.partial = true;
            break;
        }
        let (length, header) = match bytes[1] {
            126 if bytes.len() < 4 => {
                parsed.partial = true;
                break;
            }
            126 => (usize::from(u16::from_be_bytes([bytes[2], bytes[3]])), 4),
            length if length < 126 => (usize::from(length), 2),
            other => return Err(format!("masked or oversized frame length byte {other:#x}")),
        };
        let available = bytes.len() - header;
        let body = &bytes[header..header + length.min(available)];
        match bytes[0] {
            0x82 => parsed.payload.extend_from_slice(body),
            0x88 if available >= length => {
                parsed.close = Some(u16::from_be_bytes([body[0], body[1]]));
            }
            0x88 => {}
            0x8a if b"ping".starts_with(body) && length == 4 => {}
            other => return Err(format!("unexpected frame byte {other:#x}")),
        }
        if available < length {
            parsed.partial = true;
            break;
        }
        bytes = &bytes[header + length..];
    }
    Ok(parsed)
}

// ----------------------------------------------------------------------- world

struct World {
    transports: [Transport; 2],
    sockets: [Arc<Mutex<Socket>>; 2],
    /// Output length before the session started, for example the greeting.
    prefix: [usize; 2],
    tasks: [Driven; 2],
    service: Arc<RelayService>,
    runtime: Arc<RelayRuntime<NoTargets>>,
    budget: Arc<ConnectionBudget>,
    clock: Arc<dyn Clock>,
    events: Arc<Events>,
    session_id: String,
    sent: [Vec<u8>; 2],
    ended: [bool; 2],
    reset: [bool; 2],
    text: [bool; 2],
    next_byte: u8,
    admin: bool,
    shutdowns: u8,
    /// First instant the session was seen Closing.
    closing_since: Option<Instant>,
    /// Whether each socket could accept no output when the session ended.
    blocked_at_end: Option<[bool; 2]>,
    /// The session ended because E elapsed or shutdown was forced.
    cut_short: bool,
}

const LOCAL: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// The per-connection work of an entry point after accept.
fn connection<S: RelayStream + 'static>(
    stream: S,
    entry_point: EntryPoint,
    service: &Arc<RelayService>,
    runtime: &Arc<RelayRuntime<NoTargets>>,
    budget: &Arc<ConnectionBudget>,
    clock: &Arc<dyn Clock>,
) -> Driven {
    let service = Arc::clone(service);
    let runtime = Arc::clone(runtime);
    let permit = budget
        .try_acquire(2)
        .unwrap_or_else(|| panic!("explorer permit"));
    let now = clock.monotonic();
    let context = ConnectionContext {
        conn_id: ConnId::next(),
        entry_point,
        peer_ip: PeerIp::new(LOCAL),
        forwarded_ip: None,
        peer_addr: SocketAddr::new(LOCAL, 40_000),
        accepted_wall: clock.wall(),
        accepted_at: now,
        exchange_at: now,
        buffer_bytes: BUFFER,
        handshake: E,
    };
    // One test task polls every session. Once they use up its cooperative
    // budget, a ready channel returns Pending and only the scheduler sees the
    // wakeup. In the product each connection has a task of its own.
    Driven::new(Box::pin(tokio::task::unconstrained(async move {
        let lifecycle = runtime.lifecycle();
        // Its result repeats the recorded session_closed event.
        if let Ok(prepared) = service
            .handle_connection(stream, context, None, permit, lifecycle)
            .await
        {
            let _ = service.dispatch(prepared, &runtime).await;
        }
    })))
}

fn is_ws(transport: Transport) -> bool {
    transport != Transport::Tcp
}

fn relay_request() -> Vec<u8> {
    let mut request = vec![0; HANDSHAKE_REQUEST_LEN];
    request[..5].copy_from_slice(b"ID:77");
    request
}

impl World {
    /// Both initial exchanges done and one session active.
    fn new(transports: [Transport; 2]) -> Self {
        let mut world = Self::connect(transports, None);
        let snapshot = world.runtime.snapshot(world.clock.as_ref());
        assert_eq!(snapshot.active.len(), 1, "explorer starts one session");
        world.session_id = snapshot.active[0].session_id.to_string();
        for side in [VIEWER, SERVER] {
            world.prefix[side] = lock(&world.sockets[side]).output.len();
        }
        assert!(world.prefix[VIEWER] >= VIEWER_GREETING.len());
        world
    }

    /// Two connections whose requests are ready. The viewer accepts
    /// `viewer_credit` bytes before it blocks.
    fn connect(transports: [Transport; 2], viewer_credit: Option<usize>) -> Self {
        let mut settings = config_file::parse(
            r#"[admin]
accounts_file = "accounts.toml"
[management]
listen = "127.0.0.1:8443"
[status]
listen = "127.0.0.1:9090"
[mode2]
enabled = true
[relay.tcp_viewer]
enabled = true
listen = "127.0.0.1:5901"
allow = ["127.0.0.1"]
[limits]
buffer_bytes = 16384
[timeouts]
close_secs = 10
[keepalive]
ws_ping_secs = 300
ws_pong_timeout_secs = 300
"#,
            std::path::Path::new("."),
        )
        .unwrap_or_else(|error| panic!("explorer settings: {error:?}"));
        assert_eq!(settings.timeouts.close, E);
        settings.limits.waiting = 2;
        let settings: Arc<dyn RuntimeSettingsSource> =
            Arc::new(snapshot::Cell::new(ReloadSnapshot::<()>::new(
                ConfigCandidate {
                    settings,
                    presence: ConfigPresence::default(),
                },
                None,
                None,
            )));
        let clock: Arc<dyn Clock> = Arc::new(PausedClock(Instant::now()));
        let events = Arc::new(Events::default());
        let budget = ConnectionBudget::new();
        let runtime = Arc::new(RelayRuntime::new(
            NoTargets,
            Arc::new(RelayIdKey::generate().unwrap_or_else(|error| panic!("key: {error:?}"))),
            Arc::new(SessionIdKey::from_bytes(&[7; 32])),
            Arc::clone(&budget),
            ConnectionBudget::new(),
            RelayRuntimeConfig { recent_closed: 1 },
            Arc::clone(&settings),
        ));
        let service = Arc::new(RelayService::new(
            Policy {
                mode1_enabled: false,
                mode2_enabled: true,
            },
            Arc::clone(&settings),
            Arc::clone(&clock),
            events.clone(),
            Arc::new(Metrics::new(clock.as_ref())),
        ));
        let sockets = [
            Arc::new(Mutex::new(Socket::default())),
            Arc::new(Mutex::new(Socket::default())),
        ];
        lock(&sockets[VIEWER]).credit = viewer_credit;
        for (socket, transport) in sockets.iter().zip(transports) {
            let request = relay_request();
            lock(socket).input.extend(if is_ws(transport) {
                masked(2, &request)
            } else {
                request
            });
        }
        let task = |side: usize| {
            let io = ScriptedIo(Arc::clone(&sockets[side]));
            let entry = match (side, is_ws(transports[side])) {
                (VIEWER, false) => EntryPoint::TcpViewer,
                (VIEWER, true) => EntryPoint::WsViewer,
                (_, false) => EntryPoint::TcpServer,
                (_, true) => EntryPoint::WsServer,
            };
            if is_ws(transports[side]) {
                let stream =
                    WsRelayStream::new(io, Vec::new(), MESSAGE, BUFFER, Transport::Ws, KEEPALIVE);
                connection(stream, entry, &service, &runtime, &budget, &clock)
            } else {
                connection(ScriptedTcp(io), entry, &service, &runtime, &budget, &clock)
            }
        };
        let tasks = [task(VIEWER), task(SERVER)];
        let mut world = Self {
            transports,
            sockets,
            prefix: [0; 2],
            tasks,
            service,
            runtime,
            budget,
            clock,
            events,
            session_id: String::new(),
            sent: [Vec::new(), Vec::new()],
            ended: [false; 2],
            reset: [false; 2],
            text: [false; 2],
            next_byte: 0,
            admin: false,
            shutdowns: 0,
            closing_since: None,
            blocked_at_end: None,
            cut_short: false,
        };
        world.drive().unwrap_or_else(|error| panic!("{error}"));
        world
    }

    fn done(&self) -> bool {
        self.tasks.iter().all(|task| task.future.is_none())
    }

    fn progress(&self) -> ([usize; 2], [usize; 2], [bool; 2], bool) {
        let read = |side: usize| lock(&self.sockets[side]).input.len();
        let written = |side: usize| lock(&self.sockets[side]).output.len();
        let shut = |side: usize| lock(&self.sockets[side]).shutdown;
        (
            [read(0), read(1)],
            [written(0), written(1)],
            [shut(0), shut(1)],
            self.done(),
        )
    }

    /// Polls woken tasks until none is woken, then proves no wakeup was lost.
    fn drive(&mut self) -> Result<(), String> {
        let was_done = self.done();
        for _ in 0..POLL_BOUND {
            let mut polled = false;
            for task in &mut self.tasks {
                if task.future.is_some() && task.woken.0.swap(false, Ordering::Relaxed) {
                    task.poll();
                    polled = true;
                }
            }
            if !polled {
                let before = self.progress();
                for task in &mut self.tasks {
                    task.poll();
                }
                if before != self.progress() {
                    return Err("lost wakeup: an unprompted poll made progress".into());
                }
                self.observe(was_done);
                return Ok(());
            }
        }
        Err(format!("livelock: still woken after {POLL_BOUND} polls"))
    }

    fn observe(&mut self, was_done: bool) {
        if self.session_id.is_empty() {
            return;
        }
        if self.done() && !was_done {
            self.blocked_at_end =
                Some([0, 1].map(|side| lock(&self.sockets[side]).credit == Some(0)));
        }
        if self.closing_since.is_none()
            && self
                .runtime
                .snapshot(self.clock.as_ref())
                .active
                .iter()
                .any(|session| session.state == State::Closing)
        {
            self.closing_since = Some(Instant::now());
        }
    }

    /// `false` when the action cannot happen or repeats the current state.
    fn applies(&self, action: Action) -> bool {
        let live = |side: usize| !self.ended[side] && !self.reset[side];
        match action {
            Action::End(side) => live(side),
            Action::Data(side) => live(side) && !self.text[side],
            Action::Reset(side) => !self.reset[side],
            Action::Text(side) | Action::Ping(side) => {
                is_ws(self.transports[side]) && live(side) && !self.text[side]
            }
            Action::Choke(side) => !self.reset[side] && lock(&self.sockets[side]).credit.is_none(),
            Action::Release(side) => {
                !self.reset[side] && lock(&self.sockets[side]).credit.is_some()
            }
            Action::Admin => !self.admin,
            Action::Shutdown => self.shutdowns < 2,
            Action::Tick => true,
        }
    }

    async fn apply(&mut self, action: Action) -> Result<(), String> {
        let was_done = self.done();
        match action {
            Action::Data(side) => {
                let payload: Vec<u8> = (0..CHUNK)
                    .map(|_| {
                        self.next_byte = self.next_byte.wrapping_add(1);
                        self.next_byte
                    })
                    .collect();
                self.sent[side].extend_from_slice(&payload);
                self.feed(side, 2, &payload);
            }
            Action::End(side) => {
                self.ended[side] = true;
                if is_ws(self.transports[side]) {
                    self.feed(side, 8, &1000_u16.to_be_bytes());
                } else {
                    let mut socket = lock(&self.sockets[side]);
                    socket.eof = true;
                    socket.wake_reader();
                }
            }
            Action::Reset(side) => {
                self.reset[side] = true;
                let mut socket = lock(&self.sockets[side]);
                socket.reset = true;
                socket.input.clear();
                socket.wake_reader();
                socket.wake_writer();
            }
            Action::Text(side) => {
                self.text[side] = true;
                self.feed(side, 1, b"text");
            }
            Action::Ping(side) => self.feed(side, 9, b"ping"),
            Action::Choke(side) => lock(&self.sockets[side]).credit = Some(CHOKED),
            Action::Release(side) => {
                let mut socket = lock(&self.sockets[side]);
                socket.credit = None;
                socket.wake_writer();
            }
            Action::Admin => {
                self.admin = true;
                let account =
                    Name::parse("admin").unwrap_or_else(|error| panic!("account: {error:?}"));
                // The receipt is awaited by the management adapter, not needed here.
                let _ = self.runtime.request_terminate(
                    &self.session_id,
                    account,
                    PeerIp::new(LOCAL),
                    self.clock.as_ref(),
                    self.events.as_ref(),
                );
            }
            Action::Shutdown => {
                self.shutdowns += 1;
                self.service.request_shutdown(&self.runtime, GRACE);
            }
            Action::Tick => tokio::time::advance(E).await,
        }
        self.drive()?;
        if self.done() && !was_done && (action == Action::Tick || self.shutdowns == 2) {
            self.cut_short = true;
        }
        self.check(&format!("after {action:?}"))
    }

    fn feed(&self, side: usize, opcode: u8, payload: &[u8]) {
        let bytes = if is_ws(self.transports[side]) {
            masked(opcode, payload)
        } else {
            payload.to_vec()
        };
        let mut socket = lock(&self.sockets[side]);
        socket.input.extend(bytes);
        socket.wake_reader();
    }

    fn received(&self, side: usize) -> Result<Parsed, String> {
        let socket = lock(&self.sockets[side]);
        let bytes = &socket.output[self.prefix[side]..];
        if is_ws(self.transports[side]) {
            parse_frames(bytes)
        } else {
            Ok(Parsed {
                payload: bytes.to_vec(),
                ..Parsed::default()
            })
        }
    }

    /// Invariants of every reachable settled state.
    fn check(&self, when: &str) -> Result<(), String> {
        for side in [VIEWER, SERVER] {
            let received = self
                .received(side)
                .map_err(|error| format!("{when}: broken framing toward side {side}: {error}"))?;
            if !self.sent[1 - side].starts_with(&received.payload) {
                return Err(format!("{when}: side {side} received altered bytes"));
            }
        }
        let recorded = lock(&self.events.0);
        if recorded.started != 1 {
            return Err(format!("{when}: {} start events", recorded.started));
        }
        if recorded.closed.len() != usize::from(self.done()) {
            return Err(format!(
                "{when}: {} close events while done={}",
                recorded.closed.len(),
                self.done()
            ));
        }
        drop(recorded);
        if self.done() {
            return self.check_released(when);
        }
        if self.shutdowns == 2 {
            return Err(format!("{when}: forced shutdown left the session running"));
        }
        if self.closing_since.is_some_and(|since| since.elapsed() >= E) {
            return Err(format!("{when}: session outlived E"));
        }
        let snapshot = self.runtime.snapshot(self.clock.as_ref());
        if snapshot.active.len() != 1 || !snapshot.waiting.is_empty() || self.budget.current() != 2
        {
            return Err(format!("{when}: live session lost a slot"));
        }
        Ok(())
    }

    fn check_released(&self, when: &str) -> Result<(), String> {
        let snapshot = self.runtime.snapshot(self.clock.as_ref());
        if !snapshot.active.is_empty() || !snapshot.waiting.is_empty() || self.budget.current() != 0
        {
            return Err(format!("{when}: finished session kept a slot"));
        }
        let closed = lock(&self.events.0).closed[0];
        for side in [VIEWER, SERVER] {
            if !lock(&self.sockets[side]).dropped {
                return Err(format!("{when}: side {side} socket kept open"));
            }
            let received = self.received(side)?;
            // bytes[0] is viewer to target, so it counts what side 1 received.
            let counted = closed.bytes[1 - side];
            if counted != received.payload.len() as u64 {
                return Err(format!(
                    "{when}: counted {counted} bytes toward side {side}, peer received {}",
                    received.payload.len()
                ));
            }
        }
        Ok(())
    }

    /// A peer that sees FIN closes its own direction as well.
    fn hang_up(&mut self, side: usize) -> Result<(), String> {
        {
            let mut socket = lock(&self.sockets[side]);
            if !socket.shutdown || socket.eof || socket.reset {
                return Ok(());
            }
            socket.eof = true;
            socket.wake_reader();
        }
        self.drive()?;
        self.check(&format!("after side {side} hung up"))
    }

    /// Every peer reads, answers a Close or EOF, and otherwise stays silent.
    /// A session that has a reason to close must then close without E.
    async fn cooperate(&mut self) -> Result<(), String> {
        let started = Instant::now();
        for side in [VIEWER, SERVER] {
            if self.applies(Action::Release(side)) {
                self.apply(Action::Release(side)).await?;
            }
        }
        for round in 0..6 {
            if self.done() {
                break;
            }
            for side in [VIEWER, SERVER] {
                let answered = if is_ws(self.transports[side]) {
                    self.received(side)?.close.is_some()
                } else {
                    lock(&self.sockets[side]).shutdown
                };
                // Nobody closed yet: the viewer leaves normally.
                let leaves = round > 0 && side == VIEWER && self.closing_since.is_none();
                if (answered || leaves) && self.applies(Action::End(side)) {
                    self.apply(Action::End(side)).await?;
                }
                self.hang_up(side)?;
            }
        }
        if !self.done() {
            return Err("cooperative peers still had to wait for E".into());
        }
        assert_eq!(started.elapsed(), Duration::ZERO);
        self.check_close_codes()
    }

    /// Contract websocket-relay-v2 §1.6: which Close each live peer must see.
    fn check_close_codes(&self) -> Result<(), String> {
        let closed = lock(&self.events.0).closed[0];
        let blocked = self.blocked_at_end.unwrap_or([false; 2]);
        for side in [VIEWER, SERVER] {
            if !is_ws(self.transports[side]) || self.reset[side] {
                continue;
            }
            let received = self.received(side)?;
            if self.cut_short && (blocked[side] || received.partial) {
                continue;
            }
            let own = closed.side
                == Some(if side == VIEWER {
                    Side::Viewer
                } else {
                    Side::Server
                });
            // A Close 1000 that answered an earlier EOF is final even when a
            // later error became the cause.
            let after_eof = self.ended[VIEWER] || self.ended[SERVER];
            let expected: &[u16] = match closed.cause {
                CloseCause::PeerEof => &[1000],
                CloseCause::AdminTerminated => &[4005],
                CloseCause::ServerShutdown => &[1001],
                CloseCause::ConnectionError if own && self.text[side] && after_eof => &[1000, 1003],
                CloseCause::ConnectionError if own && self.text[side] => &[1003],
                // The peer of the side that failed never gets the code of that
                // side's bad input (websocket-relay-v2 §1.6).
                CloseCause::ConnectionError if after_eof => &[1000, 4007],
                CloseCause::ConnectionError => &[4007],
                // E ran out; the first trigger already chose the code.
                CloseCause::CloseTimeout => &[1000, 1003, 4005, 4007],
                other => return Err(format!("unexpected cause {other:?}")),
            };
            match received.close {
                Some(code) if expected.contains(&code) => {}
                code => {
                    return Err(format!(
                        "side {side} saw Close {code:?} for {:?} from {:?}, expected {expected:?}",
                        closed.cause, closed.side
                    ));
                }
            }
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ exploration

struct Report {
    runs: usize,
    failures: Vec<String>,
}

async fn run(transports: [Transport; 2], path: &[Action]) -> Result<bool, String> {
    let mut world = World::new(transports);
    for (index, action) in path.iter().enumerate() {
        if !world.applies(*action) || (world.done() && index > 0) {
            return Ok(false);
        }
        world.apply(*action).await?;
    }
    if world.done() {
        world.check_close_codes()?;
    } else {
        world.cooperate().await?;
    }
    Ok(true)
}

/// Depth-first over all sequences. A sequence whose prefix does not apply, or
/// whose prefix already failed, is not extended.
async fn explore(transports: [Transport; 2], depth: usize) -> Report {
    let mut report = Report {
        runs: 0,
        failures: Vec::new(),
    };
    let mut stack: Vec<Vec<Action>> = vec![Vec::new()];
    while let Some(path) = stack.pop() {
        match run(transports, &path).await {
            Ok(false) => continue,
            Ok(true) => report.runs += 1,
            Err(error) => {
                report.runs += 1;
                report
                    .failures
                    .push(format!("{transports:?} {path:?}: {error}"));
                continue;
            }
        }
        if path.len() < depth {
            stack.extend(ACTIONS.iter().rev().map(|action| {
                let mut next = path.clone();
                next.push(*action);
                next
            }));
        }
    }
    report
}

fn depth() -> usize {
    std::env::var("VNC_RELAY_STATE_SPACE_DEPTH")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(DEPTH)
}

async fn holds_for(transports: [Transport; 2]) {
    let report = explore(transports, depth()).await;
    // Guards against rules that silently prune the whole search.
    assert!(report.runs > 500, "{} sequences", report.runs);
    assert!(
        report.failures.is_empty(),
        "{} of {} sequences broke an invariant:\n{}",
        report.failures.len(),
        report.runs,
        report.failures[..report.failures.len().min(40)].join("\n")
    );
}

/// spec: relay.md:RLY-005 partial
#[tokio::test(start_paused = true)]
async fn an_expired_exchange_finishes_a_started_greeting_before_its_close() {
    let mut world = World::connect([Transport::Ws, Transport::Tcp], Some(CHOKED));
    assert_eq!(lock(&world.sockets[VIEWER]).output, b"\x82\x0cR");
    // H and E are equal in these settings, so stay inside E after H.
    tokio::time::advance(E).await;
    world.drive().unwrap_or_else(|error| panic!("{error}"));
    {
        let mut socket = lock(&world.sockets[VIEWER]);
        socket.credit = None;
        socket.wake_writer();
    }
    world.drive().unwrap_or_else(|error| panic!("{error}"));
    let received = world
        .received(VIEWER)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(received.payload, VIEWER_GREETING);
    assert_eq!(received.close, Some(4009));
}

/// spec: relay.md:RLY-023 partial
#[tokio::test(start_paused = true)]
async fn every_short_tcp_session_schedule_keeps_the_relay_invariants() {
    holds_for([Transport::Tcp, Transport::Tcp]).await;
}

/// spec: websocket.md:WS-016 partial
/// spec: websocket.md:WS-017 partial
#[tokio::test(start_paused = true)]
async fn every_short_websocket_viewer_schedule_keeps_the_relay_invariants() {
    holds_for([Transport::Ws, Transport::Tcp]).await;
}

/// spec: websocket.md:WS-016 partial
/// spec: websocket.md:WS-017 partial
#[tokio::test(start_paused = true)]
async fn every_short_websocket_server_schedule_keeps_the_relay_invariants() {
    holds_for([Transport::Tcp, Transport::Ws]).await;
}

/// spec: websocket.md:WS-016 partial
/// spec: websocket.md:WS-017 partial
#[tokio::test(start_paused = true)]
async fn every_short_websocket_pair_schedule_keeps_the_relay_invariants() {
    holds_for([Transport::Ws, Transport::Ws]).await;
}
