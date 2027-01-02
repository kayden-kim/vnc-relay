// attach: src/serve/listener_tests.rs
// Status answers, accept-error handling, and first-cause arbitration over the
// real accept loops and status listener. Oracles: ops-info-v2 §1.12 and §2,
// cli-v1 §1.8 and §2.1.
use super::*;

use vnc_relay_application::ports::RelayLifecycle;

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }
}

/// What `/readyz` must say, tracked independently of the service.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Model {
    Starting,
    Ready,
    ShuttingDown,
    Failed,
}

async fn request(addr: SocketAddr, method: &str, path: &str) -> (u16, String, String) {
    let mut stream = bounded(TcpStream::connect(addr))
        .await
        .unwrap_or_else(|error| panic!("status connect: {error}"));
    let extra = if path.contains('?') {
        "Cookie: session=ses_private_probe\r\nAuthorization: Bearer auth_private_probe\r\n\
         X-Forwarded-For: 192.0.2.114\r\n"
    } else {
        ""
    };
    let text =
        format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{extra}\r\n");
    bounded(stream.write_all(text.as_bytes()))
        .await
        .unwrap_or_else(|error| panic!("status request: {error}"));
    let mut bytes = Vec::new();
    bounded(stream.read_to_end(&mut bytes))
        .await
        .unwrap_or_else(|error| panic!("status answer: {error}"));
    let answer = String::from_utf8(bytes).unwrap_or_else(|error| panic!("utf8: {error}"));
    let (head, body) = answer
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("no header end: {answer}"));
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("no status: {head}"));
    (status, head.to_ascii_lowercase(), body.to_owned())
}

const PATHS: [&str; 14] = [
    "/livez",
    "/readyz",
    "/metrics",
    "/",
    "/livez/",
    "/Readyz",
    "/api/v1/session",
    "/api/v1/summary",
    "/api/v1/sessions",
    "/api/v1/waiting",
    "/api/v1/logs",
    "/api/v1/config",
    "/relay/viewer",
    "/readyz/114",
];
const METHODS: [&str; 6] = ["GET", "POST", "PUT", "DELETE", "HEAD", "OPTIONS"];

/// The whole contract of the status listener without metrics. Any other body
/// would be a place to leak a session, an address, or a secret.
async fn probe(addr: SocketAddr, method: &str, path: &str, query: bool, model: Model) {
    let target = if query {
        format!("{path}?relay_id=114&token=query_private_probe")
    } else {
        path.to_owned()
    };
    let (status, head, body) = request(addr, method, &target).await;
    let health = matches!(path, "/livez" | "/readyz");
    let expected: (u16, Option<&str>) = match (path, method) {
        ("/livez", "GET") => (200, Some(r#"{"status":"alive"}"#)),
        ("/readyz", "GET") => match model {
            Model::Ready => (200, Some(r#"{"status":"ready"}"#)),
            Model::Starting => (503, Some(r#"{"status":"not_ready","reason":"starting"}"#)),
            Model::ShuttingDown => (
                503,
                Some(r#"{"status":"not_ready","reason":"shutting_down"}"#),
            ),
            Model::Failed => (
                503,
                Some(r#"{"status":"not_ready","reason":"listener_failed"}"#),
            ),
        },
        _ if health => (405, None),
        _ => (404, None),
    };
    assert_eq!(status, expected.0, "{method} {target} {model:?}: {body}");
    for private in [
        "ses_private_probe",
        "auth_private_probe",
        "query_private_probe",
        "192.0.2.114",
        "127.0.0.1",
        "relay_id",
    ] {
        assert!(
            !head.contains(private) && !body.contains(private),
            "{private}"
        );
    }
    assert!(!head.contains("set-cookie:") && !head.contains("www-authenticate:"));
    assert!(head.contains("cache-control: no-store"), "{head}");
    if status == 405 {
        assert!(head.contains("allow: get"), "{head}");
    }
    if method == "HEAD" {
        assert!(body.is_empty(), "{body}");
        return;
    }
    let value: Value =
        serde_json::from_str(&body).unwrap_or_else(|error| panic!("body {body}: {error}"));
    match expected.1 {
        Some(exact) => {
            let exact: Value = serde_json::from_str(exact).expect("oracle JSON");
            assert_eq!(value, exact, "{method} {target}");
        }
        None => {
            let code = if status == 405 {
                "method_not_allowed"
            } else {
                "not_found"
            };
            assert_eq!(value["error"]["code"], code, "{body}");
            assert_eq!(value.as_object().map(|map| map.len()), Some(1), "{body}");
            assert_eq!(value["error"].as_object().map(|map| map.len()), Some(2));
            // The sentence is fixed text: no id, address, or token of any kind.
            assert!(!body.chars().any(|c| c.is_ascii_digit()), "{body}");
            assert!(
                !body.contains("ses_") && !body.contains("relay_id"),
                "{body}"
            );
        }
    }
}

/// FV-166, FV-167, FV-380, FV-381 (off): random lifecycle sequences read back
/// through a real status listener that has metrics turned off.
#[tokio::test]
async fn fv_startup_status_listener_follows_the_lifecycle_model() {
    let mut rng = Rng(0x5eed_0167);
    let settings = config_file::parse(
        "[admin]\naccounts_file = \"a.toml\"\n[management]\nlisten = \"127.0.0.1:8443\"\n[status]\nlisten = \"127.0.0.1:9090\"\n",
        std::path::Path::new("."),
    )
    .unwrap_or_else(|error| panic!("settings: {error:?}"));
    let cell: Arc<dyn RuntimeSettingsSource> =
        Arc::new(snapshot::Cell::new(ReloadSnapshot::<()>::new(
            ConfigCandidate {
                settings,
                presence: Default::default(),
            },
            None,
            None,
        )));
    let events = Arc::new(SpyEventSink::default());
    let rounds = if crate::fv::extended() { 60 } else { 12 };
    for _ in 0..rounds {
        let (listener, addr) = socket().await;
        let lifecycle = Arc::new(LifecycleService::new());
        let status = StatusListener::new(
            listener,
            ConnectionBudget::new(),
            Arc::clone(&lifecycle),
            Arc::clone(&cell),
            None,
        );
        let task = tokio::spawn(status.run(events.clone()));
        let mut model = Model::Starting;
        for _ in 0..6 {
            probe(addr, "GET", "/readyz", false, model).await;
            probe(addr, "GET", "/livez", false, model).await;
            crate::fv::hit("167");
            let method = rng.pick(&METHODS);
            let path = rng.pick(&PATHS);
            probe(addr, method, path, rng.below(2) == 0, model).await;
            crate::fv::hit(if *path == "/metrics" {
                "380 381"
            } else {
                "380"
            });
            match rng.below(4) {
                0 => {
                    let took = lifecycle.mark_ready();
                    assert_eq!(took, model == Model::Starting);
                    if took {
                        model = Model::Ready;
                    }
                }
                1 => {
                    lifecycle.begin_shutdown();
                    if matches!(model, Model::Starting | Model::Ready) {
                        model = Model::ShuttingDown;
                    }
                }
                2 => {
                    lifecycle.listener_failed();
                    if matches!(model, Model::Starting | Model::Ready) {
                        model = Model::Failed;
                    }
                }
                _ => {}
            }
        }
        for path in PATHS {
            for query in [false, true] {
                probe(addr, "GET", path, query, model).await;
                crate::fv::hit("380");
            }
        }
        stop_task(Some(task)).await;
    }
}

/// FV-167/B1 and FV-380: during grace with a live relay, the status listener
/// still separates life from readiness and names nothing about the session.
#[tokio::test]
async fn fv_startup_status_during_grace_with_live_relay() {
    let mut rng = Rng(0x5eed_1167);
    let rounds = if crate::fv::extended() { 12 } else { 4 };
    for round in 0..rounds {
        let mut running = Running::start().await;
        let (viewer, server) = running.pair().await;
        let fatal = round % 2 == 0;
        if fatal {
            running
                .relay_fault
                .send(fatal_code())
                .unwrap_or_else(|error| panic!("fatal: {error}"));
        } else {
            running
                .requests
                .send(ShutdownRequest::Requested)
                .unwrap_or_else(|_| panic!("request"));
        }
        running.events.event("shutdown_started").await;
        let model = if fatal {
            Model::Failed
        } else {
            Model::ShuttingDown
        };
        // A later cause of the other kind changes nothing.
        if fatal {
            running.lifecycle.begin_shutdown();
        } else {
            running.lifecycle.listener_failed();
        }
        probe(running.status, "GET", "/readyz", false, model).await;
        probe(running.status, "GET", "/livez", false, model).await;
        for _ in 0..5 {
            let method = rng.pick(&METHODS);
            let path = rng.pick(&PATHS);
            probe(running.status, method, path, rng.below(2) == 0, model).await;
        }
        assert!(!running.done.is_finished(), "grace holds the relay");
        crate::fv::hit(if fatal { "167 167/B1 380" } else { "167 380" });
        running
            .requests
            .send(ShutdownRequest::Requested)
            .unwrap_or_else(|_| panic!("second request"));
        running
            .finished(if fatal { EXIT_RUNTIME } else { EXIT_SUCCESS })
            .await;
        drop((viewer, server));
    }
}

/// FV-168: runs of temporary and resource errors on the real accept loops are
/// retried; only an unrecoverable code starts the shutdown.
#[tokio::test]
async fn fv_startup_accept_loops_retry_every_recoverable_error() {
    let mut rng = Rng(0x5eed_0168);
    // ops-info-v2 §1.12, "재시도하는 오류".
    let retry: &[i32] = if cfg!(windows) {
        &[10004, 10035, 10024, 10055, 10050, 995, 10053, 10054]
    } else {
        &[4, 11, 23, 24, 12, 105, 95, 103, 100]
    };
    let rounds = if crate::fv::extended() { 12 } else { 3 };
    for _ in 0..rounds {
        let mut running = Running::start().await;
        for _ in 0..2 + rng.below(4) {
            let code = *rng.pick(retry);
            running
                .relay_fault
                .send(code)
                .unwrap_or_else(|error| panic!("relay fault: {error}"));
            running
                .status_fault
                .send(*rng.pick(retry))
                .unwrap_or_else(|error| panic!("status fault: {error}"));
        }
        probe(running.status, "GET", "/readyz", false, Model::Ready).await;
        let (viewer, server) = running.pair().await;
        probe(running.status, "GET", "/readyz", false, Model::Ready).await;
        assert!(!running.done.is_finished());
        assert!(
            !running
                .events
                .lines()
                .iter()
                .any(|line| line["event"] == "shutdown_started")
        );
        crate::fv::hit("168 168/B1");
        drop((viewer, server));
        running
            .requests
            .send(ShutdownRequest::Requested)
            .unwrap_or_else(|_| panic!("request"));
        running.finished(EXIT_SUCCESS).await;
    }
}

/// Reports one unrecoverable accept error, as a lost socket does.
struct Lost;

impl Listener for Lost {
    async fn accept(&mut self) -> io::Result<(TcpStream, SocketAddr)> {
        Err(io::Error::from_raw_os_error(fatal_code()))
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(SocketAddr::from(([127, 0, 0, 1], 1)))
    }
}

/// FV-170 (with 175 and 176): whichever of the listener failure and the
/// request changes the lifecycle first decides the exit code and the grace.
#[tokio::test]
async fn fv_startup_first_transition_decides_exit_and_force() {
    let mut rng = Rng(0x5eed_0170);
    let rounds = if crate::fv::extended() { 80 } else { 16 };
    for round in 0..rounds {
        let running = Running::start().await;
        let lifecycle = Arc::new(LifecycleService::new());
        let (failures, failed) = watch::channel(None);
        assert!(lifecycle.mark_ready());
        // 0: failure, then the request is handled; 1: request handled, then
        // failure; 2: the report itself is the first cause the wait returns;
        // 3: the request was already taken when the failure arrives.
        let order = round % 4;
        let close = rng.below(2) == 0;
        let ordinary = || {
            if close {
                ShutdownRequest::CloseNow
            } else {
                ShutdownRequest::Requested
            }
        };
        let fail = async {
            let mut listener = SupervisedListener::new(Lost, "tcp_viewer", failures.clone())
                .revoking(Arc::clone(&lifecycle));
            assert!(listener.accept().await.is_err());
        };
        let handle = |request| {
            begin_process_shutdown(
                request,
                &failed,
                &lifecycle,
                &running.service,
                &running.runtime,
                Duration::from_secs(60),
            )
        };
        let (exit, forced) = match order {
            0 => {
                fail.await;
                // The request counts as the second one.
                (handle(ordinary()), true)
            }
            1 => {
                let exit = handle(ordinary());
                fail.await;
                (exit, close)
            }
            2 => {
                fail.await;
                let report = (*failed.borrow()).expect("report");
                (handle(ShutdownRequest::ListenerFailed(report)), false)
            }
            _ => {
                let (send, mut receive) = mpsc::unbounded_channel();
                send.send(ordinary())
                    .unwrap_or_else(|_| panic!("queue request"));
                let mut none = failed.clone();
                let taken =
                    wait_for_shutdown(async { receive.recv().await.expect("queued") }, &mut none)
                        .await;
                fail.await;
                (handle(taken), true)
            }
        };
        let expected = if order == 1 {
            EXIT_SUCCESS
        } else {
            EXIT_RUNTIME
        };
        assert_eq!(exit, expected, "order {order} close {close}");
        assert_eq!(exit, if order == 1 { 0 } else { 1 });
        let phase = *running.runtime.lifecycle().borrow();
        assert_eq!(
            phase == RelayLifecycle::Force,
            forced,
            "order {order} close {close}: {phase:?}"
        );
        assert_ne!(phase, RelayLifecycle::Running);
        assert_eq!(
            lifecycle.readiness(),
            if order == 1 {
                Readiness::ShuttingDown
            } else {
                Readiness::ListenerFailed
            }
        );
        let started = running.events.event("shutdown_started").await;
        assert_eq!(
            started["trigger"],
            if order == 1 {
                "requested"
            } else {
                "fatal_error"
            }
        );
        assert_eq!(started["grace_secs"], 60);
        crate::fv::hit(match order {
            3 => "170 170/B1",
            1 if !close => "170 175 175/B1",
            1 => "170 176",
            _ => "170",
        });
    }
}
