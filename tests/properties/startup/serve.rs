// attach: src/serve.rs::tests
// Startup, readiness, and shutdown properties of the real `serve` sequence.
// Oracles come from cli-v1 §1.8/§2.1, config-v4 §1, and ops-info-v2 §1.12.
use super::*;

use std::collections::BTreeSet;
use std::io::Read;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::time::Instant;

use serde_json::Value;

const EARLY_CHILD: &str = "VNC_RELAY_FV_STARTUP_EARLY";
const START_CHILD: &str = "VNC_RELAY_FV_STARTUP_START";
const HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$AAAAAAAAAAAAAAAAAAAAAA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }

    fn flag(&mut self) -> bool {
        self.below(2) == 1
    }
}

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vnc-relay-fv-startup-{}-{}-{tag}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).expect("create directory");
        Self(dir)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).expect("write file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("mode");
        }
        path
    }

    fn accounts(&self, count: usize) {
        let mut text = "version = 1\n".to_owned();
        for n in 0..count {
            text += &format!("\n[[account]]\nname = \"user{n}\"\npassword_hash = \"{HASH}\"\n");
        }
        self.write("accounts.toml", &text);
    }

    /// Operation log lines, then removes the file for the next start.
    fn take_log(&self) -> Vec<Value> {
        let path = self.0.join("relay.log");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Vec::new();
        };
        std::fs::remove_file(&path).expect("remove log");
        parse_log(&text)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn parse_log(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).expect("log JSON"))
        .collect()
}

fn has_event(lines: &[Value], event: &str) -> bool {
    lines.iter().any(|line| line["event"] == event)
}

fn failed_listeners(lines: &[Value]) -> BTreeSet<String> {
    lines
        .iter()
        .filter(|line| line["event"] == "startup_failed")
        .filter(|line| line["reason"] == "listener_bind_failed")
        .map(|line| line["listener"].as_str().expect("listener").to_owned())
        .collect()
}

const NAMES: [&str; 6] = [
    "status",
    "management",
    "tcp_viewer",
    "tcp_server",
    "ws",
    "wss",
];

/// Six loopback ports: each one is either held by the test or released.
struct Ports {
    addr: [SocketAddr; 6],
    held: Vec<TcpListener>,
}

impl Ports {
    fn pick(hold: [bool; 6]) -> Self {
        let sockets: Vec<TcpListener> = (0..6)
            .map(|_| TcpListener::bind("127.0.0.1:0").expect("free port"))
            .collect();
        let mut addr = [SocketAddr::from(([127, 0, 0, 1], 0)); 6];
        for (slot, socket) in addr.iter_mut().zip(&sockets) {
            *slot = socket.local_addr().expect("address");
        }
        let held = sockets
            .into_iter()
            .zip(hold)
            .filter_map(|(socket, hold)| hold.then_some(socket))
            .collect();
        Self { addr, held }
    }
}

#[derive(Clone, Copy)]
struct Shape {
    viewer: bool,
    server: bool,
    /// Viewer and Server role of WS, then of WSS.
    ws: [bool; 2],
    wss: [bool; 2],
}

impl Shape {
    fn tcp(viewer: bool, server: bool) -> Self {
        Self {
            viewer,
            server,
            ws: [false; 2],
            wss: [false; 2],
        }
    }

    /// Names that must be bound: the status and management listeners, each
    /// enabled TCP listener, and a shared listener with any enabled role.
    fn required(self) -> BTreeSet<String> {
        let enabled = [
            true,
            true,
            self.viewer,
            self.server,
            self.ws[0] || self.ws[1],
            self.wss[0] || self.wss[1],
        ];
        NAMES
            .into_iter()
            .zip(enabled)
            .filter_map(|(name, on)| on.then(|| name.to_owned()))
            .collect()
    }
}

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates/adapters/tests/fixtures/tls")
        .join(name)
        .display()
        .to_string()
}

fn config_text(ports: &Ports, shape: Shape, management_extra: &str, log: &str) -> String {
    let [status, management, viewer, server, ws, wss] = ports.addr;
    format!(
        "[admin]\naccounts_file = \"accounts.toml\"\n\
         [management]\nlisten = \"{management}\"\n{management_extra}\n\
         [status]\nlisten = \"{status}\"\n\
         [relay.tcp_viewer]\nenabled = {}\nlisten = \"{viewer}\"\nallow = [\"127.0.0.1\"]\n\
         [relay.tcp_server]\nenabled = {}\nlisten = \"{server}\"\nallow = [\"127.0.0.1\"]\n\
         [relay.ws]\nlisten = \"{ws}\"\n\
         [relay.ws.viewer]\nenabled = {}\nallow = [\"127.0.0.1\"]\n\
         [relay.ws.server]\nenabled = {}\nallow = [\"127.0.0.1\"]\n\
         [relay.wss]\nlisten = \"{wss}\"\ncert_file = '{}'\nkey_file = '{}'\n\
         [relay.wss.viewer]\nenabled = {}\nallow = [\"127.0.0.1\"]\n\
         [relay.wss.server]\nenabled = {}\nallow = [\"127.0.0.1\"]\n\
         [mode2]\nenabled = true\n\
         [log]\noutput = \"{log}\"\n",
        shape.viewer,
        shape.server,
        shape.ws[0],
        shape.ws[1],
        fixture("server-chain.pem"),
        fixture("server-key-p256.pem"),
        shape.wss[0],
        shape.wss[1],
    )
}

fn assert_bindable(addr: SocketAddr) {
    TcpListener::bind(addr).unwrap_or_else(|error| panic!("{addr} still bound: {error}"));
}

/// A start that fails before the log opens writes to the process stdout, which
/// would corrupt the test runner's report, so such starts run in a child.
fn start_in_child(test: &str, config: &Path) -> i32 {
    std::process::Command::new(std::env::current_exe().expect("test binary"))
        .args([test, "--nocapture", "--test-threads=1"])
        .env(START_CHILD, config)
        .output()
        .expect("start child")
        .status
        .code()
        .expect("exit code")
}

/// The child side of `start_in_child`: exits with the code of `start`.
fn exit_if_start_child() {
    if let Some(config) = std::env::var_os(START_CHILD) {
        std::process::exit(i32::from(start(Path::new(&config), Host::Terminal)));
    }
}

/// FV-158: a required input that fails stops the start with the exit code of
/// its stage while every listener port is held, so no bind was attempted.
#[test]
fn fv_startup_failed_prerequisite_never_reaches_a_listener() {
    const TEST: &str = "fv_startup_failed_prerequisite_never_reaches_a_listener";
    exit_if_start_child();
    let mut rng = Rng(0x5eed_0158);
    let rounds = if crate::fv::extended() { 6 } else { 2 };
    for round in 0..rounds {
        for kind in 0..10 {
            let dir = Dir::new("prerequisite");
            let ports = Ports::pick([true; 6]);
            let shape = Shape::tcp(rng.flag(), rng.flag());
            dir.accounts(1 + rng.below(3) as usize);
            let base = config_text(&ports, shape, "", "relay.log");
            let mut boundary = false;
            let (text, code) = match kind {
                0 => {
                    std::fs::remove_file(dir.0.join("accounts.toml")).expect("remove accounts");
                    (base.clone(), 5)
                }
                1 => {
                    // The same config reached the bind stage with an account,
                    // then the last account was removed before the restart.
                    let config = dir.write("relay.toml", &base);
                    assert_eq!(start_in_child(TEST, &config), 4, "round {round}");
                    dir.take_log();
                    dir.accounts(0);
                    boundary = true;
                    (base.clone(), 5)
                }
                2 => {
                    dir.write("accounts.toml", "version = [broken");
                    (base.clone(), 5)
                }
                3 => (
                    base.replace(&format!("listen = \"{}\"\n", ports.addr[1]), ""),
                    3,
                ),
                4 => (base.clone() + "\n[nonsense]\nkey = 1\n", 3),
                5 => (config_text(&ports, shape, "", "absent-dir/relay.log"), 3),
                6 => (
                    config_text(
                        &ports,
                        shape,
                        "cert_file = 'absent.pem'\nkey_file = 'absent.key'",
                        "relay.log",
                    ),
                    3,
                ),
                7 => ("[admin\n".to_owned(), 3),
                // The directory of a TLS file cannot be watched.
                8 => (
                    config_text(
                        &ports,
                        shape,
                        "cert_file = 'absent-dir/c.pem'\nkey_file = 'absent-dir/k.pem'",
                        "relay.log",
                    ),
                    3,
                ),
                _ => {
                    dir.write(
                        "accounts.toml",
                        "version = 1\n[[account]]\nname = \"a\"\npassword_hash = \"plain\"\n",
                    );
                    (base.clone(), 5)
                }
            };
            let config = dir.write("relay.toml", &text);
            let exit = start_in_child(TEST, &config);
            assert_eq!(exit, code, "round {round} kind {kind}");
            let log = dir.take_log();
            assert!(!has_event(&log, "server_ready"), "kind {kind}: {log:?}");
            assert!(failed_listeners(&log).is_empty(), "kind {kind}: {log:?}");
            crate::fv::hit(if boundary { "158 158/B1" } else { "158" });
        }
    }
}

/// FV-159: a plaintext management listener is accepted exactly on 127.0.0.0/8
/// and ::1; only changing the address of a valid config is refused at start.
#[test]
fn fv_startup_plaintext_management_is_loopback_only() {
    const TEST: &str = "fv_startup_plaintext_management_is_loopback_only";
    exit_if_start_child();
    let mut rng = Rng(0x5eed_0159);
    let rounds = if crate::fv::extended() { 40 } else { 8 };
    for round in 0..rounds {
        let dir = Dir::new("management-address");
        dir.accounts(1);
        let ports = Ports::pick([true; 6]);
        let port = 1000 + rng.below(60_000);
        let (a, b, c) = (rng.below(256), rng.below(256), 1 + rng.below(254));
        let loopback = if rng.flag() {
            format!("127.{a}.{b}.{c}:{port}")
        } else {
            format!("[::1]:{port}")
        };
        let public = match round % 8 {
            0 => format!("0.0.0.0:{port}"),
            1 => format!("[::]:{port}"),
            2 => format!("10.{a}.{b}.{c}:{port}"),
            3 => format!("192.0.2.{c}:{port}"),
            4 => format!("169.254.{b}.{c}:{port}"),
            5 => format!("[2001:db8::{c:x}]:{port}"),
            6 => format!("[fe80::{c:x}]:{port}"),
            _ => format!("[::ffff:127.0.0.{c}]:{port}"),
        };
        let text = config_text(&ports, Shape::tcp(rng.flag(), rng.flag()), "", "relay.log");
        let listen = format!("listen = \"{}\"", ports.addr[1]);
        let local = dir.write(
            "relay.toml",
            &text.replace(&listen, &format!("listen = \"{loopback}\"")),
        );
        let accepted = load_running(&local, &StartupFileStore::default());
        assert!(accepted.is_ok(), "{loopback}: {:?}", accepted.err());
        crate::fv::hit("159");

        let changed = dir.write(
            "relay.toml",
            &text.replace(&listen, &format!("listen = \"{public}\"")),
        );
        let refused = load_running(&changed, &StartupFileStore::default())
            .err()
            .unwrap_or_else(|| panic!("{public} accepted"));
        assert_eq!(refused.len(), 1, "{public}: {refused:?}");
        assert_eq!(refused[0].key, "management.listen", "{public}");
        assert_eq!(
            refused[0].error.code(),
            "config_plaintext_management_not_loopback",
            "{public}"
        );
        assert_eq!(start_in_child(TEST, &changed), 3, "{public}");
        assert!(!has_event(&dir.take_log(), "server_ready"));
        crate::fv::hit("159 159/B1");

        let secure = format!("listen = \"{public}\"\ncert_file = 'c.pem'\nkey_file = 'k.pem'");
        let secured = dir.write("relay.toml", &text.replace(&listen, &secure));
        let loaded = load_running(&secured, &StartupFileStore::default());
        assert!(loaded.is_ok(), "{public} with TLS: {:?}", loaded.err());
        crate::fv::hit("159");
    }
}

/// FV-160: the set of listeners the start binds is exactly the enabled one.
/// Every port is held, so the bind failures name the attempted listeners.
#[test]
fn fv_startup_binds_exactly_the_enabled_listeners() {
    let mut rng = Rng(0x5eed_0160);
    let shape = |mask: u64| Shape {
        viewer: mask & 1 != 0,
        server: mask & 2 != 0,
        ws: [mask & 4 != 0, mask & 8 != 0],
        wss: [mask & 16 != 0, mask & 32 != 0],
    };
    let masks: Vec<u64> = if crate::fv::extended() {
        (0..64).collect()
    } else {
        [0, 63, 4, 8, 16, 32]
            .into_iter()
            .chain((0..6).map(|_| rng.below(64)))
            .collect()
    };
    let dir = Dir::new("roles");
    dir.accounts(1);
    let ports = Ports::pick([true; 6]);
    let attempted = |shape: Shape| {
        let config = dir.write("relay.toml", &config_text(&ports, shape, "", "relay.log"));
        assert_eq!(start(&config, Host::Terminal), 4);
        let log = dir.take_log();
        assert!(!has_event(&log, "server_ready"));
        failed_listeners(&log)
    };
    for mask in masks {
        assert_eq!(
            attempted(shape(mask)),
            shape(mask).required(),
            "mask {mask}"
        );
        crate::fv::hit("160");
    }
    // The last role of a shared listener turned off before the restart.
    for (bit, name) in [(4, "ws"), (8, "ws"), (16, "wss"), (32, "wss")] {
        let tcp = rng.below(4);
        assert!(attempted(shape(tcp | bit)).contains(name), "{name} {bit}");
        let off = attempted(shape(tcp));
        assert!(!off.contains(name), "{name} still required: {off:?}");
        assert_eq!(off, shape(tcp).required());
        crate::fv::hit("160 160/B1");
    }
}

/// Stages 1 to 3 of `start` over `config`, then the real stage 4, on a runtime
/// the test owns so that anything left running stays observable.
async fn stage4(config: &Path) -> u8 {
    let files = Arc::new(StartupFileStore::default());
    let running = load_running(config, files.as_ref()).expect("valid config");
    let settings = &running.settings;
    let recent_logs = Arc::new(RecentLogs::new(64));
    let output = match JsonLinesEventSink::open(
        &settings.log.output,
        report_log_write_failure,
        report_log_reopen_failure,
    ) {
        Ok(output) => Arc::new(output.with_recent_logs(Arc::clone(&recent_logs))),
        Err(error) => panic!("log: {}", error.cause()),
    };
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let metrics = Arc::new(Metrics::new(clock.as_ref()));
    let ip_lookup = Arc::new(IpLookup::new());
    let sources = Arc::new(SourceStats::new(Arc::clone(&ip_lookup), Arc::clone(&clock)));
    let log: Arc<dyn EventSink> = output.clone();
    log.record(&Event::ServerStarting);
    let loaded = match accounts_file::load(&settings.admin.accounts_file, HashFloor::Reject) {
        Ok(loaded) => loaded,
        Err(diagnostics) => panic!("accounts: {}", diagnostics.len()),
    };
    let Ok(registered) = file_watch::register(config, settings) else {
        panic!("file watch");
    };
    let dummy = login::dummy_hash(&Argon2PasswordHashGateway, settings.admin.argon2.params())
        .unwrap_or_else(|_| panic!("dummy hash"));
    let session = settings.management.session;
    let limit = settings.management.login_limit;
    let auth = Arc::new(AdminAuth::new(
        loaded.accounts,
        dummy,
        AdminPorts {
            verifier: Arc::new(Argon2PasswordVerifyGateway),
            tokens: Arc::new(SystemTokenSource),
            clock: Arc::clone(&clock),
            events: Arc::clone(&log),
        },
        admin_session::Policy::new(session.idle, session.max_lifetime),
        login_limit::Policy::new(
            limit.per_account,
            limit.per_source,
            limit.window,
            limit.lockout,
        ),
    ));
    listen_until_shutdown(
        Startup {
            running: &running,
            files,
            registered,
        },
        Logging {
            output,
            log,
            recent_logs,
            metrics,
            ip_lookup,
            sources,
        },
        auth,
        config,
        clock,
        SystemTime::now(),
        Host::Terminal,
    )
    .await
}

fn multi_thread() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_io()
        .enable_time()
        .build()
        .expect("runtime")
}

/// FV-161 and FV-162: with any nonempty set of taken ports, or a TLS file that
/// is missing, the start never announces ready and returns with every listener
/// it opened closed again, while the runtime that ran it is still alive.
#[test]
fn fv_startup_partial_failure_is_never_ready_and_releases_listeners() {
    let mut rng = Rng(0x5eed_0162);
    let runtime = multi_thread();
    let mut masks = vec![0b00010, 0b00100, 0b11100, 0b00001, 0b11111];
    let extra = if crate::fv::extended() { 26 } else { 7 };
    masks.extend((0..extra).map(|_| 1 + rng.below(31)));
    let shape = Shape {
        viewer: true,
        server: true,
        ws: [true, false],
        wss: [false; 2],
    };
    for mask in masks {
        let mut hold = [false; 6];
        for (bit, slot) in hold.iter_mut().take(5).enumerate() {
            *slot = mask & (1 << bit) != 0;
        }
        let dir = Dir::new("partial");
        dir.accounts(1);
        let ports = Ports::pick(hold);
        let config = dir.write("relay.toml", &config_text(&ports, shape, "", "relay.log"));
        let exit = runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(20), stage4(&config))
                .await
                .expect("a failed start returns")
        });
        assert_eq!(exit, 4, "mask {mask}");
        for (index, addr) in ports.addr.iter().enumerate().take(5) {
            if !hold[index] {
                assert_bindable(*addr);
            }
        }
        let log = dir.take_log();
        assert!(!has_event(&log, "server_ready"), "mask {mask}");
        let expected: BTreeSet<String> = (0..5)
            .filter(|index| hold[*index])
            .map(|index| NAMES[index].to_owned())
            .collect();
        assert_eq!(failed_listeners(&log), expected, "mask {mask}");
        crate::fv::hit("161 162");
        if !hold[0] && !hold[1] {
            crate::fv::hit("161/B1");
        }
        if !hold[0] && hold[1] {
            crate::fv::hit("162/B1");
        }
        drop(ports.held);
    }
    // A TLS file of the management or WSS listener that fails to load stops
    // the start before any bind, so held ports are not reported.
    for (hold_all, wss) in [(false, false), (true, false), (false, true), (true, true)] {
        let dir = Dir::new("tls");
        dir.accounts(1);
        dir.write("bad.pem", "not a certificate");
        let ports = Ports::pick([hold_all; 6]);
        let text = if wss {
            let shape = Shape {
                wss: [true, false],
                ..shape
            };
            config_text(&ports, shape, "", "relay.log")
                .replace(&fixture("server-chain.pem"), "bad.pem")
        } else {
            config_text(
                &ports,
                shape,
                "cert_file = 'bad.pem'\nkey_file = 'bad.pem'",
                "relay.log",
            )
        };
        let config = dir.write("relay.toml", &text);
        let exit = runtime.block_on(stage4(&config));
        assert_eq!(exit, 3);
        let log = dir.take_log();
        assert!(!has_event(&log, "server_ready"));
        assert!(failed_listeners(&log).is_empty());
        if !hold_all {
            ports.addr.into_iter().for_each(assert_bindable);
        }
        crate::fv::hit("161");
    }
}

/// FV-165: announce_ready with a console request that is already pending, that
/// arrives while it yields, or that never comes.
#[tokio::test]
async fn fv_startup_pending_request_blocks_the_ready_announcement() {
    let mut rng = Rng(0x5eed_0165);
    let rounds = if crate::fv::extended() { 600 } else { 90 };
    for round in 0..rounds {
        let close = rng.flag();
        let arrival = round % 3;
        let sink = SpyEventSink::default();
        let lifecycle = LifecycleService::new();
        let (send, receive) = tokio::sync::oneshot::channel();
        let request = if close {
            ShutdownRequest::CloseNow
        } else {
            ShutdownRequest::Requested
        };
        let mut unsent = None;
        match arrival {
            0 => assert!(send.send(request).is_ok()),
            // Runs during the yield inside announce_ready.
            1 => {
                tokio::spawn(async move {
                    assert!(send.send(request).is_ok());
                });
            }
            _ => unsent = Some(send),
        }
        let listeners = vec![("status", SocketAddr::from(([127, 0, 0, 1], 1 + round)))];
        let early = announce_ready(
            async { receive.await.expect("sender kept") },
            &lifecycle,
            &sink,
            listeners.clone(),
        )
        .await;
        drop(unsent);
        let events = sink.events.lock().expect("events");
        if arrival == 2 {
            assert!(early.is_none());
            assert_eq!(lifecycle.readiness(), Readiness::Ready);
            assert!(matches!(
                events.as_slice(),
                [Event::ServerReady { listeners: announced }] if *announced == listeners
            ));
        } else {
            match early {
                Some(ShutdownRequest::CloseNow) => assert!(close),
                Some(ShutdownRequest::Requested) => assert!(!close),
                _ => panic!("request lost"),
            }
            assert_eq!(lifecycle.readiness(), Readiness::ShuttingDown);
            assert!(events.is_empty());
        }
        crate::fv::hit(if close && arrival == 1 {
            "165 165/B1"
        } else {
            "165"
        });
    }
}

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "raise a real console break inside an isolated child that owns its console"
)]
fn raise_console_stop() {
    use windows_sys::Win32::System::Console;
    // SAFETY: no pointers. The child is the leader of its own process group
    // and has its own console, so no other process receives the event.
    let sent =
        unsafe { Console::GenerateConsoleCtrlEvent(Console::CTRL_BREAK_EVENT, std::process::id()) };
    assert_ne!(sent, 0, "{}", std::io::Error::last_os_error());
}

#[cfg(unix)]
fn raise_console_stop() {
    let status = std::process::Command::new("kill")
        .args(["-TERM", &std::process::id().to_string()])
        .status()
        .expect("kill");
    assert!(status.success());
}

/// Polls the real start up to its first suspension (the yield before the ready
/// announcement, after every bind), then raises a real OS stop request.
fn early_child(config: &Path) {
    let runtime = multi_thread();
    let text = std::fs::read_to_string(config).expect("config");
    let running = config_file::load_candidate(config).expect("valid config");
    let status = running.settings.status.listen;
    let viewer = running.settings.relay.tcp_viewer.listen.expect("viewer");
    let log = config.with_file_name("relay.log");
    assert!(!text.is_empty());
    runtime.block_on(async {
        let mut serve = std::pin::pin!(stage4(config));
        let first = std::future::poll_fn(|cx| Poll::Ready(serve.as_mut().poll(cx))).await;
        assert!(first.is_pending(), "start suspends before ready");
        TcpStream::connect(status).expect("listeners are bound");
        let mut peer = TcpStream::connect(viewer).expect("relay listener is bound");
        let before = std::fs::read_to_string(&log).expect("log");
        assert!(!before.contains("server_ready"), "{before}");
        raise_console_stop();
        std::thread::sleep(Duration::from_millis(500));
        let exit = tokio::time::timeout(Duration::from_secs(20), serve)
            .await
            .expect("early request ends the start");
        assert_eq!(exit, 0);
        peer.set_read_timeout(Some(Duration::from_secs(5)))
            .expect("read timeout");
        let mut greeting = [0; 12];
        match peer.read(&mut greeting) {
            Ok(0) => {}
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {}
            Err(error) if error.kind() == io::ErrorKind::ConnectionAborted => {}
            other => panic!("relay connection admitted: {other:?}"),
        }
    });
}

/// FV-165: a real Ctrl+Break (SIGTERM on Unix) delivered between bind and the
/// ready announcement yields no ready line and no relay connection.
#[test]
fn fv_startup_console_request_between_bind_and_ready() {
    if let Some(config) = std::env::var_os(EARLY_CHILD) {
        early_child(Path::new(&config));
        return;
    }
    let rounds = if crate::fv::extended() { 8 } else { 3 };
    for _ in 0..rounds {
        let dir = Dir::new("early");
        dir.accounts(1);
        let config = {
            let ports = Ports::pick([false; 6]);
            dir.write(
                "relay.toml",
                &config_text(&ports, Shape::tcp(true, true), "", "relay.log"),
            )
        };
        let mut command = std::process::Command::new(std::env::current_exe().expect("test binary"));
        command
            .args([
                "fv_startup_console_request_between_bind_and_ready",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(EARLY_CHILD, &config)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
            command.creation_flags(0x0800_0000 | 0x0000_0200);
        }
        let mut child = command.spawn().expect("child");
        let deadline = Instant::now() + Duration::from_secs(60);
        while child.try_wait().expect("child state").is_none() {
            if Instant::now() >= deadline {
                let _ = child.kill();
                panic!("early request child did not finish");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let output = child.wait_with_output().expect("child output");
        assert!(
            output.status.success(),
            "{:?}\n{}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let log = dir.take_log();
        assert!(!has_event(&log, "server_ready"), "{log:?}");
        assert!(!has_event(&log, "connection_accepted"), "{log:?}");
        let started = log
            .iter()
            .find(|line| line["event"] == "shutdown_started")
            .expect("the request reached shutdown");
        assert_eq!(started["trigger"], "requested");
        assert_eq!(
            log.last().expect("log")["event"],
            "server_stopped",
            "{log:?}"
        );
        crate::fv::hit("165 165/B1");
    }
}

/// A sink that fails a listener or requests shutdown while the ready event is
/// being written, between the announcement and the state change.
struct AtReady<'a> {
    lifecycle: &'a LifecycleService,
    fail: bool,
    seen: AtomicUsize,
}

impl EventSink for AtReady<'_> {
    fn record(&self, event: &Event) {
        if matches!(event, Event::ServerReady { .. }) {
            self.seen.fetch_add(1, Ordering::SeqCst);
            if self.fail {
                self.lifecycle.listener_failed();
            } else {
                self.lifecycle.begin_shutdown();
            }
        }
    }
}

#[tokio::test]
async fn fv_startup_ready_never_undoes_a_stop_during_the_announcement() {
    let mut rng = Rng(0x5eed_0166);
    for _ in 0..if crate::fv::extended() { 200 } else { 30 } {
        let lifecycle = LifecycleService::new();
        let sink = AtReady {
            lifecycle: &lifecycle,
            fail: rng.flag(),
            seen: AtomicUsize::new(0),
        };
        let early = announce_ready(std::future::pending(), &lifecycle, &sink, Vec::new()).await;
        assert!(early.is_none());
        assert_eq!(sink.seen.load(Ordering::SeqCst), 1);
        let expected = if sink.fail {
            Readiness::ListenerFailed
        } else {
            Readiness::ShuttingDown
        };
        assert_eq!(lifecycle.readiness(), expected);
        crate::fv::hit("166 166/B1");
    }
}

/// FV-174 and FV-180: the wait ends with the last owner, never at G, and a
/// second request forces once and still waits for late owners to return.
#[tokio::test(start_paused = true)]
async fn fv_startup_drain_waits_for_owners_and_no_longer() {
    let mut rng = Rng(0x5eed_0174);
    let rounds = if crate::fv::extended() { 2000 } else { 200 };
    for round in 0..rounds {
        let count = if round % 5 == 0 { 0 } else { 1 + rng.below(5) };
        // Even natural ends and odd second requests never coincide.
        let natural: Vec<u64> = (0..count).map(|_| 2 * rng.below(20_000)).collect();
        let second = (round % 2 == 1).then(|| 2 * rng.below(20_000) + 1);
        let cleanup = 1 + rng.below(30_000);
        let (force, forced) = watch::channel(false);
        let (supervisor, stopped) = shutdown_driver(Duration::from_secs(90), force.clone());
        let done = Arc::new(AtomicUsize::new(0));
        let mut owners = JoinSet::new();
        for &end in &natural {
            let mut forced = forced.clone();
            let done = Arc::clone(&done);
            owners.spawn(async move {
                tokio::select! {
                    () = tokio::time::sleep(Duration::from_millis(end)) => {}
                    signal = async { forced.wait_for(|force| *force).await.map(drop) } => {
                        signal.expect("force sender");
                        tokio::time::sleep(Duration::from_millis(cleanup)).await;
                    }
                }
                done.fetch_add(1, Ordering::SeqCst);
            });
        }
        let forces = AtomicUsize::new(0);
        let begin = tokio::time::Instant::now();
        finish_relay_shutdown(
            &mut owners,
            supervisor,
            async {
                match second {
                    Some(at) => tokio::time::sleep(Duration::from_millis(at)).await,
                    None => std::future::pending().await,
                }
            },
            || {
                forces.fetch_add(1, Ordering::SeqCst);
                force.send_replace(true);
            },
        )
        .await;
        let last = natural.iter().copied().max().unwrap_or(0);
        let forced_at = second.filter(|at| *at < last);
        let expected = match forced_at {
            Some(at) => natural
                .iter()
                .map(|&end| if end < at { end } else { at + cleanup })
                .max()
                .expect("owners"),
            None => last,
        };
        let elapsed = begin.elapsed().as_millis() as u64;
        assert!(
            (expected..=expected + 2).contains(&elapsed),
            "round {round}: {elapsed} != {expected}"
        );
        assert_eq!(done.load(Ordering::SeqCst), count as usize);
        assert_eq!(
            forces.load(Ordering::SeqCst),
            usize::from(forced_at.is_some())
        );
        assert!(stopped.load(Ordering::SeqCst), "supervisor joined");
        if count == 0 {
            crate::fv::hit("174 174/B1");
        } else if forced_at.is_some() {
            crate::fv::hit("180 180/B1");
        } else {
            crate::fv::hit("174 180");
        }
    }
}

/// FV-180: after `close` every generated edit is refused and the file keeps
/// the bytes of the last edit that ran before it.
#[test]
fn fv_startup_closed_reload_refuses_every_edit() {
    let mut rng = Rng(0x5eed_0180);
    for _ in 0..if crate::fv::extended() { 40 } else { 8 } {
        let dir = Dir::new("closed");
        let path = dir.write(
            "relay.toml",
            "[admin]\naccounts_file = \"a.toml\"\n[management]\nlisten = \"127.0.0.1:1\"\nconfig_edit = true\n[status]\nlisten = \"127.0.0.1:2\"\n[limits]\nwaiting = 5\n",
        );
        let running = config_file::load_candidate(&path).expect("valid config");
        let cell = Arc::new(snapshot::Cell::new(ReloadSnapshot::new(
            running.clone(),
            None,
            None,
        )));
        let log: Arc<dyn EventSink> = Arc::new(SpyEventSink::default());
        let reload = Arc::new(Mutex::new(ReloadService::new(
            running,
            Arc::clone(&cell),
            Arc::new(file_watch::FsReloadFileStore),
            Arc::new(tls::RustlsTlsStore),
            Arc::new(vnc_relay_adapters::ticket::TicketJwksStore),
            Arc::clone(&log),
        )));
        let service = config_management(
            &path,
            Arc::clone(&reload),
            Arc::new(SystemClock::new()),
            log,
        )
        .expect("config service");
        let edit = |value: i64| {
            let revision = service.get().expect("view").revision.expect("revision");
            service.patch(
                ConfigActor {
                    admin_account: Name::parse("admin").expect("name"),
                    peer_ip: PeerIp::new([127, 0, 0, 1].into()),
                },
                ConfigPatch {
                    revision,
                    changes: vec![ConfigChange {
                        key: "limits.waiting".to_owned(),
                        value: ConfigValue::Integer(value),
                    }],
                },
            )
        };
        if rng.flag() {
            assert!(edit(100 + rng.below(100) as i64).is_ok(), "open reload");
        }
        reload.lock().expect("reload").close();
        let text = std::fs::read_to_string(&path).expect("config");
        for _ in 0..1 + rng.below(4) {
            let refused = edit(300 + rng.below(100) as i64);
            assert_eq!(refused.err(), Some(ConfigEditError::Internal));
            assert_eq!(std::fs::read_to_string(&path).expect("config"), text);
            crate::fv::hit("180");
        }
    }
}

/// OPS-032 uses the shipped loopback configuration, not an arbitrary override.
#[test]
fn fv_startup_example_separates_private_status_from_management() {
    let config = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/relay.toml");
    let settings = load_running(&config, &StartupFileStore::default())
        .expect("shipped configuration")
        .settings;
    let status = settings.status_listener().addr;
    assert!(status.ip().is_loopback(), "{status}");
    assert_ne!(status, settings.management_listener().addr);
    assert!(!settings.metrics.enabled);
    crate::fv::hit("380");
}

/// Explicit overrides are permitted with a warning (config-v4 §1.2).
/// Check the real bind plan without opening a public port.
#[test]
fn fv_startup_status_address_is_separate_and_checked_for_loopback() {
    let mut rng = Rng(0x5eed_0380);
    for round in 0..if crate::fv::extended() { 200 } else { 30 } {
        let dir = Dir::new("status-address");
        let ports = Ports::pick([false; 6]);
        let text = config_text(&ports, Shape::tcp(false, false), "", "relay.log");
        let status = format!("listen = \"{}\"", ports.addr[0]);
        let port = 1000 + rng.below(60_000);
        let c = 1 + rng.below(254);
        let (address, loopback) = match round % 5 {
            0 => (format!("127.0.{c}.{c}:{port}"), true),
            1 => (format!("[::1]:{port}"), true),
            2 => (format!("0.0.0.0:{port}"), false),
            3 => (format!("192.0.2.{c}:{port}"), false),
            _ => (format!("[2001:db8::{c:x}]:{port}"), false),
        };
        let config = dir.write(
            "relay.toml",
            &text.replace(&status, &format!("listen = \"{address}\"")),
        );
        let settings = load_running(&config, &StartupFileStore::default())
            .expect("status address")
            .settings;
        let plan = settings.status_listener();
        assert_eq!(plan.addr, address.parse().expect("address"));
        assert_eq!(plan.addr.ip().is_loopback(), loopback, "{address}");
        let warned = settings
            .warnings()
            .iter()
            .any(|warning| warning.code() == "status_listen_not_loopback");
        assert_eq!(warned, !loopback, "{address}");
        let shared = dir.write(
            "relay.toml",
            &text.replace(&status, &format!("listen = \"{}\"", ports.addr[1])),
        );
        let refused = load_running(&shared, &StartupFileStore::default())
            .err()
            .expect("shared address refused");
        assert!(
            refused
                .iter()
                .any(|d| d.error.code() == "config_listen_conflict"),
            "{refused:?}"
        );
        crate::fv::hit("380");
    }
}
