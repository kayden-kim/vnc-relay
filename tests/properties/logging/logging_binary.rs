// attach: tests/relay_log_scenarios.rs
//! Generated secrets driven through the real server process: the operation log,
//! stderr and the status answers must hold none of them (FV-367), and accept,
//! start and warning lines carry the contract fields (FV-379).

use super::*;
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};
use vnc_relay_testkit::ticket::Signer;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn secret(&mut self, tag: &str) -> String {
        format!("Sx{tag}{:016x}{:016x}", self.next(), self.next())
    }

    fn relay_id(&mut self) -> String {
        let length = 24 + self.below(224);
        (0..length)
            .map(|_| char::from(b'0' + self.below(10) as u8))
            .collect()
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn claims(jti: &str, rid: &str, issued: u64, lifetime: u64) -> Value {
    json!({
        "iss": "issuer/viewer",
        "aud": "vnc-relay/viewer",
        "rh": "relay.example",
        "rid": rid,
        "jti": jti,
        "iat": issued,
        "exp": issued + lifetime,
    })
}

/// Sends an upgrade request and returns the stream with the response head.
fn upgrade(port: u16, headers: &[String]) -> (TcpStream, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .unwrap_or_else(|error| panic!("connect ws: {error}"));
    stream
        .set_read_timeout(Some(LIMIT))
        .unwrap_or_else(|error| panic!("ws timeout: {error}"));
    let mut request = "GET /relay/viewer HTTP/1.1\r\nHost: 127.0.0.1\r\n\
        Upgrade: websocket\r\nConnection: Upgrade\r\n\
        Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\
        Origin: http://127.0.0.1\r\n"
        .to_owned();
    for header in headers {
        request.push_str(header);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .unwrap_or_else(|error| panic!("write upgrade: {error}"));
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            other => panic!("upgrade response: {other:?}"),
        }
    }
    (stream, String::from_utf8_lossy(&head).into_owned())
}

/// Sends the 250-byte initial request as one binary message (mask key zero).
fn send_request(stream: &mut TcpStream, request: &[u8; 250]) {
    let mut frame = vec![0x82, 0xfe, 0, 250, 0, 0, 0, 0];
    frame.extend_from_slice(request);
    stream
        .write_all(&frame)
        .unwrap_or_else(|error| panic!("write ws request: {error}"));
}

/// Writes `text` on one side of a session and reads it on the other.
fn carry(from: &mut TcpStream, to: &mut TcpStream, text: &str, context: &str) {
    from.write_all(text.as_bytes())
        .unwrap_or_else(|error| panic!("{context}: {error}"));
    let mut received = vec![0; text.len()];
    to.read_exact(&mut received)
        .unwrap_or_else(|error| panic!("{context}: {error}"));
}

impl RunningRelay {
    fn wait_event(&self, after: usize, event: &str, reason: Option<&str>) -> String {
        self.wait_for_line_after(after, |line| {
            field_matches(line, "event", event)
                && reason.is_none_or(|reason| field_matches(line, "reason", reason))
        })
    }

    /// Everything an operator or a probe can read.
    fn observable(&self) -> [(&'static str, String); 4] {
        let read = |name: &str| {
            std::fs::read_to_string(self.dir.join(name))
                .unwrap_or_else(|error| panic!("read {name}: {error}"))
        };
        [
            ("log", read("events.jsonl")),
            ("stderr", read("stderr")),
            ("livez", http_get(self.status, "/livez")),
            ("readyz", http_get(self.status, "/readyz")),
        ]
    }
}

/// spec: operations.md:OPS-012
/// spec: operations.md:OPS-073
#[test]
fn fv_logging_process_never_prints_generated_secrets() {
    let _lock = lock_ports();
    let cases = if crate::fv::extended() { 16 } else { 4 };
    let seed = 0x0367_u64;
    let mut rng = Rng(seed);
    let files = std::env::temp_dir().join(format!(
        "vnc-relay-fv-logging-binary-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&files).unwrap_or_else(|error| panic!("create dir: {error}"));
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/adapters/tests/fixtures/tls");
    let cert = files.join("cert.pem");
    let key = files.join("key.pem");
    let keys = files.join("viewer.jwks");
    for (name, to) in [("server-chain.pem", &cert), ("server-key-p256.pem", &key)] {
        std::fs::copy(fixture.join(name), to)
            .unwrap_or_else(|error| panic!("copy {name}: {error}"));
    }
    let signer = Signer::generate();
    let stranger = Signer::generate();
    let jwks = signer.jwks();
    std::fs::write(&keys, &jwks).unwrap_or_else(|error| panic!("write keys: {error}"));
    let extra = format!(
        "[reload]\nsettle_secs = 1\npoll_secs = 5\n[relay.ticket.viewer]\nenabled = true\n\
         issuer = 'issuer/viewer'\nrelay_host = 'relay.example'\nmax_lifetime_secs = 600\n\
         public_keys_file = '{}'\n",
        keys.display()
    );
    let before_start = now();
    let relay = RunningRelay::start(
        "fv-secrets",
        &extra,
        10,
        32,
        Some(WssFiles {
            cert: &cert,
            key: &key,
        }),
    );
    let ws = some(relay.ws, "ws port");

    // FV-379: the start and warning lines of this process.
    let lines: Vec<Value> = relay
        .lines()
        .iter()
        .map(|line| {
            serde_json::from_str(line).unwrap_or_else(|error| panic!("JSON {line}: {error}"))
        })
        .collect();
    let named = |event: &str| {
        lines
            .iter()
            .find(|line| line["event"] == event)
            .unwrap_or_else(|| panic!("no {event}: {lines:#?}"))
    };
    assert_eq!(lines[0]["event"], "server_starting");
    assert_eq!(lines[0]["log_contract"], "ops-info/2.3.0");
    let mut listeners: Vec<&str> = some(named("server_ready")["listeners"].as_array(), "listeners")
        .iter()
        .map(|item| some(item["name"].as_str(), "listener name"))
        .collect();
    listeners.sort_unstable();
    assert_eq!(
        listeners,
        [
            "management",
            "status",
            "tcp_server",
            "tcp_viewer",
            "ws",
            "wss"
        ]
    );
    assert_eq!(named("plaintext_ws_enabled")["listener"], "ws");
    assert!(named("plaintext_ws_enabled").get("role").is_none());
    for (event, listener) in [
        ("ticket_tcp_bypass", "tcp_viewer"),
        ("ticket_plaintext_ws", "ws"),
    ] {
        assert_eq!(named(event)["listener"], listener);
        assert_eq!(named(event)["role"], "viewer");
        assert_eq!(named(event)["phase"], "startup");
    }
    crate::fv::hit("379");

    // Tickets issued within the first second count as issued before the start.
    std::thread::sleep(Duration::from_millis(1100));
    let mut secrets: Vec<String> = vec![ADMIN_PASSWORD.to_owned()];
    let public: Value = serde_json::from_str(&jwks).unwrap_or_else(|error| panic!("jwks: {error}"));
    for coordinate in ["x", "y"] {
        secrets.push(some(public["keys"][0][coordinate].as_str(), "coordinate").to_owned());
    }
    for case in 0..cases {
        let context = format!("seed {seed:#x} case {case}");
        // Mode II over TCP with a raw ID and payload both ways.
        let rid = rng.relay_id();
        let up = rng.secret("Up");
        let down = rng.secret("Down");
        let after = relay.lines().len();
        let (mut server, _) = relay.connect_server();
        server
            .write_all(&make_mode2_request(&rid))
            .unwrap_or_else(|error| panic!("{context}: {error}"));
        relay.wait_event(after, "waiting_registered", None);
        let accepted_at = relay.lines().len();
        let (mut viewer, conn) = relay.connect_viewer();
        let accepted = relay.wait_for_line_after(accepted_at, |line| line.contains(&conn));
        assert!(
            field_matches(&accepted, "listener", "tcp_viewer"),
            "{accepted}"
        );
        viewer
            .write_all(&make_mode2_request(&rid))
            .unwrap_or_else(|error| panic!("{context}: {error}"));
        relay.wait_event(after, "session_started", None);
        carry(&mut viewer, &mut server, &up, &context);
        carry(&mut server, &mut viewer, &down, &context);
        drop(viewer);
        drop(server);
        relay.wait_event(after, "session_closed", None);
        secrets.extend([rid, up, down]);

        // A malformed Mode II request. A viewer request without `ID:` would be a
        // Mode I target, whose host the contract does log.
        let garbage = rng.secret("Bad");
        let after = relay.lines().len();
        let (mut bad, _) = relay.connect_viewer();
        bad.write_all(&make_raw_request(format!("ID:{garbage}").as_bytes()))
            .unwrap_or_else(|error| panic!("{context}: {error}"));
        relay.wait_event(after, "connection_rejected", Some("handshake_invalid"));
        secrets.push(garbage);

        // Ticket upgrades: each refusal cause, then a use that ends in a mismatch.
        let cookie = rng.secret("Cookie");
        let bearer = rng.secret("Bearer");
        let forwarded = rng.secret("Forwarded");
        let ticket_rid = rng.relay_id();
        let jti = format!("jti-{case}");
        // Later than the start + 5 s, and within the 5 s clock allowance.
        let issued = now() + 5;
        let good = signer.sign(&claims(&jti, &ticket_rid, issued, 50));
        let ws_headers = |ticket: &str| {
            vec![
                format!("Sec-WebSocket-Protocol: binary, ticket.{ticket}"),
                format!("Cookie: relay_admin_session={cookie}"),
                format!("Authorization: Basic {bearer}"),
                format!("X-Forwarded-For: {forwarded}"),
            ]
        };
        let garbled = rng.secret("Ticket");
        for (ticket, reason) in [
            (
                stranger.sign(&claims(&jti, &ticket_rid, issued, 50)),
                "ticket_invalid",
            ),
            (garbled, "ticket_invalid"),
            (
                signer.sign(&claims(&jti, &ticket_rid, now() - 200, 50)),
                "ticket_expired",
            ),
            (
                signer.sign(&claims(&jti, &ticket_rid, before_start - 10, 600)),
                "ticket_issued_before_start",
            ),
        ] {
            let after = relay.lines().len();
            let (_, head) = upgrade(ws, &ws_headers(&ticket));
            assert!(head.starts_with("HTTP/1.1 401"), "{context}: {head}");
            assert!(!head.contains(&ticket), "{context}: ticket echoed");
            relay.wait_event(after, "connection_rejected", Some(reason));
            secrets.extend(ticket.split('.').map(str::to_owned).filter(|part| {
                // The first part is the header, which carries no secret.
                part.len() > 40
            }));
            secrets.push(ticket);
        }
        let after = relay.lines().len();
        let (mut socket, head) = upgrade(ws, &ws_headers(&good));
        assert!(head.starts_with("HTTP/1.1 101"), "{context}: {head}");
        assert!(!head.contains(&good), "{context}: ticket echoed");
        relay.wait_event(after, "ticket_accepted", None);
        let other_rid = rng.relay_id();
        send_request(&mut socket, &make_mode2_request(&other_rid));
        relay.wait_event(after, "connection_rejected", Some("ticket_relay_mismatch"));
        drop(socket);
        let fresh: Vec<Value> = relay.lines()[after..]
            .iter()
            .map(|line| {
                serde_json::from_str(line).unwrap_or_else(|error| panic!("JSON {line}: {error}"))
            })
            .collect();
        for line in &fresh {
            // FV-379: a shared listener has no role when it accepts.
            if line["event"] == "connection_accepted" {
                assert_eq!(line["listener"], "ws", "{context}: {line}");
                assert!(line.get("role").is_none(), "{context}: {line}");
            }
            if line["event"] == "ticket_accepted" {
                assert_eq!(line["listener"], "ws", "{context}");
                assert_eq!(line["role"], "viewer", "{context}");
            }
        }
        assert!(
            fresh
                .iter()
                .any(|line| line["event"] == "connection_accepted")
        );
        crate::fv::hit("379");
        secrets.extend(good.split('.').skip(1).map(str::to_owned));
        secrets.extend([good, cookie, bearer, forwarded, ticket_rid, other_rid]);

        // A refused administrator login with a generated password and name.
        let account = if case % 2 == 0 {
            "alice".to_owned()
        } else {
            // A valid account name that no account has.
            format!("sx{:016x}{:012x}", rng.next(), rng.next() >> 16)
        };
        let password = rng.secret("Password");
        let after = relay.lines().len();
        let body = format!(r#"{{"account":"{account}","password":"{password}"}}"#);
        let (status, _, _) = read_management_reply(relay.management_begin(
            "POST",
            "/api/v1/session",
            &["Content-Type: application/json"],
            &body,
        ));
        assert!(status == 401 || status == 429, "{context}: {status}");
        relay.wait_event(after, "admin_login_failed", None);
        secrets.push(password);
        if account != "alice" {
            secrets.push(account);
        }

        for (place, text) in relay.observable() {
            for secret in &secrets {
                assert!(
                    !text.contains(secret.as_str()),
                    "{context}: {place} holds {secret}"
                );
            }
        }
        crate::fv::hit("367");
    }

    // Rejected reload candidates carrying markers: a config value and a key file.
    let config = relay.dir.join("relay.toml");
    let original =
        std::fs::read_to_string(&config).unwrap_or_else(|error| panic!("read config: {error}"));
    for round in 0..2 {
        let marker = rng.secret("Value");
        let after = relay.lines().len();
        std::fs::write(&config, original.replace("127.0.0.1:1024-65535", &marker))
            .unwrap_or_else(|error| panic!("write config: {error}"));
        relay.wait_event(after, "reload_rejected", None);
        secrets.push(marker);
        std::fs::write(&config, &original)
            .unwrap_or_else(|error| panic!("restore config: {error}"));
        let marker = rng.secret("Key");
        let after = relay.lines().len();
        std::fs::write(&keys, format!(r#"{{"keys":[{{"kty":"{marker}"}}]}}"#))
            .unwrap_or_else(|error| panic!("write keys: {error}"));
        relay.wait_event(after, "reload_rejected", Some("ticket_keys_invalid"));
        secrets.push(marker);
        for (place, text) in relay.observable() {
            for secret in &secrets {
                assert!(
                    !text.contains(secret.as_str()),
                    "round {round}: {place} holds {secret}"
                );
            }
        }
        std::fs::write(&keys, &jwks).unwrap_or_else(|error| panic!("restore keys: {error}"));
        crate::fv::hit("367");
    }
    drop(relay);
    let _ = std::fs::remove_dir_all(&files);
}
