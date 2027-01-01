// attach: crates/adapters/tests/management.rs
//! Generated checks through the management HTTP listener and the relay runtime.

use super::*;

fn cases(default: u64) -> u64 {
    if crate::fv::extended() {
        default * 4
    } else {
        default
    }
}

struct FvRng(u64);

impl FvRng {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (value ^ (value >> 31)) % limit
    }
}

struct FvAdmin {
    addr: SocketAddr,
    cookie: String,
    csrf: String,
}

impl FvAdmin {
    async fn login(addr: SocketAddr, account: &str, password: &str) -> Self {
        let login = plain_exchange(addr, &login_request(account, password)).await;
        assert_eq!(login.status, 200);
        Self {
            addr,
            cookie: cookie_line(&login),
            csrf: csrf_line(&login),
        }
    }

    async fn get(&self, path: &str) -> Reply {
        plain_exchange(self.addr, &get(path, &[&self.cookie])).await
    }

    async fn read(&self, path: &str) -> Value {
        let reply = self.get(path).await;
        assert_eq!(reply.status, 200, "{path}");
        json_body(&reply)
    }

    fn terminate_request(&self, id: &str) -> Vec<u8> {
        request(
            "POST",
            &format!("/api/v1/sessions/{id}/terminate"),
            &[&self.cookie, &self.csrf],
        )
    }
}

#[tokio::test]
async fn fv_query_http_admin_works_during_shutdown_grace() {
    let mut rng = FvRng(94);
    for case in 0..cases(3) {
        let running = RunningRelay::start(session_policy()).await;
        let count = 2 + case % 2;
        let mut pairs = Vec::new();
        for index in 0..count {
            pairs.push(
                running
                    .pair_with_id(&format!("94{case}{index}"), true)
                    .await,
            );
        }
        let grace = Duration::from_secs(30 + rng.below(300));
        running.service.request_shutdown(&running.runtime, grace);

        // The login itself happens after shutdown started.
        let admin = FvAdmin::login(running.management.addr, ACCOUNT, PASSWORD).await;
        let summary = admin.read("/api/v1/summary").await;
        assert_eq!(summary["server"]["state"], "shutdown_grace");
        assert_eq!(summary["counts"]["active"], json!(count));
        let listed = admin.read("/api/v1/sessions").await;
        let listed: Vec<&str> = listed["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|item| item["session_id"].as_str().expect("id"))
            .collect();
        assert_eq!(listed.len() as u64, count);
        assert!(
            pairs
                .iter()
                .all(|pair| listed.contains(&pair.session_id.as_str()))
        );

        let chosen = pairs.remove(rng.below(count) as usize);
        let detail = admin
            .read(&format!("/api/v1/sessions/{}", chosen.session_id))
            .await;
        assert_eq!(detail["session"]["session_id"], chosen.session_id);
        let terminated =
            plain_exchange(admin.addr, &admin.terminate_request(&chosen.session_id)).await;
        assert_eq!(terminated.status, 200);
        let body = json_body(&terminated);
        assert_eq!(body["result"], "terminated");
        assert_eq!(body["closed_session"]["close_cause"], "admin_terminated");

        let summary = admin.read("/api/v1/summary").await;
        assert_eq!(summary["server"]["state"], "shutdown_grace");
        assert_eq!(summary["counts"]["active"], json!(count - 1));
        for pair in &mut pairs {
            pair.assert_bidirectional().await;
        }
        crate::fv::hit("094 094/B1");
    }
}

/// The values that must match the connections the test holds.
fn occupancy(summary: &Value) -> [Option<u64>; 8] {
    let counts = &summary["counts"];
    let usage = &summary["usage"];
    [
        counts["handshaking"].as_u64(),
        counts["waiting"].as_u64(),
        counts["active"].as_u64(),
        counts["target_connecting"].as_u64(),
        usage["relay_connections"]["current"].as_u64(),
        usage["relay_connections"]["limit"].as_u64(),
        usage["admin_connections"]["current"].as_u64(),
        usage["admin_connections"]["limit"].as_u64(),
    ]
}

async fn settled_occupancy(admin: &FvAdmin, expected: [u64; 8]) {
    let expected = expected.map(Some);
    let mut observed = [None; 8];
    for _ in 0..300 {
        observed = occupancy(&admin.read("/api/v1/summary").await);
        if observed == expected {
            break;
        }
        time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(observed, expected);
}

#[tokio::test]
async fn fv_query_http_usage_with_full_relay_limit_and_extra_admin_sockets() {
    let mut rng = FvRng(96);
    for case in 0..cases(3) {
        let running = RunningRelay::start(session_policy()).await;
        // The fixture runs with L = 10.
        let active = case % 3;
        let waiting = rng.below(3);
        let handshaking = 10 - 2 * active - waiting;
        let mut pairs = Vec::new();
        for index in 0..active {
            pairs.push(
                running
                    .pair_with_id(&format!("96{case}{index}"), true)
                    .await,
            );
        }
        let mut held = Vec::new();
        for index in 0..waiting {
            let mut server = TcpStream::connect(running.server).await.expect("server");
            let mut initial = [0; HANDSHAKE_REQUEST_LEN];
            let request = format!("ID:97{case}{index}");
            initial[..request.len()].copy_from_slice(request.as_bytes());
            server.write_all(&initial).await.expect("registration");
            held.push(server);
        }
        for _ in 0..handshaking {
            held.push(TcpStream::connect(running.server).await.expect("idle"));
        }
        let admin = FvAdmin::login(running.management.addr, ACCOUNT, PASSWORD).await;
        // The summary request holds one Lm place itself.
        settled_occupancy(
            &admin,
            [
                handshaking,
                waiting,
                active,
                0,
                10,
                10,
                1,
                u64::from(ROOMY_LM),
            ],
        )
        .await;
        let extra = 1 + rng.below(5);
        let mut sockets = Vec::new();
        for _ in 0..extra {
            sockets.push(TcpStream::connect(admin.addr).await.expect("admin socket"));
        }
        settled_occupancy(
            &admin,
            [
                handshaking,
                waiting,
                active,
                0,
                10,
                10,
                1 + extra,
                u64::from(ROOMY_LM),
            ],
        )
        .await;
        crate::fv::hit("096 096/B1");
    }
}

/// A relay stream whose close never completes, so cleanup needs all of E.
struct FvHeld(tokio::io::DuplexStream);

impl AsyncRead for FvHeld {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buffer)
    }
}

impl AsyncWrite for FvHeld {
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

impl RelayStream for FvHeld {
    fn transport(&self) -> Transport {
        Transport::Tcp
    }
    fn pending_write_len(&self) -> usize {
        0
    }
    fn poll_close(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        _action: RelayCloseAction,
    ) -> Poll<io::Result<()>> {
        Poll::Pending
    }
}

struct FvHeldRelay {
    cell: Arc<snapshot::Cell<TlsAcceptor>>,
    runtime: Arc<RelayRuntime<TcpTargetGateway>>,
    service: Arc<RelayService>,
    budget: Arc<ConnectionBudget>,
    clock: Arc<dyn Clock>,
    management: Running,
    peers: Vec<tokio::io::DuplexStream>,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for FvHeldRelay {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl FvHeldRelay {
    async fn start(close: Duration) -> Self {
        let events = Arc::new(SpyEventSink::default());
        let log: Arc<dyn EventSink> = events.clone();
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
        let budget = ConnectionBudget::new();
        let admin_budget = ConnectionBudget::new();
        let cell = management_runtime(ROOMY_LM, UPGRADE, close);
        let runtime = Arc::new(RelayRuntime::new(
            TcpTargetGateway::new(cell.clone()),
            Arc::new(RelayIdKey::generate().unwrap_or_else(|error| panic!("relay key: {error:?}"))),
            Arc::new(
                SessionIdKey::generate().unwrap_or_else(|error| panic!("session key: {error:?}")),
            ),
            budget.clone(),
            ConnectionBudget::new(),
            RelayRuntimeConfig { recent_closed: 16 },
            cell.clone(),
        ));
        let auth = admin_auth(
            log.clone(),
            session_policy(),
            limit_policy(),
            Arc::new(Argon2PasswordVerifyGateway),
            clock.clone(),
        );
        let metrics = Arc::new(Metrics::new(clock.as_ref()));
        let services = ManagementServices {
            query: Arc::new(ManagementQueryService::new(
                runtime.clone(),
                budget.clone(),
                admin_budget.clone(),
                clock.clone(),
                cell.clone(),
            )),
            terminate: Arc::new(ManagementTerminateService::new(
                runtime.clone(),
                clock.clone(),
                log.clone(),
            )),
            config: config_fixture(false, clock.clone(), log.clone()).service,
            logs: Arc::new(RecentLogs::new(100)),
            metrics: metrics_service(
                metrics.clone(),
                runtime.clone(),
                (budget.clone(), admin_budget.clone()),
                cell.clone(),
                auth.clone(),
                clock.clone(),
            ),
            auth,
            sources: empty_sources(),
        };
        let service = Arc::new(RelayService::new(
            handshake::Policy {
                mode1_enabled: false,
                mode2_enabled: true,
            },
            cell.clone(),
            clock.clone(),
            log,
            metrics,
        ));
        let management = start_services(None, admin_budget, cell.clone(), services, events).await;
        Self {
            cell,
            runtime,
            service,
            budget,
            clock,
            management,
            peers: Vec::new(),
            tasks: Vec::new(),
        }
    }

    async fn join_side(&mut self, entry_point: EntryPoint, relay: &str) {
        let (stream, mut peer) = tokio::io::duplex(1024);
        let mut initial = [0; HANDSHAKE_REQUEST_LEN];
        let request = format!("ID:{relay}");
        initial[..request.len()].copy_from_slice(request.as_bytes());
        peer.write_all(&initial).await.expect("request");
        let peer_addr: SocketAddr = "127.0.0.1:40000".parse().expect("address");
        let context = ConnectionContext {
            conn_id: ConnId::next(),
            entry_point,
            peer_ip: PeerIp::from(peer_addr),
            forwarded_ip: None,
            peer_addr,
            accepted_wall: self.clock.wall(),
            accepted_at: self.clock.monotonic(),
            exchange_at: self.clock.monotonic(),
            buffer_bytes: 16_384,
            handshake: LIMIT,
        };
        let prepared = self
            .service
            .handle_connection(
                FvHeld(stream),
                context,
                None,
                self.budget.try_acquire(10).expect("L"),
                self.runtime.lifecycle(),
            )
            .await
            .expect("prepared");
        if entry_point == EntryPoint::TcpViewer {
            let mut greeting = [0; VIEWER_GREETING.len()];
            peer.read_exact(&mut greeting).await.expect("greeting");
        }
        let service = self.service.clone();
        let runtime = self.runtime.clone();
        self.tasks.push(tokio::spawn(async move {
            let _ = service.dispatch(prepared, &runtime).await;
        }));
        self.peers.push(peer);
    }

    async fn pair(&mut self, relay: &str) -> String {
        let before: Vec<_> = self.active();
        self.join_side(EntryPoint::TcpServer, relay).await;
        self.join_side(EntryPoint::TcpViewer, relay).await;
        for _ in 0..500 {
            if let Some(id) = self.active().into_iter().find(|id| !before.contains(id)) {
                return id;
            }
            time::sleep(Duration::from_millis(5)).await;
        }
        panic!("session starts");
    }

    fn active(&self) -> Vec<String> {
        self.runtime
            .snapshot(self.clock.as_ref())
            .active
            .iter()
            .map(|entry| entry.session_id.as_str().to_owned())
            .collect()
    }

    fn set_close(&self, close: Duration) {
        let current = self.cell.current();
        let mut settings = (*current.settings).clone();
        settings.timeouts.close = close;
        self.cell.replace(ReloadSnapshot {
            settings: Arc::new(settings),
            presence: current.presence.clone(),
            wss_tls: None,
            management_tls: None,
        });
    }

    async fn closing(&self, id: &str) {
        for _ in 0..500 {
            if self
                .runtime
                .snapshot(self.clock.as_ref())
                .active
                .iter()
                .any(|entry| {
                    entry.session_id.as_str() == id
                        && entry.state == vnc_relay_domain::session::State::Closing
                })
            {
                return;
            }
            time::sleep(Duration::from_millis(5)).await;
        }
        panic!("termination is accepted");
    }
}

#[tokio::test]
async fn fv_query_http_close_timeout_edit_keeps_the_running_exchange() {
    let mut rng = FvRng(240);
    for case in 0..cases(4) {
        let old = Duration::from_millis(300 + rng.below(300));
        let new = Duration::from_millis(if case % 2 == 0 {
            1300 + rng.below(300)
        } else {
            30 + rng.below(60)
        });
        let mut relay = FvHeldRelay::start(old).await;
        let first = relay.pair("241").await;
        let second = relay.pair("242").await;
        let admin = FvAdmin::login(relay.management.addr, ACCOUNT, PASSWORD).await;
        let check_view = async |seconds: u64| {
            let view = admin.read("/api/v1/session").await;
            assert_eq!(
                view["dashboard"]["terminate_timeout_secs"],
                json!(seconds + 5)
            );
            assert_eq!(view["dashboard"]["poll_secs"], json!(2));
            assert_eq!(view["dashboard"]["query_timeout_secs"], json!(5));
        };

        let terminate = admin.terminate_request(&first);
        let addr = admin.addr;
        let started = Instant::now();
        let exchange = tokio::spawn(async move {
            let reply = plain_exchange(addr, &terminate).await;
            (reply, started.elapsed())
        });
        relay.closing(&first).await;
        for _ in 0..3 {
            let seconds = 1 + rng.below(3600);
            relay.set_close(Duration::from_secs(seconds));
            check_view(seconds).await;
        }
        relay.set_close(new);
        check_view(new.as_secs()).await;

        let (reply, elapsed) = exchange.await.expect("exchange");
        assert_eq!(reply.status, 200);
        assert_eq!(
            json_body(&reply)["closed_session"]["close_cause"],
            "close_timeout"
        );
        let early = Duration::from_millis(20);
        assert!(elapsed + early >= old, "shortened: {elapsed:?} < {old:?}");
        assert!(
            elapsed < old + Duration::from_millis(600),
            "extended: {elapsed:?} for E {old:?}"
        );

        let started = Instant::now();
        let reply = plain_exchange(admin.addr, &admin.terminate_request(&second)).await;
        let elapsed = started.elapsed();
        assert_eq!(reply.status, 200);
        assert!(elapsed + early >= new, "new exchange: {elapsed:?}");
        assert!(
            elapsed < new + Duration::from_millis(600),
            "new exchange keeps old E: {elapsed:?} for E {new:?}"
        );
        crate::fv::hit("240 240/B1");
    }
}

#[tokio::test]
async fn fv_query_http_empty_success_differs_from_failure() {
    let mut rng = FvRng(365);
    let running = RunningRelay::start(session_policy()).await;
    let admin = FvAdmin::login(running.management.addr, ACCOUNT, PASSWORD).await;
    for case in 0..cases(12) {
        let path = [
            "/api/v1/waiting",
            "/api/v1/sessions",
            "/api/v1/closed-sessions",
        ][rng.below(3) as usize];
        let body = admin.read(path).await;
        assert_eq!(body["items"], json!([]), "{path}");

        let (id, status, code) = match case % 3 {
            0 => ("a".repeat(1 + rng.below(64) as usize), 404, "not_found"),
            1 => (
                "a".repeat(65 + rng.below(20) as usize),
                400,
                "invalid_request",
            ),
            _ => (
                format!("ab{}cd", ['.', '!', '~'][rng.below(3) as usize]),
                400,
                "invalid_request",
            ),
        };
        let reply = admin.get(&format!("/api/v1/sessions/{id}")).await;
        assert_eq!(reply.status, status, "{id}");
        assert_eq!(error_code(&reply), code);
        assert!(json_body(&reply).get("items").is_none());

        let anonymous = plain_exchange(admin.addr, &get(path, &[])).await;
        assert_eq!(anonymous.status, 401);
        assert!(json_body(&anonymous).get("items").is_none());
        crate::fv::hit("365");
    }
}
