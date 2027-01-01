// attach: crates/adapters/tests/websocket_scenarios.rs
//! The six real entry points of one relay: address policy, allow-list
//! replacement around live connections, idle keepalive, and the reclaim after
//! a dead-peer verdict.
use super::*;

use std::sync::atomic::{AtomicBool, Ordering};
use vnc_relay_adapters::net::TcpRelayStream;
use vnc_relay_application::ports::RelayStreamError;
use vnc_relay_application::settings::Settings;
use vnc_relay_domain::deny_list::{DenyEntry, DenyList};

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

/// Source addresses 127.0.0.`lo..=hi`.
type Spans = Vec<(u8, u8)>;

fn holds(spans: &Spans, x: u8) -> bool {
    spans.iter().any(|&(lo, hi)| lo <= x && x <= hi)
}

fn spans(rng: &mut Rng, most: u64) -> Spans {
    (0..rng.below(most + 1))
        .map(|_| {
            let lo = 2 + rng.below(4) as u8;
            (
                lo,
                lo + rng.below(u64::from(6 - lo)).min(rng.below(3)) as u8,
            )
        })
        .collect()
}

fn texts(spans: &Spans) -> impl Iterator<Item = String> {
    spans.iter().map(|&(lo, hi)| {
        if lo == hi {
            format!("127.0.0.{lo}")
        } else {
            format!("127.0.0.{lo}-127.0.0.{hi}")
        }
    })
}

fn parse_item(text: &str) -> IpItem {
    IpItem::parse(text).unwrap_or_else(|error| panic!("{text}: {error:?}"))
}

fn allow(spans: &Spans) -> AllowList {
    AllowList::new(texts(spans).map(|text| parse_item(&text)).collect())
}

fn deny(spans: &Spans) -> DenyList {
    DenyList::new(
        texts(spans)
            .map(|text| {
                let item = parse_item(&text);
                DenyEntry::new(text, item)
            })
            .collect(),
    )
}

/// Entry order: TCP viewer, TCP server, WS viewer, WS server, WSS viewer,
/// WSS server.
struct Policy6 {
    allow: [Spans; 6],
    proxies: [Spans; 2],
    deny: Spans,
}

impl Policy6 {
    fn apply(&self, settings: &mut Settings) {
        let relay = &mut settings.relay;
        relay.tcp_viewer.allow = Some(allow(&self.allow[0]));
        relay.tcp_server.allow = Some(allow(&self.allow[1]));
        for (index, listener) in [&mut relay.ws, &mut relay.wss].into_iter().enumerate() {
            listener.viewer.allow = Some(allow(&self.allow[2 + 2 * index]));
            listener.server.allow = Some(allow(&self.allow[3 + 2 * index]));
            listener.trusted_proxies = allow(&self.proxies[index]);
        }
        relay.deny = deny(&self.deny);
    }
}

async fn from(source: u8, to: SocketAddr) -> TcpStream {
    let socket = tokio::net::TcpSocket::new_v4().unwrap_or_else(|e| panic!("socket: {e}"));
    socket
        .bind(SocketAddr::from(([127, 0, 0, source], 0)))
        .unwrap_or_else(|e| panic!("bind 127.0.0.{source}: {e}"));
    bounded(socket.connect(to))
        .await
        .unwrap_or_else(|e| panic!("connect from 127.0.0.{source}: {e}"))
}

async fn wrap(tcp: TcpStream, secure: bool) -> Client {
    let wire: Box<dyn Wire> = if secure {
        let name = ServerName::try_from("localhost").unwrap_or_else(|e| panic!("name: {e}"));
        Box::new(
            bounded(connector().connect(name, tcp))
                .await
                .unwrap_or_else(|e| panic!("TLS: {e}")),
        )
    } else {
        Box::new(tcp)
    };
    Client { wire, secure }
}

fn upgrade_from(server: bool, forwarded: u8) -> Vec<u8> {
    format!(
        "GET /relay/{} HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\
         X-Forwarded-For: 127.0.0.{forwarded}\r\n\r\n",
        if server { "server" } else { "viewer" }
    )
    .into_bytes()
}

fn address(running: &Running, transport: Transport, server: bool) -> SocketAddr {
    match transport {
        Transport::Tcp if server => running.server_addr,
        Transport::Tcp => running.viewer_addr,
        Transport::Ws => running.ws_addr,
        Transport::Wss => running.wss_addr,
    }
}

/// An admitted endpoint from 127.0.0.`source`, before its relay request.
async fn open(running: &Running, transport: Transport, server: bool, source: u8) -> Peer {
    let tcp = from(source, address(running, transport, server)).await;
    if transport == Transport::Tcp {
        let mut tcp = tcp;
        if !server {
            assert_eq!(
                read_tcp(&mut tcp, VIEWER_GREETING.len()).await,
                VIEWER_GREETING
            );
        }
        return Peer::Tcp(tcp);
    }
    let mut client = wrap(tcp, transport == Transport::Wss).await;
    let response = client.http(&upgrade_from(server, source)).await;
    assert!(response.starts_with("HTTP/1.1 101 "), "{response}");
    if !server {
        client.greeting().await;
    }
    Peer::WebSocket(client)
}

fn mark(running: &Running) -> usize {
    lock(&running.events.lines).len()
}

async fn line_since(running: &Running, first: usize, matches: impl Fn(&Value) -> bool) -> Value {
    bounded(async {
        loop {
            let changed = running.events.changed.notified();
            let found = lock(&running.events.lines)[first..]
                .iter()
                .find(|line| matches(line))
                .cloned();
            if let Some(line) = found {
                return line;
            }
            changed.await;
        }
    })
    .await
}

async fn until(mut done: impl FnMut() -> bool) {
    bounded(async {
        while !done() {
            time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
}

async fn drained(running: &Running) {
    until(|| {
        let snapshot = running.runtime.snapshot(running.clock.as_ref());
        running.budget.current() == 0
            && running.waiting_budget.current() == 0
            && snapshot.waiting.is_empty()
            && snapshot.active.is_empty()
    })
    .await;
}

async fn closed_silently(tcp: &mut TcpStream) {
    let mut bytes = Vec::new();
    match bounded(tcp.read_to_end(&mut bytes)).await {
        Ok(_) => {}
        // Windows can surface a close with unread data as WSAECONNABORTED.
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
            ) => {}
        Err(error) => panic!("refused connection: {error}"),
    }
    assert!(bytes.is_empty(), "bytes before refusal: {bytes:?}");
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Admitted,
    Refused(&'static str, &'static str),
}

struct Case {
    entry: usize,
    source: u8,
    forwarded: u8,
}

fn contract(policy: &Policy6, case: &Case) -> (Outcome, u8) {
    let Case { entry, source, .. } = *case;
    if entry < 2 {
        let outcome = if holds(&policy.deny, source) {
            Outcome::Refused("accept", "ip_denied")
        } else if !holds(&policy.allow[entry], source) {
            Outcome::Refused("accept", "ip_not_allowed")
        } else {
            Outcome::Admitted
        };
        return (outcome, source);
    }
    let listener = (entry - 2) / 2;
    let proxy = holds(&policy.proxies[listener], source);
    if !proxy && holds(&policy.deny, source) {
        return (Outcome::Refused("accept", "ip_denied"), source);
    }
    let union = holds(&policy.allow[2 + 2 * listener], source)
        || holds(&policy.allow[3 + 2 * listener], source);
    if !proxy && !union {
        return (Outcome::Refused("accept", "ip_not_allowed"), source);
    }
    let client = if proxy { case.forwarded } else { source };
    let outcome = if holds(&policy.deny, client) {
        Outcome::Refused("upgrade", "ip_denied")
    } else if !holds(&policy.allow[entry], client) {
        Outcome::Refused("upgrade", "ip_not_allowed")
    } else {
        Outcome::Admitted
    };
    (outcome, client)
}

/// Drives one connection through a real entry point and checks what happens.
async fn observe(running: &Running, case: &Case, outcome: Outcome, id: usize) {
    let first = mark(running);
    let transport = [Transport::Tcp, Transport::Ws, Transport::Wss][case.entry / 2];
    let server = case.entry % 2 == 1;
    let source = format!("127.0.0.{}", case.source);
    // Each arm owns the socket, so it is closed before the drain below.
    let mut tcp = from(case.source, address(running, transport, server)).await;
    let relay_request = request(&format!("ID:{}", 20_000 + id));
    match outcome {
        Outcome::Refused(stage, reason) => {
            if stage == "accept" {
                // The write can already meet the reset of the refusal.
                let early = if transport == Transport::Tcp {
                    relay_request.to_vec()
                } else {
                    upgrade_from(server, case.forwarded)
                };
                let _ = bounded(tcp.write_all(&early)).await;
                closed_silently(&mut tcp).await;
            } else {
                let mut client = wrap(tcp, transport == Transport::Wss).await;
                let response = client.http(&upgrade_from(server, case.forwarded)).await;
                assert!(response.starts_with("HTTP/1.1 403 "), "{response}");
                client.eof().await;
            }
            let rejected = line_since(running, first, |line| {
                line["event"] == "connection_rejected" && line["peer_ip"] == source.as_str()
            })
            .await;
            assert_eq!(rejected["stage"], stage, "{rejected}");
            assert_eq!(rejected["reason"], reason, "{rejected}");
            assert!(
                !lock(&running.events.lines)[first..].iter().any(|line| {
                    line["event"] == "waiting_registered" || line["event"] == "session_started"
                }),
                "refused source reached matching"
            );
            assert!(
                running
                    .runtime
                    .snapshot(running.clock.as_ref())
                    .waiting
                    .is_empty()
            );
        }
        Outcome::Admitted => {
            if transport == Transport::Tcp {
                let mut tcp = tcp;
                if !server {
                    assert_eq!(
                        read_tcp(&mut tcp, VIEWER_GREETING.len()).await,
                        VIEWER_GREETING
                    );
                } else {
                    bounded(tcp.write_all(&relay_request))
                        .await
                        .unwrap_or_else(|e| panic!("request: {e}"));
                    line_since(running, first, |line| line["event"] == "waiting_registered").await;
                }
            } else {
                let mut client = wrap(tcp, transport == Transport::Wss).await;
                let response = client.http(&upgrade_from(server, case.forwarded)).await;
                assert!(response.starts_with("HTTP/1.1 101 "), "{response}");
                if !server {
                    client.greeting().await;
                }
            }
        }
    }
    drained(running).await;
}

fn hit_case(policy: &Policy6, case: &Case, outcome: Outcome, client: u8) {
    let entry = case.entry;
    let own = holds(&policy.allow[entry], client);
    if entry < 2 {
        let denied = holds(&policy.deny, case.source);
        let boundary = (denied && own) || (!own && holds(&policy.allow[1 - entry], client));
        crate::fv::hit(if boundary { "001 001/B1" } else { "001" });
    } else {
        let listener = (entry - 2) / 2;
        let claims_allowed = !holds(&policy.proxies[listener], case.source)
            && outcome == Outcome::Refused("accept", "ip_not_allowed")
            && (holds(&policy.allow[2 + 2 * listener], case.forwarded)
                || holds(&policy.allow[3 + 2 * listener], case.forwarded));
        crate::fv::hit(if claims_allowed { "002 002/B1" } else { "002" });
    }
    if !own {
        assert_ne!(outcome, Outcome::Admitted);
        crate::fv::hit("372");
    }
}

#[tokio::test]
async fn fv_network_six_entry_points_admit_only_their_own_addresses() {
    let mut rng = Rng(0x372);
    let running = Running::start(false).await;
    let mut id = 0;
    // An untrusted peer claiming an allowed forwarded address, on each shared
    // entry point.
    let mut directed = Policy6 {
        allow: std::array::from_fn(|_| vec![(2, 2)]),
        proxies: [Vec::new(), Vec::new()],
        deny: Vec::new(),
    };
    update_settings(&running, |settings| directed.apply(settings));
    for entry in 0..6 {
        let case = Case {
            entry,
            source: 3,
            forwarded: 2,
        };
        let (outcome, client) = contract(&directed, &case);
        assert_eq!(outcome, Outcome::Refused("accept", "ip_not_allowed"));
        observe(&running, &case, outcome, id).await;
        hit_case(&directed, &case, outcome, client);
        id += 1;
    }
    // Allowed on every other entry point only.
    for entry in 0..6 {
        directed.allow = std::array::from_fn(|i| if i == entry { vec![] } else { vec![(2, 2)] });
        update_settings(&running, |settings| directed.apply(settings));
        let case = Case {
            entry,
            source: 2,
            forwarded: 2,
        };
        let (outcome, client) = contract(&directed, &case);
        assert_ne!(outcome, Outcome::Admitted);
        observe(&running, &case, outcome, id).await;
        hit_case(&directed, &case, outcome, client);
        id += 1;
    }

    for _ in 0..if crate::fv::extended() { 120 } else { 24 } {
        let proxies = [0, 1].map(|_| {
            if rng.below(3) == 0 {
                spans(&mut rng, 1)
            } else {
                Vec::new()
            }
        });
        let mut denied = spans(&mut rng, 1);
        // Configuration refuses deny items that overlap a trusted proxy.
        if (2..=5).any(|x| holds(&denied, x) && proxies.iter().any(|p| holds(p, x))) {
            denied.clear();
        }
        let policy = Policy6 {
            allow: std::array::from_fn(|_| spans(&mut rng, 2)),
            proxies,
            deny: denied,
        };
        update_settings(&running, |settings| policy.apply(settings));
        for _ in 0..10 {
            let entry = rng.below(6) as usize;
            let source = 2 + rng.below(4) as u8;
            // A trusted forwarded address would not be the client address.
            let forwarded = loop {
                let y = 2 + rng.below(5) as u8;
                if entry < 2 || !holds(&policy.proxies[(entry - 2) / 2], y) {
                    break y;
                }
            };
            let case = Case {
                entry,
                source,
                forwarded,
            };
            let (outcome, client) = contract(&policy, &case);
            observe(&running, &case, outcome, id).await;
            hit_case(&policy, &case, outcome, client);
            id += 1;
        }
    }
    running.finish().await;
}

async fn exchange(viewer: &mut Peer, server: &mut Peer, seed: u8, len: usize) {
    let to_server = payload(seed, len);
    viewer.send(&to_server).await;
    assert_eq!(server.data(len).await, to_server);
    let to_viewer = payload(!seed, len);
    server.send(&to_viewer).await;
    assert_eq!(viewer.data(len).await, to_viewer);
}

const TRANSPORTS: [Transport; 3] = [Transport::Tcp, Transport::Ws, Transport::Wss];

#[tokio::test]
async fn fv_network_allow_list_replacement_spares_admitted_connections() {
    let mut rng = Rng(0x235);
    let running = Running::start(false).await;
    for round in 0..if crate::fv::extended() { 36 } else { 8 } {
        let server_waits = rng.below(2) == 1;
        let waiting_transport = TRANSPORTS[round % 3];
        let partner_transport = TRANSPORTS[rng.below(3) as usize];
        let old = 2 + rng.below(2) as u8;
        let new = 4 + rng.below(2) as u8;
        let entry = |transport: Transport, server: bool| {
            2 * TRANSPORTS.iter().position(|&t| t == transport).unwrap_or(0) + usize::from(server)
        };
        let mut policy = Policy6 {
            allow: std::array::from_fn(|_| vec![(old, old), (new, new)]),
            proxies: [Vec::new(), Vec::new()],
            deny: Vec::new(),
        };
        update_settings(&running, |settings| policy.apply(settings));
        let id = format!("ID:{}", 30_000 + round);
        // Every other round replaces the list before the admitted peer has
        // sent its relay request.
        let late = round % 2 == 1;
        let registered = mark(&running);
        let mut waiting = open(&running, waiting_transport, server_waits, old).await;
        // A TCP server receives no greeting. connect() alone doesn't prove
        // that the relay has admitted this socket under the original policy.
        until(|| running.budget.current() == 1).await;
        if !late {
            waiting.send(&request(&id)).await;
            line_since(&running, registered, |line| {
                line["event"] == "waiting_registered"
            })
            .await;
        }

        let waiting_entry = entry(waiting_transport, server_waits);
        policy.allow[waiting_entry] = vec![(new, new)];
        // On a shared socket the other role may keep the accept union open.
        if waiting_entry >= 2 && rng.below(2) == 0 {
            policy.allow[waiting_entry ^ 1] = vec![(new, new)];
        }
        update_settings(&running, |settings| policy.apply(settings));

        let first = mark(&running);
        let mut refused = from(old, address(&running, waiting_transport, server_waits)).await;
        if waiting_entry >= 2 && holds(&policy.allow[waiting_entry ^ 1], old) {
            // Accept still passes through the other role: refused at upgrade.
            let mut client = wrap(refused, waiting_transport == Transport::Wss).await;
            let response = client.http(&upgrade_from(server_waits, new)).await;
            assert!(response.starts_with("HTTP/1.1 403 "), "{response}");
        } else {
            let early = if waiting_transport == Transport::Tcp {
                request(&id).to_vec()
            } else {
                upgrade_from(server_waits, new)
            };
            let _ = bounded(refused.write_all(&early)).await;
            closed_silently(&mut refused).await;
        }
        let source = format!("127.0.0.{old}");
        let rejected = line_since(&running, first, |line| {
            line["event"] == "connection_rejected" && line["peer_ip"] == source.as_str()
        })
        .await;
        assert_eq!(rejected["reason"], "ip_not_allowed", "{rejected}");
        let snapshot = running.runtime.snapshot(running.clock.as_ref());
        assert_eq!(
            snapshot.waiting.len(),
            usize::from(!late),
            "waiting registration kept"
        );
        if late {
            waiting.send(&request(&id)).await;
            line_since(&running, registered, |line| {
                line["event"] == "waiting_registered"
            })
            .await;
        }

        let first = mark(&running);
        let mut partner = open(&running, partner_transport, !server_waits, new).await;
        partner.send(&request(&id)).await;
        line_since(&running, first, |line| line["event"] == "session_started").await;
        let (mut viewer, mut server) = if server_waits {
            (partner, waiting)
        } else {
            (waiting, partner)
        };
        exchange(&mut viewer, &mut server, round as u8, 64).await;
        // Nobody is allowed any more; the session stays.
        policy.allow = std::array::from_fn(|_| Vec::new());
        update_settings(&running, |settings| policy.apply(settings));
        exchange(&mut viewer, &mut server, !(round as u8), 64).await;
        crate::fv::hit("235 235/B1");
        drop(viewer);
        drop(server);
        until(|| {
            running
                .runtime
                .snapshot(running.clock.as_ref())
                .active
                .is_empty()
        })
        .await;
        drained(&running).await;
    }
    running.finish().await;
}

#[tokio::test]
async fn fv_network_idle_connections_outlive_the_keepalive_period() {
    let mut rng = Rng(0x041);
    // The smallest K values the configuration accepts: idle 10 s, interval 1 s.
    let keepalive = KeepaliveSettings {
        tcp_idle: Duration::from_secs(10),
        tcp_interval: Duration::from_secs(1),
        tcp_probes: 1,
        ..KEEPALIVE
    };
    let running =
        Running::start_configured(false, keepalive, Duration::from_secs(60), |settings| {
            settings.limits.relay_connections = 32;
            settings.limits.waiting = 32;
        })
        .await;
    let mut pairs = Vec::new();
    for (index, viewer_transport) in TRANSPORTS.into_iter().enumerate() {
        for (other, server_transport) in TRANSPORTS.into_iter().enumerate() {
            update_settings(&running, |settings| {
                settings.keepalive.tcp_probes = 1 + rng.below(2) as u32;
            });
            let id = request(&format!("ID:{}", 40_000 + index * 3 + other));
            let first = mark(&running);
            let mut viewer = open(&running, viewer_transport, false, 1).await;
            viewer.send(&id).await;
            line_since(&running, first, |line| {
                line["event"] == "waiting_registered"
            })
            .await;
            let mut server = open(&running, server_transport, true, 1).await;
            server.send(&id).await;
            line_since(&running, first, |line| line["event"] == "session_started").await;
            exchange(&mut viewer, &mut server, index as u8, 32).await;
            pairs.push((viewer, server));
        }
    }
    // Mode I: the relay's own target sockets idle as well.
    for (index, transport) in TRANSPORTS.into_iter().enumerate() {
        let listener = target().await;
        let to = listener
            .local_addr()
            .unwrap_or_else(|e| panic!("target address: {e}"));
        let first = mark(&running);
        let mut viewer = open(&running, transport, false, 1).await;
        viewer.send(&request(&to.to_string())).await;
        let (accepted, _) = bounded(listener.accept())
            .await
            .unwrap_or_else(|e| panic!("target accept: {e}"));
        line_since(&running, first, |line| line["event"] == "session_started").await;
        let mut server = Peer::Tcp(accepted);
        exchange(&mut viewer, &mut server, index as u8, 32).await;
        pairs.push((viewer, server));
    }
    let id = request("ID:40100");
    let first = mark(&running);
    let mut waiting = open(&running, Transport::Tcp, true, 1).await;
    waiting.send(&id).await;
    line_since(&running, first, |line| {
        line["event"] == "waiting_registered"
    })
    .await;

    // K is at most 12 s here. Nothing is sent meanwhile.
    time::sleep(Duration::from_secs(14)).await;

    assert_eq!(
        running
            .runtime
            .snapshot(running.clock.as_ref())
            .active
            .len(),
        pairs.len()
    );
    for (index, (viewer, server)) in pairs.iter_mut().enumerate() {
        exchange(viewer, server, index as u8, 512).await;
        crate::fv::hit("041 041/B1");
    }
    let first = mark(&running);
    let mut viewer = open(&running, Transport::Tcp, false, 1).await;
    viewer.send(&id).await;
    line_since(&running, first, |line| line["event"] == "session_started").await;
    exchange(&mut viewer, &mut waiting, 0x5a, 512).await;
    crate::fv::hit("041 041/B1");
    drop((viewer, waiting, pairs));
    running.finish().await;
}

/// Stands in for the socket error that the kernel raises after K: the
/// transport reports a dead peer on demand.
#[derive(Default)]
struct DeadSwitch {
    dead: AtomicBool,
    wakers: Mutex<Vec<Waker>>,
}

impl DeadSwitch {
    fn poll(&self, cx: &Context<'_>) -> io::Result<()> {
        let mut wakers = lock(&self.wakers);
        if self.dead.load(Ordering::SeqCst) {
            return Err(RelayStreamError::DeadConnection.into_io_error());
        }
        if !wakers.iter().any(|waker| waker.will_wake(cx.waker())) {
            wakers.push(cx.waker().clone());
        }
        Ok(())
    }

    fn kill(&self) {
        let wakers = {
            let mut wakers = lock(&self.wakers);
            self.dead.store(true, Ordering::SeqCst);
            std::mem::take(&mut *wakers)
        };
        wakers.into_iter().for_each(Waker::wake);
    }
}

struct DyingStream {
    inner: TcpRelayStream,
    switch: Arc<DeadSwitch>,
}

impl AsyncRead for DyingStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        this.switch.poll(cx)?;
        Pin::new(&mut this.inner).poll_read(cx, buffer)
    }
}

impl AsyncWrite for DyingStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        this.switch.poll(cx)?;
        Pin::new(&mut this.inner).poll_write(cx, bytes)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

impl RelayStream for DyingStream {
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

/// A TCP endpoint of the real relay service whose transport can turn dead.
async fn dying(running: &Running, server: bool, id: &str) -> (TcpStream, Arc<DeadSwitch>) {
    let listener = target().await;
    let to = listener
        .local_addr()
        .unwrap_or_else(|e| panic!("address: {e}"));
    let (client, accepted) = tokio::join!(TcpStream::connect(to), listener.accept());
    let mut client = client.unwrap_or_else(|e| panic!("connect: {e}"));
    let (tcp, addr) = accepted.unwrap_or_else(|e| panic!("accept: {e}"));
    let switch = Arc::new(DeadSwitch::default());
    let stream = DyingStream {
        inner: TcpRelayStream::with_keepalive(tcp, &KEEPALIVE)
            .unwrap_or_else(|e| panic!("keepalive: {e}")),
        switch: Arc::clone(&switch),
    };
    let now = running.clock.monotonic();
    let context = ConnectionContext {
        conn_id: ConnId::next(),
        entry_point: if server {
            EntryPoint::TcpServer
        } else {
            EntryPoint::TcpViewer
        },
        peer_ip: PeerIp::from(addr),
        forwarded_ip: None,
        peer_addr: addr,
        accepted_wall: running.clock.wall(),
        accepted_at: now,
        exchange_at: now,
        buffer_bytes: B,
        handshake: Duration::from_secs(3),
    };
    let permit = running
        .budget
        .try_acquire(8)
        .unwrap_or_else(|| panic!("admission"));
    let prepare = running.service.handle_connection(
        stream,
        context,
        None,
        permit,
        running.runtime.lifecycle(),
    );
    let send = async {
        if !server {
            assert_eq!(
                read_tcp(&mut client, VIEWER_GREETING.len()).await,
                VIEWER_GREETING
            );
        }
        bounded(client.write_all(&request(id)))
            .await
            .unwrap_or_else(|e| panic!("request: {e}"));
    };
    let (prepared, ()) = bounded(async { tokio::join!(prepare, send) }).await;
    let prepared = prepared.unwrap_or_else(|e| panic!("prepared: {e:?}"));
    let service = Arc::clone(&running.service);
    let runtime = Arc::clone(&running.runtime);
    tokio::spawn(async move {
        let _ = service.dispatch(prepared, &runtime).await;
    });
    (client, switch)
}

async fn gone(client: &mut TcpStream) {
    let mut bytes = Vec::new();
    match bounded(client.read_to_end(&mut bytes)).await {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {}
        Err(error) => panic!("dead endpoint: {error}"),
    }
}

#[tokio::test]
async fn fv_network_dead_waiting_peer_frees_its_id_and_places() {
    let mut rng = Rng(0x040);
    let running = Running::start(false).await;
    for round in 0..if crate::fv::extended() { 48 } else { 8 } {
        let server = round % 2 == 0;
        let again = TRANSPORTS[rng.below(3) as usize];
        let id = format!("ID:{}", 50_000 + rng.below(1_000));
        let first = mark(&running);
        let (mut client, switch) = dying(&running, server, &id).await;
        line_since(&running, first, |line| {
            line["event"] == "waiting_registered"
        })
        .await;
        switch.kill();
        let removed = line_since(&running, first, |line| line["event"] == "waiting_removed").await;
        assert_eq!(removed["reason"], "dead_connection", "{removed}");
        drained(&running).await;
        gone(&mut client).await;

        let first = mark(&running);
        let mut fresh = open(&running, again, server, 1).await;
        fresh.send(&request(&id)).await;
        line_since(&running, first, |line| {
            line["event"] == "waiting_registered"
        })
        .await;
        let mut partner = open(&running, Transport::Tcp, !server, 1).await;
        partner.send(&request(&id)).await;
        line_since(&running, first, |line| line["event"] == "session_started").await;
        let (mut viewer, mut relayed) = if server {
            (partner, fresh)
        } else {
            (fresh, partner)
        };
        exchange(&mut viewer, &mut relayed, round as u8, 128).await;
        crate::fv::hit(if server { "040 040/B1" } else { "040" });
        drop((viewer, relayed));
        drained(&running).await;
    }
    running.finish().await;
}

#[tokio::test]
async fn fv_network_dead_active_peer_ends_only_its_session() {
    let mut rng = Rng(0x1040);
    let running = Running::start(false).await;
    let first = mark(&running);
    let mut healthy_viewer = open(&running, Transport::Tcp, false, 1).await;
    healthy_viewer.send(&request("ID:60000")).await;
    let mut healthy_server = open(&running, Transport::Tcp, true, 1).await;
    healthy_server.send(&request("ID:60000")).await;
    line_since(&running, first, |line| line["event"] == "session_started").await;
    for round in 0..if crate::fv::extended() { 48 } else { 8 } {
        let server = rng.below(2) == 1;
        let id = format!("ID:{}", 60_001 + round);
        let first = mark(&running);
        let (mut client, switch) = dying(&running, server, &id).await;
        let mut partner = from(1, address(&running, Transport::Tcp, !server)).await;
        if server {
            read_tcp(&mut partner, VIEWER_GREETING.len()).await;
        }
        bounded(partner.write_all(&request(&id)))
            .await
            .unwrap_or_else(|e| panic!("partner request: {e}"));
        let started = line_since(&running, first, |line| line["event"] == "session_started").await;
        switch.kill();
        let closed = line_since(&running, first, |line| line["event"] == "session_closed").await;
        assert_eq!(closed["session_id"], started["session_id"]);
        assert_eq!(closed["close_cause"], "dead_connection", "{closed}");
        assert_eq!(
            closed["side"],
            if server { "server" } else { "viewer" },
            "{closed}"
        );
        gone(&mut partner).await;
        gone(&mut client).await;
        until(|| running.budget.current() == 2).await;
        exchange(&mut healthy_viewer, &mut healthy_server, round as u8, 128).await;
        assert_eq!(
            running
                .runtime
                .snapshot(running.clock.as_ref())
                .active
                .len(),
            1
        );
        crate::fv::hit("040");
    }
    drop((healthy_viewer, healthy_server));
    drained(&running).await;
    running.finish().await;
}
