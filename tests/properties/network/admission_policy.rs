// attach: crates/adapters/src/net.rs
//! The relay admission step and accept loop with generated allow and deny
//! lists, limit changes, stop timing, and socket-option failures. The oracle
//! of an address list is the set of intervals the generator wrote.
use super::*;

use std::path::Path;
use std::sync::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use vnc_relay_application::reload::ConfigCandidate;
use vnc_relay_application::reload::snapshot::ReloadSnapshot;
use vnc_relay_domain::allow_list::{AllowList, IpItem};
use vnc_relay_domain::deny_list::{DenyEntry, DenyList};

const KINDS: [ListenerKind; 4] = [
    ListenerKind::TcpViewer,
    ListenerKind::TcpServer,
    ListenerKind::Ws,
    ListenerKind::Wss,
];

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }

    fn pick(&mut self, lo: u32, hi: u32) -> u32 {
        lo + u32::try_from(self.below(u64::from(hi - lo + 1))).unwrap()
    }
}

/// Addresses `lo..=hi` of the last group of 10.1.2.x or fd00::x.
#[derive(Debug, Clone, Copy)]
struct Span {
    v6: bool,
    lo: u8,
    hi: u8,
}

fn written(v6: bool, x: u8) -> String {
    if v6 {
        format!("fd00::{x:x}")
    } else {
        format!("10.1.2.{x}")
    }
}

impl Span {
    fn random(rng: &mut Rng) -> Self {
        let v6 = rng.below(4) == 0;
        let lo = 1 + rng.below(12) as u8;
        let hi = if rng.below(2) == 0 {
            lo
        } else {
            lo + rng.below(u64::from(13 - lo)) as u8
        };
        Self { v6, lo, hi }
    }

    fn text(self) -> String {
        let size = self.hi - self.lo + 1;
        if size == 1 {
            written(self.v6, self.lo)
        } else if size.is_power_of_two() && self.lo % size == 0 {
            let width = if self.v6 { 128 } else { 32 };
            format!(
                "{}/{}",
                written(self.v6, self.lo),
                width - size.trailing_zeros()
            )
        } else {
            format!(
                "{}-{}",
                written(self.v6, self.lo),
                written(self.v6, self.hi)
            )
        }
    }

    fn overlaps(self, other: Self) -> bool {
        self.v6 == other.v6 && self.lo <= other.hi && other.lo <= self.hi
    }
}

fn spans(rng: &mut Rng) -> Vec<Span> {
    (0..rng.below(4)).map(|_| Span::random(rng)).collect()
}

fn holds(list: &[Span], v6: bool, x: u8) -> bool {
    list.iter()
        .any(|span| span.v6 == v6 && span.lo <= x && x <= span.hi)
}

fn item(text: &str) -> IpItem {
    IpItem::parse(text).unwrap_or_else(|error| panic!("{text}: {error:?}"))
}

fn allow(list: &[Span]) -> AllowList {
    AllowList::new(list.iter().map(|span| item(&span.text())).collect())
}

fn deny(list: &[Span]) -> DenyList {
    DenyList::new(
        list.iter()
            .map(|span| {
                let text = span.text();
                let parsed = item(&text);
                DenyEntry::new(text, parsed)
            })
            .collect(),
    )
}

/// A peer of the pool; IPv4 sometimes arrives IPv4-mapped.
fn peer(rng: &mut Rng) -> (PeerIp, bool, u8) {
    let v6 = rng.below(4) == 0;
    let x = 1 + rng.below(12) as u8;
    let text = if !v6 && rng.below(3) == 0 {
        format!("::ffff:{}", written(false, x))
    } else {
        written(v6, x)
    };
    (PeerIp::new(text.parse().unwrap()), v6, x)
}

fn base() -> Settings {
    crate::config_file::parse(
        "[admin]\naccounts_file='accounts.toml'\n[management]\nlisten='127.0.0.1:8443'\n[status]\nlisten='127.0.0.1:9090'\n",
        Path::new("."),
    )
    .unwrap_or_else(|error| panic!("settings: {error:?}"))
}

/// Allows loopback on every entry point.
fn loopback() -> Settings {
    let mut settings = base();
    let list = AllowList::new(vec![item("127.0.0.1")]);
    settings.relay.tcp_viewer.allow = Some(list.clone());
    settings.relay.tcp_server.allow = Some(list.clone());
    for listener in [&mut settings.relay.ws, &mut settings.relay.wss] {
        listener.viewer.enabled = true;
        listener.viewer.allow = Some(list.clone());
    }
    settings
}

fn snapshot_of(settings: Settings) -> ReloadSnapshot<TlsAcceptor> {
    ReloadSnapshot::new(
        ConfigCandidate {
            settings,
            presence: Default::default(),
        },
        None,
        None,
    )
}

fn cell(settings: Settings) -> Arc<snapshot::Cell<TlsAcceptor>> {
    Arc::new(snapshot::Cell::new(snapshot_of(settings)))
}

fn source(kind: ListenerKind, cell: &Arc<snapshot::Cell<TlsAcceptor>>) -> AllowSource {
    let cell = Arc::clone(cell);
    match kind {
        ListenerKind::TcpViewer => AllowSource::tcp_viewer(cell),
        ListenerKind::TcpServer => AllowSource::tcp_server(cell),
        ListenerKind::Ws => AllowSource::ws(cell),
        ListenerKind::Wss => AllowSource::wss(cell),
    }
}

#[test]
fn fv_network_tcp_admission_judges_deny_then_its_own_allow_list() {
    let mut rng = Rng(0x001);
    for round in 0..if crate::fv::extended() { 40_000 } else { 1_500 } {
        let kind = KINDS[round % 2];
        let (ip, v6, x) = peer(&mut rng);
        let mut own = spans(&mut rng);
        let mut other = spans(&mut rng);
        let mut denied = spans(&mut rng);
        // Force the boundary shapes often enough.
        let this = Span { v6, lo: x, hi: x };
        match rng.below(4) {
            0 => {
                own.push(this);
                denied.push(this);
            }
            1 => {
                own.retain(|span| !span.overlaps(this));
                other.push(this);
            }
            _ => {}
        }
        let mut settings = base();
        let (viewer, server) = if kind == ListenerKind::TcpViewer {
            (&own, &other)
        } else {
            (&other, &own)
        };
        settings.relay.tcp_viewer.allow = Some(allow(viewer));
        settings.relay.tcp_server.allow = Some(allow(server));
        settings.relay.deny = deny(&denied);
        let limit = rng.pick(2, 4);
        settings.limits.relay_connections = limit;
        let cell = cell(settings);
        let budget = ConnectionBudget::new();
        let taken = rng.pick(0, limit);
        let _held: Vec<_> = (0..taken)
            .map(|_| budget.try_acquire(limit).unwrap())
            .collect();
        let policy = AcceptPolicy {
            allow: source(kind, &cell),
            relay_budget: Arc::clone(&budget),
        };
        let result = admit(&policy, ip);
        let expected = if holds(&denied, v6, x) {
            Err(RejectReason::IpDenied)
        } else if !holds(&own, v6, x) {
            Err(RejectReason::IpNotAllowed)
        } else if taken >= limit {
            Err(RejectReason::RelayConnectionLimit { limit })
        } else {
            Ok(())
        };
        let got = result.as_ref().map(|_| ()).map_err(|reason| *reason);
        assert_eq!(got, expected, "{ip} own {own:?} deny {denied:?}");
        assert_eq!(budget.current(), taken + u32::from(expected.is_ok()));

        let boundary = (holds(&own, v6, x) && holds(&denied, v6, x))
            || (!holds(&own, v6, x) && holds(&other, v6, x));
        crate::fv::hit(if boundary { "001 001/B1" } else { "001" });
        if holds(&denied, v6, x) || !holds(&own, v6, x) {
            crate::fv::hit(if taken < limit { "194 194/B1" } else { "194" });
            if !holds(&own, v6, x) {
                crate::fv::hit("372");
            }
        }
    }
}

#[test]
fn fv_network_shared_websocket_accept_uses_proxy_deny_then_enabled_role_union() {
    let mut rng = Rng(0x002);
    for round in 0..if crate::fv::extended() { 40_000 } else { 1_500 } {
        let kind = KINDS[2 + round % 2];
        let (ip, v6, x) = peer(&mut rng);
        let viewer = spans(&mut rng);
        let server = spans(&mut rng);
        let proxies = spans(&mut rng);
        let mut denied = spans(&mut rng);
        // Configuration refuses a deny item that overlaps a trusted proxy.
        denied.retain(|span| !proxies.iter().any(|proxy| span.overlaps(*proxy)));
        // A shared listener exists only with at least one enabled role.
        let (viewer_on, server_on) =
            [(true, true), (true, false), (false, true)][usize::try_from(rng.below(3)).unwrap()];
        let mut settings = base();
        let listener = if kind == ListenerKind::Ws {
            &mut settings.relay.ws
        } else {
            &mut settings.relay.wss
        };
        listener.trusted_proxies = allow(&proxies);
        listener.viewer.enabled = viewer_on;
        listener.server.enabled = server_on;
        listener.viewer.allow = Some(allow(&viewer));
        listener.server.allow = Some(allow(&server));
        settings.relay.deny = deny(&denied);
        let cell = cell(settings);
        let budget = ConnectionBudget::new();
        let policy = AcceptPolicy {
            allow: source(kind, &cell),
            relay_budget: Arc::clone(&budget),
        };
        let union = (viewer_on && holds(&viewer, v6, x)) || (server_on && holds(&server, v6, x));
        let expected = if holds(&proxies, v6, x) {
            Ok(())
        } else if holds(&denied, v6, x) {
            Err(RejectReason::IpDenied)
        } else if union {
            Ok(())
        } else {
            Err(RejectReason::IpNotAllowed)
        };
        let result = admit(&policy, ip);
        let got = result.as_ref().map(|_| ()).map_err(|reason| *reason);
        assert_eq!(
            got, expected,
            "{ip} viewer({viewer_on}) {viewer:?} server({server_on}) {server:?} proxy {proxies:?} deny {denied:?}"
        );
        assert_eq!(budget.current(), u32::from(expected.is_ok()));
        crate::fv::hit("002");
    }
}

#[test]
fn fv_network_relay_limit_changes_keep_held_places() {
    let mut rng = Rng(0x195);
    let peer = PeerIp::new("127.0.0.1".parse().unwrap());
    for _ in 0..if crate::fv::extended() { 2_000 } else { 100 } {
        let mut settings = loopback();
        let mut limit = rng.pick(2, 5);
        settings.limits.relay_connections = limit;
        let cell = cell(settings.clone());
        let budget = ConnectionBudget::new();
        let policy = AcceptPolicy {
            allow: AllowSource::tcp_viewer(Arc::clone(&cell)),
            relay_budget: Arc::clone(&budget),
        };
        let mut held: Vec<Permit> = Vec::new();
        // The limit before the latest change, until the next attempt.
        let mut previous = None;
        for _ in 0..60 {
            match rng.below(5) {
                0 if !held.is_empty() => {
                    let at = usize::try_from(rng.below(held.len() as u64)).unwrap();
                    drop(held.swap_remove(at));
                    assert_eq!(budget.current() as usize, held.len());
                    crate::fv::hit("193");
                }
                1 => {
                    previous = Some(limit);
                    limit = rng.pick(2, 5);
                    // Sometimes raise by exactly one place from a full budget.
                    if rng.below(2) == 0
                        && held.len() == previous.unwrap() as usize
                        && held.len() < 5
                    {
                        limit = previous.unwrap() + 1;
                    }
                    settings.limits.relay_connections = limit;
                    cell.replace(snapshot_of(settings.clone()));
                    assert_eq!(
                        budget.current() as usize,
                        held.len(),
                        "change revokes nothing"
                    );
                }
                _ => {
                    let used = u32::try_from(held.len()).unwrap();
                    let expected = if used < limit {
                        Ok(())
                    } else {
                        Err(RejectReason::RelayConnectionLimit { limit })
                    };
                    let result = admit(&policy, peer);
                    let got = result.as_ref().map(|_| ()).map_err(|reason| *reason);
                    assert_eq!(got, expected, "held {used} limit {limit}");
                    held.extend(result.ok().map(|(permit, _)| permit));
                    assert_eq!(budget.current() as usize, held.len());
                    crate::fv::hit("192 193");
                    match previous.take() {
                        Some(old) if old > limit && used >= limit => crate::fv::hit("195"),
                        Some(old) if old < limit && old <= used && used < limit => {
                            crate::fv::hit(if used == old && limit == old + 1 {
                                "196 196/B1"
                            } else {
                                "196"
                            });
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

async fn within<T>(future: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), future)
        .await
        .unwrap_or_else(|error| panic!("network step did not finish: {error}"))
}

async fn until(mut done: impl FnMut() -> bool) {
    within(async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
}

struct Events(mpsc::UnboundedSender<Event>);

impl EventSink for Events {
    fn record(&self, event: &Event) {
        let _ = self.0.send(event.clone());
    }
}

/// The next accept decision: the connection ID, or why it was refused.
async fn decision(events: &mut mpsc::UnboundedReceiver<Event>) -> Result<ConnId, RejectReason> {
    within(async {
        loop {
            match events.recv().await.unwrap() {
                Event::ConnectionAccepted { conn_id, .. } => return Ok(conn_id),
                Event::ConnectionRejected { reason, .. } => return Err(reason),
                _ => {}
            }
        }
    })
    .await
}

async fn listener() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    (listener, address)
}

async fn closed_without_bytes(client: &mut TcpStream) {
    let mut byte = [0; 1];
    match within(client.read(&mut byte)).await {
        Ok(0) => {}
        Err(error) if error.kind() == ErrorKind::ConnectionReset => {}
        other => panic!("expected a close without data: {other:?}"),
    }
}

async fn echoes(client: &mut TcpStream, byte: u8) {
    within(client.write_all(&[byte])).await.unwrap();
    let mut back = [0; 1];
    within(client.read_exact(&mut back)).await.unwrap();
    assert_eq!(back[0], byte);
}

#[tokio::test]
async fn fv_network_lowered_limit_keeps_open_relay_sockets_working() {
    let mut rng = Rng(0x1195);
    for _ in 0..if crate::fv::extended() { 24 } else { 4 } {
        let mut settings = loopback();
        let start = rng.pick(3, 5);
        settings.limits.relay_connections = start;
        let cell = cell(settings.clone());
        let budget = ConnectionBudget::new();
        let (socket, address) = listener().await;
        let (events, mut received) = mpsc::unbounded_channel();
        let (stop, stopped) = watch::channel(false);
        let task = tokio::spawn(accept_connections(
            ListenerKind::TcpViewer,
            socket,
            AcceptPolicy {
                allow: AllowSource::tcp_viewer(Arc::clone(&cell)),
                relay_budget: Arc::clone(&budget),
            },
            Arc::new(Events(events)),
            stopped,
            |mut stream: TcpStream, _, permit: Permit, _| async move {
                let mut buffer = [0; 16];
                while let Ok(read @ 1..) = stream.read(&mut buffer).await {
                    if stream.write_all(&buffer[..read]).await.is_err() {
                        break;
                    }
                }
                drop(stream);
                drop(permit);
            },
        ));
        let mut clients = Vec::new();
        for _ in 0..start {
            let mut client = TcpStream::connect(address).await.unwrap();
            assert!(decision(&mut received).await.is_ok());
            echoes(&mut client, 1).await;
            clients.push(client);
        }
        let lower = rng.pick(2, start - 1);
        settings.limits.relay_connections = lower;
        cell.replace(snapshot_of(settings.clone()));
        for (index, client) in clients.iter_mut().enumerate() {
            echoes(client, index as u8).await;
        }
        let mut refused = TcpStream::connect(address).await.unwrap();
        assert_eq!(
            decision(&mut received).await,
            Err(RejectReason::RelayConnectionLimit { limit: lower })
        );
        closed_without_bytes(&mut refused).await;
        assert_eq!(budget.current(), start);
        crate::fv::hit("195");

        while clients.len() >= lower as usize {
            clients.pop();
            let used = u32::try_from(clients.len()).unwrap();
            until(|| budget.current() == used).await;
            let mut next = TcpStream::connect(address).await.unwrap();
            let got = decision(&mut received).await.map(|_| ());
            if used < lower {
                assert_eq!(got, Ok(()));
                echoes(&mut next, 7).await;
                clients.push(next);
                break;
            }
            assert_eq!(
                got,
                Err(RejectReason::RelayConnectionLimit { limit: lower })
            );
            crate::fv::hit("195 193");
        }
        // Full at the new limit, then exactly one place more.
        assert_eq!(clients.len(), lower as usize);
        let mut refused = TcpStream::connect(address).await.unwrap();
        assert!(decision(&mut received).await.is_err());
        closed_without_bytes(&mut refused).await;
        settings.limits.relay_connections = lower + 1;
        cell.replace(snapshot_of(settings.clone()));
        let mut admitted = TcpStream::connect(address).await.unwrap();
        assert!(decision(&mut received).await.is_ok());
        echoes(&mut admitted, 9).await;
        assert_eq!(budget.current(), lower + 1);
        crate::fv::hit("196 196/B1");

        drop(clients);
        drop(admitted);
        until(|| budget.current() == 0).await;
        stop.send_replace(true);
        within(task).await.unwrap();
    }
}

#[tokio::test]
async fn fv_network_no_relay_connection_is_taken_after_stop() {
    let mut rng = Rng(0x171);
    for round in 0..if crate::fv::extended() { 96 } else { 16 } {
        let kind = KINDS[round % 4];
        let drop_sender = rng.below(2) == 0;
        let before = rng.below(3);
        let queued = 1 + rng.below(4);
        let cell = cell(loopback());
        let budget = ConnectionBudget::new();
        let (socket, address) = listener().await;
        let (events, mut received) = mpsc::unbounded_channel();
        let (stop, stopped) = watch::channel(false);
        let served = Arc::new(Mutex::new(0));
        let count = Arc::clone(&served);
        let task = tokio::spawn(accept_connections(
            kind,
            socket,
            AcceptPolicy {
                allow: source(kind, &cell),
                relay_budget: Arc::clone(&budget),
            },
            Arc::new(Events(events)),
            stopped,
            move |_, _, _, _| {
                *count.lock().unwrap() += 1;
                async {}
            },
        ));
        for taken in 1..=before {
            let _client = TcpStream::connect(address).await.unwrap();
            assert!(decision(&mut received).await.is_ok());
            until(|| *served.lock().unwrap() == taken).await;
        }
        // No await from the stop to the last connect: on this one-thread
        // runtime the loop sees the stop and the ready accepts together.
        if drop_sender {
            drop(stop);
        } else {
            stop.send_replace(true);
        }
        let waiting: Vec<_> = (0..queued)
            .map(|_| std::net::TcpStream::connect(address).unwrap())
            .collect();
        within(task).await.unwrap();
        assert_eq!(*served.lock().unwrap(), before, "{kind:?}");
        assert!(received.try_recv().is_err(), "a decision after stop");
        assert_eq!(budget.current(), 0);
        for client in waiting {
            client.set_nonblocking(true).unwrap();
            let mut client = TcpStream::from_std(client).unwrap();
            closed_without_bytes(&mut client).await;
            crate::fv::hit("171 171/B1");
        }
    }
}

#[tokio::test]
async fn fv_network_permits_balance_across_socket_option_failures() {
    let mut rng = Rng(0x193);
    for round in 0..if crate::fv::extended() { 40 } else { 8 } {
        let kind = KINDS[round % 4];
        let cell = cell(loopback());
        let budget = ConnectionBudget::new();
        let (socket, address) = listener().await;
        let (events, mut received) = mpsc::unbounded_channel();
        let (stop, stopped) = watch::channel(false);
        let fail = Arc::new(Mutex::new(false));
        let inject = Arc::clone(&fail);
        let task = tokio::spawn(accept_connections_with_keepalive(
            kind,
            socket,
            AcceptPolicy {
                allow: source(kind, &cell),
                relay_budget: Arc::clone(&budget),
            },
            Arc::new(Events(events)),
            stopped,
            |mut stream: TcpStream, _, permit: Permit, _| async move {
                let mut buffer = [0; 1];
                let _ = stream.read(&mut buffer).await;
                drop(stream);
                drop(permit);
            },
            move |stream, settings| {
                if *inject.lock().unwrap() {
                    Err(io::Error::other("injected socket option failure"))
                } else {
                    set_keepalive(stream, settings)
                }
            },
        ));
        let mut live = Vec::new();
        for _ in 0..24 {
            if rng.below(3) == 0 && !live.is_empty() {
                let at = usize::try_from(rng.below(live.len() as u64)).unwrap();
                drop(live.swap_remove(at));
                let used = u32::try_from(live.len()).unwrap();
                until(|| budget.current() == used).await;
                crate::fv::hit("193");
                continue;
            }
            let broken = rng.below(3) == 0;
            *fail.lock().unwrap() = broken;
            let mut client = TcpStream::connect(address).await.unwrap();
            assert!(decision(&mut received).await.is_ok());
            if broken {
                // The loop releases the place in the same poll that logs the abort.
                let aborted = within(received.recv()).await.unwrap();
                assert!(
                    matches!(aborted, Event::ConnectionAborted { .. }),
                    "{aborted:?}"
                );
                closed_without_bytes(&mut client).await;
                assert_eq!(budget.current() as usize, live.len());
                crate::fv::hit("193 193/B1");
            } else {
                live.push(client);
                let used = u32::try_from(live.len()).unwrap();
                until(|| budget.current() == used).await;
                crate::fv::hit("193");
            }
        }
        drop(live);
        until(|| budget.current() == 0).await;
        stop.send_replace(true);
        within(task).await.unwrap();
    }
}

#[tokio::test]
async fn fv_network_every_entry_point_hands_out_distinct_connection_ids() {
    let mut rng = Rng(0x197);
    let cell = cell(loopback());
    let budget = ConnectionBudget::new();
    let (events, mut received) = mpsc::unbounded_channel();
    let log: Arc<dyn EventSink> = Arc::new(Events(events));
    let (stop, stopped) = watch::channel(false);
    let served = Arc::new(Mutex::new(Vec::new()));
    let mut addresses = Vec::new();
    let mut tasks = Vec::new();
    for kind in KINDS {
        let (socket, address) = listener().await;
        addresses.push(address);
        let served = Arc::clone(&served);
        tasks.push(tokio::spawn(accept_connections(
            kind,
            socket,
            AcceptPolicy {
                allow: source(kind, &cell),
                relay_budget: Arc::clone(&budget),
            },
            Arc::clone(&log),
            stopped.clone(),
            move |_, conn: Accepted, _, _| {
                served.lock().unwrap().push(conn.conn_id);
                async {}
            },
        )));
    }
    let others = std::thread::spawn(|| (0..2_000).map(|_| ConnId::next()).collect::<Vec<_>>());
    let mut seen = std::collections::HashSet::new();
    let mut logged = Vec::new();
    let mut last = 0;
    for _ in 0..if crate::fv::extended() { 600 } else { 80 } {
        let at = usize::try_from(rng.below(4)).unwrap();
        let _client = TcpStream::connect(addresses[at]).await.unwrap();
        let id = decision(&mut received).await.unwrap();
        assert!(seen.insert(id), "{id} handed out twice");
        logged.push(id);
        until(|| served.lock().unwrap().len() == logged.len()).await;
        assert_eq!(served.lock().unwrap().last(), Some(&id));
        crate::fv::hit(if logged.len() > 1 && at != last {
            "197 197/B1"
        } else {
            "197"
        });
        last = at;
    }
    for id in others.join().unwrap() {
        assert!(seen.insert(id), "{id} handed out twice");
        crate::fv::hit("197");
    }
    stop.send_replace(true);
    for task in tasks {
        within(task).await.unwrap();
    }
}

#[tokio::test]
async fn fv_network_accepted_connections_keep_their_buffer_and_socket_settings() {
    let mut rng = Rng(0x238);
    let mut settings = loopback();
    let cell = cell(settings.clone());
    let budget = ConnectionBudget::new();
    let (socket, address) = listener().await;
    let (events, mut received) = mpsc::unbounded_channel();
    let (stop, stopped) = watch::channel(false);
    let applied = Arc::new(Mutex::new(Vec::new()));
    let served = Arc::new(Mutex::new(Vec::new()));
    let record_applied = Arc::clone(&applied);
    let record_served = Arc::clone(&served);
    let task = tokio::spawn(accept_connections_with_keepalive(
        ListenerKind::TcpViewer,
        socket,
        AcceptPolicy {
            allow: AllowSource::tcp_viewer(Arc::clone(&cell)),
            relay_budget: budget,
        },
        Arc::new(Events(events)),
        stopped,
        move |stream: TcpStream, conn: Accepted, _, _| {
            record_served
                .lock()
                .unwrap()
                .push((conn.peer_addr.port(), conn.settings, stream));
            async {}
        },
        move |stream, keepalive| {
            record_applied
                .lock()
                .unwrap()
                .push((stream.peer_addr()?.port(), *keepalive));
            set_keepalive(stream, keepalive)
        },
    ));
    let mut expected: Vec<(u16, usize, u64, u64, u32, u32, u32)> = Vec::new();
    let mut clients = Vec::new();
    for round in 0..if crate::fv::extended() { 300 } else { 40 } {
        // Every other round lowers B and K right after the previous accept.
        let lower = match expected.last() {
            Some(&(_, b, _, _, idle, ..)) if round % 2 == 1 && b > 16_384 && idle > 10 => {
                Some((u32::try_from(b).unwrap(), idle))
            }
            _ => None,
        };
        let (max_buffer, max_idle) = lower.map_or((4_194_304, 3600), |(b, i)| (b - 1, i - 1));
        let buffer = rng.pick(16_384, max_buffer);
        let idle = rng.pick(10, max_idle);
        let (handshake, upgrade) = (rng.pick(1, 120), rng.pick(1, 120));
        let (interval, probes) = (rng.pick(1, 300), rng.pick(1, 20));
        settings.limits.buffer_bytes = buffer;
        settings.timeouts.handshake = Duration::from_secs(handshake.into());
        settings.timeouts.tls_upgrade = Duration::from_secs(upgrade.into());
        settings.keepalive.tcp_idle = Duration::from_secs(idle.into());
        settings.keepalive.tcp_interval = Duration::from_secs(interval.into());
        settings.keepalive.tcp_probes = probes;
        cell.replace(snapshot_of(settings.clone()));

        let client = TcpStream::connect(address).await.unwrap();
        let port = client.local_addr().unwrap().port();
        assert!(decision(&mut received).await.is_ok());
        until(|| served.lock().unwrap().len() == expected.len() + 1).await;
        clients.push(client);
        expected.push((
            port,
            buffer as usize,
            handshake.into(),
            upgrade.into(),
            idle,
            interval,
            probes,
        ));
        let served = served.lock().unwrap();
        let applied = applied.lock().unwrap();
        assert_eq!(applied.len(), expected.len());
        for ((want, got), socket) in expected.iter().zip(served.iter()).zip(applied.iter()) {
            let &(port, buffer, handshake, upgrade, idle, interval, probes) = want;
            let (served_port, accepted, stream) = got;
            assert_eq!((*served_port, socket.0), (port, port));
            assert_eq!(accepted.buffer_bytes, buffer);
            assert_eq!(accepted.handshake, Duration::from_secs(handshake));
            assert_eq!(accepted.upgrade, Duration::from_secs(upgrade));
            for k in [accepted.keepalive, socket.1] {
                assert_eq!(k.tcp_idle, Duration::from_secs(idle.into()));
                assert_eq!(k.tcp_interval, Duration::from_secs(interval.into()));
                assert_eq!(k.tcp_probes, probes);
            }
            let socket = SockRef::from(stream);
            assert!(socket.keepalive().unwrap());
            assert!(stream.nodelay().unwrap());
            // socket2 reads the timing options back on Linux only.
            #[cfg(target_os = "linux")]
            {
                assert_eq!(
                    socket.tcp_keepalive_time().unwrap(),
                    Duration::from_secs(idle.into())
                );
                assert_eq!(
                    socket.tcp_keepalive_interval().unwrap(),
                    Duration::from_secs(interval.into())
                );
                assert_eq!(socket.tcp_keepalive_retries().unwrap(), probes);
            }
        }
        crate::fv::hit(if lower.is_some() { "238 238/B1" } else { "238" });
    }
    stop.send_replace(true);
    within(task).await.unwrap();
}
