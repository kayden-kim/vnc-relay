// attach: tests/windows_console.rs
//! Generated edits against real server processes: recovery across a restart
//! (FV-370, FV-255) and the shutdown grace (FV-259).

use super::*;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};

use aws_lc_rs::digest::{SHA256, digest};
use serde_json::{Value, json};
use vnc_relay_testkit::loopback;

const CONFIG: &str = "/api/v1/config";

/// Editable keys with a generated range inside the contract range.
const EDIT: [(&str, u64, u64); 3] = [
    ("limits.waiting", 10, 100),
    ("keepalive.tcp_probes", 1, 20),
    ("keepalive.ws_ping_secs", 5, 300),
];

/// Restart-required keys that need no other listener or file.
const RESTART: [(&str, u64, u64); 3] = [
    ("dashboard.poll_secs", 1, 60),
    ("recent_closed.max_entries", 0, 10_000),
    ("management.session.idle_secs", 300, 28_800),
];

/// The whole file, so that an edit has one exact expected result.
#[derive(Clone, Copy)]
struct ConfigText<'a> {
    original: &'a str,
    config_edit: bool,
    restart: [u64; 3],
    edit: [u64; 3],
    note: u64,
}

impl<'a> ConfigText<'a> {
    fn new(original: &'a str) -> Self {
        Self {
            original,
            config_edit: true,
            restart: [2, 100, 1800],
            edit: [50, 6, 30],
            note: 0,
        }
    }

    /// The long settle time keeps the file watcher out of every case.
    fn text(&self) -> String {
        let [poll, closed, idle] = self.restart;
        let [waiting, probes, ping] = self.edit;
        let management = format!("[management]\nconfig_edit = {}\n", self.config_edit);
        let mut text = self.original.replace("[management]\n", &management);
        text.push_str(&format!(
            "[dashboard]\npoll_secs = {poll}\n[recent_closed]\nmax_entries = {closed}\n\
             [management.session]\nidle_secs = {idle}\n[limits]\nwaiting = {waiting}\n\
             [keepalive]\ntcp_probes = {probes}\nws_ping_secs = {ping}\n\
             [reload]\nsettle_secs = 60\npoll_secs = 600\n# external edit {}\n",
            self.note
        ));
        text
    }

    fn revision(&self) -> String {
        sha(self.text().as_bytes())
    }
}

/// Contract revision (management-api-v1 §1.13), computed apart from the store.
fn sha(bytes: &[u8]) -> String {
    let hex: String = digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("sha256:{hex}")
}

fn draw(state: &mut u64, low: u64, high: u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    low + *state % (high - low + 1)
}

/// A value of the range other than `current`.
fn other(state: &mut u64, low: u64, high: u64, current: u64) -> u64 {
    match draw(state, low, high) {
        value if value != current => value,
        value if value == high => low,
        value => value + 1,
    }
}

fn read_config(fixture: &Fixture) -> Vec<u8> {
    fs::read(&fixture.config).unwrap_or_else(|error| panic!("read configuration: {error}"))
}

fn write_config(fixture: &Fixture, text: &str) {
    fs::write(&fixture.config, text).unwrap_or_else(|error| panic!("write configuration: {error}"));
}

fn original_text(fixture: &Fixture) -> String {
    String::from_utf8(read_config(fixture))
        .unwrap_or_else(|error| panic!("configuration text: {error}"))
}

fn start(fixture: &Fixture) -> pseudo_console::ConsoleProcess {
    let mut process = <pseudo_console::ConsoleProcess as ServerProcess>::start(&fixture.config);
    fixture.wait_ready(&mut process);
    process
}

fn parsed(reply: &Reply, status: u16) -> Value {
    assert_eq!(reply.status, status, "{}", reply.body);
    serde_json::from_str(&reply.body)
        .unwrap_or_else(|error| panic!("JSON: {error}: {}", reply.body))
}

fn running(view: &Value, key: &str) -> u64 {
    view["items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["key"] == key))
        .and_then(|item| item["value"].as_u64())
        .unwrap_or_else(|| panic!("{key}: {view}"))
}

fn patch_body(revision: &str, key: &str, value: u64) -> String {
    json!({"revision": revision, "changes": {key: value}}).to_string()
}

fn patch(fixture: &Fixture, admin: &Admin, revision: &str, key: &str, value: u64) -> Reply {
    shutdown::send(
        fixture.ports[0],
        "PATCH",
        CONFIG,
        &[
            ("Cookie", &admin.cookie),
            ("X-CSRF-Token", &admin.csrf),
            ("Content-Type", "application/json"),
        ],
        &patch_body(revision, key, value),
    )
}

fn assert_refused(reply: &Reply, status: u16, code: &str, context: &str) -> Value {
    let body = parsed(reply, status);
    assert_eq!(body["error"]["code"], code, "{context}");
    body
}

/// The file is exactly `file`, and the server runs `value` for `key`.
fn assert_state(
    fixture: &Fixture,
    admin: &Admin,
    file: &ConfigText<'_>,
    (key, value): (&str, u64),
    context: &str,
) -> Value {
    assert_eq!(read_config(fixture), file.text().into_bytes(), "{context}");
    let view = parsed(&fixture.query(admin, CONFIG), 200);
    assert_eq!(view["revision"], file.revision(), "{context}");
    assert_eq!(running(&view, key), value, "{context}");
    view
}

/// Every edit, rejection and publication of the process that has exited.
fn edit_events(fixture: &Fixture) -> Vec<Value> {
    let log = fs::read_to_string(fixture.config.with_file_name("stdout.log"))
        .unwrap_or_else(|error| panic!("read serve log: {error}"));
    log.lines()
        .filter_map(|line| {
            let line: Value = serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("log line: {error}: {line}"));
            let event = &line["event"];
            match event.as_str() {
                Some("config_edited") => {
                    assert_eq!(line["admin_account"], "alice", "{line}");
                    Some(json!([event, line["config_keys"], line["revision"]]))
                }
                Some("config_edit_rejected") => {
                    assert_eq!(line["admin_account"], "alice", "{line}");
                    Some(json!([event, line["config_keys"], line["reason"]]))
                }
                Some("reload_applied") => Some(json!([event, line["applied"], line["trigger"]])),
                _ => None,
            }
        })
        .collect()
}

/// FV-370: a real server whose edits were blocked accepts one explicit request
/// with the latest revision after the cause is gone. A switched-off editor and a
/// restart-required difference need a new process and a new login. FV-255: the
/// third cause is a rename that Windows itself refuses.
#[test]
fn fv_cfg_process_recovery_applies_one_explicit_latest_request() {
    use std::os::windows::fs::OpenOptionsExt;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Cause {
        Disabled,
        Restart,
        Write,
    }
    let causes = [Cause::Disabled, Cause::Restart, Cause::Write];
    let fixture = Fixture::new("fv-config-recovery", 1);
    let original = original_text(&fixture);
    let mut state = 0x0370_u64;
    let cases = if crate::fv::extended() { 24 } else { 6 };
    for case in 0..cases {
        let cause = causes[case % causes.len()];
        let round = case / causes.len();
        // Each cause meets a different key in each round.
        let edited = (case + round) % EDIT.len();
        let pending = round % RESTART.len();
        let (key, low, high) = EDIT[edited];
        let base = ConfigText {
            config_edit: cause != Cause::Disabled,
            ..ConfigText::new(&original)
        };
        let old = base.edit[edited];
        let value = other(&mut state, low, high, old);
        let context = format!("case {case} {cause:?} {key} {old} -> {value}");
        write_config(&fixture, &base.text());
        let mut process = start(&fixture);
        let mut admin = fixture.login();
        assert_state(&fixture, &admin, &base, (key, old), &context);
        let stale = base.revision();

        // Block. The file also changes, so the first revision becomes stale.
        let mut fixed = base;
        fixed.note = draw(&mut state, 1, 999_999);
        let (status, code, file_keys) = match cause {
            Cause::Disabled => {
                fixed.config_edit = true;
                (
                    403,
                    "config_edit_disabled",
                    json!(["management.config_edit"]),
                )
            }
            Cause::Restart => {
                let (name, low, high) = RESTART[pending];
                fixed.restart[pending] = other(&mut state, low, high, base.restart[pending]);
                (409, "config_restart_pending", json!([name]))
            }
            Cause::Write => (500, "config_write_failed", json!([])),
        };
        write_config(&fixture, &fixed.text());
        let latest = fixed.revision();
        // Reads and writes stay shared; replacing the file does not.
        let held = (cause == Cause::Write).then(|| {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(1 | 2)
                .open(&fixture.config)
                .unwrap_or_else(|error| panic!("hold configuration: {error}"))
        });
        let attempts = draw(&mut state, 1, 3);
        for _ in 0..attempts {
            let reply = patch(&fixture, &admin, &latest, key, value);
            let body = assert_refused(&reply, status, code, &context);
            if cause == Cause::Restart {
                assert_eq!(body["error"]["config_keys"], file_keys, "{context}");
            }
            let view = assert_state(&fixture, &admin, &fixed, (key, old), &context);
            assert_eq!(view["edit_enabled"], base.config_edit, "{context}");
            assert_eq!(view["file"]["config_keys"], file_keys, "{context}");
        }
        let dir = fixture
            .config
            .parent()
            .unwrap_or_else(|| panic!("{context}: no configuration directory"));
        let temporary = fs::read_dir(dir)
            .unwrap_or_else(|error| panic!("{context}: {error}"))
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(temporary, 0, "{context}");
        drop(held);
        let rejected = |reason: &str| json!(["config_edit_rejected", [key], reason]);
        let mut events: Vec<Value> = (0..attempts).map(|_| rejected(code)).collect();

        if cause != Cause::Write {
            process.request_stop();
            wait_success(&mut process);
            assert_eq!(edit_events(&fixture), events, "{context}");
            events.clear();
            process = start(&fixture);
            let former = std::mem::replace(&mut admin, fixture.login());
            assert_ne!(former.cookie, admin.cookie, "{context}");
            assert_unauthenticated(fixture.query(&former, CONFIG));
            assert_unauthenticated(patch(&fixture, &former, &latest, key, value));
        }

        // Removing the cause applies nothing by itself.
        let view = assert_state(&fixture, &admin, &fixed, (key, old), &context);
        assert_eq!(view["edit_enabled"], true, "{context}");
        assert_eq!(view["file"]["state"], "in_effect", "{context}");
        assert_eq!(view["last_reload"], Value::Null, "{context}");
        for ((name, ..), expected) in RESTART.iter().zip(fixed.restart) {
            assert_eq!(running(&view, name), expected, "{context}: {name}");
        }
        let reply = patch(&fixture, &admin, &stale, key, value);
        assert_refused(&reply, 409, "config_conflict", &context);
        assert_state(&fixture, &admin, &fixed, (key, old), &context);

        // One explicit request with the latest revision, then the same bytes again.
        let mut edit = fixed;
        edit.edit[edited] = value;
        let applied = parsed(&patch(&fixture, &admin, &latest, key, value), 200);
        assert_eq!(applied["applied"], json!([key]), "{context}");
        assert_eq!(applied["revision"], edit.revision(), "{context}");
        let view = assert_state(&fixture, &admin, &edit, (key, value), &context);
        assert_eq!(view["file"]["state"], "in_effect", "{context}");
        let reply = patch(&fixture, &admin, &latest, key, value);
        assert_refused(&reply, 409, "config_conflict", &context);
        assert_state(&fixture, &admin, &edit, (key, value), &context);

        process.request_stop();
        wait_success(&mut process);
        events.extend([
            rejected("config_conflict"),
            json!(["reload_applied", [key], "config_edit"]),
            json!(["config_edited", [key], edit.revision()]),
            rejected("config_conflict"),
        ]);
        assert_eq!(edit_events(&fixture), events, "{context}");
        assert_eq!(read_config(&fixture), edit.text().into_bytes(), "{context}");
        match cause {
            Cause::Write => crate::fv::hit("370 255 255/B1"),
            Cause::Restart | Cause::Disabled => crate::fv::hit("370 371"),
        }
    }
}

fn wait_grace(fixture: &Fixture, admin: &Admin) {
    let deadline = Instant::now() + LIMIT;
    while parsed(&fixture.query(admin, "/api/v1/summary"), 200)["server"]["state"]
        != "shutdown_grace"
    {
        assert!(Instant::now() < deadline, "grace did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn fv_cfg_grace_process_keeps_applying_edits() {
    let fixture = Fixture::new("fv-config-grace", 60);
    let original = original_text(&fixture);
    write_config(
        &fixture,
        &original.replace("[management]\n", "[management]\nconfig_edit = true\n"),
    );
    let mut process = start(&fixture);
    let admin = fixture.login();
    let mut keeper = RelayPair::start(&fixture, "45000");
    process.request_stop();
    wait_grace(&fixture, &admin);
    let keys = [
        ("timeouts.close_secs", 2, 60),
        ("keepalive.tcp_probes", 1, 20),
        ("limits.waiting", 10, 100),
        ("keepalive.ws_ping_secs", 5, 300),
    ];
    let mut state = 0x0259_u64;
    let cases = if crate::fv::extended() { 60 } else { 12 };
    for case in 0..cases {
        let (key, low, high) = keys[case % keys.len()];
        let view = parsed(&fixture.query(&admin, CONFIG), 200);
        let value = other(&mut state, low, high, running(&view, key));
        let revision = view["revision"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: {view}"));
        let applied = parsed(&patch(&fixture, &admin, revision, key, value), 200);
        assert_eq!(applied["applied"], json!([key]), "case {case}");
        let after = parsed(&fixture.query(&admin, CONFIG), 200);
        assert_eq!(running(&after, key), value, "case {case}");
        assert_eq!(after["revision"], applied["revision"], "case {case}");
        assert_eq!(after["file"]["state"], "in_effect", "case {case}");
        assert_eq!(
            parsed(&fixture.query(&admin, "/api/v1/summary"), 200)["server"]["state"],
            "shutdown_grace",
            "case {case}"
        );
        keeper.transfer();
        crate::fv::hit("259");
    }
    let saved = read_config(&fixture);
    keeper.finish();
    let (code, transcript) = wait_exit(&mut process);
    assert_eq!(code, 0, "{transcript}");
    assert_eq!(
        read_config(&fixture),
        saved,
        "nothing is written after the server has stopped"
    );
}

/// One request whose connection the stopping server may cut: `None` without a
/// complete answer.
fn exchange(
    mut stream: TcpStream,
    admin: &Admin,
    method: &str,
    body: &str,
) -> Option<(u16, Value)> {
    let request = format!(
        "{method} {CONFIG} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nCookie: {}\r\n\
         X-CSRF-Token: {}\r\n\r\n{body}",
        body.len(),
        admin.cookie,
        admin.csrf
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).ok()?;
    let (head, body) = raw.split_once("\r\n\r\n")?;
    let status = head.split_whitespace().nth(1)?.parse().ok()?;
    Some((status, serde_json::from_str(body).ok()?))
}

/// How the last edit of a server that stops under load ended.
enum LastEdit {
    /// The listener was gone before the request was sent.
    Unsent,
    /// Sent, but the process ended without an answer. It may have been applied.
    Cut(String),
    /// Answered `internal`: it must not have been applied.
    Refused,
}

/// FV-259: edits race the real end of the process. Whatever reached the file was
/// also logged before `server_stopped`, which the log sink never passes.
#[test]
fn fv_cfg_process_end_leaves_no_unlogged_edit() {
    let fixture = Fixture::new("fv-config-close", 60);
    let original = original_text(&fixture);
    let base = ConfigText::new(&original);
    let (key, low, high) = EDIT[0];
    let port = fixture.ports[0];
    let mut state = 0x0259_0001_u64;
    let rounds = if crate::fv::extended() { 16 } else { 4 };
    for round in 0..rounds {
        write_config(&fixture, &base.text());
        let mut process = start(&fixture);
        let admin = fixture.login();
        let mut keeper = RelayPair::start(&fixture, "45000");
        process.request_stop();
        wait_grace(&fixture, &admin);
        let delay = Duration::from_millis(draw(&mut state, 0, 40));
        let mut seed = draw(&mut state, 1, u64::from(u32::MAX));
        let answered = AtomicUsize::new(0);
        // A failed assertion below waits for these threads, and the grace limit
        // ends them together with the server.
        let (edits, last) = std::thread::scope(|scope| {
            let writer = scope.spawn(|| {
                let mut file = base;
                let mut edits = Vec::new();
                loop {
                    let value = other(&mut seed, low, high, file.edit[0]);
                    let body = patch_body(&file.revision(), key, value);
                    file.edit[0] = value;
                    let Ok(stream) = loopback::connect(port, LIMIT) else {
                        return (edits, LastEdit::Unsent);
                    };
                    let Some((status, reply)) = exchange(stream, &admin, "PATCH", &body) else {
                        return (edits, LastEdit::Cut(file.revision()));
                    };
                    if status == 500 && reply["error"]["code"] == "internal" {
                        return (edits, LastEdit::Refused);
                    }
                    assert_eq!(status, 200, "round {round}: {reply}");
                    assert_eq!(reply["revision"], file.revision(), "round {round}");
                    edits.push(file.revision());
                    answered.fetch_add(1, Ordering::SeqCst);
                }
            });
            // Queries take the same lock, so an edit is usually waiting for it.
            for _ in 0..3 {
                scope.spawn(|| {
                    while let Ok(stream) = loopback::connect(port, LIMIT)
                        && exchange(stream, &admin, "GET", "").is_some()
                    {}
                });
            }
            let deadline = Instant::now() + LIMIT;
            while answered.load(Ordering::SeqCst) < 2 {
                assert!(Instant::now() < deadline, "round {round}: no edit in grace");
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(delay);
            keeper.finish();
            wait_success(&mut process);
            writer
                .join()
                .unwrap_or_else(|_| panic!("round {round}: writer failed"))
        });
        let logged: Vec<Value> = edit_events(&fixture)
            .into_iter()
            .filter(|event| event[0] == "config_edited")
            .map(|event| event[2].clone())
            .collect();
        let mut expected = edits;
        // The commit can precede a lost response, but an unsent or refused
        // edit can never be the source of an extra file revision.
        if let LastEdit::Cut(revision) = last
            && logged.len() > expected.len()
        {
            expected.push(revision);
        }
        assert_eq!(json!(logged), json!(expected), "round {round}");
        assert_eq!(
            Some(sha(&read_config(&fixture))),
            expected.pop(),
            "round {round}: the file holds an edit that was never logged"
        );
        assert_graceful_log(&fixture);
        crate::fv::hit("259");
    }
}
