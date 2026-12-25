//! System tests of `vnc-relay serve`: the start order, exit codes,
//! diagnostic lines, and operation log lines of docs/contracts/cli-v1.md
//! §1.5, §1.8, §2 and docs/contracts/ops-info-v2.md §1.1, §1.5, §1.6, the
//! source IP check of the TCP entry points (relay spec §3.1 step 1), and
//! the relay connection limit L and the initial exchange time H.

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::version::{TLS12, TLS13};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

const BIN: &str = env!("CARGO_BIN_EXE_vnc-relay");

/// 16 and 32 zero bytes in unpadded Base64. Test data, not a real hash.
const SALT: &str = "AAAAAAAAAAAAAAAAAAAAAA";
const HASH: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

const EXIT_LIMIT: Duration = Duration::from_secs(20);

/// Requests that carry no login. Each one gets `401 unauthenticated` with no data.
const LOGIN_LESS_REQUESTS: [(&str, &str); 8] = [
    ("GET", "/api/v1/session"),
    ("GET", "/api/v1/summary"),
    ("GET", "/api/v1/waiting"),
    ("GET", "/api/v1/sessions"),
    ("GET", "/api/v1/sessions/ses_3k9d2m7q4x8v1b6n5c0z2h4w7y"),
    ("GET", "/api/v1/closed-sessions"),
    ("GET", "/api/v1/logs"),
    (
        "POST",
        "/api/v1/sessions/ses_3k9d2m7q4x8v1b6n5c0z2h4w7y/terminate",
    ),
];

/// True when `body` is only the error object of management-api-v1 §2.1 with
/// the code `unauthenticated`: no other field and no query data.
fn is_bare_unauthenticated(body: &str) -> bool {
    body.strip_prefix(r#"{"error":{"code":"unauthenticated","message":""#)
        .and_then(|rest| rest.strip_suffix(r#""}}"#))
        .is_some_and(|message| !message.contains('"'))
}

/// Tests pick free ports by binding port 0 and releasing it. Two tests that
/// run at the same time can get the same port, so tests that bind take this
/// lock first.
static PORTS_LOCK: Mutex<()> = Mutex::new(());

fn lock_ports() -> MutexGuard<'static, ()> {
    PORTS_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Listener ports of one test config, in bind order.
#[derive(Clone, Copy)]
struct Ports {
    status: u16,
    management: u16,
    tcp_viewer: u16,
    tcp_server: u16,
}

impl Ports {
    fn free() -> Self {
        Self::free_on("127.0.0.1:0")
    }

    /// Ports that `probe` (an address with port 0) can bind. A listener on
    /// `[::]` also needs the port free on every 127.0.0.x, where earlier
    /// tests leave client sockets, so such a test probes `[::]:0`.
    fn free_on(probe: &str) -> Self {
        // Hold all four until every port is chosen so that they differ.
        let holders: Vec<TcpListener> = (0..4)
            .map(|_| TcpListener::bind(probe).unwrap_or_else(|e| panic!("free port: {e}")))
            .collect();
        let port = |i: usize| {
            holders[i]
                .local_addr()
                .unwrap_or_else(|e| panic!("local addr: {e}"))
                .port()
        };
        Self {
            status: port(0),
            management: port(1),
            tcp_viewer: port(2),
            tcp_server: port(3),
        }
    }

    fn all(self) -> [u16; 4] {
        [
            self.status,
            self.management,
            self.tcp_viewer,
            self.tcp_server,
        ]
    }
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl Run {
    /// `(code, key)` of every `error[..]` line; an absent key is empty.
    fn errors(&self) -> Vec<(String, String)> {
        self.stderr
            .lines()
            .filter_map(|line| line.strip_prefix("error["))
            .map(|rest| {
                let (code, rest) = rest.split_once(']').unwrap_or((rest, ""));
                let key = rest
                    .strip_prefix(" key=")
                    .and_then(|rest| rest.split_once(':'))
                    .map_or("", |(key, _)| key);
                (code.to_owned(), key.to_owned())
            })
            .collect()
    }

    fn assert_no_secret(&self) {
        for text in [&self.stdout, &self.stderr] {
            assert!(
                !text.contains(HASH) && !text.contains(SALT),
                "secret in output: {text}"
            );
        }
    }
}

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(code, key)| ((*code).to_owned(), (*key).to_owned()))
        .collect()
}

/// The string value of `"name":"value"` in one log line. Values in these
/// tests hold no quote, so a plain search is enough. The ops-info contract
/// tests parse lines as JSON.
fn field<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let start = line.find(&format!("\"{name}\":\""))? + name.len() + 4;
    let rest = &line[start..];
    rest.find('"').map(|end| &rest[..end])
}

/// The `event` of each log line, in order.
fn events(log: &str) -> Vec<&str> {
    log.lines()
        .map(|line| field(line, "event").unwrap_or_else(|| panic!("no event: {line}")))
        .collect()
}

/// `events` without connection events. `wait_listening` connects to the
/// TCP entry points from 127.0.0.1, so a running server logs those probes.
/// Only the Unix signal tests stop a running server and read its whole log.
#[cfg(unix)]
fn lifecycle_events(log: &str) -> Vec<&str> {
    events(log)
        .into_iter()
        .filter(|event| !event.starts_with("connection_"))
        .collect()
}

/// `(reason, config_key)` of each `startup_failed` line; an absent key is
/// empty.
fn startup_failures(log: &str) -> Vec<(String, String)> {
    log.lines()
        .filter(|line| field(line, "event") == Some("startup_failed"))
        .map(|line| {
            let reason = field(line, "reason").unwrap_or_else(|| panic!("no reason: {line}"));
            let key = field(line, "config_key").unwrap_or("");
            (reason.to_owned(), key.to_owned())
        })
        .collect()
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vnc-relay-serve-{}-{name}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir)
            .unwrap_or_else(|error| panic!("clear {}: {error}", dir.display()));
    }
    std::fs::create_dir_all(&dir)
        .unwrap_or_else(|error| panic!("create {}: {error}", dir.display()));
    dir
}

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .unwrap_or_else(|error| panic!("chmod {}: {error}", path.display()));
    }
}

fn config_text(ports: Ports) -> String {
    format!(
        r#"
[admin]
accounts_file = "admin-accounts.toml"

[management]
listen = "127.0.0.1:{}"

[status]
listen = "127.0.0.1:{}"

[relay.tcp_viewer]
enabled = true
listen = "127.0.0.1:{}"
allow = ["127.0.0.1"]

[relay.tcp_server]
enabled = true
listen = "127.0.0.1:{}"
allow = ["127.0.0.1"]
"#,
        ports.management, ports.status, ports.tcp_viewer, ports.tcp_server
    )
}

fn accounts_text(params: &str) -> String {
    format!(
        "version = 1\n\n[[account]]\nname = \"alice\"\npassword_hash = \"$argon2id$v=19${params}${SALT}${HASH}\"\n"
    )
}

/// Writes a valid config and account file into a new directory and returns
/// the config path.
fn valid_setup(name: &str, ports: Ports) -> PathBuf {
    setup_with(name, &config_text(ports))
}

/// Writes `config` and a valid account file into a new directory and returns
/// the config path.
fn setup_with(name: &str, config: &str) -> PathBuf {
    let dir = temp_dir(name);
    write(
        &dir.join("admin-accounts.toml"),
        &accounts_text("m=19456,t=2,p=1"),
    );
    let config_path = dir.join("relay.toml");
    write(&config_path, config);
    config_path
}

fn spawn(config: &Path) -> Child {
    Command::new(BIN)
        .arg("serve")
        .arg("--config")
        .arg(config)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("spawn {BIN}: {error}"))
}

fn wait_exit(child: &mut Child) -> ExitStatus {
    let deadline = Instant::now() + EXIT_LIMIT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                panic!("vnc-relay did not exit in {EXIT_LIMIT:?}");
            }
            Err(error) => panic!("wait: {error}"),
        }
    }
}

/// Waits for exit and collects the output. stdout and stderr stay small,
/// so the child never blocks on a full pipe.
fn finish(mut child: Child) -> Run {
    let status = wait_exit(&mut child);
    Run {
        code: status.code(),
        stdout: read_all(child.stdout.as_mut()),
        stderr: read_all(child.stderr.as_mut()),
    }
}

fn read_all(stream: Option<&mut impl Read>) -> String {
    let mut text = String::new();
    if let Some(stream) = stream {
        stream
            .read_to_string(&mut text)
            .unwrap_or_else(|error| panic!("read output: {error}"));
    }
    text
}

fn serve(config: &Path) -> Run {
    finish(spawn(config))
}

fn connects(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok()
}

/// Every port can be bound again: the process released its listeners.
fn assert_released(ports: Ports) {
    for port in ports.all() {
        if let Err(error) = TcpListener::bind(("127.0.0.1", port)) {
            panic!("port {port} not released: {error}");
        }
    }
}

/// Waits until every port accepts a TCP connection. Fails early with the
/// output when the child exits.
fn wait_listening(child: &mut Child, ports: Ports) {
    let deadline = Instant::now() + EXIT_LIMIT;
    while !ports.all().into_iter().all(connects) {
        if let Ok(Some(status)) = child.try_wait() {
            let mut stderr = String::new();
            if let Some(stream) = child.stderr.as_mut() {
                let _ = stream.read_to_string(&mut stderr);
            }
            panic!("vnc-relay exited early ({status}): {stderr}");
        }
        assert!(
            Instant::now() < deadline,
            "listeners not ready in {EXIT_LIMIT:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Kills the child if a test fails before it stops the child itself.
struct Guard(Option<Child>);

impl Guard {
    fn child(&mut self) -> &mut Child {
        self.0
            .as_mut()
            .unwrap_or_else(|| panic!("child already taken"))
    }

    /// Hands the child over for a signal test (Unix only).
    #[cfg(unix)]
    fn take(&mut self) -> Child {
        self.0
            .take()
            .unwrap_or_else(|| panic!("child already taken"))
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(unix)]
fn send_signal(child: &Child, name: &str) {
    let status = Command::new("kill")
        .arg(format!("-{name}"))
        .arg(child.id().to_string())
        .status()
        .unwrap_or_else(|error| panic!("kill -{name}: {error}"));
    assert!(status.success(), "kill -{name} failed: {status}");
}

/// spec: operations.md:OPS-001
/// spec: operations.md:OPS-012 partial
#[test]
fn rejects_invalid_config_with_exit_code_3_and_every_cause() {
    let dir = temp_dir("bad-config");
    let config = dir.join("relay.toml");
    write(
        &config,
        r#"
[admin]

[management]
listen = "127.0.0.1:99999"

[status]
listen = "127.0.0.1:18081"

[relay.tcp_viewer]
enabled = true
listen = "127.0.0.1:18082"
allow = ["198.51.100.300"]

[limits]
admin_connections = 0

[timeouts]
handshake_secs = 121
"#,
    );
    let run = serve(&config);
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    let mut errors = run.errors();
    errors.sort();
    assert_eq!(
        errors,
        pairs(&[
            ("config_ip_item_invalid", "relay.tcp_viewer.allow[0]"),
            ("config_listen_invalid", "management.listen"),
            ("config_missing_key", "admin.accounts_file"),
            ("config_value_out_of_range", "limits.admin_connections"),
            ("config_value_out_of_range", "timeouts.handshake_secs"),
        ])
    );
    // The log output is not known yet, so stdout gets one line per
    // diagnostic. The lines name keys, never the rejected values.
    assert!(
        events(&run.stdout)
            .iter()
            .all(|event| *event == "startup_failed"),
        "{}",
        run.stdout
    );
    let mut logged = startup_failures(&run.stdout);
    logged.sort();
    assert_eq!(logged, errors);
    for value in ["198.51.100.300", "99999", "18082"] {
        assert!(!run.stdout.contains(value), "{value} in {}", run.stdout);
    }
}

/// spec: operations.md:OPS-040 partial
#[test]
fn rejects_reversed_mixed_and_bad_prefix_items_at_start_with_exit_code_3() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("ip-items-start", ports);
    write(
        &config,
        &entry_config(
            ports,
            r#"["203.0.113.20-203.0.113.10", "192.0.2.1-2001:db8::1", "2001:db8::9-2001:db8::1", "192.0.2.1/33"]"#,
            "[]",
        ),
    );
    let run = serve(&config);
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    let mut errors = run.errors();
    errors.sort();
    assert_eq!(
        errors,
        pairs(&[
            ("config_ip_item_invalid", "relay.tcp_viewer.allow[3]"),
            ("config_ip_range_family_mixed", "relay.tcp_viewer.allow[1]"),
            ("config_ip_range_reversed", "relay.tcp_viewer.allow[0]"),
            ("config_ip_range_reversed", "relay.tcp_viewer.allow[2]"),
        ])
    );
    // One line per diagnostic on stdout; the lines name keys, never the
    // rejected values.
    assert!(
        events(&run.stdout)
            .iter()
            .all(|event| *event == "startup_failed"),
        "{}",
        run.stdout
    );
    let mut logged = startup_failures(&run.stdout);
    logged.sort();
    assert_eq!(logged, errors);
    for value in ["203.0.113.20", "2001:db8::9", "192.0.2.1/33"] {
        assert!(!run.stdout.contains(value), "{value} in {}", run.stdout);
    }
}

/// spec: operations.md:OPS-001
#[test]
fn rejects_toml_syntax_error_and_missing_config_file_with_exit_code_3() {
    let dir = temp_dir("syntax");
    let config = dir.join("relay.toml");
    write(&config, "[admin\naccounts_file = \"a.toml\"\n");
    let run = serve(&config);
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    assert_eq!(events(&run.stdout), ["startup_failed"]);
    assert_eq!(
        startup_failures(&run.stdout),
        pairs(&[("config_syntax_error", "")])
    );
    assert_eq!(run.errors(), pairs(&[("config_syntax_error", "")]));
    assert!(
        run.stderr.starts_with("error[config_syntax_error]: "),
        "{}",
        run.stderr
    );

    let run = serve(&dir.join("missing.toml"));
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    assert_eq!(run.errors(), pairs(&[("config_file_unreadable", "")]));
    assert_eq!(
        startup_failures(&run.stdout),
        pairs(&[("config_file_unreadable", "")])
    );
}

/// spec: operations.md:OPS-001
/// spec: operations.md:OPS-012 partial
#[test]
fn refuses_to_start_without_a_usable_account_with_exit_code_5() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("accounts", ports);
    let accounts = config.with_file_name("admin-accounts.toml");
    // (account file text or none, expected code, expected key)
    let cases = [
        (None, "accounts_file_missing", "admin.accounts_file"),
        (
            Some("version = 1\n".to_owned()),
            "accounts_none",
            "admin.accounts_file",
        ),
        (
            Some(accounts_text("m=19456,t=2,p=1").replace("argon2id", "argon2i")),
            "accounts_file_invalid",
            "account[0].password_hash",
        ),
        (
            Some(accounts_text("m=4096,t=2,p=1")),
            "accounts_hash_below_minimum",
            "account[0].password_hash",
        ),
    ];
    for (text, code, key) in cases {
        match &text {
            Some(text) => write(&accounts, text),
            None => {
                let _ = std::fs::remove_file(&accounts);
            }
        }
        let run = serve(&config);
        assert_eq!(run.code, Some(5), "{}", run.stderr);
        // The log names the account file key; keys inside the file stay on
        // stderr.
        assert_eq!(events(&run.stdout), ["server_starting", "startup_failed"]);
        assert_eq!(
            startup_failures(&run.stdout),
            pairs(&[(code, "admin.accounts_file")])
        );
        assert_eq!(run.errors(), pairs(&[(code, key)]));
        run.assert_no_secret();
        // The account stage comes before any listener.
        assert_released(ports);
    }
}

/// Plaintext management on a public address stops at the config check (exit
/// code 3), before any bind.
fn refuses_plaintext_management_on_a_public_address_with_exit_code_3() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let public = with_public_management(ports, &config_text(ports));
    let config = setup_with("plaintext-public", &public);
    let run = serve(&config);
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    let expected = pairs(&[(
        "config_plaintext_management_not_loopback",
        "management.listen",
    )]);
    assert_eq!(run.errors(), expected);
    assert_eq!(startup_failures(&run.stdout), expected);
    assert_eq!(events(&run.stdout), ["startup_failed"]);
    // One stderr line per error, in the `error[code] key=key: message` form.
    let prefix = "error[config_plaintext_management_not_loopback] key=management.listen: ";
    assert!(run.stderr.starts_with(prefix), "{}", run.stderr);
    assert_eq!(run.stderr.lines().count(), 1, "{}", run.stderr);
    // Config checks run before any bind, so every port is still free.
    assert_released(ports);
}

/// spec: operations.md:OPS-034
#[test]
fn refuses_public_plaintext_and_answers_login_less_queries_with_401_on_loopback() {
    // OPS-034 has two conditions; this test runs both.
    refuses_plaintext_management_on_a_public_address_with_exit_code_3();
    answers_api_queries_with_401_without_login_on_loopback_plaintext();
}

/// spec: operations.md:OPS-014
#[test]
fn public_management_never_starts_on_plaintext_or_without_tls_or_an_account() {
    // OPS-014 has four conditions, and this test runs all of them. A plaintext
    // config on a public address does not start. A missing certificate or
    // account does not start it either. The running public HTTPS port gives no
    // HTTP reply to plaintext and answers login-less requests with 401.
    refuses_plaintext_management_on_a_public_address_with_exit_code_3();
    refuses_public_management_without_its_certificate_with_exit_code_3();
    refuses_public_management_without_an_account_with_exit_code_5();
    public_https_refuses_plaintext_and_answers_login_less_requests_with_401();
}

/// Public management with a built-in certificate and an account starts on
/// `0.0.0.0`. A plain HTTP request to its port gets no HTTP reply, and every
/// login-less request gets `401 unauthenticated` with no data over HTTPS.
fn public_https_refuses_plaintext_and_answers_login_less_requests_with_401() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let public = with_public_management(
        ports,
        &management_config(ports, "server-chain.pem", "server-key-p256.pem"),
    );
    let config = setup_with("public-https", &public);
    let mut guard = Guard(Some(spawn(&config)));
    // A listener bound on 0.0.0.0 also answers on 127.0.0.1, so every port connects.
    wait_listening(guard.child(), ports);
    plaintext_request_gets_no_http_reply(ports.management);
    for (method, path) in LOGIN_LESS_REQUESTS {
        let (status, body) = https_request(ports.management, method, path);
        assert_eq!(status, 401, "{method} {path}: {body}");
        assert!(is_bare_unauthenticated(&body), "{method} {path}: {body}");
    }
}

/// `method path` over TLS to the loopback `port`. The client trusts only the
/// test root CA. Returns the status code and the body.
fn https_request(port: u16, method: &str, path: &str) -> (u16, String) {
    let tcp = TcpStream::connect(("127.0.0.1", port))
        .unwrap_or_else(|error| panic!("connect {port}: {error}"));
    tcp.set_read_timeout(Some(EXIT_LIMIT))
        .unwrap_or_else(|error| panic!("read timeout: {error}"));
    let mut stream = tls_peer(tcp);
    let request =
        format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .unwrap_or_else(|error| panic!("request is sent: {error}"));
    stream
        .flush()
        .unwrap_or_else(|error| panic!("request is flushed: {error}"));
    let mut raw = Vec::new();
    // A TLS peer may close without close_notify. The bytes read so far are the reply.
    let _ = stream.read_to_end(&mut raw);
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("no header end: {raw:?}"));
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("no status line: {raw:?}"));
    (status, body.to_owned())
}

/// Wraps a bounded socket in a TLS client that trusts only the test root.
fn tls_peer(tcp: TcpStream) -> StreamOwned<ClientConnection, TcpStream> {
    tls_peer_with_versions(tcp, &[&TLS13, &TLS12])
}

fn tls_peer_with_versions(
    tcp: TcpStream,
    versions: &[&'static rustls::SupportedProtocolVersion],
) -> StreamOwned<ClientConnection, TcpStream> {
    let mut roots = RootCertStore::empty();
    let certs = CertificateDer::pem_file_iter(tls_file("root-ca.pem"))
        .unwrap_or_else(|error| panic!("root CA opens: {error}"));
    for cert in certs {
        let cert = cert.unwrap_or_else(|error| panic!("root CA is PEM: {error}"));
        roots
            .add(cert)
            .unwrap_or_else(|error| panic!("root CA is a certificate: {error}"));
    }
    let config = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_protocol_versions(versions)
    .unwrap_or_else(|error| panic!("client protocol versions: {error}"))
    .with_root_certificates(roots)
    .with_no_client_auth();
    let name = ServerName::try_from("localhost")
        .unwrap_or_else(|error| panic!("server name is valid: {error}"));
    let connection = ClientConnection::new(Arc::new(config), name)
        .unwrap_or_else(|error| panic!("client connection: {error}"));
    StreamOwned::new(connection, tcp)
}

/// Plain HTTP sent to the TLS port. The server must not answer it as HTTP. It
/// may send a TLS alert or nothing, and it may close the connection.
fn plaintext_request_gets_no_http_reply(port: u16) {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .unwrap_or_else(|error| panic!("connect {port}: {error}"));
    stream
        .set_read_timeout(Some(EXIT_LIMIT))
        .unwrap_or_else(|error| panic!("read timeout: {error}"));
    // The server may close before the request is written. That is a refusal too.
    let _ = stream.write_all(b"GET /api/v1/summary HTTP/1.1\r\nHost: x\r\n\r\n");
    let mut reply = Vec::new();
    // A reset or the read timeout ends the reply. The bytes read so far are kept.
    let _ = stream.read_to_end(&mut reply);
    assert!(
        !String::from_utf8_lossy(&reply).contains("HTTP/"),
        "plaintext got an HTTP reply: {reply:?}"
    );
}

/// Public management with the built-in certificate file missing: exit code 3
/// before any bind.
fn refuses_public_management_without_its_certificate_with_exit_code_3() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let public = with_public_management(
        ports,
        &management_config(ports, "no-such-file.pem", "server-key-p256.pem"),
    );
    let config = setup_with("public-cert-missing", &public);
    let run = serve(&config);
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    assert_eq!(events(&run.stdout), ["server_starting", "startup_failed"]);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert_eq!(field(lines[1], "reason"), Some("tls_file_invalid"));
    assert_eq!(field(lines[1], "listener"), Some("management"));
    assert_eq!(field(lines[1], "config_key"), Some("management.cert_file"));
    assert_eq!(
        run.stderr,
        "error[tls_file_invalid] key=management.cert_file: 인증서 파일을 읽을 수 없다.\n"
    );
    // Start-up stops before any listener binds, so every port is still free.
    assert_released(ports);
}

/// Public management with valid TLS and no account file: exit code 5 before
/// any bind.
fn refuses_public_management_without_an_account_with_exit_code_5() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let public = with_public_management(
        ports,
        &management_config(ports, "server-chain.pem", "server-key-p256.pem"),
    );
    let config = setup_with("public-no-account", &public);
    let _ = std::fs::remove_file(config.with_file_name("admin-accounts.toml"));
    let run = serve(&config);
    assert_eq!(run.code, Some(5), "{}", run.stderr);
    assert_eq!(events(&run.stdout), ["server_starting", "startup_failed"]);
    let expected = pairs(&[("accounts_file_missing", "admin.accounts_file")]);
    assert_eq!(startup_failures(&run.stdout), expected);
    assert_eq!(run.errors(), expected);
    run.assert_no_secret();
    // The account stage comes before any listener.
    assert_released(ports);
}

/// spec: operations.md:OPS-002
#[test]
fn fails_before_ready_and_frees_every_port_when_a_port_is_taken_or_tls_fails() {
    // OPS-002 has two conditions; this test runs both.
    fails_with_exit_code_4_and_releases_listeners_when_a_port_is_taken();
    checks_tls_files_before_binding_a_taken_status_port();
}

fn fails_with_exit_code_4_and_releases_listeners_when_a_port_is_taken() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("port-taken", ports);
    let taken = TcpListener::bind(("127.0.0.1", ports.tcp_viewer))
        .unwrap_or_else(|error| panic!("take port: {error}"));
    let run = serve(&config);
    assert_eq!(run.code, Some(4), "{}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert_eq!(events(&run.stdout), ["server_starting", "startup_failed"]);
    assert_eq!(field(lines[1], "reason"), Some("listener_bind_failed"));
    assert_eq!(field(lines[1], "listener"), Some("tcp_viewer"));
    assert_eq!(
        field(lines[1], "config_key"),
        Some("relay.tcp_viewer.listen")
    );
    assert_eq!(field(lines[1], "detail"), Some("이미 사용 중이다."));
    assert!(!run.stdout.contains("127.0.0.1"), "{}", run.stdout);
    assert_eq!(
        run.stderr,
        format!(
            "error[listener_bind_failed] key=relay.tcp_viewer.listen: 127.0.0.1:{}에 바인드할 수 없다. 이미 사용 중이다.\n",
            ports.tcp_viewer
        )
    );
    drop(taken);
    // Status and management were bound before the failure and are free again.
    assert_released(ports);
}

/// Path of a fixture in `crates/adapters/tests/fixtures/tls`, for a TOML
/// literal string (no escapes, so Windows separators are safe).
fn tls_file(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates/adapters/tests/fixtures/tls")
        .join(name)
        .display()
        .to_string()
}

/// Valid config with an enabled WSS entry point that uses `cert` and `key`.
fn wss_config(ports: Ports, cert: &str, key: &str) -> String {
    // The four holders of `ports` are already closed, so the OS may hand one
    // of those ports out again. A repeat would fail with config_listen_conflict.
    let wss_port = loop {
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .unwrap_or_else(|error| panic!("free port: {error}"))
            .port();
        if !ports.all().contains(&port) {
            break port;
        }
    };
    format!(
        "{}\n[relay.wss]\nlisten = '127.0.0.1:{wss_port}'\ncert_file = '{}'\nkey_file = '{}'\n[relay.wss.viewer]\nenabled = true\nallow = ['127.0.0.1']\n",
        config_text(ports),
        tls_file(cert),
        tls_file(key)
    )
}

/// Valid config whose management listener uses `cert` and `key`.
fn management_config(ports: Ports, cert: &str, key: &str) -> String {
    config_text(ports).replacen(
        "[management]\n",
        &format!(
            "[management]\ncert_file = '{}'\nkey_file = '{}'\n",
            tls_file(cert),
            tls_file(key)
        ),
        1,
    )
}

/// Minimal legacy ClientHello, matching the management adapter test helper.
/// TLS 1.0 and 1.1 offer one cipher suite and no extensions.
fn legacy_client_hello(version: [u8; 2]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&version);
    body.extend_from_slice(&[0x5A; 32]); // random
    body.push(0); // empty session ID
    body.extend_from_slice(&[0x00, 0x02, 0x00, 0x2F]); // TLS_RSA_WITH_AES_128_CBC_SHA
    body.extend_from_slice(&[0x01, 0x00]); // null compression
    body.extend_from_slice(&[0x00, 0x00]); // no extensions
    let mut handshake = vec![0x01]; // ClientHello
    handshake.extend_from_slice(&body.len().to_be_bytes()[std::mem::size_of::<usize>() - 3..]);
    handshake.extend_from_slice(&body);
    let mut record = vec![0x16, 0x03, 0x01]; // handshake record
    record.extend_from_slice(&handshake.len().to_be_bytes()[std::mem::size_of::<usize>() - 2..]);
    record.extend_from_slice(&handshake);
    record
}

/// spec: operations.md:OPS-036 partial
#[test]
fn management_legacy_tls_rejections_have_exact_json_fields_and_keep_tls12_available() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = setup_with(
        "management-legacy-tls-log",
        &(management_config(ports, "server-chain.pem", "server-key-p256.pem")
            + "\n[log]\noutput = 'relay.log'\n"),
    );
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);
    wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));

    // Distinct peer IPs correlate each rejection without adding a conn_id,
    // which management connections must not have (ops-info-v1 §1.5).
    for (source, version) in [(2, [0x03, 0x01]), (3, [0x03, 0x02])] {
        let mut stream = connect_from([127, 0, 0, source], ports.management);
        stream
            .write_all(&legacy_client_hello(version))
            .unwrap_or_else(|error| panic!("send TLS {version:02x?} hello: {error}"));
        assert!(
            closed_within(&mut stream, EXIT_LIMIT),
            "TLS {version:02x?} connection stayed open"
        );
        let ip = format!("127.0.0.{source}");
        wait_for_line(&log, |line| {
            is(line, "connection_rejected", "management", &ip)
        });
    }

    let tcp = connect_from([127, 0, 0, 4], ports.management);
    let mut tls12 = tls_peer_with_versions(tcp, &[&TLS12]);
    while tls12.conn.is_handshaking() {
        tls12
            .conn
            .complete_io(&mut tls12.sock)
            .unwrap_or_else(|error| panic!("TLS 1.2 still negotiates after rejections: {error}"));
    }
    assert_eq!(
        tls12.conn.protocol_version(),
        Some(rustls::ProtocolVersion::TLSv1_2)
    );
    drop(tls12);
    // Stop the producer before counting, so a delayed duplicate cannot escape
    // the final JSON Lines assertions.
    drop(guard);
    let text = read_log(&log);
    assert!(text.ends_with('\n'), "incomplete JSON line: {text}");
    assert!(!text.contains('\r'), "log must use LF on both OSes: {text}");
    let objects: Vec<serde_json::Value> = text
        .lines()
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("invalid JSON log line {line:?}: {error}"))
        })
        .collect();
    for ip in ["127.0.0.2", "127.0.0.3"] {
        let rejections: Vec<_> = objects
            .iter()
            .filter(|object| object["event"] == "connection_rejected" && object["peer_ip"] == ip)
            .collect();
        assert_eq!(rejections.len(), 1, "{ip}: {text}");
        let object = rejections[0]
            .as_object()
            .unwrap_or_else(|| panic!("log line is not an object: {}", rejections[0]));
        let mut keys: Vec<_> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "event", "level", "listener", "peer_ip", "reason", "stage", "ts"
            ],
            "{ip}: {object:?}"
        );
        assert_eq!(object["level"], "warn");
        assert_eq!(object["event"], "connection_rejected");
        assert_eq!(object["stage"], "tls");
        assert_eq!(object["reason"], "tls_version_unsupported");
        assert_eq!(object["listener"], "management");
        assert_eq!(object["peer_ip"], ip);
        let ts = object["ts"]
            .as_str()
            .unwrap_or_else(|| panic!("ts is not a string: {object:?}"));
        // Same UTC millisecond shape as ops_info_contract::assert_timestamp.
        assert_eq!(ts.len(), 24, "{ts}");
        for (index, byte) in ts.bytes().enumerate() {
            match index {
                4 | 7 => assert_eq!(byte, b'-', "{ts}"),
                10 => assert_eq!(byte, b'T', "{ts}"),
                13 | 16 => assert_eq!(byte, b':', "{ts}"),
                19 => assert_eq!(byte, b'.', "{ts}"),
                23 => assert_eq!(byte, b'Z', "{ts}"),
                _ => assert!(byte.is_ascii_digit(), "{ts}"),
            }
        }
    }
}

/// `config` with the management listener on the public address `0.0.0.0`.
/// Only tests whose start-up stops before any bind use it.
fn with_public_management(ports: Ports, config: &str) -> String {
    config.replace(
        &format!("listen = \"127.0.0.1:{}\"", ports.management),
        &format!("listen = \"0.0.0.0:{}\"", ports.management),
    )
}

/// spec: operations.md:OPS-002 partial
#[test]
fn fails_with_exit_code_3_when_wss_key_does_not_match() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = setup_with(
        "wss-key-mismatch",
        &wss_config(ports, "server-chain.pem", "other-key-p256.pem"),
    );
    let run = serve(&config);
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    assert_eq!(events(&run.stdout), ["server_starting", "startup_failed"]);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert_eq!(field(lines[1], "reason"), Some("tls_file_invalid"));
    assert_eq!(field(lines[1], "listener"), Some("wss"));
    assert_eq!(field(lines[1], "config_key"), Some("relay.wss.key_file"));
    assert_eq!(field(lines[1], "detail"), None);
    assert_eq!(
        run.stderr,
        "error[tls_file_invalid] key=relay.wss.key_file: 개인키가 인증서와 맞지 않다.\n"
    );
    assert_released(ports);
}

/// spec: operations.md:OPS-002 partial
#[test]
fn fails_with_exit_code_3_when_management_certificate_is_missing() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = setup_with(
        "management-cert-missing",
        &management_config(ports, "no-such-file.pem", "server-key-p256.pem"),
    );
    let run = serve(&config);
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    assert_eq!(events(&run.stdout), ["server_starting", "startup_failed"]);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert_eq!(field(lines[1], "reason"), Some("tls_file_invalid"));
    assert_eq!(field(lines[1], "listener"), Some("management"));
    assert_eq!(field(lines[1], "config_key"), Some("management.cert_file"));
    assert_eq!(
        run.stderr,
        "error[tls_file_invalid] key=management.cert_file: 인증서 파일을 읽을 수 없다.\n"
    );
    assert_released(ports);
}

/// Management TLS files in `dir`, whose key does not match its certificate,
/// and a ticket key file in `dir`.
fn split_directory_config(ports: Ports, dir: &str) -> String {
    config_text(ports).replacen(
        "[management]\n",
        &format!("[management]\ncert_file = '{dir}/cert.pem'\nkey_file = '{dir}/key.pem'\n"),
        1,
    ) + &format!(
        "\n[relay.ticket.viewer]\nenabled = true\nissuer = 'issuer.example'\nrelay_host = 'relay.example'\npublic_keys_file = '{dir}/viewer.jwks'\n"
    )
}

/// Denies listing a directory until dropped. Its files stay readable, but the
/// OS refuses to watch it.
struct Unwatchable(PathBuf);

impl Unwatchable {
    fn new(dir: &Path) -> Self {
        #[cfg(windows)]
        Self::icacls(dir, &["/deny", "*S-1-1-0:(RD)"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o311))
                .unwrap_or_else(|error| panic!("chmod {}: {error}", dir.display()));
        }
        let denied = Self(dir.to_path_buf());
        assert!(
            std::fs::read_dir(dir).is_err(),
            "the directory can still be listed; do not run this test as root"
        );
        denied
    }

    #[cfg(windows)]
    fn icacls(dir: &Path, args: &[&str]) {
        let status = Command::new("icacls")
            .arg(dir)
            .args(args)
            .stdout(Stdio::null())
            .status()
            .unwrap_or_else(|error| panic!("icacls: {error}"));
        assert!(status.success(), "icacls {args:?} failed");
    }
}

impl Drop for Unwatchable {
    fn drop(&mut self) {
        #[cfg(windows)]
        Self::icacls(&self.0, &["/remove:d", "*S-1-1-0"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
        }
    }
}

/// spec: operations.md:OPS-028 partial
#[test]
fn change_detection_is_prepared_before_the_tls_and_ticket_files_are_checked() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = setup_with("watch-before-files", &split_directory_config(ports, "tls"));
    let dir = config.with_file_name("tls");
    std::fs::create_dir(&dir).unwrap_or_else(|error| panic!("create tls: {error}"));
    for (fixture, name) in [
        ("server-chain.pem", "cert.pem"),
        ("other-key-p256.pem", "key.pem"),
    ] {
        std::fs::copy(tls_file(fixture), dir.join(name))
            .unwrap_or_else(|error| panic!("copy {fixture}: {error}"));
    }
    write(&dir.join("viewer.jwks"), "{}");
    let denied = Unwatchable::new(&dir);
    let run = serve(&config);
    drop(denied);
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    let expected = pairs(&[("watch_unavailable", "")]);
    assert_eq!(startup_failures(&run.stdout), expected);
    assert_eq!(run.errors(), expected);
    assert_released(ports);
    // The same files fail their own checks once the directory can be watched.
    let run = serve(&config);
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    let expected = pairs(&[
        ("tls_file_invalid", "management.key_file"),
        (
            "ticket_keys_invalid",
            "relay.ticket.viewer.public_keys_file",
        ),
    ]);
    assert_eq!(startup_failures(&run.stdout), expected);
    assert_eq!(run.errors(), expected);
    assert_released(ports);
}

/// A missing directory is the path error of the files in it, not a failure of
/// change detection, although the directory cannot be watched either.
///
/// spec: operations.md:OPS-002 partial
/// spec: operations.md:OPS-070 partial
#[test]
fn a_missing_tls_or_ticket_directory_is_reported_under_its_config_key() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = setup_with(
        "missing-tls-directory",
        &split_directory_config(ports, "no-such-directory"),
    );
    let run = serve(&config);
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    let expected = pairs(&[
        ("tls_file_invalid", "management.cert_file"),
        (
            "ticket_keys_invalid",
            "relay.ticket.viewer.public_keys_file",
        ),
    ]);
    assert_eq!(startup_failures(&run.stdout), expected);
    assert_eq!(run.errors(), expected);
    assert_released(ports);
}

fn checks_tls_files_before_binding_a_taken_status_port() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = setup_with(
        "tls-before-bind",
        &wss_config(ports, "server-chain.pem", "other-key-p256.pem"),
    );
    // Status is the first listener bound. If the TLS check ran after the
    // binds, this held port would fail with exit code 4 instead.
    let taken = TcpListener::bind(("127.0.0.1", ports.status))
        .unwrap_or_else(|error| panic!("hold status port: {error}"));
    let run = serve(&config);
    drop(taken);
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    assert_eq!(events(&run.stdout), ["server_starting", "startup_failed"]);
    assert_eq!(
        run.stderr,
        "error[tls_file_invalid] key=relay.wss.key_file: 개인키가 인증서와 맞지 않다.\n"
    );
    assert_released(ports);
}

/// spec: operations.md:OPS-039 partial
#[test]
fn second_instance_fails_with_exit_code_4_and_leaves_the_first_running() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("second", ports);
    let mut first = Guard(Some(spawn(&config)));
    wait_listening(first.child(), ports);

    let second = serve(&config);
    assert_eq!(second.code, Some(4), "{}", second.stderr);
    assert_eq!(
        events(&second.stdout),
        [
            "server_starting",
            "startup_failed",
            "startup_failed",
            "startup_failed",
            "startup_failed"
        ]
    );
    let listeners: Vec<&str> = second
        .stdout
        .lines()
        .filter_map(|line| field(line, "listener"))
        .collect();
    assert_eq!(
        listeners,
        ["status", "management", "tcp_viewer", "tcp_server"]
    );
    assert_eq!(
        second.errors(),
        pairs(&[
            ("listener_bind_failed", "status.listen"),
            ("listener_bind_failed", "management.listen"),
            ("listener_bind_failed", "relay.tcp_viewer.listen"),
            ("listener_bind_failed", "relay.tcp_server.listen"),
        ])
    );

    assert!(
        matches!(first.child().try_wait(), Ok(None)),
        "first instance stopped"
    );
    assert!(ports.all().into_iter().all(connects));

    #[cfg(unix)]
    {
        let child = first.take();
        send_signal(&child, "TERM");
        let run = finish(child);
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert_eq!(
            lifecycle_events(&run.stdout),
            [
                "server_starting",
                "server_ready",
                "shutdown_started",
                "server_stopped"
            ]
        );
        let shutdown = run
            .stdout
            .lines()
            .find(|line| field(line, "event") == Some("shutdown_started"))
            .unwrap_or_else(|| panic!("no shutdown_started: {}", run.stdout));
        assert_eq!(field(shutdown, "trigger"), Some("requested"));
        assert_released(ports);
    }
}

#[cfg(unix)]
#[test]
fn stops_with_exit_code_0_on_interrupt_and_terminate() {
    let _lock = lock_ports();
    for signal in ["INT", "TERM"] {
        let ports = Ports::free();
        let config = valid_setup(&format!("signal-{signal}"), ports);
        let mut guard = Guard(Some(spawn(&config)));
        wait_listening(guard.child(), ports);
        let child = guard.take();
        send_signal(&child, signal);
        let run = finish(child);
        assert_eq!(run.code, Some(0), "SIG{signal}: {}", run.stderr);
        assert_eq!(
            lifecycle_events(&run.stdout),
            [
                "server_starting",
                "server_ready",
                "shutdown_started",
                "server_stopped"
            ]
        );
        assert_eq!(run.stderr, "");
        assert_released(ports);
    }
}

#[cfg(unix)]
#[test]
fn warns_about_a_permissive_account_file_and_still_starts() {
    use std::os::unix::fs::PermissionsExt;

    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("permissive", ports);
    std::fs::set_permissions(
        config.with_file_name("admin-accounts.toml"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap_or_else(|error| panic!("chmod: {error}"));
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);
    let child = guard.take();
    send_signal(&child, "TERM");
    let run = finish(child);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert!(
        run.stderr
            .starts_with("warning[accounts_file_permissive] key=admin.accounts_file: "),
        "{}",
        run.stderr
    );
    assert_eq!(run.stderr.lines().count(), 1, "{}", run.stderr);
}

#[cfg(unix)]
#[test]
fn writes_the_log_to_the_configured_file_from_start_to_stop() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("log-file", ports);
    let text = config_text(ports).replacen("allow = [\"127.0.0.1\"]", "allow = [\"0.0.0.0/0\"]", 1)
        + "\n[log]\noutput = \"relay.log\"\n";
    write(&config, &text);
    let log_path = config.with_file_name("relay.log");
    std::fs::write(&log_path, "earlier line\n")
        .unwrap_or_else(|error| panic!("write log: {error}"));

    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);
    let child = guard.take();
    send_signal(&child, "TERM");
    let run = finish(child);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, "");

    let log =
        std::fs::read_to_string(&log_path).unwrap_or_else(|error| panic!("read log: {error}"));
    let log = log
        .strip_prefix("earlier line\n")
        .unwrap_or_else(|| panic!("log was not appended: {log}"));
    assert_eq!(
        lifecycle_events(log),
        [
            "server_starting",
            "allow_all_source",
            "server_ready",
            "shutdown_started",
            "server_stopped"
        ]
    );
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(field(lines[0], "level"), Some("info"));
    assert_eq!(field(lines[0], "log_contract"), Some("ops-info/2.3.0"));
    assert_eq!(field(lines[1], "level"), Some("warn"));
    assert_eq!(field(lines[1], "listener"), Some("tcp_viewer"));
    assert_eq!(field(lines[1], "item"), Some("0.0.0.0/0"));
    assert_eq!(field(lines[1], "phase"), Some("startup"));
    let shutdown = lines
        .iter()
        .copied()
        .find(|line| field(line, "event") == Some("shutdown_started"))
        .unwrap_or_else(|| panic!("no shutdown_started: {log}"));
    assert_eq!(field(shutdown, "trigger"), Some("requested"));
}

#[test]
fn fails_with_exit_code_3_when_the_log_file_cannot_be_opened() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("log-unavailable", ports);
    let text = config_text(ports) + "\n[log]\noutput = \"no-such-dir/relay.log\"\n";
    write(&config, &text);
    let run = serve(&config);
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    assert_eq!(
        run.errors(),
        pairs(&[("log_file_unavailable", "log.output")])
    );
    // The log file is not open, so the line goes to stdout without the path.
    assert_eq!(events(&run.stdout), ["startup_failed"]);
    assert_eq!(
        startup_failures(&run.stdout),
        pairs(&[("log_file_unavailable", "log.output")])
    );
    assert_eq!(field(&run.stdout, "detail"), Some("상위 디렉터리가 없다."));
    assert!(!run.stdout.contains("no-such-dir"), "{}", run.stdout);
    assert_released(ports);
}

#[cfg(target_os = "linux")]
#[test]
fn warns_once_when_log_writes_fail_and_keeps_running() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("log-full", ports);
    write(
        &config,
        &(config_text(ports) + "\n[log]\noutput = \"/dev/full\"\n"),
    );
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);
    let child = guard.take();
    send_signal(&child, "TERM");
    let run = finish(child);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stdout, "");
    assert!(
        run.stderr
            .starts_with("warning[log_write_failed] key=log.output: "),
        "{}",
        run.stderr
    );
    // server_starting and server_stopped both fail; only the first is told.
    assert_eq!(run.stderr.lines().count(), 1, "{}", run.stderr);
}

/// `config_text` with other allow lists for `tcp_viewer` and `tcp_server`
/// (TOML arrays) and the log in `relay.log`.
fn entry_config(ports: Ports, viewer_allow: &str, server_allow: &str) -> String {
    let default = "allow = [\"127.0.0.1\"]";
    let text = config_text(ports);
    let (viewer, server) = text
        .split_once(default)
        .unwrap_or_else(|| panic!("no allow line: {text}"));
    let server = server.replacen(default, &format!("allow = {server_allow}"), 1);
    format!("{viewer}allow = {viewer_allow}{server}\n[log]\noutput = \"relay.log\"\n")
}

/// Connects to the loopback `port` from `source`, any address of
/// 127.0.0.0/8. std cannot choose the source address, so tokio opens the
/// socket and hands it back as a blocking std stream.
fn connect_from(source: [u8; 4], port: u16) -> TcpStream {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime.block_on(async {
        let socket =
            tokio::net::TcpSocket::new_v4().unwrap_or_else(|error| panic!("socket: {error}"));
        socket
            .bind(SocketAddr::from((source, 0)))
            .unwrap_or_else(|error| panic!("bind {source:?}: {error}"));
        let stream = tokio::time::timeout(
            EXIT_LIMIT,
            socket.connect(SocketAddr::from(([127, 0, 0, 1], port))),
        )
        .await
        .unwrap_or_else(|error| panic!("connect {port} timed out: {error}"))
        .unwrap_or_else(|error| panic!("connect {port}: {error}"));
        let stream = stream
            .into_std()
            .unwrap_or_else(|error| panic!("into std: {error}"));
        stream
            .set_nonblocking(false)
            .unwrap_or_else(|error| panic!("blocking: {error}"));
        stream
            .set_read_timeout(Some(EXIT_LIMIT))
            .unwrap_or_else(|error| panic!("read timeout: {error}"));
        stream
            .set_write_timeout(Some(EXIT_LIMIT))
            .unwrap_or_else(|error| panic!("write timeout: {error}"));
        stream
    })
}

/// True when the server closes the connection (EOF or reset) within
/// `wait`, false when the connection is still open after it.
fn closed_within(stream: &mut TcpStream, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        let remaining = deadline - now;
        stream
            .set_read_timeout(Some(remaining.min(Duration::from_millis(100))))
            .unwrap_or_else(|error| panic!("read timeout: {error}"));
        let mut buf = [0; 64];
        match stream.read(&mut buf) {
            Ok(0) => return true,
            Ok(_) => continue,
            Err(error) => match error.kind() {
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted => return true,
                ErrorKind::WouldBlock | ErrorKind::TimedOut => continue,
                _ => panic!("read: {error}"),
            },
        }
    }
}

/// Whether a log line is `event` on `listener` from `peer_ip`.
fn is(line: &str, event: &str, listener: &str, peer_ip: &str) -> bool {
    field(line, "event") == Some(event)
        && field(line, "listener") == Some(listener)
        && field(line, "peer_ip") == Some(peer_ip)
}

/// Waits until the log file has a complete line that `wanted` accepts and
/// returns it without its newline. A line still being written is skipped.
fn wait_for_line(log: &Path, wanted: impl Fn(&str) -> bool) -> String {
    let deadline = Instant::now() + EXIT_LIMIT;
    loop {
        let text = std::fs::read_to_string(log).unwrap_or_default();
        if let Some(line) = text
            .split_inclusive('\n')
            .filter_map(|line| line.strip_suffix('\n'))
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .find(|line| wanted(line))
        {
            return line.to_owned();
        }
        assert!(
            Instant::now() < deadline,
            "line not logged in {EXIT_LIMIT:?}: {text}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn read_log(log: &Path) -> String {
    std::fs::read_to_string(log).unwrap_or_else(|error| panic!("read {}: {error}", log.display()))
}

/// spec: relay.md:RLY-023 partial
/// spec: relay.md:RLY-024
/// spec: operations.md:OPS-037 partial
#[test]
fn checks_each_tcp_entry_point_against_its_own_allow_list() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("entry-allow", ports);
    write(
        &config,
        &entry_config(ports, r#"["127.0.0.2"]"#, r#"["127.0.0.3"]"#),
    );
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);

    let mut viewer = connect_from([127, 0, 0, 2], ports.tcp_viewer);
    let accepted_viewer = wait_for_line(&log, |line| {
        is(line, "connection_accepted", "tcp_viewer", "127.0.0.2")
    });
    assert_eq!(field(&accepted_viewer, "role"), Some("viewer"));
    assert_eq!(field(&accepted_viewer, "level"), Some("info"));

    // Each IP is allowed only on the other entry point. The bytes claim an
    // allowed IP; the server decides before it reads them.
    let claim = b"ID:1234 from 127.0.0.2 and 127.0.0.3";
    for (source, port, listener, ip) in [
        ([127, 0, 0, 3], ports.tcp_viewer, "tcp_viewer", "127.0.0.3"),
        ([127, 0, 0, 2], ports.tcp_server, "tcp_server", "127.0.0.2"),
    ] {
        let mut refused = connect_from(source, port);
        // The server may close first; a failed write changes nothing here.
        let _ = refused.write_all(claim);
        assert!(
            closed_within(&mut refused, EXIT_LIMIT),
            "{listener} kept {ip}"
        );
        let rejected = wait_for_line(&log, |line| is(line, "connection_rejected", listener, ip));
        assert_eq!(field(&rejected, "level"), Some("warn"));
        assert_eq!(field(&rejected, "stage"), Some("accept"));
        assert_eq!(field(&rejected, "reason"), Some("ip_not_allowed"));
        assert_eq!(field(&rejected, "conn_id"), None);
    }

    let mut server = connect_from([127, 0, 0, 3], ports.tcp_server);
    let accepted_server = wait_for_line(&log, |line| {
        is(line, "connection_accepted", "tcp_server", "127.0.0.3")
    });
    assert_eq!(field(&accepted_server, "role"), Some("server"));
    let viewer_id = field(&accepted_viewer, "conn_id").unwrap_or_default();
    let server_id = field(&accepted_server, "conn_id").unwrap_or_default();
    for id in [viewer_id, server_id] {
        let digits = id.strip_prefix('c').unwrap_or_default();
        assert!(
            !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()),
            "conn_id {id:?}"
        );
    }
    assert_ne!(viewer_id, server_id);

    // The refusals left the accepted connections open.
    assert!(!closed_within(&mut viewer, Duration::from_millis(300)));
    assert!(!closed_within(&mut server, Duration::from_millis(300)));
    let text = read_log(&log);
    for (listener, ip) in [("tcp_viewer", "127.0.0.3"), ("tcp_server", "127.0.0.2")] {
        assert!(
            !text
                .lines()
                .any(|line| is(line, "connection_accepted", listener, ip)),
            "{text}"
        );
    }
    assert!(!text.contains("ID:1234"), "{text}");
}

/// spec: websocket.md:WS-024
/// spec: operations.md:OPS-016
#[test]
fn plaintext_ws_listener_is_off_by_default_and_warns_at_start_when_enabled() {
    let _lock = lock_ports();
    // Hold the WS and WSS ports while the other ports are chosen, so that they differ.
    let hold = || {
        let holder =
            TcpListener::bind("127.0.0.1:0").unwrap_or_else(|error| panic!("free port: {error}"));
        let port = holder
            .local_addr()
            .unwrap_or_else(|error| panic!("local addr: {error}"))
            .port();
        (holder, port)
    };
    let (ws_holder, ws_port) = hold();
    let (wss_holder, wss_port) = hold();
    let ports = Ports::free();
    drop(ws_holder);
    drop(wss_holder);
    let ws_listen = format!("127.0.0.1:{ws_port}");
    let log_section = "\n[log]\noutput = \"relay.log\"\n";

    // Default: no WS section, but WSS and HTTPS management are on. No WS
    // listener opens and no WS warning is logged.
    let wss_section = format!(
        "\n[relay.wss]\nlisten = '127.0.0.1:{wss_port}'\ncert_file = '{}'\nkey_file = '{}'\n[relay.wss.viewer]\nenabled = true\nallow = ['127.0.0.1']\n",
        tls_file("server-chain.pem"),
        tls_file("server-key-p256.pem")
    );
    let config = setup_with(
        "ws-default",
        &(management_config(ports, "server-chain.pem", "server-key-p256.pem")
            + &wss_section
            + log_section),
    );
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);
    wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));
    assert!(!connects(ws_port), "a default start opens no WS listener");
    assert!(connects(wss_port), "the WSS listener is open");
    // No other entry point turns a plaintext WebSocket request into a relay
    // connection: the TLS listeners do not speak plaintext, and the TCP entry
    // points read it as a broken Repeater request.
    for (name, port) in [
        ("wss", wss_port),
        ("management", ports.management),
        ("tcp_viewer", ports.tcp_viewer),
        ("tcp_server", ports.tcp_server),
    ] {
        let reply = plaintext_upgrade(port);
        assert!(
            !reply.starts_with(b"HTTP/1.1 101"),
            "{name} upgraded a plaintext WebSocket request: {}",
            String::from_utf8_lossy(&reply)
        );
        assert!(
            !reply.starts_with(b"HTTP/"),
            "{name} answered the plaintext request over HTTP: {}",
            String::from_utf8_lossy(&reply)
        );
    }
    let text = read_log(&log);
    let order = events(&text);
    assert!(!order.contains(&"plaintext_ws_enabled"), "{text}");
    assert!(!order.contains(&"waiting_registered"), "{text}");
    assert!(!order.contains(&"session_started"), "{text}");
    drop(guard);

    // Enabled: the WS listener opens, and the warning comes before server_ready.
    let ws_section = format!(
        "\n[relay.ws]\nlisten = \"{ws_listen}\"\n[relay.ws.viewer]\nenabled = true\nallow = [\"127.0.0.1\"]\n"
    );
    let config = setup_with(
        "ws-enabled",
        &(config_text(ports) + &ws_section + log_section),
    );
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);
    wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));
    // The same request upgrades on the enabled WS listener, so the refusals
    // above come from the listeners and not from the request.
    let upgraded = plaintext_upgrade(ws_port);
    assert!(
        upgraded.starts_with(b"HTTP/1.1 101"),
        "the enabled WS listener on {ws_listen} upgrades: {}",
        String::from_utf8_lossy(&upgraded)
    );
    let text = read_log(&log);
    let order = events(&text);
    let warned = order
        .iter()
        .position(|event| *event == "plaintext_ws_enabled");
    let ready = order.iter().position(|event| *event == "server_ready");
    assert!(
        matches!((warned, ready), (Some(w), Some(r)) if w < r),
        "{text}"
    );
    let warning = text
        .lines()
        .find(|line| field(line, "event") == Some("plaintext_ws_enabled"))
        .unwrap_or_default();
    assert_eq!(field(warning, "level"), Some("warn"));
    assert_eq!(field(warning, "listener"), Some("ws"));
    assert_eq!(field(warning, "listen"), Some(ws_listen.as_str()));
    drop(guard);
}

/// spec: operations.md:OPS-065 partial
/// spec: operations.md:OPS-069
/// spec: websocket.md:WS-024
#[test]
fn server_only_websocket_roles_open_each_shared_listener() {
    let _lock = lock_ports();
    let (ports, ws, wss) = four_entry_ports();
    let text = four_entry_config(ports, ws, wss, false)
        .replace("[relay.ws.viewer]", "[relay.ws.server]")
        .replace("[relay.wss.viewer]", "[relay.wss.server]")
        .replace("127.0.0.0/8", "0.0.0.0/0");
    let config = setup_with("server-only-websocket", &text);
    let log = config.with_file_name("relay.log");
    let _guard = Guard(Some(spawn(&config)));
    let ready = wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));
    let ready: serde_json::Value =
        serde_json::from_str(&ready).unwrap_or_else(|e| panic!("ready JSON: {e}"));
    let listeners = ready["listeners"].as_array().expect("listeners array");
    for (name, port, secure) in [("ws", ws, false), ("wss", wss, true)] {
        assert_eq!(
            listeners.iter().filter(|item| item["name"] == name).count(),
            1,
            "each shared listener is bound and reported once"
        );
        let mut server = relay_peer(1, port, secure);
        upgrade_peer_path(server.as_mut(), "/relay/server");
        let accepted = wait_for_line(&log, |line| {
            is(line, "connection_accepted", name, "127.0.0.1")
        });
        assert_eq!(field(&accepted, "role"), None);
        let warning = wait_for_line(&log, |line| {
            field(line, "event") == Some("allow_all_source")
                && field(line, "listener") == Some(name)
        });
        assert_eq!(field(&warning, "role"), Some("server"));
    }
    let starting = read_log(&log);
    let starting = starting
        .lines()
        .find(|line| field(line, "event") == Some("server_starting"))
        .expect("server_starting");
    assert_eq!(field(starting, "log_contract"), Some("ops-info/2.3.0"));
    let warning = wait_for_line(&log, |line| {
        field(line, "event") == Some("plaintext_ws_enabled")
    });
    assert_eq!(field(&warning, "listener"), Some("ws"));
}

/// spec: operations.md:OPS-065 partial
#[test]
fn enabled_websocket_roles_require_their_policy_and_shared_tls_at_startup() {
    let _lock = lock_ports();
    let (ports, ws, wss) = four_entry_ports();
    for listener in ["ws", "wss"] {
        for role in ["viewer", "server"] {
            let port = if listener == "ws" { ws } else { wss };
            let text = format!(
                "{}\n[relay.{listener}]\nlisten = '127.0.0.1:{port}'\n[relay.{listener}.{role}]\nenabled = true\n",
                config_text(ports)
            );
            let config = setup_with(&format!("missing-{listener}-{role}"), &text);
            let run = serve(&config);
            assert_eq!(run.code, Some(3), "{}", run.stderr);
            let mut expected = pairs(&[(
                "config_missing_key",
                &format!("relay.{listener}.{role}.allow"),
            )]);
            if listener == "wss" {
                expected.extend(pairs(&[
                    ("config_missing_key", "relay.wss.cert_file"),
                    ("config_missing_key", "relay.wss.key_file"),
                ]));
            }
            let mut actual = startup_failures(&run.stdout);
            actual.sort();
            expected.sort();
            assert_eq!(actual, expected);
            let mut diagnostics = run.errors();
            diagnostics.sort();
            assert_eq!(diagnostics, expected);
            assert_released(ports);
            assert!(!connects(port));
        }
    }
}

/// spec: operations.md:OPS-065
#[test]
fn shared_websocket_startup_validates_all_role_combinations_and_disabled_values() {
    server_only_websocket_roles_open_each_shared_listener();
    enabled_websocket_roles_require_their_policy_and_shared_tls_at_startup();
    let _lock = lock_ports();
    let (ports, ws, wss) = four_entry_ports();
    for both in [false, true] {
        let mut text = four_entry_config(ports, ws, wss, false);
        if both {
            text += "\n[relay.ws.server]\nenabled=true\nallow=['127.0.0.1']\n[relay.wss.server]\nenabled=true\nallow=['127.0.0.1']\n";
        }
        let config = setup_with(&format!("shared-enabled-{both}"), &text);
        let log = config.with_file_name("relay.log");
        let _guard = Guard(Some(spawn(&config)));
        wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));
        for (port, secure) in [(ws, false), (wss, true)] {
            let mut peer = relay_peer(1, port, secure);
            upgrade_peer(peer.as_mut());
            assert_peer_greeting(peer.as_mut(), true);
            if both {
                let mut peer = relay_peer(1, port, secure);
                upgrade_peer_path(peer.as_mut(), "/relay/server");
            }
        }
    }
    for listener in ["ws", "wss"] {
        for role in ["viewer", "server"] {
            let text = config_text(ports)
                + &format!("\n[relay.{listener}.{role}]\nenabled=false\nallow=['not-an-ip']\n");
            let config = setup_with(&format!("disabled-bad-{listener}-{role}"), &text);
            let run = serve(&config);
            assert_eq!(run.code, Some(3), "{}", run.stderr);
            let expected = pairs(&[(
                "config_ip_item_invalid",
                &format!("relay.{listener}.{role}.allow[0]"),
            )]);
            assert_eq!(run.errors(), expected);
            assert_eq!(startup_failures(&run.stdout), expected);
        }
    }
}

/// spec: operations.md:OPS-066
#[test]
fn v3_websocket_tables_fail_startup_instead_of_silently_disabling_the_listener() {
    let _lock = lock_ports();
    let (ports, ws, wss) = four_entry_ports();
    for table in ["ws_viewer", "wss_viewer"] {
        let listener = if table == "ws_viewer" { "ws" } else { "wss" };
        let port = if listener == "ws" { ws } else { wss };
        let tls = if listener == "wss" {
            format!(
                "cert_file='{}'\nkey_file='{}'\n",
                tls_file("server-chain.pem"),
                tls_file("server-key-p256.pem")
            )
        } else {
            String::new()
        };
        let legacy = entry_config(ports, r#"["127.0.0.1"]"#, r#"["127.0.0.1"]"#)
            + &format!(
                "\n[relay.{table}]\nlisten='127.0.0.1:{port}'\n{tls}enabled=true\nallow=['127.0.0.1']\n[mode2]\nenabled=true\n"
            );
        let config = setup_with(&format!("v3-{table}"), &legacy);
        let run = serve(&config);
        assert_eq!(run.code, Some(3), "{}", run.stderr);
        assert_eq!(
            startup_failures(&run.stdout),
            pairs(&[("config_unknown_key", &format!("relay.{table}"))])
        );
        assert_eq!(
            run.errors(),
            pairs(&[("config_unknown_key", &format!("relay.{table}"))])
        );
        assert_released(ports);
        // Contract §3.3 moves listener/TLS fields to the parent and policy
        // fields to its viewer child; all values remain unchanged.
        let migrated = legacy
            .replace(&format!("[relay.{table}]"), &format!("[relay.{listener}]"))
            .replace(
                "enabled=true\nallow=",
                &format!("[relay.{listener}.viewer]\nenabled=true\nallow="),
            );
        write(&config, &migrated);
        let log = config.with_file_name("relay.log");
        let _guard = Guard(Some(spawn(&config)));
        wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));
        let mut viewer = relay_peer(1, port, listener == "wss");
        upgrade_peer_path(viewer.as_mut(), "/relay/viewer");
        assert_peer_greeting(viewer.as_mut(), true);
        send_peer_request(viewer.as_mut(), &make_request(b"ID:66001"), true);
        wait_for_line(&log, |line| {
            field(line, "event") == Some("waiting_registered")
                && field(line, "listener") == Some(listener)
        });
    }
}

/// Sends a plaintext WebSocket upgrade request to `port` and returns the bytes
/// the server sent before it closed the connection or stayed quiet for two
/// seconds. The request is longer than the 250-byte Repeater request, so a
/// TCP entry point judges it at once.
fn plaintext_upgrade(port: u16) -> Vec<u8> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .unwrap_or_else(|error| panic!("connect {port}: {error}"));
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap_or_else(|error| panic!("read timeout: {error}"));
    let request = format!(
        "GET /relay/viewer HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nX-Padding: {}\r\n\r\n",
        "a".repeat(200)
    );
    let mut reply = Vec::new();
    // A server that closes first may reset the write. That is no upgrade either.
    if stream.write_all(request.as_bytes()).is_err() {
        return reply;
    }
    let mut buffer = [0_u8; 4096];
    while reply.len() < 65536 {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => reply.extend_from_slice(&buffer[..read]),
        }
    }
    reply
}

/// spec: operations.md:OPS-040 partial
/// spec: operations.md:OPS-038 partial
#[test]
fn applies_item_boundaries_and_an_empty_list_at_accept() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("entry-bounds", ports);
    write(
        &config,
        &entry_config(
            ports,
            r#"["127.0.0.2-127.0.0.4", "127.0.0.8/30", "127.0.0.20"]"#,
            "[]",
        ),
    );
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);

    let mut open = Vec::new();
    for last in [2, 4, 8, 11, 20] {
        open.push(connect_from([127, 0, 0, last], ports.tcp_viewer));
        let ip = format!("127.0.0.{last}");
        wait_for_line(&log, |line| {
            is(line, "connection_accepted", "tcp_viewer", &ip)
        });
    }
    let refusals = [5, 7, 12, 19, 21]
        .map(|last| (last, ports.tcp_viewer, "tcp_viewer"))
        .into_iter()
        // The empty list of tcp_server refuses an address that tcp_viewer
        // allows.
        .chain([(2, ports.tcp_server, "tcp_server")]);
    for (last, port, listener) in refusals {
        let mut refused = connect_from([127, 0, 0, last], port);
        assert!(closed_within(&mut refused, EXIT_LIMIT), "{listener} {last}");
        let ip = format!("127.0.0.{last}");
        wait_for_line(&log, |line| is(line, "connection_rejected", listener, &ip));
    }
    for stream in &mut open {
        assert!(!closed_within(stream, Duration::from_millis(100)));
    }
}

/// spec: operations.md:OPS-038 partial
/// spec: operations.md:OPS-007 partial
#[cfg(unix)]
#[test]
fn closes_and_logs_every_held_connection_when_stopping() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("entry-stop", ports);
    write(
        &config,
        &entry_config(ports, r#"["0.0.0.0/0"]"#, r#"["127.0.0.3"]"#),
    );
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);

    // The whole-family item admits any IPv4 source after its warning.
    let mut held = connect_from([127, 0, 0, 2], ports.tcp_viewer);
    let accepted = wait_for_line(&log, |line| {
        is(line, "connection_accepted", "tcp_viewer", "127.0.0.2")
    });
    let conn_id = field(&accepted, "conn_id").unwrap_or_default().to_owned();

    let child = guard.take();
    send_signal(&child, "TERM");
    assert!(closed_within(&mut held, EXIT_LIMIT), "connection kept open");
    let run = finish(child);
    assert_eq!(run.code, Some(0), "{}", run.stderr);

    let text = read_log(&log);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(field(lines[1], "event"), Some("allow_all_source"));
    assert_eq!(field(lines[1], "item"), Some("0.0.0.0/0"));
    assert_eq!(
        lines.last().and_then(|line| field(line, "event")),
        Some("server_stopped")
    );
    let aborted = lines
        .iter()
        .find(|line| {
            field(line, "event") == Some("connection_aborted")
                && field(line, "conn_id") == Some(&conn_id)
        })
        .unwrap_or_else(|| panic!("no connection_aborted for {conn_id}: {text}"));
    assert_eq!(field(aborted, "level"), Some("info"));
    assert_eq!(field(aborted, "listener"), Some("tcp_viewer"));
    assert_eq!(field(aborted, "stage"), Some("initial_exchange"));
    assert_eq!(field(aborted, "reason"), Some("server_shutdown"));
    assert_eq!(field(aborted, "peer_ip"), Some("127.0.0.2"));
    assert!(aborted.contains("\"elapsed_ms\":"), "{aborted}");
    // Every accepted connection, the readiness probes included, is closed
    // and logged before the last line.
    let count = |event: &str| {
        lines
            .iter()
            .filter(|line| field(line, "event") == Some(event))
            .count()
    };
    assert_eq!(
        count("connection_accepted"),
        count("connection_aborted"),
        "{text}"
    );
    assert_released(ports);
}

#[cfg(target_os = "linux")]
#[test]
fn checks_an_ipv4_peer_of_a_dual_stack_listener_against_ipv4_items() {
    let _lock = lock_ports();
    let ports = Ports::free_on("[::]:0");
    let config = valid_setup("entry-dual-stack", ports);
    let text = entry_config(ports, r#"["127.0.0.2"]"#, r#"["127.0.0.3"]"#).replacen(
        &format!("listen = \"127.0.0.1:{}\"", ports.tcp_viewer),
        &format!("listen = \"[::]:{}\"", ports.tcp_viewer),
        1,
    );
    write(&config, &text);
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);

    // The [::] listener sees ::ffff:127.0.0.2; the log and the allow list
    // both use 127.0.0.2.
    let mut viewer = connect_from([127, 0, 0, 2], ports.tcp_viewer);
    wait_for_line(&log, |line| {
        is(line, "connection_accepted", "tcp_viewer", "127.0.0.2")
    });
    assert!(!closed_within(&mut viewer, Duration::from_millis(100)));
}

/// spec: operations.md:OPS-004
#[test]
fn refuses_relay_connections_beyond_l_and_accepts_again_after_a_release() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("entry-limit", ports);
    write(
        &config,
        &(entry_config(ports, r#"["127.0.0.2"]"#, r#"["127.0.0.3"]"#)
            + "\n[limits]\nrelay_connections = 2\nwaiting = 1\n"),
    );
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);

    // Idle status and management connections are held for the whole test.
    // They take places of Lm only, so both places of L stay free for relay
    // connections.
    let mut status_holder = connect_from([127, 0, 0, 5], ports.status);
    let mut management_holder = connect_from([127, 0, 0, 5], ports.management);

    // Both entry points take places from the one L.
    let mut viewer = connect_from([127, 0, 0, 2], ports.tcp_viewer);
    let mut greeting = [0u8; 12];
    viewer.read_exact(&mut greeting).expect("viewer greeting");
    let accepted = wait_for_line(&log, |line| {
        is(line, "connection_accepted", "tcp_viewer", "127.0.0.2")
    });
    let mut server = connect_from([127, 0, 0, 3], ports.tcp_server);
    wait_for_line(&log, |line| {
        is(line, "connection_accepted", "tcp_server", "127.0.0.3")
    });

    let mut refused = connect_from([127, 0, 0, 2], ports.tcp_viewer);
    assert!(closed_within(&mut refused, EXIT_LIMIT), "third kept");
    let rejected = wait_for_line(&log, |line| {
        is(line, "connection_rejected", "tcp_viewer", "127.0.0.2")
    });
    assert_eq!(field(&rejected, "reason"), Some("relay_connection_limit"));
    assert_eq!(field(&rejected, "stage"), Some("accept"));
    assert!(rejected.contains("\"limit\":2"), "{rejected}");
    // A source outside the allow list is refused for its IP even at L.
    let mut stranger = connect_from([127, 0, 0, 4], ports.tcp_viewer);
    assert!(closed_within(&mut stranger, EXIT_LIMIT), "stranger kept");
    let rejected = wait_for_line(&log, |line| {
        is(line, "connection_rejected", "tcp_viewer", "127.0.0.4")
    });
    assert_eq!(field(&rejected, "reason"), Some("ip_not_allowed"));
    assert!(!closed_within(&mut server, Duration::from_millis(100)));

    // With L full, status and management requests are still answered.
    assert_eq!(
        http_get(ports.status, "/readyz"),
        Some((200, r#"{"status":"ready"}"#.to_owned()))
    );
    assert_eq!(
        http_get(ports.management, "/").map(|answer| answer.0),
        Some(303)
    );
    assert!(!closed_within(
        &mut status_holder,
        Duration::from_millis(100)
    ));
    assert!(!closed_within(
        &mut management_holder,
        Duration::from_millis(100)
    ));

    // The client leaves; the server notices, gives the place back, and
    // takes the next connection.
    drop(viewer);
    let conn_id = field(&accepted, "conn_id").unwrap_or_default().to_owned();
    let aborted = wait_for_line(&log, |line| {
        field(line, "event") == Some("connection_aborted")
            && field(line, "conn_id") == Some(conn_id.as_str())
    });
    assert_eq!(field(&aborted, "reason"), Some("peer_eof"));
    assert_eq!(field(&aborted, "level"), Some("info"));
    let mut next = connect_from([127, 0, 0, 2], ports.tcp_viewer);
    assert!(!closed_within(&mut next, Duration::from_millis(300)));
    let text = read_log(&log);
    let accepted_viewer = text
        .lines()
        .filter(|line| is(line, "connection_accepted", "tcp_viewer", "127.0.0.2"))
        .count();
    assert_eq!(accepted_viewer, 2, "{text}");
}

/// spec: relay.md:RLY-005 partial
/// spec: operations.md:OPS-006 partial
#[test]
fn tells_a_peer_close_from_an_initial_exchange_that_outlives_h() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("entry-handshake", ports);
    write(
        &config,
        &(entry_config(ports, r#"["127.0.0.2"]"#, r#"["127.0.0.3"]"#)
            + "\n[timeouts]\nhandshake_secs = 1\n"),
    );
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);

    // Bytes that never finish an initial exchange: H closes the connection.
    let started = Instant::now();
    let mut slow = connect_from([127, 0, 0, 2], ports.tcp_viewer);
    let mut greeting = [0u8; 12];
    slow.read_exact(&mut greeting).expect("viewer greeting");
    assert_eq!(&greeting, b"RFB 000.000\n");

    slow.write_all(b"partial")
        .unwrap_or_else(|error| panic!("write: {error}"));
    assert!(closed_within(&mut slow, EXIT_LIMIT), "kept past H");
    assert!(started.elapsed() >= Duration::from_secs(1));
    let timed_out = wait_for_line(&log, |line| {
        is(line, "connection_aborted", "tcp_viewer", "127.0.0.2")
    });
    assert_eq!(field(&timed_out, "reason"), Some("handshake_timeout"));
    assert_eq!(field(&timed_out, "level"), Some("warn"));
    assert_eq!(field(&timed_out, "stage"), Some("initial_exchange"));
    let elapsed = timed_out
        .split("\"elapsed_ms\":")
        .nth(1)
        .and_then(|rest| rest.split([',', '}']).next())
        .and_then(|digits| digits.parse::<u64>().ok())
        .unwrap_or_else(|| panic!("no elapsed_ms: {timed_out}"));
    assert!(elapsed >= 1000, "{timed_out}");
    assert!(!read_log(&log).contains("partial"));

    // Server also times out after H on partial bytes (no greeting sent).
    let mut slow_server = connect_from([127, 0, 0, 3], ports.tcp_server);
    slow_server
        .write_all(b"partial-server")
        .unwrap_or_else(|error| panic!("write: {error}"));
    assert!(
        closed_within(&mut slow_server, EXIT_LIMIT),
        "server kept past H"
    );
    let server_timed_out = wait_for_line(&log, |line| {
        is(line, "connection_aborted", "tcp_server", "127.0.0.3")
            && field(line, "reason") == Some("handshake_timeout")
    });
    assert_eq!(field(&server_timed_out, "stage"), Some("initial_exchange"));

    // A peer that closes before sending anything is a peer_eof.
    let quitter = connect_from([127, 0, 0, 3], ports.tcp_server);
    wait_for_line(&log, |line| {
        is(line, "connection_accepted", "tcp_server", "127.0.0.3")
    });
    drop(quitter);
    let closed = wait_for_line(&log, |line| {
        is(line, "connection_aborted", "tcp_server", "127.0.0.3")
            && field(line, "reason") == Some("peer_eof")
    });
    assert_eq!(field(&closed, "level"), Some("info"));
}

/// `GET path` on the loopback `port`: the status code and the body, or
/// `None` when the server closed the connection without a reply.
fn http_get(port: u16, path: &str) -> Option<(u16, String)> {
    http_request(port, "GET", path)
}

/// `method path` on the loopback `port` with no body: the status code and the
/// body, or `None` when the server closed the connection without a reply.
fn http_request(port: u16, method: &str, path: &str) -> Option<(u16, String)> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .unwrap_or_else(|error| panic!("connect {port}: {error}"));
    stream
        .set_read_timeout(Some(EXIT_LIMIT))
        .unwrap_or_else(|error| panic!("read timeout: {error}"));
    let request = format!("{method} {path} HTTP/1.1\r\nHost: status\r\nConnection: close\r\n\r\n");
    // A refused connection may close before the request is written.
    if stream.write_all(request.as_bytes()).is_err() {
        return None;
    }
    let mut raw = String::new();
    match stream.read_to_string(&mut raw) {
        Ok(_) if raw.is_empty() => return None,
        Ok(_) => {}
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
            ) =>
        {
            return None;
        }
        Err(error) => panic!("read: {error}"),
    }
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("no header end: {raw:?}"));
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("no status line: {raw:?}"));
    Some((status, body.to_owned()))
}

/// spec: operations.md:OPS-013 partial
/// spec: operations.md:OPS-032
#[test]
fn answers_status_queries_without_login_once_ready() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("status-ready", ports);
    write(
        &config,
        &entry_config(ports, r#"["127.0.0.1"]"#, r#"["127.0.0.1"]"#),
    );
    let log = config.with_file_name("relay.log");
    let _guard = Guard(Some(spawn(&config)));

    let ready = wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));
    assert_eq!(field(&ready, "level"), Some("info"));
    for (name, port) in [
        ("status", ports.status),
        ("management", ports.management),
        ("tcp_viewer", ports.tcp_viewer),
        ("tcp_server", ports.tcp_server),
    ] {
        assert!(ready.contains(&format!("\"name\":\"{name}\"")), "{ready}");
        assert!(
            ready.contains(&format!("\"listen\":\"127.0.0.1:{port}\"")),
            "{ready}"
        );
    }
    // The status listener is its own listener and needs no login.
    assert_eq!(
        http_get(ports.status, "/readyz"),
        Some((200, r#"{"status":"ready"}"#.to_owned()))
    );
    assert_eq!(
        http_get(ports.status, "/livez"),
        Some((200, r#"{"status":"alive"}"#.to_owned()))
    );
}

/// Loopback plaintext starts, and every API request without a session gets
/// `401 unauthenticated` with no data, before the path or method is judged.
fn answers_api_queries_with_401_without_login_on_loopback_plaintext() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("plaintext-loopback", ports);
    write(
        &config,
        &entry_config(ports, r#"["127.0.0.1"]"#, r#"["127.0.0.1"]"#),
    );
    let log = config.with_file_name("relay.log");
    let _guard = Guard(Some(spawn(&config)));
    let ready = wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));
    assert!(
        ready.contains(&format!("\"listen\":\"127.0.0.1:{}\"", ports.management)),
        "{ready}"
    );
    // Plaintext on loopback starts. No session exists before login, so the
    // API answers 401 before it judges the path or the method. The query
    // paths and the termination path refuse alike, with no data in the body.
    for (method, path) in LOGIN_LESS_REQUESTS {
        let (status, body) = http_request(ports.management, method, path)
            .unwrap_or_else(|| panic!("no reply to {method} {path}"));
        assert_eq!(status, 401, "{method} {path}: {body}");
        assert!(is_bare_unauthenticated(&body), "{method} {path}: {body}");
    }
}

/// spec: operations.md:OPS-033 partial
/// spec: operations.md:OPS-004 partial
#[test]
fn refuses_status_connections_beyond_lm_and_keeps_lm_and_l_apart() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("status-limit", ports);
    write(
        &config,
        &(entry_config(ports, r#"["127.0.0.2"]"#, r#"["127.0.0.3"]"#)
            + "\n[limits]\nrelay_connections = 2\nwaiting = 1\nadmin_connections = 1\n"),
    );
    let log = config.with_file_name("relay.log");
    // No `wait_listening`: its probe of the status port would take the one
    // place of Lm for a moment.
    let _guard = Guard(Some(spawn(&config)));
    wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));

    // An idle status connection holds the one place of Lm.
    let holder = connect_from([127, 0, 0, 5], ports.status);
    let mut refused = connect_from([127, 0, 0, 6], ports.status);
    assert!(closed_within(&mut refused, EXIT_LIMIT), "second kept");
    let rejected = wait_for_line(&log, |line| {
        is(line, "connection_rejected", "status", "127.0.0.6")
    });
    assert_eq!(field(&rejected, "reason"), Some("admin_connection_limit"));
    assert_eq!(field(&rejected, "stage"), Some("accept"));
    assert!(rejected.contains("\"limit\":1"), "{rejected}");

    // A full Lm does not stop relay connections, and the status connection
    // takes no place of L: both places of L are still free.
    let mut viewer = connect_from([127, 0, 0, 2], ports.tcp_viewer);
    wait_for_line(&log, |line| {
        is(line, "connection_accepted", "tcp_viewer", "127.0.0.2")
    });
    let mut server = connect_from([127, 0, 0, 3], ports.tcp_server);
    wait_for_line(&log, |line| {
        is(line, "connection_accepted", "tcp_server", "127.0.0.3")
    });
    let mut third = connect_from([127, 0, 0, 2], ports.tcp_viewer);
    assert!(closed_within(&mut third, EXIT_LIMIT), "third kept");
    let full = wait_for_line(&log, |line| {
        is(line, "connection_rejected", "tcp_viewer", "127.0.0.2")
    });
    assert_eq!(field(&full, "reason"), Some("relay_connection_limit"));

    // With L full, a status query is answered once Lm has a place again.
    drop(holder);
    let deadline = Instant::now() + EXIT_LIMIT;
    let answer = loop {
        if let Some(answer) = http_get(ports.status, "/readyz") {
            break answer;
        }
        assert!(Instant::now() < deadline, "Lm place not given back");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(answer, (200, r#"{"status":"ready"}"#.to_owned()));
    assert!(!closed_within(&mut viewer, Duration::from_millis(100)));
    assert!(!closed_within(&mut server, Duration::from_millis(100)));
}

/// spec: operations.md:OPS-033 partial
/// spec: operations.md:OPS-004 partial
#[test]
fn refuses_management_connections_beyond_lm_and_keeps_lm_and_l_apart() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("management-limit", ports);
    write(
        &config,
        &(entry_config(ports, r#"["127.0.0.2"]"#, r#"["127.0.0.3"]"#)
            + "\n[limits]\nrelay_connections = 2\nwaiting = 1\nadmin_connections = 1\n"),
    );
    let log = config.with_file_name("relay.log");
    // No `wait_listening`: its probe of the management port would take the one
    // place of Lm for a moment.
    let _guard = Guard(Some(spawn(&config)));
    wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));

    // An idle management connection holds the one place of Lm.
    let holder = connect_from([127, 0, 0, 5], ports.management);
    let mut refused = connect_from([127, 0, 0, 6], ports.management);
    assert!(closed_within(&mut refused, EXIT_LIMIT), "second kept");
    let rejected = wait_for_line(&log, |line| {
        is(line, "connection_rejected", "management", "127.0.0.6")
    });
    assert_eq!(field(&rejected, "reason"), Some("admin_connection_limit"));
    assert_eq!(field(&rejected, "stage"), Some("accept"));
    assert!(rejected.contains("\"limit\":1"), "{rejected}");

    // A full Lm does not stop relay connections. The management connection
    // takes no place of L: both places of L are still free.
    let mut viewer = connect_from([127, 0, 0, 2], ports.tcp_viewer);
    let mut greeting = [0u8; 12];
    viewer.read_exact(&mut greeting).expect("viewer greeting");
    assert_eq!(&greeting, b"RFB 000.000\n");
    wait_for_line(&log, |line| {
        is(line, "connection_accepted", "tcp_viewer", "127.0.0.2")
    });
    let mut server = connect_from([127, 0, 0, 3], ports.tcp_server);
    wait_for_line(&log, |line| {
        is(line, "connection_accepted", "tcp_server", "127.0.0.3")
    });
    let mut third = connect_from([127, 0, 0, 2], ports.tcp_viewer);
    assert!(closed_within(&mut third, EXIT_LIMIT), "third kept");
    let full = wait_for_line(&log, |line| {
        is(line, "connection_rejected", "tcp_viewer", "127.0.0.2")
    });
    assert_eq!(field(&full, "reason"), Some("relay_connection_limit"));

    // With Lm given back, a management request is answered again.
    drop(holder);
    let deadline = Instant::now() + EXIT_LIMIT;
    let answer = loop {
        if let Some(answer) = http_get(ports.management, "/") {
            break answer;
        }
        assert!(Instant::now() < deadline, "Lm place not given back");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(answer.0, 303);
    assert!(!closed_within(&mut viewer, Duration::from_millis(100)));
    assert!(!closed_within(&mut server, Duration::from_millis(100)));
}

fn make_request(value: &[u8]) -> [u8; 250] {
    let mut req = [0u8; 250];
    req[..value.len()].copy_from_slice(value);
    req
}

/// spec: relay.md:RLY-010 partial
/// spec: relay.md:RLY-011 partial
/// spec: relay.md:RLY-003 partial
/// spec: relay.md:RLY-017 partial
/// spec: relay.md:RLY-019 partial
#[test]
fn mode2_relays_bytes_in_both_orders_with_trailing_data() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("mode2-process", ports);
    write(
        &config,
        &(entry_config(ports, r#"["127.0.0.1"]"#, r#"["127.0.0.1"]"#)
            + "\n[mode1]\nenabled = false\n[mode2]\nenabled = true\n"),
    );
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);

    // Order 1: Server first, then Viewer.
    {
        let mut server =
            TcpStream::connect(("127.0.0.1", ports.tcp_server)).expect("connect server");
        server
            .set_read_timeout(Some(EXIT_LIMIT))
            .expect("set timeout");
        let mut server_payload = Vec::new();
        server_payload.extend_from_slice(&make_request(b"ID:1001"));
        server_payload.extend_from_slice(b"server-trailing-bytes");
        server.write_all(&server_payload).expect("write server req");

        wait_for_line(&log, |line| {
            field(line, "event") == Some("waiting_registered")
        });

        let mut viewer =
            TcpStream::connect(("127.0.0.1", ports.tcp_viewer)).expect("connect viewer");
        viewer
            .set_read_timeout(Some(EXIT_LIMIT))
            .expect("set timeout");
        let mut greeting = [0u8; 12];
        viewer.read_exact(&mut greeting).expect("viewer greeting");
        assert_eq!(&greeting, b"RFB 000.000\n");

        let mut viewer_payload = Vec::new();
        viewer_payload.extend_from_slice(&make_request(b"ID:1001"));
        viewer_payload.extend_from_slice(b"viewer-trailing-bytes");
        viewer.write_all(&viewer_payload).expect("write viewer req");

        wait_for_line(&log, |line| field(line, "event") == Some("session_started"));

        // Trailing bytes arrive at opposite ends
        let mut v_buf = [0u8; 21];
        viewer.read_exact(&mut v_buf).expect("read server trailing");
        assert_eq!(&v_buf, b"server-trailing-bytes");

        let mut s_buf = [0u8; 21];
        server.read_exact(&mut s_buf).expect("read viewer trailing");
        assert_eq!(&s_buf, b"viewer-trailing-bytes");

        // Subsequent bytes forward in order
        viewer.write_all(b"viewer-data-2").expect("viewer write 2");
        let mut s_buf2 = [0u8; 13];
        server.read_exact(&mut s_buf2).expect("server read 2");
        assert_eq!(&s_buf2, b"viewer-data-2");

        server.write_all(b"server-data-2").expect("server write 2");
        let mut v_buf2 = [0u8; 13];
        viewer.read_exact(&mut v_buf2).expect("viewer read 2");
        assert_eq!(&v_buf2, b"server-data-2");

        // Half-close and shutdown
        viewer
            .shutdown(std::net::Shutdown::Write)
            .expect("v shutdown write");
        let mut eof_check = [0u8; 1];
        assert_eq!(server.read(&mut eof_check).expect("s read eof"), 0);

        server
            .shutdown(std::net::Shutdown::Write)
            .expect("s shutdown write");
        assert_eq!(viewer.read(&mut eof_check).expect("v read eof"), 0);

        wait_for_line(&log, |line| {
            field(line, "event") == Some("session_closed")
                && field(line, "close_cause") == Some("peer_eof")
        });
    }

    // Order 2: Viewer first, then Server.
    {
        let mut viewer =
            TcpStream::connect(("127.0.0.1", ports.tcp_viewer)).expect("connect viewer");
        viewer
            .set_read_timeout(Some(EXIT_LIMIT))
            .expect("set timeout");
        let mut greeting = [0u8; 12];
        viewer.read_exact(&mut greeting).expect("viewer greeting");
        assert_eq!(&greeting, b"RFB 000.000\n");

        let mut viewer_payload = Vec::new();
        viewer_payload.extend_from_slice(&make_request(b"ID:2002"));
        viewer_payload.extend_from_slice(b"v-first-trailing");
        viewer.write_all(&viewer_payload).expect("write viewer req");

        wait_for_line(&log, |line| {
            field(line, "event") == Some("waiting_registered")
        });

        let mut server =
            TcpStream::connect(("127.0.0.1", ports.tcp_server)).expect("connect server");
        server
            .set_read_timeout(Some(EXIT_LIMIT))
            .expect("set timeout");
        let mut server_payload = Vec::new();
        server_payload.extend_from_slice(&make_request(b"ID:2002"));
        server_payload.extend_from_slice(b"s-second-trailing");
        server.write_all(&server_payload).expect("write server req");

        let mut v_buf = [0u8; 17];
        viewer
            .read_exact(&mut v_buf)
            .expect("viewer read s trailing");
        assert_eq!(&v_buf, b"s-second-trailing");

        let mut s_buf = [0u8; 16];
        server
            .read_exact(&mut s_buf)
            .expect("server read v trailing");
        assert_eq!(&s_buf, b"v-first-trailing");

        server
            .shutdown(std::net::Shutdown::Write)
            .expect("s shutdown");
        let mut eof_check = [0u8; 1];
        assert_eq!(viewer.read(&mut eof_check).expect("v eof"), 0);

        viewer
            .shutdown(std::net::Shutdown::Write)
            .expect("v shutdown");
        assert_eq!(server.read(&mut eof_check).expect("s eof"), 0);

        wait_for_line(&log, |line| {
            field(line, "event") == Some("session_closed")
                && field(line, "close_cause") == Some("peer_eof")
        });
    }
}

/// spec: relay.md:RLY-006 partial
/// spec: relay.md:RLY-007 partial
#[test]
fn mode1_relays_to_allowed_target_and_refuses_denied_target() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let target_listener = TcpListener::bind("127.0.0.1:0").expect("target listener");
    let target_port = target_listener.local_addr().unwrap().port();

    let config = valid_setup("mode1-process", ports);
    write(
        &config,
        &(entry_config(ports, r#"["127.0.0.1"]"#, r#"["127.0.0.1"]"#)
            + &format!(
                "\n[mode1]\nenabled = true\nallow_targets = [\"127.0.0.1:{target_port}\"]\n"
            )),
    );
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);

    // 1. Allowed target
    let mut viewer = TcpStream::connect(("127.0.0.1", ports.tcp_viewer)).expect("connect viewer");
    viewer
        .set_read_timeout(Some(EXIT_LIMIT))
        .expect("set timeout");
    let mut greeting = [0u8; 12];
    viewer.read_exact(&mut greeting).expect("viewer greeting");
    assert_eq!(&greeting, b"RFB 000.000\n");

    let req_target = format!("127.0.0.1:{target_port}");
    let mut req_payload = Vec::new();
    req_payload.extend_from_slice(&make_request(req_target.as_bytes()));
    req_payload.extend_from_slice(b"viewer-to-target-payload");
    viewer.write_all(&req_payload).expect("write viewer req");

    let (mut target_stream, _) = target_listener.accept().expect("target accept");
    target_stream
        .set_read_timeout(Some(EXIT_LIMIT))
        .expect("set timeout");

    let mut t_buf = [0u8; 24];
    target_stream.read_exact(&mut t_buf).expect("target read");
    assert_eq!(&t_buf, b"viewer-to-target-payload");

    target_stream
        .write_all(b"target-reply-payload")
        .expect("target write");
    let mut v_buf = [0u8; 20];
    viewer.read_exact(&mut v_buf).expect("viewer read reply");
    assert_eq!(&v_buf, b"target-reply-payload");

    viewer
        .shutdown(std::net::Shutdown::Write)
        .expect("v shutdown");
    let mut eof = [0u8; 1];
    assert_eq!(target_stream.read(&mut eof).expect("target eof"), 0);

    target_stream
        .shutdown(std::net::Shutdown::Write)
        .expect("t shutdown");
    assert_eq!(viewer.read(&mut eof).expect("viewer eof"), 0);

    wait_for_line(&log, |line| {
        field(line, "event") == Some("session_closed") && field(line, "mode") == Some("mode1")
    });

    // 2. Denied target
    let mut denied_viewer =
        TcpStream::connect(("127.0.0.1", ports.tcp_viewer)).expect("connect denied");
    denied_viewer
        .set_read_timeout(Some(EXIT_LIMIT))
        .expect("set timeout");
    denied_viewer
        .read_exact(&mut greeting)
        .expect("viewer greeting");
    denied_viewer
        .write_all(&make_request(b"127.0.0.1:5999"))
        .expect("write denied req");

    assert!(
        closed_within(&mut denied_viewer, EXIT_LIMIT),
        "denied closed"
    );
    let rejected = wait_for_line(&log, |line| {
        field(line, "event") == Some("connection_rejected")
            && field(line, "reason") == Some("target_not_allowed")
    });
    assert_eq!(field(&rejected, "stage"), Some("target_connect"));
}

/// spec: relay.md:RLY-004 partial
#[test]
fn invalid_handshake_request_closes_connection_and_logs_rejected() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("invalid-handshake", ports);
    write(
        &config,
        &(entry_config(ports, r#"["127.0.0.1"]"#, r#"["127.0.0.1"]"#)
            + "\n[mode1]\nenabled = true\nallow_targets = [\"127.0.0.1:5900\"]\n[mode2]\nenabled = true\n"),
    );
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);

    let mut viewer = TcpStream::connect(("127.0.0.1", ports.tcp_viewer)).expect("connect viewer");
    viewer
        .set_read_timeout(Some(EXIT_LIMIT))
        .expect("set timeout");
    let mut greeting = [0u8; 12];
    viewer.read_exact(&mut greeting).expect("viewer greeting");
    assert_eq!(&greeting, b"RFB 000.000\n");

    viewer
        .write_all(&make_request(b"INVALID_PROTOCOL_BYTES"))
        .expect("write invalid");
    assert!(closed_within(&mut viewer, EXIT_LIMIT), "invalid closed");

    let rejected = wait_for_line(&log, |line| {
        field(line, "event") == Some("connection_rejected")
            && field(line, "reason") == Some("handshake_invalid")
    });
    assert_eq!(field(&rejected, "stage"), Some("initial_exchange"));
}

/// spec: relay.md:RLY-022 partial
#[test]
fn disabled_mode_rejects_connection_with_mode_disabled() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = valid_setup("disabled-mode", ports);
    write(
        &config,
        &(entry_config(ports, r#"["127.0.0.1"]"#, r#"["127.0.0.1"]"#)
            + "\n[mode1]\nenabled = false\n[mode2]\nenabled = true\n"),
    );
    let log = config.with_file_name("relay.log");
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);

    let mut viewer = TcpStream::connect(("127.0.0.1", ports.tcp_viewer)).expect("connect viewer");
    viewer
        .set_read_timeout(Some(EXIT_LIMIT))
        .expect("set timeout");
    let mut greeting = [0u8; 12];
    viewer.read_exact(&mut greeting).expect("viewer greeting");
    assert_eq!(&greeting, b"RFB 000.000\n");

    // Mode I request while Mode I is disabled
    viewer
        .write_all(&make_request(b"127.0.0.1:5900"))
        .expect("write mode1");
    assert!(closed_within(&mut viewer, EXIT_LIMIT), "disabled closed");

    let rejected = wait_for_line(&log, |line| {
        field(line, "event") == Some("connection_rejected")
            && field(line, "reason") == Some("mode_disabled")
    });
    assert_eq!(field(&rejected, "stage"), Some("initial_exchange"));
}

/// Reserves the WS ports while selecting the other four listener ports.
fn four_entry_ports() -> (Ports, u16, u16) {
    let holders: Vec<TcpListener> = (0..2)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("free port: {e}")))
        .collect();
    let port = |i: usize| {
        holders[i]
            .local_addr()
            .unwrap_or_else(|e| panic!("local addr: {e}"))
            .port()
    };
    (Ports::free(), port(0), port(1))
}

fn four_entry_config(ports: Ports, ws: u16, wss: u16, separate_lists: bool) -> String {
    let allow = |last: u8| {
        if separate_lists {
            format!(r#"["127.0.0.{last}"]"#)
        } else {
            r#"["127.0.0.0/8"]"#.to_owned()
        }
    };
    entry_config(ports, &allow(2), &allow(3))
        + &format!(
            "\n[relay.ws]\nlisten = '127.0.0.1:{ws}'\n[relay.ws.viewer]\nenabled = true\nallow = {}\n\
             \n[relay.wss]\nlisten = '127.0.0.1:{wss}'\ncert_file = '{}'\nkey_file = '{}'\n[relay.wss.viewer]\nenabled = true\nallow = {}\n\
             \n[mode2]\nenabled = true\n",
            allow(4),
            tls_file("server-chain.pem"),
            tls_file("server-key-p256.pem"),
            allow(5)
        )
}

trait TestPeer: Read + Write {}
impl<T: Read + Write> TestPeer for T {}

fn relay_peer(source: u8, port: u16, secure: bool) -> Box<dyn TestPeer> {
    let tcp = connect_from([127, 0, 0, source], port);
    if secure {
        Box::new(tls_peer(tcp))
    } else {
        Box::new(tcp)
    }
}

fn upgrade_peer(peer: &mut dyn TestPeer) {
    upgrade_peer_path(peer, "/relay/viewer");
}

fn upgrade_response_head(peer: &mut dyn TestPeer, path: &str) -> Vec<u8> {
    peer.write_all(
        format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n").as_bytes(),
    )
    .unwrap_or_else(|e| panic!("upgrade request: {e}"));
    peer.flush()
        .unwrap_or_else(|e| panic!("flush request: {e}"));
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        assert!(head.len() < 16384, "oversized upgrade response");
        let mut byte = [0];
        peer.read_exact(&mut byte)
            .unwrap_or_else(|e| panic!("upgrade response: {e}"));
        head.push(byte[0]);
    }
    head
}

fn upgrade_peer_path(peer: &mut dyn TestPeer, path: &str) {
    let head = upgrade_response_head(peer, path);
    assert!(
        head.starts_with(b"HTTP/1.1 101 "),
        "upgrade: {}",
        String::from_utf8_lossy(&head)
    );
    assert!(String::from_utf8_lossy(&head).lines().any(|line| {
        line.eq_ignore_ascii_case("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=")
    }));
}

fn send_peer_request(peer: &mut dyn TestPeer, request: &[u8; 250], websocket: bool) {
    if websocket {
        let mask = [0x19, 0x27, 0x35, 0x43];
        let mut frame = Vec::with_capacity(258);
        frame.extend_from_slice(&[0x82, 0xfe, 0, 250]);
        frame.extend_from_slice(&mask);
        frame.extend(
            request
                .iter()
                .enumerate()
                .map(|(i, byte)| byte ^ mask[i % 4]),
        );
        peer.write_all(&frame)
            .unwrap_or_else(|e| panic!("masked initial request: {e}"));
    } else {
        peer.write_all(request)
            .unwrap_or_else(|e| panic!("TCP initial request: {e}"));
    }
    peer.flush()
        .unwrap_or_else(|e| panic!("flush initial request: {e}"));
}

fn assert_peer_greeting(peer: &mut dyn TestPeer, websocket: bool) {
    if websocket {
        let mut header = [0; 2];
        peer.read_exact(&mut header)
            .unwrap_or_else(|e| panic!("binary greeting header: {e}"));
        assert_eq!(header, [0x82, 12]);
    }
    let mut greeting = [0; 12];
    peer.read_exact(&mut greeting)
        .unwrap_or_else(|e| panic!("relay greeting: {e}"));
    assert_eq!(&greeting, b"RFB 000.000\n");
}

/// EOF or reset must carry no application response. TLS may omit close_notify.
fn assert_peer_closed_without_data(peer: &mut dyn TestPeer) {
    let mut byte = [0];
    match peer.read(&mut byte) {
        Ok(0) => {}
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::ConnectionReset
                    | ErrorKind::ConnectionAborted
                    | ErrorKind::UnexpectedEof
            ) => {}
        other => panic!("expected bounded closure without data, got {other:?}"),
    }
}

/// spec: operations.md:OPS-037
#[test]
fn every_relay_entry_point_accepts_only_its_own_source_ip() {
    let _lock = lock_ports();
    let (ports, ws, wss) = four_entry_ports();
    let text = four_entry_config(ports, ws, wss, true)
        + "\n[relay.ws.server]\nenabled=true\nallow=['127.0.0.6']\n[relay.wss.server]\nenabled=true\nallow=['127.0.0.7']\n";
    let config = setup_with("six-entry-allow", &text);
    let log = config.with_file_name("relay.log");
    let _guard = Guard(Some(spawn(&config)));
    wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));

    // Each source belongs to one role list. All 36 role/source pairs are checked.
    for (listener, role, port, own_source, websocket, secure) in [
        ("tcp_viewer", "viewer", ports.tcp_viewer, 2, false, false),
        ("tcp_server", "server", ports.tcp_server, 3, false, false),
        ("ws", "viewer", ws, 4, true, false),
        ("wss", "viewer", wss, 5, true, true),
        ("ws", "server", ws, 6, true, false),
        ("wss", "server", wss, 7, true, true),
    ] {
        let path = if role == "server" {
            "/relay/server"
        } else {
            "/relay/viewer"
        };
        for source in 2..=7 {
            let ip = format!("127.0.0.{source}");
            if source != own_source {
                let passes_union = (listener == "ws" && [4, 6].contains(&source))
                    || (listener == "wss" && [5, 7].contains(&source));
                if passes_union {
                    let mut peer = relay_peer(source, port, secure);
                    let head = upgrade_response_head(peer.as_mut(), path);
                    assert!(head.starts_with(b"HTTP/1.1 403 "), "{head:?}");
                    let rejected = wait_for_line(&log, |line| {
                        is(line, "connection_rejected", listener, &ip)
                            && field(line, "role") == Some(role)
                            && field(line, "stage") == Some("upgrade")
                    });
                    assert_eq!(field(&rejected, "reason"), Some("ip_not_allowed"));
                    assert!(field(&rejected, "conn_id").is_some());
                    continue;
                }
                // No request or ClientHello: refusal precedes data and TLS.
                let mut peer = connect_from([127, 0, 0, source], port);
                assert_peer_closed_without_data(&mut peer);
                let rejected =
                    wait_for_line(&log, |line| is(line, "connection_rejected", listener, &ip));
                assert_eq!(field(&rejected, "stage"), Some("accept"));
                assert_eq!(field(&rejected, "reason"), Some("ip_not_allowed"));
                assert_eq!(field(&rejected, "level"), Some("warn"));
                assert_eq!(field(&rejected, "conn_id"), None);
                assert!(
                    !read_log(&log)
                        .lines()
                        .any(|line| { is(line, "connection_accepted", listener, &ip) })
                );
                continue;
            }
            let before = read_log(&log);
            let mut peer = relay_peer(source, port, secure);
            if websocket {
                upgrade_peer_path(peer.as_mut(), path);
            }
            if role == "server" {
                let request = make_request(format!("ID:370{own_source}").as_bytes());
                send_peer_request(peer.as_mut(), &request, websocket);
            } else {
                assert_peer_greeting(peer.as_mut(), websocket);
            }
            let accepted = wait_for_line(&log, |line| {
                is(line, "connection_accepted", listener, &ip)
                    && !before.lines().any(|old| old == line)
            });
            assert_eq!(field(&accepted, "level"), Some("info"));
            assert_eq!(
                field(&accepted, "role"),
                if websocket {
                    None
                } else if listener == "tcp_server" {
                    Some("server")
                } else {
                    Some("viewer")
                }
            );
            let conn_id = field(&accepted, "conn_id")
                .unwrap_or_else(|| panic!("accepted conn_id missing: {accepted}"));
            if role == "server" {
                wait_for_line(&log, |line| {
                    field(line, "event") == Some("waiting_registered")
                        && field(line, "conn_id") == Some(conn_id)
                });
            }
        }
    }
}

/// spec: operations.md:OPS-006
/// spec: operations.md:OPS-069 partial
#[test]
fn initial_tls_and_upgrade_deadlines_have_distinct_causes_and_release_capacity() {
    let _lock = lock_ports();
    let (ports, ws, wss) = four_entry_ports();
    let config = setup_with(
        "stage-deadlines",
        &(four_entry_config(ports, ws, wss, false)
            + "\n[limits]\nrelay_connections = 2\nwaiting = 2\n\
               \n[timeouts]\nhandshake_secs = 1\ntls_upgrade_secs = 2\nclose_secs = 1\n"),
    );
    let log = config.with_file_name("relay.log");
    let _guard = Guard(Some(spawn(&config)));
    wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));

    for ((listener, port, stage, secure, websocket), source) in [
        (
            "tcp_viewer",
            ports.tcp_viewer,
            "initial_exchange",
            false,
            false,
        ),
        (
            "tcp_server",
            ports.tcp_server,
            "initial_exchange",
            false,
            false,
        ),
        ("ws", ws, "initial_exchange", false, true),
        ("wss", wss, "initial_exchange", true, true),
        ("ws", ws, "upgrade", false, true),
        ("wss", wss, "tls", false, true),
        ("wss", wss, "upgrade", true, true),
    ]
    .into_iter()
    .zip(10..17)
    {
        let mut started = Instant::now();
        let mut peer = relay_peer(source, port, secure);
        let initial = stage == "initial_exchange";
        if initial {
            if websocket {
                // Spend more than H before 101, but less than U. H must start
                // at 101 rather than borrowing the accept-time U deadline.
                let pre_upgrade = Instant::now();
                while pre_upgrade.elapsed() < Duration::from_millis(1200) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                started = Instant::now();
                upgrade_peer(peer.as_mut());
            }
            if listener != "tcp_server" {
                assert_peer_greeting(peer.as_mut(), websocket);
            }
        } else if stage == "upgrade" {
            peer.write_all(b"GET /relay/viewer HTTP/1.1\r\nHost: localhost\r\n")
                .unwrap_or_else(|e| panic!("incomplete upgrade: {e}"));
            peer.flush()
                .unwrap_or_else(|e| panic!("flush partial: {e}"));
        }
        let ip = format!("127.0.0.{source}");
        let accepted = wait_for_line(&log, |line| is(line, "connection_accepted", listener, &ip));
        let conn_id =
            field(&accepted, "conn_id").unwrap_or_else(|| panic!("conn_id missing: {accepted}"));
        if initial && websocket {
            let mut header = [0; 2];
            peer.read_exact(&mut header)
                .unwrap_or_else(|e| panic!("H Close header: {e}"));
            assert_eq!(header, [0x88, 19]);
            let mut body = [0; 19];
            peer.read_exact(&mut body)
                .unwrap_or_else(|e| panic!("H Close body: {e}"));
            assert_eq!(&body[..2], &4009_u16.to_be_bytes());
            assert_eq!(&body[2..], b"handshake_timeout");
        } else {
            assert_peer_closed_without_data(peer.as_mut());
        }
        let minimum = Duration::from_secs(if initial { 1 } else { 2 });
        assert!(
            started.elapsed() >= minimum,
            "{listener}/{stage} closed early: {:?}",
            started.elapsed()
        );
        assert!(
            started.elapsed() < minimum * 2,
            "{listener}/{stage} closed late"
        );
        if initial && websocket {
            // Do not close the client to make reclamation happen. Even without
            // a Close reply, the server must finish cleanup within E.
            assert_peer_closed_without_data(peer.as_mut());
        }
        let aborted = wait_for_line(&log, |line| {
            field(line, "event") == Some("connection_aborted")
                && field(line, "conn_id") == Some(conn_id)
        });
        assert_eq!(field(&aborted, "listener"), Some(listener));
        assert_eq!(field(&aborted, "stage"), Some(stage));
        assert_eq!(
            field(&aborted, "role"),
            if listener == "tcp_server" {
                Some("server")
            } else if initial {
                Some("viewer")
            } else {
                None
            }
        );
        assert_eq!(
            field(&aborted, "reason"),
            Some(if initial {
                "handshake_timeout"
            } else {
                "tls_upgrade_timeout"
            })
        );
        assert_eq!(field(&aborted, "level"), Some("warn"));
        assert!(aborted.contains("\"elapsed_ms\":"), "{aborted}");

        // L=2. Both slots must be available, not merely the one that was free
        // during the stalled exchange. Keep both probes alive until observed.
        let mut probes = Vec::new();
        for source in [3, 4] {
            let mut probe = connect_from([127, 0, 0, source], ports.tcp_viewer);
            assert_peer_greeting(&mut probe, false);
            probes.push(probe);
        }
        let ids: Vec<String> = [3, 4]
            .map(|source| {
                let ip = format!("127.0.0.{source}");
                let text = read_log(&log);
                let accepted = text
                    .lines()
                    .rfind(|line| is(line, "connection_accepted", "tcp_viewer", &ip))
                    .unwrap_or_else(|| panic!("missing capacity probe: {text}"));
                field(accepted, "conn_id")
                    .unwrap_or_else(|| panic!("probe conn_id missing: {accepted}"))
                    .to_owned()
            })
            .into();
        drop(probes);
        for id in ids {
            wait_for_line(&log, |line| {
                field(line, "event") == Some("connection_aborted")
                    && field(line, "conn_id") == Some(id.as_str())
            });
        }
        drop(peer);
    }
}

fn setup_authenticated(name: &str, text: &str) -> PathBuf {
    use vnc_relay_application::ports::PasswordHashGateway;
    use vnc_relay_domain::account::{Argon2Params, Password};
    let config = setup_with(name, text);
    let hash = vnc_relay_adapters::accounts_file::Argon2PasswordHashGateway
        .hash(
            &Password::parse("correct-horse-battery".to_owned())
                .unwrap_or_else(|error| panic!("test password: {error:?}")),
            Argon2Params {
                memory_kib: 19_456,
                iterations: 2,
                parallelism: 1,
            },
        )
        .unwrap_or_else(|error| panic!("test password hash: {error}"));
    write(
        &config.with_file_name("admin-accounts.toml"),
        &format!(
            "version=1\n[[account]]\nname='alice'\npassword_hash='{}'\n",
            hash.as_str()
        ),
    );
    config
}

fn management_exchange(
    port: u16,
    method: &str,
    path: &str,
    cookie: &str,
    csrf: &str,
    body: &str,
) -> (u16, String, serde_json::Value) {
    let mut peer = relay_peer(1, port, false);
    write!(peer, "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{cookie}{csrf}\r\n{body}", body.len()).unwrap_or_else(|error| panic!("management request: {error}"));
    peer.flush()
        .unwrap_or_else(|error| panic!("management flush: {error}"));
    let mut raw = String::new();
    peer.read_to_string(&mut raw)
        .unwrap_or_else(|error| panic!("management response: {error}"));
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("HTTP response: {raw:?}"));
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .unwrap_or_else(|| panic!("HTTP status: {head}"));
    (
        status,
        head.to_owned(),
        serde_json::from_str(body)
            .unwrap_or_else(|error| panic!("management JSON: {error}: {body}")),
    )
}

fn process_login(port: u16) -> (String, String) {
    let (status, head, body) = management_exchange(
        port,
        "POST",
        "/api/v1/session",
        "",
        "",
        r#"{"account":"alice","password":"correct-horse-battery"}"#,
    );
    assert_eq!(status, 200, "{body}");
    let cookie = head
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case("set-cookie")
                .then(|| value.trim().split(';').next().unwrap_or_default())
        })
        .unwrap_or_else(|| panic!("login cookie missing: {head}"));
    let csrf = body["csrf_token"]
        .as_str()
        .unwrap_or_else(|| panic!("CSRF token missing: {body}"));
    (
        format!("Cookie: {cookie}\r\n"),
        format!("X-CSRF-Token: {csrf}\r\n"),
    )
}

fn process_query(port: u16, path: &str, cookie: &str) -> serde_json::Value {
    let (status, _, body) = management_exchange(port, "GET", path, cookie, "", "");
    assert_eq!(status, 200, "{path}: {body}");
    body
}

/// spec: operations.md:OPS-068
#[test]
fn real_relay_logs_reach_management_and_restart_discards_previous_events() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let config = setup_authenticated(
        "recent-logs-restart",
        &entry_config(ports, r#"["127.0.0.1"]"#, r#"["127.0.0.1"]"#),
    );
    let log = config.with_file_name("relay.log");
    {
        let mut guard = Guard(Some(spawn(&config)));
        wait_listening(guard.child(), ports);
        let (cookie, _) = process_login(ports.management);
        let mut refused = connect_from([127, 0, 0, 77], ports.tcp_viewer);
        assert_peer_closed_without_data(&mut refused);
        let event = wait_for_line(&log, |line| {
            is(line, "connection_rejected", "tcp_viewer", "127.0.0.77")
        });
        let events = process_query(ports.management, "/api/v1/logs?q=127.0.0.77", &cookie);
        assert_eq!(events["items"].as_array().unwrap().len(), 1);
        assert_eq!(
            events["items"][0]["entry"],
            serde_json::from_str::<serde_json::Value>(&event).unwrap()
        );
    }
    let mut guard = Guard(Some(spawn(&config)));
    wait_listening(guard.child(), ports);
    let (cookie, _) = process_login(ports.management);
    let events = process_query(ports.management, "/api/v1/logs", &cookie);
    assert_eq!(events["oldest_seq"], 1);
    assert_eq!(events["items"][0]["seq"], 1);
    assert_eq!(events["items"][0]["entry"]["event"], "server_starting");
    let previous = process_query(ports.management, "/api/v1/logs?q=127.0.0.77", &cookie);
    assert_eq!(previous["items"], serde_json::json!([]));
    drop(guard);

    // The same retention contract applies to stdout and file output.
    use vnc_relay_adapters::ops_log::{JsonLinesEventSink, LogsFilter, RecentLogs};
    use vnc_relay_application::events::Event;
    use vnc_relay_application::ports::EventSink;
    use vnc_relay_application::settings::LogOutput;
    for file in [false, true] {
        for capacity in [0, 3] {
            let logs = Arc::new(RecentLogs::new(capacity));
            let path = config.with_file_name(format!("retention-{file}-{capacity}.jsonl"));
            let sink = if file {
                JsonLinesEventSink::open(&LogOutput::File(path.clone()), |_| {}, |_| {}).unwrap()
            } else {
                JsonLinesEventSink::stdout(|_| {})
            }
            .with_recent_logs(logs.clone());
            for index in 0..5 {
                sink.record(&Event::LogReopenFailed {
                    detail: format!("retention-{index}"),
                });
            }
            drop(sink);
            let response = logs.query(
                &LogsFilter {
                    limit: 10,
                    ..Default::default()
                },
                std::time::SystemTime::now,
            );
            let response: serde_json::Value =
                serde_json::from_str(&response.to_json_string()).unwrap();
            assert_eq!(response["max_entries"], capacity);
            assert_eq!(response["has_more"], false);
            if capacity == 0 {
                assert_eq!(response["items"], serde_json::json!([]));
                assert!(response["oldest_seq"].is_null());
                assert!(response["latest_seq"].is_null());
            } else {
                assert_eq!(response["oldest_seq"], 3);
                assert_eq!(response["latest_seq"], 5);
                let items = response["items"].as_array().unwrap();
                assert_eq!(items.len(), 3);
                for (index, item) in items.iter().enumerate() {
                    assert_eq!(item["seq"], index + 3);
                    assert_eq!(item["entry"]["detail"], format!("retention-{}", index + 2));
                }
                if file {
                    let lines: Vec<serde_json::Value> = read_log(&path)
                        .lines()
                        .map(|line| serde_json::from_str(line).unwrap())
                        .collect();
                    assert_eq!(lines.len(), 5);
                    for (item, line) in items.iter().zip(&lines[2..]) {
                        assert_eq!(&item["entry"], line);
                    }
                }
            }
        }
    }
}

fn upgrade_forwarded(peer: &mut dyn TestPeer, server: bool, forwarded: &str) {
    let path = if server {
        "/relay/server"
    } else {
        "/relay/viewer"
    };
    write!(peer, "GET {path} HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nX-Forwarded-For: {forwarded}\r\n\r\n").unwrap_or_else(|error| panic!("forwarded upgrade: {error}"));
    peer.flush()
        .unwrap_or_else(|error| panic!("upgrade flush: {error}"));
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        assert!(head.len() < 16384);
        let mut byte = [0];
        peer.read_exact(&mut byte)
            .unwrap_or_else(|error| panic!("upgrade response: {error}"));
        head.push(byte[0]);
    }
    assert!(
        head.starts_with(b"HTTP/1.1 101 "),
        "{}",
        String::from_utf8_lossy(&head)
    );
}

fn list_fields_config(ports: Ports, ws: u16, wss: u16) -> String {
    entry_config(ports, r#"["127.0.0.0/8"]"#, r#"["127.0.0.0/8"]"#)
        + &format!(
            "\n[mode1]\nenabled=true\nallow_targets=['127.0.0.1:1-65535']\n\
             [mode2]\nenabled=true\n[timeouts]\nclose_secs=1\nwait_secs=120\n\
             [relay.ws]\nlisten='127.0.0.1:{ws}'\ntrusted_proxies=['127.0.0.1']\n\
             [relay.ws.viewer]\nenabled=true\nallow=['127.0.0.0/8','198.51.100.7']\n\
             [relay.ws.server]\nenabled=true\nallow=['127.0.0.0/8','2001:db8::8']\n\
             [relay.wss]\nlisten='127.0.0.1:{wss}'\ntrusted_proxies=['127.0.0.1']\ncert_file='{}'\nkey_file='{}'\n\
             [relay.wss.viewer]\nenabled=true\nallow=['127.0.0.0/8','198.51.100.7']\n\
             [relay.wss.server]\nenabled=true\nallow=['127.0.0.0/8','2001:db8::8']\n",
            tls_file("server-chain.pem"),
            tls_file("server-key-p256.pem")
        )
}

fn list_fields_peer(
    port: u16,
    transport: &str,
    server: bool,
    proxied: bool,
) -> (Box<dyn TestPeer>, SocketAddr, TcpStream) {
    let tcp = connect_from([127, 0, 0, if proxied { 1 } else { 2 }], port);
    let address = tcp
        .local_addr()
        .unwrap_or_else(|error| panic!("local peer address: {error}"));
    let socket = tcp
        .try_clone()
        .unwrap_or_else(|error| panic!("clone peer socket: {error}"));
    let mut peer: Box<dyn TestPeer> = if transport == "wss" {
        Box::new(tls_peer(tcp))
    } else {
        Box::new(tcp)
    };
    if transport != "tcp" {
        if proxied {
            upgrade_forwarded(
                peer.as_mut(),
                server,
                if server {
                    "2001:0DB8::8, 127.0.0.1"
                } else {
                    "::ffff:198.51.100.7, 127.0.0.1"
                },
            );
        } else {
            upgrade_peer_path(
                peer.as_mut(),
                if server {
                    "/relay/server"
                } else {
                    "/relay/viewer"
                },
            );
        }
    }
    if !server {
        assert_peer_greeting(peer.as_mut(), transport != "tcp");
    }
    (peer, address, socket)
}

/// spec: management.md:MGT-054
#[test]
fn real_waiting_lists_preserve_all_entry_transports_and_proxy_addresses() {
    let _lock = lock_ports();
    let (ports, ws, wss) = four_entry_ports();
    let config = setup_authenticated("real-waiting-fields", &list_fields_config(ports, ws, wss));
    let log = config.with_file_name("relay.log");
    let _guard = Guard(Some(spawn(&config)));
    wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));
    let (cookie, _) = process_login(ports.management);
    let mut peers = Vec::new();
    let mut expected = Vec::new();
    for (transport, proxied) in [
        ("tcp", false),
        ("ws", false),
        ("ws", true),
        ("wss", false),
        ("wss", true),
    ] {
        for server in [false, true] {
            let port = match transport {
                "tcp" if server => ports.tcp_server,
                "tcp" => ports.tcp_viewer,
                "ws" => ws,
                _ => wss,
            };
            let (mut peer, address, _) = list_fields_peer(port, transport, server, proxied);
            // Leading zeros must survive the waiting projection.
            let relay_id = format!("00{}", 61000 + expected.len());
            send_peer_request(
                peer.as_mut(),
                &make_request(format!("ID:{relay_id}").as_bytes()),
                transport != "tcp",
            );
            peers.push(peer);
            expected.push((relay_id, transport, server, proxied, address));
        }
    }
    let deadline = Instant::now() + EXIT_LIMIT;
    let list = loop {
        let list = process_query(ports.management, "/api/v1/waiting", &cookie);
        if list["items"].as_array().unwrap().len() == expected.len() {
            break list;
        }
        assert!(Instant::now() < deadline, "waiting entries missing: {list}");
        std::thread::sleep(Duration::from_millis(10));
    };
    for (relay_id, transport, server, proxied, address) in expected {
        let item = list["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["relay_id"] == relay_id)
            .unwrap();
        assert_eq!(item["role"], if server { "server" } else { "viewer" });
        assert_eq!(item["relay_id"], relay_id);
        assert!(item["connected_at"].as_str().is_some());
        assert!(item["waited_ms"].as_u64().is_some());
        assert_eq!(item["transport"], transport);
        assert_eq!(
            item["address"],
            serde_json::json!({"ip": address.ip().to_canonical().to_string(), "port": address.port()})
        );
        assert_eq!(
            item.get("forwarded_ip"),
            Some(&if proxied {
                serde_json::json!(if server {
                    "2001:db8::8"
                } else {
                    "198.51.100.7"
                })
            } else {
                serde_json::Value::Null
            })
        );
    }
    drop(peers);
}

/// spec: management.md:MGT-055
#[test]
fn real_closed_lists_and_termination_preserve_addresses_and_logged_monotonic_duration() {
    let _lock = lock_ports();
    let (ports, ws, wss) = four_entry_ports();
    let config = setup_authenticated("real-closed-fields", &list_fields_config(ports, ws, wss));
    let log = config.with_file_name("relay.log");
    let _guard = Guard(Some(spawn(&config)));
    wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));
    let (cookie, csrf) = process_login(ports.management);
    let mut relay_id = 62000;
    for (transport, proxied) in [
        ("tcp", false),
        ("ws", false),
        ("ws", true),
        ("wss", false),
        ("wss", true),
    ] {
        for mode1 in [true, false] {
            for terminate in [false, true] {
                relay_id += 1;
                let port = match transport {
                    "tcp" => ports.tcp_viewer,
                    "ws" => ws,
                    _ => wss,
                };
                let (mut viewer, viewer_address, viewer_socket) =
                    list_fields_peer(port, transport, false, proxied);
                let target = TcpListener::bind("127.0.0.1:0").unwrap();
                target.set_nonblocking(true).unwrap();
                let (mut server, target_address, server_socket): (
                    Box<dyn TestPeer>,
                    SocketAddr,
                    TcpStream,
                ) = if mode1 {
                    send_peer_request(
                        viewer.as_mut(),
                        &make_request(target.local_addr().unwrap().to_string().as_bytes()),
                        transport != "tcp",
                    );
                    let deadline = Instant::now() + EXIT_LIMIT;
                    let peer = loop {
                        match target.accept() {
                            Ok((peer, _)) => break peer,
                            Err(error)
                                if error.kind() == ErrorKind::WouldBlock
                                    && Instant::now() < deadline =>
                            {
                                std::thread::sleep(Duration::from_millis(10));
                            }
                            Err(error) => panic!("Mode I accept: {error}"),
                        }
                    };
                    peer.set_read_timeout(Some(EXIT_LIMIT)).unwrap();
                    let socket = peer.try_clone().unwrap();
                    (Box::new(peer), target.local_addr().unwrap(), socket)
                } else {
                    send_peer_request(
                        viewer.as_mut(),
                        &make_request(format!("ID:{relay_id}").as_bytes()),
                        transport != "tcp",
                    );
                    let (mut server, address, socket) = list_fields_peer(
                        if transport == "tcp" {
                            ports.tcp_server
                        } else {
                            port
                        },
                        transport,
                        true,
                        proxied,
                    );
                    send_peer_request(
                        server.as_mut(),
                        &make_request(format!("ID:{relay_id}").as_bytes()),
                        transport != "tcp",
                    );
                    (server, address, socket)
                };
                let deadline = Instant::now() + EXIT_LIMIT;
                let active = loop {
                    let list = process_query(ports.management, "/api/v1/sessions", &cookie);
                    if let Some(item) = list["items"].as_array().unwrap().first() {
                        break item.clone();
                    }
                    assert!(Instant::now() < deadline, "session did not activate");
                    std::thread::sleep(Duration::from_millis(10));
                };
                let session_id = active["session_id"].as_str().unwrap();
                assert_eq!(active["mode"], if mode1 { "mode1" } else { "mode2" });
                assert_eq!(
                    active["viewer_address"],
                    serde_json::json!({"ip": viewer_address.ip().to_string(), "port": viewer_address.port()})
                );
                assert_eq!(
                    active["target_address"],
                    serde_json::json!({"ip": target_address.ip().to_string(), "port": target_address.port()})
                );
                assert_eq!(
                    active.get("viewer_forwarded_ip"),
                    Some(&if proxied {
                        serde_json::json!("198.51.100.7")
                    } else {
                        serde_json::Value::Null
                    })
                );
                assert_eq!(
                    active.get("target_forwarded_ip"),
                    Some(&if proxied && !mode1 {
                        serde_json::json!("2001:db8::8")
                    } else {
                        serde_json::Value::Null
                    })
                );
                let terminated = if terminate {
                    let (status, _, response) = management_exchange(
                        ports.management,
                        "POST",
                        &format!("/api/v1/sessions/{session_id}/terminate"),
                        &cookie,
                        &csrf,
                        "",
                    );
                    assert_eq!(status, 200, "{response}");
                    assert_eq!(response["result"], "terminated");
                    Some(response["closed_session"].clone())
                } else {
                    if transport != "tcp" {
                        // Masked empty close frame ends the Viewer stream normally.
                        viewer.write_all(&[0x88, 0x80, 1, 2, 3, 4]).unwrap();
                        viewer.flush().unwrap();
                        if !mode1 {
                            server.write_all(&[0x88, 0x80, 1, 2, 3, 4]).unwrap();
                            server.flush().unwrap();
                        }
                    } else {
                        viewer_socket.shutdown(std::net::Shutdown::Write).unwrap();
                    }
                    if mode1 || transport == "tcp" {
                        server_socket.shutdown(std::net::Shutdown::Write).unwrap();
                    }
                    // Consume the relay's EOF/close reply before releasing sockets;
                    // dropping an unread TCP socket can turn a normal EOF into RST.
                    for peer in [&mut viewer, &mut server] {
                        let mut reply = Vec::new();
                        if let Err(error) = peer.read_to_end(&mut reply) {
                            // rustls reports transport EOF without close_notify this way.
                            assert_eq!(
                                error.kind(),
                                ErrorKind::UnexpectedEof,
                                "{transport}: {error}"
                            );
                        }
                    }
                    None
                };
                drop(viewer);
                drop(server);
                let closed_log = wait_for_line(&log, |line| {
                    field(line, "event") == Some("session_closed")
                        && field(line, "session_id") == Some(session_id)
                });
                let logged: serde_json::Value = serde_json::from_str(&closed_log).unwrap();
                let deadline = Instant::now() + EXIT_LIMIT;
                let closed = loop {
                    let list = process_query(ports.management, "/api/v1/closed-sessions", &cookie);
                    if let Some(item) = list["items"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|item| item["session_id"] == session_id)
                    {
                        break item.clone();
                    }
                    assert!(Instant::now() < deadline, "closed session missing: {list}");
                    std::thread::sleep(Duration::from_millis(10));
                };
                assert!(closed["duration_ms"].as_u64().is_some());
                assert_eq!(closed["duration_ms"], logged["duration_ms"]);
                for name in [
                    "viewer_address",
                    "target_address",
                    "viewer_forwarded_ip",
                    "target_forwarded_ip",
                    "mode",
                    "viewer_transport",
                    "target_transport",
                    "started_at",
                ] {
                    assert_eq!(closed[name], active[name], "{session_id}: {name}");
                }
                if mode1 {
                    assert_eq!(
                        closed.get("target_forwarded_ip"),
                        Some(&serde_json::Value::Null)
                    );
                }
                if let Some(terminated) = terminated {
                    assert_eq!(closed, terminated);
                    assert_eq!(closed["close_cause"], logged["close_cause"]);
                } else {
                    assert_eq!(
                        closed["close_cause"], "peer_eof",
                        "{transport}, mode1={mode1}, proxied={proxied}"
                    );
                }
            }
        }
    }
}

/// spec: management.md:MGT-051
#[test]
fn real_mode_i_and_proxied_ws_wss_sessions_expose_transport_and_forwarded_addresses() {
    let _lock = lock_ports();
    for transport in ["tcp", "ws", "wss"] {
        let (ports, ws, wss) = four_entry_ports();
        let text = entry_config(ports, r#"["127.0.0.1"]"#, r#"["127.0.0.1"]"#)
            + &format!(
                "\n[mode1]\nenabled=true\nallow_targets=['127.0.0.1:1-65535']\n[mode2]\nenabled=true\n\
             [timeouts]\nclose_secs=1\n\
             [relay.ws]\nlisten='127.0.0.1:{ws}'\ntrusted_proxies=['127.0.0.1']\n\
             [relay.ws.viewer]\nenabled=true\nallow=['198.51.100.7']\n\
             [relay.ws.server]\nenabled=true\nallow=['203.0.113.8']\n\
             [relay.wss]\nlisten='127.0.0.1:{wss}'\ntrusted_proxies=['127.0.0.1']\ncert_file='{}'\nkey_file='{}'\n\
             [relay.wss.viewer]\nenabled=true\nallow=['198.51.100.7']\n\
             [relay.wss.server]\nenabled=true\nallow=['203.0.113.8']\n",
                tls_file("server-chain.pem"),
                tls_file("server-key-p256.pem")
            );
        let config = setup_authenticated(&format!("real-session-fields-{transport}"), &text);
        let log = config.with_file_name("relay.log");
        let _guard = Guard(Some(spawn(&config)));
        wait_for_line(&log, |line| field(line, "event") == Some("server_ready"));
        let (cookie, csrf) = process_login(ports.management);
        let mode1 = transport == "tcp";
        let target = TcpListener::bind("127.0.0.1:0").unwrap();
        target.set_nonblocking(true).unwrap();
        let secure = transport == "wss";
        let mut viewer = relay_peer(
            1,
            if mode1 {
                ports.tcp_viewer
            } else if secure {
                wss
            } else {
                ws
            },
            !mode1 && secure,
        );
        if !mode1 {
            upgrade_forwarded(viewer.as_mut(), false, "198.51.100.7, 127.0.0.1");
        }
        assert_peer_greeting(viewer.as_mut(), !mode1);
        let mut server: Box<dyn TestPeer> = if mode1 {
            send_peer_request(
                viewer.as_mut(),
                &make_request(target.local_addr().unwrap().to_string().as_bytes()),
                false,
            );
            let deadline = Instant::now() + EXIT_LIMIT;
            loop {
                match target.accept() {
                    Ok((peer, _)) => break Box::new(peer),
                    Err(error)
                        if error.kind() == ErrorKind::WouldBlock && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(10))
                    }
                    Err(error) => panic!("Mode I target accept: {error}"),
                }
            }
        } else {
            send_peer_request(viewer.as_mut(), &make_request(b"ID:51001"), true);
            let mut server = relay_peer(1, if secure { wss } else { ws }, secure);
            upgrade_forwarded(server.as_mut(), true, "203.0.113.8, 127.0.0.1");
            send_peer_request(server.as_mut(), &make_request(b"ID:51001"), true);
            server
        };
        let started = wait_for_line(&log, |line| field(line, "event") == Some("session_started"));
        let session_id = field(&started, "session_id").unwrap();
        let list = process_query(ports.management, "/api/v1/sessions", &cookie);
        let item = &list["items"][0];
        assert_eq!(list["items"].as_array().unwrap().len(), 1);
        assert_eq!(item["target_transport"], transport);
        assert_eq!(
            item["viewer_forwarded_ip"],
            if mode1 {
                serde_json::Value::Null
            } else {
                serde_json::json!("198.51.100.7")
            }
        );
        assert_eq!(
            item["target_forwarded_ip"],
            if mode1 {
                serde_json::Value::Null
            } else {
                serde_json::json!("203.0.113.8")
            }
        );
        assert_eq!(item["viewer_address"]["ip"], "127.0.0.1");
        assert_eq!(item["target_address"]["ip"], "127.0.0.1");
        let detail = process_query(
            ports.management,
            &format!("/api/v1/sessions/{session_id}"),
            &cookie,
        );
        for field in [
            "target_transport",
            "viewer_forwarded_ip",
            "target_forwarded_ip",
            "viewer_address",
            "target_address",
        ] {
            assert_eq!(detail["session"][field], item[field]);
        }
        // TCP peers can acknowledge the server's EOF. WS peers deliberately wait
        // for E; either close path must preserve the final transport metadata.
        if mode1 {
            viewer.flush().unwrap();
            server.flush().unwrap();
        }
        let (status, _, closed) = management_exchange(
            ports.management,
            "POST",
            &format!("/api/v1/sessions/{session_id}/terminate"),
            &cookie,
            &csrf,
            "",
        );
        assert_eq!(status, 200, "{closed}");
        assert_eq!(closed["result"], "terminated");
        let history = process_query(ports.management, "/api/v1/closed-sessions", &cookie);
        assert_eq!(history["items"].as_array().unwrap().len(), 1);
        for item in [&closed["closed_session"], &history["items"][0]] {
            assert_eq!(item["target_transport"], transport);
            assert_eq!(item["session_id"], session_id);
            for name in [
                "viewer_address",
                "target_address",
                "viewer_forwarded_ip",
                "target_forwarded_ip",
            ] {
                assert_eq!(item[name], detail["session"][name]);
            }
        }
        drop(viewer);
        drop(server);
    }
}

/// spec: operations.md:OPS-070 partial
#[test]
fn ticket_key_startup_failures_exit_three_before_binding_and_never_expose_contents() {
    let _lock = lock_ports();
    let ports = Ports::free();
    let base = config_text(ports);
    let enabled = "\n[relay.ticket.viewer]\nenabled = true\nissuer = \"issuer.example\"\nrelay_host = \"relay.example\"\npublic_keys_file = \"viewer.jwks\"\n";
    // Public curve generator, encoded locally to construct public test keys.
    let encode = |hex: &str| {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let bytes: Vec<_> = (0..hex.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
            .collect();
        let mut encoded = String::new();
        for chunk in bytes.chunks(3) {
            let mut block = [0u8; 3];
            block[..chunk.len()].copy_from_slice(chunk);
            let value = u32::from_be_bytes([0, block[0], block[1], block[2]]);
            for index in 0..=chunk.len() {
                encoded.push(char::from(
                    ALPHABET[((value >> (18 - index * 6)) & 63) as usize],
                ));
            }
        }
        encoded
    };
    let key = serde_json::json!({
        "kty": "EC", "crv": "P-256", "kid": "startup",
        "x": encode("6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296"),
        "y": encode("4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5")
    });
    let mut non_p256 = key.clone();
    non_p256["crv"] = "P-384".into();
    let mut private = key.clone();
    private["d"] = "PRIVATE_TICKET_KEY_CONTENT_MARKER".into();
    let invalid_files = [
        None,
        Some("INVALID_TICKET_KEY_CONTENT_MARKER".to_owned()),
        Some(r#"{"keys":[]}"#.to_owned()),
        Some(serde_json::json!({"keys": [non_p256]}).to_string()),
        Some(serde_json::json!({"keys": [private]}).to_string()),
        Some(serde_json::json!({"keys": [key.clone(), key.clone()]}).to_string()),
        Some("X".repeat(65_537)),
    ];
    for (index, bytes) in invalid_files.into_iter().enumerate() {
        let config = setup_with(
            &format!("ticket-startup-{index}"),
            &(base.clone() + enabled),
        );
        if let Some(bytes) = bytes {
            write(&config.with_file_name("viewer.jwks"), &bytes);
        }
        let taken = TcpListener::bind(("127.0.0.1", ports.status)).unwrap();
        let run = serve(&config);
        drop(taken);
        assert_eq!(run.code, Some(3), "{}", run.stderr);
        let expected = pairs(&[(
            "ticket_keys_invalid",
            "relay.ticket.viewer.public_keys_file",
        )]);
        assert_eq!(run.errors(), expected);
        assert_eq!(startup_failures(&run.stdout), expected);
        for text in [&run.stdout, &run.stderr] {
            assert!(!text.contains("PRIVATE_TICKET_KEY_CONTENT_MARKER"));
            assert!(!text.contains("INVALID_TICKET_KEY_CONTENT_MARKER"));
        }
        assert_released(ports);
    }
    let text = base.clone()
        + enabled
        + "\n[relay.ticket.server]\nenabled = true\nissuer = \"issuer.example\"\nrelay_host = \"relay.example\"\npublic_keys_file = \"viewer.jwks\"\n";
    for (index, (candidate, code, config_key)) in [
        (
            enabled.replace("issuer = \"issuer.example\"\n", ""),
            "config_missing_key",
            "relay.ticket.viewer.issuer",
        ),
        (
            enabled.replace("relay_host = \"relay.example\"\n", ""),
            "config_missing_key",
            "relay.ticket.viewer.relay_host",
        ),
        (
            enabled.replace("public_keys_file = \"viewer.jwks\"\n", ""),
            "config_missing_key",
            "relay.ticket.viewer.public_keys_file",
        ),
        (
            format!("{enabled}max_lifetime_secs = 9\n"),
            "config_value_out_of_range",
            "relay.ticket.viewer.max_lifetime_secs",
        ),
        (
            format!("{enabled}max_lifetime_secs = 601\n"),
            "config_value_out_of_range",
            "relay.ticket.viewer.max_lifetime_secs",
        ),
        (
            enabled.replace("issuer.example", ""),
            "config_value_out_of_range",
            "relay.ticket.viewer.issuer",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let config = setup_with(
            &format!("ticket-config-startup-{index}"),
            &(base.clone() + &candidate),
        );
        let run = serve(&config);
        assert_eq!(run.code, Some(3), "{}", run.stderr);
        assert_eq!(run.errors(), pairs(&[(code, config_key)]));
        assert_eq!(startup_failures(&run.stdout), run.errors());
        assert_released(ports);
    }
    let config = setup_with("ticket-startup-shared", &text);
    write(
        &config.with_file_name("viewer.jwks"),
        &serde_json::json!({"keys": [key]}).to_string(),
    );
    let run = serve(&config);
    assert_eq!(run.code, Some(3), "{}", run.stderr);
    assert_eq!(
        run.errors(),
        pairs(&[(
            "ticket_keys_invalid",
            "relay.ticket.server.public_keys_file"
        )])
    );
    assert_eq!(startup_failures(&run.stdout), run.errors());
    assert_released(ports);
    // Both independently checked roles and TLS diagnostics are retained in one pass.
    let config = setup_with(
        "ticket-and-tls-failures",
        &(wss_config(ports, "missing-cert.pem", "missing-key.pem")
            + enabled
            + "\n[relay.ticket.server]\nenabled = true\nissuer = \"issuer.example\"\nrelay_host = \"relay.example\"\npublic_keys_file = \"server.jwks\"\n"),
    );
    let run = serve(&config);
    assert_eq!(run.code, Some(3));
    assert_eq!(run.errors().len(), 3);
    assert_eq!(startup_failures(&run.stdout), run.errors());
    assert_released(ports);
}
