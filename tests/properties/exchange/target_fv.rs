// attach: crates/app/src/relay.rs::tests
//! Generated Mode I target and hand-over checks through the real
//! `RelayService::dispatch` (FV-006, 011~015, 200~202, 237, 239). Expected
//! values come from relay.md §3.2, relay-session.md §4 and the generated
//! parts of each scenario, never from `TargetPolicy` or `connect`.

use super::*;
use crate::events::{AbortReason, Event, RejectReason, Stage, TargetFailureReason};
use std::net::IpAddr;
use vnc_relay_domain::allow_list::IpItem;
use vnc_relay_domain::deny_list::{DenyEntry, DenyList};
use vnc_relay_domain::target_policy::TargetItem;

const SEED: u64 = 0x0012_0200_0237_0001;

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

fn millis(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn policy(items: &[String]) -> TargetPolicy {
    TargetPolicy::new(
        items
            .iter()
            .map(|item| TargetItem::parse(item).unwrap_or_else(|error| panic!("{item}: {error:?}")))
            .collect(),
    )
}

/// A target socket, its far end, and whether the relay has dropped it.
fn target_socket() -> (
    FakeRelayStream,
    DuplexStream,
    Arc<std::sync::atomic::AtomicBool>,
) {
    let (stream, peer) = tokio::io::duplex(4096);
    let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = dropped.clone();
    let stream = FakeRelayStream {
        stream,
        actions: Arc::new(Mutex::new(Vec::new())),
        failure: None,
        block_close: false,
        on_drop: Some(Arc::new(move || flag.store(true, Ordering::SeqCst))),
        eof_signal: None,
        panic_after_eof: None,
        jump_on_data: None,
    };
    (stream, peer, dropped)
}

fn seed_attempt(harness: &Harness, delay: Duration, result: Result<FakeRelayStream, TargetError>) {
    harness
        .runtime
        .connector
        .attempts
        .lock()
        .expect("attempts")
        .push_back(Attempt { delay, result });
}

fn calls(harness: &Harness) -> Vec<SocketAddr> {
    harness
        .runtime
        .connector
        .calls
        .lock()
        .expect("calls")
        .clone()
}

async fn drained(peer: &mut DuplexStream) -> Vec<u8> {
    let mut out = Vec::new();
    peer.read_to_end(&mut out).await.expect("peer read");
    out
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_trailing_bytes_are_relayed_once() {
    let mut rng = Rng(SEED ^ 6);
    for case in 0..if crate::fv::extended() { 600 } else { 80 } {
        let b = [1, 7, 16, 250, 1024][rng.below(5)];
        let harness = Harness::new(4, 2, b, &["192.0.2.10:5900"]);
        let len = rng.below((3 * b + 8).min(1500));
        let early = rng.bytes(len);
        let len = rng.below(200);
        let later = rng.bytes(len);
        let len = rng.below((3 * b + 8).min(1500));
        let other_early = rng.bytes(len);
        let len = rng.below(200);
        let other_later = rng.bytes(len);
        let sent = [early.clone(), later.clone()].concat();
        let note = format!("case {case} B {b}");
        if case % 3 == 0 {
            let (stream, mut target, _) = target_socket();
            seed_attempt(&harness, millis(rng.below(50) as u64), Ok(stream));
            let (prepared, mut viewer, _) = harness
                .prepare(Role::Viewer, "192.0.2.10:5900", &early)
                .await;
            viewer.write_all(&later).await.expect("later");
            viewer.shutdown().await.expect("viewer eof");
            target.write_all(&other_later).await.expect("reply");
            target.shutdown().await.expect("target eof");
            harness
                .service
                .dispatch(prepared, &harness.runtime)
                .await
                .expect("session");
            assert_eq!(drained(&mut target).await, sent, "{note}");
            assert_eq!(drained(&mut viewer).await, other_later, "{note}");
        } else {
            let other_sent = [other_early.clone(), other_later.clone()].concat();
            let roles = if case % 3 == 1 {
                [Role::Viewer, Role::Server]
            } else {
                [Role::Server, Role::Viewer]
            };
            let (prepared, mut first, _) = harness.prepare(roles[0], "ID:6", &early).await;
            let first_task = harness.start(prepared);
            settle().await;
            // Part of the later data arrives while the first connection still waits.
            let split = rng.below(later.len() + 1);
            first
                .write_all(&later[..split])
                .await
                .expect("waiting data");
            settle().await;
            let (prepared, mut second, _) = harness.prepare(roles[1], "ID:6", &other_early).await;
            let second_task = harness.start(prepared);
            settle().await;
            assert_eq!(harness.snapshot().active.len(), 1, "{note}");
            first.write_all(&later[split..]).await.expect("later");
            second.write_all(&other_later).await.expect("other later");
            first.shutdown().await.expect("eof");
            second.shutdown().await.expect("eof");
            first_task.await.expect("first").expect("first session");
            second_task.await.expect("second").expect("second session");
            assert_eq!(drained(&mut second).await, sent, "{note}");
            assert_eq!(drained(&mut first).await, other_sent, "{note}");
        }
        crate::fv::hit("006");
    }
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_denied_client_never_reaches_a_target() {
    let mut rng = Rng(SEED ^ 11);
    for case in 0..if crate::fv::extended() { 900 } else { 180 } {
        let v6 = rng.below(3) == 0;
        let denied = rng.below(4) != 0;
        let forwarded = rng.below(3) == 0;
        // 0: list in place before the exchange, 1: replaced during it, 2: after it.
        let timing = rng.below(3);
        let x = 10 + rng.below(200);
        let address: IpAddr = if v6 {
            format!("2001:db8::{x:x}").parse().expect("v6")
        } else {
            format!("203.0.113.{x}").parse().expect("v4")
        };
        let item = match (v6, denied, rng.below(3)) {
            (false, true, 0) => format!("203.0.113.{x}"),
            (false, true, 1) => "203.0.113.0/24".to_owned(),
            (false, true, _) => format!("203.0.113.{}-203.0.113.{}", x - 1, x + 1),
            (false, false, 0) => format!("203.0.113.{}", x + 1),
            (false, false, 1) => "203.0.114.0/24".to_owned(),
            (false, false, _) => format!("203.0.113.{}-203.0.113.{}", x + 1, x + 5),
            (true, true, 0) => format!("2001:db8::{x:x}"),
            (true, true, 1) => "2001:db8::/64".to_owned(),
            (true, true, _) => format!("2001:db8::{:x}-2001:db8::{:x}", x - 1, x + 1),
            (true, false, 0) => format!("2001:db8::{:x}", x + 1),
            (true, false, 1) => "2001:db8:1::/64".to_owned(),
            (true, false, _) => format!("2001:db8::{:x}-2001:db8::{:x}", x + 1, x + 5),
        };
        let list = DenyList::new(vec![DenyEntry::new(
            item.clone(),
            IpItem::parse(&item).unwrap_or_else(|error| panic!("{item}: {error:?}")),
        )]);
        let named = rng.below(2) == 0;
        let target = if named {
            "host.example:5900"
        } else {
            "192.0.2.10:5900"
        };
        let harness = Harness::new(3, 1, 8, &["host.example:5900", "192.0.2.10:5900"]);
        *harness.runtime.connector.resolved.lock().expect("resolve") =
            Ok(vec!["192.0.2.10".parse().expect("ip")]);
        seed_attempt(&harness, Duration::ZERO, Err(TargetError::ConnectRefused));
        let install = || {
            harness
                .settings
                .change(|settings| settings.relay.deny = list.clone())
        };

        let (stream, mut peer) = tokio::io::duplex(4096);
        let actions = Arc::new(Mutex::new(Vec::new()));
        let stream = FakeRelayStream {
            stream,
            actions: actions.clone(),
            failure: None,
            block_close: false,
            on_drop: None,
            eof_signal: None,
            panic_after_eof: None,
            jump_on_data: None,
        };
        // A dual-stack listener reports IPv4 peers as mapped addresses.
        let seen = match address {
            IpAddr::V4(v4) if rng.below(3) == 0 => IpAddr::V6(v4.to_ipv6_mapped()),
            other => other,
        };
        let socket_ip: IpAddr = if forwarded {
            "192.0.2.77".parse().expect("proxy")
        } else {
            seen
        };
        let context = ConnectionContext {
            conn_id: ConnId::next(),
            entry_point: if forwarded {
                EntryPoint::WsViewer
            } else {
                EntryPoint::TcpViewer
            },
            peer_ip: PeerIp::new(socket_ip),
            forwarded_ip: forwarded.then(|| PeerIp::new(seen)),
            peer_addr: SocketAddr::new(socket_ip, 40_000),
            accepted_wall: harness.clock.wall(),
            accepted_at: harness.clock.monotonic(),
            exchange_at: harness.clock.monotonic(),
            buffer_bytes: 8,
            handshake: Duration::from_secs(10),
        };
        if timing == 0 {
            install();
        }
        let mut request = [0_u8; HANDSHAKE_REQUEST_LEN];
        request[..target.len()].copy_from_slice(target.as_bytes());
        let mut exchange = Box::pin(harness.service.handle_connection(
            stream,
            context,
            None,
            harness.budget.try_acquire(3).expect("L"),
            harness.runtime.lifecycle(),
        ));
        let split = 1 + rng.below(HANDSHAKE_REQUEST_LEN - 1);
        peer.write_all(&request[..split]).await.expect("part");
        future::poll_fn(|cx| {
            assert!(exchange.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        if timing == 1 {
            install();
        }
        peer.write_all(&request[split..]).await.expect("rest");
        let prepared = exchange.await.expect("prepared");
        if timing == 2 {
            install();
        }
        let result = harness.service.dispatch(prepared, &harness.runtime).await;
        let note = format!("case {case} {item} {address} forwarded {forwarded} timing {timing}");
        let resolved = harness.runtime.connector.names.lock().expect("names").len();
        if denied {
            assert!(
                matches!(
                    result,
                    Err(RelayDispatchError::Rejected(RejectReason::IpDenied))
                ),
                "{note}: {result:?}"
            );
            assert_eq!(resolved, 0, "{note}");
            assert!(calls(&harness).is_empty(), "{note}");
            assert_eq!(harness.free_places(&harness.budget), 3, "{note}");
            assert_eq!(harness.snapshot().target_connecting, 0, "{note}");
            assert!(
                actions
                    .lock()
                    .expect("actions")
                    .contains(&RelayCloseAction::IpDenied),
                "{note}"
            );
            let events = harness.events();
            assert!(
                matches!(
                    events.as_slice(),
                    [Event::RegistrationRejected {
                        reason: RejectReason::IpDenied,
                        ..
                    }]
                ),
                "{note}: {events:?}"
            );
            crate::fv::hit("011");
            if timing == 1 {
                crate::fv::hit("011/B1");
            }
        } else {
            // Control: the same request from an address outside the item does connect.
            assert_eq!(resolved, usize::from(named), "{note}");
            assert_eq!(calls(&harness).len(), 1, "{note}");
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Allowed {
    V4(u8, u8),
    V6(u16, u16),
    Name,
}

#[derive(Debug, Clone, Copy)]
enum Candidate {
    V4(u8),
    Mapped(u8),
    V6(u16),
}

impl Candidate {
    fn random(rng: &mut Rng) -> Self {
        match rng.below(4) {
            0 => Self::Mapped(rng.below(8) as u8),
            1 => Self::V6(rng.below(4) as u16),
            _ => Self::V4(rng.below(8) as u8),
        }
    }

    fn address(self) -> IpAddr {
        match self {
            Self::V4(x) => format!("192.0.2.{x}"),
            Self::Mapped(x) => format!("::ffff:192.0.2.{x}"),
            Self::V6(x) => format!("2001:db8::{x}"),
        }
        .parse()
        .expect("candidate")
    }

    /// The address the socket must use: mapped IPv4 is IPv4.
    fn canonical(self) -> IpAddr {
        match self {
            Self::Mapped(x) => Self::V4(x).address(),
            other => other.address(),
        }
    }

    fn matches(self, allowed: Allowed) -> bool {
        match (self, allowed) {
            (Self::V4(x) | Self::Mapped(x), Allowed::V4(low, high)) => (low..=high).contains(&x),
            (Self::V6(x), Allowed::V6(low, high)) => (low..=high).contains(&x),
            _ => false,
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_only_permitted_final_addresses_are_tried() {
    let mut rng = Rng(SEED ^ 12);
    for case in 0..if crate::fv::extended() { 4000 } else { 600 } {
        let mut items = Vec::new();
        let mut text = Vec::new();
        let count = 1 + rng.below(4);
        for index in 0..=count {
            let low_port = 5899 + rng.below(3) as u16;
            let high_port = low_port + rng.below(3) as u16;
            let ports = if low_port == high_port {
                format!("{low_port}")
            } else {
                format!("{low_port}-{high_port}")
            };
            // The last item is the DNS name, present in three of four cases.
            let (host, allowed) = if index == count {
                if rng.below(4) == 0 {
                    break;
                }
                ("host.example".to_owned(), Allowed::Name)
            } else {
                match rng.below(4) {
                    0 => {
                        let x = rng.below(8) as u8;
                        (format!("192.0.2.{x}"), Allowed::V4(x, x))
                    }
                    1 => {
                        let base = 4 * rng.below(2) as u8;
                        (format!("192.0.2.{base}/30"), Allowed::V4(base, base + 3))
                    }
                    2 => {
                        let low = rng.below(7) as u8;
                        let high = low + 1 + rng.below(7 - usize::from(low)) as u8;
                        (
                            format!("192.0.2.{low}-192.0.2.{high}"),
                            Allowed::V4(low, high),
                        )
                    }
                    _ => match rng.below(3) {
                        0 => {
                            let x = rng.below(4) as u16;
                            (format!("[2001:db8::{x}]"), Allowed::V6(x, x))
                        }
                        1 => {
                            let base = 2 * rng.below(2) as u16;
                            (
                                format!("[2001:db8::{base}/127]"),
                                Allowed::V6(base, base + 1),
                            )
                        }
                        _ => {
                            let low = rng.below(3) as u16;
                            let high = low + 1 + rng.below(3 - usize::from(low)) as u16;
                            (
                                format!("[2001:db8::{low}-2001:db8::{high}]"),
                                Allowed::V6(low, high),
                            )
                        }
                    },
                }
            };
            items.push((allowed, low_port, high_port));
            text.push(format!("{host}:{ports}"));
        }
        let port = 5899 + rng.below(5) as u16;
        let permitted = |candidate: Candidate| {
            items.iter().any(|(allowed, low, high)| {
                candidate.matches(*allowed) && (*low..=*high).contains(&port)
            })
        };
        let named = rng.below(4) != 0;
        let candidates: Vec<Candidate> = if named {
            (0..rng.below(6))
                .map(|_| Candidate::random(&mut rng))
                .collect()
        } else {
            vec![Candidate::random(&mut rng)]
        };
        let request = match (named, candidates.first()) {
            (false, Some(Candidate::V4(x))) => format!("192.0.2.{x}:{port}"),
            (false, Some(Candidate::Mapped(x))) => format!("[::ffff:192.0.2.{x}]:{port}"),
            (false, Some(Candidate::V6(x))) => format!("[2001:db8::{x}]:{port}"),
            _ => format!("host.example:{port}"),
        };
        let name_permitted = items.iter().any(|(allowed, low, high)| {
            matches!(allowed, Allowed::Name) && (*low..=*high).contains(&port)
        });
        let harness = Harness::new(2, 1, 8, &[]);
        harness
            .settings
            .change(|settings| settings.mode1.allow_targets = Some(policy(&text)));
        *harness.runtime.connector.resolved.lock().expect("resolve") =
            Ok(candidates.iter().map(|item| item.address()).collect());
        for _ in &candidates {
            seed_attempt(&harness, Duration::ZERO, Err(TargetError::ConnectRefused));
        }
        let (expected_calls, expected) = if named && !name_permitted {
            (Vec::new(), "target_not_allowed")
        } else if candidates.is_empty() {
            (Vec::new(), "resolve_failed")
        } else {
            let expected: Vec<SocketAddr> = candidates
                .iter()
                .filter(|candidate| permitted(**candidate))
                .map(|candidate| SocketAddr::new(candidate.canonical(), port))
                .collect();
            let reason = if expected.is_empty() {
                "target_not_allowed"
            } else {
                "connect_refused"
            };
            (expected, reason)
        };
        let (prepared, _peer, _) = harness.prepare(Role::Viewer, &request, b"").await;
        let result = harness.service.dispatch(prepared, &harness.runtime).await;
        let note = format!("case {case} {text:?} {request} {candidates:?}");
        assert_eq!(calls(&harness), expected_calls, "{note}");
        assert_eq!(
            result.map_err(|error| error.to_string()),
            Err(expected.to_owned()),
            "{note}"
        );
        assert_eq!(
            harness.runtime.connector.names.lock().expect("names").len(),
            usize::from(named && name_permitted),
            "{note}"
        );
        assert_eq!(harness.free_places(&harness.budget), 2, "{note}");
        crate::fv::hit("012");
        if named
            && name_permitted
            && !expected_calls.is_empty()
            && expected_calls.len() < candidates.len()
        {
            crate::fv::hit("012/B1");
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Refused,
    Failed,
    Keepalive,
    Connected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Connected,
    Shutdown,
    Timeout,
    Resolve,
    Limit,
    Refused,
    Failed,
}

#[derive(Debug)]
struct Plan {
    named: bool,
    connect_ms: u64,
    resolve_ms: u64,
    /// 0: addresses, 1: resolver error, 2: empty answer.
    resolve: usize,
    attempts: Vec<(u64, Outcome)>,
    /// Target places left after the other holders and the Viewer.
    free: u32,
    stop_ms: Option<u64>,
}

impl Plan {
    fn random(rng: &mut Rng, case: usize) -> Self {
        let steps = 2 + rng.below(20) as u64;
        let connect_ms = 10 * steps;
        let free = match rng.below(6) {
            0 => 0,
            1 => 2,
            _ => 1,
        };
        if case % 5 == 0 {
            // Refusal, then a second connect that completes around C.
            let first = 10 * rng.below(steps as usize) as u64;
            let second = connect_ms - first + 10 * rng.below(3) as u64 - 10;
            return Self {
                named: true,
                connect_ms,
                resolve_ms: 0,
                resolve: 0,
                attempts: vec![(first, Outcome::Refused), (second, Outcome::Connected)],
                free: free.max(1),
                stop_ms: None,
            };
        }
        let named = rng.below(4) != 0;
        let count = if named { 1 + rng.below(5) } else { 1 };
        let resolve_ms = match rng.below(8) {
            0 => connect_ms + 10 * rng.below(2) as u64,
            _ => 10 * rng.below(steps as usize / 2 + 1) as u64,
        };
        let resolve = match rng.below(10) {
            0 => 1,
            1 => 2,
            _ => 0,
        };
        let attempts = (0..count)
            .map(|_| {
                let delay = 10 * rng.below(steps as usize / 2 + 1) as u64;
                let outcome = match rng.below(10) {
                    0..=4 => Outcome::Refused,
                    5..=6 => Outcome::Failed,
                    7 => Outcome::Keepalive,
                    _ => Outcome::Connected,
                };
                (delay, outcome)
            })
            .collect();
        // Never on a completion time (multiples of ten).
        let stop_ms = (rng.below(4) == 0).then(|| 10 * rng.below(steps as usize + 1) as u64 + 9);
        Self {
            named,
            connect_ms,
            resolve_ms,
            resolve,
            attempts,
            free,
            stop_ms,
        }
    }

    /// (result, milliseconds from the start, connect calls made).
    fn expected(&self) -> (End, u64, usize) {
        let c = self.connect_ms;
        let stopped = |end: u64| self.stop_ms.filter(|stop| *stop < end.min(c));
        let mut now = 0;
        if self.named {
            let end = self.resolve_ms;
            if let Some(stop) = stopped(end) {
                return (End::Shutdown, stop, 0);
            }
            if end >= c {
                return (End::Timeout, c, 0);
            }
            now = end;
            if self.resolve != 0 {
                return (End::Resolve, now, 0);
            }
        }
        if self.free == 0 {
            return (End::Limit, now, 0);
        }
        let mut all_refused = true;
        for (index, (delay, outcome)) in self.attempts.iter().enumerate() {
            let end = now + delay;
            if let Some(stop) = stopped(end) {
                return (End::Shutdown, stop, index + 1);
            }
            if end >= c {
                return (End::Timeout, c, index + 1);
            }
            now = end;
            match outcome {
                Outcome::Connected => return (End::Connected, now, index + 1),
                Outcome::Keepalive => return (End::Failed, now, index + 1),
                Outcome::Failed => all_refused = false,
                Outcome::Refused => {}
            }
        }
        let end = if all_refused {
            End::Refused
        } else {
            End::Failed
        };
        (end, now, self.attempts.len())
    }
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_target_attempts_share_one_deadline_and_place() {
    let mut rng = Rng(SEED ^ 13);
    for case in 0..if crate::fv::extended() { 4000 } else { 500 } {
        let plan = Plan::random(&mut rng, case);
        let (end, end_ms, made) = plan.expected();
        let note = format!("case {case} {plan:?} -> {end:?} at {end_ms} after {made}");
        let limit = 3 + rng.below(3) as u32;
        let others: Vec<_> = (0..limit - 1 - plan.free).collect();
        let harness = Harness::new(limit, 1, 8, &["host.example:5900", "192.0.2.0/24:5900"]);
        let held: Vec<_> = others
            .iter()
            .map(|_| harness.budget.try_acquire(limit).expect("other holder"))
            .collect();
        let other_places = held.len() as u32;
        harness
            .settings
            .change(|settings| settings.timeouts.connect = millis(plan.connect_ms));
        let addresses: Vec<IpAddr> = (0..plan.attempts.len())
            .map(|index| format!("192.0.2.{}", 10 + index).parse().expect("ip"))
            .collect();
        *harness.runtime.connector.resolved.lock().expect("resolve") = match plan.resolve {
            0 => Ok(addresses.clone()),
            1 => Err(TargetError::ResolveFailed),
            _ => Ok(Vec::new()),
        };
        *harness
            .runtime
            .connector
            .resolve_delay
            .lock()
            .expect("delay") = millis(plan.resolve_ms);
        let mut sockets = Vec::new();
        for (delay, outcome) in &plan.attempts {
            let result = match outcome {
                Outcome::Refused => Err(TargetError::ConnectRefused),
                Outcome::Failed => Err(TargetError::ConnectError),
                Outcome::Keepalive => Err(TargetError::KeepaliveFailed),
                Outcome::Connected => {
                    let (stream, peer, dropped) = target_socket();
                    sockets.push((sockets.len(), peer, dropped));
                    Ok(stream)
                }
            };
            seed_attempt(&harness, millis(*delay), result);
        }
        let request = if plan.named {
            "host.example:5900"
        } else {
            "192.0.2.10:5900"
        };
        let (prepared, mut viewer, _) = harness.prepare(Role::Viewer, request, b"").await;
        let start = harness.clock.monotonic();
        let task = harness.start(prepared);
        settle().await;
        let mut watched_attempt = false;
        let mut stop_due = plan.stop_ms;
        while !task.is_finished() && harness.snapshot().active.is_empty() {
            let now = (harness.clock.monotonic() - start).as_millis() as u64;
            assert!(
                now <= plan.connect_ms + 20,
                "{note}: still connecting at {now}"
            );
            if stop_due.is_some_and(|stop| now >= stop) {
                stop_due = None;
                harness
                    .service
                    .request_shutdown(&harness.runtime, Duration::from_secs(1));
            }
            // While connecting: one counted attempt, and exactly one target place
            // from the first socket on, whatever the number of candidates.
            let attempted = !calls(&harness).is_empty();
            assert_eq!(harness.snapshot().target_connecting, 1, "{note} at {now}");
            assert_eq!(
                harness.budget.current(),
                other_places + 1 + u32::from(attempted),
                "{note} at {now}"
            );
            watched_attempt |= attempted;
            tokio::time::sleep(millis(1)).await;
            settle().await;
        }
        let expected_calls: Vec<SocketAddr> = addresses
            .iter()
            .take(made)
            .map(|ip| SocketAddr::new(*ip, 5900))
            .collect();
        assert_eq!(harness.snapshot().target_connecting, 0, "{note}");
        if end == End::Connected {
            assert_eq!(harness.snapshot().active.len(), 1, "{note}");
            assert_eq!(calls(&harness), expected_calls, "{note}");
            assert_eq!(harness.budget.current(), other_places + 2, "{note}");
            viewer.shutdown().await.expect("viewer eof");
            for (_, peer, _) in &mut sockets {
                peer.shutdown().await.expect("target eof");
            }
            task.await.expect("task").expect("session");
            assert_eq!(harness.budget.current(), other_places, "{note}");
        } else {
            let result = task.await.expect("task").expect_err(&note);
            assert_eq!(calls(&harness), expected_calls, "{note}");
            assert_eq!(harness.budget.current(), other_places, "{note}");
            assert!(harness.snapshot().active.is_empty(), "{note}");
            assert_eq!(harness.runtime.lock().next_session, Some(0), "{note}");
            assert!(drained(&mut viewer).await.is_empty(), "{note}");
            // A connected socket that was not handed over is closed.
            let connected: Vec<usize> = plan
                .attempts
                .iter()
                .enumerate()
                .filter(|(_, (_, outcome))| *outcome == Outcome::Connected)
                .map(|(index, _)| index)
                .collect();
            for (ordinal, _, dropped) in &sockets {
                if connected[*ordinal] < made {
                    assert!(dropped.load(Ordering::SeqCst), "{note}");
                }
            }
            let events: Vec<Event> = harness
                .events()
                .into_iter()
                .filter(|event| !matches!(event, Event::ShutdownStarted { .. }))
                .collect();
            assert_eq!(events.len(), 1, "{note}: {events:?}");
            let event = &events[0];
            match end {
                End::Shutdown => {
                    assert_eq!(result.to_string(), "server_shutdown", "{note}");
                    assert!(
                        matches!(
                            event,
                            Event::RelayAborted {
                                stage: Stage::TargetConnect,
                                reason: AbortReason::ServerShutdown,
                                ..
                            }
                        ),
                        "{note}: {event:?}"
                    );
                }
                End::Limit => {
                    assert!(
                        matches!(
                            result,
                            RelayDispatchError::Rejected(RejectReason::RelayConnectionLimit {
                                limit: actual
                            }) if actual == limit
                        ),
                        "{note}: {result:?}"
                    );
                    assert!(matches!(event, Event::TargetRejected { .. }), "{note}");
                }
                _ => {
                    let reason = match end {
                        End::Timeout => TargetFailureReason::ConnectTimeout,
                        End::Resolve => TargetFailureReason::ResolveFailed,
                        End::Refused => TargetFailureReason::ConnectRefused,
                        _ => TargetFailureReason::ConnectError,
                    };
                    assert!(
                        matches!(result, RelayDispatchError::Target(actual) if actual == reason),
                        "{note}: {result:?}"
                    );
                    assert!(
                        matches!(
                            event,
                            Event::TargetConnectFailed { reason: actual, elapsed_ms, .. }
                                if *actual == reason && (end_ms..=end_ms + 6).contains(elapsed_ms)
                        ),
                        "{note}: {event:?}"
                    );
                }
            }
        }

        let outcomes: Vec<Outcome> = plan.attempts.iter().take(made).map(|a| a.1).collect();
        let second_race = made == 2
            && outcomes == [Outcome::Refused, Outcome::Connected]
            && (plan.resolve_ms + plan.attempts[0].0 + plan.attempts[1].0)
                .abs_diff(plan.connect_ms)
                <= 10;
        if matches!(end, End::Connected | End::Timeout | End::Shutdown) {
            crate::fv::hit("013");
            if second_race {
                crate::fv::hit("013/B1");
            }
        }
        if matches!(
            end,
            End::Timeout | End::Resolve | End::Refused | End::Failed
        ) {
            crate::fv::hit("015");
            if end == End::Failed
                && outcomes.contains(&Outcome::Refused)
                && outcomes.contains(&Outcome::Failed)
            {
                crate::fv::hit("015/B1");
            }
        }
        if end != End::Connected {
            crate::fv::hit("014 202");
            if matches!(end, End::Refused | End::Failed) && made == plan.attempts.len() {
                crate::fv::hit("014/B1");
            }
            if (end == End::Shutdown && made > 0) || outcomes.last() == Some(&Outcome::Keepalive) {
                crate::fv::hit("202/B1");
            }
        }
        if end == End::Limit {
            crate::fv::hit("200 200/B1");
        }
        if watched_attempt {
            crate::fv::hit("200");
            if made >= 2 && plan.free == 1 {
                crate::fv::hit("201");
                if outcomes[0] == Outcome::Refused {
                    crate::fv::hit("201/B1");
                }
            }
        }
    }
}

type Trip = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;

/// Refuses the first candidate and connects the second. `trip` runs inside the
/// future that completes step `at`: 0 resolve, 1 or 2 the connect call.
struct TripGateway {
    at: usize,
    trip: Trip,
    socket: Mutex<Option<FakeRelayStream>>,
    calls: Mutex<usize>,
}

impl TripGateway {
    fn reached(&self, step: usize) {
        if step == self.at
            && let Some(trip) = self.trip.lock().expect("trip").take()
        {
            trip();
        }
    }
}

impl TargetGateway for TripGateway {
    type Stream = FakeRelayStream;

    async fn resolve(&self, _: &str) -> Result<Vec<IpAddr>, TargetError> {
        self.reached(0);
        Ok(vec![
            "192.0.2.10".parse().expect("first"),
            "192.0.2.11".parse().expect("second"),
        ])
    }

    async fn connect(&self, _: SocketAddr) -> Result<FakeRelayStream, TargetError> {
        let call = {
            let mut calls = self.calls.lock().expect("calls");
            *calls += 1;
            *calls
        };
        self.reached(call);
        if call == 1 {
            return Err(TargetError::ConnectRefused);
        }
        self.socket
            .lock()
            .expect("socket")
            .take()
            .ok_or(TargetError::ConnectError)
    }
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_completion_that_crosses_expiry_or_stop_is_not_handed_over() {
    let mut rng = Rng(SEED ^ 14);
    for case in 0..if crate::fv::extended() { 600 } else { 120 } {
        let at = case % 3;
        // 0: C - 1 ms, 1: exactly C, 2: after C, 3: stop.
        let change = (case / 3) % 4;
        let c = 10 + rng.below(5000) as u64;
        let harness = Harness::new(3, 1, 8, &["host.example:5900", "192.0.2.0/24:5900"]);
        harness
            .settings
            .change(|settings| settings.timeouts.connect = millis(c));
        let (stream, mut target, dropped) = target_socket();
        let trip: Trip = Arc::default();
        let runtime = Arc::new(RelayRuntime::new(
            TripGateway {
                at,
                trip: trip.clone(),
                socket: Mutex::new(Some(stream)),
                calls: Mutex::new(0),
            },
            Arc::new(StubIdSources),
            Arc::new(StubIdSources),
            harness.budget.clone(),
            harness.waiting.clone(),
            RelayRuntimeConfig { recent_closed: 2 },
            harness.settings.clone(),
        ));
        let jump = match change {
            0 => c - 1,
            1 => c,
            _ => c + 1 + rng.below(10_000) as u64,
        };
        let owner = harness.clone();
        let registry = runtime.clone();
        *trip.lock().expect("trip") = Some(Box::new(move || {
            if change == 3 {
                owner
                    .service
                    .request_shutdown(&registry, Duration::from_secs(1));
            } else {
                owner.clock.offset.fetch_add(jump, Ordering::Relaxed);
            }
        }));
        let (prepared, mut viewer, _) = harness
            .prepare(Role::Viewer, "host.example:5900", b"")
            .await;
        viewer.shutdown().await.expect("viewer eof");
        target.shutdown().await.expect("target eof");
        let result = harness
            .service
            .dispatch(prepared, &*runtime)
            .await
            .map_err(|error| error.to_string());
        let note = format!("case {case} at {at} change {change} C {c}");
        let expected = match change {
            0 => Ok(()),
            3 => Err("server_shutdown".to_owned()),
            _ => Err("connect_timeout".to_owned()),
        };
        assert_eq!(result, expected, "{note}");
        let made = *runtime.connector.calls.lock().expect("calls");
        assert_eq!(made, if change == 0 { 2 } else { at }, "{note}");
        assert_eq!(harness.budget.current(), 0, "{note}");
        assert_eq!(
            runtime.snapshot(harness.clock.as_ref()).target_connecting,
            0,
            "{note}"
        );
        if change != 0 && at == 2 {
            assert!(dropped.load(Ordering::SeqCst), "{note}");
        }
        let started = harness
            .events()
            .iter()
            .filter(|event| matches!(event, Event::SessionStarted { .. }))
            .count();
        assert_eq!(started, usize::from(change == 0), "{note}");
        crate::fv::hit("013");
        if at == 2 {
            crate::fv::hit("013/B1");
        }
    }
}

struct Live {
    viewer: DuplexStream,
    target: DuplexStream,
    task: tokio::task::JoinHandle<Result<(), RelayDispatchError>>,
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_target_policy_changes_apply_to_new_attempts_only() {
    const TARGETS: [&str; 3] = ["192.0.2.10:5900", "192.0.2.11:5900", "192.0.2.12:5900"];
    fn apply(harness: &Harness, allowed: [bool; 3]) {
        let items: Vec<String> = TARGETS
            .iter()
            .zip(allowed)
            .filter(|(_, allowed)| *allowed)
            .map(|(target, _)| (*target).to_owned())
            .collect();
        harness
            .settings
            .change(|settings| settings.mode1.allow_targets = Some(policy(&items)));
    }
    #[derive(Debug, Clone, Copy)]
    enum Op {
        Set(usize, bool),
        Connect(usize),
        /// The target is removed while this attempt is still connecting.
        Slow(usize),
    }
    let mut rng = Rng(SEED ^ 15);
    for case in 0..if crate::fv::extended() { 400 } else { 50 } {
        let harness = Harness::new(60, 1, 8, &[]);
        let mut allowed = [true; 3];
        let mut refused = [false; 3];
        apply(&harness, allowed);
        let first = rng.below(3);
        let mut ops = vec![
            Op::Connect(first),
            Op::Set(first, false),
            Op::Connect(first),
            Op::Set(first, true),
            Op::Connect(first),
        ];
        for _ in 0..10 {
            let target = rng.below(3);
            ops.push(match rng.below(5) {
                0 => Op::Set(target, false),
                1 => Op::Set(target, true),
                2 => Op::Slow(target),
                _ => Op::Connect(target),
            });
        }
        let mut live: Vec<Live> = Vec::new();
        for (step, op) in ops.iter().enumerate() {
            let note = format!("case {case} step {step} {op:?} allowed {allowed:?}");
            let before = calls(&harness).len();
            match *op {
                Op::Set(index, value) => {
                    allowed[index] = value;
                    apply(&harness, allowed);
                }
                Op::Connect(index) | Op::Slow(index) if !allowed[index] => {
                    let (prepared, _viewer, _) =
                        harness.prepare(Role::Viewer, TARGETS[index], b"").await;
                    let result = harness.service.dispatch(prepared, &harness.runtime).await;
                    assert!(
                        matches!(
                            result,
                            Err(RelayDispatchError::Rejected(RejectReason::TargetNotAllowed))
                        ),
                        "{note}: {result:?}"
                    );
                    assert_eq!(calls(&harness).len(), before, "{note}");
                    refused[index] = true;
                    crate::fv::hit("237");
                }
                Op::Connect(index) | Op::Slow(index) => {
                    let slow = matches!(op, Op::Slow(_));
                    let (stream, target, _) = target_socket();
                    let delay = if slow { millis(100) } else { Duration::ZERO };
                    seed_attempt(&harness, delay, Ok(stream));
                    let (prepared, viewer, _) =
                        harness.prepare(Role::Viewer, TARGETS[index], b"").await;
                    let task = harness.start(prepared);
                    settle().await;
                    if slow {
                        allowed[index] = false;
                        apply(&harness, allowed);
                    }
                    tokio::time::sleep(millis(150)).await;
                    settle().await;
                    live.push(Live {
                        viewer,
                        target,
                        task,
                    });
                    assert_eq!(harness.snapshot().active.len(), live.len(), "{note}");
                    assert_eq!(
                        calls(&harness).last(),
                        Some(&TARGETS[index].parse::<SocketAddr>().expect("address")),
                        "{note}"
                    );
                    assert_eq!(calls(&harness).len(), before + 1, "{note}");
                    crate::fv::hit("237");
                    if refused[index] {
                        crate::fv::hit("237/B1");
                        refused[index] = false;
                    }
                }
            }
            // Every established session keeps relaying whatever the policy says now.
            for session in &mut live {
                let sent = [step as u8];
                session.viewer.write_all(&sent).await.expect("established");
                let mut got = [0];
                session
                    .target
                    .read_exact(&mut got)
                    .await
                    .unwrap_or_else(|error| panic!("{note}: {error}"));
                assert_eq!(got, sent, "{note}");
            }
            assert_eq!(harness.snapshot().active.len(), live.len(), "{note}");
        }
        for mut session in live {
            session.viewer.shutdown().await.expect("eof");
            session.target.shutdown().await.expect("eof");
            session.task.await.expect("task").expect("session");
        }
    }
}

/// Runs until just before `old`, requires the work to be unfinished, then
/// requires it to be finished just after.
async fn ends_at(
    task: &tokio::task::JoinHandle<Result<(), RelayDispatchError>>,
    old: u64,
    note: &str,
) {
    tokio::time::sleep(millis(old - 10)).await;
    settle().await;
    assert!(!task.is_finished(), "{note}: ended before {old} ms");
    tokio::time::sleep(millis(20)).await;
    settle().await;
    assert!(task.is_finished(), "{note}: still running after {old} ms");
}

#[tokio::test(start_paused = true)]
async fn fv_exchange_started_deadlines_keep_their_value() {
    let mut rng = Rng(SEED ^ 16);
    for case in 0..if crate::fv::extended() { 900 } else { 120 } {
        let phase = case % 6;
        let old = 100 * (10 + rng.below(40) as u64);
        let mut new = 100 * (1 + rng.below(80) as u64);
        if new == old {
            new += 100;
        }
        let note = format!("case {case} phase {phase} old {old} new {new}");
        let harness = Harness::new(6, 2, 8, &["192.0.2.10:5900"]);
        match phase {
            // H of an initial exchange.
            0 => {
                let mut value = old;
                for next in [new, new] {
                    harness
                        .settings
                        .change(|settings| settings.timeouts.handshake = millis(value));
                    let (stream, _peer) = tokio::io::duplex(64);
                    let stream = FakeRelayStream {
                        stream,
                        actions: Arc::new(Mutex::new(Vec::new())),
                        failure: None,
                        block_close: false,
                        on_drop: None,
                        eof_signal: None,
                        panic_after_eof: None,
                        jump_on_data: None,
                    };
                    let address: SocketAddr = "192.0.2.2:1234".parse().expect("peer");
                    let context = ConnectionContext {
                        conn_id: ConnId::next(),
                        entry_point: EntryPoint::TcpServer,
                        peer_ip: PeerIp::new(address.ip()),
                        forwarded_ip: None,
                        peer_addr: address,
                        accepted_wall: harness.clock.wall(),
                        accepted_at: harness.clock.monotonic(),
                        exchange_at: harness.clock.monotonic(),
                        buffer_bytes: 8,
                        handshake: harness
                            .settings
                            .0
                            .read()
                            .expect("settings")
                            .timeouts
                            .handshake,
                    };
                    let mut exchange = Box::pin(harness.service.handle_connection(
                        stream,
                        context,
                        None,
                        harness.budget.try_acquire(6).expect("L"),
                        harness.runtime.lifecycle(),
                    ));
                    future::poll_fn(|cx| {
                        assert!(exchange.as_mut().poll(cx).is_pending());
                        Poll::Ready(())
                    })
                    .await;
                    harness
                        .settings
                        .change(|settings| settings.timeouts.handshake = millis(next));
                    assert!(
                        tokio::time::timeout(millis(value - 10), exchange.as_mut())
                            .await
                            .is_err(),
                        "{note}: H {value} ended early"
                    );
                    let ended = tokio::time::timeout(millis(20), exchange.as_mut()).await;
                    assert!(
                        matches!(
                            ended,
                            Ok(Err(RelayError::Aborted(AbortReason::HandshakeTimeout)))
                        ),
                        "{note}: H {value} did not end"
                    );
                    value = next;
                }
            }
            // C of a Mode I target connect.
            1 => {
                let mut value = old;
                for next in [new, new] {
                    harness
                        .settings
                        .change(|settings| settings.timeouts.connect = millis(value));
                    let (prepared, _peer, _) =
                        harness.prepare(Role::Viewer, "192.0.2.10:5900", b"").await;
                    let task = harness.start(prepared);
                    settle().await;
                    harness
                        .settings
                        .change(|settings| settings.timeouts.connect = millis(next));
                    ends_at(&task, value, &note).await;
                    assert!(
                        matches!(
                            task.await.expect("task"),
                            Err(RelayDispatchError::Target(
                                TargetFailureReason::ConnectTimeout
                            ))
                        ),
                        "{note}"
                    );
                    value = next;
                }
            }
            // E of a rejection close that never completes.
            2 => {
                let mut value = old;
                for next in [new, new] {
                    harness
                        .settings
                        .change(|settings| settings.timeouts.close = millis(value));
                    let (prepared, _peer, _) = harness
                        .prepare_with_options(Role::Viewer, "192.0.2.99:5900", b"", true, None)
                        .await;
                    let task = harness.start(prepared);
                    settle().await;
                    harness
                        .settings
                        .change(|settings| settings.timeouts.close = millis(next));
                    ends_at(&task, value, &note).await;
                    assert!(task.await.expect("task").is_err(), "{note}");
                    value = next;
                }
            }
            // E of an established session after the first EOF.
            3 => {
                let mut value = old;
                for (next, id) in [(new, "ID:31"), (new, "ID:32")] {
                    harness
                        .settings
                        .change(|settings| settings.timeouts.close = millis(value));
                    let (prepared, _server, _) = harness.prepare(Role::Server, id, b"").await;
                    let server = harness.start(prepared);
                    settle().await;
                    let (prepared, mut viewer, _) = harness.prepare(Role::Viewer, id, b"").await;
                    let task = harness.start(prepared);
                    settle().await;
                    viewer.shutdown().await.expect("viewer eof");
                    settle().await;
                    harness
                        .settings
                        .change(|settings| settings.timeouts.close = millis(next));
                    tokio::time::sleep(millis(value - 10)).await;
                    settle().await;
                    assert_eq!(harness.snapshot().active.len(), 1, "{note}: E {value}");
                    tokio::time::sleep(millis(20)).await;
                    settle().await;
                    assert!(harness.snapshot().active.is_empty(), "{note}: E {value}");
                    server.await.expect("server").ok();
                    task.await.expect("viewer").ok();
                    value = next;
                }
            }
            // W of a waiting connection.
            4 => {
                let mut value = old;
                for (next, id) in [(new, "ID:41"), (new, "ID:42")] {
                    harness
                        .settings
                        .change(|settings| settings.timeouts.wait = millis(value));
                    let (prepared, _peer, _) = harness.prepare(Role::Server, id, b"").await;
                    let task = harness.start(prepared);
                    settle().await;
                    harness
                        .settings
                        .change(|settings| settings.timeouts.wait = millis(next));
                    ends_at(&task, value, &note).await;
                    task.await.expect("task").ok();
                    assert!(harness.snapshot().waiting.is_empty(), "{note}");
                    value = next;
                }
                let expired = harness
                    .events()
                    .iter()
                    .filter(|event| matches!(event, Event::WaitingExpired { .. }))
                    .count();
                assert_eq!(expired, 2, "{note}");
            }
            // G of a shutdown, lowered or raised while the grace period runs.
            _ => {
                harness
                    .settings
                    .change(|settings| settings.timeouts.shutdown_grace = millis(old));
                let grace = harness
                    .settings
                    .0
                    .read()
                    .expect("settings")
                    .timeouts
                    .shutdown_grace;
                let start = harness.clock.monotonic();
                harness.service.request_shutdown(&harness.runtime, grace);
                let owner = harness.clone();
                let driver = tokio::spawn(async move {
                    owner.service.drive_shutdown(&owner.runtime).await;
                });
                settle().await;
                harness
                    .settings
                    .change(|settings| settings.timeouts.shutdown_grace = millis(new));
                // A later listener failure must not restart or shorten the grace.
                harness.service.request_fatal_shutdown(
                    &harness.runtime,
                    millis(new),
                    "fv".to_owned(),
                );
                tokio::time::sleep(millis(old - 10)).await;
                settle().await;
                assert_eq!(
                    *harness.runtime.lifecycle().borrow(),
                    RelayLifecycle::Grace {
                        deadline: start + millis(old)
                    },
                    "{note}"
                );
                tokio::time::sleep(millis(20)).await;
                driver.await.expect("driver");
                assert_eq!(
                    *harness.runtime.lifecycle().borrow(),
                    RelayLifecycle::Force,
                    "{note}"
                );
            }
        }
        crate::fv::hit("239");
        if phase == 5 && new < old {
            crate::fv::hit("239/B1");
        }
    }
}
