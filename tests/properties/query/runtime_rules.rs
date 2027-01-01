// attach: crates/app/src/relay.rs::tests
//! Generated checks of the management query and termination services over the
//! relay runtime. Expected values come from the connections each case creates.

use std::sync::atomic::AtomicI64;
use std::task::Waker;

use super::*;
use crate::events::ConnectionErrorKind;
use crate::management::query::{ManagementQueryService, SessionQueryError};
use crate::management::terminate::{AcceptedTermination, ManagementTerminateService};

const DAY: Duration = Duration::from_secs(86_400);
const E: Duration = Duration::from_secs(2);
const ADMIN_LIMIT: u32 = 16;

fn cases(default: u64) -> u64 {
    if crate::fv::extended() {
        default * 8
    } else {
        default
    }
}

struct FvRng(u64);

impl FvRng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }

    fn flip(&mut self) -> bool {
        self.next() & 1 == 1
    }

    fn address(&mut self) -> SocketAddr {
        let port = 1 + self.below(65_535) as u16;
        let ip: std::net::IpAddr = if self.below(4) == 0 {
            std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 1, self.next() as u16).into()
        } else {
            std::net::Ipv4Addr::new(10, self.next() as u8, self.next() as u8, 1).into()
        };
        SocketAddr::new(ip, port)
    }

    fn transport(&mut self) -> Transport {
        [Transport::Tcp, Transport::Ws, Transport::Wss][self.below(3) as usize]
    }

    /// A trusted proxy address exists only for WS and WSS connections.
    fn end(&mut self) -> FvEnd {
        let transport = self.transport();
        let forwarded = (transport != Transport::Tcp && self.below(3) != 0)
            .then(|| PeerIp::new(std::net::Ipv4Addr::new(198, 51, 100, self.next() as u8).into()));
        FvEnd {
            transport,
            addr: self.address(),
            forwarded,
            block_close: false,
        }
    }

    fn tcp_end(&mut self) -> FvEnd {
        FvEnd {
            transport: Transport::Tcp,
            addr: self.address(),
            forwarded: None,
            block_close: false,
        }
    }
}

struct FvClock {
    epoch: Instant,
    wall_shift_ms: AtomicI64,
}

impl Clock for FvClock {
    fn monotonic(&self) -> Duration {
        self.epoch.elapsed()
    }

    fn wall(&self) -> SystemTime {
        let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000) + self.monotonic();
        let shift = self.wall_shift_ms.load(Ordering::SeqCst);
        if shift >= 0 {
            base + Duration::from_millis(shift.unsigned_abs())
        } else {
            base - Duration::from_millis(shift.unsigned_abs())
        }
    }
}

#[derive(Clone, Copy)]
struct FvEnd {
    transport: Transport,
    addr: SocketAddr,
    forwarded: Option<PeerIp>,
    block_close: bool,
}

/// The test stream with a chosen transport and a read failure switch.
struct FvStream {
    inner: FakeRelayStream,
    transport: Transport,
    fail: Arc<Mutex<Option<ConnectionErrorKind>>>,
}

impl AsyncRead for FvStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let failure = self.fail.lock().expect("failure switch").take();
        if let Some(kind) = failure {
            return Poll::Ready(Err(RelayStreamError::new(kind).into_io_error()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buffer)
    }
}

impl AsyncWrite for FvStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, bytes)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

impl RelayStream for FvStream {
    fn transport(&self) -> Transport {
        self.transport
    }
    fn pending_write_len(&self) -> usize {
        0
    }
    fn poll_close(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        action: RelayCloseAction,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_close(cx, action)
    }
}

struct FvPeer {
    stream: DuplexStream,
    fail: Arc<Mutex<Option<ConnectionErrorKind>>>,
    actions: Arc<Mutex<Vec<RelayCloseAction>>>,
    end: FvEnd,
}

type Task = tokio::task::JoinHandle<Result<(), RelayDispatchError>>;
type BoxDispatch = Pin<Box<dyn Future<Output = Result<(), RelayDispatchError>> + Send>>;

struct FvSession {
    id: Id,
    viewer: FvPeer,
    server: FvPeer,
    tasks: Vec<Task>,
}

impl FvSession {
    async fn transfer(&mut self, forward: &[u8], back: &[u8]) {
        self.viewer
            .stream
            .write_all(forward)
            .await
            .expect("viewer write");
        let mut received = vec![0; forward.len()];
        self.server
            .stream
            .read_exact(&mut received)
            .await
            .expect("target receives");
        assert_eq!(received, forward);
        self.server
            .stream
            .write_all(back)
            .await
            .expect("target write");
        let mut received = vec![0; back.len()];
        self.viewer
            .stream
            .read_exact(&mut received)
            .await
            .expect("viewer receives");
        assert_eq!(received, back);
    }

    /// Both ends finish writing, then every owner task must end.
    async fn end_eof(&mut self) {
        self.viewer.stream.shutdown().await.expect("viewer EOF");
        self.server.stream.shutdown().await.expect("target EOF");
        self.join().await;
    }

    async fn join(&mut self) {
        for task in self.tasks.drain(..) {
            tokio::time::timeout(Duration::from_secs(60), task)
                .await
                .expect("owner ends")
                .expect("owner task")
                .expect("dispatch result");
        }
    }

    /// Cancels the task that owns the active session.
    async fn abort_owner(&mut self) {
        let owner = self.tasks.pop().expect("owner task");
        owner.abort();
        assert!(owner.await.expect_err("cancelled owner").is_cancelled());
    }
}

struct FvWorld {
    service: Arc<RelayService>,
    runtime: Arc<RelayRuntime<FakeTargetGateway>>,
    clock: Arc<FvClock>,
    events: Arc<SpyEventSink>,
    budget: Arc<ConnectionBudget>,
    admin: Arc<ConnectionBudget>,
    settings: Arc<FakeRuntimeSettingsSource>,
    query: ManagementQueryService,
    terminate: ManagementTerminateService,
}

fn account(index: usize) -> Name {
    Name::parse(["alice", "bob", "carol", "dave"][index]).expect("account name")
}

fn admin_peer(index: usize) -> PeerIp {
    PeerIp::new(std::net::Ipv4Addr::new(203, 0, 113, index as u8 + 1).into())
}

async fn until(mut done: impl FnMut() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("condition was not reached");
}

fn poll_now<F: Future + ?Sized>(future: Pin<&mut F>) -> Poll<F::Output> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}

impl FvWorld {
    fn new(recent_closed: usize) -> Self {
        let clock = Arc::new(FvClock {
            epoch: Instant::now(),
            wall_shift_ms: AtomicI64::new(0),
        });
        let events = Arc::new(SpyEventSink::default());
        let budget = ConnectionBudget::new();
        let waiting = ConnectionBudget::new();
        let admin = ConnectionBudget::new();
        let settings = FakeRuntimeSettingsSource::new();
        settings.change(|settings| {
            settings.limits.relay_connections = 64;
            settings.limits.admin_connections = ADMIN_LIMIT;
            settings.limits.waiting = 32;
            settings.limits.buffer_bytes = 16;
            settings.timeouts.wait = DAY;
            settings.timeouts.connect = DAY;
            settings.timeouts.close = E;
            settings.mode1.allow_targets = Some(TargetPolicy::new(vec![
                vnc_relay_domain::target_policy::TargetItem::parse("192.0.2.10:5900")
                    .expect("policy"),
            ]));
        });
        let connector = FakeTargetGateway {
            resolved: Mutex::new(Ok(Vec::new())),
            resolve_delay: Mutex::new(Duration::ZERO),
            attempts: Mutex::new(VecDeque::new()),
            calls: Mutex::new(Vec::new()),
            names: Mutex::new(Vec::new()),
        };
        let service = Arc::new(RelayService::new(
            Policy {
                mode1_enabled: true,
                mode2_enabled: true,
            },
            settings.clone(),
            clock.clone(),
            events.clone(),
            Arc::new(Metrics::new(clock.as_ref())),
        ));
        let runtime = Arc::new(RelayRuntime::new(
            connector,
            Arc::new(StubIdSources),
            Arc::new(StubIdSources),
            budget.clone(),
            waiting,
            RelayRuntimeConfig { recent_closed },
            settings.clone(),
        ));
        let query = ManagementQueryService::new(
            runtime.clone(),
            budget.clone(),
            admin.clone(),
            clock.clone(),
            settings.clone(),
        );
        let terminate =
            ManagementTerminateService::new(runtime.clone(), clock.clone(), events.clone());
        Self {
            service,
            runtime,
            clock,
            events,
            budget,
            admin,
            settings,
            query,
            terminate,
        }
    }

    fn snapshot(&self) -> RelaySnapshot {
        self.runtime.snapshot(self.clock.as_ref())
    }

    fn events(&self) -> Vec<Event> {
        self.events.0.lock().expect("events").clone()
    }

    async fn connect(
        &self,
        role: Role,
        end: FvEnd,
        request: &str,
    ) -> (PreparedConnection<FvStream>, FvPeer) {
        let (stream, mut peer) = tokio::io::duplex(4096);
        let actions = Arc::new(Mutex::new(Vec::new()));
        let fail = Arc::new(Mutex::new(None));
        let stream = FvStream {
            inner: FakeRelayStream {
                stream,
                actions: actions.clone(),
                failure: None,
                block_close: end.block_close,
                on_drop: None,
                eof_signal: None,
                panic_after_eof: None,
                jump_on_data: None,
            },
            transport: end.transport,
            fail: fail.clone(),
        };
        let mut bytes = vec![0; HANDSHAKE_REQUEST_LEN];
        bytes[..request.len()].copy_from_slice(request.as_bytes());
        peer.write_all(&bytes).await.expect("request");
        let entry_point = match (role, end.transport) {
            (Role::Viewer, Transport::Tcp) => EntryPoint::TcpViewer,
            (Role::Viewer, Transport::Ws) => EntryPoint::WsViewer,
            (Role::Viewer, Transport::Wss) => EntryPoint::WssViewer,
            (Role::Server, Transport::Tcp) => EntryPoint::TcpServer,
            (Role::Server, Transport::Ws) => EntryPoint::WsServer,
            (Role::Server, Transport::Wss) => EntryPoint::WssServer,
        };
        let context = ConnectionContext {
            conn_id: ConnId::next(),
            entry_point,
            peer_ip: PeerIp::new(end.addr.ip()),
            forwarded_ip: end.forwarded,
            peer_addr: end.addr,
            accepted_wall: self.clock.wall(),
            accepted_at: self.clock.monotonic(),
            exchange_at: self.clock.monotonic(),
            buffer_bytes: 16,
            handshake: Duration::from_secs(10),
        };
        let prepared = self
            .service
            .handle_connection(
                stream,
                context,
                None,
                self.budget.try_acquire(64).expect("L"),
                self.runtime.lifecycle(),
            )
            .await
            .expect("prepared");
        if role == Role::Viewer {
            let mut greeting = [0; 12];
            peer.read_exact(&mut greeting).await.expect("greeting");
            assert_eq!(&greeting, vnc_relay_domain::handshake::VIEWER_GREETING);
        }
        (
            prepared,
            FvPeer {
                stream: peer,
                fail,
                actions,
                end,
            },
        )
    }

    fn dispatch(&self, prepared: PreparedConnection<FvStream>) -> BoxDispatch {
        let service = Arc::clone(&self.service);
        let runtime = Arc::clone(&self.runtime);
        Box::pin(async move { service.dispatch(prepared, &runtime).await })
    }

    async fn waiter(&self, role: Role, end: FvEnd, relay: &str) -> (FvPeer, Task) {
        let (prepared, peer) = self.connect(role, end, &format!("ID:{relay}")).await;
        let task = tokio::spawn(self.dispatch(prepared));
        until(|| {
            self.snapshot()
                .waiting
                .iter()
                .any(|entry| entry.relay_id.as_str() == relay)
        })
        .await;
        (peer, task)
    }

    fn new_active_id(&self, before: &[Id]) -> Option<Id> {
        self.snapshot()
            .active
            .iter()
            .map(|entry| entry.session_id.clone())
            .find(|id| !before.contains(id))
    }

    fn active_ids(&self) -> Vec<Id> {
        self.snapshot()
            .active
            .iter()
            .map(|entry| entry.session_id.clone())
            .collect()
    }

    /// One Mode II session; `waiter` names the side that arrives first.
    async fn pair(&self, relay: &str, waiter: Role, viewer: FvEnd, server: FvEnd) -> FvSession {
        let before = self.active_ids();
        let (first_end, second_role, second_end) = match waiter {
            Role::Viewer => (viewer, Role::Server, server),
            Role::Server => (server, Role::Viewer, viewer),
        };
        let (first, waiting) = self.waiter(waiter, first_end, relay).await;
        let (prepared, second) = self
            .connect(second_role, second_end, &format!("ID:{relay}"))
            .await;
        let owner = tokio::spawn(self.dispatch(prepared));
        until(|| self.new_active_id(&before).is_some()).await;
        let (viewer, server) = match waiter {
            Role::Viewer => (first, second),
            Role::Server => (second, first),
        };
        FvSession {
            id: self.new_active_id(&before).expect("new session"),
            viewer,
            server,
            tasks: vec![waiting, owner],
        }
    }

    /// One Mode I session against the scripted target 192.0.2.10:5900.
    async fn mode1(&self, viewer: FvEnd) -> FvSession {
        let before = self.active_ids();
        let (stream, target) = tokio::io::duplex(4096);
        let actions = Arc::new(Mutex::new(Vec::new()));
        self.runtime
            .connector
            .attempts
            .lock()
            .expect("attempts")
            .push_back(Attempt {
                delay: Duration::ZERO,
                result: Ok(FakeRelayStream {
                    stream,
                    actions: actions.clone(),
                    failure: None,
                    block_close: false,
                    on_drop: None,
                    eof_signal: None,
                    panic_after_eof: None,
                    jump_on_data: None,
                }),
            });
        let (prepared, viewer_peer) = self.connect(Role::Viewer, viewer, "192.0.2.10:5900").await;
        let owner = tokio::spawn(self.dispatch(prepared));
        until(|| self.new_active_id(&before).is_some()).await;
        FvSession {
            id: self.new_active_id(&before).expect("new session"),
            viewer: viewer_peer,
            server: FvPeer {
                stream: target,
                fail: Arc::new(Mutex::new(None)),
                actions,
                end: FvEnd {
                    transport: Transport::Tcp,
                    addr: "192.0.2.10:5900".parse().expect("target"),
                    forwarded: None,
                    block_close: false,
                },
            },
            tasks: vec![owner],
        }
    }

    fn accept(&self, id: &Id, admin: usize) -> Option<AcceptedTermination> {
        self.terminate
            .request_terminate(id.as_str(), account(admin), admin_peer(admin))
    }

    async fn end_admin(&self, session: &mut FvSession) {
        let accepted = self.accept(&session.id, 0).expect("active target");
        self.terminate
            .complete(accepted)
            .await
            .expect("confirmed cleanup");
        session.join().await;
    }

    /// Events of administrator audits as (account, peer, session, result).
    fn audits(&self) -> Vec<(Name, PeerIp, Option<Id>, AdminTerminateOutcome)> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                Event::AdminTerminate {
                    admin_account,
                    peer_ip,
                    session_id,
                    result,
                } => Some((admin_account, peer_ip, session_id, result)),
                _ => None,
            })
            .collect()
    }

    fn logged_duration(&self, id: &Id) -> u64 {
        let found: Vec<u64> = self
            .events()
            .into_iter()
            .filter_map(|event| match event {
                Event::SessionClosed {
                    session_id,
                    duration_ms,
                    ..
                } if &session_id == id => Some(duration_ms),
                _ => None,
            })
            .collect();
        assert_eq!(found.len(), 1, "one session_closed per session");
        found[0]
    }
}

/// Runs one state change right after the runtime snapshot was captured.
struct FvHookSource {
    runtime: Arc<RelayRuntime<FakeTargetGateway>>,
    hook: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl RelayStateSource for FvHookSource {
    fn snapshot(&self, clock: &dyn Clock) -> RelaySnapshot {
        let snapshot = self.runtime.snapshot(clock);
        let hook = self.hook.lock().expect("hook").take();
        if let Some(hook) = hook {
            hook();
        }
        snapshot
    }

    fn counts(&self) -> Counts {
        self.runtime.counts()
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_response_comes_from_one_capture() {
    let mut rng = FvRng(95);
    for case in 0..cases(24) {
        let world = FvWorld::new(4);
        let others = rng.below(3);
        let pairs = rng.below(3);
        let handshaking = rng.below(3);
        let mut kept_waiting = Vec::new();
        for index in 0..others {
            let end = rng.tcp_end();
            kept_waiting.push(world.waiter(Role::Server, end, &format!("1{index}")).await);
        }
        let mut kept = Vec::new();
        for index in 0..pairs {
            let (viewer, server) = (rng.end(), rng.end());
            kept.push(
                world
                    .pair(&format!("2{index}"), Role::Server, viewer, server)
                    .await,
            );
        }
        let guards: Vec<_> = (0..handshaking)
            .map(|_| world.runtime.track_handshaking())
            .collect();

        let mut server_end = rng.tcp_end();
        server_end.block_close = rng.flip();
        let (_server, waiting_task) = world.waiter(Role::Server, server_end, "900").await;
        let viewer_end = rng.tcp_end();
        let (prepared, _viewer) = world.connect(Role::Viewer, viewer_end, "ID:900").await;
        let slot = Arc::new(Mutex::new(Some(world.dispatch(prepared))));
        let source = Arc::new(FvHookSource {
            runtime: world.runtime.clone(),
            hook: Mutex::new(None),
        });
        let query = ManagementQueryService::new(
            source.clone(),
            world.budget.clone(),
            world.admin.clone(),
            world.clock.clone(),
            world.settings.clone(),
        );
        let matched = {
            let slot = slot.clone();
            Box::new(move || {
                let mut slot = slot.lock().expect("arrival");
                let arrival = slot.as_mut().expect("unpolled arrival");
                assert!(poll_now(arrival.as_mut()).is_pending());
            })
        };
        *source.hook.lock().expect("hook") = Some(matched);

        match case % 3 {
            0 => {
                let before = query.summary().counts;
                assert_eq!(
                    (before.waiting, before.active, before.handshaking),
                    (others + 1, pairs, handshaking)
                );
                let after = query.summary().counts;
                assert_eq!((after.waiting, after.active), (others, pairs + 1));
            }
            1 => {
                let listed = |query: &ManagementQueryService| {
                    query
                        .waiting()
                        .items
                        .iter()
                        .any(|item| item.relay_id == "900")
                };
                assert!(listed(&query), "the capture precedes the match");
                assert!(!listed(&query), "the match is visible afterwards");
            }
            _ => {
                assert_eq!(query.sessions().items.len() as u64, pairs);
                assert_eq!(query.sessions().items.len() as u64, pairs + 1);
            }
        }
        assert!(source.hook.lock().expect("hook").is_none());

        let arrival = slot.lock().expect("arrival").take().expect("arrival");
        let owner = tokio::spawn(arrival);
        let id = world
            .snapshot()
            .active
            .iter()
            .find(|entry| entry.viewer.peer_addr == viewer_end.addr)
            .expect("the matched pair is active")
            .session_id
            .clone();
        let accepted = world.accept(&id, 0).expect("active");
        if server_end.block_close {
            tokio::time::advance(Duration::from_millis(rng.below(1900))).await;
            settle().await;
            let detail = world.query.session_detail(id.as_str()).expect("listed");
            assert_eq!(detail.session.state, "closing");
            let counts = world.query.summary().counts;
            assert_eq!((counts.waiting, counts.active), (others, pairs + 1));
        }
        world.terminate.complete(accepted).await.expect("closed");
        let counts = world.query.summary().counts;
        assert_eq!((counts.waiting, counts.active), (others, pairs));
        waiting_task.await.expect("waiter").expect("handoff");
        owner.await.expect("owner").expect("session");
        drop(guards);
        world
            .service
            .request_shutdown(&world.runtime, Duration::ZERO);
        crate::fv::hit(if server_end.block_close {
            "095 095/B1"
        } else {
            "095"
        });
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_summary_matches_real_occupancy() {
    let mut rng = FvRng(96);
    for case in 0..cases(32) {
        let world = FvWorld::new(4);
        let pairs = rng.below(3);
        let waiting = rng.below(3);
        let connecting = rng.below(3);
        let handshaking = rng.below(3);
        let admins = rng.below(5);
        let mut sessions = Vec::new();
        for index in 0..pairs {
            let (viewer, server) = (rng.end(), rng.end());
            sessions.push(
                world
                    .pair(&format!("3{index}"), Role::Viewer, viewer, server)
                    .await,
            );
        }
        let mut waiters = Vec::new();
        for index in 0..waiting {
            let end = rng.end();
            waiters.push(world.waiter(Role::Server, end, &format!("4{index}")).await);
        }
        let mut targets = Vec::new();
        for _ in 0..connecting {
            let end = rng.tcp_end();
            let (prepared, peer) = world.connect(Role::Viewer, end, "192.0.2.10:5900").await;
            targets.push((peer, tokio::spawn(world.dispatch(prepared))));
        }
        until(|| world.runtime.connector.calls.lock().expect("calls").len() as u64 == connecting)
            .await;
        let exchanging: Vec<_> = (0..handshaking)
            .map(|_| {
                (
                    world.runtime.track_handshaking(),
                    world.budget.try_acquire(64).expect("L"),
                )
            })
            .collect();
        let mut admin: Vec<_> = (0..admins)
            .map(|_| world.admin.try_acquire(ADMIN_LIMIT).expect("Lm"))
            .collect();

        // Two places per session and per Mode I attempt, one per other connection.
        let used = 2 * pairs + waiting + 2 * connecting + handshaking;
        let full = case % 2 == 0 && used > 0;
        let limit = if full { used } else { used + 1 + rng.below(8) };
        world
            .settings
            .change(|settings| settings.limits.relay_connections = limit as u32);
        let check = |admins: u64| {
            let summary = world.query.summary();
            assert_eq!(
                (
                    summary.counts.waiting,
                    summary.counts.active,
                    summary.counts.handshaking,
                    summary.counts.target_connecting,
                ),
                (waiting, pairs, handshaking, connecting)
            );
            assert_eq!(summary.usage.relay_connections.current, used);
            assert_eq!(summary.usage.relay_connections.limit, limit);
            assert_eq!(summary.usage.admin_connections.current, admins);
            assert_eq!(
                summary.usage.admin_connections.limit,
                u64::from(ADMIN_LIMIT)
            );
        };
        check(admins);
        if full {
            assert!(
                world.budget.try_acquire(limit as u32).is_none(),
                "L is full"
            );
        }
        admin.push(world.admin.try_acquire(ADMIN_LIMIT).expect("Lm only"));
        check(admins + 1);
        admin.pop();
        check(admins);
        crate::fv::hit(if full { "096 096/B1" } else { "096" });

        drop(exchanging);
        world
            .service
            .request_shutdown(&world.runtime, Duration::ZERO);
        for (_, task) in targets {
            let _ = task.await.expect("target task");
        }
        for (_, task) in waiters {
            let _ = task.await.expect("waiter task");
        }
        for session in &mut sessions {
            session.join().await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_grace_keeps_queries_and_termination() {
    let mut rng = FvRng(94);
    for _ in 0..cases(12) {
        let world = FvWorld::new(8);
        let count = 2 + rng.below(3);
        let mut sessions = Vec::new();
        for index in 0..count {
            let (viewer, server) = (rng.end(), rng.end());
            sessions.push(
                world
                    .pair(&format!("5{index}"), Role::Server, viewer, server)
                    .await,
            );
        }
        let waiting = rng.below(2);
        let mut waiters = Vec::new();
        if waiting == 1 {
            let end = rng.end();
            waiters.push(world.waiter(Role::Viewer, end, "599").await);
        }
        assert_eq!(world.query.summary().server.state, "ready");
        let grace = Duration::from_secs(30 + rng.below(600));
        world.service.request_shutdown(&world.runtime, grace);
        for (_, task) in waiters {
            let _ = task.await.expect("waiter task");
        }
        tokio::time::advance(Duration::from_millis(rng.below(20_000))).await;

        let summary = world.query.summary();
        assert_eq!(summary.server.state, "shutdown_grace");
        assert_eq!((summary.counts.waiting, summary.counts.active), (0, count));
        assert!(world.query.waiting().items.is_empty());
        let listed = world.query.sessions().items;
        assert_eq!(listed.len() as u64, count);
        for session in &sessions {
            let detail = world
                .query
                .session_detail(session.id.as_str())
                .expect("detail during grace");
            assert_eq!(detail.session.viewer_address, session.viewer.end.addr);
            assert_eq!(detail.session.state, "active");
        }
        let chosen = rng.below(count) as usize;
        let mut ended = sessions.remove(chosen);
        let accepted = world.accept(&ended.id, 1).expect("active during grace");
        let view = world
            .terminate
            .complete(accepted)
            .await
            .expect("termination during grace");
        assert_eq!(view.result, AdminTerminateOutcome::Terminated);
        assert_eq!(view.closed_session.close_cause, CloseCause::AdminTerminated);
        ended.join().await;
        let summary = world.query.summary();
        assert_eq!(summary.server.state, "shutdown_grace");
        assert_eq!(summary.counts.active, count - 1);
        assert_eq!(world.query.closed_sessions().items.len(), 1);
        for session in &mut sessions {
            session.transfer(b"still", b"relayed").await;
        }
        crate::fv::hit("094 094/B1");
        world
            .service
            .request_shutdown(&world.runtime, Duration::ZERO);
        for session in &mut sessions {
            session.join().await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_detail_is_bound_to_the_session_id() {
    let mut rng = FvRng(97);
    for _ in 0..cases(12) {
        let world = FvWorld::new(16);
        let mut live: Vec<(String, FvSession)> = Vec::new();
        let mut gone: Vec<(String, Id)> = Vec::new();
        for _ in 0..12 {
            let relay = format!("6{}", rng.below(3));
            match live.iter().position(|(used, _)| used == &relay) {
                None => {
                    let (viewer, server) = (rng.tcp_end(), rng.tcp_end());
                    let session = world.pair(&relay, Role::Server, viewer, server).await;
                    let reused = gone.iter().any(|(used, _)| used == &relay);
                    let detail = world
                        .query
                        .session_detail(session.id.as_str())
                        .expect("new session");
                    assert_eq!(detail.session.session_id, session.id.as_str());
                    assert_eq!(detail.session.viewer_address, viewer.addr);
                    assert_eq!(detail.session.target_address, server.addr);
                    for (_, old) in gone.iter().filter(|(used, _)| used == &relay) {
                        assert_ne!(old, &session.id);
                        assert_eq!(
                            world.query.session_detail(old.as_str()).err(),
                            Some(SessionQueryError::NotFound)
                        );
                    }
                    crate::fv::hit(if reused { "097 097/B1" } else { "097" });
                    live.push((relay, session));
                }
                Some(index) => {
                    // The id was listed just before the session ends by itself.
                    let (relay, mut session) = live.remove(index);
                    assert!(
                        world
                            .query
                            .sessions()
                            .items
                            .iter()
                            .any(|item| item.session_id == session.id.as_str())
                    );
                    session.end_eof().await;
                    assert_eq!(
                        world.query.session_detail(session.id.as_str()).err(),
                        Some(SessionQueryError::NotFound)
                    );
                    gone.push((relay, session.id.clone()));
                    crate::fv::hit("097");
                }
            }
            for (_, session) in &live {
                let detail = world
                    .query
                    .session_detail(session.id.as_str())
                    .expect("live session");
                assert_eq!(detail.session.viewer_address, session.viewer.end.addr);
                assert_eq!(detail.session.target_address, session.server.end.addr);
            }
        }
        let unknown = Id::from_block(u128::from(rng.next() | 1 << 63).to_be_bytes());
        assert_eq!(
            world.query.session_detail(unknown.as_str()).err(),
            Some(SessionQueryError::NotFound)
        );
        crate::fv::hit("097");
        for (_, session) in &mut live {
            session.end_eof().await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_addresses_stay_separate_from_waiting_to_closed() {
    let mut rng = FvRng(98);
    for case in 0..cases(48) {
        let world = FvWorld::new(4);
        let viewer = rng.end();
        let mut server = rng.end();
        if case % 4 == 0 {
            server = rng.tcp_end();
        }
        let first = if rng.flip() {
            Role::Viewer
        } else {
            Role::Server
        };
        let first_end = match first {
            Role::Viewer => viewer,
            Role::Server => server,
        };
        let (first_peer, first_task) = world.waiter(first, first_end, "7").await;
        let waiting = world.query.waiting().items;
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].role, first.as_str());
        assert_eq!(waiting[0].address, first_end.addr);
        assert_eq!(waiting[0].forwarded_ip, first_end.forwarded);
        assert_eq!(waiting[0].transport, first_end.transport.as_str());

        let (second, second_end) = match first {
            Role::Viewer => (Role::Server, server),
            Role::Server => (Role::Viewer, viewer),
        };
        let (prepared, second_peer) = world.connect(second, second_end, "ID:7").await;
        let owner = tokio::spawn(world.dispatch(prepared));
        until(|| !world.active_ids().is_empty()).await;
        assert!(world.query.waiting().items.is_empty());

        let id = world.active_ids().remove(0);
        let listed = world.query.sessions().items.remove(0);
        let detail = world.query.session_detail(id.as_str()).expect("detail");
        assert_eq!(detail.session, listed);
        assert_eq!(listed.viewer_address, viewer.addr);
        assert_eq!(listed.target_address, server.addr);
        assert_eq!(listed.viewer_forwarded_ip, viewer.forwarded);
        assert_eq!(listed.target_forwarded_ip, server.forwarded);
        assert_eq!(listed.viewer_transport, viewer.transport.as_str());
        assert_eq!(listed.target_transport, server.transport.as_str());

        let accepted = world.accept(&id, 0).expect("active");
        world.terminate.complete(accepted).await.expect("closed");
        let closed = world.query.closed_sessions().items.remove(0);
        assert_eq!(closed.viewer_address, viewer.addr);
        assert_eq!(closed.target_address, server.addr);
        assert_eq!(closed.viewer_forwarded_ip, viewer.forwarded);
        assert_eq!(closed.target_forwarded_ip, server.forwarded);
        assert_eq!(closed.viewer_transport, viewer.transport.as_str());
        assert_eq!(closed.target_transport, server.transport.as_str());
        first_task.await.expect("first").expect("handoff");
        owner.await.expect("owner").expect("session");
        drop((first_peer, second_peer));

        let proxied_and_direct = (viewer.forwarded.is_some() && server.transport == Transport::Tcp)
            || (server.forwarded.is_some() && viewer.transport == Transport::Tcp);
        crate::fv::hit(if proxied_and_direct {
            "098 098/B1"
        } else {
            "098"
        });
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_termination_touches_only_the_selected_session() {
    let mut rng = FvRng(103);
    for case in 0..cases(16) {
        let world = FvWorld::new(8);
        let count = 2 + case % 3;
        let mut sessions = Vec::new();
        for index in 0..count {
            let (viewer, server) = (rng.end(), rng.end());
            let waiter = if rng.flip() {
                Role::Viewer
            } else {
                Role::Server
            };
            sessions.push(
                world
                    .pair(&format!("8{index}"), waiter, viewer, server)
                    .await,
            );
        }
        let mut selected = sessions.remove(rng.below(count) as usize);
        let accepted = world.accept(&selected.id, 0).expect("active");
        let view = world.terminate.complete(accepted).await.expect("closed");
        assert_eq!(view.closed_session.session_id, selected.id);
        selected.join().await;
        let remaining = world.active_ids();
        assert_eq!(remaining.len(), sessions.len());
        for session in &mut sessions {
            assert!(remaining.contains(&session.id));
            session.transfer(b"forward", b"back").await;
            assert!(session.viewer.actions.lock().expect("actions").is_empty());
            assert!(session.server.actions.lock().expect("actions").is_empty());
            assert!(session.tasks.iter().any(|task| !task.is_finished()));
            let detail = world
                .query
                .session_detail(session.id.as_str())
                .expect("still active");
            assert_eq!(detail.session.state, "active");
        }
        assert_eq!(world.query.closed_sessions().items.len(), 1);
        crate::fv::hit(if count == 2 { "103 103/B1" } else { "103" });
        for session in &mut sessions {
            session.end_eof().await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_stale_termination_never_retargets() {
    let mut rng = FvRng(104);
    for case in 0..cases(12) {
        let world = FvWorld::new(8);
        let relay = format!("{}", 100 + rng.below(900));
        let (viewer, server) = (rng.tcp_end(), rng.tcp_end());
        let mut old = world.pair(&relay, Role::Server, viewer, server).await;
        if case % 2 == 0 {
            old.end_eof().await;
        } else {
            world.end_admin(&mut old).await;
        }
        let (viewer, server) = (rng.tcp_end(), rng.tcp_end());
        let mut new = world.pair(&relay, Role::Viewer, viewer, server).await;
        let audited = world.audits().len();
        assert!(world.accept(&old.id, 1).is_none(), "the old id is gone");
        assert_eq!(
            world.audits()[audited..],
            [(
                account(1),
                admin_peer(1),
                None,
                AdminTerminateOutcome::NotFound
            )]
        );
        settle().await;
        let detail = world
            .query
            .session_detail(new.id.as_str())
            .expect("new session stays");
        assert_eq!(detail.session.state, "active");
        new.transfer(b"new", b"session").await;
        assert!(new.viewer.actions.lock().expect("actions").is_empty());
        assert!(new.server.actions.lock().expect("actions").is_empty());
        crate::fv::hit("104 104/B1");
        new.end_eof().await;
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_every_accepted_termination_gets_an_outcome() {
    let mut rng = FvRng(105);
    for case in 0..cases(30) {
        let world = FvWorld::new(4);
        // 0 finishes cleanup, 1 loses the owner before it runs, 2 loses it
        // while the close is blocked.
        let variant = case % 3;
        let viewer = rng.end();
        let mut server = rng.end();
        server.block_close = variant == 2;
        let mut session = world.pair("5", Role::Server, viewer, server).await;
        let requests = 1 + rng.below(3) as usize;
        let accepted: Vec<_> = (0..requests)
            .map(|admin| world.accept(&session.id, admin).expect("active"))
            .collect();
        match variant {
            0 => {}
            1 => session.abort_owner().await,
            _ => {
                tokio::time::advance(Duration::from_millis(rng.below(1900))).await;
                settle().await;
                session.abort_owner().await;
            }
        }
        for accepted in accepted {
            let outcome =
                tokio::time::timeout(Duration::from_secs(60), world.terminate.complete(accepted))
                    .await
                    .expect("every waiter is answered");
            assert_eq!(outcome.is_ok(), variant == 0);
        }
        session.join().await;
        assert!(world.query.sessions().items.is_empty());
        crate::fv::hit(if variant == 0 { "105" } else { "105 105/B1" });
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_success_waits_for_confirmed_cleanup() {
    let mut rng = FvRng(106);
    for case in 0..cases(30) {
        let world = FvWorld::new(4);
        // 0 closes promptly, 1 times out after E, 2 loses the owner while waiting.
        let variant = case % 3;
        let viewer = rng.end();
        let mut server = rng.end();
        server.block_close = variant != 0;
        let mut session = world.pair("6", Role::Viewer, viewer, server).await;
        let accepted = world.accept(&session.id, 0).expect("active");
        let mut wait = pin!(world.terminate.complete(accepted));
        assert!(
            poll_now(wait.as_mut()).is_pending(),
            "nothing is cleaned yet"
        );
        if variant != 0 {
            let part = 1 + rng.below(1990);
            tokio::time::advance(Duration::from_millis(part)).await;
            settle().await;
            assert!(
                poll_now(wait.as_mut()).is_pending(),
                "close is still blocked"
            );
            assert_eq!(world.active_ids(), [session.id.clone()]);
            assert_eq!(world.budget.current(), 2);
            assert!(
                !world
                    .events()
                    .iter()
                    .any(|event| matches!(event, Event::SessionClosed { .. }))
            );
        }
        if variant == 2 {
            session.abort_owner().await;
            assert!(wait.await.is_err(), "a lost owner is not a success");
        } else {
            let view = wait.await.expect("confirmed cleanup");
            assert!(world.active_ids().is_empty());
            assert_eq!(world.budget.current(), 0);
            assert_eq!(
                view.closed_session.close_cause,
                if variant == 0 {
                    CloseCause::AdminTerminated
                } else {
                    CloseCause::CloseTimeout
                }
            );
        }
        session.join().await;
        crate::fv::hit(if variant == 2 { "106 106/B1" } else { "106" });
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_initiator_and_joiners_are_told_apart() {
    let mut rng = FvRng(107);
    for _ in 0..cases(24) {
        let world = FvWorld::new(4);
        let (viewer, server) = (rng.end(), rng.end());
        let mut session = world.pair("7", Role::Server, viewer, server).await;
        let requests = 2 + rng.below(3) as usize;
        let start = rng.below(4) as usize;
        let admins: Vec<usize> = (0..requests).map(|index| (start + index) % 4).collect();
        let accepted: Vec<_> = admins
            .iter()
            .map(|&admin| world.accept(&session.id, admin).expect("active"))
            .collect();
        // Completion order is independent of acceptance order.
        let mut order: Vec<usize> = (0..requests).collect();
        order.rotate_left(rng.below(requests as u64) as usize);
        let mut accepted: Vec<_> = accepted.into_iter().map(Some).collect();
        let mut summaries = Vec::new();
        for index in order {
            let view = world
                .terminate
                .complete(accepted[index].take().expect("once"))
                .await
                .expect("cleanup");
            assert_eq!(
                view.result,
                if index == 0 {
                    AdminTerminateOutcome::Terminated
                } else {
                    AdminTerminateOutcome::AlreadyClosed
                }
            );
            summaries.push(view.closed_session);
        }
        assert!(
            summaries
                .iter()
                .all(|summary| Arc::ptr_eq(summary, &summaries[0]))
        );
        session.join().await;
        crate::fv::hit("107 107/B1");
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_admin_audit_names_the_actor_and_outcome() {
    let mut rng = FvRng(117);
    for case in 0..cases(32) {
        let world = FvWorld::new(4);
        // 0 normal cleanup, 1 owner lost during cleanup, 2 the initiating HTTP
        // request is cancelled, 3 cleanup exceeds E.
        let variant = case % 4;
        let viewer = rng.end();
        let mut server = rng.end();
        server.block_close = variant == 1 || variant == 3;
        let mut session = world.pair("8", Role::Server, viewer, server).await;
        let requests = 1 + rng.below(3) as usize;
        let start = rng.below(4) as usize;
        let admins: Vec<usize> = (0..requests).map(|index| (start + index) % 4).collect();
        let mut accepted: Vec<_> = admins
            .iter()
            .map(|&admin| world.accept(&session.id, admin).expect("active"))
            .collect();
        if variant == 1 {
            tokio::time::advance(Duration::from_millis(rng.below(1900))).await;
            settle().await;
            session.abort_owner().await;
        }
        if variant == 2 {
            drop(accepted.remove(0));
        }
        for accepted in accepted {
            let _ = world.terminate.complete(accepted).await;
        }
        session.join().await;
        settle().await;

        let expected: Vec<_> = admins
            .iter()
            .enumerate()
            .map(|(index, &admin)| {
                let result = if variant == 1 {
                    AdminTerminateOutcome::Failed
                } else if index == 0 {
                    AdminTerminateOutcome::Terminated
                } else {
                    AdminTerminateOutcome::AlreadyClosed
                };
                (
                    account(admin),
                    admin_peer(admin),
                    Some(session.id.clone()),
                    result,
                )
            })
            .collect();
        let audits = world.audits();
        assert_eq!(audits.len(), expected.len(), "one audit per request");
        for audit in &expected {
            assert!(audits.contains(audit), "missing {audit:?} in {audits:?}");
        }
        let events = world.events();
        let closed_at = events
            .iter()
            .position(|event| matches!(event, Event::SessionClosed { .. }))
            .expect("closed event");
        let initiated_at = events
            .iter()
            .position(|event| {
                matches!(event, Event::AdminTerminate { admin_account, .. }
                    if admin_account == &account(admins[0]))
            })
            .expect("initiator audit");
        assert!(closed_at < initiated_at);
        let Event::SessionClosed {
            session_id,
            close_cause,
            admin_account,
            ..
        } = &events[closed_at]
        else {
            unreachable!();
        };
        assert_eq!(session_id, &session.id);
        assert_eq!(
            admin_account.as_ref(),
            (*close_cause == CloseCause::AdminTerminated)
                .then(|| account(admins[0]))
                .as_ref()
        );
        assert_eq!(
            *close_cause,
            if variant == 3 {
                CloseCause::CloseTimeout
            } else {
                CloseCause::AdminTerminated
            }
        );

        let audited = audits.len();
        assert!(world.accept(&session.id, 0).is_none());
        assert_eq!(
            world.audits()[audited..],
            [(
                account(0),
                admin_peer(0),
                None,
                AdminTerminateOutcome::NotFound
            )]
        );
        crate::fv::hit(if variant == 1 || requests >= 2 {
            "117 117/B1"
        } else {
            "117"
        });
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_recent_list_keeps_the_newest_with_matching_metadata() {
    let mut rng = FvRng(111);
    for case in 0..cases(30) {
        let limit = (case % 5) as usize;
        let world = FvWorld::new(limit);
        assert_eq!(world.query.closed_sessions().max_entries, limit as u64);
        let count = limit + 1 + rng.below(4) as usize;
        // Every session starts 200 s behind, so later corrections can move
        // end times both ways without reaching the start time.
        world.clock.wall_shift_ms.store(-200_000, Ordering::SeqCst);
        let mut open = Vec::new();
        for index in 0..count {
            let (viewer, server) = (rng.end(), rng.end());
            open.push(
                world
                    .pair(&format!("{}", 200 + index), Role::Server, viewer, server)
                    .await,
            );
        }
        // (end time, id, viewer address), newest end time first. The contract
        // leaves equal end times unordered, so every end time is distinct.
        let mut model: Vec<(SystemTime, Id, SocketAddr)> = Vec::new();
        let mut unused: Vec<i64> = (-100..100).map(|second| second * 1000).collect();
        // One close per case is corrected back past its own start.
        let before_start = rng.below(count as u64) as usize;
        while !open.is_empty() {
            let clamped = count - open.len() == before_start;
            let mut session = open.remove(rng.below(open.len() as u64) as usize);
            let previous = world.clock.wall_shift_ms.load(Ordering::SeqCst);
            let shift = if clamped {
                -300_000
            } else {
                unused.swap_remove(rng.below(unused.len() as u64) as usize)
            };
            world.clock.wall_shift_ms.store(shift, Ordering::SeqCst);
            let started = world
                .query
                .session_detail(session.id.as_str())
                .expect("active")
                .session
                .started_at;
            // The end time is never earlier than the start time.
            let ended = world.clock.wall().max(started);
            world.end_admin(&mut session).await;

            let was_full = model.len() == limit;
            let position = model
                .iter()
                .position(|(other, _, _)| *other < ended)
                .unwrap_or(model.len());
            model.insert(
                position,
                (ended, session.id.clone(), session.viewer.end.addr),
            );
            model.truncate(limit);

            let listed = world.query.closed_sessions().items;
            assert_eq!(listed.len(), model.len());
            for (item, (ended, id, address)) in listed.iter().zip(&model) {
                assert_eq!(item.session_id, id.as_str());
                assert_eq!(item.ended_at, *ended);
                assert_eq!(item.viewer_address, *address);
            }
            {
                let state = world.runtime.lock();
                assert_eq!(state.recent_metadata.len(), model.len());
                assert!(
                    model
                        .iter()
                        .all(|(_, id, _)| state.recent_metadata.contains_key(id))
                );
            }
            let corrected_back = shift < previous;
            crate::fv::hit(if limit == 0 || (was_full && corrected_back) {
                "111 111/B1"
            } else {
                "111"
            });
            crate::fv::hit(if was_full { "112 112/B1" } else { "112" });
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_closed_record_keeps_endpoints_and_monotonic_duration() {
    let mut rng = FvRng(113);
    for case in 0..cases(36) {
        let world = FvWorld::new(4);
        // 0 and 1 end by administrator, 2 ends by itself.
        let variant = case % 3;
        let mode1 = case % 4 == 3;
        let viewer = rng.end();
        let mut session = if mode1 {
            world.mode1(viewer).await
        } else {
            let server = rng.end();
            world.pair("9", Role::Viewer, viewer, server).await
        };
        let active = world
            .query
            .session_detail(session.id.as_str())
            .expect("active")
            .session;
        assert_eq!(active.viewer_forwarded_ip, session.viewer.end.forwarded);
        assert_eq!(active.target_forwarded_ip, session.server.end.forwarded);
        let lived = Duration::from_millis(rng.below(100_000));
        tokio::time::advance(lived).await;
        let shift = rng.below(1_000_000) as i64 - 500_000;
        world.clock.wall_shift_ms.store(shift, Ordering::SeqCst);

        let summary = if variant == 2 {
            session.end_eof().await;
            None
        } else {
            let accepted = world.accept(&session.id, 0).expect("active");
            let view = world.terminate.complete(accepted).await.expect("closed");
            session.join().await;
            Some(view.closed_session)
        };
        let listed = world.query.closed_sessions().items.remove(0);
        assert_eq!(listed.session_id, session.id.as_str());
        assert_eq!(listed.duration_ms, lived.as_millis() as u64);
        assert_eq!(world.logged_duration(&session.id), listed.duration_ms);
        assert_eq!(listed.viewer_address, active.viewer_address);
        assert_eq!(listed.target_address, active.target_address);
        assert_eq!(listed.viewer_forwarded_ip, active.viewer_forwarded_ip);
        assert_eq!(listed.target_forwarded_ip, active.target_forwarded_ip);
        assert_eq!(listed.viewer_transport, active.viewer_transport);
        assert_eq!(listed.target_transport, active.target_transport);
        if let Some(summary) = &summary {
            assert_eq!(summary.session_id, session.id);
            assert_eq!(
                milliseconds(summary.duration),
                listed.duration_ms,
                "response and list agree"
            );
            assert_eq!(summary.viewer_address, active.viewer_address);
            assert_eq!(summary.target_address, active.target_address);
            assert_eq!(summary.viewer_forwarded_ip, active.viewer_forwarded_ip);
            assert_eq!(summary.target_forwarded_ip, active.target_forwarded_ip);
            assert_eq!(summary.viewer_transport.as_str(), active.viewer_transport);
            assert_eq!(summary.target_transport.as_str(), active.target_transport);
        }
        let boundary = summary.is_some() && shift < 0 && active.viewer_forwarded_ip.is_some();
        crate::fv::hit(if boundary { "113 113/B1" } else { "113" });
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_empty_lists_differ_from_failed_queries() {
    let mut rng = FvRng(365);
    let world = FvWorld::new(4);
    for case in 0..cases(96) {
        assert!(world.query.waiting().items.is_empty());
        assert!(world.query.sessions().items.is_empty());
        assert!(world.query.closed_sessions().items.is_empty());
        let (id, expected) = match case % 4 {
            0 => (
                Id::from_block(u128::from(rng.next()).to_be_bytes())
                    .as_str()
                    .to_owned(),
                SessionQueryError::NotFound,
            ),
            1 => (
                "a".repeat(1 + rng.below(64) as usize),
                SessionQueryError::NotFound,
            ),
            2 => (
                "a".repeat(65 + rng.below(64) as usize),
                SessionQueryError::InvalidId,
            ),
            _ => {
                let bad = ['/', '.', ' ', '%', '!', '\0', 'é'][rng.below(7) as usize];
                let mut id = "b".repeat(rng.below(20) as usize);
                id.insert(rng.below(id.len() as u64 + 1) as usize, bad);
                (id, SessionQueryError::InvalidId)
            }
        };
        assert_eq!(
            world.query.session_detail(&id).err(),
            Some(expected),
            "{id:?}"
        );
        crate::fv::hit("365");
    }
    assert_eq!(
        world.query.session_detail("").err(),
        Some(SessionQueryError::InvalidId)
    );
}

#[tokio::test(start_paused = true)]
async fn fv_query_closed_list_reports_cause_and_final_bytes() {
    let mut rng = FvRng(368);
    let world = FvWorld::new(64);
    let mut expected: Vec<(Id, &str, u64, u64)> = Vec::new();
    for case in 0..cases(30).min(60) {
        let variant = case % 3;
        let (viewer, server) = (rng.end(), rng.end());
        let mut session = world.pair("11", Role::Server, viewer, server).await;
        let mut totals = (0, 0);
        for _ in 0..rng.below(4) {
            let forward = vec![0x5a; rng.below(700) as usize];
            let back = vec![0xa5; rng.below(700) as usize];
            session.transfer(&forward, &back).await;
            totals.0 += forward.len() as u64;
            totals.1 += back.len() as u64;
        }
        settle().await;
        // Distinct end times: the contract leaves equal ones unordered.
        tokio::time::advance(Duration::from_millis(1 + rng.below(1000))).await;
        let cause = match variant {
            0 => {
                session.end_eof().await;
                "peer_eof"
            }
            1 => {
                let broken = if rng.flip() {
                    &mut session.viewer
                } else {
                    &mut session.server
                };
                *broken.fail.lock().expect("failure switch") = Some(ConnectionErrorKind::IoError);
                // Wakes the pending read; the byte is never relayed.
                broken.stream.write_all(b"x").await.expect("wake");
                session.join().await;
                "connection_error"
            }
            _ => {
                world.end_admin(&mut session).await;
                "admin_terminated"
            }
        };
        expected.insert(0, (session.id.clone(), cause, totals.0, totals.1));
        let listed = world.query.closed_sessions().items;
        assert_eq!(listed.len(), expected.len());
        for (item, (id, cause, forward, back)) in listed.iter().zip(&expected) {
            assert_eq!(item.session_id, id.as_str());
            assert_eq!(item.close_cause, *cause);
            assert_eq!(item.bytes_viewer_to_target, *forward);
            assert_eq!(item.bytes_target_to_viewer, *back);
        }
        crate::fv::hit("368");
    }
}

#[tokio::test(start_paused = true)]
async fn fv_query_started_termination_keeps_its_close_timeout() {
    let mut rng = FvRng(240);
    for case in 0..cases(16) {
        let world = FvWorld::new(4);
        let old = Duration::from_millis(500 + rng.below(3000));
        let new = if case % 2 == 0 {
            old + Duration::from_millis(100 + rng.below(5000))
        } else {
            Duration::from_millis(20 + rng.below(400))
        };
        world
            .settings
            .change(|settings| settings.timeouts.close = old);
        let mut sessions = Vec::new();
        for relay in ["12", "13"] {
            let viewer = rng.end();
            let mut server = rng.end();
            server.block_close = true;
            sessions.push(world.pair(relay, Role::Server, viewer, server).await);
        }
        let mut second = sessions.pop().expect("second");
        let mut first = sessions.pop().expect("first");
        for (session, limit, change) in [(&mut first, old, true), (&mut second, new, false)] {
            let accepted = world.accept(&session.id, 0).expect("active");
            settle().await;
            if change {
                world
                    .settings
                    .change(|settings| settings.timeouts.close = new);
            }
            let mut wait = pin!(world.terminate.complete(accepted));
            assert!(poll_now(wait.as_mut()).is_pending());
            tokio::time::advance(limit - Duration::from_millis(3)).await;
            settle().await;
            assert!(poll_now(wait.as_mut()).is_pending(), "E is {limit:?}");
            tokio::time::advance(Duration::from_millis(6)).await;
            settle().await;
            let Poll::Ready(view) = poll_now(wait.as_mut()) else {
                panic!("cleanup is forced after {limit:?}");
            };
            assert_eq!(
                view.expect("forced cleanup").closed_session.close_cause,
                CloseCause::CloseTimeout
            );
            session.join().await;
        }
        crate::fv::hit("240 240/B1");
    }
}
