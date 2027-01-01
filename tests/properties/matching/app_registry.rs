// attach: crates/app/src/relay.rs::tests
//! Generated checks of the real `RelayService::dispatch` and `RelayRuntime`
//! registry: matching, occupancy, waiting removal, deny enforcement, deadlines,
//! shutdown, and late cleanup (FV-016..029, 061, 062, 172, 173, 203, 204, 234).
//!
//! Expected results come from relay.md, websocket-relay-v2 §1.9 and
//! operations.md: which connections pair, which close action each connection
//! gets, and which registry entries remain. The relay streams call their
//! `transport()` hook inside the dispatch that owns them, which is the only way to
//! act between a match claim and its activation without a product hook.

use std::sync::atomic::AtomicUsize;
use std::task::Waker;

use vnc_relay_domain::matching::{IdOccupancy, MatchingError};

use super::*;
use crate::events::{ConnectionErrorKind, WaitingRemovalReason};
use crate::fv::{extended, hit};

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

    fn pick<T: Copy>(&mut self, values: &[T]) -> T {
        values[self.below(values.len())]
    }
}

const ROLES: [Role; 2] = [Role::Viewer, Role::Server];

type Actions = Arc<Mutex<Vec<RelayCloseAction>>>;
type Hook = Box<dyn FnOnce() + Send>;
type Outcome = Result<(), RelayDispatchError>;
type Task = tokio::task::JoinHandle<Outcome>;
type Manual = Pin<Box<dyn Future<Output = Outcome> + Send>>;

/// A test transport over the fixture stream. It reports a chosen transport,
/// counts the bytes the relay reads, and runs a hook on the n-th `transport()`.
struct Hooked {
    inner: FakeRelayStream,
    transport: Transport,
    hook: Mutex<Option<(u32, Hook)>>,
    read: Arc<AtomicUsize>,
    /// Reported once by the liveness check a waiter runs.
    liveness: Option<RelayStreamError>,
}

impl std::fmt::Debug for Hooked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inner.fmt(f)
    }
}

impl AsyncRead for Hooked {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buffer.filled().len();
        let result = Pin::new(&mut self.inner).poll_read(cx, buffer);
        self.read
            .fetch_add(buffer.filled().len() - before, Ordering::SeqCst);
        result
    }
}

impl AsyncWrite for Hooked {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, bytes)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

impl RelayStream for Hooked {
    fn transport(&self) -> Transport {
        let due = {
            let mut slot = self.hook.lock().expect("hook");
            match slot.take() {
                Some((1, hook)) => Some(hook),
                Some((left, hook)) => {
                    *slot = Some((left - 1, hook));
                    None
                }
                None => None,
            }
        };
        if let Some(hook) = due {
            hook();
        }
        self.transport
    }
    fn pending_write_len(&self) -> usize {
        0
    }
    fn poll_maintenance(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.liveness.take() {
            Some(error) => Poll::Ready(Err(error.into_io_error())),
            None => Poll::Pending,
        }
    }
    fn poll_close(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        action: RelayCloseAction,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_close(cx, action)
    }
}

fn hooked(prepared: PreparedConnection<FakeRelayStream>) -> PreparedConnection<Hooked> {
    let PreparedConnection {
        stream,
        context,
        request,
        trailing,
        buffer_limit,
        permit,
        ticket,
        exchange_elapsed,
    } = prepared;
    PreparedConnection {
        stream: Hooked {
            inner: stream,
            transport: Transport::Tcp,
            hook: Mutex::new(None),
            read: Arc::new(AtomicUsize::new(0)),
            liveness: None,
        },
        context,
        request,
        trailing,
        buffer_limit,
        permit,
        ticket,
        exchange_elapsed,
    }
}

fn on_transport(
    prepared: &mut PreparedConnection<Hooked>,
    nth: u32,
    hook: impl FnOnce() + Send + 'static,
) {
    prepared.stream.hook = Mutex::new(Some((nth, Box::new(hook))));
}

fn go<S: RelayStream + 'static>(harness: &Arc<Harness>, prepared: PreparedConnection<S>) -> Task {
    let harness = harness.clone();
    tokio::spawn(async move { harness.service.dispatch(prepared, &harness.runtime).await })
}

fn manual<S: RelayStream + 'static>(
    harness: &Arc<Harness>,
    prepared: PreparedConnection<S>,
) -> Manual {
    let harness = harness.clone();
    Box::pin(async move { harness.service.dispatch(prepared, &harness.runtime).await })
}

/// One poll on the current thread; a spawned task cannot run in between.
fn poll_once(future: &mut Manual) -> Poll<Outcome> {
    future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
}

fn actions_of(actions: &Actions) -> Vec<RelayCloseAction> {
    actions.lock().expect("actions").clone()
}

async fn join(
    harness: &Harness,
    role: Role,
    rid: &str,
) -> (PreparedConnection<FakeRelayStream>, DuplexStream, Actions) {
    harness.prepare(role, &format!("ID:{rid}"), b"").await
}

fn waiting_conns(harness: &Harness) -> Vec<(String, ConnId)> {
    let mut list: Vec<_> = harness
        .snapshot()
        .waiting
        .iter()
        .map(|entry| (entry.relay_id.as_str().to_owned(), entry.context.conn_id))
        .collect();
    list.sort();
    list
}

/// `(session, viewer, server)` of every active session.
fn active_pairs(harness: &Harness) -> Vec<(Id, ConnId, Option<ConnId>)> {
    let mut list: Vec<_> = harness
        .snapshot()
        .active
        .iter()
        .map(|entry| {
            (
                entry.session_id.clone(),
                entry.viewer.conn_id,
                entry.peer.server().map(|server| server.conn_id),
            )
        })
        .collect();
    list.sort_by_key(|entry| entry.1);
    list
}

fn started(harness: &Harness) -> usize {
    harness
        .events()
        .iter()
        .filter(|event| matches!(event, Event::SessionStarted { .. }))
        .count()
}

fn pair_of(first: (Role, ConnId), second: ConnId) -> (ConnId, ConnId) {
    if first.0 == Role::Viewer {
        (first.1, second)
    } else {
        (second, first.1)
    }
}

async fn carries(from: &mut DuplexStream, to: &mut DuplexStream, bytes: &[u8]) {
    from.write_all(bytes).await.expect("write");
    let mut read = vec![0; bytes.len()];
    tokio::time::timeout(Duration::from_secs(1), to.read_exact(&mut read))
        .await
        .expect("relayed in time")
        .expect("relayed");
    assert_eq!(read, bytes);
}

fn denied_duplicate(outcome: &Outcome) -> bool {
    matches!(
        outcome,
        Err(RelayDispatchError::Rejected(RejectReason::DuplicateId))
    )
}

fn permits_released(harness: &Harness) {
    assert_eq!(harness.waiting.current(), 0, "waiting permits");
    assert_eq!(harness.budget.current(), 0, "relay permits");
    assert_eq!(harness.runtime.lock().matching.iter().count(), 0);
}

fn orders() -> Vec<[usize; 4]> {
    let mut orders = Vec::new();
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                if a != b && a != c && b != c {
                    orders.push([a, b, c, 6 - a - b - c]);
                }
            }
        }
    }
    orders
}

/// FV-016, 017, 019: two Viewers and two Servers of one ID in every order. With
/// `window`, the arrivals after the claim run before the claimed pair activates.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_two_viewers_two_servers_every_order() {
    let roles = [Role::Viewer, Role::Viewer, Role::Server, Role::Server];
    for order in orders() {
        for window in [false, true] {
            let harness = Harness::new(8, 4, 8, &[]);
            let arrivals: Vec<Role> = order.iter().map(|index| roles[*index]).collect();
            let claimer = (1..4)
                .find(|index| arrivals[*index] != arrivals[0])
                .expect("two of each role");
            let viewer = if arrivals[0] == Role::Viewer {
                0
            } else {
                claimer
            };
            let server = claimer - viewer;
            let (mut conns, mut peers, mut actions, mut prepared) =
                (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for role in &arrivals {
                let (connection, peer, action) = join(&harness, *role, "42").await;
                conns.push(connection.context.conn_id);
                peers.push(peer);
                actions.push(action);
                prepared.push(Some(hooked(connection)));
            }
            let late: Arc<Mutex<Vec<(usize, Poll<Outcome>)>>> = Arc::default();
            if window {
                let rest: Vec<_> = (claimer + 1..4)
                    .map(|index| (index, prepared[index].take().expect("unused")))
                    .collect();
                let (harness, late) = (harness.clone(), late.clone());
                on_transport(prepared[viewer].as_mut().expect("viewer"), 1, move || {
                    assert!(harness.snapshot().active.is_empty(), "claimed, not active");
                    for (index, connection) in rest {
                        let mut future = manual(&harness, connection);
                        let outcome = poll_once(&mut future);
                        late.lock().expect("late").push((index, outcome));
                    }
                });
            }
            let mut tasks: Vec<Option<Task>> = (0..4).map(|_| None).collect();
            for index in 0..4 {
                if let Some(connection) = prepared[index].take() {
                    tasks[index] = Some(go(&harness, connection));
                    settle().await;
                }
            }
            for (index, outcome) in std::mem::take(&mut *late.lock().expect("late")) {
                assert!(
                    matches!(&outcome, Poll::Ready(outcome) if denied_duplicate(outcome)),
                    "{arrivals:?}: {outcome:?}"
                );
                assert_eq!(
                    actions_of(&actions[index]),
                    [RelayCloseAction::RejectDuplicate]
                );
            }
            for index in (1..4).filter(|index| *index != claimer) {
                if let Some(task) = tasks[index].take() {
                    assert!(denied_duplicate(&task.await.expect("task")), "{arrivals:?}");
                    assert_eq!(
                        actions_of(&actions[index]),
                        [RelayCloseAction::RejectDuplicate]
                    );
                }
            }
            assert_eq!(
                active_pairs(&harness)
                    .iter()
                    .map(|entry| (entry.1, entry.2))
                    .collect::<Vec<_>>(),
                [(conns[viewer], Some(conns[server]))],
                "{arrivals:?} window={window}"
            );
            assert!(waiting_conns(&harness).is_empty());
            assert_eq!(started(&harness), 1);
            let (low, high) = peers.split_at_mut(viewer.max(server));
            let (first, second) = (&mut low[viewer.min(server)], &mut high[0]);
            carries(first, second, b"one").await;
            carries(second, first, b"two").await;
            harness.stop();
            for task in tasks.into_iter().flatten() {
                task.await.expect("task").expect("pair");
            }
            permits_released(&harness);
            if window {
                hit("016 017 017/B1 019");
            } else {
                hit("016 017 019");
            }
        }
    }
}

/// FV-016: IDs that differ only by leading zeros stay separate waiters.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_exact_relay_id_and_opposite_role() {
    let ids = ["123", "0123", "00123", "1230"];
    for first in ids {
        for second in ids {
            for first_role in ROLES {
                for second_role in ROLES {
                    let harness = Harness::new(4, 4, 8, &[]);
                    let (one, _peer_one, _) = join(&harness, first_role, first).await;
                    let (two, _peer_two, actions) = join(&harness, second_role, second).await;
                    let (a, b) = (one.context.conn_id, two.context.conn_id);
                    let task_one = go(&harness, one);
                    settle().await;
                    let task_two = go(&harness, two);
                    settle().await;
                    if first != second {
                        let mut expected = vec![(first.to_owned(), a), (second.to_owned(), b)];
                        expected.sort();
                        assert_eq!(waiting_conns(&harness), expected);
                        assert!(active_pairs(&harness).is_empty());
                        harness.stop();
                        task_one.await.expect("one").expect("removed");
                        task_two.await.expect("two").expect("removed");
                    } else if first_role == second_role {
                        assert!(denied_duplicate(&task_two.await.expect("two")));
                        assert_eq!(actions_of(&actions), [RelayCloseAction::RejectDuplicate]);
                        assert_eq!(waiting_conns(&harness), [(first.to_owned(), a)]);
                        harness.stop();
                        task_one.await.expect("one").expect("removed");
                    } else {
                        let (viewer, server) = pair_of((first_role, a), b);
                        assert_eq!(
                            active_pairs(&harness)
                                .iter()
                                .map(|entry| (entry.1, entry.2))
                                .collect::<Vec<_>>(),
                            [(viewer, Some(server))]
                        );
                        harness.stop();
                        task_one.await.expect("one").expect("pair");
                        task_two.await.expect("two").expect("pair");
                    }
                    permits_released(&harness);
                    let zeros = first != second
                        && first.trim_start_matches('0') == second.trim_start_matches('0');
                    if zeros || (first == second && first_role == second_role) {
                        hit("016 016/B1");
                    } else {
                        hit("016");
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Occupant {
    Waiting(Role),
    Claimed,
    Active,
    Closing,
}

fn entry_point(role: Role, transport: Transport) -> EntryPoint {
    match (role, transport) {
        (Role::Viewer, Transport::Tcp) => EntryPoint::TcpViewer,
        (Role::Server, Transport::Tcp) => EntryPoint::TcpServer,
        (Role::Viewer, Transport::Ws) => EntryPoint::WsViewer,
        (Role::Server, Transport::Ws) => EntryPoint::WsServer,
        (Role::Viewer, Transport::Wss) => EntryPoint::WssViewer,
        (Role::Server, Transport::Wss) => EntryPoint::WssServer,
    }
}

/// FV-019: a later arrival of an occupied ID is closed and changes nothing,
/// whatever its transport and whatever holds the ID.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_later_arrival_never_replaces_the_occupant() {
    let occupants = [
        Occupant::Waiting(Role::Viewer),
        Occupant::Waiting(Role::Server),
        Occupant::Claimed,
        Occupant::Active,
        Occupant::Closing,
    ];
    for occupant in occupants {
        for transport in [Transport::Tcp, Transport::Ws, Transport::Wss] {
            for role in ROLES {
                if matches!(occupant, Occupant::Waiting(held) if held != role) {
                    continue;
                }
                let harness = Harness::new(8, 4, 8, &[]);
                let (newcomer, _newcomer_peer, actions) = join(&harness, role, "9").await;
                let mut newcomer = hooked(newcomer);
                newcomer.stream.transport = transport;
                newcomer.context.entry_point = entry_point(role, transport);
                match occupant {
                    Occupant::Waiting(held) => {
                        let (waiter, mut waiter_peer, _) = join(&harness, held, "9").await;
                        let conn = waiter.context.conn_id;
                        let waiter = go(&harness, waiter);
                        settle().await;
                        assert!(denied_duplicate(
                            &go(&harness, newcomer).await.expect("new")
                        ));
                        assert_eq!(waiting_conns(&harness), [("9".to_owned(), conn)]);
                        assert_eq!(harness.waiting.current(), 1);
                        let other = if held == Role::Viewer {
                            Role::Server
                        } else {
                            Role::Viewer
                        };
                        let (counterpart, mut counterpart_peer, _) =
                            join(&harness, other, "9").await;
                        let (viewer, server) = pair_of((held, conn), counterpart.context.conn_id);
                        let counterpart = go(&harness, counterpart);
                        settle().await;
                        assert_eq!(active_pairs(&harness)[0].1, viewer);
                        assert_eq!(active_pairs(&harness)[0].2, Some(server));
                        carries(&mut waiter_peer, &mut counterpart_peer, b"kept").await;
                        harness.stop();
                        waiter.await.expect("waiter").expect("pair");
                        counterpart.await.expect("counterpart").expect("pair");
                    }
                    Occupant::Claimed => {
                        let (viewer, mut viewer_peer, _) = join(&harness, Role::Viewer, "9").await;
                        let (server, mut server_peer, _) = join(&harness, Role::Server, "9").await;
                        let ids = (viewer.context.conn_id, server.context.conn_id);
                        let mut viewer = hooked(viewer);
                        let outcome: Arc<Mutex<Option<Poll<Outcome>>>> = Arc::default();
                        {
                            let (harness, outcome) = (harness.clone(), outcome.clone());
                            on_transport(&mut viewer, 1, move || {
                                let mut future = manual(&harness, newcomer);
                                *outcome.lock().expect("outcome") = Some(poll_once(&mut future));
                            });
                        }
                        let viewer = go(&harness, viewer);
                        settle().await;
                        let server = go(&harness, server);
                        settle().await;
                        let outcome = outcome.lock().expect("outcome").take().expect("in window");
                        assert!(
                            matches!(&outcome, Poll::Ready(outcome) if denied_duplicate(outcome)),
                            "{outcome:?}"
                        );
                        assert_eq!(active_pairs(&harness)[0].1, ids.0);
                        assert_eq!(active_pairs(&harness)[0].2, Some(ids.1));
                        carries(&mut viewer_peer, &mut server_peer, b"kept").await;
                        harness.stop();
                        viewer.await.expect("viewer").expect("pair");
                        server.await.expect("server").expect("pair");
                    }
                    Occupant::Active | Occupant::Closing => {
                        let closing = occupant == Occupant::Closing;
                        let (viewer, mut viewer_peer, _) = harness
                            .prepare_with_options(Role::Viewer, "ID:9", b"", closing, None)
                            .await;
                        let (server, mut server_peer, _) = harness
                            .prepare_with_options(Role::Server, "ID:9", b"", closing, None)
                            .await;
                        let viewer = go(&harness, viewer);
                        settle().await;
                        let server = go(&harness, server);
                        settle().await;
                        let before = active_pairs(&harness);
                        assert_eq!(before.len(), 1);
                        if closing {
                            let ticket = harness.runtime.request_terminate(
                                before[0].0.as_str(),
                                Name::parse("alice").expect("account"),
                                PeerIp::new("192.0.2.9".parse().expect("admin address")),
                                harness.clock.as_ref(),
                                harness.events.as_ref(),
                            );
                            assert!(ticket.expect("live session").initiated);
                            settle().await;
                        }
                        assert!(denied_duplicate(
                            &go(&harness, newcomer).await.expect("new")
                        ));
                        assert_eq!(active_pairs(&harness), before);
                        if closing {
                            assert_eq!(
                                harness.snapshot().active[0].state,
                                vnc_relay_domain::session::State::Closing
                            );
                        } else {
                            carries(&mut viewer_peer, &mut server_peer, b"kept").await;
                            carries(&mut server_peer, &mut viewer_peer, b"both").await;
                        }
                        harness.stop();
                        viewer.await.expect("viewer").expect("pair");
                        server.await.expect("server").expect("pair");
                    }
                }
                assert_eq!(actions_of(&actions), [RelayCloseAction::RejectDuplicate]);
                permits_released(&harness);
                let boundary = transport == Transport::Ws
                    && role == Role::Server
                    && matches!(occupant, Occupant::Waiting(Role::Server) | Occupant::Active);
                hit(if boundary { "019 019/B1" } else { "019" });
            }
        }
    }
}

/// FV-018: a connection that holds one ID cannot take or join a second one.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_one_connection_never_holds_two_ids() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Other {
        Empty,
        Waiting,
        Active,
    }
    for active_owner in [false, true] {
        for owner_role in ROLES {
            for other in [Other::Empty, Other::Waiting, Other::Active] {
                for offered in ROLES {
                    let harness = Harness::new(16, 8, 8, &[]);
                    let (owner, _owner_peer, _) = join(&harness, owner_role, "5").await;
                    let held = owner.context.conn_id;
                    let mut tasks = vec![go(&harness, owner)];
                    settle().await;
                    let mut peers = Vec::new();
                    let opposite = |role: Role| {
                        if role == Role::Viewer {
                            Role::Server
                        } else {
                            Role::Viewer
                        }
                    };
                    if active_owner {
                        let (mate, peer, _) = join(&harness, opposite(owner_role), "5").await;
                        peers.push(peer);
                        tasks.push(go(&harness, mate));
                        settle().await;
                    }
                    for role in match other {
                        Other::Empty => &[][..],
                        Other::Waiting => &[Role::Server][..],
                        Other::Active => &ROLES[..],
                    } {
                        let (occupant, peer, _) = join(&harness, *role, "05").await;
                        peers.push(peer);
                        tasks.push(go(&harness, occupant));
                        settle().await;
                    }
                    let before = (
                        waiting_conns(&harness),
                        active_pairs(&harness),
                        harness.waiting.current(),
                    );
                    let (mut again, _again_peer, _) = join(&harness, offered, "05").await;
                    again.context.conn_id = held;
                    let outcome = go(&harness, again).await.expect("second dispatch");
                    assert!(
                        matches!(
                            outcome,
                            Err(RelayDispatchError::Matching(
                                MatchingError::ConnectionOccupied
                            ))
                        ),
                        "{outcome:?}"
                    );
                    settle().await;
                    assert_eq!(
                        before,
                        (
                            waiting_conns(&harness),
                            active_pairs(&harness),
                            harness.waiting.current(),
                        ),
                        "owner active={active_owner} other={other:?}"
                    );
                    harness.stop();
                    for task in tasks {
                        task.await.expect("task").expect("unaffected");
                    }
                    permits_released(&harness);
                    hit("018 018/B1");
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cause {
    Eof,
    ReadError(ConnectionErrorKind),
    Liveness(RelayStreamError),
    Deny,
    Shutdown,
    Wait,
    SessionDeadline,
}

fn close_action(cause: Cause) -> RelayCloseAction {
    match cause {
        Cause::Eof => RelayCloseAction::PeerEof,
        Cause::ReadError(kind) | Cause::Liveness(RelayStreamError::Transport(kind)) => {
            RelayCloseAction::StreamError(kind)
        }
        Cause::Liveness(RelayStreamError::DeadConnection) => RelayCloseAction::DeadConnection,
        Cause::Deny => RelayCloseAction::IpDenied,
        Cause::Shutdown => RelayCloseAction::ServerShutdown,
        Cause::Wait => RelayCloseAction::WaitingExpired,
        Cause::SessionDeadline => RelayCloseAction::SessionExpired,
    }
}

const ELSEWHERE: &str = "203.0.113.5";

fn address(text: &str) -> PeerIp {
    PeerIp::new(text.parse().expect("test address"))
}

/// FV-020: a waiter that ended is removed, and the counterpart only pairs with a
/// live waiter, both when the waiter task saw the end first and when the
/// counterpart arrived first.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_ended_waiter_is_removed_before_or_after_the_counterpart() {
    let causes = [
        Cause::Eof,
        Cause::ReadError(ConnectionErrorKind::IoError),
        Cause::ReadError(ConnectionErrorKind::TlsFailed),
        Cause::Liveness(RelayStreamError::DeadConnection),
        Cause::Liveness(RelayStreamError::Transport(
            ConnectionErrorKind::WsProtocolError,
        )),
        Cause::Deny,
        Cause::Shutdown,
        Cause::Wait,
        Cause::SessionDeadline,
    ];
    for cause in causes {
        for role in ROLES {
            for arrival_first in [false, true] {
                // A broken stream is seen by the owner's first poll, so there is
                // no arrival that could come before it is observed.
                let broken = matches!(cause, Cause::ReadError(_) | Cause::Liveness(_));
                if arrival_first && broken {
                    continue;
                }
                let harness = Harness::new(8, 4, 8, &[]);
                harness
                    .settings
                    .change(|settings| settings.timeouts.wait = Duration::from_secs(10));
                let other = if role == Role::Viewer {
                    Role::Server
                } else {
                    Role::Viewer
                };
                let (mut counterpart, mut counterpart_peer, _) = join(&harness, other, "7").await;
                counterpart.context.peer_ip = address(ELSEWHERE);
                let counterpart_conn = counterpart.context.conn_id;
                let (mut waiter, waiter_peer, actions) = join(&harness, role, "7").await;
                if let Cause::ReadError(kind) = cause {
                    waiter.stream.failure = Some(kind);
                }
                if cause == Cause::SessionDeadline {
                    bind_ticket(
                        &mut waiter,
                        "7",
                        Some(harness.clock.monotonic() + Duration::from_secs(4)),
                    );
                }
                let waiter_conn = waiter.context.conn_id;
                let mut waiter = hooked(waiter);
                if let Cause::Liveness(error) = cause {
                    waiter.stream.liveness = Some(error);
                }
                let waiter = go(&harness, waiter);
                if !broken {
                    settle().await;
                    assert_eq!(waiting_conns(&harness), [("7".to_owned(), waiter_conn)]);
                }
                let mut waiter_peer = Some(waiter_peer);
                match cause {
                    Cause::Eof => drop(waiter_peer.take()),
                    Cause::ReadError(_) | Cause::Liveness(_) => {}
                    Cause::Deny => {
                        harness
                            .settings
                            .change(|settings| settings.relay.deny = deny_fixture_peer());
                        if !arrival_first {
                            harness.runtime.close_denied(harness.clock.as_ref());
                        }
                    }
                    Cause::Shutdown => harness
                        .service
                        .request_shutdown(&harness.runtime, Duration::from_secs(30)),
                    Cause::Wait | Cause::SessionDeadline => {
                        let past = if cause == Cause::Wait { 10 } else { 4 };
                        if arrival_first {
                            harness
                                .clock
                                .offset
                                .fetch_add(past * 1_000, Ordering::Relaxed);
                        } else {
                            tokio::time::advance(Duration::from_secs(past)).await;
                        }
                    }
                }
                if !arrival_first {
                    settle().await;
                    assert!(waiting_conns(&harness).is_empty(), "{cause:?} removed");
                }
                let mut counterpart = manual(&harness, counterpart);
                let first = poll_once(&mut counterpart);
                let counterpart = match (cause, arrival_first) {
                    (Cause::Shutdown, _) => {
                        assert!(
                            matches!(
                                first,
                                Poll::Ready(Err(RelayDispatchError::Aborted(
                                    AbortReason::ServerShutdown
                                )))
                            ),
                            "{first:?}"
                        );
                        assert_eq!(started(&harness), 0);
                        None
                    }
                    (Cause::Eof, true) => {
                        // Documented: a FIN that nobody has read yet is not
                        // inferred, so the pair starts and then ends at once.
                        assert!(first.is_pending());
                        let task = tokio::spawn(counterpart);
                        settle().await;
                        tokio::time::advance(Duration::from_secs(5)).await;
                        settle().await;
                        task.await.expect("counterpart").expect("session ends");
                        assert!(active_pairs(&harness).is_empty());
                        None
                    }
                    _ => {
                        assert!(first.is_pending(), "{cause:?}: {first:?}");
                        assert_eq!(
                            waiting_conns(&harness),
                            [("7".to_owned(), counterpart_conn)],
                            "{cause:?} arrival_first={arrival_first}"
                        );
                        assert_eq!(started(&harness), 0);
                        Some(tokio::spawn(counterpart))
                    }
                };
                waiter
                    .await
                    .expect("waiter")
                    .expect("removed or handed off");
                if !(cause == Cause::Eof && arrival_first) {
                    assert_eq!(actions_of(&actions), [close_action(cause)], "{cause:?}");
                    let mut byte = [0; 1];
                    let mut buffer = ReadBuf::new(&mut byte);
                    let read = Pin::new(&mut counterpart_peer)
                        .poll_read(&mut Context::from_waker(Waker::noop()), &mut buffer);
                    assert!(
                        buffer.filled().is_empty(),
                        "no bytes from a removed waiter: {read:?}"
                    );
                }
                harness.stop();
                if let Some(task) = counterpart {
                    task.await.expect("counterpart").expect("removed");
                }
                permits_released(&harness);
                hit("020");
            }
        }
    }
}

/// FV-020 and FV-062: W or `sx` passes between the claim and the activation.
/// `sx` earlier than W gives the session deadline; W wins a tie.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_deadline_between_claim_and_activation() {
    const W: u64 = 10_000;
    for sx in [None, Some(4_000), Some(9_999), Some(10_000), Some(11_000)] {
        let due = sx.filter(|sx| *sx < W).unwrap_or(W);
        for total in [1, 3_999, 4_000, 4_001, 9_998, 9_999, 10_000, 10_001, 30_000] {
            for waiter_role in ROLES {
                for lead in [0, total.min(due - 1)] {
                    let harness = Harness::new(8, 4, 8, &[]);
                    harness
                        .settings
                        .change(|settings| settings.timeouts.wait = Duration::from_millis(W));
                    let other = if waiter_role == Role::Viewer {
                        Role::Server
                    } else {
                        Role::Viewer
                    };
                    let (claimer, _claimer_peer, claimer_actions) =
                        join(&harness, other, "123").await;
                    let (mut waiter, _waiter_peer, waiter_actions) =
                        join(&harness, waiter_role, "123").await;
                    if let Some(sx) = sx {
                        bind_ticket(
                            &mut waiter,
                            "123",
                            Some(harness.clock.monotonic() + Duration::from_millis(sx)),
                        );
                    }
                    let waiter_conn = waiter.context.conn_id;
                    let (mut waiter, mut claimer) = (hooked(waiter), hooked(claimer));
                    let jump = {
                        let harness = harness.clone();
                        move || {
                            harness
                                .clock
                                .offset
                                .fetch_add(total - lead, Ordering::Relaxed);
                        }
                    };
                    let viewer = if waiter_role == Role::Viewer {
                        &mut waiter
                    } else {
                        &mut claimer
                    };
                    on_transport(viewer, 1, jump);
                    let waiter = go(&harness, waiter);
                    settle().await;
                    tokio::time::advance(Duration::from_millis(lead)).await;
                    settle().await;
                    let claimer = go(&harness, claimer);
                    settle().await;
                    let case = format!("sx={sx:?} total={total} lead={lead} {waiter_role:?}");
                    if total < due {
                        assert_eq!(started(&harness), 1, "{case}");
                        harness.stop();
                        waiter.await.expect("waiter").expect("handoff");
                        claimer.await.expect("claimer").expect("session");
                    } else {
                        let session_expired = sx.is_some_and(|sx| sx < W);
                        let outcome = claimer.await.expect("claimer");
                        assert!(
                            matches!(
                                (&outcome, session_expired),
                                (Err(RelayDispatchError::WaitingSessionExpired), true)
                                    | (Err(RelayDispatchError::WaitingExpired), false)
                            ),
                            "{case}: {outcome:?}"
                        );
                        waiter.await.expect("waiter").expect("handoff");
                        let action = if session_expired {
                            RelayCloseAction::SessionExpired
                        } else {
                            RelayCloseAction::WaitingExpired
                        };
                        assert_eq!(actions_of(&waiter_actions), [action], "{case}");
                        assert_eq!(actions_of(&claimer_actions), [action], "{case}");
                        assert_eq!(started(&harness), 0, "{case}");
                        assert!(harness.events().iter().any(|event| match event {
                            Event::WaitingRemoved {
                                conn_id,
                                reason: WaitingRemovalReason::SessionExpired,
                                ..
                            } => session_expired && *conn_id == waiter_conn,
                            Event::WaitingExpired { conn_id, .. } =>
                                !session_expired && *conn_id == waiter_conn,
                            _ => false,
                        }));
                    }
                    permits_released(&harness);
                    let expired_in_window = total >= due && lead < due;
                    let tie = sx == Some(W);
                    match (expired_in_window, sx.is_some_and(|sx| sx < W) || tie) {
                        (true, true) => hit("020 020/B1 062 062/B1"),
                        (true, false) => hit("020 020/B1"),
                        (false, _) if sx.is_some() => hit("020 062"),
                        (false, _) => hit("020"),
                    }
                }
            }
        }
    }
}

/// FV-062: a waiter leaves at the first of `sx` and W, with the W reason on a tie.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_waiting_ends_at_the_earlier_deadline() {
    let mut rng = Rng(0x0062);
    let runs = if extended() { 600 } else { 80 };
    for run in 0..runs {
        let w = 1 + rng.below(8) as u64;
        let sx = match run % 4 {
            0 => w,
            1 => 1 + rng.below(w as usize) as u64,
            _ => 1 + rng.below(16) as u64,
        };
        let role = rng.pick(&ROLES);
        let due = sx.min(w);
        let harness = Harness::new(2, 1, 8, &[]);
        harness
            .settings
            .change(|settings| settings.timeouts.wait = Duration::from_secs(w));
        let (mut waiter, _peer, actions) = join(&harness, role, "3").await;
        bind_ticket(
            &mut waiter,
            "3",
            Some(harness.clock.monotonic() + Duration::from_secs(sx)),
        );
        let task = go(&harness, waiter);
        settle().await;
        tokio::time::advance(Duration::from_millis(due * 1_000 - 1)).await;
        settle().await;
        assert_eq!(waiting_conns(&harness).len(), 1, "w={w} sx={sx}");
        tokio::time::advance(Duration::from_millis(2)).await;
        settle().await;
        assert!(waiting_conns(&harness).is_empty(), "w={w} sx={sx}");
        task.await.expect("waiter").expect("removed");
        assert_eq!(
            actions_of(&actions),
            [if sx < w {
                RelayCloseAction::SessionExpired
            } else {
                RelayCloseAction::WaitingExpired
            }],
            "w={w} sx={sx}"
        );
        permits_released(&harness);
        hit(if sx == w { "062 062/B1" } else { "062" });
    }
}

/// Jumps the shared clock to `to` at the `at`-th read of the arriving dispatch.
struct StepClock {
    base: Arc<FakeClock>,
    at: usize,
    to_ms: u64,
    seen: Mutex<Vec<Duration>>,
}

impl Clock for StepClock {
    fn monotonic(&self) -> Duration {
        let mut seen = self.seen.lock().expect("seen");
        if seen.len() == self.at {
            self.base.offset.fetch_add(self.to_ms, Ordering::Relaxed);
        }
        let now = self.base.monotonic();
        seen.push(now);
        now
    }
    fn wall(&self) -> SystemTime {
        self.base.wall()
    }
}

/// FV-062: an arrival whose clock reads cross `sx` and then W never reports the
/// older waiter as timed out: `sx` came first.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_arrival_crossing_both_deadlines_reports_session_expiry() {
    let mut boundary = 0;
    for (sx, w, jump) in [
        (1_000, 2_000, 2_000),
        (1, 2, 5),
        (500, 501, 501),
        (3_000, 9_000, 60_000),
    ] {
        for waiter_role in ROLES {
            for at in 0..6 {
                for ticketed in [false, true] {
                    let harness = Harness::new(4, 2, 8, &[]);
                    harness
                        .settings
                        .change(|settings| settings.timeouts.wait = Duration::from_millis(w));
                    let other = if waiter_role == Role::Viewer {
                        Role::Server
                    } else {
                        Role::Viewer
                    };
                    let (mut incoming, _incoming_peer, _) = join(&harness, other, "123").await;
                    if ticketed {
                        bind_ticket(&mut incoming, "123", Some(Duration::from_secs(3_600)));
                    }
                    let incoming_conn = incoming.context.conn_id;
                    let (mut waiter, _waiter_peer, actions) =
                        join(&harness, waiter_role, "123").await;
                    let start = harness.clock.monotonic();
                    bind_ticket(&mut waiter, "123", Some(start + Duration::from_millis(sx)));
                    let old = waiter.context.conn_id;
                    let waiter = go(&harness, waiter);
                    settle().await;
                    let clock = Arc::new(StepClock {
                        base: harness.clock.clone(),
                        at,
                        to_ms: jump,
                        seen: Mutex::new(Vec::new()),
                    });
                    let arrival = Arc::new(RelayService::new(
                        Policy {
                            mode1_enabled: true,
                            mode2_enabled: true,
                        },
                        harness.settings.clone(),
                        clock.clone(),
                        harness.events.clone(),
                        harness.service.metrics().clone(),
                    ));
                    let mut future: Manual = {
                        let harness = harness.clone();
                        Box::pin(async move { arrival.dispatch(incoming, &harness.runtime).await })
                    };
                    let first = poll_once(&mut future);
                    let removed_in_arrival =
                        waiting_conns(&harness) == [("123".to_owned(), incoming_conn)];
                    let seen = clock.seen.lock().expect("seen").clone();
                    if first.is_pending() {
                        let task = tokio::spawn(future);
                        settle().await;
                        waiter
                            .await
                            .expect("waiter")
                            .expect("removed or handed off");
                        harness.stop();
                        task.await.expect("incoming").expect("incoming cleanup");
                    } else {
                        waiter.await.expect("waiter").expect("handoff");
                    }
                    let events = harness.events();
                    let expired: Vec<_> = events
                        .iter()
                        .filter_map(|event| match event {
                            Event::WaitingRemoved {
                                conn_id, reason, ..
                            } if *conn_id == old => Some(Some(*reason)),
                            Event::WaitingExpired { conn_id, .. } if *conn_id == old => Some(None),
                            _ => None,
                        })
                        .collect();
                    let case = format!("sx={sx} w={w} at={at} ticketed={ticketed}");
                    if expired.is_empty() {
                        // Only a jump after the second read may be too late.
                        assert!(at > 1, "{case}: crossed during arrival, not removed");
                        assert_eq!(started(&harness), 1, "{case}");
                    } else {
                        assert_eq!(started(&harness), 0, "{case}");
                        assert_eq!(
                            expired,
                            [Some(WaitingRemovalReason::SessionExpired)],
                            "{case}"
                        );
                        assert_eq!(
                            actions_of(&actions),
                            [RelayCloseAction::SessionExpired],
                            "{case}"
                        );
                    }
                    permits_released(&harness);
                    let deadline = start + Duration::from_millis(sx);
                    if removed_in_arrival
                        && seen.first().is_some_and(|read| *read < deadline)
                        && seen
                            .iter()
                            .any(|read| *read >= start + Duration::from_millis(w))
                    {
                        boundary += 1;
                        hit("062 062/B2");
                    } else {
                        hit("062");
                    }
                }
            }
        }
    }
    assert!(boundary > 0, "no arrival crossed both deadlines");
}

struct CountingWaker(AtomicUsize);

impl std::task::Wake for CountingWaker {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// FV-021: a sleeping owner is woken by expiry, a deny flag, and shutdown.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_owner_is_woken_for_every_removal_cause() {
    #[derive(Clone, Copy, Debug)]
    enum Trigger {
        Wait(u64),
        SessionDeadline(u64),
        Deny,
        Shutdown(u64),
        Fatal,
    }
    let triggers = [
        Trigger::Wait(1),
        Trigger::Wait(10),
        Trigger::SessionDeadline(3),
        Trigger::Deny,
        Trigger::Shutdown(0),
        Trigger::Shutdown(10),
        Trigger::Fatal,
    ];
    for trigger in triggers {
        for role in ROLES {
            let harness = Harness::new(4, 2, 8, &[]);
            let wait = match trigger {
                Trigger::Wait(secs) => secs,
                _ => 60,
            };
            harness
                .settings
                .change(|settings| settings.timeouts.wait = Duration::from_secs(wait));
            let (mut waiter, _peer, actions) = join(&harness, role, "8").await;
            if let Trigger::SessionDeadline(secs) = trigger {
                bind_ticket(
                    &mut waiter,
                    "8",
                    Some(harness.clock.monotonic() + Duration::from_secs(secs)),
                );
            }
            let mut future = manual(&harness, waiter);
            let wakes = Arc::new(CountingWaker(AtomicUsize::new(0)));
            let waker = Waker::from(wakes.clone());
            let mut context = Context::from_waker(&waker);
            assert!(future.as_mut().poll(&mut context).is_pending());
            settle().await;
            assert_eq!(wakes.0.load(Ordering::SeqCst), 0, "{trigger:?} sleeps");
            let action = match trigger {
                Trigger::Wait(secs) | Trigger::SessionDeadline(secs) => {
                    tokio::time::advance(Duration::from_millis(secs * 1_000 - 1)).await;
                    settle().await;
                    assert_eq!(wakes.0.load(Ordering::SeqCst), 0, "{trigger:?} early");
                    tokio::time::advance(Duration::from_millis(2)).await;
                    settle().await;
                    if matches!(trigger, Trigger::Wait(_)) {
                        RelayCloseAction::WaitingExpired
                    } else {
                        RelayCloseAction::SessionExpired
                    }
                }
                Trigger::Deny => {
                    harness
                        .settings
                        .change(|settings| settings.relay.deny = deny_fixture_peer());
                    harness.runtime.close_denied(harness.clock.as_ref());
                    RelayCloseAction::IpDenied
                }
                Trigger::Shutdown(grace) => {
                    harness
                        .service
                        .request_shutdown(&harness.runtime, Duration::from_secs(grace));
                    RelayCloseAction::ServerShutdown
                }
                Trigger::Fatal => {
                    harness.service.request_fatal_shutdown(
                        &harness.runtime,
                        Duration::from_secs(10),
                        "listener".to_owned(),
                    );
                    RelayCloseAction::ServerShutdown
                }
            };
            assert!(
                wakes.0.load(Ordering::SeqCst) > 0,
                "{trigger:?} woke nobody"
            );
            let outcome = future.as_mut().poll(&mut context);
            assert!(
                matches!(outcome, Poll::Ready(Ok(()))),
                "{trigger:?}: {outcome:?}"
            );
            assert_eq!(actions_of(&actions), [action], "{trigger:?}");
            assert!(waiting_conns(&harness).is_empty());
            permits_released(&harness);
            hit("021 021/B1");
        }
    }
}

/// FV-022: a failed pair that is still closing is cleaned up late, while the next
/// pair of the same ID waits, is claimed, or runs.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_late_cleanup_leaves_the_new_reservation() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum When {
        Waiting,
        Claimed,
        Active,
    }
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum How {
        Drop,
        Complete,
    }
    type Old = Arc<Mutex<[Option<Manual>; 2]>>;
    fn finish(harness: &Harness, old: &Old, which: usize, how: How, session_expired: bool) {
        let Some(mut future) = old.lock().expect("old")[which].take() else {
            return;
        };
        if how == How::Complete {
            if which == 1 {
                // Past E, so the blocked close of the failed pair gives up.
                harness.clock.offset.fetch_add(2_000, Ordering::Relaxed);
            }
            let outcome = poll_once(&mut future);
            match which {
                0 => assert!(matches!(outcome, Poll::Ready(Ok(()))), "{outcome:?}"),
                _ => assert!(
                    matches!(
                        (&outcome, session_expired),
                        (
                            Poll::Ready(Err(RelayDispatchError::WaitingSessionExpired)),
                            true
                        ) | (Poll::Ready(Err(RelayDispatchError::WaitingExpired)), false)
                    ),
                    "{outcome:?}"
                ),
            }
        }
    }
    let points = [When::Waiting, When::Claimed, When::Active];
    let methods = [How::Drop, How::Complete];
    for session_expired in [false, true] {
        for new_waiter in ROLES {
            for (wait_at, claim_at) in points
                .iter()
                .flat_map(|a| points.iter().map(move |b| (*a, *b)))
            {
                for (wait_how, claim_how) in methods
                    .iter()
                    .flat_map(|a| methods.iter().map(move |b| (*a, *b)))
                {
                    let harness = Harness::new(8, 4, 8, &[]);
                    harness
                        .settings
                        .change(|settings| settings.timeouts.wait = Duration::from_secs(10));
                    let (mut old_viewer, _v_peer, _) = harness
                        .prepare_with_options(Role::Viewer, "ID:6", b"", true, None)
                        .await;
                    let (old_server, _s_peer, _) = harness
                        .prepare_with_options(Role::Server, "ID:6", b"", true, None)
                        .await;
                    if session_expired {
                        bind_ticket(
                            &mut old_viewer,
                            "6",
                            Some(harness.clock.monotonic() + Duration::from_secs(4)),
                        );
                    }
                    let mut old_viewer = hooked(old_viewer);
                    let jump = if session_expired { 4_000 } else { 10_000 };
                    {
                        let harness = harness.clone();
                        on_transport(&mut old_viewer, 1, move || {
                            harness.clock.offset.fetch_add(jump, Ordering::Relaxed);
                        });
                    }
                    let old: Old = Arc::default();
                    let mut waiting = manual(&harness, old_viewer);
                    assert!(poll_once(&mut waiting).is_pending());
                    let mut claiming = manual(&harness, old_server);
                    assert!(poll_once(&mut claiming).is_pending(), "close is blocked");
                    *old.lock().expect("old") = [Some(waiting), Some(claiming)];
                    assert_eq!(started(&harness), 0);

                    let other = if new_waiter == Role::Viewer {
                        Role::Server
                    } else {
                        Role::Viewer
                    };
                    let (first, mut first_peer, _) = join(&harness, new_waiter, "6").await;
                    let (second, mut second_peer, _) = join(&harness, other, "6").await;
                    let ids = pair_of((new_waiter, first.context.conn_id), second.context.conn_id);
                    let (mut first, mut second) = (hooked(first), hooked(second));
                    let viewer = if new_waiter == Role::Viewer {
                        &mut first
                    } else {
                        &mut second
                    };
                    {
                        let (harness, old) = (harness.clone(), old.clone());
                        on_transport(viewer, 1, move || {
                            for (which, at, how) in
                                [(0, wait_at, wait_how), (1, claim_at, claim_how)]
                            {
                                if at == When::Claimed {
                                    finish(&harness, &old, which, how, session_expired);
                                }
                            }
                        });
                    }
                    let first = go(&harness, first);
                    settle().await;
                    for (which, at, how) in [(0, wait_at, wait_how), (1, claim_at, claim_how)] {
                        if at == When::Waiting {
                            finish(&harness, &old, which, how, session_expired);
                        }
                    }
                    assert_eq!(waiting_conns(&harness).len(), 1, "new waiter kept");
                    assert_eq!(harness.waiting.current(), 1);
                    let second = go(&harness, second);
                    settle().await;
                    for (which, at, how) in [(0, wait_at, wait_how), (1, claim_at, claim_how)] {
                        if at == When::Active {
                            finish(&harness, &old, which, how, session_expired);
                        }
                    }
                    let pairs = active_pairs(&harness);
                    let case = format!("{wait_at:?}/{wait_how:?} {claim_at:?}/{claim_how:?}");
                    assert_eq!(pairs.len(), 1, "{case}");
                    assert_eq!((pairs[0].1, pairs[0].2), (ids.0, Some(ids.1)), "{case}");
                    let (third, _third_peer, _) = join(&harness, Role::Server, "6").await;
                    assert!(
                        denied_duplicate(&go(&harness, third).await.expect("third")),
                        "{case}"
                    );
                    carries(&mut first_peer, &mut second_peer, b"new").await;
                    harness.stop();
                    first.await.expect("first").expect("pair");
                    second.await.expect("second").expect("pair");
                    permits_released(&harness);
                    if wait_at == When::Active && claim_at == When::Active {
                        hit("022");
                    } else {
                        hit("022 022/B1");
                    }
                }
            }
        }
    }
}

/// FV-022: the owner of a waiter that a later arrival removed is cleaned up only
/// after the arrival registered under the same ID.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_removed_waiter_guard_keeps_the_next_waiter() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Reason {
        Wait,
        SessionDeadline,
        Deny,
    }
    for reason in [Reason::Wait, Reason::SessionDeadline, Reason::Deny] {
        for old_role in ROLES {
            for new_role in ROLES {
                for dropped in [false, true] {
                    let harness = Harness::new(4, 2, 8, &[]);
                    let (mut old, _old_peer, old_actions) = join(&harness, old_role, "6").await;
                    if reason == Reason::SessionDeadline {
                        bind_ticket(
                            &mut old,
                            "6",
                            Some(harness.clock.monotonic() + Duration::from_secs(2)),
                        );
                    }
                    let (mut new, _new_peer, _) = join(&harness, new_role, "6").await;
                    new.context.peer_ip = address(ELSEWHERE);
                    let new_conn = new.context.conn_id;
                    let mut old = manual(&harness, old);
                    assert!(poll_once(&mut old).is_pending());
                    match reason {
                        Reason::Wait => {
                            harness.clock.offset.fetch_add(5_000, Ordering::Relaxed);
                        }
                        Reason::SessionDeadline => {
                            harness.clock.offset.fetch_add(2_000, Ordering::Relaxed);
                        }
                        Reason::Deny => harness
                            .settings
                            .change(|settings| settings.relay.deny = deny_fixture_peer()),
                    }
                    let new = go(&harness, new);
                    settle().await;
                    let expected = [("6".to_owned(), new_conn)];
                    assert_eq!(waiting_conns(&harness), expected, "{reason:?}");
                    assert_eq!(
                        actions_of(&old_actions),
                        [match reason {
                            Reason::Wait => RelayCloseAction::WaitingExpired,
                            Reason::SessionDeadline => RelayCloseAction::SessionExpired,
                            Reason::Deny => RelayCloseAction::IpDenied,
                        }]
                    );
                    if dropped {
                        drop(old);
                    } else {
                        assert!(matches!(poll_once(&mut old), Poll::Ready(Ok(()))));
                    }
                    assert_eq!(waiting_conns(&harness), expected, "{reason:?} {dropped}");
                    assert_eq!(harness.waiting.current(), 1);
                    harness.stop();
                    new.await.expect("new").expect("shutdown");
                    permits_released(&harness);
                    hit("022 022/B1");
                }
            }
        }
    }
}

/// FV-026 and FV-234: the reload service publishes the list and the registry is
/// reached through the same commit, also from inside a claim window.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_reload_publication_reaches_the_registry() {
    struct NoFiles;
    impl crate::reload::ports::ReloadFileStore for NoFiles {
        fn read(&self, _: &std::path::Path) -> io::Result<Vec<u8>> {
            Err(io::ErrorKind::NotFound.into())
        }
    }
    struct NoTls;
    impl crate::reload::ports::ReloadTlsStore<u32> for NoTls {
        fn build(&self, _: &[u8], _: &[u8]) -> Result<u32, crate::reload::ports::TlsBuildError> {
            Ok(1)
        }
    }
    for window in [false, true] {
        for denied_role in [None, Some(Role::Viewer), Some(Role::Server)] {
            for waiter_denied in [false, true] {
                let harness = Harness::new(16, 8, 8, &[]);
                let settings = harness.settings.0.read().expect("settings").clone();
                let candidate = |settings| crate::reload::ConfigCandidate {
                    settings,
                    presence: Default::default(),
                };
                let cell = Arc::new(crate::reload::snapshot::Cell::new(
                    crate::reload::snapshot::ReloadSnapshot::new(
                        candidate(settings.clone()),
                        None::<u32>,
                        None,
                    ),
                ));
                let service = Arc::new(RelayService::new(
                    Policy {
                        mode1_enabled: true,
                        mode2_enabled: true,
                    },
                    cell.clone(),
                    harness.clock.clone(),
                    harness.events.clone(),
                    harness.service.metrics().clone(),
                ));
                let runtime = Arc::new(RelayRuntime::new(
                    FakeTargetGateway {
                        resolved: Mutex::new(Ok(Vec::new())),
                        resolve_delay: Mutex::new(Duration::ZERO),
                        attempts: Mutex::new(VecDeque::new()),
                        calls: Mutex::new(Vec::new()),
                        names: Mutex::new(Vec::new()),
                    },
                    Arc::new(StubIdSources),
                    Arc::new(StubIdSources),
                    harness.budget.clone(),
                    harness.waiting.clone(),
                    RelayRuntimeConfig { recent_closed: 2 },
                    cell.clone(),
                ));
                let mut reload = crate::reload::service::ReloadService::new(
                    candidate(settings.clone()),
                    cell.clone(),
                    Arc::new(NoFiles),
                    Arc::new(NoTls),
                    Arc::new(crate::reload::ticket_keys::FakeTicketKeys),
                    harness.events.clone(),
                );
                reload.attach_deny_control(runtime.clone(), harness.clock.clone());
                let reload = Arc::new(Mutex::new(reload));
                let publish = {
                    let (reload, settings) = (reload.clone(), settings.clone());
                    move || {
                        let mut next = settings;
                        next.relay.deny = deny_list(&["198.51.100.0/24"]);
                        reload.lock().expect("reload").handle_config(
                            Ok(candidate(next)),
                            &|| true,
                            SystemTime::UNIX_EPOCH,
                        );
                    }
                };
                let run = |prepared| {
                    let (service, runtime): (Arc<RelayService>, Arc<RelayRuntime<_>>) =
                        (service.clone(), runtime.clone());
                    tokio::spawn(
                        async move { service.dispatch::<Hooked, _>(prepared, &runtime).await },
                    )
                };
                let client = |denied: bool| Client {
                    peer_denied: denied,
                    forwarded_denied: None,
                };
                let (mut lone, _lone_peer, lone_actions) = join(&harness, Role::Server, "1").await;
                client(waiter_denied).apply(&mut lone.context, 1);
                let lone_conn = lone.context.conn_id;
                let lone = run(hooked(lone));
                let (mut viewer, _v_peer, v_actions) = join(&harness, Role::Viewer, "2").await;
                let (mut server, _s_peer, s_actions) = join(&harness, Role::Server, "2").await;
                client(denied_role == Some(Role::Viewer)).apply(&mut viewer.context, 2);
                client(denied_role == Some(Role::Server)).apply(&mut server.context, 3);
                let mut viewer = hooked(viewer);
                if window {
                    on_transport(&mut viewer, 1, publish.clone());
                }
                let viewer = run(viewer);
                settle().await;
                let server = run(hooked(server));
                settle().await;
                if !window {
                    publish();
                }
                settle().await;
                tokio::time::advance(Duration::from_secs(3)).await;
                settle().await;
                let snapshot = runtime.snapshot(harness.clock.as_ref());
                assert_eq!(
                    snapshot
                        .waiting
                        .iter()
                        .any(|entry| entry.context.conn_id == lone_conn),
                    !waiter_denied
                );
                assert_eq!(snapshot.active.len(), usize::from(denied_role.is_none()));
                for actions in [&v_actions, &s_actions] {
                    assert_eq!(
                        actions_of(actions).contains(&RelayCloseAction::IpDenied),
                        denied_role.is_some(),
                        "window={window} {denied_role:?}"
                    );
                }
                if waiter_denied {
                    assert_eq!(actions_of(&lone_actions), [RelayCloseAction::IpDenied]);
                } else {
                    assert!(actions_of(&lone_actions).is_empty());
                }
                service.request_shutdown(&runtime, Duration::ZERO);
                for task in [lone, viewer, server] {
                    task.await.expect("task").expect("cleanup");
                }
                permits_released(&harness);
                assert_eq!(runtime.lock().matching.iter().count(), 0);
                hit(if window && denied_role.is_some() {
                    "026 026/B1 234 234/B1"
                } else {
                    "026 234"
                });
            }
        }
    }
}

/// FV-023: every reconnection of an ID gets a new session ID, and late requests
/// with an older one touch nothing.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_reconnection_gets_a_new_session_id() {
    let mut rng = Rng(0x0023);
    let cycles = if extended() { 60 } else { 12 };
    let harness = Harness::new(8, 4, 8, &[]);
    let relay = RelayId::parse("55").expect("id");
    let mut old: Vec<Id> = Vec::new();
    for cycle in 0..cycles {
        let waiter_role = rng.pick(&ROLES);
        let other = if waiter_role == Role::Viewer {
            Role::Server
        } else {
            Role::Viewer
        };
        let (first, mut first_peer, _) = join(&harness, waiter_role, "55").await;
        let (second, mut second_peer, _) = join(&harness, other, "55").await;
        let first = go(&harness, first);
        settle().await;
        let second = go(&harness, second);
        settle().await;
        let pairs = active_pairs(&harness);
        assert_eq!(pairs.len(), 1, "cycle {cycle}");
        let current = pairs[0].0.clone();
        assert!(!old.contains(&current), "session ID reused");
        for previous in &old {
            assert!(
                harness
                    .runtime
                    .request_terminate(
                        previous.as_str(),
                        Name::parse("alice").expect("account"),
                        address("192.0.2.9"),
                        harness.clock.as_ref(),
                        harness.events.as_ref(),
                    )
                    .is_none()
            );
            {
                let mut state = harness.runtime.lock();
                assert!(!state.matching.begin_closing(&relay, previous));
                assert!(!state.matching.release(&relay, previous));
            }
            assert_eq!(active_pairs(&harness), pairs);
            assert_eq!(
                harness.snapshot().active[0].state,
                vnc_relay_domain::session::State::Active
            );
            assert!(matches!(
                harness.runtime.lock().matching.get(&relay),
                Some(IdOccupancy::Session { session_id, .. }) if *session_id == current
            ));
        }
        carries(&mut first_peer, &mut second_peer, b"current").await;
        hit(if old.is_empty() { "023" } else { "023 023/B1" });
        old.push(current.clone());
        match rng.below(3) {
            0 => {
                // The owner task is cancelled: its guard releases the ID.
                second.abort();
                first.await.expect("waiter").expect("handoff");
                assert!(second.await.expect_err("aborted").is_cancelled());
            }
            1 => {
                let ticket = harness.runtime.request_terminate(
                    current.as_str(),
                    Name::parse("alice").expect("account"),
                    address("192.0.2.9"),
                    harness.clock.as_ref(),
                    harness.events.as_ref(),
                );
                assert!(ticket.expect("live").initiated);
                first.await.expect("waiter").expect("handoff");
                second.await.expect("session").expect("terminated");
            }
            _ => {
                drop(first_peer);
                drop(second_peer);
                first.await.expect("waiter").expect("handoff");
                tokio::time::advance(Duration::from_secs(5)).await;
                second.await.expect("session").expect("closed");
            }
        }
        settle().await;
        permits_released(&harness);
    }
}

/// FV-024: bytes read while waiting plus later bytes stay within B and reach the
/// counterpart once, in order.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_prefetch_stays_within_b_and_keeps_order() {
    fn data(seed: usize, len: usize) -> Vec<u8> {
        (0..len).map(|index| (seed + index * 7) as u8).collect()
    }
    fn nothing_more(peer: &mut DuplexStream) {
        let mut byte = [0; 1];
        let mut buffer = ReadBuf::new(&mut byte);
        let read = Pin::new(peer).poll_read(&mut Context::from_waker(Waker::noop()), &mut buffer);
        assert!(read.is_pending(), "unexpected extra bytes or EOF: {read:?}");
    }
    let mut rng = Rng(0x0024);
    let buffers: &[usize] = if extended() {
        &[1, 2, 3, 7, 8, 16, 31, 64, 127, 256]
    } else {
        &[1, 2, 7, 16, 64]
    };
    for &b in buffers {
        for waiter_role in ROLES {
            for head in [0, 1, b - 1, b, b + 3] {
                for later in [0, 1, b, 3 * b] {
                    let harness = Harness::new(4, 2, b, &[]);
                    let other = if waiter_role == Role::Viewer {
                        Role::Server
                    } else {
                        Role::Viewer
                    };
                    let first = data(1, head);
                    let second = data(101, later);
                    let (waiter, mut waiter_peer, _) =
                        harness.prepare(waiter_role, "ID:4", &first).await;
                    let stored = waiter.trailing_bytes().len();
                    assert!(stored <= b, "initial read within B");
                    let waiter = hooked(waiter);
                    let read = waiter.stream.read.clone();
                    let waiter = go(&harness, waiter);
                    settle().await;
                    let mut sent = 0;
                    while sent < later {
                        let chunk = (1 + rng.below(b + 1)).min(later - sent);
                        waiter_peer
                            .write_all(&second[sent..sent + chunk])
                            .await
                            .expect("send while waiting");
                        sent += chunk;
                        settle().await;
                        assert!(stored + read.load(Ordering::SeqCst) <= b, "b={b}");
                    }
                    assert!(stored + read.load(Ordering::SeqCst) <= b, "b={b}");
                    assert_eq!(waiting_conns(&harness).len(), 1);
                    let reply_head = data(201, rng.below(b + 1));
                    let (incoming, mut incoming_peer, _) =
                        harness.prepare(other, "ID:4", &reply_head).await;
                    let incoming = go(&harness, incoming);
                    settle().await;
                    assert_eq!(started(&harness), 1);
                    let tail = data(51, 1 + rng.below(b + 1));
                    let reply_tail = data(151, 1 + rng.below(b + 1));
                    waiter_peer.write_all(&tail).await.expect("tail");
                    incoming_peer
                        .write_all(&reply_tail)
                        .await
                        .expect("reply tail");
                    let expected = [first, second, tail].concat();
                    let reply = [reply_head, reply_tail].concat();
                    for (peer, expected) in
                        [(&mut incoming_peer, expected), (&mut waiter_peer, reply)]
                    {
                        let mut got = vec![0; expected.len()];
                        tokio::time::timeout(Duration::from_secs(1), peer.read_exact(&mut got))
                            .await
                            .expect("all bytes arrive")
                            .expect("read");
                        assert_eq!(got, expected, "b={b} head={head} later={later}");
                        settle().await;
                        nothing_more(peer);
                    }
                    harness.stop();
                    waiter.await.expect("waiter").expect("handoff");
                    incoming.await.expect("incoming").expect("session");
                    permits_released(&harness);
                    hit(if stored == b { "024 024/B1" } else { "024" });
                }
            }
        }
    }
}

/// The client address of a generated connection and whether the list covers it.
#[derive(Clone, Copy, Debug)]
struct Client {
    peer_denied: bool,
    forwarded_denied: Option<bool>,
}

impl Client {
    fn random(rng: &mut Rng) -> Self {
        Self {
            peer_denied: rng.below(3) == 0,
            forwarded_denied: rng.pick(&[None, None, Some(false), Some(true)]),
        }
    }

    fn all() -> [Self; 6] {
        [false, true]
            .into_iter()
            .flat_map(|peer_denied| {
                [None, Some(false), Some(true)].map(|forwarded_denied| Self {
                    peer_denied,
                    forwarded_denied,
                })
            })
            .collect::<Vec<_>>()
            .try_into()
            .expect("six kinds")
    }

    fn denied(self) -> bool {
        self.forwarded_denied.unwrap_or(self.peer_denied)
    }

    /// The proxy and the forwarded address disagree.
    fn split(self) -> bool {
        self.forwarded_denied
            .is_some_and(|forwarded| forwarded != self.peer_denied)
    }

    fn apply(self, context: &mut ConnectionContext, host: u8) {
        let ip = |denied: bool, host: u8| {
            address(&format!(
                "{}.{host}",
                if denied { "198.51.100" } else { "203.0.113" }
            ))
        };
        context.peer_ip = ip(self.peer_denied, host);
        context.forwarded_ip = self.forwarded_denied.map(|denied| ip(denied, host));
    }
}

fn deny_list(items: &[&str]) -> vnc_relay_domain::deny_list::DenyList {
    vnc_relay_domain::deny_list::DenyList::new(
        items
            .iter()
            .map(|text| {
                let item = vnc_relay_domain::allow_list::IpItem::parse(text).expect("deny item");
                vnc_relay_domain::deny_list::DenyEntry::new((*text).to_owned(), item)
            })
            .collect(),
    )
}

/// FV-025: a registration reads the current list for both sides, also before the
/// list was applied to the existing waiter.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_denied_sides_never_match_at_registration() {
    for waiter_client in Client::all() {
        for incoming_client in Client::all() {
            for waiter_role in ROLES {
                for same_role in [false, true] {
                    for applied in [false, true] {
                        let harness = Harness::new(4, 2, 8, &[]);
                        let other = if (waiter_role == Role::Viewer) != same_role {
                            Role::Server
                        } else {
                            Role::Viewer
                        };
                        let (mut waiter, _w_peer, waiter_actions) =
                            join(&harness, waiter_role, "2").await;
                        waiter_client.apply(&mut waiter.context, 1);
                        let waiter_conn = waiter.context.conn_id;
                        let (mut incoming, _i_peer, incoming_actions) =
                            join(&harness, other, "2").await;
                        incoming_client.apply(&mut incoming.context, 2);
                        let incoming_conn = incoming.context.conn_id;
                        let waiter = go(&harness, waiter);
                        settle().await;
                        harness.settings.change(|settings| {
                            settings.relay.deny = deny_list(&["198.51.100.0/24"]);
                        });
                        if applied {
                            harness.runtime.close_denied(harness.clock.as_ref());
                            settle().await;
                        }
                        let incoming = go(&harness, incoming);
                        settle().await;
                        let case = format!(
                            "{waiter_client:?} {incoming_client:?} same={same_role} applied={applied}"
                        );
                        let mut kept = vec![("2".to_owned(), waiter_conn)];
                        let mut tasks = vec![];
                        if incoming_client.denied() {
                            let outcome = incoming.await.expect("incoming");
                            assert!(
                                matches!(
                                    outcome,
                                    Err(RelayDispatchError::Rejected(RejectReason::IpDenied))
                                ),
                                "{case}: {outcome:?}"
                            );
                            assert_eq!(actions_of(&incoming_actions), [RelayCloseAction::IpDenied]);
                            assert_eq!(started(&harness), 0, "{case}");
                            if applied && waiter_client.denied() {
                                kept.clear();
                            }
                            assert_eq!(waiting_conns(&harness), kept, "{case}");
                            tasks.push(waiter);
                        } else if waiter_client.denied() {
                            assert_eq!(started(&harness), 0, "{case}");
                            assert_eq!(
                                waiting_conns(&harness),
                                [("2".to_owned(), incoming_conn)],
                                "{case}"
                            );
                            waiter.await.expect("waiter").expect("removed");
                            assert_eq!(actions_of(&waiter_actions), [RelayCloseAction::IpDenied]);
                            tasks.push(incoming);
                        } else if same_role {
                            assert!(denied_duplicate(&incoming.await.expect("incoming")));
                            assert_eq!(waiting_conns(&harness), kept, "{case}");
                            tasks.push(waiter);
                        } else {
                            assert_eq!(started(&harness), 1, "{case}");
                            tasks.push(waiter);
                            tasks.push(incoming);
                        }
                        harness.stop();
                        for task in tasks {
                            task.await.expect("task").expect("cleanup");
                        }
                        permits_released(&harness);
                        if waiter_client.denied() && !incoming_client.denied() && !applied {
                            hit("025 025/B1");
                        } else {
                            hit("025");
                        }
                    }
                }
            }
        }
    }
}

fn raw_connection(
    harness: &Harness,
    role: Role,
) -> (FakeRelayStream, ConnectionContext, DuplexStream, Actions) {
    let (stream, peer) = tokio::io::duplex(4096);
    let actions = Actions::default();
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
    let peer_addr: SocketAddr = "192.0.2.2:12345".parse().expect("fixture address");
    let context = ConnectionContext {
        conn_id: ConnId::next(),
        entry_point: entry_point(role, Transport::Tcp),
        peer_ip: PeerIp::new(peer_addr.ip()),
        forwarded_ip: None,
        peer_addr,
        accepted_wall: harness.clock.wall(),
        accepted_at: harness.clock.monotonic(),
        exchange_at: harness.clock.monotonic(),
        buffer_bytes: 8,
        handshake: Duration::from_secs(10),
    };
    (stream, context, peer, actions)
}

fn request_bytes(text: &str) -> Vec<u8> {
    let mut bytes = vec![0; HANDSHAKE_REQUEST_LEN];
    bytes[..text.len()].copy_from_slice(text.as_bytes());
    bytes
}

/// FV-028: a list published while the initial exchange is in progress, or after
/// it, refuses the registration.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_denied_after_upgrade_is_refused_without_waiting() {
    for split in [0, 1, 2, 125, 249, 250] {
        for role in ROLES {
            for applied in [false, true] {
                for with_waiter in [false, true] {
                    let harness = Harness::new(4, 2, 8, &[]);
                    let other = if role == Role::Viewer {
                        Role::Server
                    } else {
                        Role::Viewer
                    };
                    let mut kept = None;
                    if with_waiter {
                        let (mut waiter, peer, _) = join(&harness, other, "3").await;
                        waiter.context.peer_ip = address(ELSEWHERE);
                        let conn = waiter.context.conn_id;
                        kept = Some((conn, go(&harness, waiter), peer));
                        settle().await;
                    }
                    let (stream, context, mut peer, actions) = raw_connection(&harness, role);
                    let permit = harness.budget.try_acquire(4).expect("L");
                    let exchange = {
                        let harness = harness.clone();
                        tokio::spawn(async move {
                            let lifecycle = harness.runtime.lifecycle();
                            harness
                                .service
                                .handle_connection(stream, context, None, permit, lifecycle)
                                .await
                        })
                    };
                    let request = request_bytes("ID:3");
                    peer.write_all(&request[..split]).await.expect("first part");
                    settle().await;
                    let publish = || {
                        harness
                            .settings
                            .change(|settings| settings.relay.deny = deny_fixture_peer());
                        if applied {
                            harness.runtime.close_denied(harness.clock.as_ref());
                        }
                    };
                    if split < request.len() {
                        publish();
                        peer.write_all(&request[split..]).await.expect("rest");
                    }
                    let prepared = exchange.await.expect("exchange").expect("request read");
                    if split == request.len() {
                        publish();
                    }
                    let outcome = go(&harness, prepared).await.expect("dispatch");
                    assert!(
                        matches!(
                            outcome,
                            Err(RelayDispatchError::Rejected(RejectReason::IpDenied))
                        ),
                        "{outcome:?}"
                    );
                    assert_eq!(actions_of(&actions), [RelayCloseAction::IpDenied]);
                    if role == Role::Viewer {
                        // A Mode I request of a denied client never dials out.
                        let (direct, _direct_peer, direct_actions) =
                            harness.prepare(Role::Viewer, "192.0.2.10:5900", b"").await;
                        let outcome = go(&harness, direct).await.expect("mode I");
                        assert!(
                            matches!(
                                outcome,
                                Err(RelayDispatchError::Rejected(RejectReason::IpDenied))
                            ),
                            "{outcome:?}"
                        );
                        assert_eq!(actions_of(&direct_actions), [RelayCloseAction::IpDenied]);
                        assert!(
                            harness
                                .runtime
                                .connector
                                .calls
                                .lock()
                                .expect("calls")
                                .is_empty()
                        );
                    }
                    assert_eq!(started(&harness), 0);
                    let expected: Vec<_> = kept
                        .iter()
                        .map(|(conn, _, _)| ("3".to_owned(), *conn))
                        .collect();
                    assert_eq!(waiting_conns(&harness), expected);
                    assert_eq!(harness.waiting.current() as usize, expected.len());
                    assert!(harness.events().iter().any(|event| matches!(
                        event,
                        Event::RegistrationRejected {
                            conn_id,
                            reason: RejectReason::IpDenied,
                            ..
                        } if *conn_id == context.conn_id
                    )));
                    harness.stop();
                    if let Some((_, task, _)) = kept {
                        task.await.expect("waiter").expect("removed");
                    }
                    permits_released(&harness);
                    hit("028 028/B1");
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Late {
    /// The list is published between a match claim and its activation.
    Claimed,
    /// Published while a Mode I connect is in flight.
    Connecting,
    /// Published after the connect finished, before activation.
    Connected,
    /// Published while a waiter's peer EOF is not yet observed.
    LeavingWaiter,
}

struct Session {
    viewer: Client,
    server: Option<Client>,
    conns: (ConnId, Option<ConnId>),
    actions: Vec<Actions>,
    tasks: Vec<Task>,
    _peers: Vec<DuplexStream>,
}

async fn mode_two(
    harness: &Arc<Harness>,
    rid: &str,
    viewer: Client,
    server: Client,
    host: u8,
    hook: Option<Hook>,
) -> Session {
    let (mut one, one_peer, one_actions) = join(harness, Role::Viewer, rid).await;
    let (mut two, two_peer, two_actions) = join(harness, Role::Server, rid).await;
    viewer.apply(&mut one.context, host);
    server.apply(&mut two.context, host + 1);
    let conns = (one.context.conn_id, Some(two.context.conn_id));
    let mut one = hooked(one);
    if let Some(hook) = hook {
        on_transport(&mut one, 1, hook);
    }
    let one = go(harness, one);
    settle().await;
    let two = go(harness, two);
    settle().await;
    Session {
        viewer,
        server: Some(server),
        conns,
        actions: vec![one_actions, two_actions],
        tasks: vec![one, two],
        _peers: vec![one_peer, two_peer],
    }
}

async fn mode_one(
    harness: &Arc<Harness>,
    viewer: Client,
    host: u8,
    delay: Duration,
    hook: Option<(u32, Hook)>,
) -> Session {
    let (stream, target_peer) = tokio::io::duplex(4096);
    let target_actions = Actions::default();
    harness
        .runtime
        .connector
        .attempts
        .lock()
        .expect("attempts")
        .push_back(Attempt {
            delay,
            result: Ok(FakeRelayStream {
                stream,
                actions: target_actions.clone(),
                failure: None,
                block_close: false,
                on_drop: None,
                eof_signal: None,
                panic_after_eof: None,
                jump_on_data: None,
            }),
        });
    let (mut connection, peer, actions) =
        harness.prepare(Role::Viewer, "192.0.2.10:5900", b"").await;
    viewer.apply(&mut connection.context, host);
    let conns = (connection.context.conn_id, None);
    let mut connection = hooked(connection);
    if let Some((nth, hook)) = hook {
        on_transport(&mut connection, nth, hook);
    }
    let task = go(harness, connection);
    settle().await;
    Session {
        viewer,
        server: None,
        conns,
        actions: vec![actions, target_actions],
        tasks: vec![task],
        _peers: vec![peer, target_peer],
    }
}

/// FV-026, 027, 234: after a list replacement every covered waiter and session is
/// told to close, including the ones that activate during the replacement, and
/// nothing else closes. Proxy and Mode I target addresses do not count.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_deny_replacement_closes_exactly_the_denied_clients() {
    let mut rng = Rng(0x0026_0027_0234);
    let runs = if extended() { 1_200 } else { 160 };
    let lates = [
        Late::Claimed,
        Late::Connecting,
        Late::Connected,
        Late::LeavingWaiter,
    ];
    for run in 0..runs {
        let late = lates[run % lates.len()];
        let target_denied = (run / 4) % 2 == 0;
        let force_late = (run / 8) % 2 == 0;
        let harness = Harness::new(64, 16, 8, &["192.0.2.10:5900"]);
        harness
            .settings
            .change(|settings| settings.timeouts.wait = Duration::from_secs(600));
        let publish = {
            let harness = harness.clone();
            move || {
                let mut items = vec!["198.51.100.0/24"];
                if target_denied {
                    items.push("192.0.2.10");
                }
                harness
                    .settings
                    .change(|settings| settings.relay.deny = deny_list(&items));
                harness.runtime.close_denied(harness.clock.as_ref());
            }
        };
        let mut late_client = Client::random(&mut rng);
        if force_late {
            late_client = Client {
                peer_denied: false,
                forwarded_denied: Some(true),
            };
        }
        let mut host = 1;
        let mut waiters = Vec::new();
        for index in 0..1 + rng.below(3) {
            let role = rng.pick(&ROLES);
            let client = if index == 0 && late == Late::LeavingWaiter {
                late_client
            } else {
                Client::random(&mut rng)
            };
            let (mut connection, peer, actions) = join(&harness, role, &format!("1{index}")).await;
            client.apply(&mut connection.context, host);
            host += 1;
            let conn = connection.context.conn_id;
            let task = go(&harness, connection);
            waiters.push((client, conn, actions, task, Some(peer)));
            settle().await;
        }
        let mut sessions = Vec::new();
        for index in 0..1 + rng.below(3) {
            let (viewer, server) = (Client::random(&mut rng), Client::random(&mut rng));
            sessions
                .push(mode_two(&harness, &format!("2{index}"), viewer, server, host, None).await);
            host += 2;
        }
        for _ in 0..1 + rng.below(2) {
            let viewer = Client::random(&mut rng);
            sessions.push(mode_one(&harness, viewer, host, Duration::ZERO, None).await);
            host += 1;
        }
        let established = sessions.len();
        assert_eq!(active_pairs(&harness).len(), established);
        match late {
            Late::Claimed => {
                let other = Client::random(&mut rng);
                let (viewer, server) = if rng.below(2) == 0 {
                    (late_client, other)
                } else {
                    (other, late_client)
                };
                let hook: Hook = Box::new(publish.clone());
                sessions.push(mode_two(&harness, "30", viewer, server, host, Some(hook)).await);
            }
            Late::Connecting => {
                sessions.push(
                    mode_one(&harness, late_client, host, Duration::from_secs(1), None).await,
                );
                assert_eq!(harness.snapshot().target_connecting, 1);
                publish();
                tokio::time::advance(Duration::from_millis(1_100)).await;
            }
            Late::Connected => {
                let hook: Hook = Box::new(publish.clone());
                sessions.push(
                    mode_one(&harness, late_client, host, Duration::ZERO, Some((3, hook))).await,
                );
            }
            Late::LeavingWaiter => {
                drop(waiters[0].4.take());
                publish();
            }
        }
        settle().await;
        tokio::time::advance(Duration::from_secs(3)).await;
        settle().await;

        let waiting = waiting_conns(&harness);
        let events = harness.events();
        let mut split = false;
        let mut kept_waiters = Vec::new();
        for (index, (client, conn, actions, task, _peer)) in waiters.into_iter().enumerate() {
            let case = format!("run {run} waiter {client:?}");
            let left = late == Late::LeavingWaiter && index == 0;
            split |= client.split();
            if client.denied() || left {
                assert!(!waiting.iter().any(|entry| entry.1 == conn), "{case}");
                task.await.expect("waiter").expect("removed");
                let got = actions_of(&actions);
                if !left {
                    assert_eq!(got, [RelayCloseAction::IpDenied], "{case}");
                } else if client.denied() {
                    assert!(
                        got == [RelayCloseAction::IpDenied] || got == [RelayCloseAction::PeerEof],
                        "{case}: {got:?}"
                    );
                } else {
                    assert_eq!(got, [RelayCloseAction::PeerEof], "{case}");
                }
            } else {
                assert!(waiting.iter().any(|entry| entry.1 == conn), "{case}");
                assert!(actions_of(&actions).is_empty(), "{case}");
                kept_waiters.push(task);
            }
        }
        let active = active_pairs(&harness);
        let mut late_closed = false;
        let mut kept_sessions = Vec::new();
        for (index, session) in sessions.into_iter().enumerate() {
            let case = format!(
                "run {run} {late:?} viewer {:?} server {:?} target_denied={target_denied}",
                session.viewer, session.server
            );
            let expected = session.viewer.denied() || session.server.is_some_and(Client::denied);
            split |= session.viewer.split()
                || session.server.is_some_and(Client::split)
                || (session.server.is_none() && target_denied && !session.viewer.denied());
            let id = events
                .iter()
                .find_map(|event| match event {
                    Event::SessionStarted {
                        session_id,
                        viewer_conn_id,
                        ..
                    } if *viewer_conn_id == session.conns.0 => Some(session_id.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{case}: not activated"));
            let cause = events.iter().find_map(|event| match event {
                Event::SessionClosed {
                    session_id,
                    close_cause,
                    ..
                } if *session_id == id => Some(*close_cause),
                _ => None,
            });
            if expected {
                assert_eq!(cause, Some(CloseCause::IpDenied), "{case}");
                assert!(!active.iter().any(|entry| entry.0 == id), "{case}");
                for actions in &session.actions {
                    assert!(
                        actions_of(actions).contains(&RelayCloseAction::IpDenied),
                        "{case}: {:?}",
                        actions_of(actions)
                    );
                }
                late_closed |= index >= established;
                for task in session.tasks {
                    task.await.expect("task").expect("closed session");
                }
            } else {
                assert_eq!(cause, None, "{case}");
                assert!(
                    active
                        .iter()
                        .any(|entry| entry.0 == id && (entry.1, entry.2) == session.conns),
                    "{case}"
                );
                for actions in &session.actions {
                    assert!(actions_of(actions).is_empty(), "{case}");
                }
                kept_sessions.push((session.tasks, session._peers));
            }
        }
        harness.stop();
        for task in kept_waiters {
            task.await.expect("waiter").expect("shutdown");
        }
        for (tasks, _peers) in kept_sessions {
            for task in tasks {
                task.await.expect("task").expect("shutdown");
            }
        }
        permits_released(&harness);
        let mut keys = String::from("026 027 234");
        if late_closed && late != Late::LeavingWaiter {
            keys.push_str(" 026/B1 234/B1");
        } else if late == Late::LeavingWaiter && late_client.denied() {
            keys.push_str(" 234/B1");
        }
        if split {
            keys.push_str(" 027/B1");
        }
        hit(&keys);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stop {
    During,
    Prepared,
    Claimed,
    TargetPending,
    TargetAdmitted,
    TargetConnected,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Immediate,
    Grace,
    Fatal,
}

fn shut_down(harness: &Harness, kind: Kind) {
    match kind {
        Kind::Immediate => harness.stop(),
        Kind::Grace => harness
            .service
            .request_shutdown(&harness.runtime, Duration::from_secs(30)),
        Kind::Fatal => harness.service.request_fatal_shutdown(
            &harness.runtime,
            Duration::from_secs(30),
            "listener".to_owned(),
        ),
    }
}

/// FV-029 and FV-172: no connection that is unfinished when shutdown starts
/// becomes a session.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_shutdown_stops_every_unfinished_connection() {
    let stops = [
        Stop::During,
        Stop::Prepared,
        Stop::Claimed,
        Stop::TargetPending,
        Stop::TargetAdmitted,
        Stop::TargetConnected,
    ];
    for stop in stops {
        for kind in [Kind::Immediate, Kind::Grace, Kind::Fatal] {
            for waiter_role in ROLES {
                let harness = Harness::new(8, 4, 8, &["192.0.2.10:5900"]);
                let shutdown_outcome = |outcome: Outcome| {
                    assert!(
                        matches!(
                            outcome,
                            Err(RelayDispatchError::Aborted(AbortReason::ServerShutdown))
                        ),
                        "{stop:?} {kind:?}: {outcome:?}"
                    );
                };
                let hook = || -> Hook {
                    let harness = harness.clone();
                    Box::new(move || shut_down(&harness, kind))
                };
                match stop {
                    Stop::During => {
                        let (stream, context, mut peer, actions) =
                            raw_connection(&harness, waiter_role);
                        let permit = harness.budget.try_acquire(8).expect("L");
                        let exchange = {
                            let harness = harness.clone();
                            tokio::spawn(async move {
                                let lifecycle = harness.runtime.lifecycle();
                                harness
                                    .service
                                    .handle_connection(stream, context, None, permit, lifecycle)
                                    .await
                            })
                        };
                        peer.write_all(&request_bytes("ID:1")[..100])
                            .await
                            .expect("partial request");
                        settle().await;
                        shut_down(&harness, kind);
                        let outcome = exchange.await.expect("exchange");
                        assert!(
                            matches!(
                                outcome,
                                Err(RelayError::Aborted(AbortReason::ServerShutdown))
                            ),
                            "{outcome:?}"
                        );
                        assert_eq!(actions_of(&actions), [RelayCloseAction::ServerShutdown]);
                    }
                    Stop::Prepared => {
                        let (waiter, _w_peer, actions) = join(&harness, waiter_role, "1").await;
                        shut_down(&harness, kind);
                        shutdown_outcome(go(&harness, waiter).await.expect("dispatch"));
                        assert_eq!(actions_of(&actions), [RelayCloseAction::ServerShutdown]);
                    }
                    Stop::Claimed => {
                        let other = if waiter_role == Role::Viewer {
                            Role::Server
                        } else {
                            Role::Viewer
                        };
                        let (waiter, _w_peer, waiter_actions) =
                            join(&harness, waiter_role, "1").await;
                        let (claimer, _c_peer, claimer_actions) = join(&harness, other, "1").await;
                        let (mut waiter, mut claimer) = (hooked(waiter), hooked(claimer));
                        let viewer = if waiter_role == Role::Viewer {
                            &mut waiter
                        } else {
                            &mut claimer
                        };
                        let run = hook();
                        on_transport(viewer, 1, run);
                        let waiter = go(&harness, waiter);
                        settle().await;
                        assert_eq!(waiting_conns(&harness).len(), 1);
                        shutdown_outcome(go(&harness, claimer).await.expect("claimer"));
                        waiter.await.expect("waiter").expect("handoff");
                        assert_eq!(
                            actions_of(&waiter_actions),
                            [RelayCloseAction::ServerShutdown]
                        );
                        assert_eq!(
                            actions_of(&claimer_actions),
                            [RelayCloseAction::ServerShutdown]
                        );
                    }
                    Stop::TargetPending => {
                        let session = mode_one(
                            &harness,
                            Client {
                                peer_denied: false,
                                forwarded_denied: None,
                            },
                            1,
                            Duration::from_secs(2),
                            None,
                        )
                        .await;
                        assert_eq!(harness.snapshot().target_connecting, 1);
                        shut_down(&harness, kind);
                        for task in session.tasks {
                            shutdown_outcome(task.await.expect("target"));
                        }
                        assert_eq!(
                            actions_of(&session.actions[0]),
                            [RelayCloseAction::ServerShutdown]
                        );
                    }
                    Stop::TargetAdmitted | Stop::TargetConnected => {
                        let nth = if stop == Stop::TargetAdmitted { 2 } else { 3 };
                        let session = mode_one(
                            &harness,
                            Client {
                                peer_denied: false,
                                forwarded_denied: None,
                            },
                            1,
                            Duration::ZERO,
                            Some((nth, hook())),
                        )
                        .await;
                        for task in session.tasks {
                            shutdown_outcome(task.await.expect("target"));
                        }
                        assert!(
                            actions_of(&session.actions[0])
                                .contains(&RelayCloseAction::ServerShutdown)
                        );
                    }
                }
                assert_ne!(
                    *harness.runtime.lifecycle().borrow(),
                    RelayLifecycle::Running
                );
                assert_eq!(started(&harness), 0, "{stop:?} {kind:?}");
                assert!(active_pairs(&harness).is_empty());
                assert_eq!(harness.snapshot().target_connecting, 0);
                permits_released(&harness);
                if matches!(stop, Stop::Claimed | Stop::TargetConnected) {
                    hit("029 029/B1 172 172/B1");
                } else {
                    hit("029 172");
                }
            }
        }
    }
}

/// FV-173: shutdown ends every waiting owner and takes its registration back,
/// also when some of them are already past W.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_shutdown_reclaims_every_waiter() {
    let mut rng = Rng(0x0173);
    let runs = if extended() { 800 } else { 100 };
    for run in 0..runs {
        let harness = Harness::new(16, 8, 8, &[]);
        let count = 1 + rng.below(6);
        let mut waiters = Vec::new();
        for index in 0..count {
            let wait = 1 + rng.below(5) as u64;
            harness
                .settings
                .change(|settings| settings.timeouts.wait = Duration::from_secs(wait));
            let role = rng.pick(&ROLES);
            let (connection, peer, actions) = join(&harness, role, &format!("{index}")).await;
            let conn = connection.context.conn_id;
            waiters.push((conn, wait, actions, go(&harness, connection), peer));
            settle().await;
        }
        let passed = 1 + rng.below(5) as u64;
        // The clock moves without a yield, so expiry and shutdown are both
        // pending when the owners run again.
        let kind = rng.pick(&[Kind::Immediate, Kind::Grace, Kind::Fatal]);
        if run % 2 == 0 {
            harness
                .clock
                .offset
                .fetch_add(passed * 1_000, Ordering::Relaxed);
            shut_down(&harness, kind);
        } else {
            shut_down(&harness, kind);
            harness
                .clock
                .offset
                .fetch_add(passed * 1_000, Ordering::Relaxed);
        }
        settle().await;
        assert!(waiting_conns(&harness).is_empty(), "run {run}");
        permits_released(&harness);
        let events = harness.events();
        let mut overlap = false;
        for (conn, wait, actions, task, _peer) in waiters {
            task.await.expect("waiter").expect("removed");
            let reasons: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    Event::WaitingRemoved {
                        conn_id, reason, ..
                    } if *conn_id == conn => Some(Some(*reason)),
                    Event::WaitingExpired { conn_id, .. } if *conn_id == conn => Some(None),
                    _ => None,
                })
                .collect();
            let due = passed >= wait;
            overlap |= due;
            let expired = due && reasons == [None];
            assert!(
                expired || reasons == [Some(WaitingRemovalReason::ServerShutdown)],
                "run {run}: wait {wait} passed {passed} {reasons:?}"
            );
            assert_eq!(
                actions_of(&actions),
                [if expired {
                    RelayCloseAction::WaitingExpired
                } else {
                    RelayCloseAction::ServerShutdown
                }]
            );
        }
        hit(if overlap { "173 173/B1" } else { "173" });
    }
}

/// FV-203 and FV-204: the waiting permits equal the registered waiters through
/// random arrivals, removals, and limit changes; a lower Lw keeps the waiters and
/// admits a new one only below it.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_waiting_permits_follow_registrations() {
    struct Waiter {
        role: Role,
        deadline: u64,
        task: Task,
        peer: DuplexStream,
    }
    let mut rng = Rng(0x0203);
    let runs = if extended() { 500 } else { 50 };
    for run in 0..runs {
        let harness = Harness::new(200, 3, 8, &[]);
        harness
            .settings
            .change(|settings| settings.timeouts.wait = Duration::from_millis(9_500));
        let mut limit = 3usize;
        let mut waiting: HashMap<usize, Waiter> = HashMap::new();
        let mut sessions: HashMap<usize, (Vec<Task>, Vec<DuplexStream>)> = HashMap::new();
        let mut now = 0u64;
        for step in 0..60 {
            let held = waiting.len();
            let over = held > limit;
            let mut released = false;
            let mut matched_over_limit = false;
            match rng.below(9) {
                0..=3 => {
                    let rid = rng.below(6);
                    let role = rng.pick(&ROLES);
                    let (connection, peer, _) = join(&harness, role, &rid.to_string()).await;
                    let task = go(&harness, connection);
                    settle().await;
                    let case = format!("run {run} step {step} limit {limit} held {held}");
                    if sessions.contains_key(&rid)
                        || waiting.get(&rid).is_some_and(|entry| entry.role == role)
                    {
                        assert!(denied_duplicate(&task.await.expect("rejected")), "{case}");
                    } else if let Some(entry) = waiting.remove(&rid) {
                        assert!(!task.is_finished(), "{case}: a match needs no Lw place");
                        matched_over_limit = over;
                        released = true;
                        sessions.insert(rid, (vec![entry.task, task], vec![entry.peer, peer]));
                    } else if held < limit {
                        assert!(!task.is_finished(), "{case}");
                        waiting.insert(
                            rid,
                            Waiter {
                                role,
                                deadline: now + 9_500,
                                task,
                                peer,
                            },
                        );
                    } else {
                        let outcome = task.await.expect("rejected");
                        assert!(
                            matches!(
                                outcome,
                                Err(RelayDispatchError::Rejected(
                                    RejectReason::WaitingFull { .. }
                                ))
                            ),
                            "{case}: {outcome:?}"
                        );
                    }
                }
                4 if !waiting.is_empty() => {
                    let rid = *waiting.keys().min().expect("waiter");
                    let entry = waiting.remove(&rid).expect("waiter");
                    drop(entry.peer);
                    entry.task.await.expect("waiter").expect("peer EOF");
                    released = true;
                }
                5 => {
                    limit = rng.below(5);
                    harness
                        .settings
                        .change(|settings| settings.limits.waiting = limit as u32);
                }
                6 => {
                    let passed = 1_000 * (1 + rng.below(4) as u64);
                    now += passed;
                    tokio::time::advance(Duration::from_millis(passed)).await;
                    let due: Vec<_> = waiting
                        .iter()
                        .filter(|(_, entry)| now >= entry.deadline)
                        .map(|(rid, _)| *rid)
                        .collect();
                    for rid in due {
                        let entry = waiting.remove(&rid).expect("due");
                        entry.task.await.expect("waiter").expect("expired");
                        released = true;
                    }
                }
                _ => {
                    if let Some(rid) = sessions.keys().min().copied() {
                        let (tasks, peers) = sessions.remove(&rid).expect("session");
                        drop(peers);
                        tokio::time::advance(Duration::from_secs(3)).await;
                        now += 3_000;
                        for task in tasks {
                            task.await.expect("session").expect("closed");
                        }
                        let due: Vec<_> = waiting
                            .iter()
                            .filter(|(_, entry)| now >= entry.deadline)
                            .map(|(rid, _)| *rid)
                            .collect();
                        for rid in due {
                            let entry = waiting.remove(&rid).expect("due");
                            entry.task.await.expect("waiter").expect("expired");
                            released = true;
                        }
                    }
                }
            }
            settle().await;
            let snapshot = harness.snapshot();
            assert_eq!(
                snapshot.waiting.len(),
                waiting.len(),
                "run {run} step {step}"
            );
            assert_eq!(harness.waiting.current() as usize, waiting.len());
            assert_eq!(snapshot.active.len(), sessions.len());
            let mut keys = String::from("203");
            if held >= 2 && over && released {
                keys.push_str(" 203/B1");
            }
            if limit < held || matched_over_limit {
                keys.push_str(" 204");
            }
            if matched_over_limit {
                keys.push_str(" 204/B1");
            }
            hit(&keys);
        }
        harness.stop();
        for (_, entry) in waiting {
            entry.task.await.expect("waiter").expect("shutdown");
        }
        for (_, (tasks, _peers)) in sessions {
            for task in tasks {
                task.await.expect("session").expect("shutdown");
            }
        }
        permits_released(&harness);
    }
}

/// FV-204 boundary: above a lowered limit, matches free one place at a time and a
/// new registration succeeds only once the count is below the limit.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_lowered_limit_admits_only_below_it() {
    for held in 2..=5usize {
        for lowered in 0..held {
            for by_match in [true, false] {
                let harness = Harness::new(64, held as u32, 8, &[]);
                let mut waiters = Vec::new();
                for rid in 0..held {
                    let (connection, peer, _) =
                        join(&harness, Role::Server, &rid.to_string()).await;
                    waiters.push((rid, go(&harness, connection), peer));
                    settle().await;
                }
                harness
                    .settings
                    .change(|settings| settings.limits.waiting = lowered as u32);
                settle().await;
                assert_eq!(waiting_conns(&harness).len(), held, "existing waiters stay");
                assert_eq!(harness.waiting.current() as usize, held);
                let mut others = Vec::new();
                let mut count = held;
                let mut rid = held;
                while let Some((old, task, peer)) = waiters.pop() {
                    if by_match {
                        let (connection, counterpart, _) =
                            join(&harness, Role::Viewer, &old.to_string()).await;
                        others.push((go(&harness, connection), counterpart));
                        others.push((task, peer));
                        settle().await;
                    } else {
                        drop(peer);
                        task.await.expect("waiter").expect("left");
                    }
                    count -= 1;
                    assert_eq!(harness.waiting.current() as usize, count);
                    let (connection, peer, _) =
                        join(&harness, Role::Server, &rid.to_string()).await;
                    let arrival = go(&harness, connection);
                    settle().await;
                    if count < lowered {
                        assert!(!arrival.is_finished(), "below Lw");
                        count += 1;
                        // Release it again so the drain keeps going.
                        drop(peer);
                        arrival.await.expect("new").expect("left");
                        count -= 1;
                    } else {
                        let outcome = arrival.await.expect("full");
                        assert!(
                            matches!(
                                outcome,
                                Err(RelayDispatchError::Rejected(
                                    RejectReason::WaitingFull { limit }
                                )) if limit == lowered as u32
                            ),
                            "{outcome:?}"
                        );
                    }
                    assert_eq!(harness.waiting.current() as usize, count);
                    assert_eq!(waiting_conns(&harness).len(), count);
                    rid += 1;
                    if by_match {
                        hit("203 203/B1 204 204/B1");
                    } else {
                        hit("203 203/B1 204");
                    }
                }
                harness.stop();
                for (task, _peer) in others {
                    task.await.expect("pair").expect("shutdown");
                }
                permits_released(&harness);
            }
        }
    }
}

/// FV-061: after the initial request checks, only Mode II with the ticket's exact
/// ID registers; a mismatch leaves the waiters alone.
#[tokio::test(start_paused = true)]
async fn fv_matching_app_ticket_relay_id_gates_registration() {
    let ids = ["123", "0123", "00123", "12", "1230"];
    for (mode1_enabled, mode2_enabled) in [(true, true), (false, true), (true, false)] {
        for rid in ids {
            // `None` is a Mode I request, which only a Viewer can send.
            for requested in ids.into_iter().map(Some).chain([None]) {
                for role in ROLES {
                    if requested.is_none() && role == Role::Server {
                        continue;
                    }
                    for waiting_on_rid in [false, true] {
                        let harness = Harness::new(8, 4, 8, &["192.0.2.1:5900"]);
                        let other = if role == Role::Viewer {
                            Role::Server
                        } else {
                            Role::Viewer
                        };
                        let waiter_id = match requested {
                            Some(requested) if !waiting_on_rid => requested,
                            _ => rid,
                        };
                        let (waiter, _w_peer, _) = join(&harness, other, waiter_id).await;
                        let waiter_conn = waiter.context.conn_id;
                        let waiter = go(&harness, waiter);
                        settle().await;
                        let service = Arc::new(RelayService::new(
                            Policy {
                                mode1_enabled,
                                mode2_enabled,
                            },
                            harness.settings.clone(),
                            harness.clock.clone(),
                            harness.events.clone(),
                            harness.service.metrics().clone(),
                        ));
                        let (stream, context, mut peer, actions) = raw_connection(&harness, role);
                        let text = requested
                            .map_or_else(|| "192.0.2.1:5900".to_owned(), |id| format!("ID:{id}"));
                        peer.write_all(&request_bytes(&text))
                            .await
                            .expect("request");
                        let permit = harness.budget.try_acquire(8).expect("L");
                        let binding = TicketBinding {
                            jti: "ticket".to_owned(),
                            relay_id: RelayId::parse(rid).expect("rid"),
                            session_deadline: None,
                        };
                        let exchange = service
                            .handle_connection(
                                stream,
                                context,
                                Some(binding),
                                permit,
                                harness.runtime.lifecycle(),
                            )
                            .await;
                        let disabled = if requested.is_none() {
                            !mode1_enabled
                        } else {
                            !mode2_enabled
                        };
                        let matches = requested == Some(rid);
                        let case = format!(
                            "rid={rid} requested={requested:?} {role:?} modes={mode1_enabled}/{mode2_enabled}"
                        );
                        let mut joined = None;
                        if disabled {
                            assert!(
                                matches!(
                                    exchange,
                                    Err(RelayError::Rejected(HandshakeError::ModeDisabled(_)))
                                ),
                                "{case}"
                            );
                            assert_eq!(actions_of(&actions), [RelayCloseAction::ModeDisabled]);
                        } else {
                            let prepared = exchange.expect("valid request");
                            let run = {
                                let (harness, service) = (harness.clone(), service.clone());
                                tokio::spawn(async move {
                                    service.dispatch(prepared, &harness.runtime).await
                                })
                            };
                            settle().await;
                            if matches {
                                assert_eq!(waiter_id, rid);
                                assert_eq!(started(&harness), 1, "{case}");
                                assert!(actions_of(&actions).is_empty());
                                joined = Some(run);
                            } else {
                                let outcome = run.await.expect("dispatch");
                                assert!(
                                    matches!(
                                        outcome,
                                        Err(RelayDispatchError::Rejected(
                                            RejectReason::TicketRelayMismatch
                                        ))
                                    ),
                                    "{case}: {outcome:?}"
                                );
                                assert_eq!(
                                    actions_of(&actions),
                                    [RelayCloseAction::TicketRelayMismatch],
                                    "{case}"
                                );
                            }
                        }
                        let mismatches = harness
                            .events()
                            .iter()
                            .filter(|event| matches!(event, Event::TicketRelayMismatch { .. }))
                            .count();
                        assert_eq!(mismatches, usize::from(!disabled && !matches), "{case}");
                        if joined.is_none() {
                            assert_eq!(
                                waiting_conns(&harness),
                                [(waiter_id.to_owned(), waiter_conn)],
                                "{case}"
                            );
                            assert_eq!(started(&harness), 0, "{case}");
                        }
                        assert!(
                            harness
                                .runtime
                                .connector
                                .calls
                                .lock()
                                .expect("calls")
                                .is_empty()
                        );
                        harness.stop();
                        waiter.await.expect("waiter").expect("cleanup");
                        if let Some(task) = joined {
                            task.await.expect("joined").expect("session");
                        }
                        permits_released(&harness);
                        let zeros = requested.is_some_and(|requested| {
                            requested != rid
                                && requested.trim_start_matches('0') == rid.trim_start_matches('0')
                        });
                        if zeros || (requested.is_none() && !mode1_enabled) {
                            hit("061 061/B1");
                        } else {
                            hit("061");
                        }
                    }
                }
            }
        }
    }
}
