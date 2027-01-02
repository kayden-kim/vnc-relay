// attach: crates/adapters/src/request_deadline.rs
//! FV-079..081 and 207..209 on a paused clock. The generator knows where the
//! request head ends and when each transfer happens, so it knows the single
//! instant at which the connection must time out.
use super::*;

use crate::admission::AdmittingListener;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::{TcpListener, TcpStream};
use vnc_relay_application::events::Event;
use vnc_relay_application::ports::EventSink;
use vnc_relay_application::reload::ConfigCandidate;
use vnc_relay_application::reload::snapshot::{Cell, ReloadSnapshot};
use vnc_relay_application::settings::Settings;
use vnc_relay_domain::budget::ConnectionBudget;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

struct Link {
    io: Deadlined<DuplexStream>,
    peer: DuplexStream,
}

impl Link {
    fn new(limit: Duration, accepted: Instant) -> Self {
        let (near, peer) = tokio::io::duplex(1 << 16);
        Self {
            io: Deadlined::at(near, limit, accepted),
            peer,
        }
    }

    /// The client sends and the server reads; `false` means timed out.
    async fn receive(&mut self, bytes: &[u8]) -> bool {
        self.peer.write_all(bytes).await.unwrap();
        let mut got = vec![0; bytes.len()];
        match self.io.read_exact(&mut got).await {
            Ok(_) => {
                assert_eq!(got, bytes);
                true
            }
            Err(error) => {
                assert_eq!(error.kind(), io::ErrorKind::TimedOut);
                false
            }
        }
    }

    /// The server sends and the client reads; `false` means timed out.
    async fn send(&mut self, bytes: &[u8]) -> bool {
        match self.io.write_all(bytes).await {
            Ok(()) => {
                let mut got = vec![0; bytes.len()];
                self.peer.read_exact(&mut got).await.unwrap();
                assert_eq!(got, bytes);
                true
            }
            Err(error) => {
                assert_eq!(error.kind(), io::ErrorKind::TimedOut);
                false
            }
        }
    }

    /// A silent client: the pending read must end exactly at `deadline`.
    async fn expires_at(&mut self, deadline: Instant, limit: Duration) {
        let started = Instant::now();
        let mut byte = [0];
        let error = time::timeout(limit * 20, self.io.read(&mut byte))
            .await
            .unwrap_or_else(|_| panic!("never expired"))
            .err()
            .unwrap_or_else(|| panic!("read without data"));
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        let ended = Instant::now();
        let due = deadline.max(started);
        assert!(
            ended >= due && ended - due <= ms(1),
            "expired at {ended:?}, model deadline {due:?}"
        );
    }
}

fn head(rng: &mut Rng) -> (Vec<u8>, u64) {
    let eol = |rng: &mut Rng| if rng.below(3) == 0 { "\n" } else { "\r\n" };
    let mut text = String::new();
    let lead = rng.below(4);
    for _ in 0..lead {
        text += eol(rng);
    }
    text += "POST /api/v1/session HTTP/1.1";
    text += eol(rng);
    for index in 0..rng.below(4) {
        text += &format!("h{index}: v");
        text += eol(rng);
    }
    text += eol(rng);
    (text.into_bytes(), lead)
}

fn split(rng: &mut Rng, bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut cuts: Vec<usize> = (0..rng.below(7))
        .map(|_| rng.below(bytes.len() as u64) as usize)
        .collect();
    cuts.extend([0, bytes.len()]);
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .map(|pair| bytes[pair[0]..pair[1]].to_vec())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn fv_network_first_head_is_bounded_from_accept_then_transfers_reset_u() {
    let mut rng = Rng(0x079);
    for round in 0..if crate::fv::extended() { 6_000 } else { 500 } {
        let limit = ms(100 + rng.below(900));
        let u = limit.as_millis() as u64;
        let (full, lead) = head(&mut rng);
        // Some clients stop before the closing empty line.
        let truncated = rng.below(4) == 0;
        let sent = if truncated {
            &full[..1 + rng.below(full.len() as u64 - 1) as usize]
        } else {
            &full[..]
        };
        let chunks = split(&mut rng, sent);
        let accepted = Instant::now();
        // U counts from accept even when the connection is wrapped later.
        time::advance(ms(rng.below(u / 4))).await;
        let mut link = Link::new(limit, accepted);
        let mut deadline = accepted + limit;
        let mut received = 0;
        let mut head_done = false;
        let mut expired = false;
        for chunk in &chunks {
            time::advance(ms(rng.below(u * 2 / 5))).await;
            if rng.below(5) == 0 && Instant::now() < deadline {
                // A server write before the head is complete earns no time.
                assert!(link.send(b"continue").await);
            }
            let live = Instant::now() < deadline;
            assert_eq!(link.receive(chunk).await, live, "round {round}");
            if !live {
                expired = true;
                break;
            }
            received += chunk.len();
            if received == full.len() {
                head_done = true;
                deadline = Instant::now() + limit;
            }
        }
        if !expired && !head_done {
            link.expires_at(deadline, limit).await;
        }
        if !head_done {
            crate::fv::hit(if lead > 0 && chunks.len() > 1 {
                "079 079/B1 207 207/B1"
            } else {
                "079 207"
            });
            continue;
        }
        crate::fv::hit("079 207");

        // Body and response: every transfer within U restarts U.
        let read_only = rng.below(2) == 0;
        let mut stalled = false;
        let body_start = Instant::now();
        let mut reads = 0;
        let mut every_gap_short = true;
        for step in 0..1 + rng.below(12) {
            let gap = if rng.below(12) == 0 {
                every_gap_short = false;
                u + rng.below(u)
            } else {
                u / 2 + rng.below(u / 2 - 1)
            };
            time::advance(ms(gap)).await;
            let live = Instant::now() < deadline;
            let ok = if read_only || rng.below(2) == 0 {
                reads += 1;
                link.receive(b"body").await
            } else {
                link.send(b"answer").await
            };
            assert_eq!(ok, live, "round {round} step {step} gap {gap} U {u}");
            if !live {
                stalled = true;
                break;
            }
            deadline = Instant::now() + limit;
        }
        if !stalled {
            link.expires_at(deadline, limit).await;
        }
        let long_body =
            read_only && every_gap_short && reads > 1 && Instant::now() - body_start > limit * 2;
        crate::fv::hit(if long_body {
            "080 080/B1 208 208/B1"
        } else {
            "080 208"
        });
    }
}

struct Silent;

impl EventSink for Silent {
    fn record(&self, _: &Event) {}
}

fn snapshot(settings: &Settings) -> ReloadSnapshot<()> {
    ReloadSnapshot::new(
        ConfigCandidate {
            settings: settings.clone(),
            presence: Default::default(),
        },
        None,
        None,
    )
}

/// The stack of the management listener on real sockets and the real clock:
/// U is the value and the instant of each accept.
#[tokio::test]
async fn fv_network_management_listener_stack_counts_u_from_accept() {
    let mut rng = Rng(0x207);
    let mut settings = crate::config_file::parse(
        "[admin]\naccounts_file='accounts.toml'\n[management]\nlisten='127.0.0.1:8443'\n[status]\nlisten='127.0.0.1:9090'\n",
        std::path::Path::new("."),
    )
    .unwrap_or_else(|error| panic!("settings: {error:?}"));
    let source = Arc::new(Cell::new(snapshot(&settings)));
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = socket.local_addr().unwrap();
    let mut listener = DeadlineListener::new(AdmittingListener::new(
        socket,
        ConnectionBudget::new(),
        source.clone(),
        Arc::new(Silent),
        "management",
    ));
    let mut served = Vec::new();
    let mut clients = Vec::new();
    for index in 0..8 {
        // Later accepts take a larger U; earlier ones keep theirs.
        let u = ms(if index < 4 { 1_000 } else { 2_000 });
        settings.timeouts.tls_upgrade = u;
        source.replace(snapshot(&settings));
        let mut client = TcpStream::connect(address).await.unwrap();
        let (mut io, addr) = axum::serve::Listener::accept(&mut listener).await;
        let complete = index % 4 == 3;
        served.push(tokio::spawn(async move {
            let mut buffer = [0; 256];
            let mut last = addr.at;
            let kind = loop {
                match io.read(&mut buffer).await {
                    Ok(0) => break None,
                    Ok(_) => last = Instant::now(),
                    Err(error) => break Some(error.kind()),
                }
            };
            // Before the head ends U runs from accept, afterwards from the
            // latest transfer.
            let from = if complete { last } else { addr.at };
            (u, kind, from.elapsed())
        }));
        let gap = ms(100 + rng.below(200));
        let kind = index % 4;
        clients.push(tokio::spawn(async move {
            let pieces: &[&[u8]] = match kind {
                // Silent.
                0 => &[],
                // Empty lines only.
                1 => &[b"\r\n"],
                // A head that never closes.
                2 => &[b"\r\n", b"GET / HT", b"TP/1.1\r\n", b"h: v\r\n"],
                // A whole head, then a few body bytes and silence.
                _ => &[b"GET / HTTP/1.1\r\n", b"\r\n", b"a", b"b", b"c"],
            };
            let count = match kind {
                0 => 0,
                3 => pieces.len(),
                _ => 40,
            };
            for step in 0..count {
                time::sleep(gap).await;
                let piece = pieces[step.min(pieces.len() - 1)];
                if client.write_all(piece).await.is_err() {
                    break;
                }
            }
            // Keep the socket open until the server gives up.
            let mut byte = [0];
            let _ = time::timeout(ms(6_000), client.read(&mut byte)).await;
        }));
    }
    for (index, task) in served.into_iter().enumerate() {
        let (u, kind, elapsed) = task.await.unwrap();
        assert_eq!(kind, Some(io::ErrorKind::TimedOut), "connection {index}");
        assert!(
            elapsed + ms(20) >= u && elapsed < u + ms(900),
            "connection {index}: {elapsed:?} with U {u:?}"
        );
        crate::fv::hit(match index % 4 {
            0 => "079 207 239",
            1 | 2 => "079 079/B1 207 207/B1 239",
            _ => "080 208 239",
        });
    }
    for client in clients {
        client.abort();
    }
}

#[tokio::test(start_paused = true)]
async fn fv_network_accepted_termination_wait_pauses_u_until_the_response() {
    let mut rng = Rng(0x081);
    for round in 0..if crate::fv::extended() { 4_000 } else { 300 } {
        let limit = ms(100 + rng.below(900));
        let u = limit.as_millis() as u64;
        let request = b"POST /terminate HTTP/1.1\r\nHost: a\r\n\r\n";
        let start = Instant::now();
        let mut waiting = Link::new(limit, start);
        let mut ordinary = Link::new(limit, start);
        time::advance(ms(rng.below(u - 1))).await;
        assert!(waiting.receive(request).await);
        assert!(ordinary.receive(request).await);
        let ordinary_deadline = Instant::now() + limit;
        time::advance(ms(rng.below(u - 1))).await;
        waiting.io.idle_control().pause_for_termination();

        // The handler waits, with the connection still polled for input.
        let wait = if rng.below(3) == 0 {
            rng.below(u)
        } else {
            u * (1 + rng.below(5)) + rng.below(u)
        };
        let mut byte = [0];
        assert!(
            time::timeout(ms(wait), waiting.io.read(&mut byte))
                .await
                .is_err(),
            "round {round}: paused wait of {wait} ended with U {u}"
        );
        waiting.io.flush().await.unwrap();
        // Another connection is not paused.
        let live = Instant::now() < ordinary_deadline;
        assert_eq!(ordinary.receive(b"x").await, live);

        assert!(waiting.send(b"HTTP/1.1 200 OK\r\n").await, "round {round}");
        let mut deadline = Instant::now() + limit;
        for _ in 0..rng.below(3) {
            time::advance(ms(rng.below(u - 1))).await;
            assert!(waiting.send(b"more").await);
            deadline = Instant::now() + limit;
        }
        waiting.expires_at(deadline, limit).await;
        crate::fv::hit(if wait > u {
            "081 081/B1 209 209/B1"
        } else {
            "081 209"
        });
    }
}
