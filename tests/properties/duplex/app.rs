// attach: crates/app/src/relay.rs::tests
//! Generated session lifetimes through the real service, matching table,
//! session guard, event sink, and recent-closed list.

use std::sync::atomic::AtomicBool;

use super::*;
use crate::events::ConnectionErrorKind;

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

    fn flip(&mut self) -> bool {
        self.next() & 1 == 0
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }
}

fn cases(default: usize, extended: usize) -> usize {
    if crate::fv::extended() {
        extended
    } else {
        default
    }
}

type Task = tokio::task::JoinHandle<Result<(), RelayDispatchError>>;

struct Live {
    waiter: Task,
    owner: Task,
    peers: [DuplexStream; 2],
    dropped: [Arc<AtomicBool>; 2],
    id: Id,
}

#[derive(Clone, Copy, Default)]
struct Shape {
    block_close: bool,
    server_first: bool,
    sx: [Option<Duration>; 2],
    /// The owner panics on the read that follows the Server's EOF.
    panic_after_server_eof: bool,
}

/// Index 0 is the Viewer and 1 the Server, whatever order they arrive in.
async fn open(harness: &Arc<Harness>, relay_id: u32, shape: Shape) -> Live {
    let request = format!("ID:{relay_id}");
    let dropped = [(); 2].map(|_| Arc::new(AtomicBool::new(false)));
    let order = if shape.server_first { [1, 0] } else { [0, 1] };
    let mut tasks = Vec::new();
    let mut peers: [Option<DuplexStream>; 2] = [None, None];
    let flag = Arc::new(AtomicBool::new(false));
    let existing: Vec<Id> = harness
        .snapshot()
        .active
        .iter()
        .map(|entry| entry.session_id.clone())
        .collect();
    for index in order {
        let role = [Role::Viewer, Role::Server][index];
        let seen = dropped[index].clone();
        let (mut prepared, peer, _) = harness
            .prepare_with_options(
                role,
                &request,
                b"",
                shape.block_close,
                Some(Arc::new(move || seen.store(true, Ordering::SeqCst))),
            )
            .await;
        if shape.sx[index].is_some() {
            bind_ticket(&mut prepared, &relay_id.to_string(), shape.sx[index]);
        }
        if shape.panic_after_server_eof {
            if index == 1 {
                prepared.stream_mut().eof_signal = Some(flag.clone());
            } else {
                prepared.stream_mut().panic_after_eof = Some(flag.clone());
            }
        }
        peers[index] = Some(peer);
        tasks.push(harness.start(prepared));
        settle().await;
    }
    let owner = tasks.pop().expect("second arrival");
    let waiter = tasks.pop().expect("first arrival");
    let id = harness
        .snapshot()
        .active
        .iter()
        .map(|entry| entry.session_id.clone())
        .find(|id| !existing.contains(id))
        .expect("activated");
    Live {
        waiter,
        owner,
        peers: peers.map(|peer| peer.expect("both peers")),
        dropped,
        id,
    }
}

fn closed_events(harness: &Harness, id: &Id) -> Vec<Event> {
    harness
        .events()
        .into_iter()
        .filter(
            |event| matches!(event, Event::SessionClosed { session_id, .. } if session_id == id),
        )
        .collect()
}

fn terminate(
    harness: &Harness,
    id: &Id,
) -> Option<crate::management::terminate::TerminationTicket> {
    harness.runtime.request_terminate(
        id.as_str(),
        Name::parse("admin").expect("name"),
        PeerIp::new("198.51.100.9".parse().expect("ip")),
        harness.clock.as_ref(),
        harness.events.as_ref(),
    )
}

async fn send(peer: &mut DuplexStream, bytes: &[u8]) {
    peer.write_all(bytes).await.expect("peer write");
}

async fn receive(peer: &mut DuplexStream, len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    tokio::time::timeout(Duration::from_secs(1), peer.read_exact(&mut bytes))
        .await
        .expect("relayed in time")
        .expect("peer read");
    bytes
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    BothEof,
    Admin,
    Force,
    PeerGone,
    Expiry,
    AbortActive,
    AbortAfterAdmin,
    AbortAfterEof,
    PanicAfterEof,
}

/// Every way a session can end, including losing its owner: one close record,
/// written after both sockets were dropped.
#[tokio::test(start_paused = true)]
async fn fv_duplex_app_every_ending_records_once_after_streams_drop() {
    let ends = [
        End::BothEof,
        End::Admin,
        End::Force,
        End::PeerGone,
        End::Expiry,
        End::AbortActive,
        End::AbortAfterAdmin,
        End::AbortAfterEof,
        End::PanicAfterEof,
    ];
    let mut rng = Rng(0x0300);
    for case in 0..cases(90, 900) {
        let end = ends[case % ends.len()];
        let harness = Harness::new(4, 2, 1 + rng.below(16), &[]);
        let shape = Shape {
            block_close: matches!(end, End::AbortAfterAdmin | End::AbortAfterEof)
                || (end != End::PanicAfterEof && rng.below(3) == 0),
            server_first: rng.flip(),
            sx: if end == End::Expiry {
                [
                    Some(harness.clock.monotonic() + Duration::from_secs(3)),
                    None,
                ]
            } else {
                [None, None]
            },
            panic_after_server_eof: end == End::PanicAfterEof,
        };
        let live = open(&harness, 7, shape).await;
        let [mut viewer, mut server] = live.peers;
        let observed = Arc::new(Mutex::new(Vec::new()));
        {
            let observed = observed.clone();
            let dropped = live.dropped.clone();
            *harness.events.1.lock().expect("observer") = Some(Box::new(move |_: &Event| {
                observed
                    .lock()
                    .expect("observed")
                    .push(dropped.each_ref().map(|flag| flag.load(Ordering::SeqCst)));
            }));
        }
        let payload = {
            let len = rng.below(60);
            rng.bytes(len)
        };
        send(&mut viewer, &payload).await;
        assert_eq!(receive(&mut server, payload.len()).await, payload);
        match end {
            End::BothEof => {
                if rng.flip() {
                    viewer.shutdown().await.expect("eof");
                    settle().await;
                    server.shutdown().await.expect("eof");
                } else {
                    server.shutdown().await.expect("eof");
                    settle().await;
                    viewer.shutdown().await.expect("eof");
                }
            }
            End::Admin => drop(terminate(&harness, &live.id).expect("active")),
            End::Force => harness.stop(),
            End::PeerGone => drop(viewer),
            End::Expiry => tokio::time::advance(Duration::from_secs(3)).await,
            End::AbortActive => {
                // Also cancel while the engine is mid-transfer.
                if rng.flip() {
                    send(&mut viewer, &[1; 512]).await;
                }
                live.owner.abort();
            }
            End::AbortAfterAdmin => {
                drop(terminate(&harness, &live.id).expect("active"));
                settle().await;
                assert_eq!(harness.snapshot().active.len(), 1, "cleanup is pending");
                live.owner.abort();
            }
            End::AbortAfterEof => {
                server.shutdown().await.expect("eof");
                viewer.shutdown().await.expect("eof");
                settle().await;
                assert_eq!(harness.snapshot().active.len(), 1, "cleanup is pending");
                live.owner.abort();
            }
            End::PanicAfterEof => {
                server.shutdown().await.expect("eof");
                settle().await;
                // The owner may already have panicked and dropped its stream.
                let _ = viewer.write_all(b"wake").await;
            }
        }
        live.waiter.await.expect("waiter").expect("handoff");
        let owner = tokio::time::timeout(Duration::from_secs(30), live.owner)
            .await
            .unwrap_or_else(|_| panic!("case {case} {end:?}: session never ended"));
        match end {
            End::PanicAfterEof => assert!(owner.expect_err("panics").is_panic()),
            End::AbortActive | End::AbortAfterAdmin | End::AbortAfterEof => {
                assert!(owner.expect_err("aborted").is_cancelled());
            }
            _ => owner.expect("owner").expect("cleanup"),
        }
        assert_eq!(
            closed_events(&harness, &live.id).len(),
            1,
            "case {case} {end:?}"
        );
        assert_eq!(
            *observed.lock().expect("observed"),
            [[true, true]],
            "case {case} {end:?}: recorded before both streams dropped"
        );
        let snapshot = harness.snapshot();
        assert!(snapshot.active.is_empty(), "case {case} {end:?}");
        assert_eq!(snapshot.recent_closed.len(), 1, "case {case} {end:?}");
        assert_eq!(snapshot.recent_closed[0].session_id, live.id);
        assert_eq!(harness.budget.current(), 0, "case {case} {end:?}");
        *harness.events.1.lock().expect("observer") = None;
        crate::fv::hit("030");
        if matches!(
            end,
            End::AbortActive | End::AbortAfterAdmin | End::AbortAfterEof | End::PanicAfterEof
        ) {
            crate::fv::hit("030/B1");
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waiting {
    Finishes,
    Twice,
    AbortAtOnce,
    AbortDuringCleanup,
    ForceRacing,
    PeerEofRacing,
    AlreadyClosing,
}

/// Every accepted termination request is answered: with that session's summary
/// when its owner cleans up, with failure when the owner disappears.
#[tokio::test(start_paused = true)]
async fn fv_duplex_app_accepted_termination_is_always_answered() {
    let kinds = [
        Waiting::Finishes,
        Waiting::Twice,
        Waiting::AbortAtOnce,
        Waiting::AbortDuringCleanup,
        Waiting::ForceRacing,
        Waiting::PeerEofRacing,
        Waiting::AlreadyClosing,
    ];
    let mut rng = Rng(0x0310);
    for case in 0..cases(80, 800) {
        let kind = kinds[case % kinds.len()];
        let harness = Harness::new(4, 2, 8, &[]);
        let shape = Shape {
            block_close: matches!(kind, Waiting::AbortDuringCleanup | Waiting::AlreadyClosing)
                || rng.flip(),
            server_first: rng.flip(),
            ..Shape::default()
        };
        let live = open(&harness, 8, shape).await;
        let [mut viewer, mut server] = live.peers;
        let mut tickets = Vec::new();
        match kind {
            Waiting::AlreadyClosing => {
                server.shutdown().await.expect("eof");
                viewer.shutdown().await.expect("eof");
                settle().await;
                let ticket = terminate(&harness, &live.id).expect("still registered");
                assert!(!ticket.initiated, "case {case}");
                tickets.push(ticket);
            }
            Waiting::PeerEofRacing => {
                if rng.flip() {
                    server.shutdown().await.expect("eof");
                    tickets.push(terminate(&harness, &live.id).expect("registered"));
                } else {
                    tickets.push(terminate(&harness, &live.id).expect("registered"));
                    server.shutdown().await.expect("eof");
                }
            }
            _ => {
                let ticket = terminate(&harness, &live.id).expect("registered");
                assert!(ticket.initiated, "case {case}");
                tickets.push(ticket);
            }
        }
        match kind {
            Waiting::Twice => {
                if rng.flip() {
                    settle().await;
                }
                if let Some(second) = terminate(&harness, &live.id) {
                    assert!(!second.initiated, "case {case}");
                    tickets.push(second);
                }
            }
            Waiting::AbortAtOnce => live.owner.abort(),
            Waiting::AbortDuringCleanup => {
                for _ in 0..rng.below(4) {
                    settle().await;
                }
                live.owner.abort();
            }
            Waiting::ForceRacing => harness.stop(),
            _ => {}
        }
        let lost = matches!(kind, Waiting::AbortAtOnce | Waiting::AbortDuringCleanup);
        let initiated = tickets.iter().filter(|ticket| ticket.initiated).count();
        for ticket in &mut tickets {
            let answer = tokio::time::timeout(
                Duration::from_secs(30),
                ticket.completion.wait_for(Option::is_some),
            )
            .await
            .unwrap_or_else(|_| panic!("case {case} {kind:?}: no answer"))
            .unwrap_or_else(|_| panic!("case {case} {kind:?}: channel dropped unanswered"))
            .clone()
            .expect("answer");
            match answer {
                Ok(summary) => {
                    assert!(!lost, "case {case} {kind:?}: success without an owner");
                    assert_eq!(summary.session_id, live.id);
                    crate::fv::hit("031");
                }
                Err(()) => {
                    assert!(lost, "case {case} {kind:?}: cleanup reported failed");
                    crate::fv::hit("031 031/B1");
                }
            }
        }
        live.waiter.await.expect("waiter").expect("handoff");
        let _ = live.owner.await;
        let results: Vec<_> = harness
            .events()
            .into_iter()
            .filter_map(|event| match event {
                Event::AdminTerminate { result, .. } => Some(result),
                _ => None,
            })
            .collect();
        assert_eq!(results.len(), initiated, "case {case} {kind:?}");
        for result in results {
            let failed = result == AdminTerminateOutcome::Failed;
            assert_eq!(failed, lost, "case {case} {kind:?}");
        }
    }
}

/// A transport whose next read or write can be made to fail at any moment.
struct FaultStream {
    io: DuplexStream,
    transport: Transport,
    fault: Arc<Mutex<Fault>>,
}

#[derive(Clone, Copy, Debug)]
enum Failure {
    Read(RelayStreamError),
    Write,
    Panic,
}

#[derive(Default)]
struct Fault {
    failure: Option<Failure>,
    reader: Option<std::task::Waker>,
}

impl Fault {
    fn arm(fault: &Mutex<Fault>, failure: Failure) {
        let mut fault = fault.lock().expect("fault");
        fault.failure = Some(failure);
        let reader = fault.reader.take();
        drop(fault);
        if let Some(reader) = reader {
            reader.wake();
        }
    }
}

impl AsyncRead for FaultStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let failure = {
            let mut fault = self.fault.lock().expect("fault");
            fault.reader = Some(cx.waker().clone());
            fault.failure
        };
        match failure {
            Some(Failure::Read(error)) => Poll::Ready(Err(error.into_io_error())),
            Some(Failure::Panic) => panic!("injected session owner panic"),
            _ => Pin::new(&mut self.io).poll_read(cx, buffer),
        }
    }
}

impl AsyncWrite for FaultStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        if matches!(
            self.fault.lock().expect("fault").failure,
            Some(Failure::Write)
        ) {
            return Poll::Ready(Err(
                RelayStreamError::new(ConnectionErrorKind::IoError).into_io_error()
            ));
        }
        Pin::new(&mut self.io).poll_write(cx, bytes)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

impl RelayStream for FaultStream {
    fn transport(&self) -> Transport {
        self.transport
    }
    fn pending_write_len(&self) -> usize {
        0
    }
    fn poll_close(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        _: RelayCloseAction,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

async fn start_faulty(
    harness: &Arc<Harness>,
    entry_point: EntryPoint,
    relay_id: usize,
) -> (Task, DuplexStream, Arc<Mutex<Fault>>) {
    let (io, mut peer) = tokio::io::duplex(4096);
    let fault = Arc::new(Mutex::new(Fault::default()));
    let mut request = vec![0; HANDSHAKE_REQUEST_LEN];
    let text = format!("ID:{relay_id}");
    request[..text.len()].copy_from_slice(text.as_bytes());
    send(&mut peer, &request).await;
    let address: SocketAddr = "192.0.2.2:12345".parse().expect("address");
    let (limit, buffer_bytes) = {
        let settings = harness.settings.0.read().expect("settings");
        (
            settings.limits.relay_connections,
            settings.limits.buffer_bytes as usize,
        )
    };
    let context = ConnectionContext {
        conn_id: ConnId::next(),
        entry_point,
        peer_ip: PeerIp::new(address.ip()),
        forwarded_ip: None,
        peer_addr: address,
        accepted_wall: harness.clock.wall(),
        accepted_at: harness.clock.monotonic(),
        exchange_at: harness.clock.monotonic(),
        buffer_bytes,
        handshake: Duration::from_secs(10),
    };
    let prepared = harness
        .service
        .handle_connection(
            FaultStream {
                io,
                transport: entry_point.transport(),
                fault: fault.clone(),
            },
            context,
            None,
            harness.budget.try_acquire(limit).expect("L"),
            harness.runtime.lifecycle(),
        )
        .await
        .expect("prepared");
    if entry_point.role() == Role::Viewer {
        receive(&mut peer, 12).await;
    }
    let owner = harness.clone();
    let task = tokio::spawn(async move { owner.service.dispatch(prepared, &owner.runtime).await });
    settle().await;
    (task, peer, fault)
}

/// One of several live sessions fails mid-transfer; every other session keeps
/// its exact byte streams and stays active.
#[tokio::test(start_paused = true)]
async fn fv_duplex_app_one_failure_leaves_other_sessions_untouched() {
    let mut rng = Rng(0x0330);
    let ordinary = cases(40, 400);
    let extra = [
        Failure::Read(RelayStreamError::DeadConnection),
        Failure::Read(RelayStreamError::new(ConnectionErrorKind::WsProtocolError)),
        Failure::Read(RelayStreamError::new(ConnectionErrorKind::WsTextMessage)),
        Failure::Read(RelayStreamError::new(
            ConnectionErrorKind::WsMessageTooLarge,
        )),
        Failure::Panic,
    ];
    // Keep the original seeded TCP cases. Exercise each additional failure
    // on both sides, at the boundary where adapters report it to the engine.
    for case in 0..ordinary + 2 * extra.len() {
        let count = 2 + rng.below(3);
        let harness = Harness::new_with_recent(16, 4, 4 + rng.below(32), 16);
        let mut sessions = Vec::new();
        let mut ids: Vec<Id> = Vec::new();
        for relay_id in 0..count {
            let (server, viewer) = if case < ordinary {
                (EntryPoint::TcpServer, EntryPoint::TcpViewer)
            } else {
                (EntryPoint::WssServer, EntryPoint::WsViewer)
            };
            let server = start_faulty(&harness, server, relay_id).await;
            let viewer = start_faulty(&harness, viewer, relay_id).await;
            sessions.push((
                [viewer.0, server.0],
                [viewer.1, server.1],
                [viewer.2, server.2],
            ));
            let id = harness
                .snapshot()
                .active
                .into_iter()
                .map(|entry| entry.session_id)
                .find(|id| !ids.contains(id))
                .expect("activated");
            ids.push(id);
        }
        let mut totals = vec![[0_u64; 2]; count];
        let victim = rng.below(count);
        let mut injected = None;
        for round in 0..24 {
            let session = rng.below(count);
            let from = rng.below(2);
            if round == 12 {
                let (_, peers, faults) = &mut sessions[victim];
                let (side, failure) = if case < ordinary {
                    let side = rng.below(2);
                    let failure = if rng.flip() {
                        Failure::Write
                    } else {
                        Failure::Read(RelayStreamError::new(ConnectionErrorKind::IoError))
                    };
                    (side, failure)
                } else {
                    let index = case - ordinary;
                    (index % 2, extra[index / 2])
                };
                // Data still in flight when the fault strikes.
                send(&mut peers[1 - side], &[7; 900]).await;
                Fault::arm(&faults[side], failure);
                injected = Some(failure);
                settle().await;
            }
            if injected.is_some() && session == victim {
                continue;
            }
            let payload = {
                let len = 1 + rng.below(200);
                rng.bytes(len)
            };
            let (_, peers, _) = &mut sessions[session];
            send(&mut peers[from], &payload).await;
            assert_eq!(
                receive(&mut peers[1 - from], payload.len()).await,
                payload,
                "case {case} session {session}"
            );
            totals[session][from] += payload.len() as u64;
        }
        // Random traffic may have skipped a survivor or a direction.
        for (index, (_, peers, _)) in sessions.iter_mut().enumerate() {
            if index == victim {
                continue;
            }
            for from in 0..2 {
                let marker = [index as u8, from as u8, 0x5a];
                send(&mut peers[from], &marker).await;
                assert_eq!(receive(&mut peers[1 - from], marker.len()).await, marker);
                totals[index][from] += marker.len() as u64;
            }
        }
        settle().await;
        let snapshot = harness.snapshot();
        assert_eq!(snapshot.active.len(), count - 1, "case {case}");
        assert_eq!(snapshot.recent_closed.len(), 1, "case {case}");
        assert_eq!(snapshot.recent_closed[0].session_id, ids[victim]);
        let (cause, kind) = match injected.expect("fault armed") {
            Failure::Read(RelayStreamError::DeadConnection) => (CloseCause::DeadConnection, None),
            Failure::Read(RelayStreamError::Transport(kind)) => {
                (CloseCause::ConnectionError, Some(kind))
            }
            Failure::Write => (
                CloseCause::ConnectionError,
                Some(ConnectionErrorKind::IoError),
            ),
            Failure::Panic => (CloseCause::InternalError, None),
        };
        assert_eq!(snapshot.recent_closed[0].close_cause, cause);
        assert!(matches!(
            closed_events(&harness, &ids[victim]).as_slice(),
            [Event::SessionClosed { close_cause, error_kind, .. }] if *close_cause == cause && *error_kind == kind
        ));
        for entry in &snapshot.active {
            let index = ids
                .iter()
                .position(|id| *id == entry.session_id)
                .expect("known session");
            assert_ne!(index, victim);
            assert_eq!(entry.state, vnc_relay_domain::session::State::Active);
            assert_eq!(
                [entry.bytes_viewer_to_target, entry.bytes_target_to_viewer],
                totals[index],
                "case {case}"
            );
        }
        harness.stop();
        for (index, ([owner, waiter], _peers, _)) in sessions.into_iter().enumerate() {
            waiter.await.expect("waiter").expect("handoff");
            if index == victim && matches!(injected, Some(Failure::Panic)) {
                assert!(owner.await.expect_err("owner panic").is_panic());
            } else {
                owner.await.expect("owner").expect("cleanup");
            }
        }
        crate::fv::hit("033 033/B1");
    }
}

/// The earliest of the two ticket expiry times ends an active session; without
/// either it never expires.
#[tokio::test(start_paused = true)]
async fn fv_duplex_app_session_ends_at_the_earliest_ticket_expiry() {
    let mut rng = Rng(0x0630);
    for case in 0..cases(100, 1_000) {
        let harness = Harness::new(4, 2, 8, &[]);
        let now = harness.clock.monotonic();
        let mut draw = |shape: usize| {
            (shape != 0).then(|| Duration::from_millis(5 + rng.below(100_000) as u64))
        };
        let mut offsets = [draw(case % 2), draw((case / 2) % 2)];
        if case % 5 == 4 {
            offsets[1] = offsets[0];
        }
        let shape = Shape {
            server_first: rng.flip(),
            sx: offsets.map(|offset| offset.map(|offset| now + offset)),
            ..Shape::default()
        };
        let live = open(&harness, 9, shape).await;
        let earliest = offsets.into_iter().flatten().min();
        match earliest {
            Some(at) => {
                tokio::time::advance(at - Duration::from_millis(2)).await;
                settle().await;
                assert_eq!(harness.snapshot().active.len(), 1, "case {case}: early");
                assert!(closed_events(&harness, &live.id).is_empty());
                tokio::time::advance(Duration::from_millis(3)).await;
                settle().await;
                let snapshot = harness.snapshot();
                assert!(snapshot.active.is_empty(), "case {case}: {offsets:?}");
                assert_eq!(
                    snapshot.recent_closed[0].close_cause,
                    CloseCause::SessionExpired,
                    "case {case}"
                );
                assert!(snapshot.recent_closed[0].duration >= at);
                assert!(snapshot.recent_closed[0].duration <= at + Duration::from_millis(2));
            }
            None => {
                tokio::time::advance(Duration::from_secs(1_000_000)).await;
                settle().await;
                assert_eq!(harness.snapshot().active.len(), 1, "case {case}");
                harness.stop();
            }
        }
        live.waiter.await.expect("waiter").expect("handoff");
        live.owner.await.expect("owner").expect("cleanup");
        crate::fv::hit("063");
        if offsets[0] != offsets[1] {
            crate::fv::hit("063/B1");
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Later {
    Nothing,
    Admin,
    Force,
    Deny,
    PeerEof,
    PeerGone,
    Data,
    Abort,
}

/// An expired session records session_expired in both the log event and the
/// recent-closed entry, whatever else happens during its cleanup.
#[tokio::test(start_paused = true)]
async fn fv_duplex_app_expiry_is_recorded_identically_in_log_and_recent_list() {
    let laters = [
        Later::Nothing,
        Later::Admin,
        Later::Force,
        Later::Deny,
        Later::PeerEof,
        Later::PeerGone,
        Later::Data,
        Later::Abort,
    ];
    let mut rng = Rng(0x1100);
    for case in 0..cases(64, 640) {
        let later = laters[case % laters.len()];
        let harness = Harness::new(4, 2, 8, &[]);
        let at = harness.clock.monotonic() + Duration::from_millis(10 + rng.below(5_000) as u64);
        let both = rng.flip();
        let shape = Shape {
            block_close: true,
            server_first: rng.flip(),
            sx: [Some(at), both.then_some(at + Duration::from_secs(1))],
            ..Shape::default()
        };
        let live = open(&harness, 11, shape).await;
        let [mut viewer, mut server] = live.peers;
        let payload = {
            let len = rng.below(50);
            rng.bytes(len)
        };
        send(&mut server, &payload).await;
        assert_eq!(receive(&mut viewer, payload.len()).await, payload);
        tokio::time::advance(at - harness.clock.monotonic() + Duration::from_millis(1)).await;
        settle().await;
        assert_eq!(
            harness.snapshot().active[0].state,
            vnc_relay_domain::session::State::Closing,
            "case {case}: cleanup is pending after expiry"
        );
        match later {
            Later::Nothing => {}
            Later::Admin => {
                let ticket = terminate(&harness, &live.id).expect("registered");
                assert!(!ticket.initiated, "case {case}");
            }
            Later::Force => harness.stop(),
            Later::Deny => {
                harness
                    .settings
                    .change(|settings| settings.relay.deny = deny_fixture_peer());
                harness.runtime.close_denied(harness.clock.as_ref());
            }
            Later::PeerEof => server.shutdown().await.expect("eof"),
            Later::PeerGone => drop(viewer),
            Later::Data => send(&mut server, b"after expiry").await,
            Later::Abort => live.owner.abort(),
        }
        live.waiter.await.expect("waiter").expect("handoff");
        let _ = tokio::time::timeout(Duration::from_secs(30), live.owner)
            .await
            .expect("cleanup is bounded");
        let events = closed_events(&harness, &live.id);
        assert_eq!(events.len(), 1, "case {case} {later:?}");
        let snapshot = harness.snapshot();
        assert_eq!(snapshot.recent_closed.len(), 1);
        let recent = &snapshot.recent_closed[0];
        assert_eq!(recent.session_id, live.id);
        assert_eq!(
            recent.close_cause,
            CloseCause::SessionExpired,
            "case {case} {later:?}"
        );
        assert_eq!(recent.side, None);
        let Event::SessionClosed {
            close_cause,
            side,
            admin_account,
            error_kind,
            bytes_viewer_to_target,
            bytes_target_to_viewer,
            ..
        } = &events[0]
        else {
            unreachable!("filtered")
        };
        assert_eq!(
            *close_cause,
            CloseCause::SessionExpired,
            "case {case} {later:?}"
        );
        assert_eq!(*side, None);
        assert!(admin_account.is_none());
        assert!(error_kind.is_none());
        assert_eq!(*bytes_viewer_to_target, recent.bytes_viewer_to_target);
        assert_eq!(*bytes_target_to_viewer, recent.bytes_target_to_viewer);
        assert_eq!(*bytes_target_to_viewer, payload.len() as u64);
        crate::fv::hit("110");
        if later != Later::Nothing {
            crate::fv::hit("110/B1");
        }
    }
}

/// Reconnecting under the same relay ID starts both counters at zero and
/// leaves earlier summaries unchanged.
#[tokio::test(start_paused = true)]
async fn fv_duplex_app_reconnect_starts_fresh_counters() {
    let mut rng = Rng(0x1010);
    for case in 0..cases(20, 200) {
        let harness = Harness::new_with_recent(4, 2, 4 + rng.below(32), 8);
        let mut expected: Vec<(Id, [u64; 2])> = Vec::new();
        for _ in 0..4 {
            let shape = Shape {
                server_first: rng.flip(),
                ..Shape::default()
            };
            let live = open(&harness, 12, shape).await;
            let entry = harness.snapshot().active[0].clone();
            assert_eq!(
                [entry.bytes_viewer_to_target, entry.bytes_target_to_viewer],
                [0, 0],
                "case {case}"
            );
            let [mut viewer, mut server] = live.peers;
            let up = {
                let len = rng.below(1_500);
                rng.bytes(len)
            };
            let down = {
                let len = rng.below(1_500);
                rng.bytes(len)
            };
            send(&mut viewer, &up).await;
            assert_eq!(receive(&mut server, up.len()).await, up);
            send(&mut server, &down).await;
            assert_eq!(receive(&mut viewer, down.len()).await, down);
            viewer.shutdown().await.expect("eof");
            server.shutdown().await.expect("eof");
            live.waiter.await.expect("waiter").expect("handoff");
            live.owner.await.expect("owner").expect("cleanup");
            expected.push((live.id, [up.len() as u64, down.len() as u64]));
            for (id, totals) in &expected {
                let recent = harness
                    .snapshot()
                    .recent_closed
                    .into_iter()
                    .find(|closed| closed.session_id == *id)
                    .expect("retained");
                assert_eq!(
                    [recent.bytes_viewer_to_target, recent.bytes_target_to_viewer],
                    *totals,
                    "case {case}"
                );
            }
            crate::fv::hit("101");
        }
    }
}
