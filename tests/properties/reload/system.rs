// attach: tests/reload.rs
//! Start and restart rules against the real binary: warnings at start, where a
//! plaintext upgrade is served, refused legacy keys, and values that wait for
//! the next start.

use super::*;

use std::collections::BTreeSet;

fn scaled(normal: usize, extended: usize) -> usize {
    if crate::fv::extended() {
        extended
    } else {
        normal
    }
}

/// The config of one start. `ws` enables the plaintext viewer and server roles.
struct Start {
    ports: Ports,
    ws: [bool; 2],
    extra: String,
}

impl Start {
    fn text(&self) -> String {
        let p = self.ports;
        format!(
            "[admin]\naccounts_file = \"admin-accounts.toml\"\n\n[management]\nlisten = \"127.0.0.1:{}\"\n\n[status]\nlisten = \"127.0.0.1:{}\"\n\n[relay.tcp_viewer]\nenabled = true\nlisten = \"127.0.0.1:{}\"\nallow = [\"127.0.0.1\"]\n\n[relay.tcp_server]\nenabled = true\nlisten = \"127.0.0.1:{}\"\nallow = [\"127.0.0.1\"]\n\n[relay.ws]\nlisten = \"127.0.0.1:{}\"\n\n[relay.ws.viewer]\nenabled = {}\nallow = [\"127.0.0.1\"]\n\n[relay.ws.server]\nenabled = {}\nallow = [\"127.0.0.1\"]\n\n[relay.wss]\nlisten = \"127.0.0.1:{}\"\ncert_file = '{}'\nkey_file = '{}'\n\n[relay.wss.viewer]\nenabled = true\nallow = [\"127.0.0.1\"]\n\n[relay.wss.server]\nenabled = true\nallow = [\"127.0.0.1\"]\n\n[mode2]\nenabled = true\n\n[reload]\nsettle_secs = 1\npoll_secs = 5\n\n[log]\noutput = \"relay.log\"\n{}",
            p.management,
            p.status,
            p.tcp_viewer,
            p.tcp_server,
            p.ws,
            self.ws[0],
            self.ws[1],
            p.wss,
            tls_file(CERT),
            tls_file(KEY),
            self.extra,
        )
    }

    fn open_ports(&self) -> Vec<u16> {
        let p = self.ports;
        let mut open = vec![p.status, p.management, p.tcp_viewer, p.tcp_server, p.wss];
        if self.ws[0] || self.ws[1] {
            open.push(p.ws);
        }
        open
    }

    fn spawn(&self, config: &Path) -> Guard {
        let mut guard = Guard(Some(spawn(config)));
        let open = self.open_ports();
        wait_until(guard.child(), || open.iter().all(|port| connects(*port)));
        guard
    }
}

/// A TOML array of strings.
fn toml_list(items: &[&str]) -> String {
    format!("{items:?}")
}

fn events(log: &Path, name: &str) -> Vec<serde_json::Value> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter(|line| event_is(line, name))
        .map(|line| serde_json::from_str(line).unwrap_or_else(|e| panic!("{line}: {e}")))
        .collect()
}

fn text_of<'a>(event: &'a serde_json::Value, name: &str) -> &'a str {
    event[name].as_str().unwrap_or_default()
}

/// The status of the reply to a plaintext upgrade, or `None` when the listener
/// answers with something other than HTTP, closes, or stays silent.
fn plaintext_upgrade(port: u16, path: &str) -> Option<u16> {
    let mut stream = connect_from([127, 0, 0, 1], port);
    stream
        .set_read_timeout(Some(SETTLE))
        .unwrap_or_else(|error| panic!("timeout: {error}"));
    let request = String::from_utf8_lossy(&upgrade_request()).replace("/relay/viewer", path);
    if stream.write_all(request.as_bytes()).is_err() {
        return None;
    }
    let mut reply = Vec::new();
    let mut buffer = [0; 256];
    while !reply.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) => reply.extend_from_slice(&buffer[..n]),
        }
    }
    let reply = String::from_utf8_lossy(&reply);
    reply.starts_with("HTTP/1.1 ").then(|| status_of(&reply))
}

#[test]
fn fv_reload_plaintext_upgrade_is_served_only_by_an_enabled_ws_listener() {
    let _lock = lock_ports();
    for round in 0..scaled(1, 3) {
        for bits in 0..4 {
            let start = Start {
                ports: Ports::free(),
                ws: [bits & 1 != 0, bits & 2 != 0],
                extra: String::new(),
            };
            let context = format!("round {round} ws {:?}", start.ws);
            let config = setup(&format!("fv-plain-{round}-{bits}"), &start.text());
            let log = log_of(&config);
            let _guard = start.spawn(&config);
            let ports = start.ports;
            let enabled = start.ws[0] || start.ws[1];
            let warnings = events(&log, "plaintext_ws_enabled");
            assert_eq!(warnings.len(), usize::from(enabled), "{context}");
            for warning in &warnings {
                assert_eq!(text_of(warning, "listener"), "ws", "{context}");
            }
            assert_eq!(connects(ports.ws), enabled, "{context}");
            let listeners = [
                ("status", ports.status),
                ("management", ports.management),
                ("tcp_viewer", ports.tcp_viewer),
                ("tcp_server", ports.tcp_server),
                ("wss", ports.wss),
                ("ws", ports.ws),
            ];
            for (name, port) in listeners {
                if name == "ws" && !enabled {
                    continue;
                }
                for (role, path) in ["/relay/viewer", "/relay/server"].into_iter().enumerate() {
                    let status = plaintext_upgrade(port, path);
                    if name == "ws" && start.ws[role] {
                        assert_eq!(status, Some(101), "{context} {name} {path}");
                    } else {
                        assert_ne!(status, Some(101), "{context} {name} {path}");
                    }
                    crate::fv::hit("375");
                }
            }
        }
    }
}

const WHOLE_SOURCES: [(&str, bool); 6] = [
    ("0.0.0.0/0", true),
    ("::/0", true),
    ("0.0.0.0-255.255.255.255", true),
    ("0.0.0.0/1", false),
    ("::/1", false),
    ("127.0.0.1", false),
];

#[test]
fn fv_reload_start_with_an_allow_all_item_warns() {
    let _lock = lock_ports();
    let keys = [
        "relay.tcp_viewer.allow",
        "relay.tcp_server.allow",
        "relay.ws.viewer.allow",
        "relay.ws.server.allow",
        "relay.wss.viewer.allow",
        "relay.wss.server.allow",
        "relay.ws.trusted_proxies",
        "relay.wss.trusted_proxies",
    ];
    let targets = [
        ("0.0.0.0/0:5900", true),
        ("[::/0]:5900", true),
        ("10.0.0.0/8:5900", false),
        ("0.0.0.0/1:5900", false),
    ];
    for case in 0..scaled(6, 36) {
        let start = Start {
            ports: Ports::free(),
            ws: [true, true],
            extra: String::new(),
        };
        let mut text = start.text();
        // (listener, role, item)
        let mut sources = BTreeSet::new();
        let mut proxies = BTreeSet::new();
        for (index, key) in keys.into_iter().enumerate() {
            let pick = case * 5 + index * 7 + case / 3;
            let (first, first_whole) = WHOLE_SOURCES[pick % 6];
            let (second, second_whole) = WHOLE_SOURCES[(pick + 1 + case % 4) % 6];
            text = setting(text, key, &toml_list(&[first, second]));
            let parts: Vec<&str> = key.split('.').collect();
            for (item, whole) in [(first, first_whole), (second, second_whole)] {
                if !whole {
                    continue;
                }
                let listener = parts[1].to_owned();
                if parts.last() == Some(&"trusted_proxies") {
                    proxies.insert((listener, item.to_owned()));
                } else {
                    let role = if parts.len() == 4 { parts[2] } else { "" };
                    sources.insert((listener, role.to_owned(), item.to_owned()));
                }
            }
        }
        let (target, target_whole) = targets[case % targets.len()];
        text = setting(text, "mode1.enabled", "true");
        text = setting(text, "mode1.allow_targets", &toml_list(&[target]));
        let config = setup(&format!("fv-whole-{case}"), &text);
        let log = log_of(&config);
        let _guard = start.spawn(&config);
        let actual_sources: Vec<_> = events(&log, "allow_all_source")
            .iter()
            .map(|e| {
                assert_eq!(text_of(e, "phase"), "startup");
                (
                    text_of(e, "listener").to_owned(),
                    text_of(e, "role").to_owned(),
                    text_of(e, "item").to_owned(),
                )
            })
            .collect();
        assert_eq!(actual_sources.len(), sources.len(), "case {case}\n{text}");
        assert_eq!(
            actual_sources.into_iter().collect::<BTreeSet<_>>(),
            sources,
            "case {case}\n{text}"
        );
        let actual_proxies: BTreeSet<_> = events(&log, "trust_all_proxies")
            .iter()
            .map(|e| {
                assert_eq!(text_of(e, "phase"), "startup");
                (
                    text_of(e, "listener").to_owned(),
                    text_of(e, "item").to_owned(),
                )
            })
            .collect();
        assert_eq!(actual_proxies, proxies, "case {case}\n{text}");
        let actual_targets: Vec<_> = events(&log, "allow_all_target")
            .iter()
            .map(|e| text_of(e, "item").to_owned())
            .collect();
        let expected_targets: Vec<String> = target_whole
            .then(|| target.to_owned())
            .into_iter()
            .collect();
        assert_eq!(actual_targets, expected_targets, "case {case}\n{text}");
        crate::fv::hit("374");
    }
}

#[test]
fn fv_reload_ticket_bypass_paths_warn_at_start_and_reload_and_do_not_stop_either() {
    let _lock = lock_ports();
    let jwks = ticket_jwks(KEY, "current");
    for bits in 0..16 {
        let role = if bits & 1 == 0 { "viewer" } else { "server" };
        let (tcp, ws, at_reload) = (bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
        let mut start = Start {
            ports: Ports::free(),
            ws: [false, false],
            extra: String::new(),
        };
        start.ws[usize::from(role == "server")] = ws;
        let text = |enabled: bool, allow: &str| {
            let text = setting(
                start.text(),
                &format!("relay.tcp_{role}.enabled"),
                &tcp.to_string(),
            );
            let text = setting(text, "relay.wss.viewer.allow", &toml_list(&[allow]));
            text + &ticket_config(role, enabled, "keys.jwks")
        };
        let context = format!("{role} tcp {tcp} ws {ws} reload {at_reload}");
        let initial = text(!at_reload, "127.0.0.1");
        let config = setup(&format!("fv-ticket-{bits}"), &initial);
        write(&config.with_file_name("keys.jwks"), &jwks);
        let log = log_of(&config);
        let mut guard = Guard(Some(spawn(&config)));
        let p = start.ports;
        let mut open = vec![p.status, p.management, p.wss];
        if tcp {
            open.push(if role == "viewer" {
                p.tcp_viewer
            } else {
                p.tcp_server
            });
        }
        if ws {
            open.push(p.ws);
        }
        wait_until(guard.child(), || open.iter().all(|port| connects(*port)));
        if at_reload {
            assert!(events(&log, "ticket_tcp_bypass").is_empty(), "{context}");
            write(&config, &text(true, "127.0.0.1"));
            wait_for_count(&log, 1, |line| event_is(line, "reload_applied"));
        }
        let phase = if at_reload { "reload" } else { "startup" };
        let seen = |name: &str| -> Vec<(String, String, String)> {
            events(&log, name)
                .iter()
                .map(|e| {
                    (
                        text_of(e, "role").to_owned(),
                        text_of(e, "listener").to_owned(),
                        text_of(e, "phase").to_owned(),
                    )
                })
                .collect()
        };
        let one = |present: bool, listener: &str| {
            present
                .then(|| (role.to_owned(), listener.to_owned(), phase.to_owned()))
                .into_iter()
                .collect::<Vec<_>>()
        };
        assert_eq!(
            seen("ticket_tcp_bypass"),
            one(tcp, &format!("tcp_{role}")),
            "{context}"
        );
        assert_eq!(seen("ticket_plaintext_ws"), one(ws, "ws"), "{context}");
        // The process is still serving and still reloads.
        let applied = logged(&log, |line| event_is(line, "reload_applied"));
        write(&config, &text(true, "127.0.0.2"));
        wait_for_count(&log, applied + 1, |line| event_is(line, "reload_applied"));
        crate::fv::hit("376");
        stop(guard.child());
    }
}

#[test]
fn fv_reload_legacy_tables_and_unknown_keys_end_the_start() {
    let _lock = lock_ports();
    let legacy = |table: &str| format!("\n[relay.{table}]\nenabled = false\n");
    let extras = [
        legacy("ws_viewer"),
        legacy("ws_server"),
        legacy("wss_viewer"),
        legacy("wss_server"),
        "\n[relay.tcp_viewer_old]\nlisten = \"127.0.0.1:5999\"\n".to_owned(),
        "\n[limits]\nrelay_connection = 1\n".to_owned(),
        "\n[unheard_of]\nenabled = true\n".to_owned(),
    ];
    for (index, extra) in extras.into_iter().enumerate() {
        let start = Start {
            ports: Ports::free(),
            ws: [true, false],
            extra,
        };
        let config = setup(&format!("fv-legacy-{index}"), &start.text());
        let mut guard = Guard(Some(spawn(&config)));
        let deadline = Instant::now() + EXIT_LIMIT;
        let status = loop {
            if let Some(status) = guard
                .child()
                .try_wait()
                .unwrap_or_else(|error| panic!("wait: {error}"))
            {
                break status;
            }
            assert!(Instant::now() < deadline, "case {index}: the start goes on");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut stdout = String::new();
        if let Some(stream) = guard.child().stdout.as_mut() {
            stream
                .read_to_string(&mut stdout)
                .unwrap_or_else(|error| panic!("stdout: {error}"));
        }
        assert_eq!(status.code(), Some(3), "case {index}: {stdout}");
        assert!(
            stdout
                .lines()
                .any(|line| { reason_is(line, "startup_failed", "config_unknown_key") }),
            "case {index}: {stdout}"
        );
        assert!(!connects(start.ports.tcp_viewer), "case {index}");
        crate::fv::hit("378");
    }
}

#[test]
fn fv_reload_unreverted_restart_value_takes_effect_at_the_next_start() {
    let _lock = lock_ports();
    // Which of the two restart-only changes stays in the file.
    for keep_port in [false, true] {
        let start = Start {
            ports: Ports::free(),
            ws: [false, false],
            extra: String::new(),
        };
        let original = start.text();
        let moved = free_port();
        let allow = toml_list(&["127.0.0.2"]);
        let dynamic = setting(original.clone(), "relay.tcp_server.allow", &allow);
        let port_change = |text: &str| {
            setting(
                text.to_owned(),
                "relay.tcp_viewer.listen",
                &format!("\"127.0.0.1:{moved}\""),
            )
        };
        let metrics_change = |text: &str| setting(text.to_owned(), "metrics.enabled", "true");
        let config = setup(&format!("fv-next-{keep_port}"), &original);
        let log = log_of(&config);
        let mut first = start.spawn(&config);
        write(&config, &metrics_change(&port_change(&dynamic)));
        wait_for_count(&log, 1, |line| event_is(line, "reload_restart_required"));
        let kept = if keep_port {
            port_change(&dynamic)
        } else {
            metrics_change(&dynamic)
        };
        write(&config, &kept);
        wait_for_count(&log, 2, |line| event_is(line, "reload_restart_required"));
        assert_eq!(logged(&log, |line| event_is(line, "reload_applied")), 0);
        assert!(
            !connects(moved),
            "a restart value took effect while running"
        );
        stop(first.child());

        let mut second = Guard(Some(spawn(&config)));
        let port = if keep_port {
            moved
        } else {
            start.ports.tcp_viewer
        };
        let status = start.ports.status;
        wait_until(second.child(), || connects(port) && connects(status));
        assert_eq!(connects(start.ports.tcp_viewer), !keep_port);
        assert_eq!(connects(moved), keep_port);
        let metrics = http_status(status, "/metrics");
        assert_eq!(metrics == 200, !keep_port, "/metrics answered {metrics}");
        // The dynamic value of the same file is in force too.
        assert!(!closed_within(
            &mut connect_from([127, 0, 0, 2], start.ports.tcp_server),
            SETTLE
        ));
        crate::fv::hit("371");
    }
}

fn http_status(port: u16, path: &str) -> u16 {
    let mut stream = connect_from([127, 0, 0, 1], port);
    stream
        .write_all(
            format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .unwrap_or_else(|error| panic!("request: {error}"));
    status_of(&read_head(&mut stream))
}
