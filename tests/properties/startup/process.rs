// attach: tests/windows_console.rs
// Shutdown, restart, second instance, and /metrics of the real executable,
// stopped with real console input. Oracles: operations spec §3.4 and
// OPS-039, cli-v1 §1.8, metrics-v1 §1.6.
use super::*;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};

use super::pseudo_console::ConsoleProcess;
use serde_json::Value;

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }
}

fn open(port: u16) -> TcpStream {
    let stream = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), LIMIT)
        .unwrap_or_else(|error| panic!("connect {port}: {error}"));
    stream
        .set_read_timeout(Some(LIMIT))
        .unwrap_or_else(|error| panic!("timeout: {error}"));
    stream
}

fn frame(id: u64) -> [u8; 250] {
    let mut frame = [0; 250];
    let text = format!("ID:{id}");
    frame[..text.len()].copy_from_slice(text.as_bytes());
    frame
}

/// A peer that waits for its counterpart under `id`.
fn peer(fixture: &Fixture, server: bool, id: u64) -> TcpStream {
    let mut stream = open(fixture.ports[if server { 3 } else { 2 }]);
    if !server {
        let mut greeting = [0; 12];
        stream
            .read_exact(&mut greeting)
            .unwrap_or_else(|error| panic!("greeting: {error}"));
    }
    stream
        .write_all(&frame(id))
        .unwrap_or_else(|error| panic!("request: {error}"));
    stream
}

fn carries(from: &mut TcpStream, to: &mut TcpStream) {
    from.write_all(b"bytes")
        .unwrap_or_else(|error| panic!("relay write: {error}"));
    let mut bytes = [0; 5];
    to.read_exact(&mut bytes)
        .unwrap_or_else(|error| panic!("relay read: {error}"));
    assert_eq!(&bytes, b"bytes");
}

fn log_of(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

fn log(fixture: &Fixture) -> Vec<Value> {
    log_of(&fixture.config.with_file_name("stdout.log"))
}

fn wait_until(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + LIMIT;
    while !ready() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn count(fixture: &Fixture, event: &str) -> usize {
    log(fixture)
        .iter()
        .filter(|line| line["event"] == event)
        .count()
}

/// The first number that follows `"name":` in the summary.
fn number(body: &str, name: &str) -> u64 {
    let (_, rest) = body
        .split_once(&format!("\"{name}\":"))
        .unwrap_or_else(|| panic!("no {name}: {body}"));
    rest.chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap_or_else(|error| panic!("{name}: {error}: {body}"))
}

fn wait_counts(fixture: &Fixture, admin: &Admin, waiting: u64, active: u64) {
    wait_until(&format!("waiting {waiting} active {active}"), || {
        let body = fixture.query(admin, "/api/v1/summary").body;
        number(&body, "waiting") == waiting && number(&body, "active") == active
    });
}

fn ready(name: &str, grace: u64) -> (Fixture, ConsoleProcess) {
    let fixture = Fixture::new(name, grace);
    let mut process = <ConsoleProcess as ServerProcess>::start(&fixture.config);
    fixture.wait_ready(&mut process);
    (fixture, process)
}

fn exited(process: &mut ConsoleProcess, limit: Duration) -> i32 {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(code) = process.try_wait() {
            return code;
        }
        assert!(Instant::now() < deadline, "no exit: {}", process.text());
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Every peer sees the end of its connection.
fn assert_ended(stream: &mut TcpStream) {
    let mut byte = [0];
    match stream.read(&mut byte) {
        Ok(0) => {}
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            ) => {}
        other => panic!("connection still open: {other:?}"),
    }
}

fn assert_stopped(fixture: &Fixture) {
    let lines = log(fixture);
    assert_eq!(
        lines.last().expect("log")["event"],
        "server_stopped",
        "{lines:?}"
    );
    for port in fixture.ports {
        TcpListener::bind(("127.0.0.1", port))
            .unwrap_or_else(|error| panic!("port {port} not released: {error}"));
    }
}

/// FV-163: a second process with the same addresses fails while the first one
/// keeps every waiting registration and active relay.
#[test]
fn fv_startup_second_instance_leaves_the_first_untouched() {
    let mut rng = Rng(0x5eed_0163);
    let rounds = if crate::fv::extended() { 8 } else { 3 };
    for round in 0..rounds {
        // Round 0 has both kinds; later rounds may miss one.
        let (waiting, active) = if round == 0 {
            (2, 2)
        } else {
            (rng.below(3), rng.below(3))
        };
        let (fixture, mut first) = ready("fv-second", 60);
        let admin = fixture.login();
        let mut pairs: Vec<_> = (0..active)
            .map(|index| RelayPair::start(&fixture, &(5000 + index).to_string()))
            .collect();
        let mut waiters: Vec<_> = (0..waiting)
            .map(|index| {
                let server = rng.below(2) == 0;
                (server, 6000 + index, peer(&fixture, server, 6000 + index))
            })
            .collect();
        wait_counts(&fixture, &admin, waiting, active);

        let text = std::fs::read_to_string(&fixture.config).expect("config");
        let copy = fixture.config.with_file_name("second.toml");
        std::fs::write(&copy, text.replace("stdout.log", "second.log")).expect("second config");
        let mut second = Command::new(BIN)
            .args(["serve", "--config"])
            .arg(&copy)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("second instance");
        let deadline = Instant::now() + LIMIT;
        let status = loop {
            if let Some(status) = second.try_wait().expect("state") {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = second.kill();
                panic!("second instance kept running");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(status.code(), Some(4));
        let lines = log_of(&fixture.config.with_file_name("second.log"));
        assert!(!lines.iter().any(|line| line["event"] == "server_ready"));
        assert!(
            lines
                .iter()
                .any(|line| line["reason"] == "listener_bind_failed"),
            "{lines:?}"
        );

        assert_eq!(first.try_wait(), None, "first instance stopped");
        wait_counts(&fixture, &admin, waiting, active);
        for pair in &mut pairs {
            pair.transfer();
        }
        for (server, id, stream) in &mut waiters {
            let mut other = peer(&fixture, !*server, *id);
            // The greeting of a waiting viewer was already read by `peer`.
            carries(&mut other, stream);
            carries(stream, &mut other);
        }
        crate::fv::hit(if waiting > 0 && active > 0 {
            "163 163/B1"
        } else {
            "163"
        });
    }
}

/// FV-164: a restart on the same addresses has no registration or usage from
/// before, so the same relay ids start over.
#[test]
fn fv_startup_restart_restores_nothing() {
    let mut rng = Rng(0x5eed_0164);
    let rounds = if crate::fv::extended() { 6 } else { 2 };
    for _ in 0..rounds {
        let waiting = 1 + rng.below(3);
        let active = 1 + rng.below(2);
        let (fixture, mut first) = ready("fv-restart", 0);
        let admin = fixture.login();
        let pairs: Vec<_> = (0..active)
            .map(|index| RelayPair::start(&fixture, &(7000 + index).to_string()))
            .collect();
        let waiters: Vec<_> = (0..waiting)
            .map(|index| {
                let server = rng.below(2) == 0;
                (server, 8000 + index, peer(&fixture, server, 8000 + index))
            })
            .collect();
        wait_counts(&fixture, &admin, waiting, active);
        first.request_stop();
        assert_eq!(exited(&mut first, LIMIT), 0);
        assert_stopped(&fixture);
        drop((first, pairs));

        let mut second = <ConsoleProcess as ServerProcess>::start(&fixture.config);
        fixture.wait_ready(&mut second);
        let admin = fixture.login();
        let summary = fixture.query(&admin, "/api/v1/summary").body;
        for key in ["waiting", "active", "handshaking", "target_connecting"] {
            assert_eq!(number(&summary, key), 0, "{summary}");
        }
        let usage = summary
            .split_once("\"relay_connections\":")
            .expect("relay usage")
            .1;
        assert_eq!(number(usage, "current"), 0, "{summary}");
        for path in [
            "/api/v1/waiting",
            "/api/v1/sessions",
            "/api/v1/closed-sessions",
        ] {
            let reply = fixture.query(&admin, path);
            assert!(reply.body.contains("\"items\":[]"), "{}", reply.body);
        }
        // The counterpart of an old registration now waits by itself.
        let fresh: Vec<_> = waiters
            .iter()
            .map(|(server, id, _)| peer(&fixture, !server, *id))
            .collect();
        wait_counts(&fixture, &admin, waiting, 0);
        let mut again = RelayPair::start(&fixture, "7000");
        again.transfer();
        wait_counts(&fixture, &admin, waiting, 1);
        crate::fv::hit("164 164/B1");
        second.request_stop();
        assert_eq!(exited(&mut second, LIMIT), 0);
        drop(fresh);
    }
}

/// FV-161, FV-174, FV-179: ready means every port accepts; during grace the
/// management and status listeners answer while any relay is open; and the
/// process ends with the last relay, long before G.
#[test]
fn fv_startup_grace_serves_until_the_last_owner_then_exits() {
    let mut rng = Rng(0x5eed_0179);
    let rounds = if crate::fv::extended() { 8 } else { 3 };
    for round in 0..rounds {
        let relays = if round == 0 { 0 } else { 1 + rng.below(3) };
        let (fixture, mut process) = ready("fv-drain", 60);
        for port in fixture.ports {
            drop(open(port));
        }
        crate::fv::hit("161");
        let admin = fixture.login();
        let mut pairs: Vec<_> = (0..relays)
            .map(|index| RelayPair::start(&fixture, &(9000 + index).to_string()))
            .collect();
        process.request_stop();
        wait_until("shutdown_started", || {
            count(&fixture, "shutdown_started") == 1
        });
        while !pairs.is_empty() {
            let open_relays = pairs.len() as u64;
            wait_until("summary of open relays", || {
                let reply = fixture.query(&admin, "/api/v1/summary");
                assert_eq!(reply.status, 200, "{}", reply.body);
                number(&reply.body, "active") == open_relays
            });
            let live = shutdown::send(fixture.ports[1], "GET", "/livez", &[], "");
            assert_eq!(live.status, 200);
            let readiness = shutdown::send(fixture.ports[1], "GET", "/readyz", &[], "");
            assert_eq!(readiness.status, 503);
            assert!(
                readiness.body.contains("\"shutting_down\""),
                "{}",
                readiness.body
            );
            for pair in &mut pairs {
                pair.transfer();
            }
            assert_eq!(process.try_wait(), None);
            crate::fv::hit(if open_relays == 1 {
                "179 179/B1"
            } else {
                "179"
            });
            let index = rng.below(open_relays) as usize;
            pairs.swap_remove(index).finish();
        }
        assert_eq!(exited(&mut process, LIMIT), 0);
        assert_eq!(count(&fixture, "shutdown_forced"), 0);
        assert_stopped(&fixture);
        crate::fv::hit(if relays == 0 { "174 174/B1" } else { "174" });
    }
}

fn set_waiting_limit(fixture: &Fixture, original: &str, limit: u32) {
    std::fs::write(
        &fixture.config,
        format!("{original}\n[limits]\nwaiting = {limit}\n"),
    )
    .expect("rewrite config");
}

/// FV-176, FV-180: a second request during grace ends the process at once with
/// every relay closed, nothing bound, and no reload after the shutdown began.
#[test]
fn fv_startup_second_request_leaves_nothing_behind() {
    let mut rng = Rng(0x5eed_0176);
    let rounds = if crate::fv::extended() { 6 } else { 2 };
    for round in 0..rounds {
        let active = 1 + rng.below(3);
        let waiting = rng.below(3);
        let (fixture, mut process) = ready("fv-force", 60);
        let original = std::fs::read_to_string(&fixture.config).expect("config");
        let admin = fixture.login();
        let mut pairs: Vec<_> = (0..active)
            .map(|index| RelayPair::start(&fixture, &(11_000 + index).to_string()))
            .collect();
        let mut waiters: Vec<_> = (0..waiting)
            .map(|index| peer(&fixture, true, 12_000 + index))
            .collect();
        wait_counts(&fixture, &admin, waiting, active);
        // The watcher is live before the shutdown.
        if round == 0 {
            set_waiting_limit(&fixture, &original, 7);
            wait_until("reload before shutdown", || {
                count(&fixture, "reload_applied") == 1
            });
        }
        process.request_stop();
        wait_until("shutdown_started", || {
            count(&fixture, "shutdown_started") == 1
        });
        pairs.iter_mut().for_each(RelayPair::transfer);
        assert_eq!(process.try_wait(), None);
        if round == 0 {
            let before = count(&fixture, "reload_change_detected");
            set_waiting_limit(&fixture, &original, 9);
            // Longer than the settle time of 2 s and the poll time of 5 s.
            std::thread::sleep(Duration::from_secs(6));
            assert_eq!(count(&fixture, "reload_applied"), 1);
            assert_eq!(count(&fixture, "reload_change_detected"), before);
            pairs.iter_mut().for_each(RelayPair::transfer);
        }
        let began = Instant::now();
        process.request_stop();
        assert_eq!(exited(&mut process, Duration::from_secs(10)), 0);
        assert!(began.elapsed() < Duration::from_secs(10));
        for pair in &mut pairs {
            assert_ended(&mut pair.viewer);
            assert_ended(&mut pair.server);
        }
        waiters.iter_mut().for_each(assert_ended);
        let lines = log(&fixture);
        let closed = lines
            .iter()
            .filter(|line| line["event"] == "session_closed")
            .count();
        assert_eq!(closed as u64, active, "{lines:?}");
        assert!(
            lines
                .iter()
                .filter(|line| line["event"] == "session_closed")
                .all(|line| line["close_cause"] == "server_shutdown")
        );
        assert_stopped(&fixture);
        crate::fv::hit("176 180");
    }
}

/// FV-381: `/metrics` exists only when the start turned it on, answers GET
/// only, and a later file edit changes neither.
#[test]
fn fv_startup_metrics_path_is_fixed_at_start() {
    let mut rng = Rng(0x5eed_0381);
    let rounds = if crate::fv::extended() { 6 } else { 2 };
    for round in 0..rounds {
        let enabled = round % 2 == 0;
        let fixture = Fixture::new("fv-metrics", 0);
        let original = std::fs::read_to_string(&fixture.config).expect("config");
        let with = |on: bool| format!("{original}\n[metrics]\nenabled = {on}\n");
        std::fs::write(&fixture.config, with(enabled)).expect("metrics config");
        let mut process = <ConsoleProcess as ServerProcess>::start(&fixture.config);
        fixture.wait_ready(&mut process);
        let check = |method: &str| {
            let reply = shutdown::send(fixture.ports[1], method, "/metrics", &[], "");
            let expected = match (enabled, method) {
                (false, _) => 404,
                (true, "GET") => 200,
                (true, _) => 405,
            };
            assert_eq!(reply.status, expected, "enabled {enabled} {method}");
            if method != "HEAD" {
                match expected {
                    200 => assert!(reply.body.starts_with("# "), "{}", reply.body),
                    404 => assert!(reply.body.contains("\"not_found\""), "{}", reply.body),
                    _ => assert!(
                        reply.body.contains("\"method_not_allowed\""),
                        "{}",
                        reply.body
                    ),
                }
            }
        };
        const METHODS: [&str; 6] = ["GET", "HEAD", "POST", "PUT", "DELETE", "OPTIONS"];
        for method in METHODS {
            check(method);
            crate::fv::hit("381");
        }
        std::fs::write(&fixture.config, with(!enabled)).expect("toggle metrics");
        wait_until("restart-required reload", || {
            count(&fixture, "reload_restart_required") >= 1
        });
        for _ in 0..4 {
            check(METHODS[rng.below(6) as usize]);
            crate::fv::hit("381");
        }
        // The status routes are not the management listener's.
        for path in ["/livez", "/readyz", "/metrics"] {
            let reply = shutdown::send(fixture.ports[0], "GET", path, &[], "");
            assert!(
                !reply.body.contains("\"alive\"")
                    && !reply.body.contains("\"ready\"")
                    && !reply.body.starts_with("# "),
                "management answered {path}: {}",
                reply.body
            );
            crate::fv::hit("380");
        }
        process.request_stop();
        assert_eq!(exited(&mut process, LIMIT), 0);
    }
}
