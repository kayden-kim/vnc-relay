// attach: crates/adapters/tests/websocket_relay.rs
//! Real TCP and WebSocket listeners over the common relay service: a later
//! Server on the other transport never replaces the occupant and gets its
//! transport's close (FV-019), and a list published after the 101 closes with
//! 4014 without registering a waiter (FV-028).

use std::sync::atomic::{AtomicUsize, Ordering};

use vnc_relay_application::ports::RelayDenyControl;
use vnc_relay_domain::deny_list::{DenyEntry, DenyList};

use super::*;
use crate::fv::hit;

static ID: AtomicUsize = AtomicUsize::new(0);

struct Listeners {
    ws: SocketAddr,
    tcp: SocketAddr,
    events: Arc<SpyEventSink>,
    service: Arc<RelayService>,
    runtime: Arc<RelayRuntime<TcpTargetGateway>>,
    clock: Arc<dyn Clock>,
    cell: Arc<snapshot::Cell<tokio_rustls::TlsAcceptor>>,
    stop: watch::Sender<bool>,
    tasks: Vec<JoinHandle<()>>,
}

impl Listeners {
    /// Plain WS serving both roles and the TCP Server entry.
    async fn start() -> Self {
        let ws = TcpListener::bind("127.0.0.1:0").await.expect("WS bind");
        let tcp = TcpListener::bind("127.0.0.1:0").await.expect("TCP bind");
        let ws_addr = ws.local_addr().expect("WS address");
        let tcp_addr = tcp.local_addr().expect("TCP address");
        let allow = AllowList::new(vec![IpItem::parse("127.0.0.1").expect("loopback")]);
        let mut settings = vnc_relay_adapters::config_file::parse(
            "[admin]\naccounts_file='accounts.toml'\n[management]\nlisten='127.0.0.1:8443'\n[status]\nlisten='127.0.0.1:9090'\n",
            Path::new("."),
        )
        .expect("settings");
        settings.relay.tcp_server.allow = Some(allow.clone());
        settings.relay.ws.viewer.enabled = true;
        settings.relay.ws.viewer.allow = Some(allow.clone());
        settings.relay.ws.server.enabled = true;
        settings.relay.ws.server.allow = Some(allow);
        settings.limits.relay_connections = 8;
        settings.limits.waiting = 8;
        settings.limits.buffer_bytes = B as u32;
        settings.limits.ws_message_bytes = M as u32;
        settings.timeouts.handshake = LIMIT;
        settings.timeouts.wait = LIMIT;
        settings.timeouts.close = Duration::from_secs(3);
        settings.keepalive = KEEPALIVE;
        let cell = Arc::new(snapshot::Cell::new(ReloadSnapshot::new(
            vnc_relay_application::reload::ConfigCandidate {
                settings,
                presence: Default::default(),
            },
            None,
            None,
        )));
        let source: Arc<dyn vnc_relay_application::reload::ports::RuntimeSettingsSource> =
            cell.clone();
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
        let events = Arc::new(SpyEventSink::default());
        let log: Arc<dyn EventSink> = events.clone();
        let budget = ConnectionBudget::new();
        let runtime = Arc::new(RelayRuntime::new(
            TcpTargetGateway::new(Arc::clone(&source)),
            Arc::new(RelayIdKey::generate().expect("relay key")),
            Arc::new(SessionIdKey::from_bytes(&[0x19; 32])),
            Arc::clone(&budget),
            ConnectionBudget::new(),
            RelayRuntimeConfig { recent_closed: 4 },
            Arc::clone(&source),
        ));
        let service = Arc::new(RelayService::new(
            Settings::default().modes,
            source,
            Arc::clone(&clock),
            Arc::clone(&log),
            Arc::new(Metrics::new(clock.as_ref())),
        ));
        let (stop, stopped) = watch::channel(false);
        let ws_entry = WsEntryPoint::new(
            EntryPoint::WsViewer.listener(),
            ws,
            None,
            WsPolicy {
                accept: AcceptPolicy {
                    allow: AllowSource::ws(Arc::clone(&cell)),
                    relay_budget: Arc::clone(&budget),
                },
                ticket_uses: Arc::default(),
                started_at: SystemTime::UNIX_EPOCH,
            },
            Arc::clone(&service),
            Arc::clone(&runtime),
            Arc::clone(&clock),
        );
        let tcp_entry = TcpEntryPoint::new(
            EntryPoint::TcpServer,
            tcp,
            AcceptPolicy {
                allow: AllowSource::tcp_server(Arc::clone(&cell)),
                relay_budget: budget,
            },
            Arc::clone(&service),
            Arc::clone(&runtime),
            Arc::clone(&clock),
        );
        let tasks = vec![
            tokio::spawn(ws_entry.run(Arc::clone(&log), stopped.clone())),
            tokio::spawn(tcp_entry.run(log, stopped)),
        ];
        Self {
            ws: ws_addr,
            tcp: tcp_addr,
            events,
            service,
            runtime,
            clock,
            cell,
            stop,
            tasks,
        }
    }

    async fn finish(self) {
        self.service.request_shutdown(&self.runtime, Duration::ZERO);
        self.stop.send_replace(true);
        for task in self.tasks {
            bounded(task).await.expect("listener");
        }
    }

    fn deny_loopback(&self) {
        let current = self.cell.current();
        let mut settings = (*current.settings).clone();
        settings.relay.deny = DenyList::new(vec![DenyEntry::new(
            "127.0.0.1".to_owned(),
            IpItem::parse("127.0.0.1").expect("deny item"),
        )]);
        self.cell.replace(ReloadSnapshot {
            settings: Arc::new(settings),
            presence: Arc::clone(&current.presence),
            wss_tls: None,
            management_tls: None,
        });
        self.runtime.close_denied(self.clock.as_ref());
    }
}

async fn ws_server(addr: SocketAddr) -> Client {
    let tcp = bounded(TcpStream::connect(addr)).await.expect("connect");
    let mut client = Client {
        wire: Box::new(tcp),
        secure: false,
    };
    client
        .wire
        .write_all(b"GET /relay/server HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n")
        .await
        .expect("upgrade request");
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(bounded(client.wire.read_u8()).await.expect("response"));
    }
    assert!(head.starts_with(b"HTTP/1.1 101 "), "{head:?}");
    client
}

enum Server {
    Tcp(TcpStream),
    Ws(Client),
}

impl Server {
    async fn register(listeners: &Listeners, websocket: bool, id: &str) -> Self {
        let request = request(&format!("ID:{id}"));
        if websocket {
            let mut client = ws_server(listeners.ws).await;
            client.binary(&request).await;
            Self::Ws(client)
        } else {
            let mut stream = bounded(TcpStream::connect(listeners.tcp))
                .await
                .expect("connect");
            stream.write_all(&request).await.expect("request");
            Self::Tcp(stream)
        }
    }

    async fn exchange(&mut self, viewer: &mut Client) {
        viewer.binary(b"from-viewer").await;
        match self {
            Self::Tcp(stream) => {
                assert_eq!(read_tcp(stream, 11).await, b"from-viewer");
                stream.write_all(b"from-server").await.expect("send");
            }
            Self::Ws(client) => {
                assert_eq!(client.data(11).await, b"from-viewer");
                client.binary(b"from-server").await;
            }
        }
        assert_eq!(viewer.data(11).await, b"from-server");
    }
}

#[tokio::test]
async fn fv_matching_ws_and_tcp_later_server_keeps_the_occupant() {
    for occupant_ws in [false, true] {
        for active in [false, true] {
            let listeners = Listeners::start().await;
            let id = (7_000 + ID.fetch_add(1, Ordering::Relaxed)).to_string();
            let mut occupant = Server::register(&listeners, occupant_ws, &id).await;
            listeners
                .events
                .wait(|line| line["event"] == "waiting_registered")
                .await;
            let mut viewer = None;
            if active {
                let mut client = Client::connect(listeners.ws, false).await;
                client.binary(&request(&format!("ID:{id}"))).await;
                listeners
                    .events
                    .wait(|line| line["event"] == "session_started")
                    .await;
                viewer = Some(client);
            }
            match Server::register(&listeners, !occupant_ws, &id).await {
                Server::Ws(mut client) => {
                    client.expect_close(4004, "duplicate_id").await;
                    client.terminal_eof().await;
                }
                Server::Tcp(mut stream) => assert!(tcp_eof(&mut stream).await.is_empty()),
            }
            let rejected = listeners
                .events
                .wait(|line| line["event"] == "connection_rejected")
                .await;
            assert_eq!(rejected["reason"], "duplicate_id");
            let snapshot = listeners.runtime.snapshot(listeners.clock.as_ref());
            assert_eq!(snapshot.waiting.len(), usize::from(!active));
            assert_eq!(snapshot.active.len(), usize::from(active));
            let mut viewer = match viewer {
                Some(viewer) => viewer,
                None => {
                    let mut client = Client::connect(listeners.ws, false).await;
                    client.binary(&request(&format!("ID:{id}"))).await;
                    client
                }
            };
            occupant.exchange(&mut viewer).await;
            listeners.finish().await;
            hit(if occupant_ws { "019" } else { "019 019/B1" });
        }
    }
}

#[tokio::test]
async fn fv_matching_ws_denied_during_initial_exchange_closes_4014() {
    for split in [0, 1, 125, 249] {
        for viewer in [false, true] {
            let listeners = Listeners::start().await;
            let request = request("ID:31");
            let mut client = if viewer {
                Client::connect(listeners.ws, false).await
            } else {
                ws_server(listeners.ws).await
            };
            if split > 0 {
                client.binary(&request[..split]).await;
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            listeners.deny_loopback();
            client.binary(&request[split..]).await;
            client.expect_close(4014, "ip_denied").await;
            client.terminal_eof().await;
            let rejected = listeners
                .events
                .wait(|line| line["event"] == "connection_rejected")
                .await;
            assert_eq!(rejected["reason"], "ip_denied");
            assert!(
                listeners
                    .runtime
                    .snapshot(listeners.clock.as_ref())
                    .waiting
                    .is_empty()
            );
            assert!(
                !listeners
                    .events
                    .lock()
                    .iter()
                    .any(|line| line["event"] == "waiting_registered")
            );
            listeners.finish().await;
            hit("028 028/B1");
        }
    }
}

/// FV-023 with the real `SessionIdKey`: each reconnection of one ID is a new
/// session ID.
#[tokio::test]
async fn fv_matching_ws_reconnection_gets_a_new_session_id() {
    let listeners = Listeners::start().await;
    let mut seen = std::collections::HashSet::new();
    for cycle in 0..6 {
        let websocket = cycle % 2 == 0;
        let mut server = Server::register(&listeners, websocket, "23").await;
        let mut viewer = Client::connect(listeners.ws, false).await;
        viewer.binary(&request("ID:23")).await;
        server.exchange(&mut viewer).await;
        let snapshot = listeners.runtime.snapshot(listeners.clock.as_ref());
        assert_eq!(snapshot.active.len(), 1, "cycle {cycle}");
        let session = snapshot.active[0].session_id.as_str().to_owned();
        assert!(seen.insert(session.clone()), "session ID reused: {session}");
        viewer.close(Some(1000)).await;
        drop(viewer);
        drop(server);
        listeners
            .events
            .wait(|line| {
                line["event"] == "session_closed" && line["session_id"] == session.as_str()
            })
            .await;
        bounded(async {
            while !listeners
                .runtime
                .snapshot(listeners.clock.as_ref())
                .active
                .is_empty()
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
        hit("023");
    }
    listeners.finish().await;
}
