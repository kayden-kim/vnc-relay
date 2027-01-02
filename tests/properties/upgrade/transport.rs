// attach: crates/adapters/src/websocket.rs::tests
//! Generated socket sequences over the real `upgrade`, `connection`, and
//! `WsEntryPoint` (FV-042..045, FV-048, FV-050, FV-053, FV-060, FV-206,
//! FV-236). Sockets are loopback; U, stop, socket errors, and a full send
//! buffer are produced with the clock, the event sink, and the sockets
//! themselves. Expected values follow websocket-relay-v2 §1.1 and §1.9.

use super::fv_upgrade_policy::{
    NOW, PEER, Rng, Version, allow, base, both, claims, offer, request, role_ticket, rounds,
    versioned_request,
};
use super::*;

use std::io::{Read as _, Write as _};
use std::pin::pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use socket2::SockRef;
use tokio::io::AsyncReadExt;
use vnc_relay_application::events::RejectReason;
use vnc_relay_application::metrics::Metrics;
use vnc_relay_application::relay::RelayRuntimeConfig;
use vnc_relay_application::settings::Settings;
use vnc_relay_testkit::ticket::Signer;

use crate::crypto::{RelayIdKey, SessionIdKey};

const LIMIT: Duration = Duration::from_secs(10);
const LONG_U: Duration = Duration::from_secs(60);

type SinkHook = Box<dyn FnMut(&Event) + Send>;

#[derive(Default)]
struct Sink {
    events: Mutex<Vec<Event>>,
    hook: Mutex<Option<SinkHook>>,
}

impl Sink {
    fn count(&self, matches: impl Fn(&Event) -> bool) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|event| matches(event))
            .count()
    }

    fn find<T>(&self, pick: impl Fn(&Event) -> Option<T>) -> Option<T> {
        self.events.lock().unwrap().iter().find_map(pick)
    }

    async fn wait_for(&self, count: usize, matches: impl Fn(&Event) -> bool) {
        tokio::time::timeout(LIMIT, async {
            while self.count(&matches) < count {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("the expected event is recorded");
    }
}

impl EventSink for Sink {
    fn record(&self, event: &Event) {
        if let Some(hook) = self.hook.lock().unwrap().as_mut() {
            hook(event);
        }
        self.events.lock().unwrap().push(event.clone());
    }
}

/// Real monotonic time and a fixed wall clock. `stall` delays one wall read,
/// which happens in the middle of a ticket judgment.
struct WallClock {
    start: std::time::Instant,
    stall: Mutex<Option<Duration>>,
}

impl Clock for WallClock {
    fn monotonic(&self) -> Duration {
        self.start.elapsed()
    }

    fn wall(&self) -> SystemTime {
        let stall = self.stall.lock().unwrap().take();
        if let Some(stall) = stall {
            std::thread::sleep(stall);
        }
        UNIX_EPOCH + Duration::from_secs(NOW)
    }
}

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tls")
        .join(name)
}

struct World {
    cell: Arc<Cell<tokio_rustls::TlsAcceptor>>,
    sink: Arc<Sink>,
    clock: Arc<WallClock>,
    shared: Arc<WsShared>,
}

impl World {
    fn new(mut settings: Settings, tls: bool) -> Self {
        settings.limits.relay_connections = 64;
        settings.limits.waiting = 32;
        settings.timeouts.close = Duration::from_millis(50);
        settings.timeouts.tls_upgrade = LONG_U;
        let acceptor = tls.then(|| {
            crate::tls::load_acceptor(
                &fixture("server-chain.pem"),
                &fixture("server-key-p256.pem"),
            )
            .unwrap()
        });
        let cell = Arc::new(Cell::new(ReloadSnapshot::new(
            candidate(settings),
            acceptor,
            None,
        )));
        let source: Arc<dyn vnc_relay_application::reload::ports::RuntimeSettingsSource> =
            cell.clone();
        let budget = ConnectionBudget::new();
        let runtime = Arc::new(RelayRuntime::new(
            TcpTargetGateway::new(source.clone()),
            Arc::new(RelayIdKey::generate().unwrap()),
            Arc::new(SessionIdKey::generate().unwrap()),
            budget.clone(),
            ConnectionBudget::new(),
            RelayRuntimeConfig { recent_closed: 8 },
            source.clone(),
        ));
        let clock = Arc::new(WallClock {
            start: std::time::Instant::now(),
            stall: Mutex::new(None),
        });
        let sink = Arc::new(Sink::default());
        let service = Arc::new(RelayService::new(
            vnc_relay_domain::handshake::Policy {
                mode1_enabled: true,
                mode2_enabled: true,
            },
            source,
            clock.clone(),
            sink.clone(),
            Arc::new(Metrics::new(clock.as_ref())),
        ));
        let shared = Arc::new(WsShared {
            tls: tls.then(|| TlsSource::wss(cell.clone())),
            log: sink.clone(),
            policy: WsPolicy {
                accept: AcceptPolicy {
                    allow: AllowSource::ws(cell.clone()),
                    relay_budget: budget,
                },
                ticket_uses: Arc::default(),
                started_at: UNIX_EPOCH + Duration::from_secs(NOW - 100),
            },
            service,
            runtime,
            clock: clock.clone(),
        });
        Self {
            cell,
            sink,
            clock,
            shared,
        }
    }

    fn replace(&self, mut settings: Settings) {
        settings.limits.relay_connections = 64;
        settings.limits.waiting = 32;
        settings.timeouts.close = Duration::from_millis(50);
        settings.timeouts.tls_upgrade = LONG_U;
        self.cell
            .replace(ReloadSnapshot::new(candidate(settings), None, None));
    }

    fn records(&self) -> usize {
        self.shared.policy.ticket_uses.lock().unwrap().len()
    }

    fn nothing_registered(&self) -> bool {
        let snapshot = self.shared.runtime.snapshot(self.clock.as_ref());
        snapshot.waiting.is_empty()
            && snapshot.active.is_empty()
            && self
                .sink
                .count(|event| matches!(event, Event::WaitingRegistered { .. }))
                == 0
    }

    /// Serves the WS entry point on loopback until the guard is dropped.
    async fn serve(&self) -> Served {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (stop, stopped) = watch::channel(false);
        let entry = WsEntryPoint::new(
            ListenerKind::Ws,
            listener,
            None,
            self.shared.policy.clone(),
            self.shared.service.clone(),
            self.shared.runtime.clone(),
            self.shared.clock.clone(),
        );
        tokio::spawn(entry.run(self.sink.clone(), stopped));
        Served {
            addr,
            stop,
            service: self.shared.service.clone(),
            runtime: self.shared.runtime.clone(),
        }
    }
}

struct Served {
    addr: std::net::SocketAddr,
    stop: watch::Sender<bool>,
    service: Arc<RelayService>,
    runtime: Arc<RelayRuntime<TcpTargetGateway>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.service.request_shutdown(&self.runtime, Duration::ZERO);
        self.stop.send_replace(true);
    }
}

/// A connected loopback pair: the server side in tokio, the client blocking.
fn pair() -> (TcpStream, std::net::TcpStream) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    server.set_nonblocking(true).unwrap();
    client.set_read_timeout(Some(LIMIT)).unwrap();
    (TcpStream::from_std(server).unwrap(), client)
}

/// A second handle on the server socket, for filling its send path.
fn second_handle(server: TcpStream) -> (TcpStream, std::net::TcpStream) {
    let server = server.into_std().unwrap();
    let handle = server.try_clone().unwrap();
    (TcpStream::from_std(server).unwrap(), handle)
}

/// Fills the server's send path until not one more byte fits, so the next
/// write stays pending until the client reads. Returns the filler length.
fn fill(server: &std::net::TcpStream, client: &std::net::TcpStream) -> usize {
    SockRef::from(server).set_send_buffer_size(4096).unwrap();
    SockRef::from(client).set_recv_buffer_size(4096).unwrap();
    let chunk = [0x55_u8; 4096];
    let mut total = 0;
    loop {
        let before = total;
        for size in [4096, 256, 1] {
            loop {
                let mut socket = server;
                match socket.write(&chunk[..size]) {
                    Ok(count) => total += count,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) => panic!("filling the socket: {error}"),
                }
                assert!(total < 64 * 1024 * 1024, "the send buffer never filled");
            }
        }
        if total == before {
            return total;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// Reads until the server closes; panics if it keeps the socket open.
fn drain(client: &mut std::net::TcpStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        match client.read(&mut chunk) {
            Ok(0) => return bytes,
            Ok(count) => bytes.extend_from_slice(&chunk[..count]),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
                ) =>
            {
                return bytes;
            }
            Err(error) => panic!("the server keeps the connection: {error}"),
        }
    }
}

fn skip(client: &mut std::net::TcpStream, mut count: usize) {
    let mut chunk = [0; 4096];
    while count > 0 {
        let size = count.min(chunk.len());
        client.read_exact(&mut chunk[..size]).unwrap();
        count -= size;
    }
}

fn read_head_blocking(client: &mut std::net::TcpStream) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        client.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    String::from_utf8(head).unwrap()
}

fn accepted(client: &std::net::TcpStream, upgrade: Duration, age: Duration) -> Accepted {
    let settings = base();
    let peer_addr = client.local_addr().unwrap();
    Accepted {
        conn_id: vnc_relay_domain::conn_id::ConnId::next(),
        listener: ListenerKind::Ws,
        peer_ip: PeerIp::new(peer_addr.ip()),
        at: Instant::now().checked_sub(age).unwrap(),
        peer_addr,
        accepted_wall: SystemTime::now(),
        settings: AcceptedSettings {
            upgrade,
            ..AcceptedSettings::from_settings(&settings)
        },
    }
}

/// Masked binary frames of at most 125 payload bytes.
fn frames(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in data.chunks(125) {
        out.extend([0x82, 0x80 | chunk.len() as u8, 1, 2, 3, 4]);
        out.extend(
            chunk
                .iter()
                .enumerate()
                .map(|(i, byte)| byte ^ [1, 2, 3, 4][i % 4]),
        );
    }
    out
}

fn initial(rid: &str) -> Vec<u8> {
    let mut message = format!("ID:{rid}").into_bytes();
    message.resize(250, 0);
    frames(&message)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Ticketed,
    NotFound,
    Method,
    Version,
    Origin,
    Protocol,
    Missing,
    Expired,
    Denied,
    NotAllowed,
    Forwarded,
    TooLarge,
}

const KINDS: [Kind; 13] = [
    Kind::Plain,
    Kind::Ticketed,
    Kind::NotFound,
    Kind::Method,
    Kind::Version,
    Kind::Origin,
    Kind::Protocol,
    Kind::Missing,
    Kind::Expired,
    Kind::Denied,
    Kind::NotAllowed,
    Kind::Forwarded,
    Kind::TooLarge,
];

/// Settings, request bytes, and the contract status for one kind of request.
fn scenario(kind: Kind, signer: &Signer, jti: &str) -> (Settings, Vec<u8>, u16) {
    let mut settings = base();
    if matches!(kind, Kind::Ticketed | Kind::Missing | Kind::Expired) {
        settings.relay.ticket.viewer = role_ticket(Role::Viewer, signer);
    }
    let text = String::from_utf8(request(Role::Viewer, &[])).unwrap();
    let (bytes, status) = match kind {
        Kind::Plain => (text.into_bytes(), 101),
        Kind::Ticketed | Kind::Expired => {
            let mut payload = claims(Role::Viewer, jti);
            if kind == Kind::Expired {
                payload["iat"] = serde_json::json!(NOW - 40);
                payload["exp"] = serde_json::json!(NOW - 5);
            }
            let status = if kind == Kind::Expired { 401 } else { 101 };
            (
                request(Role::Viewer, &[offer(&signer.sign(&payload))]),
                status,
            )
        }
        Kind::NotFound => (
            text.replace("/relay/viewer", "/relay/other").into_bytes(),
            404,
        ),
        Kind::Method => (text.replace("GET ", "PUT ").into_bytes(), 405),
        Kind::Version => (text.replace("Version: 13", "Version: 8").into_bytes(), 426),
        Kind::Origin => (
            request(Role::Viewer, &["Origin: https://bad.example".into()]),
            403,
        ),
        Kind::Protocol => (
            request(Role::Viewer, &["Sec-WebSocket-Protocol: json".into()]),
            400,
        ),
        Kind::Missing => (text.into_bytes(), 401),
        Kind::Denied => {
            settings.relay.deny = vnc_relay_domain::deny_list::DenyList::new(vec![
                vnc_relay_domain::deny_list::DenyEntry::new(
                    PEER.into(),
                    vnc_relay_domain::allow_list::IpItem::parse(PEER).unwrap(),
                ),
            ]);
            (text.into_bytes(), 403)
        }
        Kind::NotAllowed => {
            settings.relay.ws.viewer.allow = Some(allow(&["192.0.2.1"]));
            (text.into_bytes(), 403)
        }
        Kind::Forwarded => {
            settings.relay.ws.trusted_proxies = allow(&[PEER]);
            (text.into_bytes(), 400)
        }
        Kind::TooLarge => (vec![b'a'; 16 * 1024], 400),
    };
    (settings, bytes, status)
}

/// How U stands while one request is answered.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Deadline {
    /// Just accepted.
    Fresh,
    /// Half of U has passed since accept.
    Partial,
    /// U passed, counted from accept, before the request is handled.
    Over,
    /// U passes while the ticket is judged.
    JudgeStall,
    /// U passes after the judgment, while `ticket_accepted` is logged.
    LogStall,
}

#[tokio::test]
async fn fv_upgrade_no_answer_starts_once_u_has_passed() {
    let signer = Signer::generate();
    let mut rng = Rng(0x0043_0000_0000_0001);
    for round in 0..rounds(2, 10) {
        let mut cases = Vec::new();
        for kind in KINDS {
            for deadline in [Deadline::Fresh, Deadline::Partial, Deadline::Over] {
                cases.push((kind, deadline));
            }
        }
        cases.push((Kind::Ticketed, Deadline::JudgeStall));
        cases.push((Kind::Expired, Deadline::JudgeStall));
        cases.push((Kind::Ticketed, Deadline::LogStall));
        for (kind, deadline) in cases {
            let (settings, bytes, status) = scenario(kind, &signer, &format!("u-{round}"));
            let world = World::new(settings, false);
            let (server, mut client) = pair();
            client.write_all(&bytes).unwrap();
            let u = Duration::from_millis(10_000 + rng.below(20_000) as u64);
            let stall = Duration::from_millis(250);
            let (u, age) = match deadline {
                Deadline::Fresh => (u, Duration::ZERO),
                Deadline::Partial => (u, u / 2),
                Deadline::Over => {
                    let past = if round % 2 == 0 { 0 } else { rng.below(5_000) };
                    (u, u + Duration::from_millis(past as u64))
                }
                Deadline::JudgeStall | Deadline::LogStall => {
                    (Duration::from_millis(150), Duration::ZERO)
                }
            };
            if deadline == Deadline::JudgeStall {
                *world.clock.stall.lock().unwrap() = Some(stall);
            }
            let logged = Arc::new(AtomicUsize::new(0));
            if deadline == Deadline::LogStall {
                let logged = Arc::clone(&logged);
                *world.sink.hook.lock().unwrap() = Some(Box::new(move |event| {
                    if matches!(event, Event::TicketAccepted { .. }) {
                        logged.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(stall);
                    }
                }));
            }
            let conn = accepted(&client, u, age);
            let mut wire = Wire::Plain(server);
            let step = upgrade(&mut wire, &conn, &world.shared, &mut None, &mut None)
                .await
                .unwrap();
            drop(wire);
            let answer = drain(&mut client);
            let case = format!("{kind:?} {deadline:?} {u:?} {age:?}");
            if matches!(deadline, Deadline::Fresh | Deadline::Partial) {
                let line = format!("HTTP/1.1 {status} ");
                assert!(answer.starts_with(line.as_bytes()), "{case}: {answer:?}");
                match step {
                    Step::Switched { .. } => assert_eq!(status, 101, "{case}"),
                    Step::Refused => assert_ne!(status, 101, "{case}"),
                    _ => panic!("{case}: no answer step"),
                }
                crate::fv::hit("043 206");
            } else {
                assert!(matches!(step, Step::TimedOut), "{case}");
                assert!(answer.is_empty(), "{case}: {answer:?}");
                if deadline == Deadline::Over {
                    crate::fv::hit("043 206");
                } else {
                    assert!(world.clock.stall.lock().unwrap().is_none(), "{case}");
                    if deadline == Deadline::LogStall {
                        assert_eq!(logged.load(Ordering::SeqCst), 1, "{case}");
                    }
                    crate::fv::hit("043 043/B1 206 206/B1");
                }
            }
        }
    }
}

/// OPS-050: the age is between the two limits. A fresh accept and one
/// retained across the same reload must therefore give opposite answers.
#[tokio::test]
async fn fv_upgrade_replacing_u_does_not_retime_an_accepted_connection() {
    for role in [Role::Viewer, Role::Server] {
        for (old, new) in [(1, 30), (30, 1)] {
            let world = World::new(base(), false);
            let mut settings = base();
            settings.timeouts.tls_upgrade = Duration::from_secs(old);
            world
                .cell
                .replace(ReloadSnapshot::new(candidate(settings.clone()), None, None));
            let age = Duration::from_secs(5);
            let (first, client) = pair();
            let mut before = accepted(&client, Duration::ZERO, age);
            before.settings = AcceptedSettings::from_settings(&world.cell.current().settings);
            settings.timeouts.tls_upgrade = Duration::from_secs(new);
            world
                .cell
                .replace(ReloadSnapshot::new(candidate(settings), None, None));
            let (second, next) = pair();
            let mut after = accepted(&next, Duration::ZERO, age);
            after.settings = AcceptedSettings::from_settings(&world.cell.current().settings);
            for (server, mut client, conn, limit) in
                [(first, client, before, old), (second, next, after, new)]
            {
                client.write_all(&request(role, &[])).unwrap();
                let mut wire = Wire::Plain(server);
                let step = upgrade(&mut wire, &conn, &world.shared, &mut None, &mut None)
                    .await
                    .unwrap();
                drop(wire);
                let answer = drain(&mut client);
                if limit == 1 {
                    assert!(matches!(step, Step::TimedOut));
                    assert!(answer.is_empty());
                } else {
                    assert!(matches!(step, Step::Switched { .. }));
                    assert!(answer.starts_with(b"HTTP/1.1 101 "));
                }
                crate::fv::hit("239");
            }
        }
    }
}

#[tokio::test]
async fn fv_upgrade_hands_over_only_after_the_101_is_written() {
    let signer = Signer::generate();
    let mut rng = Rng(0x0044_0000_0000_0001);
    for round in 0..rounds(4, 24) {
        let ticketed = round % 2 == 0;
        let kind = if ticketed {
            Kind::Ticketed
        } else {
            Kind::Plain
        };
        let (settings, mut bytes, _) = scenario(kind, &signer, &format!("flush-{round}"));
        let world = World::new(settings, false);
        // First-frame bytes pipelined with the head.
        let follow = initial("0123")[..1 + rng.below(250)].to_vec();
        bytes.extend_from_slice(&follow);
        let (server, mut client) = pair();
        client.write_all(&bytes).unwrap();
        let (server, handle) = second_handle(server);
        let filler = fill(&handle, &client);
        let conn = accepted(&client, LONG_U, Duration::ZERO);
        let mut wire = Wire::Plain(server);
        let (mut role, mut forwarded) = (None, None);
        let (step, drain_started, reader) = {
            let mut running = pin!(upgrade(
                &mut wire,
                &conn,
                &world.shared,
                &mut role,
                &mut forwarded,
            ));
            assert!(
                tokio::time::timeout(Duration::from_millis(100), &mut running)
                    .await
                    .is_err(),
                "handed over while the 101 could not be written"
            );
            let drain_started = world.clock.monotonic();
            let reader = std::thread::spawn(move || {
                skip(&mut client, filler);
                let head = read_head_blocking(&mut client);
                (client, head)
            });
            let step = tokio::time::timeout(LIMIT, running).await.unwrap().unwrap();
            (step, drain_started, reader)
        };
        let (_client, head) = reader.join().unwrap();
        assert!(head.starts_with("HTTP/1.1 101 "), "{head}");
        let Step::Switched {
            suffix,
            exchange_at,
            ..
        } = step
        else {
            panic!("the upgrade completes once the client reads");
        };
        assert!(
            exchange_at >= drain_started,
            "H counts from the finished 101"
        );
        crate::fv::hit("044");
        // Nothing read with the head is lost on the way to the exchange.
        let mut rest = vec![0; follow.len() - suffix.len()];
        wire.read_exact(&mut rest).await.unwrap();
        let mut all = suffix.clone();
        all.extend(rest);
        assert_eq!(all, follow);
        crate::fv::hit(if suffix.is_empty() {
            "042"
        } else {
            "042 042/B1"
        });
    }
}

#[tokio::test]
async fn fv_upgrade_waits_for_the_tls_flush_before_hand_over() {
    let signer = Signer::generate();
    let mut roots = rustls::RootCertStore::empty();
    for cert in CertificateDer::pem_file_iter(fixture("root-ca.pem")).unwrap() {
        roots.add(cert.unwrap()).unwrap();
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    // TLS 1.2 sends nothing after the handshake, so the socket holds only filler.
    .with_protocol_versions(&[&rustls::version::TLS12])
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    for round in 0..rounds(3, 16) {
        let ticketed = round % 2 == 0;
        let kind = if ticketed {
            Kind::Ticketed
        } else {
            Kind::Plain
        };
        let (settings, bytes, _) = scenario(kind, &signer, &format!("tls-{round}"));
        let world = World::new(settings, true);
        let (server, client) = pair();
        let conn = accepted(&client, LONG_U, Duration::ZERO);
        client.set_nonblocking(true).unwrap();
        let control = client.try_clone().unwrap();
        let client = TcpStream::from_std(client).unwrap();
        let (server, handle) = second_handle(server);
        let mut wire = Wire::Tls(Box::new(TlsIo::handshaking(
            server,
            world.shared.tls.as_ref().unwrap(),
            conn.peer_ip,
            Some(conn.conn_id),
            world.sink.clone(),
            "wss",
        )));
        let name = ServerName::try_from("localhost").unwrap();
        let (tls, flushed) = tokio::join!(connector.connect(name, client), wire.flush());
        flushed.unwrap();
        let mut tls = tls.unwrap();
        tls.write_all(&bytes).await.unwrap();
        tls.flush().await.unwrap();
        // Fill the socket below the TLS layer.
        let filler = fill(&handle, &control);
        let (mut role, mut forwarded) = (None, None);
        let mut running = pin!(upgrade(
            &mut wire,
            &conn,
            &world.shared,
            &mut role,
            &mut forwarded,
        ));
        assert!(
            tokio::time::timeout(Duration::from_millis(100), &mut running)
                .await
                .is_err(),
            "handed over before the 101 left the TLS buffer"
        );
        let drain_started = world.clock.monotonic();
        let (step, head) = tokio::time::timeout(LIMIT, async {
            tokio::join!(running, async {
                let raw = tls.get_mut().0;
                let mut left = filler;
                let mut chunk = [0; 4096];
                while left > 0 {
                    let size = left.min(chunk.len());
                    raw.read_exact(&mut chunk[..size]).await.unwrap();
                    left -= size;
                }
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(tls.read_u8().await.unwrap());
                }
                head
            })
        })
        .await
        .unwrap();
        assert!(head.starts_with(b"HTTP/1.1 101 "), "{head:?}");
        let Step::Switched { exchange_at, .. } = step.unwrap() else {
            panic!("the upgrade completes once the client reads");
        };
        assert!(exchange_at >= drain_started);
        crate::fv::hit("044");
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cause {
    HeadEof,
    HeadDeadline,
    HeadStop,
    SwitchError,
    SwitchStop,
    RefusalStop,
    RefusalDeadline,
    TlsGarbage,
}

#[tokio::test]
async fn fv_upgrade_releases_the_connection_before_logging_the_abort() {
    let signer = Signer::generate();
    let mut rng = Rng(0x0045_0000_0000_0001);
    for round in 0..rounds(3, 30) {
        for cause in [
            Cause::HeadEof,
            Cause::HeadDeadline,
            Cause::HeadStop,
            Cause::SwitchError,
            Cause::SwitchStop,
            Cause::RefusalStop,
            Cause::RefusalDeadline,
            Cause::TlsGarbage,
        ] {
            let kind = match cause {
                Cause::RefusalStop | Cause::RefusalDeadline => [
                    Kind::NotFound,
                    Kind::Origin,
                    Kind::Missing,
                    Kind::NotAllowed,
                ][rng.below(4)],
                _ if round % 2 == 0 => Kind::Ticketed,
                _ => Kind::Plain,
            };
            let (settings, mut bytes, _) =
                scenario(kind, &signer, &format!("abort-{round}-{cause:?}"));
            let tls = cause == Cause::TlsGarbage;
            let world = World::new(settings, tls);
            let (mut server, mut client) = pair();
            let head_len = bytes.len();
            match cause {
                Cause::HeadEof | Cause::HeadDeadline | Cause::HeadStop => {
                    bytes.truncate(1 + rng.below(head_len - 1));
                }
                _ => bytes.extend(initial("0123")),
            }
            client.write_all(&bytes).unwrap();
            if cause == Cause::HeadEof {
                client.shutdown(std::net::Shutdown::Write).unwrap();
            }
            let mut filler = 0;
            if matches!(
                cause,
                Cause::SwitchStop | Cause::RefusalStop | Cause::RefusalDeadline
            ) {
                let (kept, handle) = second_handle(server);
                filler = fill(&handle, &client);
                server = kept;
            }
            if cause == Cause::SwitchError {
                SockRef::from(&server)
                    .shutdown(std::net::Shutdown::Write)
                    .unwrap();
            }
            let budget = ConnectionBudget::new();
            let permit = budget.try_acquire(1).unwrap();
            // What holds at the moment the abort line is written.
            let seen = Arc::new(Mutex::new(Vec::new()));
            {
                let (seen, budget) = (Arc::clone(&seen), Arc::clone(&budget));
                let mut peer = client.try_clone().unwrap();
                *world.sink.hook.lock().unwrap() = Some(Box::new(move |event| {
                    if let Event::ConnectionAborted { reason, stage, .. } = event {
                        let released = budget.try_acquire(1).is_some();
                        let answered = drain(&mut peer);
                        seen.lock()
                            .unwrap()
                            .push((*reason, *stage, released, answered));
                    }
                }));
            }
            let u = match cause {
                Cause::HeadDeadline => Duration::from_millis(30 + rng.below(40) as u64),
                Cause::RefusalDeadline => Duration::from_millis(150),
                _ => LONG_U,
            };
            let conn = accepted(&client, u, Duration::ZERO);
            let (stop, stopped) = watch::channel(false);
            let mut running = tokio::spawn(connection(
                server,
                conn,
                permit,
                stopped,
                world.shared.clone(),
            ));
            if matches!(
                cause,
                Cause::HeadStop | Cause::SwitchStop | Cause::RefusalStop
            ) {
                assert!(
                    tokio::time::timeout(Duration::from_millis(50), &mut running)
                        .await
                        .is_err(),
                    "{cause:?} {kind:?}: ended before the stop"
                );
                stop.send_replace(true);
            }
            tokio::time::timeout(LIMIT, running).await.unwrap().unwrap();
            let (reason, stage) = match cause {
                Cause::HeadEof => (AbortReason::PeerEof, Stage::Upgrade),
                Cause::HeadDeadline | Cause::RefusalDeadline => {
                    (AbortReason::TlsUpgradeTimeout, Stage::Upgrade)
                }
                Cause::HeadStop | Cause::SwitchStop | Cause::RefusalStop => {
                    (AbortReason::ServerShutdown, Stage::Upgrade)
                }
                Cause::SwitchError => (
                    AbortReason::ConnectionError(ConnectionErrorKind::IoError),
                    Stage::Upgrade,
                ),
                Cause::TlsGarbage => (
                    AbortReason::ConnectionError(ConnectionErrorKind::TlsFailed),
                    Stage::Tls,
                ),
            };
            let seen = seen.lock().unwrap();
            let case = format!("{cause:?} {kind:?}");
            assert_eq!(seen.len(), 1, "{case}");
            let (got_reason, got_stage, released, answered) = &seen[0];
            assert_eq!((*got_reason, *got_stage), (reason, stage), "{case}");
            assert!(released, "{case}: L was still taken at the abort line");
            // Only the filler reaches the peer: no 101 and no refusal.
            if !tls {
                assert_eq!(answered.len(), filler, "{case}");
                assert!(answered.iter().all(|&byte| byte == 0x55), "{case}");
            }
            assert!(world.nothing_registered(), "{case}: handed over");
            crate::fv::hit(match cause {
                Cause::HeadEof | Cause::RefusalStop | Cause::RefusalDeadline => "045 045/B1",
                Cause::SwitchError | Cause::SwitchStop => "044 044/B1 045",
                Cause::HeadDeadline => "045 206",
                Cause::HeadStop | Cause::TlsGarbage => "045",
            });
        }
    }
}

#[tokio::test]
async fn fv_upgrade_missing_proxy_address_is_answered_without_registration() {
    let signer = Signer::generate();
    let mut rng = Rng(0x0048_0000_0000_0002);
    for round in 0..rounds(12, 120) {
        let ticketed = round % 2 == 0;
        let mut settings = base();
        both(&mut settings, |ws| {
            ws.trusted_proxies = allow(&[PEER, "192.0.2.0/24"])
        });
        if ticketed {
            settings.relay.ticket.viewer = role_ticket(Role::Viewer, &signer);
        }
        let world = World::new(settings, false);
        let chain: Vec<String> = (0..rng.below(4))
            .map(|_| {
                if rng.flip() {
                    PEER.to_owned()
                } else {
                    format!("192.0.2.{}", 1 + rng.below(250))
                }
            })
            .collect();
        let mut extra = Vec::new();
        if !chain.is_empty() {
            extra.push(format!("X-Forwarded-For: {}", chain.join(", ")));
        }
        if ticketed {
            let jti = format!("unforwarded-{round}");
            extra.push(offer(&signer.sign(&claims(Role::Viewer, &jti))));
        }
        let mut bytes = request(Role::Viewer, &extra);
        bytes.extend(initial("0123"));
        let (server, mut client) = pair();
        client.write_all(&bytes).unwrap();
        let conn = accepted(&client, LONG_U, Duration::ZERO);
        let budget = ConnectionBudget::new();
        let permit = budget.try_acquire(1).unwrap();
        let (_stop, stopped) = watch::channel(false);
        tokio::time::timeout(
            LIMIT,
            connection(server, conn, permit, stopped, world.shared.clone()),
        )
        .await
        .unwrap();
        assert!(drain(&mut client).starts_with(b"HTTP/1.1 400 "));
        let logged = world.sink.find(|event| match event {
            Event::UpgradeRejected {
                reason,
                forwarded_ip,
                ..
            } => Some((*reason, *forwarded_ip)),
            _ => None,
        });
        assert_eq!(logged, Some((RejectReason::ForwardedForInvalid, None)));
        assert_eq!(world.records(), 0);
        assert!(world.nothing_registered());
        assert!(budget.try_acquire(1).is_some());
        crate::fv::hit(if chain.is_empty() {
            "048"
        } else {
            "048 048/B1"
        });
    }
}

#[tokio::test]
async fn fv_upgrade_records_the_ticket_before_the_101_is_sent() {
    let signer = Signer::generate();
    let other = Signer::generate();
    let mut rng = Rng(0x0053_0000_0000_0002);
    for round in 0..rounds(16, 160) {
        let role = [Role::Viewer, Role::Server][rng.below(2)];
        let valid = rng.flip();
        let mut settings = base();
        settings.relay.ticket.viewer = role_ticket(Role::Viewer, &signer);
        settings.relay.ticket.server = role_ticket(Role::Server, &signer);
        let world = World::new(settings, false);
        let payload = claims(role, &format!("before-{round}"));
        let ticket = if valid { &signer } else { &other }.sign(&payload);
        let (server, mut client) = pair();
        client.write_all(&request(role, &[offer(&ticket)])).unwrap();
        // At the accepted line: recorded, and not one answer byte sent yet.
        let seen = Arc::new(Mutex::new(Vec::new()));
        {
            let seen = Arc::clone(&seen);
            let uses = Arc::clone(&world.shared.policy.ticket_uses);
            let peer = client.try_clone().unwrap();
            *world.sink.hook.lock().unwrap() = Some(Box::new(move |event| {
                if matches!(event, Event::TicketAccepted { .. }) {
                    peer.set_nonblocking(true).unwrap();
                    let silent = peer
                        .peek(&mut [0])
                        .is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock);
                    peer.set_nonblocking(false).unwrap();
                    seen.lock()
                        .unwrap()
                        .push((uses.lock().unwrap().len(), silent));
                }
            }));
        }
        let conn = accepted(&client, LONG_U, Duration::ZERO);
        let mut wire = Wire::Plain(server);
        let step = upgrade(&mut wire, &conn, &world.shared, &mut None, &mut None)
            .await
            .unwrap();
        drop(wire);
        let answer = drain(&mut client);
        if valid {
            assert!(matches!(step, Step::Switched { .. }));
            assert!(answer.starts_with(b"HTTP/1.1 101 "));
            assert_eq!(*seen.lock().unwrap(), [(1, true)]);
        } else {
            assert!(matches!(step, Step::Refused));
            assert!(answer.starts_with(b"HTTP/1.1 401 "));
            assert!(seen.lock().unwrap().is_empty());
            assert_eq!(world.records(), 0);
        }
        crate::fv::hit("053");
    }
}

struct Client(TcpStream);

impl Client {
    async fn connect(served: &Served) -> Self {
        Self(TcpStream::connect(served.addr).await.unwrap())
    }

    async fn send(&mut self, bytes: &[u8]) {
        self.0.write_all(bytes).await.unwrap();
    }

    async fn reply(&mut self) -> String {
        tokio::time::timeout(LIMIT, async {
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                head.push(self.0.read_u8().await.unwrap());
            }
            String::from_utf8(head).unwrap()
        })
        .await
        .unwrap()
    }

    async fn frame(&mut self) -> (u8, Vec<u8>) {
        tokio::time::timeout(LIMIT, async {
            let first = self.0.read_u8().await.unwrap();
            let mut len = usize::from(self.0.read_u8().await.unwrap());
            if len == 126 {
                len = usize::from(self.0.read_u16().await.unwrap());
            }
            let mut payload = vec![0; len];
            self.0.read_exact(&mut payload).await.unwrap();
            (first & 15, payload)
        })
        .await
        .unwrap()
    }

    /// The payload of the binary frames that carry `count` bytes.
    async fn data(&mut self, count: usize) -> Vec<u8> {
        let mut received = Vec::new();
        while received.len() < count {
            let (opcode, payload) = self.frame().await;
            assert_eq!(opcode, 2);
            received.extend(payload);
        }
        received
    }

    async fn switch(&mut self, role: Role, extra: &[String]) {
        self.send(&request(role, extra)).await;
        let reply = self.reply().await;
        assert!(reply.starts_with("HTTP/1.1 101 "), "{reply}");
        if role == Role::Viewer {
            assert_eq!(self.frame().await, (2, b"RFB 000.000\n".to_vec()));
        }
    }
}

#[tokio::test]
async fn fv_upgrade_allow_removal_refuses_new_upgrades_but_keeps_sessions() {
    let mut rng = Rng(0x0050_0000_0000_0002);
    for round in 0..rounds(6, 30) {
        let world = World::new(base(), false);
        let served = world.serve().await;
        let mut viewer = Client::connect(&served).await;
        let mut server = Client::connect(&served).await;
        viewer.switch(Role::Viewer, &[]).await;
        server.switch(Role::Server, &[]).await;
        let rid = format!("{}", 1000 + rng.below(9000));
        viewer.send(&initial(&rid)).await;
        server.send(&initial(&rid)).await;

        // Accepted while both lists still hold the address.
        let mut late = [
            Client::connect(&served).await,
            Client::connect(&served).await,
        ];
        world
            .sink
            .wait_for(4, |event| matches!(event, Event::ConnectionAccepted { .. }))
            .await;
        let removed = [[true, false], [false, true], [true, true]][round % 3];
        let mut settings = base();
        if removed[0] {
            settings.relay.ws.viewer.allow = Some(allow(&["192.0.2.1"]));
        }
        if removed[1] {
            settings.relay.ws.server.allow = Some(allow(&["192.0.2.1"]));
        }
        world.replace(settings);
        for ((client, role), gone) in late
            .iter_mut()
            .zip([Role::Viewer, Role::Server])
            .zip(removed)
        {
            client.send(&request(role, &[])).await;
            let reply = client.reply().await;
            // With both roles gone the address is still past accept.
            let status = if gone { "403" } else { "101" };
            assert!(
                reply.starts_with(&format!("HTTP/1.1 {status} ")),
                "{removed:?} {role:?}: {reply}"
            );
        }
        for _ in 0..3 {
            let data: Vec<u8> = (0..1 + rng.below(100)).map(|_| rng.next() as u8).collect();
            viewer.send(&frames(&data)).await;
            assert_eq!(server.data(data.len()).await, data);
            server.send(&frames(&data)).await;
            assert_eq!(viewer.data(data.len()).await, data);
        }
        crate::fv::hit("050 050/B1");
    }
}

#[tokio::test]
async fn fv_upgrade_switched_connection_keeps_its_ticket_binding() {
    let signer = Signer::generate();
    let replacement = Signer::generate();
    let mut rng = Rng(0x0060_0000_0000_0002);
    for round in 0..rounds(10, 50) {
        let mut settings = base();
        settings.relay.ticket.viewer = role_ticket(Role::Viewer, &signer);
        let world = World::new(settings.clone(), false);
        let served = world.serve().await;
        let rid = format!("{}", 1000 + rng.below(8000));
        // The last two rounds keep an sx one second ahead.
        let expiring = round % 5 == 4;
        let mut payload = claims(Role::Viewer, &format!("bound-{round}"));
        payload["rid"] = serde_json::json!(rid);
        if expiring {
            payload["sx"] = serde_json::json!(NOW + 1);
        }
        let ticket = signer.sign(&payload);
        let mut viewer = Client::connect(&served).await;
        viewer.switch(Role::Viewer, &[offer(&ticket)]).await;

        let mut changed = settings.clone();
        let role = &mut changed.relay.ticket.viewer;
        match round % 4 {
            0 => role.enabled = false,
            1 => role.keys = replacement.keys.clone(),
            2 => role.issuer = Some("issuer.example/new".into()),
            _ => {
                role.relay_host = Some("new.example".into());
                role.max_lifetime = Duration::from_secs(5);
            }
        }
        world.replace(changed.clone());
        let matches = round % 3 != 2;
        let sent = if matches {
            rid.clone()
        } else {
            format!("{}", rid.parse::<u32>().unwrap() + 1)
        };
        viewer.send(&initial(&sent)).await;
        if matches {
            world
                .sink
                .wait_for(1, |event| matches!(event, Event::WaitingRegistered { .. }))
                .await;
        } else {
            world
                .sink
                .wait_for(1, |event| {
                    matches!(event, Event::TicketRelayMismatch { .. })
                })
                .await;
            assert!(world.nothing_registered());
        }
        crate::fv::hit("060");
        if expiring && matches {
            // sx was fixed at the 101; no replacement removes it.
            let (opcode, payload) = viewer.frame().await;
            assert_eq!(opcode, 8);
            assert_eq!(&payload[..2], &4013_u16.to_be_bytes());
            crate::fv::hit("060");
        }
        // Back to the first settings: the same ticket stays used.
        world.replace(settings);
        let mut again = Client::connect(&served).await;
        again.send(&request(Role::Viewer, &[offer(&ticket)])).await;
        let reply = again.reply().await;
        assert!(reply.starts_with("HTTP/1.1 401 "), "{reply}");
        crate::fv::hit("060 060/B1");
    }
}

#[tokio::test]
async fn fv_upgrade_proxy_list_replaced_after_accept_judges_the_upgrade() {
    let signer = Signer::generate();
    let mut rng = Rng(0x0236_0000_0000_0003);
    for round in 0..rounds(40, 200) {
        let mut first = Version::generate(&mut rng);
        // Accept needs the peer to be a proxy or on a list of an enabled role.
        first.enabled = true;
        first.allow_peer = true;
        let next = Version::generate(&mut rng);
        let origin = (rng.below(3) != 0).then(|| rng.below(2));
        let jti = format!("accepted-{round}");
        let with_ticket = |version: &Version| {
            let mut settings = version.settings();
            settings.relay.ticket.viewer = role_ticket(Role::Viewer, &signer);
            settings
        };
        let world = World::new(with_ticket(&first), false);
        let served = world.serve().await;
        let mut client = Client::connect(&served).await;
        world
            .sink
            .wait_for(1, |event| matches!(event, Event::ConnectionAccepted { .. }))
            .await;
        world.replace(with_ticket(&next));
        let ticket = signer.sign(&claims(Role::Viewer, &jti));
        client.send(&versioned_request(origin, Some(&ticket))).await;
        let reply = client.reply().await;
        let (decision, forwarded) = next.judge(origin, Some(&jti));
        let status = match &decision {
            Ok(_) => 101,
            Err(refusal) => {
                let answer = refusal.answer();
                std::str::from_utf8(&answer[9..12])
                    .unwrap()
                    .parse()
                    .unwrap()
            }
        };
        assert!(
            reply.starts_with(&format!("HTTP/1.1 {status} ")),
            "round {round}: {first:?} -> {next:?}: {reply}"
        );
        let logged = world.sink.find(|event| match event {
            Event::TicketAccepted { forwarded_ip, .. }
            | Event::UpgradeRejected { forwarded_ip, .. } => Some(*forwarded_ip),
            _ => None,
        });
        assert_eq!(
            logged,
            Some(forwarded),
            "round {round}: {first:?} -> {next:?}"
        );
        crate::fv::hit("236 236/B1");
    }
}
