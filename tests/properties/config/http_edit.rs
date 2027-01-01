// attach: crates/adapters/tests/management.rs
//! Generated configuration queries and disconnects over the real management
//! listener, edit service and file store (FV-241, FV-242, FV-258).

use super::*;

use std::sync::atomic::{AtomicU8, AtomicUsize};

struct Sequence(u64);

impl Sequence {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vnc-relay-fv-config-http-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap_or_else(|error| panic!("scratch: {error}"));
        Self(dir)
    }
    fn file(&self) -> PathBuf {
        self.0.join("relay.toml")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn expected_revision(bytes: &[u8]) -> String {
    let hash = ::aws_lc_rs::digest::digest(&::aws_lc_rs::digest::SHA256, bytes);
    let hex: String = hash
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("sha256:{hex}")
}

fn real_service(
    scratch: &Scratch,
    files: Arc<dyn ConfigFileStore>,
    events: Arc<SpyEventSink>,
    clock: Arc<dyn Clock>,
) -> (Arc<ConfigEditService<()>>, SharedReload<()>) {
    std::fs::write(scratch.file(), CONFIG_TEXT).unwrap_or_else(|error| panic!("config: {error}"));
    let candidate = config_file::parse_candidate(CONFIG_TEXT.as_bytes(), &scratch.0)
        .unwrap_or_else(|error| panic!("config fixture: {error:?}"));
    let cell = Arc::new(snapshot::Cell::new(ReloadSnapshot::new(
        candidate.clone(),
        None,
        None,
    )));
    let tls = Arc::new(FakeReloadTlsStore::default());
    let reload = Arc::new(Mutex::new(ReloadService::new(
        candidate,
        cell,
        tls.clone(),
        tls,
        Arc::new(vnc_relay_adapters::ticket::TicketJwksStore),
        events.clone(),
    )));
    let service = Arc::new(ConfigEditService::new(
        reload.clone(),
        files,
        Arc::new(TomlConfigDocumentGateway),
        scratch.file(),
        scratch.0.clone(),
        clock,
        events,
    ));
    (service, reload)
}

/// Fails the whole query task, or returns its internal error, on demand.
struct SwitchService {
    real: Arc<ConfigEditService<()>>,
    mode: AtomicU8,
}

impl ConfigService for SwitchService {
    fn get(&self) -> Result<ConfigView, ConfigGetError> {
        match self.mode.load(Ordering::SeqCst) {
            1 => Err(ConfigGetError::Internal),
            2 => panic!("generated configuration query task failure"),
            _ => self.real.get(),
        }
    }
    fn patch(
        &self,
        actor: ConfigActor,
        request: ConfigPatch,
    ) -> Result<ConfigEditOutcome, ConfigEditError> {
        self.real.patch(actor, request)
    }
}

/// spec: management.md:MGT-042 partial
#[tokio::test]
async fn fv_cfg_http_query_failures_are_not_views() {
    let scratch = Scratch::new();
    let events = Arc::new(SpyEventSink::default());
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let (real, reload) = real_service(
        &scratch,
        Arc::new(FsConfigFileStore),
        events.clone(),
        clock.clone(),
    );
    let service = Arc::new(SwitchService {
        real,
        mode: AtomicU8::new(0),
    });
    let running = start_config_services(service.clone(), events.clone(), clock).await;
    let (cookie, _) = config_login(&running).await;
    let first = plain_exchange(running.addr, &get("/api/v1/config", &[&cookie])).await;
    assert_eq!(first.status, 200);
    let baseline = config_json(&first)["items"].clone();
    let path = scratch.file();
    let mut sequence = Sequence(0x0242_0242_0242);
    let cases = if crate::fv::extended() { 220 } else { 44 };
    for case in 0..cases {
        // The first pass covers every kind; later passes follow the sequence.
        let kind = if case < 11 { case } else { sequence.below(11) };
        let poll = sequence.below(2) == 0;
        if path.is_dir() {
            std::fs::remove_dir(&path).unwrap_or_else(|error| panic!("reset: {error}"));
        }
        let mut bytes = CONFIG_TEXT.as_bytes().to_vec();
        let secs = 11 + sequence.below(100);
        match kind {
            1 => {
                bytes.extend_from_slice(format!("\n[timeouts]\nconnect_secs = {secs}\n").as_bytes())
            }
            2 => {
                bytes = CONFIG_TEXT
                    .replace("127.0.0.1:8081", "127.0.0.1:8082")
                    .into_bytes();
            }
            3 => bytes.extend_from_slice(b"\n[timeouts]\nconnect_secs = 0\n"),
            4 => bytes.extend_from_slice(b"\n[timeouts\n"),
            5 => bytes.push(0xff),
            _ => {}
        }
        std::fs::write(&path, &bytes).unwrap_or_else(|error| panic!("state: {error}"));
        if kind == 6 || kind == 7 {
            std::fs::remove_file(&path).unwrap_or_else(|error| panic!("missing: {error}"));
        }
        if kind == 7 {
            std::fs::create_dir(&path).unwrap_or_else(|error| panic!("directory: {error}"));
        }
        service.mode.store(
            match kind {
                8 => 1,
                9 => 2,
                _ => 0,
            },
            Ordering::SeqCst,
        );
        if kind == 10 {
            let poisoned = reload.clone();
            let panicked = std::thread::spawn(move || {
                let _guard = poisoned.lock();
                panic!("generated reload state failure");
            })
            .join();
            assert!(panicked.is_err());
        }
        let with_poll = [cookie.as_str(), "X-Relay-Poll: 1"];
        let headers = &with_poll[..if poll { 2 } else { 1 }];
        let reply = plain_exchange(running.addr, &get("/api/v1/config", headers)).await;
        reload.clear_poison();
        service.mode.store(0, Ordering::SeqCst);
        let body = config_json(&reply);
        let context = format!("case {case} kind {kind} poll {poll}: {body}");
        if kind >= 8 {
            assert_eq!(reply.status, 500, "{context}");
            assert_eq!(body["error"]["code"], "internal", "{context}");
            for field in ["items", "file", "revision", "result"] {
                assert!(body.get(field).is_none(), "{context}");
            }
            crate::fv::hit("242 242/B1");
        } else {
            assert_eq!(reply.status, 200, "{context}");
            let (state, keys) = match kind {
                0 => ("in_effect", json!([])),
                1 => ("pending", json!(["timeouts.connect_secs"])),
                2 => ("restart_required", json!(["status.listen"])),
                3 | 4 => ("invalid", json!([])),
                _ => ("unreadable", json!([])),
            };
            assert_eq!(body["file"]["state"], state, "{context}");
            assert_eq!(body["file"]["config_keys"], keys, "{context}");
            assert_eq!(
                body["file"]["diagnostics"]
                    .as_array()
                    .map(|list| list.is_empty()),
                Some(state != "invalid"),
                "{context}"
            );
            let revision = if kind == 6 || kind == 7 {
                Value::Null
            } else {
                json!(expected_revision(&bytes))
            };
            assert_eq!(body["revision"], revision, "{context}");
            assert_eq!(body["items"], baseline, "{context}: running values");
            assert_eq!(body["last_reload"], Value::Null, "{context}");
            assert_eq!(body["edit_enabled"], true, "{context}");
            match kind {
                // Only the file is unreadable: still a successful view.
                5..=7 => crate::fv::hit("241 241/B1 242 242/B1"),
                3 | 4 => crate::fv::hit("241 241/B1 242"),
                _ => crate::fv::hit("241 242"),
            }
        }
        assert!(config_audits(&events).is_empty(), "{context}");
    }
}

/// The real store, stopped either at the revision read or right after rename.
struct GatedStore {
    point: AtomicU8,
    gate: Arc<ConfigReplacementGate>,
    replaced: AtomicUsize,
}

const AT_READ: u8 = 1;
const AFTER_REPLACE: u8 = 2;

impl GatedStore {
    fn pass(&self, point: u8) {
        if self
            .point
            .compare_exchange(point, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        self.gate.entered.store(true, Ordering::SeqCst);
        let mut released = self
            .gate
            .released
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        while !*released {
            released = self
                .gate
                .ready
                .wait(released)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl ConfigFileStore for GatedStore {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.pass(AT_READ);
        FsConfigFileStore.read(path)
    }
    fn revision(&self, bytes: &[u8]) -> String {
        FsConfigFileStore.revision(bytes)
    }
    fn replace(&self, path: &Path, expected: &str, next: &[u8]) -> Result<(), ConfigReplaceError> {
        FsConfigFileStore.replace(path, expected, next)?;
        self.replaced.fetch_add(1, Ordering::SeqCst);
        self.pass(AFTER_REPLACE);
        Ok(())
    }
}

/// `start_config_services` with the connection budget visible to the test.
async fn start_counted(
    config: Arc<dyn ConfigService>,
    events: Arc<SpyEventSink>,
    clock: Arc<dyn Clock>,
) -> (Running, Arc<ConnectionBudget>) {
    let log: Arc<dyn EventSink> = events.clone();
    let budget = ConnectionBudget::new();
    let runtime = management_runtime(ROOMY_LM, UPGRADE, Duration::from_secs(10));
    let auth = admin_auth(
        log.clone(),
        session_policy(),
        limit_policy(),
        Arc::new(Argon2PasswordVerifyGateway),
        clock.clone(),
    );
    let relay_budget = ConnectionBudget::new();
    let query = Arc::new(ManagementQueryService::new(
        Arc::new(StubRelayStateSource),
        Arc::clone(&relay_budget),
        budget.clone(),
        clock.clone(),
        runtime.clone(),
    ));
    let terminate = Arc::new(ManagementTerminateService::new(
        Arc::new(StubRelayStateSource),
        clock.clone(),
        log,
    ));
    let metrics = metrics_service(
        Arc::new(Metrics::new(clock.as_ref())),
        Arc::new(StubRelayStateSource),
        (relay_budget, budget.clone()),
        runtime.clone(),
        Arc::clone(&auth),
        clock,
    );
    let running = start_services(
        None,
        budget.clone(),
        runtime,
        ManagementServices {
            auth,
            query,
            terminate,
            config,
            logs: Arc::new(RecentLogs::new(1000)),
            metrics,
            sources: empty_sources(),
        },
        events,
    )
    .await;
    (running, budget)
}

async fn until(what: &str, done: impl Fn() -> bool) {
    time::timeout(LIMIT, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|error| panic!("{what}: {error}"));
}

/// spec: management.md:MGT-040 partial
#[tokio::test]
async fn fv_cfg_http_disconnect_does_not_cancel_commit() {
    let mut sequence = Sequence(0x0258_0258_0258);
    let cases = if crate::fv::extended() { 60 } else { 12 };
    for case in 0..cases {
        // 0: FIN by drop, 1: write half-close, 2: reset.
        let close = case % 3;
        let point = if case / 3 % 2 == 0 {
            AFTER_REPLACE
        } else {
            AT_READ
        };
        let value = 11 + sequence.below(100) as u64;
        let context = format!("case {case} close {close} point {point} value {value}");
        let scratch = Scratch::new();
        let events = Arc::new(SpyEventSink::default());
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
        let gate = Arc::new(ConfigReplacementGate::default());
        let _release_on_failure = ReleaseConfigReplacement(gate.clone());
        let store = Arc::new(GatedStore {
            point: AtomicU8::new(0),
            gate: gate.clone(),
            replaced: AtomicUsize::new(0),
        });
        let (service, reload) =
            real_service(&scratch, store.clone(), events.clone(), clock.clone());
        let (running, budget) = start_counted(service, events.clone(), clock).await;
        let (cookie, csrf) = config_login(&running).await;
        until("login connection closes", || budget.current() == 0).await;
        let original =
            std::fs::read(scratch.file()).unwrap_or_else(|error| panic!("original: {error}"));
        let body = json!({
            "revision": expected_revision(&original),
            "changes": {"timeouts.connect_secs": value}
        })
        .to_string();
        // Keep-alive request: only the client's close can end this connection.
        let request = format!(
            "PATCH /api/v1/config HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n{cookie}\r\n{csrf}\r\n\r\n{body}",
            body.len()
        );
        store.point.store(point, Ordering::SeqCst);
        let mut stream = TcpStream::connect(running.addr)
            .await
            .unwrap_or_else(|error| panic!("connect: {error}"));
        stream
            .write_all(request.as_bytes())
            .await
            .unwrap_or_else(|error| panic!("write PATCH: {error}"));
        until("transaction reaches the gate", || {
            gate.entered.load(Ordering::SeqCst)
        })
        .await;
        let held_open = match close {
            0 => {
                drop(stream);
                None
            }
            1 => {
                stream
                    .shutdown()
                    .await
                    .unwrap_or_else(|error| panic!("half close: {error}"));
                Some(stream)
            }
            _ => {
                socket2::SockRef::from(&stream)
                    .set_linger(Some(Duration::ZERO))
                    .unwrap_or_else(|error| panic!("linger: {error}"));
                drop(stream);
                None
            }
        };
        // The server has given up the connection while the transaction is stopped.
        until("server drops the connection", || budget.current() == 0).await;
        drop(held_open);
        let during =
            std::fs::read(scratch.file()).unwrap_or_else(|error| panic!("during: {error}"));
        assert_eq!(during == original, point == AT_READ, "{context}");
        assert!(config_audits(&events).is_empty(), "{context}");
        *gate.released.lock().unwrap_or_else(PoisonError::into_inner) = true;
        gate.ready.notify_all();
        wait_for(&events, |event| matches!(event, Event::ConfigEdited { .. })).await;
        assert_eq!(
            reload
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .running()
                .timeouts
                .connect,
            Duration::from_secs(value),
            "{context}"
        );
        assert_eq!(store.replaced.load(Ordering::SeqCst), 1, "{context}");
        let audits = config_audits(&events);
        assert_eq!(audits.len(), 2, "{context}: {audits:?}");
        assert_eq!(audits[0]["event"], "reload_applied", "{context}");
        assert_eq!(audits[1]["event"], "config_edited", "{context}");
        let view = plain_exchange(running.addr, &get("/api/v1/config", &[&cookie])).await;
        let saved = std::fs::read(scratch.file()).unwrap_or_else(|error| panic!("saved: {error}"));
        assert_eq!(
            config_json(&view)["file"]["state"],
            "in_effect",
            "{context}"
        );
        assert_eq!(
            config_json(&view)["revision"],
            json!(expected_revision(&saved)),
            "{context}"
        );
        if point == AFTER_REPLACE {
            crate::fv::hit("258 258/B1");
        } else {
            crate::fv::hit("258");
        }
    }
}
