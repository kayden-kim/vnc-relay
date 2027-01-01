// attach: crates/adapters/src/management_http/metrics_api.rs::tests
//! FV-129, 134, 137, 140, 141, 142, 382, 383 over the real recording side,
//! `MetricsService`, `History`, the Prometheus encoder and the JSON body.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use vnc_relay_application::events::{
    AdminTerminateOutcome, Event, LoginFailReason, RejectReason, RelayIdRef, TargetFailureReason,
    WaitingRemovalReason,
};
use vnc_relay_application::management::{AdminAuth, AdminPorts};
use vnc_relay_application::metrics::history::{History, Window};
use vnc_relay_application::metrics::snapshot::{MetricsSnapshot, Number, PointValue};
use vnc_relay_application::metrics::{MetricSources, Metrics, MetricsService, MetricsSink};
use vnc_relay_application::ports::{
    AdminSessionSource, Clock, CpuTimes, EventSink, HashError, OpenCount, PasswordVerifyGateway,
    ProcessStats, ProcessStatsSource, RandomError, RelayStateSource, TokenSource,
};
use vnc_relay_application::relay::{Counts, RelaySnapshot};
use vnc_relay_application::reload::Trigger;
use vnc_relay_application::reload::ports::RuntimeSettingsSource;
use vnc_relay_application::settings::Settings;
use vnc_relay_domain::account::{Account, Name, PasswordHash};
use vnc_relay_domain::admin_session;
use vnc_relay_domain::budget::ConnectionBudget;
use vnc_relay_domain::conn_id::ConnId;
use vnc_relay_domain::entry_point::{EntryPoint, ListenerKind, Role};
use vnc_relay_domain::handshake::Mode;
use vnc_relay_domain::login_limit::{self, LimitScope};
use vnc_relay_domain::peer_ip::PeerIp;
use vnc_relay_domain::session::{CloseCause, Direction, Id, Transport};

use super::super::{metrics_json, observe};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u64) as usize]
    }
}

struct Time(Mutex<Duration>);

impl Time {
    fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(Duration::from_secs(1_000))))
    }

    fn advance(&self, by: Duration) {
        *self.0.lock().expect("clock") += by;
    }
}

impl Clock for Time {
    fn monotonic(&self) -> Duration {
        *self.0.lock().expect("clock")
    }

    fn wall(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + self.monotonic()
    }
}

struct Relay(Mutex<Counts>);

impl RelayStateSource for Relay {
    fn snapshot(&self, _clock: &dyn Clock) -> RelaySnapshot {
        unreachable!("metrics read counts only")
    }

    fn counts(&self) -> Counts {
        *self.0.lock().expect("counts")
    }
}

struct Admins(usize);

impl AdminSessionSource for Admins {
    fn live_sessions(&self) -> usize {
        self.0
    }
}

struct Process(Mutex<ProcessStats>);

impl ProcessStatsSource for Process {
    fn read(&self) -> ProcessStats {
        *self.0.lock().expect("process")
    }
}

struct FixedSettings(Settings);

impl RuntimeSettingsSource for FixedSettings {
    fn with_current(&self, read: &mut dyn FnMut(&Settings)) {
        read(&self.0);
    }
}

fn settings(relay_limit: u32, admin_limit: u32) -> Settings {
    let path = std::env::temp_dir()
        .join("vnc-relay-fv-metrics-settings")
        .join("vnc-relay.toml");
    let text = format!(
        "[admin]\naccounts_file = \"a.toml\"\n[management]\nlisten = \"127.0.0.1:1\"\n[status]\nlisten = \"127.0.0.1:2\"\n[limits]\nrelay_connections = {relay_limit}\nadmin_connections = {admin_limit}\nwaiting = 2\n"
    );
    crate::config_file::parse_candidate_file(text.as_bytes(), &path)
        .unwrap_or_else(|errors| panic!("settings: {} errors", errors.len()))
        .settings
}

const UNREAD: ProcessStats = ProcessStats {
    cpu: None,
    memory_usage: None,
    memory_virtual: None,
    threads: None,
    open: OpenCount::NotSupported,
};

struct Rig {
    time: Arc<Time>,
    metrics: Arc<Metrics>,
    relay: Arc<Relay>,
    process: Arc<Process>,
    relay_budget: Arc<ConnectionBudget>,
    admin_budget: Arc<ConnectionBudget>,
    service: MetricsService,
}

fn rig(relay_limit: u32, admin_limit: u32, admins: usize) -> Rig {
    let time = Time::new();
    let metrics = Arc::new(Metrics::new(time.as_ref()));
    let relay = Arc::new(Relay(Mutex::new(Counts::default())));
    let process = Arc::new(Process(Mutex::new(UNREAD)));
    let relay_budget = ConnectionBudget::new();
    let admin_budget = ConnectionBudget::new();
    let service = MetricsService::new(
        Arc::clone(&metrics),
        MetricSources {
            relay: Arc::clone(&relay) as Arc<dyn RelayStateSource>,
            relay_budget: Arc::clone(&relay_budget),
            admin_budget: Arc::clone(&admin_budget),
            settings: Arc::new(FixedSettings(settings(relay_limit, admin_limit))),
            admin: Arc::new(Admins(admins)),
            process: Arc::clone(&process) as Arc<dyn ProcessStatsSource>,
        },
        Arc::clone(&time) as Arc<dyn Clock>,
        "9.8.7",
    );
    Rig {
        time,
        metrics,
        relay,
        process,
        relay_budget,
        admin_budget,
        service,
    }
}

struct Discard;

impl EventSink for Discard {
    fn record(&self, _event: &Event) {}
}

type Labels = Vec<(String, String)>;

fn labels(pairs: &[(&str, &str)]) -> Labels {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

fn counters(snapshot: &MetricsSnapshot, name: &str) -> BTreeMap<Labels, u64> {
    let family = snapshot
        .families
        .iter()
        .find(|family| family.name == name)
        .unwrap_or_else(|| panic!("no family {name}"));
    let mut result = BTreeMap::new();
    for point in &family.points {
        let PointValue::Number(Number::Int(value)) = point.value else {
            panic!("{name}: {point:?}");
        };
        let key = point
            .attributes
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.to_string()))
            .collect();
        assert!(result.insert(key, value).is_none(), "{name}: duplicate");
    }
    result
}

fn peer(last: u8) -> PeerIp {
    PeerIp::new(IpAddr::V4(Ipv4Addr::new(203, 0, 113, last)))
}

fn account(name: &str) -> Name {
    Name::parse(name).expect("account name")
}

// ---------------------------------------------------------------- FV-129

const ADMIN_FAMILIES: [&str; 5] = [
    "vnc_relay.admin.logins",
    "vnc_relay.admin.lockouts",
    "vnc_relay.admin.terminations",
    "vnc_relay.config.reloads",
    "vnc_relay.config.edits",
];

/// One management operation event and the series the contract (metrics-v1
/// §1.3, §1.4) gives it.
fn admin_event(rng: &mut Rng) -> (Event, &'static str, Labels) {
    let admin_account = account("alice");
    let peer_ip = peer(1);
    let scope = rng.pick(&[
        (LimitScope::Account, "account"),
        (LimitScope::Source, "source"),
    ]);
    match rng.below(9) {
        0 => {
            let (result, text) = rng.pick(&[
                (AdminTerminateOutcome::Terminated, "terminated"),
                (AdminTerminateOutcome::AlreadyClosed, "already_closed"),
                (AdminTerminateOutcome::NotFound, "not_found"),
                (AdminTerminateOutcome::Failed, "failed"),
            ]);
            (
                Event::AdminTerminate {
                    admin_account,
                    peer_ip,
                    session_id: None,
                    result,
                },
                "vnc_relay.admin.terminations",
                labels(&[("result", text)]),
            )
        }
        1 => (
            Event::AdminLoginSucceeded {
                admin_account,
                peer_ip,
            },
            "vnc_relay.admin.logins",
            labels(&[("result", "succeeded")]),
        ),
        2 => {
            let (reason, text) = rng.pick(&[
                (LoginFailReason::InvalidCredentials, "invalid_credentials"),
                (LoginFailReason::Limited, "limited"),
            ]);
            (
                Event::AdminLoginFailed {
                    reason,
                    scope: (reason == LoginFailReason::Limited).then_some(scope.0),
                    admin_account: None,
                    peer_ip,
                },
                "vnc_relay.admin.logins",
                labels(&[("result", text)]),
            )
        }
        3 => (
            Event::AdminLoginLimited {
                scope: scope.0,
                lockout_secs: 60,
                admin_account: None,
                peer_ip,
            },
            "vnc_relay.admin.lockouts",
            labels(&[("scope", scope.1)]),
        ),
        4 => (
            Event::ConfigEdited {
                admin_account,
                peer_ip,
                config_keys: vec!["limits.waiting".to_owned()],
                revision: "r".to_owned(),
            },
            "vnc_relay.config.edits",
            labels(&[("result", "edited")]),
        ),
        5 => {
            let reason = rng.pick(&["config_conflict", "config_invalid"]);
            (
                Event::ConfigEditRejected {
                    admin_account,
                    peer_ip,
                    reason: reason.to_owned(),
                    config_keys: None,
                },
                "vnc_relay.config.edits",
                labels(&[("result", "rejected"), ("reason", reason)]),
            )
        }
        6 => {
            let (trigger, text) = rng.pick(&[
                (Trigger::FileWatch, "file_watch"),
                (Trigger::ConfigEdit, "config_edit"),
            ]);
            (
                Event::ReloadApplied {
                    trigger,
                    applied: vec!["limits.waiting".to_owned()],
                },
                "vnc_relay.config.reloads",
                labels(&[("result", "applied"), ("trigger", text)]),
            )
        }
        7 => {
            let reason = rng.pick(&["config_type_mismatch", "config_value_out_of_range"]);
            (
                Event::ReloadRejected {
                    reason: reason.to_owned(),
                    config_key: None,
                    detail: None,
                },
                "vnc_relay.config.reloads",
                labels(&[("result", "rejected"), ("reason", reason)]),
            )
        }
        _ => (
            Event::ReloadRestartRequired {
                config_keys: vec!["metrics.enabled".to_owned()],
            },
            "vnc_relay.config.reloads",
            labels(&[("result", "restart_required")]),
        ),
    }
}

#[test]
fn fv_metrics_management_results_equal_their_events() {
    let cases = if crate::fv::extended() { 3_000 } else { 300 };
    for seed in 0..cases {
        let mut rng = Rng(0x1290_0000 + seed);
        let rig = rig(20, 10, 0);
        let sink = MetricsSink::new(Arc::clone(&rig.metrics), Arc::new(Discard));
        let mut expected: BTreeMap<&str, BTreeMap<Labels, u64>> = BTreeMap::new();
        for step in 0..1 + rng.below(40) {
            let (event, family, key) = admin_event(&mut rng);
            sink.record(&event);
            *expected.entry(family).or_default().entry(key).or_default() += 1;
            let snapshot = rig.service.snapshot();
            for family in ADMIN_FAMILIES {
                assert_eq!(
                    counters(&snapshot, family),
                    expected.get(family).cloned().unwrap_or_default(),
                    "seed {seed} step {step} {family} after {event:?}"
                );
            }
        }
        crate::fv::hit("129");
    }
}

#[derive(Default)]
struct Recorded(Mutex<Vec<Event>>);

impl EventSink for Recorded {
    fn record(&self, event: &Event) {
        self.0.lock().expect("events").push(event.clone());
    }
}

struct Verifier;

impl PasswordVerifyGateway for Verifier {
    fn verify(&self, typed: &str, _hash: &PasswordHash) -> Result<bool, HashError> {
        Ok(typed == "right-password")
    }
}

#[derive(Default)]
struct Tokens(Mutex<u64>);

impl TokenSource for Tokens {
    fn new_token(&self) -> Result<String, RandomError> {
        let mut next = self.0.lock().expect("tokens");
        *next += 1;
        Ok(format!("{:064x}", *next))
    }

    fn same_token(&self, expected: &str, given: &str) -> bool {
        expected == given
    }
}

#[test]
fn fv_metrics_one_login_can_start_both_limits() {
    let hash = PasswordHash::parse(&format!(
        "$argon2id$v=19$m=19456,t=2,p=1${}${}",
        "A".repeat(22),
        "A".repeat(43)
    ))
    .expect("hash form");
    let cases = if crate::fv::extended() { 400 } else { 60 };
    for seed in 0..cases {
        let mut rng = Rng(0x1291_0000 + seed);
        let limit = 1 + rng.below(5) as u32;
        let rig = rig(20, 10, 0);
        let recorded = Arc::new(Recorded::default());
        let auth = AdminAuth::new(
            vec![Account {
                name: account("alice"),
                password_hash: hash.clone(),
            }],
            hash.clone(),
            AdminPorts {
                verifier: Arc::new(Verifier),
                tokens: Arc::new(Tokens::default()),
                clock: Arc::clone(&rig.time) as Arc<dyn Clock>,
                events: Arc::new(MetricsSink::new(
                    Arc::clone(&rig.metrics),
                    Arc::clone(&recorded) as Arc<dyn EventSink>,
                )),
            },
            admin_session::Policy::new(Duration::from_secs(900), Duration::from_secs(3600)),
            login_limit::Policy::new(
                limit,
                limit,
                Duration::from_secs(600),
                Duration::from_secs(600),
            ),
        );
        let succeeded = rng.below(3);
        for _ in 0..succeeded {
            assert!(auth.login("alice", "right-password", peer(9), None).is_ok());
        }
        // The failure that goes over F = `limit` starts both limits
        // (management.md §3.0); that attempt still fails on its credentials.
        let locking = u64::from(limit) + 1;
        let attempts = u64::from(limit) + rng.below(5);
        for attempt in 0..attempts {
            assert!(
                auth.login("alice", "wrong-password", peer(9), None)
                    .is_err()
            );
            let snapshot = rig.service.snapshot();
            let failures = (attempt + 1).min(locking);
            let limited = attempt + 1 - failures;
            let mut logins =
                BTreeMap::from([(labels(&[("result", "invalid_credentials")]), failures)]);
            if succeeded > 0 {
                logins.insert(labels(&[("result", "succeeded")]), succeeded);
            }
            if limited > 0 {
                logins.insert(labels(&[("result", "limited")]), limited);
            }
            assert_eq!(
                counters(&snapshot, "vnc_relay.admin.logins"),
                logins,
                "seed {seed} limit {limit} attempt {attempt}"
            );
            let lockouts = if attempt + 1 >= locking {
                BTreeMap::from([
                    (labels(&[("scope", "account")]), 1),
                    (labels(&[("scope", "source")]), 1),
                ])
            } else {
                BTreeMap::new()
            };
            assert_eq!(
                counters(&snapshot, "vnc_relay.admin.lockouts"),
                lockouts,
                "seed {seed} limit {limit} attempt {attempt}"
            );
        }
        let started = recorded
            .0
            .lock()
            .expect("events")
            .iter()
            .filter(|event| matches!(event, Event::AdminLoginLimited { .. }))
            .count();
        let both = attempts >= locking;
        assert_eq!(started, if both { 2 } else { 0 }, "seed {seed}");
        crate::fv::hit(if both { "129 129/B1" } else { "129" });
    }
}

// ---------------------------------------------------------------- FV-134

/// Bounds of metrics-v1 §1.5 as integer nanoseconds and their `le` text.
const SHORT: [(u64, &str); 14] = [
    (5_000_000, "0.005"),
    (10_000_000, "0.01"),
    (25_000_000, "0.025"),
    (50_000_000, "0.05"),
    (100_000_000, "0.1"),
    (250_000_000, "0.25"),
    (500_000_000, "0.5"),
    (1_000_000_000, "1"),
    (2_500_000_000, "2.5"),
    (5_000_000_000, "5"),
    (10_000_000_000, "10"),
    (30_000_000_000, "30"),
    (60_000_000_000, "60"),
    (120_000_000_000, "120"),
];

const fn secs(seconds: u64) -> u64 {
    seconds * 1_000_000_000
}

const WAITING: [(u64, &str); 13] = [
    (secs(1), "1"),
    (secs(5), "5"),
    (secs(10), "10"),
    (secs(30), "30"),
    (secs(60), "60"),
    (secs(300), "300"),
    (secs(600), "600"),
    (secs(1800), "1800"),
    (secs(3600), "3600"),
    (secs(7200), "7200"),
    (secs(21600), "21600"),
    (secs(43200), "43200"),
    (secs(86400), "86400"),
];

const SESSION: [(u64, &str); 13] = [
    (secs(1), "1"),
    (secs(10), "10"),
    (secs(60), "60"),
    (secs(300), "300"),
    (secs(600), "600"),
    (secs(1800), "1800"),
    (secs(3600), "3600"),
    (secs(7200), "7200"),
    (secs(14400), "14400"),
    (secs(28800), "28800"),
    (secs(86400), "86400"),
    (secs(259_200), "259200"),
    (secs(604_800), "604800"),
];

/// A value on a bound, next to one, beyond the last, or anywhere. The result
/// is in nanoseconds and a multiple of `unit`.
fn sample(rng: &mut Rng, bounds: &[(u64, &str)], unit: u64) -> u64 {
    let bound = rng.pick(bounds).0;
    let last = bounds[bounds.len() - 1].0;
    match rng.below(6) {
        0 | 1 => bound,
        2 => bound - unit,
        3 => bound + unit,
        4 => last + unit * (1 + rng.below(1000)),
        _ => rng.below(2 * last / unit) * unit,
    }
}

fn session_closed(mode: Mode, duration_ms: u64) -> Event {
    Event::SessionClosed {
        session_id: Id::from_block([1; 16]),
        mode,
        viewer_transport: Transport::Tcp,
        started_at: SystemTime::UNIX_EPOCH,
        duration_ms,
        bytes_viewer_to_target: 0,
        bytes_target_to_viewer: 0,
        close_cause: CloseCause::PeerEof,
        side: None,
        error_kind: None,
        relay_id_ref: None,
        admin_account: None,
    }
}

fn session_started(waited_ms: Option<u64>) -> Event {
    Event::SessionStarted {
        session_id: Id::from_block([1; 16]),
        mode: Mode::Mode2,
        viewer_transport: Transport::Tcp,
        server_transport: Some(Transport::Tcp),
        viewer_conn_id: ConnId::next(),
        viewer_peer_ip: peer(1),
        viewer_forwarded_ip: None,
        server_conn_id: None,
        server_peer_ip: None,
        server_forwarded_ip: None,
        relay_id_ref: None,
        waited_ms,
        target_ip: None,
        target_port: None,
        target_host: None,
    }
}

type SeriesKey = (&'static str, Labels);

struct Series {
    bounds: &'static [(u64, &'static str)],
    values: Vec<u64>,
}

fn record_sample(
    rng: &mut Rng,
    rig: &Rig,
    sink: &MetricsSink,
) -> (SeriesKey, &'static [(u64, &'static str)], u64) {
    const MS: u64 = 1_000_000;
    match rng.below(4) {
        0 => {
            let value = sample(rng, &SHORT, 1);
            let (kind, listener) = rng.pick(&[
                (ListenerKind::TcpViewer, "tcp_viewer"),
                (ListenerKind::Wss, "wss"),
            ]);
            rig.metrics
                .record_handshake(kind, Mode::Mode2, Duration::from_nanos(value));
            (
                (
                    "vnc_relay.handshake.duration",
                    labels(&[("listener", listener), ("mode", "mode2")]),
                ),
                &SHORT,
                value,
            )
        }
        1 => {
            let value = sample(rng, &SHORT, 1);
            let (result, text) = rng.pick(&[
                (Ok(()), "connected"),
                (Err(TargetFailureReason::ResolveFailed), "resolve_failed"),
                (Err(TargetFailureReason::ConnectRefused), "connect_refused"),
                (Err(TargetFailureReason::ConnectTimeout), "connect_timeout"),
                (Err(TargetFailureReason::ConnectError), "connect_error"),
            ]);
            rig.metrics
                .record_target_connect(result, Duration::from_nanos(value));
            (
                (
                    "vnc_relay.target_connect.duration",
                    labels(&[("result", text)]),
                ),
                &SHORT,
                value,
            )
        }
        2 => {
            let value = sample(rng, &WAITING, MS);
            let result = rng.pick(&["matched", "expired", "removed"]);
            let waited_ms = value / MS;
            sink.record(&match result {
                "matched" => session_started(Some(waited_ms)),
                "expired" => Event::WaitingExpired {
                    conn_id: ConnId::next(),
                    role: Role::Server,
                    relay_id_ref: RelayIdRef::from_hash_prefix([2; 8]),
                    waited_ms,
                },
                _ => Event::WaitingRemoved {
                    conn_id: ConnId::next(),
                    role: Role::Viewer,
                    relay_id_ref: RelayIdRef::from_hash_prefix([2; 8]),
                    waited_ms,
                    reason: WaitingRemovalReason::PeerEof,
                },
            });
            (
                ("vnc_relay.waiting.duration", labels(&[("result", result)])),
                &WAITING,
                value,
            )
        }
        _ => {
            let value = sample(rng, &SESSION, MS);
            let (mode, text) = rng.pick(&[(Mode::Mode1, "mode1"), (Mode::Mode2, "mode2")]);
            sink.record(&session_closed(mode, value / MS));
            (
                ("vnc_relay.session.duration", labels(&[("mode", text)])),
                &SESSION,
                value,
            )
        }
    }
}

/// The samples of one text line prefix, as the value after the last space.
fn line_value<'a>(text: &'a str, series: &str) -> &'a str {
    let mut matches = text.lines().filter_map(|line| {
        line.strip_prefix(series)
            .and_then(|rest| rest.strip_prefix(' '))
    });
    let value = matches
        .next()
        .unwrap_or_else(|| panic!("no line {series} in\n{text}"));
    assert!(matches.next().is_none(), "duplicate line {series}");
    value
}

#[test]
fn fv_metrics_histograms_put_each_value_in_one_bucket() {
    let cases = if crate::fv::extended() { 2_000 } else { 200 };
    for seed in 0..cases {
        let mut rng = Rng(0x1340_0000 + seed);
        let rig = rig(20, 10, 0);
        let sink = MetricsSink::new(Arc::clone(&rig.metrics), Arc::new(Discard));
        let mut model: BTreeMap<SeriesKey, Series> = BTreeMap::new();
        for _ in 0..1 + rng.below(40) {
            let (key, bounds, value) = record_sample(&mut rng, &rig, &sink);
            model
                .entry(key)
                .or_insert_with(|| Series {
                    bounds,
                    values: Vec::new(),
                })
                .values
                .push(value);
        }
        let (snapshot, history) = observe(&rig.service, Window::Hour, None);
        let text = crate::metrics_text::encode(&snapshot);
        let json = metrics_json(&snapshot, Window::Hour, &history);
        let histogram_series: usize = snapshot
            .families
            .iter()
            .flat_map(|family| &family.points)
            .filter(|point| matches!(point.value, PointValue::Histogram { .. }))
            .count();
        assert_eq!(histogram_series, model.len(), "seed {seed}");
        let mut boundary = false;
        for ((name, key), series) in &model {
            let count = series.values.len() as u64;
            let sum = series.values.iter().sum::<u64>() as f64 / 1e9;
            let expected: Vec<u64> = (0..=series.bounds.len())
                .map(|bucket| {
                    series
                        .values
                        .iter()
                        .filter(|value| {
                            series
                                .bounds
                                .iter()
                                .position(|(bound, _)| **value <= *bound)
                                .unwrap_or(series.bounds.len())
                                == bucket
                        })
                        .count() as u64
                })
                .collect();
            assert_eq!(expected.iter().sum::<u64>(), count);
            boundary |= series
                .values
                .iter()
                .any(|value| series.bounds.iter().any(|(bound, _)| bound == value))
                && series
                    .values
                    .iter()
                    .any(|value| *value > series.bounds[series.bounds.len() - 1].0);

            // JSON: per-bucket counts.
            let family = json["metrics"]
                .as_array()
                .expect("metrics")
                .iter()
                .find(|family| family["name"] == *name)
                .expect("family");
            let bounds: Vec<f64> = family["bounds"]
                .as_array()
                .expect("bounds")
                .iter()
                .map(|bound| bound.as_f64().expect("bound"))
                .collect();
            let literal: Vec<f64> = series
                .bounds
                .iter()
                .map(|(_, le)| le.parse().expect("literal"))
                .collect();
            assert_eq!(bounds, literal, "{name}");
            let attributes: serde_json::Map<String, Value> = key
                .iter()
                .map(|(key, value)| (key.clone(), Value::from(value.as_str())))
                .collect();
            let point = family["points"]
                .as_array()
                .expect("points")
                .iter()
                .find(|point| point["attributes"] == Value::Object(attributes.clone()))
                .unwrap_or_else(|| panic!("seed {seed}: no point {name} {key:?}"));
            assert_eq!(point["count"].as_u64(), Some(count), "seed {seed} {name}");
            assert_eq!(
                point["bucket_counts"],
                Value::from(expected.clone()),
                "seed {seed} {name} {:?}",
                series.values
            );
            let json_sum = point["sum"].as_f64().expect("sum");
            assert!(
                (json_sum - sum).abs() <= 1e-9 * sum.max(1.0),
                "seed {seed} {name}: {json_sum} != {sum}"
            );

            // Text: cumulative buckets ending in `+Inf` = `_count`.
            let prom = format!("{}_seconds", name.replace('.', "_"));
            let block = key
                .iter()
                .map(|(key, value)| format!("{key}=\"{value}\""))
                .collect::<Vec<_>>()
                .join(",");
            let mut cumulative = 0;
            for (index, (_, le)) in series.bounds.iter().enumerate() {
                cumulative += expected[index];
                assert_eq!(
                    line_value(&text, &format!("{prom}_bucket{{{block},le=\"{le}\"}}")),
                    cumulative.to_string(),
                    "seed {seed} {prom} le={le}"
                );
            }
            assert_eq!(
                line_value(&text, &format!("{prom}_bucket{{{block},le=\"+Inf\"}}")),
                count.to_string()
            );
            assert_eq!(
                line_value(&text, &format!("{prom}_count{{{block}}}")),
                count.to_string()
            );
            let text_sum: f64 = line_value(&text, &format!("{prom}_sum{{{block}}}"))
                .parse()
                .expect("sum");
            assert!((text_sum - sum).abs() <= 1e-9 * sum.max(1.0));
        }
        crate::fv::hit(if boundary { "134 134/B1" } else { "134" });
    }
}

// ---------------------------------------------------------------- FV-137

#[test]
fn fv_metrics_unreadable_process_value_never_becomes_zero() {
    let cases = if crate::fv::extended() { 2_000 } else { 200 };
    for seed in 0..cases {
        let mut rng = Rng(0x1370_0000 + seed);
        let rig = rig(20, 10, 0);
        let mut expected = Vec::new();
        let mut recovered = false;
        let mut only_memory_failed = false;
        let mut io = 0;
        for step in 0..1 + rng.below(20) {
            // 0 is a real reading and must stay distinct from "unreadable".
            let cpu = (rng.below(3) != 0).then(|| CpuTimes {
                user: Duration::from_millis(rng.below(3) * 500),
                system: Duration::from_millis(rng.below(3) * 250),
            });
            let memory = (rng.below(3) != 0).then(|| rng.below(3) * 4096);
            let memory_virtual = (rng.below(3) != 0).then(|| rng.below(3) * 8192);
            let threads = (rng.below(3) != 0).then(|| rng.below(5));
            let handles = (rng.below(3) != 0).then(|| rng.below(5));
            let open = if rng.below(2) == 0 {
                OpenCount::Handles(handles)
            } else {
                OpenCount::FileDescriptors(handles)
            };
            *rig.process.0.lock().expect("process") = ProcessStats {
                cpu,
                memory_usage: memory,
                memory_virtual,
                threads,
                open,
            };
            let added = rng.below(2) * 7;
            rig.metrics.add_io(Direction::ViewerToTarget, added);
            io += added;

            let snapshot = rig.service.snapshot();
            let open_name = match open {
                OpenCount::Handles(_) => "process.windows.handle.count",
                _ => "process.unix.file_descriptor.count",
            };
            for (name, readable) in [
                ("process.cpu.time", cpu.is_some()),
                ("process.memory.usage", memory.is_some()),
                ("process.memory.virtual", memory_virtual.is_some()),
                ("process.thread.count", threads.is_some()),
                (open_name, handles.is_some()),
            ] {
                let family = snapshot
                    .families
                    .iter()
                    .find(|family| family.name == name)
                    .expect("process family");
                assert_eq!(family.available, readable, "seed {seed} step {step} {name}");
                assert_eq!(
                    family.points.is_empty(),
                    !readable,
                    "seed {seed} step {step} {name}"
                );
            }

            rig.service.sample_history();
            let cpu_value = cpu.map(|cpu| {
                Number::Float((cpu.user.as_millis() + cpu.system.as_millis()) as f64 / 1000.0)
            });
            expected.push([
                Some(Number::Int(0)),
                Some(Number::Int(0)),
                Some(Number::Int(0)),
                Some(Number::Int(0)),
                Some(Number::Int(0)),
                Some(Number::Int(io)),
                Some(Number::Int(0)),
                cpu_value,
                memory.map(Number::Int),
            ]);
            recovered |= only_memory_failed && memory.is_some() && cpu.is_some();
            only_memory_failed = memory.is_none() && cpu.is_some();
        }
        let (snapshot, history) = observe(&rig.service, Window::Hour, None);
        let actual: Vec<_> = history.points.iter().map(|point| point.values).collect();
        assert_eq!(actual, expected, "seed {seed}");
        let json = metrics_json(&snapshot, Window::Hour, &history);
        for (point, values) in json["history"]["points"]
            .as_array()
            .expect("points")
            .iter()
            .zip(&expected)
        {
            assert_eq!(
                point["values"]["process_cpu_time"].is_null(),
                values[7].is_none()
            );
            assert_eq!(
                point["values"]["process_memory_usage"].is_null(),
                values[8].is_none()
            );
        }
        crate::fv::hit(if recovered { "137 137/B1" } else { "137" });
    }
}

// ---------------------------------------------------------------- FV-140/141/142

/// Every point ever pushed: its time and values. The index is the one-hour
/// `seq`; the 24-hour history is the multiples of six.
type Pushed = Vec<(SystemTime, [Option<Number>; 9])>;

fn check_window(history: &History, pushed: &Pushed, window: Window, after: Option<u64>, seed: u64) {
    let (stride, capacity) = match window {
        Window::Hour => (1, 360),
        Window::Day => (6, 1440),
    };
    let total = pushed.len().div_ceil(stride) as u64;
    let oldest = total.saturating_sub(capacity);
    let first = match after {
        None => oldest,
        Some(after) => after.saturating_add(1).clamp(oldest, total),
    };
    let view = history.after(window, after);
    let n = pushed.len();
    assert_eq!(
        view.latest_seq,
        total.checked_sub(1),
        "seed {seed} {window:?} after {n} pushes"
    );
    assert_eq!(
        view.points.len() as u64,
        total - first,
        "seed {seed} {window:?} cursor {after:?} after {n} pushes"
    );
    for (point, seq) in view.points.iter().zip(first..total) {
        let (at, values) = pushed[seq as usize * stride];
        assert_eq!(
            (point.seq, point.at, point.values),
            (seq, at, values),
            "seed {seed} {window:?} after {n} pushes"
        );
    }
    let mut hits = String::from("140 141 142");
    // Both windows overflowed and the last pushed point is on the stride.
    if n > 6 * 1440 && (n - 1) % 6 == 0 {
        hits.push_str(" 140/B1");
    }
    // A full window that has dropped at least its oldest point.
    if oldest > 0 {
        hits.push_str(" 141/B1");
    }
    if total == 0 || after.is_some_and(|after| after >= total - 1) {
        hits.push_str(" 142/B1");
    }
    crate::fv::hit(&hits);
}

fn cursors(rng: &mut Rng, total: u64, capacity: u64) -> [Option<u64>; 8] {
    let latest = total.saturating_sub(1);
    let oldest = total.saturating_sub(capacity);
    [
        None,
        Some(0),
        Some(oldest.saturating_sub(1)),
        Some(oldest + rng.below(total - oldest + 1)),
        Some(latest.saturating_sub(1)),
        Some(latest),
        Some(total + rng.below(3)),
        Some(u64::MAX),
    ]
}

#[test]
fn fv_metrics_history_windows_keep_the_newest_points() {
    // Lengths around: empty, the first stride, the one-hour capacity, and
    // the 24-hour capacity (1440 × 6 one-hour points).
    let mut lengths = vec![0, 13, 372, 8_665];
    if crate::fv::extended() {
        lengths.extend([1, 5_000, 9_001, 20_000]);
    }
    for (seed, &length) in lengths.iter().enumerate() {
        let seed = seed as u64;
        let mut rng = Rng(0x1400_0000 + seed);
        let mut history = History::new();
        let mut pushed: Pushed = Vec::new();
        let mut at = SystemTime::UNIX_EPOCH;
        loop {
            let n = pushed.len() as u64;
            // Every step near a boundary, otherwise a random sample.
            let near = [0, 7, 360, 6 * 1440]
                .iter()
                .any(|edge| n >= *edge && n <= edge + 8)
                || n == length;
            if near || rng.below(400) == 0 {
                for (window, capacity, stride) in [(Window::Hour, 360, 1), (Window::Day, 1440, 6)] {
                    let total = n.div_ceil(stride);
                    for after in cursors(&mut rng, total, capacity) {
                        check_window(&history, &pushed, window, after, seed);
                    }
                }
            }
            if n == length {
                break;
            }
            at += Duration::from_millis(9_000 + rng.below(3_000));
            let values = std::array::from_fn(|key| match rng.below(4) {
                0 => None,
                1 => Some(Number::Float((n + key as u64) as f64 / 4.0)),
                _ => Some(Number::Int(n * 10 + key as u64)),
            });
            history.push(at, values);
            pushed.push((at, values));
        }
    }
}

// ---------------------------------------------------------------- FV-382/383

/// Prometheus name and `# TYPE` of metrics-v1 §1.6 in output order, without
/// the two platform-specific rows.
const TABLE: [(&str, &str); 31] = [
    ("target_info", "gauge"),
    ("vnc_relay_connection_accepted_total", "counter"),
    ("vnc_relay_connection_rejected_total", "counter"),
    ("vnc_relay_connection_aborted_total", "counter"),
    ("vnc_relay_connection_in_progress", "gauge"),
    ("vnc_relay_relay_connection_usage", "gauge"),
    ("vnc_relay_relay_connection_limit", "gauge"),
    ("vnc_relay_admin_connection_usage", "gauge"),
    ("vnc_relay_admin_connection_limit", "gauge"),
    ("vnc_relay_handshake_duration_seconds", "histogram"),
    ("vnc_relay_waiting_count", "gauge"),
    ("vnc_relay_waiting_duration_seconds", "histogram"),
    ("vnc_relay_session_count", "gauge"),
    ("vnc_relay_session_started_total", "counter"),
    ("vnc_relay_session_closed_total", "counter"),
    ("vnc_relay_session_duration_seconds", "histogram"),
    ("vnc_relay_session_io_bytes_total", "counter"),
    ("vnc_relay_target_connect_duration_seconds", "histogram"),
    ("vnc_relay_ticket_accepted_total", "counter"),
    ("vnc_relay_websocket_ping_timeouts_total", "counter"),
    ("vnc_relay_admin_logins_total", "counter"),
    ("vnc_relay_admin_lockouts_total", "counter"),
    ("vnc_relay_admin_terminations_total", "counter"),
    ("vnc_relay_admin_session_count", "gauge"),
    ("vnc_relay_config_reloads_total", "counter"),
    ("vnc_relay_config_edits_total", "counter"),
    ("process_uptime_seconds", "gauge"),
    ("process_cpu_time_seconds_total", "counter"),
    ("process_memory_usage_bytes", "gauge"),
    ("process_memory_virtual_bytes", "gauge"),
    ("process_thread_count", "gauge"),
];

/// Milliseconds and the shortest decimal text of the same seconds.
const SECONDS: [(u64, &str); 6] = [
    (0, "0"),
    (1, "0.001"),
    (250, "0.25"),
    (1_500, "1.5"),
    (60_000, "60"),
    (123_456, "123.456"),
];

/// `(name, type, sample lines)` per family block. Asserts the line grammar.
fn blocks(text: &str) -> Vec<(String, String, Vec<String>)> {
    assert!(text.ends_with('\n') && !text.contains('\r'));
    let mut result: Vec<(String, String, Vec<String>)> = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if let Some(rest) = line.strip_prefix("# HELP ") {
            let (name, help) = rest.split_once(' ').expect("HELP text");
            assert!(!help.trim().is_empty(), "empty HELP for {name}");
            let kind = lines
                .next()
                .and_then(|line| line.strip_prefix(&format!("# TYPE {name} ")))
                .unwrap_or_else(|| panic!("TYPE does not follow HELP of {name}"));
            result.push((name.to_owned(), kind.to_owned(), Vec::new()));
        } else {
            assert!(!line.is_empty() && !line.starts_with('#'), "line {line:?}");
            result
                .last_mut()
                .expect("sample before HELP")
                .2
                .push(line.to_owned());
        }
    }
    result
}

#[test]
fn fv_metrics_text_has_contract_families_initial_series_and_no_unread_sample() {
    let cases = if crate::fv::extended() { 1_500 } else { 150 };
    for seed in 0..cases {
        let mut rng = Rng(0x3820_0000 + seed);
        let relay_limit = 2 + rng.below(500) as u32;
        let admin_limit = 1 + rng.below(500) as u32;
        let admins = rng.below(4) as usize;
        let rig = rig(relay_limit, admin_limit, admins);
        let held = rng.below(u64::from(relay_limit).min(3)) as u32;
        let _relay: Vec<_> = (0..held)
            .map(|_| rig.relay_budget.try_acquire(relay_limit).expect("L"))
            .collect();
        let admin_held = rng.below(u64::from(admin_limit).min(3)) as u32;
        let _admin: Vec<_> = (0..admin_held)
            .map(|_| rig.admin_budget.try_acquire(admin_limit).expect("Lm"))
            .collect();

        // Current relay counts; half of the cases stay at the initial zero.
        let mut counts = Counts::default();
        let mut waiting: BTreeMap<(&str, &str), u64> = BTreeMap::new();
        let mut sessions: BTreeMap<(&str, &str, &str), u64> = BTreeMap::new();
        if rng.below(2) == 0 {
            counts.handshaking = rng.below(4) as usize;
            counts.target_connecting = rng.below(4) as usize;
            let transports = [
                (Transport::Tcp, "tcp"),
                (Transport::Ws, "ws"),
                (Transport::Wss, "wss"),
            ];
            for _ in 0..rng.below(6) {
                let (role, role_text) =
                    rng.pick(&[(Role::Viewer, "viewer"), (Role::Server, "server")]);
                let (transport, text) = rng.pick(&transports);
                counts.add_waiting(role, transport);
                *waiting.entry((role_text, text)).or_default() += 1;
            }
            for _ in 0..rng.below(6) {
                let (mode, mode_text) = rng.pick(&[(Mode::Mode1, "mode1"), (Mode::Mode2, "mode2")]);
                let (viewer, viewer_text) = rng.pick(&transports);
                let (target, target_text) = if mode == Mode::Mode1 {
                    (Transport::Tcp, "tcp")
                } else {
                    rng.pick(&transports)
                };
                counts.add_session(mode, viewer, target);
                *sessions
                    .entry((mode_text, viewer_text, target_text))
                    .or_default() += 1;
            }
        }
        *rig.relay.0.lock().expect("counts") = counts;

        let uptime = rng.pick(&SECONDS);
        rig.time.advance(Duration::from_millis(uptime.0));
        let user = rng.pick(&SECONDS);
        let system = rng.pick(&SECONDS);
        let cpu = (rng.below(3) != 0).then(|| CpuTimes {
            user: Duration::from_millis(user.0),
            system: Duration::from_millis(system.0),
        });
        let memory = (rng.below(3) != 0).then(|| rng.next() >> 20);
        let memory_virtual = (rng.below(3) != 0).then(|| rng.next() >> 20);
        let threads = (rng.below(3) != 0).then(|| rng.below(100));
        let open = (rng.below(3) != 0).then(|| rng.below(1000));
        let windows = rng.below(2) == 0;
        *rig.process.0.lock().expect("process") = ProcessStats {
            cpu,
            memory_usage: memory,
            memory_virtual,
            threads,
            open: if windows {
                OpenCount::Handles(open)
            } else {
                OpenCount::FileDescriptors(open)
            },
        };

        let mut samples: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        samples.insert(
            "target_info",
            vec!["target_info{service_name=\"vnc-relay\",service_version=\"9.8.7\"} 1".into()],
        );
        samples.insert(
            "vnc_relay_connection_in_progress",
            vec![
                format!(
                    "vnc_relay_connection_in_progress{{stage=\"initial_exchange\"}} {}",
                    counts.handshaking
                ),
                format!(
                    "vnc_relay_connection_in_progress{{stage=\"target_connect\"}} {}",
                    counts.target_connecting
                ),
            ],
        );
        for (name, value) in [
            ("vnc_relay_relay_connection_usage", u64::from(held)),
            ("vnc_relay_relay_connection_limit", u64::from(relay_limit)),
            ("vnc_relay_admin_connection_usage", u64::from(admin_held)),
            ("vnc_relay_admin_connection_limit", u64::from(admin_limit)),
            ("vnc_relay_admin_session_count", admins as u64),
        ] {
            samples.insert(name, vec![format!("{name} {value}")]);
        }
        let mut lines = Vec::new();
        for role in ["server", "viewer"] {
            for transport in ["tcp", "ws", "wss"] {
                lines.push(format!(
                    "vnc_relay_waiting_count{{role=\"{role}\",transport=\"{transport}\"}} {}",
                    waiting.get(&(role, transport)).copied().unwrap_or(0)
                ));
            }
        }
        samples.insert("vnc_relay_waiting_count", lines);
        let mut lines = Vec::new();
        for mode in ["mode1", "mode2"] {
            for viewer in ["tcp", "ws", "wss"] {
                let targets: &[&str] = if mode == "mode1" {
                    &["tcp"]
                } else {
                    &["tcp", "ws", "wss"]
                };
                for target in targets {
                    lines.push(format!(
                        "vnc_relay_session_count{{mode=\"{mode}\",viewer_transport=\"{viewer}\",target_transport=\"{target}\"}} {}",
                        sessions.get(&(mode, viewer, target)).copied().unwrap_or(0)
                    ));
                }
            }
        }
        samples.insert("vnc_relay_session_count", lines);
        samples.insert(
            "process_uptime_seconds",
            vec![format!("process_uptime_seconds {}", uptime.1)],
        );
        if cpu.is_some() {
            samples.insert(
                "process_cpu_time_seconds_total",
                vec![
                    format!(
                        "process_cpu_time_seconds_total{{cpu_mode=\"system\"}} {}",
                        system.1
                    ),
                    format!(
                        "process_cpu_time_seconds_total{{cpu_mode=\"user\"}} {}",
                        user.1
                    ),
                ],
            );
        }
        let platform = if windows {
            "process_windows_handle_count"
        } else {
            "process_unix_file_descriptor_count"
        };
        for (name, value) in [
            ("process_memory_usage_bytes", memory),
            ("process_memory_virtual_bytes", memory_virtual),
            ("process_thread_count", threads),
            (platform, open),
        ] {
            if let Some(value) = value {
                samples.insert(name, vec![format!("{name} {value}")]);
            }
        }

        let text = crate::metrics_text::encode(&rig.service.snapshot());
        let expected: Vec<(String, String, Vec<String>)> = TABLE
            .iter()
            .copied()
            .chain([(platform, "gauge")])
            .map(|(name, kind)| {
                (
                    name.to_owned(),
                    kind.to_owned(),
                    samples.remove(name).unwrap_or_default(),
                )
            })
            .collect();
        assert!(samples.is_empty(), "seed {seed}: model names {samples:?}");
        assert_eq!(blocks(&text), expected, "seed {seed}\n{text}");
        crate::fv::hit("382");
    }
}

/// The attribute values of metrics-v1 §1.4 that the generated activity can
/// use, by label name.
fn allowed(label: &str) -> &'static [&'static str] {
    match label {
        "listener" => &[
            "tcp_viewer",
            "tcp_server",
            "ws",
            "wss",
            "management",
            "status",
        ],
        "stage" => &[
            "accept",
            "initial_exchange",
            "tls",
            "upgrade",
            "register",
            "target_connect",
        ],
        "reason" => &[
            "origin_not_allowed",
            "ip_denied",
            "target_not_allowed",
            "waiting_full",
            "ticket_relay_mismatch",
            "peer_eof",
            "config_conflict",
            "config_type_mismatch",
        ],
        "mode" => &["mode1", "mode2"],
        "role" => &["viewer", "server"],
        "transport" | "viewer_transport" | "target_transport" => &["tcp", "ws", "wss"],
        "close_cause" => &["admin_terminated", "peer_eof"],
        "direction" => &["viewer_to_target", "target_to_viewer"],
        "result" => &[
            "matched",
            "expired",
            "removed",
            "connected",
            "connect_refused",
            "succeeded",
            "invalid_credentials",
            "limited",
            "terminated",
            "applied",
            "rejected",
            "restart_required",
            "edited",
        ],
        "scope" => &["account", "source"],
        "trigger" => &["file_watch", "config_edit"],
        "cpu_mode" | "cpu.mode" => &["user", "system"],
        "service_name" => &["vnc-relay"],
        "service_version" => &["9.8.7"],
        _ => &[],
    }
}

/// Events whose free fields all carry `secret`, plus the private values the
/// log writes for them.
fn private_events(rng: &mut Rng, secret: &str) -> Vec<Event> {
    let relay_id_ref = RelayIdRef::from_hash_prefix(rng.next().to_be_bytes());
    let admin = account(secret);
    let peer_ip = peer(77);
    let entry_point = rng.pick(&[
        EntryPoint::TcpViewer,
        EntryPoint::WsViewer,
        EntryPoint::WssServer,
    ]);
    let conn_id = ConnId::next();
    let host = format!("{secret}.internal");
    let all = [
        Event::ConnectionAccepted {
            conn_id,
            listener: ListenerKind::Wss,
            peer_ip,
        },
        Event::UpgradeRejected {
            listener: "wss",
            role: Some(Role::Viewer),
            conn_id,
            reason: RejectReason::OriginNotAllowed,
            peer_ip,
            forwarded_ip: Some(peer(78)),
            origin: Some(format!("https://{secret}.example")),
            ticket_jti: Some(format!("{secret}-jti")),
        },
        Event::TicketRelayMismatch {
            conn_id,
            entry_point,
            peer_ip,
            forwarded_ip: None,
            mode: Mode::Mode2,
            relay_id_ref: Some(relay_id_ref.clone()),
            ticket_jti: format!("{secret}-jti"),
        },
        Event::TicketAccepted {
            conn_id,
            listener: ListenerKind::Ws,
            role: Role::Server,
            peer_ip,
            forwarded_ip: None,
            ticket_jti: format!("{secret}-jti"),
            ticket_sub: Some(format!("{secret}-sub")),
            session_expires_at: None,
        },
        Event::TargetRejected {
            conn_id,
            entry_point,
            peer_ip,
            forwarded_ip: None,
            reason: RejectReason::TargetNotAllowed,
            target_host: host.clone(),
            target_port: 5999,
            target_ip: Some(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 23))),
        },
        Event::RegistrationRejected {
            conn_id,
            entry_point,
            peer_ip,
            forwarded_ip: None,
            reason: RejectReason::WaitingFull { limit: 2 },
            relay_id_ref: Some(relay_id_ref.clone()),
        },
        Event::ConnectionAborted {
            conn_id,
            listener: ListenerKind::TcpServer,
            role: None,
            stage: vnc_relay_application::events::Stage::InitialExchange,
            reason: vnc_relay_application::events::AbortReason::PeerEof,
            peer_ip,
            forwarded_ip: None,
            elapsed_ms: 3,
        },
        Event::WaitingExpired {
            conn_id,
            role: Role::Server,
            relay_id_ref: relay_id_ref.clone(),
            waited_ms: 5,
        },
        Event::SessionStarted {
            session_id: Id::from_block([0xab; 16]),
            mode: Mode::Mode1,
            viewer_transport: Transport::Ws,
            server_transport: None,
            viewer_conn_id: conn_id,
            viewer_peer_ip: peer_ip,
            viewer_forwarded_ip: Some(peer(78)),
            server_conn_id: None,
            server_peer_ip: None,
            server_forwarded_ip: None,
            relay_id_ref: None,
            waited_ms: None,
            target_ip: Some(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 23))),
            target_port: Some(5999),
            target_host: Some(host.clone()),
        },
        Event::SessionClosed {
            session_id: Id::from_block([0xab; 16]),
            mode: Mode::Mode2,
            viewer_transport: Transport::Ws,
            started_at: SystemTime::UNIX_EPOCH,
            duration_ms: 12,
            bytes_viewer_to_target: 1,
            bytes_target_to_viewer: 2,
            close_cause: CloseCause::AdminTerminated,
            side: None,
            error_kind: None,
            relay_id_ref: Some(relay_id_ref),
            admin_account: Some(admin.clone()),
        },
        Event::AdminTerminate {
            admin_account: admin.clone(),
            peer_ip,
            session_id: Some(Id::from_block([0xab; 16])),
            result: AdminTerminateOutcome::Terminated,
        },
        Event::AdminLoginFailed {
            reason: LoginFailReason::Limited,
            scope: Some(LimitScope::Account),
            admin_account: Some(admin.clone()),
            peer_ip,
        },
        Event::AdminLoginLimited {
            scope: LimitScope::Account,
            lockout_secs: 60,
            admin_account: Some(admin.clone()),
            peer_ip,
        },
        Event::ConfigEdited {
            admin_account: admin.clone(),
            peer_ip,
            config_keys: vec![format!("{secret}.key")],
            revision: format!("{secret}-revision"),
        },
        Event::ConfigEditRejected {
            admin_account: admin,
            peer_ip,
            reason: "config_conflict".to_owned(),
            config_keys: Some(vec![format!("{secret}.key")]),
        },
        Event::ReloadApplied {
            trigger: Trigger::FileWatch,
            applied: vec![format!("{secret}.key")],
        },
        Event::ReloadRejected {
            reason: "config_type_mismatch".to_owned(),
            config_key: Some(format!("{secret}.key")),
            detail: Some(format!("C:/{secret}/accounts.toml")),
        },
        Event::ReloadRestartRequired {
            config_keys: vec![format!("{secret}.key")],
        },
    ];
    let mut events = Vec::new();
    for _ in 0..1 + rng.below(40) {
        events.push(all[rng.below(all.len() as u64) as usize].clone());
    }
    events
}

#[test]
fn fv_metrics_labels_are_contract_values_and_never_private() {
    let cases = if crate::fv::extended() { 1_500 } else { 150 };
    for seed in 0..cases {
        let mut rng = Rng(0x3830_0000 + seed);
        let secret = format!("zq{:012x}", rng.next() >> 16);
        let rig = rig(20, 10, 1);
        let sink = MetricsSink::new(Arc::clone(&rig.metrics), Arc::new(Discard));
        let events = private_events(&mut rng, &secret);
        // What the operations log writes for these events and metrics must not.
        let mut private = BTreeSet::from([
            secret.clone(),
            "203.0.113.77".to_owned(),
            "203.0.113.78".to_owned(),
            "198.51.100.23".to_owned(),
        ]);
        for event in &events {
            sink.record(event);
            let line: Value =
                serde_json::from_str(&crate::ops_log::format_line(event, SystemTime::UNIX_EPOCH))
                    .expect("log line");
            for field in ["relay_id_ref", "session_id", "conn_id"] {
                if let Some(value) = line[field].as_str() {
                    private.insert(value.to_owned());
                }
            }
        }
        rig.metrics.record_ping_timeout(ListenerKind::Ws);
        rig.metrics.add_io(Direction::TargetToViewer, 1);
        *rig.process.0.lock().expect("process") = ProcessStats {
            cpu: Some(CpuTimes {
                user: Duration::from_secs(1),
                system: Duration::from_secs(1),
            }),
            ..UNREAD
        };
        rig.service.sample_history();
        let (snapshot, history) = observe(&rig.service, Window::Hour, None);
        let text = crate::metrics_text::encode(&snapshot);
        let json = metrics_json(&snapshot, Window::Hour, &history);
        let body = json.to_string();
        for value in &private {
            // Short numeric connection ids also occur as ordinary numbers.
            if value.len() < 8 {
                continue;
            }
            assert!(
                !text.contains(value.as_str()),
                "seed {seed}: text has {value}"
            );
            assert!(
                !body.contains(value.as_str()),
                "seed {seed}: JSON has {value}"
            );
        }
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            let Some((_, rest)) = line.split_once('{') else {
                continue;
            };
            let (block, _) = rest.rsplit_once('}').expect("closed labels");
            for pair in block.split(',') {
                let (label, value) = pair.split_once('=').expect("label");
                let value = value.trim_matches('"');
                if label == "le" {
                    assert!(value == "+Inf" || value.parse::<f64>().is_ok());
                } else {
                    assert!(allowed(label).contains(&value), "seed {seed}: {line}");
                }
            }
        }
        for family in json["metrics"].as_array().expect("metrics") {
            for point in family["points"].as_array().expect("points") {
                for (label, value) in point["attributes"].as_object().expect("attributes") {
                    let value = value.as_str().expect("string attribute");
                    assert!(
                        allowed(label).contains(&value),
                        "seed {seed}: {} {label}={value}",
                        family["name"]
                    );
                }
            }
        }
        let point = &json["history"]["points"][0]["values"];
        let keys: Vec<&String> = point.as_object().expect("values").keys().collect();
        assert_eq!(keys.len(), 9, "seed {seed}: {keys:?}");
        crate::fv::hit("383");
    }
}
