//! Management query service (management-api-v1 §1.6–§1.8, §1.10).
//!
//! Exposes point-in-time snapshots of relay runtime state, waiting queues,
//! active sessions, and recent closures without blocking relay streams or
//! consuming stream data.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use vnc_relay_domain::budget::ConnectionBudget;
use vnc_relay_domain::peer_ip::PeerIp;
use vnc_relay_domain::session::State;

use crate::ports::{Clock, RelayLifecycle, RelayStateSource};
use crate::relay::{self, ActiveSessionSnapshot, RelaySnapshot};

/// One point-in-time server summary (management-api-v1 §1.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryView {
    pub as_of: SystemTime,
    pub server: ServerStateView,
    pub counts: CountsView,
    pub usage: UsageView,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerStateView {
    pub state: &'static str,
    pub uptime_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountsView {
    pub waiting: u64,
    pub active: u64,
    pub handshaking: u64,
    pub target_connecting: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageView {
    pub relay_connections: ResourceUsageView,
    pub admin_connections: ResourceUsageView,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceUsageView {
    pub current: u64,
    pub limit: u64,
}

/// A point-in-time snapshot of waiting connections (management-api-v1 §1.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingListView {
    pub as_of: SystemTime,
    pub items: Vec<WaitingItemView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingItemView {
    pub role: &'static str,
    pub relay_id: String,
    pub connected_at: SystemTime,
    pub waited_ms: u64,
    pub transport: &'static str,
    pub address: SocketAddr,
    pub forwarded_ip: Option<PeerIp>,
}

/// A point-in-time snapshot of active sessions (management-api-v1 §1.8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionListView {
    pub as_of: SystemTime,
    pub items: Vec<ActiveSessionItemView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSessionItemView {
    pub session_id: String,
    pub state: &'static str,
    pub mode: &'static str,
    pub viewer_transport: &'static str,
    pub target_transport: &'static str,
    pub started_at: SystemTime,
    pub bytes_viewer_to_target: u64,
    pub bytes_target_to_viewer: u64,
    pub viewer_address: SocketAddr,
    pub target_address: SocketAddr,
    /// Trusted proxy address, separate from the socket peer (management-api-v1 §1.8).
    pub viewer_forwarded_ip: Option<PeerIp>,
    /// Absent for Mode I and direct connections (management-api-v1 §1.8).
    pub target_forwarded_ip: Option<PeerIp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionDetailView {
    pub as_of: SystemTime,
    pub session: ActiveSessionItemView,
}

/// A point-in-time snapshot of recently closed sessions (management-api-v1 §1.10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedSessionsView {
    pub as_of: SystemTime,
    pub max_entries: u64,
    pub items: Vec<ClosedSessionItemView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedSessionItemView {
    pub session_id: String,
    pub mode: &'static str,
    pub viewer_transport: &'static str,
    pub target_transport: &'static str,
    pub started_at: SystemTime,
    pub ended_at: SystemTime,
    pub duration_ms: u64,
    pub bytes_viewer_to_target: u64,
    pub bytes_target_to_viewer: u64,
    pub viewer_address: SocketAddr,
    pub target_address: SocketAddr,
    pub viewer_forwarded_ip: Option<PeerIp>,
    pub target_forwarded_ip: Option<PeerIp>,
    pub close_cause: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionQueryError {
    InvalidId,
    NotFound,
}

/// Serves query requests over the relay state snapshot.
pub struct ManagementQueryService {
    relay_source: Arc<dyn RelayStateSource>,
    relay_budget: Arc<ConnectionBudget>,
    admin_budget: Arc<ConnectionBudget>,
    clock: Arc<dyn Clock>,
    settings: Arc<dyn crate::reload::ports::RuntimeSettingsSource>,
    start_mono: Duration,
}

impl ManagementQueryService {
    pub fn new(
        relay_source: Arc<dyn RelayStateSource>,
        relay_budget: Arc<ConnectionBudget>,
        admin_budget: Arc<ConnectionBudget>,
        clock: Arc<dyn Clock>,
        settings: Arc<dyn crate::reload::ports::RuntimeSettingsSource>,
    ) -> Self {
        let start_mono = clock.monotonic();
        Self {
            relay_source,
            relay_budget,
            admin_budget,
            clock,
            settings,
            start_mono,
        }
    }

    /// Captures a single snapshot of relay runtime state under one brief lock.
    /// Returns the snapshot with the wall-clock time at which it was taken.
    /// The clocks are read after the capture, so the time that has passed since
    /// `observed_at` is taken off the wall-clock reading. The monotonic clock
    /// is read first: the result is then never earlier than the capture.
    fn capture_snapshot(&self) -> (RelaySnapshot, SystemTime) {
        let snapshot = self.relay_source.snapshot(self.clock.as_ref());
        let since = self.clock.monotonic().saturating_sub(snapshot.observed_at);
        let wall = self.clock.wall();
        let as_of = wall.checked_sub(since).unwrap_or(wall);
        (snapshot, as_of)
    }

    /// `GET /api/v1/summary`
    pub fn summary(&self) -> SummaryView {
        let (snapshot, as_of) = self.capture_snapshot();
        let uptime_ms = snapshot
            .observed_at
            .saturating_sub(self.start_mono)
            .as_millis() as u64;
        let mut limits = (0, 0);
        self.settings.with_current(&mut |settings| {
            limits = (
                settings.limits.relay_connections,
                settings.limits.admin_connections,
            );
        });

        let server_state = match snapshot.lifecycle {
            RelayLifecycle::Running => "ready",
            RelayLifecycle::Grace { .. } | RelayLifecycle::Force => "shutdown_grace",
        };

        SummaryView {
            as_of,
            server: ServerStateView {
                state: server_state,
                uptime_ms,
            },
            counts: CountsView {
                waiting: snapshot.waiting.len() as u64,
                active: snapshot.active.len() as u64,
                handshaking: snapshot.handshaking as u64,
                target_connecting: snapshot.target_connecting as u64,
            },
            usage: UsageView {
                relay_connections: ResourceUsageView {
                    current: self.relay_budget.current() as u64,
                    limit: limits.0 as u64,
                },
                admin_connections: ResourceUsageView {
                    current: self.admin_budget.current() as u64,
                    limit: limits.1 as u64,
                },
            },
        }
    }

    /// `GET /api/v1/waiting`
    pub fn waiting(&self) -> WaitingListView {
        let (snapshot, as_of) = self.capture_snapshot();
        let items = snapshot
            .waiting
            .into_iter()
            .map(|entry| WaitingItemView {
                role: entry.context.entry_point.role().as_str(),
                relay_id: entry.relay_id.as_str().to_owned(),
                connected_at: entry.context.accepted_wall,
                waited_ms: entry.waited.as_millis() as u64,
                transport: entry.context.entry_point.transport().as_str(),
                address: entry.context.peer_addr,
                forwarded_ip: entry.context.forwarded_ip,
            })
            .collect();

        WaitingListView { as_of, items }
    }

    /// `GET /api/v1/sessions`
    pub fn sessions(&self) -> SessionListView {
        let (snapshot, as_of) = self.capture_snapshot();
        let items = snapshot
            .active
            .into_iter()
            .map(Self::map_active_session)
            .collect();

        SessionListView { as_of, items }
    }

    /// `GET /api/v1/sessions/{session_id}`
    pub fn session_detail(&self, session_id: &str) -> Result<SessionDetailView, SessionQueryError> {
        if !Self::is_valid_session_id(session_id) {
            return Err(SessionQueryError::InvalidId);
        }

        let (snapshot, as_of) = self.capture_snapshot();
        let session = snapshot
            .active
            .into_iter()
            .find(|entry| entry.session_id.as_str() == session_id)
            .map(Self::map_active_session)
            .ok_or(SessionQueryError::NotFound)?;

        Ok(SessionDetailView { as_of, session })
    }

    /// `GET /api/v1/closed-sessions`
    pub fn closed_sessions(&self) -> ClosedSessionsView {
        let (snapshot, as_of) = self.capture_snapshot();
        let items = snapshot
            .recent_closed
            .into_iter()
            .map(|closed| ClosedSessionItemView {
                session_id: closed.session_id.as_str().to_owned(),
                mode: closed.mode.as_str(),
                viewer_transport: closed.viewer_transport.as_str(),
                target_transport: closed.target_transport.as_str(),
                started_at: closed.started_at,
                ended_at: closed.ended_at,
                duration_ms: relay::milliseconds(closed.duration),
                bytes_viewer_to_target: closed.bytes_viewer_to_target,
                bytes_target_to_viewer: closed.bytes_target_to_viewer,
                viewer_address: closed.viewer_address,
                target_address: closed.target_address,
                viewer_forwarded_ip: closed.viewer_forwarded_ip,
                target_forwarded_ip: closed.target_forwarded_ip,
                close_cause: closed.close_cause.as_str(),
            })
            .collect();

        ClosedSessionsView {
            as_of,
            max_entries: snapshot.max_entries as u64,
            items,
        }
    }

    fn map_active_session(entry: ActiveSessionSnapshot) -> ActiveSessionItemView {
        let state = match entry.state {
            State::Closing | State::Finished => "closing",
            State::Active => "active",
        };
        let target_address = entry.peer.target_address();

        ActiveSessionItemView {
            session_id: entry.session_id.as_str().to_owned(),
            state,
            mode: entry.mode.as_str(),
            viewer_transport: entry.viewer_transport.as_str(),
            target_transport: entry.target_transport.as_str(),
            started_at: entry.started_at,
            bytes_viewer_to_target: entry.bytes_viewer_to_target,
            bytes_target_to_viewer: entry.bytes_target_to_viewer,
            viewer_address: entry.viewer.peer_addr,
            target_address,
            viewer_forwarded_ip: entry.viewer_forwarded_ip,
            target_forwarded_ip: entry.target_forwarded_ip,
        }
    }

    /// Enforces the session_id character set and length without regex.
    /// `^[a-zA-Z0-9_-]{1,64}$`
    pub fn is_valid_session_id(id: &str) -> bool {
        if id.is_empty() || id.len() > 64 {
            return false;
        }
        id.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::RelayIdRef;
    use crate::relay::test_support::FakeRuntimeSettingsSource;
    use crate::relay::{ClosedSessionSnapshot, ConnectionContext, Counts, WaitingSnapshot};
    use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
    use vnc_relay_domain::conn_id::ConnId;
    use vnc_relay_domain::entry_point::EntryPoint;
    use vnc_relay_domain::handshake::Mode;
    use vnc_relay_domain::peer_ip::PeerIp;
    use vnc_relay_domain::relay_id::RelayId;
    use vnc_relay_domain::session::{CloseCause, Id, Transport};

    struct FakeClock {
        mono: AtomicU64,
        wall_offset_sec: AtomicI64,
        base_wall: SystemTime,
    }

    impl FakeClock {
        fn new() -> Self {
            Self {
                mono: AtomicU64::new(10_000),
                wall_offset_sec: AtomicI64::new(0),
                base_wall: SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
            }
        }
    }

    impl Clock for FakeClock {
        fn monotonic(&self) -> Duration {
            Duration::from_millis(self.mono.load(Ordering::Acquire))
        }

        fn wall(&self) -> SystemTime {
            let offset = self.wall_offset_sec.load(Ordering::Acquire);
            if offset >= 0 {
                self.base_wall + Duration::from_secs(offset as u64)
            } else {
                self.base_wall - Duration::from_secs((-offset) as u64)
            }
        }
    }

    struct StubRelayStateSource {
        snapshot: std::sync::Mutex<RelaySnapshot>,
    }

    impl StubRelayStateSource {
        fn new(snapshot: RelaySnapshot) -> Self {
            Self {
                snapshot: std::sync::Mutex::new(snapshot),
            }
        }
    }

    impl RelayStateSource for StubRelayStateSource {
        fn snapshot(&self, _clock: &dyn Clock) -> RelaySnapshot {
            self.snapshot.lock().unwrap().clone()
        }

        fn counts(&self) -> Counts {
            Counts::of(&self.snapshot.lock().unwrap())
        }
    }

    fn sample_snapshot() -> RelaySnapshot {
        RelaySnapshot {
            lifecycle: RelayLifecycle::Running,
            observed_at: Duration::from_millis(10_000),
            handshaking: 2,
            target_connecting: 1,
            max_entries: 10,
            waiting: vec![WaitingSnapshot {
                relay_id: RelayId::parse("123").unwrap(),
                relay_id_ref: RelayIdRef::from_hash_prefix([1; 8]),
                context: ConnectionContext {
                    conn_id: ConnId::next(),
                    entry_point: EntryPoint::TcpViewer,
                    peer_ip: PeerIp::from(
                        "192.0.2.1:5000".parse::<std::net::SocketAddr>().unwrap(),
                    ),
                    forwarded_ip: None,
                    peer_addr: "192.0.2.1:5000".parse().unwrap(),
                    accepted_wall: SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
                    accepted_at: Duration::from_millis(8_000),
                    exchange_at: Duration::from_millis(8_500),
                    buffer_bytes: 16,
                    handshake: Duration::from_secs(10),
                },
                registered_at: Duration::from_millis(8_500),
                deadline: Duration::from_millis(18_500),
                waited: Duration::from_millis(1_500),
            }],
            active: vec![],
            recent_closed: vec![ClosedSessionSnapshot {
                session_id: Id::parse("ses_aaaaaaaaaaaaaaaaaaaaaaaaaa").unwrap(),
                mode: Mode::Mode1,
                viewer_transport: Transport::Tcp,
                target_transport: Transport::Tcp,
                started_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
                ended_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_010),
                duration: Duration::from_secs(10),
                bytes_viewer_to_target: 1024,
                bytes_target_to_viewer: 2048,
                viewer_address: "192.0.2.1:5000".parse().unwrap(),
                target_address: "192.0.2.2:5900".parse().unwrap(),
                viewer_forwarded_ip: None,
                target_forwarded_ip: None,
                close_cause: CloseCause::PeerEof,
                relay_id_ref: None,
                side: None,
            }],
        }
    }

    /// spec: operations.md:OPS-051 partial
    /// spec: operations.md:OPS-052 partial
    /// spec: operations.md:OPS-053 partial
    #[test]
    fn summary_reports_reloaded_limits_even_below_current_usage() {
        let settings = FakeRuntimeSettingsSource::new();
        let relay = ConnectionBudget::new();
        let admin = ConnectionBudget::new();
        let first = relay.try_acquire(20).expect("relay first");
        let second = relay.try_acquire(20).expect("relay second");
        let admin_first = admin.try_acquire(10).expect("admin first");
        let admin_second = admin.try_acquire(10).expect("admin second");
        let service = ManagementQueryService::new(
            Arc::new(StubRelayStateSource::new(sample_snapshot())),
            relay.clone(),
            admin.clone(),
            Arc::new(FakeClock::new()),
            settings.clone(),
        );
        settings.change(|settings| {
            settings.limits.relay_connections = 1;
            settings.limits.admin_connections = 1;
        });
        let view = service.summary();
        assert_eq!(
            view.usage.relay_connections,
            ResourceUsageView {
                current: 2,
                limit: 1
            }
        );
        assert_eq!(
            view.usage.admin_connections,
            ResourceUsageView {
                current: 2,
                limit: 1
            }
        );
        assert!(relay.try_acquire(1).is_none());
        assert!(admin.try_acquire(1).is_none());
        drop((first, second, admin_first, admin_second));
        assert_eq!(service.summary().usage.relay_connections.current, 0);
        settings.change(|settings| settings.limits.relay_connections = 3);
        assert_eq!(service.summary().usage.relay_connections.limit, 3);
    }

    /// Time passes between the capture and the answer. The answer still carries
    /// the time of the capture.
    /// spec: management.md:MGT-016 partial
    #[test]
    fn as_of_and_uptime_are_those_of_the_captured_snapshot() {
        /// Captures at the current time, then lets five seconds pass.
        struct SlowSource(Arc<FakeClock>);
        impl RelayStateSource for SlowSource {
            fn snapshot(&self, clock: &dyn Clock) -> RelaySnapshot {
                let mut snapshot = sample_snapshot();
                snapshot.observed_at = clock.monotonic();
                self.0.mono.fetch_add(5_000, Ordering::Release);
                self.0.wall_offset_sec.fetch_add(5, Ordering::Release);
                snapshot
            }

            fn counts(&self) -> Counts {
                Counts::of(&sample_snapshot())
            }
        }

        let clock = Arc::new(FakeClock::new());
        let service = ManagementQueryService::new(
            Arc::new(SlowSource(Arc::clone(&clock))),
            ConnectionBudget::new(),
            ConnectionBudget::new(),
            Arc::clone(&clock) as Arc<dyn Clock>,
            FakeRuntimeSettingsSource::new(),
        );

        assert_eq!(service.waiting().as_of, clock.base_wall);
        let summary = service.summary();
        assert_eq!(summary.as_of, clock.base_wall + Duration::from_secs(5));
        assert_eq!(summary.server.uptime_ms, 5_000);
    }

    /// spec: management.md:MGT-007 partial
    #[test]
    fn elapsed_and_uptime_never_negative_on_backward_wall_clock_step() {
        let clock = Arc::new(FakeClock::new());
        let relay_budget = ConnectionBudget::new();
        let admin_budget = ConnectionBudget::new();
        // Captured 5,000 ms after the service starts.
        let mut snapshot = sample_snapshot();
        snapshot.observed_at = Duration::from_millis(15_000);
        let relay_source = Arc::new(StubRelayStateSource::new(snapshot));

        let service = ManagementQueryService::new(
            relay_source,
            relay_budget,
            admin_budget,
            Arc::clone(&clock) as Arc<dyn Clock>,
            FakeRuntimeSettingsSource::new(),
        );

        // Advance monotonic time by 5,000 ms, but move wall-clock BACKWARD by 3,600 seconds
        clock.mono.fetch_add(5_000, Ordering::Release);
        clock.wall_offset_sec.store(-3600, Ordering::Release);

        let summary = service.summary();
        assert_eq!(summary.server.uptime_ms, 5_000);
        assert_eq!(summary.counts.waiting, 1);
        assert_eq!(summary.counts.handshaking, 2);
        assert_eq!(summary.counts.target_connecting, 1);

        let waiting = service.waiting();
        assert_eq!(waiting.items.len(), 1);
        assert_eq!(waiting.items[0].waited_ms, 1_500);
    }

    /// spec: management.md:MGT-001 partial
    /// spec: management.md:MGT-026 partial
    #[test]
    fn query_summary_counts_and_usage() {
        let clock = Arc::new(FakeClock::new());
        let relay_budget = ConnectionBudget::new();
        let admin_budget = ConnectionBudget::new();
        let _p1 = relay_budget.try_acquire(20);
        let _p2 = relay_budget.try_acquire(20);
        let _a1 = admin_budget.try_acquire(10);

        let relay_source = Arc::new(StubRelayStateSource::new(sample_snapshot()));
        let service = ManagementQueryService::new(
            relay_source,
            relay_budget,
            admin_budget,
            Arc::clone(&clock) as Arc<dyn Clock>,
            FakeRuntimeSettingsSource::new(),
        );

        let summary = service.summary();
        assert_eq!(summary.server.state, "ready");
        assert_eq!(summary.usage.relay_connections.current, 2);
        assert_eq!(summary.usage.relay_connections.limit, 20);
        assert_eq!(summary.usage.admin_connections.current, 1);
        assert_eq!(summary.usage.admin_connections.limit, 10);
        assert_eq!(summary.counts.handshaking, 2);
        assert_eq!(summary.counts.target_connecting, 1);
        assert_eq!(summary.counts.waiting, 1);
        assert_eq!(summary.counts.active, 0);
    }

    /// spec: management.md:MGT-003 partial
    /// spec: management.md:MGT-023 partial
    #[test]
    fn session_detail_validations() {
        let clock = Arc::new(FakeClock::new());
        let relay_budget = ConnectionBudget::new();
        let admin_budget = ConnectionBudget::new();
        let relay_source = Arc::new(StubRelayStateSource::new(sample_snapshot()));
        let service = ManagementQueryService::new(
            relay_source,
            relay_budget,
            admin_budget,
            Arc::clone(&clock) as Arc<dyn Clock>,
            FakeRuntimeSettingsSource::new(),
        );

        // Invalid IDs
        assert_eq!(
            service.session_detail(""),
            Err(SessionQueryError::InvalidId)
        );
        assert_eq!(
            service.session_detail("abc def"),
            Err(SessionQueryError::InvalidId)
        );
        assert_eq!(
            service.session_detail("abc/def"),
            Err(SessionQueryError::InvalidId)
        );
        assert_eq!(
            service.session_detail("abc?def"),
            Err(SessionQueryError::InvalidId)
        );
        assert_eq!(
            service.session_detail(&"a".repeat(65)),
            Err(SessionQueryError::InvalidId)
        );

        // Valid ID format but not in active list (even if in recent_closed, returns NotFound)
        assert_eq!(
            service.session_detail("ses_aaaaaaaaaaaaaaaaaaaaaaaaaa"),
            Err(SessionQueryError::NotFound)
        );
        assert_eq!(
            service.session_detail("unknown_id"),
            Err(SessionQueryError::NotFound)
        );
    }

    /// spec: management.md:MGT-054 partial
    #[test]
    fn waiting_projection_preserves_entry_transport_and_peer_addresses() {
        for entry_point in [
            EntryPoint::TcpViewer,
            EntryPoint::TcpServer,
            EntryPoint::WsViewer,
            EntryPoint::WsServer,
            EntryPoint::WssViewer,
            EntryPoint::WssServer,
        ] {
            for proxied in [false, true] {
                if proxied && entry_point.transport() == Transport::Tcp {
                    continue;
                }
                let mut snapshot = sample_snapshot();
                let context = &mut snapshot.waiting[0].context;
                context.entry_point = entry_point;
                context.forwarded_ip =
                    proxied.then(|| PeerIp::new("::ffff:198.51.100.7".parse().unwrap()));
                let expected = *context;
                let service = ManagementQueryService::new(
                    Arc::new(StubRelayStateSource::new(snapshot)),
                    ConnectionBudget::new(),
                    ConnectionBudget::new(),
                    Arc::new(FakeClock::new()),
                    FakeRuntimeSettingsSource::new(),
                );
                let list = service.waiting();
                let item = &list.items[0];
                assert_eq!(item.role, entry_point.role().as_str());
                assert_eq!(item.relay_id, "123");
                assert_eq!(item.connected_at, expected.accepted_wall);
                assert_eq!(item.waited_ms, 1500);
                assert_eq!(item.transport, entry_point.transport().as_str());
                assert_eq!(item.address, expected.peer_addr);
                assert_eq!(item.forwarded_ip, expected.forwarded_ip);
            }
        }
    }

    /// spec: management.md:MGT-051 partial
    /// spec: management.md:MGT-055 partial
    #[test]
    fn recent_closed_projection_preserves_target_transport() {
        for (mode, viewer_transport, target_transport) in [
            (Mode::Mode1, Transport::Tcp, Transport::Tcp),
            (Mode::Mode1, Transport::Ws, Transport::Tcp),
            (Mode::Mode2, Transport::Tcp, Transport::Tcp),
            (Mode::Mode2, Transport::Ws, Transport::Wss),
            (Mode::Mode2, Transport::Wss, Transport::Tcp),
            (Mode::Mode2, Transport::Tcp, Transport::Ws),
        ] {
            let mut snapshot = sample_snapshot();
            let closed = &mut snapshot.recent_closed[0];
            closed.mode = mode;
            closed.viewer_transport = viewer_transport;
            closed.target_transport = target_transport;
            // Wall-clock timestamps span ten seconds; elapsed time is independent.
            closed.duration = Duration::from_millis(1234);
            closed.viewer_forwarded_ip = (viewer_transport != Transport::Tcp)
                .then(|| PeerIp::new("198.51.100.7".parse().unwrap()));
            closed.target_forwarded_ip = (mode == Mode::Mode2
                && target_transport != Transport::Tcp)
                .then(|| PeerIp::new("2001:db8::8".parse().unwrap()));
            let expected_viewer_ip = closed.viewer_forwarded_ip;
            let expected_target_ip = closed.target_forwarded_ip;
            let service = ManagementQueryService::new(
                Arc::new(StubRelayStateSource::new(snapshot)),
                ConnectionBudget::new(),
                ConnectionBudget::new(),
                Arc::new(FakeClock::new()),
                FakeRuntimeSettingsSource::new(),
            );
            let view = service.closed_sessions();
            assert_eq!(view.items.len(), 1);
            let closed = &view.items[0];
            assert_eq!(closed.mode, mode.as_str());
            assert_eq!(closed.viewer_transport, viewer_transport.as_str());
            assert_eq!(closed.target_transport, target_transport.as_str());
            assert_eq!(closed.duration_ms, 1234);
            assert_eq!(closed.viewer_address, "192.0.2.1:5000".parse().unwrap());
            assert_eq!(closed.target_address, "192.0.2.2:5900".parse().unwrap());
            assert_eq!(closed.viewer_forwarded_ip, expected_viewer_ip);
            assert_eq!(closed.target_forwarded_ip, expected_target_ip);
        }
    }
}
