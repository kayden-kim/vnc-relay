// attach: tests/windows_console.rs
//! G across saved changes, over the real process, its console stop request and
//! the settings API (FV-239). Expected values come from operations.md OPS-050
//! and ops-info-v2 §1.12. The edits that stay possible in the grace period are
//! FV-259 in `config/grace_edit.rs`.

use serde_json::{Value, json};

use super::pseudo_console::ConsoleProcess;
use super::*;

const G_KEY: &str = "timeouts.shutdown_grace_secs";
const E_KEY: &str = "timeouts.close_secs";

struct Server {
    // Dropped first: the process holds the files of the fixture.
    process: ConsoleProcess,
    fixture: Fixture,
    admin: Admin,
}

impl Server {
    fn start(name: &str, grace_secs: u64) -> Self {
        let fixture = Fixture::new(name, grace_secs);
        let text = std::fs::read_to_string(&fixture.config)
            .unwrap_or_else(|error| panic!("read configuration: {error}"));
        std::fs::write(
            &fixture.config,
            text.replace("[management]\n", "[management]\nconfig_edit = true\n"),
        )
        .unwrap_or_else(|error| panic!("enable edits: {error}"));
        let mut process = ConsoleProcess::start(&fixture.config);
        fixture.wait_ready(&mut process);
        let admin = fixture.login();
        Self {
            process,
            fixture,
            admin,
        }
    }

    fn config(&self) -> Value {
        json_of(&self.fixture.query(&self.admin, "/api/v1/config"))
    }

    /// Saves `changes` and returns once every one of them is in effect.
    fn save(&self, changes: &Value) {
        let body = json!({"revision": self.config()["revision"], "changes": changes});
        let reply = shutdown::send(
            self.fixture.ports[0],
            "PATCH",
            "/api/v1/config",
            &[
                ("Cookie", &self.admin.cookie),
                ("X-CSRF-Token", &self.admin.csrf),
                ("Content-Type", "application/json"),
            ],
            &body.to_string(),
        );
        assert_eq!(json_of(&reply)["result"], "applied", "{changes}");
        let view = self.config();
        let items = view["items"]
            .as_array()
            .unwrap_or_else(|| panic!("items: {view}"));
        for (key, value) in changes
            .as_object()
            .unwrap_or_else(|| panic!("changes: {changes}"))
        {
            let item = items.iter().find(|item| item["key"] == **key);
            assert_eq!(item.map(|item| &item["value"]), Some(value), "{key}");
        }
    }

    /// Complete log lines so far.
    fn events(&self) -> Vec<Value> {
        std::fs::read_to_string(self.fixture.config.with_file_name("stdout.log"))
            .unwrap_or_else(|error| panic!("log: {error}"))
            .split_inclusive('\n')
            .filter(|line| line.ends_with('\n'))
            .map(|line| {
                serde_json::from_str(line).unwrap_or_else(|error| panic!("{error}: {line}"))
            })
            .collect()
    }

    fn wait_event(&self, name: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + LIMIT;
        loop {
            let events = self.events();
            if let Some(event) = events
                .iter()
                .find(|event| event["event"] == name && wanted(event))
            {
                return event.clone();
            }
            assert!(Instant::now() < deadline, "no {name}: {events:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn position(&self, name: &str) -> Option<usize> {
        self.events()
            .iter()
            .rposition(|event| event["event"] == name)
    }

    /// Requests the stop. The grace period that starts must be `grace_secs`.
    fn stop(&mut self, grace_secs: u64) -> Value {
        self.process.request_stop();
        let started = self.wait_event("shutdown_started", |_| true);
        assert_eq!(started["grace_secs"], grace_secs, "{started}");
        started
    }

    fn assert_exited(&mut self) {
        let (code, transcript) = wait_exit(&mut self.process);
        assert_eq!(code, 0, "{transcript}");
    }
}

fn json_of(reply: &Reply) -> Value {
    assert_eq!(reply.status, 200, "{}", reply.body);
    serde_json::from_str(&reply.body).unwrap_or_else(|error| panic!("{error}: {}", reply.body))
}

/// Milliseconds of the day of the `ts` of an event, `…Thh:mm:ss.sssZ`.
fn day_millis(event: &Value) -> u64 {
    let ts = event["ts"].as_str().unwrap_or_default();
    let clock = ts
        .split_once('T')
        .and_then(|(_, clock)| clock.strip_suffix('Z'))
        .unwrap_or_else(|| panic!("time: {event}"));
    let digits: Vec<u64> = clock
        .split([':', '.'])
        .map(|part| {
            part.parse()
                .unwrap_or_else(|error| panic!("{error}: {event}"))
        })
        .collect();
    let [hours, minutes, seconds, millis] = digits[..] else {
        panic!("time: {event}");
    };
    ((hours * 60 + minutes) * 60 + seconds) * 1000 + millis
}

/// Raised in the grace period: the short G that was current when the stop was
/// requested still ends it.
#[test]
fn fv_exchange_saved_grace_raised_after_the_stop_does_not_extend_it() {
    const SHORT: u64 = 4;
    const LONG: u64 = 60;
    const DAY: u64 = 86_400_000;
    let mut server = Server::start("fv-grace-raised", LONG);
    let keeper = RelayPair::start(&server.fixture, "46000");
    server.save(&json!({G_KEY: SHORT}));
    let started = server.stop(SHORT);
    crate::fv::hit("239");

    server.save(&json!({G_KEY: LONG}));
    let forced = server.wait_event("shutdown_forced", |_| true);
    let elapsed = (day_millis(&forced) + DAY - day_millis(&started)) % DAY;
    // The two times are rounded down and taken just after G starts and ends.
    assert!(
        (SHORT * 1000 - 50..LONG * 1000).contains(&elapsed),
        "G {SHORT} s ended after {elapsed} ms"
    );
    if server.position("reload_applied") > server.position("shutdown_forced") {
        panic!("setup: G ended before the higher value was in effect");
    }
    assert_eq!(forced["remaining_sessions"], 1, "{forced}");
    server.assert_exited();
    drop(keeper);
    crate::fv::hit("239");
}

/// Lowered in the grace period: a session that starts to close after the change
/// runs into E, which is longer than the lower G. The grace period must outlive
/// that close, so the verdict needs no silent wait.
#[test]
fn fv_exchange_saved_grace_lowered_after_the_stop_does_not_shorten_it() {
    const LONG: u64 = 60;
    const CLOSE: u64 = 2;
    let mut server = Server::start("fv-grace-lowered", 1);
    let mut keeper = RelayPair::start(&server.fixture, "46001");
    let closing = ["46002", "46003"].map(|id| RelayPair::start(&server.fixture, id));
    server.save(&json!({G_KEY: LONG, E_KEY: CLOSE}));
    server.stop(LONG);
    crate::fv::hit("239");

    for (low, pair) in [1, 0].into_iter().zip(closing) {
        server.save(&json!({G_KEY: low}));
        pair.viewer
            .shutdown(std::net::Shutdown::Write)
            .unwrap_or_else(|error| panic!("viewer end: {error}"));
        let closed = server.wait_event("session_closed", |event| event["session_id"] == *pair.sid);
        assert_eq!(server.position("shutdown_forced"), None, "G {low}");
        assert_eq!(closed["close_cause"], "close_timeout", "G {low}: {closed}");
        assert_eq!(server.process.try_wait(), None, "G {low}");
        keeper.transfer();
        crate::fv::hit("239 239/B1");
    }
    keeper.finish();
    server.assert_exited();
    assert_eq!(server.position("shutdown_forced"), None);
}
