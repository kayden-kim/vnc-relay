// attach: crates/adapters/tests/websocket_scenarios.rs
//! The six real entry points of one relay: address policy, allow-list
//! replacement around live connections, limits fixed per connection, idle
//! keepalive, and the reclaim after a dead-peer verdict on every transport and
//! on Mode I targets.
use super::*;

use std::sync::atomic::{AtomicBool, Ordering};
use vnc_relay_adapters::net::TcpRelayStream;
use vnc_relay_application::ports::{RelayStreamError, TargetError, TargetGateway};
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

/// Waits until `sessions` active sessions hold every remaining resource.
async fn settled<C>(running: &Running, runtime: &RelayRuntime<C>, sessions: usize) {
    until(|| {
        let snapshot = runtime.snapshot(running.clock.as_ref());
        running.budget.current() as usize == 2 * sessions
            && running.waiting_budget.current() == 0
            && snapshot.target_connecting == 0
            && snapshot.waiting.is_empty()
            && snapshot.active.len() == sessions
    })
    .await;
}

async fn drained(running: &Running) {
    settled(running, &running.runtime, 0).await;
}

/// An endpoint that waits under `id`.
async fn registered(running: &Running, transport: Transport, server: bool, id: &str) -> Peer {
    let first = mark(running);
    let mut peer = open(running, transport, server, 1).await;
    peer.send(&request(id)).await;
    line_since(running, first, |line| line["event"] == "waiting_registered").await;
    peer
}

/// Sends the relay request that completes a session.
async fn started(running: &Running, peer: &mut Peer, value: &str) -> Value {
    let first = mark(running);
    peer.send(&request(value)).await;
    line_since(running, first, |line| line["event"] == "session_started").await
}

/// Whole seconds left on the kernel keepalive timer of each established
/// socket that `picks` selects by local and remote port. `None` while the
/// socket has another timer, such as a retransmission, or none at all.
#[cfg(target_os = "linux")]
fn keepalive_left(picks: impl Fn(u16, u16) -> bool) -> Vec<Option<u64>> {
    let table = std::fs::read_to_string("/proc/self/net/tcp")
        .unwrap_or_else(|e| panic!("socket table: {e}"));
    let port = |address: &str| {
        let (_, port) = address.split_once(':')?;
        u16::from_str_radix(port, 16).ok()
    };
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            // sl, local, remote, state, queues, timer:ticks, ...
            let fields: Vec<&str> = line.split_whitespace().collect();
            let &[_, local, remote, state, _, timer, ..] = fields.as_slice() else {
                return None;
            };
            if state != "01" || !picks(port(local)?, port(remote)?) {
                return None;
            }
            let (kind, ticks) = timer.split_once(':')?;
            let ticks = u64::from_str_radix(ticks, 16).ok()?;
            // Timer 2 is keepalive. The table counts 100 ticks per second.
            Some((kind == "02").then_some(ticks / 100))
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn entry_ports(running: &Running) -> [u16; 4] {
    [
        running.viewer_addr,
        running.server_addr,
        running.ws_addr,
        running.wss_addr,
    ]
    .map(|address| address.port())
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
    let mut target_ports = Vec::new();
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
        target_ports.push(to.port());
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

    // Every relay socket idled longer than its 10 s, so the kernel has probed
    // it. Without an answer it would be closed by now.
    #[cfg(target_os = "linux")]
    {
        let entries = entry_ports(&running);
        until(|| {
            let left = keepalive_left(|local, remote| {
                entries.contains(&local) || target_ports.contains(&remote)
            });
            // Both ends of 9 Mode II and 3 Mode I sessions, and one waiting.
            left.len() == 2 * 12 + 1
                && left
                    .iter()
                    .all(|left| left.is_some_and(|seconds| seconds <= 10))
        })
        .await;
    }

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

/// K as the socket itself reports it. socket2 reads the idle time and the
/// interval back on Linux only.
fn assert_keepalive(socket: &TcpStream, k: &KeepaliveSettings) {
    let socket = socket2::SockRef::from(socket);
    let got = |result: io::Result<u32>| result.unwrap_or_else(|e| panic!("keepalive: {e}"));
    assert_eq!(got(socket.keepalive().map(u32::from)), 1);
    assert_eq!(got(socket.tcp_keepalive_retries()), k.tcp_probes);
    #[cfg(target_os = "linux")]
    {
        let got = |result: io::Result<Duration>| result.unwrap_or_else(|e| panic!("K: {e}"));
        assert_eq!(got(socket.tcp_keepalive_time()), k.tcp_idle);
        assert_eq!(got(socket.tcp_keepalive_interval()), k.tcp_interval);
    }
}

fn websocket(peer: Peer) -> Client {
    match peer {
        Peer::WebSocket(client) => client,
        Peer::Tcp(_) => panic!("expected a WebSocket peer"),
    }
}

/// Receives `expected` at a WebSocket viewer. The relay sends each read from
/// the other side as one frame, so the largest frame shows that side's B. A
/// Ping here fails the case.
async fn largest_frame(viewer: &mut Client, expected: &[u8]) -> usize {
    let mut bytes = Vec::with_capacity(expected.len());
    let mut largest = 0;
    while bytes.len() < expected.len() {
        let frame = viewer.frame().await;
        assert!(
            matches!(frame.opcode, 0 | 2),
            "opcode {} on a viewer upgraded with a 30 s Ping",
            frame.opcode
        );
        largest = largest.max(frame.payload.len());
        bytes.extend_from_slice(&frame.payload);
    }
    assert!(bytes == expected, "relayed bytes changed");
    largest
}

#[tokio::test]
async fn fv_network_open_connections_keep_their_buffer_message_and_ping_limits() {
    let mut rng = Rng(0x1238);
    let running =
        Running::start_configured(false, KEEPALIVE, Duration::from_secs(60), |settings| {
            settings.limits.relay_connections = 16;
            // Two connections stay half-way while the settings change.
            settings.timeouts.handshake = Duration::from_secs(30);
            settings.timeouts.tls_upgrade = Duration::from_secs(30);
        })
        .await;
    let gateway = TcpTargetGateway::new(running.cell.clone());
    let apply = |buffer: usize, message: usize, keepalive: KeepaliveSettings| {
        update_settings(&running, |settings| {
            settings.limits.buffer_bytes = buffer as u32;
            settings.limits.ws_message_bytes = message as u32;
            settings.keepalive = keepalive;
        });
    };
    for round in 0..if crate::fv::extended() { 24 } else { 6 } {
        let transport = [Transport::Ws, Transport::Wss][round % 2];
        // The test client accepts frames up to M, the smallest message limit.
        let old_buffer = 40_000 + rng.below(20_000) as usize;
        let new_buffer = B + rng.below(B as u64 / 2) as usize;
        let old_k = KeepaliveSettings {
            tcp_idle: Duration::from_secs(3600),
            tcp_probes: 4 + rng.below(17) as u32,
            ..KEEPALIVE
        };
        let new_k = KeepaliveSettings {
            tcp_idle: Duration::from_secs(10),
            tcp_interval: Duration::from_secs(1),
            tcp_probes: 1 + rng.below(3) as u32,
            ws_ping: Duration::from_millis(200),
            ws_pong_timeout: Duration::from_secs(10),
        };
        apply(old_buffer, 2 * M, old_k);

        let ids: [String; 4] = std::array::from_fn(|i| format!("ID:{}", 70_000 + 4 * round + i));
        let mut viewers = Vec::new();
        for id in &ids {
            viewers.push(websocket(registered(&running, transport, false, id).await));
        }
        // Mode I: this viewer names its target only after the change.
        viewers.push(websocket(open(&running, transport, false, 1).await));
        let mut early = open(&running, Transport::Tcp, true, 1).await;
        started(&running, &mut early, &ids[0]).await;
        // Accepted before the change, upgraded after it.
        let late = from(1, running.ws_addr).await;
        until(|| running.budget.current() == 7).await;
        let listener = target().await;
        let to = listener
            .local_addr()
            .unwrap_or_else(|e| panic!("target address: {e}"));
        let dialed = target().await;
        let dial = dialed
            .local_addr()
            .unwrap_or_else(|e| panic!("dialed address: {e}"));
        let old_target = gateway
            .connect(dial)
            .await
            .unwrap_or_else(|e| panic!("dial before the change: {e}"))
            .into_inner();

        apply(new_buffer, M, new_k);

        let new_target = gateway
            .connect(dial)
            .await
            .unwrap_or_else(|e| panic!("dial after the change: {e}"))
            .into_inner();
        assert_keepalive(&old_target, &old_k);
        assert_keepalive(&new_target, &new_k);
        let mut late = wrap(late, false).await;
        let response = late.http(&upgrade_from(true, 1)).await;
        assert!(response.starts_with("HTTP/1.1 101 "), "{response}");
        let mut late = Peer::WebSocket(late);
        started(&running, &mut late, &ids[1]).await;
        let mut fresh_tcp = open(&running, Transport::Tcp, true, 1).await;
        started(&running, &mut fresh_tcp, &ids[2]).await;
        let mut fresh_ws = open(&running, Transport::Ws, true, 1).await;
        started(&running, &mut fresh_ws, &ids[3]).await;
        let first = mark(&running);
        viewers[4].binary(&request(&to.to_string())).await;
        let (accepted, _) = bounded(listener.accept())
            .await
            .unwrap_or_else(|e| panic!("target accept: {e}"));
        line_since(&running, first, |line| line["event"] == "session_started").await;
        let mut servers = [early, late, fresh_tcp, fresh_ws, Peer::Tcp(accepted)];

        // K of the sockets inside the real entry points and of the target.
        #[cfg(target_os = "linux")]
        {
            let entries = entry_ports(&running);
            until(|| {
                let left = keepalive_left(|local, _| entries.contains(&local));
                let count = |wanted: fn(u64) -> bool| {
                    left.iter().filter(|left| left.is_some_and(wanted)).count()
                };
                // Five viewers and two servers were accepted before the change.
                left.len() == 9
                    && count(|seconds| seconds > 600) == 7
                    && count(|seconds| seconds <= 10) == 2
            })
            .await;
            until(|| {
                let left = keepalive_left(|_, remote| remote == to.port());
                left.len() == 1 && left[0].is_some_and(|seconds| seconds <= 10)
            })
            .await;
        }

        // Kw is fixed at the upgrade: 200 ms here, and 30 s on every viewer.
        for index in [1, 3] {
            let Peer::WebSocket(server) = &mut servers[index] else {
                panic!("WebSocket server");
            };
            let frame = server.frame().await;
            assert_eq!(frame.opcode, 9, "Ping with the interval of the upgrade");
            server.send(10, true, &frame.payload).await;
        }
        for (index, (viewer, server)) in viewers.iter_mut().zip(&mut servers).enumerate() {
            let seed = (16 * round + index) as u8;
            // B is fixed at accept. A target uses the B of its viewer.
            let accepted_before = matches!(index, 0 | 1 | 4);
            let bytes = payload(seed, M);
            let mut largest = 0;
            for _ in 0..4 {
                server.send(&bytes).await;
                largest = largest.max(largest_frame(viewer, &bytes).await);
            }
            if accepted_before {
                assert!(
                    largest > new_buffer && largest <= old_buffer,
                    "case {index}: {largest} bytes with B {old_buffer}, then {new_buffer}"
                );
            } else {
                assert!(
                    largest <= new_buffer,
                    "case {index}: {largest} bytes with B {new_buffer}"
                );
            }
            // M is fixed at the upgrade, and every viewer upgraded with 2 M.
            let large = payload(!seed, M + 1);
            viewer.binary(&large).await;
            assert!(
                server.data(large.len()).await == large,
                "case {index}: message above the later M"
            );
            crate::fv::hit("238 238/B1");
        }
        for index in [1, 3] {
            let Peer::WebSocket(server) = &mut servers[index] else {
                panic!("WebSocket server");
            };
            // The frame header alone already exceeds M.
            bounded(server.wire.write_all(&masked_header(2, true, M + 1)))
                .await
                .unwrap_or_else(|e| panic!("oversized header: {e}"));
            let close = loop {
                let frame = server.frame().await;
                if frame.opcode != 9 {
                    break frame;
                }
            };
            assert_eq!(close.opcode, 8);
            assert_eq!(&close.payload[..2], &1009_u16.to_be_bytes());
            crate::fv::hit("238");
        }
        drop((viewers, servers));
        drained(&running).await;
    }
    running.finish().await;
}

/// Stands in for the socket error that the kernel raises after K: the
/// transport reports a dead peer on demand.
#[derive(Default)]
struct DeadSwitch {
    /// Raise the plain kernel error, for a socket whose owner classifies it.
    kernel: bool,
    dead: AtomicBool,
    wakers: Mutex<Vec<Waker>>,
}

impl DeadSwitch {
    fn poll(&self, cx: &Context<'_>) -> io::Result<()> {
        let mut wakers = lock(&self.wakers);
        if self.dead.load(Ordering::SeqCst) {
            return Err(if self.kernel {
                io::ErrorKind::TimedOut.into()
            } else {
                RelayStreamError::DeadConnection.into_io_error()
            });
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

/// A TCP relay stream, or the socket below TLS and WebSocket frames.
struct DyingStream<S> {
    inner: S,
    switch: Arc<DeadSwitch>,
}

impl<S: AsyncRead + Unpin> AsyncRead for DyingStream<S> {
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

impl<S: AsyncWrite + Unpin> AsyncWrite for DyingStream<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        this.switch.poll(cx)?;
        Pin::new(&mut this.inner).poll_write(cx, bytes)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffers: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        this.switch.poll(cx)?;
        Pin::new(&mut this.inner).poll_write_vectored(cx, buffers)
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

impl RelayStream for DyingStream<TcpRelayStream> {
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

/// The real target gateway, with a switch on each socket it connects.
struct DyingGateway {
    inner: TcpTargetGateway,
    dialed: Arc<Mutex<Vec<Arc<DeadSwitch>>>>,
}

impl TargetGateway for DyingGateway {
    type Stream = DyingStream<TcpRelayStream>;

    async fn resolve(&self, name: &str) -> Result<Vec<std::net::IpAddr>, TargetError> {
        self.inner.resolve(name).await
    }

    async fn connect(&self, address: SocketAddr) -> Result<Self::Stream, TargetError> {
        let inner = self.inner.connect(address).await?;
        let switch = Arc::new(DeadSwitch::default());
        lock(&self.dialed).push(Arc::clone(&switch));
        Ok(DyingStream { inner, switch })
    }
}

/// A second registry of the same service and budgets whose targets can die.
struct Targets {
    runtime: Arc<RelayRuntime<DyingGateway>>,
    dialed: Arc<Mutex<Vec<Arc<DeadSwitch>>>>,
}

impl Targets {
    fn new(running: &Running) -> Self {
        let dialed = Arc::default();
        let gateway = DyingGateway {
            inner: TcpTargetGateway::new(running.cell.clone()),
            dialed: Arc::clone(&dialed),
        };
        let runtime = Arc::new(RelayRuntime::new(
            gateway,
            Arc::new(RelayIdKey::generate().unwrap_or_else(|e| panic!("relay key: {e:?}"))),
            Arc::new(SessionIdKey::from_bytes(&[0x62; 32])),
            Arc::clone(&running.budget),
            Arc::clone(&running.waiting_budget),
            RelayRuntimeConfig { recent_closed: 32 },
            running.cell.clone(),
        ));
        Self { runtime, dialed }
    }
}

/// Runs the initial exchange of `stream` in the real relay service and hands
/// it to the registry of the entry points, or to `targets`.
async fn relayed<S: RelayStream + 'static>(
    running: &Running,
    targets: Option<&Targets>,
    stream: S,
    context: ConnectionContext,
    mut peer: Peer,
    value: &str,
) -> Peer {
    let permit = running
        .budget
        .try_acquire(8)
        .unwrap_or_else(|| panic!("admission"));
    let lifecycle = match targets {
        Some(targets) => targets.runtime.lifecycle(),
        None => running.runtime.lifecycle(),
    };
    let prepare = running
        .service
        .handle_connection(stream, context, None, permit, lifecycle);
    let send = async {
        if matches!(
            context.entry_point,
            EntryPoint::TcpViewer | EntryPoint::WsViewer | EntryPoint::WssViewer
        ) {
            match &mut peer {
                Peer::Tcp(tcp) => {
                    assert_eq!(read_tcp(tcp, VIEWER_GREETING.len()).await, VIEWER_GREETING);
                }
                Peer::WebSocket(client) => client.greeting().await,
            }
        }
        peer.send(&request(value)).await;
    };
    let (prepared, ()) = bounded(async { tokio::join!(prepare, send) }).await;
    let prepared = prepared.unwrap_or_else(|e| panic!("prepared: {e:?}"));
    let service = Arc::clone(&running.service);
    match targets {
        Some(targets) => {
            let runtime = Arc::clone(&targets.runtime);
            tokio::spawn(async move {
                let _ = service.dispatch(prepared, &runtime).await;
            });
        }
        None => {
            let runtime = Arc::clone(&running.runtime);
            tokio::spawn(async move {
                let _ = service.dispatch(prepared, &runtime).await;
            });
        }
    }
    peer
}

/// An endpoint of the real relay service whose socket can turn dead. WS and
/// WSS fail below the frames and TLS, where the kernel reports it.
async fn dying(
    running: &Running,
    targets: Option<&Targets>,
    transport: Transport,
    server: bool,
    value: &str,
) -> (Peer, Arc<DeadSwitch>) {
    let listener = target().await;
    let to = listener
        .local_addr()
        .unwrap_or_else(|e| panic!("address: {e}"));
    let (client, accepted) = tokio::join!(TcpStream::connect(to), listener.accept());
    let client = client.unwrap_or_else(|e| panic!("connect: {e}"));
    let (tcp, addr) = accepted.unwrap_or_else(|e| panic!("accept: {e}"));
    let tcp = TcpRelayStream::with_keepalive(tcp, &KEEPALIVE)
        .unwrap_or_else(|e| panic!("keepalive: {e}"));
    // The product classifies the kernel error of these sockets on Linux only.
    let kernel = cfg!(target_os = "linux") && transport != Transport::Tcp;
    let switch = Arc::new(DeadSwitch {
        kernel,
        ..DeadSwitch::default()
    });
    let now = running.clock.monotonic();
    let context = ConnectionContext {
        conn_id: ConnId::next(),
        entry_point: match (transport, server) {
            (Transport::Tcp, false) => EntryPoint::TcpViewer,
            (Transport::Tcp, true) => EntryPoint::TcpServer,
            (Transport::Ws, false) => EntryPoint::WsViewer,
            (Transport::Ws, true) => EntryPoint::WsServer,
            (Transport::Wss, false) => EntryPoint::WssViewer,
            (Transport::Wss, true) => EntryPoint::WssServer,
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
    let peer = if transport == Transport::Tcp {
        let stream = DyingStream {
            inner: tcp,
            switch: Arc::clone(&switch),
        };
        relayed(running, targets, stream, context, Peer::Tcp(client), value).await
    } else {
        let socket = DyingStream {
            inner: tcp.into_inner(),
            switch: Arc::clone(&switch),
        };
        let secure = transport == Transport::Wss;
        let tls = acceptor();
        let accept = async {
            let wire: Box<dyn Wire> = if secure {
                Box::new(
                    tls.accept(socket)
                        .await
                        .unwrap_or_else(|e| panic!("TLS accept: {e}")),
                )
            } else {
                Box::new(socket)
            };
            wire
        };
        let (wire, client) = bounded(async { tokio::join!(accept, wrap(client, secure)) }).await;
        let stream = WsRelayStream::new(wire, Vec::new(), M, B, transport, KEEPALIVE);
        let client = Peer::WebSocket(client);
        relayed(running, targets, stream, context, client, value).await
    };
    (peer, switch)
}

/// The dead endpoint loses its socket. Nothing can reach it any more, so it
/// sees neither data nor a Close frame.
async fn gone(peer: &mut Peer) {
    let mut bytes = Vec::new();
    let end = match peer {
        Peer::Tcp(tcp) => bounded(tcp.read_to_end(&mut bytes)).await,
        Peer::WebSocket(client) => bounded(client.wire.read_to_end(&mut bytes)).await,
    };
    match end {
        Ok(_) => {}
        // TLS reports a socket that ends without close_notify as UnexpectedEof.
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::ConnectionReset
                    | io::ErrorKind::ConnectionAborted
                    | io::ErrorKind::UnexpectedEof
            ) => {}
        Err(error) => panic!("dead endpoint: {error}"),
    }
    assert!(bytes.is_empty(), "bytes on a dead socket: {bytes:?}");
}

/// The survivor learns of the dead end and closes its own side in turn. TCP
/// ends with a FIN. WS and WSS carry the reason in the Close frame.
async fn released(survivor: &mut Peer) {
    survivor.rejected(4006, "dead_connection").await;
    if let Peer::Tcp(tcp) = survivor {
        bounded(tcp.shutdown())
            .await
            .unwrap_or_else(|e| panic!("survivor FIN: {e}"));
    }
}

#[tokio::test]
async fn fv_network_dead_waiting_peer_frees_its_id_and_places() {
    let mut rng = Rng(0x040);
    let running = Running::start(false).await;
    // Each transport and role dies, and each transport takes the ID over.
    for round in 0..if crate::fv::extended() { 90 } else { 18 } {
        let transport = TRANSPORTS[round % 3];
        let server = round / 3 % 2 == 0;
        let again = TRANSPORTS[round / 6 % 3];
        let partner = TRANSPORTS[rng.below(3) as usize];
        let id = format!("ID:{}", 50_000 + rng.below(1_000));
        let first = mark(&running);
        let (mut dead, switch) = dying(&running, None, transport, server, &id).await;
        let waiting = line_since(&running, first, |line| {
            line["event"] == "waiting_registered"
        })
        .await;
        switch.kill();
        let removed = line_since(&running, first, |line| line["event"] == "waiting_removed").await;
        assert_eq!(removed["reason"], "dead_connection", "{removed}");
        assert_eq!(removed["conn_id"], waiting["conn_id"], "{removed}");
        drained(&running).await;
        gone(&mut dead).await;

        let fresh = registered(&running, again, server, &id).await;
        let mut partner = open(&running, partner, !server, 1).await;
        started(&running, &mut partner, &id).await;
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
    let mut healthy_viewer = registered(&running, Transport::Tcp, false, "ID:60000").await;
    let mut healthy_server = open(&running, Transport::Tcp, true, 1).await;
    started(&running, &mut healthy_server, "ID:60000").await;
    // Each transport and role dies while paired with each transport.
    for round in 0..if crate::fv::extended() { 90 } else { 18 } {
        let transport = TRANSPORTS[round % 3];
        let server = round / 3 % 2 == 1;
        let other = TRANSPORTS[round / 6 % 3];
        let len = 1 + rng.below(4_096) as usize;
        let id = format!("ID:{}", 60_001 + round);
        let first = mark(&running);
        let (mut dead, switch) = dying(&running, None, transport, server, &id).await;
        let mut partner = open(&running, other, !server, 1).await;
        partner.send(&request(&id)).await;
        let session = line_since(&running, first, |line| line["event"] == "session_started").await;
        if server {
            exchange(&mut partner, &mut dead, round as u8, len).await;
        } else {
            exchange(&mut dead, &mut partner, round as u8, len).await;
        }
        switch.kill();
        released(&mut partner).await;
        let closed = line_since(&running, first, |line| line["event"] == "session_closed").await;
        assert_eq!(closed["session_id"], session["session_id"]);
        assert_eq!(closed["close_cause"], "dead_connection", "{closed}");
        assert_eq!(
            closed["side"],
            if server { "server" } else { "viewer" },
            "{closed}"
        );
        gone(&mut dead).await;
        settled(&running, &running.runtime, 1).await;
        exchange(&mut healthy_viewer, &mut healthy_server, round as u8, 128).await;

        // The ID of the ended session is free for a new one.
        let mut fresh = registered(&running, transport, server, &id).await;
        let mut partner = open(&running, other, !server, 1).await;
        let again = started(&running, &mut partner, &id).await;
        assert_ne!(again["session_id"], session["session_id"]);
        if server {
            exchange(&mut partner, &mut fresh, !(round as u8), len).await;
        } else {
            exchange(&mut fresh, &mut partner, !(round as u8), len).await;
        }
        crate::fv::hit("040");
        drop((fresh, partner));
        settled(&running, &running.runtime, 1).await;
    }
    drop((healthy_viewer, healthy_server));
    drained(&running).await;
    running.finish().await;
}

/// A Mode I session. The switches are those of the viewer and the target.
struct Dialed {
    viewer: Peer,
    target: Peer,
    switches: [Arc<DeadSwitch>; 2],
    session: Value,
}

async fn dial(
    running: &Running,
    targets: &Targets,
    transport: Transport,
    listener: &TcpListener,
) -> Dialed {
    let to = listener
        .local_addr()
        .unwrap_or_else(|e| panic!("target address: {e}"));
    let first = mark(running);
    let (viewer, viewer_switch) =
        dying(running, Some(targets), transport, false, &to.to_string()).await;
    let (target, _) = bounded(listener.accept())
        .await
        .unwrap_or_else(|e| panic!("target accept: {e}"));
    let session = line_since(running, first, |line| line["event"] == "session_started").await;
    assert_eq!(session["target_port"], to.port());
    let target_switch = lock(&targets.dialed)
        .pop()
        .unwrap_or_else(|| panic!("dialed target"));
    Dialed {
        viewer,
        target: Peer::Tcp(target),
        switches: [viewer_switch, target_switch],
        session,
    }
}

#[tokio::test]
async fn fv_network_dead_mode_one_end_closes_only_its_session() {
    let mut rng = Rng(0x2040);
    let running = Running::start(false).await;
    let targets = Targets::new(&running);
    let listener = target().await;
    let mut healthy = dial(&running, &targets, Transport::Tcp, &listener).await;
    // The target and the viewer die under each viewer transport.
    for round in 0..if crate::fv::extended() { 48 } else { 6 } {
        let transport = TRANSPORTS[round % 3];
        let target_dies = round / 3 % 2 == 0;
        let len = 1 + rng.below(4_096) as usize;
        let listener = target().await;
        let first = mark(&running);
        let mut session = dial(&running, &targets, transport, &listener).await;
        exchange(&mut session.viewer, &mut session.target, round as u8, len).await;
        session.switches[usize::from(target_dies)].kill();
        let (mut dead, mut survivor) = if target_dies {
            (session.target, session.viewer)
        } else {
            (session.viewer, session.target)
        };
        released(&mut survivor).await;
        let closed = line_since(&running, first, |line| line["event"] == "session_closed").await;
        assert_eq!(closed["session_id"], session.session["session_id"]);
        assert_eq!(closed["close_cause"], "dead_connection", "{closed}");
        assert_eq!(
            closed["side"],
            if target_dies { "target" } else { "viewer" },
            "{closed}"
        );
        gone(&mut dead).await;
        // Both places of L come back, also the one the target held.
        settled(&running, &targets.runtime, 1).await;
        exchange(&mut healthy.viewer, &mut healthy.target, round as u8, 128).await;

        let mut again = dial(&running, &targets, transport, &listener).await;
        assert_ne!(again.session["session_id"], closed["session_id"]);
        exchange(&mut again.viewer, &mut again.target, !(round as u8), len).await;
        crate::fv::hit("040");
        drop(again);
        settled(&running, &targets.runtime, 1).await;
    }
    drop(healthy);
    settled(&running, &targets.runtime, 0).await;
    running.finish().await;
}
