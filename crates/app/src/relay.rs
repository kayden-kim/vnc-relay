//! Initial exchange, target connection, matching, and relay lifetime ownership.
//! See docs/architectures/relay-session.md.

use std::collections::HashMap;
use std::fmt;
use std::future;
use std::net::SocketAddr;
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::Poll;
use std::time::{Duration, SystemTime};

use tokio::sync::watch;
use vnc_relay_domain::account::Name;
use vnc_relay_domain::budget::{ConnectionBudget, Permit};
use vnc_relay_domain::conn_id::ConnId;
use vnc_relay_domain::entry_point::{EntryPoint, Role};
use vnc_relay_domain::handshake::{
    HandshakeError, HandshakeRequest, Mode, Policy, VIEWER_GREETING,
};
use vnc_relay_domain::matching::{MatchClaim, WaitingTable};
use vnc_relay_domain::peer_ip::PeerIp;
use vnc_relay_domain::recent_closed::List;
use vnc_relay_domain::relay_id::RelayId;
use vnc_relay_domain::session::{
    CloseCause, ClosedSession, Direction, Id, Session, SessionError, Transport,
};

use crate::events::{
    AbortReason, AdminTerminateOutcome, Event, RejectReason, RelayIdRef, ShutdownTrigger, Stage,
};
use crate::metrics::Metrics;
use crate::ports::{
    BoxRelayStream, Clock, EventSink, RelayCloseAction, RelayDenyControl, RelayIdSource,
    RelayLifecycle, RelaySessionControl, RelayStateSource, RelayStream, SessionIdSource,
    TargetGateway,
};
use crate::reload::ports::RuntimeSettingsSource;

mod handshake;
mod matching;
mod session;
mod target;

#[cfg(test)]
pub(crate) mod test_support;

/// Accepted connection metadata. Both times use the service's shared Clock.
/// H starts at `exchange_at`; event elapsed time starts at `accepted_at`.
/// See repeater-handshake-v1 §1.2 and ops-info-v2 §1.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionContext {
    pub conn_id: ConnId,
    pub entry_point: EntryPoint,
    pub peer_ip: PeerIp,
    /// Derived only for a trusted WS/WSS proxy; never replaces the socket IP.
    pub forwarded_ip: Option<PeerIp>,
    pub peer_addr: SocketAddr,
    pub accepted_wall: SystemTime,
    pub accepted_at: Duration,
    pub exchange_at: Duration,
    /// B captured at socket acceptance, independent for both Mode II endpoints.
    pub buffer_bytes: usize,
    /// H captured when this connection starts its initial exchange.
    pub handshake: Duration,
}

impl ConnectionContext {
    /// The address the deny list judges: the forwarded address after a
    /// trusted proxy, otherwise the socket peer (OPS-R55).
    pub fn client_ip(&self) -> PeerIp {
        self.forwarded_ip.unwrap_or(self.peer_ip)
    }
}

/// What a ticket upgrade fixed at its 101 response (websocket-relay-v2 §1.9.5).
/// The relay compares the initial request with `relay_id` and ends the
/// connection at `session_deadline`. Reloads do not change either value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketBinding {
    /// The ticket `jti`, written as `ticket_jti`.
    pub jti: String,
    /// The ticket `rid`. The initial request must carry the same ID byte for byte.
    pub relay_id: RelayId,
    /// `sx` as a time of the service Clock's monotonic scale, or `None` when
    /// the ticket has no `sx`.
    pub session_deadline: Option<Duration>,
}

/// A connection whose request is valid. The caller owns its next step.
/// The stream is dropped before its L permit, even when preparation is discarded.
/// See relay spec §3.1 and operations spec §2 (B and L).
pub struct PreparedConnection<S> {
    stream: S,
    context: ConnectionContext,
    request: HandshakeRequest,
    trailing: Vec<u8>,
    buffer_limit: usize,
    permit: Permit,
    /// Present when the connection was upgraded with an access ticket.
    ticket: Option<TicketBinding>,
    /// From the start of H to the valid request (metrics-v1
    /// `vnc_relay.handshake.duration`). `dispatch` records it once the
    /// ticket binding also holds.
    exchange_elapsed: Duration,
}

struct ConnectionResources<S> {
    stream: S,
    permit: Permit,
}

impl<S> PreparedConnection<S> {
    /// Metadata from the admitted connection (ops-info-v2 §1.5).
    pub fn context(&self) -> ConnectionContext {
        self.context
    }

    /// Parsed request without exposing padding (repeater-handshake-v1 §1.2).
    pub fn request(&self) -> &HandshakeRequest {
        &self.request
    }

    /// Already-read stream prefix; deliver it before later reads, once.
    /// See repeater-handshake-v1 §1.1 E.
    pub fn trailing_bytes(&self) -> &[u8] {
        &self.trailing
    }

    /// The access ticket binding of a ticket upgrade (websocket-relay-v2 §1.9.5).
    pub fn ticket(&self) -> Option<&TicketBinding> {
        self.ticket.as_ref()
    }

    /// Bytes already charged against this connection's B (operations spec §2).
    pub fn buffered_bytes(&self) -> usize {
        self.trailing.len()
    }

    /// Space left under B before the stored prefix is consumed (operations spec §2).
    pub fn remaining_buffer_bytes(&self) -> usize {
        self.buffer_limit - self.trailing.len()
    }

    /// Underlying stream. Stored trailing bytes still precede its unread bytes.
    /// See repeater-handshake-v1 §1.1 E.
    pub fn stream_mut(&mut self) -> &mut S {
        &mut self.stream
    }

    /// Moves all connection resources without reacquiring or releasing L.
    /// The returned prefix must precede reads from the stream (relay spec §3.1).
    pub fn into_parts(self) -> (S, ConnectionContext, HandshakeRequest, Vec<u8>, Permit) {
        (
            self.stream,
            self.context,
            self.request,
            self.trailing,
            self.permit,
        )
    }
}

impl<S> fmt::Debug for PreparedConnection<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreparedConnection")
            .field("context", &self.context)
            .field("request", &self.request)
            .field("buffered_bytes", &self.trailing.len())
            .finish_non_exhaustive()
    }
}

/// One terminal initial-exchange result. Its event has already been recorded.
/// See repeater-handshake-v1 §2 and ops-info-v2 §1.5–1.7.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayError {
    Rejected(HandshakeError),
    Aborted(AbortReason),
}

impl RelayError {
    /// Stable contract reason without request contents (repeater-handshake-v1 §2).
    pub fn code(self) -> &'static str {
        match self {
            Self::Rejected(error) => error.code(),
            Self::Aborted(reason) => reason.as_str(),
        }
    }
}

impl fmt::Display for RelayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for RelayError {}

/// Prepares connections and executes their configured relay lifetime.
/// Preparation remains independently usable (initial-exchange.md §4–6).
pub struct RelayService {
    modes: Policy,
    settings: Arc<dyn RuntimeSettingsSource>,
    clock: Arc<dyn Clock>,
    events: Arc<dyn EventSink>,
    metrics: Arc<Metrics>,
}

impl RelayService {
    /// Uses startup mode flags and the current E at each close start.
    /// B and H are supplied by the entry point in the connection context.
    /// `metrics` takes the values that have no event (metrics-v1 §1.3).
    pub fn new(
        modes: Policy,
        settings: Arc<dyn RuntimeSettingsSource>,
        clock: Arc<dyn Clock>,
        events: Arc<dyn EventSink>,
        metrics: Arc<Metrics>,
    ) -> Self {
        Self {
            modes,
            settings,
            clock,
            events,
            metrics,
        }
    }

    /// The metrics this service records into; WebSocket streams of its
    /// connections record ping timeouts there too.
    pub fn metrics(&self) -> &Arc<Metrics> {
        &self.metrics
    }

    /// Writes the viewer greeting and reads a request within one absolute H.
    /// Failure drops the stream and L permit before one rejection/abort event.
    /// Success returns every resource without choosing the next relay step.
    /// `ticket` is present only for a ticket upgrade (websocket-relay-v2 §1.9.5).
    /// See relay spec §3.1, repeater-handshake-v1 §1–2, and ops-info-v2 §1.5–1.7.
    pub fn handle_connection<S>(
        &self,
        stream: S,
        context: ConnectionContext,
        ticket: Option<TicketBinding>,
        permit: Permit,
        shutdown: watch::Receiver<RelayLifecycle>,
    ) -> impl Future<Output = Result<PreparedConnection<S>, RelayError>> + Send
    where
        S: RelayStream,
    {
        self.prepare(
            ConnectionResources { stream, permit },
            context,
            ticket,
            shutdown,
        )
    }

    async fn prepare<S>(
        &self,
        mut resources: ConnectionResources<S>,
        context: ConnectionContext,
        ticket: Option<TicketBinding>,
        shutdown: watch::Receiver<RelayLifecycle>,
    ) -> Result<PreparedConnection<S>, RelayError>
    where
        S: RelayStream,
    {
        let deadline = context.exchange_at.saturating_add(context.handshake);
        let result = handshake::exchange(
            &mut resources.stream,
            context.entry_point,
            self.modes,
            context.buffer_bytes,
            deadline,
            ticket.as_ref().and_then(|binding| binding.session_deadline),
            self.clock.as_ref(),
            shutdown.clone(),
        )
        .await;
        match result {
            Ok((request, trailing)) => {
                let exchange_elapsed = self.clock.monotonic().saturating_sub(context.exchange_at);
                let ConnectionResources { stream, permit } = resources;
                Ok(PreparedConnection {
                    stream,
                    context,
                    request,
                    trailing,
                    buffer_limit: context.buffer_bytes,
                    permit,
                    ticket,
                    exchange_elapsed,
                })
            }
            Err(error) => {
                let action = match error {
                    RelayError::Rejected(HandshakeError::ModeDisabled(_)) => {
                        RelayCloseAction::ModeDisabled
                    }
                    RelayError::Rejected(_) => RelayCloseAction::HandshakeInvalid,
                    RelayError::Aborted(AbortReason::HandshakeTimeout) => {
                        RelayCloseAction::HandshakeTimeout
                    }
                    RelayError::Aborted(AbortReason::PeerEof) => RelayCloseAction::PeerEof,
                    RelayError::Aborted(AbortReason::ConnectionError(kind)) => {
                        RelayCloseAction::StreamError(kind)
                    }
                    RelayError::Aborted(AbortReason::ServerShutdown) => {
                        RelayCloseAction::ServerShutdown
                    }
                    RelayError::Aborted(AbortReason::DeadConnection) => {
                        RelayCloseAction::DeadConnection
                    }
                    RelayError::Aborted(AbortReason::TlsUpgradeTimeout) => {
                        RelayCloseAction::HandshakeTimeout
                    }
                    RelayError::Aborted(AbortReason::SessionExpired) => {
                        RelayCloseAction::SessionExpired
                    }
                };
                let stream = &mut resources.stream;
                self.close_bounded(self.close_timeout(), shutdown, |cx| {
                    // No Close fits inside a greeting frame that already
                    // started, so its remainder goes out first.
                    while let Some(rest) = started_greeting(stream) {
                        match Pin::new(&mut *stream).poll_write(cx, rest) {
                            Poll::Ready(Ok(1..)) => {}
                            Poll::Ready(_) => break,
                            Poll::Pending => return Poll::Pending,
                        }
                    }
                    Pin::new(&mut *stream).poll_close(cx, action).map(|_| ())
                })
                .await;
                drop(resources);
                match error {
                    RelayError::Rejected(error) => {
                        let (reason, mode) = match error {
                            HandshakeError::ModeDisabled(mode) => {
                                (RejectReason::ModeDisabled, Some(mode))
                            }
                            HandshakeError::Invalid | HandshakeError::Incomplete => {
                                (RejectReason::HandshakeInvalid, None)
                            }
                        };
                        self.events.record(&Event::HandshakeRejected {
                            conn_id: context.conn_id,
                            entry_point: context.entry_point,
                            peer_ip: context.peer_ip,
                            forwarded_ip: context.forwarded_ip,
                            reason,
                            mode,
                        });
                    }
                    RelayError::Aborted(reason) => {
                        let elapsed = self.clock.monotonic().saturating_sub(context.accepted_at);
                        self.events.record(&Event::ConnectionAborted {
                            conn_id: context.conn_id,
                            listener: context.entry_point.listener(),
                            role: Some(context.entry_point.role()),
                            stage: Stage::InitialExchange,
                            reason,
                            peer_ip: context.peer_ip,
                            forwarded_ip: context.forwarded_ip,
                            elapsed_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
                        });
                    }
                }
                Err(error)
            }
        }
    }

    fn close_timeout(&self) -> Duration {
        let mut timeout = Duration::ZERO;
        self.settings
            .with_current(&mut |settings| timeout = settings.timeouts.close);
        timeout
    }

    async fn close_stream<S: RelayStream + ?Sized>(
        &self,
        stream: &mut S,
        action: RelayCloseAction,
        timeout: Duration,
        lifecycle: watch::Receiver<RelayLifecycle>,
    ) {
        self.close_bounded(timeout, lifecycle, |cx| {
            Pin::new(&mut *stream).poll_close(cx, action).map(|_| ())
        })
        .await;
    }

    async fn close_bounded(
        &self,
        timeout: Duration,
        mut lifecycle: watch::Receiver<RelayLifecycle>,
        mut poll_close: impl FnMut(&mut std::task::Context<'_>) -> Poll<()>,
    ) {
        let deadline = self.clock.monotonic().saturating_add(timeout);
        let mut timer = pin!(tokio::time::sleep(timeout));
        let mut watch_closed = false;
        loop {
            let phase = *lifecycle.borrow_and_update();
            if phase == RelayLifecycle::Force {
                // Force bounds disposal, not the best-effort first Close.
                // Poll once without waiting so WS can still send 1001 when
                // an initial exchange is stopped with G = 0.
                future::poll_fn(|cx| {
                    let _ = poll_close(cx);
                    Poll::Ready(())
                })
                .await;
                return;
            }
            let grace = match phase {
                RelayLifecycle::Grace { deadline } => Some(deadline),
                RelayLifecycle::Running | RelayLifecycle::Force => None,
            };
            let mut grace_timer = pin!(async {
                match grace {
                    Some(end) => {
                        tokio::time::sleep(end.saturating_sub(self.clock.monotonic())).await
                    }
                    None => std::future::pending::<()>().await,
                }
            });
            let mut changed = pin!(lifecycle.changed());
            let complete = future::poll_fn(|cx| {
                if !watch_closed && let Poll::Ready(result) = changed.as_mut().poll(cx) {
                    watch_closed = result.is_err();
                    return Poll::Ready(false);
                }
                let now = self.clock.monotonic();
                if now >= deadline
                    || grace.is_some_and(|end| now >= end)
                    || timer.as_mut().poll(cx).is_ready()
                    || grace_timer.as_mut().poll(cx).is_ready()
                {
                    return Poll::Ready(true);
                }
                poll_close(cx).map(|()| true)
            })
            .await;
            if complete {
                return;
            }
        }
    }
}

/// Required dispatch settings; no prepare-only or disabled-dispatch defaults.
pub struct RelayRuntimeConfig {
    pub recent_closed: usize,
}

/// Runtime dependencies and the single atomic relay registry.
pub struct RelayRuntime<C> {
    connector: C,
    relay_ids: Arc<dyn RelayIdSource>,
    session_ids: Arc<dyn SessionIdSource>,
    relay_budget: Arc<ConnectionBudget>,
    waiting_budget: Arc<ConnectionBudget>,
    config: RelayRuntimeConfig,
    settings: Arc<dyn RuntimeSettingsSource>,
    state: Mutex<State>,
    lifecycle: watch::Sender<RelayLifecycle>,
}

struct State {
    lifecycle: RelayLifecycle,
    matching: WaitingTable,
    waiting: HashMap<RelayId, matching::WaitingConnection>,
    active: HashMap<Id, ActiveSessionSnapshot>,
    controls: HashMap<Id, Arc<Mutex<SessionHandle>>>,
    recent: List,
    recent_metadata: HashMap<Id, ClosedMetadata>,
    next_session: Option<u128>,
    connecting: usize,
    handshaking: usize,
}

impl State {
    fn counted_active(&self) -> usize {
        self.active.len()
    }
}

/// One consistent management-facing view; transport addresses are not invented.
#[derive(Debug, Clone)]
pub struct RelaySnapshot {
    pub lifecycle: RelayLifecycle,
    pub observed_at: Duration,
    pub handshaking: usize,
    pub target_connecting: usize,
    pub max_entries: usize,
    pub waiting: Vec<WaitingSnapshot>,
    pub active: Vec<ActiveSessionSnapshot>,
    pub recent_closed: Vec<ClosedSessionSnapshot>,
}

/// Counts of the relay registry for metrics (metrics-v1 §1.3
/// `connection.in_progress`, `waiting.count`, `session.count`). Waiting
/// connections count by role and transport, active sessions by mode, Viewer
/// transport, and target transport.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub handshaking: usize,
    pub target_connecting: usize,
    waiting: [[usize; 3]; 2],
    sessions: [[[usize; 3]; 3]; 2],
}

impl Counts {
    /// The counts of a snapshot, for state sources that keep only snapshots.
    pub fn of(snapshot: &RelaySnapshot) -> Self {
        let mut counts = Self {
            handshaking: snapshot.handshaking,
            target_connecting: snapshot.target_connecting,
            ..Self::default()
        };
        for entry in &snapshot.waiting {
            let entry_point = entry.context.entry_point;
            counts.add_waiting(entry_point.role(), entry_point.transport());
        }
        for session in &snapshot.active {
            counts.add_session(
                session.mode,
                session.viewer_transport,
                session.target_transport,
            );
        }
        counts
    }

    pub fn add_waiting(&mut self, role: Role, transport: Transport) {
        self.waiting[role_index(role)][transport_index(transport)] += 1;
    }

    pub fn add_session(&mut self, mode: Mode, viewer: Transport, target: Transport) {
        self.sessions[mode_index(mode)][transport_index(viewer)][transport_index(target)] += 1;
    }

    pub fn waiting(&self, role: Role, transport: Transport) -> usize {
        self.waiting[role_index(role)][transport_index(transport)]
    }

    pub fn sessions(&self, mode: Mode, viewer: Transport, target: Transport) -> usize {
        self.sessions[mode_index(mode)][transport_index(viewer)][transport_index(target)]
    }
}

/// The unsent end of a viewer greeting whose WebSocket frame already started.
/// Before a request is accepted, no other data frame is ever in flight.
fn started_greeting<S: RelayStream>(stream: &S) -> Option<&'static [u8]> {
    match stream.pending_write_len() {
        0 => None,
        rest => VIEWER_GREETING.get(VIEWER_GREETING.len().checked_sub(rest)?..),
    }
}

fn role_index(role: Role) -> usize {
    match role {
        Role::Viewer => 0,
        Role::Server => 1,
    }
}

fn transport_index(transport: Transport) -> usize {
    match transport {
        Transport::Tcp => 0,
        Transport::Ws => 1,
        Transport::Wss => 2,
    }
}

fn mode_index(mode: Mode) -> usize {
    match mode {
        Mode::Mode1 => 0,
        Mode::Mode2 => 1,
    }
}

#[derive(Debug, Clone)]
pub struct WaitingSnapshot {
    pub relay_id: RelayId,
    pub relay_id_ref: RelayIdRef,
    pub context: ConnectionContext,
    pub registered_at: Duration,
    pub deadline: Duration,
    pub waited: Duration,
}

/// The remote peer endpoint for an active session, preserving target address invariants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivePeer {
    Server(ConnectionContext),
    Target(SocketAddr),
}

impl ActivePeer {
    pub fn target_address(&self) -> SocketAddr {
        match self {
            Self::Server(context) => context.peer_addr,
            Self::Target(addr) => *addr,
        }
    }

    pub fn server(&self) -> Option<&ConnectionContext> {
        match self {
            Self::Server(context) => Some(context),
            Self::Target(_) => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ActiveSessionSnapshot {
    pub session_id: Id,
    pub mode: Mode,
    pub viewer_transport: Transport,
    pub target_transport: Transport,
    pub viewer_forwarded_ip: Option<PeerIp>,
    pub target_forwarded_ip: Option<PeerIp>,
    pub started_at: SystemTime,
    pub started_mono: Duration,
    pub duration: Duration,
    pub state: vnc_relay_domain::session::State,
    pub viewer: ConnectionContext,
    pub peer: ActivePeer,
    pub relay_id_ref: Option<RelayIdRef>,
    pub bytes_viewer_to_target: u64,
    pub bytes_target_to_viewer: u64,
}

#[derive(Debug, Clone)]
pub struct ClosedSessionSnapshot {
    pub session_id: Id,
    pub mode: Mode,
    pub viewer_transport: Transport,
    pub target_transport: Transport,
    pub started_at: SystemTime,
    pub ended_at: SystemTime,
    pub duration: Duration,
    pub bytes_viewer_to_target: u64,
    pub bytes_target_to_viewer: u64,
    pub viewer_address: SocketAddr,
    pub target_address: SocketAddr,
    pub viewer_forwarded_ip: Option<PeerIp>,
    pub target_forwarded_ip: Option<PeerIp>,
    pub close_cause: CloseCause,
    pub relay_id_ref: Option<RelayIdRef>,
    pub side: Option<vnc_relay_domain::session::Side>,
}

#[derive(Clone)]
struct ClosedMetadata {
    relay_id_ref: Option<RelayIdRef>,
    viewer_address: SocketAddr,
    target_address: SocketAddr,
    viewer_forwarded_ip: Option<PeerIp>,
    target_forwarded_ip: Option<PeerIp>,
}

impl ClosedMetadata {
    fn from_active(active: &ActiveSessionSnapshot) -> Self {
        Self {
            relay_id_ref: active.relay_id_ref.clone(),
            viewer_address: active.viewer.peer_addr,
            target_address: active.peer.target_address(),
            viewer_forwarded_ip: active.viewer_forwarded_ip,
            target_forwarded_ip: active.target_forwarded_ip,
        }
    }
}

struct AdminClose {
    account: Name,
    peer: PeerIp,
}

/// The owner holds this lock only during a synchronous engine poll.
/// HTTP clones its handle under the registry lock, then releases that lock.
struct SessionHandle {
    command: watch::Sender<Option<session::SessionCommand>>,
    completion: watch::Sender<Option<Result<Arc<ClosedSessionSnapshot>, ()>>>,
    admin: Option<AdminClose>,
    closing: bool,
    completed: bool,
}

impl ClosedSessionSnapshot {
    fn from_closed(closed: &ClosedSession, metadata: &ClosedMetadata) -> Self {
        Self {
            session_id: closed.id().clone(),
            mode: closed.mode(),
            viewer_transport: closed.viewer_transport(),
            target_transport: closed.target_transport(),
            started_at: closed.started_at(),
            ended_at: closed.ended_at(),
            duration: closed.duration(),
            bytes_viewer_to_target: closed.bytes(Direction::ViewerToTarget),
            bytes_target_to_viewer: closed.bytes(Direction::TargetToViewer),
            viewer_address: metadata.viewer_address,
            target_address: metadata.target_address,
            viewer_forwarded_ip: metadata.viewer_forwarded_ip,
            target_forwarded_ip: metadata.target_forwarded_ip,
            close_cause: closed.close_cause(),
            relay_id_ref: metadata.relay_id_ref.clone(),
            side: closed.close_side(),
        }
    }
}

impl<C> RelayRuntime<C> {
    /// The L argument must be the same budget used to admit prepared connections.
    pub fn new(
        connector: C,
        relay_ids: Arc<dyn RelayIdSource>,
        session_ids: Arc<dyn SessionIdSource>,
        relay_budget: Arc<ConnectionBudget>,
        waiting_budget: Arc<ConnectionBudget>,
        config: RelayRuntimeConfig,
        settings: Arc<dyn RuntimeSettingsSource>,
    ) -> Self {
        let (lifecycle, _) = watch::channel(RelayLifecycle::Running);
        let state = State {
            lifecycle: RelayLifecycle::Running,
            matching: WaitingTable::new(),
            waiting: HashMap::new(),
            active: HashMap::new(),
            controls: HashMap::new(),
            recent: List::new(config.recent_closed),
            recent_metadata: HashMap::new(),
            next_session: Some(0),
            connecting: 0,
            handshaking: 0,
        };
        Self {
            connector,
            relay_ids,
            session_ids,
            relay_budget,
            waiting_budget,
            config,
            settings,
            state: Mutex::new(state),
            lifecycle,
        }
    }

    /// Initial exchange aborts on the first non-Running phase.
    pub fn lifecycle(&self) -> watch::Receiver<RelayLifecycle> {
        self.lifecycle.subscribe()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes one registry lock and reads the supplied shared clock once.
    pub fn snapshot(&self, clock: &dyn Clock) -> RelaySnapshot {
        let state = self.lock();
        let now = clock.monotonic();
        let mut waiting: Vec<_> = state
            .waiting
            .iter()
            .map(|(id, entry)| WaitingSnapshot {
                relay_id: id.clone(),
                relay_id_ref: entry.reference.clone(),
                context: entry.connection.context,
                registered_at: entry.metadata.registered_at,
                deadline: entry.metadata.deadline,
                waited: now.saturating_sub(entry.metadata.registered_at),
            })
            .collect();
        waiting.sort_by_key(|entry| entry.context.accepted_wall);
        let mut active: Vec<_> = state
            .active
            .values()
            .map(|entry| {
                let mut entry = entry.clone();
                entry.duration = now.saturating_sub(entry.started_mono);
                entry
            })
            .collect();
        active.sort_by_key(|entry| entry.started_at);
        RelaySnapshot {
            lifecycle: state.lifecycle,
            observed_at: now,
            handshaking: state.handshaking,
            target_connecting: state.connecting,
            max_entries: self.config.recent_closed,
            waiting,
            active,
            recent_closed: state
                .recent
                .iter()
                .filter_map(|closed| {
                    // Both closing paths insert the metadata before they push the closed session.
                    let metadata = state.recent_metadata.get(closed.id());
                    debug_assert!(
                        metadata.is_some(),
                        "recent closed session without endpoint metadata"
                    );
                    metadata.map(|metadata| ClosedSessionSnapshot::from_closed(closed, metadata))
                })
                .collect(),
        }
    }

    /// Counts by stage, role, transport, and mode under one registry lock,
    /// without copying the lists (metrics-v1 §1.1 "현재 값").
    pub fn counts(&self) -> Counts {
        let state = self.lock();
        let mut counts = Counts {
            handshaking: state.handshaking,
            target_connecting: state.connecting,
            ..Counts::default()
        };
        for entry in state.waiting.values() {
            let entry_point = entry.connection.context.entry_point;
            counts.add_waiting(entry_point.role(), entry_point.transport());
        }
        for session in state.active.values() {
            counts.add_session(
                session.mode,
                session.viewer_transport,
                session.target_transport,
            );
        }
        counts
    }

    /// Increments the handshaking counter and returns an RAII guard that
    /// decrements it on every exit path.
    pub fn track_handshaking<'a>(&'a self) -> HandshakingGuard<'a, C> {
        self.lock().handshaking += 1;
        HandshakingGuard(self)
    }

    fn force_if_due(&self, clock: &dyn Clock, events: &dyn EventSink) {
        let mut state = self.lock();
        if matches!(state.lifecycle, RelayLifecycle::Grace { deadline } if clock.monotonic() >= deadline)
        {
            self.force_locked(&mut state, events);
        }
    }

    fn force_locked(&self, state: &mut State, events: &dyn EventSink) {
        if state.lifecycle == RelayLifecycle::Force {
            return;
        }
        state.lifecycle = RelayLifecycle::Force;
        let remaining = state.counted_active();
        if remaining > 0 {
            events.record(&Event::ShutdownForced {
                remaining_sessions: remaining,
            });
        }
        self.lifecycle.send_replace(RelayLifecycle::Force);
    }

    /// Sends a close command to one active session unless it is already
    /// closing or shutdown is forcing every session. Returns whether this
    /// call started the close. The caller holds the session control lock.
    fn start_close_locked(
        state: &mut State,
        id: &Id,
        control: &mut SessionHandle,
        command: session::SessionCommand,
    ) -> bool {
        let initiated = !control.closing && state.lifecycle != RelayLifecycle::Force;
        if initiated {
            control.closing = true;
            if let Some(entry) = state.active.get_mut(id) {
                entry.state = vnc_relay_domain::session::State::Closing;
            }
            control.command.send_replace(Some(command));
        }
        initiated
    }

    /// Starts the administrator close order with cause `ip_denied` when the
    /// current deny list denies the Viewer or the Mode II Server client
    /// address. The Mode I target address is never checked (OPS-R55).
    fn close_if_denied(
        &self,
        id: &Id,
        control: &Mutex<SessionHandle>,
        viewer: &ConnectionContext,
        server: Option<&ConnectionContext>,
        clock: &dyn Clock,
    ) {
        let mut control = control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if control.completed {
            return;
        }
        self.settings.with_current(&mut |settings| {
            let deny = &settings.relay.deny;
            if !deny.denies(viewer.client_ip())
                && !server.is_some_and(|server| deny.denies(server.client_ip()))
            {
                return;
            }
            let mut state = self.lock();
            Self::start_close_locked(
                &mut state,
                id,
                &mut control,
                session::SessionCommand {
                    kind: session::CommandedClose::IpDenied,
                    accepted_at: clock.monotonic(),
                    timeout: settings.timeouts.close,
                },
            );
        });
    }
}

impl<C: Send + Sync> RelayDenyControl for RelayRuntime<C> {
    /// Flags denied waiting connections and wakes their owners, which remove
    /// and close them with `waiting_removed(reason=ip_denied)`. Then starts
    /// the close of each denied active session. The session control lock is
    /// taken only after the registry lock is released (lock order: control,
    /// then registry).
    fn close_denied(&self, clock: &dyn Clock) {
        let mut active = Vec::new();
        self.settings.with_current(&mut |settings| {
            let deny = &settings.relay.deny;
            if deny.is_empty() {
                return;
            }
            let mut state = self.lock();
            for entry in state.waiting.values_mut() {
                if deny.denies(entry.connection.context.client_ip()) {
                    entry.deny();
                }
            }
            active = state
                .active
                .values()
                .filter(|entry| {
                    deny.denies(entry.viewer.client_ip())
                        || entry
                            .peer
                            .server()
                            .is_some_and(|server| deny.denies(server.client_ip()))
                })
                .filter_map(|entry| {
                    let control = state.controls.get(&entry.session_id)?;
                    Some((
                        entry.session_id.clone(),
                        Arc::clone(control),
                        entry.viewer,
                        entry.peer.server().copied(),
                    ))
                })
                .collect();
        });
        for (id, control, viewer, server) in active {
            self.close_if_denied(&id, &control, &viewer, server.as_ref(), clock);
        }
    }
}

impl<C: Send + Sync> RelaySessionControl for RelayRuntime<C> {
    fn request_terminate(
        &self,
        session_id: &str,
        account: Name,
        peer: PeerIp,
        clock: &dyn Clock,
        events: &dyn EventSink,
    ) -> Option<crate::management::terminate::TerminationTicket> {
        let id = Id::parse(session_id).ok()?;
        let control = self.lock().controls.get(&id).cloned()?;
        let mut control = control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if control.completed {
            return None;
        }
        let mut initiated = false;
        let mut admin = Some(AdminClose { account, peer });
        self.settings.with_current(&mut |settings| {
            let mut state = self.lock();
            let accepted_at = clock.monotonic();
            if matches!(state.lifecycle, RelayLifecycle::Grace { deadline } if accepted_at >= deadline)
            {
                self.force_locked(&mut state, events);
            }
            initiated = Self::start_close_locked(
                &mut state,
                &id,
                &mut control,
                session::SessionCommand {
                    kind: session::CommandedClose::Admin,
                    accepted_at,
                    timeout: settings.timeouts.close,
                },
            );
            if initiated {
                control.admin = admin.take();
            }
        });
        Some(crate::management::terminate::TerminationTicket {
            initiated,
            completion: control.completion.subscribe(),
        })
    }
}

/// Terminal dispatch result; corresponding external failures are already logged.
#[derive(Debug)]
pub enum RelayDispatchError {
    Rejected(RejectReason),
    Aborted(AbortReason),
    Target(crate::events::TargetFailureReason),
    Matching(vnc_relay_domain::matching::MatchingError),
    Session(SessionError),
    SessionIdsExhausted,
    WaitingExpired,
    WaitingSessionExpired,
}

impl fmt::Display for RelayDispatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected(reason) => f.write_str(reason.as_str()),
            Self::Aborted(reason) => f.write_str(reason.as_str()),
            Self::Target(reason) => f.write_str(reason.as_str()),
            Self::Matching(error) => error.fmt(f),
            Self::Session(error) => error.fmt(f),
            Self::SessionIdsExhausted => f.write_str("session identifier counter exhausted"),
            Self::WaitingExpired => f.write_str("waiting_expired"),
            Self::WaitingSessionExpired => f.write_str("session_expired"),
        }
    }
}

impl std::error::Error for RelayDispatchError {}

struct OwnedConnection {
    stream: BoxRelayStream,
    trailing: Vec<u8>,
    permit: Permit,
    context: ConnectionContext,
    ticket: Option<TicketBinding>,
}

impl OwnedConnection {
    fn from_prepared<S: RelayStream + 'static>(
        prepared: PreparedConnection<S>,
    ) -> (Self, HandshakeRequest) {
        let PreparedConnection {
            stream,
            context,
            request,
            trailing,
            permit,
            ticket,
            ..
        } = prepared;
        (
            Self {
                stream: Box::new(stream),
                trailing,
                permit,
                context,
                ticket,
            },
            request,
        )
    }

    fn into_endpoint(self) -> (Endpoint, ConnectionContext) {
        let Self {
            stream,
            trailing,
            permit,
            context,
            ticket,
        } = self;
        (
            Endpoint {
                stream,
                trailing,
                permit,
                buffer_bytes: context.buffer_bytes,
                session_deadline: ticket.and_then(|binding| binding.session_deadline),
            },
            context,
        )
    }
}

struct Endpoint {
    stream: BoxRelayStream,
    trailing: Vec<u8>,
    permit: Permit,
    buffer_bytes: usize,
    session_deadline: Option<Duration>,
}

struct SessionPair {
    viewer: OwnedConnection,
    other: Endpoint,
    peer: ActivePeer,
    target_host: Option<String>,
    relay: Option<(RelayId, RelayIdRef, MatchClaim)>,
}

struct ActiveGuard<'a, C> {
    runtime: &'a RelayRuntime<C>,
    session_id: Id,
    relay_id: Option<RelayId>,
    control: Arc<Mutex<SessionHandle>>,
    clock: &'a dyn Clock,
    events: &'a dyn EventSink,
    model: Session,
    // Endpoint values of the active entry. They do not change while the session runs.
    metadata: ClosedMetadata,
    error_kind: Mutex<Option<crate::events::ConnectionErrorKind>>,
}

impl<C> Drop for ActiveGuard<'_, C> {
    fn drop(&mut self) {
        let mut control = self
            .control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if control.completed {
            return;
        }
        let mut state = self.runtime.lock();
        if let Some(id) = &self.relay_id {
            state.matching.begin_closing(id, &self.session_id);
            state.matching.release(id, &self.session_id);
        }
        if let Some(entry) = state.active.remove(&self.session_id) {
            if let Some(command) = *control.command.borrow() {
                let _ = command.begin(&mut self.model);
            }
            if let Ok(closed) = self.model.finish_after_owner_loss(
                state.lifecycle != RelayLifecycle::Running,
                self.clock.wall(),
                self.clock.monotonic(),
            ) {
                self.events.record(&Event::SessionClosed {
                    session_id: closed.id().clone(),
                    mode: closed.mode(),
                    viewer_transport: closed.viewer_transport(),
                    started_at: closed.started_at(),
                    duration_ms: milliseconds(closed.duration()),
                    bytes_viewer_to_target: closed.bytes(Direction::ViewerToTarget),
                    bytes_target_to_viewer: closed.bytes(Direction::TargetToViewer),
                    close_cause: closed.close_cause(),
                    side: closed.close_side(),
                    error_kind: (*self
                        .error_kind
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner))
                    .filter(|_| closed.close_cause() == CloseCause::ConnectionError),
                    relay_id_ref: entry.relay_id_ref.clone(),
                    admin_account: control
                        .admin
                        .as_ref()
                        .filter(|_| closed.close_cause() == CloseCause::AdminTerminated)
                        .map(|admin| admin.account.clone()),
                });
                state
                    .recent_metadata
                    .insert(closed.id().clone(), ClosedMetadata::from_active(&entry));
                if let Some(evicted) = state.recent.push(closed) {
                    state.recent_metadata.remove(evicted.id());
                }
            }
        }
        state.controls.remove(&self.session_id);
        if let Some(admin) = &control.admin {
            self.events.record(&Event::AdminTerminate {
                admin_account: admin.account.clone(),
                peer_ip: admin.peer,
                session_id: Some(self.session_id.clone()),
                result: AdminTerminateOutcome::Failed,
            });
        }
        control.completed = true;
        control.completion.send_replace(Some(Err(())));
    }
}

/// An RAII guard that decrements the runtime's handshaking count on drop.
pub struct HandshakingGuard<'a, C>(&'a RelayRuntime<C>);

impl<'a, C> Drop for HandshakingGuard<'a, C> {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.handshaking = state.handshaking.saturating_sub(1);
    }
}

impl<C: Send + Sync> RelayStateSource for RelayRuntime<C> {
    fn snapshot(&self, clock: &dyn Clock) -> RelaySnapshot {
        self.snapshot(clock)
    }

    fn counts(&self) -> Counts {
        self.counts()
    }
}

impl RelayService {
    /// Executes a prepared connection until rejection, handoff, or session cleanup.
    pub async fn dispatch<S, C>(
        &self,
        prepared: PreparedConnection<S>,
        runtime: &RelayRuntime<C>,
    ) -> Result<(), RelayDispatchError>
    where
        S: RelayStream + 'static,
        C: TargetGateway,
    {
        let exchange_elapsed = prepared.exchange_elapsed;
        let (mut connection, request) = OwnedConnection::from_prepared(prepared);
        if let Some(binding) = &mut connection.ticket {
            let (mode, relay_id_ref, matches) = match &request {
                HandshakeRequest::Mode1(_) => (Mode::Mode1, None, false),
                HandshakeRequest::Mode2(id) => {
                    let matches = id == &binding.relay_id;
                    (
                        Mode::Mode2,
                        (!matches).then(|| runtime.relay_ids.reference(id)),
                        matches,
                    )
                }
            };
            if !matches {
                let event = Event::TicketRelayMismatch {
                    conn_id: connection.context.conn_id,
                    entry_point: connection.context.entry_point,
                    peer_ip: connection.context.peer_ip,
                    forwarded_ip: connection.context.forwarded_ip,
                    mode,
                    relay_id_ref,
                    ticket_jti: std::mem::take(&mut binding.jti),
                };
                self.reject_connection(connection, RelayCloseAction::TicketRelayMismatch, runtime)
                    .await;
                self.events.record(&event);
                return Err(RelayDispatchError::Rejected(
                    RejectReason::TicketRelayMismatch,
                ));
            }
        }
        let mode = match &request {
            HandshakeRequest::Mode1(_) => Mode::Mode1,
            HandshakeRequest::Mode2(_) => Mode::Mode2,
        };
        self.metrics.record_handshake(
            connection.context.entry_point.listener(),
            mode,
            exchange_elapsed,
        );
        match request {
            HandshakeRequest::Mode1(address) => {
                target::dispatch(self, runtime, connection, address).await
            }
            HandshakeRequest::Mode2(id) => matching::dispatch(self, runtime, connection, id).await,
        }
    }

    /// First request stops admission; another request forces existing sessions.
    pub fn request_shutdown<C>(&self, runtime: &RelayRuntime<C>, grace: Duration) {
        self.begin_shutdown(runtime, grace, ShutdownTrigger::Requested);
    }

    /// Starts fatal grace once. A failure during an existing shutdown is not
    /// a second shutdown request and must not shorten G (ops-info-v2 §1.12).
    pub fn request_fatal_shutdown<C>(
        &self,
        runtime: &RelayRuntime<C>,
        grace: Duration,
        detail: String,
    ) {
        self.begin_shutdown(runtime, grace, ShutdownTrigger::FatalError { detail });
    }

    fn begin_shutdown<C>(
        &self,
        runtime: &RelayRuntime<C>,
        grace: Duration,
        trigger: ShutdownTrigger,
    ) {
        let mut state = runtime.lock();
        match state.lifecycle {
            RelayLifecycle::Running => {
                let deadline = self.clock.monotonic().saturating_add(grace);
                state.lifecycle = RelayLifecycle::Grace { deadline };
                self.events.record(&Event::ShutdownStarted {
                    trigger,
                    grace_secs: grace.as_secs(),
                    active_sessions: state.counted_active(),
                });
                runtime.lifecycle.send_replace(state.lifecycle);
                if grace.is_zero() {
                    runtime.force_locked(&mut state, self.events.as_ref());
                }
            }
            RelayLifecycle::Grace { .. } => {
                if matches!(trigger, ShutdownTrigger::Requested) {
                    runtime.force_locked(&mut state, self.events.as_ref());
                }
            }
            RelayLifecycle::Force => {}
        }
    }

    /// Drives the G deadline while entry-point owners still need forced cleanup.
    /// The process supervisor cancels and joins this task once those owners end.
    pub async fn drive_shutdown<C>(&self, runtime: &RelayRuntime<C>) {
        let mut lifecycle = runtime.lifecycle();
        if lifecycle
            .wait_for(|phase| *phase != RelayLifecycle::Running)
            .await
            .is_err()
        {
            return;
        }
        loop {
            let phase = *lifecycle.borrow_and_update();
            let deadline = match phase {
                RelayLifecycle::Force => return,
                RelayLifecycle::Grace { deadline } => deadline,
                RelayLifecycle::Running => continue,
            };
            let mut changed = pin!(lifecycle.changed());
            let mut timer = pin!(tokio::time::sleep(
                deadline.saturating_sub(self.clock.monotonic())
            ));
            let expired = future::poll_fn(|cx| {
                if self.clock.monotonic() >= deadline || timer.as_mut().poll(cx).is_ready() {
                    Poll::Ready(true)
                } else if changed.as_mut().poll(cx).is_ready() {
                    Poll::Ready(false)
                } else {
                    Poll::Pending
                }
            })
            .await;
            if expired {
                let mut state = runtime.lock();
                runtime.force_locked(&mut state, self.events.as_ref());
                return;
            }
        }
    }

    fn aborted(&self, context: ConnectionContext, stage: Stage, mode: Mode, reason: AbortReason) {
        self.events.record(&Event::RelayAborted {
            conn_id: context.conn_id,
            entry_point: context.entry_point,
            stage,
            reason,
            peer_ip: context.peer_ip,
            forwarded_ip: context.forwarded_ip,
            elapsed_ms: milliseconds(self.clock.monotonic().saturating_sub(context.accepted_at)),
            mode,
        });
    }

    async fn reject_connection<C>(
        &self,
        mut connection: OwnedConnection,
        action: RelayCloseAction,
        runtime: &RelayRuntime<C>,
    ) {
        self.close_stream(
            connection.stream.as_mut(),
            action,
            self.close_timeout(),
            runtime.lifecycle(),
        )
        .await;
        drop(connection);
    }

    async fn close_pair(
        &self,
        pair: &mut SessionPair,
        action: RelayCloseAction,
        timeout: Duration,
        lifecycle: watch::Receiver<RelayLifecycle>,
    ) {
        let mut completed = [false; 2];
        self.close_bounded(timeout, lifecycle, |cx| {
            if !completed[0] {
                completed[0] = Pin::new(pair.viewer.stream.as_mut())
                    .poll_close(cx, action)
                    .is_ready();
            }
            if !completed[1] {
                completed[1] = Pin::new(pair.other.stream.as_mut())
                    .poll_close(cx, action)
                    .is_ready();
            }
            if completed == [true; 2] {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }

    async fn run_pair<C: TargetGateway>(
        &self,
        runtime: &RelayRuntime<C>,
        mut pair: SessionPair,
    ) -> Result<(), RelayDispatchError> {
        let mode = if pair.relay.is_some() {
            Mode::Mode2
        } else {
            Mode::Mode1
        };
        let transport = pair.viewer.stream.transport();
        let target_transport = match mode {
            Mode::Mode1 => Transport::Tcp,
            Mode::Mode2 => pair.other.stream.transport(),
        };
        let (command, admin_close) = watch::channel(None);
        let (completion, _) = watch::channel(None);
        let control = Arc::new(Mutex::new(SessionHandle {
            command,
            completion,
            admin: None,
            closing: false,
            completed: false,
        }));
        let activation = {
            let mut state = runtime.lock();
            if state.lifecycle != RelayLifecycle::Running {
                if let Some((id, _, claim)) = &pair.relay {
                    state.matching.cancel_claim(id, claim);
                }
                Err(RelayDispatchError::Aborted(AbortReason::ServerShutdown))
            } else if let Some(counter) = state.next_session {
                if let Some((id, _, claim)) = &pair.relay
                    && !matches!(state.matching.get(id),
                        Some(vnc_relay_domain::matching::IdOccupancy::Claimed(current))
                        if current.viewer_conn_id == claim.viewer_conn_id
                        && current.server_conn_id == claim.server_conn_id)
                {
                    return Err(RelayDispatchError::Matching(
                        vnc_relay_domain::matching::MatchingError::InvalidClaim,
                    ));
                }
                let id = runtime.session_ids.session_id(counter);
                let waiter_session_deadline = pair.relay.as_ref().and_then(|(_, _, claim)| {
                    let deadline = if claim.waiter.conn_id == pair.viewer.context.conn_id {
                        pair.viewer
                            .ticket
                            .as_ref()
                            .and_then(|binding| binding.session_deadline)
                    } else {
                        pair.other.session_deadline
                    };
                    deadline.filter(|end| *end < claim.waiter.deadline)
                });
                if let Some((relay_id, _, claim)) = pair.relay.as_ref().filter(|(_, _, claim)| {
                    waiter_session_deadline.is_none()
                        && self.clock.monotonic() >= claim.waiter.deadline
                }) {
                    state.matching.cancel_claim(relay_id, claim);
                    Err(RelayDispatchError::WaitingExpired)
                } else if let Some((relay_id, _, claim)) = pair.relay.as_ref().filter(|_| {
                    waiter_session_deadline.is_some_and(|end| self.clock.monotonic() >= end)
                }) {
                    state.matching.cancel_claim(relay_id, claim);
                    Err(RelayDispatchError::WaitingSessionExpired)
                } else {
                    if let Some((relay_id, _, claim)) = &pair.relay {
                        state
                            .matching
                            .activate(relay_id, claim, id.clone())
                            .map_err(RelayDispatchError::Matching)?;
                    }
                    state.next_session = counter.checked_add(1);
                    let started_mono = self.clock.monotonic();
                    let session = Session::new(
                        id.clone(),
                        mode,
                        transport,
                        target_transport,
                        self.clock.wall(),
                        started_mono,
                    );
                    let active = ActiveSessionSnapshot {
                        session_id: id.clone(),
                        mode,
                        viewer_transport: transport,
                        target_transport,
                        viewer_forwarded_ip: pair.viewer.context.forwarded_ip,
                        target_forwarded_ip: pair.peer.server().and_then(|c| c.forwarded_ip),
                        started_at: session.started_at(),
                        started_mono,
                        duration: Duration::ZERO,
                        state: vnc_relay_domain::session::State::Active,
                        viewer: pair.viewer.context,
                        peer: pair.peer.clone(),
                        relay_id_ref: pair
                            .relay
                            .as_ref()
                            .map(|(_, reference, _)| reference.clone()),
                        bytes_viewer_to_target: 0,
                        bytes_target_to_viewer: 0,
                    };
                    let metadata = ClosedMetadata::from_active(&active);
                    state.active.insert(id, active);
                    state
                        .controls
                        .insert(session.id().clone(), Arc::clone(&control));
                    self.events.record(&Event::SessionStarted {
                        session_id: session.id().clone(),
                        mode,
                        viewer_transport: transport,
                        server_transport: (mode == Mode::Mode2).then_some(target_transport),
                        viewer_conn_id: pair.viewer.context.conn_id,
                        viewer_peer_ip: pair.viewer.context.peer_ip,
                        viewer_forwarded_ip: pair.viewer.context.forwarded_ip,
                        server_forwarded_ip: pair.peer.server().and_then(|c| c.forwarded_ip),
                        server_conn_id: match &pair.peer {
                            ActivePeer::Server(context) => Some(context.conn_id),
                            ActivePeer::Target(_) => None,
                        },
                        server_peer_ip: match &pair.peer {
                            ActivePeer::Server(context) => Some(context.peer_ip),
                            ActivePeer::Target(_) => None,
                        },
                        relay_id_ref: pair
                            .relay
                            .as_ref()
                            .map(|(_, reference, _)| reference.clone()),
                        waited_ms: pair
                            .relay
                            .as_ref()
                            .map(|(_, _, claim)| milliseconds(claim.waited())),
                        target_ip: match &pair.peer {
                            ActivePeer::Target(addr) => Some(addr.ip()),
                            ActivePeer::Server(_) => None,
                        },
                        target_port: match &pair.peer {
                            ActivePeer::Target(addr) => Some(addr.port()),
                            ActivePeer::Server(_) => None,
                        },
                        target_host: pair.target_host.take(),
                    });
                    Ok((session, metadata))
                }
            } else {
                if let Some((id, _, claim)) = &pair.relay {
                    state.matching.cancel_claim(id, claim);
                }
                Err(RelayDispatchError::SessionIdsExhausted)
            }
        };
        let (model, metadata) = match activation {
            Ok(started) => started,
            Err(error) => {
                let viewer = pair.viewer.context;
                let server = match &pair.peer {
                    ActivePeer::Server(context) => Some(*context),
                    ActivePeer::Target(_) => None,
                };
                let predecessor = pair
                    .relay
                    .as_ref()
                    .map(|(_, reference, claim)| (reference.clone(), claim.waiter));
                let expired = if matches!(
                    error,
                    RelayDispatchError::WaitingExpired | RelayDispatchError::WaitingSessionExpired
                ) {
                    pair.relay
                        .as_ref()
                        .map(|(_, reference, claim)| (reference.clone(), claim.waiter))
                } else {
                    None
                };
                if expired.is_some() {
                    self.close_pair(
                        &mut pair,
                        if matches!(error, RelayDispatchError::WaitingSessionExpired) {
                            RelayCloseAction::SessionExpired
                        } else {
                            RelayCloseAction::WaitingExpired
                        },
                        self.close_timeout(),
                        runtime.lifecycle(),
                    )
                    .await;
                }
                if matches!(error, RelayDispatchError::Aborted(_)) {
                    self.close_pair(
                        &mut pair,
                        RelayCloseAction::ServerShutdown,
                        self.close_timeout(),
                        runtime.lifecycle(),
                    )
                    .await;
                }
                drop(pair);
                if let Some((reference, waiter)) = expired {
                    let waited_ms =
                        milliseconds(self.clock.monotonic().saturating_sub(waiter.registered_at));
                    if matches!(error, RelayDispatchError::WaitingSessionExpired) {
                        self.events.record(&Event::WaitingRemoved {
                            conn_id: waiter.conn_id,
                            role: waiter.role,
                            relay_id_ref: reference,
                            reason: crate::events::WaitingRemovalReason::SessionExpired,
                            waited_ms,
                        });
                    } else {
                        self.events.record(&Event::WaitingExpired {
                            conn_id: waiter.conn_id,
                            role: waiter.role,
                            relay_id_ref: reference,
                            waited_ms,
                        });
                    }
                }
                if matches!(error, RelayDispatchError::Aborted(_)) {
                    if let Some((reference, waiter)) = predecessor {
                        self.events.record(&Event::WaitingRemoved {
                            conn_id: waiter.conn_id,
                            role: waiter.role,
                            relay_id_ref: reference,
                            reason: crate::events::WaitingRemovalReason::ServerShutdown,
                            waited_ms: milliseconds(
                                self.clock.monotonic().saturating_sub(waiter.registered_at),
                            ),
                        });
                        let incoming = if viewer.conn_id == waiter.conn_id {
                            server
                        } else {
                            Some(viewer)
                        };
                        if let Some(context) = incoming {
                            self.aborted(
                                context,
                                Stage::Register,
                                mode,
                                AbortReason::ServerShutdown,
                            );
                        }
                    } else {
                        self.aborted(
                            viewer,
                            Stage::TargetConnect,
                            mode,
                            AbortReason::ServerShutdown,
                        );
                    }
                }
                return Err(error);
            }
        };
        let mut active_guard = ActiveGuard {
            runtime,
            session_id: model.id().clone(),
            relay_id: pair.relay.as_ref().map(|(id, _, _)| id.clone()),
            control: Arc::clone(&control),
            clock: self.clock.as_ref(),
            events: self.events.as_ref(),
            model,
            metadata,
            error_kind: Mutex::new(None),
        };
        // A deny list published after the register check, while this pair
        // was claimed or its target was connecting, is checked once the
        // session is registered: any later change reaches it through
        // `close_denied` (OPS-R55).
        runtime.close_if_denied(
            &active_guard.session_id,
            &control,
            &pair.viewer.context,
            pair.peer.server(),
            self.clock.as_ref(),
        );
        // Declare stream ownership after its registry guard: cancellation drops
        // streams and permits before releasing active ID occupancy.
        let mut pair = pair;
        let relay_id = pair.relay.as_ref().map(|(id, _, _)| id);
        let observed = Mutex::new(vnc_relay_domain::session::State::Active);
        // Bytes already added to `vnc_relay.session.io`, per direction
        // (metrics-v1 §1.3). The session counts start at zero.
        let reported = [AtomicU64::new(0), AtomicU64::new(0)];
        let result = {
            let session_deadline = match (
                pair.viewer
                    .ticket
                    .as_ref()
                    .and_then(|binding| binding.session_deadline),
                pair.other.session_deadline,
            ) {
                (Some(left), Some(right)) => Some(left.min(right)),
                (left, right) => left.or(right),
            };
            let engine = session::run_session_controlled(
                pair.viewer.stream.as_mut(),
                pair.other.stream.as_mut(),
                std::mem::take(&mut pair.viewer.trailing),
                std::mem::take(&mut pair.other.trailing),
                &mut active_guard.model,
                self.clock.as_ref(),
                runtime.lifecycle(),
                [pair.viewer.context.buffer_bytes, pair.other.buffer_bytes],
                self.settings.as_ref(),
                admin_close,
                session_deadline,
                |session, error_kind| {
                    *observed
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = session.state();
                    *active_guard
                        .error_kind
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = error_kind;
                    for (direction, reported) in
                        [Direction::ViewerToTarget, Direction::TargetToViewer]
                            .into_iter()
                            .zip(&reported)
                    {
                        let total = session.bytes(direction);
                        let before = reported.swap(total, Ordering::Relaxed);
                        if total > before {
                            self.metrics.add_io(direction, total - before);
                        }
                    }
                    let mut state = runtime.lock();
                    if let Some(snapshot) = state.active.get_mut(session.id()) {
                        snapshot.state = session.state();
                        snapshot.bytes_viewer_to_target = session.bytes(Direction::ViewerToTarget);
                        snapshot.bytes_target_to_viewer = session.bytes(Direction::TargetToViewer);
                    }
                    if session.state() == vnc_relay_domain::session::State::Closing
                        && let Some(id) = relay_id
                    {
                        state.matching.begin_closing(id, session.id());
                    }
                },
            );
            let mut engine = pin!(engine);
            future::poll_fn(|cx| {
                runtime.force_if_due(self.clock.as_ref(), self.events.as_ref());
                // Acceptance and natural transitions share this synchronous poll lock.
                // No guard survives Pending, and registry callers release their lock first.
                let mut control = control
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let result = engine.as_mut().poll(cx);
                control.closing |= *observed
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    != vnc_relay_domain::session::State::Active;
                result
            })
            .await
        };
        let error_kind = result.map_err(RelayDispatchError::Session)?;
        // The engine may see G expire on its own clock read, after the check
        // above. Force is published first, so `shutdown_forced` precedes this
        // `session_closed` and still counts the session (ops-info-v2 §1.5).
        runtime.force_if_due(self.clock.as_ref(), self.events.as_ref());
        let relay = pair.relay.take();
        // Both sockets must be gone before either L place is released.
        let OwnedConnection {
            stream: viewer_stream,
            permit: viewer_permit,
            ..
        } = pair.viewer;
        let Endpoint {
            stream: other_stream,
            permit: other_permit,
            ..
        } = pair.other;
        drop(viewer_stream);
        drop(other_stream);
        drop(viewer_permit);
        drop(other_permit);
        let closed = active_guard
            .model
            .finish(self.clock.wall(), self.clock.monotonic())
            .map_err(RelayDispatchError::Session)?;
        let mut control = control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut state = runtime.lock();
        if let Some((id, _, _)) = &relay {
            state.matching.begin_closing(id, closed.id());
            state.matching.release(id, closed.id());
        }
        state.active.remove(closed.id());
        let metadata = active_guard.metadata.clone();
        state.controls.remove(closed.id());
        let reference = relay.map(|(_, reference, _)| reference);
        self.events.record(&Event::SessionClosed {
            session_id: closed.id().clone(),
            mode,
            viewer_transport: transport,
            started_at: closed.started_at(),
            duration_ms: milliseconds(closed.duration()),
            bytes_viewer_to_target: closed.bytes(Direction::ViewerToTarget),
            bytes_target_to_viewer: closed.bytes(Direction::TargetToViewer),
            close_cause: closed.close_cause(),
            side: closed.close_side(),
            error_kind,
            relay_id_ref: reference.clone(),
            admin_account: control
                .admin
                .as_ref()
                .filter(|_| closed.close_cause() == CloseCause::AdminTerminated)
                .map(|admin| admin.account.clone()),
        });
        let snapshot = ClosedSessionSnapshot::from_closed(&closed, &metadata);
        state.recent_metadata.insert(closed.id().clone(), metadata);
        if let Some(evicted) = state.recent.push(closed) {
            state.recent_metadata.remove(evicted.id());
        }
        if let Some(admin) = &control.admin {
            self.events.record(&Event::AdminTerminate {
                admin_account: admin.account.clone(),
                peer_ip: admin.peer,
                session_id: Some(snapshot.session_id.clone()),
                result: AdminTerminateOutcome::Terminated,
            });
        }
        control.completed = true;
        control
            .completion
            .send_replace(Some(Ok(Arc::new(snapshot))));
        Ok(())
    }
}

pub(crate) fn milliseconds(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::io;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::task::Context;

    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream, ReadBuf};
    use tokio::time::Instant;
    use vnc_relay_domain::entry_point::Role;
    use vnc_relay_domain::handshake::HANDSHAKE_REQUEST_LEN;

    use super::test_support::FakeRuntimeSettingsSource;
    use super::*;
    use crate::ports::{RelayStreamError, TargetError};
    use vnc_relay_domain::target_policy::TargetPolicy;

    struct FakeClock {
        epoch: Instant,
        offset: AtomicU64,
    }

    impl Clock for FakeClock {
        fn monotonic(&self) -> Duration {
            self.epoch.elapsed() + Duration::from_millis(self.offset.load(Ordering::Relaxed))
        }
        fn wall(&self) -> SystemTime {
            SystemTime::UNIX_EPOCH + self.monotonic()
        }
    }

    type OnSessionClosed = Box<dyn Fn(&Event) + Send + Sync>;

    #[derive(Default)]
    struct SpyEventSink(Mutex<Vec<Event>>, Mutex<Option<OnSessionClosed>>);
    impl EventSink for SpyEventSink {
        fn record(&self, event: &Event) {
            if matches!(event, Event::SessionClosed { .. })
                && let Some(observe) = self.1.lock().expect("closed observer").as_ref()
            {
                observe(event);
            }
            self.0.lock().expect("events").push(event.clone());
        }
    }

    struct FakeRelayStream {
        stream: DuplexStream,
        actions: Arc<Mutex<Vec<RelayCloseAction>>>,
        failure: Option<crate::events::ConnectionErrorKind>,
        block_close: bool,
        on_drop: Option<Arc<dyn Fn() + Send + Sync>>,
        eof_signal: Option<Arc<std::sync::atomic::AtomicBool>>,
        panic_after_eof: Option<Arc<std::sync::atomic::AtomicBool>>,
        /// Moves the clock by this many milliseconds when data is read.
        jump_on_data: Option<(Arc<FakeClock>, u64)>,
    }

    impl std::fmt::Debug for FakeRelayStream {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("FakeRelayStream")
                .field("actions", &self.actions)
                .field("failure", &self.failure)
                .field("block_close", &self.block_close)
                .finish_non_exhaustive()
        }
    }

    impl Drop for FakeRelayStream {
        fn drop(&mut self) {
            if let Some(on_drop) = &self.on_drop {
                on_drop();
            }
        }
    }

    impl AsyncRead for FakeRelayStream {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buffer: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            assert!(
                !self
                    .panic_after_eof
                    .as_ref()
                    .is_some_and(|flag| flag.load(Ordering::SeqCst)),
                "controlled panic after peer EOF in the same engine poll"
            );
            if let Some(kind) = self.failure.take() {
                Poll::Ready(Err(RelayStreamError::new(kind).into_io_error()))
            } else {
                let before = buffer.filled().len();
                let result = Pin::new(&mut self.stream).poll_read(cx, buffer);
                if buffer.filled().len() > before
                    && let Some((clock, by)) = self.jump_on_data.take()
                {
                    clock.offset.fetch_add(by, Ordering::Relaxed);
                }
                if matches!(result, Poll::Ready(Ok(())))
                    && buffer.filled().len() == before
                    && let Some(flag) = &self.eof_signal
                {
                    flag.store(true, Ordering::SeqCst);
                }
                result
            }
        }
    }
    impl AsyncWrite for FakeRelayStream {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            bytes: &[u8],
        ) -> Poll<io::Result<usize>> {
            Pin::new(&mut self.stream).poll_write(cx, bytes)
        }
        fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.stream).poll_flush(cx)
        }
        fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.stream).poll_shutdown(cx)
        }
    }
    impl RelayStream for FakeRelayStream {
        fn transport(&self) -> Transport {
            Transport::Tcp
        }
        fn pending_write_len(&self) -> usize {
            0
        }
        fn poll_close(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            action: RelayCloseAction,
        ) -> Poll<io::Result<()>> {
            self.actions.lock().expect("actions").push(action);
            if self.block_close {
                return Poll::Pending;
            }
            Pin::new(&mut self.stream).poll_shutdown(cx)
        }
    }
    struct StubIdSources;
    impl RelayIdSource for StubIdSources {
        fn reference(&self, _: &RelayId) -> RelayIdRef {
            // Deliberately collide references: matching must use original IDs.
            RelayIdRef::from_hash_prefix([7; 8])
        }
    }
    impl SessionIdSource for StubIdSources {
        fn session_id(&self, counter: u128) -> Id {
            Id::from_block(counter.to_be_bytes())
        }
    }

    struct Attempt {
        delay: Duration,
        result: Result<FakeRelayStream, TargetError>,
    }
    struct FakeTargetGateway {
        resolved: Mutex<Result<Vec<std::net::IpAddr>, TargetError>>,
        resolve_delay: Mutex<Duration>,
        attempts: Mutex<VecDeque<Attempt>>,
        calls: Mutex<Vec<SocketAddr>>,
        names: Mutex<Vec<String>>,
    }
    impl TargetGateway for FakeTargetGateway {
        type Stream = FakeRelayStream;
        async fn resolve(&self, name: &str) -> Result<Vec<std::net::IpAddr>, TargetError> {
            self.names.lock().expect("names").push(name.to_owned());
            let delay = *self.resolve_delay.lock().expect("delay");
            tokio::time::sleep(delay).await;
            self.resolved.lock().expect("resolved").clone()
        }
        async fn connect(&self, address: SocketAddr) -> Result<FakeRelayStream, TargetError> {
            self.calls.lock().expect("calls").push(address);
            let attempt = self.attempts.lock().expect("attempts").pop_front();
            match attempt {
                Some(attempt) => {
                    tokio::time::sleep(attempt.delay).await;
                    attempt.result
                }
                None => std::future::pending().await,
            }
        }
    }

    struct Harness {
        service: RelayService,
        runtime: RelayRuntime<FakeTargetGateway>,
        clock: Arc<FakeClock>,
        events: Arc<SpyEventSink>,
        budget: Arc<ConnectionBudget>,
        waiting: Arc<ConnectionBudget>,
        settings: Arc<FakeRuntimeSettingsSource>,
    }

    impl Harness {
        fn new(l: u32, lw: u32, b: usize, policy: &[&str]) -> Arc<Self> {
            let clock = Arc::new(FakeClock {
                epoch: Instant::now(),
                offset: AtomicU64::new(0),
            });
            let events = Arc::new(SpyEventSink::default());
            let budget = ConnectionBudget::new();
            let waiting = ConnectionBudget::new();
            let settings = FakeRuntimeSettingsSource::new();
            settings.change(|settings| {
                settings.limits.relay_connections = l;
                settings.limits.waiting = lw;
                settings.limits.buffer_bytes = b as u32;
                settings.mode1.allow_targets = Some(TargetPolicy::new(
                    policy
                        .iter()
                        .map(|item| {
                            vnc_relay_domain::target_policy::TargetItem::parse(item)
                                .expect("policy")
                        })
                        .collect(),
                ));
            });
            let connector = FakeTargetGateway {
                resolved: Mutex::new(Ok(Vec::new())),
                resolve_delay: Mutex::new(Duration::ZERO),
                attempts: Mutex::new(VecDeque::new()),
                calls: Mutex::new(Vec::new()),
                names: Mutex::new(Vec::new()),
            };
            Arc::new(Self {
                service: RelayService::new(
                    Policy {
                        mode1_enabled: true,
                        mode2_enabled: true,
                    },
                    settings.clone(),
                    clock.clone(),
                    events.clone(),
                    Arc::new(Metrics::new(clock.as_ref())),
                ),
                runtime: RelayRuntime::new(
                    connector,
                    Arc::new(StubIdSources),
                    Arc::new(StubIdSources),
                    budget.clone(),
                    waiting.clone(),
                    RelayRuntimeConfig { recent_closed: 2 },
                    settings.clone(),
                ),
                clock,
                events,
                budget,
                waiting,
                settings,
            })
        }
        fn new_with_recent(l: u32, lw: u32, b: usize, recent_closed: usize) -> Arc<Self> {
            let clock = Arc::new(FakeClock {
                epoch: Instant::now(),
                offset: AtomicU64::new(0),
            });
            let events = Arc::new(SpyEventSink::default());
            let budget = ConnectionBudget::new();
            let waiting = ConnectionBudget::new();
            let settings = FakeRuntimeSettingsSource::new();
            settings.change(|settings| {
                settings.limits.relay_connections = l;
                settings.limits.waiting = lw;
                settings.limits.buffer_bytes = b as u32;
                settings.mode1.allow_targets = Some(TargetPolicy::new(vec![]));
            });
            let connector = FakeTargetGateway {
                resolved: Mutex::new(Ok(Vec::new())),
                resolve_delay: Mutex::new(Duration::ZERO),
                attempts: Mutex::new(VecDeque::new()),
                calls: Mutex::new(Vec::new()),
                names: Mutex::new(Vec::new()),
            };
            Arc::new(Self {
                service: RelayService::new(
                    Policy {
                        mode1_enabled: true,
                        mode2_enabled: true,
                    },
                    settings.clone(),
                    clock.clone(),
                    events.clone(),
                    Arc::new(Metrics::new(clock.as_ref())),
                ),
                runtime: RelayRuntime::new(
                    connector,
                    Arc::new(StubIdSources),
                    Arc::new(StubIdSources),
                    budget.clone(),
                    waiting.clone(),
                    RelayRuntimeConfig { recent_closed },
                    settings.clone(),
                ),
                clock,
                events,
                budget,
                waiting,
                settings,
            })
        }

        async fn prepare_with_options(
            &self,
            role: Role,
            request: &str,
            trailing: &[u8],
            block_close: bool,
            on_drop: Option<Arc<dyn Fn() + Send + Sync>>,
        ) -> (
            PreparedConnection<FakeRelayStream>,
            DuplexStream,
            Arc<Mutex<Vec<RelayCloseAction>>>,
        ) {
            let (stream, mut peer) = tokio::io::duplex(4096);
            let actions = Arc::new(Mutex::new(Vec::new()));
            let stream = FakeRelayStream {
                stream,
                actions: actions.clone(),
                failure: None,
                block_close,
                on_drop,
                eof_signal: None,
                panic_after_eof: None,
                jump_on_data: None,
            };
            let mut bytes = vec![0; HANDSHAKE_REQUEST_LEN];
            bytes[..request.len()].copy_from_slice(request.as_bytes());
            bytes.extend_from_slice(trailing);
            peer.write_all(&bytes).await.expect("request");
            let peer_addr = "192.0.2.2:12345"
                .parse::<SocketAddr>()
                .expect("fixture address");
            let context = ConnectionContext {
                conn_id: ConnId::next(),
                entry_point: if role == Role::Viewer {
                    EntryPoint::TcpViewer
                } else {
                    EntryPoint::TcpServer
                },
                peer_ip: PeerIp::new(peer_addr.ip()),
                forwarded_ip: None,
                peer_addr,
                accepted_wall: self.clock.wall(),
                accepted_at: self.clock.monotonic(),
                exchange_at: self.clock.monotonic(),
                buffer_bytes: self
                    .settings
                    .0
                    .read()
                    .expect("settings")
                    .limits
                    .buffer_bytes as usize,
                handshake: self.settings.0.read().expect("settings").timeouts.handshake,
            };
            let relay_limit = self
                .settings
                .0
                .read()
                .expect("settings")
                .limits
                .relay_connections;
            let prepared = self
                .service
                .handle_connection(
                    stream,
                    context,
                    None,
                    self.budget.try_acquire(relay_limit).expect("L"),
                    self.runtime.lifecycle(),
                )
                .await
                .expect("prepared");
            if role == Role::Viewer {
                let mut greeting = [0; 12];
                peer.read_exact(&mut greeting).await.expect("greeting");
                assert_eq!(&greeting, vnc_relay_domain::handshake::VIEWER_GREETING);
            }
            (prepared, peer, actions)
        }

        async fn prepare(
            &self,
            role: Role,
            request: &str,
            trailing: &[u8],
        ) -> (
            PreparedConnection<FakeRelayStream>,
            DuplexStream,
            Arc<Mutex<Vec<RelayCloseAction>>>,
        ) {
            self.prepare_with_options(role, request, trailing, false, None)
                .await
        }

        fn start(
            self: &Arc<Self>,
            prepared: PreparedConnection<FakeRelayStream>,
        ) -> tokio::task::JoinHandle<Result<(), RelayDispatchError>> {
            let harness = self.clone();
            tokio::spawn(async move { harness.service.dispatch(prepared, &harness.runtime).await })
        }

        fn events(&self) -> Vec<Event> {
            self.events.0.lock().expect("events").clone()
        }
        fn snapshot(&self) -> RelaySnapshot {
            self.runtime.snapshot(self.clock.as_ref())
        }
        fn free_places(&self, budget: &Arc<ConnectionBudget>) -> usize {
            let settings = self.settings.0.read().expect("settings");
            let limit = if Arc::ptr_eq(budget, &self.waiting) {
                settings.limits.waiting
            } else {
                settings.limits.relay_connections
            };
            free_places(budget, limit)
        }
        fn stop(&self) {
            self.service.request_shutdown(&self.runtime, Duration::ZERO);
        }
    }

    async fn settle() {
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
    }

    fn free_places(budget: &Arc<ConnectionBudget>, limit: u32) -> usize {
        limit.saturating_sub(budget.current()) as usize
    }

    fn bind_ticket(
        prepared: &mut PreparedConnection<FakeRelayStream>,
        rid: &str,
        sx: Option<Duration>,
    ) {
        prepared.ticket = Some(TicketBinding {
            jti: "relay-ticket".to_owned(),
            relay_id: RelayId::parse(rid).expect("rid"),
            session_deadline: sx,
        });
    }

    fn deny_fixture_peer() -> vnc_relay_domain::deny_list::DenyList {
        let item = vnc_relay_domain::allow_list::IpItem::parse("192.0.2.0/24")
            .unwrap_or_else(|error| panic!("deny item: {error:?}"));
        vnc_relay_domain::deny_list::DenyList::new(vec![
            vnc_relay_domain::deny_list::DenyEntry::new("192.0.2.0/24".to_owned(), item),
        ])
    }

    /// spec: relay.md:RLY-033 partial
    #[tokio::test(start_paused = true)]
    async fn denied_client_is_rejected_at_registration_without_waiting() {
        let harness = Harness::new(3, 2, 8, &[]);
        harness
            .settings
            .change(|settings| settings.relay.deny = deny_fixture_peer());
        let (prepared, _peer, _) = harness.prepare(Role::Server, "ID:1", b"").await;
        let task = harness.start(prepared);
        settle().await;
        let _ = task.await.expect("task");
        assert!(harness.snapshot().waiting.is_empty());
        assert_eq!(harness.free_places(&harness.waiting), 2);
        assert!(harness.events().iter().any(|event| matches!(
            event,
            Event::RegistrationRejected {
                reason: RejectReason::IpDenied,
                relay_id_ref: Some(_),
                ..
            }
        )));
    }

    /// spec: relay.md:RLY-034 partial
    /// spec: operations.md:OPS-101 partial
    #[tokio::test(start_paused = true)]
    async fn deny_change_closes_waiting_and_active_connections_of_denied_clients() {
        let harness = Harness::new(4, 2, 8, &[]);
        let (prepared, _waiting_peer, waiting_actions) =
            harness.prepare(Role::Server, "ID:1", b"").await;
        let waiting_task = harness.start(prepared);
        let (prepared, _viewer_peer, viewer_actions) =
            harness.prepare(Role::Viewer, "ID:2", b"").await;
        let viewer_task = harness.start(prepared);
        let (prepared, _server_peer, server_actions) =
            harness.prepare(Role::Server, "ID:2", b"").await;
        let server_task = harness.start(prepared);
        settle().await;
        assert_eq!(harness.snapshot().waiting.len(), 1);
        assert_eq!(harness.snapshot().active.len(), 1);

        // An unchanged list closes nothing.
        harness.runtime.close_denied(harness.clock.as_ref());
        settle().await;
        assert_eq!(harness.snapshot().waiting.len(), 1);
        assert_eq!(harness.snapshot().active.len(), 1);

        harness
            .settings
            .change(|settings| settings.relay.deny = deny_fixture_peer());
        harness.runtime.close_denied(harness.clock.as_ref());
        let _ = waiting_task.await.expect("waiting task");
        let _ = viewer_task.await.expect("viewer task");
        let _ = server_task.await.expect("server task");
        let snapshot = harness.snapshot();
        assert!(snapshot.waiting.is_empty());
        assert!(snapshot.active.is_empty());
        assert_eq!(snapshot.recent_closed[0].close_cause, CloseCause::IpDenied);
        assert!(harness.events().iter().any(|event| matches!(
            event,
            Event::WaitingRemoved {
                reason: crate::events::WaitingRemovalReason::IpDenied,
                ..
            }
        )));
        for actions in [&waiting_actions, &viewer_actions, &server_actions] {
            assert!(
                actions
                    .lock()
                    .expect("actions")
                    .contains(&RelayCloseAction::IpDenied)
            );
        }
        assert_eq!(harness.free_places(&harness.budget), 4);
        assert_eq!(harness.free_places(&harness.waiting), 2);
    }

    /// A deny change published while a Mode I target connect is in flight:
    /// the enforcement scan finds no session yet, so the activation recheck
    /// reads the new list and closes the session it just registered.
    /// spec: relay.md:RLY-034 partial
    #[tokio::test(start_paused = true)]
    async fn deny_change_racing_a_target_connect_closes_the_session_at_activation() {
        let harness = Harness::new(3, 1, 8, &["192.0.2.0/24:5900"]);
        let (stream, _target_peer) = tokio::io::duplex(4096);
        let target_actions = Arc::new(Mutex::new(Vec::new()));
        harness
            .runtime
            .connector
            .attempts
            .lock()
            .expect("attempts")
            .push_back(Attempt {
                delay: Duration::from_secs(1),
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
        let (prepared, _viewer, viewer_actions) =
            harness.prepare(Role::Viewer, "192.0.2.10:5900", b"").await;
        let task = harness.start(prepared);
        settle().await;
        assert!(harness.snapshot().active.is_empty());
        harness
            .settings
            .change(|settings| settings.relay.deny = deny_fixture_peer());
        harness.runtime.close_denied(harness.clock.as_ref());
        // A session that keeps running would wait here forever.
        let _ = tokio::time::timeout(Duration::from_secs(60), task)
            .await
            .expect("the denied session closes")
            .expect("task");
        let snapshot = harness.snapshot();
        assert!(snapshot.active.is_empty());
        assert_eq!(snapshot.recent_closed[0].close_cause, CloseCause::IpDenied);
        assert!(
            viewer_actions
                .lock()
                .expect("actions")
                .contains(&RelayCloseAction::IpDenied)
        );
        assert_eq!(harness.free_places(&harness.budget), 3);
    }

    /// spec: relay.md:RLY-029 partial
    /// spec: relay.md:RLY-032 partial
    #[tokio::test(start_paused = true)]
    async fn ticket_mismatch_preserves_waiter_and_exact_id_match_then_succeeds() {
        for role in [Role::Viewer, Role::Server] {
            let harness = Harness::new(4, 3, 8, &[]);
            let opposite = if role == Role::Viewer {
                Role::Server
            } else {
                Role::Viewer
            };
            let (waiting, _peer, _) = harness.prepare(opposite, "ID:123", b"").await;
            let waiting_id = waiting.context.conn_id;
            let waiter = harness.start(waiting);
            settle().await;
            let (mut wrong, _peer, actions) = harness.prepare(role, "ID:123", b"").await;
            bind_ticket(&mut wrong, "0123", None);
            let wrong_context = wrong.context;
            assert!(matches!(
                harness.service.dispatch(wrong, &harness.runtime).await,
                Err(RelayDispatchError::Rejected(
                    RejectReason::TicketRelayMismatch
                ))
            ));
            assert_eq!(
                *actions.lock().expect("actions"),
                [RelayCloseAction::TicketRelayMismatch]
            );
            assert_eq!(harness.snapshot().waiting.len(), 1);
            assert_eq!(harness.snapshot().waiting[0].context.conn_id, waiting_id);
            let rejected = harness
                .events()
                .into_iter()
                .filter(|event| matches!(event, Event::TicketRelayMismatch { .. }))
                .collect::<Vec<_>>();
            assert_eq!(rejected.len(), 1);
            assert_eq!(rejected[0].level(), crate::events::Level::Warn);
            assert!(matches!(&rejected[0], Event::TicketRelayMismatch {
                conn_id, entry_point, peer_ip, forwarded_ip: None,
                mode: Mode::Mode2, relay_id_ref: Some(reference), ticket_jti,
            } if *conn_id == wrong_context.conn_id
                && *entry_point == wrong_context.entry_point
                && *peer_ip == wrong_context.peer_ip
                && *reference == RelayIdRef::from_hash_prefix([7; 8])
                && ticket_jti == "relay-ticket"));
            let (mut correct, _peer, _) = harness.prepare(role, "ID:123", b"").await;
            bind_ticket(&mut correct, "123", None);
            let active = harness.start(correct);
            settle().await;
            assert_eq!(harness.snapshot().active.len(), 1);
            assert!(harness.snapshot().waiting.is_empty());
            harness.stop();
            waiter.await.expect("waiter").expect("handoff");
            active.await.expect("active").expect("cleanup");
        }
    }

    /// spec: relay.md:RLY-030 partial
    #[tokio::test(start_paused = true)]
    async fn ticket_viewer_mode_one_never_connects_or_registers() {
        let harness = Harness::new(2, 1, 8, &["192.0.2.1:5900"]);
        let (mut prepared, _peer, actions) =
            harness.prepare(Role::Viewer, "192.0.2.1:5900", b"").await;
        bind_ticket(&mut prepared, "123", None);
        assert!(matches!(
            harness.service.dispatch(prepared, &harness.runtime).await,
            Err(RelayDispatchError::Rejected(
                RejectReason::TicketRelayMismatch
            ))
        ));
        assert_eq!(
            *actions.lock().expect("actions"),
            [RelayCloseAction::TicketRelayMismatch]
        );
        assert!(
            harness
                .runtime
                .connector
                .calls
                .lock()
                .expect("calls")
                .is_empty()
        );
        assert!(harness.snapshot().waiting.is_empty());
        assert!(matches!(&harness.events()[0], Event::TicketRelayMismatch {
            mode: Mode::Mode1, relay_id_ref: None, ticket_jti, ..
        } if ticket_jti == "relay-ticket"));
    }

    /// spec: relay.md:RLY-031 partial
    #[tokio::test(start_paused = true)]
    async fn ticket_waiting_uses_earlier_sx_or_w_and_w_wins_ties() {
        for (sx, elapsed) in [
            (Some(4), 4),
            (Some(4), 11),
            (Some(10), 10),
            (Some(11), 10),
            (None, 10),
        ] {
            let harness = Harness::new(2, 1, 8, &[]);
            harness
                .settings
                .change(|settings| settings.timeouts.wait = Duration::from_secs(10));
            let (mut prepared, _peer, actions) = harness.prepare(Role::Server, "ID:123", b"").await;
            bind_ticket(
                &mut prepared,
                "123",
                sx.map(|secs| harness.clock.monotonic() + Duration::from_secs(secs)),
            );
            let waiter = harness.start(prepared);
            settle().await;
            harness.settings.change(|settings| {
                settings.timeouts.wait = Duration::from_secs(1);
                settings.relay.ticket.server.enabled = false;
            });
            tokio::time::advance(Duration::from_secs(elapsed)).await;
            waiter.await.expect("waiter").expect("cleanup");
            let session_expired = sx == Some(4);
            assert_eq!(
                *actions.lock().expect("actions"),
                [if session_expired {
                    RelayCloseAction::SessionExpired
                } else {
                    RelayCloseAction::WaitingExpired
                }]
            );
            let events = harness.events();
            assert_eq!(events.len(), 2);
            assert!(
                matches!(
                    &events[1],
                    Event::WaitingRemoved {
                        reason: crate::events::WaitingRemovalReason::SessionExpired,
                        ..
                    }
                ) == session_expired
            );
            if session_expired {
                assert_eq!(events[1].level(), crate::events::Level::Info);
            } else {
                assert!(matches!(&events[1], Event::WaitingExpired { .. }));
            }
            assert!(harness.snapshot().waiting.is_empty());
            assert_eq!(harness.waiting.current(), 0);
            assert_eq!(harness.budget.current(), 0);
        }
    }

    /// spec: relay.md:RLY-031 partial
    #[tokio::test(start_paused = true)]
    async fn ticket_arrival_removes_expired_waiter_before_claiming() {
        let harness = Harness::new(3, 2, 8, &[]);
        let (mut prepared, _server, actions) = harness.prepare(Role::Server, "ID:123", b"").await;
        bind_ticket(
            &mut prepared,
            "123",
            Some(harness.clock.monotonic() + Duration::from_secs(4)),
        );
        let mut waiter = pin!(harness.service.dispatch(prepared, &harness.runtime));
        future::poll_fn(|cx| {
            assert!(waiter.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        let (incoming, _viewer, _) = harness.prepare(Role::Viewer, "ID:123", b"").await;
        harness.clock.offset.fetch_add(4_000, Ordering::Relaxed);
        let mut incoming = pin!(harness.service.dispatch(incoming, &harness.runtime));
        future::poll_fn(|cx| {
            assert!(incoming.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        assert_eq!(harness.snapshot().waiting.len(), 1);
        assert!(harness.snapshot().active.is_empty());
        assert!(
            actions
                .lock()
                .expect("actions")
                .contains(&RelayCloseAction::SessionExpired)
        );
        waiter.await.expect("old waiter removed");
        harness.stop();
        incoming.await.expect("new waiter removed");
    }

    /// spec: relay.md:RLY-031 partial
    #[tokio::test(start_paused = true)]
    async fn arrival_crossing_both_deadlines_preserves_earlier_ticket_expiry() {
        struct ArrivalClock(Arc<FakeClock>);
        impl Clock for ArrivalClock {
            fn monotonic(&self) -> Duration {
                // The first observation sees a live waiter. The next sees W.
                let now = self.0.monotonic();
                self.0.offset.store(2_000, Ordering::Relaxed);
                now
            }

            fn wall(&self) -> SystemTime {
                self.0.wall()
            }
        }

        let harness = Harness::new(3, 1, 8, &[]);
        harness
            .settings
            .change(|settings| settings.timeouts.wait = Duration::from_secs(2));
        let (mut viewer, _viewer_peer, actions) =
            harness.prepare(Role::Viewer, "ID:123", b"").await;
        let old = viewer.context().conn_id;
        bind_ticket(&mut viewer, "123", Some(Duration::from_secs(1)));
        let waiter = harness.start(viewer);
        settle().await;
        let (server, _server_peer, _) = harness.prepare(Role::Server, "ID:123", b"").await;
        let new = server.context().conn_id;
        let arrival = RelayService::new(
            Policy {
                mode1_enabled: true,
                mode2_enabled: true,
            },
            harness.settings.clone(),
            Arc::new(ArrivalClock(harness.clock.clone())),
            harness.events.clone(),
            harness.service.metrics().clone(),
        );
        let mut incoming = pin!(arrival.dispatch(server, &harness.runtime));
        future::poll_fn(|cx| {
            assert!(incoming.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        waiter.await.expect("old waiter").expect("handoff");
        assert_eq!(
            *actions.lock().expect("actions"),
            [RelayCloseAction::SessionExpired]
        );
        assert!(harness.events().iter().any(|event| matches!(
            event,
            Event::WaitingRemoved {
                conn_id,
                reason: crate::events::WaitingRemovalReason::SessionExpired,
                ..
            } if *conn_id == old
        )));
        let snapshot = harness.snapshot();
        assert_eq!(snapshot.waiting.len(), 1);
        assert_eq!(snapshot.waiting[0].context.conn_id, new);
        assert!(snapshot.active.is_empty());
        harness.stop();
        incoming.await.expect("new waiter removed");
        assert_eq!(harness.waiting.current(), 0);
    }

    /// spec: relay.md:RLY-031 partial
    /// spec: management.md:MGT-052 partial
    #[tokio::test(start_paused = true)]
    async fn ticket_active_session_uses_earliest_endpoint_and_records_recent_close() {
        for (viewer_sx, server_sx) in [
            (Some(4), None),
            (None, Some(4)),
            (Some(4), Some(8)),
            (Some(8), Some(4)),
            (Some(4), Some(4)),
            (None, None),
        ] {
            let harness = Harness::new(3, 2, 8, &[]);
            let now = harness.clock.monotonic();
            let (mut server, _server_peer, server_actions) =
                harness.prepare(Role::Server, "ID:123", b"").await;
            bind_ticket(
                &mut server,
                "123",
                server_sx.map(|secs| now + Duration::from_secs(secs)),
            );
            let waiter = harness.start(server);
            settle().await;
            let (mut viewer, _viewer_peer, viewer_actions) =
                harness.prepare(Role::Viewer, "ID:123", b"").await;
            bind_ticket(
                &mut viewer,
                "123",
                viewer_sx.map(|secs| now + Duration::from_secs(secs)),
            );
            let active = harness.start(viewer);
            settle().await;
            assert_eq!(harness.snapshot().active.len(), 1);
            harness.settings.change(|settings| {
                settings.relay.ticket.viewer.enabled = false;
                settings.relay.ticket.server.enabled = false;
            });
            tokio::time::advance(Duration::from_secs(4)).await;
            settle().await;
            if viewer_sx.is_none() && server_sx.is_none() {
                assert_eq!(harness.snapshot().active.len(), 1);
                harness.stop();
            }
            waiter.await.expect("waiter").expect("handoff");
            active.await.expect("active").expect("closed");
            let snapshot = harness.snapshot();
            assert!(snapshot.active.is_empty());
            assert_eq!(snapshot.recent_closed.len(), 1);
            let cause = if viewer_sx.is_some() || server_sx.is_some() {
                CloseCause::SessionExpired
            } else {
                CloseCause::ServerShutdown
            };
            assert_eq!(snapshot.recent_closed[0].close_cause, cause);
            if cause == CloseCause::SessionExpired {
                for actions in [viewer_actions, server_actions] {
                    assert!(
                        actions
                            .lock()
                            .expect("actions")
                            .contains(&RelayCloseAction::SessionExpired)
                    );
                }
                let event = harness
                    .events()
                    .into_iter()
                    .find(|event| matches!(event, Event::SessionClosed { .. }))
                    .expect("closed event");
                assert_eq!(event.level(), crate::events::Level::Info);
                assert!(matches!(
                    event,
                    Event::SessionClosed {
                        close_cause: CloseCause::SessionExpired,
                        side: None,
                        admin_account: None,
                        ..
                    }
                ));
            }
        }
    }

    /// spec: operations.md:OPS-050 partial
    /// spec: operations.md:OPS-054 partial
    /// spec: operations.md:OPS-055 partial
    /// spec: operations.md:OPS-056 partial
    #[tokio::test(start_paused = true)]
    async fn reload_keeps_waiting_deadlines_and_reads_new_registration_policy() {
        let harness = Harness::new(6, 3, 8, &[]);
        let (first, _first_peer, _) = harness.prepare(Role::Server, "ID:1", b"").await;
        let first = harness.start(first);
        let (second, mut second_peer, _) = harness.prepare(Role::Server, "ID:2", b"").await;
        let second = harness.start(second);
        settle().await;
        let old = harness.snapshot().waiting;
        harness.settings.change(|settings| {
            settings.limits.waiting = 1;
            settings.timeouts.wait = Duration::from_secs(1);
            settings.limits.buffer_bytes = 4;
        });
        let (third, _third_peer, _) = harness.prepare(Role::Server, "ID:3", b"").await;
        let third = harness.start(third);
        assert!(matches!(
            third.await.expect("third task"),
            Err(RelayDispatchError::Rejected(RejectReason::WaitingFull {
                limit: 1
            }))
        ));
        for waiter in harness.snapshot().waiting {
            assert_eq!(
                waiter.deadline,
                old.iter()
                    .find(|old| old.context.conn_id == waiter.context.conn_id)
                    .expect("old waiter")
                    .deadline
            );
        }
        let (viewer, _viewer_peer, _) = harness.prepare(Role::Viewer, "ID:1", b"").await;
        let viewer = harness.start(viewer);
        settle().await;
        assert_eq!(
            harness.snapshot().active.len(),
            1,
            "matching is allowed above lowered Lw"
        );
        second_peer.shutdown().await.expect("release second waiter");
        second.await.expect("second task").expect("removed waiter");
        let (fresh, _fresh_peer, _) = harness.prepare(Role::Server, "ID:3", b"").await;
        let fresh = harness.start(fresh);
        settle().await;
        let waiting = harness.snapshot().waiting;
        assert_eq!(waiting.len(), 1);
        assert_eq!(
            waiting[0].deadline - waiting[0].registered_at,
            Duration::from_secs(1)
        );
        harness.stop();
        first.await.expect("first task").expect("handoff");
        viewer
            .await
            .expect("viewer task")
            .expect("shutdown session");
        fresh.await.expect("fresh task").expect("shutdown waiter");
    }

    /// spec: operations.md:OPS-050 partial
    /// spec: operations.md:OPS-047 partial
    /// spec: operations.md:OPS-048 partial
    /// spec: operations.md:OPS-049 partial
    #[tokio::test(start_paused = true)]
    async fn reload_keeps_started_c_and_policy_but_changes_the_next_target_check() {
        let harness = Harness::new(3, 1, 8, &["host.example:5900", "192.0.2.10:5900"]);
        *harness.runtime.connector.resolved.lock().expect("resolve") =
            Ok(vec!["192.0.2.10".parse().expect("ip")]);
        *harness
            .runtime
            .connector
            .resolve_delay
            .lock()
            .expect("delay") = Duration::from_secs(2);
        let (prepared, _peer, _) = harness
            .prepare(Role::Viewer, "host.example:5900", b"")
            .await;
        let owner = harness.start(prepared);
        settle().await;
        harness.settings.change(|settings| {
            settings.timeouts.connect = Duration::from_secs(1);
            settings.mode1.allow_targets = Some(TargetPolicy::new(vec![]));
        });
        tokio::time::advance(Duration::from_secs(2)).await;
        settle().await;
        assert!(!owner.is_finished(), "started C remains four seconds");
        assert_eq!(
            harness.runtime.connector.calls.lock().expect("calls").len(),
            1,
            "started policy survives DNS"
        );
        tokio::time::advance(Duration::from_secs(2)).await;
        assert!(matches!(
            owner.await.expect("owner"),
            Err(RelayDispatchError::Target(
                crate::events::TargetFailureReason::ConnectTimeout
            ))
        ));
        let (prepared, _peer, _) = harness.prepare(Role::Viewer, "192.0.2.10:5900", b"").await;
        assert!(matches!(
            harness.service.dispatch(prepared, &harness.runtime).await,
            Err(RelayDispatchError::Rejected(RejectReason::TargetNotAllowed))
        ));
        harness.settings.change(|settings| {
            settings.mode1.allow_targets = Some(TargetPolicy::new(vec![
                vnc_relay_domain::target_policy::TargetItem::parse("192.0.2.10:5900")
                    .expect("policy"),
            ]));
        });
        let (prepared, _peer, _) = harness.prepare(Role::Viewer, "192.0.2.10:5900", b"").await;
        let owner = harness.start(prepared);
        settle().await;
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(matches!(
            owner.await.expect("new owner"),
            Err(RelayDispatchError::Target(
                crate::events::TargetFailureReason::ConnectTimeout
            ))
        ));
        assert_eq!(
            harness.runtime.connector.calls.lock().expect("calls").len(),
            2
        );
    }

    /// spec: relay.md:RLY-010 partial
    /// spec: relay.md:RLY-011 partial
    /// spec: relay.md:RLY-012 partial
    /// spec: relay.md:RLY-003 partial
    /// spec: management.md:MGT-005 partial
    #[tokio::test(start_paused = true)]
    async fn matches_both_arrival_orders_and_finishes_once_with_exact_counters() {
        for first in [Role::Viewer, Role::Server] {
            let harness = Harness::new(2, 1, 16, &[]);
            let second = if first == Role::Viewer {
                Role::Server
            } else {
                Role::Viewer
            };
            let (prepared, mut first_peer, _) = harness.prepare(first, "ID:0123", b"first").await;
            let first_task = harness.start(prepared);
            settle().await;
            assert_eq!(harness.snapshot().waiting.len(), 1);
            assert_eq!(harness.free_places(&harness.waiting), 0);
            let (prepared, mut second_peer, _) =
                harness.prepare(second, "ID:0123", b"second").await;
            let second_task = harness.start(prepared);
            settle().await;
            assert_eq!(harness.snapshot().active.len(), 1);
            assert!(harness.snapshot().waiting.is_empty());
            assert_eq!(harness.free_places(&harness.waiting), 1);
            let mut received = [0; 6];
            first_peer
                .read_exact(&mut received)
                .await
                .expect("second prefix");
            assert_eq!(&received, b"second");
            let mut received = [0; 5];
            second_peer
                .read_exact(&mut received)
                .await
                .expect("first prefix");
            assert_eq!(&received, b"first");
            first_peer.shutdown().await.expect("first eof");
            second_peer.shutdown().await.expect("second eof");
            first_task.await.expect("task").expect("handoff");
            second_task.await.expect("task").expect("session");
            let snapshot = harness.snapshot();
            assert!(snapshot.active.is_empty());
            assert_eq!(snapshot.recent_closed.len(), 1);
            let closed = &snapshot.recent_closed[0];
            assert_eq!(
                closed.bytes_viewer_to_target,
                if first == Role::Viewer { 5 } else { 6 }
            );
            assert_eq!(
                closed.bytes_target_to_viewer,
                if first == Role::Viewer { 6 } else { 5 }
            );
            assert_eq!(closed.close_cause, CloseCause::PeerEof);
            assert_eq!(harness.free_places(&harness.budget), 2);
            assert_eq!(
                harness
                    .events()
                    .iter()
                    .filter(|event| matches!(event, Event::SessionStarted { .. }))
                    .count(),
                1
            );
            assert_eq!(
                harness
                    .events()
                    .iter()
                    .filter(|event| matches!(event, Event::SessionClosed { .. }))
                    .count(),
                1
            );
        }
    }

    /// spec: relay.md:RLY-014 partial
    /// spec: relay.md:RLY-016 partial
    /// spec: operations.md:OPS-005 partial
    #[tokio::test(start_paused = true)]
    async fn waiting_cancellation_releases_resources_and_stale_cleanup_cannot_remove_replacement() {
        let harness = Harness::new(3, 1, 8, &[]);
        let (prepared, _peer, _) = harness.prepare(Role::Server, "ID:1", b"").await;
        let old_conn = prepared.context().conn_id;
        let task = harness.start(prepared);
        settle().await;
        task.abort();
        assert!(task.await.expect_err("cancelled").is_cancelled());
        assert!(harness.snapshot().waiting.is_empty());
        assert_eq!(harness.free_places(&harness.waiting), 1);
        assert_eq!(harness.free_places(&harness.budget), 3);
        let (prepared, _peer, _) = harness.prepare(Role::Server, "ID:1", b"").await;
        let task = harness.start(prepared);
        settle().await;
        let id = RelayId::parse("1").expect("id");
        assert!(
            harness
                .runtime
                .lock()
                .matching
                .remove_waiting(&id, old_conn)
                .is_none()
        );
        assert_eq!(harness.snapshot().waiting.len(), 1);
        harness.stop();
        task.await.expect("task").expect("shutdown waiting");
        assert_eq!(harness.free_places(&harness.budget), 3);
    }

    /// spec: relay.md:RLY-014 partial
    /// spec: relay.md:RLY-025 partial
    #[tokio::test(start_paused = true)]
    async fn waiting_eof_and_exact_w_deadline_remove_only_that_connection() {
        for eof in [true, false] {
            let harness = Harness::new(2, 1, 8, &[]);
            let (prepared, mut peer, actions) = harness.prepare(Role::Server, "ID:7", b"").await;
            let task = harness.start(prepared);
            settle().await;
            if eof {
                peer.shutdown().await.expect("eof");
            } else {
                tokio::time::advance(Duration::from_secs(5)).await;
            }
            task.await.expect("task").expect("wait end");
            assert!(harness.snapshot().waiting.is_empty());
            assert_eq!(harness.free_places(&harness.budget), 2);
            assert_eq!(harness.free_places(&harness.waiting), 1);
            let events = harness.events();
            assert_eq!(
                events
                    .iter()
                    .filter(|event| matches!(
                        event,
                        Event::WaitingExpired { .. } | Event::WaitingRemoved { .. }
                    ))
                    .count(),
                1
            );
            assert!(actions.lock().expect("actions").contains(&if eof {
                RelayCloseAction::PeerEof
            } else {
                RelayCloseAction::WaitingExpired
            }));
        }
    }

    /// spec: relay.md:RLY-015 partial
    /// spec: relay.md:RLY-013 partial
    /// spec: operations.md:OPS-005 partial
    #[tokio::test(start_paused = true)]
    async fn rejects_duplicates_in_waiting_active_and_closing_without_taking_lw() {
        let harness = Harness::new(4, 1, 8, &[]);
        let (prepared, mut server, _) = harness.prepare(Role::Server, "ID:3", b"").await;
        let waiter = harness.start(prepared);
        settle().await;
        let (duplicate, _peer, actions) = harness.prepare(Role::Server, "ID:3", b"").await;
        assert!(matches!(
            harness.service.dispatch(duplicate, &harness.runtime).await,
            Err(RelayDispatchError::Rejected(RejectReason::DuplicateId))
        ));
        assert!(
            actions
                .lock()
                .expect("actions")
                .contains(&RelayCloseAction::RejectDuplicate)
        );
        let (prepared, _viewer, _) = harness.prepare(Role::Viewer, "ID:3", b"").await;
        let owner = harness.start(prepared);
        settle().await;
        for closing in [false, true] {
            if closing {
                server.shutdown().await.expect("eof");
                settle().await;
                assert_eq!(
                    harness.snapshot().active[0].state,
                    vnc_relay_domain::session::State::Closing
                );
            }
            let (duplicate, _peer, actions) = harness.prepare(Role::Viewer, "ID:3", b"").await;
            assert!(matches!(
                harness.service.dispatch(duplicate, &harness.runtime).await,
                Err(RelayDispatchError::Rejected(RejectReason::DuplicateId))
            ));
            assert!(
                actions
                    .lock()
                    .expect("actions")
                    .contains(&RelayCloseAction::RejectDuplicate)
            );
            assert_eq!(harness.snapshot().active.len(), 1);
        }
        assert_eq!(harness.free_places(&harness.waiting), 1);
        harness.stop();
        waiter.await.expect("waiter").expect("handoff");
        owner.await.expect("owner").expect("forced close");
    }

    /// spec: relay.md:RLY-013 partial
    /// spec: operations.md:OPS-005 partial
    #[tokio::test(start_paused = true)]
    async fn full_waiting_budget_still_allows_match_and_never_merges_ref_collisions() {
        let harness = Harness::new(5, 1, 8, &[]);
        let (prepared, _server, _) = harness.prepare(Role::Server, "ID:01", b"").await;
        let waiter = harness.start(prepared);
        settle().await;
        let (prepared, _other, actions) = harness.prepare(Role::Viewer, "ID:1", b"").await;
        assert!(matches!(
            harness.service.dispatch(prepared, &harness.runtime).await,
            Err(RelayDispatchError::Rejected(RejectReason::WaitingFull {
                limit: 1
            }))
        ));
        assert!(
            actions
                .lock()
                .expect("actions")
                .contains(&RelayCloseAction::WaitingFull)
        );
        assert_eq!(harness.snapshot().waiting[0].relay_id.as_str(), "01");
        let (prepared, _viewer, _) = harness.prepare(Role::Viewer, "ID:01", b"").await;
        let owner = harness.start(prepared);
        settle().await;
        assert_eq!(harness.snapshot().active.len(), 1);
        assert_eq!(harness.free_places(&harness.waiting), 1);
        harness.stop();
        waiter.await.expect("waiter").expect("handoff");
        owner.await.expect("owner").expect("session");
    }

    /// spec: relay.md:RLY-018 partial
    /// spec: relay.md:RLY-014 partial
    #[tokio::test(start_paused = true)]
    async fn full_b_stops_reading_without_inventing_eof_then_drains_after_match() {
        let harness = Harness::new(2, 1, 4, &[]);
        let (prepared, mut server, _) = harness.prepare(Role::Server, "ID:5", b"1234").await;
        let waiter = harness.start(prepared);
        settle().await;
        server.write_all(b"56").await.expect("excess");
        server.shutdown().await.expect("fin behind B");
        settle().await;
        assert_eq!(harness.snapshot().waiting.len(), 1);
        let (prepared, mut viewer, _) = harness.prepare(Role::Viewer, "ID:5", b"").await;
        let owner = harness.start(prepared);
        let mut bytes = [0; 6];
        viewer
            .read_exact(&mut bytes)
            .await
            .expect("ordered payload");
        assert_eq!(&bytes, b"123456");
        viewer.shutdown().await.expect("eof");
        waiter.await.expect("waiter").expect("handoff");
        owner.await.expect("owner").expect("session");
        assert_eq!(
            harness.snapshot().recent_closed[0].bytes_target_to_viewer,
            6
        );
    }

    /// spec: operations.md:OPS-007 partial
    /// spec: operations.md:OPS-008 partial
    /// spec: operations.md:OPS-009 partial
    #[tokio::test(start_paused = true)]
    async fn grace_keeps_active_relay_until_deadline_and_emits_force_before_close() {
        for second_request in [false, true] {
            let harness = Harness::new(3, 1, 8, &[]);
            let (prepared, mut server, _) = harness.prepare(Role::Server, "ID:4", b"").await;
            let waiter = harness.start(prepared);
            settle().await;
            let (prepared, mut viewer, _) = harness.prepare(Role::Viewer, "ID:4", b"").await;
            let owner = harness.start(prepared);
            settle().await;
            harness
                .service
                .request_shutdown(&harness.runtime, Duration::from_secs(3));
            server.write_all(b"ok").await.expect("during G");
            let mut bytes = [0; 2];
            viewer.read_exact(&mut bytes).await.expect("G still relays");
            assert_eq!(&bytes, b"ok");
            assert!(matches!(
                *harness.runtime.lifecycle().borrow(),
                RelayLifecycle::Grace { .. }
            ));
            if second_request {
                harness
                    .service
                    .request_shutdown(&harness.runtime, Duration::from_secs(90));
            } else {
                tokio::time::advance(Duration::from_secs(3)).await;
            }
            waiter.await.expect("waiter").expect("handoff");
            owner.await.expect("owner").expect("force");
            assert_eq!(*harness.runtime.lifecycle().borrow(), RelayLifecycle::Force);
            let events = harness.events();
            let forced = events
                .iter()
                .position(|event| matches!(event, Event::ShutdownForced { .. }))
                .expect("forced");
            let closed = events
                .iter()
                .position(|event| matches!(event, Event::SessionClosed { .. }))
                .expect("closed");
            assert!(forced < closed);
            assert_eq!(
                events
                    .iter()
                    .filter(|event| matches!(event, Event::ShutdownForced { .. }))
                    .count(),
                1
            );
            assert_eq!(
                harness.snapshot().recent_closed[0].close_cause,
                CloseCause::ServerShutdown
            );
            assert_eq!(harness.free_places(&harness.budget), 3);
        }
    }

    /// spec: operations.md:OPS-009 partial
    /// spec: operations.md:OPS-042 partial
    #[tokio::test(start_paused = true)]
    async fn forced_dispatch_records_retained_error_kind_only_after_streams_and_permits_are_released()
     {
        use crate::events::ConnectionErrorKind;
        use vnc_relay_domain::session::Side;

        for second_request in [false, true] {
            for kind in [
                ConnectionErrorKind::IoError,
                ConnectionErrorKind::WsProtocolError,
                ConnectionErrorKind::WsTextMessage,
                ConnectionErrorKind::WsMessageTooLarge,
            ] {
                let harness = Harness::new(3, 1, 8, &[]);
                let dropped = Arc::new(AtomicU64::new(0));
                let closed = Arc::new(AtomicU64::new(0));
                let on_drop: Arc<dyn Fn() + Send + Sync> = {
                    let dropped = Arc::clone(&dropped);
                    let budget = Arc::clone(&harness.budget);
                    Arc::new(move || {
                        assert_eq!(
                            free_places(&budget, 3),
                            1,
                            "both permits outlive both streams"
                        );
                        dropped.fetch_add(1, Ordering::SeqCst);
                    })
                };
                *harness.events.1.lock().expect("closed observer") = Some({
                    let dropped = Arc::clone(&dropped);
                    let closed = Arc::clone(&closed);
                    let budget = Arc::clone(&harness.budget);
                    Box::new(move |event| {
                        assert_eq!(dropped.load(Ordering::SeqCst), 2);
                        assert_eq!(
                            free_places(&budget, 3),
                            3,
                            "SessionClosed follows permit release"
                        );
                        assert!(matches!(
                            event,
                            Event::SessionClosed {
                                close_cause: CloseCause::ConnectionError,
                                side: Some(Side::Viewer),
                                error_kind: Some(actual),
                                ..
                            } if *actual == kind
                        ));
                        closed.fetch_add(1, Ordering::SeqCst);
                    })
                });
                let (prepared, _server, server_actions) = harness
                    .prepare_with_options(
                        Role::Server,
                        "ID:41",
                        b"",
                        true,
                        Some(Arc::clone(&on_drop)),
                    )
                    .await;
                let waiter = harness.start(prepared);
                settle().await;
                let (mut prepared, _viewer, viewer_actions) = harness
                    .prepare_with_options(Role::Viewer, "ID:41", b"", true, Some(on_drop))
                    .await;
                prepared.stream_mut().failure = Some(kind);
                let owner = harness.start(prepared);
                settle().await;
                assert_eq!(harness.snapshot().active.len(), 1);
                assert!(
                    viewer_actions
                        .lock()
                        .expect("actions")
                        .contains(&RelayCloseAction::StreamError(kind))
                );
                assert_eq!(dropped.load(Ordering::SeqCst), 0);
                assert_eq!(closed.load(Ordering::SeqCst), 0);
                assert_eq!(harness.free_places(&harness.budget), 1);

                harness
                    .service
                    .request_shutdown(&harness.runtime, Duration::from_secs(1));
                if second_request {
                    harness
                        .service
                        .request_shutdown(&harness.runtime, Duration::ZERO);
                } else {
                    tokio::time::advance(Duration::from_secs(1)).await;
                }
                waiter.await.expect("waiter").expect("handoff");
                owner.await.expect("owner").expect("forced error cleanup");
                assert_eq!(closed.load(Ordering::SeqCst), 1);
                assert!(
                    server_actions
                        .lock()
                        .expect("actions")
                        .contains(&RelayCloseAction::StreamError(ConnectionErrorKind::IoError))
                );
                assert!(harness.snapshot().active.is_empty());
                assert_eq!(
                    harness
                        .events()
                        .iter()
                        .filter(|event| matches!(event, Event::SessionClosed { .. }))
                        .count(),
                    1
                );
            }
        }
    }

    /// spec: relay.md:RLY-006 partial
    /// spec: relay.md:RLY-007 partial
    /// spec: relay.md:RLY-008 partial
    /// spec: relay.md:RLY-009 partial
    #[tokio::test(start_paused = true)]
    async fn target_policy_dns_and_connection_failures_keep_distinct_reasons() {
        use crate::events::TargetFailureReason;
        for (policy, resolved, failure, expected) in [
            (vec![], Ok(vec![]), None, "target_not_allowed"),
            (
                vec!["host.example:5900"],
                Err(TargetError::ResolveFailed),
                None,
                "resolve_failed",
            ),
            (
                vec!["host.example:5900"],
                Ok(vec![]),
                None,
                "resolve_failed",
            ),
            (
                vec!["host.example:5900"],
                Ok(vec!["192.0.2.10".parse().expect("ip")]),
                None,
                "target_not_allowed",
            ),
            (
                vec!["host.example:5900", "192.0.2.10:5900"],
                Ok(vec!["192.0.2.10".parse().expect("ip")]),
                Some(TargetError::ConnectRefused),
                "connect_refused",
            ),
            (
                vec!["host.example:5900", "192.0.2.10:5900"],
                Ok(vec!["192.0.2.10".parse().expect("ip")]),
                Some(TargetError::ConnectError),
                "connect_error",
            ),
        ] {
            let harness = Harness::new(2, 1, 8, &policy);
            *harness.runtime.connector.resolved.lock().expect("resolve") = resolved;
            if let Some(error) = failure {
                harness
                    .runtime
                    .connector
                    .attempts
                    .lock()
                    .expect("attempts")
                    .push_back(Attempt {
                        delay: Duration::ZERO,
                        result: Err(error),
                    });
            }
            let (prepared, _peer, actions) = harness
                .prepare(Role::Viewer, "host.example:5900", b"")
                .await;
            let result = harness
                .service
                .dispatch(prepared, &harness.runtime)
                .await
                .expect_err("failure");
            assert_eq!(result.to_string(), expected);
            assert_eq!(harness.free_places(&harness.budget), 2);
            assert!(harness.snapshot().active.is_empty());
            assert_eq!(harness.runtime.lock().next_session, Some(0));
            let events = harness.events();
            assert_eq!(events.len(), 1);
            if expected == "target_not_allowed" {
                assert!(matches!(
                    events[0],
                    Event::TargetRejected {
                        reason: RejectReason::TargetNotAllowed,
                        ..
                    }
                ));
                assert!(
                    actions
                        .lock()
                        .expect("actions")
                        .contains(&RelayCloseAction::TargetNotAllowed)
                );
            } else {
                let expected = match expected {
                    "resolve_failed" => TargetFailureReason::ResolveFailed,
                    "connect_refused" => TargetFailureReason::ConnectRefused,
                    _ => TargetFailureReason::ConnectError,
                };
                assert!(
                    matches!(events[0], Event::TargetConnectFailed { reason, .. } if reason == expected)
                );
                assert!(
                    actions
                        .lock()
                        .expect("actions")
                        .contains(&RelayCloseAction::TargetConnectFailed)
                );
            }
        }
    }

    /// spec: relay.md:RLY-006 partial
    /// spec: relay.md:RLY-009 partial
    /// spec: relay.md:RLY-003 partial
    /// spec: operations.md:OPS-023 partial
    #[tokio::test(start_paused = true)]
    async fn target_candidates_are_sequential_final_ip_checked_and_reuse_one_l_slot() {
        let harness = Harness::new(2, 1, 8, &["host.example:5900", "192.0.2.0/24:5900"]);
        *harness.runtime.connector.resolved.lock().expect("resolve") = Ok(vec![
            "203.0.113.1".parse().expect("blocked"),
            "192.0.2.10".parse().expect("first"),
            "::ffff:192.0.2.11".parse().expect("mapped"),
        ]);
        let (stream, mut target_peer) = tokio::io::duplex(4096);
        let target_actions = Arc::new(Mutex::new(Vec::new()));
        harness
            .runtime
            .connector
            .attempts
            .lock()
            .expect("attempts")
            .extend([
                Attempt {
                    delay: Duration::ZERO,
                    result: Err(TargetError::ConnectRefused),
                },
                Attempt {
                    delay: Duration::ZERO,
                    result: Ok(FakeRelayStream {
                        stream,
                        actions: target_actions,
                        failure: None,
                        block_close: false,
                        on_drop: None,
                        eof_signal: None,
                        panic_after_eof: None,
                        jump_on_data: None,
                    }),
                },
            ]);
        let (prepared, mut viewer, _) = harness
            .prepare(Role::Viewer, "host.example:5900", b"request")
            .await;
        viewer.shutdown().await.expect("viewer eof");
        target_peer.write_all(b"reply").await.expect("reply");
        target_peer.shutdown().await.expect("target eof");
        harness
            .service
            .dispatch(prepared, &harness.runtime)
            .await
            .expect("session");
        let mut request = [0; 7];
        target_peer.read_exact(&mut request).await.expect("request");
        assert_eq!(&request, b"request");
        let mut reply = [0; 5];
        viewer.read_exact(&mut reply).await.expect("reply");
        assert_eq!(&reply, b"reply");
        assert_eq!(
            *harness.runtime.connector.calls.lock().expect("calls"),
            [
                "192.0.2.10:5900".parse::<SocketAddr>().expect("first"),
                "192.0.2.11:5900".parse::<SocketAddr>().expect("second"),
            ]
        );
        assert_eq!(
            harness.snapshot().recent_closed[0].bytes_viewer_to_target,
            7
        );
        assert_eq!(
            harness.snapshot().recent_closed[0].bytes_target_to_viewer,
            5
        );
        assert_eq!(harness.free_places(&harness.budget), 2);
    }

    /// spec: relay.md:RLY-009 partial
    /// spec: operations.md:OPS-023 partial
    #[tokio::test(start_paused = true)]
    async fn c_includes_dns_and_all_attempts_and_target_l_exhaustion_never_connects() {
        use crate::events::TargetFailureReason;
        let harness = Harness::new(2, 1, 8, &["host.example:5900", "192.0.2.10:5900"]);
        *harness.runtime.connector.resolved.lock().expect("resolve") =
            Ok(vec!["192.0.2.10".parse().expect("ip")]);
        *harness
            .runtime
            .connector
            .resolve_delay
            .lock()
            .expect("delay") = Duration::from_secs(3);
        harness
            .runtime
            .connector
            .attempts
            .lock()
            .expect("attempts")
            .push_back(Attempt {
                delay: Duration::from_secs(2),
                result: Err(TargetError::ConnectRefused),
            });
        let (prepared, _peer, _) = harness
            .prepare(Role::Viewer, "host.example:5900", b"")
            .await;
        assert!(matches!(
            harness.service.dispatch(prepared, &harness.runtime).await,
            Err(RelayDispatchError::Target(
                TargetFailureReason::ConnectTimeout
            ))
        ));
        assert!(matches!(
            harness.events()[0],
            Event::TargetConnectFailed {
                elapsed_ms: 4000,
                ..
            }
        ));
        assert_eq!(harness.free_places(&harness.budget), 2);

        let harness = Harness::new(1, 1, 8, &["192.0.2.10:5900"]);
        let (prepared, _peer, _) = harness.prepare(Role::Viewer, "192.0.2.10:5900", b"").await;
        assert!(matches!(
            harness.service.dispatch(prepared, &harness.runtime).await,
            Err(RelayDispatchError::Rejected(
                RejectReason::RelayConnectionLimit { limit: 1 }
            ))
        ));
        assert!(
            harness
                .runtime
                .connector
                .calls
                .lock()
                .expect("calls")
                .is_empty()
        );
        assert!(
            harness
                .runtime
                .connector
                .names
                .lock()
                .expect("names")
                .is_empty()
        );
        assert_eq!(harness.free_places(&harness.budget), 1);
    }

    /// spec: relay.md:RLY-014 partial
    /// spec: relay.md:RLY-016 partial
    #[tokio::test(start_paused = true)]
    async fn arrival_at_w_expires_old_conn_atomically_and_delayed_waiter_cannot_touch_new_one() {
        let harness = Harness::new(3, 1, 8, &[]);
        let (prepared, _old_peer, _) = harness.prepare(Role::Server, "ID:8", b"").await;
        let old_conn = prepared.context().conn_id;
        let mut old = Box::pin(harness.service.dispatch(prepared, &harness.runtime));
        future::poll_fn(|cx| {
            assert!(old.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        // Move the application clock to exactly W without polling the old owner.
        harness.clock.offset.fetch_add(5000, Ordering::Relaxed);
        let (prepared, _new_peer, _) = harness.prepare(Role::Viewer, "ID:8", b"").await;
        let new_conn = prepared.context().conn_id;
        let new_owner = harness.start(prepared);
        settle().await;
        assert_eq!(harness.snapshot().waiting[0].context.conn_id, new_conn);
        old.await.expect("old handoff end");
        assert_eq!(harness.snapshot().waiting[0].context.conn_id, new_conn);
        assert!(harness.events().iter().any(
            |event| matches!(event, Event::WaitingExpired { conn_id, .. } if *conn_id == old_conn)
        ));
        assert!(
            !harness
                .events()
                .iter()
                .any(|event| matches!(event, Event::SessionStarted { .. }))
        );
        harness.stop();
        new_owner.await.expect("new task").expect("shutdown");
    }

    /// spec: relay.md:RLY-016 partial
    #[tokio::test(start_paused = true)]
    async fn a_new_waiter_is_served_while_the_expired_one_is_still_closing() {
        let harness = Harness::new(3, 1, 8, &[]);
        let (prepared, _old_peer, _) = harness
            .prepare_with_options(Role::Server, "ID:8", b"", true, None)
            .await;
        let mut old = Box::pin(harness.service.dispatch(prepared, &harness.runtime));
        future::poll_fn(|cx| {
            assert!(old.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        harness.clock.offset.fetch_add(5000, Ordering::Relaxed);
        let (prepared, new_peer, _) = harness.prepare(Role::Viewer, "ID:8", b"").await;
        let new_conn = prepared.context().conn_id;
        let new_owner = harness.start(prepared);
        settle().await;
        assert_eq!(harness.snapshot().waiting[0].context.conn_id, new_conn);
        // The old peer never answers its Close, so that close takes all of E.
        drop(new_peer);
        settle().await;
        assert!(harness.snapshot().waiting.is_empty());
        assert_eq!(harness.waiting.current(), 0);
        new_owner.await.expect("new task").expect("both cleaned up");
        assert_eq!(harness.budget.current(), 0);
    }

    /// spec: relay.md:RLY-031 partial
    #[tokio::test(start_paused = true)]
    async fn a_ticket_that_ran_out_after_the_exchange_neither_waits_nor_matches() {
        for with_waiter in [false, true] {
            let harness = Harness::new(3, 2, 8, &[]);
            let mut waiting_conn = None;
            let mut waiter = None;
            let mut peers = Vec::new();
            if with_waiter {
                let (prepared, peer, _) = harness.prepare(Role::Server, "ID:9", b"").await;
                waiting_conn = Some(prepared.context().conn_id);
                peers.push(peer);
                waiter = Some(harness.start(prepared));
                settle().await;
            }
            let (mut prepared, _viewer, actions) = harness.prepare(Role::Viewer, "ID:9", b"").await;
            bind_ticket(
                &mut prepared,
                "9",
                Some(harness.clock.monotonic() + Duration::from_secs(1)),
            );
            harness.clock.offset.fetch_add(1000, Ordering::Relaxed);
            assert!(matches!(
                harness.service.dispatch(prepared, &harness.runtime).await,
                Err(RelayDispatchError::Aborted(AbortReason::SessionExpired))
            ));
            assert_eq!(
                *actions.lock().expect("actions"),
                [RelayCloseAction::SessionExpired]
            );
            assert_eq!(
                harness
                    .snapshot()
                    .waiting
                    .first()
                    .map(|entry| entry.context.conn_id),
                waiting_conn
            );
            let events = harness.events();
            assert!(matches!(
                events.last(),
                Some(Event::RelayAborted {
                    stage: Stage::InitialExchange,
                    reason: AbortReason::SessionExpired,
                    ..
                })
            ));
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event, Event::SessionStarted { .. }))
            );
            harness.stop();
            if let Some(waiter) = waiter {
                waiter.await.expect("waiter task").expect("shutdown");
            }
            assert_eq!(harness.budget.current(), 0);
        }
    }

    /// spec: relay.md:RLY-034 partial
    #[tokio::test(start_paused = true)]
    async fn an_arrival_never_matches_a_waiter_that_the_current_deny_list_covers() {
        let harness = Harness::new(3, 2, 8, &[]);
        let (mut prepared, _server, actions) = harness.prepare(Role::Server, "ID:12", b"").await;
        prepared.context.peer_ip = PeerIp::new(std::net::Ipv4Addr::new(198, 51, 100, 7).into());
        let waiter = harness.start(prepared);
        settle().await;
        // The list is published, but the sweep of waiting entries has not run.
        harness.settings.change(|settings| {
            let item = vnc_relay_domain::allow_list::IpItem::parse("198.51.100.7")
                .unwrap_or_else(|error| panic!("deny item: {error:?}"));
            settings.relay.deny = vnc_relay_domain::deny_list::DenyList::new(vec![
                vnc_relay_domain::deny_list::DenyEntry::new("198.51.100.7".to_owned(), item),
            ]);
        });
        let (prepared, _viewer, _) = harness.prepare(Role::Viewer, "ID:12", b"").await;
        let viewer_conn = prepared.context().conn_id;
        let owner = harness.start(prepared);
        settle().await;
        assert!(
            actions
                .lock()
                .expect("actions")
                .contains(&RelayCloseAction::IpDenied)
        );
        assert!(
            matches!(harness.snapshot().waiting.as_slice(), [entry] if entry.context.conn_id == viewer_conn),
            "the viewer must keep waiting instead of being paired with a denied server"
        );
        let events = harness.events();
        assert!(events.iter().any(|event| matches!(
            event,
            Event::WaitingRemoved {
                reason: crate::events::WaitingRemovalReason::IpDenied,
                ..
            }
        )));
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::SessionStarted { .. }))
        );
        harness.stop();
        waiter.await.expect("denied task").expect("removed");
        owner.await.expect("viewer task").expect("shutdown");
    }

    /// spec: relay.md:RLY-020 partial
    /// spec: operations.md:OPS-007 partial
    #[tokio::test(start_paused = true)]
    async fn shutdown_aborts_connecting_and_waiting_without_issuing_session_ids() {
        let harness = Harness::new(4, 1, 8, &["192.0.2.10:5900"]);
        let (prepared, _server, _) = harness.prepare(Role::Server, "ID:9", b"").await;
        let waiter = harness.start(prepared);
        let (prepared, _viewer, _) = harness.prepare(Role::Viewer, "192.0.2.10:5900", b"").await;
        let connecting = harness.start(prepared);
        settle().await;
        assert_eq!(harness.snapshot().target_connecting, 1);
        harness
            .service
            .request_shutdown(&harness.runtime, Duration::from_secs(10));
        waiter.await.expect("waiter").expect("removed");
        assert!(matches!(
            connecting.await.expect("connecting"),
            Err(RelayDispatchError::Aborted(AbortReason::ServerShutdown))
        ));
        assert_eq!(harness.snapshot().target_connecting, 0);
        assert!(harness.snapshot().waiting.is_empty());
        assert!(harness.snapshot().active.is_empty());
        assert_eq!(harness.runtime.lock().next_session, Some(0));
        assert_eq!(harness.free_places(&harness.budget), 4);
        assert!(!harness.events().iter().any(|event| matches!(
            event,
            Event::ShutdownForced { .. } | Event::SessionStarted { .. }
        )));
    }

    /// spec: relay.md:RLY-020 partial
    /// spec: relay.md:RLY-021 partial
    #[tokio::test(start_paused = true)]
    async fn typed_waiting_error_isolated_from_an_unrelated_waiter() {
        use crate::events::{ConnectionErrorKind, WaitingRemovalReason};
        let harness = Harness::new(3, 2, 8, &[]);
        let (prepared, _healthy_peer, _) = harness.prepare(Role::Server, "ID:10", b"").await;
        let healthy = harness.start(prepared);
        let (mut prepared, _bad_peer, actions) = harness.prepare(Role::Server, "ID:11", b"").await;
        prepared.stream_mut().failure = Some(ConnectionErrorKind::WsProtocolError);
        let failed = harness.start(prepared);
        settle().await;
        failed.await.expect("failed task").expect("removed");
        assert_eq!(harness.snapshot().waiting.len(), 1);
        assert_eq!(harness.snapshot().waiting[0].relay_id.as_str(), "10");
        assert!(
            actions
                .lock()
                .expect("actions")
                .contains(&RelayCloseAction::StreamError(
                    ConnectionErrorKind::WsProtocolError
                ))
        );
        assert!(harness.events().iter().any(|event| matches!(
            event,
            Event::WaitingRemoved {
                reason: WaitingRemovalReason::ConnectionError(ConnectionErrorKind::WsProtocolError),
                ..
            }
        )));
        harness.stop();
        healthy.await.expect("healthy").expect("removed");
    }

    /// spec: relay.md:RLY-016 partial
    /// spec: relay.md:RLY-020 partial
    #[tokio::test(start_paused = true)]
    async fn cancelling_active_owner_drops_streams_permits_and_exact_session_occupancy() {
        let harness = Harness::new(3, 1, 8, &[]);
        let (prepared, _server, _) = harness.prepare(Role::Server, "ID:12", b"").await;
        let waiter = harness.start(prepared);
        settle().await;
        let (prepared, _viewer, _) = harness.prepare(Role::Viewer, "ID:12", b"").await;
        let owner = harness.start(prepared);
        settle().await;
        assert_eq!(harness.snapshot().active.len(), 1);
        owner.abort();
        assert!(owner.await.expect_err("cancelled").is_cancelled());
        waiter.await.expect("waiter").expect("handoff");
        assert!(harness.snapshot().active.is_empty());
        assert!(
            harness
                .runtime
                .lock()
                .matching
                .get(&RelayId::parse("12").expect("id"))
                .is_none()
        );
        assert_eq!(harness.free_places(&harness.budget), 3);
        assert_eq!(harness.free_places(&harness.waiting), 1);
        assert_eq!(
            harness
                .events()
                .iter()
                .filter(|event| matches!(
                    event,
                    Event::SessionClosed {
                        close_cause: CloseCause::InternalError,
                        ..
                    }
                ))
                .count(),
            1,
        );
        let (prepared, _server, _) = harness.prepare(Role::Server, "ID:12", b"").await;
        let new_owner = harness.start(prepared);
        settle().await;
        assert_eq!(harness.snapshot().waiting.len(), 1);
        harness.stop();
        new_owner.await.expect("new owner").expect("shutdown");
    }

    /// spec: relay.md:RLY-013 partial
    /// spec: relay.md:RLY-016 partial
    #[tokio::test(start_paused = true)]
    async fn checked_session_counter_uses_last_value_once_and_exhaustion_releases_claim() {
        let harness = Harness::new(3, 1, 8, &[]);
        harness.runtime.lock().next_session = Some(u128::MAX);
        let (prepared, mut server, _) = harness.prepare(Role::Server, "ID:13", b"").await;
        let waiter = harness.start(prepared);
        settle().await;
        let (prepared, mut viewer, _) = harness.prepare(Role::Viewer, "ID:13", b"").await;
        let owner = harness.start(prepared);
        settle().await;
        assert_eq!(harness.runtime.lock().next_session, None);
        assert_eq!(
            harness.snapshot().active[0].session_id,
            Id::from_block(u128::MAX.to_be_bytes())
        );
        server.shutdown().await.expect("server eof");
        viewer.shutdown().await.expect("viewer eof");
        waiter.await.expect("waiter").expect("handoff");
        owner.await.expect("owner").expect("session");
        let (prepared, _server, _) = harness.prepare(Role::Server, "ID:13", b"").await;
        let waiter = harness.start(prepared);
        settle().await;
        let (prepared, _viewer, _) = harness.prepare(Role::Viewer, "ID:13", b"").await;
        assert!(matches!(
            harness.service.dispatch(prepared, &harness.runtime).await,
            Err(RelayDispatchError::SessionIdsExhausted)
        ));
        waiter.await.expect("waiter").expect("handoff");
        assert!(harness.snapshot().active.is_empty());
        assert!(
            harness
                .runtime
                .lock()
                .matching
                .get(&RelayId::parse("13").expect("id"))
                .is_none()
        );
        assert_eq!(harness.free_places(&harness.budget), 3);
        assert_eq!(
            harness
                .events()
                .iter()
                .filter(|event| matches!(event, Event::SessionStarted { .. }))
                .count(),
            1
        );
    }

    #[tokio::test(start_paused = true)]
    async fn zero_grace_without_active_sessions_has_no_forced_event() {
        let harness = Harness::new(2, 1, 8, &[]);
        harness
            .service
            .request_shutdown(&harness.runtime, Duration::ZERO);
        harness
            .service
            .request_shutdown(&harness.runtime, Duration::ZERO);
        assert_eq!(*harness.runtime.lifecycle().borrow(), RelayLifecycle::Force);
        let events = harness.events();
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, Event::ShutdownStarted { .. }))
                .count(),
            1,
        );
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::ShutdownForced { .. }))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn zero_grace_with_active_session_records_force_once_before_close() {
        let harness = Harness::new(3, 1, 8, &[]);
        let (prepared, _server, _) = harness.prepare(Role::Server, "ID:4", b"").await;
        let waiter = harness.start(prepared);
        settle().await;
        let (prepared, _viewer, _) = harness.prepare(Role::Viewer, "ID:4", b"").await;
        let owner = harness.start(prepared);
        settle().await;
        assert_eq!(harness.snapshot().active.len(), 1);
        harness
            .service
            .request_shutdown(&harness.runtime, Duration::ZERO);
        harness
            .service
            .request_shutdown(&harness.runtime, Duration::ZERO);
        waiter
            .await
            .unwrap_or_else(|error| panic!("waiter: {error}"))
            .unwrap_or_else(|error| panic!("handoff: {error:?}"));
        owner
            .await
            .unwrap_or_else(|error| panic!("owner: {error}"))
            .unwrap_or_else(|error| panic!("force: {error:?}"));
        let events = harness.events();
        let forced = events
            .iter()
            .position(|event| {
                matches!(
                    event,
                    Event::ShutdownForced {
                        remaining_sessions: 1
                    }
                )
            })
            .unwrap_or_else(|| panic!("one active session forced"));
        let closed = events
            .iter()
            .position(|event| matches!(event, Event::SessionClosed { .. }))
            .unwrap_or_else(|| panic!("forced session closed"));
        assert!(forced < closed);
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, Event::ShutdownForced { .. }))
                .count(),
            1
        );
        assert_eq!(
            harness.snapshot().recent_closed[0].close_cause,
            CloseCause::ServerShutdown
        );
        assert!(harness.snapshot().active.is_empty());
        assert_eq!(harness.free_places(&harness.budget), 3);
    }

    /// spec: operations.md:OPS-008 partial
    #[tokio::test(start_paused = true)]
    async fn empty_shutdown_supervisor_reaches_force_without_a_forced_event() {
        let harness = Harness::new(2, 1, 8, &[]);
        harness
            .service
            .request_shutdown(&harness.runtime, Duration::from_secs(3));
        harness.service.drive_shutdown(&harness.runtime).await;
        assert_eq!(*harness.runtime.lifecycle().borrow(), RelayLifecycle::Force);
        assert!(
            !harness
                .events()
                .iter()
                .any(|event| matches!(event, Event::ShutdownForced { .. }))
        );
    }

    /// spec: relay.md:RLY-018 partial
    /// spec: relay.md:RLY-003 partial
    #[tokio::test(start_paused = true)]
    async fn waiting_partial_reads_append_without_reordering_the_prepared_prefix() {
        let harness = Harness::new(2, 1, 8, &[]);
        let (prepared, mut server, _) = harness.prepare(Role::Server, "ID:14", b"ab").await;
        let waiter = harness.start(prepared);
        settle().await;
        server.write_all(b"cd").await.expect("partial");
        settle().await;
        server.write_all(b"efgh").await.expect("fill B");
        settle().await;
        let (prepared, mut viewer, _) = harness.prepare(Role::Viewer, "ID:14", b"").await;
        let owner = harness.start(prepared);
        let mut bytes = [0; 8];
        viewer.read_exact(&mut bytes).await.expect("buffered bytes");
        assert_eq!(&bytes, b"abcdefgh");
        viewer.shutdown().await.expect("viewer eof");
        server.shutdown().await.expect("server eof");
        waiter.await.expect("waiter").expect("handoff");
        owner.await.expect("owner").expect("session");
    }

    /// spec: relay.md:RLY-014 partial
    #[tokio::test(start_paused = true)]
    async fn clock_crossing_w_during_claim_preparation_never_activates_or_issues_counter() {
        struct FakeSessionIdSource(Arc<FakeClock>);
        impl SessionIdSource for FakeSessionIdSource {
            fn session_id(&self, counter: u128) -> Id {
                self.0.offset.fetch_add(5000, Ordering::Relaxed);
                Id::from_block(counter.to_be_bytes())
            }
        }
        let mut harness = Harness::new(3, 1, 8, &[]);
        let clock = harness.clock.clone();
        Arc::get_mut(&mut harness)
            .expect("unique harness")
            .runtime
            .session_ids = Arc::new(FakeSessionIdSource(clock));
        let (prepared, _server, _) = harness.prepare(Role::Server, "ID:15", b"").await;
        let waiter = harness.start(prepared);
        settle().await;
        let (prepared, _viewer, _) = harness.prepare(Role::Viewer, "ID:15", b"").await;
        assert!(matches!(
            harness.service.dispatch(prepared, &harness.runtime).await,
            Err(RelayDispatchError::WaitingExpired)
        ));
        waiter.await.expect("waiter").expect("handoff");
        assert_eq!(harness.runtime.lock().next_session, Some(0));
        assert!(harness.snapshot().active.is_empty());
        assert_eq!(harness.free_places(&harness.budget), 3);
        assert_eq!(harness.free_places(&harness.waiting), 1);
        assert!(
            !harness
                .events()
                .iter()
                .any(|event| matches!(event, Event::SessionStarted { .. }))
        );
        assert_eq!(
            harness
                .events()
                .iter()
                .filter(|event| matches!(event, Event::WaitingExpired { .. }))
                .count(),
            1
        );
    }

    /// spec: relay.md:RLY-031 partial
    #[tokio::test(start_paused = true)]
    async fn ticket_sx_crossed_during_claim_never_activates_even_after_w() {
        struct FakeSessionIdSource(Arc<FakeClock>);
        impl SessionIdSource for FakeSessionIdSource {
            fn session_id(&self, counter: u128) -> Id {
                self.0.offset.fetch_add(11_000, Ordering::Relaxed);
                Id::from_block(counter.to_be_bytes())
            }
        }
        for role in [Role::Viewer, Role::Server] {
            let mut harness = Harness::new(3, 1, 8, &[]);
            let clock = harness.clock.clone();
            Arc::get_mut(&mut harness)
                .expect("unique harness")
                .runtime
                .session_ids = Arc::new(FakeSessionIdSource(clock));
            let (mut prepared, _peer, actions) = harness.prepare(role, "ID:123", b"").await;
            bind_ticket(
                &mut prepared,
                "123",
                Some(harness.clock.monotonic() + Duration::from_secs(4)),
            );
            let waiter = harness.start(prepared);
            settle().await;
            let opposite = if role == Role::Viewer {
                Role::Server
            } else {
                Role::Viewer
            };
            let (prepared, _peer, _) = harness.prepare(opposite, "ID:123", b"").await;
            assert!(matches!(
                harness.service.dispatch(prepared, &harness.runtime).await,
                Err(RelayDispatchError::WaitingSessionExpired)
            ));
            waiter.await.expect("waiter").expect("handoff");
            assert_eq!(harness.runtime.lock().next_session, Some(0));
            assert!(harness.snapshot().active.is_empty());
            assert!(
                actions
                    .lock()
                    .expect("actions")
                    .contains(&RelayCloseAction::SessionExpired)
            );
            assert_eq!(
                harness
                    .events()
                    .iter()
                    .filter(|event| matches!(
                        event,
                        Event::WaitingRemoved {
                            reason: crate::events::WaitingRemovalReason::SessionExpired,
                            ..
                        }
                    ))
                    .count(),
                1
            );
            assert_eq!(harness.budget.current(), 0);
        }
    }

    /// spec: relay.md:RLY-009 partial
    /// spec: operations.md:OPS-023 partial
    #[tokio::test(start_paused = true)]
    async fn target_k_failure_is_terminal_but_other_candidate_errors_are_aggregated() {
        for (first_error, expected_attempts) in [
            (TargetError::KeepaliveFailed, 1),
            (TargetError::ConnectError, 2),
        ] {
            let harness = Harness::new(2, 1, 8, &["host.example:5900", "192.0.2.0/24:5900"]);
            let first_ip = "192.0.2.10".parse().expect("first IP");
            let second_ip = "192.0.2.11".parse().expect("second IP");
            *harness.runtime.connector.resolved.lock().expect("resolve") =
                Ok(vec![first_ip, second_ip]);
            harness
                .runtime
                .connector
                .attempts
                .lock()
                .expect("attempts")
                .extend([
                    Attempt {
                        delay: Duration::ZERO,
                        result: Err(first_error),
                    },
                    Attempt {
                        delay: Duration::ZERO,
                        result: Err(TargetError::ConnectRefused),
                    },
                ]);
            let (prepared, _peer, _) = harness
                .prepare(Role::Viewer, "host.example:5900", b"")
                .await;
            assert!(matches!(
                harness.service.dispatch(prepared, &harness.runtime).await,
                Err(RelayDispatchError::Target(
                    crate::events::TargetFailureReason::ConnectError
                ))
            ));
            assert_eq!(
                harness.runtime.connector.calls.lock().expect("calls").len(),
                expected_attempts
            );
            assert!(harness.snapshot().active.is_empty());
            assert_eq!(harness.runtime.lock().next_session, Some(0));
            assert_eq!(harness.free_places(&harness.budget), 2);
            assert!(matches!(
                harness.events()[0],
                Event::TargetConnectFailed {
                    reason: crate::events::TargetFailureReason::ConnectError,
                    target_ip: Some(ip),
                    ..
                } if ip == if expected_attempts == 1 { first_ip } else { second_ip }
            ));
        }
    }

    /// spec: relay.md:RLY-020 partial
    /// spec: operations.md:OPS-007 partial
    /// spec: operations.md:OPS-008 partial
    #[tokio::test(start_paused = true)]
    async fn pending_preactivation_close_pair_stops_at_grace_deadline_or_second_shutdown() {
        use vnc_relay_domain::matching::WaitingEntry;
        for second_shutdown in [false, true] {
            let harness = Harness::new(3, 1, 8, &[]);
            let (first_prep, _first_peer, first_actions) = harness
                .prepare_with_options(Role::Server, "ID:50", b"", true, None)
                .await;
            let (second_prep, _second_peer, second_actions) = harness
                .prepare_with_options(Role::Viewer, "ID:50", b"", true, None)
                .await;

            let (first_conn, _) = OwnedConnection::from_prepared(first_prep);
            let (second_conn, _) = OwnedConnection::from_prepared(second_prep);
            let (server_endpoint, server_context) = first_conn.into_endpoint();
            let claim = MatchClaim {
                viewer_conn_id: second_conn.context.conn_id,
                server_conn_id: server_context.conn_id,
                waiter: WaitingEntry {
                    role: Role::Server,
                    conn_id: server_context.conn_id,
                    registered_at: harness.clock.monotonic(),
                    deadline: harness.clock.monotonic() + Duration::from_secs(10),
                },
                matched_at: harness.clock.monotonic(),
            };
            let pair = SessionPair {
                viewer: second_conn,
                other: server_endpoint,
                peer: ActivePeer::Server(server_context),
                target_host: None,
                relay: Some((
                    RelayId::parse("50").expect("id"),
                    RelayIdRef::from_hash_prefix([1; 8]),
                    claim,
                )),
            };

            harness
                .service
                .request_shutdown(&harness.runtime, Duration::from_secs(3));
            let task = {
                let harness = harness.clone();
                tokio::spawn(async move { harness.service.run_pair(&harness.runtime, pair).await })
            };
            settle().await;
            assert!(
                first_actions
                    .lock()
                    .expect("actions")
                    .contains(&RelayCloseAction::ServerShutdown)
            );
            assert!(
                second_actions
                    .lock()
                    .expect("actions")
                    .contains(&RelayCloseAction::ServerShutdown)
            );
            assert_eq!(harness.free_places(&harness.budget), 1);

            if second_shutdown {
                harness
                    .service
                    .request_shutdown(&harness.runtime, Duration::ZERO);
                assert!(task.await.expect("task").is_err());
            } else {
                tokio::time::advance(Duration::from_secs(3)).await;
                assert!(task.await.expect("task").is_err());
            }
            assert_eq!(harness.free_places(&harness.budget), 3);
        }
    }

    /// spec: relay.md:RLY-020 partial
    /// spec: operations.md:OPS-007 partial
    #[tokio::test(start_paused = true)]
    async fn shutdown_during_preactivation_records_waiting_removed_for_predecessor_and_register_for_incoming_in_both_roles()
     {
        use crate::events::WaitingRemovalReason;
        use vnc_relay_domain::matching::WaitingEntry;
        for first_role in [Role::Server, Role::Viewer] {
            let second_role = if first_role == Role::Server {
                Role::Viewer
            } else {
                Role::Server
            };
            let harness = Harness::new(3, 1, 8, &[]);
            let (first_prep, _first_peer, _) = harness.prepare(first_role, "ID:55", b"").await;
            let (second_prep, _second_peer, _) = harness.prepare(second_role, "ID:55", b"").await;

            let (first_conn, _) = OwnedConnection::from_prepared(first_prep);
            let (second_conn, _) = OwnedConnection::from_prepared(second_prep);
            let (viewer, server) = if first_role == Role::Viewer {
                (first_conn, second_conn)
            } else {
                (second_conn, first_conn)
            };
            let (server_endpoint, server_context) = server.into_endpoint();
            let pred_conn_id = if first_role == Role::Viewer {
                viewer.context.conn_id
            } else {
                server_context.conn_id
            };
            let incoming_conn_id = if first_role == Role::Viewer {
                server_context.conn_id
            } else {
                viewer.context.conn_id
            };

            let claim = MatchClaim {
                viewer_conn_id: viewer.context.conn_id,
                server_conn_id: server_context.conn_id,
                waiter: WaitingEntry {
                    role: first_role,
                    conn_id: pred_conn_id,
                    registered_at: harness.clock.monotonic(),
                    deadline: harness.clock.monotonic() + Duration::from_secs(10),
                },
                matched_at: harness.clock.monotonic(),
            };
            let pair = SessionPair {
                viewer,
                other: server_endpoint,
                peer: ActivePeer::Server(server_context),
                target_host: None,
                relay: Some((
                    RelayId::parse("55").expect("id"),
                    RelayIdRef::from_hash_prefix([5; 8]),
                    claim,
                )),
            };

            harness
                .service
                .request_shutdown(&harness.runtime, Duration::from_secs(3));
            let result = harness.service.run_pair(&harness.runtime, pair).await;
            assert!(matches!(
                result,
                Err(RelayDispatchError::Aborted(AbortReason::ServerShutdown))
            ));

            let events = harness.events();
            let waiting_removed = events.iter().find(
                |e| matches!(e, Event::WaitingRemoved { conn_id, .. } if *conn_id == pred_conn_id),
            );
            assert!(
                waiting_removed.is_some(),
                "predecessor must receive WaitingRemoved"
            );
            assert!(
                matches!(waiting_removed.unwrap(), Event::WaitingRemoved { reason: WaitingRemovalReason::ServerShutdown, role, .. } if *role == first_role)
            );

            let aborted = events.iter().find(|e| matches!(e, Event::RelayAborted { conn_id, .. } if *conn_id == incoming_conn_id));
            assert!(aborted.is_some(), "incoming must receive RelayAborted");
            assert!(matches!(
                aborted.unwrap(),
                Event::RelayAborted {
                    stage: Stage::Register,
                    reason: AbortReason::ServerShutdown,
                    ..
                }
            ));

            assert!(!events.iter().any(|e| matches!(
                e,
                Event::RelayAborted {
                    stage: Stage::InitialExchange,
                    ..
                } | Event::ConnectionAborted {
                    stage: Stage::InitialExchange,
                    ..
                }
            )));
            assert_eq!(harness.free_places(&harness.budget), 3);
        }
    }

    /// spec: operations.md:OPS-008 partial
    #[tokio::test(start_paused = true)]
    async fn g_expiring_inside_one_engine_poll_still_forces_before_closed() {
        let harness = Harness::new(3, 1, 8, &[]);
        let (prepared, _server, _) = harness.prepare(Role::Server, "ID:71", b"").await;
        let waiter = harness.start(prepared);
        settle().await;
        let (mut prepared, mut viewer, _) = harness.prepare(Role::Viewer, "ID:71", b"").await;
        prepared.stream_mut().jump_on_data = Some((Arc::clone(&harness.clock), 3000));
        let owner = harness.start(prepared);
        settle().await;
        harness
            .service
            .request_shutdown(&harness.runtime, Duration::from_secs(3));
        settle().await;
        // Reading this byte takes the clock past G after the check that starts the poll.
        viewer.write_all(b"x").await.expect("viewer data");
        waiter.await.expect("waiter").expect("handoff");
        owner.await.expect("owner").expect("forced session");
        let order: Vec<_> = harness
            .events()
            .iter()
            .filter_map(|event| match event {
                Event::ShutdownForced { remaining_sessions } => {
                    Some(("forced", *remaining_sessions))
                }
                Event::SessionClosed { .. } => Some(("closed", 0)),
                _ => None,
            })
            .collect();
        assert_eq!(order, [("forced", 1), ("closed", 0)]);
    }

    /// spec: operations.md:OPS-007 partial
    /// spec: operations.md:OPS-008 partial
    #[tokio::test(start_paused = true)]
    async fn controlled_clock_g_exact_completion_wake_forces_shutdown_before_closed() {
        let harness = Harness::new(3, 1, 8, &[]);
        let (prepared, mut server, _) = harness.prepare(Role::Server, "ID:70", b"").await;
        let waiter = harness.start(prepared);
        settle().await;
        let (prepared, mut viewer, _) = harness.prepare(Role::Viewer, "ID:70", b"").await;
        let owner = harness.start(prepared);
        settle().await;
        assert_eq!(harness.snapshot().active.len(), 1);

        harness
            .service
            .request_shutdown(&harness.runtime, Duration::from_secs(3));
        harness.clock.offset.fetch_add(3000, Ordering::Relaxed);
        viewer.shutdown().await.expect("viewer shutdown");
        server.shutdown().await.expect("server shutdown");
        waiter.await.expect("waiter").expect("handoff");
        owner.await.expect("owner").expect("forced session");

        let events = harness.events();
        let forced_idx = events.iter().position(|e| {
            matches!(
                e,
                Event::ShutdownForced {
                    remaining_sessions: 1
                }
            )
        });
        let closed_idx = events.iter().position(|e| {
            matches!(
                e,
                Event::SessionClosed {
                    close_cause: CloseCause::ServerShutdown,
                    ..
                }
            )
        });
        assert!(forced_idx.is_some(), "ShutdownForced must be recorded");
        assert!(
            closed_idx.is_some(),
            "SessionClosed with ServerShutdown must be recorded"
        );
        assert!(
            forced_idx.unwrap() < closed_idx.unwrap(),
            "ShutdownForced must precede SessionClosed"
        );
    }

    /// spec: operations.md:OPS-007 partial
    /// spec: operations.md:OPS-008 partial
    #[tokio::test(start_paused = true)]
    async fn cleanup_in_progress_is_counted_on_force_and_preserves_completed_engine_cause() {
        let harness = Harness::new(3, 1, 8, &[]);
        let harness_clone = harness.clone();
        let drop_fired = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let drop_fired_clone = drop_fired.clone();
        let on_drop = Arc::new(move || {
            drop_fired_clone.store(true, Ordering::SeqCst);
            assert!(
                harness_clone
                    .runtime
                    .lock()
                    .matching
                    .get(&RelayId::parse("71").expect("id"))
                    .is_some(),
                "ID must still be held during stream drop"
            );
            harness_clone
                .service
                .request_shutdown(&harness_clone.runtime, Duration::ZERO);
        });

        let (prepared, mut server, _) = harness
            .prepare_with_options(Role::Server, "ID:71", b"", false, Some(on_drop))
            .await;
        let waiter = harness.start(prepared);
        settle().await;
        let (prepared, mut viewer, _) = harness.prepare(Role::Viewer, "ID:71", b"").await;
        let owner = harness.start(prepared);
        settle().await;
        assert_eq!(harness.snapshot().active.len(), 1);

        harness
            .service
            .request_shutdown(&harness.runtime, Duration::from_secs(3));
        harness.clock.offset.fetch_add(2999, Ordering::Relaxed);

        server.shutdown().await.expect("server shutdown");
        viewer.shutdown().await.expect("viewer shutdown");
        waiter.await.expect("waiter").expect("handoff");
        owner.await.expect("owner").expect("completed session");

        assert!(
            drop_fired.load(Ordering::SeqCst),
            "on_drop hook must fire during stream drop"
        );
        let events = harness.events();
        let closed = events
            .iter()
            .find(|e| matches!(e, Event::SessionClosed { .. }))
            .expect("SessionClosed");
        assert!(
            matches!(
                closed,
                Event::SessionClosed {
                    close_cause: CloseCause::PeerEof,
                    ..
                }
            ),
            "close cause must stand as PeerEof"
        );
        assert!(
            events.iter().any(|e| matches!(
                e,
                Event::ShutdownForced {
                    remaining_sessions: 1
                }
            )),
            "the session remains active until streams, permits and registration are reclaimed"
        );
    }

    /// spec: management.md:MGT-005 partial
    #[tokio::test(start_paused = true)]
    async fn recent_refs_consistency_at_capacity_evicts_exact_reference() {
        let harness = Harness::new_with_recent(3, 1, 8, 2);
        let mut session_ids = Vec::new();
        for id_str in ["ID:81", "ID:82", "ID:83"] {
            let (prepared, mut server, _) = harness.prepare(Role::Server, id_str, b"").await;
            let waiter = harness.start(prepared);
            settle().await;
            let (prepared, mut viewer, _) = harness.prepare(Role::Viewer, id_str, b"").await;
            let owner = harness.start(prepared);
            settle().await;
            server.shutdown().await.expect("server eof");
            viewer.shutdown().await.expect("viewer eof");
            waiter.await.expect("waiter").expect("handoff");
            owner.await.expect("owner").expect("session");
            let snap = harness.snapshot();
            session_ids.push(snap.recent_closed[0].session_id.clone());
        }
        let snap = harness.snapshot();
        assert_eq!(snap.recent_closed.len(), 2);
        assert_eq!(snap.recent_closed[0].session_id, session_ids[2]);
        assert_eq!(snap.recent_closed[1].session_id, session_ids[1]);
        assert!(snap.recent_closed[0].relay_id_ref.is_some());
        assert!(snap.recent_closed[1].relay_id_ref.is_some());

        let state = harness.runtime.lock();
        assert_eq!(state.recent_metadata.len(), 2);
        assert!(
            !state.recent_metadata.contains_key(&session_ids[0]),
            "evicted session ref must be removed"
        );
        assert!(
            state.recent_metadata.contains_key(&session_ids[1]),
            "retained session 2 ref must exist"
        );
        assert!(
            state.recent_metadata.contains_key(&session_ids[2]),
            "retained session 3 ref must exist"
        );
    }

    /// spec: management.md:MGT-005 partial
    #[tokio::test(start_paused = true)]
    async fn recent_refs_consistency_with_zero_capacity_never_retains_references() {
        let harness = Harness::new_with_recent(3, 1, 8, 0);
        let (prepared, mut server, _) = harness.prepare(Role::Server, "ID:90", b"").await;
        let waiter = harness.start(prepared);
        settle().await;
        let (prepared, mut viewer, _) = harness.prepare(Role::Viewer, "ID:90", b"").await;
        let owner = harness.start(prepared);
        settle().await;
        server.shutdown().await.expect("server eof");
        viewer.shutdown().await.expect("viewer eof");
        waiter.await.expect("waiter").expect("handoff");
        owner.await.expect("owner").expect("session");

        let snap = harness.snapshot();
        assert!(
            snap.recent_closed.is_empty(),
            "R=0 must keep zero recent_closed"
        );
        let state = harness.runtime.lock();
        assert!(
            state.recent_metadata.is_empty(),
            "R=0 must never retain recent metadata"
        );
    }

    /// spec: management.md:MGT-026 partial
    #[test]
    fn handshaking_guard_increments_and_decrements_on_every_exit_path() {
        let harness = Harness::new(4, 1, 8, &[]);
        assert_eq!(harness.snapshot().handshaking, 0);

        // 1. Normal drop
        {
            let guard = harness.runtime.track_handshaking();
            assert_eq!(harness.snapshot().handshaking, 1);
            drop(guard);
        }
        assert_eq!(harness.snapshot().handshaking, 0);

        // 2. Early return / error drop
        let early_return = || -> Result<(), ()> {
            let _guard = harness.runtime.track_handshaking();
            assert_eq!(harness.snapshot().handshaking, 1);
            Err(())
        };
        assert!(early_return().is_err());
        assert_eq!(harness.snapshot().handshaking, 0);

        // 3. Unwind / panic drop
        let panic_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = harness.runtime.track_handshaking();
            assert_eq!(harness.snapshot().handshaking, 1);
            panic!("test exit path");
        }));
        assert!(panic_result.is_err());
        assert_eq!(harness.snapshot().handshaking, 0);
    }

    /// spec: management.md:MGT-016 partial
    /// spec: management.md:MGT-026 partial
    #[tokio::test(start_paused = true)]
    async fn snapshot_copy_is_consistent_under_one_lock() {
        let harness = Harness::new(4, 1, 8, &["192.0.2.10:5900"]);
        let (prepared, _server, _) = harness.prepare(Role::Server, "ID:1", b"").await;
        let _waiter = harness.start(prepared);
        settle().await;

        let _guard = harness.runtime.track_handshaking();
        let snap = harness.snapshot();

        assert_eq!(snap.handshaking, 1);
        assert_eq!(snap.target_connecting, 0);
        assert_eq!(snap.waiting.len(), 1);
        assert_eq!(snap.active.len(), 0);
        assert_eq!(snap.max_entries, 2);
        assert_eq!(snap.waiting[0].relay_id.as_str(), "1");
    }

    /// Owner cancellation is a real cleanup-confirmation failure, not a fake
    /// transport error. The HTTP 500 branch is exercised separately at the service boundary.
    /// spec: management.md:MGT-012 partial
    /// spec: operations.md:OPS-011 partial
    #[tokio::test(start_paused = true)]
    async fn accepted_admin_owner_cancellation_releases_resources_and_reports_failure_after_closed()
    {
        let harness = Harness::new(4, 1, 8, &[]);
        let (prepared, _server, _) = harness.prepare(Role::Server, "ID:97", b"").await;
        let waiter = harness.start(prepared);
        for _ in 0..100 {
            if harness.snapshot().waiting.len() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(harness.snapshot().waiting.len(), 1);
        let (prepared, _viewer, _) = harness.prepare(Role::Viewer, "ID:97", b"").await;
        let owner = harness.start(prepared);
        for _ in 0..100 {
            if harness.snapshot().active.len() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let id = harness.snapshot().active[0].session_id.clone();
        let account = Name::parse("alice").unwrap_or_else(|e| panic!("account: {e}"));
        let peer = PeerIp::new(std::net::Ipv4Addr::LOCALHOST.into());
        let mut ticket = harness
            .runtime
            .request_terminate(
                id.as_str(),
                account.clone(),
                peer,
                harness.clock.as_ref(),
                harness.events.as_ref(),
            )
            .unwrap_or_else(|| panic!("active termination ticket"));
        assert!(ticket.initiated);
        owner.abort();
        assert!(
            owner
                .await
                .unwrap_or_else(|e| {
                    assert!(e.is_cancelled());
                    Err(RelayDispatchError::Aborted(AbortReason::ServerShutdown))
                })
                .is_err()
        );
        waiter
            .await
            .unwrap_or_else(|e| panic!("waiter: {e}"))
            .unwrap_or_else(|e| panic!("handoff: {e}"));
        ticket
            .completion
            .changed()
            .await
            .unwrap_or_else(|e| panic!("completion: {e}"));
        assert!(matches!(&*ticket.completion.borrow(), Some(Err(()))));
        assert!(harness.snapshot().active.is_empty());
        assert_eq!(harness.free_places(&harness.budget), 4);
        assert!(
            harness
                .runtime
                .lock()
                .matching
                .get(&RelayId::parse("97").unwrap_or_else(|e| panic!("relay id: {e}")))
                .is_none()
        );
        let events = harness.events();
        let closed: Vec<_> = events
            .iter()
            .enumerate()
            .filter(|(_, event)| {
                matches!(
                    event, Event::SessionClosed { session_id, .. } if session_id == &id
                )
            })
            .collect();
        assert_eq!(closed.len(), 1);
        assert!(matches!(closed[0].1, Event::SessionClosed {
            close_cause: CloseCause::AdminTerminated, admin_account: Some(actual), ..
        } if actual == &account));
        let audit = events.iter().position(|event| matches!(event,
            Event::AdminTerminate { session_id: Some(actual), result: AdminTerminateOutcome::Failed, .. }
            if actual == &id)).unwrap_or_else(|| panic!("failed audit"));
        assert!(closed[0].0 < audit);
    }

    async fn active_for_review(
        harness: &Arc<Harness>,
        id: &str,
    ) -> (
        tokio::task::JoinHandle<Result<(), RelayDispatchError>>,
        tokio::task::JoinHandle<Result<(), RelayDispatchError>>,
        DuplexStream,
        DuplexStream,
    ) {
        let (prepared, server, _) = harness.prepare(Role::Server, id, b"").await;
        let waiter = harness.start(prepared);
        for _ in 0..100 {
            if harness.snapshot().waiting.len() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(harness.snapshot().waiting.len(), 1);
        let (prepared, viewer, _) = harness.prepare(Role::Viewer, id, b"").await;
        let owner = harness.start(prepared);
        for _ in 0..100 {
            if harness.snapshot().active.len() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(harness.snapshot().active.len(), 1);
        (owner, waiter, server, viewer)
    }

    /// spec: management.md:MGT-011 partial
    #[tokio::test(start_paused = true)]
    async fn acceptance_at_exact_g_deadline_reads_clock_under_registry_lock_and_joins_force() {
        struct StubAcceptanceClock<'a>(&'a RelayRuntime<FakeTargetGateway>, Duration);
        impl Clock for StubAcceptanceClock<'_> {
            fn monotonic(&self) -> Duration {
                assert!(
                    self.0.state.try_lock().is_err(),
                    "accept time must be read under registry lock"
                );
                self.1
            }
            fn wall(&self) -> SystemTime {
                SystemTime::UNIX_EPOCH + self.1
            }
        }
        let harness = Harness::new(4, 1, 8, &[]);
        let (owner, waiter, _server, _viewer) = active_for_review(&harness, "ID:98").await;
        let id = harness.snapshot().active[0].session_id.clone();
        let deadline = harness.clock.monotonic() + Duration::from_secs(1);
        // Do not wake the supervisor: acceptance itself must publish Force.
        harness.runtime.lock().lifecycle = RelayLifecycle::Grace { deadline };
        let clock = StubAcceptanceClock(&harness.runtime, deadline);
        let ticket = harness
            .runtime
            .request_terminate(
                id.as_str(),
                Name::parse("alice").unwrap_or_else(|e| panic!("{e}")),
                PeerIp::new(std::net::Ipv4Addr::LOCALHOST.into()),
                &clock,
                harness.events.as_ref(),
            )
            .unwrap_or_else(|| panic!("join ticket"));
        assert!(!ticket.initiated);
        assert_eq!(harness.runtime.lock().lifecycle, RelayLifecycle::Force);
        owner
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}"));
        waiter
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(&*ticket.completion.borrow(), Some(Ok(closed))
            if closed.close_cause == CloseCause::ServerShutdown));
        assert!(!harness.events().iter().any(|event| matches!(
            event,
            Event::SessionClosed {
                close_cause: CloseCause::AdminTerminated,
                ..
            }
        )));
    }

    /// spec: operations.md:OPS-011 partial
    #[tokio::test(start_paused = true)]
    async fn owner_cancellation_uses_shutdown_cause_only_in_grace_or_force_and_retains_history() {
        for lifecycle in [
            RelayLifecycle::Running,
            RelayLifecycle::Grace {
                deadline: Duration::from_secs(60),
            },
            RelayLifecycle::Force,
        ] {
            let harness = Harness::new(4, 1, 8, &[]);
            let (owner, waiter, _server, _viewer) = active_for_review(&harness, "ID:99").await;
            harness.runtime.lock().lifecycle = lifecycle;
            owner.abort();
            match owner.await {
                Err(error) => assert!(error.is_cancelled()),
                Ok(_) => panic!("owner must be cancelled"),
            }
            waiter
                .await
                .unwrap_or_else(|e| panic!("{e}"))
                .unwrap_or_else(|e| panic!("{e}"));
            let expected = if lifecycle == RelayLifecycle::Running {
                CloseCause::InternalError
            } else {
                CloseCause::ServerShutdown
            };
            let snapshot = harness.snapshot();
            assert!(snapshot.active.is_empty());
            assert_eq!(snapshot.recent_closed.len(), 1);
            assert_eq!(snapshot.recent_closed[0].close_cause, expected);
            assert_eq!(harness.free_places(&harness.budget), 4);
            let closed: Vec<_> = harness
                .events()
                .into_iter()
                .filter(|event| matches!(event, Event::SessionClosed { .. }))
                .collect();
            assert_eq!(closed.len(), 1);
            assert!(
                matches!(&closed[0], Event::SessionClosed { close_cause, .. } if *close_cause == expected)
            );
            assert_eq!(closed[0].level(), crate::events::Level::Warn);
        }
    }

    /// spec: relay.md:RLY-020 partial
    /// spec: operations.md:OPS-011 partial
    #[tokio::test(start_paused = true)]
    async fn panic_after_eof_in_one_engine_poll_keeps_log_and_history_identical() {
        let harness = Harness::new(4, 1, 8, &[]);
        let eof = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (mut prepared, _server, _) = harness.prepare(Role::Server, "ID:101", b"").await;
        prepared.stream_mut().panic_after_eof = Some(Arc::clone(&eof));
        let waiter = harness.start(prepared);
        for _ in 0..100 {
            if harness.snapshot().waiting.len() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(harness.snapshot().waiting.len(), 1);
        let (mut prepared, mut viewer, _) = harness.prepare(Role::Viewer, "ID:101", b"").await;
        prepared.stream_mut().eof_signal = Some(Arc::clone(&eof));
        viewer
            .shutdown()
            .await
            .unwrap_or_else(|e| panic!("viewer EOF: {e}"));
        let owner = harness.start(prepared);
        match owner.await {
            Err(error) => assert!(error.is_panic()),
            Ok(_) => panic!("controlled stream must panic"),
        }
        waiter
            .await
            .unwrap_or_else(|e| panic!("waiter: {e}"))
            .unwrap_or_else(|e| panic!("handoff: {e}"));
        assert!(eof.load(Ordering::SeqCst));
        let snapshot = harness.snapshot();
        assert!(snapshot.active.is_empty());
        assert_eq!(snapshot.recent_closed.len(), 1);
        let recent = &snapshot.recent_closed[0];
        assert_eq!(recent.close_cause, CloseCause::PeerEof);
        assert_eq!(recent.side, Some(vnc_relay_domain::session::Side::Viewer));
        let events = harness.events();
        let closed: Vec<_> = events
            .iter()
            .filter(|event| matches!(event, Event::SessionClosed { .. }))
            .collect();
        assert_eq!(closed.len(), 1);
        assert!(matches!(closed[0], Event::SessionClosed {
            session_id, close_cause, side, started_at, duration_ms,
            bytes_viewer_to_target, bytes_target_to_viewer, error_kind, ..
        } if session_id == &recent.session_id
            && *close_cause == recent.close_cause && *side == recent.side
            && *started_at == recent.started_at && *duration_ms == milliseconds(recent.duration)
            && *bytes_viewer_to_target == recent.bytes_viewer_to_target
            && *bytes_target_to_viewer == recent.bytes_target_to_viewer
            && error_kind.is_none()));
        assert_eq!(harness.free_places(&harness.budget), 4);
    }
}
