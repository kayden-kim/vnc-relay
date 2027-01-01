// attach: crates/testkit/src/dashboard_proxy.rs
//! FV-409..411. The real proxy sits between loopback clients and a fixture
//! upstream; `response_bytes` also reads generated and truncated messages.

use super::*;
use std::collections::HashMap;
use std::net::{Shutdown, TcpListener};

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
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Origin {
    /// `X-Case` of every request that reached the upstream.
    seen: Mutex<Vec<String>>,
    raw: Mutex<HashMap<String, Vec<u8>>>,
    stop: AtomicBool,
}

struct Upstream {
    port: u16,
    origin: Arc<Origin>,
    task: Option<JoinHandle<()>>,
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim())
}

fn plain_reply(case: &str) -> Vec<u8> {
    let body = format!("up:{case}");
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

impl Upstream {
    fn start() -> Self {
        let listener = live::must(TcpListener::bind("127.0.0.1:0"));
        let port = live::must(listener.local_addr()).port();
        live::must(listener.set_nonblocking(true));
        let origin = Arc::new(Origin::default());
        let serving = Arc::clone(&origin);
        let task = thread::spawn(move || {
            while !serving.stop.load(Ordering::Acquire) {
                let Ok((mut stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let origin = Arc::clone(&serving);
                thread::spawn(move || {
                    live::must(stream.set_nonblocking(false));
                    live::must(stream.set_read_timeout(Some(LIMIT)));
                    let Ok(bytes) = request_bytes(&mut stream) else {
                        return;
                    };
                    let head = String::from_utf8_lossy(&bytes);
                    let case = header(&head, "x-case").unwrap_or("").to_owned();
                    lock(&origin.seen).push(case.clone());
                    if let Some(ms) = header(&head, "x-delay-ms") {
                        thread::sleep(Duration::from_millis(live::must(ms.parse())));
                    }
                    let raw = lock(&origin.raw).get(&case).cloned();
                    let _ = stream.write_all(&raw.unwrap_or_else(|| plain_reply(&case)));
                });
            }
        });
        Self {
            port,
            origin,
            task: Some(task),
        }
    }

    fn saw(&self, case: &str) -> usize {
        lock(&self.origin.seen)
            .iter()
            .filter(|seen| *seen == case)
            .count()
    }
}

impl Drop for Upstream {
    fn drop(&mut self) {
        self.origin.stop.store(true, Ordering::Release);
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

fn send(port: u16, method: &str, path: &str, case: &str, extra: &str) -> TcpStream {
    let mut stream = live::connect(port);
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nX-Case: {case}\r\n{extra}Content-Length: 0\r\n\r\n"
    );
    live::must(stream.write_all(request.as_bytes()));
    stream
}

/// Everything until the proxy closes the connection.
fn drain(stream: &mut TcpStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => return bytes,
            Ok(count) => bytes.extend_from_slice(&buffer[..count]),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
                ) =>
            {
                return bytes;
            }
            Err(error) => panic!("client read: {error}"),
        }
    }
}

fn record(proxy: &Proxy, case: &str) -> Option<Traffic> {
    proxy
        .traffic()
        .into_iter()
        .find(|item| header(&item.headers, "x-case") == Some(case))
}

fn until(label: &str, mut ready: impl FnMut() -> bool) {
    live::wait_for(label, Duration::from_secs(5), &mut ready);
}

const DELAY: Duration = Duration::from_millis(40);
const REPLAY_HEAD: &str = "HTTP/1.1 418 Replayed\r\nX-Replay: yes";

fn fault(rng: &mut Rng, released: &Arc<AtomicBool>) -> Fault {
    match rng.below(8) {
        0 => Fault::Close,
        1 => Fault::Error500("fv_code"),
        2 => Fault::Response(409, "{\"fv\":409}"),
        3 => Fault::ReplayResponse(418, REPLAY_HEAD.to_owned(), "replayed".to_owned()),
        4 => Fault::DropResponse,
        5 => Fault::Delay(DELAY),
        6 => Fault::DelayBefore(DELAY),
        _ => Fault::Hold(Arc::clone(released)),
    }
}

#[test]
fn fv_testkit_proxy_applies_injection_rules() {
    const KEYS: [(&str, &str); 3] = [("GET", "/a"), ("GET", "/b"), ("POST", "/a")];
    let rounds = if crate::fv::extended() { 150 } else { 30 };
    let upstream = Upstream::start();
    let mut rng = Rng(0x0409);
    let mut serial = 0;
    for _ in 0..rounds {
        let proxy = Proxy::start(upstream.port);
        // Independent rule table: the latest registration of a key wins.
        let mut rules: [Option<(Fault, bool)>; 3] = [None, None, None];
        for _ in 0..4 {
            if rng.below(8) == 0 {
                proxy.clear();
                rules = [None, None, None];
            }
            for _ in 0..rng.below(3) {
                let key = rng.below(KEYS.len());
                let chosen = fault(&mut rng, &Arc::new(AtomicBool::new(false)));
                let once = rng.below(2) == 0;
                if once {
                    proxy.once(KEYS[key].0, KEYS[key].1, chosen.clone());
                } else {
                    proxy.set(KEYS[key].0, KEYS[key].1, chosen.clone());
                }
                rules[key] = Some((chosen, once));
            }
            let key = rng.below(KEYS.len());
            let count = 1 + rng.below(4);
            let rule = rules[key].clone();
            if let Some((Fault::Hold(released), _)) = &rule {
                released.store(false, Ordering::Release);
            }
            let expected_injected = match &rule {
                None => 0,
                Some((_, true)) => 1,
                Some((_, false)) => count,
            };
            let sent = Instant::now();
            let mut clients: Vec<_> = (0..count)
                .map(|_| {
                    serial += 1;
                    let case = format!("c{serial}");
                    let client = send(proxy.port, KEYS[key].0, KEYS[key].1, &case, "");
                    (case, client)
                })
                .collect();
            let held = if matches!(&rule, Some((Fault::Hold(_), _))) {
                expected_injected
            } else {
                0
            };
            if let Some((Fault::Hold(released), _)) = &rule {
                until("held and finished requests", || {
                    let records: Vec<_> = clients
                        .iter()
                        .filter_map(|(case, _)| record(&proxy, case))
                        .collect();
                    records.len() == count
                        && records
                            .iter()
                            .filter(|item| item.stage == "response_held")
                            .count()
                            == held
                        && records
                            .iter()
                            .filter(|item| item.completed.is_some())
                            .count()
                            == count - held
                });
                thread::sleep(Duration::from_millis(60));
                for (case, client) in &clients {
                    if record(&proxy, case).is_some_and(|item| item.injected) {
                        live::must(client.set_nonblocking(true));
                        let early = client.peek(&mut [0]);
                        assert!(
                            matches!(&early, Err(e) if e.kind() == io::ErrorKind::WouldBlock),
                            "held response was written before release: {early:?}"
                        );
                        live::must(client.set_nonblocking(false));
                        assert_eq!(upstream.saw(case), 1, "held request is forwarded");
                    }
                }
                released.store(true, Ordering::Release);
            }
            let replies: Vec<_> = clients
                .iter_mut()
                .map(|(_, client)| (drain(client), sent.elapsed()))
                .collect();
            until("exchange records", || {
                clients.iter().all(|(case, _)| {
                    record(&proxy, case).is_some_and(|item| item.completed.is_some())
                })
            });
            let mut injected = 0;
            for ((case, _), (reply, elapsed)) in clients.iter().zip(replies) {
                let item = record(&proxy, case).unwrap_or_else(|| panic!("record lost"));
                let applied = rule.as_ref().filter(|_| item.injected);
                injected += usize::from(item.injected);
                let forwarded = match applied.map(|(fault, _)| fault) {
                    None => {
                        assert_eq!(reply, plain_reply(case), "plain request altered");
                        true
                    }
                    Some(Fault::Close) => {
                        assert!(reply.is_empty());
                        false
                    }
                    Some(Fault::Error500(code)) => {
                        let reply = String::from_utf8_lossy(&reply);
                        assert!(reply.starts_with("HTTP/1.1 500 ") && reply.contains(code));
                        assert!(reply.contains("X-Test-Proxy-Fault: injected"));
                        false
                    }
                    Some(Fault::Response(status, body)) => {
                        let reply = String::from_utf8_lossy(&reply);
                        assert!(reply.starts_with(&format!("HTTP/1.1 {status} ")));
                        assert!(reply.ends_with(body));
                        assert!(reply.contains("X-Test-Proxy-Fault: injected"));
                        false
                    }
                    Some(Fault::ReplayResponse(_, head, body)) => {
                        assert_eq!(reply, format!("{head}\r\n\r\n{body}").into_bytes());
                        false
                    }
                    Some(Fault::DropResponse) => {
                        assert!(reply.is_empty(), "dropped response arrived");
                        true
                    }
                    Some(Fault::Delay(delay) | Fault::DelayBefore(delay)) => {
                        assert_eq!(reply, plain_reply(case));
                        assert!(elapsed >= *delay, "delay skipped: {elapsed:?}");
                        true
                    }
                    Some(Fault::Hold(_)) => {
                        assert_eq!(reply, plain_reply(case), "released response");
                        true
                    }
                };
                assert_eq!(
                    upstream.saw(case),
                    usize::from(forwarded),
                    "forwarding {case}"
                );
                assert_eq!(item.forwarded, forwarded);
                crate::fv::hit("409");
            }
            assert_eq!(injected, expected_injected, "rule use count for {count}");
            if rules[key].as_ref().is_some_and(|(_, once)| *once) {
                rules[key] = None;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Idle,
    Partial,
    Held,
    Delay,
    DelayBefore,
    SlowUpstream,
    Done,
}

#[test]
fn fv_testkit_proxy_shutdown_joins_every_worker() {
    const STAGES: [Stage; 7] = [
        Stage::Idle,
        Stage::Partial,
        Stage::Held,
        Stage::Delay,
        Stage::DelayBefore,
        Stage::SlowUpstream,
        Stage::Done,
    ];
    let rounds = if crate::fv::extended() { 100 } else { 28 };
    let upstream = Upstream::start();
    let mut rng = Rng(0x0410);
    for round in 0..rounds {
        let mut proxy = Proxy::start(upstream.port);
        let shared = Arc::clone(&proxy.shared);
        let count = 1 + rng.below(5);
        let hold = Arc::new(AtomicBool::new(false));
        let mut open = Vec::new();
        let mut closing = Vec::new();
        let mut minimum = Vec::new();
        for index in 0..count {
            let stage = if index == 0 {
                STAGES[round % STAGES.len()]
            } else {
                STAGES[rng.below(STAGES.len())]
            };
            let case = format!("s{round}-{index}");
            let path = format!("/{case}");
            let wait = Duration::from_millis(40 + rng.next() % 120);
            match stage {
                Stage::Idle | Stage::Partial => {
                    let mut client = live::connect(proxy.port);
                    if stage == Stage::Partial {
                        live::must(client.write_all(b"GET /partial HTTP/1.1\r\nHost:"));
                    }
                    closing.push((client, wait));
                }
                Stage::Held => {
                    proxy.once("GET", &path, Fault::Hold(Arc::clone(&hold)));
                    open.push(send(proxy.port, "GET", &path, &case, ""));
                    until("held request", || {
                        record(&proxy, &case).is_some_and(|item| item.stage == "response_held")
                    });
                }
                Stage::Delay => {
                    proxy.once("GET", &path, Fault::Delay(Duration::from_secs(15)));
                    open.push(send(proxy.port, "GET", &path, &case, ""));
                    until("delayed response", || {
                        record(&proxy, &case)
                            .is_some_and(|item| item.upstream_response_at.is_some())
                    });
                }
                Stage::DelayBefore => {
                    proxy.once("GET", &path, Fault::DelayBefore(Duration::from_secs(15)));
                    open.push(send(proxy.port, "GET", &path, &case, ""));
                    until("delayed request", || record(&proxy, &case).is_some());
                }
                Stage::SlowUpstream => {
                    let extra = format!("X-Delay-Ms: {}\r\n", 300 + wait.as_millis());
                    let sent = Instant::now();
                    open.push(send(proxy.port, "GET", &path, &case, &extra));
                    until("upstream wait", || upstream.saw(&case) == 1);
                    minimum.push(sent + Duration::from_millis(300) + wait);
                }
                Stage::Done => {
                    let mut client = send(proxy.port, "GET", &path, &case, "");
                    assert_eq!(drain(&mut client), plain_reply(&case));
                }
            }
        }
        until("accepted workers", || proxy.accepted_count() == count);
        let closers: Vec<_> = closing
            .into_iter()
            .map(|(client, wait)| {
                thread::spawn(move || {
                    thread::sleep(wait);
                    let at = Instant::now();
                    drop(client);
                    at
                })
            })
            .collect();
        let started = Instant::now();
        if round % 2 == 0 {
            proxy.shutdown();
        } else {
            drop(proxy);
        }
        let returned = Instant::now();
        // Acceptor and workers each own a clone until their thread ends.
        assert_eq!(
            Arc::strong_count(&shared),
            if round % 2 == 0 { 2 } else { 1 },
            "a proxy thread outlived shutdown in round {round}"
        );
        for closer in closers {
            let closed = live::must(closer.join());
            assert!(
                returned >= closed,
                "shutdown returned before an open request ended"
            );
        }
        for until in minimum {
            assert!(
                returned >= until,
                "shutdown left an upstream exchange running"
            );
        }
        assert!(
            returned - started < Duration::from_secs(10),
            "shutdown waited for an injected delay"
        );
        assert!(
            lock(&shared.traffic)
                .iter()
                .all(|item| item.completed.is_some()),
            "an exchange has no completion"
        );
        crate::fv::hit("410");
    }
}

struct Sample {
    head: usize,
    full: Vec<u8>,
    head_request: bool,
    close_delimited: bool,
}

fn payload(rng: &mut Rng, length: usize) -> Vec<u8> {
    (0..length).map(|_| b"ab0;\r\n\r\n"[rng.below(8)]).collect()
}

fn sample(rng: &mut Rng, status: u16, framing: usize, head_request: bool) -> Sample {
    let bodyless = head_request || matches!(status, 101 | 204 | 304);
    let mut full = format!("HTTP/1.1 {status} Reason\r\n").into_bytes();
    if rng.below(2) == 0 {
        full.extend_from_slice(b"X-Other: 1\r\n");
    }
    let mut body = Vec::new();
    match framing {
        0 => {
            let length = rng.below(24);
            body = payload(rng, length);
            let name = ["Content-Length", "content-length", "CONTENT-LENGTH"][rng.below(3)];
            full.extend_from_slice(format!("{name}: {length}\r\n").as_bytes());
        }
        1 => {
            let coding = ["chunked", "Chunked", "gzip, chunked"][rng.below(3)];
            full.extend_from_slice(format!("Transfer-Encoding: {coding}\r\n").as_bytes());
            for _ in 0..rng.below(4) {
                let size = 1 + rng.below(18);
                let extension = ["", ";a=1"][rng.below(2)];
                let digits = if rng.below(2) == 0 {
                    format!("{size:x}")
                } else {
                    format!("{size:X}")
                };
                body.extend_from_slice(format!("{digits}{extension}\r\n").as_bytes());
                body.extend(payload(rng, size));
                body.extend_from_slice(b"\r\n");
            }
            body.extend_from_slice(["0\r\n", "0;end\r\n"][rng.below(2)].as_bytes());
            for _ in 0..rng.below(3) {
                body.extend_from_slice(b"X-Trailer: t\r\n");
            }
            body.extend_from_slice(b"\r\n");
        }
        _ => {
            let length = rng.below(24);
            body = payload(rng, length);
        }
    }
    full.extend_from_slice(b"\r\n");
    let head = full.len();
    if !bodyless {
        full.extend(body);
    }
    Sample {
        head,
        full,
        head_request,
        close_delimited: framing == 2 && !bodyless,
    }
}

/// RFC 9112 6.3: chunked coding overrides Content-Length, so a prefix that
/// stops before the last chunk is not a complete message.
#[test]
fn fv_testkit_proxy_frames_chunked_before_length() {
    let wire = Wire(live::must(TcpListener::bind("127.0.0.1:0")));
    for length in [0_usize, 1, 3] {
        let full = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: {length}\r\n\r\n5\r\nhello\r\n0\r\n\r\n"
        );
        // Rejecting the ambiguous message is as good as delivering all of it.
        if let Ok(got) = wire.read(full.as_bytes(), true, false, false) {
            assert_eq!(
                String::from_utf8_lossy(&got),
                full,
                "partial response reported as success"
            );
        }
        crate::fv::hit("411");
    }
}

/// An interim 1xx reply is not the response of the exchange.
#[test]
fn fv_testkit_proxy_does_not_finish_at_an_interim_reply() {
    let wire = Wire(live::must(TcpListener::bind("127.0.0.1:0")));
    for body in ["", "ok", "created"] {
        let full = format!(
            "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        if let Ok(got) = wire.read(full.as_bytes(), true, false, false) {
            assert!(
                String::from_utf8_lossy(&got).ends_with(&format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )),
                "final response missing from a success: {:?}",
                String::from_utf8_lossy(&got)
            );
        }
        crate::fv::hit("411");
    }
}

struct Wire(TcpListener);

impl Wire {
    fn read(
        &self,
        bytes: &[u8],
        close: bool,
        fragments: bool,
        head_request: bool,
    ) -> io::Result<Vec<u8>> {
        let mut reader = live::connect(live::must(self.0.local_addr()).port());
        live::must(reader.set_read_timeout(Some(Duration::from_secs(5))));
        let (mut writer, _) = live::must(self.0.accept());
        live::must(writer.set_nodelay(true));
        thread::scope(|scope| {
            let write = move || {
                if fragments {
                    for part in bytes.chunks(bytes.len() / 5 + 1) {
                        let _ = writer.write_all(part);
                        thread::sleep(Duration::from_millis(1));
                    }
                } else {
                    let _ = writer.write_all(bytes);
                }
                if close {
                    let _ = writer.shutdown(Shutdown::Write);
                }
                writer
            };
            let writing = scope.spawn(write);
            let result = response_bytes(&mut reader, head_request);
            drop(live::must(writing.join()));
            result
        })
    }
}

#[test]
fn fv_testkit_proxy_accepts_only_complete_responses() {
    let extended = crate::fv::extended();
    let wire = Wire(live::must(TcpListener::bind("127.0.0.1:0")));
    let mut rng = Rng(0x0411);
    let mut case = 0_usize;
    for round in 0..if extended { 6 } else { 2 } {
        for status in [200_u16, 404, 500, 204, 304, 101] {
            for framing in 0..3 {
                let head_request = rng.below(4) == 0 || (round == 1 && status == 200);
                let sample = sample(&mut rng, status, framing, head_request);
                let (head, size) = (sample.head, sample.full.len());
                let mut cuts = vec![0, 1, head - 2, head - 1, head, size - 1, size];
                cuts.push((head + 1).min(size));
                cuts.push(size.saturating_sub(2));
                if extended {
                    cuts = (0..=size).collect();
                } else {
                    cuts.extend((0..6).map(|_| rng.below(size + 1)));
                    cuts.sort_unstable();
                    cuts.dedup();
                }
                for cut in cuts {
                    case += 1;
                    let got = wire.read(
                        &sample.full[..cut],
                        true,
                        case % 9 == 0,
                        sample.head_request,
                    );
                    let complete = cut >= head && (sample.close_delimited || cut == size);
                    match got {
                        Ok(bytes) => {
                            assert!(
                                complete,
                                "truncated at {cut}/{size} accepted: {:?}",
                                String::from_utf8_lossy(&sample.full)
                            );
                            assert_eq!(bytes, sample.full[..cut]);
                        }
                        Err(error) => assert!(
                            !complete,
                            "complete at {cut}/{size} rejected: {error}: {:?}",
                            String::from_utf8_lossy(&sample.full)
                        ),
                    }
                    crate::fv::hit("411");
                }
                if !sample.close_delimited {
                    // A later FIN is not required and later bytes are not part of it.
                    let mut longer = sample.full.clone();
                    longer.extend_from_slice(b"HTTP/1.1 200 OK\r\n\r\ntrailing");
                    for (bytes, close) in [(&sample.full, false), (&longer, true)] {
                        case += 1;
                        let got = wire.read(bytes, close, case % 9 == 0, sample.head_request);
                        assert_eq!(live::must(got), sample.full);
                        crate::fv::hit("411");
                    }
                }
            }
        }
    }
    for bad in [
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nab\r\n0\r\n\r\n",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nabXY0\r\n\r\n",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffff\r\nab",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nfffffffffffffffffff\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: 9000000\r\n\r\nab",
    ] {
        assert!(
            wire.read(bad.as_bytes(), true, false, false).is_err(),
            "malformed response accepted: {bad:?}"
        );
        crate::fv::hit("411");
    }

    // Through the proxy: the client gets the whole upstream message or nothing.
    let upstream = Upstream::start();
    let proxy = Proxy::start(upstream.port);
    for round in 0..if extended { 60 } else { 18 } {
        let method = if round % 6 == 5 { "HEAD" } else { "GET" };
        let status = [200_u16, 500, 204][rng.below(3)];
        let sample = sample(&mut rng, status, round % 2, method == "HEAD");
        let size = sample.full.len();
        for cut in [size - 1, size, rng.below(size)] {
            case += 1;
            let id = format!("e{case}");
            lock(&upstream.origin.raw).insert(id.clone(), sample.full[..cut].to_vec());
            let mut client = send(proxy.port, method, "/e2e", &id, "");
            let got = drain(&mut client);
            if cut == size {
                assert_eq!(got, sample.full, "complete response altered");
            } else {
                assert!(
                    got.is_empty(),
                    "truncated response was delivered: {cut}/{size}"
                );
                until("error record", || {
                    record(&proxy, &id).is_some_and(|item| item.error.is_some())
                });
            }
            crate::fv::hit("411");
        }
    }
}
