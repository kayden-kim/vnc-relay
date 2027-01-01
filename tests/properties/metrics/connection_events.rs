// attach: crates/adapters/src/ops_log.rs::tests
//! FV-128: connection metrics equal the event counts per attribute even while
//! the operations-log writer fails every write.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use vnc_relay_application::events::{
    AbortReason, ConnectionErrorKind, Event, RejectReason, RelayIdRef, Stage,
};
use vnc_relay_application::metrics::snapshot::{MetricsSnapshot, Number, PointValue};
use vnc_relay_application::metrics::{Metrics, MetricsSink};
use vnc_relay_application::ports::{EventSink, OpenCount, ProcessStats};
use vnc_relay_domain::conn_id::ConnId;
use vnc_relay_domain::entry_point::{EntryPoint, ListenerKind, Role};
use vnc_relay_domain::handshake::Mode;
use vnc_relay_domain::peer_ip::PeerIp;

use super::super::{JsonLinesEventSink, Target};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[(self.next() % items.len() as u64) as usize]
    }
}

const LISTENERS: [(ListenerKind, &str); 4] = [
    (ListenerKind::TcpViewer, "tcp_viewer"),
    (ListenerKind::TcpServer, "tcp_server"),
    (ListenerKind::Ws, "ws"),
    (ListenerKind::Wss, "wss"),
];

const ENTRY_POINTS: [(EntryPoint, &str); 6] = [
    (EntryPoint::TcpViewer, "tcp_viewer"),
    (EntryPoint::TcpServer, "tcp_server"),
    (EntryPoint::WsViewer, "ws"),
    (EntryPoint::WsServer, "ws"),
    (EntryPoint::WssViewer, "wss"),
    (EntryPoint::WssServer, "wss"),
];

const STAGES: [(Stage, &str); 6] = [
    (Stage::Accept, "accept"),
    (Stage::InitialExchange, "initial_exchange"),
    (Stage::Tls, "tls"),
    (Stage::Upgrade, "upgrade"),
    (Stage::Register, "register"),
    (Stage::TargetConnect, "target_connect"),
];

const REJECTS: [(RejectReason, &str); 6] = [
    (RejectReason::IpNotAllowed, "ip_not_allowed"),
    (RejectReason::IpDenied, "ip_denied"),
    (
        RejectReason::RelayConnectionLimit { limit: 3 },
        "relay_connection_limit",
    ),
    (RejectReason::HandshakeInvalid, "handshake_invalid"),
    (RejectReason::OriginNotAllowed, "origin_not_allowed"),
    (RejectReason::DuplicateId, "duplicate_id"),
];

const ABORTS: [(AbortReason, &str); 5] = [
    (AbortReason::HandshakeTimeout, "handshake_timeout"),
    (AbortReason::PeerEof, "peer_eof"),
    (
        AbortReason::ConnectionError(ConnectionErrorKind::IoError),
        "connection_error",
    ),
    (AbortReason::ServerShutdown, "server_shutdown"),
    (AbortReason::DeadConnection, "dead_connection"),
];

/// Family name and its expected attribute values.
type Expected = (&'static str, Vec<(&'static str, &'static str)>);

fn rejected(listener: &'static str, stage: &'static str, reason: &'static str) -> Expected {
    (
        "vnc_relay.connection.rejected",
        vec![("listener", listener), ("stage", stage), ("reason", reason)],
    )
}

fn aborted(listener: &'static str, stage: &'static str, reason: &'static str) -> Expected {
    (
        "vnc_relay.connection.aborted",
        vec![("listener", listener), ("stage", stage), ("reason", reason)],
    )
}

/// One event and the series it must add one to, decided from the contract
/// tables, not from the recording code.
fn generate(rng: &mut Rng) -> (Event, Option<Expected>) {
    let peer_ip = PeerIp::new(IpAddr::V4(Ipv4Addr::new(
        192,
        0,
        2,
        (rng.next() % 200) as u8,
    )));
    let conn_id = ConnId::next();
    // Narrow choices so that one listener gets refusals at several stages.
    let listeners = &LISTENERS[..1 + (rng.next() % 4) as usize];
    let (kind, listener) = rng.pick(listeners);
    let (entry_point, entry_listener) = rng.pick(&ENTRY_POINTS);
    let (reason, reason_text) = rng.pick(&REJECTS);
    let (abort, abort_text) = rng.pick(&ABORTS);
    let (stage, stage_text) = rng.pick(&STAGES);
    match rng.next() % 10 {
        0 => (
            Event::ConnectionAccepted {
                conn_id,
                listener: kind,
                peer_ip,
            },
            Some((
                "vnc_relay.connection.accepted",
                vec![("listener", listener)],
            )),
        ),
        1 => {
            let listener = rng.pick(&["tcp_viewer", "ws", "wss", "management", "status"]);
            (
                Event::ConnectionRejected {
                    listener,
                    conn_id: None,
                    stage,
                    reason,
                    peer_ip,
                },
                Some(rejected(listener, stage_text, reason_text)),
            )
        }
        2 => (
            Event::UpgradeRejected {
                listener,
                role: Some(Role::Viewer),
                conn_id,
                reason,
                peer_ip,
                forwarded_ip: None,
                origin: None,
                ticket_jti: None,
            },
            Some(rejected(listener, "upgrade", reason_text)),
        ),
        3 => (
            Event::HandshakeRejected {
                conn_id,
                entry_point,
                peer_ip,
                forwarded_ip: None,
                reason,
                mode: None,
            },
            Some(rejected(entry_listener, "initial_exchange", reason_text)),
        ),
        4 => (
            Event::TicketRelayMismatch {
                conn_id,
                entry_point,
                peer_ip,
                forwarded_ip: None,
                mode: Mode::Mode2,
                relay_id_ref: None,
                ticket_jti: "jti".to_owned(),
            },
            Some(rejected(
                entry_listener,
                "initial_exchange",
                "ticket_relay_mismatch",
            )),
        ),
        5 => (
            Event::TargetRejected {
                conn_id,
                entry_point,
                peer_ip,
                forwarded_ip: None,
                reason,
                target_host: "target.test".to_owned(),
                target_port: 5900,
                target_ip: None,
            },
            Some(rejected(entry_listener, "target_connect", reason_text)),
        ),
        6 => (
            Event::RegistrationRejected {
                conn_id,
                entry_point,
                peer_ip,
                forwarded_ip: None,
                reason,
                relay_id_ref: None,
            },
            Some(rejected(entry_listener, "register", reason_text)),
        ),
        7 => (
            Event::ConnectionAborted {
                conn_id,
                listener: kind,
                role: None,
                stage,
                reason: abort,
                peer_ip,
                forwarded_ip: None,
                elapsed_ms: rng.next() % 20_000,
            },
            Some(aborted(listener, stage_text, abort_text)),
        ),
        8 => (
            Event::RelayAborted {
                conn_id,
                entry_point,
                stage,
                reason: abort,
                peer_ip,
                forwarded_ip: None,
                elapsed_ms: rng.next() % 20_000,
                mode: Mode::Mode1,
            },
            Some(aborted(entry_listener, stage_text, abort_text)),
        ),
        // Events that no connection counter may count.
        _ => (
            if rng.next() % 2 == 0 {
                Event::WaitingRegistered {
                    conn_id,
                    entry_point,
                    peer_ip,
                    forwarded_ip: None,
                    relay_id_ref: RelayIdRef::from_hash_prefix([1; 8]),
                }
            } else {
                Event::ServerStarting
            },
            None,
        ),
    }
}

type Series = BTreeMap<Vec<(String, String)>, u64>;

fn series(snapshot: &MetricsSnapshot, name: &str) -> Series {
    let family = snapshot
        .families
        .iter()
        .find(|family| family.name == name)
        .unwrap_or_else(|| panic!("no family {name}"));
    let mut result = Series::new();
    for point in &family.points {
        let labels = point
            .attributes
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.to_string()))
            .collect();
        let PointValue::Number(Number::Int(value)) = point.value else {
            panic!("{name}: not an integer counter point {point:?}");
        };
        assert!(
            result.insert(labels, value).is_none(),
            "{name}: duplicate series"
        );
    }
    result
}

#[test]
fn fv_metrics_connection_counts_survive_a_failing_log_writer() {
    let path =
        std::env::temp_dir().join(format!("vnc-relay-fv-metrics-log-{}", std::process::id()));
    std::fs::write(&path, b"").expect("log file");
    let cases = if crate::fv::extended() { 2_000 } else { 200 };
    for seed in 0..cases {
        let mut rng = Rng(0x1280_0000 + seed);
        let failures = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&failures);
        // A read-only handle: every write of the real log sink fails.
        let failing = JsonLinesEventSink::with_output(
            Target::File {
                handle: std::fs::File::open(&path).expect("read-only log"),
                reopen_failed: false,
            },
            None,
            move |_| {
                seen.fetch_add(1, Ordering::SeqCst);
            },
            None,
        );
        let clock = crate::clock::SystemClock::new();
        let metrics = Arc::new(Metrics::new(&clock));
        let sink = MetricsSink::new(Arc::clone(&metrics), Arc::new(failing));
        let service = crate::test_support::metrics_service(
            Arc::clone(&metrics),
            ProcessStats {
                cpu: None,
                memory_usage: None,
                memory_virtual: None,
                threads: None,
                open: OpenCount::NotSupported,
            },
        );
        let mut expected: BTreeMap<&str, Series> = BTreeMap::new();
        let mut stages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let length = 1 + rng.next() % 60;
        for step in 0..length {
            let (event, counted) = generate(&mut rng);
            sink.record(&event);
            if let Some((family, labels)) = counted {
                if family == "vnc_relay.connection.rejected" {
                    stages
                        .entry(labels[0].1.to_owned())
                        .or_default()
                        .insert(labels[1].1.to_owned());
                }
                let labels = labels
                    .into_iter()
                    .map(|(key, value)| (key.to_owned(), value.to_owned()))
                    .collect();
                *expected
                    .entry(family)
                    .or_default()
                    .entry(labels)
                    .or_default() += 1;
            }
            let snapshot = service.snapshot();
            for family in [
                "vnc_relay.connection.accepted",
                "vnc_relay.connection.rejected",
                "vnc_relay.connection.aborted",
            ] {
                assert_eq!(
                    series(&snapshot, family),
                    expected.get(family).cloned().unwrap_or_default(),
                    "seed {seed} step {step} {family} after {event:?}"
                );
            }
        }
        assert!(
            failures.load(Ordering::SeqCst) == 1,
            "seed {seed}: the log output did not fail"
        );
        let same_listener_two_stages = stages.values().any(|stages| stages.len() >= 2);
        crate::fv::hit(if same_listener_two_stages {
            "128 128/B1"
        } else {
            "128"
        });
    }
    std::fs::remove_file(&path).expect("remove log");
}
