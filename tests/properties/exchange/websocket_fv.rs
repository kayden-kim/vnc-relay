// attach: crates/adapters/tests/relay_state_space.rs
//! Generated checks over the real `WsRelayStream` and `RelayService` on scripted
//! sockets (FV-003, 004, 006, 014, 202). The expected wire bytes follow
//! websocket-relay-v2 and repeater-handshake-v1.

use super::*;
use vnc_relay_application::events::{AbortReason, Stage};
use vnc_relay_application::settings::Settings;
use vnc_relay_domain::target_policy::{TargetItem, TargetPolicy};

const SEED: u64 = 0x0004_0006_0014_0001;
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

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }
}

fn set_credit(socket: &Arc<Mutex<Socket>>, credit: Option<usize>, wake: bool) {
    let mut socket = lock(socket);
    socket.credit = credit;
    if wake {
        socket.wake_writer();
    }
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_ws_started_greeting_is_never_interrupted() {
    let mut frame = vec![0x82, 0x0c];
    frame.extend_from_slice(GREETING);
    let mut rng = Rng(SEED ^ 4);
    let rounds = if crate::fv::extended() { 8 } else { 1 };
    for case in 0..rounds * 14 * 4 * 3 {
        // Wire bytes of the 14-byte greeting frame accepted before the peer stalls.
        let accepted = case % 14;
        // 0: H, 1: shutdown with G = 5 s, 2: forced shutdown, 3: G then forced.
        let trigger = (case / 14) % 4;
        // 0: never unblocks, 1: unblocks at once, 2: unblocks in small pieces.
        let release = (case / 56) % 3;
        let note = format!("case {case} accepted {accepted} trigger {trigger} release {release}");
        let mut world = World::connect([Transport::Ws, Transport::Tcp], Some(accepted));
        let viewer = world.sockets[VIEWER].clone();
        assert_eq!(lock(&viewer).output, frame[..accepted], "{note}");
        let drive = |world: &mut World| {
            world
                .drive()
                .unwrap_or_else(|error| panic!("{note}: {error}"));
        };
        // A forced stop polls the Close once, so room must already exist.
        if release == 1 && trigger == 2 {
            set_credit(&viewer, None, false);
        }
        match trigger {
            0 => tokio::time::advance(E).await,
            1 => world
                .service
                .request_shutdown(&world.runtime, Duration::from_secs(5)),
            2 => world
                .service
                .request_shutdown(&world.runtime, Duration::ZERO),
            _ => {
                world
                    .service
                    .request_shutdown(&world.runtime, Duration::from_secs(5));
                drive(&mut world);
                world
                    .service
                    .request_shutdown(&world.runtime, Duration::from_secs(5));
            }
        }
        // For the second stop, room opens without a wakeup before the forced poll.
        if release != 0 && trigger == 3 {
            set_credit(&viewer, None, false);
        }
        drive(&mut world);
        if trigger <= 1 && release == 1 {
            set_credit(&viewer, None, true);
            drive(&mut world);
        }
        if trigger <= 1 && release == 2 {
            for _ in 0..64 {
                if world.tasks[VIEWER].future.is_none() {
                    break;
                }
                set_credit(&viewer, Some(1 + rng.below(3)), true);
                drive(&mut world);
            }
        }
        tokio::time::advance(E + GRACE).await;
        drive(&mut world);
        assert!(world.tasks[VIEWER].future.is_none(), "{note}: not released");
        let output = lock(&viewer).output.clone();
        assert!(lock(&viewer).dropped, "{note}");
        // Either a (possibly cut) greeting frame alone, or the whole frame and
        // then one Close. A greeting that never started may be dropped.
        let close = if output.len() > frame.len() && output.starts_with(&frame) {
            Some(&output[frame.len()..])
        } else if accepted == 0 && output.first() == Some(&0x88) {
            Some(&output[..])
        } else {
            assert!(frame.starts_with(&output), "{note}: {output:02x?}");
            None
        };
        if let Some(close) = close {
            let parsed = parse_frames(close).unwrap_or_else(|error| panic!("{note}: {error}"));
            assert!(parsed.payload.is_empty() && !parsed.partial, "{note}");
            let code = if trigger == 0 { 4009 } else { 1001 };
            assert_eq!(parsed.close, Some(code), "{note}: {output:02x?}");
        }
        // Room in time: the started frame is finished and the Close follows.
        let room_in_time = match trigger {
            0 | 1 => release != 0,
            2 => release == 1,
            _ => release != 0,
        };
        if room_in_time && accepted > 0 {
            assert!(close.is_some(), "{note}: {output:02x?}");
        }
        if release == 0 {
            assert_eq!(output, frame[..accepted], "{note}");
        }
        if accepted > 0 {
            crate::fv::hit("004 004/B1");
        }
    }
}

/// Polls the given tasks until none of them has a pending wakeup.
fn run_tasks(tasks: &mut [Driven]) {
    for _ in 0..2000 {
        let mut polled = false;
        for task in tasks.iter_mut() {
            if task.future.is_some() && task.woken.0.swap(false, Ordering::Relaxed) {
                task.poll();
                polled = true;
            }
        }
        if !polled {
            return;
        }
    }
    panic!("tasks never became idle");
}

fn deliver(
    socket: &Arc<Mutex<Socket>>,
    tasks: &mut [Driven],
    mut wire: &[u8],
    rng: &mut Rng,
    after_each: &mut dyn FnMut(),
) {
    while !wire.is_empty() {
        let size = (1 + rng.below(700)).min(wire.len());
        {
            let mut socket = lock(socket);
            socket.input.extend(&wire[..size]);
            socket.wake_reader();
        }
        wire = &wire[size..];
        run_tasks(tasks);
        after_each();
    }
}

/// One binary message holding `payload`, in one to three frames.
fn message(payload: &[u8], rng: &mut Rng) -> Vec<u8> {
    let frames = 1 + rng.below(3);
    let mut wire = Vec::new();
    let mut rest = payload;
    for index in 0..frames {
        let last = index + 1 == frames;
        let size = if last {
            rest.len()
        } else {
            rng.below(rest.len() + 1)
        };
        let mut frame = masked(if index == 0 { 2 } else { 0 }, &rest[..size]);
        if !last {
            frame[0] &= 0x7f;
        }
        wire.extend(frame);
        rest = &rest[size..];
    }
    wire
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_ws_initial_message_keeps_trailing_bytes_once() {
    let mut rng = Rng(SEED ^ 6);
    for case in 0..if crate::fv::extended() { 600 } else { 90 } {
        let transports = match case % 3 {
            0 => [Transport::Ws, Transport::Ws],
            1 => [Transport::Ws, Transport::Tcp],
            _ => [Transport::Tcp, Transport::Ws],
        };
        let first = if (case / 3) % 2 == 0 { VIEWER } else { SERVER };
        // The world only supplies the service, registry and clock.
        let world = World::connect([Transport::Tcp, Transport::Tcp], None);
        let budget = ConnectionBudget::new();
        let sockets = [
            Arc::new(Mutex::new(Socket::default())),
            Arc::new(Mutex::new(Socket::default())),
        ];
        let task = |side: usize| {
            let io = ScriptedIo(Arc::clone(&sockets[side]));
            let entry = match (side, is_ws(transports[side])) {
                (VIEWER, false) => EntryPoint::TcpViewer,
                (VIEWER, true) => EntryPoint::WsViewer,
                (_, false) => EntryPoint::TcpServer,
                (_, true) => EntryPoint::WsServer,
            };
            let (service, runtime, clock) = (&world.service, &world.runtime, &world.clock);
            if is_ws(transports[side]) {
                let stream =
                    WsRelayStream::new(io, Vec::new(), MESSAGE, BUFFER, Transport::Ws, KEEPALIVE);
                connection(stream, entry, service, runtime, &budget, clock)
            } else {
                connection(ScriptedTcp(io), entry, service, runtime, &budget, clock)
            }
        };
        let mut tasks = [task(VIEWER), task(SERVER)];
        let lengths = [rng.below(3000), rng.below(3000)];
        let early = [rng.bytes(lengths[0]), rng.bytes(lengths[1])];
        let lengths = [rng.below(500), rng.below(500)];
        let later = [rng.bytes(lengths[0]), rng.bytes(lengths[1])];
        let note = format!("case {case} {transports:?} first {first}");
        run_tasks(&mut tasks);
        let server_output = lock(&sockets[SERVER]).output.clone();
        assert!(server_output.is_empty(), "{note}");
        for side in [first, 1 - first] {
            let mut payload = vec![0; HANDSHAKE_REQUEST_LEN];
            payload[..7].copy_from_slice(b"ID:9001");
            payload.extend_from_slice(&early[side]);
            let wire = if is_ws(transports[side]) {
                message(&payload, &mut rng)
            } else {
                payload
            };
            deliver(&sockets[side], &mut tasks, &wire, &mut rng, &mut || {
                // A Server that speaks first gets nothing before it is matched.
                if first == SERVER && side == SERVER {
                    assert!(lock(&sockets[SERVER]).output.is_empty(), "{note}");
                }
            });
        }
        for side in [first, 1 - first] {
            let wire = if is_ws(transports[side]) {
                message(&later[side], &mut rng)
            } else {
                later[side].clone()
            };
            deliver(&sockets[side], &mut tasks, &wire, &mut rng, &mut || {});
        }
        run_tasks(&mut tasks);
        for side in [VIEWER, SERVER] {
            let output = lock(&sockets[side]).output.clone();
            let got = if is_ws(transports[side]) {
                let parsed =
                    parse_frames(&output).unwrap_or_else(|error| panic!("{note}: {error}"));
                assert!(!parsed.partial && parsed.close.is_none(), "{note}");
                parsed.payload
            } else {
                output
            };
            let mut expected = Vec::new();
            if side == VIEWER {
                expected.extend_from_slice(GREETING);
            }
            expected.extend_from_slice(&early[1 - side]);
            expected.extend_from_slice(&later[1 - side]);
            assert_eq!(got, expected, "{note} side {side}");
        }
        crate::fv::hit("003 006");
        if first == SERVER {
            crate::fv::hit("003/B1");
        }
        if (0..2).any(|side| is_ws(transports[side]) && !early[side].is_empty()) {
            crate::fv::hit("006/B1");
        }
    }
}

/// A target connect that stays pending until `release`, then returns `target`.
struct Pending {
    started: Arc<AtomicBool>,
    dropped: Arc<AtomicBool>,
    release: Arc<tokio::sync::Notify>,
    target: Mutex<Option<ScriptedTcp>>,
}

struct DropFlag(Arc<AtomicBool>);

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl TargetGateway for Pending {
    type Stream = ScriptedTcp;

    async fn resolve(&self, _name: &str) -> Result<Vec<IpAddr>, TargetError> {
        Err(TargetError::ResolveFailed)
    }

    async fn connect(&self, _address: SocketAddr) -> Result<ScriptedTcp, TargetError> {
        self.started.store(true, Ordering::Relaxed);
        let _attempt = DropFlag(Arc::clone(&self.dropped));
        self.release.notified().await;
        lock(&self.target).take().ok_or(TargetError::ConnectError)
    }
}

#[derive(Default)]
struct AllEvents(Mutex<Vec<Event>>);

impl EventSink for AllEvents {
    fn record(&self, event: &Event) {
        lock(&self.0).push(event.clone());
    }
}

fn mode1_settings() -> Settings {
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
[keepalive]
ws_ping_secs = 300
ws_pong_timeout_secs = 300
"#,
        std::path::Path::new("."),
    )
    .unwrap_or_else(|error| panic!("settings: {error:?}"));
    let item = TargetItem::parse("192.0.2.10:5900").expect("item");
    settings.mode1.allow_targets = Some(TargetPolicy::new(vec![item]));
    settings.limits.relay_connections = 4;
    settings
}

/// A WebSocket viewer whose Mode I request has reached the target connect.
struct Connecting {
    runtime: Arc<RelayRuntime<Pending>>,
    budget: Arc<ConnectionBudget>,
    clock: Arc<dyn Clock>,
    events: Arc<AllEvents>,
    started: Arc<AtomicBool>,
    dropped: Arc<AtomicBool>,
    release: Arc<tokio::sync::Notify>,
    socket: Arc<Mutex<Socket>>,
    target: Arc<Mutex<Socket>>,
    tasks: [Driven; 1],
}

impl Connecting {
    /// `early` follows the request inside the same binary message.
    fn new(early: &[u8], rng: &mut Rng) -> Self {
        let settings: Arc<dyn RuntimeSettingsSource> =
            Arc::new(snapshot::Cell::new(ReloadSnapshot::<()>::new(
                ConfigCandidate {
                    settings: mode1_settings(),
                    presence: ConfigPresence::default(),
                },
                None,
                None,
            )));
        let clock: Arc<dyn Clock> = Arc::new(PausedClock(Instant::now()));
        let events = Arc::new(AllEvents::default());
        let budget = ConnectionBudget::new();
        let started = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicBool::new(false));
        let release = Arc::new(tokio::sync::Notify::new());
        let target = Arc::new(Mutex::new(Socket::default()));
        let runtime = Arc::new(RelayRuntime::new(
            Pending {
                started: started.clone(),
                dropped: dropped.clone(),
                release: release.clone(),
                target: Mutex::new(Some(ScriptedTcp(ScriptedIo(target.clone())))),
            },
            Arc::new(RelayIdKey::generate().unwrap_or_else(|error| panic!("key: {error:?}"))),
            Arc::new(SessionIdKey::from_bytes(&[7; 32])),
            budget.clone(),
            ConnectionBudget::new(),
            RelayRuntimeConfig { recent_closed: 1 },
            settings.clone(),
        ));
        let service = Arc::new(RelayService::new(
            Policy {
                mode1_enabled: true,
                mode2_enabled: true,
            },
            settings,
            clock.clone(),
            events.clone(),
            Arc::new(Metrics::new(clock.as_ref())),
        ));
        let socket = Arc::new(Mutex::new(Socket::default()));
        let stream = WsRelayStream::new(
            ScriptedIo(socket.clone()),
            Vec::new(),
            MESSAGE,
            BUFFER,
            Transport::Ws,
            KEEPALIVE,
        );
        let now = clock.monotonic();
        let context = ConnectionContext {
            conn_id: ConnId::next(),
            entry_point: EntryPoint::WsViewer,
            peer_ip: PeerIp::new(LOCAL),
            forwarded_ip: None,
            peer_addr: SocketAddr::new(LOCAL, 40_000),
            accepted_wall: clock.wall(),
            accepted_at: now,
            exchange_at: now,
            buffer_bytes: BUFFER,
            handshake: E,
        };
        let permit = budget.try_acquire(4).expect("L");
        let task = {
            let service = service.clone();
            let runtime = runtime.clone();
            async move {
                let prepared = service
                    .handle_connection(stream, context, None, permit, runtime.lifecycle())
                    .await
                    .unwrap_or_else(|error| panic!("prepare: {error:?}"));
                let _ = service.dispatch(prepared, &runtime).await;
            }
        };
        let mut tasks = [Driven::new(Box::pin(tokio::task::unconstrained(task)))];
        let mut payload = vec![0; HANDSHAKE_REQUEST_LEN];
        payload[..15].copy_from_slice(b"192.0.2.10:5900");
        payload.extend_from_slice(early);
        deliver(&socket, &mut tasks, &masked(2, &payload), rng, &mut || {});
        Self {
            runtime,
            budget,
            clock,
            events,
            started,
            dropped,
            release,
            socket,
            target,
            tasks,
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_ws_data_sent_during_connect_reaches_the_target_once() {
    let mut rng = Rng(SEED ^ 66);
    for case in 0..if crate::fv::extended() { 300 } else { 40 } {
        let len = rng.below(2000);
        let early = rng.bytes(len);
        let mut world = Connecting::new(&early, &mut rng);
        let mut sent = early.clone();
        // While connecting; every fourth case sends more than B can hold.
        let messages = rng.below(4) + 1;
        for _ in 0..messages {
            let len = if case % 4 == 0 {
                BUFFER
            } else {
                rng.below(1500)
            };
            let part = rng.bytes(len);
            let wire = message(&part, &mut rng);
            deliver(&world.socket, &mut world.tasks, &wire, &mut rng, &mut || {});
            sent.extend(part);
        }
        let note = format!("case {case} early {} total {}", early.len(), sent.len());
        assert!(world.started.load(Ordering::Relaxed), "{note}");
        assert!(lock(&world.target).output.is_empty(), "{note}");
        world.release.notify_one();
        run_tasks(&mut world.tasks);
        let len = rng.below(500);
        let part = rng.bytes(len);
        let wire = message(&part, &mut rng);
        deliver(&world.socket, &mut world.tasks, &wire, &mut rng, &mut || {});
        sent.extend(part);
        assert_eq!(lock(&world.target).output, sent, "{note}");
        crate::fv::hit("006");
        if !early.is_empty() {
            crate::fv::hit("006/B1");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_ws_viewer_leaving_during_connect_releases_everything() {
    let mut rng = Rng(SEED ^ 14);
    for case in 0..if crate::fv::extended() { 400 } else { 60 } {
        // 0: TCP EOF, 1: reset, 2: WS Close, 3: text message.
        let leave = case % 4;
        let len = rng.below(1000);
        let early = rng.bytes(len);
        let Connecting {
            runtime,
            budget,
            clock,
            events,
            started,
            dropped,
            release: _release,
            socket,
            target: _target,
            mut tasks,
        } = Connecting::new(&early, &mut rng);
        let note = format!("case {case} leave {leave} early {len}");
        assert!(started.load(Ordering::Relaxed), "{note}");
        assert_eq!(budget.current(), 2, "{note}");
        assert_eq!(
            runtime.snapshot(clock.as_ref()).target_connecting,
            1,
            "{note}"
        );
        {
            let mut socket = lock(&socket);
            match leave {
                0 => socket.eof = true,
                1 => socket.reset = true,
                2 => socket.input.extend(masked(8, &[0x03, 0xe8])),
                _ => socket.input.extend(masked(1, b"x")),
            }
            socket.wake_reader();
        }
        run_tasks(&mut tasks);
        assert_eq!(
            runtime.snapshot(clock.as_ref()).target_connecting,
            0,
            "{note}"
        );
        assert!(
            dropped.load(Ordering::Relaxed),
            "{note}: connect still running"
        );
        // A peer that never answers the Close is dropped when E ends.
        tokio::time::advance(E).await;
        run_tasks(&mut tasks);
        assert!(tasks[0].future.is_none(), "{note}: not released");
        assert!(lock(&socket).dropped, "{note}");
        assert_eq!(budget.current(), 0, "{note}");
        let snapshot = runtime.snapshot(clock.as_ref());
        assert_eq!(snapshot.target_connecting, 0, "{note}");
        assert!(snapshot.active.is_empty(), "{note}");
        let events = lock(&events.0);
        assert_eq!(events.len(), 1, "{note}: {events:?}");
        assert!(
            matches!(
                events[0],
                Event::RelayAborted {
                    stage: Stage::TargetConnect,
                    reason: AbortReason::PeerEof
                        | AbortReason::DeadConnection
                        | AbortReason::ConnectionError(_),
                    ..
                }
            ),
            "{note}: {events:?}"
        );
        crate::fv::hit("014 014/B1 202");
    }
}
