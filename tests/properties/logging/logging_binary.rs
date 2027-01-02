// attach: tests/relay_log_scenarios.rs
//! Generated secrets driven through the real server process: the operation log,
//! stderr and the status answers must hold none of them (FV-367), and accept,
//! start and warning lines carry the contract fields (FV-379). One process has
//! plain HTTP management; the other has HTTPS management and takes tickets of
//! both roles over WS and WSS.
//!
//! The secrets include the live session cookie and CSRF token that the process
//! itself makes. A failure therefore names the kind of a leaked value, never
//! the value or the text that holds it.

use super::*;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use serde_json::{Value, json};
use std::io::ErrorKind;
use std::net::Ipv6Addr;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use vnc_relay_testkit::ticket::Signer;

/// Values that no output may hold, each with the kind that a failure names.
type Secrets = Vec<(&'static str, String)>;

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

    /// A documentation address whose short form differs from its full form.
    fn address(&mut self) -> Ipv6Addr {
        let bits = self.next();
        let [a, b, c, d] = [0, 16, 32, 48].map(|shift| (bits >> shift) as u16 | 0x1000);
        Ipv6Addr::new(0x2001, 0xdb8, a, b, 0, 0, c, d)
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

fn connect(port: u16) -> TcpStream {
    let stream = TcpStream::connect(("127.0.0.1", port))
        .unwrap_or_else(|error| panic!("connect {port}: {error}"));
    stream
        .set_read_timeout(Some(LIMIT))
        .unwrap_or_else(|error| panic!("read timeout: {error}"));
    stream
        .set_write_timeout(Some(LIMIT))
        .unwrap_or_else(|error| panic!("write timeout: {error}"));
    stream
}

/// Sends an upgrade request and returns the stream with the response head.
fn upgrade(port: u16, headers: &[String]) -> (TcpStream, String) {
    let mut stream = connect(port);
    let mut all = vec!["Origin: http://127.0.0.1".to_owned()];
    all.extend_from_slice(headers);
    let head = negotiate(&mut stream, "viewer", &all);
    (stream, head)
}

/// Sends the upgrade request of `role` and returns the response head.
fn negotiate(stream: &mut (impl Read + Write), role: &str, headers: &[String]) -> String {
    let mut request = format!(
        "GET /relay/{role} HTTP/1.1\r\nHost: 127.0.0.1\r\n\
         Upgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n"
    );
    for header in headers {
        request.push_str(header);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .and_then(|()| stream.flush())
        .unwrap_or_else(|error| panic!("write upgrade: {error}"));
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            other => panic!("upgrade response: {other:?}"),
        }
    }
    String::from_utf8_lossy(&head).into_owned()
}

/// Sends the 250-byte initial request as one binary message (mask key zero).
fn send_request(stream: &mut impl Write, request: &[u8; 250]) {
    let mut frame = vec![0x82, 0xfe, 0, 250, 0, 0, 0, 0];
    frame.extend_from_slice(request);
    stream
        .write_all(&frame)
        .and_then(|()| stream.flush())
        .unwrap_or_else(|error| panic!("write ws request: {error}"));
}

/// Writes `text` on one side of a session and reads it on the other.
fn carry(from: &mut TcpStream, to: &mut TcpStream, text: &str, context: &str) {
    from.write_all(text.as_bytes())
        .unwrap_or_else(|error| panic!("{context}: {error}"));
    let mut received = vec![0; text.len()];
    to.read_exact(&mut received)
        .unwrap_or_else(|error| panic!("{context}: {error}"));
    assert!(
        received == text.as_bytes(),
        "{context}: relayed bytes changed"
    );
}

/// Sends `text`, shorter than 126 bytes, as one binary message (mask key zero).
fn send_text(stream: &mut impl Write, text: &str) {
    let mut frame = vec![0x82, 0x80 | text.len() as u8, 0, 0, 0, 0];
    frame.extend_from_slice(text.as_bytes());
    stream
        .write_all(&frame)
        .and_then(|()| stream.flush())
        .unwrap_or_else(|error| panic!("write ws payload: {error}"));
}

/// Reads short binary messages until they hold `length` payload bytes.
fn read_payload(stream: &mut impl Read, length: usize) -> Vec<u8> {
    let mut payload = Vec::new();
    while payload.len() < length {
        let mut head = [0; 2];
        stream
            .read_exact(&mut head)
            .unwrap_or_else(|error| panic!("read ws frame: {error}"));
        assert!(head[0] == 0x82 && head[1] < 126, "not a short binary frame");
        let start = payload.len();
        payload.resize(start + usize::from(head[1]), 0);
        stream
            .read_exact(&mut payload[start..])
            .unwrap_or_else(|error| panic!("read ws payload: {error}"));
    }
    payload
}

fn push_ticket(secrets: &mut Secrets, ticket: String) {
    // The first part is the header, which carries no secret.
    secrets.extend(
        ticket
            .split('.')
            .filter(|part| part.len() > 40)
            .map(|part| ("ticket part", part.to_owned())),
    );
    secrets.push(("ticket", ticket));
}

fn private_key_pem(body: &str) -> String {
    format!("-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----\n")
}

fn password_hash(accounts: &str) -> &str {
    some(
        accounts
            .lines()
            .find(|line| line.starts_with("password_hash"))
            .and_then(|line| line.split('"').nth(1)),
        "password hash",
    )
}

/// The secrets in the account, TLS key and ticket key files of a process.
fn file_secrets(hash: &str, tls_keys: &[&str], ticket_keys: &[&str]) -> Secrets {
    let mut secrets: Secrets = vec![
        ("password", ADMIN_PASSWORD.to_owned()),
        ("password hash", hash.to_owned()),
        // Also covers the hash that the process makes for unknown accounts.
        ("password hash", "$argon2id$v=19$m=19456".to_owned()),
    ];
    // After the empty part, the algorithm, the version and the costs.
    for part in hash.split('$').skip(4) {
        secrets.push(("password hash part", part.to_owned()));
    }
    // Short last lines of a PEM body could match by chance.
    for line in tls_keys.iter().flat_map(|key| key.lines()).map(str::trim) {
        if !line.starts_with("-----") && line.len() >= 16 {
            secrets.push(("TLS private key", line.to_owned()));
        }
    }
    for jwks in ticket_keys {
        let public: Value =
            serde_json::from_str(jwks).unwrap_or_else(|error| panic!("jwks: {error}"));
        for coordinate in ["x", "y"] {
            let value = some(public["keys"][0][coordinate].as_str(), "coordinate");
            secrets.push(("ticket key", value.to_owned()));
        }
    }
    secrets
}

/// Each secret as it is, as upper/lower hex, and as the two decimal lists `Debug` and
/// JSON give for bytes.
fn spelled(secrets: &[(&'static str, String)]) -> Secrets {
    let mut all = Secrets::new();
    for (kind, secret) in secrets {
        let hex: String = secret.bytes().map(|byte| format!("{byte:02x}")).collect();
        let list: Vec<String> = secret.bytes().map(|byte| byte.to_string()).collect();
        if hex.bytes().any(|byte| byte.is_ascii_lowercase()) {
            all.push((*kind, hex.to_ascii_uppercase()));
        }
        for text in [secret.clone(), hex, list.join(", "), list.join(",")] {
            all.push((*kind, text));
        }
    }
    all
}

fn assert_hidden(context: &str, outputs: &[(&str, String)], secrets: &[(&str, String)]) {
    for (place, text) in outputs {
        for (kind, secret) in secrets {
            assert!(
                !text.contains(secret.as_str()),
                "{context}: {place} holds a {kind}"
            );
        }
    }
}

/// Runs `edit` while the operating system refuses to replace the config file.
#[cfg(windows)]
fn with_fixed_config<T>(relay: &RunningRelay, edit: impl FnOnce() -> T) -> T {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_SHARE_READ and FILE_SHARE_WRITE without FILE_SHARE_DELETE.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1 | 0x2)
        .open(relay.dir.join("relay.toml"))
        .unwrap_or_else(|error| panic!("hold config: {error}"));
    let result = edit();
    drop(held);
    result
}

/// Occupy the exclusive-create names in config_edit::replace_file. Unlike
/// chmod this also rejects writes by root. At most three writes per round.
#[cfg(unix)]
fn with_fixed_config<T>(relay: &RunningRelay, edit: impl FnOnce() -> T) -> T {
    let name = |i| {
        relay
            .dir
            .join(format!(".relay.toml.{}.{i}.tmp", relay.child.id()))
    };
    for i in 0..3 * MAX_ADMIN_ROUNDS {
        std::fs::create_dir(name(i)).expect("reserve staging name");
    }
    let result = edit();
    for i in 0..3 * MAX_ADMIN_ROUNDS {
        std::fs::remove_dir(name(i)).expect("release staging name");
    }
    result
}

const MAX_ADMIN_ROUNDS: usize = 6;

/// The credentials of one live administrator session.
struct Admin {
    cookie: String,
    csrf: String,
}

impl Admin {
    fn cookie_header(&self) -> String {
        format!("Cookie: relay_admin_session={}", self.cookie)
    }
}

struct Reply {
    status: u16,
    cookie: Option<String>,
    text: String,
}

impl Reply {
    fn parse(raw: &str) -> Self {
        let (head, text) = some(raw.split_once("\r\n\r\n"), "management answer head");
        let status = head
            .split_whitespace()
            .nth(1)
            .and_then(|status| status.parse().ok());
        let cookie = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            let (_, value) = value.split(';').next()?.split_once('=')?;
            name.eq_ignore_ascii_case("set-cookie")
                .then(|| value.to_owned())
        });
        Self {
            status: some(status, "management answer status"),
            cookie,
            text: text.to_owned(),
        }
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.text)
            .unwrap_or_else(|error| panic!("management answer is not JSON: {error}"))
    }
}

/// A client of the management listener, over plain HTTP or HTTPS.
trait Management {
    fn call(&self, method: &str, path: &str, headers: &[String], body: &str) -> Reply;

    fn login(&self, prior: Option<&Admin>) -> Admin {
        let mut headers = vec!["Content-Type: application/json".to_owned()];
        headers.extend(prior.map(Admin::cookie_header));
        let body = json!({"account": "alice", "password": ADMIN_PASSWORD}).to_string();
        let reply = self.call("POST", "/api/v1/session", &headers, &body);
        assert_eq!(reply.status, 200, "administrator login");
        let csrf = some(reply.json()["csrf_token"].as_str(), "CSRF token").to_owned();
        let cookie = some(reply.cookie, "session cookie");
        assert!(
            cookie.len() >= 32 && csrf.len() >= 32 && cookie != csrf,
            "login tokens are too short or equal"
        );
        Admin { cookie, csrf }
    }

    fn patch(&self, admin: &Admin, revision: &str, changes: &Value) -> Reply {
        let headers = [
            admin.cookie_header(),
            format!("X-CSRF-Token: {}", admin.csrf),
            "Content-Type: application/json".to_owned(),
        ];
        let body = json!({"revision": revision, "changes": changes}).to_string();
        self.call("PATCH", "/api/v1/config", &headers, &body)
    }

    /// Applies `changes` to the current config file.
    fn edit(&self, admin: &Admin, changes: &Value) {
        let view = self.call("GET", "/api/v1/config", &[admin.cookie_header()], "");
        assert_eq!(view.status, 200, "config view");
        let revision = some(view.json()["revision"].as_str(), "config revision").to_owned();
        assert_eq!(self.patch(admin, &revision, changes).status, 200, "edit");
    }
}

impl Management for RunningRelay {
    fn call(&self, method: &str, path: &str, headers: &[String], body: &str) -> Reply {
        let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
        let mut raw = String::new();
        self.management_begin(method, path, &headers, body)
            .read_to_string(&mut raw)
            .unwrap_or_else(|error| panic!("read management answer: {error}"));
        Reply::parse(&raw)
    }
}

impl RunningRelay {
    /// The complete log lines after the first `after` ones.
    fn events(&self, after: usize) -> Vec<Value> {
        let bytes = std::fs::read(self.dir.join("events.jsonl")).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        let complete = text.rfind('\n').map_or("", |end| &text[..end]);
        complete
            .lines()
            .skip(after)
            .map(|line| {
                serde_json::from_str(line)
                    .unwrap_or_else(|error| panic!("log line is not JSON: {error}"))
            })
            .collect()
    }

    fn wait_event(&self, after: usize, event: &str, reason: Option<&str>) -> Value {
        let deadline = Instant::now() + LIMIT;
        loop {
            let found = self.events(after).into_iter().find(|line| {
                line["event"] == event && reason.is_none_or(|reason| line["reason"] == reason)
            });
            if let Some(line) = found {
                return line;
            }
            assert!(
                Instant::now() < deadline,
                "no {event} line, reason {reason:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn config_text(&self) -> String {
        std::fs::read_to_string(self.dir.join("relay.toml"))
            .unwrap_or_else(|error| panic!("read config: {error}"))
    }

    /// Status answers to requests whose query carries the live credentials.
    /// ops-info-v2 §1.12 ignores the query and fixes the whole body.
    fn probe(&self, admin: &Admin) -> [(&'static str, String); 2] {
        [("livez", "alive"), ("readyz", "ready")].map(|(name, status)| {
            let path = format!("/{name}?session={}&csrf={}", admin.cookie, admin.csrf);
            let answer = http_get(self.status, &path);
            let body = format!("\r\n\r\n{{\"status\":\"{status}\"}}");
            assert!(
                answer.starts_with("HTTP/1.1 200") && answer.ends_with(&body),
                "{name}: unexpected answer"
            );
            (name, answer)
        })
    }

    /// Starts the executable on the files of this process.
    fn spawn(&self, stdout: &str, stderr: &str) -> Child {
        let create = |name: &str| {
            std::fs::File::create(self.dir.join(name))
                .unwrap_or_else(|error| panic!("create {name}: {error}"))
        };
        Command::new(BIN)
            .args(["serve", "--config"])
            .arg(self.dir.join("relay.toml"))
            .stdin(Stdio::null())
            .stdout(create(stdout))
            .stderr(create(stderr))
            .spawn()
            .unwrap_or_else(|error| panic!("spawn server: {error}"))
    }

    /// Replaces this process with one that has `config` and an empty log.
    fn restart(&mut self, config: &str) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        std::fs::write(self.dir.join("relay.toml"), config)
            .unwrap_or_else(|error| panic!("write config: {error}"));
        std::fs::remove_file(self.dir.join("events.jsonl"))
            .unwrap_or_else(|error| panic!("remove log: {error}"));
        self.child = self.spawn("stdout", "stderr");
        let deadline = Instant::now() + LIMIT;
        while !self
            .events(0)
            .iter()
            .any(|line| line["event"] == "server_ready")
        {
            if let Ok(Some(status)) = self.child.try_wait() {
                let text = std::fs::read_to_string(self.dir.join("stderr")).unwrap_or_default();
                // Only `error[code] key=…`: the message could hold a value.
                let codes: Vec<_> = text
                    .lines()
                    .filter_map(|line| line.split(": ").next())
                    .collect();
                panic!("restart ended with {status}: {codes:?}");
            }
            assert!(Instant::now() < deadline, "restart is not ready");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Starts a second process on the same files, which must fail to start.
    /// Returns its exit code with everything that it and the log wrote.
    fn failed_start(&self) -> (Option<i32>, [(&'static str, String); 3]) {
        let mut child = self.spawn("start-stdout", "start-stderr");
        let deadline = Instant::now() + LIMIT;
        while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = child.kill();
        let status = child
            .wait()
            .unwrap_or_else(|error| panic!("wait failing start: {error}"));
        let outputs = ["start-stdout", "start-stderr", "events.jsonl"].map(|name| {
            let text = std::fs::read_to_string(self.dir.join(name))
                .unwrap_or_else(|error| panic!("read {name}: {error}"));
            (name, text)
        });
        (status.code(), outputs)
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

/// One administrator session: its live cookie and CSRF token, an applied edit,
/// every kind of refused edit, and the same cookie on proxied WS upgrades.
/// A successful login with the `prior` cookie ends that session.
fn check_admin_session(
    relay: &RunningRelay,
    client: &impl Management,
    rng: &mut Rng,
    signer: &Signer,
    prior: Option<&Admin>,
    secrets: &mut Secrets,
    context: &str,
) -> Admin {
    let after = relay.lines().len();
    let admin = client.login(prior);
    secrets.push(("session cookie", admin.cookie.clone()));
    secrets.push(("CSRF token", admin.csrf.clone()));
    relay.wait_event(after, "admin_login_succeeded", None);
    let session = client.call("GET", "/api/v1/session", &[admin.cookie_header()], "");
    assert_eq!(session.status, 200, "{context}: live session");
    assert!(
        session.json()["csrf_token"] == admin.csrf.as_str(),
        "{context}: another CSRF token"
    );
    if let Some(prior) = prior {
        let ended = client.call("GET", "/api/v1/session", &[prior.cookie_header()], "");
        assert_eq!(ended.status, 401, "{context}: replaced session");
    }

    // An applied edit. `forwarded` is the client address of the WS step below,
    // which the contract logs. The other values must stay in the config file.
    let view = client.call("GET", "/api/v1/config", &[admin.cookie_header()], "");
    assert_eq!(view.status, 200, "{context}: config view");
    let stale = some(view.json()["revision"].as_str(), "config revision").to_owned();
    let forwarded = rng.address();
    let denied = rng.address().to_string();
    let origin = rng.secret("Origin").to_ascii_lowercase();
    let changes = json!({
        "relay.deny.sources": [&denied],
        "relay.ws.trusted_proxies": ["127.0.0.1"],
        "relay.ws.viewer.allow": ["127.0.0.1", forwarded.to_string()],
        "relay.ws.viewer.allowed_origins": ["http://127.0.0.1", format!("https://{origin}.example")],
    });
    let after = relay.lines().len();
    let edit = client.patch(&admin, &stale, &changes);
    assert_eq!(edit.status, 200, "{context}: edit");
    let applied = relay.wait_event(after, "reload_applied", None);
    assert!(
        applied["trigger"] == "config_edit",
        "{context}: edit trigger"
    );
    let edited = relay.wait_event(after, "config_edited", None);
    let mut keys: Vec<&str> = some(edited["config_keys"].as_array(), "edited keys")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    keys.sort_unstable();
    assert!(
        keys == [
            "relay.deny.sources",
            "relay.ws.trusted_proxies",
            "relay.ws.viewer.allow",
            "relay.ws.viewer.allowed_origins",
        ],
        "{context}: edited keys"
    );
    let revision = some(edited["revision"].as_str(), "edited revision").to_owned();
    let saved = relay.config_text();
    assert!(
        saved.contains(&origin) && saved.contains(&denied),
        "{context}: the edit did not reach the config file"
    );
    secrets.extend([("config value", denied), ("config value", origin)]);

    // Refused edits. Only the last three pass the session, CSRF and form checks,
    // so only those write a line.
    let forged = Admin {
        cookie: admin.cookie.clone(),
        csrf: rng.secret("Csrf"),
    };
    let unknown = rng.secret("Name");
    let malformed = rng.secret("Value");
    let unsaved = rng.address().to_string();
    let deny = json!({"relay.deny.sources": [&unsaved]});
    let after = relay.lines().len();
    for (sender, base, changes, status, code) in [
        (&forged, &revision, deny.clone(), 403, "csrf_invalid"),
        (
            &admin,
            &revision,
            json!({unknown.as_str(): [&malformed]}),
            400,
            "invalid_request",
        ),
        (
            &admin,
            &revision,
            json!({"relay.ws.viewer.allowed_origins": [&malformed]}),
            400,
            "config_invalid",
        ),
        (&admin, &stale, deny.clone(), 409, "config_conflict"),
    ] {
        let refused = client.patch(sender, base, &changes);
        assert_eq!(refused.status, status, "{context}: {code}");
        assert!(
            refused.json()["error"]["code"] == code,
            "{context}: not {code}"
        );
    }
    let failed = with_fixed_config(relay, || client.patch(&admin, &revision, &deny));
    assert_eq!(failed.status, 500, "{context}: failed replacement");
    let reasons: Vec<Value> = relay
        .events(after)
        .into_iter()
        .filter(|line| line["event"] == "config_edit_rejected")
        .map(|line| line["reason"].clone())
        .collect();
    assert!(
        reasons == ["config_invalid", "config_conflict", "config_write_failed"],
        "{context}: refused edit lines"
    );
    assert!(
        relay.config_text() == saved,
        "{context}: a refused edit changed the config file"
    );
    secrets.extend([
        ("forged CSRF token", forged.csrf),
        ("request key", unknown),
        ("refused value", malformed),
        ("refused value", unsaved),
    ]);
    // `connect_server` prints the log when it times out.
    assert_hidden(context, &relay.observable(), secrets);

    // The edit trusts this peer as a proxy, so the process parses the header.
    // A browser sends the session cookie to every port of the same host.
    let ws = some(relay.ws, "ws port");
    let prefix = rng.secret("Chain");
    let spelled = forwarded
        .segments()
        .map(|part| format!("{part:04X}"))
        .join(":");
    let rid = rng.relay_id();
    let jti = format!("jti-{:016x}", rng.next());
    let ticket = signer.sign(&claims(&jti, &rid, now() + 5, 50));
    let headers = |chain: String| {
        [
            format!("Sec-WebSocket-Protocol: binary, ticket.{ticket}"),
            admin.cookie_header(),
            format!("X-Forwarded-For: {chain}"),
        ]
    };
    let after = relay.lines().len();
    let (_, head) = upgrade(ws, &headers(format!("{spelled}, {prefix}")));
    assert!(
        head.starts_with("HTTP/1.1 400"),
        "{context}: malformed forwarded chain"
    );
    let refused = relay.wait_event(after, "connection_rejected", Some("forwarded_for_invalid"));
    assert!(
        refused.get("forwarded_ip").is_none(),
        "{context}: address of a malformed chain"
    );
    let after = relay.lines().len();
    let (mut server, _) = relay.connect_server();
    server
        .write_all(&make_mode2_request(&rid))
        .unwrap_or_else(|error| panic!("{context}: {error}"));
    relay.wait_event(after, "waiting_registered", None);
    let (mut viewer, head) = upgrade(ws, &headers(format!("{prefix}, {spelled}")));
    assert!(
        head.starts_with("HTTP/1.1 101"),
        "{context}: proxied upgrade"
    );
    let accepted = relay.wait_event(after, "ticket_accepted", None);
    assert!(
        accepted["forwarded_ip"] == forwarded.to_string().as_str(),
        "{context}: derived client address"
    );
    assert!(
        read_payload(&mut viewer, 12) == b"RFB 000.000\n",
        "{context}: ws greeting"
    );
    send_request(&mut viewer, &make_mode2_request(&rid));
    let started = relay.wait_event(after, "session_started", None);
    assert!(
        started["viewer_transport"] == "ws",
        "{context}: viewer transport"
    );
    let up = rng.secret("Up");
    let down = rng.secret("Down");
    send_text(&mut viewer, &up);
    let mut received = vec![0; up.len()];
    server
        .read_exact(&mut received)
        .unwrap_or_else(|error| panic!("{context}: {error}"));
    assert!(
        received == up.as_bytes(),
        "{context}: ws viewer bytes changed"
    );
    server
        .write_all(down.as_bytes())
        .unwrap_or_else(|error| panic!("{context}: {error}"));
    assert!(
        read_payload(&mut viewer, down.len()) == down.as_bytes(),
        "{context}: ws server bytes changed"
    );
    drop(viewer);
    drop(server);
    relay.wait_event(after, "session_closed", None);
    secrets.extend([
        ("payload", up),
        ("payload", down),
        ("forwarded chain", prefix),
        ("forwarded chain", spelled),
        ("relay ID", rid),
    ]);
    push_ticket(secrets, ticket);
    let restored = client.patch(&admin, &revision, &json!({"relay.ws.trusted_proxies": []}));
    assert_eq!(restored.status, 200, "{context}: proxy list reset");

    let logs = client.call("GET", "/api/v1/logs", &[admin.cookie_header()], "");
    assert_eq!(logs.status, 200, "{context}: recent logs");
    assert!(
        logs.text.contains("\"config_edited\"") && logs.text.contains("\"config_write_failed\""),
        "{context}: recent logs miss the edits"
    );
    let mut outputs = Vec::from(relay.observable());
    outputs.extend(relay.probe(&admin));
    outputs.push(("recent logs", logs.text));
    assert_hidden(context, &outputs, secrets);
    crate::fv::hit("367");
    admin
}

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
    let [own_key, other_key] = ["server-key-p256.pem", "other-key-p256.pem"].map(|name| {
        std::fs::read_to_string(fixture.join(name))
            .unwrap_or_else(|error| panic!("read {name}: {error}"))
    });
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
    let mut relay = RunningRelay::start_with_config_edit(
        "fv-secrets",
        &extra,
        10,
        32,
        Some(WssFiles {
            cert: &cert,
            key: &key,
        }),
        true,
    );
    let ws = some(relay.ws, "ws port");

    // FV-379: the start and warning lines of this process.
    let lines = relay.events(0);
    let named = |event: &str| some(lines.iter().find(|line| line["event"] == event), event);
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
    let accounts = relay.dir.join("accounts.toml");
    let stored =
        std::fs::read_to_string(&accounts).unwrap_or_else(|error| panic!("accounts: {error}"));
    let hash = password_hash(&stored);
    let digest = some(hash.rsplit('$').next(), "password digest");
    let mut secrets = file_secrets(hash, &[&own_key, &other_key], &[&jwks]);

    // First, because the refused logins below lock the account.
    let rounds = if crate::fv::extended() {
        MAX_ADMIN_ROUNDS
    } else {
        2
    };
    let mut admin = None;
    for round in 0..rounds {
        admin = Some(check_admin_session(
            &relay,
            &relay,
            &mut rng,
            &signer,
            admin.as_ref(),
            &mut secrets,
            &format!("seed {seed:#x} admin round {round}"),
        ));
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
        let accepted = relay.wait_event(accepted_at, "connection_accepted", None);
        assert_eq!(accepted["conn_id"], conn.as_str(), "{context}");
        assert_eq!(accepted["listener"], "tcp_viewer", "{context}");
        viewer
            .write_all(&make_mode2_request(&rid))
            .unwrap_or_else(|error| panic!("{context}: {error}"));
        relay.wait_event(after, "session_started", None);
        carry(&mut viewer, &mut server, &up, &context);
        carry(&mut server, &mut viewer, &down, &context);
        drop(viewer);
        drop(server);
        relay.wait_event(after, "session_closed", None);
        secrets.extend([("relay ID", rid), ("payload", up), ("payload", down)]);

        // Mode I: the target address may be logged, the bytes may not.
        let up = rng.secret("Up");
        let down = rng.secret("Down");
        let target = TargetServer::bind();
        let after = relay.lines().len();
        let (mut viewer, _) = relay.connect_viewer();
        viewer
            .write_all(&make_mode1_request(&format!("127.0.0.1:{}", target.port)))
            .unwrap_or_else(|error| panic!("{context}: {error}"));
        let mut server = target.accept();
        let started = relay.wait_event(after, "session_started", None);
        assert_eq!(started["mode"], "mode1", "{context}");
        carry(&mut viewer, &mut server, &up, &context);
        carry(&mut server, &mut viewer, &down, &context);
        drop(viewer);
        drop(server);
        let closed = relay.wait_event(after, "session_closed", None);
        assert_eq!(closed["mode"], "mode1", "{context}");
        secrets.extend([("payload", up), ("payload", down)]);

        // A malformed Mode II request. A viewer request without `ID:` would be a
        // Mode I target, whose host the contract does log.
        let garbage = rng.secret("Bad");
        let after = relay.lines().len();
        let (mut bad, _) = relay.connect_viewer();
        bad.write_all(&make_raw_request(format!("ID:{garbage}").as_bytes()))
            .unwrap_or_else(|error| panic!("{context}: {error}"));
        relay.wait_event(after, "connection_rejected", Some("handshake_invalid"));
        secrets.push(("initial request", garbage));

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
            assert!(head.starts_with("HTTP/1.1 401"), "{context}: {reason}");
            assert!(!head.contains(&ticket), "{context}: ticket echoed");
            relay.wait_event(after, "connection_rejected", Some(reason));
            push_ticket(&mut secrets, ticket);
        }
        let after = relay.lines().len();
        let (mut socket, head) = upgrade(ws, &ws_headers(&good));
        assert!(
            head.starts_with("HTTP/1.1 101"),
            "{context}: ticket upgrade"
        );
        assert!(!head.contains(&good), "{context}: ticket echoed");
        relay.wait_event(after, "ticket_accepted", None);
        let other_rid = rng.relay_id();
        send_request(&mut socket, &make_mode2_request(&other_rid));
        relay.wait_event(after, "connection_rejected", Some("ticket_relay_mismatch"));
        drop(socket);
        let fresh = relay.events(after);
        for line in &fresh {
            // FV-379: a shared listener has no role when it accepts.
            if line["event"] == "connection_accepted" {
                assert_eq!(line["listener"], "ws", "{context}");
                assert!(line.get("role").is_none(), "{context}: role at accept");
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
        let after = relay.lines().len();
        let (_, head) = upgrade(ws, &ws_headers(&good));
        assert!(head.starts_with("HTTP/1.1 401"), "{context}: used ticket");
        assert!(!head.contains(&good), "{context}: ticket echoed");
        relay.wait_event(after, "connection_rejected", Some("ticket_reused"));
        push_ticket(&mut secrets, good);
        secrets.extend([
            ("cookie", cookie),
            ("authorization", bearer),
            ("forwarded chain", forwarded),
            ("relay ID", ticket_rid),
            ("relay ID", other_rid),
        ]);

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
        secrets.push(("password", password));
        if account != "alice" {
            secrets.push(("unknown account name", account));
        }

        assert_hidden(&context, &relay.observable(), &secrets);
        crate::fv::hit("367");
    }

    // Rejected reload candidates carrying markers: a config value and key files.
    let config = relay.dir.join("relay.toml");
    let original = relay.config_text();
    for round in 0..2 {
        let marker = rng.secret("Value");
        let after = relay.lines().len();
        std::fs::write(&config, original.replace("127.0.0.1:1024-65535", &marker))
            .unwrap_or_else(|error| panic!("write config: {error}"));
        relay.wait_event(after, "reload_rejected", None);
        secrets.push(("config value", marker));
        std::fs::write(&config, &original)
            .unwrap_or_else(|error| panic!("restore config: {error}"));
        // A valid key of another certificate, then Base64 that holds no key.
        let candidate = if round == 0 {
            other_key.clone()
        } else {
            let marker = rng.secret("Ky");
            let text = private_key_pem(&marker);
            secrets.push(("TLS private key", marker));
            text
        };
        let after = relay.lines().len();
        std::fs::write(&key, candidate).unwrap_or_else(|error| panic!("write TLS key: {error}"));
        relay.wait_event(after, "reload_rejected", Some("tls_file_invalid"));
        std::fs::write(&key, &own_key).unwrap_or_else(|error| panic!("restore TLS key: {error}"));
        let marker = rng.secret("Key");
        let after = relay.lines().len();
        std::fs::write(&keys, format!(r#"{{"keys":[{{"kty":"{marker}"}}]}}"#))
            .unwrap_or_else(|error| panic!("write keys: {error}"));
        relay.wait_event(after, "reload_rejected", Some("ticket_keys_invalid"));
        secrets.push(("ticket key", marker));
        assert_hidden(
            &format!("seed {seed:#x} reload round {round}"),
            &relay.observable(),
            &secrets,
        );
        std::fs::write(&keys, &jwks).unwrap_or_else(|error| panic!("restore keys: {error}"));
        crate::fv::hit("367");
    }

    // A running server writes no stderr above. Each failed start does, with a
    // `startup_failed` line, while one input file holds a marker.
    let _ = relay.child.kill();
    let _ = relay.child.wait();
    let value = rng.secret("Value");
    let tls = rng.secret("Ky");
    let public = rng.secret("Key");
    let stored_digest = rng.secret("Hash");
    for (path, valid, broken, exit, code) in [
        (
            &config,
            &original,
            original.replace("127.0.0.1:1024-65535", &value),
            3,
            "config_target_item_invalid",
        ),
        (&key, &own_key, private_key_pem(&tls), 3, "tls_file_invalid"),
        (
            &keys,
            &jwks,
            format!(r#"{{"keys":[{{"kty":"{public}"}}]}}"#),
            3,
            "ticket_keys_invalid",
        ),
        (
            &accounts,
            &stored,
            stored.replace(digest, &stored_digest),
            5,
            "accounts_file_invalid",
        ),
    ] {
        assert!(broken != *valid, "{code}: the marker changed nothing");
        std::fs::write(path, broken).unwrap_or_else(|error| panic!("write {code}: {error}"));
        let (status, outputs) = relay.failed_start();
        std::fs::write(path, valid).unwrap_or_else(|error| panic!("restore {code}: {error}"));
        assert_eq!(status, Some(exit), "{code}: exit code");
        let [(_, stdout), (_, stderr), (_, log)] = &outputs;
        assert!(
            stderr.contains(&format!("error[{code}]")),
            "{code}: no stderr diagnostic"
        );
        assert!(
            stdout
                .lines()
                .chain(log.lines())
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .any(|line| line["event"] == "startup_failed" && line["reason"] == code),
            "{code}: no startup_failed line"
        );
        assert_hidden(code, &outputs, &secrets);
        let markers = [&value, &tls, &public, &stored_digest].map(|text| ("marker", text.clone()));
        assert_hidden(code, &outputs, &markers);
        crate::fv::hit("367");
    }
    drop(relay);
    let _ = std::fs::remove_dir_all(&files);
}

trait Wire: Read + Write {}
impl<T: Read + Write> Wire for T {}

/// A client of the process with HTTPS management. It trusts the test root only,
/// so every TLS exchange below is a completed handshake with that process.
struct TlsClient<'a> {
    relay: &'a RunningRelay,
    wss: u16,
    tls: Arc<ClientConfig>,
}

impl<'a> TlsClient<'a> {
    fn new(relay: &'a RunningRelay, wss: u16, root: &Path) -> Self {
        let mut roots = RootCertStore::empty();
        for cert in CertificateDer::pem_file_iter(root)
            .unwrap_or_else(|error| panic!("open test root: {error:?}"))
        {
            let cert = cert.unwrap_or_else(|error| panic!("read test root: {error:?}"));
            roots
                .add(cert)
                .unwrap_or_else(|error| panic!("trust test root: {error}"));
        }
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let tls = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap_or_else(|error| panic!("TLS versions: {error}"))
            .with_root_certificates(roots)
            .with_no_client_auth();
        Self {
            relay,
            wss,
            tls: Arc::new(tls),
        }
    }

    fn secure(&self, port: u16) -> StreamOwned<ClientConnection, TcpStream> {
        let name = ServerName::try_from("localhost")
            .unwrap_or_else(|error| panic!("server name: {error}"));
        let connection = ClientConnection::new(Arc::clone(&self.tls), name)
            .unwrap_or_else(|error| panic!("TLS client: {error}"));
        StreamOwned::new(connection, connect(port))
    }

    /// Opens `role` on `listener` and returns it with the upgrade answer.
    fn open(&self, listener: &str, role: &str, headers: &[String]) -> (Box<dyn Wire>, String) {
        let mut wire: Box<dyn Wire> = if listener == "wss" {
            Box::new(self.secure(self.wss))
        } else {
            Box::new(connect(some(self.relay.ws, "ws port")))
        };
        let head = negotiate(&mut wire, role, headers);
        (wire, head)
    }

    /// Everything an operator or a probe can read from this process.
    fn outputs(&self, admin: &Admin) -> Vec<(&'static str, String)> {
        let mut outputs = Vec::from(self.relay.observable());
        outputs.extend(self.relay.probe(admin));
        let stdout = std::fs::read_to_string(self.relay.dir.join("stdout"))
            .unwrap_or_else(|error| panic!("read stdout: {error}"));
        outputs.push(("stdout", stdout));
        let metrics = http_get(self.relay.status, "/metrics");
        assert!(metrics.starts_with("HTTP/1.1 200"), "metrics answer");
        outputs.push(("metrics", metrics));
        let logs = self.call(
            "GET",
            "/api/v1/logs?limit=1000",
            &[admin.cookie_header()],
            "",
        );
        assert_eq!(logs.status, 200, "recent logs");
        outputs.push(("recent logs", logs.text));
        outputs
    }
}

impl Management for TlsClient<'_> {
    fn call(&self, method: &str, path: &str, headers: &[String], body: &str) -> Reply {
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\
             Content-Length: {}\r\n",
            body.len()
        );
        for header in headers {
            request.push_str(header);
            request.push_str("\r\n");
        }
        request.push_str("\r\n");
        request.push_str(body);
        let mut wire = self.secure(self.relay.management);
        wire.write_all(request.as_bytes())
            .and_then(|()| wire.flush())
            .unwrap_or_else(|error| panic!("send HTTPS request: {error}"));
        let mut raw = Vec::new();
        match wire.read_to_end(&mut raw) {
            Ok(_) => {}
            // rustls reports a close without close_notify this way.
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => {}
            Err(error) => panic!("read HTTPS answer: {error}"),
        }
        Reply::parse(&String::from_utf8_lossy(&raw))
    }
}

/// One role of the WS and WSS listeners, with what its tickets must carry.
struct Issuer {
    role: &'static str,
    signer: Signer,
    iss: String,
    host: String,
}

impl Issuer {
    fn claims(&self, jti: &str, rid: &str, issued: u64, lifetime: u64) -> Value {
        let mut claims = claims(jti, rid, issued, lifetime);
        claims["iss"] = json!(self.iss);
        claims["aud"] = json!(format!("vnc-relay/{}", self.role));
        claims["rh"] = json!(self.host);
        claims
    }
}

/// Sends a ticket that must end in a `401` and a line with `reason`.
fn check_refused_ticket(
    client: &TlsClient,
    role: &str,
    listener: &str,
    headers: &[String],
    reason: &str,
    context: &str,
) {
    let after = client.relay.lines().len();
    let (_, head) = client.open(listener, role, headers);
    assert!(head.starts_with("HTTP/1.1 401"), "{context}: {reason}");
    assert!(!head.contains("ticket."), "{context}: ticket echoed");
    let line = client
        .relay
        .wait_event(after, "connection_rejected", Some(reason));
    assert!(
        line["listener"] == listener && line["role"] == role,
        "{context}: entry point of {reason}"
    );
}

/// One Mode II session between a server and a viewer that both pass tickets.
/// `issuers` and `listeners` name the server side first. Each side also sends
/// refused tickets, a ticket for another relay ID, and its used ticket again.
fn check_ticket_session(
    client: &TlsClient,
    admin: &Admin,
    rng: &mut Rng,
    issuers: &[Issuer; 2],
    listeners: [&str; 2],
    secrets: &mut Secrets,
    context: &str,
) {
    let relay = client.relay;
    let stranger = Signer::generate();
    let begin = relay.lines().len();
    let rid = rng.relay_id();
    let mut wires = Vec::new();
    let mut used = Vec::new();
    // `ticket_jti` and `ticket_sub` are logged as they are, so they show that
    // the searched outputs hold what these tickets caused.
    let mut logged = Vec::new();
    for (issuer, listener) in issuers.iter().zip(listeners) {
        let role = issuer.role;
        let bearer = rng.secret("Bearer");
        let forwarded = rng.secret("Forwarded");
        let headers = |ticket: &str| {
            [
                format!("Sec-WebSocket-Protocol: binary, ticket.{ticket}"),
                admin.cookie_header(),
                format!("Authorization: Basic {bearer}"),
                format!("X-Forwarded-For: {forwarded}"),
            ]
        };
        let [jti, other_jti, sub] = ["jti", "other", "sub"]
            .map(|name| format!("{name}-{:016x}-{:016x}", rng.next(), rng.next()));
        // Later than the start + 5 s, and within the 5 s clock allowance.
        let issued = now() + 5;
        let garbled = rng.secret("Ticket");
        for (ticket, reason) in [
            (
                stranger.sign(&issuer.claims(&jti, &rid, issued, 50)),
                "ticket_invalid",
            ),
            (garbled, "ticket_invalid"),
            (
                issuer
                    .signer
                    .sign(&issuer.claims(&jti, &rid, now() - 200, 50)),
                "ticket_expired",
            ),
        ] {
            check_refused_ticket(client, role, listener, &headers(&ticket), reason, context);
            push_ticket(secrets, ticket);
        }

        let other = issuer
            .signer
            .sign(&issuer.claims(&other_jti, &rid, issued, 50));
        let other_rid = rng.relay_id();
        let after = relay.lines().len();
        let (mut wire, head) = client.open(listener, role, &headers(&other));
        assert!(head.starts_with("HTTP/1.1 101"), "{context}: {role} ticket");
        send_request(&mut wire, &make_mode2_request(&other_rid));
        let refused = relay.wait_event(after, "connection_rejected", Some("ticket_relay_mismatch"));
        assert!(
            refused["listener"] == listener && refused["role"] == role,
            "{context}: entry point of a mismatch"
        );
        drop(wire);
        push_ticket(secrets, other);

        let mut claims = issuer.claims(&jti, &rid, issued, 50);
        claims["sub"] = json!(sub);
        claims["sx"] = json!(issued + 600);
        let good = issuer.signer.sign(&claims);
        let after = relay.lines().len();
        let (mut wire, head) = client.open(listener, role, &headers(&good));
        assert!(head.starts_with("HTTP/1.1 101"), "{context}: {role} ticket");
        assert!(!head.contains("ticket."), "{context}: ticket echoed");
        let accepted = relay.wait_event(after, "ticket_accepted", None);
        assert!(
            accepted["listener"] == listener
                && accepted["role"] == role
                && accepted["ticket_jti"] == jti.as_str()
                && accepted["ticket_sub"] == sub.as_str()
                && accepted["session_expires_at"].is_string(),
            "{context}: {role} ticket_accepted fields"
        );
        if role == "viewer" {
            assert!(
                read_payload(&mut wire, 12) == b"RFB 000.000\n",
                "{context}: greeting"
            );
        }
        send_request(&mut wire, &make_mode2_request(&rid));
        if role == "server" {
            relay.wait_event(after, "waiting_registered", None);
        }
        // FV-379: a shared listener has no role when it accepts.
        let accepts: Vec<Value> = relay
            .events(after)
            .into_iter()
            .filter(|line| line["event"] == "connection_accepted")
            .collect();
        assert!(
            accepts.len() == 1
                && accepts[0]["listener"] == listener
                && accepts[0].get("role").is_none()
                && accepts[0]["conn_id"] == accepted["conn_id"],
            "{context}: {role} connection_accepted fields"
        );
        wires.push(wire);
        used.push((role, listener, headers(&good)));
        push_ticket(secrets, good);
        logged.extend([jti, other_jti, sub]);
        secrets.extend([
            ("authorization", bearer),
            ("forwarded chain", forwarded),
            ("relay ID", other_rid),
        ]);
    }
    let mut viewer = some(wires.pop(), "viewer");
    let mut server = some(wires.pop(), "server");
    let started = relay.wait_event(begin, "session_started", None);
    assert!(
        started["server_transport"] == listeners[0] && started["viewer_transport"] == listeners[1],
        "{context}: session transports"
    );
    let up = rng.secret("Up");
    let down = rng.secret("Down");
    send_text(&mut viewer, &up);
    assert!(
        read_payload(&mut server, up.len()) == up.as_bytes(),
        "{context}: viewer bytes changed"
    );
    send_text(&mut server, &down);
    assert!(
        read_payload(&mut viewer, down.len()) == down.as_bytes(),
        "{context}: server bytes changed"
    );
    secrets.extend([("relay ID", rid), ("payload", up), ("payload", down)]);

    // The queries about the live session (OPS-073, WS-038).
    let mut outputs = Vec::new();
    for (name, path) in [
        ("summary", "/api/v1/summary"),
        ("waiting", "/api/v1/waiting"),
        ("sessions", "/api/v1/sessions"),
        ("sources", "/api/v1/sources"),
    ] {
        let answer = client.call("GET", path, &[admin.cookie_header()], "");
        assert_eq!(answer.status, 200, "{context}: {name}");
        outputs.push((name, answer.text));
    }
    let id = some(started["session_id"].as_str(), "session ID");
    assert!(
        outputs[2].1.contains(id),
        "{context}: the live session is not listed"
    );
    drop(viewer);
    drop(server);
    relay.wait_event(begin, "session_closed", None);
    for (role, listener, headers) in &used {
        check_refused_ticket(client, role, listener, headers, "ticket_reused", context);
    }

    outputs.extend(client.outputs(admin));
    for (place, text) in &outputs {
        if matches!(*place, "log" | "recent logs") {
            assert!(
                logged.iter().all(|id| text.contains(id.as_str())),
                "{context}: {place} misses a ticket identifier"
            );
        }
    }
    assert_hidden(context, &outputs, &spelled(secrets));
    crate::fv::hit("367");
    crate::fv::hit("379");
}

/// A TLS 1.0 ClientHello that names `host` in its server_name extension.
fn old_client_hello(host: &str) -> Vec<u8> {
    /// `bytes` after `prefix` and a big-endian length of `width` bytes.
    fn sized(prefix: &[u8], width: usize, bytes: &[u8]) -> Vec<u8> {
        let length = bytes.len().to_be_bytes();
        let mut all = prefix.to_vec();
        all.extend_from_slice(&length[length.len() - width..]);
        all.extend_from_slice(bytes);
        all
    }
    let name = sized(&[0], 2, host.as_bytes()); // host_name
    let extension = sized(&[0, 0], 2, &sized(&[], 2, &name)); // server_name
    let mut body = vec![3, 1]; // TLS 1.0
    body.extend_from_slice(&[0x5a; 32]); // random
    body.push(0); // no session ID
    body.extend_from_slice(&[0, 2, 0, 0x2f]); // TLS_RSA_WITH_AES_128_CBC_SHA
    body.extend_from_slice(&[1, 0]); // no compression
    body.extend_from_slice(&sized(&[], 2, &extension));
    sized(&[0x16, 3, 1], 2, &sized(&[1], 3, &body))
}

/// Sends bytes that no TLS listener accepts and waits until it closes.
fn send_refused_bytes(port: u16, bytes: &[u8]) {
    let mut stream = connect(port);
    stream
        .write_all(bytes)
        .unwrap_or_else(|error| panic!("send refused bytes: {error}"));
    if let Err(error) = stream.read_to_end(&mut Vec::new()) {
        assert!(
            matches!(
                error.kind(),
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
            ),
            "refused connection stayed open: {error}"
        );
    }
}

/// `event`, `listener`, `role`, `item` and `phase` of each config warning, in
/// sorted order. An absent field is `-`.
fn config_warnings(lines: &[Value]) -> Vec<[String; 5]> {
    let mut found: Vec<_> = lines
        .iter()
        .filter(|line| line["phase"].is_string() || line["event"] == "plaintext_ws_enabled")
        .map(|line| {
            ["event", "listener", "role", "item", "phase"]
                .map(|key| {
                    line.get(key)
                        .map_or("-", |value| value.as_str().unwrap_or("?"))
                })
                .map(str::to_owned)
        })
        .collect();
    found.sort();
    found
}

/// The warnings of ops-info-v2 1.5 when `item` is in all six allow lists, both
/// proxy lists hold `::/0`, and both roles take tickets on every listener.
fn expected_warnings(item: &str, phase: &str) -> Vec<[String; 5]> {
    let mut expected = vec![
        ["allow_all_source", "tcp_viewer", "-", item, phase],
        ["allow_all_source", "tcp_server", "-", item, phase],
        ["allow_all_source", "ws", "viewer", item, phase],
        ["allow_all_source", "ws", "server", item, phase],
        ["allow_all_source", "wss", "viewer", item, phase],
        ["allow_all_source", "wss", "server", item, phase],
        ["trust_all_proxies", "ws", "-", "::/0", phase],
        ["trust_all_proxies", "wss", "-", "::/0", phase],
        ["ticket_tcp_bypass", "tcp_viewer", "viewer", "-", phase],
        ["ticket_tcp_bypass", "tcp_server", "server", "-", phase],
        ["ticket_plaintext_ws", "ws", "viewer", "-", phase],
        ["ticket_plaintext_ws", "ws", "server", "-", phase],
    ];
    if phase == "startup" {
        // Not a reload key, so the event has no phase.
        expected.push(["plaintext_ws_enabled", "ws", "-", "-", "-"]);
    }
    let mut expected: Vec<_> = expected
        .into_iter()
        .map(|row| row.map(str::to_owned))
        .collect();
    expected.sort();
    expected
}

/// A config edit that gives every allow list `allow` and both proxy lists
/// `proxies`.
fn source_lists(allow: &[&str], proxies: &[&str]) -> Value {
    json!({
        "relay.tcp_viewer.allow": allow,
        "relay.tcp_server.allow": allow,
        "relay.ws.viewer.allow": allow,
        "relay.ws.server.allow": allow,
        "relay.wss.viewer.allow": allow,
        "relay.wss.server.allow": allow,
        "relay.ws.trusted_proxies": proxies,
        "relay.wss.trusted_proxies": proxies,
    })
}

/// The config of `relay` with HTTPS management, tickets of `issuers` for both
/// roles on WS and WSS, and lists that cause every source warning.
fn https_config(relay: &RunningRelay, cert: &Path, key: &Path, issuers: &[Issuer; 2]) -> String {
    let base = relay.config_text();
    let files = format!(
        "config_edit = true\ncert_file = '{}'\nkey_file = '{}'\n",
        cert.display(),
        key.display()
    );
    let mut config = base.replace("config_edit = true\n", &files);
    assert!(config != base, "no management table to change");
    config.push_str("[reload]\nsettle_secs = 1\npoll_secs = 5\n[metrics]\nenabled = true\n");
    for listener in ["ws", "wss"] {
        // `::/0` never matches the IPv4 peers of this test.
        config = config.replace(
            &format!("[relay.{listener}]\n"),
            &format!("[relay.{listener}]\ntrusted_proxies = [\"::/0\"]\n"),
        );
        config.push_str(&format!(
            "[relay.{listener}.server]\nenabled = true\nallow = [\"127.0.0.1\"]\n"
        ));
    }
    for issuer in issuers {
        let role = issuer.role;
        std::fs::write(relay.dir.join(format!("{role}.jwks")), issuer.signer.jwks())
            .unwrap_or_else(|error| panic!("write {role} keys: {error}"));
        config.push_str(&format!(
            "[relay.ticket.{role}]\nenabled = true\nissuer = '{}'\nrelay_host = '{}'\n\
             max_lifetime_secs = 600\npublic_keys_file = '{role}.jwks'\n",
            issuer.iss, issuer.host
        ));
    }
    config.replace("allow = [\"127.0.0.1\"]", "allow = [\"0.0.0.0/0\"]")
}

#[test]
fn fv_logging_https_and_wss_never_print_generated_secrets() {
    let _lock = lock_ports();
    let rounds = if crate::fv::extended() { 4 } else { 1 };
    let seed = 0x0367_0379_u64;
    let mut rng = Rng(seed);
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/adapters/tests/fixtures/tls");
    let cert = fixture.join("server-chain.pem");
    let key = fixture.join("server-key-p256.pem");
    let issuers = [
        Issuer {
            role: "server",
            signer: Signer::generate(),
            iss: rng.secret("Issuer"),
            host: rng.secret("Host"),
        },
        // The names that `check_admin_session` signs for.
        Issuer {
            role: "viewer",
            signer: Signer::generate(),
            iss: "issuer/viewer".to_owned(),
            host: "relay.example".to_owned(),
        },
    ];
    // The shared fixture has no HTTPS management, so its process only makes
    // the files and the ports.
    let mut relay = RunningRelay::start_with_config_edit(
        "fv-https",
        "",
        10,
        32,
        Some(WssFiles {
            cert: &cert,
            key: &key,
        }),
        true,
    );
    let config = https_config(&relay, &cert, &key, &issuers);
    relay.restart(&config);

    // FV-379: the start and warning lines of this process.
    let lines = relay.events(0);
    assert_eq!(lines[0]["event"], "server_starting");
    assert_eq!(lines[0]["log_contract"], "ops-info/2.3.0");
    assert_eq!(
        config_warnings(&lines),
        expected_warnings("0.0.0.0/0", "startup")
    );
    crate::fv::hit("379");
    let ready = some(
        lines.iter().find(|line| line["event"] == "server_ready"),
        "server_ready",
    );
    let wss = some(
        ready["listeners"]
            .as_array()
            .and_then(|all| all.iter().find(|item| item["name"] == "wss"))
            .and_then(|item| item["listen"].as_str()?.rsplit(':').next()?.parse().ok()),
        "wss port",
    );
    let client = TlsClient::new(&relay, wss, &fixture.join("root-ca.pem"));

    // Tickets issued within the first second count as issued before the start.
    std::thread::sleep(Duration::from_millis(1100));
    let stored = std::fs::read_to_string(relay.dir.join("accounts.toml"))
        .unwrap_or_else(|error| panic!("accounts: {error}"));
    let private =
        std::fs::read_to_string(&key).unwrap_or_else(|error| panic!("read TLS key: {error}"));
    let jwks = issuers.each_ref().map(|issuer| issuer.signer.jwks());
    let mut secrets = file_secrets(password_hash(&stored), &[&private], &[&jwks[0], &jwks[1]]);
    secrets.extend([
        ("config value", issuers[0].iss.clone()),
        ("config value", issuers[0].host.clone()),
    ]);

    let first = client.login(None);
    secrets.push(("session cookie", first.cookie.clone()));
    secrets.push(("CSRF token", first.csrf.clone()));
    let after = relay.lines().len();
    client.edit(&first, &source_lists(&["127.0.0.1"], &[]));
    relay.wait_event(after, "config_edited", None);
    assert!(
        config_warnings(&relay.events(after)).is_empty(),
        "a warning without its cause"
    );
    let admin = check_admin_session(
        &relay,
        &client,
        &mut rng,
        &issuers[1].signer,
        Some(&first),
        &mut secrets,
        &format!("seed {seed:#x} HTTPS admin"),
    );

    for round in 0..rounds {
        for listeners in [["wss", "wss"], ["wss", "ws"], ["ws", "wss"], ["ws", "ws"]] {
            check_ticket_session(
                &client,
                &admin,
                &mut rng,
                &issuers,
                listeners,
                &mut secrets,
                &format!("seed {seed:#x} round {round} {listeners:?}"),
            );
        }
    }

    // Input that ends in the TLS layer: a server name in an old ClientHello,
    // and an HTTP request with credentials that was sent without TLS.
    for (listener, port) in [("management", relay.management), ("wss", wss)] {
        let context = format!("seed {seed:#x} refused TLS on {listener}");
        let host = rng.secret("Name");
        let after = relay.lines().len();
        send_refused_bytes(port, &old_client_hello(&host));
        let refused = relay.wait_event(
            after,
            "connection_rejected",
            Some("tls_version_unsupported"),
        );
        assert!(
            refused["listener"] == listener && refused.get("role").is_none(),
            "{context}: entry point"
        );
        let plain = rng.secret("Plain");
        let after = relay.lines().len();
        send_refused_bytes(
            port,
            format!(
                "GET /{plain} HTTP/1.1\r\n{}\r\nX-CSRF-Token: {}\r\n\r\n",
                admin.cookie_header(),
                admin.csrf
            )
            .as_bytes(),
        );
        // The contract gives the management listener no line for this.
        if listener == "wss" {
            let aborted = relay.wait_event(after, "connection_aborted", None);
            assert!(
                aborted["listener"] == "wss"
                    && aborted["stage"] == "tls"
                    && aborted.get("role").is_none(),
                "{context}: abort fields"
            );
        }
        secrets.extend([("server name", host), ("request without TLS", plain)]);
        assert_hidden(&context, &client.outputs(&admin), &spelled(&secrets));
        crate::fv::hit("367");
    }

    // Refused logins over HTTPS: a wrong password, an unknown account, and a
    // body that is not JSON.
    let json_type = ["Content-Type: application/json".to_owned()];
    let unknown = format!("sx{:016x}{:012x}", rng.next(), rng.next() >> 16);
    for account in ["alice", unknown.as_str()] {
        let password = rng.secret("Password");
        let after = relay.lines().len();
        let body = json!({"account": account, "password": password}).to_string();
        let refused = client.call("POST", "/api/v1/session", &json_type, &body);
        assert_eq!(refused.status, 401, "refused HTTPS login");
        relay.wait_event(after, "admin_login_failed", None);
        secrets.push(("password", password));
    }
    let malformed = rng.secret("Body");
    let body = format!(r#"{{"account":"alice","password":"{malformed}"#);
    let refused = client.call("POST", "/api/v1/session", &json_type, &body);
    assert_eq!(refused.status, 400, "malformed HTTPS login");
    secrets.extend([
        ("unknown account name", unknown),
        ("request body", malformed),
    ]);

    // FV-379: TCP listeners have one role, so their accepts carry it.
    for (listener, role) in [("tcp_server", "server"), ("tcp_viewer", "viewer")] {
        let after = relay.lines().len();
        let (_stream, conn) = if role == "server" {
            relay.connect_server()
        } else {
            relay.connect_viewer()
        };
        let accepted = relay.wait_event(after, "connection_accepted", None);
        assert!(
            accepted["conn_id"] == conn.as_str()
                && accepted["listener"] == listener
                && accepted["role"] == role,
            "{listener}: accept fields"
        );
        crate::fv::hit("379");
    }

    // FV-379: the same warnings when an edit brings their causes back.
    let tickets = |enabled: bool| {
        json!({
            "relay.ticket.viewer.enabled": enabled,
            "relay.ticket.server.enabled": enabled,
        })
    };
    let after = relay.lines().len();
    client.edit(&admin, &tickets(false));
    relay.wait_event(after, "config_edited", None);
    let mut changes = source_lists(&["::/0", "127.0.0.1"], &["::/0"]);
    changes["relay.ticket.viewer.enabled"] = json!(true);
    changes["relay.ticket.server.enabled"] = json!(true);
    // The denied address of `check_admin_session` may not overlap `::/0`.
    changes["relay.deny.sources"] = json!([]);
    let after = relay.lines().len();
    client.edit(&admin, &changes);
    relay.wait_event(after, "config_edited", None);
    assert_eq!(
        config_warnings(&relay.events(after)),
        expected_warnings("::/0", "reload")
    );
    crate::fv::hit("379");

    let outputs = client.outputs(&admin);
    assert_hidden(&format!("seed {seed:#x} end"), &outputs, &spelled(&secrets));
    crate::fv::hit("367");
}
