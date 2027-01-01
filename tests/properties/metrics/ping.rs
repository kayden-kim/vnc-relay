// attach: crates/adapters/src/websocket_stream/tests.rs
//! FV-130: only a missed WebSocket Pong deadline is counted, once, per
//! listener. Answering idle connections and connections that TCP keepalive
//! ends are not counted.

use std::collections::{BTreeMap, VecDeque};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use tokio::io::{self, AsyncRead, AsyncWrite, AsyncWriteExt, DuplexStream, ReadBuf};
use vnc_relay_application::metrics::Metrics;
use vnc_relay_application::ports::{RelayStream, RelayStreamError};
use vnc_relay_application::settings::KeepaliveSettings;
use vnc_relay_domain::entry_point::ListenerKind;
use vnc_relay_domain::session::Transport;

use super::{make_client_frame, ping_timeouts};
use crate::websocket_stream::WsRelayStream;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }
}

/// A transport whose reads fail the way a socket does once the kernel's TCP
/// keepalive gives up.
struct Socket {
    inner: DuplexStream,
    keepalive_failed: Arc<AtomicBool>,
}

impl AsyncRead for Socket {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        if self.keepalive_failed.load(Ordering::SeqCst) {
            return Poll::Ready(Err(std::io::ErrorKind::TimedOut.into()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buffer)
    }
}

impl AsyncWrite for Socket {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Behavior {
    /// Answers every Ping this long after it, inside the Pong deadline.
    Answers(u64),
    /// Never answers.
    Silent,
    /// Answers only after the deadline.
    Late(u64),
    /// TCP keepalive ends the connection before any Pong deadline.
    Keepalive(u64),
}

struct Peer {
    ws: Option<WsRelayStream<Socket>>,
    io: DuplexStream,
    failed: Arc<AtomicBool>,
    behavior: Behavior,
    listener: &'static str,
    pongs: VecDeque<u64>,
    dead: bool,
}

/// Reads what the server wrote and returns the number of empty Pings.
fn pings(peer: &mut DuplexStream, cx: &mut Context<'_>) -> usize {
    let mut bytes = Vec::new();
    loop {
        let mut chunk = [0; 64];
        let mut buffer = ReadBuf::new(&mut chunk);
        match Pin::new(&mut *peer).poll_read(cx, &mut buffer) {
            Poll::Ready(Ok(())) if !buffer.filled().is_empty() => {
                bytes.extend_from_slice(buffer.filled());
            }
            _ => break,
        }
    }
    assert!(bytes.chunks(2).all(|frame| frame == [0x89, 0]), "{bytes:?}");
    bytes.len() / 2
}

#[tokio::test(start_paused = true)]
async fn fv_metrics_only_missed_pong_deadlines_are_counted_once() {
    const STEP: u64 = 500;
    let cases = if crate::fv::extended() { 600 } else { 80 };
    let mut cx = Context::from_waker(Waker::noop());
    for seed in 0..cases {
        let mut rng = Rng(0x1300_0000 + seed);
        let ping = 500 * (10 + rng.below(30));
        let pong = 500 * (10 + rng.below(30));
        let settings = KeepaliveSettings {
            tcp_idle: Duration::from_secs(60),
            tcp_interval: Duration::from_secs(10),
            tcp_probes: 6,
            ws_ping: Duration::from_millis(ping),
            ws_pong_timeout: Duration::from_millis(pong),
        };
        let metrics = Arc::new(Metrics::new(&crate::clock::SystemClock::new()));
        let mut expected: BTreeMap<&str, u64> = BTreeMap::new();
        let mut peers: Vec<Peer> = (0..1 + rng.below(5))
            .map(|_| {
                let (kind, listener, transport) = if rng.below(2) == 0 {
                    (ListenerKind::Ws, "ws", Transport::Ws)
                } else {
                    (ListenerKind::Wss, "wss", Transport::Wss)
                };
                let behavior = match rng.below(4) {
                    0 => Behavior::Answers(STEP * (1 + rng.below(pong / STEP - 1))),
                    1 => Behavior::Silent,
                    2 => Behavior::Late(pong + STEP * (1 + rng.below(4))),
                    // Before the first deadline at `ping + pong`.
                    _ => Behavior::Keepalive(STEP * (1 + rng.below((ping + pong) / STEP - 1))),
                };
                if matches!(behavior, Behavior::Silent | Behavior::Late(_)) {
                    *expected.entry(listener).or_default() += 1;
                }
                let (peer, io) = io::duplex(4096);
                let failed = Arc::new(AtomicBool::new(false));
                let ws = WsRelayStream::new(
                    Socket {
                        inner: io,
                        keepalive_failed: Arc::clone(&failed),
                    },
                    Vec::new(),
                    65_536,
                    16_384,
                    transport,
                    settings,
                )
                .count_ping_timeouts(Arc::clone(&metrics), kind);
                Peer {
                    ws: Some(ws),
                    io: peer,
                    failed,
                    behavior,
                    listener,
                    pongs: VecDeque::new(),
                    dead: false,
                }
            })
            .collect();

        // Three whole Ping rounds past the first deadline.
        let end = ping * 4 + pong * 2 + 4 * STEP;
        let mut now = 0;
        while now <= end {
            for peer in &mut peers {
                let Some(ws) = peer.ws.as_mut() else {
                    continue;
                };
                if let Behavior::Keepalive(at) = peer.behavior
                    && now >= at
                {
                    peer.failed.store(true, Ordering::SeqCst);
                    let mut byte = [0; 1];
                    match Pin::new(ws).poll_read(&mut cx, &mut ReadBuf::new(&mut byte)) {
                        Poll::Ready(Err(error)) => {
                            // Only Linux names a socket timeout a dead
                            // connection (Q86); it is never a Ping timeout.
                            assert_eq!(
                                RelayStreamError::is_dead_connection(&error),
                                cfg!(target_os = "linux"),
                                "seed {seed}: {error}"
                            );
                        }
                        other => panic!("seed {seed}: keepalive failure hidden: {other:?}"),
                    }
                    peer.ws = None;
                    continue;
                }
                if peer.pongs.front().is_some_and(|due| now >= *due) {
                    peer.pongs.pop_front();
                    let frame =
                        make_client_frame(true, (false, false, false), 10, [1, 2, 3, 4], b"");
                    peer.io.write_all(&frame).await.expect("Pong");
                    let mut byte = [0; 1];
                    let read = Pin::new(&mut *ws).poll_read(&mut cx, &mut ReadBuf::new(&mut byte));
                    if !peer.dead {
                        assert!(read.is_pending(), "seed {seed}: {read:?}");
                    }
                }
                match Pin::new(&mut *ws).poll_maintenance(&mut cx) {
                    Poll::Pending => {
                        assert!(!peer.dead, "seed {seed}: a dead connection came back");
                    }
                    Poll::Ready(Err(error)) => {
                        assert!(RelayStreamError::is_dead_connection(&error));
                        assert!(
                            matches!(peer.behavior, Behavior::Silent | Behavior::Late(_)),
                            "seed {seed}: {:?} declared dead at {now} ms (ping {ping}, pong {pong})",
                            peer.behavior
                        );
                        peer.dead = true;
                    }
                    Poll::Ready(Ok(())) => panic!("seed {seed}: maintenance ended"),
                }
                for _ in 0..pings(&mut peer.io, &mut cx) {
                    match peer.behavior {
                        Behavior::Answers(after) | Behavior::Late(after) => {
                            peer.pongs.push_back(now + after);
                        }
                        Behavior::Silent | Behavior::Keepalive(_) => {}
                    }
                }
            }
            tokio::time::advance(Duration::from_millis(STEP)).await;
            now += STEP;
        }
        for peer in &peers {
            assert_eq!(
                peer.dead,
                matches!(peer.behavior, Behavior::Silent | Behavior::Late(_)),
                "seed {seed}: {:?} on {}",
                peer.behavior,
                peer.listener
            );
        }
        let expected: Vec<String> = expected
            .iter()
            .map(|(listener, count)| format!("listener={listener} {count}"))
            .collect();
        let mut counted = ping_timeouts(&metrics);
        counted.sort();
        assert_eq!(counted, expected, "seed {seed}");
        let idle = peers
            .iter()
            .any(|peer| matches!(peer.behavior, Behavior::Answers(_)));
        let keepalive = peers
            .iter()
            .any(|peer| matches!(peer.behavior, Behavior::Keepalive(_)));
        crate::fv::hit(if idle && keepalive {
            "130 130/B1"
        } else {
            "130"
        });
    }
}
