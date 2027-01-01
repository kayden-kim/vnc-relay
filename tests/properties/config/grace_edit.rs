// attach: tests/windows_console.rs
//! Generated edits against a real server process inside its shutdown grace
//! (FV-259, the edit path that stays open).

use super::*;

/// spec: operations.md:OPS-043 partial
#[test]
fn fv_cfg_grace_process_keeps_applying_edits() {
    let fixture = Fixture::new("fv-config-grace", 60);
    let original = std::fs::read_to_string(&fixture.config)
        .unwrap_or_else(|error| panic!("read configuration: {error}"));
    std::fs::write(
        &fixture.config,
        original.replace("[management]\n", "[management]\nconfig_edit = true\n"),
    )
    .unwrap_or_else(|error| panic!("enable edits: {error}"));
    let mut process = <pseudo_console::ConsoleProcess as ServerProcess>::start(&fixture.config);
    fixture.wait_ready(&mut process);
    let admin = fixture.login();
    let mut keeper = RelayPair::start(&fixture, "45000");
    ServerProcess::request_stop(&mut process);
    let json = |reply: Reply| -> serde_json::Value {
        assert_eq!(reply.status, 200, "{}", reply.body);
        serde_json::from_str(&reply.body)
            .unwrap_or_else(|error| panic!("JSON: {error}: {}", reply.body))
    };
    let deadline = Instant::now() + LIMIT;
    while json(fixture.query(&admin, "/api/v1/summary"))["server"]["state"] != "shutdown_grace" {
        assert!(Instant::now() < deadline, "grace did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    let keys = [
        ("timeouts.close_secs", 2, 60),
        ("keepalive.tcp_probes", 1, 20),
        ("limits.waiting", 10, 100),
        ("keepalive.ws_ping_secs", 5, 300),
    ];
    let mut state = 0x0259_u64;
    let cases = if crate::fv::extended() { 60 } else { 12 };
    for case in 0..cases {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let (key, low, high) = keys[case % keys.len()];
        let view = json(fixture.query(&admin, "/api/v1/config"));
        let value_of = |view: &serde_json::Value| {
            view["items"]
                .as_array()
                .and_then(|items| items.iter().find(|item| item["key"] == key))
                .and_then(|item| item["value"].as_u64())
                .unwrap_or_else(|| panic!("case {case}: {key}: {view}"))
        };
        let current = value_of(&view);
        let mut value = low + state % (high - low + 1);
        if value == current {
            value = if value == high { low } else { value + 1 };
        }
        let body = serde_json::json!({
            "revision": view["revision"], "changes": {key: value}
        })
        .to_string();
        let applied = json(shutdown::send(
            fixture.ports[0],
            "PATCH",
            "/api/v1/config",
            &[
                ("Cookie", &admin.cookie),
                ("X-CSRF-Token", &admin.csrf),
                ("Content-Type", "application/json"),
            ],
            &body,
        ));
        assert_eq!(applied["applied"], serde_json::json!([key]), "case {case}");
        let after = json(fixture.query(&admin, "/api/v1/config"));
        assert_eq!(value_of(&after), value, "case {case}");
        assert_eq!(after["revision"], applied["revision"], "case {case}");
        assert_eq!(after["file"]["state"], "in_effect", "case {case}");
        assert_eq!(
            json(fixture.query(&admin, "/api/v1/summary"))["server"]["state"],
            "shutdown_grace",
            "case {case}"
        );
        keeper.transfer();
        crate::fv::hit("259");
    }
    let saved = std::fs::read(&fixture.config)
        .unwrap_or_else(|error| panic!("read edited configuration: {error}"));
    keeper.finish();
    let (code, transcript) = wait_exit(&mut process);
    assert_eq!(code, 0, "{transcript}");
    assert_eq!(
        std::fs::read(&fixture.config).ok(),
        Some(saved),
        "nothing is written after the server has stopped"
    );
}
