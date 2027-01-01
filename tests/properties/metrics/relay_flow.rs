// attach: crates/app/src/relay.rs::tests
//! FV-131, 132, 133 over the real `RelayService`: session bytes, waiting and
//! session duration samples, and Mode I connect attempts.

use std::collections::BTreeMap;

use super::*;
use crate::metrics::snapshot::{MetricsSnapshot, Number, PointValue};
use crate::metrics::{MetricSources, MetricsService, MetricsSink};
use crate::ports::{AdminSessionSource, OpenCount, ProcessStats, ProcessStatsSource};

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
}

struct NoCounts;

impl RelayStateSource for NoCounts {
    fn snapshot(&self, _clock: &dyn Clock) -> RelaySnapshot {
        unreachable!("metrics read counts only")
    }

    fn counts(&self) -> Counts {
        Counts::default()
    }
}

struct NoAdmins;

impl AdminSessionSource for NoAdmins {
    fn live_sessions(&self) -> usize {
        0
    }
}

struct NoProcess;

impl ProcessStatsSource for NoProcess {
    fn read(&self) -> ProcessStats {
        ProcessStats {
            cpu: None,
            memory_usage: None,
            memory_virtual: None,
            threads: None,
            open: OpenCount::NotSupported,
        }
    }
}

/// A harness whose events go through `MetricsSink` as in the product, and
/// the read side over the same `Metrics`.
fn metered(l: u32, lw: u32, policy: &[&str]) -> (Arc<Harness>, MetricsService) {
    let mut harness = Harness::new(l, lw, 4096, policy);
    let inner = Arc::clone(&harness.events) as Arc<dyn EventSink>;
    let service = &mut Arc::get_mut(&mut harness).expect("unshared").service;
    service.events = Arc::new(MetricsSink::new(Arc::clone(&service.metrics), inner));
    let metrics = Arc::clone(&harness.service.metrics);
    let read = MetricsService::new(
        metrics,
        MetricSources {
            relay: Arc::new(NoCounts),
            relay_budget: ConnectionBudget::new(),
            admin_budget: ConnectionBudget::new(),
            settings: Arc::clone(&harness.settings) as Arc<dyn RuntimeSettingsSource>,
            admin: Arc::new(NoAdmins),
            process: Arc::new(NoProcess),
        },
        Arc::clone(&harness.clock) as Arc<dyn Clock>,
        "test",
    );
    (harness, read)
}

/// `value.value... -> (count, sum in seconds)` of a histogram family.
fn histogram(snapshot: &MetricsSnapshot, name: &str) -> BTreeMap<String, (u64, f64)> {
    let family = snapshot
        .families
        .iter()
        .find(|family| family.name == name)
        .expect("family");
    family
        .points
        .iter()
        .map(|point| {
            let key = point
                .attributes
                .iter()
                .map(|(_, value)| value.to_string())
                .collect::<Vec<_>>()
                .join(".");
            let PointValue::Histogram {
                count,
                sum,
                ref bucket_counts,
            } = point.value
            else {
                panic!("{name}: {point:?}");
            };
            assert_eq!(bucket_counts.iter().sum::<u64>(), count);
            (key, (count, sum))
        })
        .collect()
}

/// Expected samples per attribute value, in milliseconds.
type Model = BTreeMap<String, Vec<u64>>;

fn assert_histogram(snapshot: &MetricsSnapshot, name: &str, model: &Model, context: &str) {
    let actual = histogram(snapshot, name);
    assert_eq!(
        actual.keys().collect::<Vec<_>>(),
        model.keys().collect::<Vec<_>>(),
        "{context}: {name} {actual:?} {model:?}"
    );
    for (key, samples) in model {
        let (count, sum) = actual[key];
        let expected = samples.iter().sum::<u64>() as f64 / 1000.0;
        assert_eq!(count, samples.len() as u64, "{context}: {name} {key} count");
        assert!(
            (sum - expected).abs() < 1e-6,
            "{context}: {name} {key} sum {sum} != {expected}"
        );
    }
}

fn session_io(snapshot: &MetricsSnapshot) -> [u64; 2] {
    let family = snapshot
        .families
        .iter()
        .find(|family| family.name == "vnc_relay.session.io")
        .expect("session.io");
    let mut totals = [0; 2];
    for point in &family.points {
        let PointValue::Number(Number::Int(bytes)) = point.value else {
            panic!("{point:?}");
        };
        let index = match &*point.attributes[0].1 {
            "viewer_to_target" => 0,
            "target_to_viewer" => 1,
            other => panic!("direction {other}"),
        };
        totals[index] = bytes;
    }
    totals
}

struct Open {
    id: u64,
    viewer: DuplexStream,
    server: DuplexStream,
    viewer_task: tokio::task::JoinHandle<Result<(), RelayDispatchError>>,
    server_task: tokio::task::JoinHandle<Result<(), RelayDispatchError>>,
    delivered: [u64; 2],
}

async fn open(harness: &Arc<Harness>, id: u64) -> Open {
    let request = format!("ID:{id}");
    let (prepared, server, _) = harness.prepare(Role::Server, &request, b"").await;
    let server_task = harness.start(prepared);
    settle().await;
    let (prepared, viewer, _) = harness.prepare(Role::Viewer, &request, b"").await;
    let viewer_task = harness.start(prepared);
    settle().await;
    Open {
        id,
        viewer,
        server,
        viewer_task,
        server_task,
        delivered: [0, 0],
    }
}

/// Sends bytes one way and returns how many the other peer read.
async fn transfer(from: &mut DuplexStream, to: &mut DuplexStream, length: usize, byte: u8) -> u64 {
    from.write_all(&vec![byte; length]).await.expect("send");
    let mut received = vec![0; length];
    to.read_exact(&mut received).await.expect("receive");
    assert!(received.iter().all(|value| *value == byte));
    length as u64
}

async fn close(session: Open) -> [u64; 2] {
    let delivered = session.delivered;
    drop(session.viewer);
    drop(session.server);
    session
        .viewer_task
        .await
        .expect("viewer task")
        .expect("session");
    session
        .server_task
        .await
        .expect("server task")
        .expect("handoff");
    delivered
}

#[tokio::test(start_paused = true)]
async fn fv_metrics_session_bytes_are_open_plus_closed_deliveries() {
    let cases = if crate::fv::extended() { 300 } else { 40 };
    for seed in 0..cases {
        let mut rng = Rng(0x1310_0000 + seed);
        let (harness, read) = metered(32, 8, &[]);
        let mut sessions: Vec<Open> = Vec::new();
        let mut closed = [0_u64; 2];
        let mut next_id = 1;
        let mut released = Vec::new();
        for step in 0..3 + rng.below(25) {
            match rng.below(6) {
                0 if sessions.len() < 4 => {
                    let id = match released.pop() {
                        Some(id) if rng.below(2) == 0 => id,
                        _ => {
                            next_id += 1;
                            next_id
                        }
                    };
                    sessions.push(open(&harness, id).await);
                }
                1 if !sessions.is_empty() => {
                    let index = rng.below(sessions.len() as u64) as usize;
                    let session = sessions.swap_remove(index);
                    released.push(session.id);
                    let delivered = close(session).await;
                    closed[0] += delivered[0];
                    closed[1] += delivered[1];
                }
                2 if !sessions.is_empty() => {
                    // The Server peer is gone: the Viewer's bytes cannot be
                    // written and must not be counted.
                    let index = rng.below(sessions.len() as u64) as usize;
                    let session = sessions.swap_remove(index);
                    let Open {
                        mut viewer,
                        server,
                        viewer_task,
                        server_task,
                        delivered,
                        ..
                    } = session;
                    drop(server);
                    viewer.write_all(&[7; 100]).await.expect("send");
                    settle().await;
                    drop(viewer);
                    viewer_task.await.expect("viewer task").expect("session");
                    server_task.await.expect("server task").expect("handoff");
                    closed[0] += delivered[0];
                    closed[1] += delivered[1];
                }
                _ if !sessions.is_empty() => {
                    let index = rng.below(sessions.len() as u64) as usize;
                    let session = &mut sessions[index];
                    let length = 1 + rng.below(3_000) as usize;
                    let byte = rng.below(256) as u8;
                    if rng.below(2) == 0 {
                        session.delivered[0] +=
                            transfer(&mut session.viewer, &mut session.server, length, byte).await;
                    } else {
                        session.delivered[1] +=
                            transfer(&mut session.server, &mut session.viewer, length, byte).await;
                    }
                }
                _ => {}
            }
            settle().await;
            let expected = sessions.iter().fold(closed, |total, session| {
                [
                    total[0] + session.delivered[0],
                    total[1] + session.delivered[1],
                ]
            });
            assert_eq!(
                session_io(&read.snapshot()),
                expected,
                "seed {seed} step {step}: {} open",
                sessions.len()
            );
        }
        for session in sessions {
            let delivered = close(session).await;
            closed[0] += delivered[0];
            closed[1] += delivered[1];
        }
        assert_eq!(session_io(&read.snapshot()), closed, "seed {seed} at end");
        crate::fv::hit("131");

        // Keep the random prefix, but force a full open/read/close/reopen trace
        // for one specific ID. A read from a different peer cannot qualify.
        let id = next_id + 1;
        for generation in 0..2 {
            let mut peer = open(&harness, id).await;
            let length = 1 + rng.below(2_000) as usize;
            let byte = rng.below(256) as u8;
            let delivered = if generation == 0 {
                transfer(&mut peer.viewer, &mut peer.server, length, byte).await
            } else {
                transfer(&mut peer.server, &mut peer.viewer, length, byte).await
            };
            peer.delivered[generation] = delivered;
            settle().await;
            let mut total = closed;
            total[generation] += delivered;
            assert_eq!(
                session_io(&read.snapshot()),
                total,
                "seed {seed} open {generation}"
            );
            let delivered = close(peer).await;
            closed[generation] += delivered[generation];
            assert_eq!(
                session_io(&read.snapshot()),
                closed,
                "seed {seed} closed {generation}"
            );
        }
        crate::fv::hit("131 131/B1");
    }
}

#[tokio::test(start_paused = true)]
async fn fv_metrics_each_wait_and_session_end_adds_one_duration_sample() {
    const W_MS: u64 = 5_000;
    let cases = if crate::fv::extended() { 300 } else { 40 };
    for seed in 0..cases {
        let mut rng = Rng(0x1320_0000 + seed);
        let (harness, read) = metered(32, 8, &[]);
        let mut waiting = Model::new();
        let mut sessions = Model::new();
        let mut raced = false;
        let mut matched = false;
        let mut expired = false;
        let mut removed = false;
        let steps = 1 + rng.below(12);
        for step in 0..steps {
            let request = format!("ID:{}", step + 1);
            let role = if rng.below(2) == 0 {
                Role::Viewer
            } else {
                Role::Server
            };
            let other = if role == Role::Viewer {
                Role::Server
            } else {
                Role::Viewer
            };
            let (prepared, peer, _) = harness.prepare(role, &request, b"").await;
            let waiter = harness.start(prepared);
            settle().await;
            let fate = rng.below(4);
            let delay = rng.below(W_MS);
            match fate {
                // Matched before W, then the session runs for a while.
                0 => {
                    tokio::time::advance(Duration::from_millis(delay)).await;
                    let (prepared, incoming, _) = harness.prepare(other, &request, b"").await;
                    let task = harness.start(prepared);
                    settle().await;
                    let duration = rng.below(100_000);
                    tokio::time::advance(Duration::from_millis(duration)).await;
                    drop(peer);
                    drop(incoming);
                    waiter.await.expect("waiter").expect("relay");
                    task.await.expect("peer").expect("relay");
                    waiting.entry("matched".into()).or_default().push(delay);
                    sessions.entry("mode2".into()).or_default().push(duration);
                    matched = true;
                }
                1 => {
                    tokio::time::advance(Duration::from_millis(W_MS)).await;
                    waiter.await.expect("waiter").expect("expiry");
                    waiting.entry("expired".into()).or_default().push(W_MS);
                    expired = true;
                }
                2 => {
                    tokio::time::advance(Duration::from_millis(delay)).await;
                    drop(peer);
                    waiter.await.expect("waiter").expect("removal");
                    waiting.entry("removed".into()).or_default().push(delay);
                    removed = true;
                }
                // The peer arrives at the very instant W ends, before the
                // expiry timer has run: one outcome, one sample.
                _ => {
                    harness.clock.offset.fetch_add(W_MS, Ordering::Relaxed);
                    let (prepared, incoming, _) = harness.prepare(other, &request, b"").await;
                    let task = harness.start(prepared);
                    settle().await;
                    tokio::time::advance(Duration::from_millis(1)).await;
                    settle().await;
                    // At W the waiter has expired; the newcomer waits and
                    // then leaves.
                    waiter.await.expect("waiter").expect("expiry");
                    drop(incoming);
                    task.await.expect("peer").expect("removal");
                    drop(peer);
                    waiting.entry("expired".into()).or_default().push(W_MS);
                    waiting.entry("removed".into()).or_default().push(1);
                    raced = true;
                }
            }
            let context = format!("seed {seed} step {step} fate {fate}");
            let snapshot = read.snapshot();
            assert_histogram(&snapshot, "vnc_relay.waiting.duration", &waiting, &context);
            assert_histogram(&snapshot, "vnc_relay.session.duration", &sessions, &context);
        }
        // Waiters that a shutdown removes are `removed` samples too.
        let left = rng.below(3);
        let mut tasks = Vec::new();
        for index in 0..left {
            let (prepared, peer, _) = harness
                .prepare(Role::Server, &format!("ID:{}", 100 + index), b"")
                .await;
            tasks.push((harness.start(prepared), peer));
        }
        settle().await;
        let delay = rng.below(W_MS);
        tokio::time::advance(Duration::from_millis(delay)).await;
        harness.stop();
        for (task, _peer) in tasks {
            task.await.expect("waiter").expect("shutdown");
            waiting.entry("removed".into()).or_default().push(delay);
            removed = true;
        }
        let snapshot = read.snapshot();
        let context = format!("seed {seed} after shutdown");
        assert_histogram(&snapshot, "vnc_relay.waiting.duration", &waiting, &context);
        assert_histogram(&snapshot, "vnc_relay.session.duration", &sessions, &context);
        crate::fv::hit(if raced && matched && expired && removed {
            "132 132/B1"
        } else {
            "132"
        });
    }
}

/// A WebSocket Viewer as the relay sees it: while a target connect runs, only
/// this transport is read, so only it can end the attempt by leaving.
struct WsViewer(DuplexStream);

impl AsyncRead for WsViewer {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buffer)
    }
}

impl AsyncWrite for WsViewer {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

impl RelayStream for WsViewer {
    fn transport(&self) -> Transport {
        Transport::Ws
    }

    fn pending_write_len(&self) -> usize {
        0
    }

    fn poll_close(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        _action: RelayCloseAction,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

/// Starts a Mode I request of a WebSocket Viewer and returns its peer.
async fn start_ws_viewer(
    harness: &Arc<Harness>,
    address: &str,
) -> (
    tokio::task::JoinHandle<Result<(), RelayDispatchError>>,
    DuplexStream,
) {
    let (stream, mut peer) = tokio::io::duplex(4096);
    let mut bytes = vec![0; HANDSHAKE_REQUEST_LEN];
    bytes[..address.len()].copy_from_slice(address.as_bytes());
    peer.write_all(&bytes).await.expect("request");
    let peer_addr = "192.0.2.2:12345".parse::<SocketAddr>().expect("address");
    let context = ConnectionContext {
        conn_id: ConnId::next(),
        entry_point: EntryPoint::WsViewer,
        peer_ip: PeerIp::new(peer_addr.ip()),
        forwarded_ip: None,
        peer_addr,
        accepted_wall: harness.clock.wall(),
        accepted_at: harness.clock.monotonic(),
        exchange_at: harness.clock.monotonic(),
        buffer_bytes: 4096,
        handshake: Duration::from_secs(10),
    };
    let prepared = harness
        .service
        .handle_connection(
            WsViewer(stream),
            context,
            None,
            harness.budget.try_acquire(16).expect("L"),
            harness.runtime.lifecycle(),
        )
        .await
        .expect("prepared");
    let mut greeting = [0; 12];
    peer.read_exact(&mut greeting).await.expect("greeting");
    let harness = Arc::clone(harness);
    let task =
        tokio::spawn(async move { harness.service.dispatch(prepared, &harness.runtime).await });
    (task, peer)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    Connected,
    Refused,
    ConnectError,
    Timeout,
    ResolveFailed,
    NotAllowed,
    ConnectionLimit,
    ViewerLeaves,
    Shutdown,
}

const TARGETS: [Target; 9] = [
    Target::Connected,
    Target::Refused,
    Target::ConnectError,
    Target::Timeout,
    Target::ResolveFailed,
    Target::NotAllowed,
    Target::ConnectionLimit,
    Target::ViewerLeaves,
    Target::Shutdown,
];

#[tokio::test(start_paused = true)]
async fn fv_metrics_only_real_connect_attempts_are_timed() {
    // C of the fixture settings.
    const C_MS: u64 = 4_000;
    let cases = if crate::fv::extended() { 600 } else { 80 };
    for seed in 0..cases {
        let mut rng = Rng(0x1330_0000 + seed);
        let (harness, read) = metered(16, 4, &["192.0.2.0/24:5900", "target.test:5900"]);
        let mut model = Model::new();
        let mut policy_refusal = false;
        let mut timeout = false;
        for step in 0..1 + rng.below(8) {
            let outcome = TARGETS[rng.below(TARGETS.len() as u64) as usize];
            let delay = rng.below(C_MS);
            let named = outcome == Target::ResolveFailed || rng.below(3) == 0;
            let address = match outcome {
                Target::NotAllowed => "198.51.100.7:5900",
                _ if named => "target.test:5900",
                _ => "192.0.2.10:5900",
            };
            *harness.runtime.connector.resolved.lock().expect("resolved") =
                if outcome == Target::ResolveFailed {
                    Err(TargetError::ResolveFailed)
                } else {
                    Ok(vec!["192.0.2.11".parse().expect("ip")])
                };
            // A resolve delay is part of the timed span of C.
            let resolve = if address.starts_with("target.test") {
                rng.below(delay + 1)
            } else {
                0
            };
            *harness
                .runtime
                .connector
                .resolve_delay
                .lock()
                .expect("delay") = Duration::from_millis(resolve);
            let (target_stream, target_peer) = tokio::io::duplex(4096);
            let result = match outcome {
                Target::Connected => Some(Ok(FakeRelayStream {
                    stream: target_stream,
                    actions: Arc::new(Mutex::new(Vec::new())),
                    failure: None,
                    block_close: false,
                    on_drop: None,
                    eof_signal: None,
                    panic_after_eof: None,
                    jump_on_data: None,
                })),
                Target::Refused => Some(Err(TargetError::ConnectRefused)),
                Target::ConnectError => Some(Err(if rng.below(2) == 0 {
                    TargetError::KeepaliveFailed
                } else {
                    TargetError::ConnectError
                })),
                _ => None,
            };
            {
                let mut attempts = harness.runtime.connector.attempts.lock().expect("attempts");
                attempts.clear();
                if let Some(result) = result {
                    attempts.push_back(Attempt {
                        delay: Duration::from_millis(delay - resolve),
                        result,
                    });
                }
            }
            if outcome == Target::ConnectionLimit {
                // The Viewer takes the only place of L.
                harness
                    .settings
                    .change(|settings| settings.limits.relay_connections = 1);
            }
            let (task, viewer) = if outcome == Target::ViewerLeaves {
                start_ws_viewer(&harness, address).await
            } else {
                let (prepared, viewer, _) = harness.prepare(Role::Viewer, address, b"").await;
                (harness.start(prepared), viewer)
            };
            settle().await;
            let context = format!("seed {seed} step {step} {outcome:?} delay {delay}");
            let timed = match outcome {
                Target::Connected => Some(("connected", delay)),
                Target::Refused => Some(("connect_refused", delay)),
                Target::ConnectError => Some(("connect_error", delay)),
                Target::Timeout => Some(("connect_timeout", C_MS)),
                Target::ResolveFailed => Some(("resolve_failed", resolve)),
                _ => None,
            };
            // Two steps: the resolve timer fires at its own instant and the
            // connect delay starts there.
            tokio::time::advance(Duration::from_millis(resolve)).await;
            settle().await;
            let rest = Duration::from_millis(delay - resolve);
            match outcome {
                Target::Connected => {
                    tokio::time::advance(rest).await;
                    settle().await;
                    drop(viewer);
                    drop(target_peer);
                    task.await.expect("task").expect("relay");
                }
                Target::Refused | Target::ConnectError => {
                    tokio::time::advance(rest).await;
                    assert!(task.await.expect("task").is_err(), "{context}");
                }
                Target::ResolveFailed => {
                    assert!(task.await.expect("task").is_err(), "{context}");
                }
                Target::Timeout => {
                    tokio::time::advance(Duration::from_millis(C_MS - resolve)).await;
                    assert!(task.await.expect("task").is_err(), "{context}");
                    timeout = true;
                }
                Target::NotAllowed | Target::ConnectionLimit => {
                    assert!(
                        matches!(
                            task.await.expect("task"),
                            Err(RelayDispatchError::Rejected(_))
                        ),
                        "{context}"
                    );
                    policy_refusal = true;
                }
                Target::ViewerLeaves => {
                    tokio::time::advance(rest).await;
                    drop(viewer);
                    assert!(
                        matches!(
                            task.await.expect("task"),
                            Err(RelayDispatchError::Aborted(_))
                        ),
                        "{context}"
                    );
                }
                Target::Shutdown => {
                    tokio::time::advance(rest).await;
                    harness.stop();
                    assert!(task.await.expect("task").is_err(), "{context}");
                }
            }
            harness
                .settings
                .change(|settings| settings.limits.relay_connections = 16);
            if let Some((result, elapsed)) = timed {
                model.entry(result.into()).or_default().push(elapsed);
            }
            assert_histogram(
                &read.snapshot(),
                "vnc_relay.target_connect.duration",
                &model,
                &context,
            );
            if outcome == Target::Shutdown {
                break;
            }
        }
        crate::fv::hit(if policy_refusal && timeout {
            "133 133/B1"
        } else {
            "133"
        });
    }
}
