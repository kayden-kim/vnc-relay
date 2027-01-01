// attach: crates/app/src/sources.rs
//! FV-143..152: connection source statistics and the sources query on the
//! real `SourceStats`, `Store` and `SourcesService`.
#![cfg(test)]

use super::*;
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use vnc_relay_domain::allow_list::IpItem;
use vnc_relay_domain::deny_list::{DenyEntry, DenyList};
use vnc_relay_domain::entry_point::{EntryPoint, Role};
use vnc_relay_domain::handshake::Mode;
use vnc_relay_domain::session::{CloseCause, Id, Transport};

use super::report::Counts;
use crate::events::{
    AbortReason, RejectReason, RelayIdRef, ShutdownTrigger, TargetFailureReason,
    WaitingRemovalReason,
};
use crate::ip_info::{Fingerprint, IpDbKey, IpDbMetadata, IpDbRead, IpInfoService};
use crate::ports::{IpDbFileGateway, IpDbLookupGateway};
use crate::relay::test_support::FakeRuntimeSettingsSource;

/// 2026-09-21T13:46:40Z in milliseconds.
const T0: u64 = 1_790_000_000_000;
const HOUR: u64 = 3_600_000;
const DAY: u64 = 86_400_000;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u64) as usize]
    }
}

struct TestClock(AtomicU64);

impl TestClock {
    fn set(&self, millis: u64) {
        self.0.store(millis, Ordering::SeqCst);
    }

    fn get(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }

    fn step(&self, by: u64) -> u64 {
        self.0.fetch_add(by, Ordering::SeqCst) + by
    }
}

impl Clock for TestClock {
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }

    fn wall(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(self.get())
    }
}

type Row = (Option<CountryCode>, Option<Asn>);

/// One database version: per-address rows and AS names that carry the version.
struct Table {
    version: u32,
    metadata: IpDbMetadata,
    rows: BTreeMap<IpAddr, Row>,
}

impl Table {
    fn new(version: u32, rows: BTreeMap<IpAddr, Row>) -> Arc<Self> {
        Arc::new(Self {
            version,
            metadata: IpDbMetadata::new("DBIP-ASN-Lite", UNIX_EPOCH),
            rows,
        })
    }

    fn row(&self, ip: IpAddr) -> Row {
        self.rows.get(&ip).copied().unwrap_or((None, None))
    }

    fn name(&self, asn: Asn) -> String {
        format!("net{}v{}", asn.get(), self.version)
    }
}

impl IpDbLookupGateway for Table {
    fn metadata(&self) -> &IpDbMetadata {
        &self.metadata
    }

    fn supports(&self, _key: IpDbKey) -> bool {
        true
    }

    fn country(&self, ip: IpAddr) -> Option<CountryCode> {
        self.row(ip).0
    }

    fn asn(&self, ip: IpAddr) -> Option<Asn> {
        self.row(ip).1
    }

    fn as_name(&self, ip: IpAddr) -> Option<(Asn, String)> {
        self.row(ip).1.map(|asn| (asn, self.name(asn)))
    }
}

/// The database file of both keys; `install` is a replaced file.
struct TableFile(Mutex<Arc<Table>>);

impl IpDbFileGateway for TableFile {
    fn read(&self, _path: &Path) -> IpDbRead {
        let table = lock(&self.0).clone();
        IpDbRead {
            fingerprint: Fingerprint::Content(u64::from(table.version)),
            result: Ok(table),
        }
    }
}

struct Silent;

impl EventSink for Silent {
    fn record(&self, _event: &Event) {}
}

struct Fx {
    clock: Arc<TestClock>,
    lookup: Arc<IpLookup>,
    stats: Arc<SourceStats>,
    service: SourcesService,
    settings: Arc<FakeRuntimeSettingsSource>,
    ip_info: Arc<IpInfoService>,
    file: Arc<TableFile>,
}

fn fx_with(table: Arc<Table>) -> Fx {
    let clock = Arc::new(TestClock(AtomicU64::new(T0)));
    let lookup = Arc::new(IpLookup::new());
    let stats = Arc::new(SourceStats::new(
        Arc::clone(&lookup),
        Arc::clone(&clock) as Arc<dyn Clock>,
    ));
    let file = Arc::new(TableFile(Mutex::new(table)));
    let ip_info = Arc::new(IpInfoService::new(
        Some(PathBuf::from("ip.mmdb")),
        Some(PathBuf::from("ip.mmdb")),
        Arc::clone(&file) as Arc<dyn IpDbFileGateway>,
        Arc::clone(&lookup),
        Arc::clone(&clock) as Arc<dyn Clock>,
        Arc::new(Silent),
    ));
    ip_info.load_startup();
    let settings = FakeRuntimeSettingsSource::new();
    let service = SourcesService::new(
        Arc::clone(&stats),
        Arc::clone(&ip_info),
        Arc::clone(&settings) as Arc<dyn crate::reload::ports::RuntimeSettingsSource>,
    );
    Fx {
        clock,
        lookup,
        stats,
        service,
        settings,
        ip_info,
        file,
    }
}

fn fx() -> Fx {
    fx_with(Table::new(1, BTreeMap::new()))
}

impl Fx {
    /// Replaces the database file and lets the service read it again.
    fn install(&self, table: Arc<Table>) {
        *lock(&self.file.0) = table;
        self.ip_info.refresh(&[PathBuf::from("ip.mmdb")]);
    }

    /// The kept events as `(at, ip, kind)`, checking the time order.
    fn kept(&self) -> Vec<(u64, IpAddr, u8)> {
        let store = lock(&self.stats.store);
        assert!(
            store
                .events
                .iter()
                .zip(store.events.iter().skip(1))
                .all(|(a, b)| a.at <= b.at),
            "events out of time order"
        );
        let mut kept: Vec<_> = store
            .events
            .iter()
            .map(|event| (event.at, event.ip, code(event.kind)))
            .collect();
        kept.sort_unstable();
        kept
    }
}

const ATTEMPT: u8 = 0;
const REJECTED: u8 = 1;
const ABORTED: u8 = 2;
const VIEWER: u8 = 3;
const SERVER: u8 = 4;

fn code(kind: Kind) -> u8 {
    match kind {
        Kind::Attempt => ATTEMPT,
        Kind::Rejected => REJECTED,
        Kind::Aborted => ABORTED,
        Kind::ViewerSession => VIEWER,
        Kind::ServerSession => SERVER,
    }
}

fn ip(text: &str) -> IpAddr {
    text.parse().expect("test address")
}

/// Socket and forwarded addresses, including local, IPv6 and IPv4-mapped.
fn address(rng: &mut Rng) -> IpAddr {
    let pool = [
        "198.51.100.1",
        "198.51.100.2",
        "203.0.113.7",
        "10.0.0.3",
        "127.0.0.1",
        "2001:db8::5",
        "2001:db8::6",
        "::ffff:198.51.100.9",
    ];
    ip(rng.pick(&pool))
}

fn abort_event(conn_id: ConnId, peer: IpAddr, forwarded: Option<IpAddr>) -> Event {
    Event::ConnectionAborted {
        conn_id,
        listener: ListenerKind::Ws,
        role: None,
        stage: Stage::Upgrade,
        reason: AbortReason::TlsUpgradeTimeout,
        peer_ip: PeerIp::new(peer),
        forwarded_ip: forwarded.map(PeerIp::new),
        elapsed_ms: 1,
    }
}

fn accept_event(conn_id: ConnId, listener: ListenerKind, peer: IpAddr) -> Event {
    Event::ConnectionAccepted {
        conn_id,
        listener,
        peer_ip: PeerIp::new(peer),
    }
}

fn session_event(
    viewer: (ConnId, IpAddr, Option<IpAddr>),
    server: Option<(ConnId, IpAddr, Option<IpAddr>)>,
    target: IpAddr,
) -> Event {
    Event::SessionStarted {
        session_id: Id::from_block([7; 16]),
        mode: if server.is_some() {
            Mode::Mode2
        } else {
            Mode::Mode1
        },
        viewer_transport: Transport::Ws,
        server_transport: server.map(|_| Transport::Tcp),
        viewer_conn_id: viewer.0,
        viewer_peer_ip: PeerIp::new(viewer.1),
        viewer_forwarded_ip: viewer.2.map(PeerIp::new),
        server_conn_id: server.map(|s| s.0),
        server_peer_ip: server.map(|s| PeerIp::new(s.1)),
        server_forwarded_ip: server.and_then(|s| s.2).map(PeerIp::new),
        relay_id_ref: server.map(|_| RelayIdRef::from_hash_prefix([1; 8])),
        waited_ms: server.map(|_| 3),
        // The Mode I target is not a client and must never be counted.
        target_ip: server.is_none().then_some(target),
        target_port: server.is_none().then_some(5900),
        target_host: server.is_none().then(|| target.to_string()),
    }
}

/// A connection of the generated history.
#[derive(Clone, Copy)]
struct Conn {
    id: ConnId,
    listener: ListenerKind,
    peer: IpAddr,
    forwarded: Option<IpAddr>,
}

impl Conn {
    fn new(rng: &mut Rng) -> Self {
        let listener = rng.pick(&ListenerKind::ALL);
        let proxied = matches!(listener, ListenerKind::Ws | ListenerKind::Wss) && rng.below(2) == 0;
        Self {
            id: ConnId::next(),
            listener,
            peer: address(rng),
            forwarded: proxied.then(|| address(rng)),
        }
    }

    fn held_listener(&self) -> bool {
        matches!(self.listener, ListenerKind::Ws | ListenerKind::Wss)
    }

    /// operations.md §3.9 rule 3: the forwarded address, else the socket one.
    fn client(&self) -> IpAddr {
        PeerIp::new(self.forwarded.unwrap_or(self.peer)).ip()
    }
}

/// Independent model of operations.md §3.9 rules 2-4.
#[derive(Default)]
struct Expect {
    kept: Vec<(u64, IpAddr, u8)>,
    /// Held WS and WSS accepts in accept order.
    held: VecDeque<(ConnId, u64, IpAddr)>,
}

impl Expect {
    /// The connection's next event gives the client address of a held accept.
    fn settle(&mut self, conn: ConnId, client: IpAddr) -> Option<u64> {
        let index = self.held.iter().position(|held| held.0 == conn)?;
        let (_, at, _) = self.held.remove(index)?;
        self.kept.push((at, client, ATTEMPT));
        Some(at)
    }

    fn sorted(&self) -> Vec<(u64, IpAddr, u8)> {
        let mut kept = self.kept.clone();
        kept.sort_unstable();
        kept
    }
}

/// Every event that can follow an accept, each with what it must add.
const FOLLOW_UPS: u64 = 13;

/// Records follow-up `variant` for `conn` and applies the contract to the model.
fn follow_up(fx: &Fx, expect: &mut Expect, variant: u64, conn: Conn, server: Conn) {
    let now = fx.clock.get();
    let peer = PeerIp::new(conn.peer);
    let forwarded = conn.forwarded.map(PeerIp::new);
    let client = conn.client();
    let relay_id_ref = || RelayIdRef::from_hash_prefix([2; 8]);
    let entry_point = EntryPoint::WsViewer;
    // A TCP connection has no upgrade and no ticket.
    let variant = match variant {
        1 if !conn.held_listener() => 2,
        8 if !conn.held_listener() => 10,
        0 if !conn.held_listener() => 6,
        other => other,
    };
    let (event, settled, counted) = match variant {
        // Only the TLS stage refuses an accepted connection here; it has no
        // forwarded address.
        0 if conn.listener == ListenerKind::Wss => (
            Event::ConnectionRejected {
                listener: "wss",
                conn_id: Some(conn.id),
                stage: Stage::Tls,
                reason: RejectReason::TlsVersionUnsupported,
                peer_ip: peer,
            },
            peer.ip(),
            Some(REJECTED),
        ),
        0 | 1 => (
            Event::UpgradeRejected {
                listener: conn.listener.name(),
                role: Some(Role::Viewer),
                conn_id: conn.id,
                reason: RejectReason::OriginNotAllowed,
                peer_ip: peer,
                forwarded_ip: forwarded,
                origin: None,
                ticket_jti: None,
            },
            client,
            Some(REJECTED),
        ),
        2 => (
            Event::HandshakeRejected {
                conn_id: conn.id,
                entry_point,
                peer_ip: peer,
                forwarded_ip: forwarded,
                reason: RejectReason::HandshakeInvalid,
                mode: None,
            },
            client,
            Some(REJECTED),
        ),
        3 => (
            Event::TicketRelayMismatch {
                conn_id: conn.id,
                entry_point,
                peer_ip: peer,
                forwarded_ip: forwarded,
                mode: Mode::Mode2,
                relay_id_ref: Some(relay_id_ref()),
                ticket_jti: "j".to_owned(),
            },
            client,
            Some(REJECTED),
        ),
        4 => (
            Event::TargetRejected {
                conn_id: conn.id,
                entry_point,
                peer_ip: peer,
                forwarded_ip: forwarded,
                reason: RejectReason::IpNotAllowed,
                target_host: "target.example".to_owned(),
                target_port: 5900,
                target_ip: None,
            },
            client,
            Some(REJECTED),
        ),
        5 => (
            Event::RegistrationRejected {
                conn_id: conn.id,
                entry_point,
                peer_ip: peer,
                forwarded_ip: forwarded,
                reason: RejectReason::IpDenied,
                relay_id_ref: None,
            },
            client,
            Some(REJECTED),
        ),
        6 => (
            abort_event(conn.id, conn.peer, conn.forwarded),
            client,
            Some(ABORTED),
        ),
        7 => (
            Event::RelayAborted {
                conn_id: conn.id,
                entry_point,
                stage: Stage::InitialExchange,
                reason: AbortReason::PeerEof,
                peer_ip: peer,
                forwarded_ip: forwarded,
                elapsed_ms: 3,
                mode: Mode::Mode2,
            },
            client,
            Some(ABORTED),
        ),
        8 => (
            Event::TicketAccepted {
                conn_id: conn.id,
                listener: conn.listener,
                role: Role::Viewer,
                peer_ip: peer,
                forwarded_ip: forwarded,
                ticket_jti: "j".to_owned(),
                ticket_sub: None,
                session_expires_at: None,
            },
            client,
            None,
        ),
        9 => (
            Event::TargetConnectFailed {
                conn_id: conn.id,
                entry_point,
                viewer_transport: Transport::Ws,
                peer_ip: peer,
                forwarded_ip: forwarded,
                target_host: "target.example".to_owned(),
                target_port: 5900,
                target_ip: None,
                elapsed_ms: 2,
                reason: TargetFailureReason::ConnectRefused,
            },
            client,
            None,
        ),
        10 => (
            Event::WaitingRegistered {
                conn_id: conn.id,
                entry_point,
                peer_ip: peer,
                forwarded_ip: forwarded,
                relay_id_ref: relay_id_ref(),
            },
            client,
            None,
        ),
        _ => {
            let pair = (variant == FOLLOW_UPS - 1).then_some(server);
            let event = session_event(
                (conn.id, conn.peer, conn.forwarded),
                pair.map(|s| (s.id, s.peer, s.forwarded)),
                ip("192.0.2.77"),
            );
            fx.stats.record(&event);
            expect.settle(conn.id, client);
            expect.kept.push((now, client, VIEWER));
            if let Some(server) = pair {
                expect.settle(server.id, server.client());
                expect.kept.push((now, server.client(), SERVER));
            }
            return;
        }
    };
    fx.stats.record(&event);
    expect.settle(conn.id, settled);
    if let Some(kind) = counted {
        expect.kept.push((now, settled, kind));
    }
}

/// Events operations.md §3.9 rules 1-2 never count.
fn uncounted(rng: &mut Rng, conn: ConnId) -> Event {
    let relay_id_ref = RelayIdRef::from_hash_prefix([3; 8]);
    match rng.below(7) {
        0 | 1 => Event::ConnectionRejected {
            listener: rng.pick(&["management", "status", "Ws", "tcp", "wss ", ""]),
            conn_id: None,
            stage: Stage::Accept,
            reason: RejectReason::IpNotAllowed,
            peer_ip: PeerIp::new(address(rng)),
        },
        2 => Event::WaitingExpired {
            conn_id: conn,
            role: Role::Server,
            relay_id_ref,
            waited_ms: 9,
        },
        3 => Event::WaitingRemoved {
            conn_id: conn,
            role: Role::Viewer,
            relay_id_ref,
            waited_ms: 9,
            reason: WaitingRemovalReason::PeerEof,
        },
        4 => Event::SessionClosed {
            session_id: Id::from_block([9; 16]),
            mode: Mode::Mode2,
            viewer_transport: Transport::Tcp,
            started_at: UNIX_EPOCH,
            duration_ms: 1,
            bytes_viewer_to_target: 2,
            bytes_target_to_viewer: 3,
            close_cause: CloseCause::PeerEof,
            side: None,
            error_kind: None,
            relay_id_ref: Some(relay_id_ref),
            admin_account: None,
        },
        5 => Event::ShutdownStarted {
            trigger: ShutdownTrigger::Requested,
            grace_secs: 1,
            active_sessions: 2,
        },
        _ => Event::ShutdownForced {
            remaining_sessions: 1,
        },
    }
}

/// FV-143, FV-144, FV-145: interleaved connection histories against the
/// counting contract, including accepts settled long after they were held.
#[test]
fn fv_sources_record_follows_the_counting_contract() {
    let cases = if crate::fv::extended() { 1200 } else { 200 };
    for seed in 0..cases {
        let mut rng = Rng::new(seed + 1);
        let fx = fx();
        let mut expect = Expect::default();
        let mut conns: Vec<Conn> = Vec::new();
        for _ in 0..40 {
            fx.clock.step(rng.below(2000));
            let now = fx.clock.get();
            let mut tags = String::new();
            match rng.below(10) {
                0..=2 => {
                    let conn = Conn::new(&mut rng);
                    fx.stats
                        .record(&accept_event(conn.id, conn.listener, conn.peer));
                    let peer = PeerIp::new(conn.peer).ip();
                    if conn.held_listener() {
                        expect.held.push_back((conn.id, now, peer));
                    } else {
                        expect.kept.push((now, peer, ATTEMPT));
                    }
                    conns.push(conn);
                    tags.push_str("145");
                }
                3 => {
                    // Refused at accept: attempt and refusal, no connection ID.
                    let listener = rng.pick(&ListenerKind::ALL);
                    let peer = PeerIp::new(address(&mut rng));
                    fx.stats.record(&Event::ConnectionRejected {
                        listener: listener.name(),
                        conn_id: None,
                        stage: Stage::Accept,
                        reason: RejectReason::IpNotAllowed,
                        peer_ip: peer,
                    });
                    expect.kept.push((now, peer.ip(), ATTEMPT));
                    expect.kept.push((now, peer.ip(), REJECTED));
                    tags.push_str("145 145/B1");
                }
                4 => {
                    let conn = conns.last().map_or_else(ConnId::next, |c| c.id);
                    // Keep held accepts out: rule 4 speaks of their next event.
                    if expect.held.iter().all(|held| held.0 != conn) {
                        fx.stats.record(&uncounted(&mut rng, conn));
                        tags.push_str("145");
                    }
                }
                _ if conns.len() >= 2 => {
                    let index = rng.below(conns.len() as u64) as usize;
                    let conn = conns[index];
                    // Any other accepted connection, still held or not, can be
                    // the Mode II Server side.
                    let other = 1 + rng.below(conns.len() as u64 - 1) as usize;
                    let server = conns[(index + other) % conns.len()];
                    let server_held = expect.held.iter().any(|held| held.0 == server.id);
                    let held_at = expect
                        .held
                        .iter()
                        .find(|held| held.0 == conn.id)
                        .map(|held| held.1);
                    let repeated = held_at.is_none() && conn.held_listener();
                    let variant = rng.below(FOLLOW_UPS);
                    follow_up(&fx, &mut expect, variant, conn, server);
                    tags.push_str("145");
                    if variant == FOLLOW_UPS - 2 {
                        // Mode I session: the target address was not counted.
                        tags.push_str(" 145/B1");
                    }
                    let server_settled = variant == FOLLOW_UPS - 1 && server_held;
                    if server_settled && held_at.is_none() {
                        tags.push_str(" 143 144");
                    }
                    if held_at.is_some() {
                        tags.push_str(" 143 144");
                        if conn.client() != PeerIp::new(conn.peer).ip()
                            && !(variant == 0 && conn.listener == ListenerKind::Wss)
                            && held_at != Some(now)
                        {
                            tags.push_str(" 144/B1");
                        }
                    } else if repeated && !server_settled {
                        tags.push_str(" 143");
                    }
                }
                _ => {}
            }
            assert_eq!(fx.kept(), expect.sorted(), "seed {seed}");
            assert_eq!(
                lock(&fx.stats.store).pending.len(),
                expect.held.len(),
                "seed {seed}: held accepts"
            );
            if !tags.is_empty() {
                crate::fv::hit(&tags);
            }
        }
    }
}

/// FV-143/B1, FV-144/B1: the 65,537th held accept pushes the oldest out with
/// its socket address and accept time, mixed with later events of both the
/// evicted and the still held connections.
#[test]
fn fv_sources_held_overflow_crosses_later_events() {
    let cases = if crate::fv::extended() { 6 } else { 2 };
    for seed in 0..cases {
        let mut rng = Rng::new(1000 + seed);
        let fx = fx();
        let mut expect = Expect::default();
        let mut conns: VecDeque<Conn> = VecDeque::new();
        let hold = |fx: &Fx, expect: &mut Expect, conn: Conn| -> bool {
            let now = fx.clock.step(1);
            fx.stats
                .record(&accept_event(conn.id, conn.listener, conn.peer));
            expect
                .held
                .push_back((conn.id, now, PeerIp::new(conn.peer).ip()));
            if expect.held.len() > PENDING_CAPACITY {
                let (_, at, peer) = expect.held.pop_front().expect("oldest held");
                expect.kept.push((at, peer, ATTEMPT));
                return true;
            }
            false
        };
        for _ in 0..PENDING_CAPACITY {
            let mut conn = Conn::new(&mut rng);
            conn.listener = ListenerKind::Ws;
            conn.forwarded = Some(address(&mut rng));
            assert!(!hold(&fx, &mut expect, conn), "no eviction below the limit");
            conns.push_back(conn);
        }
        assert!(fx.kept().is_empty(), "held accepts are not counted yet");
        let mut evicted: Vec<Conn> = Vec::new();
        let steps = 60;
        for step in 0..steps {
            fx.clock.step(rng.below(500));
            let choice = if step == 0 { 0 } else { rng.below(3) };
            let tags = match choice {
                0 => {
                    let mut conn = Conn::new(&mut rng);
                    conn.listener = ListenerKind::Wss;
                    let oldest = expect.held.front().map(|held| held.0);
                    let out = hold(&fx, &mut expect, conn);
                    conns.push_back(conn);
                    if out {
                        while let Some(front) = conns.pop_front() {
                            if Some(front.id) == oldest {
                                evicted.push(front);
                                break;
                            }
                        }
                        "143 143/B1 144 144/B1"
                    } else {
                        "143 144"
                    }
                }
                1 if !evicted.is_empty() => {
                    // A later event of an evicted connection adds no second attempt.
                    let conn = evicted[rng.below(evicted.len() as u64) as usize];
                    let variant = 1 + rng.below(10);
                    follow_up(&fx, &mut expect, variant, conn, conn);
                    "143 143/B1"
                }
                _ => {
                    let index = rng.below(conns.len() as u64) as usize;
                    let conn = conns.remove(index).expect("index in range");
                    let variant = 1 + rng.below(10);
                    follow_up(&fx, &mut expect, variant, conn, conn);
                    "143 143/B1 144"
                }
            };
            assert_eq!(fx.kept(), expect.sorted(), "seed {seed} step {step}");
            crate::fv::hit(tags);
        }
    }
}

fn numbered(n: u32) -> IpAddr {
    IpAddr::V4(Ipv4Addr::from(0x0b00_0000 + n))
}

fn event_at(at: u64, ip: IpAddr) -> SourceEvent {
    SourceEvent {
        at,
        ip,
        kind: Kind::Attempt,
        country: None,
        asn: None,
    }
}

/// Model of a bounded, time-ordered log that drops its oldest entry.
struct Bounded {
    times: Vec<u64>,
    dropped: Option<u64>,
}

impl Bounded {
    fn insert(&mut self, at: u64) -> Option<u64> {
        let index = self.times.partition_point(|&kept| kept <= at);
        self.times.insert(index, at);
        (self.times.len() > CAPACITY).then(|| {
            let oldest = self.times.remove(0);
            self.dropped = self.dropped.max(Some(oldest));
            oldest
        })
    }
}

/// FV-146, FV-147: late and early events against a store below and at its
/// limit. The store is filled through `Store::insert` itself.
#[test]
fn fv_sources_store_keeps_order_bound_and_dropped_time() {
    let cases = if crate::fv::extended() { 6 } else { 2 };
    for seed in 0..cases {
        let mut rng = Rng::new(2000 + seed);
        let fx = fx();
        let mut model = Bounded {
            times: Vec::with_capacity(CAPACITY + 1),
            dropped: None,
        };
        let mut next_ip = 0_u32;
        let mut put = |model: &mut Bounded, at: u64| -> (IpAddr, Option<u64>) {
            next_ip += 1;
            let ip = numbered(next_ip);
            lock(&fx.stats.store).insert(event_at(at, ip));
            (ip, model.insert(at))
        };
        // Below the limit: arrival order does not matter and nothing is dropped.
        for _ in 0..200 {
            let at = T0 + rng.below(300);
            put(&mut model, at);
            let store = lock(&fx.stats.store);
            assert!(
                store
                    .events
                    .iter()
                    .map(|e| e.at)
                    .eq(model.times.iter().copied())
            );
            assert_eq!(store.dropped_before, None);
            drop(store);
            crate::fv::hit("146");
        }
        while model.times.len() < CAPACITY {
            let at = T0 + 1000 + model.times.len() as u64;
            put(&mut model, at);
        }
        for step in 0..150 {
            let newest = *model.times.last().expect("full store");
            let oldest = model.times[0];
            let at = match rng.below(5) {
                0 => oldest - rng.below(50),
                1 => oldest + rng.below(20),
                2 => newest - rng.below(100),
                3 => newest + rng.below(100),
                _ => model
                    .dropped
                    .unwrap_or(oldest)
                    .saturating_sub(rng.below(40)),
            };
            let before = model.dropped;
            let (ip, out) = put(&mut model, at);
            let out = out.expect("a full store drops one event");
            let store = lock(&fx.stats.store);
            assert_eq!(store.events.len(), CAPACITY, "seed {seed} step {step}");
            assert!(
                store
                    .events
                    .iter()
                    .map(|e| e.at)
                    .eq(model.times.iter().copied()),
                "seed {seed} step {step}: times differ"
            );
            assert_eq!(
                store.events.iter().any(|e| e.ip == ip),
                at >= oldest,
                "seed {seed} step {step}: an event older than every kept one goes, else stays"
            );
            assert_eq!(
                store.dropped_before, model.dropped,
                "seed {seed} step {step}: dropped boundary"
            );
            assert!(before <= store.dropped_before, "boundary went back");
            drop(store);
            let mut tags = String::from("146 147");
            if at < newest {
                tags.push_str(" 146/B1");
            }
            if before.is_some_and(|before| out < before) {
                tags.push_str(" 147/B1");
            }
            crate::fv::hit(&tags);
        }
        fx.clock.set(T0 + DAY / 2);
        let report = fx.service.report(SourceWindow::Day);
        assert_eq!(
            report.dropped_before,
            model
                .dropped
                .map(|at| UNIX_EPOCH + Duration::from_millis(at))
        );
        crate::fv::hit("147");
    }
}

/// Blocks the first country lookup of one address until released.
struct Gate {
    table: Arc<Table>,
    held: IpAddr,
    armed: AtomicBool,
    entered: Mutex<mpsc::Sender<()>>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl IpDbLookupGateway for Gate {
    fn metadata(&self) -> &IpDbMetadata {
        &self.table.metadata
    }

    fn supports(&self, _key: IpDbKey) -> bool {
        true
    }

    fn country(&self, ip: IpAddr) -> Option<CountryCode> {
        if ip == self.held && self.armed.swap(false, Ordering::SeqCst) {
            lock(&self.entered).send(()).expect("test waits");
            lock(&self.release)
                .recv_timeout(Duration::from_secs(20))
                .expect("released by the test");
        }
        None
    }

    fn asn(&self, _ip: IpAddr) -> Option<Asn> {
        None
    }

    fn as_name(&self, _ip: IpAddr) -> Option<(Asn, String)> {
        None
    }
}

/// FV-146/B1: an earlier event whose lookup is slow is inserted after newer
/// events have already filled the store.
#[test]
fn fv_sources_slow_lookup_inserts_the_older_event_late() {
    let cases = if crate::fv::extended() { 8 } else { 3 };
    for seed in 0..cases {
        let mut rng = Rng::new(3000 + seed);
        let fx = fx();
        for n in 0..CAPACITY - 1 {
            lock(&fx.stats.store).insert(event_at(T0 + 10 + n as u64, numbered(n as u32)));
        }
        let slow = ip("203.0.113.200");
        let (entered, has_entered) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let gate: Arc<dyn IpDbLookupGateway> = Arc::new(Gate {
            table: Table::new(1, BTreeMap::new()),
            held: slow,
            armed: AtomicBool::new(true),
            entered: Mutex::new(entered),
            release: Mutex::new(released),
        });
        fx.lookup.set_all(vec![(IpDbKey::Country, gate)]);
        // Older than everything, or inside the kept range.
        let early = if rng.below(2) == 0 {
            T0 + rng.below(10)
        } else {
            T0 + 20 + rng.below(1000)
        };
        fx.clock.set(early);
        let stats = Arc::clone(&fx.stats);
        let conn = ConnId::next();
        let writer = std::thread::spawn(move || {
            stats.record(&accept_event(conn, ListenerKind::TcpViewer, slow));
        });
        has_entered
            .recv_timeout(Duration::from_secs(20))
            .expect("the slow record reaches the lookup");
        fx.clock.set(T0 + 10 + CAPACITY as u64 + rng.below(50));
        let newer = 2 + rng.below(5);
        for _ in 0..newer {
            fx.stats.record(&accept_event(
                ConnId::next(),
                ListenerKind::TcpViewer,
                ip("198.51.100.1"),
            ));
        }
        release.send(()).expect("writer waits");
        writer.join().expect("slow record");
        let store = lock(&fx.stats.store);
        assert_eq!(store.events.len(), CAPACITY, "seed {seed}");
        assert!(
            store
                .events
                .iter()
                .zip(store.events.iter().skip(1))
                .all(|(a, b)| a.at <= b.at),
            "seed {seed}: order"
        );
        // The newer events already pushed out all but the last of these.
        let oldest_kept = T0 + 10 + newer - 1;
        let survives = early >= oldest_kept;
        assert_eq!(
            store.events.iter().any(|e| e.ip == slow),
            survives,
            "seed {seed}"
        );
        assert_eq!(
            store.dropped_before,
            Some(if survives {
                oldest_kept
            } else {
                oldest_kept - 1
            }),
            "seed {seed}"
        );
        drop(store);
        crate::fv::hit("146 146/B1");
    }
}

fn country(n: u64) -> Option<CountryCode> {
    ["KR", "US", "DE", "JP"]
        .get(n as usize)
        .and_then(|code| CountryCode::parse(code))
}

fn random_rows(rng: &mut Rng, addresses: &[IpAddr], asns: u64) -> BTreeMap<IpAddr, Row> {
    addresses
        .iter()
        .map(|&ip| {
            let code = country(rng.below(6));
            let asn = (rng.below(5) != 0)
                .then(|| 64_496 + rng.below(asns) as u32)
                .and_then(Asn::new);
            (ip, (code, asn))
        })
        .collect()
}

/// FV-148: a database replacement and a settings change keep the events and
/// their classification; a new process starts empty.
#[test]
fn fv_sources_replacing_databases_keeps_events_and_a_new_process_is_empty() {
    let cases = if crate::fv::extended() { 4 } else { 2 };
    for seed in 0..cases {
        let mut rng = Rng::new(4000 + seed);
        let addresses: Vec<IpAddr> = (0..6).map(|n| numbered(n + 1)).collect();
        let fx = fx_with(Table::new(1, random_rows(&mut rng, &addresses, 4)));
        // Seed 0 stays below the limit, the others run past it.
        let total = if seed == 0 {
            500
        } else {
            CAPACITY + 1 + rng.below(300) as usize
        };
        for _ in 0..total {
            fx.clock.step(1);
            let peer = addresses[rng.below(addresses.len() as u64) as usize];
            fx.stats
                .record(&accept_event(ConnId::next(), ListenerKind::TcpViewer, peer));
        }
        let first = fx.service.report(SourceWindow::Day);
        assert_eq!(first.stored, total.min(CAPACITY));
        assert_eq!(first.dropped_before.is_some(), total > CAPACITY);
        for round in 0..3 {
            fx.install(Table::new(2 + round, random_rows(&mut rng, &addresses, 4)));
            let edit = rng.below(2) == 0;
            fx.settings
                .change(|settings| settings.management.config_edit = edit);
            let report = fx.service.report(SourceWindow::Day);
            assert_eq!(report.stored, first.stored, "seed {seed}");
            assert_eq!(report.dropped_before, first.dropped_before, "seed {seed}");
            assert_eq!(report.totals, first.totals, "seed {seed}");
            assert_eq!(report.countries, first.countries, "seed {seed}");
            assert_eq!(
                report
                    .asns
                    .items
                    .iter()
                    .map(|item| (item.asn, item.counts))
                    .collect::<Vec<_>>(),
                first
                    .asns
                    .items
                    .iter()
                    .map(|item| (item.asn, item.counts))
                    .collect::<Vec<_>>(),
                "seed {seed}"
            );
            crate::fv::hit(if total > CAPACITY {
                "148 148/B1"
            } else {
                "148"
            });
        }
        // A restart builds the statistics again.
        let restarted = fx_with(lock(&fx.file.0).clone());
        restarted.clock.set(fx.clock.get());
        let report = restarted.service.report(SourceWindow::Day);
        assert_eq!(report.stored, 0);
        assert_eq!(report.dropped_before, None);
        assert_eq!(report.totals, Counts::default());
        assert_eq!(report.addresses.total, 0);
        assert!(report.countries.items.is_empty() && report.asns.items.is_empty());
        crate::fv::hit(if total > CAPACITY {
            "148 148/B1"
        } else {
            "148"
        });
    }
}

/// FV-149: only events from `window_start` to `as_of`, both inclusive.
#[test]
fn fv_sources_report_window_is_inclusive_at_both_ends() {
    let cases = if crate::fv::extended() { 1500 } else { 300 };
    for seed in 0..cases {
        let mut rng = Rng::new(5000 + seed);
        let fx = fx();
        let as_of = T0 + 2 * DAY;
        let window = if seed % 2 == 0 {
            SourceWindow::Hour
        } else {
            SourceWindow::Day
        };
        let length = if seed % 2 == 0 { HOUR } else { DAY };
        let start = as_of - length;
        // One boundary event per case, then events around and far from it.
        let edge =
            [start - 1, start, start + 1, as_of - 1, as_of, as_of + 1][(seed / 2 % 6) as usize];
        let mut times = vec![edge];
        for _ in 0..rng.below(8) {
            times.push(match rng.below(4) {
                0 => start - rng.below(3),
                1 => start + rng.below(length),
                2 => start - rng.below(2 * DAY - length),
                _ => as_of + rng.below(3),
            });
        }
        for (index, &at) in times.iter().enumerate() {
            fx.clock.set(at);
            fx.stats.record(&accept_event(
                ConnId::next(),
                ListenerKind::TcpViewer,
                numbered(index as u32),
            ));
        }
        fx.clock.set(as_of);
        let report = fx.service.report(window);
        let expected: BTreeSet<IpAddr> = times
            .iter()
            .enumerate()
            .filter(|&(_, &at)| start <= at && at <= as_of)
            .map(|(index, _)| numbered(index as u32))
            .collect();
        let shown: BTreeSet<IpAddr> = report.addresses.items.iter().map(|item| item.ip).collect();
        assert_eq!(shown, expected, "seed {seed}: edge {edge}");
        assert_eq!(report.totals.attempts, expected.len() as u64, "seed {seed}");
        assert_eq!(report.stored, times.len(), "seed {seed}");
        assert_eq!(
            report.window_start,
            UNIX_EPOCH + Duration::from_millis(start)
        );
        assert_eq!(report.as_of, UNIX_EPOCH + Duration::from_millis(as_of));
        crate::fv::hit(if edge == start || edge == start - 1 {
            "149 149/B1"
        } else {
            "149"
        });
    }
}

#[derive(Clone, Copy, Default)]
struct Tally {
    attempts: u64,
    rejected: u64,
    aborted: u64,
    sessions: u64,
}

impl Tally {
    fn add(&mut self, kind: u8) {
        match kind {
            ATTEMPT => self.attempts += 1,
            REJECTED => self.rejected += 1,
            ABORTED => self.aborted += 1,
            _ => self.sessions += 1,
        }
    }

    fn counts(self) -> Counts {
        Counts {
            attempts: self.attempts,
            rejected: self.rejected,
            aborted: self.aborted,
            sessions: self.sessions,
        }
    }
}

/// One counted event as the model keeps it, in record order.
#[derive(Clone, Copy)]
struct Seen {
    at: u64,
    ip: IpAddr,
    kind: u8,
    row: Row,
}

/// Records one kind of traffic for `ip` and returns what it must count.
fn traffic(fx: &Fx, rng: &mut Rng, ip: IpAddr, server: IpAddr, table: &Table) -> Vec<Seen> {
    let at = fx.clock.get();
    let seen = |ip: IpAddr, kind: u8| Seen {
        at,
        ip,
        kind,
        row: table.row(ip),
    };
    let peer = PeerIp::new(ip);
    match rng.below(4) {
        0 => {
            fx.stats
                .record(&accept_event(ConnId::next(), ListenerKind::TcpViewer, ip));
            vec![seen(ip, ATTEMPT)]
        }
        1 => {
            fx.stats.record(&Event::ConnectionRejected {
                listener: "tcp_server",
                conn_id: None,
                stage: Stage::Accept,
                reason: RejectReason::IpNotAllowed,
                peer_ip: peer,
            });
            vec![seen(ip, ATTEMPT), seen(ip, REJECTED)]
        }
        2 => {
            fx.stats.record(&abort_event(ConnId::next(), ip, None));
            vec![seen(ip, ABORTED)]
        }
        _ => {
            let pair = (rng.below(2) == 0).then_some(server);
            fx.stats.record(&session_event(
                (ConnId::next(), ip, None),
                pair.map(|server| (ConnId::next(), server, None)),
                server,
            ));
            let mut counted = vec![seen(ip, VIEWER)];
            if let Some(server) = pair {
                counted.push(seen(server, SERVER));
            }
            counted
        }
    }
}

/// `null` after every value.
fn key_order<T: Ord + Copy>(key: Option<T>) -> (bool, Option<T>) {
    (key.is_none(), key)
}

/// FV-150, FV-151: the whole answer against counts made from the recorded
/// history, across database replacements.
fn check_report(fx: &Fx, seen: &[Seen], current: &Table, label: &str) {
    let report = fx.service.report(SourceWindow::Hour);
    let mut totals = Tally::default();
    let mut addresses: BTreeMap<IpAddr, (Tally, u64, Row)> = BTreeMap::new();
    let mut countries: BTreeMap<Option<CountryCode>, (Tally, HashSet<IpAddr>)> = BTreeMap::new();
    let mut asns: BTreeMap<Option<Asn>, (Tally, HashSet<IpAddr>, IpAddr)> = BTreeMap::new();
    for event in seen {
        if event.kind != SERVER {
            totals.add(event.kind);
        }
        let address = addresses
            .entry(event.ip)
            .or_insert((Tally::default(), event.at, event.row));
        address.0.add(event.kind);
        address.1 = event.at;
        address.2 = event.row;
        let group = countries.entry(event.row.0).or_default();
        group.0.add(event.kind);
        group.1.insert(event.ip);
        let group = asns
            .entry(event.row.1)
            .or_insert((Tally::default(), HashSet::new(), event.ip));
        group.0.add(event.kind);
        group.1.insert(event.ip);
        group.2 = event.ip;
    }
    let name = |ip: IpAddr, asn: Option<Asn>| {
        asn.filter(|&asn| current.row(ip).1 == Some(asn))
            .map(|asn| current.name(asn))
    };
    assert_eq!(report.totals, totals.counts(), "{label}: totals");

    assert_eq!(report.addresses.total, addresses.len(), "{label}");
    let mut order: Vec<_> = addresses.iter().collect();
    order.sort_by_key(|&(&ip, &(tally, last, _))| {
        (
            std::cmp::Reverse(tally.attempts),
            std::cmp::Reverse(last),
            ip,
        )
    });
    order.truncate(100);
    let shown: Vec<_> = report
        .addresses
        .items
        .iter()
        .map(|item| {
            (
                item.ip,
                item.counts,
                item.country,
                item.asn,
                item.as_name.clone(),
                item.last_seen_at,
            )
        })
        .collect();
    let expected: Vec<_> = order
        .iter()
        .map(|&(&ip, &(tally, last, row))| {
            (
                ip,
                tally.counts(),
                row.0,
                row.1,
                name(ip, row.1),
                UNIX_EPOCH + Duration::from_millis(last),
            )
        })
        .collect();
    assert_eq!(shown, expected, "{label}: address items");

    assert_eq!(report.countries.total, countries.len(), "{label}");
    let mut order: Vec<_> = countries.iter().collect();
    order.sort_by_key(|&(&code, (tally, _))| (std::cmp::Reverse(tally.attempts), key_order(code)));
    let shown: Vec<_> = report
        .countries
        .items
        .iter()
        .map(|item| (item.country, item.addresses, item.counts))
        .collect();
    let expected: Vec<_> = order
        .iter()
        .map(|&(&code, (tally, ips))| (code, ips.len(), tally.counts()))
        .collect();
    assert_eq!(shown, expected, "{label}: country items");

    assert_eq!(report.asns.total, asns.len(), "{label}");
    let mut order: Vec<_> = asns.iter().collect();
    order.sort_by_key(|&(&asn, (tally, _, _))| (std::cmp::Reverse(tally.attempts), key_order(asn)));
    order.truncate(100);
    let shown: Vec<_> = report
        .asns
        .items
        .iter()
        .map(|item| (item.asn, item.addresses, item.counts, item.as_name.clone()))
        .collect();
    let expected: Vec<_> = order
        .iter()
        .map(|&(&asn, (tally, ips, latest))| (asn, ips.len(), tally.counts(), name(*latest, asn)))
        .collect();
    assert_eq!(shown, expected, "{label}: ASN items");
}

fn many_addresses(count: u64) -> Vec<IpAddr> {
    (0..count)
        .map(|n| {
            if n % 4 == 0 {
                IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, n as u16 + 1))
            } else {
                numbered(n as u32 + 1)
            }
        })
        .collect()
}

/// FV-150: more than 100 addresses and AS numbers with unknown classes.
#[test]
fn fv_sources_report_counts_before_cutting_to_100() {
    let cases = if crate::fv::extended() { 120 } else { 25 };
    for seed in 0..cases {
        let mut rng = Rng::new(6000 + seed);
        // 99, 100, 101 around the cut, then larger sets.
        let count = match seed % 5 {
            0 => 99 + seed / 5 % 3,
            1 => 101,
            _ => 101 + rng.below(90),
        };
        let addresses = many_addresses(count);
        let table = Table::new(1, random_rows(&mut rng, &addresses, 400));
        let fx = fx_with(Arc::clone(&table));
        let mut seen = Vec::new();
        for &ip in &addresses {
            fx.clock.step(rng.below(2));
            fx.stats
                .record(&accept_event(ConnId::next(), ListenerKind::TcpViewer, ip));
            seen.push(Seen {
                at: fx.clock.get(),
                ip,
                kind: ATTEMPT,
                row: table.row(ip),
            });
        }
        for _ in 0..rng.below(400) {
            fx.clock.step(rng.below(2));
            let ip = addresses[rng.below(count) as usize];
            let server = addresses[rng.below(count) as usize];
            seen.extend(traffic(&fx, &mut rng, ip, server, &table));
        }
        check_report(&fx, &seen, &table, &format!("seed {seed}"));
        let unknown_country = seen.iter().any(|s| s.row.0.is_none());
        let unknown_asn = seen.iter().any(|s| s.row.1.is_none());
        crate::fv::hit(if count > 100 && unknown_country && unknown_asn {
            "150 150/B1"
        } else {
            "150"
        });
    }
}

/// FV-151: events keep the class of their record time; names come from the
/// current database only for the same AS number.
#[test]
fn fv_sources_report_keeps_recorded_class_across_database_swaps() {
    let cases = if crate::fv::extended() { 800 } else { 150 };
    for seed in 0..cases {
        let mut rng = Rng::new(7000 + seed);
        let addresses = many_addresses(3 + rng.below(8));
        let mut table = Table::new(1, random_rows(&mut rng, &addresses, 5));
        let fx = fx_with(Arc::clone(&table));
        let mut seen: Vec<Seen> = Vec::new();
        for version in 2..6 {
            for _ in 0..rng.below(8) + 1 {
                fx.clock.step(1 + rng.below(3));
                let ip = addresses[rng.below(addresses.len() as u64) as usize];
                let server = addresses[rng.below(addresses.len() as u64) as usize];
                seen.extend(traffic(&fx, &mut rng, ip, server, &table));
            }
            // Some addresses keep their rows, others move to another class.
            let mut rows = table.rows.clone();
            let moved = random_rows(&mut rng, &addresses, 5);
            for (ip, row) in moved {
                if rng.below(2) == 0 {
                    rows.insert(ip, row);
                }
            }
            table = Table::new(version, rows);
            fx.install(Arc::clone(&table));
            check_report(&fx, &seen, &table, &format!("seed {seed} v{version}"));
            let changed = seen.iter().any(|s| table.row(s.ip).1 != s.row.1);
            crate::fv::hit(if changed { "151 151/B1" } else { "151" });
        }
    }
}

/// A deny item as the oracle sees it: family and inclusive number range.
struct Item {
    text: String,
    v6: bool,
    low: u128,
    high: u128,
}

fn number(ip: IpAddr) -> (bool, u128) {
    match ip {
        IpAddr::V4(ip) => (false, u128::from(u32::from(ip))),
        IpAddr::V6(ip) => (true, u128::from(ip)),
    }
}

fn text_of(v6: bool, value: u128) -> String {
    if v6 {
        Ipv6Addr::from(value).to_string()
    } else {
        Ipv4Addr::from(value as u32).to_string()
    }
}

/// Documentation addresses, or private ones: local addresses get entries too.
fn v4_base(local: bool) -> u128 {
    u128::from(u32::from(if local {
        Ipv4Addr::new(192, 168, 0, 0)
    } else {
        Ipv4Addr::new(203, 0, 113, 0)
    }))
}

fn v6_base() -> u128 {
    u128::from(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0))
}

fn deny_item(rng: &mut Rng, local: bool) -> Item {
    let v6 = rng.below(3) == 0;
    let base = if v6 { v6_base() } else { v4_base(local) };
    let width: u32 = if v6 { 128 } else { 32 };
    let value = base + u128::from(rng.below(16));
    let (mut text, low, high) = match rng.below(10) {
        // A whole address family.
        9 => (
            format!("{}/0", text_of(v6, 0)),
            0,
            if v6 { u128::MAX } else { u128::from(u32::MAX) },
        ),
        0..=2 => (text_of(v6, value), value, value),
        3..=5 => {
            let host = 1 + rng.below(4) as u32;
            let low = value >> host << host;
            (
                format!("{}/{}", text_of(v6, low), width - host),
                low,
                low + (1 << host) - 1,
            )
        }
        _ => {
            let high = value + u128::from(rng.below(6));
            (
                format!("{}-{}", text_of(v6, value), text_of(v6, high)),
                value,
                high,
            )
        }
    };
    if v6 && rng.below(2) == 0 {
        // The written text is returned as it is, whatever its letter case.
        text = text.to_ascii_uppercase();
    }
    Item {
        text,
        v6,
        low,
        high,
    }
}

fn deny_list(items: &[Item]) -> DenyList {
    DenyList::new(
        items
            .iter()
            .map(|item| {
                let parsed = IpItem::parse(&item.text)
                    .unwrap_or_else(|error| panic!("{}: {error:?}", item.text));
                DenyEntry::new(item.text.clone(), parsed)
            })
            .collect(),
    )
}

/// FV-152: each address lists every running item that covers it, in order,
/// and an emptied list leaves none.
#[test]
fn fv_sources_report_lists_covering_deny_items_of_the_running_list() {
    let cases = if crate::fv::extended() { 1500 } else { 300 };
    for seed in 0..cases {
        let mut rng = Rng::new(8000 + seed);
        let fx = fx();
        let local = rng.below(3) == 0;
        let addresses: BTreeSet<IpAddr> = (0..8)
            .map(|_| {
                if rng.below(3) == 0 {
                    IpAddr::V6(Ipv6Addr::from(v6_base() + u128::from(rng.below(24))))
                } else {
                    let value = v4_base(local) + u128::from(rng.below(24));
                    IpAddr::V4(Ipv4Addr::from(value as u32))
                }
            })
            .collect();
        for &ip in &addresses {
            fx.stats
                .record(&accept_event(ConnId::next(), ListenerKind::TcpViewer, ip));
        }
        let mut had_several = false;
        for round in 0..4 {
            let items: Vec<Item> = if round == 3 {
                Vec::new()
            } else {
                (0..rng.below(7))
                    .map(|_| deny_item(&mut rng, local))
                    .collect()
            };
            let list = deny_list(&items);
            fx.settings.change(|settings| settings.relay.deny = list);
            let report = fx.service.report(SourceWindow::Hour);
            assert_eq!(report.addresses.items.len(), addresses.len());
            let mut several = false;
            for row in &report.addresses.items {
                let (v6, value) = number(row.ip);
                let expected: Vec<&str> = items
                    .iter()
                    .filter(|item| item.v6 == v6 && item.low <= value && value <= item.high)
                    .map(|item| item.text.as_str())
                    .collect();
                several |= expected.len() > 1;
                assert_eq!(
                    row.deny_entries, expected,
                    "seed {seed} round {round}: {}",
                    row.ip
                );
            }
            let emptied = round == 3 && had_several;
            had_several = several;
            crate::fv::hit(if emptied { "152 152/B1" } else { "152" });
        }
    }
}
