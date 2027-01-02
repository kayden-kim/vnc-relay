// attach: tests/reload.rs
//! Mode I policy replacement, the relay place of a target, H across settings
//! changes, and trailing bytes against the real binary: the file watcher, the
//! settings API, loopback targets, and TCP and WSS peers (FV-006, 200, 237,
//! 239). Expected values come from operations.md OPS-023 and OPS-047~050,
//! repeater-handshake-v1 §1.4, websocket-relay-v2 close codes and the bytes
//! each side generated.

use super::*;

const SEED: u64 = 0x0006_0237_0000_0001;
const VIEWER: usize = 0;
const SERVER: usize = 1;
const TARGETS_KEY: &str = "mode1.allow_targets";
const LIMIT_KEY: &str = "limits.relay_connections";
const H_KEY: &str = "timeouts.handshake_secs";

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }
}

/// Small consecutive writes must not wait for a delayed ACK.
fn undelayed(stream: TcpStream) -> TcpStream {
    stream
        .set_nodelay(true)
        .unwrap_or_else(|error| panic!("nodelay: {error}"));
    stream
}

/// One end of a session, seen from outside the relay.
enum Peer {
    Tcp(TcpStream),
    Wss(WebSocket),
}

impl Peer {
    /// Connects to the entry point of `side`. A viewer has read its greeting.
    fn open(ports: Ports, side: usize, secure: bool) -> Self {
        let stream = undelayed(if secure {
            connect_from([127, 0, 0, 1], ports.wss)
        } else if side == VIEWER {
            tcp_viewer(ports.tcp_viewer)
        } else {
            connect_from([127, 0, 0, 1], ports.tcp_server)
        });
        if secure {
            Self::upgrade(stream, side)
        } else {
            Self::Tcp(stream)
        }
    }

    /// Upgrades a connection to the WSS listener. A viewer has read its greeting.
    fn upgrade(stream: TcpStream, side: usize) -> Self {
        let path = ["/relay/viewer", "/relay/server"][side];
        let (status, socket) = ws_upgrade_with_headers(Box::new(tls_client(stream)), path, &[]);
        let mut socket = socket.unwrap_or_else(|| panic!("{path} upgrade: {status}"));
        if side == VIEWER {
            assert_eq!(socket.read_data(GREETING.len()), GREETING);
        }
        Self::Wss(socket)
    }

    /// Sends `bytes` in one TCP write or one WebSocket message.
    fn send(&mut self, bytes: &[u8]) {
        match self {
            Self::Tcp(stream) => stream
                .write_all(bytes)
                .unwrap_or_else(|error| panic!("TCP send: {error}")),
            Self::Wss(socket) => socket.send_binary(bytes),
        }
    }

    /// Reads at least `len` relayed bytes, or fewer when a TCP stream stops.
    fn receive(&mut self, len: usize) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(len);
        match self {
            Self::Tcp(stream) => {
                let mut buffer = [0; 4096];
                while bytes.len() < len {
                    match stream.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(count) => bytes.extend_from_slice(&buffer[..count]),
                    }
                }
            }
            Self::Wss(socket) => {
                while bytes.len() < len {
                    let (_, opcode, payload) = socket.frame();
                    assert!(matches!(opcode, 0 | 2), "opcode {opcode} before the data");
                    bytes.extend(payload);
                }
            }
        }
        bytes
    }

    /// Ends the sending side: FIN, or Close 1000 under an all-zero mask.
    fn end(&mut self) {
        match self {
            Self::Tcp(stream) => stream
                .shutdown(std::net::Shutdown::Write)
                .unwrap_or_else(|error| panic!("TCP end: {error}")),
            Self::Wss(socket) => {
                socket
                    .wire
                    .write_all(&[0x88, 0x82, 0, 0, 0, 0, 0x03, 0xe8])
                    .unwrap_or_else(|error| panic!("WSS end: {error}"));
                socket
                    .wire
                    .flush()
                    .unwrap_or_else(|error| panic!("WSS end flush: {error}"));
            }
        }
    }

    /// The stream ends without another byte, over WSS with exactly this Close.
    fn assert_ended(&mut self, code: u16, reason: &str, note: &str) {
        match self {
            Self::Tcp(stream) => {
                let mut rest = Vec::new();
                let result = stream.read_to_end(&mut rest);
                assert!(
                    result.is_ok() && rest.is_empty(),
                    "{note}: {result:?} after {} extra bytes",
                    rest.len()
                );
            }
            Self::Wss(socket) => {
                let (_, opcode, payload) = socket.frame();
                let close = [&code.to_be_bytes()[..], reason.as_bytes()].concat();
                assert_eq!((opcode, payload), (8, close), "{note}");
            }
        }
    }
}

/// The viewer and its server or target.
struct Session([Peer; 2]);

impl Session {
    /// Both sides send more, then each must have received `sent`, which went
    /// out with the request, and the new bytes, in order and nothing else.
    fn exchange(&mut self, mut sent: [Vec<u8>; 2], rng: &mut Rng, note: &str) {
        for (side, sent) in sent.iter_mut().enumerate() {
            let len = 1 + rng.below(200);
            let later = rng.bytes(len);
            self.0[side].send(&later);
            sent.extend(later);
        }
        for (side, sent) in sent.iter().enumerate() {
            let received = self.0[1 - side].receive(sent.len());
            assert!(
                received == *sent,
                "{note}: side {side} sent {} bytes, the other received {} or other content",
                sent.len(),
                received.len()
            );
        }
    }

    /// Ends the session from `first`. Neither side may see a repeated byte.
    fn finish(mut self, first: usize, note: &str) {
        self.0[first].end();
        self.0[1 - first].assert_ended(1000, "", note);
        self.0[1 - first].end();
        self.0[first].assert_ended(1000, "", note);
    }
}

/// The 250-byte request for `name` and the bytes sent together with it.
fn first_message(name: &str, early: &[u8]) -> Vec<u8> {
    let mut message = name.as_bytes().to_vec();
    message.resize(HANDSHAKE_REQUEST_LEN, 0);
    message.extend_from_slice(early);
    message
}

/// A target that `accept` can poll, and the name a viewer requests it by.
fn target() -> (TcpListener, String) {
    let listener =
        TcpListener::bind("127.0.0.1:0").unwrap_or_else(|error| panic!("target: {error}"));
    listener
        .set_nonblocking(true)
        .unwrap_or_else(|error| panic!("target nonblocking: {error}"));
    let name = listener
        .local_addr()
        .unwrap_or_else(|error| panic!("target address: {error}"))
        .to_string();
    (listener, name)
}

fn assert_untouched(target: &TcpListener, note: &str) {
    let accepted = target.accept();
    assert!(
        matches!(&accepted, Err(error) if error.kind() == ErrorKind::WouldBlock),
        "{note}: the relay connected to a refused target: {accepted:?}"
    );
}

/// The viewer is closed with `code` and `reason` while nothing reaches `target`.
fn assert_refused(mut viewer: Peer, target: &TcpListener, code: u16, reason: &str, note: &str) {
    // A wrong attempt opens a target and waits for its bytes. Observe the
    // socket itself instead of timing out on the viewer.
    std::thread::scope(|scope| {
        let response = scope.spawn(|| {
            viewer.assert_ended(code, reason, note);
            viewer.end();
        });
        while !response.is_finished() {
            assert_untouched(target, note);
            std::thread::sleep(Duration::from_millis(10));
        }
    });
}

/// Requests an allowed target with `early` bytes in the same message.
fn mode1(
    mut viewer: Peer,
    (listener, name): &(TcpListener, String),
    early: usize,
    rng: &mut Rng,
    note: &str,
) -> Session {
    let early = rng.bytes(early);
    viewer.send(&first_message(name, &early));
    let target = Peer::Tcp(undelayed(accept_target(listener)));
    let mut session = Session([viewer, target]);
    session.exchange([early, Vec::new()], rng, note);
    session
}

#[derive(Clone, Copy, Debug)]
enum Route {
    File,
    Api,
}

/// The real process with both Mode II roles and Mode I open over TCP and WSS.
struct Relay {
    ports: Ports,
    config: PathBuf,
    text: String,
    _guard: Guard,
}

impl Relay {
    fn start(
        name: &str,
        write_config: fn(&str, &str) -> PathBuf,
        targets: &serde_json::Value,
        settings: &[(&str, &str)],
    ) -> Self {
        let ports = Ports::free();
        let targets = targets.to_string();
        let mut text = config_text(ports, VIEWER_ONLY, CERT, KEY);
        for (key, value) in [
            ("management.config_edit", "true"),
            ("mode1.enabled", "true"),
            (TARGETS_KEY, targets.as_str()),
            ("relay.wss.server.enabled", "true"),
            ("relay.wss.server.allow", VIEWER_ONLY),
            ("limits.buffer_bytes", "16384"),
        ]
        .iter()
        .chain(settings)
        {
            text = setting(text, key, value);
        }
        let config = write_config(name, &text);
        let mut guard = Guard(Some(spawn(&config)));
        wait_listening(guard.child(), ports);
        Self {
            ports,
            config,
            text,
            _guard: guard,
        }
    }

    /// Saves `value` through `route` and returns once it is in effect. `value`
    /// must differ from the current one.
    fn publish(
        &mut self,
        route: Route,
        key: &str,
        value: &serde_json::Value,
        (cookie, csrf): (&str, &str),
        note: &str,
    ) {
        let port = self.ports.management;
        self.text = setting(std::mem::take(&mut self.text), key, &value.to_string());
        let applied = match route {
            Route::File => reload(&self.config, &self.text)["applied"].clone(),
            Route::Api => {
                let log = log_of(&self.config);
                let edited = |line: &str| {
                    event_is(line, "reload_applied")
                        && field(line, "trigger") == Some("config_edit")
                };
                let count = logged(&log, edited);
                let view = query(port, cookie, "/api/v1/config");
                let reply = http(
                    port,
                    "PATCH",
                    "/api/v1/config",
                    &[
                        ("Cookie", cookie),
                        ("X-CSRF-Token", csrf),
                        ("Content-Type", "application/json"),
                    ],
                    &serde_json::json!({
                        "revision": view["revision"],
                        "changes": {key: value}
                    })
                    .to_string(),
                );
                assert_eq!(reply.status, 200, "{note}: {}", reply.body);
                // The edit itself published the value, not a later file check.
                assert_eq!(logged(&log, edited), count + 1, "{note}");
                reply.body["applied"].clone()
            }
        };
        assert_eq!(applied, serde_json::json!([key]), "{note}");
        let view = query(port, cookie, "/api/v1/config");
        assert_eq!(effective(&view, key), value, "{note}");
        assert_eq!(view["file"]["state"], "in_effect", "{note}");
    }
}

#[test]
fn fv_exchange_saved_target_policy_applies_to_new_attempts_only() {
    let _lock = lock_ports();
    let mut rng = Rng(SEED ^ 237);
    let targets = [target(), target()];
    let list = |allowed: [bool; 2]| {
        let names: Vec<&str> = targets
            .iter()
            .zip(allowed)
            .filter(|(_, allowed)| *allowed)
            .map(|((_, name), _)| name.as_str())
            .collect();
        serde_json::json!(names)
    };
    let mut allowed = [true; 2];
    let mut relay = Relay::start("fv-target-policy", authenticated_setup, &list(allowed), &[]);
    let ports = relay.ports;
    let log = log_of(&relay.config);
    let (cookie, csrf, _) = login(ports.management);

    let mut live = Vec::new();
    for target in &targets {
        for secure in [false, true] {
            let viewer = Peer::open(ports, VIEWER, secure);
            live.push(mode1(viewer, target, 1, &mut rng, "before any change"));
        }
    }
    // Each change flips one target: removed and restored once by each route.
    let focus = rng.below(2);
    let mut changes = vec![
        (focus, Route::File),
        (focus, Route::Api),
        (focus, Route::Api),
        (focus, Route::File),
    ];
    for _ in 0..if crate::fv::extended() { 12 } else { 0 } {
        let route = [Route::File, Route::Api][rng.below(2)];
        changes.push((rng.below(2), route));
    }
    let mut refusals = [0; 2];
    let mut refused = [[false; 2]; 2];
    for (step, (changed, route)) in changes.into_iter().enumerate() {
        // Half of the viewers connect before the change but request after it.
        let mut attempts = Vec::new();
        for index in 0..2 {
            for secure in [false, true] {
                let held = (index + usize::from(secure) + step / 2) % 2 == 0;
                let viewer = held.then(|| Peer::open(ports, VIEWER, secure));
                attempts.push((index, secure, viewer));
            }
        }
        allowed[changed] = !allowed[changed];
        let note = format!("step {step} {route:?} allowed {allowed:?}");
        relay.publish(route, TARGETS_KEY, &list(allowed), (&cookie, &csrf), &note);
        for session in &mut live {
            session.exchange(Default::default(), &mut rng, &note);
        }
        for (index, secure, held) in attempts {
            let note = format!("{note} to {index} wss {secure} held {}", held.is_some());
            let mut viewer = held.unwrap_or_else(|| Peer::open(ports, VIEWER, secure));
            let was_refused = &mut refused[index][usize::from(secure)];
            if allowed[index] {
                let early = 1 + rng.below(700);
                live.push(mode1(viewer, &targets[index], early, &mut rng, &note));
                crate::fv::hit(if *was_refused { "237 237/B1" } else { "237" });
                *was_refused = false;
            } else {
                let (listener, name) = &targets[index];
                viewer.send(&first_message(name, &[]));
                assert_refused(viewer, listener, 4003, "target_not_allowed", &note);
                refusals[index] += 1;
                wait_for_count(&log, refusals[index], |line| refuses(line, name));
                assert_untouched(listener, &note);
                crate::fv::hit("237");
                *was_refused = true;
            }
        }
    }
    assert_eq!(logged(&log, |line| event_is(line, "session_closed")), 0);
    for (index, session) in live.into_iter().enumerate() {
        session.finish(index / 2 % 2, &format!("session {index} at the end"));
    }
    for ((listener, name), refusals) in targets.iter().zip(refusals) {
        let count = logged(&log, |line| refuses(line, name));
        assert_eq!(count, refusals, "{name}");
        assert_untouched(listener, name);
    }
}

/// Whether a log line refuses the target `name` by policy.
fn refuses(line: &str, name: &str) -> bool {
    reason_is(line, "connection_rejected", "target_not_allowed")
        && serde_json::from_str::<serde_json::Value>(line).is_ok_and(|event| {
            let host = event["target_host"].as_str().unwrap_or_default();
            format!("{host}:{}", event["target_port"]) == name
        })
}

/// What takes relay places before the viewer under test arrives.
enum Holder {
    /// Mode I: a viewer and a target, two places.
    Session(Session),
    /// An unfinished initial exchange, one place.
    Idle(Peer),
}

#[test]
fn fv_exchange_full_relay_limit_opens_no_target_socket() {
    // Above every limit that a case uses, so that each publication is a change.
    const OPEN: u64 = 9;
    let _lock = lock_ports();
    let mut rng = Rng(SEED ^ 200);
    let target = target();
    let mut relay = Relay::start(
        "fv-target-place",
        authenticated_setup,
        &serde_json::json!([target.1]),
        &[(LIMIT_KEY, &OPEN.to_string()), ("limits.waiting", "1")],
    );
    let ports = relay.ports;
    let log = log_of(&relay.config);
    let (cookie, csrf, _) = login(ports.management);
    let auth = (cookie.as_str(), csrf.as_str());
    let wait_used = |places: u64| {
        poll_query(ports.management, &cookie, "/api/v1/summary", |view| {
            view["usage"]["relay_connections"]["current"] == places
        });
    };
    let at_limit = |line: &str| {
        reason_is(line, "connection_rejected", "relay_connection_limit")
            && field(line, "stage") == Some("target_connect")
    };
    let mut refusals = 0;
    for case in 0..if crate::fv::extended() { 32 } else { 8 } {
        let secure = case & 1 != 0;
        // The place comes back by a higher L or by the end of a holder.
        let raised = case & 2 != 0;
        // The viewer arrives under a higher L, which falls before its request.
        let lowered = case & 4 != 0;
        let limit = 3 + rng.below(4) as u64;
        let note = format!("case {case} L {limit} wss {secure} raised {raised} lowered {lowered}");
        wait_used(0);
        let first = limit + u64::from(lowered);
        relay.publish(Route::Api, LIMIT_KEY, &first.into(), auth, &note);

        // Everything but the last place.
        let mut holders = Vec::new();
        let mut free = limit - 1;
        while free > 0 {
            if free >= 2 && rng.below(3) != 0 {
                let viewer = Peer::open(ports, VIEWER, rng.below(2) == 0);
                let early = rng.below(300);
                let session = mode1(viewer, &target, early, &mut rng, &note);
                holders.push(Holder::Session(session));
                free -= 2;
            } else {
                holders.push(Holder::Idle(Peer::open(ports, rng.below(2), false)));
                free -= 1;
            }
        }
        wait_used(limit - 1);

        for attempt in 0..1 + rng.below(2) {
            let note = format!("{note} attempt {attempt}");
            let mut viewer = Peer::open(ports, VIEWER, secure);
            wait_used(limit);
            if lowered && attempt == 0 {
                relay.publish(Route::Api, LIMIT_KEY, &limit.into(), auth, &note);
            }
            viewer.send(&first_message(&target.1, &[]));
            assert_refused(viewer, &target.0, 4011, "relay_connection_limit", &note);
            refusals += 1;
            wait_for_count(&log, refusals, at_limit);
            let text = std::fs::read_to_string(&log).unwrap_or_else(|error| panic!("log: {error}"));
            let line = text.lines().rfind(|line| at_limit(line)).unwrap_or("{}");
            let event: serde_json::Value =
                serde_json::from_str(line).unwrap_or_else(|error| panic!("event: {error}"));
            assert_eq!(event["limit"], limit, "{note}");
            assert_untouched(&target.0, &note);
            // The refused viewer gave its own place back, and only that one.
            wait_used(limit - 1);
            for holder in &mut holders {
                if let Holder::Session(session) = holder {
                    session.exchange(Default::default(), &mut rng, &note);
                }
            }
        }

        let mut used = limit - 1;
        if raised {
            relay.publish(Route::Api, LIMIT_KEY, &(limit + 1).into(), auth, &note);
        } else {
            used -= match holders.swap_remove(rng.below(holders.len())) {
                Holder::Session(session) => {
                    session.finish(rng.below(2), &note);
                    2
                }
                Holder::Idle(peer) => {
                    drop(peer);
                    1
                }
            };
            wait_used(used);
        }
        // The listen queue is first in, first out. A socket opened by a refused
        // attempt, however late it arrived, would be accepted here instead of
        // the one that carries the bytes of this viewer.
        let viewer = Peer::open(ports, VIEWER, secure);
        let early = 1 + rng.below(700);
        let session = mode1(viewer, &target, early, &mut rng, &note);
        wait_used(used + 2);
        assert_untouched(&target.0, &note);
        crate::fv::hit("200 200/B1");

        holders.push(Holder::Session(session));
        for holder in holders {
            if let Holder::Session(session) = holder {
                session.finish(rng.below(2), &note);
            }
        }
        wait_used(0);
        relay.publish(Route::Api, LIMIT_KEY, &OPEN.into(), auth, &note);
    }
    assert_eq!(logged(&log, at_limit), refusals);
}

/// Initial exchanges in progress for two relay IDs, each with a viewer and a
/// server, one of them over TCP and the other over WSS.
struct Exchanges {
    sessions: [Session; 2],
    /// What each peer has not sent of its request.
    rest: [[Vec<u8>; 2]; 2],
}

impl Exchanges {
    /// Opens the TCP server last. Every other exchange has started H when this
    /// returns. `held` is a connection to the WSS listener, not yet upgraded.
    fn begin(ports: Ports, held: TcpStream, number: usize, rng: &mut Rng) -> Self {
        let mut sessions = [
            Session([
                Peer::open(ports, VIEWER, false),
                Peer::open(ports, SERVER, true),
            ]),
            Session([
                Peer::upgrade(undelayed(held), VIEWER),
                Peer::open(ports, SERVER, false),
            ]),
        ];
        let mut rest: [[Vec<u8>; 2]; 2] = Default::default();
        for (index, session) in sessions.iter_mut().enumerate() {
            let name = format!("ID:{}", 2390 + 2 * number + index);
            for (side, peer) in session.0.iter_mut().enumerate() {
                let mut request = first_message(&name, &[]);
                rest[index][side] = request.split_off(1 + rng.below(HANDSHAKE_REQUEST_LEN - 1));
                peer.send(&request);
                // A viewer has its greeting. A WSS server has no such sign that
                // its exchange runs, but only the exchange answers a Ping.
                if let (SERVER, Peer::Wss(socket)) = (side, peer) {
                    let mut pong = [0; 2];
                    socket
                        .wire
                        .write_all(&[0x89, 0x80, 0, 0, 0, 0])
                        .and_then(|()| socket.wire.flush())
                        .and_then(|()| socket.wire.read_exact(&mut pong))
                        .unwrap_or_else(|error| panic!("ping: {error}"));
                    assert_eq!(pong, [0x8a, 0], "pong");
                }
            }
        }
        Self { sessions, rest }
    }

    /// Sends the rest of each request. The peers must still match and relay.
    fn complete(self, rng: &mut Rng, note: &str) {
        for (mut session, rest) in self.sessions.into_iter().zip(self.rest) {
            for (peer, rest) in session.0.iter_mut().zip(&rest) {
                peer.send(rest);
            }
            session.exchange(Default::default(), rng, note);
            session.finish(rng.below(2), note);
        }
    }

    fn assert_timed_out(self, note: &str) {
        for mut peer in self.sessions.into_iter().flat_map(|session| session.0) {
            peer.assert_ended(4009, "handshake_timeout", note);
        }
    }
}

/// `elapsed_ms` of every initial exchange that H has ended.
fn handshake_timeouts(log: &Path) -> Vec<u64> {
    std::fs::read_to_string(log)
        .unwrap_or_else(|error| panic!("log: {error}"))
        .split_inclusive('\n')
        .filter(|line| line.ends_with('\n'))
        .filter(|line| reason_is(line, "connection_aborted", "handshake_timeout"))
        .map(|line| {
            serde_json::from_str::<serde_json::Value>(line)
                .ok()
                .and_then(|event| event["elapsed_ms"].as_u64())
                .unwrap_or_else(|| panic!("elapsed: {line}"))
        })
        .collect()
}

/// H alternates between a value that never ends here and a short one. An
/// exchange that started under the long value must outlive one that started
/// later under the short value, so the verdict needs no silent wait.
#[test]
fn fv_exchange_saved_handshake_deadline_applies_to_new_exchanges_only() {
    const LONG: u64 = 120;
    /// Connections of one `Exchanges`.
    const PEERS: usize = 4;
    let _lock = lock_ports();
    let mut rng = Rng(SEED ^ 239);
    let mut relay = Relay::start(
        "fv-handshake-deadline",
        authenticated_setup,
        &serde_json::json!(["127.0.0.1:1"]),
        &[(H_KEY, "60"), ("timeouts.close_secs", "1")],
    );
    let ports = relay.ports;
    let log = log_of(&relay.config);
    let (cookie, csrf, _) = login(ports.management);
    let auth = (cookie.as_str(), csrf.as_str());
    let wss = || connect_from([127, 0, 0, 1], ports.wss);
    let server_accepted = |line: &str| {
        event_is(line, "connection_accepted") && field(line, "listener") == Some("tcp_server")
    };
    let mut number = 0;
    let mut begin = |held: TcpStream, rng: &mut Rng| {
        // The H of a TCP connection is fixed before its accept is logged.
        let count = logged(&log, server_accepted) + 1;
        number += 1;
        let begun = Exchanges::begin(ports, held, number, rng);
        wait_for_count(&log, count, server_accepted);
        begun
    };
    // Accepts are logged in order, so a finished session leaves no readiness
    // probe that could be counted as a later connection.
    begin(wss(), &mut rng).complete(&mut rng, "before any change");

    // The short value must outlast one publication through the second route.
    let mut chains = vec![
        ([Route::File, Route::Api, Route::Api], 3),
        ([Route::Api, Route::File, Route::File], 7),
    ];
    for _ in 0..if crate::fv::extended() { 4 } else { 0 } {
        let routes = [(); 3].map(|()| [Route::File, Route::Api][rng.below(2)]);
        chains.push((routes, 7 + rng.below(3) as u64));
    }
    let mut ended = 0;
    for (routes, short) in chains {
        let note = format!("routes {routes:?} short {short}");
        relay.publish(Route::Api, H_KEY, &LONG.into(), auth, &note);
        let before_lowering = begin(wss(), &mut rng);
        // Each held connection is open before a change and upgraded after it:
        // over WSS, H starts with the exchange and not with the connection.
        let held = wss();
        relay.publish(routes[0], H_KEY, &short.into(), auth, &note);
        let before_raising = begin(held, &mut rng);
        let held = wss();
        relay.publish(routes[1], H_KEY, &LONG.into(), auth, &note);
        let early = handshake_timeouts(&log).split_off(ended);
        assert!(
            early.iter().all(|elapsed| *elapsed >= short * 1000),
            "{note}: ended at {early:?} ms"
        );
        if !early.is_empty() {
            panic!("{note}: setup: H ended before the higher value was in effect");
        }
        let before_lowering_again = begin(held, &mut rng);
        let held = wss();
        relay.publish(routes[2], H_KEY, &short.into(), auth, &note);
        let last = begin(held, &mut rng);

        let expected = ended + 2 * PEERS;
        let deadline = Instant::now() + Duration::from_secs(short) + EXIT_LIMIT;
        let mut timeouts = handshake_timeouts(&log);
        while timeouts.len() < expected {
            assert!(
                Instant::now() < deadline,
                "{note}: only {} of {} exchanges ended",
                timeouts.len() - ended,
                2 * PEERS
            );
            std::thread::sleep(Duration::from_millis(20));
            timeouts = handshake_timeouts(&log);
        }
        assert_eq!(timeouts.len(), expected, "{note}");
        assert!(
            timeouts[ended..]
                .iter()
                .all(|elapsed| (short * 1000..LONG * 1000).contains(elapsed)),
            "{note}: ended at {:?} ms",
            &timeouts[ended..]
        );
        ended = expected;
        before_raising.assert_timed_out(&note);
        last.assert_timed_out(&note);
        // Both started before `last`. Had either taken the short value, from
        // its own start or from the publication, it would have ended first.
        before_lowering.complete(&mut rng, &note);
        before_lowering_again.complete(&mut rng, &note);
        for _ in 0..4 * PEERS {
            crate::fv::hit("239");
        }
    }
    assert_eq!(handshake_timeouts(&log).len(), ended);
}

#[test]
fn fv_exchange_real_sockets_deliver_trailing_bytes_once() {
    let _lock = lock_ports();
    let mut rng = Rng(SEED ^ 6);
    let target = target();
    let relay = Relay::start("fv-trailing", setup, &serde_json::json!([target.1]), &[]);
    let ports = relay.ports;
    let log = log_of(&relay.config);
    // One byte, both sides of a 1024-byte first read, and more than B and one
    // TLS record hold.
    let mut sizes = vec![1, 774, 775, 17_000];
    for _ in 0..if crate::fv::extended() { 8 } else { 0 } {
        sizes.push(1 + rng.below(30_000));
    }
    let mut waits = 0;
    for (index, &size) in sizes.iter().enumerate() {
        for secure in [false, true] {
            let note = format!("mode1 wss {secure} early {size}");
            let viewer = Peer::open(ports, VIEWER, secure);
            let session = mode1(viewer, &target, size, &mut rng, &note);
            session.finish((index + usize::from(secure)) % 2, &note);
            crate::fv::hit(if secure { "006 006/B1" } else { "006" });
        }
        let reply = sizes[(index + 1) % sizes.len()];
        for case in 0..8 {
            let secure = [case & 1 != 0, case & 2 != 0];
            let order = if case & 4 != 0 {
                [SERVER, VIEWER]
            } else {
                [VIEWER, SERVER]
            };
            let note = format!("mode2 wss {secure:?} order {order:?} early {size} {reply}");
            waits += 1;
            let name = format!("ID:{}", 6000 + waits);
            let early = [rng.bytes(size), rng.bytes(reply)];
            let peers = [VIEWER, SERVER].map(|side| Peer::open(ports, side, secure[side]));
            let mut session = Session(peers);
            session.0[order[0]].send(&first_message(&name, &early[order[0]]));
            wait_for_count(&log, waits, |line| event_is(line, "waiting_registered"));
            session.0[order[1]].send(&first_message(&name, &early[order[1]]));
            session.exchange(early, &mut rng, &note);
            session.finish((index + case) % 2, &note);
            crate::fv::hit(if secure == [false; 2] {
                "006"
            } else {
                "006 006/B1"
            });
        }
    }
}
