// attach: tests/management_query.rs
//! One real `serve` process per test. No management answer carries the bytes of a waiting or
//! active Mode II relay over TCP, WS and WSS (FV-366), and the configuration answers show the
//! paths of referenced files but never their contents (FV-352, FV-366). Expected values come
//! from management-api-v1 §1.1.1, §1.13, §1.14 and §2.1.

use super::*;
use serde_json::json;
use vnc_relay_testkit::ticket::Signer;

const WAITING: &str = "/api/v1/waiting";
const CONFIG: &str = "/api/v1/config";
const PATHS: [&str; 9] = [
    "/api/v1/session",
    "/api/v1/summary",
    WAITING,
    "/api/v1/sessions",
    "/api/v1/closed-sessions",
    "/api/v1/logs",
    "/api/v1/metrics",
    "/api/v1/sources",
    CONFIG,
];

/// Waiting role, viewer transport, server transport. Each transport waits in each role.
const CASES: [(&str, &str, &str); 6] = [
    ("server", "ws", "tcp"),
    ("server", "wss", "ws"),
    ("server", "tcp", "wss"),
    ("viewer", "tcp", "wss"),
    ("viewer", "ws", "tcp"),
    ("viewer", "wss", "ws"),
];

const STREAM_CONFIG: &str = r#"
[log]
output = "relay.log"
[timeouts]
close_secs = 2
[management.login_limit]
per_account = 40
per_source = 40
[relay.ws.server]
enabled = true
allow = ["127.0.0.1"]
allowed_origins = ["http://127.0.0.1"]
[relay.wss.server]
enabled = true
allow = ["127.0.0.1"]
allowed_origins = ["https://127.0.0.1"]
"#;

/// Values that no answer may contain. Only the session view may show the CSRF token.
struct Secrets {
    rules: &'static str,
    values: Vec<String>,
    csrf: String,
}

impl Secrets {
    /// The credentials of `server` and of the admin session that `admin` holds.
    fn of(server: &RunningServer, admin: &(String, String), rules: &'static str) -> Self {
        let accounts = fs::read_to_string(server.dir.join("admin-accounts.toml"))
            .unwrap_or_else(|e| panic!("read accounts: {e}"));
        let hash = some(
            accounts.split('"').find(|s| s.starts_with("$argon2")),
            "password hash",
        );
        let (_, token) = some(admin.0.split_once('='), "cookie value");
        let mut values = vec![ALICE_PASSWORD.to_owned(), token.to_owned()];
        // The algorithm name, the salt and the digest, so a part of the hash also counts.
        values.push("$argon2".to_owned());
        values.extend(hash.rsplit('$').take(2).map(str::to_owned));
        assert!(values.iter().all(|value| value.len() >= 7));
        Self {
            rules,
            values,
            csrf: admin.1.clone(),
        }
    }

    fn check(&self, reply: &Reply, context: &str) {
        let headers = format!("{:?}", reply.headers);
        for (index, secret) in self.values.iter().enumerate() {
            assert!(
                !reply.body.contains(secret.as_str()) && !headers.contains(secret.as_str()),
                "{context}: secret marker {index} in response"
            );
        }
        assert!(
            !headers.contains(&self.csrf)
                && (context == "/api/v1/session" || !reply.body.contains(&self.csrf)),
            "{context}: unexpected CSRF token"
        );
        crate::fv::hit(self.rules);
    }

    fn refused(&self, reply: &Reply, status: u16, code: &str, context: &str) -> ConfigJson {
        self.check(reply, context);
        config_assert_error(reply, status, code)
    }
}

/// An eight-byte marker as text, hex, decimal lists, and base64 at every alignment.
fn spellings(marker: &str) -> Vec<String> {
    const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    assert_eq!(marker.len(), 8);
    let decimal: Vec<String> = marker.bytes().map(|byte| byte.to_string()).collect();
    let hex: String = marker.bytes().map(|byte| format!("{byte:02x}")).collect();
    let mut out = vec![marker.to_owned(), hex.to_uppercase(), hex];
    out.push(decimal.join(","));
    out.push(decimal.join(", "));
    for start in 0..marker.len() {
        let window: Vec<u8> = marker.bytes().cycle().skip(start).take(6).collect();
        let mut text = String::new();
        for group in window.chunks_exact(3) {
            let value = u32::from_be_bytes([0, group[0], group[1], group[2]]);
            for shift in [18, 12, 6, 0] {
                text.push(char::from(BASE64[((value >> shift) & 63) as usize]));
            }
        }
        out.push(text);
    }
    out
}

/// A repeated marker, then bytes that are not text.
fn stream_bytes(marker: &str, repeat: usize) -> Vec<u8> {
    let mut bytes = marker.repeat(repeat).into_bytes();
    bytes.extend_from_slice(&[0x00, 0xff, 0x80, b'\r', b'\n']);
    bytes
}

/// A Mode II request whose ignored padding after the NUL is full of `marker`.
fn padded_request(id: &str, marker: &str) -> Vec<u8> {
    let mut bytes = make_mode2_request(id).to_vec();
    let padding = "ID:".len() + id.len() + 1;
    for (slot, byte) in bytes[padding..].iter_mut().zip(marker.bytes().cycle()) {
        *slot = byte;
    }
    bytes
}

/// One relay end. `framed` ends carry their bytes in WebSocket messages.
struct Peer {
    socket: WebSocket,
    framed: bool,
    port: u16,
}

impl Peer {
    fn connect(server: &RunningServer, role: &str, transport: &str) -> Self {
        let listener = match (transport, role) {
            ("tcp", "viewer") => server.tcp_viewer_port,
            ("tcp", _) => server.tcp_server_port,
            ("ws", _) => server.ws_port,
            _ => server.wss_port,
        };
        let address = ("127.0.0.1", listener);
        let tcp = TcpStream::connect(address).expect("connect relay end");
        tcp.set_read_timeout(Some(IO_LIMIT)).expect("read timeout");
        tcp.set_write_timeout(Some(IO_LIMIT))
            .expect("write timeout");
        let port = tcp.local_addr().expect("local address").port();
        let path = format!("/relay/{role}");
        let socket = match transport {
            "tcp" => WebSocket {
                wire: Wire::Plain(tcp),
            },
            "ws" => WebSocket::upgrade(Wire::Plain(tcp), &path, "127.0.0.1", "http://127.0.0.1"),
            _ => {
                let config = std::sync::Arc::new(tls_client_config());
                let name = ServerName::try_from("localhost").expect("server name");
                let connection = ClientConnection::new(config, name).expect("TLS client");
                let wire = Wire::Tls(Box::new(StreamOwned::new(connection, tcp)));
                WebSocket::upgrade(wire, &path, "localhost", "https://127.0.0.1")
            }
        };
        let mut peer = Self {
            socket,
            framed: transport != "tcp",
            port,
        };
        if role == "viewer" {
            peer.receive(b"RFB 000.000\n");
        }
        peer
    }

    fn send(&mut self, bytes: &[u8]) {
        if self.framed {
            self.socket.send_binary(bytes);
        } else {
            self.socket.wire.write_all(bytes).expect("relay write");
        }
    }

    fn receive(&mut self, expected: &[u8]) {
        let mut bytes = Vec::new();
        if self.framed {
            while bytes.len() < expected.len() {
                bytes.extend(self.socket.read_binary());
            }
        } else {
            bytes.resize(expected.len(), 0);
            let wire = &mut self.socket.wire;
            wire.read_exact(&mut bytes).expect("relay read");
        }
        assert_eq!(bytes, expected);
    }

    /// Waits until the relay closes this end, and answers a WebSocket Close.
    fn acknowledge_close(mut self) {
        let wire = &mut self.socket.wire;
        if !self.framed {
            assert_eq!(wire.read(&mut [0]).expect("relay end of stream"), 0);
            return;
        }
        let mut head = [0; 2];
        wire.read_exact(&mut head).expect("Close frame");
        assert_eq!(head[0], 0x88, "the next frame is Close");
        let mut payload = vec![0; usize::from(head[1])];
        wire.read_exact(&mut payload).expect("Close payload");
        // An all-zero mask leaves the payload as it is.
        let mut answer = vec![0x88, 0x80 | head[1], 0, 0, 0, 0];
        answer.extend_from_slice(&payload);
        wire.write_all(&answer).expect("Close answer");
        wire.flush().expect("flush Close answer");
    }
}

/// Repeats a query until `done` accepts the answer.
fn answer_until(
    server: &RunningServer,
    cookie: &str,
    path: &str,
    done: impl Fn(&ConfigJson) -> bool,
) -> ConfigJson {
    let deadline = Instant::now() + IO_LIMIT;
    loop {
        let reply = server.query(cookie, path);
        assert_eq!(reply.status, 200, "{path}: {}", reply.body);
        let body = config_json(&reply);
        if done(&body) {
            return body;
        }
        assert!(Instant::now() < deadline, "{path}: {body}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn items(body: &ConfigJson) -> &[ConfigJson] {
    some(body["items"].as_array(), "items").as_slice()
}

fn terminate(server: &RunningServer, headers: &[(&str, &str)], sid: &str, body: &str) -> Reply {
    let path = format!("/api/v1/sessions/{sid}/terminate");
    server.send_http("POST", &path, headers, body.as_bytes())
}

fn login(server: &RunningServer, account: &str, password: &str) -> Reply {
    server.send_http(
        "POST",
        "/api/v1/session",
        &[("Content-Type", "application/json")],
        json!({"account": account, "password": password})
            .to_string()
            .as_bytes(),
    )
}

/// Every view answers. The relay ID is shown by the waiting list and nowhere else.
fn check_views(
    server: &RunningServer,
    cookie: &str,
    secrets: &Secrets,
    relay_id: &str,
    waiting: bool,
) {
    for path in PATHS {
        let reply = server.query(cookie, path);
        assert_eq!(reply.status, 200, "{path}: {}", reply.body);
        secrets.check(&reply, path);
        assert_eq!(
            reply.body.contains(relay_id),
            waiting && path == WAITING,
            "{path}: {}",
            reply.body
        );
    }
}

fn assert_session(item: &ConfigJson, expected: &ConfigJson, context: &str) {
    for (key, value) in some(expected.as_object(), "expected session") {
        let actual = match key.as_str() {
            "viewer_port" => &item["viewer_address"]["port"],
            "target_port" => &item["target_address"]["port"],
            _ => &item[key],
        };
        assert_eq!(actual, value, "{context} {key}: {item}");
    }
}

#[test]
fn fv_auth_mode2_answers_carry_no_relayed_bytes_or_credentials() {
    let _lock = lock_ports();
    let server = RunningServer::start("fv-streams", STREAM_CONFIG, 5, 10, 16);
    let admin = server.login();
    let (cookie, csrf) = (admin.0.as_str(), admin.1.as_str());
    let mut cases = Vec::new();
    if crate::fv::extended() {
        for role in ["server", "viewer"] {
            for viewer in ["tcp", "ws", "wss"] {
                cases.extend(["tcp", "ws", "wss"].map(|target| (role, viewer, target)));
            }
        }
    } else {
        cases.extend(CASES);
    }
    for (case, (role, viewer_transport, target_transport)) in cases.into_iter().enumerate() {
        let context = format!("{role} waits, {viewer_transport} to {target_transport}");
        let viewer_waits = role == "viewer";
        let relay_id = format!("98765432109876543210{case:02}");
        let marker = |tag: &str| format!("{tag}{case:02}qKx");
        let [padding, early, late, from_viewer, from_target] =
            ["Pad", "Erl", "Lat", "Vwr", "Srv"].map(marker);
        let mut secrets = Secrets::of(&server, &admin, "366");
        for marker in [&padding, &early, &late, &from_viewer, &from_target] {
            secrets.values.extend(spellings(marker));
        }

        // The first end registers with stream bytes behind its request, then sends more.
        let (first_transport, second_role, second_transport) = if viewer_waits {
            (viewer_transport, "server", target_transport)
        } else {
            (target_transport, "viewer", viewer_transport)
        };
        let mut first = Peer::connect(&server, role, first_transport);
        let mut held = stream_bytes(&early, 1 + case * 7 % 40);
        let mut opening = padded_request(&relay_id, &padding);
        opening.extend_from_slice(&held);
        first.send(&opening);
        let waiting = answer_until(&server, cookie, WAITING, |body| items(body).len() == 1);
        let entry = &items(&waiting)[0];
        assert_eq!(entry["relay_id"], relay_id, "{context}: {entry}");
        assert_eq!(entry["role"], role, "{context}: {entry}");
        assert_eq!(entry["transport"], first_transport, "{context}: {entry}");
        assert_eq!(entry["address"]["port"], first.port, "{context}: {entry}");
        let more = stream_bytes(&late, 1 + case * 11 % 40);
        first.send(&more);
        held.extend_from_slice(&more);
        check_views(&server, cookie, &secrets, &relay_id, true);

        // Delivery after the match proves that the relay held those bytes.
        let mut second = Peer::connect(&server, second_role, second_transport);
        second.send(&padded_request(&relay_id, &padding));
        second.receive(&held);
        let (mut viewer, mut target) = if viewer_waits {
            (first, second)
        } else {
            (second, first)
        };
        let to_target = stream_bytes(&from_viewer, 1 + case * 13 % 40);
        let to_viewer = stream_bytes(&from_target, 1 + case * 17 % 40);
        viewer.send(&to_target);
        target.receive(&to_target);
        target.send(&to_viewer);
        viewer.receive(&to_viewer);
        let (viewer_held, target_held) = if viewer_waits {
            (held.len(), 0)
        } else {
            (0, held.len())
        };
        let expected = json!({
            "mode": "mode2",
            "viewer_transport": viewer_transport,
            "target_transport": target_transport,
            "viewer_port": viewer.port,
            "target_port": target.port,
            "bytes_viewer_to_target": viewer_held + to_target.len(),
            "bytes_target_to_viewer": target_held + to_viewer.len(),
        });
        // A counter may follow the delivery of its bytes.
        let active = answer_until(&server, cookie, "/api/v1/sessions", |body| {
            items(body).len() == 1
                && ["bytes_viewer_to_target", "bytes_target_to_viewer"]
                    .iter()
                    .all(|key| items(body)[0][*key] == expected[*key])
        });
        assert_session(&items(&active)[0], &expected, &context);
        let sid = some(items(&active)[0]["session_id"].as_str(), "session ID");
        let detail_path = format!("/api/v1/sessions/{sid}");
        let detail = server.query(cookie, &detail_path);
        assert_eq!(detail.status, 200, "{context}: {}", detail.body);
        secrets.check(&detail, "active detail");
        assert!(!detail.body.contains(&relay_id), "{}", detail.body);
        let detail = config_json(&detail);
        assert_eq!(detail["session"]["session_id"], sid, "{context}");
        assert_session(&detail["session"], &expected, &context);
        check_views(&server, cookie, &secrets, &relay_id, false);

        // Refusals while the session is open. The markers are also the typed values.
        let forged = format!("relay_admin_session={from_viewer}");
        for path in PATHS.into_iter().chain([detail_path.as_str()]) {
            for reply in [
                server.send_http("GET", path, &[], b""),
                server.query(&forged, path),
            ] {
                let code = "unauthenticated";
                let body = secrets.refused(&reply, 401, code, "no admin session");
                assert!(body.get("items").is_none(), "{path}: {body}");
            }
        }
        let refused = login(&server, ALICE, &from_viewer.repeat(2));
        secrets.refused(&refused, 401, "login_failed", "wrong password");
        let refused = login(&server, &from_viewer, &from_target.repeat(2));
        secrets.refused(&refused, 400, "invalid_request", "account name");
        let owner = [("Cookie", cookie), ("X-CSRF-Token", csrf)];
        let wrong = from_target.as_str();
        let wrong_csrf = [("Cookie", cookie), ("X-CSRF-Token", wrong)];
        let reply = terminate(&server, &[("X-CSRF-Token", csrf)], sid, "");
        secrets.refused(&reply, 401, "unauthenticated", "terminate without session");
        let reply = terminate(&server, &wrong_csrf, sid, "");
        secrets.refused(&reply, 403, "csrf_invalid", "terminate with a wrong token");
        let reply = terminate(&server, &owner, sid, &from_viewer);
        secrets.refused(&reply, 400, "invalid_request", "terminate with a body");
        let reply = terminate(&server, &owner, &from_viewer, "");
        secrets.refused(&reply, 404, "not_found", "terminate an unknown session");

        let closed = std::thread::scope(|scope| {
            let pending = scope.spawn(|| terminate(&server, &owner, sid, ""));
            viewer.acknowledge_close();
            target.acknowledge_close();
            pending.join().expect("terminate request")
        });
        assert_eq!(closed.status, 200, "{context}: {}", closed.body);
        secrets.check(&closed, "terminate");
        assert!(!closed.body.contains(&relay_id), "{}", closed.body);
        let closed = config_json(&closed);
        assert_eq!(closed["result"], "terminated", "{context}: {closed}");
        assert_eq!(closed["closed_session"]["session_id"], sid, "{context}");
        assert_session(&closed["closed_session"], &expected, &context);

        let reply = terminate(&server, &owner, sid, "");
        secrets.refused(&reply, 404, "not_found", "terminate again");
        let reply = server.query(cookie, &detail_path);
        secrets.refused(&reply, 404, "not_found", "closed detail");
        let history = answer_until(&server, cookie, "/api/v1/closed-sessions", |body| {
            items(body).iter().any(|item| item["session_id"] == sid)
        });
        let row = items(&history).iter().find(|row| row["session_id"] == sid);
        assert_session(some(row, "closed session"), &expected, &context);
        answer_until(&server, cookie, "/api/v1/logs", |body| {
            items(body).iter().any(|item| {
                item["entry"]["event"] == "session_closed" && item["entry"]["session_id"] == sid
            })
        });
        check_views(&server, cookie, &secrets, &relay_id, false);
    }
    server.stop();
}

/// The base64 lines of a PEM file. A short last line could match by chance.
fn pem_lines(path: &str) -> Vec<String> {
    let text = fs::read_to_string(path).expect("read a PEM file");
    let lines: Vec<String> = text
        .lines()
        .filter(|line| !line.starts_with("-----") && line.len() >= 16)
        .map(str::to_owned)
        .collect();
    assert!(!lines.is_empty(), "{path} has contents");
    lines
}

#[test]
fn fv_auth_config_answers_carry_no_referenced_file_contents() {
    let _lock = lock_ports();
    let name = format!("vnc-relay-referenced-{}", std::process::id());
    let dir = std::env::temp_dir().join(name);
    fs::create_dir_all(&dir).expect("create the key file directory");
    let file = |name: &str| dir.join(name).display().to_string().replace('\\', "/");
    let keys_file = file("viewer.json");
    let jwks = Signer::generate().jwks();
    fs::write(&keys_file, &jwks).expect("write ticket keys");
    let server = RunningServer::start_with_config_edit(
        "referenced",
        &format!(
            r#"
[log]
output = "relay.log"
[relay.ticket.viewer]
enabled = true
issuer = "issuer.example"
relay_host = "relay.example"
public_keys_file = "{keys_file}"
"#
        ),
        5,
        10,
        16,
        true,
    );
    let admin = server.login();
    let cookie = admin.0.as_str();
    let cert_file = tls_fixture("server-chain.pem");
    let key_file = tls_fixture("server-key-p256.pem");
    let mut secrets = Secrets::of(&server, &admin, "352 366");
    secrets.values.extend(pem_lines(&cert_file));
    secrets.values.extend(pem_lines(&key_file));
    let jwks: ConfigJson = serde_json::from_str(&jwks).expect("ticket keys");
    for name in ["x", "y"] {
        let coordinate = some(jwks["keys"][0][name].as_str(), name);
        secrets.values.push(coordinate.to_owned());
    }
    // Contents and paths that only the changed file names, and values typed into an edit.
    secrets.values.push("fvSECRET".to_owned());
    secrets.values.push("fvPENDING".to_owned());

    let accounts_file = server.dir.join("admin-accounts.toml");
    let accounts_file = accounts_file.display().to_string().replace('\\', "/");
    let paths = [
        ("admin.accounts_file", &accounts_file),
        ("relay.wss.cert_file", &cert_file),
        ("relay.wss.key_file", &key_file),
        ("relay.ticket.viewer.public_keys_file", &keys_file),
    ];
    let view = |state: &str| {
        let reply = server.query(cookie, CONFIG);
        assert_eq!(reply.status, 200, "{}", reply.body);
        secrets.check(&reply, state);
        let body = config_json(&reply);
        assert_eq!(body["file"]["state"], state, "{}", body["file"]);
        for (key, path) in paths {
            let shown = some(config_item(&body, key)["value"].as_str(), key);
            assert_eq!(shown.replace('\\', "/"), *path, "{state} {key}");
        }
        body
    };

    let initial = view("in_effect");
    for path in PATHS {
        let reply = server.query(cookie, path);
        assert_eq!(reply.status, 200, "{path}: {}", reply.body);
        secrets.check(&reply, path);
    }
    let change = json!({"timeouts.connect_secs": 11});
    let applied = server.config_patch(&admin, &initial["revision"], change.clone());
    assert_eq!(applied.status, 200, "{}", applied.body);
    secrets.check(&applied, "applied edit");
    let applied = config_json(&applied);
    assert_eq!(applied["applied"], json!(["timeouts.connect_secs"]));

    // The file now names each broken file in turn. Its contents fail validation.
    let original = String::from_utf8(server.config_bytes()).expect("config text");
    for (key, old, code, contents) in [
        (
            "relay.wss.cert_file",
            &cert_file,
            "tls_file_invalid",
            "-----BEGIN CERTIFICATE-----\nfvSECRETfile\n-----END CERTIFICATE-----\n",
        ),
        (
            "relay.wss.key_file",
            &key_file,
            "tls_file_invalid",
            "-----BEGIN PRIVATE KEY-----\nfvSECRETfile\n-----END PRIVATE KEY-----\n",
        ),
        (
            "relay.ticket.viewer.public_keys_file",
            &keys_file,
            "ticket_keys_invalid",
            r#"{"keys":[{"kty":"EC","crv":"P-256","kid":"fvSECRETkid","d":"fvSECRETd"}]}"#,
        ),
    ] {
        let broken = file(&format!("fvPENDING-{key}"));
        fs::write(&broken, contents).expect("write a broken file");
        let text = original.replace(old.as_str(), &broken);
        assert_ne!(text, original, "{key} is in the file");
        server.config_write(&text);
        let body = view("invalid");
        let refused = server.config_patch(&admin, &body["revision"], change.clone());
        let refused = secrets.refused(&refused, 409, "config_file_invalid", key);
        for diagnostics in [
            &body["file"]["diagnostics"],
            &refused["error"]["diagnostics"],
        ] {
            assert_eq!(diagnostics[0]["key"], key, "{diagnostics}");
            assert_eq!(diagnostics[0]["code"], code, "{diagnostics}");
        }
    }
    server.config_write(&original);
    let restored = view("in_effect");

    // Refused edits do not repeat the typed values.
    let revision = &restored["revision"];
    let typed = "fvSECRETvalue";
    let change = json!({"relay.tcp_viewer.allow": [typed]});
    let reply = server.config_patch(&admin, revision, change.clone());
    let body = secrets.refused(&reply, 400, "config_invalid", "invalid value");
    let diagnostics = some(body["error"]["diagnostics"].as_array(), "diagnostics");
    assert!(!diagnostics.is_empty(), "{body}");
    let reply = server.config_patch(&admin, revision, json!({"relay.wss.key_file": typed}));
    secrets.refused(&reply, 400, "invalid_request", "path edit");
    let stale = json!(format!("sha256:{}", "0".repeat(64)));
    let reply = server.config_patch(&admin, &stale, change.clone());
    secrets.refused(&reply, 409, "config_conflict", "stale revision");
    let wrong_csrf = (admin.0.clone(), typed.to_owned());
    let reply = server.config_patch(&wrong_csrf, revision, change.clone());
    secrets.refused(&reply, 403, "csrf_invalid", "edit with a wrong token");
    let forged = (format!("relay_admin_session={typed}"), admin.1.clone());
    let reply = server.config_patch(&forged, revision, change);
    secrets.refused(&reply, 401, "unauthenticated", "edit without a session");
    let reply = server.query(&forged.0, CONFIG);
    secrets.refused(&reply, 401, "unauthenticated", "view without a session");

    view("in_effect");
    let logs = server.query(cookie, "/api/v1/logs");
    secrets.check(&logs, "edit log");
    assert!(
        logs.body.contains("\"event\":\"config_edit_rejected\""),
        "{}",
        logs.body
    );
    server.stop();
    let _ = fs::remove_dir_all(&dir);
}
