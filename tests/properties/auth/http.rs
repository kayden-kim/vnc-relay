// attach: crates/adapters/src/management_http.rs
//! Generated requests against the real management handler and listener with the real
//! `AdminAuth`, query, termination and source services (FV-082, 084, 086, 087, 089, 090,
//! 092, 093, 102, 243, 244, 366, 369). Only the clock, password check, config service and
//! relay owner are controlled. Expected values come from management-api-v1 §1.3–§1.5,
//! §1.17 and §2.1.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, Method, Request};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};
use vnc_relay_application::events::Event;
use vnc_relay_application::ip_info::{IpInfoService, IpLookup};
use vnc_relay_application::management::config::{
    ConfigActor, ConfigEditError, ConfigEditOutcome, ConfigGetError, ConfigPatch, ConfigView,
};
use vnc_relay_application::management::terminate::TerminationTicket;
use vnc_relay_application::management::{AdminAuth, AdminPorts};
use vnc_relay_application::metrics::Metrics;
use vnc_relay_application::ports::{
    Clock, EventSink, HashError, PasswordVerifyGateway, RelayLifecycle, RelaySessionControl,
    RelayStateSource,
};
use vnc_relay_application::relay::{Counts, RelaySnapshot};
use vnc_relay_application::reload::ports::RuntimeSettingsSource;
use vnc_relay_application::reload::{ConfigFileState, FileClassification};
use vnc_relay_application::settings::{LogOutput, Settings};
use vnc_relay_application::sources::{SourceStats, SourcesService};
use vnc_relay_domain::account::{Account, Name, PasswordHash};
use vnc_relay_domain::{admin_session, login_limit};

use super::*;

const PASS_A: &str = "fv-SECRET-alice-passw0rd";
const PASS_B: &str = "fv-SECRET-bobby-passw0rd";
const VERIFY_DETAIL: &str = "fv-SECRET-verifier-detail";
const TERMINATE_PATH: &str = "/api/v1/sessions/ses_aaaaaaaaaaaaaaaaaaaaaaaaaa/terminate";
const DETAIL_PATH: &str = "/api/v1/sessions/ses_aaaaaaaaaaaaaaaaaaaaaaaaaa";
const PATCH_BODY: &str = r#"{"revision":"sha256:0000000000000000000000000000000000000000000000000000000000000000","changes":{"timeouts.connect_secs":5}}"#;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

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

#[derive(Default)]
struct TestClock {
    now_ms: AtomicU64,
    reads: AtomicUsize,
}

impl TestClock {
    fn set(&self, ms: u64) {
        self.now_ms.store(ms, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn monotonic(&self) -> Duration {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Duration::from_millis(self.now_ms.load(Ordering::SeqCst))
    }

    fn wall(&self) -> SystemTime {
        UNIX_EPOCH
            + Duration::from_secs(1_700_000_000)
            + Duration::from_millis(self.now_ms.load(Ordering::SeqCst))
    }
}

fn hash_text(fill: char) -> String {
    format!(
        "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHRzYWx0c2FsdA${}",
        fill.to_string().repeat(43)
    )
}

#[derive(Default)]
struct Verifier {
    fail: std::sync::atomic::AtomicBool,
    /// While `hold` is set, each check waits for one permit.
    hold: std::sync::atomic::AtomicBool,
    permits: Mutex<usize>,
    wake: Condvar,
    started: AtomicUsize,
}

impl Verifier {
    fn release(&self, count: usize) {
        *self.permits.lock().expect("permits") += count;
        self.wake.notify_all();
    }
}

impl PasswordVerifyGateway for Verifier {
    fn verify(&self, typed: &str, hash: &PasswordHash) -> Result<bool, HashError> {
        self.started.fetch_add(1, Ordering::SeqCst);
        if self.hold.load(Ordering::SeqCst) {
            let mut permits = self.permits.lock().expect("permits");
            while *permits == 0 {
                permits = self.wake.wait(permits).expect("wake");
            }
            *permits -= 1;
        }
        if self.fail.load(Ordering::SeqCst) {
            return Err(HashError(VERIFY_DETAIL.to_owned()));
        }
        Ok((hash.as_str() == hash_text('A') && typed == PASS_A)
            || (hash.as_str() == hash_text('E') && typed == PASS_B))
    }
}

#[derive(Default)]
struct Sink {
    file: Option<crate::ops_log::JsonLinesEventSink>,
}

impl EventSink for Sink {
    fn record(&self, event: &Event) {
        if let Some(file) = &self.file {
            file.record(event);
        }
    }
}

#[derive(Default)]
struct SpyConfig {
    gets: AtomicUsize,
    patches: AtomicUsize,
}

impl ConfigService for SpyConfig {
    fn get(&self) -> Result<ConfigView, ConfigGetError> {
        self.gets.fetch_add(1, Ordering::SeqCst);
        Ok(ConfigView {
            as_of: UNIX_EPOCH,
            revision: None,
            edit_enabled: true,
            file: FileClassification {
                state: ConfigFileState::InEffect,
                config_keys: Vec::new(),
                diagnostics: Vec::new(),
            },
            last_reload: None,
            items: Vec::new(),
        })
    }

    fn patch(
        &self,
        _actor: ConfigActor,
        request: ConfigPatch,
    ) -> Result<ConfigEditOutcome, ConfigEditError> {
        self.patches.fetch_add(1, Ordering::SeqCst);
        Ok(ConfigEditOutcome {
            as_of: UNIX_EPOCH,
            revision: request.revision,
            applied: Vec::new(),
        })
    }
}

/// An empty relay. `outcome` chooses how a termination command ends:
/// 0 no such session, 1 failed cleanup, 2 the owner goes away without a result.
#[derive(Default)]
struct SpyRelay {
    calls: AtomicUsize,
    outcome: AtomicUsize,
    initiated: std::sync::atomic::AtomicBool,
}

impl RelayStateSource for SpyRelay {
    fn snapshot(&self, clock: &dyn Clock) -> RelaySnapshot {
        RelaySnapshot {
            lifecycle: RelayLifecycle::Running,
            observed_at: clock.monotonic(),
            handshaking: 0,
            target_connecting: 0,
            max_entries: 16,
            waiting: Vec::new(),
            active: Vec::new(),
            recent_closed: Vec::new(),
        }
    }

    fn counts(&self) -> Counts {
        Counts::default()
    }
}

impl RelaySessionControl for SpyRelay {
    fn request_terminate(
        &self,
        _session_id: &str,
        _account: Name,
        _peer: PeerIp,
        _clock: &dyn Clock,
        _events: &dyn EventSink,
    ) -> Option<TerminationTicket> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let completion = match self.outcome.load(Ordering::SeqCst) {
            0 => return None,
            1 => watch::channel(Some(Err(()))).1,
            _ => watch::channel(None).1,
        };
        Some(TerminationTicket {
            initiated: self.initiated.load(Ordering::SeqCst),
            completion,
        })
    }
}

struct Fixed(Settings);

impl RuntimeSettingsSource for Fixed {
    fn with_current(&self, read: &mut dyn FnMut(&Settings)) {
        read(&self.0);
    }
}

#[derive(Clone, Copy)]
struct Options {
    idle_ms: u64,
    max_ms: u64,
    failures: u32,
    slots: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            idle_ms: 100_000,
            max_ms: 1_000_000,
            failures: 100,
            slots: 2,
        }
    }
}

struct Env {
    shared: Shared,
    clock: Arc<TestClock>,
    verifier: Arc<Verifier>,
    config: Arc<SpyConfig>,
    relay: Arc<SpyRelay>,
    settings: Arc<Fixed>,
    sink: Arc<Sink>,
    log_file: Option<PathBuf>,
    idle: IdleTimerHandle,
}

impl Drop for Env {
    fn drop(&mut self) {
        // Blocked password checks would keep the runtime from shutting down.
        self.verifier.hold.store(false, Ordering::SeqCst);
        self.verifier.release(100_000);
        if let Some(path) = &self.log_file {
            let _ = std::fs::remove_file(path);
        }
    }
}

struct Reply {
    status: u16,
    headers: HeaderMap,
    body: String,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("{e}: {}", self.body))
    }

    fn set_cookie(&self) -> Option<&str> {
        self.headers
            .get("set-cookie")
            .map(|value| value.to_str().expect("ascii cookie"))
    }

    /// The error body has exactly `error.code` and `error.message`.
    fn assert_error(&self, status: u16, code: &str, context: &str) {
        assert_eq!(self.status, status, "{context}: {}", self.body);
        let body = self.json();
        let root = body.as_object().expect("object");
        assert_eq!(
            root.keys().collect::<Vec<_>>(),
            ["error"],
            "{context}: {}",
            self.body
        );
        let mut keys: Vec<&str> = body["error"]
            .as_object()
            .expect("error object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["code", "message"], "{context}: {}", self.body);
        assert_eq!(body["error"]["code"], code, "{context}");
    }
}

#[derive(Clone)]
struct Admin {
    token: String,
    csrf: String,
}

impl Admin {
    fn cookie(&self) -> (&'static str, String) {
        ("cookie", format!("relay_admin_session={}", self.token))
    }

    fn headers(&self) -> Vec<(&'static str, String)> {
        vec![self.cookie(), ("x-csrf-token", self.csrf.clone())]
    }
}

impl Env {
    async fn new(options: Options) -> Self {
        Self::with_log(options, false).await
    }

    async fn with_log(options: Options, keep_log: bool) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let mut parsed = crate::config_file::parse(
            "[admin]\naccounts_file='accounts.toml'\n[management]\nlisten='127.0.0.1:8443'\n[status]\nlisten='127.0.0.1:9090'\n",
            Path::new("."),
        )
        .unwrap_or_else(|error| panic!("settings: {error:?}"));
        parsed.limits.admin_connections = 4096;
        parsed.timeouts.tls_upgrade = Duration::from_secs(60);
        let settings = Arc::new(Fixed(parsed));

        let logs = Arc::new(crate::ops_log::RecentLogs::new(256));
        let log_file = keep_log.then(|| {
            std::env::temp_dir().join(format!(
                "fv-auth-{}-{}.log",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::SeqCst)
            ))
        });
        let sink = Arc::new(Sink {
            file: log_file.as_ref().map(|path| {
                crate::ops_log::JsonLinesEventSink::open(
                    &LogOutput::File(path.clone()),
                    |_| {},
                    |_| {},
                )
                .unwrap_or_else(|_| panic!("temporary log file"))
                .with_recent_logs(Arc::clone(&logs))
            }),
        });

        let clock = Arc::new(TestClock::default());
        let verifier = Arc::new(Verifier::default());
        let account = |name: &str, fill| Account {
            name: Name::parse(name).expect("name"),
            password_hash: PasswordHash::parse(&hash_text(fill)).expect("hash"),
        };
        let auth = Arc::new(AdminAuth::new(
            vec![account("alice", 'A'), account("bob", 'E')],
            PasswordHash::parse(&hash_text('I')).expect("dummy"),
            AdminPorts {
                verifier: verifier.clone(),
                tokens: Arc::new(crate::crypto::SystemTokenSource),
                clock: clock.clone(),
                events: sink.clone(),
            },
            admin_session::Policy::new(
                Duration::from_millis(options.idle_ms),
                Duration::from_millis(options.max_ms),
            ),
            login_limit::Policy::new(
                options.failures,
                options.failures,
                Duration::from_secs(900),
                Duration::from_secs(900),
            ),
        ));
        let relay = Arc::new(SpyRelay::default());
        let config = Arc::new(SpyConfig::default());
        let query = Arc::new(ManagementQueryService::new(
            relay.clone(),
            ConnectionBudget::new(),
            ConnectionBudget::new(),
            clock.clone(),
            settings.clone(),
        ));
        let terminate = Arc::new(ManagementTerminateService::new(
            relay.clone(),
            clock.clone(),
            sink.clone(),
        ));
        let metrics = Arc::new(crate::test_support::metrics_service(
            Arc::new(Metrics::new(clock.as_ref())),
            vnc_relay_application::ports::ProcessStats {
                cpu: None,
                memory_usage: None,
                memory_virtual: None,
                threads: None,
                open: vnc_relay_application::ports::OpenCount::NotSupported,
            },
        ));
        let lookup = Arc::new(IpLookup::new());
        let ip_info = Arc::new(IpInfoService::new(
            None,
            None,
            Arc::new(crate::ip_db::MmdbFileGateway),
            Arc::clone(&lookup),
            clock.clone(),
            sink.clone(),
        ));
        let sources = Arc::new(SourcesService::new(
            Arc::new(SourceStats::new(lookup, clock.clone())),
            ip_info,
            settings.clone(),
        ));
        let shared = Shared {
            secure: false,
            auth,
            password_checks: Arc::new(Semaphore::new(options.slots)),
            query,
            terminate,
            config: config.clone(),
            logs,
            metrics,
            sources,
            dashboard: DashboardHints::new(
                Duration::from_secs(2),
                Duration::from_secs(5),
                settings.clone(),
            ),
        };
        let idle = idle_handle(settings.clone()).await;
        Self {
            shared,
            clock,
            verifier,
            config,
            relay,
            settings,
            sink,
            log_file,
            idle,
        }
    }

    async fn call(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, String)],
        body: &str,
    ) -> Reply {
        self.call_from(1, method, path, headers, body).await
    }

    /// `source` is the last octet of the socket peer address.
    async fn call_from(
        &self,
        source: u8,
        method: &str,
        path: &str,
        headers: &[(&str, String)],
        body: &str,
    ) -> Reply {
        let mut request = Request::builder()
            .method(Method::from_bytes(method.as_bytes()).expect("method"))
            .uri(path);
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        let request = request.body(Body::from(body.to_owned())).expect("request");
        let peer = PeerAddr {
            ip: PeerIp::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, source))),
            idle: self.idle.clone(),
        };
        let response = answer(State(self.shared.clone()), ConnectInfo(peer), request).await;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("body");
        Reply {
            status,
            headers,
            body: String::from_utf8(bytes.to_vec()).expect("utf-8"),
        }
    }

    async fn login(&self, account: &str, password: &str, prior: Option<&Admin>) -> Reply {
        let mut headers = vec![("content-type", "application/json".to_owned())];
        headers.extend(prior.map(Admin::cookie));
        let body = json!({ "account": account, "password": password }).to_string();
        self.call("POST", "/api/v1/session", &headers, &body).await
    }

    async fn admin(&self, account: &str, prior: Option<&Admin>) -> Admin {
        let password = if account == "alice" { PASS_A } else { PASS_B };
        admin_of(&self.login(account, password, prior).await)
    }

    async fn view(&self, admin: &Admin) -> Reply {
        let headers = [admin.cookie(), ("x-relay-poll", "1".to_owned())];
        self.call("GET", "/api/v1/session", &headers, "").await
    }

    /// The idle deadline as the session table holds it, without extending it.
    fn idle_deadline_ms(&self, admin: &Admin) -> Option<u64> {
        let authorized = self.shared.auth.authorize(Some(&admin.token)).ok()?;
        let since = authorized
            .session()
            .idle_expires_at
            .duration_since(UNIX_EPOCH + Duration::from_secs(1_700_000_000))
            .expect("after the clock origin");
        Some(u64::try_from(since.as_millis()).expect("small"))
    }

    /// Serves these services through the production listener on loopback.
    async fn serve(&self) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("address");
        let s = &self.shared;
        let listener = ManagementListener::new(
            listener,
            None,
            ConnectionBudget::new(),
            self.settings.clone(),
            s.dashboard.clone(),
            ManagementServices {
                auth: s.auth.clone(),
                query: s.query.clone(),
                terminate: s.terminate.clone(),
                config: s.config.clone(),
                logs: s.logs.clone(),
                metrics: s.metrics.clone(),
                sources: s.sources.clone(),
            },
        );
        (addr, tokio::spawn(listener.run(self.sink.clone())))
    }
}

/// The timer handle of one accepted loopback connection.
async fn idle_handle(settings: Arc<Fixed>) -> IdleTimerHandle {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("address");
    let admitting = AdmittingListener::new(
        listener,
        ConnectionBudget::new(),
        settings,
        Arc::new(Sink::default()),
        LISTENER,
    );
    let mut listener = DeadlineListener::new(admitting);
    let (client, (io, _)) = tokio::join!(
        TcpStream::connect(addr),
        axum::serve::Listener::accept(&mut listener)
    );
    drop(client.expect("connect"));
    io.idle_control()
}

fn admin_of(reply: &Reply) -> Admin {
    assert_eq!(reply.status, 200, "{}", reply.body);
    let cookie = reply.set_cookie().expect("Set-Cookie");
    let token = cookie
        .strip_prefix("relay_admin_session=")
        .and_then(|rest| rest.split(';').next())
        .expect("session cookie")
        .to_owned();
    let csrf = reply.json()["csrf_token"]
        .as_str()
        .expect("csrf")
        .to_owned();
    Admin { token, csrf }
}

#[tokio::test]
async fn fv_auth_no_valid_session_reaches_no_route() {
    let env = Env::new(Options {
        idle_ms: 100,
        ..Options::default()
    })
    .await;
    let elsewhere = Env::new(Options::default()).await;
    let foreign = elsewhere.admin("alice", None).await;
    let expired = env.admin("alice", None).await;
    env.clock.set(50);
    let live = env.admin("alice", None).await;
    let gone = env.admin("bob", None).await;
    assert_eq!(
        env.call("DELETE", "/api/v1/session", &gone.headers(), "")
            .await
            .status,
        204
    );
    env.clock.set(100);

    let named = |value: &str| Some(format!("relay_admin_session={value}"));
    let cookies: Vec<Option<String>> = vec![
        None,
        named(""),
        named("garbage"),
        named(&"0".repeat(64)),
        named(&live.token.to_uppercase()),
        named(&live.token[1..]),
        named(&format!("{}0", live.token)),
        named(&live.csrf),
        named(&gone.token),
        named(&expired.token),
        named(&foreign.token),
        Some(format!("other={}", live.token)),
        Some(format!("relay_admin_session_x={}", live.token)),
    ];
    let paths = [
        "/api/v1/session",
        "/api/v1/summary",
        "/api/v1/waiting",
        "/api/v1/sessions",
        DETAIL_PATH,
        TERMINATE_PATH,
        "/api/v1/closed-sessions",
        "/api/v1/logs",
        "/api/v1/logs?limit=bad",
        "/api/v1/metrics",
        "/api/v1/sources",
        "/api/v1/sources?window=1h",
        "/api/v1/config",
        "/api/v1/nothing-here",
        "/api/v1/",
    ];
    let lists = [
        "/api/v1/waiting",
        "/api/v1/sessions",
        "/api/v1/closed-sessions",
        "/api/v1/logs",
        "/api/v1/metrics",
        "/api/v1/sources",
    ];
    let mut rng = Rng::new(92);
    let rounds = if crate::fv::extended() { 8 } else { 1 };
    for _ in 0..rounds {
        for cookie in &cookies {
            for path in paths {
                for method in ["GET", "HEAD", "POST", "PATCH", "DELETE", "PUT", "OPTIONS"] {
                    if method == "POST" && path == "/api/v1/session" {
                        continue;
                    }
                    let mut headers = Vec::new();
                    headers.extend(cookie.clone().map(|value| ("cookie", value)));
                    if rng.below(2) == 0 {
                        headers.push(("x-csrf-token", live.csrf.clone()));
                    }
                    if rng.below(3) == 0 {
                        headers.push(("x-relay-poll", "1".to_owned()));
                    }
                    let body = if method == "PATCH" {
                        headers.push(("content-type", "application/json".to_owned()));
                        PATCH_BODY
                    } else {
                        ""
                    };
                    let context = format!("{method} {path} {cookie:?}");
                    let reply = env.call(method, path, &headers, body).await;
                    reply.assert_error(401, "unauthenticated", &context);
                    let carried = cookie
                        .as_ref()
                        .is_some_and(|value| value.starts_with("relay_admin_session="));
                    assert_eq!(
                        reply.set_cookie().is_some_and(|v| v.contains("Max-Age=0")),
                        carried,
                        "{context}"
                    );
                    crate::fv::hit("092");
                    if method == "GET" && lists.contains(&path) {
                        crate::fv::hit("092/B1");
                    }
                    if path == "/api/v1/config" && (method == "GET" || method == "PATCH") {
                        crate::fv::hit("243");
                        if cookie.is_none() {
                            crate::fv::hit("243/B1");
                        }
                    }
                }
            }
        }
    }
    assert_eq!(env.config.gets.load(Ordering::SeqCst), 0);
    assert_eq!(env.config.patches.load(Ordering::SeqCst), 0);
    assert_eq!(env.relay.calls.load(Ordering::SeqCst), 0);

    // The same requests with the live session do reach their routes.
    for path in lists {
        assert_eq!(
            env.call("GET", path, &[live.cookie()], "").await.status,
            200
        );
    }
    assert_eq!(
        env.call("GET", "/api/v1/config", &[live.cookie()], "")
            .await
            .status,
        200
    );
    let mut headers = live.headers();
    headers.push(("content-type", "application/json".to_owned()));
    assert_eq!(
        env.call("PATCH", "/api/v1/config", &headers, PATCH_BODY)
            .await
            .status,
        200
    );
    assert_eq!(env.config.gets.load(Ordering::SeqCst), 1);
    assert_eq!(env.config.patches.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn fv_auth_wrong_csrf_changes_nothing() {
    let env = Env::new(Options::default()).await;
    let admin = env.admin("alice", None).await;
    let other = env.admin("alice", None).await;
    let csrf = admin.csrf.clone();
    let variants: Vec<Vec<String>> = vec![
        vec![],
        vec![other.csrf.clone()],
        vec![String::new()],
        vec!["0".repeat(64)],
        vec![admin.token.clone()],
        vec![csrf.to_uppercase()],
        vec![csrf[..63].to_owned()],
        vec![format!("{csrf}0")],
        vec![csrf.clone(), csrf.clone()],
        vec![csrf.clone(), "x".to_owned()],
        vec!["x".to_owned(), csrf.clone()],
    ];
    let targets = [
        ("DELETE", "/api/v1/session"),
        ("POST", TERMINATE_PATH),
        ("PATCH", "/api/v1/config"),
        ("POST", "/api/v1/config"),
        ("DELETE", "/api/v1/config"),
        ("POST", "/api/v1/logs"),
        ("PATCH", DETAIL_PATH),
        ("DELETE", "/api/v1/nothing-here"),
    ];
    let mut rng = Rng::new(93);
    let rounds = if crate::fv::extended() { 40 } else { 4 };
    for _ in 0..rounds {
        for (index, variant) in variants.iter().enumerate() {
            for (method, path) in targets {
                let mut headers = vec![admin.cookie()];
                headers.extend(variant.iter().map(|value| ("x-csrf-token", value.clone())));
                if rng.below(4) == 0 {
                    headers.push(("x-relay-poll", "1".to_owned()));
                }
                let body = if method == "PATCH" {
                    headers.push(("content-type", "application/json".to_owned()));
                    PATCH_BODY
                } else {
                    ""
                };
                let context = format!("{method} {path} variant {index}");
                let reply = env.call(method, path, &headers, body).await;
                reply.assert_error(403, "csrf_invalid", &context);
                assert_eq!(env.config.patches.load(Ordering::SeqCst), 0, "{context}");
                assert_eq!(env.relay.calls.load(Ordering::SeqCst), 0, "{context}");
                assert_eq!(env.view(&admin).await.status, 200, "{context}");
                assert_eq!(env.view(&other).await.status, 200, "{context}");
                if path == "/api/v1/session" || path == TERMINATE_PATH {
                    crate::fv::hit("093");
                    if index < 2 {
                        crate::fv::hit("093/B1");
                    }
                }
                if method == "PATCH" && path == "/api/v1/config" {
                    crate::fv::hit("244");
                    if variant.is_empty() {
                        crate::fv::hit("244/B1");
                    }
                }
            }
        }
    }
    let mut headers = admin.headers();
    headers.push(("content-type", "application/json".to_owned()));
    assert_eq!(
        env.call("PATCH", "/api/v1/config", &headers, PATCH_BODY)
            .await
            .status,
        200
    );
    assert_eq!(env.config.patches.load(Ordering::SeqCst), 1);
    assert_eq!(
        env.call("POST", TERMINATE_PATH, &admin.headers(), "")
            .await
            .status,
        404
    );
    assert_eq!(env.relay.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        env.call("DELETE", "/api/v1/session", &admin.headers(), "")
            .await
            .status,
        204
    );
    assert_eq!(env.view(&admin).await.status, 401);
}

#[tokio::test]
async fn fv_auth_only_user_requests_extend_the_idle_deadline() {
    const IDLE: u64 = 10_000;
    let routes = [
        "/api/v1/session",
        "/api/v1/summary",
        "/api/v1/waiting",
        "/api/v1/sessions",
        "/api/v1/closed-sessions",
        "/api/v1/logs",
        "/api/v1/metrics",
        "/api/v1/sources",
        "/api/v1/config",
    ];
    // Requests that are refused after authentication.
    let refused = [
        "/api/v1/logs?limit=0",
        "/api/v1/metrics?history_window=2h",
        "/api/v1/sources?window=7d",
        DETAIL_PATH,
        "/api/v1/nothing-here",
    ];
    let cases = if crate::fv::extended() { 300 } else { 30 };
    for seed in 1..=cases {
        let mut rng = Rng::new(seed);
        let max = IDLE + rng.below(30_000);
        let env = Env::new(Options {
            idle_ms: IDLE,
            max_ms: max,
            ..Options::default()
        })
        .await;
        let admin = env.admin("alice", None).await;
        let mut now = 0;
        let mut deadline = IDLE;
        for step in 0..30 {
            let context = format!("seed {seed} step {step} Sa={max}");
            now += match rng.below(6) {
                0 => deadline - now - 1,
                _ => rng.below(deadline - now),
            };
            env.clock.set(now);
            let poll = rng.below(2) == 0;
            let accepted = rng.below(5) != 0;
            let path = if accepted {
                *rng.pick(&routes)
            } else {
                *rng.pick(&refused)
            };
            let mut headers = vec![admin.cookie()];
            if poll {
                headers.push(("x-relay-poll", "1".to_owned()));
            }
            let reply = env.call("GET", path, &headers, "").await;
            assert_eq!(
                reply.status < 300,
                accepted,
                "{context} {path}: {}",
                reply.body
            );
            if accepted && !poll {
                deadline = (now + IDLE).min(max);
            }
            assert_eq!(
                env.idle_deadline_ms(&admin),
                Some(deadline),
                "{context} {path} poll={poll}"
            );
            if accepted {
                crate::fv::hit("089");
            }
            if deadline - now <= 1 {
                break;
            }
        }
    }
}

/// Only automatic log, metric and source polls until Si.
#[tokio::test]
async fn fv_auth_polls_alone_expire_at_idle_deadline() {
    const IDLE: u64 = 10_000;
    let routes = ["/api/v1/logs", "/api/v1/metrics", "/api/v1/sources"];
    let cases = if crate::fv::extended() { 120 } else { 12 };
    for seed in 1..=cases {
        let mut rng = Rng::new(seed);
        let env = Env::new(Options {
            idle_ms: IDLE,
            ..Options::default()
        })
        .await;
        let admin = env.admin("alice", None).await;
        let headers = [admin.cookie(), ("x-relay-poll", "1".to_owned())];
        let mut now = 0;
        while now < IDLE - 1 {
            now = (now + 1 + rng.below(3000)).min(IDLE - 1);
            env.clock.set(now);
            let path = *rng.pick(&routes);
            let reply = env.call("GET", path, &headers, "").await;
            assert_eq!(reply.status, 200, "seed {seed} at {now}: {}", reply.body);
        }
        env.clock.set(IDLE);
        let path = *rng.pick(&routes);
        let reply = env.call("GET", path, &headers, "").await;
        reply.assert_error(401, "unauthenticated", &format!("seed {seed} {path}"));
        crate::fv::hit("089 089/B1");
    }
}

#[tokio::test]
async fn fv_auth_refused_logins_look_alike_and_keep_the_prior_session() {
    let env = Env::new(Options {
        failures: 100_000,
        ..Options::default()
    })
    .await;
    let prior = env.admin("alice", None).await;
    let unknown = [
        "nobody",
        "alice1",
        "alic",
        "a.b_c-d",
        "root",
        "z",
        "0123456789012345678901234567890a",
    ];
    let wrong = [
        ("alice", "wrong".to_owned()),
        ("alice", PASS_A[..PASS_A.len() - 1].to_owned()),
        ("alice", format!("{PASS_A} ")),
        ("alice", PASS_A.to_uppercase()),
        ("alice", PASS_B.to_owned()),
        ("bob", PASS_A.to_owned()),
    ];
    let shape = |reply: &Reply| {
        let mut headers: Vec<(String, String)> = reply
            .headers
            .iter()
            .map(|(name, value)| (name.to_string(), format!("{value:?}")))
            .collect();
        headers.sort();
        (reply.status, headers, reply.body.clone())
    };
    for name in unknown {
        for (known, password) in &wrong {
            for with_cookie in [false, true] {
                let cookie = with_cookie.then_some(&prior);
                let context = format!("{name}/{known} cookie={with_cookie}");
                let ghost = env.login(name, password, cookie).await;
                let real = env.login(known, password, cookie).await;
                ghost.assert_error(401, "login_failed", &context);
                assert_eq!(shape(&ghost), shape(&real), "{context}");
                assert!(
                    real.set_cookie().is_none_or(|v| v.contains("Max-Age=0")),
                    "{context}"
                );
                assert_eq!(env.view(&prior).await.status, 200, "{context}");
                crate::fv::hit("086");
                if with_cookie {
                    crate::fv::hit("086/B1");
                }
            }
        }
    }
}

#[tokio::test]
async fn fv_auth_right_password_during_lock_issues_nothing() {
    for failures in 1..=4_u32 {
        for with_cookie in [false, true] {
            let env = Env::new(Options {
                failures,
                ..Options::default()
            })
            .await;
            let prior = env.admin("alice", None).await;
            let mut refusal = None;
            for _ in 0..=failures {
                let reply = env.login("alice", "wrong", None).await;
                reply.assert_error(401, "login_failed", "failure");
                refusal = Some(reply.body);
            }
            let cookie = with_cookie.then_some(&prior);
            let reply = env.login("alice", PASS_A, cookie).await;
            reply.assert_error(401, "login_failed", "locked");
            assert_eq!(Some(reply.body.clone()), refusal);
            assert!(reply.set_cookie().is_none_or(|v| v.contains("Max-Age=0")));
            assert_eq!(env.view(&prior).await.status, 200);
            crate::fv::hit("084 084/B1");
            env.clock.set(900_000);
            // The lock is over, so only the lock refused the same credentials.
            assert_eq!(env.login("alice", PASS_A, None).await.status, 200);
        }
    }
}

/// The source limit counts the socket peer; forwarding headers change nothing.
#[tokio::test]
async fn fv_auth_source_limit_follows_the_socket_peer() {
    let cases = if crate::fv::extended() { 120 } else { 12 };
    for seed in 1..=cases {
        let mut rng = Rng::new(seed);
        let failures = 1 + rng.below(4) as u32;
        let source = 1 + rng.below(100) as u8;
        let other = source + 100;
        let env = Env::new(Options {
            failures,
            ..Options::default()
        })
        .await;
        let forwarded = |rng: &mut Rng, account: &str, last: u64| {
            let header = *rng.pick(&["x-forwarded-for", "forwarded", "x-real-ip"]);
            let value = if header == "forwarded" {
                format!("for=192.0.2.{last}")
            } else {
                format!("192.0.2.{last}")
            };
            let password = if account == "alice" { PASS_A } else { "wrong" };
            (
                [
                    ("content-type", "application/json".to_owned()),
                    (header, value),
                ],
                json!({ "account": account, "password": password }).to_string(),
            )
        };
        // A new name each time, so that only the source key can reach the limit.
        for attempt in 0..=failures {
            let spoofed = 101 + rng.below(100);
            let (headers, body) = forwarded(&mut rng, &format!("ghost{attempt}"), spoofed);
            env.call_from(source, "POST", "/api/v1/session", &headers, &body)
                .await
                .assert_error(401, "login_failed", &format!("seed {seed}"));
        }
        let (headers, body) = forwarded(&mut rng, "alice", u64::from(other));
        env.call_from(source, "POST", "/api/v1/session", &headers, &body)
            .await
            .assert_error(401, "login_failed", &format!("seed {seed} locked source"));
        let (headers, body) = forwarded(&mut rng, "alice", u64::from(source));
        let reply = env
            .call_from(other, "POST", "/api/v1/session", &headers, &body)
            .await;
        assert_eq!(reply.status, 200, "seed {seed}: {}", reply.body);
        crate::fv::hit("085 085/B1");
    }
}

#[tokio::test]
async fn fv_auth_relogin_and_logout_end_only_the_submitted_session() {
    let cases = if crate::fv::extended() { 150 } else { 15 };
    for seed in 1..=cases {
        let mut rng = Rng::new(seed);
        let env = Env::new(Options::default()).await;
        let mut sessions: Vec<(Admin, bool)> = vec![(env.admin("alice", None).await, true)];
        for step in 0..16 {
            let context = format!("seed {seed} step {step}");
            let index = rng.below(sessions.len() as u64) as usize;
            let (chosen, was_live) = sessions[index].clone();
            match rng.below(3) {
                0 => {
                    let who = *rng.pick(&["alice", "bob"]);
                    let next = env.admin(who, Some(&chosen)).await;
                    assert_ne!(next.token, chosen.token, "{context}");
                    sessions[index].1 = false;
                    sessions.push((next, true));
                    if was_live {
                        crate::fv::hit("087");
                    }
                }
                1 => {
                    let who = *rng.pick(&["alice", "bob"]);
                    let next = env.admin(who, None).await;
                    sessions.push((next, true));
                }
                _ => {
                    let reply = env
                        .call("DELETE", "/api/v1/session", &chosen.headers(), "")
                        .await;
                    if was_live {
                        assert_eq!(reply.status, 204, "{context}");
                        assert!(
                            reply.set_cookie().is_some_and(|v| v.contains("Max-Age=0")),
                            "{context}"
                        );
                        sessions[index].1 = false;
                    } else {
                        reply.assert_error(401, "unauthenticated", &context);
                    }
                }
            }
            for (admin, live) in &sessions {
                let status = env.view(admin).await.status;
                assert_eq!(status, if *live { 200 } else { 401 }, "{context}");
                if !live {
                    let again = env.call("POST", TERMINATE_PATH, &admin.headers(), "").await;
                    again.assert_error(401, "unauthenticated", &context);
                    crate::fv::hit("090");
                }
            }
        }
        assert_eq!(env.relay.calls.load(Ordering::SeqCst), 0, "seed {seed}");
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Meanwhile {
    Nothing,
    LogoutOther,
    Logout,
    Relogin,
    IdleBefore,
    IdleExact,
    AbsoluteBefore,
    AbsoluteExact,
}

/// Terminate over a real connection: the request is authorized, then waits for the end
/// of its chunked body while something else happens to its session.
#[tokio::test]
async fn fv_auth_session_is_rechecked_after_the_body_wait() {
    use Meanwhile::*;
    let rounds = if crate::fv::extended() { 10 } else { 1 };
    for round in 0..rounds {
        for meanwhile in [
            Nothing,
            LogoutOther,
            Logout,
            Relogin,
            IdleBefore,
            IdleExact,
            AbsoluteBefore,
            AbsoluteExact,
        ] {
            let context = format!("round {round} {meanwhile:?}");
            let idle = 10_000 + round * 137;
            let max = idle * 5 / 2;
            let env = Env::new(Options {
                idle_ms: idle,
                max_ms: max,
                ..Options::default()
            })
            .await;
            let admin = env.admin("alice", None).await;
            let other = env.admin("bob", None).await;
            // Keep the session busy so that only Sa can end it near `max`.
            if matches!(meanwhile, AbsoluteBefore | AbsoluteExact) {
                for now in [idle - 1, 2 * idle - 2] {
                    env.clock.set(now);
                    let reply = env
                        .call("GET", "/api/v1/session", &[admin.cookie()], "")
                        .await;
                    assert_eq!(reply.status, 200, "{context}");
                }
            }
            let (addr, server) = env.serve().await;
            let mut stream = TcpStream::connect(addr).await.expect("connect");
            let head = format!(
                "POST {TERMINATE_PATH} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nCookie: relay_admin_session={}\r\nX-CSRF-Token: {}\r\nTransfer-Encoding: chunked\r\n\r\n",
                admin.token, admin.csrf
            );
            let reads = env.clock.reads.load(Ordering::SeqCst);
            stream.write_all(head.as_bytes()).await.expect("head");
            tokio::time::timeout(Duration::from_secs(5), async {
                while env.clock.reads.load(Ordering::SeqCst) == reads {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await
            .expect("the request is authorized");
            assert_eq!(env.relay.calls.load(Ordering::SeqCst), 0, "{context}");

            match meanwhile {
                Nothing => {}
                LogoutOther => {
                    let reply = env
                        .call("DELETE", "/api/v1/session", &other.headers(), "")
                        .await;
                    assert_eq!(reply.status, 204, "{context}");
                }
                Logout => {
                    let reply = env
                        .call("DELETE", "/api/v1/session", &admin.headers(), "")
                        .await;
                    assert_eq!(reply.status, 204, "{context}");
                }
                Relogin => {
                    env.admin("alice", Some(&admin)).await;
                }
                IdleBefore => env.clock.set(idle - 1),
                IdleExact => env.clock.set(idle),
                AbsoluteBefore => env.clock.set(max - 1),
                AbsoluteExact => env.clock.set(max),
            }
            stream.write_all(b"0\r\n\r\n").await.expect("end of body");
            let mut raw = String::new();
            tokio::time::timeout(Duration::from_secs(5), stream.read_to_string(&mut raw))
                .await
                .expect("response in time")
                .expect("response");
            server.abort();

            let runs = matches!(
                meanwhile,
                Nothing | LogoutOther | IdleBefore | AbsoluteBefore
            );
            let (status, code) = if runs {
                ("HTTP/1.1 404", "\"not_found\"")
            } else {
                ("HTTP/1.1 401", "\"unauthenticated\"")
            };
            assert!(raw.starts_with(status), "{context}: {raw}");
            assert!(raw.contains(code), "{context}: {raw}");
            assert_eq!(
                env.relay.calls.load(Ordering::SeqCst),
                usize::from(runs),
                "{context}"
            );
            crate::fv::hit("102");
            match meanwhile {
                Logout => crate::fv::hit("090 090/B1"),
                Relogin => crate::fv::hit("087 087/B1"),
                IdleExact | AbsoluteExact => crate::fv::hit("102/B1"),
                _ => {}
            }
        }
    }
}

/// Real connections go away while their password checks run; the checks keep the slots.
#[tokio::test]
async fn fv_auth_lost_connections_keep_their_slots() {
    let env = Env::new(Options {
        failures: 100_000,
        ..Options::default()
    })
    .await;
    // The listener takes one slot per processor.
    let slots = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let (addr, server) = env.serve().await;
    env.verifier.hold.store(true, Ordering::SeqCst);
    let body = json!({ "account": "alice", "password": "wrong" }).to_string();
    let request = format!(
        "POST /api/v1/session HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let open = async || {
        let mut stream = TcpStream::connect(addr).await.expect("connect");
        stream.write_all(request.as_bytes()).await.expect("request");
        stream
    };
    let started = async |count: usize| {
        tokio::time::timeout(Duration::from_secs(10), async {
            while env.verifier.started.load(Ordering::SeqCst) < count {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .expect("password checks start");
    };
    let mut clients = Vec::new();
    for _ in 0..slots {
        clients.push(open().await);
    }
    started(slots).await;
    drop(clients);
    let late = open().await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(env.verifier.started.load(Ordering::SeqCst), slots);
    env.verifier.release(1);
    started(slots + 1).await;
    crate::fv::hit("082 082/B1");
    drop(late);
    server.abort();
}

#[tokio::test]
async fn fv_auth_answers_carry_no_secrets() {
    let env = Env::with_log(
        Options {
            failures: 3,
            ..Options::default()
        },
        true,
    )
    .await;
    let admin = env.admin("alice", None).await;
    let other = env.admin("bob", None).await;
    let secrets = [
        PASS_A.to_owned(),
        PASS_B.to_owned(),
        "fv-SECRET".to_owned(),
        "$argon2".to_owned(),
        hash_text('A'),
        admin.token.clone(),
        other.token.clone(),
        admin.csrf.clone(),
        other.csrf.clone(),
    ];
    let clean = |reply: &Reply, context: &str| {
        let headers = format!("{:?}", reply.headers);
        for secret in &secrets {
            assert!(!reply.body.contains(secret), "{context}: {}", reply.body);
            assert!(!headers.contains(secret), "{context}: {headers}");
        }
        crate::fv::hit("366");
    };
    let typed = "fv-SECRET-typed-password";
    let json_type = || ("content-type", "application/json".to_owned());
    for (name, body) in [
        ("not json", format!("{typed}")),
        ("array", format!("[\"{typed}\"]")),
        ("no account", format!("{{\"password\":\"{typed}\"}}")),
        (
            "number",
            format!("{{\"account\":1,\"password\":\"{typed}\"}}"),
        ),
        (
            "bad name",
            format!("{{\"account\":\"{typed}\",\"password\":\"{typed}\"}}"),
        ),
        ("too large", format!("{typed}{}", " ".repeat(16_385))),
    ] {
        let reply = env
            .call("POST", "/api/v1/session", &[json_type()], &body)
            .await;
        reply.assert_error(400, "invalid_request", name);
        clean(&reply, name);
    }
    let reply = env
        .call(
            "POST",
            "/api/v1/session",
            &[("content-type", "text/plain".to_owned())],
            typed,
        )
        .await;
    reply.assert_error(415, "invalid_request", "media type");
    clean(&reply, "media type");

    env.verifier.fail.store(true, Ordering::SeqCst);
    let reply = env.login("alice", typed, None).await;
    reply.assert_error(500, "internal", "verifier failure");
    clean(&reply, "verifier failure");
    env.verifier.fail.store(false, Ordering::SeqCst);

    for attempt in 0..8 {
        let name = if attempt % 2 == 0 { "nobody" } else { "alice" };
        let reply = env.login(name, typed, None).await;
        reply.assert_error(401, "login_failed", name);
        clean(&reply, name);
    }

    for path in [
        "/api/v1/summary",
        "/api/v1/waiting",
        "/api/v1/sessions",
        DETAIL_PATH,
        "/api/v1/closed-sessions",
        "/api/v1/logs",
        "/api/v1/metrics",
        "/api/v1/sources",
        "/api/v1/config",
        "/api/v1/nothing-here",
    ] {
        let reply = env.call("GET", path, &[admin.cookie()], "").await;
        assert!(reply.status == 200 || reply.status == 404, "{path}");
        if path == "/api/v1/logs" {
            assert!(reply.body.contains("admin_login_failed"), "{}", reply.body);
        }
        clean(&reply, path);
        let reply = env.call("GET", path, &[], "").await;
        clean(&reply, path);
    }
    let reply = env
        .call(
            "POST",
            TERMINATE_PATH,
            &[
                admin.cookie(),
                ("x-csrf-token", "fv-SECRET-csrf".to_owned()),
            ],
            "",
        )
        .await;
    reply.assert_error(403, "csrf_invalid", "csrf");
    clean(&reply, "csrf");

    for outcome in 1..=2 {
        for initiated in [true, false] {
            env.relay.outcome.store(outcome, Ordering::SeqCst);
            env.relay.initiated.store(initiated, Ordering::SeqCst);
            let context = format!("outcome {outcome} initiated {initiated}");
            let reply = env.call("POST", TERMINATE_PATH, &admin.headers(), "").await;
            reply.assert_error(500, "terminate_failed", &context);
            clean(&reply, &context);
        }
    }
    let reply = env
        .call(
            "POST",
            TERMINATE_PATH,
            &admin.headers(),
            "fv-SECRET-terminate-body",
        )
        .await;
    reply.assert_error(400, "invalid_request", "terminate body");
    clean(&reply, "terminate body");
}

#[tokio::test]
async fn fv_auth_sources_window_and_method() {
    // Encoded text and what it decodes to; `None` is a broken encoding.
    let keys: [(&str, Option<&str>); 7] = [
        ("window", Some("window")),
        ("w%69ndow", Some("window")),
        ("%77%69%6E%64%6f%77", Some("window")),
        ("Window", Some("Window")),
        ("windows", Some("windows")),
        ("other", Some("other")),
        ("w%ZZ", None),
    ];
    let values: [(Option<&str>, Option<&str>); 19] = [
        (Some("1h"), Some("1h")),
        (Some("24h"), Some("24h")),
        (Some("%31h"), Some("1h")),
        (Some("24%68"), Some("24h")),
        (Some("%32%34%68"), Some("24h")),
        (Some("1H"), Some("1H")),
        (Some("24H"), Some("24H")),
        (Some("7d"), Some("7d")),
        (Some(""), Some("")),
        (None, Some("")),
        (Some("1h%20"), Some("1h ")),
        (Some("+1h"), Some(" 1h")),
        (Some("01h"), Some("01h")),
        (Some("60m"), Some("60m")),
        (Some("1h=1h"), Some("1h=1h")),
        (Some("%"), None),
        (Some("%2"), None),
        (Some("%G1"), None),
        (Some("%FF"), None),
    ];
    let env = Env::new(Options::default()).await;
    let admin = env.admin("alice", None).await;
    let cases = if crate::fv::extended() { 20_000 } else { 2000 };
    for seed in 0..cases {
        let mut rng = Rng::new(seed + 1);
        let count = rng.below(4);
        let mut parts = Vec::new();
        let mut broken = false;
        let mut windows = Vec::new();
        for _ in 0..count {
            // Half of the pairs name the window with a plain key and a common value.
            let (key, decoded_key) = if rng.below(2) == 0 {
                keys[0]
            } else {
                *rng.pick(&keys)
            };
            let (value, decoded_value) = if rng.below(2) == 0 {
                values[rng.below(2) as usize]
            } else {
                *rng.pick(&values)
            };
            parts.push(match value {
                Some(value) => format!("{key}={value}"),
                None => key.to_owned(),
            });
            match (decoded_key, decoded_value) {
                (Some("window"), Some(value)) => windows.push(value),
                (Some(_), Some(_)) => {}
                _ => broken = true,
            }
            if rng.below(6) == 0 {
                parts.push(String::new());
            }
        }
        let path = if parts.is_empty() {
            "/api/v1/sources".to_owned()
        } else {
            format!("/api/v1/sources?{}", parts.join("&"))
        };
        let expected = match (broken, windows.as_slice()) {
            (false, []) => Some("1h"),
            (false, [one @ ("1h" | "24h")]) => Some(*one),
            _ => None,
        };
        let reply = env.call("GET", &path, &[admin.cookie()], "").await;
        match expected {
            Some(window) => {
                assert_eq!(reply.status, 200, "seed {seed} {path}: {}", reply.body);
                let body = reply.json();
                assert_eq!(body["window"], window, "seed {seed} {path}");
                assert_eq!(body["as_of"], "2023-11-14T22:13:20.000Z");
                let start = if window == "1h" {
                    "2023-11-14T21:13:20.000Z"
                } else {
                    "2023-11-13T22:13:20.000Z"
                };
                assert_eq!(body["window_start"], start, "seed {seed} {path}");
            }
            None => reply.assert_error(400, "invalid_request", &format!("seed {seed} {path}")),
        }
        crate::fv::hit("369");

        let method = *rng.pick(&["HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "FOO"]);
        let reply = env.call(method, &path, &admin.headers(), "").await;
        reply.assert_error(405, "invalid_request", &format!("{method} {path}"));
        assert_eq!(reply.headers["allow"], "GET", "{method} {path}");
        crate::fv::hit("369");
    }
}
